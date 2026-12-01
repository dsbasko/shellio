//! Вид тела по зоне (ADR-0024, «Левая колонка»; ADR-0025, «Навигатор»): боковые зоны показывают
//! дерево, центр — обзор открытого проекта, нижняя зона — крошки и области проекта. Обзор и крошки
//! собираются здесь без AppKit как состояние того же `TreeList`, что и дерево, и строки с ключом,
//! по которым ходит курсор. Тексты и состав — эталон `prototype/js/plugins/navigator.js`
//! (`overview`, `strip`).

use std::rc::Rc;

use shellio_appkit::{
    BarButton, BarItem, ButtonKind, CrumbBarState, OverviewColumn, OverviewGlyph, OverviewPart,
    OverviewRow, OverviewState, OverviewTone, TreeFlag, TreeListState, TreeLook, TreeNode,
    TreeRowAction, TreeRowKind,
};
use shellio_plugin_api::{CauseKindView, ProjectNode, Projections, RouteView};

use crate::face::Flags;
use crate::model::{BAR, FULL};
use crate::outline::{ACTION_ADD, RENAME_LABEL, node_id, row_node};
use crate::tree::{Mark, Row, RowKey};

/// Вид тела.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pane {
    /// Дерево проектов: боковые зоны.
    #[default]
    Tree,
    /// Обзор открытого проекта: центр. Без открытого проекта — дерево.
    Overview,
    /// Крошки и области проекта: нижняя зона.
    Strip,
}

impl Pane {
    /// Вид по варианту представления модели.
    #[must_use]
    pub fn of(variant: &str) -> Self {
        match variant {
            FULL => Self::Overview,
            BAR => Self::Strip,
            _ => Self::Tree,
        }
    }
}

/// Действие кнопки «Вернуть» у крошек убранного проекта.
pub const ACTION_RESTORE: &str = "restore";
/// Кнопка «+» новой рабочей области у крошек.
pub const ACTION_NEW: &str = "new";

/// Id узлов обзора и крошек без записи.
pub const SUB_ID: &str = "o:sub";
pub const ATTENTION_ID: &str = "o:attention";
pub const CALM_ID: &str = "o:calm";
pub const WORKBENCHES_ID: &str = "o:workbenches";
pub const REPOS_ID: &str = "o:repos";
pub const AGENTS_ID: &str = "o:agents";
pub const CRUMBS_ID: &str = "o:crumbs";
const CAUSE: &str = "o:cause:";

/// AX-имена деревьев обзора и крошек.
pub const OVERVIEW_LABEL: &str = "Обзор проекта";
pub const STRIP_LABEL: &str = "Крошки";

/// Значок строки области в обзоре: `grid`, как у `wbRow` обзора прототипа.
const ICON_OVERVIEW_WORKBENCH: &str = "grid";
/// Ширина правой колонки обзора: «Репозитории» и «Агенты» (`{ w: '300px' }`).
const OVERVIEW_SIDE: f64 = 300.0;

/// Число со словом в нужной форме (`S.fmt.plural` прототипа).
#[must_use]
pub fn plural(n: usize, one: &str, few: &str, many: &str) -> String {
    let tens = n % 100;
    let units = n % 10;
    let word = if (11..20).contains(&tens) {
        many
    } else if units == 1 {
        one
    } else if (2..=4).contains(&units) {
        few
    } else {
        many
    };
    format!("{n} {word}")
}

/// Название воркспейса проекций.
#[must_use]
pub fn workspace_title(projections: &Projections) -> &str {
    projections
        .workspaces
        .iter()
        .find(|workspace| workspace.id == projections.workspace)
        .map_or("", |workspace| workspace.title.as_str())
}

/// Строка под названием проекта: воркспейс, число репозиториев (корней) и рабочих областей.
#[must_use]
pub fn subtitle(projections: &Projections, project: &ProjectNode) -> String {
    format!(
        "{}, {}, {}",
        workspace_title(projections),
        plural(
            project.roots.len(),
            "репозиторий",
            "репозитория",
            "репозиториев"
        ),
        plural(
            project.workbenches.len(),
            "рабочая область",
            "рабочие области",
            "рабочих областей"
        )
    )
}

/// Убран ли открытый проект.
fn removed(projections: &Projections, project: &ProjectNode) -> bool {
    projections
        .removed_current
        .as_ref()
        .is_some_and(|gone| gone.id == project.id)
}

