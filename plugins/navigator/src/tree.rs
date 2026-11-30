//! Строки дерева навигатора и курсор по ним: чистые функции над проекциями хоста, состоянием списка
//! и выдачей фильтра (ADR-0008, «Уточнено в P1.7 (планирование): навигатор», «Навигатор и каталог»).
//!
//! Состояние списка — UI-состояние вида, а не данные панели: курсор, раскрытие и фильтр хранятся по
//! воркспейсу и в `panel_states` не пишутся. Совпадения фильтра ранжирует ядро, сюда они приходят
//! готовыми id.

use std::collections::BTreeSet;

use shellio_plugin_api::{ProjectNode, Projections, RouteView};

/// Предел строк раздела «Не в списке».
pub const FILTER_LIMIT: usize = 100;

/// Строка, на которой стоит курсор. Курсор привязан к записи, а не к номеру: показ, скрытие и
/// порядок переставляют список.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RowKey {
    Project(String),
    Workbench(String),
}

/// Отметка текущего проекта, которого нет в списке.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// «Вне списка».
    Unlisted,
    /// «Убран»: строка живёт, пока открыта область проекта.
    Removed,
}

/// Заголовок раздела.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Section {
    /// «Проекты» со счётчиком «в списке из зарегистрированных» и кнопкой выбора. Счётчика нет,
    /// пока в воркспейсе нет проектов.
    Projects { counter: Option<(u32, u32)> },
    /// «Не в списке» с числом совпадений до предела.
    Outside { total: u32 },
    /// «Сессии» открытой рабочей области с её названием.
    Sessions { workbench: String },
}

/// Строка дерева.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Section(Section),
    Project {
        id: String,
        title: String,
        /// Участник списка: `x` скрывает, иначе показывает.
        listed: bool,
        mark: Option<Mark>,
        expanded: bool,
        /// Проект маршрута окна.
        current: bool,
    },
    Workbench {
        id: String,
        title: String,
        project: String,
        /// Область маршрута окна.
        current: bool,
    },
    /// Список пуст. `registered` — в воркспейсе есть проекты вне списка: «Выбрать проекты»,
    /// иначе — добавление. `removed` — число убранных проектов воркспейса для ссылки на каталог:
    /// его даёт [`Tally`], без него — ноль.
    Empty {
        registered: bool,
        removed: u32,
    },
    /// Фильтр ничего не нашёл.
    NoHits,
    /// «Показано [`FILTER_LIMIT`] из `total`».
    Cap {
        total: u32,
    },
}

impl Row {
    #[must_use]
    pub fn key(&self) -> Option<RowKey> {
        match self {
            Self::Project { id, .. } => Some(RowKey::Project(id.clone())),
            Self::Workbench { id, .. } => Some(RowKey::Workbench(id.clone())),
            Self::Section(_) | Self::Empty { .. } | Self::NoHits | Self::Cap { .. } => None,
        }
    }
}

/// Совпадения фильтра по рангу ядра.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hits {
    /// Запрос, на который отвечает выдача.
    pub query: String,
    /// Ревизия ядра, на которой она прочитана.
    pub revision: u64,
    /// Участники списка.
    pub listed: Vec<String>,
    /// Проекты вне списка, не больше [`FILTER_LIMIT`].
    pub outside: Vec<String>,
    /// Все совпадения вне списка до предела.
    pub outside_total: u32,
}

impl Hits {
    /// Выдача отвечает на запрос `query` и не старее ревизии каталога `catalog`.
    #[must_use]
    pub fn answers(&self, query: &str, catalog: u64) -> bool {
        self.query == query && self.revision >= catalog
    }
}

/// Число убранных проектов воркспейса. В проекциях убранных нет: его даёт страница каталога.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tally {
    /// Воркспейс страницы.
    pub workspace: String,
    pub removed: u32,
    /// Ревизия ядра, на которой оно прочитано.
    pub revision: u64,
}

impl Tally {
    /// Число прочитано в воркспейсе `workspace` и не старее ревизии каталога `catalog`.
    #[must_use]
    pub fn answers(&self, workspace: &str, catalog: u64) -> bool {
        self.workspace == workspace && self.revision >= catalog
    }
}

