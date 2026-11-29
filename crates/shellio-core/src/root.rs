//! Корни проектов: вид, ключ уникальности и порт их разрешения.

use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::scan::{Cancel, Cancelled, Finds, find_repos};

/// Имя первой рабочей области, когда HEAD не называет ветку и не отсоединён.
pub const DEFAULT_BRANCH: &str = "main";

/// Наибольший размер файла HEAD в байтах: длиннее — не имя ветки и не OID.
const HEAD_LIMIT: u64 = 4096;

/// Вид корня проекта.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RootKind {
    /// Репозиторий git или его связанная worktree.
    Git,
    /// Обычная папка.
    Folder,
}

impl RootKind {
    /// Имя вида в хранилище и JSON.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Git => "git",
            Self::Folder => "folder",
        }
    }

    /// Вид по имени из хранилища. Неизвестное имя — `None`.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "git" => Some(Self::Git),
            "folder" => Some(Self::Folder),
            _ => None,
        }
    }
}

/// Ключ уникальности корня: канонический общий git-каталог у репозитория,
/// канонический путь у папки (ADR-0025).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RootKey(String);

impl RootKey {
    /// Ключ из готовой строки.
    pub fn new(key: impl Into<String>) -> Self {
        Self(key.into())
    }

    /// Ключ как строка.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RootKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Корень, подготовленный до актора: канонический путь, вид и ключ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedRoot {
    /// Канонический путь выбранного каталога.
    pub path: PathBuf,
    /// Вид корня.
    pub kind: RootKind,
    /// Ключ уникальности.
    pub key: RootKey,
}

/// Отказ разрешения корня.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RootError {
    /// Путь не абсолютный.
    NotAbsolute { path: PathBuf },
    /// Пути нет.
    NotFound { path: PathBuf },
    /// Путь ведёт не на каталог.
    NotADirectory { path: PathBuf },
    /// Путь или файл, нужный для разрешения, не прочитан: нет прав, петля ссылок и прочее.
    Unreadable { path: PathBuf, message: String },
    /// Путь не в UTF-8: хранилище держит путь и ключ корня строкой.
    NotUtf8 { path: PathBuf },
    /// Файл `.git` или `commondir` не ведёт на существующий каталог git.
    GitLinkInvalid { path: PathBuf },
}

impl RootError {
    /// Стабильная причина, которая уходит в `invalid_argument`.
    pub const fn reason(&self) -> &'static str {
        match self {
            Self::NotAbsolute { .. } => "path_not_absolute",
            Self::NotFound { .. } => "path_not_found",
            Self::NotADirectory { .. } => "not_a_directory",
            Self::Unreadable { .. } => "path_unreadable",
            Self::NotUtf8 { .. } => "path_not_utf8",
            Self::GitLinkInvalid { .. } => "git_link_invalid",
        }
    }

    /// Путь, о котором идёт речь.
    pub fn path(&self) -> &Path {
        match self {
            Self::NotAbsolute { path }
            | Self::NotFound { path }
            | Self::NotADirectory { path }
            | Self::Unreadable { path, .. }
            | Self::NotUtf8 { path }
            | Self::GitLinkInvalid { path } => path,
        }
    }

    fn unreadable(path: &Path, error: &io::Error) -> Self {
        Self::Unreadable {
            path: path.to_path_buf(),
            message: error.to_string(),
        }
    }

    fn git_link_invalid(path: &Path) -> Self {
        Self::GitLinkInvalid {
            path: path.to_path_buf(),
        }
    }
}

impl fmt::Display for RootError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = self.path().display();
        match self {
            Self::NotAbsolute { .. } => write!(f, "путь {path} не абсолютный"),
            Self::NotFound { .. } => write!(f, "пути {path} нет"),
            Self::NotADirectory { .. } => write!(f, "путь {path} ведёт не на каталог"),
            Self::Unreadable { message, .. } => write!(f, "путь {path} не прочитан: {message}"),
            Self::NotUtf8 { .. } => write!(f, "путь {path} не в UTF-8"),
            Self::GitLinkInvalid { .. } => {
                write!(f, "файл {path} не ведёт на существующий каталог git")
            }
        }
    }
}

impl std::error::Error for RootError {}

/// Корень проекта перед его открытием.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RootProbe {
    /// Каталога корня нет: исход `folder_missing`.
    Missing,
    /// Каталог есть. `head` — имя первой рабочей области по HEAD (ADR-0025, «Уточнено в P1.7
    /// (планирование)», «Имя первой рабочей области»).
    Present { head: String },
}