/// Крошки: воркспейс, открытый проект и область. Без открытого проекта — только воркспейс.
#[must_use]
pub fn crumbs(projections: &Projections) -> Vec<String> {
    let mut crumbs = vec![workspace_title(projections).to_owned()];
    if let (Some(project), Some(RouteView::Workbench { workbench, .. })) =
        (projections.current(), projections.route.as_ref())
    {
        crumbs.push(project.title.clone());
        if let Some(open) = project.workbenches.iter().find(|w| w.id == *workbench) {
            crumbs.push(open.title.clone());
        }
    }
    crumbs
}

/// Обзор или крошки: состояние дерева и строки с ключом в порядке показа.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sight {
    pub state: TreeListState,
    pub rows: Vec<Row>,
}

impl Sight {
    /// Строка с ключом по id узла.
    #[must_use]
    pub fn row(&self, key: &RowKey) -> Option<&Row> {
        self.rows.iter().find(|row| row.key().as_ref() == Some(key))
    }

    /// Строка открытого проекта: первая строка обзора.
    #[must_use]
    pub fn header(&self) -> Option<&Row> {
        self.rows
            .first()
            .filter(|row| matches!(row, Row::Project { .. }))
    }
}

fn section(id: &str, title: &str, sub: Option<String>) -> TreeNode {
    TreeNode::leaf(id, title).with_look(TreeLook {
        kind: TreeRowKind::Section,
        sub,
        ..TreeLook::default()
    })
}

fn note(id: &str, text: &str, actions: Vec<TreeRowAction>) -> TreeNode {
    TreeNode::leaf(id, text).with_look(TreeLook {
        kind: TreeRowKind::Note,
        actions,
        ..TreeLook::default()
    })
}

fn titled(id: &str, title: &str, tip: &str) -> TreeRowAction {
    TreeRowAction {
        id: id.to_owned(),
        icon: None,
        title: Some(title.to_owned()),
        tip: tip.to_owned(),
        pinned: true,
        ..TreeRowAction::default()
    }
}

/// Строка открытого проекта: та же строка, что в дереве, но без треугольника — области проекта
/// идут своим разделом.
fn project_row(projections: &Projections, project: &ProjectNode) -> Row {
    let mark = if removed(projections, project) {
        Some(Mark::Removed)
    } else if project.list_position.is_none() {
        Some(Mark::Unlisted)
    } else {
        None
    };
    Row::Project {
        id: project.id.clone(),
        title: project.title.clone(),
        listed: project.list_position.is_some(),
        mark,
        expanded: false,
        current: true,
    }
}

fn workbench_rows(projections: &Projections, project: &ProjectNode) -> Vec<Row> {
    let route = match &projections.route {
        Some(RouteView::Workbench { workbench, .. }) => Some(workbench.as_str()),
        Some(RouteView::Home) | None => None,
    };
    project
        .workbenches
        .iter()
        .map(|workbench| Row::Workbench {
            id: workbench.id.clone(),
            title: workbench.title.clone(),
            project: project.id.clone(),
            current: route == Some(workbench.id.as_str()),
        })
        .collect()
}

/// Корни берутся из прошлого состояния, если узлы те же: `TreeList` тогда не перезагружает дерево.
fn finish(
    label: &str,
    roots: Vec<TreeNode>,
    rows: Vec<Row>,
    cursor: Option<&RowKey>,
    previous: Option<&TreeListState>,
) -> Sight {
    let selected = cursor
        .and_then(|key| rows.iter().find(|row| row.key().as_ref() == Some(key)))
        .map(|row| row_node(row, Flags::default(), false).id);
    let roots: Rc<[TreeNode]> = match previous {
        Some(previous) if *previous.roots == roots[..] => Rc::clone(&previous.roots),
        _ => Rc::from(roots),
    };
    Sight {
        state: TreeListState {
            label: label.to_owned(),
            roots,
            expanded: std::collections::BTreeSet::new(),
            selected,
        },
        rows,
    }
}

