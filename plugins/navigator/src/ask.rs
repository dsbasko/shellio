//! Намерения строк навигатора (ADR-0008, «Намерения `PanelSink`»): клавиша или нажатие на строке
//! становится намерением закрытого списка с полями его команды ядра. Область и цель проверяет хост.

use serde_json::{Value, json};
use shellio_plugin_api::{CatalogContext, Intent, PageSection, Projections, Refusal};
use shellio_plugin_view::PanelRequest;

use crate::tree::{ListState, Mark, Row};

/// Клавиша строки, которую исполняет команда ядра.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKeyAction {
    /// `Enter`: открыть проект или область.
    Open,
    /// `x`: показать проект в списке или скрыть.
    ToggleListed,
    /// `D`: убрать проект из каталога.
    Remove,
    /// `u`: вернуть убранный проект.
    Restore,
    /// `K`: выше в списке.
    OrderUp,
    /// `J`: ниже в списке.
    OrderDown,
    /// `m`: sheet переноса. Цель выбирает sheet окна: намерение `project.move` уходит без
    /// воркспейса.
    Move,
}

impl RowKeyAction {
    pub const ALL: [Self; 7] = [
        Self::Open,
        Self::ToggleListed,
        Self::Remove,
        Self::Restore,
        Self::OrderUp,
        Self::OrderDown,
        Self::Move,
    ];
}

/// Действие строки под курсором, вызванное клавишей контекста `panel.navigator` (ADR-0010,
/// «Клавиши строки проекта»).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowAction {
    /// Клавиша, которую исполняет команда ядра.
    Key(RowKeyAction),
    /// `r`: поле имени в строке проекта. Команду шлёт поле.
    Rename,
    /// `a`: выбор «Проекты в списке» — оконное действие хоста, к строке под курсором не
    /// привязано и работает и в пустом списке.
    Pick,
}

/// `x`: показать проект в списке или скрыть.
pub const HIDE: &str = "navigator.hide";
/// `a`: выбор проектов для списка.
pub const PICK: &str = "navigator.pick";
/// `r`: переименовать проект в строке.
pub const RENAME: &str = "navigator.rename";
/// `D`: убрать проект из каталога.
pub const REMOVE: &str = "navigator.remove";
/// `u`: вернуть убранный проект.
pub const RESTORE: &str = "navigator.restore";
/// `K`: выше в списке.
pub const LIST_UP: &str = "navigator.list_up";
/// `J`: ниже в списке.
pub const LIST_DOWN: &str = "navigator.list_down";
/// `m`: sheet переноса проекта.
pub const MOVE: &str = "navigator.move";

/// Клавиши строки проекта по умолчанию и имена их действий, в порядке таблицы ADR-0010. `Enter`,
/// `l` и `h` — общий набор `LIST_KEYS`, `/` — `panel.filter`.
pub const ROW_KEYS: [(&str, &str, RowAction); 8] = [
    ("x", HIDE, RowAction::Key(RowKeyAction::ToggleListed)),
    ("a", PICK, RowAction::Pick),
    ("r", RENAME, RowAction::Rename),
    ("D", REMOVE, RowAction::Key(RowKeyAction::Remove)),
    ("J", LIST_DOWN, RowAction::Key(RowKeyAction::OrderDown)),
    ("K", LIST_UP, RowAction::Key(RowKeyAction::OrderUp)),
    ("u", RESTORE, RowAction::Key(RowKeyAction::Restore)),
    ("m", MOVE, RowAction::Key(RowKeyAction::Move)),
];

/// Действие строки по имени действия keymap. `None` — имя не из [`ROW_KEYS`].
#[must_use]
pub fn row_action(name: &str) -> Option<RowAction> {
    ROW_KEYS
        .iter()
        .find(|(_, action, _)| *action == name)
        .map(|(_, _, row)| *row)
}

/// Намерение строки: имя из закрытого списка и поля команды без `cmd`.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub intent: Intent,
    pub args: Value,
    /// Открытие проекта из выдачи фильтра снимает фильтр.
    pub clear_filter: bool,
}

impl Ask {
    fn new(intent: Intent, args: Value) -> Self {
        Self {
            intent,
            args,
            clear_filter: false,
        }
    }

    /// Запрос тела к хосту.
    #[must_use]
    pub fn request(self) -> PanelRequest {
        PanelRequest::Intent {
            intent: self.intent,
            args: self.args,
        }
    }
}

