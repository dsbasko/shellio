//! Разбор `settings.toml`: умолчания, значения, находки, нечитаемый текст и версия.

use shellio_settings::{Diagnostic, DiagnosticKind, Key, Settings, Source, Theme, Value};

fn found(settings: &Settings) -> Vec<(Option<u32>, DiagnosticKind)> {
    settings
        .diagnostics()
        .iter()
        .map(|diagnostic| (diagnostic.line, diagnostic.kind))
        .collect()
}

#[test]
fn defaults_without_a_file() {
    let start = Settings::new();
    assert_eq!(start.version(), 1);
    assert_eq!(start.theme(), Theme::System);
    assert!(!start.cross_attention());
    for key in Key::ALL {
        assert_eq!(start.value(key), key.default_value());
        assert_eq!(start.source(key), Source::Default);
    }
    assert!(start.diagnostics().is_empty());

    let missing = start.apply(None);
    assert_eq!(missing, start);
}

#[test]
fn full_names_round_trip() {
    let names: Vec<&str> = Key::ALL.iter().map(|key| key.name()).collect();
    assert_eq!(names, ["appearance.theme", "workspaces.cross_attention"]);
    for key in Key::ALL {
        assert_eq!(Key::parse(key.name()), Some(key));
        assert_eq!(Key::lookup(key.table(), key.key()), Some(key));
        assert_eq!(format!("{}.{}", key.table(), key.key()), key.name());
    }
    assert_eq!(Key::parse("appearance"), None);
    assert_eq!(Key::parse("appearance.contrast"), None);
    assert_eq!(Value::Theme(Theme::Dark).to_string(), "dark");
    assert_eq!(Value::Bool(true).to_string(), "true");
}

#[test]
fn every_theme_value_is_read() {
    for theme in Theme::ALL {
        let text = format!("[appearance]\ntheme = \"{}\"\n", theme.as_str());
        let settings = Settings::new().apply(Some(&text));
        assert_eq!(settings.theme(), theme);
        assert_eq!(settings.source(Key::AppearanceTheme), Source::File);
        assert_eq!(
            settings.source(Key::WorkspacesCrossAttention),
            Source::Default
        );
        assert!(settings.diagnostics().is_empty(), "{theme:?}");
    }
}

#[test]
fn every_cross_attention_value_is_read() {
    for on in [true, false] {
        let text = format!("[workspaces]\ncross_attention = {on}\n");
        let settings = Settings::new().apply(Some(&text));
        assert_eq!(settings.cross_attention(), on);
        assert_eq!(
            settings.value(Key::WorkspacesCrossAttention),
            Value::Bool(on)
        );
        assert_eq!(settings.source(Key::WorkspacesCrossAttention), Source::File);
        assert_eq!(settings.source(Key::AppearanceTheme), Source::Default);
        assert!(settings.diagnostics().is_empty());
    }
}

#[test]
fn dotted_and_inline_forms_are_the_same_parameters() {
    let dotted = Settings::new().apply(Some(
        "appearance.theme = \"dark\"\nworkspaces = { cross_attention = true }\n",
    ));
    assert_eq!(dotted.theme(), Theme::Dark);
    assert!(dotted.cross_attention());
    assert!(dotted.diagnostics().is_empty());
}

#[test]
fn bad_value_disables_only_its_parameter_and_names_the_line() {
    let text = "[appearance]\ntheme = \"sepia\"\n\n[workspaces]\ncross_attention = true\n";
    let settings = Settings::new().apply(Some(text));
    assert_eq!(settings.theme(), Theme::System);
    assert_eq!(settings.source(Key::AppearanceTheme), Source::Default);
    assert!(settings.cross_attention());
    assert_eq!(found(&settings), [(Some(2), DiagnosticKind::BadValue)]);
    assert_eq!(
        settings.diagnostics()[0].message(),
        "settings.toml, строка 2: appearance.theme: неизвестное оформление «sepia», ожидается \
         system, light или dark — параметр пропущен"
    );
}

#[test]
fn bad_value_keeps_the_previous_value_from_the_file() {
    let light = Settings::new().apply(Some("[appearance]\ntheme = \"light\"\n"));
    let bad = light.apply(Some("[appearance]\ntheme = 3\n"));
    assert_eq!(bad.theme(), Theme::Light);
    assert_eq!(bad.source(Key::AppearanceTheme), Source::File);
    assert_eq!(bad.version(), light.version());
    assert_eq!(found(&bad), [(Some(2), DiagnosticKind::BadValue)]);
    assert_eq!(
        bad.diagnostics()[0].reason,
        "appearance.theme: ожидается строка system, light или dark"
    );

    let on = Settings::new().apply(Some("[workspaces]\ncross_attention = true\n"));
    let bad = on.apply(Some("[workspaces]\ncross_attention = \"yes\"\n"));
    assert!(bad.cross_attention());
    assert_eq!(
        bad.diagnostics()[0].reason,
        "workspaces.cross_attention: ожидается true или false"
    );
}