/// Обзор открытого проекта (`overview` прототипа): строка проекта с его действиями, строка
/// воркспейса и чисел, «Требует внимания» с причинами внимания проекта или «Всё спокойно.»,
/// «Рабочие области» строками областей. «Репозитории» и «Агенты» источников в P1.7 не имеют и
/// пусты. Без открытого проекта обзора нет: центр показывает дерево. `renaming` — проект, имя
/// которого правится: строка проекта показывает поле имени.
#[must_use]
pub fn overview(
    projections: &Projections,
    cursor: Option<&RowKey>,
    renaming: Option<&str>,
    previous: Option<&TreeListState>,
) -> Option<Sight> {
    let project = projections.current()?;
    let header = project_row(projections, project);
    let mut head = row_node(
        &header,
        Flags::default(),
        renaming == Some(project.id.as_str()),
    );
    head.look.chevron = false;
    // «Вернуть» убранного проекта видна всегда, как кнопка рядом с названием в прототипе.
    if removed(projections, project)
        && let Some(restore) = head
            .look
            .actions
            .iter_mut()
            .find(|action| action.icon.as_deref() == Some("undo"))
    {
        restore.pinned = true;
    }
    let mut roots = vec![
        head,
        note(SUB_ID, &subtitle(projections, project), Vec::new()),
    ];

    let attention: Vec<_> = projections
        .causes
        .iter()
        .filter(|cause| cause.project == project.id && cause.kind.is_attention())
        .collect();
    roots.push(section(
        ATTENTION_ID,
        "Требует внимания",
        (!attention.is_empty()).then(|| attention.len().to_string()),
    ));
    if attention.is_empty() {
        roots.push(note(CALM_ID, "Всё спокойно.", Vec::new()));
    }
    for cause in attention {
        let flag = match cause.kind {
            CauseKindView::AgentWaiting => TreeFlag::Waiting,
            CauseKindView::RunFailed
            | CauseKindView::Assignment
            | CauseKindView::ExternalWrite
            | CauseKindView::LiveSession => TreeFlag::Failed,
        };
        roots.push(
            TreeNode::leaf(&format!("{CAUSE}{}", cause.id), &cause.title).with_look(TreeLook {
                kind: TreeRowKind::Item,
                flags: vec![flag],
                ..TreeLook::default()
            }),
        );
    }

    roots.push(section(WORKBENCHES_ID, "Рабочие области", None));
    let workbenches = workbench_rows(projections, project);
    for row in &workbenches {
        let mut node = row_node(row, Flags::default(), false);
        node.look.icon = Some(ICON_OVERVIEW_WORKBENCH.to_owned());
        roots.push(node);
    }
    roots.push(section(REPOS_ID, "Репозитории", None));
    roots.push(section(AGENTS_ID, "Агенты", None));

    let rows = std::iter::once(header).chain(workbenches).collect();
    Some(finish(OVERVIEW_LABEL, roots, rows, cursor, previous))
}

/// Кнопка «Вернуть» убранного проекта маршрута (`goneMark` прототипа).
fn restore_button() -> BarButton {
    BarButton {
        id: ACTION_RESTORE.to_owned(),
        title: "Вернуть".to_owned(),
        icon: None,
        kind: ButtonKind::Plain,
        keys: vec!["u".to_owned()],
        tip: "Вернуть проект (u)".to_owned(),
    }
}

fn overview_section(title: &str, count: Option<String>) -> OverviewPart {
    OverviewPart::Section {
        title: title.to_owned(),
        count,
    }
}

