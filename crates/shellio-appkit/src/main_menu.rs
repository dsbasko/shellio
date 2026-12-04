//! Главное меню владельца на компоненте [`Menu`]: «shellio → Настройки…» (`panel.open.<id>` строки
//! настроек), «shellio → Выйти» (`app.quit`), «Окно → Закрыть» (`window.close`), «Вид → Оформление → Системное / Светлое / Тёмное»
//! (`ui.appearance.set`), «Вид → Открыть панель → <название>» (`panel.open.<id>` для каждой строки
//! списка владельца). Id пунктов действий — их имена в keymap (ADR-0007), эквивалент пункта —
//! клавиша этого действия из действующей таблицы ([`MainMenu::set_keys`]): собственных клавиш у
//! меню нет. Пункты вызывают один обработчик действий; цели пунктов держит меню (инвариант 2
//! P0.2). Системное меню сохраняет системное оформление и токенами не красится.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use shellio_theme::AppearanceChoice;

use crate::app::App;
use crate::chrome_bar::{ZoneButton, zone_button};
use crate::components::menu::{Menu, MenuEntry, MenuIntent, MenuItem, MenuKey};
use crate::counters::{Live, counter};

counter!(MAIN_MENU_OWNER, Owner, "MainMenu");

/// Действие пункта главного меню.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    Quit,
    CloseWindow,
    Appearance(AppearanceChoice),
    /// Пункт зон меню «Вид»: тот же обработчик, что у кнопки зон заголовка.
    Zone(ZoneButton),
    /// Пункт «Вид → Открыть панель»: номер строки списка [`MainMenu::install`].
    OpenPanel(usize),
}

/// Строка меню «Открыть панель»: id для пункта `panel.open.<id>` и название.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelRow {
    pub id: String,
    pub title: String,
    /// Панель настроек: строка получает и пункт «Настройки…» меню приложения. Id
    /// `panel.open.<id>` и клавиша достаются этому пункту, пункт «Открыть панель» берёт свой id и
    /// клавишу не показывает.
    pub settings: bool,
}

/// Состояние пунктов зон меню «Вид»: `None` — недоступны; иначе цель третьего пункта (плитка левой
/// зоны) и видимость целей.
pub type ZoneMenu = Option<(bool, [bool; 3])>;

const ZONE_ITEMS: [(ZoneButton, &str); 3] = [
    (ZoneButton::Navigator, "layout.toggle.navigator"),
    (ZoneButton::Bottom, "layout.toggle.bottom"),
    (ZoneButton::Side, "layout.toggle.side"),
];

/// Пункты меню «Оформление» по порядку: выбор, id пункта, заголовок.
pub const APPEARANCE_ITEMS: [(AppearanceChoice, &str, &str); 3] = [
    (
        AppearanceChoice::System,
        "ui.appearance.system",
        "Системное",
    ),
    (AppearanceChoice::Light, "ui.appearance.light", "Светлое"),
    (AppearanceChoice::Dark, "ui.appearance.dark", "Тёмное"),
];

const QUIT: &str = "app.quit";
const CLOSE: &str = "window.close";
const SETTINGS_TITLE: &str = "Настройки…";

/// Эквиваленты пунктов по id пункта. Пункт без записи клавиши не показывает.
pub type MenuKeys = BTreeMap<String, MenuKey>;

/// Id постоянных пунктов, которые получают эквивалент: имена действий keymap без аргументов.
/// Пункты «Открыть панель» получают его по своему id `panel.open.<plugin>`.
pub const MENU_ACTIONS: [&str; 8] = [
    QUIT,
    CLOSE,
    ZONE_ITEMS[0].1,
    ZONE_ITEMS[1].1,
    ZONE_ITEMS[2].1,
    APPEARANCE_ITEMS[0].1,
    APPEARANCE_ITEMS[1].1,
    APPEARANCE_ITEMS[2].1,
];
const APP_MENU: &str = "menu.app";
const WINDOW_MENU: &str = "menu.window";
const VIEW_MENU: &str = "menu.view";
const APPEARANCE_MENU: &str = "menu.view.appearance";
const OPEN_PANEL_MENU: &str = "menu.view.open_panel";
/// Префикс id пункта «Открыть панель»: действие `panel.open` с аргументом (ADR-0007).
const OPEN_PANEL: &str = "panel.open.";
/// Префикс id пункта «Открыть панель» строки настроек: имя действия занято пунктом меню приложения.
const OPEN_PANEL_ITEM: &str = "menu.view.open_panel.";

