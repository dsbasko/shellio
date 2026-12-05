//! Перевод действия таблицы keymap в исполнение (ADR-0010, «Уточнено в P1.6 (планирование)»).
//!
//! Перевод идёт в два шага. [`recognize`] по имени и `args` привязки называет путь исполнения и от
//! сцены не зависит: неизвестное имя — `None`, а не молча поглощённая клавиша. [`command`] строит
//! команду ядра по сцене в момент нажатия и вправе ничего не построить: действовать не на что.

use std::collections::BTreeMap;
use std::num::NonZeroU32;

use serde_json::Value;
use shellio_control::{KEYMAP_RECORD, KeymapBind, KeymapEdit, KeymapRecord, KeymapUnbind};
use shellio_core::{Command, PanelId, ResizeStep, SplitAxis, State, UiCommand, WorkspaceId};
use shellio_keymap::{Chord, Context, Keymap, Mods, Sequence};
use shellio_layout::Direction;
use shellio_plugin_api::Registry;
use shellio_settings::{Key, Value as SettingValue};

use crate::scene::{self, PanelMenuItem, Scene};
use crate::settings_service;

const PANEL_OPEN: &str = "panel.open.";

/// Изменение параметра настроек: `args` обязательны.
pub const SETTINGS_SET: &str = "settings.set";

/// Перечитывание `settings.toml`.
pub const SETTINGS_RELOAD: &str = "settings.reload";

/// Воркспейс по номеру: `Cmd-1`…`Cmd-9` (ADR-0010, «Уточнено в P1.7 (планирование)»).
pub const WORKSPACE_INDEX: &str = "workspace.focus.index";

/// Действия каталога (ADR-0007, «Уточнено в P1.7 (планирование)»): имя keymap совпадает с именем
/// команды ядра, `args` привязки — её поля без `cmd`.
pub const CATALOG_ACTIONS: [&str; 21] = [
    "folder.open",
    "project.add",
    "project.forget",
    "project.hide",
    "project.move",
    "project.open",
    "project.order",
    "project.remove",
    "project.rename",
    "project.restore",
    "project.scan",
    "project.show",
    "window.focus_workspace",
    "workbench.create",
    "workbench.open",
    "workbench.rename",
    "workspace.create",
    "workspace.delete",
    "workspace.order",
    "workspace.rename",
    "workspace.restore",
];

/// Действие раскладки для панели с фокусом: одна команда ядра.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutAction {
    /// `panel.focus.*`: фокус на соседнюю плитку.
    Focus(Direction),
    /// `panel.move.*`, `panel.move_part.*` и `panel.close`: пункт меню «…» плитки.
    Item(PanelMenuItem),
    /// `layout.split` с осью привязки или без неё.
    Split(Option<SplitAxis>),
    Only,
    Equal,
    Zoom,
    /// `layout.grow`, `layout.shrink`, `layout.wider`, `layout.narrower`.
    Resize(ResizeStep),
    TabPrev,
    TabNext,
    TabSelect(NonZeroU32),
    /// `panel.select` с явной панелью.
    Select(PanelId),
}

/// Действие службы настроек (ADR-0007, «Уточнено в P1.8 (планирование): настройки»): тот же порт,
/// что у запросов `settings.set` и `settings.reload`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    /// `settings.set {key, value}`.
    Set(Key, SettingValue),
    /// `settings.reload`.
    Reload,
}

/// Изменение `settings.set` по `args` привязки: обязательные поля `key` и `value`, значение — значение
/// TOML параметра.
pub fn settings_set(args: Option<&Value>) -> Result<SettingsAction, String> {
    let Some(args) = args else {
        return Err("нужны key и value".to_owned());
    };
    let Some(object) = args.as_object() else {
        return Err("аргументы — таблица".to_owned());
    };
    if let Some(extra) = object
        .keys()
        .find(|name| !matches!(name.as_str(), "key" | "value"))
    {
        return Err(format!("лишнее поле «{extra}»"));
    }
    let (Some(Value::String(key)), Some(value)) = (object.get("key"), object.get("value")) else {
        return Err("key — имя параметра, value — его значение".to_owned());
    };
    settings_service::parse_set(key, value)
        .map(|(key, value)| SettingsAction::Set(key, value))
        .map_err(|error| error.reason().to_owned())
}

/// Изменение привязок по `args` действий `keymap.bind` и `keymap.unbind`: обязательное тело
/// одноимённого запроса, разбор общий с проводом.
pub fn keymap_edit(name: &str, args: Option<&Value>) -> Result<KeymapEdit, String> {
    let Some(args) = args else {
        return Err("нужны action и sequence".to_owned());
    };
    let parsed = if name == KEYMAP_BIND {
        serde_json::from_value::<KeymapBind>(args.clone()).map(KeymapEdit::Bind)
    } else {
        serde_json::from_value::<KeymapUnbind>(args.clone()).map(KeymapEdit::Unbind)
    };
    parsed.map_err(|error| error.to_string())
}

/// Цель записи сочетания по `args` действия `keymap.record`: обязательное тело одноимённой
/// UI-команды, разбор общий с проводом.
pub fn keymap_record(args: Option<&Value>) -> Result<KeymapRecord, String> {
    let Some(args) = args else {
        return Err("нужен action".to_owned());
    };
    serde_json::from_value::<KeymapRecord>(args.clone()).map_err(|error| error.to_string())
}

/// Привязать последовательность к цели редактора клавиш: `args` обязательны.
pub const KEYMAP_BIND: &str = "keymap.bind";

