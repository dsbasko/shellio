//! Служба keymap владельца (ADR-0007 и ADR-0018, «Уточнено в P1.6 (планирование)»): единственный
//! владелец действующей таблицы клавиш.
//!
//! Наблюдение за каталогом конфигурации ([`crate::config_watch`]), `keymap.reload` и запись
//! редактора клавиш (ADR-0018, «Уточнено в P1.8 (планирование): редактор клавиш») идут одной
//! очередью, поэтому чтения и записи не пересекаются. Файл читается, правится и пишется вне главного
//! потока, служба публикует целый неизменяемый снимок через `watch`. Доменную ревизию таблица не
//! трогает.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use shellio_control::{
    KeymapConflict, KeymapDiagnostic, KeymapEdit, KeymapEffects, KeymapRefusal, KeymapReplace,
    KeymapRow, KeymapSource, KeymapView, KeymapWrite,
};
use shellio_keymap::{
    ActionError, Binding, Change as KeyChange, Context, Diagnostic, Edit, EditError, Effects,
    KeyDefault, Keymap, PanelKeys, Refusal, Replace, Sequence, SequenceError, Source as KeySource,
    Target,
};
use shellio_plugin_api::Registry;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::spawn_blocking;

use crate::config_watch::ConfigWatch;
use crate::settings_service::{Read, read as read_config, replace};

/// Имя файла в каталоге конфигурации профиля.
pub const KEYMAP_FILE: &str = "keymap.toml";

/// Снимок службы: скомпилированная таблица и её представление для управляющего API.
#[derive(Clone, Debug, PartialEq)]
pub struct KeymapSnapshot {
    pub keymap: Keymap,
    pub view: KeymapView,
}

impl KeymapSnapshot {
    pub(crate) fn of(keymap: Keymap) -> Self {
        let view = view_of(&keymap);
        Self { keymap, view }
    }
}

impl AsRef<KeymapView> for KeymapSnapshot {
    fn as_ref(&self) -> &KeymapView {
        &self.view
    }
}

fn diagnostic_view(diagnostic: &Diagnostic) -> KeymapDiagnostic {
    let kind = serde_json::to_value(diagnostic.kind)
        .ok()
        .and_then(|kind| kind.as_str().map(str::to_owned))
        .unwrap_or_default();
    KeymapDiagnostic {
        line: diagnostic.line,
        kind,
        reason: diagnostic.reason.clone(),
        message: diagnostic.message(),
    }
}

const fn source_view(source: KeySource) -> KeymapSource {
    match source {
        KeySource::Default => KeymapSource::Default,
        KeySource::File => KeymapSource::File,
    }
}

fn row_of(binding: &Binding) -> KeymapRow {
    KeymapRow {
        context: binding.context.to_string(),
        sequence: binding.sequence.to_string(),
        action: binding.action.clone(),
        args: binding.args.clone(),
        source: source_view(binding.source),
    }
}

fn view_of(keymap: &Keymap) -> KeymapView {
    KeymapView {
        version: keymap.version(),
        leader: keymap.leader().to_string(),
        bindings: keymap.bindings().iter().map(row_of).collect(),
        diagnostics: keymap.diagnostics().iter().map(diagnostic_view).collect(),
    }
}

/// Какие `args` принимает действие хоста.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HostArgs {
    None,
    /// Необязательная ось деления: `{axis: "row" | "stack"}`.
    SplitAxis,
    /// Обязательный номер вкладки с единицы: `{index}`.
    TabIndex,
    /// Необязательный текст фильтра: `{text}`.
    FilterText,
    /// Обязательная цель: `{panel}`.
    PanelTarget,
    /// Действие каталога: необязательные `args` — поля одноимённой команды ядра без `cmd`.
    Command,
    /// Обязательный номер воркспейса с единицы: `{index}`.
    WorkspaceIndex,
    /// Обязательное изменение настроек: `{key, value}`.
    Settings,
    /// Обязательное изменение привязок цели: тело `keymap.bind` или `keymap.unbind`.
    KeymapEdit,
    /// Обязательная цель записи сочетания: тело `keymap.record`.
    KeymapRecord,
}

/// Действия хоста с именем keymap (ADR-0007 и ADR-0010, «Уточнено в P1.6 (планирование)» и
/// «Уточнено в P1.7 (планирование)»). Имена `panel.open.<plugin>` строятся по реестру.
const HOST_ACTIONS: [(&str, HostArgs); 87] = [
    ("app.quit", HostArgs::None),
    ("cmdline.open", HostArgs::None),
    ("folder.open", HostArgs::Command),
    ("hints.open", HostArgs::None),
    ("history.back", HostArgs::None),
    ("history.forward", HostArgs::None),
    ("keymap.bind", HostArgs::KeymapEdit),
    ("keymap.record", HostArgs::KeymapRecord),
    ("keymap.reload", HostArgs::None),
    ("keymap.unbind", HostArgs::KeymapEdit),
    ("layout.equal", HostArgs::None),
    ("layout.grow", HostArgs::None),
    ("layout.narrower", HostArgs::None),
    ("layout.only", HostArgs::None),
    ("layout.shrink", HostArgs::None),
    ("layout.split", HostArgs::SplitAxis),
    ("layout.toggle.bottom", HostArgs::None),
    ("layout.toggle.navigator", HostArgs::None),
    ("layout.toggle.plate", HostArgs::None),
    ("layout.toggle.right", HostArgs::None),
    ("layout.toggle.side", HostArgs::None),
    ("layout.wider", HostArgs::None),
    ("layout.zoom", HostArgs::None),
    ("list.activate", HostArgs::None),
    ("list.bottom", HostArgs::None),
    ("list.collapse", HostArgs::None),
    ("list.down", HostArgs::None),
    ("list.expand", HostArgs::None),
    ("list.page_down", HostArgs::None),
    ("list.page_up", HostArgs::None),
    ("list.top", HostArgs::None),
    ("list.up", HostArgs::None),
    ("mode.input", HostArgs::None),
    ("mode.navigation", HostArgs::None),
    ("mode.toggle", HostArgs::None),
    ("notifications.open", HostArgs::None),
    ("palette.open", HostArgs::None),
    ("panel.close", HostArgs::None),
    ("panel.filter", HostArgs::FilterText),
    ("panel.focus.down", HostArgs::None),
    ("panel.focus.left", HostArgs::None),
    ("panel.focus.right", HostArgs::None),
    ("panel.focus.up", HostArgs::None),
    ("panel.move.down", HostArgs::None),
    ("panel.move.left", HostArgs::None),
    ("panel.move.right", HostArgs::None),
    ("panel.move.up", HostArgs::None),
    ("panel.move_part.next", HostArgs::None),
    ("panel.move_part.prev", HostArgs::None),
    ("panel.select", HostArgs::PanelTarget),
    ("project.add", HostArgs::Command),
    ("project.add_form", HostArgs::None),
    ("project.forget", HostArgs::Command),
    ("project.hide", HostArgs::Command),
    ("project.move", HostArgs::Command),
    ("project.open", HostArgs::Command),
    ("project.order", HostArgs::Command),
    ("project.picker", HostArgs::None),
    ("project.remove", HostArgs::Command),
    ("project.rename", HostArgs::Command),
    ("project.restore", HostArgs::Command),
    ("project.scan", HostArgs::Command),
    ("project.show", HostArgs::Command),
    ("projects.manage", HostArgs::None),
    ("settings.reload", HostArgs::None),
    ("settings.set", HostArgs::Settings),
    ("tab.next", HostArgs::None),
    ("tab.prev", HostArgs::None),
    ("tab.select", HostArgs::TabIndex),
    ("ui.appearance.cycle", HostArgs::None),
    ("ui.appearance.dark", HostArgs::None),
    ("ui.appearance.light", HostArgs::None),
    ("ui.appearance.system", HostArgs::None),
    ("window.close", HostArgs::None),
    ("window.focus_workspace", HostArgs::Command),
    ("workbench.create", HostArgs::Command),
    ("workbench.new", HostArgs::None),
    ("workbench.open", HostArgs::Command),
    ("workbench.rename", HostArgs::Command),
    ("workbench.switcher", HostArgs::None),
    ("workspace.create", HostArgs::Command),
    ("workspace.delete", HostArgs::Command),
    ("workspace.focus.index", HostArgs::WorkspaceIndex),
    ("workspace.order", HostArgs::Command),
    ("workspace.popover", HostArgs::None),
    ("workspace.rename", HostArgs::Command),
    ("workspace.restore", HostArgs::Command),
];

const PANEL_OPEN: &str = "panel.open.";

/// Имена действий хоста: по ним тест перевода действий проверяет, что у каждого есть исполнение.
#[cfg(test)]
pub(crate) fn host_action_names() -> impl Iterator<Item = &'static str> {
    HOST_ACTIONS.iter().map(|(name, _)| *name)
}