/// Пункты главного меню с отметкой у выбора `choice`.
fn zone_entries(zones: ZoneMenu, keys: &MenuKeys) -> Vec<MenuEntry> {
    let (side_plate, shown) = zones.unwrap_or((false, [false; 3]));
    ZONE_ITEMS
        .into_iter()
        .zip(shown)
        .map(|((button, id), shown)| {
            MenuEntry::Item(MenuItem {
                key: keys.get(id).cloned(),
                enabled: zones.is_some(),
                checked: shown,
                ..MenuItem::new(id, zone_button(button, side_plate).1)
            })
        })
        .collect()
}

/// Пункты «Открыть панель» по строкам `rows`; `enabled` — рабочая область открыта. Id пункта —
/// имя действия keymap `panel.open.<plugin>`, по нему же берётся эквивалент.
fn panel_entries(rows: &[PanelRow], enabled: bool, keys: &MenuKeys) -> Vec<MenuEntry> {
    rows.iter()
        .map(|row| {
            let prefix = if row.settings {
                OPEN_PANEL_ITEM
            } else {
                OPEN_PANEL
            };
            let id = format!("{prefix}{}", row.id);
            MenuEntry::Item(MenuItem {
                key: keys.get(&id).cloned(),
                enabled,
                ..MenuItem::new(&id, &row.title)
            })
        })
        .collect()
}

fn entries(
    choice: AppearanceChoice,
    zones: ZoneMenu,
    rows: &[PanelRow],
    open_enabled: bool,
    keys: &MenuKeys,
) -> Vec<MenuEntry> {
    let submenu = |id: &str, title: &str, children: Vec<MenuEntry>| {
        MenuEntry::Item(MenuItem {
            submenu: Some(children),
            ..MenuItem::new(id, title)
        })
    };
    let keyed = |id: &str, title: &str| {
        MenuEntry::Item(MenuItem {
            key: keys.get(id).cloned(),
            ..MenuItem::new(id, title)
        })
    };
    let appearance = APPEARANCE_ITEMS
        .into_iter()
        .map(|(item_choice, id, title)| {
            MenuEntry::Item(MenuItem {
                key: keys.get(id).cloned(),
                checked: item_choice == choice,
                ..MenuItem::new(id, title)
            })
        })
        .collect();
    let mut app = Vec::new();
    if let Some(row) = rows.iter().find(|row| row.settings) {
        let id = format!("{OPEN_PANEL}{}", row.id);
        app.push(MenuEntry::Item(MenuItem {
            key: keys.get(&id).cloned(),
            enabled: open_enabled,
            ..MenuItem::new(&id, SETTINGS_TITLE)
        }));
        app.push(MenuEntry::Separator {
            id: "menu.app.separator".to_owned(),
        });
    }
    app.push(keyed(QUIT, "Выйти из shellio"));
    vec![
        submenu(APP_MENU, "shellio", app),
        submenu(WINDOW_MENU, "Окно", vec![keyed(CLOSE, "Закрыть")]),
        submenu(VIEW_MENU, "Вид", {
            let mut items = zone_entries(zones, keys);
            items.push(MenuEntry::Separator {
                id: "menu.view.separator".to_owned(),
            });
            items.push(submenu(APPEARANCE_MENU, "Оформление", appearance));
            items.push(MenuEntry::Separator {
                id: "menu.view.separator.panels".to_owned(),
            });
            items.push(submenu(
                OPEN_PANEL_MENU,
                "Открыть панель",
                panel_entries(rows, open_enabled, keys),
            ));
            items
        }),
    ]
}

