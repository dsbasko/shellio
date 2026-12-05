//! Служба настроек владельца (ADR-0018, «Уточнено в P1.8 (планирование): настройки»):
//! единственный владелец действующих настроек `settings.toml`.
//!
//! Наблюдение за файлом ([`crate::config_watch`]), перечитывание и изменения идут одной очередью:
//! чтения и записи службы не пересекаются. Файл читается, правится и пишется вне главного потока,
//! служба публикует целый неизменяемый снимок через `watch`. Любое изменение — из окна, клавиши или
//! CLI — сначала записывается в файл, и только затем публикуется снимок. Доменную ревизию
//! настройки не трогают, версия снимка действует в пределах процесса.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use shellio_control::{
    SettingSource, SettingView, SettingsDiagnostic, SettingsRefusal, SettingsView,
};
use shellio_core::AppearanceChoice;
use shellio_settings::{Diagnostic, EditError, Key, Settings, Source, Theme, Value};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::spawn_blocking;

use crate::config_watch::{ConfigWatch, link_chain};

/// Имя файла в каталоге конфигурации профиля.
pub const SETTINGS_FILE: &str = shellio_settings::FILE_NAME;

/// Права каталога конфигурации, созданного первой записью.
const DIR_MODE: u32 = 0o700;

/// Права нового файла настроек.
const FILE_MODE: u32 = 0o600;

/// Причина диагностики и отказа записи для ссылки, цели которой нет.
const DANGLING_LINK: &str = "ссылка ведёт в никуда";

/// Причина для цепочки ссылок, которая не кончается файлом.
const LINK_LOOP: &str = "ссылки зациклены";

/// Отказ изменения настроек. Файл и настройки при отказе прежние.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsError {
    /// Файл не прочитан или не разобран: нечитаемый файл не перезаписывается.
    Unreadable(String),
    /// Ошибка ввода-вывода, ссылка в никуда или путь, часть которого — не каталог.
    WriteFailed(String),
    /// Значение не того вида для параметра.
    InvalidArgument(String),
    /// Служба остановлена.
    Unavailable,
}

impl SettingsError {
    /// Код отказа управляющего API.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unreadable(_) => "settings_unreadable",
            Self::WriteFailed(_) => "settings_write_failed",
            Self::InvalidArgument(_) => "invalid_argument",
            Self::Unavailable => "unavailable",
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            Self::Unreadable(reason)
            | Self::WriteFailed(reason)
            | Self::InvalidArgument(reason) => reason,
            Self::Unavailable => "служба настроек остановлена",
        }
    }

    /// Сообщение строки статуса. Путь к файлу в него не входит.
    pub fn message(&self) -> String {
        format!("{SETTINGS_FILE} не записан: {}", self.reason())
    }

    /// Отказ для сервера управления.
    pub fn refusal(self) -> SettingsRefusal {
        match self {
            Self::Unreadable(reason) => SettingsRefusal::Unreadable(reason),
            Self::WriteFailed(reason) => SettingsRefusal::WriteFailed(reason),
            Self::InvalidArgument(reason) => SettingsRefusal::InvalidArgument(reason),
            Self::Unavailable => SettingsRefusal::Unavailable(self.reason().to_owned()),
        }
    }
}

