//! Правка одного параметра в тексте `settings.toml`: остальные байты прежние, недостающие таблица
//! и файл создаются, нечитаемый текст и значение не того вида — отказ.

use shellio_settings::{EditError, Key, Settings, Source, Theme, Value, edit};

const DARK: Value = Value::Theme(Theme::Dark);
const ON: Value = Value::Bool(true);

fn edited(file: &str, key: Key, value: Value) -> String {
    match edit(Some(file), key, value) {
        Ok(text) => text,
        Err(error) => panic!("правка {key} в {file:?}: {error}"),
    }
}

fn read(text: &str) -> Settings {
    Settings::new().apply(Some(text))
}

#[test]
fn missing_file_gives_new_text() {
    let theme = edit(None, Key::AppearanceTheme, DARK);
    assert_eq!(theme.as_deref(), Ok("[appearance]\ntheme = \"dark\"\n"));
    let attention = edit(None, Key::WorkspacesCrossAttention, ON);
    assert_eq!(
        attention.as_deref(),
        Ok("[workspaces]\ncross_attention = true\n")
    );
}

#[test]
fn empty_file_gives_new_text() {
    for empty in ["", "\n", "  \n\n"] {
        let text = edited(empty, Key::AppearanceTheme, DARK);
        assert!(text.starts_with(empty), "{text:?}");
        assert!(
            text.ends_with("[appearance]\ntheme = \"dark\"\n"),
            "{text:?}"
        );
        assert_eq!(read(&text).theme(), Theme::Dark);
    }
}

#[test]
fn only_the_value_changes() {
    let file = "\
# Мои настройки
[workspaces]   # своё место
cross_attention   =   false

[appearance]
theme = \"system\"
";
    let text = edited(file, Key::AppearanceTheme, DARK);
    assert_eq!(text, file.replace("\"system\"", "\"dark\""));

    let text = edited(file, Key::WorkspacesCrossAttention, ON);
    assert_eq!(text, file.replace("false", "true"));
}

#[test]
fn trailing_comment_on_the_value_line_stays() {
    let file = "[appearance]\ntheme = \"system\"   # system | light | dark\n";
    let text = edited(file, Key::AppearanceTheme, DARK);
    assert_eq!(
        text,
        "[appearance]\ntheme = \"dark\"   # system | light | dark\n"
    );
}

#[test]
fn unknown_tables_and_keys_stay() {
    let file = "\
[appearance]
theme = \"light\"
font = \"Iosevka\"   # чужой ключ

[appearance.fonts]
size = 13

[editor]
tab = 4
";
    let text = edited(file, Key::AppearanceTheme, DARK);
    assert_eq!(text, file.replace("\"light\"", "\"dark\""));

    let text = edited(file, Key::WorkspacesCrossAttention, ON);
    assert_eq!(
        text,
        format!("{file}\n[workspaces]\ncross_attention = true\n")
    );
    let settings = read(&text);
    assert!(settings.cross_attention());
    assert_eq!(settings.theme(), Theme::Light);
}

#[test]
fn missing_table_is_added_at_the_end() {
    let file = "# только комментарий\n[workspaces]\ncross_attention = true\n";
    let text = edited(file, Key::AppearanceTheme, DARK);
    assert_eq!(text, format!("{file}\n[appearance]\ntheme = \"dark\"\n"));
}

#[test]
fn comments_after_the_last_key_stay_before_the_new_table() {
    let file = "# только комментарий\n";
    let text = edited(file, Key::AppearanceTheme, DARK);
    assert_eq!(text, format!("{file}\n[appearance]\ntheme = \"dark\"\n"));

    let file = "[workspaces]\ncross_attention = true\n\n# конец файла\n";
    let text = edited(file, Key::AppearanceTheme, DARK);
    assert_eq!(text, format!("{file}\n[appearance]\ntheme = \"dark\"\n"));
}

#[test]
fn file_without_final_newline() {
    let file = "[workspaces]\ncross_attention = true";
    let text = edited(file, Key::AppearanceTheme, DARK);
    assert_eq!(text, format!("{file}\n\n[appearance]\ntheme = \"dark\""));
    let settings = read(&text);
    assert_eq!(settings.theme(), Theme::Dark);
    assert!(settings.cross_attention());

    let text = edited(file, Key::WorkspacesCrossAttention, Value::Bool(false));
    assert_eq!(text, "[workspaces]\ncross_attention = false");
}

#[test]
fn missing_key_is_added_to_its_table() {
    let file = "[appearance]\n# выбор оформления\n\n[workspaces]\ncross_attention = true\n";
    let text = edited(file, Key::AppearanceTheme, DARK);
    assert!(text.starts_with("[appearance]\n"), "{text:?}");
    assert!(text.contains("# выбор оформления"), "{text:?}");
    assert!(
        text.ends_with("[workspaces]\ncross_attention = true\n"),
        "{text:?}"
    );
    let settings = read(&text);
    assert_eq!(settings.theme(), Theme::Dark);
    assert!(settings.cross_attention());
    assert!(settings.diagnostics().is_empty());
}

#[test]
fn implicit_table_gets_the_key() {
    let file = "[appearance.fonts]\nsize = 13\n";
    let text = edited(file, Key::AppearanceTheme, DARK);
    assert_eq!(
        text,
        "[appearance]\ntheme = \"dark\"\n[appearance.fonts]\nsize = 13\n"
    );
    assert_eq!(read(&text).theme(), Theme::Dark);
    assert_eq!(read(&text).source(Key::AppearanceTheme), Source::File);
}