/// Порт корней. Блокирующий: вызывается вне актора и главного потока.
pub trait RootResolver: Send + Sync {
    /// Разрешить путь, указанный пользователем.
    fn resolve(&self, path: &Path) -> Result<ResolvedRoot, RootError>;

    /// Проверить, что каталог корня `path` есть, и прочитать имя ветки из HEAD без запуска `git`.
    fn probe(&self, path: &Path) -> RootProbe;

    /// Найти каталоги-кандидаты в корни внутри канонического каталога `dir` (`project.scan`).
    fn find_repos(&self, dir: &Path, cancel: &Cancel) -> Result<Finds, Cancelled>;
}

/// Разрешение корня на файловой системе без запуска `git` и без поиска `.git` вверх.
///
/// Путь канонизируется. `.git` каталогом — репозиторий с ключом по этому каталогу. `.git`
/// файлом `gitdir: <x>` — worktree с ключом по `<x>/<commondir>` или по `<x>`, если файла
/// `commondir` нет. Иначе папка с ключом по её каноническому пути.
#[derive(Clone, Copy, Debug, Default)]
pub struct FsRootResolver;

impl RootResolver for FsRootResolver {
    fn resolve(&self, path: &Path) -> Result<ResolvedRoot, RootError> {
        if !path.is_absolute() {
            return Err(RootError::NotAbsolute {
                path: path.to_path_buf(),
            });
        }
        let canonical = fs::canonicalize(path).map_err(|error| match error.kind() {
            // Файл посреди пути: пути, указанного пользователем, нет.
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => RootError::NotFound {
                path: path.to_path_buf(),
            },
            _ => RootError::unreadable(path, &error),
        })?;
        let metadata =
            fs::metadata(&canonical).map_err(|error| RootError::unreadable(&canonical, &error))?;
        if !metadata.is_dir() {
            return Err(RootError::NotADirectory {
                path: path.to_path_buf(),
            });
        }
        let (kind, key) = match common_git_dir(&canonical)? {
            Some(git_dir) => (RootKind::Git, git_dir),
            None => (RootKind::Folder, canonical.clone()),
        };
        utf8(&canonical)?;
        Ok(ResolvedRoot {
            key: RootKey::new(utf8(&key)?),
            path: canonical,
            kind,
        })
    }

    fn probe(&self, path: &Path) -> RootProbe {
        if !fs::metadata(path).is_ok_and(|metadata| metadata.is_dir()) {
            return RootProbe::Missing;
        }
        RootProbe::Present {
            head: head_name(path),
        }
    }

    fn find_repos(&self, dir: &Path, cancel: &Cancel) -> Result<Finds, Cancelled> {
        find_repos(dir, cancel)
    }
}

/// Имя ветки из HEAD каталога `dir`: `ref: refs/heads/<имя>` — `<имя>`, отсоединённый HEAD с
/// валидным OID — его первые 7 знаков, иначе [`DEFAULT_BRANCH`]. HEAD связанной worktree читается
/// из её собственного административного каталога, а не из общего. Любой отказ чтения, HEAD не
/// обычным файлом и HEAD длиннее [`HEAD_LIMIT`] — [`DEFAULT_BRANCH`].
pub fn head_name(dir: &Path) -> String {
    own_git_dir(dir)
        .and_then(|git_dir| read_head(&git_dir.join("HEAD")))
        .and_then(|text| parse_head(&text))
        .unwrap_or_else(|| DEFAULT_BRANCH.to_owned())
}