/// Снять привязки цели редактора клавиш: `args` обязательны.
pub const KEYMAP_UNBIND: &str = "keymap.unbind";

/// Путь исполнения действия keymap.
#[derive(Clone, Debug, PartialEq)]
pub enum KeyAction {
    /// Действие интерфейса: единый обработчик `UiCommand`. У `mode.*` режим уже сменило решение
    /// маршрутизатора, клавиша его только применяет.
    Ui(UiCommand),
    /// `panel.filter` с текстом привязки.
    Filter(String),
    Layout(LayoutAction),
    /// `panel.open.<plugin>`: панель плагина в открытой рабочей области. `args` — аргументы
    /// открытия, их разбирает модель плагина; их даёт строка поиска, привязка keymap — нет.
    Open {
        plugin: String,
        args: Option<Value>,
    },
    /// Действие плагина панели с фокусом. Без `args` аргументы даёт вид панели.
    Plugin {
        name: String,
        args: Option<Value>,
    },
    /// `keymap.reload`: служба читает файл заново.
    Reload,
    /// `settings.set` и `settings.reload`: служба настроек.
    Settings(SettingsAction),
    /// `keymap.bind` и `keymap.unbind`: запись `keymap.toml` службой keymap, тот же порт, что у
    /// одноимённых запросов.
    Keymap(KeymapEdit),
    /// `keymap.record`: sheet «Записать сочетание» цели, тот же обработчик окна, что у
    /// одноимённой UI-команды.
    Record(KeymapRecord),
    /// Действие каталога: команда ядра из `args` привязки, тот же обработчик, что у CLI. Без
    /// `args` цель даёт вид панели (план `navigator-panel`), до него действовать не на что.
    Catalog(Option<Command>),
    /// `workspace.focus.index`: `window.focus_workspace` по номеру с единицы.
    WorkspaceIndex(NonZeroU32),
}

/// Команда ядра действия каталога `name` по `args` привязки: поля команды без `cmd`, лишнее и
/// недостающее поле — отказ.
pub fn catalog_command(name: &str, args: &Value) -> Result<Command, String> {
    let Some(object) = args.as_object() else {
        return Err("аргументы — таблица".to_owned());
    };
    if object.contains_key("cmd") {
        return Err("лишнее поле «cmd»".to_owned());
    }
    let mut fields = object.clone();
    fields.insert("cmd".to_owned(), Value::String(name.to_owned()));
    serde_json::from_value(Value::Object(fields))
        .map_err(|_| format!("аргументы — поля команды «{name}»"))
}

/// Номер воркспейса из поля `index`.
pub fn workspace_index(index: Option<&Value>) -> Result<NonZeroU32, String> {
    index
        .and_then(Value::as_u64)
        .and_then(|index| u32::try_from(index).ok())
        .and_then(NonZeroU32::new)
        .ok_or_else(|| "index — номер воркспейса с единицы".to_owned())
}

/// Воркспейс номера `index`: место среди неудалённых по `(position, id)`, начиная с единицы.
/// `None` — воркспейса с таким номером нет.
pub fn workspace_at(state: &State, index: NonZeroU32) -> Option<WorkspaceId> {
    let place = usize::try_from(index.get() - 1).ok()?;
    state
        .workspaces_in_order()
        .get(place)
        .map(|workspace| workspace.id)
}

/// Единственное поле `key` таблицы `args`.
fn field<'a>(args: Option<&'a Value>, key: &str) -> Result<Option<&'a Value>, String> {
    let Some(args) = args else {
        return Ok(None);
    };
    let Some(object) = args.as_object() else {
        return Err("аргументы — таблица".to_owned());
    };
    match object.keys().find(|name| name.as_str() != key) {
        Some(extra) => Err(format!("лишнее поле «{extra}»")),
        None => Ok(object.get(key)),
    }
}

fn no_args(args: Option<&Value>) -> Result<(), String> {
    match args {
        None => Ok(()),
        Some(_) => Err("действие не принимает аргументы".to_owned()),
    }
}

fn direction(name: &str) -> Option<Direction> {
    match name {
        "panel.focus.left" => Some(Direction::Left),
        "panel.focus.down" => Some(Direction::Down),
        "panel.focus.up" => Some(Direction::Up),
        "panel.focus.right" => Some(Direction::Right),
        _ => None,
    }
}

/// Действие раскладки по имени; `None` — имя не из раскладки.
fn layout(name: &str, args: Option<&Value>) -> Option<Result<LayoutAction, String>> {
    let plain = |action: LayoutAction| Some(no_args(args).map(|()| action));
    if let Some(direction) = direction(name) {
        return plain(LayoutAction::Focus(direction));
    }
    if let Some(item) = PanelMenuItem::of_id(name) {
        return plain(LayoutAction::Item(item));
    }
    if let Some(step) = ResizeStep::from_keymap_name(name) {
        return plain(LayoutAction::Resize(step));
    }
    match name {
        "layout.only" => plain(LayoutAction::Only),
        "layout.equal" => plain(LayoutAction::Equal),
        "layout.zoom" => plain(LayoutAction::Zoom),
        "tab.prev" => plain(LayoutAction::TabPrev),
        "tab.next" => plain(LayoutAction::TabNext),
        "layout.split" => Some(field(args, "axis").and_then(|axis| {
            match axis {
                None => Ok(LayoutAction::Split(None)),
                Some(axis) => serde_json::from_value(axis.clone())
                    .map(|axis| LayoutAction::Split(Some(axis)))
                    .map_err(|_| "axis — row или stack".to_owned()),
            }
        })),
        "tab.select" => Some(field(args, "index").and_then(|index| {
            index
                .and_then(Value::as_u64)
                .and_then(|index| u32::try_from(index).ok())
                .and_then(NonZeroU32::new)
                .map(LayoutAction::TabSelect)
                .ok_or_else(|| "index — номер вкладки с единицы".to_owned())
        })),
        "panel.select" => Some(field(args, "panel").and_then(|panel| {
            panel
                .and_then(|panel| serde_json::from_value(panel.clone()).ok())
                .map(LayoutAction::Select)
                .ok_or_else(|| "panel — id панели".to_owned())
        })),
        _ => None,
    }
}