/// Исход `l` на строке.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Right {
    /// Проект раскрыт или уже был раскрыт.
    Expanded,
    /// Открыть область строки.
    Open(String),
    /// Действовать не на что: курсор на области маршрута или строки нет. Клавиша остаётся в
    /// панели, состояние не меняется.
    Pass,
}

/// Состояние списка одного воркспейса.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListState {
    expanded: BTreeSet<String>,
    cursor: Option<RowKey>,
    /// Место курсора, когда его строка исчезла.
    index: usize,
    filter: String,
    seen_route: Option<RouteView>,
    seen_query: String,
    /// Проект, который попросили открыть: его строка получит курсор, когда появится.
    awaited: Option<String>,
}

impl ListState {
    /// Запрос фильтра без краевых пробелов. Пустой — фильтра нет.
    #[must_use]
    pub fn query(&self) -> &str {
        self.filter.trim()
    }

    #[must_use]
    pub fn cursor(&self) -> Option<&RowKey> {
        self.cursor.as_ref()
    }

    #[must_use]
    pub fn is_expanded(&self, project: &str) -> bool {
        self.expanded.contains(project)
    }

    pub fn set_filter(&mut self, text: &str) {
        text.clone_into(&mut self.filter);
    }

    pub fn set_cursor(&mut self, key: RowKey) {
        self.cursor = Some(key);
        self.awaited = None;
    }

    /// Проект попросили открыть. У проекта вне списка строки нет, пока открытие не сменит
    /// маршрут: курсор перейдёт на неё, когда она появится. Ожидание снимают движение курсора,
    /// новый запрос фильтра и маршрут к другому проекту — отказ открытия следа не оставляет.
    pub fn expect(&mut self, project: &str) {
        self.awaited = Some(project.to_owned());
    }

    /// Щелчок по шеврону: раскрыть или свернуть проект.
    pub fn toggle(&mut self, project: &str) {
        if !self.expanded.remove(project) {
            self.expanded.insert(project.to_owned());
        }
    }

    /// Сверяет состояние с проекциями перед сборкой строк: новый маршрут один раз раскрывает
    /// текущий проект, новый запрос сбрасывает курсор. Свёрнутый вручную текущий проект остаётся
    /// свёрнутым до следующей смены маршрута. Проекции без маршрута (окно в другом воркспейсе)
    /// сменой маршрута не считаются: возврат в воркспейс на прежний маршрут ничего не раскрывает.
    pub fn sync(&mut self, projections: &Projections) {
        if projections.route.is_some() && self.seen_route != projections.route {
            self.seen_route.clone_from(&projections.route);
            let arrived = match &projections.route {
                Some(RouteView::Workbench { project, .. }) => Some(project),
                Some(RouteView::Home) | None => None,
            };
            if self.awaited.as_ref() != arrived {
                self.awaited = None;
            }
            if let Some(RouteView::Workbench { project, workbench }) = &projections.route {
                self.expanded.insert(project.clone());
                if self.cursor.is_none() {
                    self.cursor = Some(RowKey::Workbench(workbench.clone()));
                }
            }
        }
        if self.seen_query != self.query() {
            self.seen_query = self.query().to_owned();
            self.cursor = None;
            self.index = 0;
            self.awaited = None;
        }
    }

    /// Строки по проекциям. `hits` читаются только при фильтре и только если отвечают на текущий
    /// запрос и не старее каталога проекций: иначе строк проектов нет, пока не придёт свежая выдача.
    #[must_use]
    pub fn rows(&self, projections: &Projections, hits: Option<&Hits>) -> Vec<Row> {
        let current = projections.current().map(|project| project.id.as_str());
        let mut rows = Vec::new();
        if self.query().is_empty() {
            self.plain(projections, current, &mut rows);
        } else if let Some(hits) =
            hits.filter(|hits| hits.answers(self.query(), projections.catalog))
        {
            filtered(projections, current, hits, &self.expanded, &mut rows);
        }
        if let Some(RouteView::Workbench { workbench, .. }) = &projections.route {
            let title = projections
                .current()
                .and_then(|project| project.workbenches.iter().find(|w| w.id == *workbench))
                .map(|w| w.title.clone());
            if let Some(workbench) = title {
                rows.push(Row::Section(Section::Sessions { workbench }));
            }
        }
        rows
    }