/// Параметр и значение `settings.set` из полного имени и значения JSON: значение — значение TOML
/// своего параметра. Неизвестный параметр и значение не того вида — `invalid_argument`.
pub fn parse_set(name: &str, value: &serde_json::Value) -> Result<(Key, Value), SettingsError> {
    let key = Key::parse(name)
        .ok_or_else(|| SettingsError::InvalidArgument(format!("неизвестный параметр «{name}»")))?;
    let parsed = match value {
        serde_json::Value::Bool(on) => Some(Value::Bool(*on)),
        serde_json::Value::String(text) => Theme::parse(text).map(Value::Theme),
        _ => None,
    };
    match parsed {
        Some(parsed) if key.accepts(parsed) => Ok((key, parsed)),
        _ => {
            let shown = match value {
                serde_json::Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            Err(SettingsError::InvalidArgument(format!(
                "{key}: значение «{shown}» не того вида, ожидается {}",
                key.expected()
            )))
        }
    }
}

/// Представление снимка для провода управления: параметры в порядке модели.
pub fn view_of(settings: &Settings) -> SettingsView {
    SettingsView {
        version: settings.version(),
        values: Key::ALL
            .into_iter()
            .map(|key| SettingView {
                key: key.name().to_owned(),
                value: match settings.value(key) {
                    Value::Theme(theme) => serde_json::Value::from(theme.as_str()),
                    Value::Bool(on) => serde_json::Value::Bool(on),
                },
                source: match settings.source(key) {
                    Source::Default => SettingSource::Default,
                    Source::File => SettingSource::File,
                },
            })
            .collect(),
        diagnostics: settings.diagnostics().iter().map(diagnostic_view).collect(),
    }
}

fn diagnostic_view(diagnostic: &Diagnostic) -> SettingsDiagnostic {
    let kind = serde_json::to_value(diagnostic.kind)
        .ok()
        .and_then(|kind| kind.as_str().map(str::to_owned))
        .unwrap_or_default();
    SettingsDiagnostic {
        line: diagnostic.line,
        kind,
        reason: diagnostic.reason.clone(),
        message: diagnostic.message(),
    }
}

/// Изменение настроек. Цикл оформления считается в очереди от последнего принятого значения.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Set(Key, Value),
    CycleTheme,
}

/// Следующий выбор оформления: порядок кнопки заголовка и `ui.appearance.cycle`.
pub fn next_theme(theme: Theme) -> Theme {
    let choice = match theme {
        Theme::System => AppearanceChoice::System,
        Theme::Light => AppearanceChoice::Light,
        Theme::Dark => AppearanceChoice::Dark,
    };
    match choice.next() {
        AppearanceChoice::System => Theme::System,
        AppearanceChoice::Light => Theme::Light,
        AppearanceChoice::Dark => Theme::Dark,
    }
}

type Reply = Result<Arc<Settings>, SettingsError>;

/// Задание очереди службы.
enum Job {
    /// Перечитать файл. Ответ получает снимок после применения.
    Reload(Option<oneshot::Sender<Arc<Settings>>>),
    /// Записать изменение. Ответ — снимок после публикации или отказ.
    Change(Change, oneshot::Sender<Reply>),
}

/// Порт службы для сервера управления и главного потока.
#[derive(Clone, Debug)]
pub struct SettingsPort {
    jobs: mpsc::UnboundedSender<Job>,
    snapshots: watch::Receiver<Arc<Settings>>,
}

impl SettingsPort {
    /// Действующий снимок.
    pub fn current(&self) -> Arc<Settings> {
        Arc::clone(&self.snapshots.borrow())
    }

    /// Получатель снимков: текущий лежит в нём сразу.
    pub fn subscribe(&self) -> watch::Receiver<Arc<Settings>> {
        self.snapshots.clone()
    }

    /// Применить `settings.toml` и вернуть снимок после применения.
    pub async fn reload(&self) -> Arc<Settings> {
        let (reply, applied) = oneshot::channel();
        if self.jobs.send(Job::Reload(Some(reply))).is_err() {
            return self.current();
        }
        // Служба остановлена: действует последний снимок.
        applied.await.unwrap_or_else(|_| self.current())
    }

    /// Записать изменение и вернуть опубликованный снимок.
    pub async fn change(&self, change: Change) -> Reply {
        let (reply, done) = oneshot::channel();
        self.jobs
            .send(Job::Change(change, reply))
            .map_err(|_| SettingsError::Unavailable)?;
        done.await.unwrap_or(Err(SettingsError::Unavailable))
    }

    /// Записать значение параметра.
    pub async fn set(&self, key: Key, value: Value) -> Reply {
        self.change(Change::Set(key, value)).await
    }
}

/// Служба настроек. Брошенная служба останавливает наблюдение; очередь живёт, пока жив порт.
#[derive(Debug)]
pub struct SettingsService {
    port: SettingsPort,
    _watch: Option<ConfigWatch>,
}

