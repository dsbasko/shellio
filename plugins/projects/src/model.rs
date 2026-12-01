//! Модель панели без данных: одна панель на воркспейс (`PerWorkspace`), представление — один
//! регион на всё тело. Раздел, сортировка, фильтр, курсор и выбор живут в UI-состоянии по
//! воркспейсу ([`crate::browse::Browse`]), а не в данных панели: Home держит их без панели, а первое
//! открытие панели в рабочей области воркспейса начинает с них. Действия строки каталога модель
//! разбирает и не исполняет: их цель знает только вид.

use serde::Deserialize;
use serde_json::Value;
use shellio_layout::{Geometry, MinSize, Rect, Zone};
use shellio_plugin_api::{
    Cardinality, CommandSpec, KeyDefault, Manifest, PanelModel, Presentation, Reach, Refusal,
    Region, SizeVariants, VariantTable, Via, ZoneSet,
};

/// Действия каталога с клавишами прототипа (`prototype/js/plugins/projects.js`, `actions`):
/// клавиша и полное имя. Движения курсора, `Enter` и `l`/`h` вглубь — действия `list.*` хоста.
pub const ACTION_KEYS: [(&str, &str); 13] = [
    ("t", "projects.next_section"),
    ("s", "projects.sort"),
    ("v", "projects.select"),
    ("V", "projects.select_all"),
    ("a", "projects.add"),
    ("r", "projects.rename"),
    ("x", "projects.toggle_list"),
    ("K", "projects.list_up"),
    ("J", "projects.list_down"),
    ("m", "projects.move"),
    ("D", "projects.remove"),
    ("u", "projects.restore"),
    ("F", "projects.forget"),
];

pub const MANIFEST: Manifest = Manifest {
    id: "projects",
    title: "Все проекты",
    icon: "folder",
    placements: ZoneSet::ALL,
    default_zone: Zone::Center,
    cardinality: Cardinality::PerWorkspace,
    min_size: MinSize {
        width: 220.0,
        height: 90.0,
    },
    commands: &COMMANDS,
    keymap: &KEYMAP,
    list_keys: true,
    filter: true,
    input: false,
    state_version: 1,
    builtin: true,
};

/// Боковая зона: список и детали вглубь.
pub const SIDE: &str = "side";
/// Центр: таблица.
pub const TABLE: &str = "table";
/// Нижняя зона: список и детали рядом.
pub const BAR: &str = "bar";

/// Ширина тела, с которой таблица центра показывает колонки «Папка», «Области» и «Открыт»
/// (прототип: `geo.width >= 720`). Это не граница класса размера: вариант от неё не зависит.
pub const WIDE_TABLE: f64 = 720.0;

/// Таблица тела шириной `width` показывает колонки «Папка», «Области» и «Открыт».
#[must_use]
pub fn wide_table(width: f64) -> bool {
    width >= WIDE_TABLE
}

const fn everywhere(variant: &'static str) -> SizeVariants {
    SizeVariants {
        narrow: variant,
        regular: variant,
        wide: variant,
        short_bar: variant,
    }
}

/// Вариант зависит только от зоны.
pub const VARIANTS: VariantTable = VariantTable {
    left: everywhere(SIDE),
    right: everywhere(SIDE),
    center: everywhere(TABLE),
    bottom: everywhere(BAR),
};

/// Контекст открытия: его нет.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Args {}

/// Действия каталога для манифеста, в порядке [`ACTION_KEYS`]. Аргументов у них нет: цель —
/// строка под курсором или выбор вида. Строк палитры у них нет.
pub const COMMANDS: [CommandSpec; ACTION_KEYS.len()] = {
    let mut specs = [CommandSpec {
        name: "",
        args: "{}",
        title: "",
    }; ACTION_KEYS.len()];
    let mut index = 0;
    while index < specs.len() {
        specs[index].name = ACTION_KEYS[index].1;
        index += 1;
    }
    specs
};

/// Клавиши действий по умолчанию, в порядке [`ACTION_KEYS`].
pub const KEYMAP: [KeyDefault; ACTION_KEYS.len()] = {
    let mut keys = [KeyDefault {
        action: "",
        key: "",
    }; ACTION_KEYS.len()];
    let mut index = 0;
    while index < keys.len() {
        keys[index].key = ACTION_KEYS[index].0;
        keys[index].action = ACTION_KEYS[index].1;
        index += 1;
    }
    keys
};

/// Причина отказа: действие исполняет вид панели, данным панели оно не адресовано.
pub const VIEW_ACTION: &str = "view_action";