    fn plain(&self, projections: &Projections, current: Option<&str>, rows: &mut Vec<Row>) {
        let listed = projections
            .projects
            .iter()
            .filter(|project| project.list_position.is_some());
        let route = match &projections.route {
            Some(RouteView::Workbench { workbench, .. }) => Some(workbench.as_str()),
            Some(RouteView::Home) | None => None,
        };
        let at = (current, route);
        let total = count(projections.projects.len());
        let in_list = count(listed.clone().count());
        rows.push(Row::Section(Section::Projects {
            counter: (total > 0).then_some((in_list, total)),
        }));
        for project in listed {
            self.push_project(project, at, None, rows);
        }
        // Убранный проект сохраняет позицию, но в список не входит.
        let removed = |project: &ProjectNode| {
            projections
                .removed_current
                .as_ref()
                .is_some_and(|gone| gone.id == project.id)
        };
        let here = projections
            .current()
            .filter(|project| project.list_position.is_none() || removed(project));
        match here {
            Some(project) => {
                let mark = if removed(project) {
                    Mark::Removed
                } else {
                    Mark::Unlisted
                };
                self.push_project(project, at, Some(mark), rows);
            }
            None if in_list == 0 => rows.push(Row::Empty {
                registered: total > 0,
                removed: 0,
            }),
            None => {}
        }
    }

    fn push_project(
        &self,
        project: &ProjectNode,
        (current, route): (Option<&str>, Option<&str>),
        mark: Option<Mark>,
        rows: &mut Vec<Row>,
    ) {
        let expanded = self.is_expanded(&project.id);
        rows.push(project_row(project, current, mark, expanded));
        if !expanded {
            return;
        }
        rows.extend(project.workbenches.iter().map(|workbench| Row::Workbench {
            id: workbench.id.clone(),
            title: workbench.title.clone(),
            project: project.id.clone(),
            current: route == Some(workbench.id.as_str()),
        }));
    }

    /// Номер строки курсора. Исчезнувшая строка отдаёт курсор строке на её месте, заголовок —
    /// следующей строке с ключом, а без неё — последней. Пока строк с ключом нет (выдача фильтра
    /// ещё не пришла), курсор остаётся на своей записи. Строка ожидаемого проекта забирает курсор.
    pub fn resolve(&mut self, rows: &[Row]) -> Option<usize> {
        let arrived = self.awaited.as_ref().is_some_and(|project| {
            rows.iter()
                .any(|row| matches!(row, Row::Project { id, .. } if id == project))
        });
        if arrived {
            self.cursor = self.awaited.take().map(RowKey::Project);
        }
        let found = self
            .cursor
            .as_ref()
            .and_then(|key| rows.iter().position(|row| row.key().as_ref() == Some(key)));
        let start = found.unwrap_or_else(|| self.index.min(rows.len().saturating_sub(1)));
        let at = (start..rows.len())
            .find(|&n| rows[n].key().is_some())
            .or_else(|| (0..start).rev().find(|&n| rows[n].key().is_some()));
        let at = at?;
        self.cursor = rows[at].key();
        self.index = at;
        Some(at)
    }

    /// `j` и `k`: к следующей строке с ключом в сторону `delta`. На краю курсор остаётся.
    pub fn step(&mut self, rows: &[Row], delta: isize) {
        self.awaited = None;
        let Some(from) = self.resolve(rows) else {
            return;
        };
        let mut at = from;
        while let Some(next) = at.checked_add_signed(delta).filter(|&n| n < rows.len()) {
            at = next;
            if let Some(key) = rows[at].key() {
                self.cursor = Some(key);
                self.index = at;
                return;
            }
        }
    }

    /// `l`: раскрывает проект и не сворачивает его, на области открывает её.
    pub fn right(&mut self, rows: &[Row]) -> Right {
        self.awaited = None;
        match self.resolve(rows).map(|at| &rows[at]) {
            Some(Row::Project { id, .. }) => {
                self.expanded.insert(id.clone());
                Right::Expanded
            }
            Some(Row::Workbench { current: true, .. }) | None => Right::Pass,
            Some(Row::Workbench { id, .. }) => Right::Open(id.clone()),
            Some(Row::Section(_) | Row::Empty { .. } | Row::NoHits | Row::Cap { .. }) => {
                Right::Pass
            }
        }
    }