#[test]
fn known_table_that_is_not_a_table_keeps_its_parameters() {
    let dark = Settings::new().apply(Some("[appearance]\ntheme = \"dark\"\n"));
    let bad = dark.apply(Some("# настройки\nappearance = \"dark\"\n"));
    assert_eq!(bad.theme(), Theme::Dark);
    assert_eq!(found(&bad), [(Some(2), DiagnosticKind::BadValue)]);
    assert_eq!(
        bad.diagnostics()[0].reason,
        "«appearance» должна быть таблицей"
    );
}

#[test]
fn unknown_keys_and_tables_give_a_finding_each_with_its_line() {
    let text = "\
editor = \"nvim\"
[appearance]
theme = \"dark\"
contrast = true
[appearance.fonts]
size = 13
[terminal]
font = \"Menlo\"
";
    let settings = Settings::new().apply(Some(text));
    assert_eq!(settings.theme(), Theme::Dark);
    assert_eq!(
        found(&settings),
        [
            (Some(1), DiagnosticKind::UnknownKey),
            (Some(4), DiagnosticKind::UnknownKey),
            (Some(5), DiagnosticKind::UnknownTable),
            (Some(7), DiagnosticKind::UnknownTable),
        ]
    );
    let reasons: Vec<&str> = settings
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.reason.as_str())
        .collect();
    assert_eq!(
        reasons,
        [
            "неизвестный ключ «editor»",
            "неизвестный ключ «appearance.contrast»",
            "неизвестная таблица «appearance.fonts»",
            "неизвестная таблица «terminal»",
        ]
    );
    assert_eq!(
        settings.diagnostics()[3].message(),
        "settings.toml, строка 7: неизвестная таблица «terminal» — параметр пропущен"
    );
}

#[test]
fn unreadable_text_keeps_values_and_version_and_replaces_the_diagnostics() {
    let good = Settings::new().apply(Some(
        "[appearance]\ntheme = \"dark\"\nextra = 1\n[workspaces]\ncross_attention = true\n",
    ));
    assert_eq!(found(&good), [(Some(3), DiagnosticKind::UnknownKey)]);

    let broken = good.apply(Some("[appearance]\ntheme = \"light\"\n[workspaces\n"));
    assert_eq!(broken.version(), good.version());
    assert_eq!(broken.theme(), Theme::Dark);
    assert!(broken.cross_attention());
    assert_eq!(found(&broken), [(Some(3), DiagnosticKind::Unreadable)]);
    let message = broken.diagnostics()[0].message();
    assert!(
        message.starts_with("settings.toml не прочитан: строка 3: "),
        "{message}"
    );
    assert!(
        message.ends_with(" — действуют прежние настройки"),
        "{message}"
    );

    let duplicate = good.apply(Some("[appearance]\ntheme = \"light\"\ntheme = \"dark\"\n"));
    assert_eq!(duplicate.version(), good.version());
    assert_eq!(duplicate.theme(), Theme::Dark);
    assert_eq!(found(&duplicate)[0].1, DiagnosticKind::Unreadable);

    let fixed = broken.apply(Some("[appearance]\ntheme = \"light\"\n"));
    assert_eq!(fixed.theme(), Theme::Light);
    assert!(!fixed.cross_attention());
    assert!(fixed.diagnostics().is_empty());
    assert_eq!(fixed.version(), good.version() + 1);
}

#[test]
fn rejected_keeps_the_snapshot_and_has_no_line() {
    let dark = Settings::new().apply(Some("[appearance]\ntheme = \"dark\"\n"));
    let rejected = dark.rejected("нет доступа");
    assert_eq!(rejected.version(), dark.version());
    assert_eq!(rejected.theme(), Theme::Dark);
    assert_eq!(
        rejected.diagnostics(),
        [Diagnostic {
            line: None,
            kind: DiagnosticKind::Unreadable,
            reason: "нет доступа".to_owned(),
        }]
    );
    assert_eq!(
        rejected.diagnostics()[0].message(),
        "settings.toml не прочитан: нет доступа — действуют прежние настройки"
    );
}

#[test]
fn version_grows_only_when_values_change() {
    let start = Settings::new();
    let text = "[appearance]\ntheme = \"dark\"\n";
    let dark = start.apply(Some(text));
    assert_eq!(dark.version(), start.version() + 1);

    let again = dark.apply(Some(text));
    assert_eq!(again, dark);

    let commented = dark.apply(Some(
        "# тёмная\n[appearance]\ntheme = \"dark\" # да\nx = 1\n",
    ));
    assert_eq!(commented.version(), dark.version());
    assert_eq!(found(&commented), [(Some(4), DiagnosticKind::UnknownKey)]);

    let same_as_default = start.apply(Some("[appearance]\ntheme = \"system\"\n"));
    assert_eq!(same_as_default.version(), start.version());
    assert_eq!(same_as_default.source(Key::AppearanceTheme), Source::File);

    let removed = dark.apply(Some(""));
    assert_eq!(removed.theme(), Theme::System);
    assert_eq!(removed.source(Key::AppearanceTheme), Source::Default);
    assert_eq!(removed.version(), dark.version() + 1);

    let missing = dark.apply(None);
    assert_eq!(missing.theme(), Theme::System);
    assert_eq!(missing.version(), dark.version() + 1);
}