/// Текст HEAD. Читается только обычный файл и не дальше [`HEAD_LIMIT`]: очередь FIFO или
/// устройство на месте HEAD не держат поток пробы и не растят память.
fn read_head(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > HEAD_LIMIT {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(HEAD_LIMIT)
        .read_to_end(&mut bytes)
        .ok()?;
    String::from_utf8(bytes).ok()
}

/// Административный каталог git корня `dir`: `.git` каталогом или цель `gitdir:` файла `.git`.
fn own_git_dir(dir: &Path) -> Option<PathBuf> {
    let dot_git = dir.join(".git");
    let metadata = fs::metadata(&dot_git).ok()?;
    if metadata.is_dir() {
        return Some(dot_git);
    }
    let text = read_link_file(&dot_git).ok()??;
    let target = text
        .strip_prefix("gitdir: ")?
        .trim_end_matches(['\n', '\r']);
    (!target.is_empty()).then(|| dir.join(target))
}

/// Имя по тексту HEAD или `None`, если HEAD не называет ветку и не отсоединён.
fn parse_head(text: &str) -> Option<String> {
    let line = text.trim_end_matches(['\n', '\r']);
    if let Some(branch) = line.strip_prefix("ref: refs/heads/") {
        return (!branch.is_empty()).then(|| branch.to_owned());
    }
    let oid = matches!(line.len(), 40 | 64) && line.bytes().all(|byte| byte.is_ascii_hexdigit());
    oid.then(|| line[..7].to_owned())
}

/// Общий git-каталог для канонического каталога `dir` или `None`, если это не корень git.
fn common_git_dir(dir: &Path) -> Result<Option<PathBuf>, RootError> {
    let dot_git = dir.join(".git");
    match fs::metadata(&dot_git) {
        Ok(metadata) if metadata.is_dir() => canonical_dir(&dot_git, &dot_git).map(Some),
        Ok(metadata) if metadata.is_file() => linked_git_dir(dir, &dot_git).map(Some),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(RootError::unreadable(&dot_git, &error)),
    }
}

/// Общий git-каталог worktree по файлу `.git` с содержимым `gitdir: <x>`. Относительный
/// `<x>` отсчитывается от `dir`, относительный `commondir` — от `<x>`, как у git. В конце
/// обоих файлов обрезается только перевод строки: пробел в конце — часть пути.
fn linked_git_dir(dir: &Path, dot_git: &Path) -> Result<PathBuf, RootError> {
    let text = read_link_file(dot_git)?.ok_or_else(|| RootError::git_link_invalid(dot_git))?;
    let target = text
        .strip_prefix("gitdir: ")
        .map(|target| target.trim_end_matches(['\n', '\r']))
        .filter(|target| !target.is_empty())
        .ok_or_else(|| RootError::git_link_invalid(dot_git))?;
    let git_dir = canonical_dir(&dir.join(target), dot_git)?;
    let commondir = git_dir.join("commondir");
    let Some(text) = read_link_file(&commondir)? else {
        return Ok(git_dir);
    };
    let common = text.trim_end_matches(['\n', '\r']);
    if common.is_empty() {
        return Err(RootError::git_link_invalid(&commondir));
    }
    canonical_dir(&git_dir.join(common), &commondir)
}

/// Текст файла ссылки git. Нет файла — `None`, не обычный файл — ссылка неверна.
fn read_link_file(path: &Path) -> Result<Option<String>, RootError> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Err(RootError::git_link_invalid(path)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(RootError::unreadable(path, &error)),
    }
    let bytes = fs::read(path).map_err(|error| RootError::unreadable(path, &error))?;
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| RootError::NotUtf8 {
            path: path.to_path_buf(),
        })
}

/// Канонический путь каталога, на который ведёт ссылка из файла `link`.
fn canonical_dir(path: &Path, link: &Path) -> Result<PathBuf, RootError> {
    match fs::canonicalize(path) {
        Ok(canonical) if canonical.is_dir() => Ok(canonical),
        Ok(_) => Err(RootError::git_link_invalid(link)),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Err(RootError::git_link_invalid(link))
        }
        Err(error) => Err(RootError::unreadable(path, &error)),
    }
}

fn utf8(path: &Path) -> Result<&str, RootError> {
    path.to_str().ok_or_else(|| RootError::NotUtf8 {
        path: path.to_path_buf(),
    })
}

/// Поддельное разрешение для тестов без файловой системы.
///
/// Относительный путь — [`RootError::NotAbsolute`]. Зарегистрированный путь получает свой
/// результат. Остальные абсолютные пути — папки с ключом, равным пути.
///
/// Проба корня: зарегистрированный путь получает свою, остальные — каталог с веткой
/// [`DEFAULT_BRANCH`]. Поиск в папке: зарегистрированный каталог отдаёт свои находки, остальные —
/// ни одной; с [`Self::scan_until_cancelled`] поиск ждёт отмены.
#[cfg(feature = "test-support")]
#[derive(Clone, Debug, Default)]
pub struct FakeRootResolver {
    entries: std::collections::BTreeMap<PathBuf, Result<ResolvedRoot, RootError>>,
    probes: std::collections::BTreeMap<PathBuf, RootProbe>,
    scans: std::collections::BTreeMap<PathBuf, Finds>,
    until_cancelled: bool,
}

#[cfg(feature = "test-support")]
impl FakeRootResolver {
    /// Разрешение без зарегистрированных путей.
    pub fn new() -> Self {
        Self::default()
    }

    /// Зарегистрировать результат для пути.
    #[must_use]
    pub fn with(
        mut self,
        path: impl Into<PathBuf>,
        result: Result<ResolvedRoot, RootError>,
    ) -> Self {
        self.entries.insert(path.into(), result);
        self
    }

