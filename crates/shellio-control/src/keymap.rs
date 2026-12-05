//! Запрос `keymap` протокола (ADR-0007, «Уточнено в P1.6 (планирование)» и «Уточнено в P1.8
//! (планирование): редактор клавиш»): чтение действующей таблицы клавиш, её перечитывание, подписка
//! на неё и запись `keymap.toml` редактором.
//!
//! Кадр запроса — объект с одним ключом, именем запроса: `{"query.keymap": {}}`,
//! `{"keymap.reload": {}}`, `{"keymap.subscribe": {}}`,
//! `{"keymap.bind": {"action", "args"?, "sequence", "replace"?, "base"?}}`,
//! `{"keymap.unbind": {"action", "args"?}}`. Таблица живёт вне ядра: ответ не несёт доменной
//! ревизии и лежит под ключом `keymap` значения `ok`, ответ записи — под ключом `keymap_edit`, кадр
//! подписки — под ключом `keymap` кадра.
//!
//! Цель, `args` и последовательность провод не проверяет: цель вне таблицы редактора и
//! неразборная последовательность — отказ `invalid_argument` владельца, а не `malformed_request`.

use std::future::{Future, ready};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio::sync::watch;

use crate::error::{ControlError, ControlErrorCode};

/// Срок ответа записи `keymap.toml`: правка файла и применение снимка окном. По сроку —
/// `outcome_unknown`: запись могла пройти.
pub const KEYMAP_TIMEOUT: Duration = Duration::from_secs(3);

/// Запрос `keymap`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "WireKeymapRequest", into = "WireKeymapRequest")]
pub enum KeymapRequest {
    /// `query.keymap`: действующая таблица.
    Query,
    /// `keymap.reload`: применить `keymap.toml` сейчас. Ответ — таблица после применения.
    Reload,
    /// `keymap.subscribe`: поток полных таблиц, первая — сразу.
    Subscribe,
    /// `keymap.bind` и `keymap.unbind`: записать изменение привязок цели в `keymap.toml`.
    Edit(KeymapEdit),
}

impl KeymapRequest {
    /// Стабильное имя запроса.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Query => "query.keymap",
            Self::Reload => "keymap.reload",
            Self::Subscribe => "keymap.subscribe",
            Self::Edit(edit) => edit.name(),
        }
    }
}

/// Изменение привязок цели редактором клавиш.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeymapEdit {
    /// `keymap.bind`: привязать последовательность к цели в её контексте записи.
    Bind(KeymapBind),
    /// `keymap.unbind`: снять привязки цели во всех контекстах редактора.
    Unbind(KeymapUnbind),
}

impl KeymapEdit {
    /// Стабильное имя запроса.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Bind(_) => "keymap.bind",
            Self::Unbind(_) => "keymap.unbind",
        }
    }
}

/// Тело `keymap.bind` и `args` действия keymap `keymap.bind`. Последовательность — текст в записи
/// `query.keymap`, `<leader>` раскрывает лидер файла на момент записи.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "WireBind", into = "WireBind")]
pub struct KeymapBind {
    pub action: String,
    pub args: Option<Value>,
    pub sequence: String,
    pub replace: KeymapReplace,
}

/// Замена конфликтующих привязок.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeymapReplace {
    /// Без замены: конфликт — отказ `keymap_conflict` с набором эффектов и отпечатком.
    No,
    /// `replace` без `base`: заменить всё, что конфликтует сейчас.
    Current,
    /// `replace` с `base`: заменить, если набор по файлу на момент записи имеет этот отпечаток.
    Base(String),
}

/// Тело `keymap.unbind` и `args` действия keymap `keymap.unbind`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeymapUnbind {
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Value>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireBind {
    action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    args: Option<Value>,
    sequence: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    replace: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base: Option<String>,
}

impl TryFrom<WireBind> for KeymapBind {
    type Error = &'static str;

