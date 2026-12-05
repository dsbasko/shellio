//! Общая таблица названий, групп и целей (ADR-0010, «Уточнено в P1.8 (планирование): редактор
//! клавиш»). Строки идут в порядке команд прототипа (`commands.js:42`–`:142`, затем
//! `projects.js:812`–`:818`), цели продукта без команды прототипа стоят рядом с ближайшей командой.
//! Палитра берёт строки с признаком показа в палитре, which-key — строки с признаком which-key
//! (обратный `hidden` прототипа), редактор и справка — все строки. Действия хоста без строки
//! перечислены в [`EXCLUDED`] с причиной.

use serde_json::{Value, json};
use shellio_keymap::{Binding, Context, Keymap, SLOTS, Source, Target};
use shellio_plugin_api::{Manifest, Registry};

/// Строка действия хоста.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub action: &'static str,
    /// Ось `layout.split`: цель с `args` `{axis}`. Без оси цель без `args`.
    pub axis: Option<&'static str>,
    pub title: &'static str,
    /// Группа прототипа (`grp`). Без группы подпись строки — имя действия.
    pub group: Option<&'static str>,
    pub icon: Option<&'static str>,
    /// Строка группы «Команды» палитры.
    pub palette: bool,
    /// Продолжение префикса с названием в which-key.
    pub which_key: bool,
}

/// Строка таблицы.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Host(Row),
    /// Открытие панели плагина реестра: «Открыть: <название манифеста>», значок манифеста.
    Open {
        plugin: &'static str,
        group: &'static str,
    },
    /// Открытие плагинов реестра, которых таблица не называет, в порядке регистрации.
    OpenRest {
        group: &'static str,
    },
}

const GENERAL: Option<&str> = Some("Общие");
const PANELS: Option<&str> = Some("Панели");
const ZONES: Option<&str> = Some("Зоны");
const WORKBENCH: Option<&str> = Some("Рабочая область");
const WORKSPACE: Option<&str> = Some("Воркспейс");
const APPEARANCE: Option<&str> = Some("Оформление");

/// Значок строки без своего значка (прототип `settings.js:70`, `c.icon || 'keys'`).
pub const FALLBACK_ICON: &str = "keys";

const fn row(action: &'static str, title: &'static str, group: Option<&'static str>) -> Row {
    Row {
        action,
        axis: None,
        title,
        group,
        icon: None,
        palette: false,
        which_key: false,
    }
}

impl Row {
    const fn icon(self, icon: &'static str) -> Self {
        Self {
            icon: Some(icon),
            ..self
        }
    }

    const fn axis(self, axis: &'static str) -> Self {
        Self {
            axis: Some(axis),
            ..self
        }
    }

    const fn palette(self) -> Self {
        Self {
            palette: true,
            ..self
        }
    }

    const fn which_key(self) -> Self {
        Self {
            which_key: true,
            ..self
        }
    }

    /// Цель строки.
    pub fn target(&self) -> Target {
        Target::new(self.action, self.axis.map(|axis| json!({ "axis": axis })))
    }

    /// Совпадает ли цель строки с действием и `args`.
    fn matches(&self, action: &str, args: Option<&Value>) -> bool {
        if self.action != action {
            return false;
        }
        match (self.axis, args) {
            (None, None) => true,
            (Some(axis), Some(args)) => args.as_object().is_some_and(|args| {
                args.len() == 1 && args.get("axis").and_then(Value::as_str) == Some(axis)
            }),
            _ => false,
        }
    }
}

