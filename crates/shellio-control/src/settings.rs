//! Запрос `settings` протокола (ADR-0007, «Уточнено в P1.8 (планирование): настройки»): чтение
//! действующих настроек `settings.toml`, изменение параметра, перечитывание файла и подписка.
//!
//! Кадр запроса — объект с одним ключом, именем запроса: `{"query.settings": {}}`,
//! `{"settings.set": {"key": <параметр>, "value": <значение>}}`, `{"settings.reload": {}}`,
//! `{"settings.subscribe": {}}`. Настройки живут вне ядра: ответ лежит под ключом `settings`
//! значения `ok`, кадр подписки — под ключом `settings` кадра.
//!
//! Имя параметра и значение провод не разбирает: неизвестный параметр и значение не того вида —
//! отказ `invalid_argument` владельца, а не `malformed_request`.

use std::future::{Future, ready};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::watch;

/// Срок ответа службы настроек: запись файла и применение снимка к окну. По сроку — `unavailable`.
pub const SETTINGS_TIMEOUT: Duration = Duration::from_secs(3);

/// Запрос `settings`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "WireSettingsRequest", into = "WireSettingsRequest")]
pub enum SettingsRequest {
    /// `query.settings`: действующие настройки.
    Query,
    /// `settings.set`: записать значение параметра `key` в файл. Ответ — применённый снимок.
    Set { key: String, value: Value },
    /// `settings.reload`: применить `settings.toml` сейчас. Ответ — снимок после применения.
    Reload,
    /// `settings.subscribe`: поток полных снимков, первый — сразу.
    Subscribe,
}

impl SettingsRequest {
    /// Стабильное имя запроса.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Query => "query.settings",
            Self::Set { .. } => "settings.set",
            Self::Reload => "settings.reload",
            Self::Subscribe => "settings.subscribe",
        }
    }
}

/// Пустое тело запроса: единичный вариант serde пропускал бы лишние поля.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SetBody {
    key: String,
    value: Value,
}

#[derive(Serialize, Deserialize)]
enum WireSettingsRequest {
    #[serde(rename = "query.settings")]
    Query(Empty),
    #[serde(rename = "settings.set")]
    Set(SetBody),
    #[serde(rename = "settings.reload")]
    Reload(Empty),
    #[serde(rename = "settings.subscribe")]
    Subscribe(Empty),
}

impl From<WireSettingsRequest> for SettingsRequest {
    fn from(wire: WireSettingsRequest) -> Self {
        match wire {
            WireSettingsRequest::Query(Empty {}) => Self::Query,
            WireSettingsRequest::Set(SetBody { key, value }) => Self::Set { key, value },
            WireSettingsRequest::Reload(Empty {}) => Self::Reload,
            WireSettingsRequest::Subscribe(Empty {}) => Self::Subscribe,
        }
    }
}

impl From<SettingsRequest> for WireSettingsRequest {
    fn from(request: SettingsRequest) -> Self {
        match request {
            SettingsRequest::Query => Self::Query(Empty {}),
            SettingsRequest::Set { key, value } => Self::Set(SetBody { key, value }),
            SettingsRequest::Reload => Self::Reload(Empty {}),
            SettingsRequest::Subscribe => Self::Subscribe(Empty {}),
        }
    }
}

/// Действующие настройки: ответ `query.settings`, `settings.set` и `settings.reload`, кадр
/// подписки.
///
/// Версия действует в пределах процесса владельца и растёт, когда меняются значения.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsView {
    pub version: u64,
    /// Параметры в порядке модели настроек.
    pub values: Vec<SettingView>,
    /// Диагностика последнего разбора `settings.toml`.
    pub diagnostics: Vec<SettingsDiagnostic>,
}

impl SettingsView {
    /// Параметр с полным именем `key`.
    pub fn get(&self, key: &str) -> Option<&SettingView> {
        self.values.iter().find(|setting| setting.key == key)
    }
}

/// Параметр: полное имя, значение TOML в виде JSON и источник.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingView {
    pub key: String,
    pub value: Value,
    pub source: SettingSource,
}

/// Откуда действующее значение параметра.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingSource {
    Default,
    File,
}

impl SettingSource {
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
pub struct SettingsDiagnostic {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub kind: String,
    pub reason: String,
    pub message: String,
}

/// Отказ изменения настроек: настройки и файл прежние.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsRefusal {
    /// Файл нечитаем: запись его не перезаписывает.
    Unreadable(String),
    /// Ошибка ввода-вывода, ссылка в никуда или путь, часть которого — не каталог.
    WriteFailed(String),
    /// Неизвестный параметр или значение не того вида.
    InvalidArgument(String),
    /// Служба настроек остановлена.
    Unavailable(String),
}