impl SettingsService {
    /// Запустить службу на `runtime`: первый снимок по файлу каталога `config_dir` готов до
    /// возврата. Каталог служба не создаёт: его создаёт первая запись.
    pub async fn start(
        runtime: &Handle,
        config_dir: PathBuf,
        observe: bool,
    ) -> Result<Self, String> {
        let file = config_dir.join(SETTINGS_FILE);
        let (jobs, queue) = mpsc::unbounded_channel();
        // Постановку наблюдения старт не ждёт (см. службу keymap): правку между первым чтением и
        // постановкой не теряет перечитывание, которое поток наблюдения ставит сразу после неё.
        let watch = observe.then(|| {
            let jobs = jobs.downgrade();
            ConfigWatch::start(config_dir, SETTINGS_FILE, move || {
                jobs.upgrade()
                    .is_some_and(|jobs| jobs.send(Job::Reload(None)).is_ok())
            })
        });
        let first = {
            let file = file.clone();
            spawn_blocking(move || load(&Settings::new(), &file))
                .await
                .map_err(|error| format!("первое чтение настроек не выполнено: {error}"))?
        };
        let (publish, snapshots) = watch::channel(Arc::new(first));
        runtime.spawn(work(queue, publish, file));
        Ok(Self {
            port: SettingsPort { jobs, snapshots },
            _watch: watch,
        })
    }

    pub fn port(&self) -> SettingsPort {
        self.port.clone()
    }
}

/// Очередь службы: задания по одному. Соседние перечитывания получают одно общее чтение, каждое
/// изменение — своё чтение, правку и запись.
async fn work(
    mut queue: mpsc::UnboundedReceiver<Job>,
    publish: watch::Sender<Arc<Settings>>,
    file: PathBuf,
) {
    let mut next = queue.recv().await;
    while let Some(job) = next.take() {
        match job {
            Job::Reload(reply) => {
                let mut replies: Vec<_> = reply.into_iter().collect();
                while let Ok(job) = queue.try_recv() {
                    match job {
                        Job::Reload(reply) => replies.extend(reply),
                        change @ Job::Change(..) => {
                            next = Some(change);
                            break;
                        }
                    }
                }
                let current = Arc::clone(&publish.borrow());
                let path = file.clone();
                // Паника чтения оставляет прежний снимок.
                if let Ok(settings) = spawn_blocking(move || load(&current, &path)).await {
                    publish_changed(&publish, settings);
                }
                let applied = Arc::clone(&publish.borrow());
                for reply in replies {
                    let _ = reply.send(Arc::clone(&applied));
                }
            }
            Job::Change(change, reply) => {
                let current = Arc::clone(&publish.borrow());
                let path = file.clone();
                let written = spawn_blocking(move || write(&current, &path, change)).await;
                let result = match written {
                    Ok(Ok(settings)) => {
                        publish_changed(&publish, settings);
                        Ok(Arc::clone(&publish.borrow()))
                    }
                    Ok(Err(refusal)) => Err(refusal),
                    Err(error) => Err(SettingsError::WriteFailed(format!(
                        "запись прервана: {error}"
                    ))),
                };
                let _ = reply.send(result);
            }
        }
        if next.is_none() {
            next = queue.recv().await;
        }
    }
}

/// Опубликовать снимок, если он отличается от действующего: эхо собственной записи от наблюдения
/// подписчиков не будит.
fn publish_changed(publish: &watch::Sender<Arc<Settings>>, settings: Settings) {
    publish.send_if_modified(|snapshot| {
        if **snapshot == settings {
            return false;
        }
        *snapshot = Arc::new(settings);
        true
    });
}

/// Что прочитано по пути файла конфигурации. Общее для служб настроек и keymap.
pub(crate) enum Read {
    Text(String),
    /// Файла нет: действуют значения по умолчанию без диагностики.
    Absent,
    /// Файл — ссылка в никуда или петля ссылок: значения по умолчанию с диагностикой, запись
    /// невозможна.
    BrokenLink(&'static str),
    /// Файл есть, но не прочитан: прежние настройки, перезаписи нет.
    Failed(String),
}

/// Путь, который читается и пишется (последняя цель ссылок), и то, что по нему прочитано.
pub(crate) fn read(file: &Path) -> (PathBuf, Read) {
    let chain = link_chain(file);
    let linked = chain.len() > 1;
    let target = chain.last().cloned().unwrap_or_else(|| file.to_owned());
    if linked && fs::symlink_metadata(&target).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return (target, Read::BrokenLink(LINK_LOOP));
    }
    let read = match fs::read_to_string(&target) {
        Ok(text) => Read::Text(text),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            if linked {
                Read::BrokenLink(DANGLING_LINK)
            } else {
                Read::Absent
            }
        }
        Err(error) => Read::Failed(error.to_string()),
    };
    (target, read)
}