/// Исход ввода нового имени проекта.
#[derive(Clone, Debug, PartialEq)]
pub enum Rename {
    /// Имя пустое: поле остаётся открытым.
    Empty,
    /// Имя прежнее или строка не переименовывается: поле закрывается без команды.
    Unchanged,
    Ask(Ask),
}

fn set(intent: Intent, project: &str) -> Ask {
    Ask::new(intent, json!({"projects": [project]}))
}

/// Намерение клавиши `key` на строке `row`. `None` — клавиша на этой строке не действует.
/// Убранный проект возвращается `u` или открывается: окно сначала предлагает вернуть его
/// («Вернуть и открыть»); остальное к нему не относится.
#[must_use]
pub fn row_ask(row: &Row, projections: &Projections, key: RowKeyAction) -> Option<Ask> {
    match (row, key) {
        (Row::Workbench { id, .. }, RowKeyAction::Open) => {
            Some(Ask::new(Intent::WorkbenchOpen, json!({"workbench": id})))
        }
        (Row::Project { id, mark, .. }, key) => {
            let removed = *mark == Some(Mark::Removed);
            match key {
                RowKeyAction::Restore => removed.then(|| set(Intent::ProjectRestore, id)),
                RowKeyAction::Open => Some(Ask::new(Intent::ProjectOpen, json!({"project": id}))),
                _ if removed => None,
                RowKeyAction::ToggleListed => Some(set(
                    if listed(row) {
                        Intent::ProjectHide
                    } else {
                        Intent::ProjectShow
                    },
                    id,
                )),
                RowKeyAction::Remove => Some(set(Intent::ProjectRemove, id)),
                RowKeyAction::Move => Some(set(Intent::ProjectMove, id)),
                RowKeyAction::OrderUp => order(row, projections, -1),
                RowKeyAction::OrderDown => order(row, projections, 1),
            }
        }
        (
            Row::Workbench { .. }
            | Row::Section(_)
            | Row::Empty { .. }
            | Row::NoHits
            | Row::Cap { .. },
            _,
        ) => None,
    }
}

fn listed(row: &Row) -> bool {
    matches!(row, Row::Project { listed: true, .. })
}

/// `project.order`: место `to` считается с единицы среди участников списка проекций. Убранных в
/// проекциях нет, поэтому разрыв позиций на месте убранного шага не съедает. На краю списка
/// намерения нет.
fn order(row: &Row, projections: &Projections, delta: isize) -> Option<Ask> {
    let Row::Project {
        id,
        listed: true,
        mark: None,
        ..
    } = row
    else {
        return None;
    };
    let mut members = projections
        .projects
        .iter()
        .filter(|project| project.list_position.is_some());
    let place = members.clone().position(|project| project.id == *id)?;
    let to = place.checked_add_signed(delta)?;
    members.nth(to)?;
    Some(Ask::new(
        Intent::ProjectOrder,
        json!({"project": id, "to": to + 1}),
    ))
}

/// Намерение клавиши `key` на строке курсора. `J` и `K` не действуют при фильтре.
pub fn key_ask(
    state: &mut ListState,
    rows: &[Row],
    projections: &Projections,
    key: RowKeyAction,
) -> Option<Ask> {
    let ordering = matches!(key, RowKeyAction::OrderUp | RowKeyAction::OrderDown);
    if ordering && !state.can_order(rows) {
        return None;
    }
    let row = &rows[state.resolve(rows)?];
    let mut ask = row_ask(row, projections, key)?;
    ask.clear_filter = ask.intent == Intent::ProjectOpen && !state.query().is_empty();
    Some(ask)
}

/// `a`, `+` раздела «Проекты» и кнопка «Выбрать проекты»: выбор «Проекты в списке»
/// (`project.picker`) в любой зоне, и в пустом списке.
#[must_use]
pub fn pick() -> Ask {
    Ask::new(Intent::ProjectPicker, json!({}))
}

/// «+» нижней зоны: форма новой рабочей области (`workbench.new`) в проекте с фокусом.
#[must_use]
pub fn new_workbench() -> Ask {
    Ask::new(Intent::WorkbenchNew, json!({}))
}

/// «Открыть каталог» строки предела фильтра и «Убранные в каталоге»: каталог проектов
/// (`projects.manage`) с запросом фильтра `query` в разделе «Все», без запроса — раздел
/// «Убранные» (`catalog` прототипа).
#[must_use]
pub fn catalog(query: &str) -> Ask {
    let query = query.trim();
    let section = if query.is_empty() {
        PageSection::Removed
    } else {
        PageSection::All
    };
    let context = CatalogContext {
        section,
        query: query.to_owned(),
    };
    Ask::new(Intent::ProjectsManage, context.args())
}