/// Действие пункта по его id; `None` — пункт без действия (подменю).
fn action_of(id: &str, rows: &[PanelRow]) -> Option<MenuAction> {
    if let Some(row) = id.strip_prefix(OPEN_PANEL) {
        return rows
            .iter()
            .position(|known| known.id == row)
            .map(MenuAction::OpenPanel);
    }
    if let Some(row) = id.strip_prefix(OPEN_PANEL_ITEM) {
        return rows
            .iter()
            .position(|known| known.settings && known.id == row)
            .map(MenuAction::OpenPanel);
    }
    match id {
        QUIT => Some(MenuAction::Quit),
        CLOSE => Some(MenuAction::CloseWindow),
        _ if ZONE_ITEMS.iter().any(|(_, item)| *item == id) => ZONE_ITEMS
            .into_iter()
            .find(|(_, item)| *item == id)
            .map(|(button, _)| MenuAction::Zone(button)),
        _ => APPEARANCE_ITEMS
            .into_iter()
            .find(|(_, item_id, _)| *item_id == id)
            .map(|(choice, _, _)| MenuAction::Appearance(choice)),
    }
}

/// Главное меню приложения. Освобождение снимает его с приложения и цели с пунктов.
pub struct MainMenu {
    _live: Live,
    mtm: MainThreadMarker,
    choice: Cell<AppearanceChoice>,
    zones: Cell<ZoneMenu>,
    rows: Rc<[PanelRow]>,
    open_enabled: Cell<bool>,
    keys: RefCell<MenuKeys>,
    menu: Menu,
}

impl MainMenu {
    /// Ставит главное меню приложения. `rows` — строки «Открыть панель» по порядку, до первого
    /// [`Self::set_open_enabled`] недоступные. `on_action` вызывается на главном потоке изнутри
    /// AppKit.
    pub fn install(
        app: &App,
        rows: Vec<PanelRow>,
        on_action: impl Fn(MenuAction) + 'static,
    ) -> MainMenu {
        let mtm = app.mtm();
        let rows: Rc<[PanelRow]> = rows.into();
        let known = Rc::clone(&rows);
        let menu = Menu::empty(app, "shellio", move |intent| {
            let MenuIntent::Chosen { id } = intent;
            if let Some(action) = action_of(&id, &known) {
                on_action(action);
            }
        });
        let main_menu = MainMenu {
            _live: MAIN_MENU_OWNER.live(),
            mtm,
            choice: Cell::new(AppearanceChoice::System),
            zones: Cell::new(None),
            rows,
            open_enabled: Cell::new(false),
            keys: RefCell::new(MenuKeys::new()),
            menu,
        };
        main_menu.rebuild();
        let ns_app = NSApplication::sharedApplication(mtm);
        ns_app.setMainMenu(Some(&main_menu.menu.ns_menu()));
        // Меню «Окно» получает список окон: в нём системный заголовок окна владельца.
        if let Some(window_menu) = main_menu.menu.submenu(WINDOW_MENU) {
            ns_app.setWindowsMenu(Some(&window_menu));
        }
        main_menu
    }

    /// Отметка у текущего выбора оформления.
    pub fn set_appearance(&self, choice: AppearanceChoice) {
        if self.choice.replace(choice) != choice {
            self.rebuild();
        }
    }

    /// Пункты зон меню «Вид».
    pub fn set_zones(&self, zones: ZoneMenu) {
        if self.zones.replace(zones) != zones {
            self.rebuild();
        }
    }

    /// Доступность пунктов «Открыть панель» и «Настройки…»: рабочая область открыта.
    pub fn set_open_enabled(&self, enabled: bool) {
        if self.open_enabled.replace(enabled) != enabled {
            self.rebuild();
        }
    }

    /// Эквиваленты пунктов из действующей таблицы keymap; до первого вызова клавиш у пунктов нет.
    /// `true` — набор изменился.
    pub fn set_keys(&self, keys: MenuKeys) -> bool {
        if *self.keys.borrow() == keys {
            return false;
        }
        self.keys.replace(keys);
        self.rebuild();
        true
    }

    fn rebuild(&self) {
        // Id пунктов постоянны и уникальны (тест `ids_are_unique_and_map_to_actions`), отказа здесь
        // не бывает; если он появится, меню остаётся прежним, а причина уходит в stderr.
        let entries = entries(
            self.choice.get(),
            self.zones.get(),
            &self.rows,
            self.open_enabled.get(),
            &self.keys.borrow(),
        );
        if let Err(error) = self.menu.set_entries(entries) {
            eprintln!("shellio: главное меню не обновлено: {error}");
        }
    }
}