fn only_keys(args: &Value, allowed: &[&str]) -> Result<(), String> {
    let Some(object) = args.as_object() else {
        return Err("аргументы — таблица".to_owned());
    };
    match object.keys().find(|key| !allowed.contains(&key.as_str())) {
        Some(extra) => Err(format!("лишнее поле «{extra}»")),
        None => Ok(()),
    }
}

fn host_args(name: &str, rule: HostArgs, args: Option<&Value>) -> Result<(), String> {
    match (rule, args) {
        (HostArgs::None | HostArgs::SplitAxis | HostArgs::FilterText | HostArgs::Command, None) => {
            Ok(())
        }
        (HostArgs::Command, Some(args)) => {
            crate::key_actions::catalog_command(name, args).map(drop)
        }
        (HostArgs::WorkspaceIndex, args) => {
            let args = args.ok_or_else(|| "нужен index".to_owned())?;
            only_keys(args, &["index"])?;
            crate::key_actions::workspace_index(args.get("index")).map(drop)
        }
        (HostArgs::None, Some(_)) => Err("действие не принимает аргументы".to_owned()),
        (HostArgs::SplitAxis, Some(args)) => {
            only_keys(args, &["axis"])?;
            match args.get("axis").and_then(Value::as_str) {
                Some("row" | "stack") => Ok(()),
                _ => Err("axis — row или stack".to_owned()),
            }
        }
        (HostArgs::FilterText, Some(args)) => {
            only_keys(args, &["text"])?;
            match args.get("text") {
                None | Some(Value::String(_)) => Ok(()),
                Some(_) => Err("text — строка".to_owned()),
            }
        }
        (HostArgs::TabIndex, args) => {
            let args = args.ok_or_else(|| "нужен index".to_owned())?;
            only_keys(args, &["index"])?;
            match args.get("index").and_then(Value::as_u64) {
                Some(index) if index >= 1 => Ok(()),
                _ => Err("index — номер вкладки с единицы".to_owned()),
            }
        }
        (HostArgs::Settings, args) => crate::key_actions::settings_set(args).map(drop),
        (HostArgs::KeymapEdit, args) => crate::key_actions::keymap_edit(name, args).map(drop),
        (HostArgs::KeymapRecord, args) => crate::key_actions::keymap_record(args).map(drop),
        (HostArgs::PanelTarget, args) => {
            let args = args.ok_or_else(|| "нужен panel".to_owned())?;
            only_keys(args, &["panel"])?;
            match args.get("panel") {
                Some(Value::String(_)) => Ok(()),
                _ => Err("panel — id панели".to_owned()),
            }
        }
    }
}

/// Что служба знает о действиях: реестр плагинов с их действиями и клавишами по умолчанию.
#[derive(Clone, Debug)]
pub struct Actions {
    registry: Arc<Registry>,
    panels: Vec<PanelKeys>,
}

impl Actions {
    pub fn of(registry: Arc<Registry>) -> Self {
        let panels = registry
            .iter()
            .map(|plugin| PanelKeys {
                plugin: plugin.id().as_str().to_owned(),
                list_keys: plugin.manifest().list_keys,
                defaults: plugin
                    .manifest()
                    .keymap
                    .iter()
                    .map(|key| KeyDefault {
                        sequence: key.key.to_owned(),
                        action: key.action.to_owned(),
                    })
                    .collect(),
            })
            .collect();
        Self { registry, panels }
    }

    pub fn panels(&self) -> &[PanelKeys] {
        &self.panels
    }

    /// Проверка строки файла: имя действия и `args` по командам хоста и реестру. `args` действия
    /// плагина разбирает его модель по правилам команды, без данных панели. Строка без `args`
    /// проверяется только по имени: аргументы клавише даёт вид панели.
    pub fn check(&self, action: &str, args: Option<&Value>) -> Result<(), ActionError> {
        if let Some((_, rule)) = HOST_ACTIONS.iter().find(|(name, _)| *name == action) {
            return host_args(action, *rule, args).map_err(ActionError::Args);
        }
        if let Some(plugin) = action.strip_prefix(PANEL_OPEN) {
            if !self
                .registry
                .iter()
                .any(|known| known.id().as_str() == plugin)
            {
                return Err(ActionError::Unknown);
            }
            return host_args(action, HostArgs::None, args).map_err(ActionError::Args);
        }
        let owner = self
            .registry
            .iter()
            .find(|plugin| plugin.manifest().has_command(action))
            .ok_or(ActionError::Unknown)?;
        match args {
            None => Ok(()),
            Some(args) => owner
                .model()
                .parse_command(action, Some(args.clone()))
                .map_err(|refusal| ActionError::Args(refusal.message)),
        }
    }

    /// Входит ли цель в общую таблицу целей ([`crate::targets`]): строка действия хоста с теми же
    /// `args` или открытие панели плагина реестра без `args`.
    pub fn editable(&self, action: &str, args: Option<&Value>) -> bool {
        crate::targets::find(&self.registry, action, args).is_some()
    }
}

