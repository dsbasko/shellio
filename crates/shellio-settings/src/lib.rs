//! Чистая модель настроек (ADR-0018, «Уточнено в P1.8 (планирование): настройки»): параметры
//! `settings.toml`, их значения по умолчанию и полные имена, разбор файла с диагностикой и
//! неизменяемый снимок с версией, правка одного параметра в тексте файла.
//!
//! Файл дополняет умолчания. Нечитаемый TOML оставляет прежний снимок целиком, неверное значение
//! отключает только свой параметр, неизвестные таблица и ключ дают диагностику. Версия действует в
//! пределах процесса и растёт только при смене значений.

#![forbid(unsafe_code)]

mod edit;
mod parse;

use std::fmt;

use serde::{Serialize, Serializer};

pub use edit::{EditError, edit};

/// Имя файла настроек в каталоге конфигурации профиля.
pub const FILE_NAME: &str = "settings.toml";

/// Выбор оформления окна.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// Значение в файле.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|theme| theme.as_str() == text)
    }
}

/// Параметр `settings.toml`. Полное имя — `<таблица>.<ключ>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    AppearanceTheme,
    WorkspacesCrossAttention,
}

impl Key {
    pub const ALL: [Self; 2] = [Self::AppearanceTheme, Self::WorkspacesCrossAttention];

    /// Таблица файла, в которой лежит параметр.
    pub fn table(self) -> &'static str {
        match self {
            Self::AppearanceTheme => "appearance",
            Self::WorkspacesCrossAttention => "workspaces",
        }
    }

    /// Ключ параметра внутри таблицы.
    pub fn key(self) -> &'static str {
        match self {
            Self::AppearanceTheme => "theme",
            Self::WorkspacesCrossAttention => "cross_attention",
        }
    }

    /// Полное имя: `appearance.theme`.
    pub fn name(self) -> &'static str {
        match self {
            Self::AppearanceTheme => "appearance.theme",
            Self::WorkspacesCrossAttention => "workspaces.cross_attention",
        }
    }

    /// Параметр по полному имени.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|key| key.name() == name)
    }

    /// Параметр по таблице и ключу файла.
    pub fn lookup(table: &str, key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|known| known.table() == table && known.key() == key)
    }

    /// Подходит ли значение параметру по виду.
    pub fn accepts(self, value: Value) -> bool {
        match (self, value) {
            (Self::AppearanceTheme, Value::Theme(_))
            | (Self::WorkspacesCrossAttention, Value::Bool(_)) => true,
            (Self::AppearanceTheme, Value::Bool(_))
            | (Self::WorkspacesCrossAttention, Value::Theme(_)) => false,
        }
    }

    /// Какие значения принимает параметр: текст отказа и диагностики.
    pub fn expected(self) -> &'static str {
        match self {
            Self::AppearanceTheme => "system, light или dark",
            Self::WorkspacesCrossAttention => "true или false",
        }
    }

    pub fn default_value(self) -> Value {
        match self {
            Self::AppearanceTheme => Value::Theme(Theme::default()),
            Self::WorkspacesCrossAttention => Value::Bool(false),
        }
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl Serialize for Key {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

/// Значение параметра. Вид значения задаёт параметр.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Theme(Theme),
    Bool(bool),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Theme(theme) => f.write_str(theme.as_str()),
            Self::Bool(value) => write!(f, "{value}"),
        }
    }
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Theme(theme) => theme.serialize(serializer),
            Self::Bool(value) => serializer.serialize_bool(*value),
        }
    }
}

/// Откуда взято действующее значение.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Default,
    File,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry<T> {
    value: T,
    source: Source,
}

