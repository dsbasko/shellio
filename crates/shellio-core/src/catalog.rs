//! Чтение каталога проектов `query.catalog` и снимки порядка выбора (ADR-0007, «Уточнено в P1.7
//! (планирование)», «Чтение `query.catalog`»).

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::clock::UnixMillis;
use crate::error::{CoreError, Entity};
use crate::ids::{ProjectId, WorkspaceId};
use crate::model::{Project, State};
use crate::title::Title;
use crate::tree::TreeScope;

/// Наибольшая страница каталога.
pub const CATALOG_LIMIT: u32 = 100;

/// Наибольшее число открытых снимков порядка выбора.
pub const SNAPSHOT_LIMIT: usize = 8;

/// Раздел каталога.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogSection {
    /// Все зарегистрированные, без убранных.
    All,
    /// Участники списка.
    Listed,
    /// Убранные.
    Removed,
}

/// Порядок каталога.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogOrder {
    /// По имени.
    Name,
    /// По последнему открытию, затем по имени.
    Opened,
    /// Как навигатор: участники списка по позиции, затем остальные по имени.
    List,
    /// Как выбор проектов: участники списка, затем открывавшиеся, затем остальные по имени.
    Picker,
}

/// Идентификатор снимка порядка выбора.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SnapshotId(pub u32);

/// Владелец снимков: соединение сокета или поповер окна. Снимки владельца освобождаются
/// вместе с ним.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SnapshotOwner(pub u64);

/// Какие проекты запрос оставляет в выборке. Ранжирует оба правила балл проекта.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogMatch {
    /// Подстрока без учёта регистра в имени или пути корня.
    #[default]
    Substring,
    /// Балл проекта больше нуля, как в фильтре навигатора и выборе проектов прототипа: кроме
    /// подстроки входит имя, в котором знаки запроса идут по порядку с пропусками.
    Score,
}

impl CatalogMatch {
    /// Правило по умолчанию: на проводе его поле опускается.
    pub fn is_substring(&self) -> bool {
        *self == Self::Substring
    }
}

/// Параметры `query.catalog`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogRequest {
    pub workspace: WorkspaceId,
    pub section: CatalogSection,
    pub order: CatalogOrder,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Правило отбора по запросу; без запроса не действует.
    #[serde(default, skip_serializing_if = "CatalogMatch::is_substring")]
    pub matching: CatalogMatch,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<SnapshotId>,
    pub offset: u32,
    pub limit: u32,
}

/// Строка каталога.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogRow {
    pub id: ProjectId,
    pub title: Title,
    /// Пути корней по `(path, id)`.
    pub roots: Vec<PathBuf>,
    /// Живой участник списка.
    pub listed: bool,
    /// Позиция в списке; убранный её сохраняет.
    pub position: Option<u32>,
    pub removed: bool,
    pub last_opened_at: Option<UnixMillis>,
    /// Число рабочих областей.
    pub workbenches: u32,
}

/// Итоги каталога воркспейса.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogTotals {
    /// Живые участники списка.
    pub listed: u32,
    /// Зарегистрированные, без убранных.
    pub registered: u32,
    pub removed: u32,
    /// Совпавшие с разделом, запросом и снимком до страницы.
    pub found: u32,
}

/// Ответ `query.catalog`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogView {
    pub workspace: WorkspaceId,
    pub rows: Vec<CatalogRow>,
    pub totals: CatalogTotals,
}

/// Снимок порядка выбора: `ProjectId` воркспейса в порядке `picker` на момент открытия.
#[derive(Clone, Debug, PartialEq, Eq)]
struct OrderSnapshot {
    owner: SnapshotOwner,
    workspace: WorkspaceId,
    order: Vec<ProjectId>,
}

/// Открытые снимки порядка выбора. Несохраняемое состояние актора.
#[derive(Clone, Debug, Default)]
pub struct Snapshots {
    next: u32,
    open: BTreeMap<SnapshotId, OrderSnapshot>,
}

impl Snapshots {
    /// Без снимков.
    pub const EMPTY: Self = Self {
        next: 0,
        open: BTreeMap::new(),
    };