/// `u` там, где строк нет (центр и низ): возврат относится к убранному проекту маршрута.
#[must_use]
pub fn restore_current(projections: &Projections) -> Option<Ask> {
    projections
        .removed_current
        .as_ref()
        .map(|project| set(Intent::ProjectRestore, &project.id))
}

/// Новое имя проекта строки `row` из поля переименования: краевые пробелы срезаются. Занятое имя
/// отвергает ядро.
#[must_use]
pub fn rename(row: &Row, raw: &str) -> Rename {
    let Row::Project {
        id,
        title: current,
        mark,
        ..
    } = row
    else {
        return Rename::Unchanged;
    };
    let title = raw.trim();
    if *mark == Some(Mark::Removed) || title == current {
        Rename::Unchanged
    } else if title.is_empty() {
        Rename::Empty
    } else {
        Rename::Ask(Ask::new(
            Intent::ProjectRename,
            json!({"project": id, "title": title}),
        ))
    }
}

/// Уведомление тона `wait` в поток воркспейса панели.
fn wait_note(title: String, text: &str) -> Ask {
    let mut args = json!({"title": title, "tone": "wait"});
    if !text.is_empty() {
        args["text"] = text.into();
    }
    Ask::new(Intent::Notify, args)
}

/// Пустое имя в поле переименования (`prototype/js/core/projects.js:199`).
#[must_use]
pub fn empty_name() -> Ask {
    wait_note("Имя не может быть пустым".to_owned(), "")
}

/// Отказ ядра на переименование `asked`: занятое имя даёт уведомление
/// (`prototype/js/core/projects.js:200`), остальные отказы — нет.
#[must_use]
pub fn rename_refused(asked: &Ask, refusal: &Refusal) -> Option<Ask> {
    if asked.intent != Intent::ProjectRename || refusal.reason != NAME_TAKEN {
        return None;
    }
    let title = asked.args.get("title")?.as_str()?;
    Some(wait_note(
        format!("Имя «{title}» уже занято"),
        "Имя проекта уникально внутри воркспейса.",
    ))
}

const NAME_TAKEN: &str = "name_taken";

#[cfg(test)]
mod tests {
    use shellio_plugin_api::{ProjectNode, RouteView, WorkbenchNode};

    use super::*;
    use crate::tree::{Hits, RowKey};

    fn project(id: &str, position: Option<u32>, workbenches: &[&str]) -> ProjectNode {
        ProjectNode {
            id: id.to_owned(),
            title: id.to_uppercase(),
            list_position: position,
            last_opened_at: None,
            roots: Vec::new(),
            workbenches: workbenches
                .iter()
                .map(|w| WorkbenchNode {
                    id: (*w).to_owned(),
                    title: (*w).to_owned(),
                })
                .collect(),
        }
    }

    /// Список `a`, `b`, `c` с разрывом позиций на месте убранного, `d` вне списка, открыта область
    /// `b1` проекта `b`.
    fn world() -> Projections {
        Projections {
            revision: 7,
            workspace: "w".into(),
            route: Some(RouteView::Workbench {
                project: "b".into(),
                workbench: "b1".into(),
            }),
            projects: vec![
                project("a", Some(0), &["a1"]),
                project("b", Some(1), &["b1", "b2"]),
                project("c", Some(5), &[]),
                project("d", None, &[]),
            ],
            catalog: 7,
            ..Projections::default()
        }
    }

    fn at(state: &mut ListState, world: &Projections, key: RowKey) -> Vec<Row> {
        state.sync(world);
        state.set_cursor(key);
        state.rows(world, None)
    }

    fn asked(world: &Projections, key: RowKey, action: RowKeyAction) -> Option<(Intent, Value)> {
        let mut state = ListState::default();
        let rows = at(&mut state, world, key);
        key_ask(&mut state, &rows, world, action).map(|ask| {
            assert!(!ask.clear_filter);
            (ask.intent, ask.args)
        })
    }

    fn on_project(world: &Projections, id: &str, action: RowKeyAction) -> Option<(Intent, Value)> {
        asked(world, RowKey::Project(id.into()), action)
    }

    #[test]
    fn enter_opens_the_project_or_the_workbench_of_the_row() {
        let world = world();
        assert_eq!(
            on_project(&world, "a", RowKeyAction::Open),
            Some((Intent::ProjectOpen, json!({"project": "a"})))
        );
        assert_eq!(
            asked(&world, RowKey::Workbench("b2".into()), RowKeyAction::Open),
            Some((Intent::WorkbenchOpen, json!({"workbench": "b2"})))
        );
        // Остальные клавиши строки проекта на области не действуют.
        for key in RowKeyAction::ALL {
            if key != RowKeyAction::Open {
                assert_eq!(asked(&world, RowKey::Workbench("b2".into()), key), None);
            }
        }
    }