/// Путь исполнения действия `name` с `args` привязки. `None` — такого действия нет ни у хоста, ни
/// у плагинов реестра; `Err` — `args` действию не подходят, причину показывает строка статуса.
pub fn recognize(
    registry: &Registry,
    name: &str,
    args: Option<&Value>,
) -> Option<Result<KeyAction, String>> {
    if name == UiCommand::PanelFilter.keymap_name() {
        return Some(field(args, "text").and_then(|text| match text {
            None => Ok(KeyAction::Ui(UiCommand::PanelFilter)),
            Some(Value::String(text)) => Ok(KeyAction::Filter(text.clone())),
            Some(_) => Err("text — строка".to_owned()),
        }));
    }
    if let Some(command) = UiCommand::from_keymap_name(name) {
        return Some(no_args(args).map(|()| KeyAction::Ui(command)));
    }
    if let Some(action) = layout(name, args) {
        return Some(action.map(KeyAction::Layout));
    }
    if CATALOG_ACTIONS.contains(&name) {
        return Some(match args {
            None => Ok(KeyAction::Catalog(None)),
            Some(args) => {
                catalog_command(name, args).map(|command| KeyAction::Catalog(Some(command)))
            }
        });
    }
    if name == WORKSPACE_INDEX {
        return Some(
            field(args, "index")
                .and_then(workspace_index)
                .map(KeyAction::WorkspaceIndex),
        );
    }
    let plain = |action: KeyAction| Some(no_args(args).map(|()| action));
    if name == "keymap.reload" {
        return plain(KeyAction::Reload);
    }
    if name == SETTINGS_RELOAD {
        return plain(KeyAction::Settings(SettingsAction::Reload));
    }
    if name == SETTINGS_SET {
        return Some(settings_set(args).map(KeyAction::Settings));
    }
    if name == KEYMAP_BIND || name == KEYMAP_UNBIND {
        return Some(keymap_edit(name, args).map(KeyAction::Keymap));
    }
    if name == KEYMAP_RECORD {
        return Some(keymap_record(args).map(KeyAction::Record));
    }
    if let Some(plugin) = name.strip_prefix(PANEL_OPEN) {
        let known = registry
            .iter()
            .find(|known| known.id().as_str() == plugin)?;
        let plugin = known.id().as_str().to_owned();
        return Some(match args {
            Some(args) if !args.is_object() => Err("аргументы — таблица".to_owned()),
            args => Ok(KeyAction::Open {
                plugin,
                args: args.cloned(),
            }),
        });
    }
    registry
        .iter()
        .any(|plugin| plugin.manifest().has_command(name))
        .then(|| {
            Ok(KeyAction::Plugin {
                name: name.to_owned(),
                args: args.cloned(),
            })
        })
}

/// Команда ядра действия раскладки для панели с фокусом открытой рабочей области. Цель называется
/// явно. `None` — рабочая область не открыта, панели с фокусом нет или действовать не на что.
pub fn command(scene: &Scene, action: LayoutAction) -> Option<Command> {
    let bench = scene.bench.as_ref()?;
    let workbench = bench.workbench;
    match action {
        LayoutAction::Focus(direction) => Some(Command::PanelFocus {
            panel: None,
            workbench: Some(workbench),
            direction: Some(direction),
        }),
        LayoutAction::Only => Some(Command::LayoutOnly {
            workbench: Some(workbench),
        }),
        LayoutAction::TabPrev => Some(Command::TabPrev { workbench }),
        LayoutAction::TabNext => Some(Command::TabNext { workbench }),
        LayoutAction::TabSelect(index) => Some(Command::TabSelect { workbench, index }),
        LayoutAction::Select(panel) => Some(Command::PanelSelect { panel }),
        LayoutAction::Item(item) => scene::item_command(bench, bench.focus?, item),
        LayoutAction::Split(axis) => Some(Command::LayoutSplit {
            panel: bench.focus?,
            open: None,
            axis,
        }),
        LayoutAction::Equal => {
            let zone = bench.layout.locate(bench.focus?)?.zone();
            Some(Command::LayoutEqual {
                workbench: Some(workbench),
                zone,
            })
        }
        // Развёрнутая панель возвращает раскладку той же клавишей, как кнопка её плитки.
        LayoutAction::Zoom if bench.zoomed.is_some() => Some(Command::LayoutZoom {
            panel: None,
            workbench: Some(workbench),
            off: Some(true),
        }),
        LayoutAction::Zoom => Some(Command::LayoutZoom {
            panel: Some(bench.focus?),
            workbench: None,
            off: None,
        }),
        LayoutAction::Resize(step) => Some(step.command(bench.focus?)),
    }
}

/// Эквивалент пункта меню: знак `keyEquivalent` `NSMenuItem` и модификаторы.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuChord {
    pub key: String,
    pub mods: Mods,
}