/// Порт службы настроек владельца. Сервер отвечает без ядра; снимок переводит в представление
/// сам порт, потому что тип снимка ему не принадлежит.
pub trait SettingsHandler: Send + Sync + 'static {
    /// Снимок службы.
    type Snapshot: Send + Sync + 'static;

    /// Представление снимка для провода.
    fn view(snapshot: &Self::Snapshot) -> SettingsView;

    /// Получатель снимков: текущий снимок лежит в нём сразу.
    fn watch(&self) -> watch::Receiver<Arc<Self::Snapshot>>;

    /// Применить `settings.toml` и вернуть снимок, когда он применён.
    fn reload(&self) -> impl Future<Output = Arc<Self::Snapshot>> + Send;

    /// Записать значение `value` параметра `key` и вернуть снимок, когда он применён.
    fn set(
        &self,
        key: String,
        value: Value,
    ) -> impl Future<Output = Result<Arc<Self::Snapshot>, SettingsRefusal>> + Send;
}

/// Владелец без службы настроек: пустой снимок версии 0, изменение — `unavailable`.
#[derive(Clone, Debug)]
pub struct WithoutSettings(watch::Sender<Arc<SettingsView>>);

impl Default for WithoutSettings {
    fn default() -> Self {
        Self(watch::Sender::new(Arc::default()))
    }
}

impl SettingsHandler for WithoutSettings {
    type Snapshot = SettingsView;

    fn view(snapshot: &SettingsView) -> SettingsView {
        snapshot.clone()
    }

    fn watch(&self) -> watch::Receiver<Arc<SettingsView>> {
        self.0.subscribe()
    }

    fn reload(&self) -> impl Future<Output = Arc<SettingsView>> + Send {
        ready(Arc::clone(&self.0.borrow()))
    }

    fn set(
        &self,
        _key: String,
        _value: Value,
    ) -> impl Future<Output = Result<Arc<SettingsView>, SettingsRefusal>> + Send {
        ready(Err(SettingsRefusal::Unavailable(
            "у владельца нет службы настроек".to_owned(),
        )))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn requests_are_single_key_objects() {
        let cases = [
            (SettingsRequest::Query, "query.settings", json!({})),
            (SettingsRequest::Reload, "settings.reload", json!({})),
            (SettingsRequest::Subscribe, "settings.subscribe", json!({})),
            (
                SettingsRequest::Set {
                    key: "appearance.theme".to_owned(),
                    value: json!("dark"),
                },
                "settings.set",
                json!({ "key": "appearance.theme", "value": "dark" }),
            ),
        ];
        for (request, name, body) in cases {
            assert_eq!(request.name(), name);
            let wire = json!({ name: body });
            assert_eq!(serde_json::to_value(&request).unwrap(), wire);
            assert_eq!(
                serde_json::from_value::<SettingsRequest>(wire).unwrap(),
                request
            );
        }
        for extra in [
            json!({ "query.settings": { "x": 1 } }),
            json!({ "settings.set": { "key": "a.b", "value": 1, "x": 1 } }),
            json!({ "settings.set": { "key": "a.b" } }),
            json!({ "settings.drop": {} }),
        ] {
            assert!(
                serde_json::from_value::<SettingsRequest>(extra.clone()).is_err(),
                "{extra}"
            );
        }
    }

    #[test]
    fn unknown_keys_and_values_pass_the_wire() {
        let wire = json!({ "settings.set": { "key": "nobody.knows", "value": [1] } });
        assert_eq!(
            serde_json::from_value::<SettingsRequest>(wire).unwrap(),
            SettingsRequest::Set {
                key: "nobody.knows".to_owned(),
                value: json!([1]),
            }
        );
    }

    #[test]
    fn view_round_trips_and_omits_absent_line() {
        let view = SettingsView {
            version: 2,
            values: vec![
                SettingView {
                    key: "appearance.theme".to_owned(),
                    value: json!("dark"),
                    source: SettingSource::File,
                },
                SettingView {
                    key: "workspaces.cross_attention".to_owned(),
                    value: json!(false),
                    source: SettingSource::Default,
                },
            ],
            diagnostics: vec![SettingsDiagnostic {
                line: None,
                kind: "unreadable".to_owned(),
                reason: "ссылка ведёт в никуда".to_owned(),
                message: "settings.toml не прочитан".to_owned(),
            }],
        };
        let wire = serde_json::to_value(&view).unwrap();
        assert_eq!(wire["values"][0]["source"], "file");
        assert_eq!(wire["diagnostics"][0].get("line"), None);
        assert_eq!(
            view.get("workspaces.cross_attention").unwrap().value,
            json!(false)
        );
        assert_eq!(view.get("nobody"), None);
        assert_eq!(serde_json::from_value::<SettingsView>(wire).unwrap(), view);
    }

    #[tokio::test]
    async fn owner_without_settings_serves_an_empty_view_and_refuses_changes() {
        let port = WithoutSettings::default();
        assert_eq!(**port.watch().borrow(), SettingsView::default());
        assert_eq!(*port.reload().await, SettingsView::default());
        assert!(matches!(
            port.set("appearance.theme".to_owned(), json!("dark")).await,
            Err(SettingsRefusal::Unavailable(_))
        ));
    }
}