    fn try_from(wire: WireBind) -> Result<Self, Self::Error> {
        let replace = match (wire.replace, wire.base) {
            (false, None) => KeymapReplace::No,
            (true, None) => KeymapReplace::Current,
            (true, Some(base)) => KeymapReplace::Base(base),
            (false, Some(_)) => return Err("base допустим только вместе с replace"),
        };
        Ok(Self {
            action: wire.action,
            args: wire.args,
            sequence: wire.sequence,
            replace,
        })
    }
}

impl From<KeymapBind> for WireBind {
    fn from(bind: KeymapBind) -> Self {
        let (replace, base) = match bind.replace {
            KeymapReplace::No => (false, None),
            KeymapReplace::Current => (true, None),
            KeymapReplace::Base(base) => (true, Some(base)),
        };
        Self {
            action: bind.action,
            args: bind.args,
            sequence: bind.sequence,
            replace,
            base,
        }
    }
}

/// Пустое тело запроса: единичный вариант serde пропускал бы лишние поля.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Serialize, Deserialize)]
enum WireKeymapRequest {
    #[serde(rename = "query.keymap")]
    Query(Empty),
    #[serde(rename = "keymap.reload")]
    Reload(Empty),
    #[serde(rename = "keymap.subscribe")]
    Subscribe(Empty),
    #[serde(rename = "keymap.bind")]
    Bind(KeymapBind),
    #[serde(rename = "keymap.unbind")]
    Unbind(KeymapUnbind),
}

impl From<WireKeymapRequest> for KeymapRequest {
    fn from(wire: WireKeymapRequest) -> Self {
        match wire {
            WireKeymapRequest::Query(Empty {}) => Self::Query,
            WireKeymapRequest::Reload(Empty {}) => Self::Reload,
            WireKeymapRequest::Subscribe(Empty {}) => Self::Subscribe,
            WireKeymapRequest::Bind(bind) => Self::Edit(KeymapEdit::Bind(bind)),
            WireKeymapRequest::Unbind(unbind) => Self::Edit(KeymapEdit::Unbind(unbind)),
        }
    }
}

impl From<KeymapRequest> for WireKeymapRequest {
    fn from(request: KeymapRequest) -> Self {
        match request {
            KeymapRequest::Query => Self::Query(Empty {}),
            KeymapRequest::Reload => Self::Reload(Empty {}),
            KeymapRequest::Subscribe => Self::Subscribe(Empty {}),
            KeymapRequest::Edit(KeymapEdit::Bind(bind)) => Self::Bind(bind),
            KeymapRequest::Edit(KeymapEdit::Unbind(unbind)) => Self::Unbind(unbind),
        }
    }
}

/// Действующая таблица клавиш: ответ `query.keymap` и `keymap.reload`, кадр подписки.
///
/// Версия действует в пределах процесса владельца и растёт, когда меняются строки или лидер.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeymapView {
    pub version: u64,
    pub leader: String,
    pub bindings: Vec<KeymapRow>,
    /// Диагностика последнего разбора `keymap.toml`.
    pub diagnostics: Vec<KeymapDiagnostic>,
}

/// Строка таблицы: контекст, нормализованная последовательность, действие, `args` и источник.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeymapRow {
    pub context: String,
    pub sequence: String,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Value>,
    pub source: KeymapSource,
}

/// Откуда строка таблицы.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeymapSource {
    Default,
    File,
}

impl KeymapSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::File => "file",
        }
    }
}

/// Запись диагностики: номер строки файла (у нечитаемого файла его нет), вид, причина и готовое
/// сообщение строки статуса.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeymapDiagnostic {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub kind: String,
    pub reason: String,
    pub message: String,
}

/// Набор эффектов правки: цель, новая привязка, все снимаемые привязки с контекстами и отпечаток
/// набора. Отпечаток подтверждает замену: `keymap.bind` с `replace` и этим `base`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeymapEffects {
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Value>,
    /// Новая привязка; у снятия её нет.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub write: Option<KeymapWrite>,
    /// Действующие привязки цели, которые правка снимает.
    pub replaced: Vec<KeymapRow>,
    /// Привязки, которые снимает замена, в порядке редактора.
    pub conflicts: Vec<KeymapConflict>,
    pub fingerprint: String,
}

