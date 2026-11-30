//! Проекции воркспейса для видов плагинов и провайдеров поиска (ADR-0008, «Уточнено в P1.7
//! (планирование): навигатор», «Проекции `ViewCtx`»): чистый перевод зеркала ядра и ответа
//! `query.causes` в собственные типы `shellio-plugin-api`.
//!
//! Дерево — тот же `TreeView`, что отдаёт `query.tree` в области воркспейса. Другие воркспейсы
//! дают только строку сводки: имя, номер, число проектов и число причин внимания. Страницу
//! каталога вид запрашивает сам: [`page_query`] и [`page`] переводят его запрос в `query.catalog`
//! области воркспейса и ответ — в строки вида.

use std::collections::BTreeMap;
use std::path::PathBuf;

use shellio_core::{
    CatalogMatch, CatalogOrder, CatalogSection, CatalogView, Cause, CauseKind, CausesView, Project,
    ProjectId, Query, Revision, Route, State, TreeProject, TreeScope, TreeView, TreeWorkbench,
    WorkspaceId,
};
use shellio_plugin_api::{
    CatalogLine, CatalogPage, CauseKindView, CauseView, PageMatch, PageOrder, PageRequest,
    PageSection, PageTotals, ProjectNode, Projections, RouteView, WORKSPACE_NUMBERS, WorkbenchNode,
    WorkspaceBrief,
};

/// Данные, от которых зависит `query.catalog` воркспейса: записи его проектов вместе с убранными,
/// пути их корней и число рабочих областей каждого. Ключ шире ответа ядра: лишнее перечитывание
/// страницы безвредно, пропущенное — нет.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogKey(Vec<(Project, Vec<PathBuf>, u32)>);

/// Ключ каталога воркспейса `workspace` по состоянию `state`.
pub fn catalog_key(state: &State, workspace: WorkspaceId) -> CatalogKey {
    let mut rows: BTreeMap<ProjectId, (Project, Vec<PathBuf>, u32)> = state
        .projects
        .values()
        .filter(|project| project.workspace == workspace)
        .map(|project| (project.id, (project.clone(), Vec::new(), 0)))
        .collect();
    for root in state.roots.values() {
        if let Some((_, roots, _)) = rows.get_mut(&root.project) {
            roots.push(root.path.clone());
        }
    }
    for workbench in state.workbenches.values() {
        if let Some((_, _, count)) = rows.get_mut(&workbench.project) {
            *count += 1;
        }
    }
    CatalogKey(
        rows.into_values()
            .map(|(project, mut roots, count)| {
                roots.sort();
                (project, roots, count)
            })
            .collect(),
    )
}

/// Ревизии каталогов воркспейсов: ревизия ядра, на которой ключ каталога воркспейса менялся
/// последний раз. Дерево проекций не видит изменений раздела «Убранные» и времени открытия, а
/// страница каталога от них зависит: по этой ревизии вид узнаёт, что страницу пора читать заново.
#[derive(Debug, Default)]
pub struct CatalogStamps {
    held: BTreeMap<WorkspaceId, (CatalogKey, Revision)>,
}

impl CatalogStamps {
    /// Ревизия каталога воркспейса `workspace` по состоянию `state` ревизии `revision`. Первый
    /// вызов для воркспейса и каждый вызов с изменившимся ключом дают `revision`.
    pub fn stamp(&mut self, state: &State, revision: Revision, workspace: WorkspaceId) -> Revision {
        let key = catalog_key(state, workspace);
        match self.held.get_mut(&workspace) {
            Some((held, at)) if *held == key => *at,
            Some(slot) => {
                *slot = (key, revision);
                revision
            }
            None => {
                self.held.insert(workspace, (key, revision));
                revision
            }
        }
    }
}

/// Проекции воркспейса `workspace` по состоянию `state` ревизии `revision` и причинам `causes`
/// области всех воркспейсов; `catalog` — ревизия его каталога из [`CatalogStamps`]. `None` —
/// воркспейса нет или он удалён.
pub fn build(
    state: &State,
    revision: Revision,
    causes: &CausesView,
    workspace: WorkspaceId,
    catalog: Revision,
) -> Option<Projections> {
    let tree = TreeView::build(state, TreeScope::Workspace(workspace)).ok()?;
    let projects = tree
        .workspaces
        .into_iter()
        .flat_map(|workspace| workspace.projects)
        .map(node)
        .collect();
    // Маршрут в область чужого воркспейса или в запись, которой нет, читается как Home: так же
    // его разбирает заголовок окна.
    let current = |route: Route| match route {
        Route::WorkspaceHome => None,
        Route::Workbench(workbench) => {
            let record = state.workbenches.get(&workbench)?;
            let project = state.projects.get(&record.project)?;
            (project.workspace == workspace).then_some((project, workbench))
        }
    };
    let place = tree.route.map(current);
    let route = place.map(|place| match place {
        Some((project, workbench)) => RouteView::Workbench {
            project: project.id.to_string(),
            workbench: workbench.to_string(),
        },
        None => RouteView::Home,
    });
    let removed_current = place
        .flatten()
        .map(|(project, _)| project)
        .filter(|project| project.is_removed())
        .map(|project| removed_node(state, project));
    // Число внимания считается по причинам и состоянию зеркала, а не берётся из агрегата ответа:
    // перенос проекта дельты `causes_changed` не даёт, и агрегат прежнего ответа отстал бы.
    let attention = |id: WorkspaceId| {
        count(causes.causes.iter().filter(|cause| {
            cause.kind.is_attention()
                && state
                    .projects
                    .get(&cause.project)
                    .is_some_and(|project| project.workspace == id)
        }))
    };
    let workspaces = state
        .workspaces_in_order()
        .into_iter()
        .enumerate()
        .map(|(place, record)| WorkspaceBrief {
            id: record.id.to_string(),
            title: record.title.as_str().to_owned(),
            number: (place < WORKSPACE_NUMBERS)
                .then(|| u8::try_from(place + 1).ok())
                .flatten(),
            projects: count(
                state
                    .projects
                    .values()
                    .filter(|project| project.workspace == record.id && !project.is_removed()),
            ),
            attention: attention(record.id),
            active: state.window.active_workspace == Some(record.id),
        })
        .collect();
    let own = |cause: &&Cause| {
        state
            .projects
            .get(&cause.project)
            .is_some_and(|project| project.workspace == workspace)
    };
    Some(Projections {
        revision: revision.0,
        workspace: workspace.to_string(),
        route,
        projects,
        removed_current,
        workspaces,
        causes: causes.causes.iter().filter(own).map(cause).collect(),
        catalog: catalog.0,
    })
}

