//! Движения списка `list.*` над строками навигатора. Вид с признаком `list_keys` обязан принять
//! каждое из девяти (ADR-0008, «Уточнено в P1.6 (планирование)»): движение, которому действовать не
//! на что, состояние не меняет, а клавиша остаётся в панели.

use shellio_plugin_api::Projections;
use shellio_plugin_view::ListMove;

use crate::ask::{Ask, RowKeyAction, key_ask};
use crate::tree::{ListState, Right, Row};

/// Исполняет движение над состоянием списка. `page` — число строк, видимых в теле, для
/// `PageDown` и `PageUp`. Ответ — намерение, которое вид шлёт хосту: `Enter` на проекте или
/// области и `l` на области вне маршрута. Раскрытие меняет строки: вид собирает их заново.
pub fn list_move(
    state: &mut ListState,
    rows: &[Row],
    projections: &Projections,
    step: ListMove,
    page: usize,
) -> Option<Ask> {
    match step {
        ListMove::Down => state.step(rows, 1),
        ListMove::Up => state.step(rows, -1),
        ListMove::PageDown => (0..page.max(1)).for_each(|_| state.step(rows, 1)),
        ListMove::PageUp => (0..page.max(1)).for_each(|_| state.step(rows, -1)),
        ListMove::Top => edge(state, rows.iter()),
        ListMove::Bottom => edge(state, rows.iter().rev()),
        ListMove::Collapse => state.left(rows),
        ListMove::Expand => {
            return match state.right(rows) {
                Right::Open(_) => key_ask(state, rows, projections, RowKeyAction::Open),
                Right::Expanded | Right::Pass => None,
            };
        }
        ListMove::Activate => return key_ask(state, rows, projections, RowKeyAction::Open),
    }
    None
}

/// Курсор на первую строку с ключом в порядке `rows`.
fn edge<'a>(state: &mut ListState, mut rows: impl Iterator<Item = &'a Row>) {
    if let Some(key) = rows.find_map(Row::key) {
        state.set_cursor(key);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use shellio_plugin_api::{Intent, ProjectNode, RouteView, WorkbenchNode};

    use super::*;
    use crate::tree::RowKey;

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
                    title: format!("ветка {w}"),
                })
                .collect(),
        }
    }

    /// Список `a`, `b`, `c`, открыта область `b1` проекта `b`: строки — заголовок, `a`, `b`, `b1`,
    /// `b2`, `c`, «Сессии».
    fn world() -> Projections {
        Projections {
            workspace: "w".into(),
            route: Some(RouteView::Workbench {
                project: "b".into(),
                workbench: "b1".into(),
            }),
            projects: vec![
                project("a", Some(0), &["a1"]),
                project("b", Some(1), &["b1", "b2"]),
                project("c", Some(2), &[]),
            ],
            ..Projections::default()
        }
    }

    struct List {
        world: Projections,
        state: ListState,
    }

    impl List {
        fn new() -> Self {
            let world = world();
            let mut state = ListState::default();
            state.sync(&world);
            Self { world, state }
        }

        fn go(&mut self, step: ListMove) -> Option<Ask> {
            let rows = self.state.rows(&self.world, None);
            list_move(&mut self.state, &rows, &self.world, step, 3)
        }

        fn cursor(&mut self) -> RowKey {
            let rows = self.state.rows(&self.world, None);
            self.state.resolve(&rows);
            self.state.cursor().cloned().unwrap()
        }
    }

    fn on_project(id: &str) -> RowKey {
        RowKey::Project(id.into())
    }

    fn on_workbench(id: &str) -> RowKey {
        RowKey::Workbench(id.into())
    }

    #[test]
    fn steps_pages_and_edges_move_the_cursor_between_keyed_rows() {
        let mut list = List::new();
        assert_eq!(list.cursor(), on_workbench("b1"));
        assert_eq!(list.go(ListMove::Down), None);
        assert_eq!(list.cursor(), on_workbench("b2"));
        assert_eq!(list.go(ListMove::Up), None);
        assert_eq!(list.go(ListMove::Up), None);
        assert_eq!(list.cursor(), on_project("b"));
        // Заголовки «Проекты» и «Сессии» курсор не получают.
        list.go(ListMove::Top);
        assert_eq!(list.cursor(), on_project("a"));
        list.go(ListMove::Up);
        assert_eq!(list.cursor(), on_project("a"));
        list.go(ListMove::Bottom);
        assert_eq!(list.cursor(), on_project("c"));
        list.go(ListMove::Down);
        assert_eq!(list.cursor(), on_project("c"));
        // Страница — три строки и останавливается на краю.
        list.go(ListMove::PageUp);
        assert_eq!(list.cursor(), on_project("b"));
        list.go(ListMove::PageUp);
        assert_eq!(list.cursor(), on_project("a"));
        list.go(ListMove::PageDown);
        assert_eq!(list.cursor(), on_workbench("b2"));
        list.go(ListMove::PageDown);
        assert_eq!(list.cursor(), on_project("c"));
    }

    #[test]
    fn expand_and_collapse_change_rows_without_a_command() {
        let mut list = List::new();
        list.go(ListMove::Top);
        assert!(!list.state.is_expanded("a"));
        assert_eq!(list.go(ListMove::Expand), None);
        assert!(list.state.is_expanded("a"));
        // Второе `l` на раскрытом проекте его не сворачивает.
        assert_eq!(list.go(ListMove::Expand), None);
        assert!(list.state.is_expanded("a"));
        assert_eq!(list.go(ListMove::Collapse), None);
        assert!(!list.state.is_expanded("a"));
        // С области `h` ведёт к её проекту.
        list.state.set_cursor(on_workbench("b2"));
        assert_eq!(list.go(ListMove::Collapse), None);
        assert_eq!(list.cursor(), on_project("b"));
    }

    #[test]
    fn expand_opens_a_workbench_outside_the_route_and_is_idle_on_the_current_one() {
        let mut list = List::new();
        // Курсор после первого маршрута стоит на его области: команде действовать не на что.
        assert_eq!(list.cursor(), on_workbench("b1"));
        assert_eq!(list.go(ListMove::Expand), None);
        assert_eq!(list.cursor(), on_workbench("b1"));
        list.go(ListMove::Down);
        let ask = list.go(ListMove::Expand).unwrap();
        assert_eq!(
            (ask.intent, ask.args),
            (Intent::WorkbenchOpen, json!({"workbench": "b2"}))
        );
    }

    #[test]
    fn activate_opens_the_row_under_the_cursor() {
        let mut list = List::new();
        let ask = list.go(ListMove::Activate).unwrap();
        assert_eq!(
            (ask.intent, ask.args),
            (Intent::WorkbenchOpen, json!({"workbench": "b1"}))
        );
        list.go(ListMove::Top);
        let ask = list.go(ListMove::Activate).unwrap();
        assert_eq!(
            (ask.intent, ask.args, ask.clear_filter),
            (Intent::ProjectOpen, json!({"project": "a"}), false)
        );
    }

    #[test]
    fn every_move_is_answered_without_rows() {
        let world = Projections::default();
        let mut state = ListState::default();
        state.sync(&world);
        let rows = state.rows(&world, None);
        for step in ListMove::ALL {
            assert_eq!(list_move(&mut state, &rows, &world, step, 0), None);
            assert_eq!(state.cursor(), None);
        }
    }
}