/// Эквивалент пункта меню для привязки `sequence` (правило плана «Эквивалент меню»): один аккорд
/// с `Cmd`, `Ctrl` или `Alt`. Последовательность, голая клавиша и клавиша без знака эквивалента
/// пункту клавишу не дают.
pub fn menu_chord(sequence: &Sequence) -> Option<MenuChord> {
    let [chord] = sequence.chords() else {
        return None;
    };
    let mods = chord.mods;
    if !(mods.cmd || mods.ctrl || mods.alt) {
        return None;
    }
    // Имя клавиши без модификаторов: знак нижнего регистра раскладки US или имя клавиши.
    let name = Chord::new(chord.key, Mods::NONE).to_string();
    let key = match name.as_str() {
        "Space" => " ",
        "Enter" => "\r",
        "Tab" => "\t",
        "Esc" => "\u{1b}",
        "Backspace" => "\u{8}",
        "Up" => "\u{f700}",
        "Down" => "\u{f701}",
        "Left" => "\u{f702}",
        "Right" => "\u{f703}",
        sign if sign.chars().count() == 1 => sign,
        _ => return None,
    };
    Some(MenuChord {
        key: key.to_owned(),
        mods,
    })
}

/// Эквиваленты пунктов меню `actions` из таблицы `keymap`: первая привязка действия без `args` в
/// контексте `global`, которую выражает [`menu_chord`]. Аккорд контекста `navigation`
/// эквивалентом не становится: через `NSMenu` он сработал бы и в режиме `Input`.
pub fn menu_chords(keymap: &Keymap, actions: &[&str]) -> BTreeMap<String, MenuChord> {
    actions
        .iter()
        .filter_map(|action| {
            keymap
                .sequences_for(&[Context::Global], action, None)
                .into_iter()
                .find_map(menu_chord)
                .map(|chord| ((*action).to_owned(), chord))
        })
        .collect()
}

/// Клавиши кнопок строки вкладок и заглушки «Развернуть» из таблицы `keymap`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ButtonKeys {
    /// `layout.split` с осью `row`.
    pub row: Option<String>,
    /// `layout.split` с осью `stack`.
    pub stack: Option<String>,
    /// `layout.zoom`.
    pub zoom: Option<String>,
}

/// Клавиши кнопок из таблицы `keymap`: первая последовательность действия в контекстах
/// `navigation` и `global`, записанная целиком (`Ctrl-w v`).
pub fn button_keys(keymap: &Keymap) -> ButtonKeys {
    let contexts = [Context::Navigation, Context::Global];
    let key = |action: &str, args: Option<Value>| {
        keymap
            .key_for(&contexts, action, args.as_ref())
            .map(ToString::to_string)
    };
    ButtonKeys {
        row: key("layout.split", Some(serde_json::json!({ "axis": "row" }))),
        stack: key("layout.split", Some(serde_json::json!({ "axis": "stack" }))),
        zoom: key("layout.zoom", None),
    }
}

