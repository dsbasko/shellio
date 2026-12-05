//! Разбор `settings.toml` по правилу «Диагностика файла» плана `settings-panel`.

use toml::de::DeTable;

use crate::{Diagnostic, DiagnosticKind, Entry, Key, Settings, Source, Theme, Values};

pub(crate) fn line_at(text: &str, offset: usize) -> u32 {
    let before = &text.as_bytes()[..offset.min(text.len())];
    let breaks = before.iter().filter(|&&byte| byte == b'\n').count();
    u32::try_from(breaks + 1).unwrap_or(u32::MAX)
}

/// Строка ключа по пути от корня. Ключ, которого разбор с местами не нашёл, получает строку 1.
fn line_of(text: &str, spans: &DeTable<'_>, path: &[&str]) -> u32 {
    let mut table = spans;
    let mut line = 1;
    for (depth, name) in path.iter().enumerate() {
        let Some((key, value)) = table.iter().find(|(key, _)| key.get_ref() == name) else {
            break;
        };
        line = line_at(text, key.span().start);
        match value.get_ref().as_table() {
            Some(inner) if depth + 1 < path.len() => table = inner,
            _ => break,
        }
    }
    line
}

/// Записывает значение параметра из файла или возвращает причину отказа.
fn read(values: &mut Values, key: Key, value: &toml::Value) -> Result<(), String> {
    match key {
        Key::AppearanceTheme => {
            let text = value
                .as_str()
                .ok_or_else(|| format!("{key}: ожидается строка {}", key.expected()))?;
            let theme = Theme::parse(text).ok_or_else(|| {
                format!(
                    "{key}: неизвестное оформление «{text}», ожидается {}",
                    key.expected()
                )
            })?;
            values.theme = Entry {
                value: theme,
                source: Source::File,
            };
        }
        Key::WorkspacesCrossAttention => {
            let on = value
                .as_bool()
                .ok_or_else(|| format!("{key}: ожидается {}", key.expected()))?;
            values.cross_attention = Entry {
                value: on,
                source: Source::File,
            };
        }
    }
    Ok(())
}

fn unknown(name: &str, value: &toml::Value) -> (DiagnosticKind, String) {
    if value.is_table() {
        (
            DiagnosticKind::UnknownTable,
            format!("неизвестная таблица «{name}»"),
        )
    } else {
        (
            DiagnosticKind::UnknownKey,
            format!("неизвестный ключ «{name}»"),
        )
    }
}

pub(crate) fn apply(previous: &Settings, text: &str) -> Settings {
    let spans = match DeTable::parse(text) {
        Ok(spans) => spans.into_inner(),
        Err(error) => {
            let line = error.span().map(|span| line_at(text, span.start));
            return previous.rejected_at(line, error.message());
        }
    };
    let table: toml::Table = match toml::from_str(text) {
        Ok(table) => table,
        Err(error) => {
            let line = error.span().map(|span| line_at(text, span.start));
            return previous.rejected_at(line, error.message());
        }
    };

    let mut values = Values::default();
    let mut found: Vec<Diagnostic> = Vec::new();
    let mut add = |line: u32, kind: DiagnosticKind, reason: String| {
        found.push(Diagnostic {
            line: Some(line),
            kind,
            reason,
        });
    };
    for (name, value) in &table {
        let line = line_of(text, &spans, &[name]);
        let keys: Vec<Key> = Key::ALL
            .into_iter()
            .filter(|key| key.table() == name)
            .collect();
        if keys.is_empty() {
            let (kind, reason) = unknown(name, value);
            add(line, kind, reason);
            continue;
        }
        let Some(inner) = value.as_table() else {
            add(
                line,
                DiagnosticKind::BadValue,
                format!("«{name}» должна быть таблицей"),
            );
            for key in keys {
                values.keep(key, &previous.values);
            }
            continue;
        };
        for (field, value) in inner {
            let line = line_of(text, &spans, &[name, field]);
            let Some(key) = Key::lookup(name, field) else {
                let (kind, reason) = unknown(&format!("{name}.{field}"), value);
                add(line, kind, reason);
                continue;
            };
            if let Err(reason) = read(&mut values, key, value) {
                add(line, DiagnosticKind::BadValue, reason);
                values.keep(key, &previous.values);
            }
        }
    }
    previous.next(values, found)
}