/// Новая привязка: контекст записи и последовательность с раскрытым лидером.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeymapWrite {
    pub context: String,
    pub sequence: String,
}

/// Конфликтующая привязка. `own` — привязка той же цели в соседнем контексте цепочки поиска.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeymapConflict {
    pub context: String,
    pub sequence: String,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Value>,
    pub source: KeymapSource,
    pub own: bool,
}

/// Ответ `keymap.bind` и `keymap.unbind`: применённый набор эффектов и таблица после применения.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeymapEdited {
    pub effects: KeymapEffects,
    pub keymap: KeymapView,
}

/// Отказ записи `keymap.toml`: таблица и файл прежние. Текст отказа готовит владелец.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeymapRefusal {
    /// Конфликт без замены (`stale == false`) или отпечаток `base` разошёлся с набором по файлу на
    /// момент записи (`stale == true`): набор для подтверждения.
    Conflict {
        message: String,
        effects: Box<KeymapEffects>,
        stale: bool,
    },
    /// Последовательность занята привязкой вне таблицы редактора.
    Foreign { message: String, binding: KeymapRow },
    /// Сочетание системы (`chord`) или пересечение с действующим аккордом выхода (`binding`).
    Reserved {
        message: String,
        chord: Option<String>,
        binding: Option<KeymapRow>,
    },
    /// Пересечение с клавишей панели.
    PanelOverlap { message: String, binding: KeymapRow },
    /// Больше четырёх аккордов: число аккордов записи.
    TooLong { message: String, chords: usize },
    /// Аккорд выхода — не одно сочетание с `Cmd` или `Ctrl`, или его привязку снимают.
    ExitChord(String),
    /// Файл нечитаем: запись его не перезаписывает.
    Unreadable(String),
    /// Ошибка ввода-вывода, ссылка в никуда или путь, часть которого — не каталог.
    WriteFailed(String),
    /// Текст правки не выполнил постусловия.
    EditFailed(String),
    /// Цель вне таблицы редактора, неразборная последовательность или пустая запись.
    InvalidArgument(String),
    /// Служба keymap остановлена.
    Unavailable(String),
}

fn detail<T: Serialize>(details: &mut Map<String, Value>, key: &str, value: &T) {
    if let Ok(value) = serde_json::to_value(value) {
        details.insert(key.to_owned(), value);
    }
}

impl From<KeymapRefusal> for ControlError {
    fn from(refusal: KeymapRefusal) -> Self {
        let mut details = Map::new();
        let (code, message) = match refusal {
            KeymapRefusal::Conflict {
                message,
                effects,
                stale,
            } => {
                detail(&mut details, "effects", &effects);
                detail(&mut details, "stale", &stale);
                (ControlErrorCode::KeymapConflict, message)
            }
            KeymapRefusal::Foreign { message, binding } => {
                detail(&mut details, "binding", &binding);
                (ControlErrorCode::KeymapForeignBinding, message)
            }
            KeymapRefusal::Reserved {
                message,
                chord,
                binding,
            } => {
                if let Some(chord) = chord {
                    detail(&mut details, "chord", &chord);
                }
                if let Some(binding) = binding {
                    detail(&mut details, "binding", &binding);
                }
                (ControlErrorCode::KeymapReserved, message)
            }
            KeymapRefusal::PanelOverlap { message, binding } => {
                detail(&mut details, "binding", &binding);
                (ControlErrorCode::KeymapPanelOverlap, message)
            }
            KeymapRefusal::TooLong { message, chords } => {
                detail(&mut details, "chords", &chords);
                (ControlErrorCode::KeymapTooLong, message)
            }
            KeymapRefusal::ExitChord(message) => (ControlErrorCode::KeymapExitChord, message),
            KeymapRefusal::Unreadable(message) => (ControlErrorCode::KeymapUnreadable, message),
            KeymapRefusal::WriteFailed(message) => (ControlErrorCode::KeymapWriteFailed, message),
            KeymapRefusal::EditFailed(message) => (ControlErrorCode::KeymapEditFailed, message),
            KeymapRefusal::InvalidArgument(message) => (ControlErrorCode::InvalidArgument, message),
            KeymapRefusal::Unavailable(message) => {
                return Self::unavailable(message);
            }
        };
        Self::new(code, message, details)
    }
}