impl Drop for MainMenu {
    fn drop(&mut self) {
        let ns_app = NSApplication::sharedApplication(self.mtm);
        let own = self.menu.ns_menu();
        if ns_app
            .mainMenu()
            .is_some_and(|current| std::ptr::eq(&*current, &*own))
        {
            ns_app.setMainMenu(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::menu::{ItemChange, MenuOp, check_ids, diff};

    /// Эквиваленты привязок по умолчанию и свой у пункта оформления.
    fn keys() -> MenuKeys {
        let option = |key: &str| MenuKey {
            option: true,
            ..MenuKey::command(key)
        };
        [
            (QUIT, MenuKey::command("q")),
            (CLOSE, MenuKey::command("w")),
            ("layout.toggle.navigator", MenuKey::command("0")),
            ("layout.toggle.bottom", MenuKey::command("j")),
            ("layout.toggle.side", option("0")),
            ("ui.appearance.dark", option("d")),
        ]
        .into_iter()
        .map(|(id, key)| (id.to_owned(), key))
        .collect()
    }

    /// Все id пунктов меню с действием и без.
    fn ids(entries: &[MenuEntry], out: &mut Vec<String>) {
        for entry in entries {
            out.push(entry.id().to_owned());
            if let MenuEntry::Item(MenuItem {
                submenu: Some(children),
                ..
            }) = entry
            {
                ids(children, out);
            }
        }
    }

    /// Пункты с эквивалентом: id и запись сочетания.
    fn keyed(entries: &[MenuEntry], out: &mut Vec<(String, String)>) {
        for entry in entries {
            if let MenuEntry::Item(item) = entry {
                if let Some(key) = &item.key {
                    out.push((item.id.clone(), key.chord()));
                }
                if let Some(children) = &item.submenu {
                    keyed(children, out);
                }
            }
        }
    }

    #[test]
    fn appearance_items_cover_every_choice_once() {
        let choices: Vec<_> = APPEARANCE_ITEMS
            .iter()
            .map(|(choice, _, _)| *choice)
            .collect();
        assert_eq!(choices.len(), AppearanceChoice::ALL.len());
        for choice in AppearanceChoice::ALL {
            assert_eq!(choices.iter().filter(|item| **item == choice).count(), 1);
        }
        assert_eq!(APPEARANCE_ITEMS[0].2, "Системное");
    }

    #[test]
    fn ids_are_unique_and_map_to_actions() {
        for choice in AppearanceChoice::ALL {
            assert_eq!(
                check_ids(&entries(choice, None, &[], false, &keys())),
                Ok(())
            );
        }
        let mut all = Vec::new();
        ids(
            &entries(AppearanceChoice::System, None, &[], false, &keys()),
            &mut all,
        );
        let actions: Vec<MenuAction> = all.iter().filter_map(|id| action_of(id, &[])).collect();
        let rows = rows_with_settings();
        let with_settings = entries(AppearanceChoice::System, None, &rows, true, &keys());
        assert_eq!(check_ids(&with_settings), Ok(()));
        let mut promoted = Vec::new();
        ids(&with_settings, &mut promoted);
        assert_eq!(
            promoted
                .iter()
                .filter(|id| action_of(id, &rows) == Some(MenuAction::OpenPanel(1)))
                .count(),
            2,
            "строка настроек — пункт меню приложения и пункт «Открыть панель»"
        );
        let mut expected = vec![MenuAction::Quit, MenuAction::CloseWindow];
        expected.extend(AppearanceChoice::ALL.map(MenuAction::Appearance));
        expected.extend(ZoneButton::ALL.map(MenuAction::Zone));
        assert_eq!(
            actions.len(),
            expected.len(),
            "каждое действие — один пункт"
        );
        for action in expected {
            assert_eq!(actions.iter().filter(|known| **known == action).count(), 1);
        }
        for container in [
            APP_MENU,
            WINDOW_MENU,
            VIEW_MENU,
            APPEARANCE_MENU,
            OPEN_PANEL_MENU,
        ] {
            assert!(all.iter().any(|id| id == container));
            assert_eq!(action_of(container, &[]), None, "подменю без действия");
        }
        assert_eq!(
            action_of("window.close", &[]),
            Some(MenuAction::CloseWindow)
        );
        assert_eq!(
            action_of("ui.appearance.dark", &[]),
            Some(MenuAction::Appearance(AppearanceChoice::Dark))
        );
    }

    #[test]
    fn items_take_their_keys_from_the_table() {
        let all = entries(AppearanceChoice::System, None, &[], false, &keys());
        let key = |menu: usize| match &all[menu] {
            MenuEntry::Item(MenuItem {
                submenu: Some(children),
                ..
            }) => match &children[0] {
                MenuEntry::Item(item) => item.key.as_ref().map(MenuKey::chord),
                MenuEntry::Separator { .. } => None,
            },
            _ => None,
        };
        assert_eq!(key(0).as_deref(), Some("cmd+q"));
        assert_eq!(key(1).as_deref(), Some("cmd+w"));

        // Собственных клавиш у меню нет: действие без клавиши в таблице остаётся без эквивалента.
        let mut bare = Vec::new();
        let empty = entries(AppearanceChoice::System, None, &[], false, &MenuKeys::new());
        keyed(&empty, &mut bare);
        assert_eq!(bare, Vec::<(String, String)>::new());

        let mut shown = Vec::new();
        keyed(&all, &mut shown);
        let expected: Vec<(String, String)> = keys()
            .iter()
            .map(|(id, key)| (id.clone(), key.chord()))
            .collect();
        shown.sort();
        assert_eq!(shown, expected, "клавиши получают ровно названные пункты");
        for id in keys().keys() {
            assert!(MENU_ACTIONS.contains(&id.as_str()));
        }
    }

    #[test]
    fn open_panel_items_take_the_key_of_their_action() {
        let rows = [
            PanelRow {
                id: "demo-list".to_owned(),
                title: "Демо: список".to_owned(),
                settings: false,
            },
            PanelRow {
                id: "demo-field".to_owned(),
                title: "Демо: поле".to_owned(),
                settings: false,
            },
        ];
        let option = MenuKey {
            option: true,
            ..MenuKey::command("p")
        };
        let mut table = keys();
        table.insert("panel.open.demo-list".to_owned(), option);
        let mut shown = Vec::new();
        keyed(
            &entries(AppearanceChoice::System, None, &rows, true, &table),
            &mut shown,
        );
        let panels: Vec<_> = shown
            .iter()
            .filter(|(id, _)| id.starts_with(OPEN_PANEL))
            .cloned()
            .collect();
        assert_eq!(
            panels,
            [("panel.open.demo-list".to_owned(), "opt+cmd+p".to_owned())],
            "клавишу получает только пункт с записью в наборе"
        );
    }

    #[test]
    fn menu_actions_name_every_item_with_an_action() {
        let mut all = Vec::new();
        ids(
            &entries(AppearanceChoice::System, None, &[], false, &MenuKeys::new()),
            &mut all,
        );
        let acting: Vec<&str> = all
            .iter()
            .map(String::as_str)
            .filter(|id| action_of(id, &[]).is_some())
            .collect();
        assert_eq!(acting.len(), MENU_ACTIONS.len());
        for id in MENU_ACTIONS {
            assert!(acting.contains(&id), "{id}");
        }
    }

    #[test]
    fn changing_the_appearance_moves_only_the_mark() {
        let ops = diff(
            &entries(AppearanceChoice::System, None, &[], false, &keys()),
            &entries(AppearanceChoice::Dark, None, &[], false, &keys()),
        );
        assert_eq!(
            ops,
            [
                MenuOp::Update {
                    path: vec![2, 4],
                    index: 0,
                    change: ItemChange::Checked(false),
                },
                MenuOp::Update {
                    path: vec![2, 4],
                    index: 2,
                    change: ItemChange::Checked(true),
                },
            ]
        );
        assert!(
            diff(
                &entries(AppearanceChoice::Light, None, &[], false, &keys()),
                &entries(AppearanceChoice::Light, None, &[], false, &keys())
            )
            .is_empty()
        );
    }

    #[test]
    fn zone_items_share_the_chrome_labels_and_keys() {
        let view =
            |zones: ZoneMenu| match &entries(AppearanceChoice::System, zones, &[], false, &keys())
                [2]
            {
                MenuEntry::Item(MenuItem {
                    submenu: Some(children),
                    ..
                }) => children[..3]
                    .iter()
                    .map(|entry| match entry {
                        MenuEntry::Item(item) => (
                            item.title.clone(),
                            item.key.as_ref().map(MenuKey::chord),
                            item.enabled,
                            item.checked,
                        ),
                        MenuEntry::Separator { .. } => unreachable!("пункты зон идут подряд"),
                    })
                    .collect::<Vec<_>>(),
                _ => Vec::new(),
            };
        let off = view(None);
        assert_eq!(
            off.iter().map(|item| item.0.as_str()).collect::<Vec<_>>(),
            ["Навигация", "Нижняя зона", "Правая зона"]
        );
        assert_eq!(
            off.iter().map(|item| item.1.as_deref()).collect::<Vec<_>>(),
            [Some("cmd+0"), Some("cmd+j"), Some("opt+cmd+0")]
        );
        assert!(
            off.iter().all(|item| !item.2 && !item.3),
            "без рабочей области недоступны"
        );
        let plate = view(Some((true, [true, false, true])));
        assert_eq!(plate[2].0, "Левая зона");
        assert_eq!(
            plate
                .iter()
                .map(|item| (item.2, item.3))
                .collect::<Vec<_>>(),
            [(true, true), (true, false), (true, true)]
        );
        assert_eq!(
            action_of("layout.toggle.side", &[]),
            Some(MenuAction::Zone(ZoneButton::Side))
        );
    }

    fn rows() -> Vec<PanelRow> {
        [("terminal", "Терминал"), ("navigator", "Навигатор")]
            .into_iter()
            .map(|(id, title)| PanelRow {
                id: id.to_owned(),
                title: title.to_owned(),
                settings: false,
            })
            .collect()
    }

    /// Строки с панелью настроек между терминалом и навигатором.
    fn rows_with_settings() -> Vec<PanelRow> {
        let mut rows = rows();
        rows.insert(
            1,
            PanelRow {
                id: "settings".to_owned(),
                title: "Настройки".to_owned(),
                settings: true,
            },
        );
        rows
    }

    /// Пункты меню приложения: id, название, доступность и запись клавиши.
    fn app_menu(entries: &[MenuEntry]) -> Vec<(String, String, bool, Option<String>)> {
        let MenuEntry::Item(MenuItem {
            id,
            submenu: Some(children),
            ..
        }) = &entries[0]
        else {
            panic!("нет меню приложения");
        };
        assert_eq!(id, APP_MENU);
        children
            .iter()
            .map(|entry| match entry {
                MenuEntry::Item(item) => (
                    item.id.clone(),
                    item.title.clone(),
                    item.enabled,
                    item.key.as_ref().map(MenuKey::chord),
                ),
                MenuEntry::Separator { id } => (id.clone(), String::new(), false, None),
            })
            .collect()
    }

    #[test]
    fn settings_row_puts_its_item_above_quit_with_the_key_of_its_action() {
        let rows = rows_with_settings();
        let mut table = keys();
        table.insert("panel.open.settings".to_owned(), MenuKey::command(","));
        let off = entries(AppearanceChoice::System, None, &rows, false, &table);
        assert_eq!(check_ids(&off), Ok(()));
        assert_eq!(
            app_menu(&off),
            [
                (
                    "panel.open.settings".to_owned(),
                    "Настройки…".to_owned(),
                    false,
                    Some("cmd+,".to_owned())
                ),
                ("menu.app.separator".to_owned(), String::new(), false, None),
                (
                    QUIT.to_owned(),
                    "Выйти из shellio".to_owned(),
                    true,
                    Some("cmd+q".to_owned())
                ),
            ]
        );
        assert_eq!(
            open_panel(&off),
            [
                (
                    "panel.open.terminal".to_owned(),
                    "Терминал".to_owned(),
                    false
                ),
                (
                    "menu.view.open_panel.settings".to_owned(),
                    "Настройки".to_owned(),
                    false
                ),
                (
                    "panel.open.navigator".to_owned(),
                    "Навигатор".to_owned(),
                    false
                ),
            ]
        );
        let mut shown = Vec::new();
        keyed(&off, &mut shown);
        assert_eq!(
            shown
                .iter()
                .filter(|(_, key)| key == "cmd+,")
                .map(|(id, _)| id.as_str())
                .collect::<Vec<_>>(),
            ["panel.open.settings"],
            "клавишу действия показывает только пункт меню приложения"
        );
        let on = entries(AppearanceChoice::System, None, &rows, true, &table);
        assert!(app_menu(&on)[0].2, "с рабочей областью доступен");
        assert!(open_panel(&on).iter().all(|item| item.2));
        assert_eq!(
            action_of("panel.open.settings", &rows),
            Some(MenuAction::OpenPanel(1))
        );
        assert_eq!(
            action_of("menu.view.open_panel.settings", &rows),
            Some(MenuAction::OpenPanel(1)),
            "оба пункта — один обработчик"
        );
        assert_eq!(action_of("menu.view.open_panel.terminal", &rows), None);
        assert_eq!(action_of("menu.view.open_panel.", &rows), None);
    }

    /// Пункты подменю «Открыть панель»: id, название, доступность.
    fn open_panel(entries: &[MenuEntry]) -> Vec<(String, String, bool)> {
        let MenuEntry::Item(MenuItem {
            submenu: Some(view),
            ..
        }) = &entries[2]
        else {
            panic!("нет меню «Вид»");
        };
        let Some(MenuEntry::Item(MenuItem {
            id,
            title,
            submenu: Some(children),
            ..
        })) = view.last()
        else {
            panic!("нет подменю «Открыть панель»");
        };
        assert_eq!(
            (id.as_str(), title.as_str()),
            (OPEN_PANEL_MENU, "Открыть панель")
        );
        children
            .iter()
            .map(|entry| match entry {
                MenuEntry::Item(item) => (item.id.clone(), item.title.clone(), item.enabled),
                MenuEntry::Separator { .. } => unreachable!("в подменю только пункты"),
            })
            .collect()
    }

    #[test]
    fn open_panel_lists_rows_in_order_under_keymap_ids() {
        let rows = rows();
        let off = entries(AppearanceChoice::System, None, &rows, false, &keys());
        assert_eq!(check_ids(&off), Ok(()));
        assert_eq!(
            open_panel(&off),
            [
                (
                    "panel.open.terminal".to_owned(),
                    "Терминал".to_owned(),
                    false
                ),
                (
                    "panel.open.navigator".to_owned(),
                    "Навигатор".to_owned(),
                    false
                ),
            ]
        );
        let on = entries(AppearanceChoice::System, None, &rows, true, &keys());
        assert!(
            open_panel(&on).iter().all(|item| item.2),
            "с рабочей областью доступны"
        );
        assert_eq!(
            action_of("panel.open.terminal", &rows),
            Some(MenuAction::OpenPanel(0))
        );
        assert_eq!(
            action_of("panel.open.navigator", &rows),
            Some(MenuAction::OpenPanel(1))
        );
        assert_eq!(action_of("panel.open.gone", &rows), None);
        assert_eq!(action_of("panel.open.", &rows), None);
        assert_eq!(
            action_of(OPEN_PANEL_MENU, &rows),
            None,
            "подменю без действия"
        );
    }

    #[test]
    fn opening_a_workbench_only_enables_the_open_panel_items() {
        let rows = rows();
        let ops = diff(
            &entries(AppearanceChoice::System, None, &rows, false, &keys()),
            &entries(AppearanceChoice::System, None, &rows, true, &keys()),
        );
        assert_eq!(
            ops,
            [0, 1].map(|index| MenuOp::Update {
                path: vec![2, 6],
                index,
                change: ItemChange::Enabled(true),
            })
        );
    }
}