/// Состояние обзора открытого проекта (`overview` прототипа, `navigator.js:149`): название с
/// плашкой «Убран» и «Вернуть» убранного проекта, строка воркспейса и чисел, слева «Требует
/// внимания» с причинами внимания проекта или «Всё спокойно.» и «Рабочие области» строками
/// областей, справа колонкой 300 «Репозитории» и «Агенты» — в P1.7 без источников и пустые.
/// Подписи (ветка области) и сводки справа источника в P1.7 нет. `selected` — id узла под
/// курсором тела, `renaming` — строка названия показывает поле имени. Без открытого проекта
/// обзора нет.
#[must_use]
pub fn panorama(
    projections: &Projections,
    selected: Option<&str>,
    renaming: bool,
) -> Option<OverviewState> {
    let project = projections.current()?;
    let gone = removed(projections, project);
    let attention: Vec<_> = projections
        .causes
        .iter()
        .filter(|cause| cause.project == project.id && cause.kind.is_attention())
        .collect();
    let mut left = vec![overview_section(
        "Требует внимания",
        (!attention.is_empty()).then(|| attention.len().to_string()),
    )];
    if attention.is_empty() {
        left.push(OverviewPart::Note {
            text: "Всё спокойно.".to_owned(),
        });
    }
    for cause in attention {
        let tone = match cause.kind {
            CauseKindView::AgentWaiting => OverviewTone::Wait,
            CauseKindView::RunFailed
            | CauseKindView::Assignment
            | CauseKindView::ExternalWrite
            | CauseKindView::LiveSession => OverviewTone::Error,
        };
        left.push(OverviewPart::Row(OverviewRow {
            id: format!("{CAUSE}{}", cause.id),
            glyph: OverviewGlyph::Status(tone),
            title: cause.title.clone(),
            sub: None,
            trail: None,
        }));
    }
    left.push(overview_section("Рабочие области", None));
    for row in workbench_rows(projections, project) {
        if let Row::Workbench { title, .. } = &row {
            left.push(OverviewPart::Row(OverviewRow {
                id: node_id(&row),
                glyph: OverviewGlyph::Icon(ICON_OVERVIEW_WORKBENCH.to_owned()),
                title: title.clone(),
                sub: None,
                // Место сводки области (`wbSummary` прототипа) есть всегда; в P1.7 сводка пуста.
                trail: Some(String::new()),
            }));
        }
    }
    let right = vec![
        overview_section("Репозитории", None),
        overview_section("Агенты", None),
    ];
    Some(OverviewState {
        label: OVERVIEW_LABEL.to_owned(),
        head: node_id(&project_row(projections, project)),
        title: project.title.clone(),
        chip: gone.then(|| "Убран".to_owned()),
        button: gone.then(restore_button),
        sub: subtitle(projections, project),
        columns: vec![
            OverviewColumn {
                width: None,
                parts: left,
            },
            OverviewColumn {
                width: Some(OVERVIEW_SIDE),
                parts: right,
            },
        ],
        selected: selected.map(str::to_owned),
        edit: (renaming && !gone).then(|| RENAME_LABEL.to_owned()),
    })
}

/// Крошки и области (`strip` прототипа): строка крошек «воркспейс / проект / область» с пометкой
/// «Убран» и кнопкой «Вернуть» убранного проекта, под ней области проекта. Без открытого проекта —
/// крошка воркспейса и «Выбрать проекты».
#[must_use]
pub fn strip(
    projections: &Projections,
    cursor: Option<&RowKey>,
    previous: Option<&TreeListState>,
) -> Sight {
    let mut text = crumbs(projections).join(" / ");
    let Some(project) = projections.current() else {
        let add = titled(
            ACTION_ADD,
            "Выбрать проекты",
            "Выбрать проекты для списка (a)",
        );
        return finish(
            STRIP_LABEL,
            vec![note(CRUMBS_ID, &text, vec![add])],
            Vec::new(),
            cursor,
            previous,
        );
    };
    let mut actions = Vec::new();
    if removed(projections, project) {
        text.push_str(" · Убран");
        actions.push(titled(ACTION_RESTORE, "Вернуть", "Вернуть проект (u)"));
    }
    let mut roots = vec![note(CRUMBS_ID, &text, actions)];
    let rows = workbench_rows(projections, project);
    roots.extend(
        rows.iter()
            .map(|row| row_node(row, Flags::default(), false)),
    );
    finish(STRIP_LABEL, roots, rows, cursor, previous)
}

fn bar_button(id: &str, title: &str, kind: ButtonKind, key: Option<&str>, tip: &str) -> BarItem {
    BarItem::Button(BarButton {
        id: id.to_owned(),
        title: title.to_owned(),
        icon: None,
        kind,
        keys: key.map(|key| vec![key.to_owned()]).unwrap_or_default(),
        tip: tip.to_owned(),
    })
}