    #[test]
    fn x_hides_a_member_and_shows_a_project_outside_the_list() {
        let mut world = world();
        assert_eq!(
            on_project(&world, "a", RowKeyAction::ToggleListed),
            Some((Intent::ProjectHide, json!({"projects": ["a"]})))
        );
        // Текущий проект вне списка — последняя строка «Вне списка».
        world.projects[1].list_position = None;
        assert_eq!(
            on_project(&world, "b", RowKeyAction::ToggleListed),
            Some((Intent::ProjectShow, json!({"projects": ["b"]})))
        );
        assert_eq!(
            on_project(&world, "b", RowKeyAction::Remove),
            Some((Intent::ProjectRemove, json!({"projects": ["b"]})))
        );
        // `m`: перенос без цели — её выбирает sheet окна.
        assert_eq!(
            on_project(&world, "b", RowKeyAction::Move),
            Some((Intent::ProjectMove, json!({"projects": ["b"]})))
        );
    }

    #[test]
    fn removed_project_is_only_restored_or_opened() {
        let mut world = world();
        let gone = world.projects.remove(1);
        world.removed_current = Some(gone);
        for key in RowKeyAction::ALL {
            let expected = match key {
                RowKeyAction::Restore => Some((Intent::ProjectRestore, json!({"projects": ["b"]}))),
                // Открытие убранного окно ведёт в «Вернуть и открыть».
                RowKeyAction::Open => Some((Intent::ProjectOpen, json!({"project": "b"}))),
                _ => None,
            };
            assert_eq!(on_project(&world, "b", key), expected, "{key:?}");
        }
        // Живой проект `u` не возвращает.
        assert_eq!(on_project(&world, "a", RowKeyAction::Restore), None);
        let current = restore_current(&world).map(|ask| (ask.intent, ask.args));
        assert_eq!(
            current,
            Some((Intent::ProjectRestore, json!({"projects": ["b"]})))
        );
        world.removed_current = None;
        assert_eq!(restore_current(&world), None);
    }

    #[test]
    fn order_counts_places_among_members_and_stops_at_the_edges() {
        let world = world();
        let order = |id: &str, key| on_project(&world, id, key).map(|(_, args)| args);
        assert_eq!(order("a", RowKeyAction::OrderUp), None);
        assert_eq!(
            order("a", RowKeyAction::OrderDown),
            Some(json!({"project": "a", "to": 2}))
        );
        assert_eq!(
            order("b", RowKeyAction::OrderUp),
            Some(json!({"project": "b", "to": 1}))
        );
        // Позиция `c` — 5 из-за убранного между участниками, а место — третье.
        assert_eq!(
            order("b", RowKeyAction::OrderDown),
            Some(json!({"project": "b", "to": 3}))
        );
        assert_eq!(
            order("c", RowKeyAction::OrderUp),
            Some(json!({"project": "c", "to": 2}))
        );
        assert_eq!(order("c", RowKeyAction::OrderDown), None);
        // Проект вне списка порядка не имеет.
        let mut outside = world.clone();
        outside.route = Some(RouteView::Workbench {
            project: "d".into(),
            workbench: "d1".into(),
        });
        outside.projects[3].workbenches = project("d", None, &["d1"]).workbenches;
        assert_eq!(on_project(&outside, "d", RowKeyAction::OrderUp), None);
    }

    #[test]
    fn filter_blocks_the_order_and_is_cleared_by_opening_a_project() {
        let world = world();
        let mut state = ListState::default();
        state.set_filter("a");
        state.sync(&world);
        let hits = Hits {
            query: "a".into(),
            revision: 7,
            listed: vec!["a".into()],
            outside: vec!["d".into()],
            outside_total: 1,
        };
        let rows = state.rows(&world, Some(&hits));
        state.set_cursor(RowKey::Project("a".into()));
        for key in [RowKeyAction::OrderUp, RowKeyAction::OrderDown] {
            assert_eq!(key_ask(&mut state, &rows, &world, key), None);
        }
        let open = key_ask(&mut state, &rows, &world, RowKeyAction::Open).unwrap();
        assert_eq!(open.intent, Intent::ProjectOpen);
        assert!(open.clear_filter);
        // `x` в разделе «Не в списке» показывает проект и фильтр не трогает.
        state.set_cursor(RowKey::Project("d".into()));
        let show = key_ask(&mut state, &rows, &world, RowKeyAction::ToggleListed).unwrap();
        assert_eq!(
            (show.intent, show.args, show.clear_filter),
            (Intent::ProjectShow, json!({"projects": ["d"]}), false)
        );
        assert_eq!(state.query(), "a");
        assert_eq!(state.cursor(), Some(&RowKey::Project("d".into())));
    }