/// Содержимое `keymap.toml`: текст, отсутствие файла или причина, по которой он не прочитан.
fn read(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        // Каталога конфигурации ещё нет: то же, что нет файла.
        Err(error) if error.kind() == io::ErrorKind::NotADirectory => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

/// Следующая таблица по файлу `path`: синхронное чтение и разбор, вызывается вне главного потока.
pub fn load(current: &Keymap, path: &Path, actions: &Actions) -> Result<Keymap, String> {
    let file = match read(path) {
        Ok(file) => file,
        Err(reason) => return Ok(current.rejected(reason)),
    };
    let check = |_: &Context, action: &str, args: Option<&Value>| actions.check(action, args);
    current
        .apply(file.as_deref(), actions.panels(), &check)
        .map_err(|error| error.to_string())
}

/// Изменение привязок цели редактором. Последовательность — текст в записи `query.keymap`:
/// `<leader>` раскрывается лидером файла, прочитанного в очереди прямо перед записью.
#[derive(Clone, Debug, PartialEq)]
pub enum KeymapChange {
    Bind {
        target: Target,
        sequence: String,
        replace: Replace,
    },
    Unbind {
        target: Target,
    },
}

impl KeymapChange {
    /// Изменение по запросу `keymap.bind` или `keymap.unbind` и по `args` одноимённых действий.
    pub fn of(edit: KeymapEdit) -> Self {
        match edit {
            KeymapEdit::Bind(bind) => Self::Bind {
                target: Target::new(bind.action, bind.args),
                sequence: bind.sequence,
                replace: match bind.replace {
                    KeymapReplace::No => Replace::No,
                    KeymapReplace::Current => Replace::Current,
                    KeymapReplace::Base(base) => Replace::Base(base),
                },
            },
            KeymapEdit::Unbind(unbind) => Self::Unbind {
                target: Target::new(unbind.action, unbind.args),
            },
        }
    }
}

/// Набор эффектов правки для управляющего API, с отпечатком.
pub fn effects_view(effects: &Effects) -> KeymapEffects {
    KeymapEffects {
        action: effects.target.action.clone(),
        args: effects.target.args.clone(),
        write: effects.write.as_ref().map(|write| KeymapWrite {
            context: write.context.to_string(),
            sequence: write.sequence.to_string(),
        }),
        replaced: effects.replaced.iter().map(row_of).collect(),
        conflicts: effects
            .conflicts
            .iter()
            .map(|conflict| {
                let row = row_of(&conflict.binding);
                KeymapConflict {
                    context: row.context,
                    sequence: row.sequence,
                    action: row.action,
                    args: row.args,
                    source: row.source,
                    own: conflict.own,
                }
            })
            .collect(),
        fingerprint: effects.fingerprint(),
    }
}

/// Запись прошла: набор эффектов и снимок после публикации.
#[derive(Clone, Debug, PartialEq)]
pub struct Written {
    pub effects: Effects,
    pub snapshot: Arc<KeymapSnapshot>,
}

/// Отказ записи `keymap.toml`. Файл и таблица при отказе прежние.
#[derive(Clone, Debug, PartialEq)]
pub enum KeymapEditError {
    /// Проверки записи или снятия.
    Refused(Refusal),
    /// Запись без замены пересекается с действующими привязками: набор для подтверждения.
    Conflict(Box<Effects>),
    /// Отпечаток подтверждения не совпал с набором по файлу на момент записи: новый набор.
    Stale(Box<Effects>),
    /// Файл не прочитан или не разобран: нечитаемый файл не перезаписывается.
    Unreadable(String),
    /// Ошибка ввода-вывода, ссылка в никуда или путь, часть которого — не каталог.
    WriteFailed(String),
    /// Текст после правки не выполняет постусловий.
    EditFailed(String),
    /// Цель вне таблицы редактора или неразборная последовательность.
    InvalidArgument(String),
    /// Служба остановлена.
    Unavailable,
}

impl KeymapEditError {
    /// Код отказа управляющего API.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused(Refusal::Empty) | Self::InvalidArgument(_) => "invalid_argument",
            Self::Refused(Refusal::TooLong(_)) => "keymap_too_long",
            Self::Refused(Refusal::System(_) | Refusal::ExitOverlap(_)) => "keymap_reserved",
            Self::Refused(Refusal::ExitChord | Refusal::ExitUnbind) => "keymap_exit_chord",
            Self::Refused(Refusal::PanelKey(_)) => "keymap_panel_overlap",
            Self::Refused(Refusal::Foreign(_)) => "keymap_foreign_binding",
            Self::Conflict(_) | Self::Stale(_) => "keymap_conflict",
            Self::Unreadable(_) => "keymap_unreadable",
            Self::WriteFailed(_) => "keymap_write_failed",
            Self::EditFailed(_) => "keymap_edit_failed",
            Self::Unavailable => "unavailable",
        }
    }

    /// Текст отказа. Путь к файлу в него не входит.
    pub fn message(&self) -> String {
        match self {
            Self::Refused(refusal) => refusal.message(),
            Self::Conflict(effects) | Self::Stale(effects) => {
                EditError::Conflict(effects.clone()).to_string()
            }
            Self::Unreadable(reason) | Self::WriteFailed(reason) | Self::EditFailed(reason) => {
                format!("{KEYMAP_FILE} не записан: {reason}")
            }
            Self::InvalidArgument(reason) => reason.clone(),
            Self::Unavailable => "служба keymap остановлена".to_owned(),
        }
    }

    /// Отказ для управляющего API: код по [`Self::code`], текст по [`Self::message`] и детали
    /// отказа — набор эффектов, привязка-препятствие, сочетание системы, число аккордов.
    pub fn refusal(&self) -> KeymapRefusal {
        let message = self.message();
        match self {
            Self::Refused(Refusal::Empty) | Self::InvalidArgument(_) => {
                KeymapRefusal::InvalidArgument(message)
            }
            Self::Refused(Refusal::TooLong(chords)) => KeymapRefusal::TooLong {
                message,
                chords: *chords,
            },
            Self::Refused(Refusal::System(chord)) => KeymapRefusal::Reserved {
                message,
                chord: Some(chord.to_string()),
                binding: None,
            },
            Self::Refused(Refusal::ExitOverlap(binding)) => KeymapRefusal::Reserved {
                message,
                chord: None,
                binding: Some(row_of(binding)),
            },
            Self::Refused(Refusal::ExitChord | Refusal::ExitUnbind) => {
                KeymapRefusal::ExitChord(message)
            }
            Self::Refused(Refusal::PanelKey(binding)) => KeymapRefusal::PanelOverlap {
                message,
                binding: row_of(binding),
            },
            Self::Refused(Refusal::Foreign(binding)) => KeymapRefusal::Foreign {
                message,
                binding: row_of(binding),
            },
            Self::Conflict(effects) | Self::Stale(effects) => KeymapRefusal::Conflict {
                message,
                effects: Box::new(effects_view(effects)),
                stale: matches!(self, Self::Stale(_)),
            },
            Self::Unreadable(_) => KeymapRefusal::Unreadable(message),
            Self::WriteFailed(_) => KeymapRefusal::WriteFailed(message),
            Self::EditFailed(_) => KeymapRefusal::EditFailed(message),
            Self::Unavailable => KeymapRefusal::Unavailable(message),
        }
    }
}

type EditReply = Result<Written, KeymapEditError>;

/// Задание очереди службы.
enum Job {
    /// Перечитать файл. Ответ получает таблицу после применения.
    Reload(Option<oneshot::Sender<Arc<KeymapSnapshot>>>),
    /// Записать изменение. Ответ — набор эффектов и снимок после публикации или отказ.
    Edit(KeymapChange, oneshot::Sender<EditReply>),
}

/// Порт службы для главного потока и для порта сервера управления
/// [`crate::owner::KeymapControl`].
#[derive(Clone, Debug)]
pub struct KeymapPort {
    jobs: mpsc::UnboundedSender<Job>,
    snapshots: watch::Receiver<Arc<KeymapSnapshot>>,
}

impl KeymapPort {
    /// Действующий снимок.
    pub fn current(&self) -> Arc<KeymapSnapshot> {
        Arc::clone(&self.snapshots.borrow())
    }

    /// Получатель снимков: текущий лежит в нём сразу.
    pub fn subscribe(&self) -> watch::Receiver<Arc<KeymapSnapshot>> {
        self.snapshots.clone()
    }

    /// Применить `keymap.toml` и вернуть снимок после применения.
    pub async fn apply_file(&self) -> Arc<KeymapSnapshot> {
        let (reply, applied) = oneshot::channel();
        if self.jobs.send(Job::Reload(Some(reply))).is_err() {
            return self.current();
        }
        match applied.await {
            Ok(snapshot) => snapshot,
            // Служба остановлена: действует последний снимок.
            Err(_) => self.current(),
        }
    }

    /// Применить `keymap.toml` задачей `runtime` и отдать `done` снимок после применения: вход
    /// главного потока, который ждать не вправе. `done` вызывается ровно один раз.
    pub fn apply_then(
        &self,
        runtime: &Handle,
        done: impl FnOnce(Arc<KeymapSnapshot>) + Send + 'static,
    ) {
        let port = self.clone();
        runtime.spawn(async move { done(port.apply_file().await) });
    }

    /// Изменить привязки цели в `keymap.toml` и вернуть набор эффектов и снимок после публикации.
    /// Без замены запись с конфликтами не идёт: отказ несёт набор и его отпечаток (метка
    /// предпросмотра), подтверждение с отпечатком пересчитывается по файлу на момент записи.
    pub async fn edit(&self, change: KeymapChange) -> EditReply {
        let (reply, done) = oneshot::channel();
        self.jobs
            .send(Job::Edit(change, reply))
            .map_err(|_| KeymapEditError::Unavailable)?;
        done.await.unwrap_or(Err(KeymapEditError::Unavailable))
    }
}

/// Служба keymap. Брошенная служба останавливает наблюдение; очередь живёт, пока жив порт.
#[derive(Debug)]
pub struct KeymapService {
    port: KeymapPort,
    _watch: Option<ConfigWatch>,
}

impl KeymapService {
    /// Запустить службу на `runtime`: первичный снимок по файлу каталога `config_dir` готов до
    /// возврата. Отказ — привязки по умолчанию не собираются: это ошибка манифеста плагина.
    pub async fn start(
        runtime: &Handle,
        config_dir: PathBuf,
        actions: Actions,
        observe: bool,
    ) -> Result<Self, String> {
        let path = config_dir.join(KEYMAP_FILE);
        let actions = Arc::new(actions);
        let (jobs, queue) = mpsc::unbounded_channel();
        // Постановку наблюдения старт не ждёт: регистрация FSEvents — запрос к fseventsd, под
        // нагрузкой он длится десятки секунд. Правку между первым чтением и постановкой не теряет
        // задание, которое поток наблюдения ставит в очередь сразу после постановки.
        let watch = observe.then(|| {
            let jobs = jobs.downgrade();
            ConfigWatch::start(config_dir, KEYMAP_FILE, move || {
                jobs.upgrade()
                    .is_some_and(|jobs| jobs.send(Job::Reload(None)).is_ok())
            })
        });
        let first = {
            let (path, actions) = (path.clone(), Arc::clone(&actions));
            spawn_blocking(move || {
                let defaults = Keymap::defaults(actions.panels()).map_err(|e| e.to_string())?;
                load(&defaults, &path, &actions)
            })
            .await
            .map_err(|error| format!("первый разбор keymap не выполнен: {error}"))??
        };
        let (publish, snapshots) = watch::channel(Arc::new(KeymapSnapshot::of(first)));
        runtime.spawn(work(queue, publish, path, actions));
        Ok(Self {
            port: KeymapPort { jobs, snapshots },
            _watch: watch,
        })
    }

    pub fn port(&self) -> KeymapPort {
        self.port.clone()
    }
}