const TABLE: &[Entry] = &[
    Entry::Host(
        row("palette.open", "Поиск и команды", GENERAL)
            .icon("search")
            .which_key(),
    ),
    Entry::Host(row("hints.open", "Метки перехода", GENERAL)),
    Entry::Host(row("cmdline.open", "Командная строка", GENERAL)),
    Entry::Host(row("panel.filter", "Фильтр в панели", GENERAL)),
    Entry::Host(row("history.back", "Назад к предыдущему месту", GENERAL)),
    Entry::Host(row("history.forward", "Вперёд к следующему месту", GENERAL)),
    Entry::Host(
        row("mode.toggle", "Переключить режим", GENERAL)
            .palette()
            .which_key(),
    ),
    Entry::Host(row("mode.input", "Режим ввода", None)),
    Entry::Host(row("mode.navigation", "Режим «Навигация»", GENERAL)),
    Entry::Open {
        plugin: "terminal",
        group: "Запуск",
    },
    Entry::OpenRest {
        group: "Запуск"
    },
    Entry::Open {
        plugin: "settings",
        group: "Проект",
    },
    Entry::Host(
        row("workbench.new", "Новая рабочая область", WORKBENCH)
            .icon("grid")
            .which_key(),
    ),
    Entry::Host(
        row(
            "workbench.switcher",
            "Переключить проект или рабочую область",
            WORKBENCH,
        )
        .icon("grid")
        .which_key(),
    ),
    Entry::Host(row("panel.focus.left", "Фокус влево", PANELS).which_key()),
    Entry::Host(row("panel.move.left", "В зону: слева", PANELS).which_key()),
    Entry::Host(row("panel.focus.down", "Фокус вниз", PANELS).which_key()),
    Entry::Host(row("panel.move.down", "В зону: снизу", PANELS).which_key()),
    Entry::Host(row("panel.focus.up", "Фокус вверх", PANELS).which_key()),
    // Перенос `Ctrl-w K` прототипа — в центр (`commands.js:115`).
    Entry::Host(row("panel.move.up", "В зону: центр", PANELS).which_key()),
    Entry::Host(row("panel.focus.right", "Фокус вправо", PANELS).which_key()),
    Entry::Host(row("panel.move.right", "В зону: справа", PANELS).which_key()),
    Entry::Host(
        row("layout.split", "Разделить зону: части рядом", PANELS)
            .axis("row")
            .icon("splitCols")
            .palette()
            .which_key(),
    ),
    Entry::Host(
        row(
            "layout.split",
            "Разделить зону: части одна над другой",
            PANELS,
        )
        .axis("stack")
        .icon("splitRows")
        .palette()
        .which_key(),
    ),
    Entry::Host(
        row("panel.move_part.next", "В соседнюю часть", PANELS)
            .palette()
            .which_key(),
    ),
    Entry::Host(row("panel.move_part.prev", "В предыдущую часть", PANELS)),
    Entry::Host(
        row("panel.close", "Закрыть панель", PANELS)
            .icon("close")
            .palette()
            .which_key(),
    ),
    Entry::Host(
        row("layout.only", "Только эта панель", PANELS)
            .palette()
            .which_key(),
    ),
    Entry::Host(
        row("layout.equal", "Выровнять размеры", PANELS)
            .palette()
            .which_key(),
    ),
    Entry::Host(row("layout.wider", "Шире", PANELS)),
    Entry::Host(row("layout.narrower", "Уже", PANELS)),
    Entry::Host(row("layout.grow", "Выше", PANELS)),
    Entry::Host(row("layout.shrink", "Ниже", PANELS)),
    Entry::Host(
        row("layout.zoom", "Развернуть панель", PANELS)
            .icon("expand")
            .palette()
            .which_key(),
    ),
    Entry::Host(row("tab.prev", "Предыдущая вкладка", PANELS)),
    Entry::Host(row("tab.next", "Следующая вкладка", PANELS)),
    Entry::Host(row("list.down", "Вниз по списку", PANELS)),
    Entry::Host(row("list.up", "Вверх по списку", PANELS)),
    Entry::Host(row("list.top", "В начало списка", PANELS)),
    Entry::Host(row("list.bottom", "В конец списка", PANELS)),
    Entry::Host(row("list.page_down", "Страница вниз", PANELS)),
    Entry::Host(row("list.page_up", "Страница вверх", PANELS)),
    Entry::Host(row("list.collapse", "Свернуть строку", PANELS)),
    Entry::Host(row("list.expand", "Раскрыть строку", PANELS)),
    Entry::Host(row("list.activate", "Открыть строку", PANELS)),
    Entry::Host(
        row(
            "layout.toggle.navigator",
            "Показать или скрыть навигацию",
            ZONES,
        )
        .icon("sideL")
        .which_key(),
    ),
    Entry::Host(
        row(
            "layout.toggle.bottom",
            "Показать или скрыть нижнюю зону",
            ZONES,
        )
        .icon("sideB")
        .which_key(),
    ),
    Entry::Host(
        row(
            "layout.toggle.side",
            "Показать или скрыть правую зону",
            ZONES,
        )
        .icon("sideR")
        .which_key(),
    ),
    Entry::Host(
        row(
            "layout.toggle.plate",
            "Показать или скрыть левую зону",
            ZONES,
        )
        .icon("sideL"),
    ),
    Entry::Host(
        row(
            "layout.toggle.right",
            "Показать или скрыть только правую зону",
            ZONES,
        )
        .icon("sideR"),
    ),
    Entry::Host(
        row("ui.appearance.cycle", "Сменить тему", None)
            .icon("sun")
            .palette()
            .which_key(),
    ),
    Entry::Host(row("ui.appearance.system", "Системная тема", APPEARANCE).icon("appearanceSystem")),
    Entry::Host(row("ui.appearance.light", "Светлая тема", APPEARANCE).icon("sun")),
    Entry::Host(row("ui.appearance.dark", "Тёмная тема", APPEARANCE).icon("moon")),
    Entry::Host(
        row("app.quit", "Выйти из shellio", None)
            .icon("close")
            .palette()
            .which_key(),
    ),
    Entry::Host(row("window.close", "Закрыть окно", GENERAL).icon("close")),
    Entry::Host(
        row("workspace.popover", "Переключить воркспейс", WORKSPACE)
            .icon("folder")
            .which_key(),
    ),
    Entry::Host(row("projects.manage", "Управление проектами", WORKSPACE).icon("folder")),
    Entry::Host(row("project.add_form", "Добавить проект", WORKSPACE).icon("plus")),
    Entry::Host(row("project.picker", "Выбрать проекты для списка", WORKSPACE).icon("plus")),
    Entry::Host(row("notifications.open", "Уведомления", GENERAL)),
];