/// Строка крошек нижней зоны (`strip` прототипа, `navigator.js:174`): крошки «воркспейс / проект /
/// область», у убранного проекта плашка «Убран» и «Вернуть», за растяжкой кнопки областей проекта
/// (область маршрута — главная) и «+» новой области; части переносятся по ширине. Без открытого
/// проекта — крошка воркспейса и «Выбрать проекты» в одну строку. `selected` — id кнопки под
/// курсором тела.
#[must_use]
pub fn bar(projections: &Projections, selected: Option<&str>) -> CrumbBarState {
    let crumbs = crumbs(projections);
    let Some(project) = projections.current() else {
        return CrumbBarState {
            label: STRIP_LABEL.to_owned(),
            crumbs,
            items: vec![
                BarItem::Grow,
                bar_button(
                    ACTION_ADD,
                    "Выбрать проекты",
                    ButtonKind::Plain,
                    Some("a"),
                    "Выбрать проекты для списка (a)",
                ),
            ],
            wrap: false,
            selected: None,
        };
    };
    let mut items = Vec::new();
    if removed(projections, project) {
        items.push(BarItem::Chip {
            text: "Убран".to_owned(),
        });
        items.push(BarItem::Button(restore_button()));
    }
    items.push(BarItem::Grow);
    for row in workbench_rows(projections, project) {
        if let Row::Workbench { title, current, .. } = &row {
            let kind = if *current {
                ButtonKind::Primary
            } else {
                ButtonKind::Plain
            };
            items.push(bar_button(&node_id(&row), title, kind, None, title));
        }
    }
    items.push(BarItem::Button(BarButton {
        id: ACTION_NEW.to_owned(),
        title: String::new(),
        icon: Some("plus".to_owned()),
        kind: ButtonKind::Flat,
        keys: Vec::new(),
        tip: "Новая рабочая область".to_owned(),
    }));
    CrumbBarState {
        label: STRIP_LABEL.to_owned(),
        crumbs,
        items,
        wrap: true,
        selected: selected.map(str::to_owned),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use shellio_appkit::check_tree_list;
    use shellio_plugin_api::{CauseView, WorkbenchNode, WorkspaceBrief};

    use super::*;
    use crate::model::SIDE;

    fn project(id: &str, position: Option<u32>, workbenches: &[&str], roots: usize) -> ProjectNode {
        ProjectNode {
            id: id.to_owned(),
            title: format!("{id}-title"),
            list_position: position,
            last_opened_at: None,
            roots: (0..roots)
                .map(|n| PathBuf::from(format!("/src/{id}/{n}")))
                .collect(),
            workbenches: workbenches
                .iter()
                .map(|w| WorkbenchNode {
                    id: (*w).to_owned(),
                    title: format!("ветка {w}"),
                })
                .collect(),
        }
    }

    fn world(route: Option<(&str, &str)>) -> Projections {
        Projections {
            workspace: "ws1".into(),
            route: route.map(|(project, workbench)| RouteView::Workbench {
                project: project.into(),
                workbench: workbench.into(),
            }),
            projects: vec![
                project("a", Some(0), &["a1", "a2"], 1),
                project("b", None, &["b1"], 3),
            ],
            workspaces: vec![WorkspaceBrief {
                id: "ws1".into(),
                title: "Работа".into(),
                number: Some(1),
                projects: 2,
                attention: 0,
                active: true,
            }],
            ..Projections::default()
        }
    }

    fn texts(state: &TreeListState) -> Vec<(String, String)> {
        state
            .roots
            .iter()
            .map(|node| (node.id.clone(), node.text.clone()))
            .collect()
    }

    #[test]
    fn variants_choose_the_pane() {
        assert_eq!(Pane::of(SIDE), Pane::Tree);
        assert_eq!(Pane::of(FULL), Pane::Overview);
        assert_eq!(Pane::of(BAR), Pane::Strip);
        assert_eq!(Pane::of("other"), Pane::Tree);
    }

    #[test]
    fn plural_follows_the_prototype() {
        let words = |n| plural(n, "область", "области", "областей");
        assert_eq!(words(1), "1 область");
        assert_eq!(words(2), "2 области");
        assert_eq!(words(4), "4 области");
        assert_eq!(words(5), "5 областей");
        assert_eq!(words(0), "0 областей");
        assert_eq!(words(11), "11 областей");
        assert_eq!(words(14), "14 областей");
        assert_eq!(words(21), "21 область");
        assert_eq!(words(112), "112 областей");
    }

    #[test]
    fn overview_shows_the_open_project_and_empty_sections_without_sources() {
        let projections = world(Some(("a", "a2")));
        let sight = overview(&projections, None, None, None).unwrap();
        assert_eq!(check_tree_list(&sight.state), Ok(()));
        assert_eq!(
            texts(&sight.state),
            [
                ("p:a", "a-title"),
                (SUB_ID, "Работа, 1 репозиторий, 2 рабочие области"),
                (ATTENTION_ID, "Требует внимания"),
                (CALM_ID, "Всё спокойно."),
                (WORKBENCHES_ID, "Рабочие области"),
                ("w:a1", "ветка a1"),
                ("w:a2", "ветка a2"),
                (REPOS_ID, "Репозитории"),
                (AGENTS_ID, "Агенты"),
            ]
            .map(|(id, text)| (id.to_owned(), text.to_owned()))
        );
        let head = &sight.state.roots[0];
        assert!(!head.look.chevron, "области идут своим разделом");
        assert_eq!(head.look.trail, None);
        // Область маршрута выделена, значок области обзора — `grid`.
        let open = &sight.state.roots[6];
        assert!(open.look.current);
        assert_eq!(open.look.icon.as_deref(), Some("grid"));
        assert!(!sight.state.roots[5].look.current);
        // Курсор ходит по проекту и его областям.
        let keys: Vec<_> = sight.rows.iter().filter_map(Row::key).collect();
        assert_eq!(
            keys,
            [
                RowKey::Project("a".into()),
                RowKey::Workbench("a1".into()),
                RowKey::Workbench("a2".into())
            ]
        );
        let cursor = RowKey::Workbench("a2".into());
        let sight = overview(&projections, Some(&cursor), None, Some(&sight.state)).unwrap();
        assert_eq!(sight.state.selected.as_deref(), Some("w:a2"));
    }

    #[test]
    fn overview_lists_attention_causes_of_the_open_project_only() {
        let mut projections = world(Some(("b", "b1")));
        let cause = |id: &str, project: &str, kind| CauseView {
            id: id.into(),
            kind,
            project: project.into(),
            title: format!("причина {id}"),
            related: Vec::new(),
        };
        projections.causes = vec![
            cause("c1", "b", CauseKindView::AgentWaiting),
            cause("c2", "b", CauseKindView::RunFailed),
            // Препятствия и причины другого проекта внимания обзора не дают.
            cause("c3", "b", CauseKindView::Assignment),
            cause("c4", "a", CauseKindView::RunFailed),
        ];
        let sight = overview(&projections, None, None, None).unwrap();
        let roots = &sight.state.roots;
        assert_eq!(roots[1].text, "Работа, 3 репозитория, 1 рабочая область");
        assert_eq!(roots[2].look.sub.as_deref(), Some("2"));
        assert_eq!(
            texts(&sight.state)[3..5],
            [
                ("o:cause:c1".to_owned(), "причина c1".to_owned()),
                ("o:cause:c2".to_owned(), "причина c2".to_owned())
            ]
        );
        assert_eq!(roots[3].look.flags, [TreeFlag::Waiting]);
        assert_eq!(roots[4].look.flags, [TreeFlag::Failed]);
        // Проект вне списка несёт свою отметку.
        assert_eq!(roots[0].look.trail.as_deref(), Some("Вне списка"));
        assert!(!sight.state.roots.iter().any(|node| node.id == CALM_ID));
    }

    #[test]
    fn overview_of_a_removed_project_pins_its_restore_and_edits_its_name() {
        let mut projections = world(Some(("b", "b1")));
        let gone = projections.projects.remove(1);
        projections.removed_current = Some(gone);
        let sight = overview(&projections, None, None, None).unwrap();
        let head = &sight.state.roots[0];
        assert_eq!(head.look.trail.as_deref(), Some("Убран"));
        let restore = head
            .look
            .actions
            .iter()
            .find(|action| action.icon.as_deref() == Some("undo"))
            .unwrap();
        assert!(restore.pinned);

        let projections = world(Some(("a", "a1")));
        let sight = overview(&projections, None, Some("a"), None).unwrap();
        assert!(sight.state.roots[0].look.edit.is_some());
    }

    #[test]
    fn without_an_open_project_there_is_no_overview() {
        assert_eq!(overview(&world(None), None, None, None), None);
        let mut home = world(None);
        home.route = Some(RouteView::Home);
        assert_eq!(overview(&home, None, None, None), None);
    }

    #[test]
    fn strip_shows_the_crumbs_and_the_workbenches() {
        let projections = world(Some(("a", "a1")));
        let sight = strip(&projections, None, None);
        assert_eq!(check_tree_list(&sight.state), Ok(()));
        assert_eq!(
            texts(&sight.state),
            [
                (CRUMBS_ID, "Работа / a-title / ветка a1"),
                ("w:a1", "ветка a1"),
                ("w:a2", "ветка a2"),
            ]
            .map(|(id, text)| (id.to_owned(), text.to_owned()))
        );
        assert!(sight.state.roots[0].look.actions.is_empty());
        assert!(sight.state.roots[1].look.current);
        assert_eq!(sight.rows.len(), 2);
        assert_eq!(sight.header(), None);

        // Убранный проект: пометка и «Вернуть».
        let mut projections = world(Some(("b", "b1")));
        let gone = projections.projects.remove(1);
        projections.removed_current = Some(gone);
        let sight = strip(&projections, None, None);
        let crumbs = &sight.state.roots[0];
        assert_eq!(crumbs.text, "Работа / b-title / ветка b1 · Убран");
        let ids: Vec<_> = crumbs.look.actions.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, [ACTION_RESTORE]);

        // Без открытого проекта: воркспейс и выбор проектов.
        let sight = strip(&world(None), None, None);
        assert_eq!(
            texts(&sight.state),
            [(CRUMBS_ID.to_owned(), "Работа".to_owned())]
        );
        let ids: Vec<_> = sight.state.roots[0]
            .look
            .actions
            .iter()
            .map(|a| (a.id.as_str(), a.title.as_deref()))
            .collect();
        assert_eq!(ids, [(ACTION_ADD, Some("Выбрать проекты"))]);
        assert!(sight.rows.is_empty());
    }

    fn buttons(state: &CrumbBarState) -> Vec<(String, String, ButtonKind)> {
        state
            .items
            .iter()
            .filter_map(|item| match item {
                BarItem::Button(button) => {
                    Some((button.id.clone(), button.title.clone(), button.kind))
                }
                BarItem::Chip { .. } | BarItem::Grow => None,
            })
            .collect()
    }

    #[test]
    fn bar_shows_the_crumbs_the_workbench_buttons_and_the_new_one() {
        let projections = world(Some(("a", "a2")));
        let state = bar(&projections, Some("w:a2"));
        assert_eq!(state.label, STRIP_LABEL);
        assert_eq!(state.crumbs, ["Работа", "a-title", "ветка a2"]);
        assert!(state.wrap);
        assert_eq!(state.selected.as_deref(), Some("w:a2"));
        assert_eq!(state.items[0], BarItem::Grow);
        // Область маршрута — главная кнопка, «+» — плоская кнопка-значок.
        assert_eq!(
            buttons(&state),
            [
                ("w:a1".to_owned(), "ветка a1".to_owned(), ButtonKind::Plain),
                (
                    "w:a2".to_owned(),
                    "ветка a2".to_owned(),
                    ButtonKind::Primary
                ),
                (ACTION_NEW.to_owned(), String::new(), ButtonKind::Flat),
            ]
        );
        let BarItem::Button(new) = state.items.last().unwrap() else {
            panic!("последней идёт «+»");
        };
        assert_eq!(new.icon.as_deref(), Some("plus"));
    }

    #[test]
    fn bar_of_a_removed_project_marks_it_and_offers_restore_before_the_grow() {
        let mut projections = world(Some(("b", "b1")));
        let gone = projections.projects.remove(1);
        projections.removed_current = Some(gone);
        let state = bar(&projections, None);
        assert_eq!(state.crumbs, ["Работа", "b-title", "ветка b1"]);
        assert_eq!(
            state.items[0],
            BarItem::Chip {
                text: "Убран".to_owned()
            }
        );
        let BarItem::Button(restore) = &state.items[1] else {
            panic!("за плашкой — «Вернуть»");
        };
        assert_eq!(
            (
                restore.id.as_str(),
                restore.title.as_str(),
                restore.keys.as_slice()
            ),
            (ACTION_RESTORE, "Вернуть", ["u".to_owned()].as_slice())
        );
        assert_eq!(state.items[2], BarItem::Grow);
    }

    #[test]
    fn bar_without_an_open_project_offers_to_choose_projects_in_one_line() {
        let state = bar(&world(None), Some("w:a1"));
        assert_eq!(state.crumbs, ["Работа"]);
        assert!(!state.wrap);
        assert_eq!(state.selected, None);
        assert_eq!(state.items[0], BarItem::Grow);
        assert_eq!(
            buttons(&state),
            [(
                ACTION_ADD.to_owned(),
                "Выбрать проекты".to_owned(),
                ButtonKind::Plain
            )]
        );
    }

    fn parts_of(state: &OverviewState, column: usize) -> Vec<(String, Option<String>)> {
        state.columns[column]
            .parts
            .iter()
            .map(|part| match part {
                OverviewPart::Section { title, count } => (format!("sec {title}"), count.clone()),
                OverviewPart::Note { text } => (format!("note {text}"), None),
                OverviewPart::Row(row) => (row.title.clone(), Some(row.id.clone())),
            })
            .collect()
    }

    #[test]
    fn panorama_follows_the_prototype_overview() {
        let projections = world(Some(("a", "a2")));
        let state = panorama(&projections, Some("w:a2"), false).unwrap();
        assert_eq!(state.label, OVERVIEW_LABEL);
        assert_eq!(state.head, "p:a");
        assert_eq!(state.title, "a-title");
        assert_eq!(state.sub, "Работа, 1 репозиторий, 2 рабочие области");
        assert_eq!((state.chip.as_deref(), state.button.as_ref()), (None, None));
        assert_eq!(state.selected.as_deref(), Some("w:a2"));
        assert_eq!(state.edit, None);
        let owned = |title: &str, id: Option<&str>| (title.to_owned(), id.map(str::to_owned));
        assert_eq!(
            parts_of(&state, 0),
            [
                owned("sec Требует внимания", None),
                owned("note Всё спокойно.", None),
                owned("sec Рабочие области", None),
                owned("ветка a1", Some("w:a1")),
                owned("ветка a2", Some("w:a2")),
            ]
        );
        assert_eq!(state.columns[0].width, None);
        assert_eq!(state.columns[1].width, Some(OVERVIEW_SIDE));
        assert_eq!(
            parts_of(&state, 1),
            [owned("sec Репозитории", None), owned("sec Агенты", None)]
        );
        // Строка области: значок `grid`, подписи в P1.7 нет, место сводки пусто.
        let OverviewPart::Row(row) = &state.columns[0].parts[3] else {
            panic!("строка области");
        };
        assert_eq!(row.glyph, OverviewGlyph::Icon("grid".to_owned()));
        assert_eq!((row.sub.as_deref(), row.trail.as_deref()), (None, Some("")));
        // Поле имени — в строке названия.
        let state = panorama(&projections, None, true).unwrap();
        assert_eq!(state.edit.as_deref(), Some(RENAME_LABEL));
        assert_eq!(panorama(&world(None), None, false), None);
    }

    #[test]
    fn panorama_lists_attention_and_marks_a_removed_project() {
        let mut projections = world(Some(("b", "b1")));
        let cause = |id: &str, project: &str, kind| CauseView {
            id: id.into(),
            kind,
            project: project.into(),
            title: format!("причина {id}"),
            related: Vec::new(),
        };
        projections.causes = vec![
            cause("c1", "b", CauseKindView::AgentWaiting),
            cause("c2", "b", CauseKindView::RunFailed),
            cause("c3", "b", CauseKindView::Assignment),
            cause("c4", "a", CauseKindView::RunFailed),
        ];
        let state = panorama(&projections, None, false).unwrap();
        let parts = &state.columns[0].parts;
        assert_eq!(
            parts[0],
            OverviewPart::Section {
                title: "Требует внимания".to_owned(),
                count: Some("2".to_owned())
            }
        );
        let glyphs: Vec<_> = parts[1..3]
            .iter()
            .map(|part| match part {
                OverviewPart::Row(row) => (row.id.as_str(), row.glyph.clone()),
                OverviewPart::Section { .. } | OverviewPart::Note { .. } => {
                    ("", OverviewGlyph::None)
                }
            })
            .collect();
        assert_eq!(
            glyphs,
            [
                ("o:cause:c1", OverviewGlyph::Status(OverviewTone::Wait)),
                ("o:cause:c2", OverviewGlyph::Status(OverviewTone::Error)),
            ]
        );
        assert!(
            !parts
                .iter()
                .any(|part| matches!(part, OverviewPart::Note { .. }))
        );

        // Убранный проект: плашка «Убран» и «Вернуть» с `u`; имя не правится.
        let gone = projections.projects.remove(1);
        projections.removed_current = Some(gone);
        let state = panorama(&projections, None, true).unwrap();
        assert_eq!(state.chip.as_deref(), Some("Убран"));
        let restore = state.button.unwrap();
        assert_eq!(
            (
                restore.id.as_str(),
                restore.title.as_str(),
                restore.keys.as_slice()
            ),
            (ACTION_RESTORE, "Вернуть", ["u".to_owned()].as_slice())
        );
        assert_eq!(state.edit, None);
    }
}