/// Действия каталога ([`ACTION_KEYS`]). Модель курсора и выбора не знает: командой
/// `panel.command` они не исполняются.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "name", content = "args", deny_unknown_fields)]
pub enum Command {
    #[serde(rename = "projects.next_section")]
    NextSection {},
    #[serde(rename = "projects.sort")]
    Sort {},
    #[serde(rename = "projects.select")]
    Select {},
    #[serde(rename = "projects.select_all")]
    SelectAll {},
    #[serde(rename = "projects.add")]
    Add {},
    #[serde(rename = "projects.rename")]
    Rename {},
    #[serde(rename = "projects.toggle_list")]
    ToggleList {},
    #[serde(rename = "projects.list_up")]
    ListUp {},
    #[serde(rename = "projects.list_down")]
    ListDown {},
    #[serde(rename = "projects.move")]
    Move {},
    #[serde(rename = "projects.remove")]
    Remove {},
    #[serde(rename = "projects.restore")]
    Restore {},
    #[serde(rename = "projects.forget")]
    Forget {},
}

pub struct Model;

impl PanelModel for Model {
    type State = ();
    type Args = Args;
    type Command = Command;

    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn init(&self, _args: Option<Args>) -> Result<(), Refusal> {
        Ok(())
    }

    fn reopen(&self, _state: &(), _args: Option<Args>) -> Result<(), Refusal> {
        Ok(())
    }

    fn apply(&self, _state: &(), command: Command) -> Result<(), Refusal> {
        match command {
            Command::NextSection {}
            | Command::Sort {}
            | Command::Select {}
            | Command::SelectAll {}
            | Command::Add {}
            | Command::Rename {}
            | Command::ToggleList {}
            | Command::ListUp {}
            | Command::ListDown {}
            | Command::Move {}
            | Command::Remove {}
            | Command::Restore {}
            | Command::Forget {} => Err(Refusal::new(
                "name",
                VIEW_ACTION,
                "действие исполняет вид панели",
            )),
        }
    }

    fn migrate(&self, from: u32, _data: Value) -> Result<(), Refusal> {
        Err(Refusal::new(
            "panel",
            "state_version_unknown",
            format!("у плагина «{}» нет данных версии {from}", MANIFEST.id),
        ))
    }