    /// Открыть снимок порядка `picker` воркспейса `workspace` для `owner`.
    pub fn open(
        &mut self,
        state: &State,
        owner: SnapshotOwner,
        scope: TreeScope,
        workspace: WorkspaceId,
    ) -> Result<SnapshotId, CoreError> {
        scoped_workspace(state, scope, workspace)?;
        if self.open.len() >= SNAPSHOT_LIMIT {
            return Err(CoreError::refused(
                "workspace",
                "snapshot_limit",
                format!("открыто снимков порядка: {SNAPSHOT_LIMIT}, больше нельзя"),
                [("limit", SNAPSHOT_LIMIT.into())],
            ));
        }
        let mut order: Vec<&Project> = state
            .projects
            .values()
            .filter(|project| project.workspace == workspace && !project.is_removed())
            .collect();
        sort(&mut order, CatalogOrder::Picker);
        self.next = self.next.wrapping_add(1);
        let id = SnapshotId(self.next);
        self.open.insert(
            id,
            OrderSnapshot {
                owner,
                workspace,
                order: order.into_iter().map(|project| project.id).collect(),
            },
        );
        Ok(id)
    }

    /// Закрыть снимок `id` владельца `owner`. Чужой или неизвестный — `snapshot_not_found`.
    pub fn close(&mut self, owner: SnapshotOwner, id: SnapshotId) -> Result<(), CoreError> {
        match self.open.get(&id) {
            Some(snapshot) if snapshot.owner == owner => {
                self.open.remove(&id);
                Ok(())
            }
            Some(_) | None => Err(snapshot_not_found(id)),
        }
    }

    /// Закрыть все снимки владельца `owner`.
    pub fn release(&mut self, owner: SnapshotOwner) {
        self.open.retain(|_, snapshot| snapshot.owner != owner);
    }

    /// Число открытых снимков.
    pub fn len(&self) -> usize {
        self.open.len()
    }

    /// Открытых снимков нет.
    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }
}

fn snapshot_not_found(id: SnapshotId) -> CoreError {
    CoreError::refused(
        "snapshot",
        "snapshot_not_found",
        format!("снимка порядка {} нет", id.0),
        [("snapshot", id.0.into())],
    )
}

/// Воркспейс чтения в области `scope`: в области воркспейса — он сам и неудалённый, в области
/// всех — существующий, в том числе удалённый.
fn scoped_workspace(
    state: &State,
    scope: TreeScope,
    workspace: WorkspaceId,
) -> Result<(), CoreError> {
    let visible = match scope {
        TreeScope::Workspace(id) => id == workspace && state.live_workspace(id).is_some(),
        TreeScope::All => state.workspaces.contains_key(&workspace),
    };
    if visible {
        Ok(())
    } else {
        Err(CoreError::not_found(Entity::Workspace, workspace))
    }
}

fn by_name(project: &Project) -> (String, &str, ProjectId) {
    (project.title.folded(), project.title.as_str(), project.id)
}

/// Упорядочить проекты по `order`; при равенстве — по `id`.
fn sort(projects: &mut [&Project], order: CatalogOrder) {
    match order {
        CatalogOrder::Name => projects.sort_by_cached_key(|project| by_name(project)),
        CatalogOrder::Opened => projects.sort_by_cached_key(|project| {
            (
                project.last_opened_at.is_none(),
                Reverse(project.last_opened_at),
                by_name(project),
            )
        }),
        CatalogOrder::List => projects.sort_by_cached_key(|project| {
            (
                project.list_position.is_none(),
                project.list_position,
                by_name(project),
            )
        }),
        CatalogOrder::Picker => projects.sort_by_cached_key(|project| {
            let listed = project.list_position.filter(|_| !project.is_removed());
            let group = match (listed, project.last_opened_at) {
                (Some(_), _) => 0,
                (None, Some(_)) => 1,
                (None, None) => 2,
            };
            (
                group,
                listed,
                Reverse(project.last_opened_at),
                by_name(project),
            )
        }),
    }
}

/// Балл совпадения строки `text` с запросом `query` (оба в нижнем регистре) — функция `S.match`
/// прототипа: прямое вхождение даёт `1000 - позиция`, иначе подпоследовательность по знакам.
fn match_score(text: &[char], query: &[char]) -> i64 {
    if query.is_empty() {
        return 1;
    }
    if let Some(at) = text.windows(query.len()).position(|window| window == query) {
        return 1000 - at as i64;
    }
    let (mut from, mut score, mut last) = (0_usize, 0_i64, None::<usize>);
    for c in query {
        let Some(offset) = text[from.min(text.len())..].iter().position(|t| t == c) else {
            return 0;
        };
        let at = from + offset;
        score += if last.is_some_and(|last| at == last + 1) {
            6
        } else {
            1
        };
        last = Some(at);
        from = at + 1;
    }
    score
}

/// Балл проекта — функция `projScore` прототипа в удвоенных единицах: точное имя важнее всего,
/// совпадение по имени важнее совпадения по пути, путь даёт половину балла.
fn project_score(title: &[char], roots: &[char], query: &[char]) -> i64 {
    if title == query {
        return 4000;
    }
    let title_score = match_score(title, query);
    if title_score >= 500 {
        return title_score * 2;
    }
    let root_score = match_score(roots, query);
    (title_score * 2).max(if root_score >= 500 { root_score } else { 0 })
}