/// Порт службы keymap владельца. Сервер отвечает из снимка без ядра и без главного потока.
pub trait KeymapHandler: Send + Sync + 'static {
    /// Снимок службы: сервер берёт из него только представление таблицы.
    type Snapshot: AsRef<KeymapView> + Send + Sync + 'static;

    /// Получатель снимков: текущий снимок лежит в нём сразу.
    fn watch(&self) -> watch::Receiver<Arc<Self::Snapshot>>;

    /// Применить `keymap.toml` и вернуть снимок после применения.
    fn reload(&self) -> impl Future<Output = Arc<Self::Snapshot>> + Send;

    /// Записать изменение привязок в `keymap.toml` и ответить после того, как снимок опубликован
    /// и применён окном (ADR-0007, «Ответ после применения»).
    fn edit(
        &self,
        edit: KeymapEdit,
    ) -> impl Future<Output = Result<KeymapEdited, KeymapRefusal>> + Send;
}

impl AsRef<Self> for KeymapView {
    fn as_ref(&self) -> &Self {
        self
    }
}

/// Владелец без службы keymap: пустая таблица версии 0, которая не меняется, запись — `unavailable`.
#[derive(Clone, Debug)]
pub struct WithoutKeymap(watch::Sender<Arc<KeymapView>>);

impl Default for WithoutKeymap {
    fn default() -> Self {
        Self(watch::Sender::new(Arc::default()))
    }
}

impl KeymapHandler for WithoutKeymap {
    type Snapshot = KeymapView;

    fn watch(&self) -> watch::Receiver<Arc<KeymapView>> {
        self.0.subscribe()
    }

    fn reload(&self) -> impl Future<Output = Arc<KeymapView>> + Send {
        ready(Arc::clone(&self.0.borrow()))
    }