impl<T: Default> Default for Entry<T> {
    fn default() -> Self {
        Self {
            value: T::default(),
            source: Source::Default,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Values {
    theme: Entry<Theme>,
    cross_attention: Entry<bool>,
}

impl Values {
    fn same_values(&self, other: &Self) -> bool {
        self.theme.value == other.theme.value
            && self.cross_attention.value == other.cross_attention.value
    }

    /// Значение того же параметра из `from`.
    fn keep(&mut self, key: Key, from: &Self) {
        match key {
            Key::AppearanceTheme => self.theme = from.theme,
            Key::WorkspacesCrossAttention => self.cross_attention = from.cross_attention,
        }
    }
}

/// Вид находки разбора.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticKind {
    /// Файл не разобран как TOML или не прочитан: действуют прежние настройки.
    Unreadable,
    /// Значение известного параметра не подходит: действует прежнее значение.
    BadValue,
    UnknownKey,
    UnknownTable,
}

/// Находка последнего разбора `settings.toml`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    /// Номер строки файла с единицы. У файла, который не прочитан, его нет.
    pub line: Option<u32>,
    pub kind: DiagnosticKind,
    pub reason: String,
}

impl Diagnostic {
    /// Сообщение строки статуса. Путь к файлу в него не входит.
    pub fn message(&self) -> String {
        let place = self
            .line
            .map(|line| format!("строка {line}: "))
            .unwrap_or_default();
        match self.kind {
            DiagnosticKind::Unreadable => format!(
                "{FILE_NAME} не прочитан: {place}{} — действуют прежние настройки",
                self.reason
            ),
            DiagnosticKind::BadValue
            | DiagnosticKind::UnknownKey
            | DiagnosticKind::UnknownTable => match self.line {
                Some(line) => format!(
                    "{FILE_NAME}, строка {line}: {} — параметр пропущен",
                    self.reason
                ),
                None => format!("{FILE_NAME}: {} — параметр пропущен", self.reason),
            },
        }
    }
}

/// Неизменяемый снимок действующих настроек с версией и диагностикой последнего разбора.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    version: u64,
    values: Values,
    diagnostics: Vec<Diagnostic>,
}

impl Default for Settings {
    fn default() -> Self {
        Self::new()
    }
}

impl Settings {
    /// Значения по умолчанию, версия 1, без диагностики.
    pub fn new() -> Self {
        Self {
            version: 1,
            values: Values::default(),
            diagnostics: Vec::new(),
        }
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn theme(&self) -> Theme {
        self.values.theme.value
    }

    pub fn cross_attention(&self) -> bool {
        self.values.cross_attention.value
    }

    pub fn value(&self, key: Key) -> Value {
        match key {
            Key::AppearanceTheme => Value::Theme(self.values.theme.value),
            Key::WorkspacesCrossAttention => Value::Bool(self.values.cross_attention.value),
        }
    }

    pub fn source(&self, key: Key) -> Source {
        match key {
            Key::AppearanceTheme => self.values.theme.source,
            Key::WorkspacesCrossAttention => self.values.cross_attention.source,
        }
    }

    /// Находки последнего разбора по возрастанию строки.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Следующий снимок по содержимому файла. `None` — файла нет: значения по умолчанию без
    /// диагностики.
    pub fn apply(&self, file: Option<&str>) -> Self {
        match file {
            None => self.next(Values::default(), Vec::new()),
            Some(text) => parse::apply(self, text),
        }
    }

    /// Файл не прочитан: значения и версия прежние, диагностика — одна запись с причиной.
    pub fn rejected(&self, reason: impl Into<String>) -> Self {
        self.rejected_at(None, reason)
    }

    fn rejected_at(&self, line: Option<u32>, reason: impl Into<String>) -> Self {
        Self {
            diagnostics: vec![Diagnostic {
                line,
                kind: DiagnosticKind::Unreadable,
                reason: reason.into(),
            }],
            ..self.clone()
        }
    }

    /// Те же значения и те же находки без учёта строк. Источник значения не сравнивается: файл без
    /// параметра и файл с его значением по умолчанию действуют одинаково.
    pub fn same_effect(&self, other: &Self) -> bool {
        let finding = |diagnostic: &Diagnostic| (diagnostic.kind, diagnostic.reason.clone());
        self.values.same_values(&other.values)
            && self
                .diagnostics
                .iter()
                .map(finding)
                .eq(other.diagnostics.iter().map(finding))
    }

    fn next(&self, values: Values, mut diagnostics: Vec<Diagnostic>) -> Self {
        diagnostics.sort_by_key(|diagnostic| diagnostic.line);
        let changed = !self.values.same_values(&values);
        Self {
            version: self.version + u64::from(changed),
            values,
            diagnostics,
        }
    }
}
