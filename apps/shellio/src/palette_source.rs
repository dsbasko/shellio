//! Кандидаты палитры P1.6 из сцены и реестра (ADR-0010, «Уточнено в P1.6 (планирование):
//! наложения»): закреплённые команды прототипа, действия хоста с названием, открытые панели
//! рабочей области и плагины реестра. Тексты строк повторяют прототип (`overlays.js:161`–`:191`).

use serde_json::{Value, json};
use shellio_core::PanelId;
use shellio_keymap::{
    Args, Axis, Candidate, Group, Keymap, Mode, PALETTE_COMMANDS, PALETTE_PANELS, PaletteSource,
    Section,
};
use shellio_layout::{Hideable, Location, Zone};
use shellio_plugin_api::{CommandView, Manifest, PanelView, Registry, UiCommand};

use crate::scene::Scene;

/// Что видит палитра в момент открытия.
pub struct Facts<'a> {
    pub scene: Option<&'a Scene>,
    pub registry: &'a Registry,
    /// Панель-источник наложения.
    pub panel: Option<PanelId>,
    /// Режим источника.
    pub mode: Mode,
    /// Действующее оформление тёмное.
    pub dark: bool,
    /// Аргументы действия плагина от вида панели-источника (`resolve_args`).
    pub resolve: &'a dyn Fn(&str) -> Option<Value>,
}

const PANEL_OPEN: &str = "panel.open.";

const SPLIT: &str = "layout.split";

/// Показывается, только когда у части панели-источника есть соседняя (`commands.js:120`).
const PART_NEXT: &str = "panel.move_part.next";

/// Панели с сессией: их строки даёт провайдер сессий P1.7, а не группа «Панели» (прототип
/// `overlays.js:210`, `p.state.sid`).
pub(crate) const SESSION_PLUGINS: [&str; 1] = ["terminal"];

/// Значок строк команд (прототип `overlays.js:189`–`:205`).
const COMMAND_ICON: &str = "cmd";

fn candidate(id: &str, title: String, detail: String, action: &str, args: Args) -> Candidate {
    Candidate {
        id: id.to_owned(),
        icon: COMMAND_ICON.to_owned(),
        title,
        detail,
        action: action.to_owned(),
        args,
        key_action: None,
        usual: None,
        quiet: false,
    }
}

/// Строка панели со значком её плагина (прототип `overlays.js:210`, `:214`).
fn with_icon(candidate: Candidate, icon: &str) -> Candidate {
    Candidate {
        icon: icon.to_owned(),
        ..candidate
    }
}

/// Подпись строки привычной клавишей прототипа (`S.keyFor(id, usual)`).
fn usual(candidate: Candidate, usual: &str) -> Candidate {
    Candidate {
        usual: Some(usual.to_owned()),
        ..candidate
    }
}

/// Подпись зоны в строке открытой панели (прототип `overlays.js:137`).
fn zone_name(location: Location) -> &'static str {
    match location {
        Location::Navigator => "слева",
        Location::Part { zone, .. } => match zone {
            Zone::Left => "слева",
            Zone::Right => "справа",
            Zone::Center => "центр",
            Zone::Bottom => "низ",
        },
    }
}

/// Ось деления зоны: левая и правая делятся одна над другой, центр и нижняя рядом, навигатор
/// не делится (ADR-0031).
fn split_axis(location: Location) -> Option<Axis> {
    match location {
        Location::Navigator => None,
        Location::Part { zone, .. } => match zone {
            Zone::Left | Zone::Right => Some(Axis::Stack),
            Zone::Center | Zone::Bottom => Some(Axis::Row),
        },
    }
}

/// Действия плагина панели-источника с названием (прототип `overlays.js:191`). Аргументы даёт вид
/// панели: без них строки нет.
pub fn panel_rows(manifest: &Manifest, resolve: &dyn Fn(&str) -> Option<Value>) -> Vec<Candidate> {
    manifest
        .commands
        .iter()
        .filter(|spec| !spec.title.is_empty())
        .map(|spec| {
            candidate(
                spec.name,
                spec.title.to_owned(),
                format!("в панели «{}»", manifest.title),
                spec.name,
                Args::View(resolve(spec.name)),
            )
        })
        .collect()
}

fn toggle(hidden: bool) -> &'static str {
    if hidden {
        "Показать"
    } else {
        "Скрыть"
    }
}