/// Очередь службы: задания по одному. Соседние перечитывания получают один общий разбор, каждая
/// запись — своё чтение, правку и запись в порядке очереди.
async fn work(
    mut queue: mpsc::UnboundedReceiver<Job>,
    publish: watch::Sender<Arc<KeymapSnapshot>>,
    path: PathBuf,
    actions: Arc<Actions>,
) {
    let mut next = queue.recv().await;
    while let Some(job) = next.take() {
        match job {
            Job::Reload(reply) => {
                let mut replies: Vec<_> = reply.into_iter().collect();
                while let Ok(job) = queue.try_recv() {
                    match job {
                        Job::Reload(reply) => replies.extend(reply),
                        edit @ Job::Edit(..) => {
                            next = Some(edit);
                            break;
                        }
                    }
                }
                let current = Arc::clone(&publish.borrow());
                let (file, rules) = (path.clone(), Arc::clone(&actions));
                let loaded = spawn_blocking(move || load(&current.keymap, &file, &rules)).await;
                // Привязки по умолчанию собраны при старте и от файла не зависят: отказ здесь
                // невозможен, а паника разбора оставляет прежний снимок.
                if let Ok(Ok(keymap)) = loaded {
                    publish_changed(&publish, keymap);
                }
                let applied = Arc::clone(&publish.borrow());
                for reply in replies {
                    let _ = reply.send(Arc::clone(&applied));
                }
            }
            Job::Edit(change, reply) => {
                let current = Arc::clone(&publish.borrow());
                let (file, rules) = (path.clone(), Arc::clone(&actions));
                let written =
                    spawn_blocking(move || write(&current.keymap, &file, &rules, &change)).await;
                let result = match written {
                    Ok(Ok(Edit {
                        effects, keymap, ..
                    })) => {
                        publish_changed(&publish, keymap);
                        Ok(Written {
                            effects,
                            snapshot: Arc::clone(&publish.borrow()),
                        })
                    }
                    Ok(Err(refusal)) => Err(refusal),
                    Err(error) => Err(KeymapEditError::WriteFailed(format!(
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

/// Опубликовать таблицу, если она отличается от действующей: эхо собственной записи от наблюдения
/// подписчиков не будит.
fn publish_changed(publish: &watch::Sender<Arc<KeymapSnapshot>>, keymap: Keymap) {
    publish.send_if_modified(|snapshot| {
        if snapshot.keymap == keymap {
            return false;
        }
        *snapshot = Arc::new(KeymapSnapshot::of(keymap));
        true
    });
}

/// Записать изменение: правка байтов, прочитанных прямо сейчас, постусловия, временный файл в
/// каталоге цели ссылки и переименование на место. Правка без изменения текста файл не пишет и не
/// создаёт; таблица тогда — применённый файл как он есть.
fn write(
    current: &Keymap,
    path: &Path,
    actions: &Actions,
    change: &KeymapChange,
) -> Result<Edit, KeymapEditError> {
    let (target, read) = read_config(path);
    let text = match read {
        Read::Text(text) => Some(text),
        Read::Absent => None,
        Read::BrokenLink(reason) => return Err(KeymapEditError::WriteFailed(reason.to_owned())),
        Read::Failed(reason) => {
            return Err(KeymapEditError::Unreadable(format!(
                "файл не прочитан: {reason}"
            )));
        }
    };
    let change = resolve(current, text.as_deref(), actions, change)?;
    let check = |_: &Context, action: &str, args: Option<&Value>| actions.check(action, args);
    let editable = |action: &str, args: Option<&Value>| actions.editable(action, args);
    let edit = shellio_keymap::edit(
        current,
        text.as_deref(),
        &change,
        actions.panels(),
        &check,
        &editable,
    )
    .map_err(|error| match error {
        EditError::Refused(refusal) => KeymapEditError::Refused(refusal),
        EditError::Conflict(effects) => KeymapEditError::Conflict(effects),
        EditError::Stale(effects) => KeymapEditError::Stale(effects),
        EditError::Unreadable { .. } => {
            KeymapEditError::Unreadable(format!("файл не прочитан: {error}"))
        }
        EditError::Failed(reason) => KeymapEditError::EditFailed(reason),
    })?;
    if edit.changed {
        replace(&target, text.is_some(), &edit.text)
            .map_err(|error| KeymapEditError::WriteFailed(error.to_string()))?;
    }
    Ok(edit)
}

/// Изменение для правки: цель в таблице редактора, последовательность с лидером файла `text`.
fn resolve(
    current: &Keymap,
    text: Option<&str>,
    actions: &Actions,
    change: &KeymapChange,
) -> Result<KeyChange, KeymapEditError> {
    let target = match change {
        KeymapChange::Bind { target, .. } | KeymapChange::Unbind { target } => target,
    };
    if !actions.editable(&target.action, target.args.as_ref()) {
        return Err(KeymapEditError::InvalidArgument(format!(
            "цели «{}» нет в таблице редактора",
            target.action
        )));
    }
    let KeymapChange::Bind {
        sequence, replace, ..
    } = change
    else {
        return Ok(KeyChange::Unbind {
            target: target.clone(),
        });
    };
    // Лидер файла на момент записи; нечитаемый файл правка отвергнет сама.
    let leader = current
        .apply(
            text,
            actions.panels(),
            &|_: &Context, _: &str, _: Option<&Value>| Ok(()),
        )
        .map_or_else(|_| current.leader(), |keymap| keymap.leader());
    let chords = match Sequence::parse(sequence, leader) {
        Ok(sequence) => sequence.chords().to_vec(),
        Err(SequenceError::Empty) => return Err(KeymapEditError::Refused(Refusal::Empty)),
        Err(SequenceError::TooLong(len)) => {
            return Err(KeymapEditError::Refused(Refusal::TooLong(len)));
        }
        Err(error @ SequenceError::Chord(_)) => {
            return Err(KeymapEditError::InvalidArgument(format!(
                "последовательность «{sequence}»: {error}"
            )));
        }
    };
    Ok(KeyChange::Bind {
        target: target.clone(),
        chords,
        replace: replace.clone(),
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;
    use shellio_store::Profile;
    use tempfile::TempDir;

    use super::*;
    use crate::plugins;

    /// Крайний срок ожидания наблюдения: ограничивает зависание, а не синхронизирует. Первая
    /// правка ждёт постановку FSEvents, а её запросы к `fseventsd` на занятой машине идут дольше
    /// 30 с.
    const WATCH_GUARD: Duration = Duration::from_secs(300);

    fn actions() -> Actions {
        Actions::of(Arc::new(plugins::registry().unwrap()))
    }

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

        /// Профиль в `/tmp` без разрешения ссылки: путь остаётся `/tmp/…`.
        fn in_tmp() -> Self {
            let dir = tempfile::Builder::new()
                .prefix("shellio-keymap-")
                .tempdir_in("/tmp")
                .unwrap();
            let profile = Profile::isolated(dir.path().join("state"));
            Self { dir, profile }
        }

        fn file(&self) -> PathBuf {
            self.profile.config_dir().join(KEYMAP_FILE)
        }

        fn write(&self, text: &str) {
            fs::create_dir_all(self.profile.config_dir()).unwrap();
            fs::write(self.file(), text).unwrap();
        }

        async fn service(&self, observe: bool) -> KeymapService {
            KeymapService::start(
                &Handle::current(),
                self.profile.config_dir().to_owned(),
                actions(),
                observe,
            )
            .await
            .unwrap()
        }
    }

    fn row<'a>(view: &'a KeymapView, context: &str, sequence: &str) -> Option<&'a KeymapRow> {
        view.bindings
            .iter()
            .find(|row| row.context == context && row.sequence == sequence)
    }

    /// Прототип TOML не разбирает и показывает сообщение из шага рецепта: оно обязано совпасть с
    /// тем, что по тексту того же шага строит разбор продукта.
    #[tokio::test]
    async fn keymap_error_recipe_names_the_message_of_the_product() {
        use shellio_conformance::recipe::{Recipe, Step};

        let place = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../conformance/recipes/status-keymap-error.json"
        );
        let recipe = Recipe::parse(place, &fs::read_to_string(place).unwrap()).unwrap();
        let [
            Step::Keymap {
                text,
                commands,
                message: Some(message),
            },
        ] = recipe.steps.as_slice()
        else {
            panic!("рецепт — один шаг keymap с сообщением: {:?}", recipe.steps);
        };
        assert!(commands.is_empty(), "неверная строка привязок не даёт");

        let fixture = Fixture::new();
        fixture.write(text);
        let service = fixture.service(false).await;
        let view = service.port().current().view.clone();
        let shown: Vec<_> = view.diagnostics.iter().map(|d| &d.message).collect();
        assert_eq!(shown, [message]);
        assert!(!message.contains('/'), "путь к файлу в сообщение не входит");
    }

    #[test]
    fn host_action_table_is_sorted_and_checks_args() {
        assert!(HOST_ACTIONS.is_sorted_by(|a, b| a.0 < b.0));
        let actions = actions();
        let check = |action: &str, args: Option<Value>| actions.check(action, args.as_ref());

        // Каждая привязка по умолчанию проходит ту же проверку, что строка файла.
        let defaults = Keymap::defaults(actions.panels()).unwrap();
        for binding in defaults.bindings() {
            assert_eq!(
                actions.check(&binding.action, binding.args.as_ref()),
                Ok(()),
                "{} {}",
                binding.context,
                binding.sequence
            );
        }

        assert_eq!(check("layout.zoom", None), Ok(()));
        assert_eq!(check("keymap.reload", None), Ok(()));
        assert_eq!(check("settings.reload", None), Ok(()));
        assert_eq!(
            check(
                "settings.set",
                Some(json!({"key": "workspaces.cross_attention", "value": true}))
            ),
            Ok(())
        );
        assert_eq!(check("layout.split", None), Ok(()));
        assert_eq!(
            check("layout.split", Some(json!({"axis": "stack"}))),
            Ok(())
        );
        assert_eq!(check("tab.select", Some(json!({"index": 3}))), Ok(()));
        assert_eq!(check("panel.filter", Some(json!({"text": "a"}))), Ok(()));
        assert_eq!(check("panel.open.demo-list", None), Ok(()));
        assert_eq!(
            check(
                "keymap.bind",
                Some(json!({"action": "palette.open", "sequence": "Cmd-p", "replace": true}))
            ),
            Ok(())
        );
        assert_eq!(
            check(
                "keymap.unbind",
                Some(json!({"action": "layout.split", "args": {"axis": "row"}}))
            ),
            Ok(())
        );
        for (action, args) in [
            ("keymap.bind", None),
            ("keymap.bind", Some(json!({"action": "palette.open"}))),
            (
                "keymap.bind",
                Some(json!({"action": "palette.open", "sequence": "Cmd-p", "base": "00"})),
            ),
            ("keymap.unbind", None),
            (
                "keymap.unbind",
                Some(json!({"action": "palette.open", "x": 1})),
            ),
            ("layout.zoom", Some(json!({}))),
            ("layout.split", Some(json!({"axis": "column"}))),
            ("layout.split", Some(json!({"axis": "row", "x": 1}))),
            ("tab.select", None),
            ("tab.select", Some(json!({"index": 0}))),
            ("panel.filter", Some(json!({"text": 1}))),
            ("panel.select", None),
            ("panel.open.demo-list", Some(json!({}))),
            ("settings.reload", Some(json!({}))),
            ("settings.set", None),
            ("settings.set", Some(json!({"key": "appearance.theme"}))),
            (
                "settings.set",
                Some(json!({"key": "appearance.colour", "value": "dark"})),
            ),
            (
                "settings.set",
                Some(json!({"key": "appearance.theme", "value": "sepia"})),
            ),
            (
                "settings.set",
                Some(json!({"key": "appearance.theme", "value": "dark", "x": 1})),
            ),
        ] {
            assert!(
                matches!(check(action, args.clone()), Err(ActionError::Args(_))),
                "{action} {args:?}"
            );
        }
        // Открытия наложений — имена keymap, служебные закрытие и запуск строки `:` — нет.
        for action in ["palette.open", "hints.open", "cmdline.open"] {
            assert_eq!(check(action, None), Ok(()), "{action}");
        }
        // Чтения и служебные запросы — не имена keymap.
        for action in [
            "palette.close",
            "hints.close",
            "cmdline.run",
            "ui.overlay",
            "panel.open.none",
            "demo-list.none",
            "query.keymap",
            "keymap.subscribe",
            "ui.mode",
            "x",
        ] {
            assert_eq!(check(action, None), Err(ActionError::Unknown), "{action}");
        }
    }

    /// `args` действия плагина разбирает его модель: пример плана проходит, неверный тип, лишнее
    /// поле и пропущенное поле отвергаются. Без `args` строка проверяется только по имени.
    #[test]
    fn plugin_action_args_are_parsed_by_its_model() {
        let actions = actions();
        let check = |action: &str, args: Option<Value>| actions.check(action, args.as_ref());

        assert_eq!(
            check("demo-list.details", Some(json!({"open": true}))),
            Ok(())
        );
        assert_eq!(check("demo-list.back", Some(json!({}))), Ok(()));
        assert_eq!(
            check("demo-native.set", Some(json!({"value": "x"}))),
            Ok(())
        );
        // Аргументы клавише без `args` даёт вид панели: имя действия известно, строка принята.
        assert_eq!(check("demo-native.set", None), Ok(()));
        assert_eq!(check("demo-list.details", None), Ok(()));
        for (action, args) in [
            ("demo-list.details", json!({"open": "yes"})),
            ("demo-list.details", json!({"open": true, "x": 1})),
            ("demo-list.details", json!({})),
            ("demo-list.back", json!({"x": 1})),
            ("demo-native.set", json!({"value": 1})),
        ] {
            assert!(
                matches!(check(action, Some(args.clone())), Err(ActionError::Args(_))),
                "{action} {args}"
            );
        }
    }

    /// Строка файла с неверными `args` действия плагина отключается причиной `bad_args`, а верная
    /// действует в любом контексте.
    #[tokio::test]
    async fn file_line_with_bad_plugin_args_is_disabled() {
        let fixture = Fixture::new();
        fixture.write(
            "[panel.demo-list]\n\"x\" = { action = \"demo-list.details\", args = { open = true } }\n\
             \"y\" = { action = \"demo-list.details\", args = { open = \"yes\" } }\n\
             [navigation]\n\"Ctrl-w b\" = \"demo-list.back\"\n",
        );
        let service = fixture.service(false).await;
        let view = service.port().current().view.clone();

        let good = row(&view, "panel.demo-list", "x").unwrap();
        assert_eq!(good.args, Some(json!({"open": true})));
        assert_eq!(row(&view, "panel.demo-list", "y"), None);
        assert!(row(&view, "navigation", "Ctrl-w b").is_some());
        let found: Vec<_> = view
            .diagnostics
            .iter()
            .map(|d| (d.line, d.kind.as_str()))
            .collect();
        assert_eq!(found, [(Some(3), "bad_args")]);
    }

    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn bind(action: &str, sequence: &str, replace: Replace) -> KeymapChange {
        KeymapChange::Bind {
            target: Target::new(action, None),
            sequence: sequence.to_owned(),
            replace,
        }
    }

    fn text(fixture: &Fixture) -> String {
        fs::read_to_string(fixture.file()).unwrap()
    }

    /// Запись создаёт каталог `0700` и файл `0600`, публикует снимок до ответа и не оставляет
    /// временных файлов.
    #[tokio::test]
    async fn write_creates_the_directory_and_the_file_with_private_rights() {
        let fixture = Fixture::new();
        let service = fixture.service(false).await;
        let port = service.port();
        let mut seen = port.subscribe();
        seen.borrow_and_update();

        let written = port
            .edit(bind("layout.zoom", "Cmd-u", Replace::No))
            .await
            .unwrap();
        assert_eq!(text(&fixture), "[global]\n\"Cmd-u\" = \"layout.zoom\"\n");
        assert_eq!(mode(fixture.profile.config_dir()), 0o700);
        assert_eq!(mode(&fixture.file()), 0o600);
        let names: Vec<_> = fs::read_dir(fixture.profile.config_dir())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [KEYMAP_FILE]);

        assert!(Arc::ptr_eq(&port.current(), &written.snapshot));
        assert!(seen.has_changed().unwrap());
        let row = row(&written.snapshot.view, "global", "Cmd-u").unwrap();
        assert_eq!(
            (row.action.as_str(), row.source),
            ("layout.zoom", KeymapSource::File)
        );
        // Привязка другого слота прежняя.
        assert!(row_of(
            &written.snapshot.view,
            "navigation",
            "Ctrl-w z",
            "layout.zoom"
        ));
        let write = written.effects.write.unwrap();
        assert_eq!(
            (write.context, write.sequence.to_string()),
            (Context::Global, "Cmd-u".to_owned())
        );
    }

    fn row_of(view: &KeymapView, context: &str, sequence: &str, action: &str) -> bool {
        row(view, context, sequence).is_some_and(|row| row.action == action)
    }

    /// Запись действующей привязки текста не меняет: файл и каталог не создаются, снимок прежний.
    #[tokio::test]
    async fn write_of_the_effective_binding_touches_nothing() {
        let fixture = Fixture::new();
        let service = fixture.service(false).await;
        let port = service.port();
        let before = port.current();

        let written = port
            .edit(bind("mode.navigation", "Ctrl-\\", Replace::No))
            .await
            .unwrap();
        assert!(
            written.effects.conflicts.is_empty(),
            "общий Ctrl-\\ — не конфликт"
        );
        assert!(Arc::ptr_eq(&written.snapshot, &before));
        assert!(!fixture.profile.config_dir().exists());
    }

    /// Снятие: умолчания цели получают `false`, строка цели из файла удаляется.
    #[tokio::test]
    async fn unbind_holds_defaults_and_drops_file_lines() {
        let fixture = Fixture::new();
        fixture.write("[global]\n\"Cmd-u\" = \"layout.zoom\"\n");
        let service = fixture.service(false).await;
        let port = service.port();

        let written = port
            .edit(KeymapChange::Unbind {
                target: Target::new("layout.zoom", None),
            })
            .await
            .unwrap();
        assert_eq!(
            text(&fixture),
            "[global]\n\n[navigation]\n\"Ctrl-w z\" = false\n"
        );
        let view = &written.snapshot.view;
        assert!(!view.bindings.iter().any(|row| row.action == "layout.zoom"));
        assert!(view.diagnostics.is_empty());
    }

    /// Последовательность через `<leader>` раскрывается лидером файла на момент записи.
    #[tokio::test]
    async fn leader_of_the_file_on_disk_expands_the_sequence() {
        let fixture = Fixture::new();
        let service = fixture.service(false).await;
        let port = service.port();
        // Правка руками, ещё не перечитанная службой.
        fixture.write("leader = \"Ctrl-a\"\n");
        assert_eq!(port.current().view.leader, "Space");

        let written = port
            .edit(bind("layout.zoom", "<leader>q", Replace::No))
            .await
            .unwrap();
        assert_eq!(
            text(&fixture),
            "leader = \"Ctrl-a\"\n\n[navigation]\n\"Ctrl-a q\" = \"layout.zoom\"\n\
             \"Ctrl-w z\" = false\n"
        );
        assert_eq!(written.snapshot.view.leader, "Ctrl-a");
        assert!(row_of(
            &written.snapshot.view,
            "navigation",
            "Ctrl-a q",
            "layout.zoom"
        ));
    }

    #[tokio::test]
    async fn write_goes_to_the_link_target_and_keeps_the_link() {
        let fixture = Fixture::new();
        let elsewhere = fixture.dir.path().canonicalize().unwrap().join("dotfiles");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::create_dir_all(fixture.profile.config_dir()).unwrap();
        let real = elsewhere.join("keys.toml");
        fs::write(&real, "# мои клавиши\n").unwrap();
        std::os::unix::fs::symlink("../../dotfiles/keys.toml", fixture.file()).unwrap();
        let service = fixture.service(false).await;
        let port = service.port();

        port.edit(bind("layout.zoom", "Cmd-u", Replace::No))
            .await
            .unwrap();
        assert_eq!(
            fs::read_to_string(&real).unwrap(),
            "# мои клавиши\n\n[global]\n\"Cmd-u\" = \"layout.zoom\"\n"
        );
        let link = fs::symlink_metadata(fixture.file()).unwrap();
        assert!(link.file_type().is_symlink(), "ссылка осталась ссылкой");
        let names: Vec<_> = fs::read_dir(&elsewhere)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["keys.toml"]);
    }

    #[tokio::test]
    async fn dangling_link_refuses_the_write_and_creates_nothing() {
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.profile.config_dir()).unwrap();
        let missing = fixture
            .dir
            .path()
            .canonicalize()
            .unwrap()
            .join("gone/keys.toml");
        std::os::unix::fs::symlink(&missing, fixture.file()).unwrap();
        let service = fixture.service(false).await;
        let port = service.port();
        let before = port.current();

        let refusal = port
            .edit(bind("layout.zoom", "Cmd-u", Replace::No))
            .await
            .unwrap_err();
        assert_eq!(refusal.code(), "keymap_write_failed");
        assert!(
            !missing.parent().unwrap().exists(),
            "файл по ссылке не создан"
        );
        assert!(
            fs::symlink_metadata(fixture.file())
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(Arc::ptr_eq(&port.current(), &before));
    }

    /// Нечитаемый файл не перезаписывается: ни неразборный TOML, ни байты не текста.
    #[tokio::test]
    async fn unreadable_file_is_not_overwritten() {
        let fixture = Fixture::new();
        fixture.write("[navigation]\n\"Ctrl-w m\" = \"layout.zoom\"\n");
        let service = fixture.service(false).await;
        let port = service.port();
        let good = port.current();

        let broken = "[navigation\n\"Ctrl-w n\" = \"layout.zoom\"\n";
        fixture.write(broken);
        for change in [
            bind("layout.zoom", "Cmd-u", Replace::No),
            KeymapChange::Unbind {
                target: Target::new("layout.zoom", None),
            },
        ] {
            let refusal = port.edit(change).await.unwrap_err();
            assert_eq!(refusal.code(), "keymap_unreadable");
            assert!(refusal.message().starts_with("keymap.toml не записан: "));
            assert_eq!(text(&fixture), broken);
        }
        assert_eq!(port.current().view.bindings, good.view.bindings);

        fs::write(fixture.file(), [0xff, 0xfe, 0x00]).unwrap();
        let refusal = port
            .edit(bind("layout.zoom", "Cmd-u", Replace::No))
            .await
            .unwrap_err();
        assert_eq!(refusal.code(), "keymap_unreadable");
        assert_eq!(fs::read(fixture.file()).unwrap(), [0xff, 0xfe, 0x00]);
    }

    #[tokio::test]
    async fn write_error_leaves_the_table_unchanged() {
        let fixture = Fixture::new();
        // Часть пути каталога конфигурации — обычный файл.
        fs::write(fixture.profile.state_dir(), "не каталог").unwrap();
        let service = fixture.service(false).await;
        let port = service.port();
        let before = port.current();

        let refusal = port
            .edit(bind("layout.zoom", "Cmd-u", Replace::No))
            .await
            .unwrap_err();
        assert_eq!(refusal.code(), "keymap_write_failed");
        assert!(Arc::ptr_eq(&port.current(), &before));
        assert_eq!(
            fs::read_to_string(fixture.profile.state_dir()).unwrap(),
            "не каталог"
        );
    }

    /// Отказы проверок и цели: файл не создаётся, код — по разделу «Команды, чтения и CLI».
    #[tokio::test]
    async fn refusals_carry_their_codes_and_leave_the_file() {
        let fixture = Fixture::new();
        let service = fixture.service(false).await;
        let port = service.port();
        let cases = [
            (bind("layout.zoom", "", Replace::No), "invalid_argument"),
            (
                bind("layout.zoom", "Cmd-u Cmd-u Cmd-u Cmd-u Cmd-u", Replace::No),
                "keymap_too_long",
            ),
            (
                bind("layout.zoom", "Cmd-y Cmd-Tab", Replace::No),
                "keymap_reserved",
            ),
            (
                bind("mode.navigation", "Alt-j", Replace::No),
                "keymap_exit_chord",
            ),
            (
                bind("layout.zoom", "Cmd-1", Replace::Current),
                "keymap_foreign_binding",
            ),
            (
                bind("layout.zoom", "Ctrl-w h", Replace::No),
                "keymap_conflict",
            ),
            (bind("tab.select", "Cmd-u", Replace::No), "invalid_argument"),
            (
                bind("demo-list.back", "Cmd-u", Replace::No),
                "invalid_argument",
            ),
            (bind("no.such", "Cmd-u", Replace::No), "invalid_argument"),
            (
                bind("layout.zoom", "Cmd-u Hyper-q", Replace::No),
                "invalid_argument",
            ),
            (
                KeymapChange::Unbind {
                    target: Target::new("mode.navigation", None),
                },
                "keymap_exit_chord",
            ),
        ];
        for (change, code) in cases {
            let refusal = port.edit(change.clone()).await.unwrap_err();
            assert_eq!(refusal.code(), code, "{change:?}: {refusal:?}");
            assert!(!fixture.profile.config_dir().exists(), "{change:?}");
        }
    }

    /// Две записи подряд и перечитывание между ними: порядок очереди сохраняется, вторая запись
    /// правит файл первой.
    #[tokio::test]
    async fn two_writes_in_a_row_both_reach_the_file() {
        let fixture = Fixture::new();
        let service = fixture.service(false).await;
        let port = service.port();

        let (first, reloaded, second) = tokio::join!(
            port.edit(bind("layout.zoom", "Cmd-u", Replace::No)),
            port.apply_file(),
            port.edit(bind("layout.only", "Cmd-y", Replace::No)),
        );
        let (first, second) = (first.unwrap(), second.unwrap());
        assert!(row_of(
            &first.snapshot.view,
            "global",
            "Cmd-u",
            "layout.zoom"
        ));
        assert!(row_of(&reloaded.view, "global", "Cmd-u", "layout.zoom"));
        assert!(row_of(
            &second.snapshot.view,
            "global",
            "Cmd-u",
            "layout.zoom"
        ));
        assert!(row_of(
            &second.snapshot.view,
            "global",
            "Cmd-y",
            "layout.only"
        ));
        assert_eq!(
            text(&fixture),
            "[global]\n\"Cmd-u\" = \"layout.zoom\"\n\"Cmd-y\" = \"layout.only\"\n"
        );
        assert!(Arc::ptr_eq(&port.current(), &second.snapshot));
    }

    /// Событие наблюдения после своей записи перечитывает тот же файл: новый снимок не
    /// публикуется. Наблюдение заменено перечитыванием: тесты от него не зависят.
    #[tokio::test]
    async fn reload_after_own_write_publishes_nothing() {
        let fixture = Fixture::new();
        let service = fixture.service(false).await;
        let port = service.port();
        let mut seen = port.subscribe();

        let written = port
            .edit(bind("layout.zoom", "Cmd-u", Replace::No))
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&seen.borrow_and_update(), &written.snapshot));
        let echo = port.apply_file().await;
        assert!(Arc::ptr_eq(&echo, &written.snapshot));
        assert!(!seen.has_changed().unwrap());
    }

    /// Конфликт без замены — набор с отпечатком, файл не меняется; «Заменить» с отпечатком пишет
    /// перечисленное.
    #[tokio::test]
    async fn conflict_preview_then_confirmation_writes() {
        let fixture = Fixture::new();
        let base = "[navigation]\n\"Ctrl-w x\" = \"layout.zoom\"\n";
        fixture.write(base);
        let service = fixture.service(false).await;
        let port = service.port();

        let Err(KeymapEditError::Conflict(effects)) = port
            .edit(bind("layout.zoom", "Ctrl-w h", Replace::No))
            .await
        else {
            panic!("конфликт с panel.focus.left");
        };
        assert_eq!(text(&fixture), base);
        let removed: Vec<_> = effects
            .conflicts
            .iter()
            .map(|c| (c.binding.context.to_string(), c.binding.action.as_str()))
            .collect();
        assert_eq!(removed, [("navigation".to_owned(), "panel.focus.left")]);

        let written = port
            .edit(bind(
                "layout.zoom",
                "Ctrl-w h",
                Replace::Base(effects.fingerprint()),
            ))
            .await
            .unwrap();
        assert_eq!(written.effects, *effects);
        let view = &written.snapshot.view;
        assert!(row_of(view, "navigation", "Ctrl-w h", "layout.zoom"));
        assert!(row(view, "navigation", "Ctrl-w x").is_none());
    }

    /// Пункт `bind-stale`: подтверждение с прежним отпечатком после каждой правки руками.
    /// Комментарий, привязка цели в другом слоте и смена лидера при явной последовательности набор
    /// не меняют — запись идёт; привязка цели в заменяемом слоте, новая чужая привязка в конфликте
    /// и смена лидера при последовательности через `<leader>` меняют — новый набор, файл прежний.
    #[tokio::test]
    async fn confirmation_after_each_hand_edit_of_bind_stale() {
        let fixture = Fixture::new();
        let service = fixture.service(false).await;
        let port = service.port();
        let base = "[navigation]\n\"Ctrl-w x\" = \"layout.zoom\"\n";

        let preview = |sequence: &'static str| {
            let port = port.clone();
            async move {
                match port.edit(bind("layout.zoom", sequence, Replace::No)).await {
                    Err(KeymapEditError::Conflict(effects)) => effects.fingerprint(),
                    other => panic!("{sequence}: конфликт, а не {other:?}"),
                }
            }
        };
        let cases: [(&str, &str, bool); 6] = [
            ("Ctrl-w h", "# правка руками\n", true),
            ("Ctrl-w h", "[global]\n\"Cmd-u\" = \"layout.zoom\"\n", true),
            ("Ctrl-w h", "leader = \"Ctrl-a\"\n", true),
            (
                "Ctrl-w h",
                "[navigation]\n\"Ctrl-w y\" = \"layout.zoom\"\n",
                false,
            ),
            (
                "Ctrl-w h",
                "[global]\n\"Ctrl-w\" = \"layout.only\"\n",
                false,
            ),
            ("<leader>z", "leader = \"Ctrl-a\"\n", false),
        ];
        for (sequence, hand, writes) in cases {
            fixture.write(base);
            let fingerprint = preview(sequence).await;
            // Правка руками: дописанная таблица `[navigation]` повторяет заголовок, поэтому
            // строка цели в том же слоте идёт в существующую таблицу.
            let edited = if let Some(line) = hand.strip_prefix("[navigation]\n") {
                format!("{base}{line}")
            } else if hand.starts_with('[') {
                format!("{base}{hand}")
            } else {
                format!("{hand}{base}")
            };
            fixture.write(&edited);
            let confirmed = port
                .edit(bind(
                    "layout.zoom",
                    sequence,
                    Replace::Base(fingerprint.clone()),
                ))
                .await;
            if writes {
                let written = confirmed.unwrap_or_else(|e| panic!("{hand:?}: {e:?}"));
                assert_eq!(written.effects.fingerprint(), fingerprint, "{hand:?}");
                assert_ne!(text(&fixture), edited, "{hand:?}");
                assert!(written.snapshot.view.diagnostics.is_empty(), "{hand:?}");
            } else {
                let Err(KeymapEditError::Stale(fresh)) = confirmed else {
                    panic!("{hand:?}: новый набор, а не {confirmed:?}");
                };
                assert_ne!(fresh.fingerprint(), fingerprint, "{hand:?}");
                assert_eq!(text(&fixture), edited, "{hand:?}: файл прежний");
            }
        }
    }

    #[test]
    fn editor_targets_follow_the_exclusions_of_the_plan() {
        let actions = actions();
        let editable = |action: &str, args: Option<Value>| actions.editable(action, args.as_ref());
        for (action, args) in [
            ("layout.zoom", None),
            ("mode.navigation", None),
            ("palette.open", None),
            ("panel.open.settings", None),
            ("panel.filter", None),
            ("layout.split", Some(json!({"axis": "row"}))),
            ("layout.split", Some(json!({"axis": "stack"}))),
        ] {
            assert!(editable(action, args.clone()), "{action} {args:?}");
        }
        for (action, args) in [
            ("layout.zoom", Some(json!({}))),
            ("layout.split", None),
            ("layout.split", Some(json!({"axis": "row", "x": 1}))),
            ("tab.select", Some(json!({"index": 1}))),
            ("workspace.focus.index", Some(json!({"index": 1}))),
            ("settings.set", None),
            ("settings.reload", None),
            ("keymap.reload", None),
            ("keymap.bind", None),
            (
                "keymap.bind",
                Some(json!({"action": "palette.open", "sequence": "Cmd-p"})),
            ),
            ("keymap.unbind", Some(json!({"action": "palette.open"}))),
            ("project.add", None),
            ("panel.select", Some(json!({"panel": "p"}))),
            ("panel.filter", Some(json!({"text": "a"}))),
            ("panel.open.none", None),
            ("demo-list.back", None),
        ] {
            assert!(!editable(action, args.clone()), "{action} {args:?}");
        }
    }

    /// Таблица целей совпадает с временным правилом задачи 4: действие хоста без `args` с правилом
    /// `None` или `FilterText`, кроме перечитывания настроек и keymap, `layout.split` по оси,
    /// открытие панели реестра без `args`.
    #[test]
    fn shared_table_keeps_the_editor_targets_of_the_interim_rule() {
        let actions = actions();
        for (name, rule) in HOST_ACTIONS {
            let titled = actions.editable(name, None);
            assert_eq!(
                titled,
                matches!(rule, HostArgs::None | HostArgs::FilterText)
                    && !["keymap.reload", "settings.reload"].contains(&name),
                "{name}"
            );
            for axis in ["row", "stack"] {
                let split = actions.editable(name, Some(&json!({ "axis": axis })));
                assert_eq!(split, rule == HostArgs::SplitAxis, "{name} {axis}");
            }
        }
        let registry = crate::plugins::registry().unwrap();
        for plugin in registry.iter() {
            let open = format!("{PANEL_OPEN}{}", plugin.id().as_str());
            assert!(actions.editable(&open, None), "{open}");
            assert!(!actions.editable(&open, Some(&json!({}))), "{open}");
        }
    }

    #[tokio::test]
    async fn missing_file_gives_defaults_without_diagnostics() {
        let fixture = Fixture::new();
        let service = fixture.service(false).await;
        let snapshot = service.port().current();
        let defaults = Keymap::defaults(actions().panels()).unwrap();

        assert_eq!(snapshot.keymap, defaults);
        assert_eq!(snapshot.view.version, 1);
        assert_eq!(snapshot.view.leader, "Space");
        assert!(snapshot.view.diagnostics.is_empty());
        assert_eq!(snapshot.view.bindings.len(), defaults.bindings().len());
        assert!(
            snapshot
                .view
                .bindings
                .iter()
                .all(|row| row.source == KeymapSource::Default)
        );
        let split = row(&snapshot.view, "navigation", "Ctrl-w v").unwrap();
        assert_eq!(split.action, "layout.split");
        assert_eq!(split.args, Some(json!({"axis": "row"})));
        assert!(
            !fixture.profile.config_dir().exists(),
            "служба каталог не создаёт"
        );
    }

    #[tokio::test]
    async fn reload_applies_an_edit_and_keeps_the_version_of_the_same_file() {
        let fixture = Fixture::new();
        let service = fixture.service(false).await;
        let port = service.port();
        let mut seen = port.subscribe();

        fixture.write("[navigation]\n\"Ctrl-w m\" = \"layout.zoom\"\n\"Ctrl-w z\" = false\n");
        let applied = port.apply_file().await;
        assert_eq!(applied.view.version, 2);
        assert!(applied.view.diagnostics.is_empty());
        let moved = row(&applied.view, "navigation", "Ctrl-w m").unwrap();
        assert_eq!(
            (moved.action.as_str(), moved.source),
            ("layout.zoom", KeymapSource::File)
        );
        assert_eq!(row(&applied.view, "navigation", "Ctrl-w z"), None);
        assert!(seen.has_changed().unwrap());
        assert_eq!(*seen.borrow_and_update(), applied);
        assert_eq!(port.current(), applied);

        // Тот же файл: версия прежняя, новый снимок не публикуется.
        let again = port.apply_file().await;
        assert!(Arc::ptr_eq(&again, &applied));
        assert!(!seen.has_changed().unwrap());

        // Файл удалён: таблица по умолчанию, версия растёт.
        fs::remove_file(fixture.file()).unwrap();
        let reset = port.apply_file().await;
        assert_eq!(reset.view.version, 3);
        assert!(row(&reset.view, "navigation", "Ctrl-w z").is_some());
    }

    #[tokio::test]
    async fn main_thread_entry_applies_the_file_before_it_reports() {
        let fixture = Fixture::new();
        let service = fixture.service(false).await;
        let port = service.port();

        fixture.write("[navigation]\n\"Ctrl-w m\" = \"layout.zoom\"\n");
        let (report, reported) = oneshot::channel();
        port.apply_then(&Handle::current(), move |snapshot| {
            let _ = report.send(snapshot);
        });
        let applied = reported.await.unwrap();
        assert_eq!(applied.view.version, 2);
        assert!(row(&applied.view, "navigation", "Ctrl-w m").is_some());
        // К вызову `done` снимок уже действует: главный поток читает его из порта.
        assert!(Arc::ptr_eq(&port.current(), &applied));
    }

    #[tokio::test]
    async fn bad_line_is_disabled_and_the_rest_applies() {
        let fixture = Fixture::new();
        fixture.write(
            "[navigation]\n\"Ctrl-w m\" = \"layout.zoom\"\n\"Ctrl-w y\" = \"layout.none\"\n\
             \"Ctrl-w t\" = { action = \"tab.select\", args = { index = 0 } }\n",
        );
        let service = fixture.service(false).await;
        let view = service.port().current().view.clone();

        assert_eq!(view.version, 2, "файл применён при старте");
        assert!(row(&view, "navigation", "Ctrl-w m").is_some());
        assert_eq!(row(&view, "navigation", "Ctrl-w y"), None);
        assert_eq!(row(&view, "navigation", "Ctrl-w t"), None);
        let found: Vec<_> = view
            .diagnostics
            .iter()
            .map(|d| (d.line, d.kind.as_str()))
            .collect();
        assert_eq!(found, [(Some(3), "unknown_action"), (Some(4), "bad_args")]);
        assert_eq!(
            view.diagnostics[0].message,
            "keymap.toml, строка 3: неизвестное действие «layout.none» — привязка отключена"
        );
        assert!(!view.diagnostics[0].message.contains('/'));
    }

    #[tokio::test]
    async fn unreadable_file_keeps_the_last_good_table_and_version() {
        let fixture = Fixture::new();
        fixture.write("[navigation]\n\"Ctrl-w m\" = \"layout.zoom\"\n");
        let service = fixture.service(false).await;
        let port = service.port();
        let good = port.current();
        assert_eq!(good.view.version, 2);

        fixture.write("[navigation\n\"Ctrl-w n\" = \"layout.zoom\"\n");
        let broken = port.apply_file().await;
        assert_eq!(broken.view.version, good.view.version);
        assert_eq!(broken.view.bindings, good.view.bindings);
        assert_eq!(broken.view.diagnostics.len(), 1);
        let diagnostic = &broken.view.diagnostics[0];
        assert_eq!(
            (diagnostic.line, diagnostic.kind.as_str()),
            (None, "unreadable")
        );
        assert!(
            diagnostic
                .message
                .starts_with("keymap.toml не прочитан: строка 1: ")
        );
        assert!(diagnostic.message.ends_with(" — действует прежняя таблица"));

        // Не текст: файл не читается, таблица прежняя.
        fs::write(fixture.file(), [0xff, 0xfe, 0x00]).unwrap();
        let binary = port.apply_file().await;
        assert_eq!(binary.view.version, good.view.version);
        assert_eq!(binary.view.bindings, good.view.bindings);
        assert_eq!(binary.view.diagnostics[0].kind, "unreadable");

        // Исправленный файл с прежними строками: диагностика пуста, версия прежняя.
        fixture.write("[navigation]\n\"Ctrl-w m\" = \"layout.zoom\"\n");
        let fixed = port.apply_file().await;
        assert_eq!(fixed.view, good.view);
    }

    #[tokio::test]
    async fn broken_file_at_start_leaves_defaults_with_a_diagnostic() {
        let fixture = Fixture::new();
        fixture.write("leader = \n");
        let service = fixture.service(false).await;
        let view = service.port().current().view.clone();
        assert_eq!(view.version, 1);
        assert_eq!(view.diagnostics.len(), 1);
        assert_eq!(view.diagnostics[0].kind, "unreadable");
    }

    #[tokio::test]
    async fn concurrent_reloads_share_the_serialized_queue() {
        let fixture = Fixture::new();
        let service = fixture.service(false).await;
        let port = service.port();
        fixture.write("[global]\n\"Cmd-Alt-b\" = \"layout.toggle.bottom\"\n");
        let (a, b, c) = tokio::join!(port.apply_file(), port.apply_file(), port.apply_file());
        for applied in [&a, &b, &c] {
            assert_eq!(applied.view.version, 2);
        }
        assert_eq!(port.current().view.version, 2);
    }

    /// Правка файла без `keymap.reload`: наблюдение применяет её, и каталог конфигурации, которого
    /// при старте не было, подхватывается тем же наблюдением.
    #[tokio::test(flavor = "multi_thread")]
    async fn watcher_applies_an_edit_in_a_directory_created_after_start() {
        watcher_follows(Fixture::new()).await;
    }

    /// То же на пути через символическую ссылку: `/tmp` ведёт в `/private/tmp`, а там живут
    /// профили `make run` и `make e2e`.
    #[tokio::test(flavor = "multi_thread")]
    async fn watcher_applies_an_edit_under_a_symlinked_path() {
        let fixture = Fixture::in_tmp();
        assert_ne!(
            fixture.profile.state_dir(),
            fixture
                .profile
                .state_dir()
                .canonicalize()
                .unwrap_or_default(),
            "путь профиля идёт через ссылку"
        );
        watcher_follows(fixture).await;
    }

    async fn watcher_follows(fixture: Fixture) {
        fs::create_dir_all(fixture.profile.state_dir()).unwrap();
        let service = fixture.service(true).await;
        let mut seen = service.port().subscribe();
        assert_eq!(seen.borrow_and_update().view.version, 1);

        fixture.write("[navigation]\n\"Ctrl-w m\" = \"layout.zoom\"\n");
        let first = tokio::time::timeout(WATCH_GUARD, seen.wait_for(|s| s.view.version == 2))
            .await
            .expect("наблюдение не применило новый файл до крайнего срока")
            .unwrap()
            .clone();
        assert!(row(&first.view, "navigation", "Ctrl-w m").is_some());

        fixture.write("[navigation]\n\"Ctrl-w n\" = \"layout.zoom\"\n");
        let second = tokio::time::timeout(WATCH_GUARD, seen.wait_for(|s| s.view.version == 3))
            .await
            .expect("наблюдение не применило правку файла до крайнего срока")
            .unwrap()
            .clone();
        assert!(row(&second.view, "navigation", "Ctrl-w n").is_some());
        assert_eq!(row(&second.view, "navigation", "Ctrl-w m"), None);
    }
}