/// Следующий снимок по файлу `file`: синхронное чтение и разбор, вызывается вне главного потока.
pub fn load(current: &Settings, file: &Path) -> Settings {
    match read(file).1 {
        Read::Text(text) => current.apply(Some(&text)),
        Read::Absent => current.apply(None),
        Read::BrokenLink(reason) => current.apply(None).rejected(reason),
        Read::Failed(reason) => current.rejected(reason),
    }
}

/// Записать изменение в файл: правка байтов, прочитанных прямо сейчас, временный файл в каталоге
/// цели, переименование на место. Правка, которая не меняет ни значений, ни находок файла, его не
/// трогает: снимок тогда — применённый файл как он есть. Решение принимает файл, а не снимок:
/// снимок держит прежнее значение при неверном в файле и отстаёт от внешней правки.
fn write(current: &Settings, file: &Path, change: Change) -> Result<Settings, SettingsError> {
    let (key, value) = match change {
        Change::Set(key, value) => (key, value),
        Change::CycleTheme => (
            Key::AppearanceTheme,
            Value::Theme(next_theme(current.theme())),
        ),
    };
    if !key.accepts(value) {
        return Err(SettingsError::InvalidArgument(
            EditError::WrongKind { key, value }.to_string(),
        ));
    }
    let (target, read) = read(file);
    let text = match read {
        Read::Text(text) => Some(text),
        Read::Absent => None,
        Read::BrokenLink(reason) => return Err(SettingsError::WriteFailed(reason.to_owned())),
        Read::Failed(reason) => {
            return Err(SettingsError::Unreadable(format!(
                "файл не прочитан: {reason}"
            )));
        }
    };
    let edited =
        shellio_settings::edit(text.as_deref(), key, value).map_err(|error| match error {
            EditError::Unreadable { .. } => {
                SettingsError::Unreadable(format!("файл не прочитан: {error}"))
            }
            EditError::WrongKind { .. } => SettingsError::InvalidArgument(error.to_string()),
            EditError::Conflict { .. } => SettingsError::WriteFailed(error.to_string()),
        })?;
    let fresh = Settings::new();
    if fresh
        .apply(text.as_deref())
        .same_effect(&fresh.apply(Some(&edited)))
    {
        return Ok(current.apply(text.as_deref()));
    }
    replace(&target, text.is_some(), &edited)
        .map_err(|error| SettingsError::WriteFailed(error.to_string()))?;
    Ok(current.apply(Some(&edited)))
}