const BY_PANEL: &str = "аргументы даёт только панель-источник";
const BY_NUMBER: &str = "семейство по номеру";
const SERVICE: &str = "служебная запись настроек или keymap";

/// Действия хоста без строки таблицы и причина (решение планирования «Что в редактор не входит»).
pub const EXCLUDED: [(&str, &str); 30] = [
    ("folder.open", BY_PANEL),
    ("keymap.bind", SERVICE),
    ("keymap.record", SERVICE),
    ("keymap.reload", SERVICE),
    ("keymap.unbind", SERVICE),
    ("panel.select", BY_PANEL),
    ("project.add", BY_PANEL),
    ("project.forget", BY_PANEL),
    ("project.hide", BY_PANEL),
    ("project.move", BY_PANEL),
    ("project.open", BY_PANEL),
    ("project.order", BY_PANEL),
    ("project.remove", BY_PANEL),
    ("project.rename", BY_PANEL),
    ("project.restore", BY_PANEL),
    ("project.scan", BY_PANEL),
    ("project.show", BY_PANEL),
    ("settings.reload", SERVICE),
    ("settings.set", SERVICE),
    ("tab.select", BY_NUMBER),
    ("window.focus_workspace", BY_PANEL),
    ("workbench.create", BY_PANEL),
    ("workbench.open", BY_PANEL),
    ("workbench.rename", BY_PANEL),
    ("workspace.create", BY_PANEL),
    ("workspace.delete", BY_PANEL),
    ("workspace.focus.index", BY_NUMBER),
    ("workspace.order", BY_PANEL),
    ("workspace.rename", BY_PANEL),
    ("workspace.restore", BY_PANEL),
];

const PANEL_OPEN: &str = "panel.open.";

/// Строка таблицы с названием и значком плагина реестра.
#[derive(Clone, Debug, PartialEq)]
pub struct Titled {
    pub target: Target,
    pub title: String,
    pub group: Option<&'static str>,
    /// Значок строки; без своего — [`FALLBACK_ICON`].
    pub icon: String,
    pub palette: bool,
    pub which_key: bool,
}

impl Titled {
    fn host(row: &Row) -> Self {
        Self {
            target: row.target(),
            title: row.title.to_owned(),
            group: row.group,
            icon: row.icon.unwrap_or(FALLBACK_ICON).to_owned(),
            palette: row.palette,
            which_key: row.which_key,
        }
    }

    fn open(manifest: &Manifest, group: &'static str) -> Self {
        Self {
            target: Target::new(format!("{PANEL_OPEN}{}", manifest.id), None),
            title: format!("Открыть: {}", manifest.title),
            group: Some(group),
            icon: manifest.icon.to_owned(),
            palette: false,
            which_key: true,
        }
    }
}

fn manifests(registry: &Registry) -> impl Iterator<Item = &Manifest> {
    registry.iter().map(|plugin| plugin.manifest())
}

/// Плагины, открытие которых таблица называет своей строкой.
fn named(plugin: &str) -> bool {
    TABLE
        .iter()
        .any(|entry| matches!(entry, Entry::Open { plugin: known, .. } if *known == plugin))
}