    /// Зарегистрировать путь как репозиторий git с ключом `key`.
    #[must_use]
    pub fn with_git(self, path: impl Into<PathBuf>, key: impl Into<String>) -> Self {
        let path = path.into();
        let root = ResolvedRoot {
            path: path.clone(),
            kind: RootKind::Git,
            key: RootKey::new(key),
        };
        self.with(path, Ok(root))
    }

    /// Зарегистрировать пробу корня `path`.
    #[must_use]
    pub fn with_probe(mut self, path: impl Into<PathBuf>, probe: RootProbe) -> Self {
        self.probes.insert(path.into(), probe);
        self
    }

    /// Зарегистрировать находки поиска в каталоге `dir`.
    #[must_use]
    pub fn with_scan(mut self, dir: impl Into<PathBuf>, finds: Finds) -> Self {
        self.scans.insert(dir.into(), finds);
        self
    }

    /// Поиск в папке ждёт отмены и только затем отдаёт находки.
    #[must_use]
    pub const fn scan_until_cancelled(mut self) -> Self {
        self.until_cancelled = true;
        self
    }
}

#[cfg(feature = "test-support")]
impl RootResolver for FakeRootResolver {
    fn resolve(&self, path: &Path) -> Result<ResolvedRoot, RootError> {
        if !path.is_absolute() {
            return Err(RootError::NotAbsolute {
                path: path.to_path_buf(),
            });
        }
        if let Some(result) = self.entries.get(path) {
            return result.clone();
        }
        Ok(ResolvedRoot {
            path: path.to_path_buf(),
            kind: RootKind::Folder,
            key: RootKey::new(path.to_string_lossy()),
        })
    }

    fn probe(&self, path: &Path) -> RootProbe {
        self.probes
            .get(path)
            .cloned()
            .unwrap_or_else(|| RootProbe::Present {
                head: DEFAULT_BRANCH.to_owned(),
            })
    }