    /// Каждое действие прямое в каждой зоне: сбоку оно действует на строку под курсором списка или
    /// на открытые детали, в центре — на строку таблицы, внизу список и детали стоят рядом.
    fn adapt(&self, geometry: &Geometry, _state: &()) -> Presentation {
        let variant = match geometry.zone {
            Zone::Left => SIDE,
            Zone::Right => SIDE,
            Zone::Center => TABLE,
            Zone::Bottom => BAR,
        };
        Presentation {
            variant,
            regions: vec![Region {
                name: "body",
                frame: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: geometry.width,
                    height: geometry.height,
                },
            }],
            reach: COMMANDS
                .iter()
                .map(|spec| Reach {
                    action: spec.name,
                    via: Via::Direct,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use serde_json::json;
    use shellio_layout::SizeClass;
    use shellio_layout::contract::{Fixture, Outcome, fixtures};
    use shellio_plugin_api::{DynModel, Entry, Registry, Step, contract};

    use super::*;

    fn model() -> DynModel {
        DynModel::new(Model)
    }

    #[test]
    fn actions_and_their_keys_follow_the_table() {
        let names: Vec<&str> = COMMANDS.iter().map(|spec| spec.name).collect();
        let expected: Vec<&str> = ACTION_KEYS.iter().map(|(_, name)| *name).collect();
        assert_eq!(names, expected);
        for spec in COMMANDS {
            assert_eq!((spec.args, spec.title), ("{}", ""), "{}", spec.name);
        }
        let keys: Vec<(&str, &str)> = KEYMAP.iter().map(|key| (key.key, key.action)).collect();
        assert_eq!(keys, ACTION_KEYS);
        let distinct: HashSet<&str> = ACTION_KEYS.iter().map(|(key, _)| *key).collect();
        assert_eq!(distinct.len(), ACTION_KEYS.len());
        let shipped = Model.manifest();
        assert_eq!((shipped.list_keys, shipped.filter), (true, true));
        assert_eq!(shipped.cardinality, Cardinality::PerWorkspace);
        assert_eq!(shipped.default_zone, Zone::Center);
    }

    #[test]
    fn manifest_registers_and_parses_every_example() {
        Registry::build(vec![Entry::new(Model, VARIANTS)]).unwrap();
        model().check_examples().unwrap();
    }

    #[test]
    fn action_sent_to_the_panel_data_is_refused_with_a_reason() {
        let model = model();
        for spec in COMMANDS {
            for args in [None, Some(json!({}))] {
                let refusal = model.command("null", spec.name, args).unwrap_err();
                assert_eq!(refusal.reason, VIEW_ACTION, "{}", spec.name);
            }
            let refusal = model
                .command("null", spec.name, Some(json!({"project": "a"})))
                .unwrap_err();
            assert_eq!(refusal.reason, Refusal::ARGS_INVALID, "{}", spec.name);
        }
        let refusal = model.command("null", "projects.open", None).unwrap_err();
        assert_eq!(refusal.reason, Refusal::COMMAND_UNKNOWN);
    }

    #[test]
    fn panel_has_no_data_and_no_open_context() {
        let model = model();
        let state = model.init(None).unwrap();
        assert_eq!(state, "null");
        model.check(&state).unwrap();
        assert_eq!(
            model.reopen(&state, Some(json!({}))).unwrap(),
            Step::Unchanged
        );
        let refusal = model.init(Some(json!({"section": "removed"}))).unwrap_err();
        assert_eq!(refusal.reason, Refusal::ARGS_INVALID);
        assert!(model.migrate(0, "null").is_err());
    }

    #[test]
    fn table_shows_the_wide_columns_from_a_body_of_720() {
        assert!(!wide_table(719.0));
        assert!(wide_table(720.0));
        assert!(wide_table(1200.0));
        // Граница колонок не меняет вариант центра.
        let model = model();
        for width in [400.0, 719.0, 720.0, 1200.0] {
            let geometry = Geometry::of(Zone::Center, width, 400.0);
            assert_eq!(model.adapt(&geometry, "null").unwrap().variant, TABLE);
        }
    }

    /// Метрики раскладки для фикстур: плагин от ядра не зависит.
    const METRICS: shellio_layout::LayoutMetrics = shellio_layout::LayoutMetrics {
        titlebar: 40,
        tabbar: 34,
        gap: 6,
        line: 1,
        status_bar: 26,
        drop_edge: 24,
        side_pad: 8,
    };

    /// Тело каждого класса размера не ниже `min_size`.
    const SIZES: [(SizeClass, f64, f64); 4] = [
        (SizeClass::Narrow, 300.0, 400.0),
        (SizeClass::Regular, 700.0, 400.0),
        (SizeClass::Wide, 1200.0, 400.0),
        (SizeClass::ShortBar, 600.0, 200.0),
    ];

    #[test]
    fn layout_fixtures_and_all_sixteen_pairs_pass_the_contract() {
        let model = model();
        let mut all = fixtures(&METRICS);
        let from_layout = all.len();
        for zone in Zone::ALL {
            for (size, width, height) in SIZES {
                let geometry = Geometry::of(zone, width, height);
                assert_eq!(geometry.size, size, "{zone:?}");
                all.push(Fixture {
                    name: "pair",
                    geometry,
                });
            }
        }
        let report = contract::check(&model, "null", &all, &VARIANTS);
        assert!(report.passed(), "{report}");
        let adapted: HashSet<(Zone, SizeClass)> = report
            .entries
            .iter()
            .filter(|entry| entry.outcome == Outcome::Adapted)
            .map(|entry| (entry.geometry.zone, entry.geometry.size))
            .collect();
        assert_eq!(adapted.len(), 16, "{adapted:?}");
        for zone in Zone::ALL {
            let reached = report.entries[..from_layout]
                .iter()
                .any(|entry| entry.geometry.zone == zone && entry.outcome == Outcome::Adapted);
            assert!(reached, "{zone:?}");
        }
    }

    #[test]
    fn body_at_min_size_is_adapted_and_a_point_less_is_the_stub() {
        let MinSize { width, height } = MANIFEST.min_size;
        let model = model();
        for zone in Zone::ALL {
            let cases = [
                Fixture {
                    name: "min-size",
                    geometry: Geometry::of(zone, width, height),
                },
                Fixture {
                    name: "narrower",
                    geometry: Geometry::of(zone, width - 1.0, height),
                },
                Fixture {
                    name: "shorter",
                    geometry: Geometry::of(zone, width, height - 1.0),
                },
            ];
            let report = contract::check(&model, "null", &cases, &VARIANTS);
            let outcomes: Vec<&Outcome> =
                report.entries.iter().map(|entry| &entry.outcome).collect();
            assert_eq!(
                outcomes,
                [&Outcome::Adapted, &Outcome::Stub, &Outcome::Stub],
                "{zone:?}\n{report}"
            );
        }
    }

    #[test]
    fn body_is_one_region_and_the_variant_follows_the_zone() {
        let model = model();
        for (zone, variant) in [
            (Zone::Left, SIDE),
            (Zone::Right, SIDE),
            (Zone::Center, TABLE),
            (Zone::Bottom, BAR),
        ] {
            let geometry = Geometry::of(zone, 320.0, 240.0);
            let presentation = model.adapt(&geometry, "null").unwrap();
            assert_eq!(presentation.variant, variant);
            assert_eq!(presentation.variant, VARIANTS.get(zone, geometry.size));
            assert!(
                presentation
                    .reach
                    .iter()
                    .all(|reach| reach.via == Via::Direct),
                "{zone:?}"
            );
            assert_eq!(presentation.reach.len(), COMMANDS.len());
            let [region] = presentation.regions.as_slice() else {
                panic!("один регион на всё тело: {:?}", presentation.regions);
            };
            assert_eq!(
                (
                    region.frame.x,
                    region.frame.y,
                    region.frame.width,
                    region.frame.height
                ),
                (0.0, 0.0, 320.0, 240.0)
            );
        }
    }
}
