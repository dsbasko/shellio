//! Контрактный тест зон для каждого зарегистрированного плагина (ADR-0009; ADR-0008, «Проверка
//! представления»): `adapt` модели по фикстурам `shellio_layout::contract` с `min_size` манифеста,
//! четыре зоны у встроенных плагинов и названия по правилам ядра.

// allow-unwrap-in-tests не распространяется на вспомогательные функции интеграционного теста.
#![allow(clippy::unwrap_used)]

use serde_json::json;
use shellio::intents::{self, Lane};
use shellio::key_actions::{self, KeyAction};
use shellio::plugins;
use shellio_control::KeymapEdit;
use shellio_core::{
    NAVIGATOR_PLUGIN, NAVIGATOR_TITLE, TERMINAL_PLUGIN, TERMINAL_TITLE, Title, layout_metrics,
};
use shellio_layout::contract::{Outcome, fixtures};
use shellio_layout::{MinSize, Zone};
use shellio_plugin_api::{
    Cardinality, Intent, Plugin, PluginId, Registry, SETTING_CROSS_ATTENTION, SETTING_THEME,
    SettingsProjection, ZoneSet, contract,
};

fn registry() -> Registry {
    plugins::registry().unwrap()
}

fn plugin<'a>(registry: &'a Registry, id: &str) -> &'a Plugin {
    registry.get(&PluginId::new(id).unwrap()).unwrap()
}

#[test]
fn every_registered_plugin_passes_the_zone_contract() {
    let registry = registry();
    let fixtures = fixtures(&layout_metrics());
    assert!(!registry.is_empty());
    for plugin in registry.iter() {
        let id = plugin.id();
        let model = plugin.model();
        let min_size = plugin.manifest().min_size;
        let state = model.init(None).unwrap();
        model.check(&state).unwrap();

        let report = contract::check(model, &state, &fixtures, plugin.variants());
        assert!(report.passed(), "плагин «{id}»:\n{report}");
        assert_eq!(report.entries.len(), fixtures.len(), "плагин «{id}»");
        for entry in &report.entries {
            let fits = min_size.admits(entry.geometry.width, entry.geometry.height);
            let expected = if fits {
                Outcome::Adapted
            } else {
                Outcome::Stub
            };
            assert_eq!(
                entry.outcome, expected,
                "плагин «{id}», фикстура «{}» при min_size {min_size:?}",
                entry.fixture
            );
        }
        for zone in Zone::ALL {
            let adapted = report
                .entries
                .iter()
                .any(|entry| entry.geometry.zone == zone && entry.outcome == Outcome::Adapted);
            assert!(adapted, "плагин «{id}»: зона {zone:?} не проверена");
        }
    }
}

/// Намерения панели объявляют только «Демо: список», навигатор, каталог и настройки: вид без
/// признака намерений не получает, а вид с признаком проходит контракт намерений своего плагина во
/// всех зонах (`view_accepts_every_declared_intent_in_every_zone` у «Демо: список»,
/// `screen_accepts_every_declared_intent_in_every_zone` у навигатора и каталога,
/// `every_declared_intent_is_handled_in_every_zone_and_area` у настроек).
#[test]
fn only_the_demo_list_the_navigator_the_catalog_and_the_settings_declare_panel_intents() {
    let registry = registry();
    for plugin in registry.iter() {
        let id = plugin.id().to_string();
        let manifest = plugin.manifest();
        let expected =
            id == "demo-list" || id == NAVIGATOR_PLUGIN || id == "projects" || id == "settings";
        assert_eq!(
            (manifest.list_keys, manifest.filter),
            (expected, expected),
            "плагин «{id}»: признак намерений требует собственного прогона check_intents вида плагина"
        );
    }
}

#[test]
fn every_builtin_plugin_declares_all_four_zones() {
    for plugin in registry().iter() {
        let manifest = plugin.manifest();
        assert!(
            manifest.builtin,
            "плагин «{}» в списке приложения — встроенный",
            plugin.id()
        );
        assert_eq!(
            manifest.placements,
            ZoneSet::ALL,
            "плагин «{}»",
            plugin.id()
        );
        assert!(manifest.placements.contains(manifest.default_zone));
    }
}

