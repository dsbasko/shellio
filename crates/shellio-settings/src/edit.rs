//! Правка одного параметра в тексте `settings.toml` по правилу «Запись» плана `settings-panel`:
//! меняется только свой ключ, комментарии, порядок, пробелы и чужие таблицы и ключи остаются.

use std::fmt;

use toml_edit::{DocumentMut, Item, Table};

use crate::parse::line_at;
use crate::{DiagnosticKind, Key, Settings, Source, Value};

/// Отказ правки. Файл при отказе не перезаписывается.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    /// Текст файла не разобран как TOML.
    Unreadable { line: Option<u32>, reason: String },
    /// Значение не того вида для параметра.
    WrongKind { key: Key, value: Value },
    /// Устройство файла не даёт записать параметр, не трогая чужого: например, имя таблицы
    /// параметра занято значением не таблицы. Текст после правки не дал бы нового значения.
    Conflict { key: Key, reason: String },
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable {
                line: Some(line),
                reason,
            } => write!(f, "строка {line}: {reason}"),
            Self::Unreadable { line: None, reason } => f.write_str(reason),
            Self::WrongKind { key, value } => {
                write!(
                    f,
                    "{key}: значение «{value}» не того вида, ожидается {}",
                    expected(*key)
                )
            }
            Self::Conflict { reason, .. } => f.write_str(reason),
        }
    }
}

impl std::error::Error for EditError {}

fn expected(key: Key) -> &'static str {
    match key {
        Key::AppearanceTheme => "system, light или dark",
        Key::WorkspacesCrossAttention => "true или false",
    }
}

fn accepts(key: Key, value: Value) -> bool {
    match (key, value) {
        (Key::AppearanceTheme, Value::Theme(_))
        | (Key::WorkspacesCrossAttention, Value::Bool(_)) => true,
        (Key::AppearanceTheme, Value::Bool(_))
        | (Key::WorkspacesCrossAttention, Value::Theme(_)) => false,
    }
}

fn to_toml(value: Value) -> toml_edit::Value {
    match value {
        Value::Theme(theme) => theme.as_str().into(),
        Value::Bool(on) => on.into(),
    }
}

/// Записывает новое значение на место прежнего. Равное значение не трогается. Пробелы вокруг
/// значения, комментарий в конце строки и вид кавычек строки остаются.
fn replace(item: &mut Item, value: toml_edit::Value) {
    let Some(old) = item.as_value_mut() else {
        *item = Item::Value(value);
        return;
    };
    let value = match (&*old, value) {
        (toml_edit::Value::String(was), toml_edit::Value::String(new))
            if was.value() == new.value() =>
        {
            return;
        }
        (toml_edit::Value::Boolean(was), toml_edit::Value::Boolean(new))
            if was.value() == new.value() =>
        {
            return;
        }
        (toml_edit::Value::String(was), toml_edit::Value::String(new))
            if was.display_repr().starts_with('\'') =>
        {
            format!("'{}'", new.value())
                .parse()
                .unwrap_or(toml_edit::Value::String(new))
        }
        (_, value) => value,
    };
    let decor = old.decor().clone();
    *old = value;
    *old.decor_mut() = decor;
}

/// Новый текст файла, в котором `key` равен `value`. `file` — текст, прочитанный прямо перед
/// записью, `None` — файла нет. Недостающая таблица добавляется в конец файла. Результат проходит
/// общий разбор: параметр в нём читается с новым значением.
pub fn edit(file: Option<&str>, key: Key, value: Value) -> Result<String, EditError> {
    if !accepts(key, value) {
        return Err(EditError::WrongKind { key, value });
    }
    let text = file.unwrap_or("");
    let mut document: DocumentMut =
        text.parse()
            .map_err(|error: toml_edit::TomlError| EditError::Unreadable {
                line: error.span().map(|span| line_at(text, span.start)),
                reason: error.message().to_owned(),
            })?;

    let had_table = document.as_table().contains_key(key.table());
    if !had_table {
        // Хвост документа — пробелы и комментарии после последнего ключа — печатается после всех
        // таблиц: он переходит в начало новой таблицы, чтобы прежний текст остался её началом.
        let mut prefix = document.trailing().as_str().unwrap_or_default().to_owned();
        if !text.trim().is_empty() {
            prefix.push('\n');
        }
        document.set_trailing("");
        let mut table = Table::new();
        table.decor_mut().set_prefix(prefix);
        document.insert(key.table(), Item::Table(table));
    }
    let conflict = || EditError::Conflict {
        key,
        reason: format!("«{}» должна быть таблицей", key.table()),
    };
    let item = document.get_mut(key.table()).ok_or_else(conflict)?;
    if let Some(table) = item.as_table_mut()
        && table.is_implicit()
    {
        table.set_implicit(false);
    }
    let table = item.as_table_like_mut().ok_or_else(conflict)?;
    match table.get_mut(key.key()) {
        Some(item) => replace(item, to_toml(value)),
        None => {
            table.insert(key.key(), Item::Value(to_toml(value)));
        }
    }

    let result = keep_line_endings(text, document.to_string());
    check(&result, key, value)?;
    Ok(result)
}

/// Концы строк файла остаются: `toml_edit` печатает `\n`, файл с `\r\n` получает `\r\n` во всех
/// строках. Файл без перевода строки в конце остаётся без него, дописанная к нему таблица
/// начинается с новой строки.
fn keep_line_endings(text: &str, result: String) -> String {
    let mut result = result.replace("\r\n", "\n");
    let original = text.replace("\r\n", "\n");
    if !original.is_empty() && !original.ends_with('\n') {
        if let Some(tail) = result.strip_prefix(&original)
            && !tail.is_empty()
            && !tail.starts_with('\n')
        {
            result = format!("{original}\n{tail}");
        }
        while result.ends_with('\n') {
            result.pop();
        }
    }
    if text.contains("\r\n") {
        result = result.replace('\n', "\r\n");
    }
    result
}

/// Общий разбор результата: текст читается, параметр взят из файла с новым значением.
fn check(result: &str, key: Key, value: Value) -> Result<(), EditError> {
    let parsed = Settings::new().apply(Some(result));
    let unreadable = parsed
        .diagnostics()
        .iter()
        .find(|diagnostic| diagnostic.kind == DiagnosticKind::Unreadable);
    if let Some(diagnostic) = unreadable {
        return Err(EditError::Conflict {
            key,
            reason: format!("правка дала нечитаемый файл: {}", diagnostic.reason),
        });
    }
    if parsed.value(key) != value || parsed.source(key) != Source::File {
        return Err(EditError::Conflict {
            key,
            reason: format!("{key}: после правки параметр не читается из файла"),
        });
    }
    Ok(())
}