    #[test]
    fn row_keys_name_actions_of_the_plugin_once_each() {
        let mut keys: Vec<&str> = ROW_KEYS.iter().map(|(key, _, _)| *key).collect();
        assert_eq!(keys, ["x", "a", "r", "D", "J", "K", "u", "m"]);
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), ROW_KEYS.len());
        for (_, name, row) in ROW_KEYS {
            assert!(name.starts_with("navigator."), "{name}");
            assert_eq!(row_action(name), Some(row));
        }
        // `Enter` исполняет движение списка, а не действие строки; команды ядра — не имена keymap
        // навигатора.
        let named: Vec<RowAction> = ROW_KEYS.iter().map(|(_, _, row)| *row).collect();
        for key in RowKeyAction::ALL {
            assert_eq!(
                named.contains(&RowAction::Key(key)),
                key != RowKeyAction::Open,
                "{key:?}"
            );
        }
        assert!(named.contains(&RowAction::Rename));
        assert!(named.contains(&RowAction::Pick));
        assert_eq!(row_action("project.remove"), None);
        assert_eq!(row_action("navigator.open"), None);
    }

    #[test]
    fn nothing_is_asked_without_a_row_under_the_cursor() {
        let world = Projections::default();
        let mut state = ListState::default();
        state.sync(&world);
        let rows = state.rows(&world, None);
        for key in RowKeyAction::ALL {
            assert_eq!(key_ask(&mut state, &rows, &world, key), None);
        }
        for row in &rows {
            for key in RowKeyAction::ALL {
                assert_eq!(row_ask(row, &world, key), None);
            }
        }
    }

    #[test]
    fn rename_trims_and_skips_an_empty_or_the_same_title() {
        let world = world();
        let mut state = ListState::default();
        let rows = at(&mut state, &world, RowKey::Project("a".into()));
        let row = state.project_at(&rows).unwrap();
        assert_eq!(rename(row, "  "), Rename::Empty);
        assert_eq!(rename(row, " A "), Rename::Unchanged);
        let Rename::Ask(ask) = rename(row, "  новое имя ") else {
            panic!("имя изменилось");
        };
        assert_eq!(
            ask.clone().request(),
            PanelRequest::Intent {
                intent: Intent::ProjectRename,
                args: json!({"project": "a", "title": "новое имя"}),
            }
        );
        assert!(!ask.clear_filter);
        // Область и убранный проект не переименовываются.
        let workbench = rows
            .iter()
            .find(|row| matches!(row, Row::Workbench { .. }))
            .unwrap();
        assert_eq!(rename(workbench, "x"), Rename::Unchanged);
        let mut gone = world.clone();
        let removed = gone.projects.remove(1);
        gone.removed_current = Some(removed);
        let mut state = ListState::default();
        let rows = at(&mut state, &gone, RowKey::Project("b".into()));
        assert_eq!(
            rename(state.project_at(&rows).unwrap(), "x"),
            Rename::Unchanged
        );
    }

    #[test]
    fn empty_and_taken_names_give_wait_notifications_of_the_prototype() {
        assert_eq!(
            empty_name().request(),
            PanelRequest::Intent {
                intent: Intent::Notify,
                args: json!({"title": "Имя не может быть пустым", "tone": "wait"}),
            }
        );
        let asked = Ask::new(
            Intent::ProjectRename,
            json!({"project": "a", "title": "beta"}),
        );
        let taken = Refusal::new("", "name_taken", "имя «beta» уже занято");
        assert_eq!(
            rename_refused(&asked, &taken).map(Ask::request),
            Some(PanelRequest::Intent {
                intent: Intent::Notify,
                args: json!({
                    "title": "Имя «beta» уже занято",
                    "text": "Имя проекта уникально внутри воркспейса.",
                    "tone": "wait",
                }),
            })
        );
        // Другой отказ и другое намерение уведомления не дают.
        let busy = Refusal::new("", "busy", "занято");
        assert_eq!(rename_refused(&asked, &busy), None);
        let hide = set(Intent::ProjectHide, "a");
        assert_eq!(rename_refused(&hide, &taken), None);
    }
}