#[test]
fn every_title_is_a_panel_title() {
    for plugin in registry().iter() {
        let title = plugin.manifest().title;
        let parsed = Title::new(title).unwrap();
        assert_eq!(parsed.as_str(), title, "плагин «{}»", plugin.id());
    }
}

#[test]
fn examples_of_every_action_parse() {
    for plugin in registry().iter() {
        plugin
            .model()
            .check_examples()
            .unwrap_or_else(|refusal| panic!("плагин «{}»: {refusal}", plugin.id()));
    }
}

/// Панели раскладки по умолчанию ядра: плагин от ядра не зависит, поэтому равенство сверяется
/// здесь. Заполнитель терминала действий не несёт, навигатор объявляет действия строки проекта.
#[test]
fn placeholders_match_the_default_layout_of_the_core() {
    let registry = registry();
    let cases = [
        (
            TERMINAL_PLUGIN,
            TERMINAL_TITLE,
            Cardinality::Multi,
            Zone::Center,
        ),
        (
            NAVIGATOR_PLUGIN,
            NAVIGATOR_TITLE,
            Cardinality::PerWorkbench,
            Zone::Left,
        ),
    ];
    for (id, title, cardinality, default_zone) in cases {
        let plugin = plugin(&registry, id);
        let manifest = plugin.manifest();
        assert_eq!(manifest.title, title);
        assert_eq!(manifest.cardinality, cardinality);
        assert_eq!(manifest.default_zone, default_zone);
        assert_eq!(manifest.min_size, MinSize::DEFAULT);
        assert_eq!(
            (manifest.min_size.width, manifest.min_size.height),
            (200.0, 120.0)
        );
        assert_eq!(manifest.state_version, 1);
        assert_eq!(manifest.commands.is_empty(), id == TERMINAL_PLUGIN);
        assert_eq!(plugin.model().init(None).unwrap(), "null");
    }
}

/// Намерения закрытого списка, которые не идут ядру по каталогу, — действия keymap (ADR-0008,
/// «Уточнено в P1.8 (планирование): настройки» и «Уточнено в P1.8 (планирование): редактор
/// клавиш»): разбор привязки клавиши знает каждое из них с теми же `args`, что шлёт вид, и ведёт
/// его к обработчику окна или службы keymap, а не к команде ядра.
#[test]
fn settings_intents_are_actions_of_the_keymap() {
    let registry = registry();
    let actions: Vec<Intent> = Intent::ALL
        .into_iter()
        .filter(|intent| intents::lane(*intent) == Lane::Action)
        .collect();
    assert_eq!(actions.len(), 7);
    let target = json!({"action": "layout.split", "args": {"axis": "row"}});
    for intent in actions {
        let args = match intent {
            Intent::SettingsSet => vec![
                SettingsProjection::set_args(SETTING_THEME, "dark".into()),
                SettingsProjection::set_args(SETTING_CROSS_ATTENTION, true.into()),
            ],
            Intent::KeymapRecord | Intent::KeymapUnbind => vec![target.clone()],
            _ => vec![],
        };
        if args.is_empty() {
            let path = key_actions::recognize(&registry, intent.name(), None);
            assert!(
                matches!(path, Some(Ok(KeyAction::Ui(_)))),
                "{}: {path:?}",
                intent.name()
            );
        }
        for args in args {
            let path = key_actions::recognize(&registry, intent.name(), Some(&args));
            let expected = match intent {
                Intent::KeymapRecord => matches!(path, Some(Ok(KeyAction::Record(_)))),
                Intent::KeymapUnbind => {
                    matches!(path, Some(Ok(KeyAction::Keymap(KeymapEdit::Unbind(_)))))
                }
                _ => matches!(path, Some(Ok(KeyAction::Settings(_)))),
            };
            assert!(expected, "{}: {path:?}", intent.name());
        }
    }
}