/// Рабочая область сцены.
fn bench<'a>(facts: &Facts<'a>) -> Option<&'a crate::scene::Bench> {
    facts.scene.and_then(|scene| scene.bench.as_ref())
}

/// Место панели-источника в раскладке.
fn location(facts: &Facts<'_>) -> Option<Location> {
    facts
        .panel
        .zip(bench(facts))
        .and_then(|(panel, bench)| bench.layout.locate(panel))
}

/// Закреплённые команды прототипа (`overlays.js:181`–`:186`).
fn pinned(facts: &Facts<'_>) -> Vec<Candidate> {
    let bench = bench(facts);
    let titles = |zone: Zone| -> String {
        bench
            .map(|bench| {
                bench
                    .layout
                    .zones
                    .get(zone)
                    .parts
                    .iter()
                    .flat_map(|part| part.tabs.iter())
                    .filter_map(|panel| bench.views.get(panel))
                    .map(|slot| slot.title.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default()
    };
    let hidden = bench.map(|bench| bench.layout.hidden).unwrap_or_default();
    let nav = facts.mode == Mode::Navigation;
    let mut pinned = vec![
        Candidate {
            // В `Input` клавиша режима привязана к `mode.navigation`, а не к `mode.toggle`
            // (прототип `S.modeKey()` от режима не зависит).
            key_action: (!nav).then(|| "mode.navigation".to_owned()),
            ..usual(
                candidate(
                    "mode.toggle",
                    if nav {
                        "Режим «Ввод»"
                    } else {
                        "Режим «Навигация»"
                    }
                    .to_owned(),
                    format!(
                        "клавиши {}",
                        if nav {
                            "идут в терминал"
                        } else {
                            "управляют окном"
                        }
                    ),
                    "mode.toggle",
                    Args::None,
                ),
                "Ctrl-\\",
            )
        },
        Candidate {
            key_action: Some("ui.appearance.cycle".to_owned()),
            ..usual(
                candidate(
                    "ui.appearance.cycle",
                    if facts.dark {
                        "Светлая тема"
                    } else {
                        "Тёмная тема"
                    }
                    .to_owned(),
                    "оформление".to_owned(),
                    if facts.dark {
                        "ui.appearance.light"
                    } else {
                        "ui.appearance.dark"
                    },
                    Args::None,
                ),
                "Cmd-Alt-t",
            )
        },
    ];
    if let Some(buttons) = facts.scene.and_then(Scene::zone_buttons) {
        // Третья кнопка — плитка левой зоны, когда она занята, а правая пуста (`overlays.js:186`).
        let (side, side_hidden, side_titles) = match buttons.side {
            Hideable::Plate => ("левую", hidden.plate, titles(Zone::Left)),
            _ => ("правую", hidden.right, titles(Zone::Right)),
        };
        pinned.extend([
            usual(
                candidate(
                    "layout.toggle.navigator",
                    format!("{} навигацию", toggle(hidden.navigator)),
                    "зоны".to_owned(),
                    "layout.toggle.navigator",
                    Args::None,
                ),
                "Cmd-0",
            ),
            usual(
                candidate(
                    "layout.toggle.bottom",
                    format!("{} нижнюю зону", toggle(hidden.bottom)),
                    titles(Zone::Bottom),
                    "layout.toggle.bottom",
                    Args::None,
                ),
                "Cmd-j",
            ),
            usual(
                candidate(
                    "layout.toggle.side",
                    format!("{} {side} зону", toggle(side_hidden)),
                    side_titles,
                    "layout.toggle.side",
                    Args::None,
                ),
                "Cmd-Alt-0",
            ),
        ]);
    }
    pinned
}

/// Действия хоста с признаком показа в палитре из общей таблицы ([`crate::targets`]) в её порядке:
/// строка деления остаётся обеих осей, выбор оси за моделью. Фокус, перенос в зону, размеры,
/// вкладки и `mode.input` признака не несут.
fn titled(facts: &Facts<'_>) -> Vec<Candidate> {
    let bench = bench(facts);
    let location = location(facts);
    let neighbor = location
        .zip(bench)
        .is_some_and(|(location, bench)| match location {
            Location::Navigator => false,
            Location::Part { zone, .. } => bench.layout.zones.get(zone).parts.len() > 1,
        });
    crate::targets::palette_rows()
        .filter(|row| row.action != PART_NEXT || neighbor)
        .map(|row| {
            let (id, args) = match row.axis {
                Some(axis) => (
                    format!("{}.{axis}", row.action),
                    Args::Fixed(json!({ "axis": axis })),
                ),
                None => (row.action.to_owned(), Args::None),
            };
            candidate(&id, row.title.to_owned(), String::new(), row.action, args)
        })
        .collect()
}

/// Панели рабочей области с хромом в порядке создания и их место. Навигатора здесь нет.
fn open_panels<'a>(facts: &Facts<'a>) -> Vec<(PanelId, Location, &'a crate::scene::ViewSlot)> {
    bench(facts)
        .map(|bench| {
            bench
                .views
                .iter()
                .filter_map(|(&panel, slot)| {
                    let place = bench.layout.locate(panel)?;
                    (place != Location::Navigator).then_some((panel, place, slot))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Значок плагина `plugin` по манифесту реестра.
fn plugin_icon<'a>(registry: &'a Registry, plugin: &str) -> Option<&'a str> {
    registry
        .iter()
        .map(|registered| registered.manifest())
        .find(|manifest| manifest.id == plugin)
        .map(|manifest| manifest.icon)
}

/// Id панели проводной формы.
fn wire_id(panel: PanelId) -> (Value, String) {
    let wire = json!(panel);
    let key = wire
        .as_str()
        .map_or_else(|| wire.to_string(), str::to_owned);
    (wire, key)
}

/// Открытые панели для провайдера панелей хоста.
pub fn search_panels(facts: &Facts<'_>) -> Vec<PanelView> {
    open_panels(facts)
        .into_iter()
        .map(|(panel, place, slot)| PanelView {
            id: wire_id(panel).1,
            plugin: slot.plugin.clone(),
            title: slot.title.clone(),
            place: zone_name(place).to_owned(),
            icon: plugin_icon(facts.registry, &slot.plugin)
                .unwrap_or(COMMAND_ICON)
                .to_owned(),
        })
        .collect()
}

/// Команды хоста для провайдера команд: закреплённые, затем действия с названием, без повторов
/// id и только строка деления оси зоны источника. Каждая исполняется UI-командой закрытого
/// списка.
pub fn search_commands(facts: &Facts<'_>) -> Vec<CommandView> {
    let axis = location(facts).and_then(split_axis);
    let mut ids = std::collections::HashSet::new();
    pinned(facts)
        .into_iter()
        .chain(titled(facts))
        .filter(|candidate| {
            candidate.action != SPLIT
                || axis.is_some_and(|axis| {
                    candidate.args == Args::Fixed(json!({ "axis": axis.name() }))
                })
        })
        .filter(|candidate| ids.insert(candidate.id.clone()))
        .filter_map(|candidate| {
            let command = UiCommand::from_name(&candidate.action)?;
            let args = match candidate.args {
                Args::None | Args::View(_) => None,
                Args::Fixed(args) => Some(args),
            };
            Some(CommandView {
                id: candidate.id,
                title: candidate.title,
                detail: candidate.detail,
                command,
                args,
            })
        })
        .collect()
}

/// Списки кандидатов P1.6 в порядке прототипа: закреплённые команды, действия панели с фокусом,
/// остальные действия; открытые панели, затем плагины реестра.
#[derive(Clone, Debug, PartialEq)]
pub struct Lists {
    pub pinned: Vec<Candidate>,
    pub panel: Vec<Candidate>,
    pub commands: Vec<Candidate>,
    pub open: Vec<Candidate>,
    pub plugins: Vec<Candidate>,
    pub split_axis: Option<Axis>,
    pub contexts: Vec<shellio_keymap::Context>,
}

impl Lists {
    /// Две группы P1.6: «Команды» и «Панели».
    pub fn into_source(self) -> PaletteSource {
        PaletteSource {
            sections: vec![
                Section {
                    group: Group::new(PALETTE_COMMANDS, "Команды"),
                    rows: [self.pinned, self.panel, self.commands].concat(),
                },
                Section {
                    group: Group::new(PALETTE_PANELS, "Панели"),
                    rows: [self.open, self.plugins].concat(),
                },
            ],
            split_axis: self.split_axis,
            contexts: self.contexts,
        }
    }
}

/// Кандидаты палитры. Закреплённые строки носят id действий, которые они заменяют: модель
/// отбрасывает такие же строки остальных действий.
pub fn source(facts: &Facts<'_>) -> PaletteSource {
    lists(facts).into_source()
}

/// Списки кандидатов палитры по сцене и реестру.
pub fn lists(facts: &Facts<'_>) -> Lists {
    let bench = bench(facts);
    let location = location(facts);
    let plugin = facts
        .panel
        .zip(bench)
        .and_then(|(panel, bench)| bench.views.get(&panel))
        .map(|slot| slot.plugin.as_str());
    let panel = plugin
        .and_then(|plugin| {
            facts
                .registry
                .iter()
                .map(|registered| registered.manifest())
                .find(|manifest| manifest.id == plugin)
        })
        .map(|manifest| panel_rows(manifest, facts.resolve))
        .unwrap_or_default();
    let open = open_panels(facts)
        .into_iter()
        // Панели с сессией дают строки провайдера сессий, а не «Панели».
        .filter(|(_, _, slot)| !SESSION_PLUGINS.contains(&slot.plugin.as_str()))
        .map(|(panel, place, slot)| {
            let (wire, key) = wire_id(panel);
            with_icon(
                candidate(
                    &format!("panel:{key}"),
                    slot.title.clone(),
                    format!("панель · {}", zone_name(place)),
                    "panel.select",
                    Args::Fixed(json!({ "panel": wire })),
                ),
                plugin_icon(facts.registry, &slot.plugin).unwrap_or(COMMAND_ICON),
            )
        })
        .collect();
    let plugins = facts
        .registry
        .iter()
        .map(|plugin| {
            let manifest = plugin.manifest();
            let action = format!("{PANEL_OPEN}{}", manifest.id);
            with_icon(
                candidate(
                    &action,
                    format!("Открыть: {}", manifest.title),
                    String::new(),
                    &action,
                    Args::None,
                ),
                manifest.icon,
            )
        })
        .collect();
    Lists {
        pinned: pinned(facts),
        panel,
        commands: titled(facts),
        open,
        plugins,
        split_axis: location.and_then(split_axis),
        contexts: Keymap::contexts(facts.mode, plugin),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(list: &[Candidate]) -> Vec<&str> {
        list.iter()
            .map(|candidate| candidate.title.as_str())
            .collect()
    }

    #[test]
    fn pinned_rows_follow_mode_and_theme_and_hide_their_commands() {
        let registry = crate::plugins::registry().unwrap();
        let facts = |mode, dark| Facts {
            scene: None,
            registry: &registry,
            panel: None,
            mode,
            dark,
            resolve: &|_| None,
        };
        let light = lists(&facts(Mode::Navigation, false));
        assert_eq!(titles(&light.pinned), ["Режим «Ввод»", "Тёмная тема"]);
        assert_eq!(light.pinned[1].action, "ui.appearance.dark");
        // Закреплённые носят id заменённых действий: модель отбросит «Сменить тему» и «Переключить режим».
        assert_eq!(light.pinned[0].id, "mode.toggle");
        assert_eq!(light.pinned[1].id, "ui.appearance.cycle");
        assert!(
            light
                .commands
                .iter()
                .any(|row| row.id == "ui.appearance.cycle")
        );

        let dark = lists(&facts(Mode::Input, true));
        assert_eq!(titles(&dark.pinned), ["Режим «Навигация»", "Светлая тема"]);
        assert_eq!(dark.pinned[0].detail, "клавиши управляют окном");
        assert_eq!(dark.pinned[1].action, "ui.appearance.light");
        assert_eq!(light.pinned[0].key_action, None);
        assert_eq!(
            dark.pinned[0].key_action.as_deref(),
            Some("mode.navigation")
        );
        let keymap = Keymap::defaults(&[]).unwrap();
        let key = |lists: &Lists| {
            let source = lists.clone().into_source();
            shellio_keymap::Palette::new(&source, &keymap, "", shellio_keymap::Category::All).rows()
                [0]
            .keys
            .clone()
        };
        assert_eq!(key(&light).as_deref(), Some("Ctrl-\\"));
        assert_eq!(key(&dark).as_deref(), Some("Ctrl-\\"));
        assert_eq!(dark.contexts, Keymap::contexts(Mode::Input, None));
    }

    #[test]
    fn plugins_become_open_rows_and_no_workbench_means_no_split_axis() {
        let registry = crate::plugins::registry().unwrap();
        let source = lists(&Facts {
            scene: None,
            registry: &registry,
            panel: None,
            mode: Mode::Navigation,
            dark: false,
            resolve: &|_| None,
        });
        assert!(source.open.is_empty());
        assert_eq!(source.split_axis, None);
        let terminal = source
            .plugins
            .iter()
            .find(|row| row.action == "panel.open.terminal")
            .unwrap();
        assert_eq!(terminal.id, terminal.action);
        assert!(terminal.title.starts_with("Открыть: "));
        // Значок строки плагина — значок манифеста, у команд — `cmd`.
        let manifest = registry
            .iter()
            .map(|plugin| plugin.manifest())
            .find(|manifest| manifest.id == "terminal")
            .unwrap();
        assert_eq!(terminal.icon, manifest.icon);
        assert!(source.commands.iter().all(|row| row.icon == COMMAND_ICON));
        assert!(source.pinned.iter().all(|row| row.icon == COMMAND_ICON));
        assert_eq!(source.plugins.len(), registry.iter().count());
        let splits: Vec<_> = source
            .commands
            .iter()
            .filter(|row| row.action == "layout.split")
            .map(|row| (row.id.as_str(), row.args.clone()))
            .collect();
        assert_eq!(
            splits,
            [
                ("layout.split.row", Args::Fixed(json!({"axis": "row"}))),
                ("layout.split.stack", Args::Fixed(json!({"axis": "stack"}))),
            ]
        );
    }

    #[test]
    fn panel_rows_need_a_title_and_view_args() {
        let registry = crate::plugins::registry().unwrap();
        let manifest = |id: &str| {
            registry
                .iter()
                .map(|plugin| plugin.manifest())
                .find(|manifest| manifest.id == id)
                .unwrap()
        };
        let native = manifest("demo-native");
        let rows = panel_rows(native, &|action| {
            (action == "demo-native.set").then(|| json!({"value": "черновик"}))
        });
        assert_eq!(
            rows,
            [candidate(
                "demo-native.set",
                "Применить поле".to_owned(),
                "в панели «Демо: поле»".to_owned(),
                "demo-native.set",
                Args::View(Some(json!({"value": "черновик"}))),
            )]
        );
        // Вид не дал аргументов: кандидат остаётся, строку палитра не покажет.
        let rows = panel_rows(native, &|_| None);
        assert_eq!(rows[0].args, Args::View(None));
        // Действия без названия в палитру не идут.
        assert!(panel_rows(manifest("demo-list"), &|_| Some(json!({}))).is_empty());
    }

    #[test]
    fn scene_rows_follow_the_prototype_order_keys_and_filters() {
        use shellio_core::{Panel, PluginId, Title, UnixMillis, layout_metrics};
        use shellio_layout::{Part, SHARE_TOTAL};

        use crate::scene::tests::{SMALL, fixture, id, layout_mut, registry};

        let registry = registry();
        let mut fixture = fixture();
        let source_of = |fixture: &crate::scene::tests::Fixture, panel| {
            let scene = Scene::of(&fixture.state, &registry, SMALL, layout_metrics());
            lists(&Facts {
                scene: Some(&scene),
                registry: &registry,
                panel: Some(panel),
                mode: Mode::Navigation,
                dark: false,
                resolve: &|_| None,
            })
        };
        let terminal = fixture.terminal;
        let lone = source_of(&fixture, terminal);
        let side = lone
            .pinned
            .iter()
            .find(|row| row.action == "layout.toggle.side")
            .unwrap();
        assert_eq!(side.id, "layout.toggle.side");
        assert_eq!(side.usual.as_deref(), Some("Cmd-Alt-0"));
        let theme = &lone.pinned[1];
        assert_eq!(theme.key_action.as_deref(), Some("ui.appearance.cycle"));
        assert_eq!(theme.usual.as_deref(), Some("Cmd-Alt-t"));
        // Одна часть: «В соседнюю часть» не показывается.
        assert!(lone.commands.iter().all(|row| row.action != PART_NEXT));
        // Навигатор без хрома и терминал с сессией в «Панели» не входят.
        assert!(lone.open.is_empty());

        let field: PanelId = id(20);
        fixture.state.panels.insert(
            field,
            Panel {
                id: field,
                workbench: fixture.workbench,
                plugin: PluginId::new("demo-native").unwrap(),
                title: Title::new("Демо: поле").unwrap(),
                created_at: UnixMillis(0),
            },
        );
        layout_mut(&mut fixture)
            .zones
            .center
            .parts
            .push(Part::single(field, SHARE_TOTAL));
        let pair = source_of(&fixture, terminal);
        // Строки закреплённых id модель отбрасывает: порядок видимых строк — без них.
        let ids: Vec<_> = pair
            .commands
            .iter()
            .map(|row| row.id.as_str())
            .filter(|id| !pair.pinned.iter().any(|pinned| pinned.id == *id))
            .collect();
        assert_eq!(
            ids[..4],
            [
                "layout.split.row",
                "layout.split.stack",
                PART_NEXT,
                "panel.close"
            ]
        );
        assert_eq!(titles(&pair.open), ["Демо: поле"]);
        assert_eq!(pair.open[0].detail, "панель · центр");
        let native = registry
            .iter()
            .map(|plugin| plugin.manifest())
            .find(|manifest| manifest.id == "demo-native")
            .unwrap();
        assert_eq!(pair.open[0].icon, native.icon);

        // «Панели» идут в порядке создания, а не в порядке раскладки: список создан позже поля,
        // но стоит перед ним.
        let list: PanelId = id(21);
        fixture.state.panels.insert(
            list,
            Panel {
                id: list,
                workbench: fixture.workbench,
                plugin: PluginId::new("demo-list").unwrap(),
                title: Title::new("Демо: список").unwrap(),
                created_at: UnixMillis(0),
            },
        );
        let center = &mut layout_mut(&mut fixture).zones.center.parts;
        center.insert(1, Part::single(list, SHARE_TOTAL));
        let order = source_of(&fixture, terminal);
        assert_eq!(titles(&order.open), ["Демо: поле", "Демо: список"]);
    }

    #[test]
    fn split_axis_follows_the_zone() {
        let part = |zone| Location::Part {
            zone,
            part: 0,
            tab: 0,
        };
        assert_eq!(split_axis(part(Zone::Left)), Some(Axis::Stack));
        assert_eq!(split_axis(part(Zone::Right)), Some(Axis::Stack));
        assert_eq!(split_axis(part(Zone::Center)), Some(Axis::Row));
        assert_eq!(split_axis(part(Zone::Bottom)), Some(Axis::Row));
        assert_eq!(split_axis(Location::Navigator), None);
        assert_eq!(zone_name(part(Zone::Bottom)), "низ");
    }

    /// Видимый состав палитры до общей таблицы: строки модели и команды провайдера не меняются.
    #[test]
    fn visible_rows_stay_as_before_the_shared_table() {
        use shellio_core::{Panel, PluginId, Title, UnixMillis, layout_metrics};
        use shellio_layout::{Part, SHARE_TOTAL};

        use crate::scene::tests::{SMALL, fixture, id, layout_mut, registry};

        let registry = registry();
        let mut fixture = fixture();
        let keymap = Keymap::defaults(&[]).unwrap();
        let visible = |fixture: &crate::scene::tests::Fixture, panel, mode| {
            let scene = Scene::of(&fixture.state, &registry, SMALL, layout_metrics());
            let facts = Facts {
                scene: Some(&scene),
                registry: &registry,
                panel,
                mode,
                dark: false,
                resolve: &|_| None,
            };
            let source = lists(&facts).into_source();
            let rows: Vec<String> =
                shellio_keymap::Palette::new(&source, &keymap, "", shellio_keymap::Category::All)
                    .rows()
                    .iter()
                    .map(|row| {
                        format!(
                            "{}|{}|{}|{}",
                            row.id,
                            row.title,
                            row.keys.as_deref().unwrap_or("-"),
                            row.action
                        )
                    })
                    .collect();
            let commands: Vec<String> = search_commands(&facts)
                .into_iter()
                .map(|command| command.id)
                .collect();
            (rows, commands)
        };
        let opens = |terminal: &str| {
            [
                format!("panel.open.terminal|Открыть: Терминал|{terminal}|panel.open.terminal"),
                "panel.open.navigator|Открыть: Навигатор|-|panel.open.navigator".to_owned(),
                "panel.open.projects|Открыть: Все проекты|-|panel.open.projects".to_owned(),
                "panel.open.settings|Открыть: Настройки|Cmd-,|panel.open.settings".to_owned(),
                "panel.open.demo-list|Открыть: Демо: список|-|panel.open.demo-list".to_owned(),
                "panel.open.demo-native|Открыть: Демо: поле|-|panel.open.demo-native".to_owned(),
            ]
        };
        let pinned = |mode: &str| {
            [
                format!("mode.toggle|{mode}|Ctrl-\\|mode.toggle"),
                "ui.appearance.cycle|Тёмная тема|Cmd-Alt-t|ui.appearance.dark".to_owned(),
                "layout.toggle.navigator|Скрыть навигацию|Cmd-0|layout.toggle.navigator".to_owned(),
                "layout.toggle.bottom|Скрыть нижнюю зону|Cmd-j|layout.toggle.bottom".to_owned(),
                "layout.toggle.side|Скрыть правую зону|Cmd-Alt-0|layout.toggle.side".to_owned(),
            ]
        };
        let strings = |rows: &[&str]| rows.iter().map(|row| (*row).to_owned()).collect::<Vec<_>>();
        let ids = |rows: &[String]| {
            rows.iter()
                .filter(|row| !row.starts_with("panel.open.") && !row.starts_with("panel:"))
                .map(|row| row.split('|').next().unwrap_or_default().to_owned())
                .collect::<Vec<_>>()
        };

        let terminal = fixture.terminal;
        let (rows, commands) = visible(&fixture, Some(terminal), Mode::Navigation);
        let expected = [
            pinned("Режим «Ввод»").to_vec(),
            strings(&[
                "layout.split.row|Разделить зону: части рядом|Ctrl-w v|layout.split",
                "panel.close|Закрыть панель|Ctrl-w q|panel.close",
                "layout.only|Только эта панель|Ctrl-w o|layout.only",
                "layout.equal|Выровнять размеры|Ctrl-w =|layout.equal",
                "layout.zoom|Развернуть панель|Ctrl-w z|layout.zoom",
                "app.quit|Выйти из shellio|Cmd-q|app.quit",
            ]),
            opens("Space t").to_vec(),
        ]
        .concat();
        assert_eq!(rows, expected);
        assert_eq!(commands, ids(&expected));

        let (rows, commands) = visible(&fixture, None, Mode::Input);
        let expected = [
            pinned("Режим «Навигация»").to_vec(),
            strings(&[
                "panel.close|Закрыть панель|-|panel.close",
                "layout.only|Только эта панель|-|layout.only",
                "layout.equal|Выровнять размеры|-|layout.equal",
                "layout.zoom|Развернуть панель|-|layout.zoom",
                "app.quit|Выйти из shellio|Cmd-q|app.quit",
            ]),
            opens("-").to_vec(),
        ]
        .concat();
        assert_eq!(rows, expected);
        assert_eq!(commands, ids(&expected));

        let field: PanelId = id(20);
        fixture.state.panels.insert(
            field,
            Panel {
                id: field,
                workbench: fixture.workbench,
                plugin: PluginId::new("demo-native").unwrap(),
                title: Title::new("Демо: поле").unwrap(),
                created_at: UnixMillis(0),
            },
        );
        layout_mut(&mut fixture)
            .zones
            .center
            .parts
            .push(Part::single(field, SHARE_TOTAL));
        let (rows, commands) = visible(&fixture, Some(terminal), Mode::Navigation);
        let expected = [
            pinned("Режим «Ввод»").to_vec(),
            strings(&[
                "layout.split.row|Разделить зону: части рядом|Ctrl-w v|layout.split",
                "panel.move_part.next|В соседнюю часть|-|panel.move_part.next",
                "panel.close|Закрыть панель|Ctrl-w q|panel.close",
                "layout.only|Только эта панель|Ctrl-w o|layout.only",
                "layout.equal|Выровнять размеры|Ctrl-w =|layout.equal",
                "layout.zoom|Развернуть панель|Ctrl-w z|layout.zoom",
                "app.quit|Выйти из shellio|Cmd-q|app.quit",
                "panel:00000000-0000-0000-0000-000000000014|Демо: поле|-|panel.select",
            ]),
            opens("Space t").to_vec(),
        ]
        .concat();
        assert_eq!(rows, expected);
        assert_eq!(commands, ids(&expected));
    }
}
