//! Строки навигатора как состояние `TreeList`: один узел на строку с устойчивым id записи,
//! области — дети своего проекта, раскрытие и курсор — из состояния списка навигатора.
//! Оформление узла повторяет [`Face`], вид своих текстов не заводит.

use std::rc::Rc;

use shellio_appkit::{TreeFlag, TreeListState, TreeLook, TreeNode, TreeRowAction, TreeRowKind};
use shellio_plugin_api::Projections;

use crate::face::{
    ADD_TIP, CLEAR_TIP, Face, Flags, MORE_TIP, NoteAction, SectionActions, face, flags,
};
use crate::tree::{Row, RowKey, Section};

/// AX-имя дерева.
pub const LABEL: &str = "Проекты";
/// AX-имя дерева нижней части колонки.
pub const SESSIONS_LABEL: &str = "Сессии";

/// Id кнопок строки.
pub const ACTION_QUICK: &str = "quick";
pub const ACTION_MORE: &str = "more";
pub const ACTION_ADD: &str = "add";
pub const ACTION_AGENT: &str = "agent";
pub const ACTION_TERMINAL: &str = "terminal";
pub const ACTION_CATALOG: &str = "catalog";
/// Клавиша кнопки выбора проектов пустого состояния (`K.btn(…, { key: 'a' })`).
const ADD_KEY: &str = "a";
/// Сброс оставленного фильтра: действие плашки запроса.
pub const ACTION_CLEAR: &str = "clear";

/// AX-имя поля имени проекта.
pub const RENAME_LABEL: &str = "Имя проекта";

/// Id узла плашки оставленного фильтра.
pub const QUERY_ID: &str = "q:filter";

const PROJECT: &str = "p:";
const WORKBENCH: &str = "w:";

/// Id узла строки. У строк без записи он постоянный: таких строк в списке не больше одной.
#[must_use]
pub fn node_id(row: &Row) -> String {
    match row {
        Row::Project { id, .. } => format!("{PROJECT}{id}"),
        Row::Workbench { id, .. } => format!("{WORKBENCH}{id}"),
        Row::Section(Section::Projects { .. }) => "s:projects".to_owned(),
        Row::Section(Section::Outside { .. }) => "s:outside".to_owned(),
        Row::Section(Section::Sessions { .. }) => "s:sessions".to_owned(),
        Row::Empty { .. } => "n:empty".to_owned(),
        Row::NoHits => "n:nohits".to_owned(),
        Row::Cap { .. } => "n:cap".to_owned(),
    }
}

/// Запись узла по его id. У заголовков и текстов записи нет.
#[must_use]
pub fn node_key(id: &str) -> Option<RowKey> {
    if let Some(project) = id.strip_prefix(PROJECT) {
        return Some(RowKey::Project(project.to_owned()));
    }
    id.strip_prefix(WORKBENCH)
        .map(|workbench| RowKey::Workbench(workbench.to_owned()))
}

fn key_id(key: &RowKey) -> String {
    match key {
        RowKey::Project(id) => format!("{PROJECT}{id}"),
        RowKey::Workbench(id) => format!("{WORKBENCH}{id}"),
    }
}

fn icon_action(id: &str, icon: &str, tip: &str, pinned: bool) -> TreeRowAction {
    TreeRowAction {
        id: id.to_owned(),
        icon: Some(icon.to_owned()),
        title: None,
        tip: tip.to_owned(),
        pinned,
        ..TreeRowAction::default()
    }
}

/// Добавления вида сверх строк модели.
#[derive(Clone, Copy, Debug, Default)]
pub struct Extras<'a> {
    /// Оставленный запрос фильтра: плашка со сбросом первой строкой дерева (`.nav-filter`
    /// прототипа). Курсор её пропускает.
    pub query: Option<&'a str>,
    /// Проекции, по причинам которых строки проектов получают отметки внимания.
    pub projections: Option<&'a Projections>,
    /// Проект, имя которого правится: его строка показывает поле имени (`.tree-edit`).
    pub renaming: Option<&'a str>,
}

