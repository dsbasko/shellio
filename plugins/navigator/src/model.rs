//! Модель без данных: одна панель на рабочую область, представление — один регион на всё тело.
//! Действия строки проекта модель разбирает и не исполняет: их цель знает только вид.

use serde::Deserialize;
use serde_json::Value;
use shellio_layout::{Geometry, MinSize, Rect, Zone};
use shellio_plugin_api::{
    Cardinality, CommandSpec, KeyDefault, Manifest, PanelModel, Presentation, Reach, Refusal,
    Region, SizeVariants, VariantTable, Via, ZoneSet,
};

use crate::ask::ROW_KEYS;

pub const MANIFEST: Manifest = Manifest {
    id: "navigator",
    title: "Навигатор",
    icon: "grid",
    placements: ZoneSet::ALL,
    default_zone: Zone::Left,
    cardinality: Cardinality::PerWorkbench,
    min_size: MinSize::DEFAULT,
    commands: &COMMANDS,
    keymap: &KEYMAP,
    list_keys: true,
    filter: true,
    input: false,
    state_version: 1,
    builtin: true,
};

/// Боковая зона.
pub const SIDE: &str = "side";
/// Центр.
pub const FULL: &str = "full";
/// Нижняя зона.
pub const BAR: &str = "bar";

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
    center: everywhere(FULL),
    bottom: everywhere(BAR),
};

/// Контекст открытия: его нет.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Args {}

/// Действия строки проекта для манифеста, в порядке [`ROW_KEYS`]. Аргументов у них нет: цель —
/// строка под курсором вида.
pub const COMMANDS: [CommandSpec; ROW_KEYS.len()] = {
    let mut specs = [CommandSpec {
        name: "",
        args: "{}",
        title: "",
    }; ROW_KEYS.len()];
    let mut index = 0;
    while index < specs.len() {
        specs[index].name = ROW_KEYS[index].1;
        index += 1;
    }
    specs
};

/// Клавиши действий строки проекта по умолчанию, в порядке [`ROW_KEYS`].
pub const KEYMAP: [KeyDefault; ROW_KEYS.len()] = {
    let mut keys = [KeyDefault {
        action: "",
        key: "",
    }; ROW_KEYS.len()];
    let mut index = 0;
    while index < keys.len() {
        keys[index].key = ROW_KEYS[index].0;
        keys[index].action = ROW_KEYS[index].1;
        index += 1;
    }
    keys
};

/// Причина отказа: действие исполняет вид панели, данным панели оно не адресовано.
pub const VIEW_ACTION: &str = "view_action";

