//! Поиск репозиториев в папке для `project.scan` и флаг его отмены (ADR-0025, «Уточнено в P1.7
//! (планирование)», «Добавление и поиск в папке»).

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

/// Глубина обхода: сама папка — 0, её подкаталоги — 1.
pub const SCAN_DEPTH: usize = 3;

/// Наибольшее число находок одного обхода.
pub const SCAN_LIMIT: usize = 1000;

/// Каталоги, в которые обход не заходит, кроме скрытых.
const SKIPPED: [&str; 3] = ["node_modules", "target", "vendor"];

/// Флаг отмены подготовки команды. Сервер ставит его, когда клиент закрыл соединение.
#[derive(Clone, Default)]
pub struct Cancel(Arc<(Mutex<bool>, Condvar)>);

impl Cancel {
    /// Флаг без отмены.
    pub fn new() -> Self {
        Self::default()
    }

    /// Отменить. Повторный вызов ничего не меняет.
    pub fn cancel(&self) {
        let (flag, changed) = &*self.0;
        *flag.lock().unwrap_or_else(PoisonError::into_inner) = true;
        changed.notify_all();
    }

    /// Отменено ли.
    pub fn is_cancelled(&self) -> bool {
        *self.0.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Дождаться отмены, блокируя поток. Только для подделок тестов: обход проверяет флаг сам.
    pub fn wait(&self) {
        let (flag, changed) = &*self.0;
        let guard = flag.lock().unwrap_or_else(PoisonError::into_inner);
        let _guard = changed
            .wait_while(guard, |cancelled| !*cancelled)
            .unwrap_or_else(PoisonError::into_inner);
    }
}

impl fmt::Debug for Cancel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Cancel").field(&self.is_cancelled()).finish()
    }
}

/// Обход отменён.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cancelled;

/// Каталоги-кандидаты в корни, найденные обходом.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Finds {
    /// Каталоги с `.git` в порядке обхода.
    pub paths: Vec<PathBuf>,
    /// Обход остановлен на пределе находок.
    pub truncated: bool,
}

/// Найти каталоги с `.git` в `dir` на глубину [`SCAN_DEPTH`] по правилу ADR-0025: скрытые
/// каталоги и [`SKIPPED`] пропускаются, ссылки не разыменовываются, внутрь найденного обход не
/// спускается, на [`SCAN_LIMIT`] находках он останавливается с признаком `truncated`. Сама папка
/// с `.git` — единственная находка. Нечитаемый каталог пропускается. Подкаталоги идут по имени:
/// граница предела не зависит от порядка файловой системы.
pub fn find_repos(dir: &Path, cancel: &Cancel) -> Result<Finds, Cancelled> {
    walk(dir, SCAN_LIMIT, &mut || cancel.is_cancelled())
}

/// Обход с пределом `limit`. `cancelled` спрашивается перед каждым каталогом.
fn walk(dir: &Path, limit: usize, cancelled: &mut dyn FnMut() -> bool) -> Result<Finds, Cancelled> {
    let mut finds = Finds::default();
    finds.truncated = visit(dir, 0, limit, cancelled, &mut finds.paths)?;
    Ok(finds)
}

/// Обойти `dir` на глубине `depth`. `true` — достигнут предел.
fn visit(
    dir: &Path,
    depth: usize,
    limit: usize,
    cancelled: &mut dyn FnMut() -> bool,
    paths: &mut Vec<PathBuf>,
) -> Result<bool, Cancelled> {
    if cancelled() {
        return Err(Cancelled);
    }
    if fs::symlink_metadata(dir.join(".git")).is_ok() {
        if paths.len() == limit {
            return Ok(true);
        }
        paths.push(dir.to_path_buf());
        return Ok(false);
    }
    if depth == SCAN_DEPTH {
        return Ok(false);
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(false);
    };
    let mut children: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && !SKIPPED.contains(&name.as_ref())
        })
        .map(|entry| entry.path())
        .collect();
    children.sort();
    for child in children {
        if visit(&child, depth + 1, limit, cancelled, paths)? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(path: &Path) {
        fs::create_dir_all(path.join(".git")).unwrap();
    }

    fn relative(base: &Path, finds: &Finds) -> Vec<String> {
        finds
            .paths
            .iter()
            .map(|path| {
                path.strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    #[test]
    fn walk_finds_repos_to_depth_three_skipping_hidden_and_build_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        repo(&base.join("a"));
        repo(&base.join("b/c"));
        repo(&base.join("b/d/e"));
        repo(&base.join("deep/1/2/3"));
        repo(&base.join(".hidden/x"));
        repo(&base.join("node_modules/y"));
        repo(&base.join("target/z"));
        repo(&base.join("vendor/w"));
        fs::create_dir_all(base.join("plain/folder")).unwrap();

        let finds = find_repos(base, &Cancel::new()).unwrap();
        assert_eq!(relative(base, &finds), ["a", "b/c", "b/d/e"]);
        assert!(!finds.truncated);
    }

    #[test]
    fn walk_does_not_descend_into_found_repo() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        repo(&base.join("outer"));
        repo(&base.join("outer/inner"));
        // Связанная worktree — `.git` файлом.
        fs::create_dir_all(base.join("wt")).unwrap();
        fs::write(base.join("wt/.git"), "gitdir: /elsewhere\n").unwrap();

        let finds = find_repos(base, &Cancel::new()).unwrap();
        assert_eq!(relative(base, &finds), ["outer", "wt"]);
    }

    #[test]
    fn scan_root_that_is_a_repo_is_the_only_find() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        repo(base);
        repo(&base.join("nested"));

        let finds = find_repos(base, &Cancel::new()).unwrap();
        assert_eq!(finds.paths, [base.to_path_buf()]);
    }

    #[test]
    fn walk_does_not_follow_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        repo(&base.join("real/repo"));
        std::os::unix::fs::symlink(base.join("real"), base.join("link")).unwrap();

        let finds = find_repos(base, &Cancel::new()).unwrap();
        assert_eq!(relative(base, &finds), ["real/repo"]);
    }

    #[test]
    fn walk_stops_at_limit_with_truncated() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        for n in 0..=SCAN_LIMIT {
            repo(&base.join(format!("r{n:04}")));
        }
        let finds = find_repos(base, &Cancel::new()).unwrap();
        assert_eq!(finds.paths.len(), SCAN_LIMIT);
        assert!(finds.truncated);
        assert_eq!(finds.paths.last().unwrap(), &base.join("r0999"));

        fs::remove_dir_all(base.join("r1000")).unwrap();
        let exact = find_repos(base, &Cancel::new()).unwrap();
        assert_eq!(exact.paths.len(), SCAN_LIMIT);
        assert!(!exact.truncated);
    }

    #[test]
    fn walk_stops_when_cancelled_mid_way() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        for name in ["a", "b", "c", "d"] {
            repo(&base.join(name));
        }
        let mut asked = 0;
        let result = walk(base, SCAN_LIMIT, &mut || {
            asked += 1;
            asked > 3
        });
        assert_eq!(result, Err(Cancelled));
        assert_eq!(asked, 4);

        let cancel = Cancel::new();
        cancel.cancel();
        assert_eq!(find_repos(base, &cancel), Err(Cancelled));
    }

    #[test]
    fn cancel_is_shared_between_clones_and_wakes_waiter() {
        let cancel = Cancel::new();
        let clone = cancel.clone();
        assert!(!clone.is_cancelled());
        let waiter = std::thread::spawn(move || clone.wait());
        cancel.cancel();
        waiter.join().unwrap();
        assert!(cancel.is_cancelled());
    }
}