/// Все строки таблицы по порядку: открытия панелей — по плагинам реестра.
pub fn titled(registry: &Registry) -> Vec<Titled> {
    TABLE
        .iter()
        .flat_map(|entry| match *entry {
            Entry::Host(ref row) => vec![Titled::host(row)],
            Entry::Open { plugin, group } => manifests(registry)
                .filter(|manifest| manifest.id == plugin)
                .map(|manifest| Titled::open(manifest, group))
                .collect(),
            Entry::OpenRest { group } => manifests(registry)
                .filter(|manifest| !named(manifest.id))
                .map(|manifest| Titled::open(manifest, group))
                .collect(),
        })
        .collect()
}

/// Строки действий хоста с признаком показа в палитре, по порядку таблицы.
pub fn palette_rows() -> impl Iterator<Item = &'static Row> {
    TABLE.iter().filter_map(|entry| match entry {
        Entry::Host(row) if row.palette => Some(row),
        _ => None,
    })
}

/// Строка цели: действие хоста с теми же `args` или открытие панели плагина реестра без `args`.
pub fn find(registry: &Registry, action: &str, args: Option<&Value>) -> Option<Titled> {
    if let Some(plugin) = action.strip_prefix(PANEL_OPEN) {
        if args.is_some() {
            return None;
        }
        let manifest = manifests(registry).find(|manifest| manifest.id == plugin)?;
        let group = TABLE.iter().find_map(|entry| match *entry {
            Entry::Open {
                plugin: known,
                group,
            } if known == plugin => Some(group),
            _ => None,
        });
        let rest = TABLE.iter().find_map(|entry| match *entry {
            Entry::OpenRest { group } => Some(group),
            _ => None,
        });
        return group.or(rest).map(|group| Titled::open(manifest, group));
    }
    TABLE.iter().find_map(|entry| match entry {
        Entry::Host(row) if row.matches(action, args) => Some(Titled::host(row)),
        _ => None,
    })
}

/// Привязка слота редактора.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotKey {
    /// Нормализованная запись, как в `query.keymap`.
    pub sequence: String,
    pub source: Source,
}

/// Привязки цели в одном контексте редактора.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotKeys {
    pub context: Context,
    pub keys: Vec<SlotKey>,
}

/// Строка редактора клавиш: строка таблицы и действующие привязки слотов `global`, `navigation`,
/// `input` в порядке таблицы клавиш.
#[derive(Clone, Debug, PartialEq)]
pub struct EditorRow {
    pub target: Target,
    pub title: String,
    pub group: Option<&'static str>,
    pub icon: String,
    pub slots: Vec<SlotKeys>,
}

impl EditorRow {
    /// Привязок нет ни в одном слоте: строка показывает «Не назначено».
    pub fn unbound(&self) -> bool {
        self.slots.iter().all(|slot| slot.keys.is_empty())
    }
}

fn slot_key(binding: &Binding) -> SlotKey {
    SlotKey {
        sequence: binding.sequence.to_string(),
        source: binding.source,
    }
}