fn count<T>(items: impl Iterator<Item = T>) -> u32 {
    u32::try_from(items.count()).unwrap_or(u32::MAX)
}

fn node(project: TreeProject) -> ProjectNode {
    ProjectNode {
        id: project.id.to_string(),
        title: project.title.as_str().to_owned(),
        list_position: project.list_position,
        last_opened_at: project.last_opened_at.map(|at| at.0),
        roots: project.roots.into_iter().map(|root| root.path).collect(),
        workbenches: project.workbenches.into_iter().map(workbench).collect(),
    }
}

fn workbench(workbench: TreeWorkbench) -> WorkbenchNode {
    WorkbenchNode {
        id: workbench.id.to_string(),
        title: workbench.title.as_str().to_owned(),
    }
}

/// Убранный проект в форме строки дерева: `query.tree` его не отдаёт. Корни и области — в порядке
/// `query.tree`.
fn removed_node(state: &State, project: &Project) -> ProjectNode {
    let mut roots: Vec<_> = state
        .roots
        .values()
        .filter(|root| root.project == project.id)
        .collect();
    roots.sort_by(|a, b| (&a.path, a.id).cmp(&(&b.path, b.id)));
    ProjectNode {
        id: project.id.to_string(),
        title: project.title.as_str().to_owned(),
        list_position: project.list_position,
        last_opened_at: project.last_opened_at.map(|at| at.0),
        roots: roots.into_iter().map(|root| root.path.clone()).collect(),
        workbenches: state
            .workbenches_in_order(project.id)
            .into_iter()
            .map(|workbench| WorkbenchNode {
                id: workbench.id.to_string(),
                title: workbench.title.as_str().to_owned(),
            })
            .collect(),
    }
}

fn cause(cause: &Cause) -> CauseView {
    CauseView {
        id: cause.id.clone(),
        kind: match cause.kind {
            CauseKind::Assignment => CauseKindView::Assignment,
            CauseKind::ExternalWrite => CauseKindView::ExternalWrite,
            CauseKind::AgentWaiting => CauseKindView::AgentWaiting,
            CauseKind::RunFailed => CauseKindView::RunFailed,
            CauseKind::LiveSession => CauseKindView::LiveSession,
        },
        project: cause.project.to_string(),
        title: cause.title.clone(),
        related: cause.related.iter().map(ToString::to_string).collect(),
    }
}

/// Чтение страницы каталога воркспейса `workspace`: тот же `query.catalog`, что шлёт CLI, в области
/// этого воркспейса. Снимок порядка выбора вид не называет: его держит поповер выбора хоста.
pub fn page_query(workspace: WorkspaceId, request: &PageRequest) -> Query {
    Query::Catalog {
        scope: TreeScope::Workspace(workspace),
        workspace,
        section: match request.section {
            PageSection::All => CatalogSection::All,
            PageSection::Listed => CatalogSection::Listed,
            PageSection::Removed => CatalogSection::Removed,
        },
        order: match request.order {
            PageOrder::Name => CatalogOrder::Name,
            PageOrder::Opened => CatalogOrder::Opened,
            PageOrder::List => CatalogOrder::List,
            PageOrder::Picker => CatalogOrder::Picker,
        },
        search: request.query.clone(),
        matching: match request.matching {
            PageMatch::Substring => CatalogMatch::Substring,
            PageMatch::Score => CatalogMatch::Score,
        },
        snapshot: None,
        offset: request.offset,
        limit: request.limit,
    }
}

/// Страница для вида по ответу `query.catalog` ревизии `revision` на запрос `request`.
pub fn page(revision: Revision, request: PageRequest, view: &CatalogView) -> CatalogPage {
    CatalogPage {
        revision: revision.0,
        workspace: view.workspace.to_string(),
        request,
        rows: view
            .rows
            .iter()
            .map(|row| CatalogLine {
                id: row.id.to_string(),
                title: row.title.as_str().to_owned(),
                roots: row.roots.clone(),
                listed: row.listed,
                position: row.position,
                removed: row.removed,
                last_opened_at: row.last_opened_at.map(|at| at.0),
                workbenches: row.workbenches,
            })
            .collect(),
        totals: PageTotals {
            listed: view.totals.listed,
            registered: view.totals.registered,
            removed: view.totals.removed,
            found: view.totals.found,
        },
    }
}