    fn edit(
        &self,
        _edit: KeymapEdit,
    ) -> impl Future<Output = Result<KeymapEdited, KeymapRefusal>> + Send {
        ready(Err(KeymapRefusal::Unavailable(
            "у владельца нет службы keymap".to_owned(),
        )))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn requests_are_single_key_objects_with_empty_bodies() {
        let cases = [
            (KeymapRequest::Query, "query.keymap"),
            (KeymapRequest::Reload, "keymap.reload"),
            (KeymapRequest::Subscribe, "keymap.subscribe"),
        ];
        for (request, name) in cases {
            assert_eq!(request.name(), name);
            let wire = json!({ name: {} });
            assert_eq!(serde_json::to_value(&request).unwrap(), wire);
            assert_eq!(
                serde_json::from_value::<KeymapRequest>(wire).unwrap(),
                request
            );
            let extra = json!({ name: { "x": 1 } });
            assert!(serde_json::from_value::<KeymapRequest>(extra).is_err());
        }
        assert!(serde_json::from_value::<KeymapRequest>(json!({ "keymap.drop": {} })).is_err());
    }

    #[test]
    fn view_round_trips_and_omits_absent_fields() {
        let view = KeymapView {
            version: 3,
            leader: "Space".to_owned(),
            bindings: vec![
                KeymapRow {
                    context: "navigation".to_owned(),
                    sequence: "Ctrl-w v".to_owned(),
                    action: "layout.split".to_owned(),
                    args: Some(json!({ "axis": "row" })),
                    source: KeymapSource::Default,
                },
                KeymapRow {
                    context: "global".to_owned(),
                    sequence: "Cmd-Alt-b".to_owned(),
                    action: "layout.toggle.bottom".to_owned(),
                    args: None,
                    source: KeymapSource::File,
                },
            ],
            diagnostics: vec![KeymapDiagnostic {
                line: None,
                kind: "unreadable".to_owned(),
                reason: "строка 2".to_owned(),
                message: "keymap.toml не прочитан".to_owned(),
            }],
        };
        let wire = serde_json::to_value(&view).unwrap();
        assert_eq!(wire["bindings"][1].get("args"), None);
        assert_eq!(wire["bindings"][1]["source"], "file");
        assert_eq!(wire["diagnostics"][0].get("line"), None);
        assert_eq!(serde_json::from_value::<KeymapView>(wire).unwrap(), view);
    }

    fn bind(replace: KeymapReplace) -> KeymapRequest {
        KeymapRequest::Edit(KeymapEdit::Bind(KeymapBind {
            action: "layout.split".to_owned(),
            args: Some(json!({ "axis": "row" })),
            sequence: "<leader>z v".to_owned(),
            replace,
        }))
    }

    #[test]
    fn edit_requests_carry_replace_and_base_as_given() {
        let cases = [
            (
                bind(KeymapReplace::No),
                json!({ "keymap.bind": {
                    "action": "layout.split", "args": { "axis": "row" }, "sequence": "<leader>z v"
                } }),
            ),
            (
                bind(KeymapReplace::Current),
                json!({ "keymap.bind": {
                    "action": "layout.split", "args": { "axis": "row" }, "sequence": "<leader>z v",
                    "replace": true
                } }),
            ),
            (
                bind(KeymapReplace::Base("00ff".to_owned())),
                json!({ "keymap.bind": {
                    "action": "layout.split", "args": { "axis": "row" }, "sequence": "<leader>z v",
                    "replace": true, "base": "00ff"
                } }),
            ),
            (
                KeymapRequest::Edit(KeymapEdit::Unbind(KeymapUnbind {
                    action: "palette.open".to_owned(),
                    args: None,
                })),
                json!({ "keymap.unbind": { "action": "palette.open" } }),
            ),
        ];
        for (request, wire) in cases {
            assert_eq!(serde_json::to_value(&request).unwrap(), wire);
            assert_eq!(
                serde_json::from_value::<KeymapRequest>(wire).unwrap(),
                request
            );
        }
        assert_eq!(bind(KeymapReplace::No).name(), "keymap.bind");
        // `replace: false` равно его отсутствию.
        let explicit = json!({ "keymap.bind": {
            "action": "layout.split", "args": { "axis": "row" }, "sequence": "<leader>z v",
            "replace": false
        } });
        assert_eq!(
            serde_json::from_value::<KeymapRequest>(explicit).unwrap(),
            bind(KeymapReplace::No)
        );
        for wrong in [
            json!({ "keymap.bind": { "action": "a", "sequence": "x", "base": "00ff" } }),
            json!({ "keymap.bind": { "action": "a", "sequence": "x", "extra": 1 } }),
            json!({ "keymap.bind": { "action": "a" } }),
            json!({ "keymap.unbind": { "action": "a", "sequence": "x" } }),
            json!({ "keymap.unbind": {} }),
        ] {
            assert!(
                serde_json::from_value::<KeymapRequest>(wrong.clone()).is_err(),
                "{wrong}"
            );
        }
    }

    fn row(context: &str, sequence: &str, action: &str) -> KeymapRow {
        KeymapRow {
            context: context.to_owned(),
            sequence: sequence.to_owned(),
            action: action.to_owned(),
            args: None,
            source: KeymapSource::Default,
        }
    }

    #[test]
    fn refusals_become_errors_with_their_codes_and_details() {
        let effects = KeymapEffects {
            action: "palette.open".to_owned(),
            args: None,
            write: Some(KeymapWrite {
                context: "global".to_owned(),
                sequence: "Cmd-p".to_owned(),
            }),
            replaced: vec![row("global", "Cmd-k", "palette.open")],
            conflicts: vec![KeymapConflict {
                context: "global".to_owned(),
                sequence: "Cmd-p".to_owned(),
                action: "project.picker".to_owned(),
                args: None,
                source: KeymapSource::Default,
                own: false,
            }],
            fingerprint: "0123456789abcdef".to_owned(),
        };
        let conflict = ControlError::from(KeymapRefusal::Conflict {
            message: "занято".to_owned(),
            effects: Box::new(effects.clone()),
            stale: true,
        });
        assert_eq!(conflict.code(), ControlErrorCode::KeymapConflict);
        assert_eq!(conflict.message(), "занято");
        assert_eq!(
            conflict.detail("effects"),
            Some(&serde_json::to_value(&effects).unwrap())
        );
        assert_eq!(conflict.detail("stale"), Some(&json!(true)));

        let binding = row("navigation", "Cmd-1", "workspace.focus.index");
        let cases = [
            (
                KeymapRefusal::Foreign {
                    message: "чужая".to_owned(),
                    binding: binding.clone(),
                },
                ControlErrorCode::KeymapForeignBinding,
                Some(("binding", serde_json::to_value(&binding).unwrap())),
            ),
            (
                KeymapRefusal::Reserved {
                    message: "система".to_owned(),
                    chord: Some("Cmd-Tab".to_owned()),
                    binding: None,
                },
                ControlErrorCode::KeymapReserved,
                Some(("chord", json!("Cmd-Tab"))),
            ),
            (
                KeymapRefusal::PanelOverlap {
                    message: "панель".to_owned(),
                    binding: binding.clone(),
                },
                ControlErrorCode::KeymapPanelOverlap,
                Some(("binding", serde_json::to_value(&binding).unwrap())),
            ),
            (
                KeymapRefusal::TooLong {
                    message: "длинно".to_owned(),
                    chords: 5,
                },
                ControlErrorCode::KeymapTooLong,
                Some(("chords", json!(5))),
            ),
            (
                KeymapRefusal::ExitChord("выход".to_owned()),
                ControlErrorCode::KeymapExitChord,
                None,
            ),
            (
                KeymapRefusal::Unreadable("нечитаем".to_owned()),
                ControlErrorCode::KeymapUnreadable,
                None,
            ),
            (
                KeymapRefusal::WriteFailed("ссылка".to_owned()),
                ControlErrorCode::KeymapWriteFailed,
                None,
            ),
            (
                KeymapRefusal::EditFailed("постусловия".to_owned()),
                ControlErrorCode::KeymapEditFailed,
                None,
            ),
            (
                KeymapRefusal::InvalidArgument("цель".to_owned()),
                ControlErrorCode::InvalidArgument,
                None,
            ),
            (
                KeymapRefusal::Unavailable("остановлена".to_owned()),
                ControlErrorCode::Unavailable,
                None,
            ),
        ];
        for (refusal, code, detail) in cases {
            let error = ControlError::from(refusal);
            assert_eq!(error.code(), code);
            assert!(!error.message().is_empty());
            if let Some((key, value)) = detail {
                assert_eq!(error.detail(key), Some(&value), "{code}");
            }
        }
    }

    #[tokio::test]
    async fn owner_without_keymap_serves_an_empty_table() {
        let port = WithoutKeymap::default();
        assert_eq!(**port.watch().borrow(), KeymapView::default());
        assert_eq!(*port.reload().await, KeymapView::default());
        let edit = KeymapEdit::Unbind(KeymapUnbind {
            action: "palette.open".to_owned(),
            args: None,
        });
        assert!(matches!(
            port.edit(edit).await,
            Err(KeymapRefusal::Unavailable(_))
        ));
    }
}