fn query_node(query: &str) -> TreeNode {
    TreeNode::leaf(QUERY_ID, query).with_look(TreeLook {
        kind: TreeRowKind::Query,
        actions: vec![icon_action(ACTION_CLEAR, "close", CLEAR_TIP, true)],
        ..TreeLook::default()
    })
}

fn flag_list(flags: Flags) -> Vec<TreeFlag> {
    [
        flags.waiting.then_some(TreeFlag::Waiting),
        flags.failed.then_some(TreeFlag::Failed),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Узел строки с отметками `flags`; `renaming` — строка проекта показывает поле имени. Обзор и
/// крошки строят строки проекта и областей тем же узлом, что и дерево.
#[must_use]
pub fn row_node(row: &Row, flags: Flags, renaming: bool) -> TreeNode {
    let id = node_id(row);
    match face(row) {
        Face::Section {
            title,
            sub,
            actions,
        } => TreeNode::leaf(&id, title).with_look(TreeLook {
            kind: TreeRowKind::Section,
            sub,
            actions: match actions {
                SectionActions::None => Vec::new(),
                SectionActions::Add => vec![icon_action(ACTION_ADD, "plus", ADD_TIP, true)],
                SectionActions::Sessions => vec![
                    icon_action(ACTION_AGENT, "agent", "Новый агент", false),
                    icon_action(ACTION_TERMINAL, "term", "Новый терминал", false),
                ],
            },
            ..TreeLook::default()
        }),
        Face::Tree {
            chevron,
            icon,
            title,
            trail,
            quick,
            more,
            selected,
            ..
        } => {
            let mut actions = Vec::new();
            if let Some(quick) = quick {
                actions.push(icon_action(ACTION_QUICK, quick.icon, quick.tip, false));
            }
            if more {
                actions.push(icon_action(ACTION_MORE, "more", MORE_TIP, false));
            }
            TreeNode::leaf(&id, &title).with_look(TreeLook {
                kind: TreeRowKind::Item,
                icon: Some(icon.to_owned()),
                trail: trail.map(str::to_owned),
                flags: flag_list(flags),
                actions,
                current: selected,
                chevron: chevron.is_some(),
                edit: renaming.then(|| RENAME_LABEL.to_owned()),
                ..TreeLook::default()
            })
        }
        Face::Note { text, actions } => TreeNode::leaf(&id, &text).with_look(TreeLook {
            kind: TreeRowKind::Note,
            // Кнопку «Добавить» несёт только пустой список (`case 'empty'` прототипа).
            empty: actions
                .iter()
                .any(|action| matches!(action, NoteAction::Add { .. })),
            actions: actions
                .into_iter()
                .map(|action| {
                    let (id, title, key, link) = match action {
                        NoteAction::Add { title } => {
                            (ACTION_ADD, title.to_owned(), Some(ADD_KEY), false)
                        }
                        NoteAction::Catalog { title } => (ACTION_CATALOG, title, None, true),
                    };
                    TreeRowAction {
                        id: id.to_owned(),
                        icon: None,
                        title: Some(title.clone()),
                        tip: title,
                        pinned: true,
                        key: key.map(str::to_owned),
                        link,
                    }
                })
                .collect(),
            ..TreeLook::default()
        }),
    }
}

/// Состояние дерева по строкам. `cursor` — строка курсора: без неё и без её строки выбора нет.
/// `previous` — прошлое состояние того же дерева: при тех же узлах его корни переиспользуются, и
/// разница `TreeList` не перезагружает дерево и не прокручивает его к выбору.
#[must_use]
pub fn outline(
    rows: &[Row],
    cursor: Option<&RowKey>,
    previous: Option<&TreeListState>,
) -> TreeListState {
    outline_with(rows, cursor, previous, Extras::default())
}

/// То же с добавлениями вида `extras`: плашкой оставленного запроса и отметками внимания.
#[must_use]
pub fn outline_with(
    rows: &[Row],
    cursor: Option<&RowKey>,
    previous: Option<&TreeListState>,
    extras: Extras<'_>,
) -> TreeListState {
    let mut roots: Vec<TreeNode> = extras.query.map(query_node).into_iter().collect();
    let mut expanded: Vec<String> = Vec::new();
    for row in rows {
        let marks = extras
            .projections
            .map_or_else(Flags::default, |projections| flags(row, projections));
        let renaming =
            matches!(row, Row::Project { id, .. } if extras.renaming == Some(id.as_str()));
        let next = row_node(row, marks, renaming);
        match row {
            Row::Workbench { .. } => match roots.last_mut().filter(|last| last.look.chevron) {
                Some(parent) => {
                    if parent.children.is_empty() && !expanded.contains(&parent.id) {
                        expanded.push(parent.id.clone());
                    }
                    parent.children.push(next);
                }
                None => roots.push(next),
            },
            Row::Project { expanded: open, .. } => {
                if *open {
                    expanded.push(next.id.clone());
                }
                roots.push(next);
            }
            Row::Section(_) | Row::Empty { .. } | Row::NoHits | Row::Cap { .. } => {
                roots.push(next);
            }
        }
    }
    let selected = cursor
        .filter(|key| rows.iter().any(|row| row.key().as_ref() == Some(*key)))
        .map(key_id);
    let roots: Rc<[TreeNode]> = match previous {
        Some(previous) if *previous.roots == roots[..] => Rc::clone(&previous.roots),
        _ => Rc::from(roots),
    };
    TreeListState {
        label: LABEL.to_owned(),
        roots,
        expanded: expanded.into_iter().collect(),
        selected,
    }
}

#[cfg(test)]
mod tests {
    use shellio_appkit::{TreeOp, check_tree_list, tree_list_diff};
    use shellio_plugin_api::{ProjectNode, Projections, RouteView, WorkbenchNode};

    use super::*;
    use crate::tree::{Hits, ListState, Mark};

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

    fn world(projects: Vec<ProjectNode>, route: Option<(&str, &str)>) -> Projections {
        Projections {
            workspace: "w".into(),
            route: route.map(|(project, workbench)| RouteView::Workbench {
                project: project.into(),
                workbench: workbench.into(),
            }),
            projects,
            catalog: 5,
            ..Projections::default()
        }
    }

    /// Дерево и строки навигатора совпадают по составу, порядку, уровню, раскрытию и выбору.
    fn same(rows: &[Row], cursor: Option<&RowKey>) -> TreeListState {
        let state = outline(rows, cursor, None);
        assert_eq!(check_tree_list(&state), Ok(()), "{rows:?}");
        let shown = state.rows();
        assert_eq!(
            shown.iter().map(|row| row.id.clone()).collect::<Vec<_>>(),
            rows.iter().map(node_id).collect::<Vec<_>>()
        );
        for (shown, row) in shown.iter().zip(rows) {
            assert_eq!(shown.selectable, row.key().is_some(), "{row:?}");
            assert_eq!(node_key(&shown.id), row.key(), "{row:?}");
            match (row, face(row)) {
                (Row::Project { expanded, .. }, Face::Tree { level, .. }) => {
                    assert!(shown.expandable, "{row:?}");
                    assert_eq!(shown.expanded, *expanded, "{row:?}");
                    assert_eq!(shown.level + 1, usize::from(level), "{row:?}");
                }
                (_, Face::Tree { level, .. }) => {
                    assert!(!shown.expandable, "{row:?}");
                    assert_eq!(shown.level + 1, usize::from(level), "{row:?}");
                }
                _ => assert_eq!((shown.level, shown.expandable), (0, false), "{row:?}"),
            }
        }
        state
    }

    fn listed(
        projections: &Projections,
        hits: Option<&Hits>,
        filter: &str,
    ) -> (Vec<Row>, ListState) {
        let mut state = ListState::default();
        state.sync(projections);
        state.set_filter(filter);
        let rows = state.rows(projections, hits);
        state.resolve(&rows);
        (rows, state)
    }

    #[test]
    fn tree_repeats_the_rows_of_the_list() {
        let world = world(
            vec![
                project("a", Some(0), &["a1"]),
                project("b", Some(1), &["b1", "b2"]),
                project("c", Some(2), &[]),
                project("d", None, &["d1"]),
            ],
            Some(("b", "b1")),
        );
        let (rows, list) = listed(&world, None, "");
        let state = same(&rows, list.cursor());
        assert_eq!(state.selected.as_deref(), Some("w:b1"));
        assert_eq!(state.expanded.iter().collect::<Vec<_>>(), ["p:b"]);
        assert_eq!(state.label, LABEL);
        let current = state.roots.iter().find(|node| node.id == "p:b").unwrap();
        assert!(current.children[0].look.current && !current.children[1].look.current);
    }

    #[test]
    fn current_project_outside_the_list_and_empty_lists_are_trees_too() {
        let hidden = world(
            vec![project("a", None, &["a1"]), project("b", None, &[])],
            Some(("a", "a1")),
        );
        let (rows, list) = listed(&hidden, None, "");
        let state = same(&rows, list.cursor());
        let outside = state.roots.iter().find(|node| node.id == "p:a").unwrap();
        assert_eq!(outside.look.trail.as_deref(), Some("Вне списка"));

        let no_list = world(vec![project("a", None, &[])], None);
        let (rows, list) = listed(&no_list, None, "");
        let state = same(&rows, list.cursor());
        assert_eq!(state.selected, None);
        let note = state
            .roots
            .iter()
            .find(|node| node.id == "n:empty")
            .unwrap();
        assert_eq!(note.look.kind, TreeRowKind::Note);
        assert!(note.look.empty, "пустой список получает ключ сверки");
        assert_eq!(
            note.look.actions[0].title.as_deref(),
            Some("Выбрать проекты")
        );

        let (rows, list) = listed(&world(Vec::new(), None), None, "");
        same(&rows, list.cursor());
    }

    #[test]
    fn empty_workspace_note_carries_the_button_and_the_link_of_removed_projects() {
        let rows = |removed: u32| {
            vec![
                Row::Section(Section::Projects { counter: None }),
                Row::Empty {
                    registered: false,
                    removed,
                },
            ]
        };
        let bare = same(&rows(0), None);
        let titles = |state: &TreeListState| -> Vec<(String, Option<String>)> {
            let note = state
                .roots
                .iter()
                .find(|node| node.id == "n:empty")
                .unwrap();
            note.look
                .actions
                .iter()
                .map(|action| (action.id.clone(), action.title.clone()))
                .collect()
        };
        // Кнопка выбора — малая кнопка с клавишей `a`, ссылка на каталог — `.lnk` без клавиши.
        let dress = |state: &TreeListState| -> Vec<(Option<String>, bool)> {
            let note = state
                .roots
                .iter()
                .find(|node| node.id == "n:empty")
                .unwrap();
            note.look
                .actions
                .iter()
                .map(|action| (action.key.clone(), action.link))
                .collect()
        };
        assert_eq!(
            titles(&bare),
            [(ACTION_ADD.to_owned(), Some("Добавить проект".to_owned()))]
        );

        let linked = outline(&rows(2), None, Some(&bare));
        assert_eq!(check_tree_list(&linked), Ok(()));
        assert_eq!(
            titles(&linked),
            [
                (ACTION_ADD.to_owned(), Some("Добавить проект".to_owned())),
                (
                    ACTION_CATALOG.to_owned(),
                    Some("Убранные в каталоге · 2".to_owned())
                ),
            ]
        );
        assert_eq!(
            dress(&linked),
            [(Some("a".to_owned()), false), (None, true)]
        );
        // Число входит в узел: с новым числом корни другие, и дерево строку перерисует.
        assert!(!Rc::ptr_eq(&bare.roots, &linked.roots));
        let again = outline(&rows(2), None, Some(&linked));
        assert!(Rc::ptr_eq(&linked.roots, &again.roots));
        assert_ne!(outline(&rows(3), None, Some(&linked)).roots, linked.roots);
    }

    #[test]
    fn only_the_empty_list_note_is_keyed_as_empty() {
        let state = same(
            &[
                Row::Empty {
                    registered: false,
                    removed: 1,
                },
                Row::NoHits,
                Row::Cap { total: 300 },
            ],
            None,
        );
        let empty: Vec<(String, bool)> = state
            .roots
            .iter()
            .map(|node| (node.id.clone(), node.look.empty))
            .collect();
        assert_eq!(empty.iter().filter(|(_, empty)| *empty).count(), 1);
        assert!(empty.iter().any(|(id, empty)| id == "n:empty" && *empty));
    }

    #[test]
    fn removed_current_project_keeps_its_workbenches() {
        let rows = vec![
            Row::Section(Section::Projects {
                counter: Some((1, 1)),
            }),
            Row::Project {
                id: "a".into(),
                title: "A".into(),
                listed: true,
                mark: None,
                expanded: false,
                current: false,
            },
            Row::Project {
                id: "gone".into(),
                title: "GONE".into(),
                listed: false,
                mark: Some(Mark::Removed),
                expanded: true,
                current: true,
            },
            Row::Workbench {
                id: "g1".into(),
                title: "main".into(),
                project: "gone".into(),
                current: true,
            },
            Row::Section(Section::Sessions {
                workbench: "main".into(),
            }),
        ];
        let state = same(&rows, Some(&RowKey::Project("gone".into())));
        let gone = state.roots.iter().find(|node| node.id == "p:gone").unwrap();
        assert_eq!(gone.look.trail.as_deref(), Some("Убран"));
        assert_eq!(gone.look.actions[0].tip, "Вернуть проект (u)");
        let sessions = state.roots.last().unwrap();
        assert_eq!(sessions.look.sub.as_deref(), Some("main"));
        assert_eq!(sessions.look.actions.len(), 2);
    }

    #[test]
    fn filter_keeps_the_chevron_of_an_expanded_project_without_children() {
        let world = world(
            vec![
                project("a", Some(0), &["a1"]),
                project("b", Some(1), &["b1"]),
                project("c", None, &[]),
            ],
            Some(("a", "a1")),
        );
        let hits = Hits {
            query: "x".into(),
            revision: 5,
            listed: vec!["a".into(), "b".into()],
            outside: vec!["c".into()],
            outside_total: 1,
        };
        let (rows, list) = listed(&world, Some(&hits), "x");
        let state = same(&rows, list.cursor());
        assert!(state.expanded.contains("p:a"));
        let open = state.roots.iter().find(|node| node.id == "p:a").unwrap();
        assert!(open.children.is_empty() && open.look.chevron);

        let (rows, list) = listed(&world, None, "x");
        same(&rows, list.cursor());
    }

    #[test]
    fn same_rows_reuse_the_roots_and_a_moved_mark_is_one_text_op() {
        let world = world(
            vec![project("a", Some(0), &["a1", "a2"])],
            Some(("a", "a1")),
        );
        let (rows, list) = listed(&world, None, "");
        let first = outline(&rows, list.cursor(), None);
        let second = outline(&rows, list.cursor(), Some(&first));
        assert!(Rc::ptr_eq(&first.roots, &second.roots));
        assert_eq!(tree_list_diff(Some(&first), &second), Vec::new());

        let moved = Projections {
            route: Some(RouteView::Workbench {
                project: "a".into(),
                workbench: "a2".into(),
            }),
            ..world
        };
        let rows = list.rows(&moved, None);
        let third = outline(&rows, list.cursor(), Some(&second));
        let ops = tree_list_diff(Some(&second), &third);
        // Отметка области маршрута перешла, подпись «Сессий» сменилась: узлы те же.
        assert_eq!(
            ops[0],
            TreeOp::Text(vec![
                "w:a1".to_owned(),
                "w:a2".to_owned(),
                "s:sessions".to_owned()
            ])
        );
        assert!(!ops.iter().any(|op| matches!(op, TreeOp::Reload(_))));
        assert!(
            !ops.iter()
                .any(|op| matches!(op, TreeOp::Select { reveal: true, .. })),
            "правка оформления дерево не прокручивает"
        );
    }
}