/// Действия строки проекта ([`ROW_KEYS`]). Модель курсора не знает: командой `panel.command`
/// они не исполняются.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "name", content = "args", deny_unknown_fields)]
pub enum Command {
    #[serde(rename = "navigator.hide")]
    Hide {},
    #[serde(rename = "navigator.rename")]
    Rename {},
    #[serde(rename = "navigator.remove")]
    Remove {},
    #[serde(rename = "navigator.list_down")]
    ListDown {},
    #[serde(rename = "navigator.list_up")]
    ListUp {},
    #[serde(rename = "navigator.restore")]
    Restore {},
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
            Command::Hide {}
            | Command::Rename {}
            | Command::Remove {}
            | Command::ListDown {}
            | Command::ListUp {}
            | Command::Restore {} => Err(Refusal::new(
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

    fn adapt(&self, geometry: &Geometry, _state: &()) -> Presentation {
        let variant = match geometry.zone {
            Zone::Left => SIDE,
            Zone::Right => SIDE,
            Zone::Center => FULL,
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
            // Дерево стоит в теле каждой зоны: действие строки под курсором достижимо прямо.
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
    use serde_json::json;
    use shellio_plugin_api::{DynModel, Entry, Registry, Step};

    use super::*;

    fn model() -> DynModel {
        DynModel::new(Model)
    }

    #[test]
    fn row_actions_and_their_keys_follow_the_table_of_row_keys() {
        let names: Vec<&str> = COMMANDS.iter().map(|spec| spec.name).collect();
        let expected: Vec<&str> = ROW_KEYS.iter().map(|(_, name, _)| *name).collect();
        assert_eq!(names, expected);
        for spec in COMMANDS {
            assert_eq!((spec.args, spec.title), ("{}", ""), "{}", spec.name);
        }
        let keys: Vec<(&str, &str)> = KEYMAP.iter().map(|key| (key.key, key.action)).collect();
        let expected: Vec<(&str, &str)> = ROW_KEYS
            .iter()
            .map(|(key, name, _)| (*key, *name))
            .collect();
        assert_eq!(keys, expected);
        // Манифест несёт их вместе с признаками вида с деревом.
        let shipped = Model.manifest();
        assert_eq!(
            (shipped.commands.len(), shipped.keymap.len()),
            (ROW_KEYS.len(), ROW_KEYS.len())
        );
        assert_eq!((shipped.list_keys, shipped.filter), (true, true));
    }

    #[test]
    fn manifest_with_row_actions_registers_and_parses_every_example() {
        Registry::build(vec![Entry::new(Model, VARIANTS)]).unwrap();
        model().check_examples().unwrap();
    }

    #[test]
    fn row_action_sent_to_the_panel_data_is_refused_with_a_reason() {
        let model = model();
        for spec in COMMANDS {
            for args in [None, Some(json!({}))] {
                let refusal = model.command("null", spec.name, args).unwrap_err();
                assert_eq!(refusal.reason, VIEW_ACTION, "{}", spec.name);
                assert_eq!(refusal.message, "действие исполняет вид панели");
            }
            // Аргументов у действия нет.
            let refusal = model
                .command("null", spec.name, Some(json!({"project": "a"})))
                .unwrap_err();
            assert_eq!(refusal.reason, Refusal::ARGS_INVALID, "{}", spec.name);
        }
        let refusal = model.command("null", "navigator.open", None).unwrap_err();
        assert_eq!(refusal.reason, Refusal::COMMAND_UNKNOWN);
    }

    #[test]
    fn panel_has_no_data() {
        let model = model();
        let state = model.init(None).unwrap();
        assert_eq!(state, "null");
        model.check(&state).unwrap();
        assert_eq!(model.init(Some(json!({}))).unwrap(), "null");
        assert_eq!(model.reopen(&state, None).unwrap(), Step::Unchanged);
        assert_eq!(
            model.reopen(&state, Some(json!({}))).unwrap(),
            Step::Unchanged
        );
    }

    #[test]
    fn open_context_and_actions_are_refused() {
        let model = model();
        let refusal = model.init(Some(json!({"path": "/"}))).unwrap_err();
        assert_eq!(refusal.reason, Refusal::ARGS_INVALID);
        let refusal = model
            .command("null", "navigator.anything", None)
            .unwrap_err();
        assert_eq!(refusal.reason, Refusal::COMMAND_UNKNOWN);
        assert!(serde_json::from_value::<Command>(json!({"name": "navigator.anything"})).is_err());
        model.check_examples().unwrap();
    }

    #[test]
    fn older_data_does_not_exist() {
        assert!(model().migrate(0, "null").is_err());
    }

    #[test]
    fn body_is_one_region_and_the_variant_follows_the_zone() {
        let model = model();
        for (zone, variant) in [
            (Zone::Left, SIDE),
            (Zone::Right, SIDE),
            (Zone::Center, FULL),
            (Zone::Bottom, BAR),
        ] {
            let geometry = Geometry::of(zone, 320.0, 240.0);
            let presentation = model.adapt(&geometry, "null").unwrap();
            assert_eq!(presentation.variant, variant);
            assert_eq!(presentation.variant, VARIANTS.get(zone, geometry.size));
            let reach: Vec<(&str, Via)> = presentation
                .reach
                .iter()
                .map(|reach| (reach.action, reach.via))
                .collect();
            let expected: Vec<(&str, Via)> = ROW_KEYS
                .iter()
                .map(|(_, name, _)| (*name, Via::Direct))
                .collect();
            assert_eq!(reach, expected, "{zone:?}");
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