fn lower(text: &str) -> Vec<char> {
    text.to_lowercase().chars().collect()
}

/// Балл проекта `project` по запросу `query` — тот же `projScore`, что ранжирует `query.catalog`:
/// имя и пути корней проекта без учёта регистра. Пустой запрос — ноль.
pub fn project_query_score(state: &State, project: &Project, query: &str) -> i64 {
    let query = lower(query.trim());
    if query.is_empty() {
        return 0;
    }
    let mut roots: Vec<_> = state
        .roots
        .values()
        .filter(|root| root.project == project.id)
        .map(|root| (&root.path, root.id))
        .collect();
    roots.sort();
    let paths: Vec<String> = roots
        .iter()
        .map(|(path, _)| path.to_string_lossy().to_lowercase())
        .collect();
    let joined: Vec<char> = paths.join(" ").chars().collect();
    project_score(&lower(project.title.as_str()), &joined, &query)
}

impl CatalogView {
    /// Страница каталога в области `scope`. Снимок `snapshot` берётся из `snapshots`.
    pub fn build(
        state: &State,
        snapshots: &Snapshots,
        scope: TreeScope,
        request: &CatalogRequest,
    ) -> Result<Self, CoreError> {
        let workspace = request.workspace;
        scoped_workspace(state, scope, workspace)?;
        if request.limit == 0 || request.limit > CATALOG_LIMIT {
            return Err(CoreError::refused(
                "limit",
                "limit_out_of_range",
                format!("limit вне границ 1..={CATALOG_LIMIT}"),
                [("max", CATALOG_LIMIT.into())],
            ));
        }
        let snapshot = request
            .snapshot
            .map(|id| {
                let snapshot = snapshots
                    .open
                    .get(&id)
                    .ok_or_else(|| snapshot_not_found(id))?;
                if request.order != CatalogOrder::Picker {
                    return Err(CoreError::refused(
                        "order",
                        "snapshot_needs_picker",
                        "снимок порядка читается только с порядком picker".to_owned(),
                        [],
                    ));
                }
                if snapshot.workspace != workspace {
                    return Err(CoreError::refused(
                        "snapshot",
                        "snapshot_workspace_mismatch",
                        format!("снимок {} снят с другого воркспейса", id.0),
                        [("snapshot", id.0.into())],
                    ));
                }
                Ok(snapshot)
            })
            .transpose()?;

        let mut roots: HashMap<ProjectId, Vec<(&PathBuf, _)>> = HashMap::new();
        for root in state.roots.values() {
            roots
                .entry(root.project)
                .or_default()
                .push((&root.path, root.id));
        }
        for list in roots.values_mut() {
            list.sort();
        }
        let mut workbenches: HashMap<ProjectId, u32> = HashMap::new();
        for workbench in state.workbenches.values() {
            *workbenches.entry(workbench.project).or_default() += 1;
        }

        let own: Vec<&Project> = state
            .projects
            .values()
            .filter(|project| project.workspace == workspace)
            .collect();
        let totals_base = (
            own.iter()
                .filter(|project| !project.is_removed() && project.list_position.is_some())
                .count(),
            own.iter().filter(|project| !project.is_removed()).count(),
            own.iter().filter(|project| project.is_removed()).count(),
        );
        let in_section = |project: &Project| match request.section {
            CatalogSection::All => !project.is_removed(),
            CatalogSection::Listed => !project.is_removed() && project.list_position.is_some(),
            CatalogSection::Removed => project.is_removed(),
        };
        let mut ordered: Vec<&Project> = match snapshot {
            Some(snapshot) => snapshot
                .order
                .iter()
                .filter_map(|id| state.projects.get(id))
                .filter(|project| project.workspace == workspace && !project.is_removed())
                .filter(|project| in_section(project))
                .collect(),
            None => {
                let mut ordered: Vec<&Project> =
                    own.iter().copied().filter(|p| in_section(p)).collect();
                sort(&mut ordered, request.order);
                ordered
            }
        };

        let query = request
            .query
            .as_deref()
            .map(str::trim)
            .filter(|query| !query.is_empty())
            .map(lower);
        if let Some(query) = &query {
            let needle: String = query.iter().collect();
            let mut scored: Vec<(Reverse<i64>, usize, &Project)> = ordered
                .into_iter()
                .enumerate()
                .filter_map(|(place, project)| {
                    let title = project.title.as_str().to_lowercase();
                    let paths: Vec<String> = roots
                        .get(&project.id)
                        .map(|list| {
                            list.iter()
                                .map(|(path, _)| path.to_string_lossy().to_lowercase())
                                .collect()
                        })
                        .unwrap_or_default();
                    let score = {
                        let title: Vec<char> = title.chars().collect();
                        let joined: Vec<char> = paths.join(" ").chars().collect();
                        project_score(&title, &joined, query)
                    };
                    let found = match request.matching {
                        CatalogMatch::Substring => {
                            title.contains(&needle)
                                || paths.iter().any(|path| path.contains(&needle))
                        }
                        CatalogMatch::Score => score > 0,
                    };
                    found.then_some((Reverse(score), place, project))
                })
                .collect();
            scored.sort_by_key(|(score, place, _)| (*score, *place));
            ordered = scored.into_iter().map(|(_, _, project)| project).collect();
        }

        let found = ordered.len();
        let rows = ordered
            .into_iter()
            .skip(request.offset as usize)
            .take(request.limit as usize)
            .map(|project| CatalogRow {
                id: project.id,
                title: project.title.clone(),
                roots: roots
                    .get(&project.id)
                    .map(|list| list.iter().map(|(path, _)| (*path).clone()).collect())
                    .unwrap_or_default(),
                listed: !project.is_removed() && project.list_position.is_some(),
                position: project.list_position,
                removed: project.is_removed(),
                last_opened_at: project.last_opened_at,
                workbenches: workbenches.get(&project.id).copied().unwrap_or(0),
            })
            .collect();
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        Ok(Self {
            workspace,
            rows,
            totals: CatalogTotals {
                listed: count(totals_base.0),
                registered: count(totals_base.1),
                removed: count(totals_base.2),
                found: count(found),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;
    use crate::ids::{ProjectRootId, SequentialIds, WorkbenchId};
    use crate::model::{ProjectRoot, Workbench, Workspace};
    use crate::root::{RootKey, RootKind};

    const OWNER: SnapshotOwner = SnapshotOwner(1);

    struct Catalog {
        ids: SequentialIds,
        state: State,
        work: WorkspaceId,
        other: WorkspaceId,
    }

    impl Catalog {
        fn new() -> Self {
            let mut ids = SequentialIds::new();
            let mut state = State::default();
            let [work, other] = [0, 1].map(|position| {
                let id = WorkspaceId::generate(&mut ids);
                state.workspaces.insert(
                    id,
                    Workspace {
                        id,
                        title: Title::new(&format!("w{position}")).unwrap(),
                        position,
                        last_workbench: None,
                        deleted_at: None,
                    },
                );
                id
            });
            Self {
                ids,
                state,
                work,
                other,
            }
        }

        fn add_in(&mut self, workspace: WorkspaceId, name: &str, path: &str) -> ProjectId {
            let id = ProjectId::generate(&mut self.ids);
            self.state.projects.insert(
                id,
                Project {
                    id,
                    workspace,
                    title: Title::new(name).unwrap(),
                    list_position: None,
                    removed_at: None,
                    last_opened_at: None,
                    last_workbench: None,
                },
            );
            let root = ProjectRootId::generate(&mut self.ids);
            self.state.roots.insert(
                root,
                ProjectRoot {
                    id: root,
                    project: id,
                    path: path.into(),
                    kind: RootKind::Folder,
                    key: RootKey::new(path),
                },
            );
            id
        }

        fn add(&mut self, name: &str) -> ProjectId {
            self.add_in(self.work, name, &format!("/src/{name}"))
        }

        fn project(&mut self, id: ProjectId) -> &mut Project {
            self.state.projects.get_mut(&id).unwrap()
        }

        fn request(&self, section: CatalogSection, order: CatalogOrder) -> CatalogRequest {
            CatalogRequest {
                workspace: self.work,
                section,
                order,
                query: None,
                matching: CatalogMatch::Substring,
                snapshot: None,
                offset: 0,
                limit: CATALOG_LIMIT,
            }
        }

        fn view(&self, snapshots: &Snapshots, request: &CatalogRequest) -> CatalogView {
            CatalogView::build(&self.state, snapshots, TreeScope::All, request).unwrap()
        }

        fn ids(&self, snapshots: &Snapshots, request: &CatalogRequest) -> Vec<ProjectId> {
            self.view(snapshots, request)
                .rows
                .into_iter()
                .map(|row| row.id)
                .collect()
        }
    }

    /// 345 проектов: «p000»…«p344», каждый пятый в списке в обратном порядке, каждый седьмой
    /// убран, каждый третий открывался в момент своего номера.
    fn catalog_345() -> (Catalog, Vec<ProjectId>) {
        let mut catalog = Catalog::new();
        let ids: Vec<ProjectId> = (0..345).map(|n| catalog.add(&format!("p{n:03}"))).collect();
        for (n, &id) in ids.iter().enumerate() {
            let project = catalog.project(id);
            if n.is_multiple_of(5) {
                project.list_position = Some(1000 - n as u32);
            }
            if n.is_multiple_of(7) {
                project.removed_at = Some(UnixMillis(1));
            }
            if n.is_multiple_of(3) {
                project.last_opened_at = Some(UnixMillis(n as i64));
            }
        }
        (catalog, ids)
    }

    #[test]
    fn sections_totals_and_page_limit_on_345_projects() {
        let (catalog, ids) = catalog_345();
        let snapshots = Snapshots::default();
        let live = |n: &usize| !n.is_multiple_of(7);
        let all = catalog.view(
            &snapshots,
            &catalog.request(CatalogSection::All, CatalogOrder::Name),
        );
        let registered = (0..345).filter(live).count() as u32;
        let listed = (0..345).filter(|n| live(n) && n.is_multiple_of(5)).count() as u32;
        let removed = (0..345_usize).filter(|n| n.is_multiple_of(7)).count() as u32;
        assert_eq!(
            all.totals,
            CatalogTotals {
                listed,
                registered,
                removed,
                found: registered,
            }
        );
        assert_eq!(all.rows.len(), 100, "страница не больше 100");
        let expected: Vec<ProjectId> = (0..345).filter(live).map(|n| ids[n]).collect();
        let mut paged = Vec::new();
        for offset in (0..400).step_by(100) {
            let mut request = catalog.request(CatalogSection::All, CatalogOrder::Name);
            request.offset = offset;
            paged.extend(catalog.ids(&snapshots, &request));
        }
        assert_eq!(
            paged, expected,
            "страницы по имени без пропусков и повторов"
        );

        let listed_view = catalog.view(
            &snapshots,
            &catalog.request(CatalogSection::Listed, CatalogOrder::List),
        );
        assert_eq!(listed_view.totals.found, listed);
        let positions: Vec<_> = listed_view.rows.iter().map(|row| row.position).collect();
        assert!(
            positions.is_sorted(),
            "раздел «В списке» в порядке навигатора"
        );
        assert!(
            listed_view
                .rows
                .iter()
                .all(|row| row.listed && !row.removed)
        );

        let removed_view = catalog.view(
            &snapshots,
            &catalog.request(CatalogSection::Removed, CatalogOrder::Name),
        );
        assert_eq!(removed_view.totals.found, removed);
        assert!(
            removed_view
                .rows
                .iter()
                .all(|row| row.removed && !row.listed)
        );

        let mut over = catalog.request(CatalogSection::All, CatalogOrder::Name);
        over.limit = 101;
        let error =
            CatalogView::build(&catalog.state, &snapshots, TreeScope::All, &over).unwrap_err();
        assert_eq!(error.detail_str("reason"), Some("limit_out_of_range"));
        over.limit = 0;
        assert!(CatalogView::build(&catalog.state, &snapshots, TreeScope::All, &over).is_err());
    }

    #[test]
    fn every_order_applies_before_the_page() {
        let (catalog, ids) = catalog_345();
        let snapshots = Snapshots::default();
        let live: Vec<usize> = (0..345_usize).filter(|n| !n.is_multiple_of(7)).collect();

        let mut opened: Vec<usize> = live.clone();
        opened.sort_by_key(|&n| {
            (
                !n.is_multiple_of(3),
                Reverse(if n.is_multiple_of(3) { n } else { 0 }),
                n,
            )
        });
        let request = catalog.request(CatalogSection::All, CatalogOrder::Opened);
        let first: Vec<_> = opened[..100].iter().map(|&n| ids[n]).collect();
        assert_eq!(catalog.ids(&snapshots, &request), first);

        let mut list: Vec<usize> = live.clone();
        list.sort_by_key(|&n| {
            (
                !n.is_multiple_of(5),
                if n.is_multiple_of(5) { 1000 - n } else { 0 },
                n,
            )
        });
        let request = catalog.request(CatalogSection::All, CatalogOrder::List);
        let first: Vec<_> = list[..100].iter().map(|&n| ids[n]).collect();
        assert_eq!(catalog.ids(&snapshots, &request), first);

        let mut picker: Vec<usize> = live.clone();
        picker.sort_by_key(|&n| {
            let group = if n.is_multiple_of(5) {
                0
            } else if n.is_multiple_of(3) {
                1
            } else {
                2
            };
            let listed = if n.is_multiple_of(5) { 1000 - n } else { 0 };
            let opened = if !n.is_multiple_of(5) && n.is_multiple_of(3) {
                n
            } else {
                0
            };
            (group, listed, Reverse(opened), n)
        });
        let mut request = catalog.request(CatalogSection::All, CatalogOrder::Picker);
        request.offset = 100;
        let second: Vec<_> = picker[100..200].iter().map(|&n| ids[n]).collect();
        assert_eq!(catalog.ids(&snapshots, &request), second);
    }

    #[test]
    fn recently_opened_project_comes_before_the_first_alphabetical_hundred() {
        let (mut catalog, ids) = catalog_345();
        let last = ids[344];
        catalog.project(last).last_opened_at = Some(UnixMillis(10_000));
        let snapshots = Snapshots::default();
        let request = catalog.request(CatalogSection::All, CatalogOrder::Opened);
        assert_eq!(catalog.ids(&snapshots, &request)[0], last);
        let request = catalog.request(CatalogSection::All, CatalogOrder::Name);
        assert!(!catalog.ids(&snapshots, &request).contains(&last));
        let request = catalog.request(CatalogSection::All, CatalogOrder::Picker);
        let picker = catalog.ids(&snapshots, &request);
        let listed = catalog.view(&snapshots, &request).totals.listed as usize;
        assert_eq!(
            picker[listed], last,
            "за участниками списка — недавно открытый"
        );
    }

    #[test]
    fn query_matches_name_and_root_and_ranks_by_prototype_score() {
        let mut catalog = Catalog::new();
        let exact = catalog.add_in(catalog.work, "api", "/src/backend");
        let prefix = catalog.add_in(catalog.work, "api-gateway", "/src/gw");
        let inner = catalog.add_in(catalog.work, "rapid", "/src/rapid");
        let by_root = catalog.add_in(catalog.work, "server", "/src/API/server");
        let fuzzy = catalog.add_in(catalog.work, "a-p-i", "/src/x");
        catalog.add_in(catalog.other, "api", "/other/api");
        let snapshots = Snapshots::default();
        let mut request = catalog.request(CatalogSection::All, CatalogOrder::Name);
        request.query = Some("  API ".into());
        let view = catalog.view(&snapshots, &request);
        assert_eq!(
            view.rows.iter().map(|row| row.id).collect::<Vec<_>>(),
            vec![exact, prefix, inner, by_root],
            "подстрока фильтрует, балл ранжирует: точное имя, начало имени, середина, путь"
        );
        assert!(
            !view.rows.iter().any(|row| row.id == fuzzy),
            "нечёткое совпадение не входит"
        );
        assert_eq!(view.totals.found, 4);
    }

    #[test]
    fn score_matching_adds_names_that_spell_the_query_with_gaps() {
        let mut catalog = Catalog::new();
        let exact = catalog.add_in(catalog.work, "api", "/src/backend");
        let inner = catalog.add_in(catalog.work, "rapid", "/src/rapid");
        let by_root = catalog.add_in(catalog.work, "server", "/src/API/server");
        let fuzzy = catalog.add_in(catalog.work, "a-p-i", "/src/x");
        // Путь нечётко не совпадает: у пути балл даёт только подстрока.
        catalog.add_in(catalog.work, "worker", "/src/a/p/i");
        catalog.add_in(catalog.work, "docs", "/src/docs");
        let snapshots = Snapshots::default();
        let mut request = catalog.request(CatalogSection::All, CatalogOrder::Name);
        request.query = Some("api".into());
        request.matching = CatalogMatch::Score;
        let view = catalog.view(&snapshots, &request);
        assert_eq!(
            view.rows.iter().map(|row| row.id).collect::<Vec<_>>(),
            vec![exact, inner, by_root, fuzzy],
            "балл больше нуля отбирает, он же ранжирует: нечёткое имя последним"
        );
        assert_eq!(view.totals.found, 4);
        // Без запроса правило не действует.
        request.query = None;
        assert_eq!(catalog.view(&snapshots, &request).totals.found, 6);
    }

    #[test]
    fn matching_is_left_off_the_wire_until_it_is_named() {
        let catalog = Catalog::new();
        let mut request = catalog.request(CatalogSection::All, CatalogOrder::Name);
        let plain = serde_json::to_value(&request).unwrap();
        assert!(plain.get("matching").is_none());
        assert_eq!(
            serde_json::from_value::<CatalogRequest>(plain).unwrap(),
            request
        );
        request.matching = CatalogMatch::Score;
        let named = serde_json::to_value(&request).unwrap();
        assert_eq!(named["matching"], "score");
        assert_eq!(
            serde_json::from_value::<CatalogRequest>(named).unwrap(),
            request
        );
    }

    #[test]
    fn score_ports_prototype_match() {
        let chars = |text: &str| text.chars().collect::<Vec<_>>();
        assert_eq!(
            match_score(&chars("проект"), &chars("ект")),
            997,
            "позиция в знаках"
        );
        assert_eq!(match_score(&chars("abc"), &chars("ac")), 2);
        assert_eq!(match_score(&chars("abc"), &chars("ab")), 1000);
        assert_eq!(match_score(&chars("axbc"), &chars("abc")), 8);
        assert_eq!(match_score(&chars("abc"), &chars("abd")), 0);
        assert_eq!(
            project_score(&chars("app"), &chars("/x"), &chars("app")),
            4000
        );
        assert_eq!(
            project_score(&chars("x"), &chars("/app"), &chars("app")),
            999
        );
    }

    #[test]
    fn equal_scores_keep_chosen_order() {
        let mut catalog = Catalog::new();
        let b = catalog.add("lib-b");
        let a = catalog.add("lib-a");
        catalog.project(b).last_opened_at = Some(UnixMillis(5));
        let snapshots = Snapshots::default();
        let mut request = catalog.request(CatalogSection::All, CatalogOrder::Name);
        request.query = Some("lib".into());
        assert_eq!(catalog.ids(&snapshots, &request), vec![a, b]);
        request.order = CatalogOrder::Opened;
        assert_eq!(catalog.ids(&snapshots, &request), vec![b, a]);
    }

    #[test]
    fn single_match_beyond_the_5000th_record_of_5100() {
        let mut catalog = Catalog::new();
        let mut needle = None;
        for n in 0..5100 {
            let name = if n == 5050 {
                "needle".to_owned()
            } else {
                format!("hay{n:04}")
            };
            let id = catalog.add(&name);
            if n == 5050 {
                needle = Some(id);
            }
        }
        let snapshots = Snapshots::default();
        let mut request = catalog.request(CatalogSection::All, CatalogOrder::Name);
        request.query = Some("needle".into());
        let view = catalog.view(&snapshots, &request);
        assert_eq!(
            view.rows.iter().map(|row| row.id).collect::<Vec<_>>(),
            vec![needle.unwrap()]
        );
        assert_eq!(view.totals.found, 1);
        assert_eq!(view.totals.registered, 5100);
    }

    #[test]
    fn rows_carry_roots_position_and_workbench_count() {
        let mut catalog = Catalog::new();
        let id = catalog.add("app");
        let extra = ProjectRootId::generate(&mut catalog.ids);
        catalog.state.roots.insert(
            extra,
            ProjectRoot {
                id: extra,
                project: id,
                path: "/a/first".into(),
                kind: RootKind::Folder,
                key: RootKey::new("/a/first"),
            },
        );
        for position in 0..2 {
            let workbench = WorkbenchId::generate(&mut catalog.ids);
            catalog.state.workbenches.insert(
                workbench,
                Workbench {
                    id: workbench,
                    project: id,
                    title: Title::new("main").unwrap(),
                    position,
                },
            );
        }
        catalog.project(id).list_position = Some(3);
        catalog.project(id).last_opened_at = Some(UnixMillis(9));
        let snapshots = Snapshots::default();
        let view = catalog.view(
            &snapshots,
            &catalog.request(CatalogSection::All, CatalogOrder::Name),
        );
        assert_eq!(
            view.rows,
            vec![CatalogRow {
                id,
                title: Title::new("app").unwrap(),
                roots: vec!["/a/first".into(), "/src/app".into()],
                listed: true,
                position: Some(3),
                removed: false,
                last_opened_at: Some(UnixMillis(9)),
                workbenches: 2,
            }]
        );
    }

    #[test]
    fn workspace_scope_reads_only_its_own_workspace() {
        let catalog = Catalog::new();
        let snapshots = Snapshots::default();
        let request = catalog.request(CatalogSection::All, CatalogOrder::Name);
        assert!(
            CatalogView::build(
                &catalog.state,
                &snapshots,
                TreeScope::Workspace(catalog.work),
                &request
            )
            .is_ok()
        );
        let error = CatalogView::build(
            &catalog.state,
            &snapshots,
            TreeScope::Workspace(catalog.other),
            &request,
        )
        .unwrap_err();
        assert_eq!(error.code(), ErrorCode::NotFound);
    }

    #[test]
    fn snapshot_keeps_order_of_open_time() {
        let mut catalog = Catalog::new();
        let a = catalog.add("A");
        let b = catalog.add("B");
        let mut snapshots = Snapshots::default();
        let snapshot = snapshots
            .open(&catalog.state, OWNER, TreeScope::All, catalog.work)
            .unwrap();
        catalog.project(b).title = Title::new("0").unwrap();
        let c = catalog.add("C");
        let mut request = catalog.request(CatalogSection::All, CatalogOrder::Picker);
        request.snapshot = Some(snapshot);
        assert_eq!(
            catalog.ids(&snapshots, &request),
            vec![a, b],
            "A и «0» на прежних местах, C в снимок не входит"
        );
        catalog.project(a).list_position = Some(0);
        assert_eq!(
            catalog.ids(&snapshots, &request),
            vec![a, b],
            "переключение видимости порядок не меняет"
        );
        catalog.project(a).list_position = None;
        request.query = Some("0".into());
        assert_eq!(
            catalog.ids(&snapshots, &request),
            vec![b],
            "запрос по текущим полям"
        );
        request.query = None;

        catalog.project(a).removed_at = Some(UnixMillis(1));
        assert_eq!(
            catalog.ids(&snapshots, &request),
            vec![b],
            "убранный исключён"
        );
        catalog.project(a).removed_at = None;
        let other = catalog.other;
        catalog.project(b).workspace = other;
        assert_eq!(
            catalog.ids(&snapshots, &request),
            vec![a],
            "ушедший исключён"
        );
        catalog.project(b).workspace = catalog.work;

        let fresh = snapshots
            .open(&catalog.state, OWNER, TreeScope::All, catalog.work)
            .unwrap();
        request.snapshot = Some(fresh);
        assert_eq!(
            catalog.ids(&snapshots, &request),
            vec![b, a, c],
            "новый снимок видит C"
        );

        request.order = CatalogOrder::Name;
        let error =
            CatalogView::build(&catalog.state, &snapshots, TreeScope::All, &request).unwrap_err();
        assert_eq!(error.detail_str("reason"), Some("snapshot_needs_picker"));
        request.order = CatalogOrder::Picker;
        request.workspace = catalog.other;
        let error =
            CatalogView::build(&catalog.state, &snapshots, TreeScope::All, &request).unwrap_err();
        assert_eq!(
            error.detail_str("reason"),
            Some("snapshot_workspace_mismatch")
        );
    }

    #[test]
    fn snapshot_limit_close_and_release() {
        let mut catalog = Catalog::new();
        let a = catalog.add("A");
        catalog.add("B");
        let mut snapshots = Snapshots::default();
        let first = snapshots
            .open(&catalog.state, OWNER, TreeScope::All, catalog.work)
            .unwrap();
        catalog.project(a).title = Title::new("Z").unwrap();
        let other = SnapshotOwner(2);
        let rest: Vec<SnapshotId> = (0..7)
            .map(|_| {
                snapshots
                    .open(&catalog.state, other, TreeScope::All, catalog.work)
                    .unwrap()
            })
            .collect();
        let error = snapshots
            .open(&catalog.state, OWNER, TreeScope::All, catalog.work)
            .unwrap_err();
        assert_eq!(error.detail_str("reason"), Some("snapshot_limit"));
        assert_eq!(error.detail("limit"), Some(&8.into()));
        let mut request = catalog.request(CatalogSection::All, CatalogOrder::Picker);
        request.snapshot = Some(first);
        assert_eq!(
            catalog.ids(&snapshots, &request)[0],
            a,
            "первый даёт прежний порядок"
        );

        let error = snapshots.close(OWNER, rest[0]).unwrap_err();
        assert_eq!(
            error.detail_str("reason"),
            Some("snapshot_not_found"),
            "чужой снимок"
        );
        snapshots.close(other, rest[0]).unwrap();
        assert!(
            snapshots
                .open(&catalog.state, OWNER, TreeScope::All, catalog.work)
                .is_ok()
        );
        snapshots.release(other);
        assert_eq!(snapshots.len(), 2);
        let error = CatalogView::build(&catalog.state, &snapshots, TreeScope::All, &{
            let mut request = request.clone();
            request.snapshot = Some(rest[1]);
            request
        })
        .unwrap_err();
        assert_eq!(error.detail_str("reason"), Some("snapshot_not_found"));
    }

    #[test]
    fn snapshot_open_checks_scope() {
        let catalog = Catalog::new();
        let mut snapshots = Snapshots::default();
        let error = snapshots
            .open(
                &catalog.state,
                OWNER,
                TreeScope::Workspace(catalog.other),
                catalog.work,
            )
            .unwrap_err();
        assert_eq!(error.code(), ErrorCode::NotFound);
        assert!(snapshots.is_empty());
    }
}