/// Каталог строк редактора из таблицы, реестра плагинов и действующей таблицы клавиш.
pub fn catalog(registry: &Registry, keymap: &Keymap) -> Vec<EditorRow> {
    titled(registry)
        .into_iter()
        .map(|row| {
            let slots = SLOTS
                .iter()
                .map(|context| SlotKeys {
                    context: context.clone(),
                    keys: keymap
                        .bindings()
                        .iter()
                        .filter(|binding| {
                            binding.context == *context && row.target.matches(binding)
                        })
                        .map(slot_key)
                        .collect(),
                })
                .collect();
            EditorRow {
                target: row.target,
                title: row.title,
                group: row.group,
                icon: row.icon,
                slots,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use shellio_keymap::ActionError;

    use super::*;
    use crate::keymap_service::host_action_names;

    fn registry() -> Registry {
        crate::plugins::registry().unwrap()
    }

    fn hosts() -> impl Iterator<Item = &'static Row> {
        TABLE.iter().filter_map(|entry| match entry {
            Entry::Host(row) => Some(row),
            _ => None,
        })
    }

    #[test]
    fn every_host_action_is_titled_or_excluded_with_a_reason() {
        let names: BTreeSet<&str> = host_action_names().collect();
        let titled: BTreeSet<&str> = hosts().map(|row| row.action).collect();
        let excluded: BTreeSet<&str> = EXCLUDED.iter().map(|(name, _)| *name).collect();
        assert!(EXCLUDED.is_sorted_by(|a, b| a.0 < b.0));
        assert!(EXCLUDED.iter().all(|(_, reason)| !reason.is_empty()));
        assert!(
            titled.is_disjoint(&excluded),
            "{:?}",
            titled.intersection(&excluded)
        );
        let covered: BTreeSet<&str> = titled.union(&excluded).copied().collect();
        assert_eq!(covered, names, "лишние или без названия и причины");
        // Исключения решения планирования.
        for name in [
            "settings.set",
            "settings.reload",
            "keymap.bind",
            "keymap.unbind",
            "keymap.record",
            "keymap.reload",
            "tab.select",
            "workspace.focus.index",
        ] {
            assert!(excluded.contains(name), "{name}");
        }
    }

    #[test]
    fn targets_are_unique_and_titles_are_set() {
        let registry = registry();
        let rows = titled(&registry);
        let mut targets = Vec::new();
        for row in &rows {
            assert!(!row.title.is_empty(), "{:?}", row.target);
            assert!(row.group.is_none_or(|group| !group.is_empty()));
            assert!(!targets.contains(&row.target), "{:?}", row.target);
            targets.push(row.target.clone());
        }
        // Открытие панели — у каждого плагина реестра ровно одна строка.
        for plugin in registry.iter() {
            let action = format!("{PANEL_OPEN}{}", plugin.id().as_str());
            assert_eq!(
                rows.iter()
                    .filter(|row| row.target.action == action)
                    .count(),
                1,
                "{action}"
            );
        }
        assert_eq!(rows.len(), hosts().count() + registry.iter().count());
    }

    #[test]
    fn rows_follow_the_prototype_order_and_groups() {
        let registry = registry();
        let rows = titled(&registry);
        let position = |action: &str| {
            rows.iter()
                .position(|row| row.target.action == action)
                .unwrap()
        };
        let order = [
            "palette.open",
            "mode.toggle",
            "panel.open.terminal",
            "panel.open.settings",
            "workbench.new",
            "workbench.switcher",
            "panel.focus.left",
            "panel.move.left",
            "layout.split",
            "panel.close",
            "layout.zoom",
            "layout.toggle.navigator",
            "ui.appearance.cycle",
            "app.quit",
            "workspace.popover",
            "projects.manage",
        ];
        let positions: Vec<usize> = order.iter().map(|action| position(action)).collect();
        assert!(positions.is_sorted(), "{order:?} {positions:?}");
        let group = |action: &str| rows[position(action)].group;
        assert_eq!(group("palette.open"), Some("Общие"));
        assert_eq!(group("panel.open.terminal"), Some("Запуск"));
        assert_eq!(group("panel.open.settings"), Some("Проект"));
        assert_eq!(group("panel.open.demo-list"), Some("Запуск"));
        assert_eq!(group("layout.toggle.side"), Some("Зоны"));
        assert_eq!(group("workspace.popover"), Some("Воркспейс"));
        // Без группы, как в прототипе: подпись строки — имя действия.
        assert_eq!(group("ui.appearance.cycle"), None);
        assert_eq!(group("app.quit"), None);
        assert_eq!(group("mode.input"), None);
        // Плагины, которых таблица не называет, идут за терминалом в порядке регистрации.
        let opens: Vec<&str> = rows
            .iter()
            .map(|row| row.target.action.as_str())
            .filter(|action| action.starts_with(PANEL_OPEN))
            .collect();
        assert_eq!(
            opens,
            [
                "panel.open.terminal",
                "panel.open.navigator",
                "panel.open.projects",
                "panel.open.demo-list",
                "panel.open.demo-native",
                "panel.open.settings",
            ]
        );
    }

    #[test]
    fn split_variants_are_two_targets_with_args() {
        let registry = registry();
        let row = |args: Option<Value>| find(&registry, "layout.split", args.as_ref());
        assert_eq!(
            row(Some(json!({"axis": "row"}))).unwrap().title,
            "Разделить зону: части рядом"
        );
        assert_eq!(
            row(Some(json!({"axis": "stack"}))).unwrap().target,
            Target::new("layout.split", Some(json!({"axis": "stack"})))
        );
        assert_eq!(row(None), None);
        assert_eq!(row(Some(json!({"axis": "row", "x": 1}))), None);
        assert_eq!(row(Some(json!({"axis": "diagonal"}))), None);
        // Остальные строки — цели без `args`.
        assert_eq!(find(&registry, "layout.zoom", Some(&json!({}))), None);
        assert!(find(&registry, "layout.zoom", None).is_some());
        assert!(find(&registry, "panel.open.settings", None).is_some());
        assert_eq!(
            find(&registry, "panel.open.settings", Some(&json!({}))),
            None
        );
        assert_eq!(find(&registry, "panel.open.none", None), None);
        assert_eq!(find(&registry, "demo-native.set", None), None);
        assert_eq!(
            find(&registry, "tab.select", Some(&json!({"index": 1}))),
            None
        );
        // Каждая строка таблицы находится по своей цели и проходит проверку действий службы.
        let actions = crate::keymap_service::Actions::of(std::sync::Arc::new(
            crate::plugins::registry().unwrap(),
        ));
        for row in titled(&registry) {
            let target = &row.target;
            assert_eq!(
                find(&registry, &target.action, target.args.as_ref()).as_ref(),
                Some(&row)
            );
            let checked: Result<(), ActionError> =
                actions.check(&target.action, target.args.as_ref());
            assert_eq!(checked, Ok(()), "{target:?}");
        }
    }

    #[test]
    fn icons_exist_in_the_prototype_set() {
        let registry = registry();
        for row in titled(&registry) {
            assert!(
                shellio_theme::icons::shapes(&row.icon).is_some(),
                "{:?}: {}",
                row.target,
                row.icon
            );
        }
        assert!(shellio_theme::icons::shapes(FALLBACK_ICON).is_some());
        let open = find(&registry, "panel.open.terminal", None).unwrap();
        assert_eq!(open.icon, "term");
        assert_eq!(
            find(&registry, "mode.input", None).unwrap().icon,
            FALLBACK_ICON
        );
    }

    #[test]
    fn catalog_rows_carry_slots_with_sources() {
        let registry = registry();
        let any = |_: &Context, _: &str, _: Option<&Value>| -> Result<(), ActionError> { Ok(()) };
        let file = "[global]\n\"Cmd-p\" = \"palette.open\"\n\"Cmd-k\" = false\n\
                    [navigation]\n\"Ctrl-w z\" = false\n\"<leader>x\" = { action = \"layout.split\", args = { axis = \"row\" } }\n\
                    [input]\n\"Cmd-y\" = \"layout.zoom\"\n";
        let keymap = Keymap::defaults(&[])
            .unwrap()
            .apply(Some(file), &[], &any)
            .unwrap();
        let rows = catalog(&registry, &keymap);
        assert_eq!(rows.len(), titled(&registry).len());
        let row = |action: &str, args: Option<Value>| {
            rows.iter()
                .find(|row| row.target == Target::new(action, args.clone()))
                .unwrap()
        };
        let keys = |row: &EditorRow| -> Vec<(String, String, Source)> {
            row.slots
                .iter()
                .flat_map(|slot| {
                    slot.keys
                        .iter()
                        .map(|key| (slot.context.to_string(), key.sequence.clone(), key.source))
                })
                .collect()
        };
        let slots = |row: &EditorRow| -> Vec<Context> {
            row.slots.iter().map(|slot| slot.context.clone()).collect()
        };
        let palette = row("palette.open", None);
        assert_eq!(slots(palette), SLOTS);
        assert_eq!(
            keys(palette),
            [
                ("global".to_owned(), "Cmd-p".to_owned(), Source::File),
                (
                    "navigation".to_owned(),
                    "Space Space".to_owned(),
                    Source::Default
                ),
            ]
        );
        let zoom = row("layout.zoom", None);
        assert_eq!(
            keys(zoom),
            [("input".to_owned(), "Cmd-y".to_owned(), Source::File)]
        );
        let split = row("layout.split", Some(json!({"axis": "row"})));
        assert_eq!(
            keys(split),
            [
                (
                    "navigation".to_owned(),
                    "Ctrl-w v".to_owned(),
                    Source::Default
                ),
                ("navigation".to_owned(), "Space x".to_owned(), Source::File),
            ]
        );
        // Две привязки в одном слоте, цель без привязок.
        let input = row("mode.input", None);
        assert_eq!(input.slots[1].keys.len(), 2);
        assert!(!input.unbound());
        let quiet = row("panel.move_part.prev", None);
        assert!(quiet.unbound());
        assert_eq!(quiet.slots.len(), 3);
        // Привязки контекста панели в слоты не входят.
        let down = row("list.down", None);
        assert!(down.unbound());
    }
}