/// Положить `text` на место `target` через временный файл в том же каталоге. Новый файл получает
/// права `0600`, а его каталог, если его нет, — `0700`; прежний файл сохраняет свои права.
pub(crate) fn replace(target: &Path, existed: bool, text: &str) -> io::Result<()> {
    let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else {
        return Err(io::Error::other("у файла нет каталога"));
    };
    let mode = if existed {
        fs::metadata(target)?.permissions().mode() & 0o7777
    } else {
        DirBuilder::new()
            .recursive(true)
            .mode(DIR_MODE)
            .create(dir)?;
        FILE_MODE
    };
    let temp = dir.join(format!(
        ".{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id()
    ));
    // Остаток прерванной записи того же процесса.
    let _ = fs::remove_file(&temp);
    let written = (|| {
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(FILE_MODE)
            .open(&temp)?;
        out.write_all(text.as_bytes())?;
        out.sync_all()?;
        drop(out);
        if mode != FILE_MODE {
            fs::set_permissions(&temp, fs::Permissions::from_mode(mode))?;
        }
        fs::rename(&temp, target)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}

#[cfg(test)]
mod tests {
    use shellio_settings::{DiagnosticKind, Source};
    use shellio_store::Profile;
    use tempfile::TempDir;

    use super::*;

    struct Fixture {
        dir: TempDir,
        profile: Profile,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let profile = Profile::isolated(dir.path().canonicalize().unwrap().join("state"));
            Self { dir, profile }
        }

        fn config_dir(&self) -> &Path {
            self.profile.config_dir()
        }

        fn file(&self) -> PathBuf {
            self.config_dir().join(SETTINGS_FILE)
        }

        fn write(&self, text: &str) {
            fs::create_dir_all(self.config_dir()).unwrap();
            fs::write(self.file(), text).unwrap();
        }

        fn text(&self) -> String {
            fs::read_to_string(self.file()).unwrap()
        }

        async fn service(&self) -> SettingsService {
            SettingsService::start(&Handle::current(), self.config_dir().to_owned(), false)
                .await
                .unwrap()
        }
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    /// Имена файлов каталога, кроме `keep`: остатки временных файлов записи.
    fn strays(dir: &Path, keep: &[&str]) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| !keep.contains(&name.as_str()))
            .collect()
    }

    fn dark() -> Value {
        Value::Theme(Theme::Dark)
    }

    #[test]
    fn theme_cycle_follows_the_title_button() {
        assert_eq!(next_theme(Theme::System), Theme::Light);
        assert_eq!(next_theme(Theme::Light), Theme::Dark);
        assert_eq!(next_theme(Theme::Dark), Theme::System);
    }

    #[test]
    fn refusal_codes_and_status_message() {
        let refusals = [
            (SettingsError::Unreadable("x".into()), "settings_unreadable"),
            (
                SettingsError::WriteFailed("x".into()),
                "settings_write_failed",
            ),
            (
                SettingsError::InvalidArgument("x".into()),
                "invalid_argument",
            ),
            (SettingsError::Unavailable, "unavailable"),
        ];
        for (refusal, code) in refusals {
            assert_eq!(refusal.code(), code);
        }
        assert_eq!(
            SettingsError::WriteFailed("нет места".into()).message(),
            "settings.toml не записан: нет места"
        );
    }

    #[tokio::test]
    async fn start_without_file_and_directory_gives_defaults() {
        let fixture = Fixture::new();
        let service = fixture.service().await;
        let settings = service.port().current();
        assert_eq!(*settings, Settings::new());
        assert_eq!(settings.version(), 1);
        assert!(settings.diagnostics().is_empty());
        assert!(!fixture.config_dir().exists(), "служба каталог не создаёт");

        // Каталог есть, файла нет: то же.
        fs::create_dir_all(fixture.config_dir()).unwrap();
        let again = service.port().reload().await;
        assert!(Arc::ptr_eq(&again, &settings));
    }

    #[tokio::test]
    async fn start_applies_the_file_and_reload_follows_an_edit() {
        let fixture = Fixture::new();
        fixture.write("[appearance]\ntheme = \"dark\"\n");
        let service = fixture.service().await;
        let port = service.port();
        let first = port.current();
        assert_eq!(first.theme(), Theme::Dark);
        assert_eq!(first.source(Key::AppearanceTheme), Source::File);
        assert_eq!(first.version(), 2);

        let mut seen = port.subscribe();
        fixture.write("[appearance]\ntheme = \"light\"\n[workspaces]\ncross_attention = true\n");
        let applied = port.reload().await;
        assert_eq!(applied.theme(), Theme::Light);
        assert!(applied.cross_attention());
        assert_eq!(applied.version(), 3);
        assert!(seen.has_changed().unwrap());
        assert_eq!(*seen.borrow_and_update(), applied);

        // Тот же файл: снимок прежний, подписчики не будятся.
        let again = port.reload().await;
        assert!(Arc::ptr_eq(&again, &applied));
        assert!(!seen.has_changed().unwrap());

        // Нечитаемый TOML: значения и версия прежние, диагностика новая.
        fixture.write("[appearance\n");
        let broken = port.reload().await;
        assert_eq!(broken.theme(), Theme::Light);
        assert_eq!(broken.version(), applied.version());
        assert_eq!(broken.diagnostics()[0].kind, DiagnosticKind::Unreadable);
    }

    #[tokio::test]
    async fn write_creates_the_directory_and_the_file_with_private_rights() {
        let fixture = Fixture::new();
        let service = fixture.service().await;
        let port = service.port();
        let mut seen = port.subscribe();

        let applied = port.set(Key::AppearanceTheme, dark()).await.unwrap();
        assert_eq!(applied.theme(), Theme::Dark);
        assert_eq!(applied.source(Key::AppearanceTheme), Source::File);
        assert_eq!(applied.version(), 2);
        assert!(Arc::ptr_eq(&port.current(), &applied));
        assert!(seen.has_changed().unwrap());

        assert_eq!(mode(fixture.config_dir()), 0o700);
        assert_eq!(mode(&fixture.file()), 0o600);
        assert_eq!(fixture.text(), "[appearance]\ntheme = \"dark\"\n");
        assert!(strays(fixture.config_dir(), &[SETTINGS_FILE]).is_empty());

        // Файл после записи читается в тот же снимок: эхо наблюдения ничего не публикует.
        seen.borrow_and_update();
        let reread = port.reload().await;
        assert!(Arc::ptr_eq(&reread, &applied));
        assert!(!seen.has_changed().unwrap());
    }

    #[tokio::test]
    async fn write_keeps_the_rest_of_the_file_and_its_rights() {
        let fixture = Fixture::new();
        let text = "# мой файл\n[workspaces]\ncross_attention = false # тихо\n\n[extra]\nx = 1\n";
        fixture.write(text);
        fs::set_permissions(fixture.file(), fs::Permissions::from_mode(0o640)).unwrap();
        let service = fixture.service().await;

        let applied = service
            .port()
            .set(Key::WorkspacesCrossAttention, Value::Bool(true))
            .await
            .unwrap();
        assert!(applied.cross_attention());
        assert_eq!(fixture.text(), text.replace("= false #", "= true #"));
        assert_eq!(mode(&fixture.file()), 0o640);
    }

    #[tokio::test]
    async fn write_of_the_effective_value_leaves_the_file_and_subscribers() {
        let fixture = Fixture::new();
        let service = fixture.service().await;
        let port = service.port();
        let mut seen = port.subscribe();
        seen.borrow_and_update();

        // Значение по умолчанию: файл не создаётся.
        let same = port
            .set(Key::AppearanceTheme, Value::Theme(Theme::System))
            .await
            .unwrap();
        assert_eq!(same.version(), 1);
        assert!(!fixture.config_dir().exists());
        assert!(!seen.has_changed().unwrap());

        // Значение из файла: байты прежние.
        let text = "[appearance]\ntheme = 'dark'   # мой выбор\n";
        fixture.write(text);
        port.reload().await;
        seen.borrow_and_update();
        port.set(Key::AppearanceTheme, dark()).await.unwrap();
        assert_eq!(fixture.text(), text);
        assert!(!seen.has_changed().unwrap());
    }

    #[tokio::test]
    async fn write_goes_to_the_link_target_and_keeps_the_link() {
        let fixture = Fixture::new();
        let elsewhere = fixture.dir.path().canonicalize().unwrap().join("dotfiles");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::create_dir_all(fixture.config_dir()).unwrap();
        let real = elsewhere.join("shellio.toml");
        fs::write(&real, "[appearance]\ntheme = \"light\"\n").unwrap();
        std::os::unix::fs::symlink("../../dotfiles/shellio.toml", fixture.file()).unwrap();

        let service = fixture.service().await;
        let port = service.port();
        assert_eq!(port.current().theme(), Theme::Light);

        let applied = port.set(Key::AppearanceTheme, dark()).await.unwrap();
        assert_eq!(applied.theme(), Theme::Dark);
        assert_eq!(
            fs::read_to_string(&real).unwrap(),
            "[appearance]\ntheme = \"dark\"\n"
        );
        let link = fs::symlink_metadata(fixture.file()).unwrap();
        assert!(link.file_type().is_symlink(), "ссылка осталась ссылкой");
        assert!(strays(&elsewhere, &["shellio.toml"]).is_empty());
        assert!(strays(fixture.config_dir(), &[SETTINGS_FILE]).is_empty());
    }

    #[tokio::test]
    async fn unreadable_file_is_not_overwritten() {
        let fixture = Fixture::new();
        fixture.write("[appearance]\ntheme = \"light\"\n");
        let service = fixture.service().await;
        let port = service.port();
        let broken = "[appearance\ntheme = \"light\"\n";
        fixture.write(broken);
        let before = port.reload().await;
        assert_eq!(before.theme(), Theme::Light);

        let refusal = port.set(Key::AppearanceTheme, dark()).await.unwrap_err();
        assert_eq!(refusal.code(), "settings_unreadable");
        assert!(
            refusal
                .message()
                .starts_with("settings.toml не записан: файл не прочитан: ")
        );
        assert_eq!(fixture.text(), broken);
        assert!(Arc::ptr_eq(&port.current(), &before));

        // Удержанное значение получает тот же отказ, что и любое другое.
        let refusal = port
            .set(Key::AppearanceTheme, Value::Theme(Theme::Light))
            .await
            .unwrap_err();
        assert_eq!(refusal.code(), "settings_unreadable");
        assert_eq!(fixture.text(), broken);

        // Не текст: тот же отказ.
        fs::write(fixture.file(), [0xff, 0xfe, 0x00]).unwrap();
        let refusal = port.change(Change::CycleTheme).await.unwrap_err();
        assert_eq!(refusal.code(), "settings_unreadable");
        assert_eq!(fs::read(fixture.file()).unwrap(), [0xff, 0xfe, 0x00]);
    }

    #[tokio::test]
    async fn write_of_the_held_value_replaces_a_bad_value_in_the_file() {
        let fixture = Fixture::new();
        fixture.write("[appearance]\ntheme = \"dark\"\n");
        let service = fixture.service().await;
        let port = service.port();
        fixture.write("[appearance]\ntheme = \"drak\"   # опечатка\n");
        let held = port.reload().await;
        assert_eq!(held.theme(), Theme::Dark);
        assert_eq!(held.diagnostics()[0].kind, DiagnosticKind::BadValue);

        let applied = port.set(Key::AppearanceTheme, dark()).await.unwrap();
        assert_eq!(
            fixture.text(),
            "[appearance]\ntheme = \"dark\"   # опечатка\n"
        );
        assert_eq!(applied.theme(), Theme::Dark);
        assert!(applied.diagnostics().is_empty());
        assert_eq!(load(&Settings::new(), &fixture.file()).theme(), Theme::Dark);

        // Неверное значение и выбор умолчания: строка тоже исправляется.
        fixture.write("[appearance]\ntheme = \"drak\"\n");
        port.reload().await;
        let applied = port
            .set(Key::AppearanceTheme, Value::Theme(Theme::System))
            .await
            .unwrap();
        assert_eq!(fixture.text(), "[appearance]\ntheme = \"system\"\n");
        assert!(applied.diagnostics().is_empty());
    }

    #[tokio::test]
    async fn write_follows_the_file_ahead_of_a_pending_reload() {
        let fixture = Fixture::new();
        fixture.write("[appearance]\ntheme = \"dark\"\n");
        let service = fixture.service().await;
        let port = service.port();
        // Внешняя правка, перечитывание которой ещё не пришло: снимок отстаёт от файла.
        fixture.write("[appearance]\ntheme = \"light\"\n");
        assert_eq!(port.current().theme(), Theme::Dark);

        let applied = port.set(Key::AppearanceTheme, dark()).await.unwrap();
        assert_eq!(fixture.text(), "[appearance]\ntheme = \"dark\"\n");
        assert_eq!(applied.theme(), Theme::Dark);

        // Файл уже держит выбор, а снимок — нет: файл не трогается, снимок догоняет файл.
        fixture.write("[appearance]\ntheme = \"light\"\n");
        let applied = port
            .set(Key::AppearanceTheme, Value::Theme(Theme::Light))
            .await
            .unwrap();
        assert_eq!(fixture.text(), "[appearance]\ntheme = \"light\"\n");
        assert_eq!(applied.theme(), Theme::Light);
    }

    #[tokio::test]
    async fn dangling_link_reads_as_no_file_and_refuses_the_write() {
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.config_dir()).unwrap();
        let missing = fixture
            .dir
            .path()
            .canonicalize()
            .unwrap()
            .join("gone/shellio.toml");
        std::os::unix::fs::symlink(&missing, fixture.file()).unwrap();

        let service = fixture.service().await;
        let port = service.port();
        let settings = port.current();
        assert_eq!(settings.theme(), Theme::System);
        let [diagnostic] = settings.diagnostics() else {
            panic!("одна находка: {:?}", settings.diagnostics());
        };
        assert_eq!(diagnostic.kind, DiagnosticKind::Unreadable);
        assert_eq!(diagnostic.reason, DANGLING_LINK);

        let refusal = port.set(Key::AppearanceTheme, dark()).await.unwrap_err();
        assert_eq!(refusal, SettingsError::WriteFailed(DANGLING_LINK.into()));
        assert!(!missing.exists(), "файл по ссылке не создан");
        assert!(!missing.parent().unwrap().exists());
        let link = fs::symlink_metadata(fixture.file()).unwrap();
        assert!(link.file_type().is_symlink());
        assert!(Arc::ptr_eq(&port.current(), &settings));

        // Петля ссылок: то же.
        fs::remove_file(fixture.file()).unwrap();
        std::os::unix::fs::symlink(SETTINGS_FILE, fixture.file()).unwrap();
        let looped = port.reload().await;
        assert_eq!(looped.diagnostics()[0].reason, LINK_LOOP);
        let refusal = port.set(Key::AppearanceTheme, dark()).await.unwrap_err();
        assert_eq!(refusal, SettingsError::WriteFailed(LINK_LOOP.into()));
    }

    #[tokio::test]
    async fn write_error_leaves_settings_unchanged() {
        let fixture = Fixture::new();
        // Часть пути каталога конфигурации — обычный файл.
        fs::write(fixture.profile.state_dir(), "не каталог").unwrap();
        let service = fixture.service().await;
        let port = service.port();
        let before = port.current();
        assert!(before.diagnostics().is_empty(), "чтение — как нет файла");

        let refusal = port.set(Key::AppearanceTheme, dark()).await.unwrap_err();
        assert_eq!(refusal.code(), "settings_write_failed");
        assert!(Arc::ptr_eq(&port.current(), &before));
        assert_eq!(
            fs::read_to_string(fixture.profile.state_dir()).unwrap(),
            "не каталог"
        );
    }

    #[tokio::test]
    async fn wrong_kind_is_an_invalid_argument() {
        let fixture = Fixture::new();
        let service = fixture.service().await;
        let refusal = service
            .port()
            .set(Key::AppearanceTheme, Value::Bool(true))
            .await
            .unwrap_err();
        assert_eq!(refusal.code(), "invalid_argument");
        assert!(!fixture.config_dir().exists());
    }

    #[tokio::test]
    async fn two_changes_in_a_row_both_reach_the_file() {
        let fixture = Fixture::new();
        let service = fixture.service().await;
        let port = service.port();
        let (theme, attention) = tokio::join!(
            port.set(Key::AppearanceTheme, dark()),
            port.set(Key::WorkspacesCrossAttention, Value::Bool(true)),
        );
        theme.unwrap();
        let last = attention.unwrap();
        assert_eq!(last.theme(), Theme::Dark);
        assert!(last.cross_attention());
        assert_eq!(last.version(), 3);
        assert_eq!(
            fixture.text(),
            "[appearance]\ntheme = \"dark\"\n\n[workspaces]\ncross_attention = true\n"
        );
        assert_eq!(*port.reload().await, *last);
    }

    #[tokio::test]
    async fn theme_cycle_counts_from_the_last_accepted_value() {
        let fixture = Fixture::new();
        let service = fixture.service().await;
        let port = service.port();
        let (first, second) = tokio::join!(
            port.change(Change::CycleTheme),
            port.change(Change::CycleTheme)
        );
        assert_eq!(first.unwrap().theme(), Theme::Light);
        assert_eq!(second.unwrap().theme(), Theme::Dark);
        assert_eq!(fixture.text(), "[appearance]\ntheme = \"dark\"\n");

        // Правка руками: цикл идёт от значения файла после перечитывания.
        fixture.write("[appearance]\ntheme = \"light\"\n");
        port.reload().await;
        let next = port.change(Change::CycleTheme).await.unwrap();
        assert_eq!(next.theme(), Theme::Dark);
    }

    #[tokio::test]
    async fn stopped_service_answers_unavailable() {
        let fixture = Fixture::new();
        let (jobs, queue) = mpsc::unbounded_channel();
        drop(queue);
        let (_publish, snapshots) = watch::channel(Arc::new(Settings::new()));
        let port = SettingsPort { jobs, snapshots };
        assert_eq!(
            port.set(Key::AppearanceTheme, dark()).await,
            Err(SettingsError::Unavailable)
        );
        assert_eq!(*port.reload().await, Settings::new());
        assert!(!fixture.config_dir().exists());
    }
}