#[test]
fn inline_and_dotted_forms_keep_their_form() {
    let inline = "appearance = { theme = \"light\" }\n";
    let text = edited(inline, Key::AppearanceTheme, DARK);
    assert_eq!(text, "appearance = { theme = \"dark\" }\n");

    let dotted = "appearance.theme = \"light\"   # своё\n";
    let text = edited(dotted, Key::AppearanceTheme, DARK);
    assert_eq!(text, "appearance.theme = \"dark\"   # своё\n");
}

#[test]
fn bad_value_is_overwritten() {
    let file = "[appearance]\ntheme = \"sepia\" # опечатка\n";
    let text = edited(file, Key::AppearanceTheme, DARK);
    assert_eq!(text, "[appearance]\ntheme = \"dark\" # опечатка\n");

    let file = "[workspaces]\ncross_attention = \"yes\"\n";
    let text = edited(file, Key::WorkspacesCrossAttention, ON);
    assert_eq!(text, "[workspaces]\ncross_attention = true\n");
}

#[test]
fn equal_value_keeps_the_bytes() {
    let file = "[appearance]\ntheme   =   \"dark\"  # тёмная\n";
    assert_eq!(edited(file, Key::AppearanceTheme, DARK), file);
}

#[test]
fn unreadable_text_is_refused() {
    let file = "[appearance]\ntheme = \"dark\"\n[workspaces\ncross_attention = true\n";
    match edit(Some(file), Key::AppearanceTheme, DARK) {
        Err(EditError::Unreadable { line, reason }) => {
            assert_eq!(line, Some(3));
            assert!(!reason.is_empty());
        }
        other => panic!("{other:?}"),
    }

    let duplicate = "[appearance]\ntheme = \"dark\"\ntheme = \"light\"\n";
    assert!(matches!(
        edit(Some(duplicate), Key::WorkspacesCrossAttention, ON),
        Err(EditError::Unreadable { line: Some(3), .. })
    ));
}

#[test]
fn value_of_the_wrong_kind_is_refused() {
    assert_eq!(
        edit(None, Key::AppearanceTheme, ON),
        Err(EditError::WrongKind {
            key: Key::AppearanceTheme,
            value: ON
        })
    );
    let error = edit(Some(""), Key::WorkspacesCrossAttention, DARK);
    assert_eq!(
        error,
        Err(EditError::WrongKind {
            key: Key::WorkspacesCrossAttention,
            value: DARK
        })
    );
    let message = error.err().map(|error| error.to_string());
    assert_eq!(
        message.as_deref(),
        Some("workspaces.cross_attention: значение «dark» не того вида, ожидается true или false")
    );
}

#[test]
fn table_name_taken_by_a_value_is_refused() {
    let file = "appearance = \"dark\"\n";
    assert!(matches!(
        edit(Some(file), Key::AppearanceTheme, DARK),
        Err(EditError::Conflict {
            key: Key::AppearanceTheme,
            ..
        })
    ));
    let file = "appearance = [1, 2]\n";
    assert!(matches!(
        edit(Some(file), Key::AppearanceTheme, DARK),
        Err(EditError::Conflict { .. })
    ));
}

#[test]
fn every_result_passes_the_common_parse() {
    let files = [
        None,
        Some(""),
        Some("[appearance]\ntheme = \"light\"\n"),
        Some("[workspaces]\ncross_attention = false\n[editor]\ntab = 4\n"),
        Some("appearance = { theme = \"light\" }\nworkspaces.cross_attention = true\n"),
    ];
    let changes = [
        (Key::AppearanceTheme, Value::Theme(Theme::System)),
        (Key::AppearanceTheme, Value::Theme(Theme::Light)),
        (Key::AppearanceTheme, DARK),
        (Key::WorkspacesCrossAttention, ON),
        (Key::WorkspacesCrossAttention, Value::Bool(false)),
    ];
    for file in files {
        for (key, value) in changes {
            let text = match edit(file, key, value) {
                Ok(text) => text,
                Err(error) => panic!("{file:?}, {key}: {error}"),
            };
            let settings = read(&text);
            assert_eq!(settings.value(key), value, "{text:?}");
            assert_eq!(settings.source(key), Source::File, "{text:?}");
            let before = read(file.unwrap_or(""));
            for other in Key::ALL.into_iter().filter(|other| *other != key) {
                assert_eq!(settings.value(other), before.value(other), "{text:?}");
                assert_eq!(settings.source(other), before.source(other), "{text:?}");
            }
        }
    }
}

#[test]
fn crlf_line_endings_stay() {
    let file = "# c\r\n[appearance]\r\ntheme = \"system\"\r\n\r\n[editor]\r\ntab = 4\r\n";
    let text = edited(file, Key::AppearanceTheme, DARK);
    assert_eq!(text, file.replace("\"system\"", "\"dark\""));

    let text = edited(file, Key::WorkspacesCrossAttention, ON);
    assert_eq!(
        text,
        format!("{file}\r\n[workspaces]\r\ncross_attention = true\r\n")
    );
    assert!(read(&text).cross_attention());
}

#[test]
fn literal_string_keeps_its_quotes() {
    let file = "[appearance]\ntheme = 'dark'   # своё\n";
    assert_eq!(edited(file, Key::AppearanceTheme, DARK), file);
    let text = edited(file, Key::AppearanceTheme, Value::Theme(Theme::Light));
    assert_eq!(text, "[appearance]\ntheme = 'light'   # своё\n");
    assert_eq!(read(&text).theme(), Theme::Light);
}