    /// `h`: с области — к её проекту, на проекте — свернуть.
    pub fn left(&mut self, rows: &[Row]) {
        self.awaited = None;
        match self.resolve(rows).map(|at| &rows[at]) {
            Some(Row::Workbench { project, .. }) => {
                self.cursor = Some(RowKey::Project(project.clone()));
            }
            Some(Row::Project { id, .. }) => {
                self.expanded.remove(id);
            }
            Some(Row::Section(_) | Row::Empty { .. } | Row::NoHits | Row::Cap { .. }) | None => {}
        }
    }

    /// Проект под курсором, если курсор на строке проекта.
    pub fn project_at<'a>(&mut self, rows: &'a [Row]) -> Option<&'a Row> {
        self.resolve(rows)
            .map(|at| &rows[at])
            .filter(|row| matches!(row, Row::Project { .. }))
    }

    /// `J` и `K` действуют на участника списка и только без фильтра.
    pub fn can_order(&mut self, rows: &[Row]) -> bool {
        self.query().is_empty()
            && matches!(
                self.project_at(rows),
                Some(Row::Project {
                    listed: true,
                    mark: None,
                    ..
                })
            )
    }
}

fn count(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

fn project_row(
    project: &ProjectNode,
    current: Option<&str>,
    mark: Option<Mark>,
    expanded: bool,
) -> Row {
    Row::Project {
        id: project.id.clone(),
        title: project.title.clone(),
        listed: project.list_position.is_some() && mark != Some(Mark::Removed),
        mark,
        expanded,
        current: current == Some(project.id.as_str()),
    }
}

/// Под фильтром нет областей и строки текущего проекта вне списка: только совпадения. Шеврон
/// совпадения показывает запомненное раскрытие, как без фильтра.
fn filtered(
    projections: &Projections,
    current: Option<&str>,
    hits: &Hits,
    expanded: &BTreeSet<String>,
    rows: &mut Vec<Row>,
) {
    let live = |ids: &[String], listed: bool| -> Vec<Row> {
        ids.iter()
            .filter_map(|id| {
                projections
                    .projects
                    .iter()
                    .find(|project| project.id == *id)
            })
            .filter(|project| project.list_position.is_some() == listed)
            .map(|project| project_row(project, current, None, expanded.contains(&project.id)))
            .collect()
    };
    let inside = live(&hits.listed, true);
    let mut outside = live(&hits.outside, false);
    outside.truncate(FILTER_LIMIT);
    if inside.is_empty() && outside.is_empty() {
        rows.push(Row::NoHits);
        return;
    }
    rows.extend(inside);
    if outside.is_empty() {
        return;
    }
    let total = hits.outside_total.max(count(outside.len()));
    rows.push(Row::Section(Section::Outside { total }));
    rows.extend(outside);
    if total > count(FILTER_LIMIT) {
        rows.push(Row::Cap { total });
    }
}

#[cfg(test)]
mod tests {
    use shellio_plugin_api::WorkbenchNode;

    use super::*;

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

    fn route(project: &str, workbench: &str) -> Option<RouteView> {
        Some(RouteView::Workbench {
            project: project.to_owned(),
            workbench: workbench.to_owned(),
        })
    }

    /// Два участника списка и два проекта вне списка, открыта область `w1` проекта `a`.
    fn world() -> Projections {
        Projections {
            route: route("a", "w1"),
            projects: vec![
                project("a", Some(0), &["w1", "w2"]),
                project("b", Some(1), &["w3"]),
                project("c", None, &["w4"]),
                project("d", None, &[]),
            ],
            ..Projections::default()
        }
    }

    fn keys(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                Row::Section(Section::Projects { counter }) => format!("§projects{counter:?}"),
                Row::Section(Section::Outside { total }) => format!("§outside{total}"),
                Row::Section(Section::Sessions { workbench }) => format!("§sessions:{workbench}"),
                Row::Project { id, mark, .. } => match mark {
                    None => id.clone(),
                    Some(Mark::Unlisted) => format!("{id}:unlisted"),
                    Some(Mark::Removed) => format!("{id}:removed"),
                },
                Row::Workbench { id, current, .. } => {
                    format!("  {id}{}", if *current { "*" } else { "" })
                }
                Row::Empty { registered, .. } => format!("empty:{registered}"),
                Row::NoHits => "nohits".to_owned(),
                Row::Cap { total } => format!("cap{total}"),
            })
            .collect()
    }

    fn synced(projections: &Projections) -> ListState {
        let mut state = ListState::default();
        state.sync(projections);
        state
    }

    #[test]
    fn list_follows_the_tree_and_opens_the_current_project() {
        let world = world();
        let mut state = synced(&world);
        let rows = state.rows(&world, None);
        assert_eq!(
            keys(&rows),
            [
                "§projectsSome((2, 4))",
                "a",
                "  w1*",
                "  w2",
                "b",
                "§sessions:ветка w1"
            ]
        );
        assert_eq!(state.resolve(&rows), Some(2));
        assert_eq!(state.cursor(), Some(&RowKey::Workbench("w1".to_owned())));
    }

    #[test]
    fn current_project_outside_the_list_is_the_last_row() {
        let mut world = world();
        world.route = route("c", "w4");
        let state = synced(&world);
        let rows = state.rows(&world, None);
        assert_eq!(
            keys(&rows),
            [
                "§projectsSome((2, 4))",
                "a",
                "b",
                "c:unlisted",
                "  w4*",
                "§sessions:ветка w4"
            ]
        );
        assert!(matches!(
            &rows[3],
            Row::Project {
                listed: false,
                current: true,
                ..
            }
        ));

        for project in &mut world.projects {
            project.list_position = None;
        }
        let rows = state.rows(&world, None);
        assert_eq!(
            keys(&rows)[..2],
            ["§projectsSome((0, 4))", "c:unlisted"],
            "все проекты скрыты: текущий остаётся строкой, пустого состояния нет"
        );
    }

    #[test]
    fn removed_current_project_stays_until_the_route_leaves() {
        let mut world = world();
        world.projects.remove(0);
        world.removed_current = Some(project("a", Some(0), &["w1", "w2"]));
        let mut state = synced(&world);
        let rows = state.rows(&world, None);
        assert_eq!(
            keys(&rows),
            [
                "§projectsSome((1, 3))",
                "b",
                "a:removed",
                "  w1*",
                "  w2",
                "§sessions:ветка w1"
            ]
        );
        assert!(matches!(&rows[2], Row::Project { listed: false, .. }));
        state.set_cursor(RowKey::Project("a".to_owned()));
        assert!(!state.can_order(&rows));

        world.removed_current = None;
        world.route = Some(RouteView::Home);
        state.sync(&world);
        assert_eq!(
            keys(&state.rows(&world, None)),
            ["§projectsSome((1, 3))", "b"]
        );
    }

    #[test]
    fn empty_states_tell_no_projects_from_an_empty_list() {
        let mut world = Projections {
            route: Some(RouteView::Home),
            ..Projections::default()
        };
        let state = synced(&world);
        assert_eq!(
            keys(&state.rows(&world, None)),
            ["§projectsNone", "empty:false"]
        );
        world.projects = vec![project("c", None, &[])];
        assert_eq!(
            keys(&state.rows(&world, None)),
            ["§projectsSome((0, 1))", "empty:true"]
        );
    }

    #[test]
    fn current_project_is_opened_once_per_route() {
        let mut world = world();
        let mut state = synced(&world);
        state.toggle("a");
        state.sync(&world);
        assert!(
            !state.is_expanded("a"),
            "свёрнутый вручную остаётся свёрнутым"
        );
        state.toggle("b");
        world.route = route("b", "w3");
        state.sync(&world);
        assert!(state.is_expanded("b"));
        world.route = route("a", "w2");
        state.sync(&world);
        assert!(
            state.is_expanded("a") && state.is_expanded("b"),
            "раскрытые запоминаются"
        );
        assert_eq!(
            state.cursor(),
            Some(&RowKey::Workbench("w1".to_owned())),
            "смена маршрута курсор не переносит"
        );
    }

    #[test]
    fn cursor_stays_on_its_record_and_falls_to_a_neighbour() {
        let mut world = world();
        let mut state = synced(&world);
        state.set_cursor(RowKey::Project("b".to_owned()));
        let rows = state.rows(&world, None);
        assert_eq!(state.resolve(&rows), Some(4));

        // Скрыт другой проект: строки переставлены, курсор на той же записи.
        world.projects[0].list_position = None;
        let rows = state.rows(&world, None);
        assert_eq!(
            keys(&rows),
            [
                "§projectsSome((1, 4))",
                "b",
                "a:unlisted",
                "  w1*",
                "  w2",
                "§sessions:ветка w1"
            ]
        );
        assert_eq!(state.resolve(&rows), Some(1));
        assert_eq!(state.cursor(), Some(&RowKey::Project("b".to_owned())));

        // Запись курсора ушла из воркспейса: курсор берёт строка на её месте.
        world.projects.retain(|project| project.id != "b");
        let rows = state.rows(&world, None);
        assert_eq!(state.resolve(&rows), Some(1));
        assert_eq!(state.cursor(), Some(&RowKey::Project("a".to_owned())));

        // На месте исчезнувшей строки заголовок без строк после него: курсор на последней строке.
        state.set_cursor(RowKey::Workbench("w2".to_owned()));
        assert_eq!(state.resolve(&rows), Some(3));
        world.projects[0].workbenches.pop();
        let rows = state.rows(&world, None);
        assert_eq!(state.resolve(&rows), Some(2));
        assert_eq!(state.cursor(), Some(&RowKey::Workbench("w1".to_owned())));
    }

    #[test]
    fn steps_skip_headers_and_stop_at_the_edges() {
        let world = world();
        let mut state = synced(&world);
        let rows = state.rows(&world, None);
        state.set_cursor(RowKey::Project("a".to_owned()));
        state.step(&rows, -1);
        assert_eq!(state.cursor(), Some(&RowKey::Project("a".to_owned())));
        for _ in 0..5 {
            state.step(&rows, 1);
        }
        assert_eq!(state.cursor(), Some(&RowKey::Project("b".to_owned())));
    }

    #[test]
    fn right_opens_and_left_returns_to_the_project() {
        let world = world();
        let mut state = synced(&world);
        let rows = state.rows(&world, None);
        assert_eq!(
            state.right(&rows),
            Right::Pass,
            "текущая область клавишу не занимает"
        );
        state.set_cursor(RowKey::Workbench("w2".to_owned()));
        assert_eq!(state.right(&rows), Right::Open("w2".to_owned()));
        state.left(&rows);
        assert_eq!(state.cursor(), Some(&RowKey::Project("a".to_owned())));
        state.left(&rows);
        assert!(!state.is_expanded("a"));
        assert_eq!(state.right(&rows), Right::Expanded);
        assert_eq!(state.right(&rows), Right::Expanded, "`l` не сворачивает");
        assert!(state.is_expanded("a"));
        assert!(state.can_order(&rows));
    }

    fn hits(query: &str, listed: &[&str], outside: &[&str], outside_total: u32) -> Hits {
        let ids = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect();
        Hits {
            query: query.to_owned(),
            revision: 5,
            listed: ids(listed),
            outside: ids(outside),
            outside_total,
        }
    }

    #[test]
    fn filter_shows_hits_by_rank_without_children() {
        let mut world = world();
        world.route = route("c", "w4");
        world.catalog = 5;
        let mut state = synced(&world);
        state.set_cursor(RowKey::Project("b".to_owned()));
        state.set_filter(" x ");
        state.sync(&world);
        assert_eq!(state.cursor(), None, "новый запрос сбрасывает курсор");

        let found = hits("x", &["b", "a"], &["d", "c", "gone"], 2);
        let rows = state.rows(&world, Some(&found));
        assert_eq!(
            keys(&rows),
            ["b", "a", "§outside2", "d", "c", "§sessions:ветка w4"]
        );
        assert_eq!(state.resolve(&rows), Some(0));
        // Шеврон совпадения показывает запомненное раскрытие: проект маршрута `c` раскрыт.
        let open: Vec<&str> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Project {
                    id, expanded: true, ..
                } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(open, ["c"]);
        state.set_cursor(RowKey::Project("a".to_owned()));
        assert!(!state.can_order(&rows), "под фильтром порядок не меняется");

        assert_eq!(
            keys(&state.rows(&world, Some(&hits("x", &[], &[], 0))))[0],
            "nohits"
        );
        assert_eq!(
            keys(&state.rows(&world, Some(&hits("x", &["a"], &[], 0)))),
            ["a", "§sessions:ветка w4"],
            "без совпадений вне списка раздела нет"
        );
    }

    #[test]
    fn filter_ignores_an_answer_to_another_query_or_an_older_catalog() {
        let mut world = world();
        world.catalog = 6;
        let mut state = synced(&world);
        state.set_filter("x");
        state.sync(&world);
        let sessions = ["§sessions:ветка w1"];
        assert_eq!(keys(&state.rows(&world, None)), sessions);
        assert_eq!(
            keys(&state.rows(&world, Some(&hits("y", &["a"], &[], 0)))),
            sessions
        );
        assert_eq!(
            keys(&state.rows(&world, Some(&hits("x", &["a"], &[], 0)))),
            sessions,
            "выдача старее каталога"
        );
        world.catalog = 5;
        assert_eq!(
            keys(&state.rows(&world, Some(&hits("x", &["a"], &[], 0))))[0],
            "a"
        );
    }

    #[test]
    fn cursor_survives_a_stale_answer_of_the_filter() {
        let mut world = world();
        world.route = Some(RouteView::Home);
        world.catalog = 5;
        let mut state = synced(&world);
        state.set_filter("x");
        state.sync(&world);
        let rows = state.rows(&world, Some(&hits("x", &["a"], &["c", "d"], 2)));
        state.set_cursor(RowKey::Project("d".to_owned()));
        assert_eq!(state.resolve(&rows), Some(3));

        // `x` на строке «Не в списке»: каталог изменился, прежняя выдача устарела.
        world.projects[3].list_position = Some(2);
        world.catalog = 6;
        let rows = state.rows(&world, Some(&hits("x", &["a"], &["c", "d"], 2)));
        assert!(rows.is_empty());
        assert_eq!(state.resolve(&rows), None);
        state.step(&rows, 1);
        assert!(!state.can_order(&rows));
        assert_eq!(state.cursor(), Some(&RowKey::Project("d".to_owned())));

        let fresh = Hits {
            revision: 6,
            ..hits("x", &["a", "d"], &["c"], 1)
        };
        let rows = state.rows(&world, Some(&fresh));
        assert_eq!(keys(&rows), ["a", "d", "§outside1", "c"]);
        assert_eq!(state.resolve(&rows), Some(1));
        assert_eq!(state.query(), "x");
    }

    #[test]
    fn current_workbench_follows_the_projections_not_the_last_sync() {
        let mut world = world();
        let state = synced(&world);
        world.route = route("a", "w2");
        assert_eq!(
            keys(&state.rows(&world, None))[1..4],
            ["a", "  w1", "  w2*"],
            "строки собраны по новым проекциям до `sync`"
        );
    }

    #[test]
    fn outside_section_is_capped_with_the_total() {
        let mut world = world();
        let ids: Vec<String> = (0..150).map(|n| format!("p{n:03}")).collect();
        world.projects = ids.iter().map(|id| project(id, None, &[])).collect();
        world.route = Some(RouteView::Home);
        let mut state = synced(&world);
        state.set_filter("p");
        state.sync(&world);
        let found = Hits {
            query: "p".to_owned(),
            revision: 0,
            listed: Vec::new(),
            outside: ids.clone(),
            outside_total: 150,
        };
        let rows = state.rows(&world, Some(&found));
        assert_eq!(rows.len(), 1 + FILTER_LIMIT + 1);
        assert_eq!(rows[0], Row::Section(Section::Outside { total: 150 }));
        assert_eq!(rows[FILTER_LIMIT + 1], Row::Cap { total: 150 });
        assert_eq!(
            rows[FILTER_LIMIT].key(),
            Some(RowKey::Project("p099".to_owned()))
        );
    }
}