/// Имена действий пунктов меню: постоянные пункты `fixed` и `panel.open.<plugin>` строк «Открыть
/// панель» по плагинам `plugins`.
pub fn menu_actions(fixed: &[&str], plugins: &[&str]) -> Vec<String> {
    fixed
        .iter()
        .map(|name| (*name).to_owned())
        .chain(plugins.iter().map(|plugin| format!("{PANEL_OPEN}{plugin}")))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use serde_json::json;
    use shellio_core::{HistoryStep, layout_metrics};
    use shellio_keymap::Keymap;
    use shellio_layout::Zone;

    use super::*;
    use crate::keymap_service::{Actions, host_action_names};
    use crate::scene::tests::{SMALL, fixture, registry};

    fn known(registry: &Registry, name: &str, args: Option<Value>) -> KeyAction {
        match recognize(registry, name, args.as_ref()) {
            Some(Ok(action)) => action,
            other => panic!("{name} {args:?}: {other:?}"),
        }
    }

    /// Пример `args` действия хоста, которому они обязательны.
    fn sample(name: &str) -> Option<Value> {
        match name {
            "tab.select" => Some(json!({ "index": 2 })),
            "panel.select" => Some(json!({ "panel": "00000000-0000-0000-0000-000000000009" })),
            WORKSPACE_INDEX => Some(json!({ "index": 2 })),
            SETTINGS_SET => Some(json!({ "key": "appearance.theme", "value": "dark" })),
            KEYMAP_BIND => Some(json!({ "action": "palette.open", "sequence": "Cmd-p" })),
            KEYMAP_UNBIND => Some(json!({ "action": "palette.open" })),
            KEYMAP_RECORD => Some(json!({ "action": "palette.open" })),
            _ => None,
        }
    }

    const MENU: [&str; 8] = [
        "app.quit",
        "window.close",
        "layout.toggle.navigator",
        "layout.toggle.bottom",
        "layout.toggle.side",
        "ui.appearance.system",
        "ui.appearance.light",
        "ui.appearance.dark",
    ];

    /// Запись эквивалента: модификаторы и знак.
    fn written(chord: &MenuChord) -> String {
        let Mods {
            cmd,
            ctrl,
            alt,
            shift,
        } = chord.mods;
        [
            (ctrl, "ctrl+"),
            (alt, "opt+"),
            (shift, "shift+"),
            (cmd, "cmd+"),
        ]
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .chain([chord.key.as_str()])
        .collect()
    }

    #[test]
    fn menu_items_show_the_keys_of_the_table() {
        let actions = Actions::of(Arc::new(registry()));
        let defaults = Keymap::defaults(actions.panels()).unwrap();
        let shown = |keymap: &Keymap| -> Vec<(String, String)> {
            menu_chords(keymap, &MENU)
                .iter()
                .map(|(action, chord)| (action.clone(), written(chord)))
                .collect()
        };
        let pairs = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs
                .iter()
                .map(|(action, key)| ((*action).to_owned(), (*key).to_owned()))
                .collect()
        };
        assert_eq!(
            shown(&defaults),
            pairs(&[
                ("app.quit", "cmd+q"),
                ("layout.toggle.bottom", "cmd+j"),
                ("layout.toggle.navigator", "cmd+0"),
                ("layout.toggle.side", "opt+cmd+0"),
                ("window.close", "cmd+w"),
            ]),
            "действия оформления клавиш по умолчанию не имеют"
        );

        // Правка файла: снятая клавиша уходит из пункта, новая приходит; последовательность и
        // привязка контекста `navigation` эквивалентом не становятся.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keymap.toml");
        std::fs::write(
            &path,
            r#"[global]
"Cmd-Alt-b" = "layout.toggle.bottom"
"Cmd-j" = false
"Cmd-0" = false
"Cmd-q" = false
"Ctrl-x q" = "app.quit"
"Cmd-D" = "ui.appearance.dark"
"Cmd-Enter" = "ui.appearance.light"
"Cmd-F5" = "ui.appearance.system"

[navigation]
"Cmd-u" = "layout.toggle.navigator"
"#,
        )
        .unwrap();
        let next = crate::keymap_service::load(&defaults, &path, &actions).unwrap();
        assert_eq!(
            next.diagnostics(),
            [],
            "файл разобран без отключённых строк"
        );
        assert_eq!(
            shown(&next),
            pairs(&[
                ("layout.toggle.bottom", "opt+cmd+b"),
                ("layout.toggle.side", "opt+cmd+0"),
                ("ui.appearance.dark", "shift+cmd+d"),
                ("ui.appearance.light", "cmd+\r"),
                ("window.close", "cmd+w"),
            ])
        );
    }

    #[test]
    fn open_panel_items_take_the_keys_of_their_actions() {
        let registry = registry();
        let plugins: Vec<&str> = crate::scene::open_rows(&registry)
            .iter()
            .map(|row| row.plugin)
            .collect();
        assert!(plugins.contains(&"demo-list"), "{plugins:?}");
        let names = menu_actions(&MENU, &plugins);
        assert_eq!(names.len(), MENU.len() + plugins.len());
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let actions = Actions::of(Arc::new(registry));
        let defaults = Keymap::defaults(actions.panels()).unwrap();
        let default_chords = menu_chords(&defaults, &names);
        assert_eq!(
            default_chords
                .iter()
                .filter(|(action, _)| action.starts_with(PANEL_OPEN))
                .map(|(action, chord)| (action.as_str(), written(chord)))
                .collect::<Vec<_>>(),
            [("panel.open.settings", "cmd+,".to_owned())],
            "по умолчанию клавиша есть только у открытия настроек"
        );

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keymap.toml");
        std::fs::write(
            &path,
            "[global]\n\"Cmd-Alt-p\" = \"panel.open.demo-list\"\n",
        )
        .unwrap();
        let next = crate::keymap_service::load(&defaults, &path, &actions).unwrap();
        assert_eq!(next.diagnostics(), []);
        let shown = menu_chords(&next, &names);
        assert_eq!(
            shown.get("panel.open.demo-list").map(written).as_deref(),
            Some("opt+cmd+p")
        );
        assert_eq!(
            shown
                .keys()
                .filter(|action| action.starts_with(PANEL_OPEN))
                .count(),
            2,
            "клавишу получают названный плагин и настройки"
        );
    }

    #[test]
    fn button_keys_follow_the_table() {
        let actions = Actions::of(Arc::new(registry()));
        let defaults = Keymap::defaults(actions.panels()).unwrap();
        assert_eq!(
            button_keys(&defaults),
            ButtonKeys {
                row: Some("Ctrl-w v".to_owned()),
                stack: Some("Ctrl-w s".to_owned()),
                zoom: Some("Ctrl-w z".to_owned()),
            }
        );

        // Новая таблица: снятая клавиша уходит из подписи, новая приходит, нетронутая остаётся.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keymap.toml");
        std::fs::write(
            &path,
            r#"[navigation]
"Ctrl-w z" = false
"Ctrl-w v" = false
"Ctrl-w |" = { action = "layout.split", args = { axis = "row" } }
"#,
        )
        .unwrap();
        let next = crate::keymap_service::load(&defaults, &path, &actions).unwrap();
        assert_eq!(next.diagnostics(), []);
        assert_eq!(
            button_keys(&next),
            ButtonKeys {
                row: Some("Ctrl-w |".to_owned()),
                stack: Some("Ctrl-w s".to_owned()),
                zoom: None,
            }
        );
    }

    #[test]
    fn menu_chord_needs_one_chord_with_a_modifier() {
        let leader = Chord::parse("Space").unwrap();
        let of = |text: &str| menu_chord(&Sequence::parse(text, leader).unwrap());
        assert_eq!(of("j"), None, "голая клавиша");
        assert_eq!(of("J"), None, "один Shift — не модификатор эквивалента");
        assert_eq!(of("Ctrl-w z"), None, "последовательность");
        assert_eq!(of("Cmd-F1"), None, "клавиша без знака эквивалента");
        assert_eq!(
            of("Ctrl-\\").map(|c| written(&c)).as_deref(),
            Some("ctrl+\\")
        );
        assert_eq!(
            of("Cmd-?").map(|c| written(&c)).as_deref(),
            Some("shift+cmd+/")
        );
        assert_eq!(of("Cmd-Alt-Up").map(|c| c.key).as_deref(), Some("\u{f700}"));
    }

    #[test]
    fn every_action_of_the_table_and_of_the_registry_has_a_path() {
        let registry = Arc::new(registry());
        let actions = Actions::of(Arc::clone(&registry));
        let keymap = Keymap::defaults(actions.panels()).unwrap();
        for binding in keymap.bindings() {
            known(&registry, &binding.action, binding.args.clone());
        }
        for name in host_action_names() {
            known(&registry, name, sample(name));
        }
        for plugin in registry.iter() {
            let open = format!("{PANEL_OPEN}{}", plugin.id().as_str());
            assert_eq!(
                known(&registry, &open, None),
                KeyAction::Open {
                    plugin: plugin.id().as_str().to_owned(),
                    args: None,
                }
            );
            for spec in plugin.manifest().commands {
                assert_eq!(
                    known(&registry, spec.name, None),
                    KeyAction::Plugin {
                        name: spec.name.to_owned(),
                        args: None,
                    }
                );
            }
        }
    }

    #[test]
    fn settings_actions_take_the_service_path() {
        use shellio_settings::Theme;

        let registry = registry();
        assert_eq!(
            known(
                &registry,
                SETTINGS_SET,
                Some(json!({ "key": "appearance.theme", "value": "light" }))
            ),
            KeyAction::Settings(SettingsAction::Set(
                Key::AppearanceTheme,
                SettingValue::Theme(Theme::Light)
            ))
        );
        assert_eq!(
            known(
                &registry,
                SETTINGS_SET,
                Some(json!({ "key": "workspaces.cross_attention", "value": true }))
            ),
            KeyAction::Settings(SettingsAction::Set(
                Key::WorkspacesCrossAttention,
                SettingValue::Bool(true)
            ))
        );
        assert_eq!(
            known(&registry, SETTINGS_RELOAD, None),
            KeyAction::Settings(SettingsAction::Reload)
        );
        for (name, args) in [
            (SETTINGS_SET, None),
            (SETTINGS_SET, Some(json!([]))),
            (SETTINGS_SET, Some(json!({ "key": "appearance.theme" }))),
            (SETTINGS_SET, Some(json!({ "key": 1, "value": true }))),
            (
                SETTINGS_SET,
                Some(json!({ "key": "nobody.knows", "value": true })),
            ),
            (
                SETTINGS_SET,
                Some(json!({ "key": "appearance.theme", "value": true })),
            ),
            (
                SETTINGS_SET,
                Some(json!({ "key": "appearance.theme", "value": "dark", "x": 1 })),
            ),
            (SETTINGS_RELOAD, Some(json!({}))),
        ] {
            assert!(
                matches!(recognize(&registry, name, args.as_ref()), Some(Err(_))),
                "{name} {args:?}"
            );
        }
    }

    /// `keymap.bind` и `keymap.unbind` разбирают `args` тем же телом, что запросы провода, и идут
    /// путём службы keymap.
    #[test]
    fn keymap_edit_actions_take_the_service_path() {
        let registry = registry();
        assert_eq!(
            known(
                &registry,
                KEYMAP_BIND,
                Some(json!({
                    "action": "layout.split", "args": { "axis": "row" },
                    "sequence": "<leader>z v", "replace": true, "base": "00ff"
                }))
            ),
            KeyAction::Keymap(KeymapEdit::Bind(KeymapBind {
                action: "layout.split".to_owned(),
                args: Some(json!({ "axis": "row" })),
                sequence: "<leader>z v".to_owned(),
                replace: shellio_control::KeymapReplace::Base("00ff".to_owned()),
            }))
        );
        assert_eq!(
            known(
                &registry,
                KEYMAP_UNBIND,
                Some(json!({ "action": "palette.open" }))
            ),
            KeyAction::Keymap(KeymapEdit::Unbind(KeymapUnbind {
                action: "palette.open".to_owned(),
                args: None,
            }))
        );
        for (name, args) in [
            (KEYMAP_BIND, None),
            (KEYMAP_BIND, Some(json!([]))),
            (KEYMAP_BIND, Some(json!({ "action": "palette.open" }))),
            (
                KEYMAP_BIND,
                Some(json!({ "action": "palette.open", "sequence": "Cmd-p", "base": "00" })),
            ),
            (KEYMAP_UNBIND, None),
            (
                KEYMAP_UNBIND,
                Some(json!({ "action": "palette.open", "x": 1 })),
            ),
        ] {
            assert!(
                matches!(recognize(&registry, name, args.as_ref()), Some(Err(_))),
                "{name} {args:?}"
            );
        }
    }

    /// `keymap.record` разбирает `args` телом UI-команды и идёт обработчиком записи окна.
    #[test]
    fn keymap_record_takes_the_window_record_path() {
        let registry = registry();
        assert_eq!(
            known(
                &registry,
                KEYMAP_RECORD,
                Some(json!({ "action": "layout.split", "args": { "axis": "stack" } }))
            ),
            KeyAction::Record(KeymapRecord {
                action: "layout.split".to_owned(),
                args: Some(json!({ "axis": "stack" })),
            })
        );
        for args in [
            None,
            Some(json!([])),
            Some(json!({})),
            Some(json!({ "action": "palette.open", "sequence": "Cmd-p" })),
        ] {
            assert!(
                matches!(
                    recognize(&registry, KEYMAP_RECORD, args.as_ref()),
                    Some(Err(_))
                ),
                "{args:?}"
            );
        }
        let actions = Actions::of(Arc::new(registry));
        assert!(
            actions
                .check(KEYMAP_RECORD, Some(&json!({ "action": "palette.open" })))
                .is_ok()
        );
        assert!(actions.check(KEYMAP_RECORD, None).is_err());
        assert!(
            actions
                .check(
                    KEYMAP_RECORD,
                    Some(&json!({ "action": "palette.open", "x": 1 }))
                )
                .is_err()
        );
    }

    #[test]
    fn unknown_names_have_no_path() {
        let registry = registry();
        for name in ["layout.resize_by", "panel.open.nobody", "nobody.act", ""] {
            assert_eq!(recognize(&registry, name, None), None, "{name}");
        }
    }

    #[test]
    fn host_names_keep_their_paths() {
        let registry = registry();
        let paths: BTreeSet<&str> = host_action_names()
            .filter(|name| matches!(known(&registry, name, sample(name)), KeyAction::Layout(_)))
            .collect();
        let expected: BTreeSet<&str> = [
            "layout.equal",
            "layout.grow",
            "layout.narrower",
            "layout.only",
            "layout.shrink",
            "layout.split",
            "layout.wider",
            "layout.zoom",
            "panel.close",
            "panel.focus.down",
            "panel.focus.left",
            "panel.focus.right",
            "panel.focus.up",
            "panel.move.down",
            "panel.move.left",
            "panel.move.right",
            "panel.move.up",
            "panel.move_part.next",
            "panel.move_part.prev",
            "panel.select",
            "tab.next",
            "tab.prev",
            "tab.select",
        ]
        .into();
        assert_eq!(paths, expected);
        assert_eq!(
            known(&registry, "mode.toggle", None),
            KeyAction::Ui(UiCommand::from_keymap_name("mode.toggle").unwrap())
        );
        assert_eq!(
            known(&registry, "history.back", None),
            KeyAction::Ui(UiCommand::History(HistoryStep::Back))
        );
        assert_eq!(
            known(&registry, "history.forward", None),
            KeyAction::Ui(UiCommand::History(HistoryStep::Forward))
        );
        assert_eq!(known(&registry, "keymap.reload", None), KeyAction::Reload);
    }

    #[test]
    fn binding_args_are_parsed_strictly() {
        let registry = registry();
        assert_eq!(
            known(&registry, "layout.split", Some(json!({ "axis": "stack" }))),
            KeyAction::Layout(LayoutAction::Split(Some(SplitAxis::Stack)))
        );
        assert_eq!(
            known(&registry, "layout.split", None),
            KeyAction::Layout(LayoutAction::Split(None))
        );
        assert_eq!(
            known(&registry, "tab.select", Some(json!({ "index": 3 }))),
            KeyAction::Layout(LayoutAction::TabSelect(NonZeroU32::new(3).unwrap()))
        );
        assert_eq!(
            known(&registry, "panel.filter", Some(json!({ "text": "ab" }))),
            KeyAction::Filter("ab".to_owned())
        );
        assert_eq!(
            known(&registry, "panel.filter", None),
            KeyAction::Ui(UiCommand::PanelFilter)
        );
        assert_eq!(
            known(
                &registry,
                "panel.open.demo-list",
                Some(json!({ "key": "c" }))
            ),
            KeyAction::Open {
                plugin: "demo-list".to_owned(),
                args: Some(json!({ "key": "c" })),
            }
        );
        for (name, args) in [
            ("panel.open.demo-list", json!(["c"])),
            ("panel.open.demo-list", json!("c")),
            ("layout.split", json!({ "axis": "up" })),
            ("layout.split", json!({ "axis": "row", "open": "x" })),
            ("tab.select", json!({ "index": 0 })),
            ("tab.select", json!({})),
            ("panel.select", json!({ "panel": 7 })),
            ("panel.filter", json!({ "text": 1 })),
            ("layout.zoom", json!({})),
            ("app.quit", json!({ "now": true })),
            ("history.back", json!([])),
        ] {
            assert!(
                matches!(recognize(&registry, name, Some(&args)), Some(Err(_))),
                "{name} {args}"
            );
        }
        assert!(matches!(
            recognize(&registry, "tab.select", None),
            Some(Err(_))
        ));
    }

    #[test]
    fn layout_actions_name_the_focused_panel_and_the_open_workbench() {
        let fixture = fixture();
        let scene = Scene::of(&fixture.state, &registry(), SMALL, layout_metrics());
        let bench = scene.bench.as_ref().unwrap();
        let focus = bench.focus.unwrap();
        let workbench = fixture.workbench;
        let zone = bench.layout.locate(focus).unwrap().zone();

        assert_eq!(
            command(&scene, LayoutAction::Focus(Direction::Left)),
            Some(Command::PanelFocus {
                panel: None,
                workbench: Some(workbench),
                direction: Some(Direction::Left),
            })
        );
        assert_eq!(
            command(&scene, LayoutAction::Split(Some(SplitAxis::Row))),
            Some(Command::LayoutSplit {
                panel: focus,
                open: None,
                axis: Some(SplitAxis::Row),
            })
        );
        assert_eq!(
            command(&scene, LayoutAction::Zoom),
            Some(Command::LayoutZoom {
                panel: Some(focus),
                workbench: None,
                off: None,
            })
        );
        assert_eq!(
            command(&scene, LayoutAction::Equal),
            Some(Command::LayoutEqual {
                workbench: Some(workbench),
                zone,
            })
        );
        assert_eq!(
            command(&scene, LayoutAction::Only),
            Some(Command::LayoutOnly {
                workbench: Some(workbench),
            })
        );
        assert_eq!(
            command(&scene, LayoutAction::Resize(ResizeStep::Wider)),
            Some(ResizeStep::Wider.command(focus))
        );
        assert_eq!(
            command(&scene, LayoutAction::TabNext),
            Some(Command::TabNext { workbench })
        );
        assert_eq!(
            command(&scene, LayoutAction::TabSelect(NonZeroU32::new(2).unwrap())),
            Some(Command::TabSelect {
                workbench,
                index: NonZeroU32::new(2).unwrap(),
            })
        );
        assert_eq!(
            command(&scene, LayoutAction::Item(PanelMenuItem::Close)),
            Some(Command::PanelClose { panel: focus })
        );
        let target = if zone == Zone::Bottom {
            Zone::Center
        } else {
            Zone::Bottom
        };
        assert_eq!(
            command(&scene, LayoutAction::Item(PanelMenuItem::Zone(target))),
            Some(Command::PanelMove {
                panel: focus,
                zone: target,
            })
        );
        assert_eq!(
            command(&scene, LayoutAction::Select(fixture.terminal)),
            Some(Command::PanelSelect {
                panel: fixture.terminal,
            })
        );
    }

    #[test]
    fn zoomed_panel_returns_the_layout_by_the_same_action() {
        let mut fixture = fixture();
        let terminal = fixture.terminal;
        fixture
            .state
            .layouts
            .get_mut(&fixture.workbench)
            .unwrap()
            .zoomed = Some(terminal);
        let scene = Scene::of(&fixture.state, &registry(), SMALL, layout_metrics());
        assert!(scene.bench.as_ref().unwrap().zoomed.is_some());
        assert_eq!(
            command(&scene, LayoutAction::Zoom),
            Some(Command::LayoutZoom {
                panel: None,
                workbench: Some(fixture.workbench),
                off: Some(true),
            })
        );
    }

    #[test]
    fn without_an_open_workbench_there_is_nothing_to_act_on() {
        let mut fixture = fixture();
        fixture.state.window.route = shellio_core::Route::WorkspaceHome;
        let scene = Scene::of(&fixture.state, &registry(), SMALL, layout_metrics());
        for action in [
            LayoutAction::Focus(Direction::Up),
            LayoutAction::Only,
            LayoutAction::Zoom,
            LayoutAction::TabPrev,
            LayoutAction::Item(PanelMenuItem::Close),
        ] {
            assert_eq!(command(&scene, action), None, "{action:?}");
        }
    }

    #[test]
    fn catalog_actions_are_the_host_names_of_core_commands() {
        let registry = registry();
        for name in CATALOG_ACTIONS {
            assert!(host_action_names().any(|host| host == name), "{name}");
            assert_eq!(
                known(&registry, name, None),
                KeyAction::Catalog(None),
                "{name}"
            );
        }
        let project = "00000000-0000-0000-0000-000000000002";
        assert_eq!(
            known(
                &registry,
                "project.open",
                Some(json!({ "project": project }))
            ),
            KeyAction::Catalog(Some(Command::ProjectOpen {
                project: crate::scene::tests::id(2),
            }))
        );
        assert_eq!(
            known(
                &registry,
                "folder.open",
                Some(json!({ "path": "/tmp/repo" }))
            ),
            KeyAction::Catalog(Some(Command::FolderOpen {
                path: "/tmp/repo".into(),
                workspace: None,
            }))
        );
        for (name, args) in [
            ("project.open", json!({})),
            ("project.open", json!({ "project": project, "extra": 1 })),
            (
                "project.open",
                json!({ "project": project, "cmd": "project.hide" }),
            ),
            ("project.open", json!({ "project": 7 })),
            ("workspace.create", json!([])),
        ] {
            assert!(
                matches!(recognize(&registry, name, Some(&args)), Some(Err(_))),
                "{name} {args}"
            );
        }
    }

    #[test]
    fn workspace_index_counts_live_workspaces_from_one() {
        let registry = registry();
        assert_eq!(
            known(&registry, WORKSPACE_INDEX, Some(json!({ "index": 3 }))),
            KeyAction::WorkspaceIndex(NonZeroU32::new(3).unwrap())
        );
        for args in [
            None,
            Some(json!({ "index": 0 })),
            Some(json!({ "index": 1, "x": 1 })),
        ] {
            assert!(
                matches!(
                    recognize(&registry, WORKSPACE_INDEX, args.as_ref()),
                    Some(Err(_))
                ),
                "{args:?}"
            );
        }

        let mut state = fixture().state;
        let first = *state.workspaces.keys().next().unwrap();
        let workspace = |n: u8, position: u32, deleted: bool| shellio_core::Workspace {
            id: crate::scene::tests::id(n),
            title: shellio_core::Title::new(&format!("w{n}")).unwrap(),
            position,
            last_workbench: None,
            deleted_at: deleted.then_some(shellio_core::UnixMillis(1)),
        };
        // Удалённый между живыми номер не занимает; равные позиции идут по id.
        for (n, position, deleted) in [(40, 1, true), (30, 2, false), (20, 2, false)] {
            let workspace = workspace(n, position, deleted);
            state.workspaces.insert(workspace.id, workspace);
        }
        let at = |index: u32| workspace_at(&state, NonZeroU32::new(index).unwrap());
        assert_eq!(at(1), Some(first));
        assert_eq!(at(2), Some(crate::scene::tests::id(20)));
        assert_eq!(at(3), Some(crate::scene::tests::id(30)));
        assert_eq!(at(4), None);
        assert_eq!(at(9), None);
    }
}