    fn find_repos(&self, dir: &Path, cancel: &Cancel) -> Result<Finds, Cancelled> {
        if self.until_cancelled {
            cancel.wait();
        }
        Ok(self.scans.get(dir).cloned().unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_names_round_trip() {
        for kind in [RootKind::Git, RootKind::Folder] {
            assert_eq!(RootKind::parse(kind.as_str()), Some(kind));
            assert_eq!(
                serde_json::to_string(&kind).unwrap(),
                format!("\"{}\"", kind.as_str())
            );
        }
        assert_eq!(RootKind::parse("Git"), None);
        assert_eq!(RootKind::parse("svn"), None);
    }

    #[test]
    fn error_reasons_are_stable() {
        let path = PathBuf::from("x");
        let cases = [
            (
                RootError::NotAbsolute { path: path.clone() },
                "path_not_absolute",
            ),
            (RootError::NotFound { path: path.clone() }, "path_not_found"),
            (
                RootError::NotADirectory { path: path.clone() },
                "not_a_directory",
            ),
            (
                RootError::Unreadable {
                    path: path.clone(),
                    message: "отказано в доступе".into(),
                },
                "path_unreadable",
            ),
            (RootError::NotUtf8 { path: path.clone() }, "path_not_utf8"),
            (
                RootError::GitLinkInvalid { path: path.clone() },
                "git_link_invalid",
            ),
        ];
        for (error, reason) in cases {
            assert_eq!(error.reason(), reason);
            assert_eq!(error.path(), path);
            assert!(error.to_string().contains('x'));
        }
    }

    #[test]
    fn fake_resolver_defaults_to_folder_and_honours_entries() {
        let resolver: std::sync::Arc<dyn RootResolver> = std::sync::Arc::new(
            FakeRootResolver::new()
                .with_git("/repo/wt", "/repo/.git")
                .with(
                    "/missing",
                    Err(RootError::NotFound {
                        path: "/missing".into(),
                    }),
                ),
        );

        let folder = resolver.resolve(Path::new("/work/notes")).unwrap();
        assert_eq!(folder.kind, RootKind::Folder);
        assert_eq!(folder.key.as_str(), "/work/notes");
        assert_eq!(folder.path, Path::new("/work/notes"));

        let git = resolver.resolve(Path::new("/repo/wt")).unwrap();
        assert_eq!(git.kind, RootKind::Git);
        assert_eq!(git.key, RootKey::new("/repo/.git"));

        assert_eq!(
            resolver
                .resolve(Path::new("/missing"))
                .unwrap_err()
                .reason(),
            "path_not_found"
        );
        assert_eq!(
            resolver.resolve(Path::new("rel")).unwrap_err().reason(),
            "path_not_absolute"
        );
    }

    fn head_of(write: impl FnOnce(&Path)) -> String {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path());
        head_name(dir.path())
    }

    fn git_head(dir: &Path, head: &[u8]) {
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::write(dir.join(".git/HEAD"), head).unwrap();
    }

    #[test]
    fn head_name_by_kind_of_head() {
        // Ветка, в том числе со слешами и без коммитов.
        assert_eq!(
            head_of(|dir| git_head(dir, b"ref: refs/heads/feature/sso\n")),
            "feature/sso"
        );
        // Отсоединённый HEAD: SHA-1 и SHA-256.
        assert_eq!(
            head_of(|dir| git_head(dir, b"0123456789abcdef0123456789abcdef01234567\n")),
            "0123456"
        );
        assert_eq!(
            head_of(|dir| git_head(dir, "a".repeat(64).as_bytes())),
            "aaaaaaa"
        );
        // Обычная папка.
        assert_eq!(head_of(|_| {}), DEFAULT_BRANCH);
        // Иной HEAD: не ветка, не OID.
        assert_eq!(
            head_of(|dir| git_head(dir, b"ref: refs/remotes/origin/main\n")),
            DEFAULT_BRANCH
        );
        assert_eq!(head_of(|dir| git_head(dir, b"0123abc\n")), DEFAULT_BRANCH);
        assert_eq!(
            head_of(|dir| git_head(dir, b"ref: refs/heads/\n")),
            DEFAULT_BRANCH
        );
        // Нечитаемый HEAD: каталог вместо файла и не UTF-8.
        assert_eq!(
            head_of(|dir| fs::create_dir_all(dir.join(".git/HEAD")).unwrap()),
            DEFAULT_BRANCH
        );
        assert_eq!(
            head_of(|dir| git_head(dir, b"ref: refs/heads/\xff\n")),
            DEFAULT_BRANCH
        );
        // HEAD длиннее предела.
        let long = format!("ref: refs/heads/{}\n", "a".repeat(HEAD_LIMIT as usize));
        assert_eq!(
            head_of(|dir| git_head(dir, long.as_bytes())),
            DEFAULT_BRANCH
        );
    }

    #[cfg(unix)]
    #[test]
    fn head_that_is_a_device_is_not_read() {
        assert_eq!(
            head_of(|dir| {
                fs::create_dir_all(dir.join(".git")).unwrap();
                std::os::unix::fs::symlink("/dev/zero", dir.join(".git/HEAD")).unwrap();
            }),
            DEFAULT_BRANCH
        );
    }

    #[test]
    fn head_of_linked_worktree_comes_from_its_own_git_dir() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        let common = base.join("repo/.git");
        let admin = common.join("worktrees/wt");
        fs::create_dir_all(&admin).unwrap();
        fs::write(common.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(admin.join("HEAD"), "ref: refs/heads/review\n").unwrap();
        fs::write(admin.join("commondir"), "../..\n").unwrap();
        let worktree = base.join("wt");
        fs::create_dir_all(&worktree).unwrap();
        fs::write(
            worktree.join(".git"),
            format!("gitdir: {}\n", admin.display()),
        )
        .unwrap();

        assert_eq!(head_name(&worktree), "review");
        let resolved = FsRootResolver.resolve(&worktree).unwrap();
        assert_eq!(
            resolved.key.as_str(),
            fs::canonicalize(&common).unwrap().to_str().unwrap()
        );
        assert_eq!(
            FsRootResolver.probe(&worktree),
            RootProbe::Present {
                head: "review".into()
            }
        );
    }

    #[test]
    fn probe_of_missing_folder_or_file_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            FsRootResolver.probe(&dir.path().join("gone")),
            RootProbe::Missing
        );
        fs::write(dir.path().join("file"), "").unwrap();
        assert_eq!(
            FsRootResolver.probe(&dir.path().join("file")),
            RootProbe::Missing
        );
        assert_eq!(
            FsRootResolver.probe(dir.path()),
            RootProbe::Present {
                head: DEFAULT_BRANCH.into()
            }
        );
    }

    #[test]
    fn path_outside_utf8_is_refused() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let path = Path::new(OsStr::from_bytes(b"/src/\xff\xfe"));
        let error = utf8(path).unwrap_err();
        assert_eq!(error.reason(), "path_not_utf8");
        assert_eq!(error.path(), path);
        assert_eq!(utf8(Path::new("/src/проект")).unwrap(), "/src/проект");
    }
}
