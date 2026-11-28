//! Добавление проектов, поиск в папке и открытие проекта (ADR-0025, «Уточнено в P1.7
//! (планирование)», «Добавление и поиск в папке», «Последняя рабочая область проекта и
//! `project.open`», «Имя первой рабочей области», «Имя проекта при совпадении», «Занятый корень»,
//! «Открытие папки»).

use std::path::Path;

use crate::change::Change;
use crate::command::{
    CommandValue, FolderAdded, FolderRefusal, FolderResult, ProjectOpenOutcome, Resolution,
};
use crate::error::{CoreError, Entity, ErrorCode};
use crate::handler::{Ctx, Outcome, default_layout, next_position, open_changes, parse_title};
use crate::ids::{ProjectId, ProjectRootId, WorkbenchId, WorkspaceId};
use crate::model::{Project, ProjectRoot, State, Workbench};
use crate::project_cmd::{Edits, list_changes};
use crate::root::{DEFAULT_BRANCH, ResolvedRoot, RootError, RootProbe};
use crate::title::Title;
use crate::tree::TreeScope;

/// Как папка становится проектом.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// Явное добавление: проект в списке, корень убранного проекта своего воркспейса возвращает
    /// его.
    Add,
    /// Находка поиска: проект вне списка, занятый корень только перечисляется.
    Scan,
}

/// Проект, который дала папка.
struct Added {
    project: ProjectId,
    root: ProjectRootId,
    restored: bool,
}

impl Added {
    fn folder(self, path: &Path) -> FolderAdded {
        FolderAdded {
            path: path.to_path_buf(),
            project: self.project,
            root: self.root,
            restored: self.restored,
        }
    }
}

/// `project.add`. Одна папка отвечает как до P1.7: проект или отказ команды. Несколько папок
/// идут по одной, каждая видит проекты, которые дали предыдущие: ответ перечисляет исход каждой.
pub(crate) fn project_add(
    state: &State,
    workspace: WorkspaceId,
    roots: Vec<Resolution>,
    title: Option<&str>,
    ctx: &mut Ctx<'_>,
) -> Result<Outcome, CoreError> {
    if state.live_workspace(workspace).is_none() {
        return Err(CoreError::not_found(Entity::Workspace, workspace));
    }
    if let [single] = roots.as_slice() {
        let root = single.root.clone()?;
        let (added, changes) = add_root(state, workspace, root, title, Mode::Add, ctx)?;
        return Ok(Outcome::new(
            CommandValue::Project {
                project: added.project,
                root: added.root,
                restored: added.restored,
            },
            changes,
        ));
    }
    let mut batch = Batch::new(state);
    let mut results = Vec::with_capacity(roots.len());
    for Resolution { path, root } in roots {
        let result = root.and_then(|root| batch.add(workspace, root, Mode::Add, ctx));
        results.push(match result {
            Ok(added) => FolderResult::Added(added.folder(&path)),
            Err(error) => FolderResult::Refused(FolderRefusal { path, error }),
        });
    }
    Ok(Outcome::new(
        CommandValue::Added { added: results },
        batch.changes,
    ))
}

/// `project.scan`: новые находки регистрируются вне списка, занятые корни и отказы разрешения
/// перечисляются. Сам поиск ничего не открывает.
pub(crate) fn project_scan(
    state: &State,
    workspace: WorkspaceId,
    finds: Vec<Resolution>,
    truncated: bool,
    ctx: &mut Ctx<'_>,
) -> Result<Outcome, CoreError> {
    if state.live_workspace(workspace).is_none() {
        return Err(CoreError::not_found(Entity::Workspace, workspace));
    }
    let mut batch = Batch::new(state);
    let (mut registered, mut taken, mut failed) = (Vec::new(), Vec::new(), Vec::new());
    for Resolution { path, root } in finds {
        match root.and_then(|root| batch.add(workspace, root, Mode::Scan, ctx)) {
            Ok(added) => registered.push(added.folder(&path)),
            Err(error) if error.code() == ErrorCode::RootTaken => {
                taken.push(FolderRefusal { path, error });
            }
            Err(error) => failed.push(FolderRefusal { path, error }),
        }
    }
    Ok(Outcome::new(
        CommandValue::Scanned {
            registered,
            taken,
            failed,
            truncated,
        },
        batch.changes,
    ))
}

/// Папки одной команды: каждая следующая обрабатывается над состоянием после предыдущих, поэтому
/// видит их имена, позиции и корни.
struct Batch {
    state: State,
    changes: Vec<Change>,
}

impl Batch {
    fn new(state: &State) -> Self {
        Self {
            state: state.clone(),
            changes: Vec::new(),
        }
    }

    fn add(
        &mut self,
        workspace: WorkspaceId,
        root: ResolvedRoot,
        mode: Mode,
        ctx: &mut Ctx<'_>,
    ) -> Result<Added, CoreError> {
        let (added, changes) = add_root(&self.state, workspace, root, None, mode, ctx)?;
        self.state.apply_all(&changes);
        self.changes.extend(changes);
        Ok(added)
    }
}

/// Одна папка живого воркспейса `workspace`. Явное имя проверяется до корня, занятость имени —
/// после корня (P1.1).
fn add_root(
    state: &State,
    workspace: WorkspaceId,
    root: ResolvedRoot,
    title: Option<&str>,
    mode: Mode,
    ctx: &mut Ctx<'_>,
) -> Result<(Added, Vec<Change>), CoreError> {
    let explicit = title.map(parse_title).transpose()?;
    let owner = state
        .roots
        .values()
        .filter(|existing| existing.key == root.key)
        .find_map(|existing| Some((existing.id, state.projects.get(&existing.project)?)));
    if let Some((root_id, owner)) = owner {
        // Повторное добавление пути убранного проекта своего воркспейса возвращает его с прежней
        // видимостью; явное имя при этом не применяется.
        if mode == Mode::Add && owner.workspace == workspace && owner.is_removed() {
            return readd(state, owner, root_id);
        }
        return Err(root_taken(state, &root, owner, ctx.scope));
    }
    let title = match explicit {
        Some(title) => {
            if let Some(taken) = live_namesake(state, workspace, &title) {
                return Err(CoreError::name_taken(Entity::Project, &title, taken.id));
            }
            title
        }
        None => free_title(state, workspace, &default_project_title(&root.path)?),
    };
    let list_position = match mode {
        Mode::Add => Some(next_position(
            state
                .projects
                .values()
                .filter(|project| project.workspace == workspace)
                .filter_map(|project| project.list_position),
            "project_list",
        )?),
        Mode::Scan => None,
    };
    let project = ProjectId::generate(ctx.ids);
    let root_id = ProjectRootId::generate(ctx.ids);
    let change = Change::ProjectInserted {
        project: Project {
            id: project,
            workspace,
            title,
            list_position,
            removed_at: None,
            last_opened_at: None,
            last_workbench: None,
        },
        roots: vec![ProjectRoot {
            id: root_id,
            project,
            path: root.path,
            kind: root.kind,
            key: root.key,
        }],
    };
    let added = Added {
        project,
        root: root_id,
        restored: false,
    };
    Ok((added, vec![change]))
}

/// Отказ `root_taken` с владельцем корня. Признаки владельца — только под областью всех
/// воркспейсов: под областью воркспейса код не раскрывает состояние чужого проекта.
fn root_taken(state: &State, root: &ResolvedRoot, owner: &Project, scope: TreeScope) -> CoreError {
    match scope {
        TreeScope::All => CoreError::root_taken_flagged(
            &root.key,
            owner.id,
            owner.workspace,
            owner.is_removed(),
            state.live_workspace(owner.workspace).is_none(),
        ),
        TreeScope::Workspace(_) => CoreError::root_taken(&root.key, owner.id, owner.workspace),
    }
}

/// Живой проект воркспейса с тем же именем без учёта регистра. Убранные имён не занимают.
fn live_namesake<'a>(
    state: &'a State,
    workspace: WorkspaceId,
    title: &Title,
) -> Option<&'a Project> {
    state.projects.values().find(|project| {
        project.workspace == workspace && !project.is_removed() && project.title.same_name(title)
    })
}

/// Имя по умолчанию, свободное в воркспейсе: само имя, иначе первое свободное `<имя>-2`,
/// `<имя>-3`… Имя с суффиксом длиннее [`Title::MAX_CHARS`] теряет конец основы, а не суффикс.
fn free_title(state: &State, workspace: WorkspaceId, base: &Title) -> Title {
    if live_namesake(state, workspace, base).is_none() {
        return base.clone();
    }
    (2_u64..)
        .find_map(|n| {
            let suffix = format!("-{n}");
            let keep = Title::MAX_CHARS.saturating_sub(suffix.chars().count());
            let stem: String = base.as_str().chars().take(keep).collect();
            Title::new(&format!("{stem}{suffix}"))
                .ok()
                .filter(|title| live_namesake(state, workspace, title).is_none())
        })
        .unwrap_or_else(|| base.clone())
}

/// Имя проекта по умолчанию — последний компонент канонического пути корня.
fn default_project_title(path: &Path) -> Result<Title, CoreError> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            CoreError::invalid_argument(
                "title",
                "title_required",
                format!(
                    "у пути {} нет имени в UTF-8: имя проекта нужно указать явно",
                    path.display()
                ),
            )
        })?;
    parse_title(name)
}

/// Возврат убранного проекта `owner` повторным добавлением его корня `root`: имя проверяется
/// среди живых проектов воркспейса, список уплотняется.
fn readd(
    state: &State,
    owner: &Project,
    root: ProjectRootId,
) -> Result<(Added, Vec<Change>), CoreError> {
    if let Some(taken) = state.projects.values().find(|project| {
        project.id != owner.id
            && project.workspace == owner.workspace
            && !project.is_removed()
            && project.title.same_name(&owner.title)
    }) {
        return Err(CoreError::name_taken(
            Entity::Project,
            &owner.title,
            taken.id,
        ));
    }
    let mut changes = vec![Change::ProjectRestored {
        project: owner.id,
        workspace: owner.workspace,
    }];
    changes.extend(list_changes(state, owner.workspace, &Edits::new()));
    let added = Added {
        project: owner.id,
        root,
        restored: true,
    };
    Ok((added, changes))
}

/// `project.open`: последняя рабочая область проекта, иначе первая по `(position, id)`, иначе
/// новая первая с именем по HEAD. Выбор делает актор: два открытия проекта без областей подряд
/// получают одну область. Каталога корня нет — `folder_missing` без изменений.
pub(crate) fn project_open(
    state: &State,
    project: ProjectId,
    probe: Option<RootProbe>,
    ctx: &mut Ctx<'_>,
) -> Result<Outcome, CoreError> {
    let not_found = || CoreError::not_found(Entity::Project, project);
    let record = state.live_project(project).ok_or_else(not_found)?;
    let workspace = state
        .workspaces
        .get(&record.workspace)
        .ok_or_else(not_found)?;
    let head = match probe {
        Some(RootProbe::Missing) => {
            return Ok(Outcome::new(
                CommandValue::ProjectOpened {
                    project,
                    workbench: None,
                    outcome: ProjectOpenOutcome::FolderMissing,
                },
                Vec::new(),
            ));
        }
        Some(RootProbe::Present { head }) => head,
        None => DEFAULT_BRANCH.to_owned(),
    };
    let existing = record
        .last_workbench
        .filter(|&last| {
            state
                .live_workbench(last)
                .is_some_and(|workbench| workbench.project == project)
        })
        .or_else(|| {
            state
                .workbenches_in_order(project)
                .first()
                .map(|workbench| workbench.id)
        });
    if let Some(workbench) = existing {
        return Ok(Outcome::new(
            CommandValue::ProjectOpened {
                project,
                workbench: Some(workbench),
                outcome: ProjectOpenOutcome::Opened,
            },
            open_changes(state, workspace, record, workbench, ctx),
        ));
    }
    let workbench = WorkbenchId::generate(ctx.ids);
    let mut changes = vec![Change::WorkbenchInserted {
        workbench: Workbench {
            id: workbench,
            project,
            title: workbench_title(&head)?,
            position: 0,
        },
    }];
    changes.extend(default_layout(workbench, ctx)?);
    changes.extend(open_changes(state, workspace, record, workbench, ctx));
    Ok(Outcome::new(
        CommandValue::ProjectOpened {
            project,
            workbench: Some(workbench),
            outcome: ProjectOpenOutcome::NewWorkbench,
        },
        changes,
    ))
}

/// `folder.open`: проект корня `root` в целевом воркспейсе открывается, новый корень становится
/// проектом списка, убранный проект целевого воркспейса возвращается (ADR-0025, «Уточнено в P1.7
/// (планирование)», «Открытие папки»). Корень проекта другого воркспейса в области воркспейса —
/// `root_taken` без изменений при любом состоянии чужого проекта: код его не раскрывает.
pub(crate) fn folder_open(
    state: &State,
    workspace: Option<WorkspaceId>,
    root: ResolvedRoot,
    probe: RootProbe,
    ctx: &mut Ctx<'_>,
) -> Result<Outcome, CoreError> {
    let target = match (workspace, ctx.scope) {
        (Some(workspace), _) | (None, TreeScope::Workspace(workspace)) => workspace,
        (None, TreeScope::All) => state.window.active_workspace.ok_or_else(|| {
            CoreError::invalid_argument(
                "workspace",
                "workspace_required",
                "folder.open: активного воркспейса нет, укажите воркспейс".to_owned(),
            )
        })?,
    };
    if state.live_workspace(target).is_none() {
        return Err(CoreError::not_found(Entity::Workspace, target));
    }
    let present = matches!(probe, RootProbe::Present { .. });
    let owner = state
        .roots
        .values()
        .filter(|existing| existing.key == root.key)
        .find_map(|existing| Some((existing.id, state.projects.get(&existing.project)?)));
    let Some((root_id, owner)) = owner else {
        if !present {
            return Err(RootError::NotFound { path: root.path }.into());
        }
        let (added, changes) = add_root(state, target, root, None, Mode::Add, ctx)?;
        return open_after(
            state,
            changes,
            added.project,
            probe,
            ProjectOpenOutcome::Created,
            ctx,
        );
    };
    let unchanged = |outcome| {
        Ok(Outcome::new(
            CommandValue::ProjectOpened {
                project: owner.id,
                workbench: None,
                outcome,
            },
            Vec::new(),
        ))
    };
    if owner.workspace != target {
        if let TreeScope::Workspace(_) = ctx.scope {
            return Err(CoreError::root_taken(&root.key, owner.id, owner.workspace));
        }
        if state.live_workspace(owner.workspace).is_none() {
            return unchanged(ProjectOpenOutcome::WorkspaceDeleted);
        }
        if owner.is_removed() {
            return unchanged(ProjectOpenOutcome::ChoiceRequired);
        }
    }
    if !present {
        return unchanged(ProjectOpenOutcome::FolderMissing);
    }
    if owner.workspace != target {
        return open_after(
            state,
            Vec::new(),
            owner.id,
            probe,
            ProjectOpenOutcome::OtherWorkspace,
            ctx,
        );
    }
    if owner.is_removed() {
        let (_, changes) = readd(state, owner, root_id)?;
        return open_after(
            state,
            changes,
            owner.id,
            probe,
            ProjectOpenOutcome::Restored,
            ctx,
        );
    }
    open_after(
        state,
        Vec::new(),
        owner.id,
        probe,
        ProjectOpenOutcome::Found,
        ctx,
    )
}

/// `project.open` проекта `project` над состоянием после дельт `changes` той же команды.
fn open_after(
    state: &State,
    mut changes: Vec<Change>,
    project: ProjectId,
    probe: RootProbe,
    outcome: ProjectOpenOutcome,
    ctx: &mut Ctx<'_>,
) -> Result<Outcome, CoreError> {
    let opened = if changes.is_empty() {
        project_open(state, project, Some(probe), ctx)?
    } else {
        let mut next = state.clone();
        next.apply_all(&changes);
        project_open(&next, project, Some(probe), ctx)?
    };
    let workbench = match opened.value {
        CommandValue::ProjectOpened { workbench, .. } => workbench,
        _ => None,
    };
    changes.extend(opened.changes);
    Ok(Outcome::new(
        CommandValue::ProjectOpened {
            project,
            workbench,
            outcome,
        },
        changes,
    ))
}

/// Имя первой рабочей области: имя из HEAD, обрезанное до [`Title::MAX_CHARS`] символов. Имя, не
/// ставшее названием, — [`DEFAULT_BRANCH`].
pub(crate) fn workbench_title(head: &str) -> Result<Title, CoreError> {
    let cut: String = head.chars().take(Title::MAX_CHARS).collect();
    Title::new(&cut).or_else(|_| parse_title(DEFAULT_BRANCH))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use shellio_plugin_api::Registry;

    use super::*;
    use crate::clock::UnixMillis;
    use crate::command::{Command, Io, PreparedCommand};
    use crate::handler::{handle, startup};
    use crate::model::Route;
    use crate::root::{RootError, RootKey, RootKind};
    use crate::scan::{Cancel, Finds};
    use crate::sheet::{Sheet, SheetMarker};
    use crate::test_support::{FakeRootResolver, ManualClock, SequentialIds, registry};

    struct Harness {
        state: State,
        ids: SequentialIds,
        clock: ManualClock,
        resolver: FakeRootResolver,
        registry: Arc<Registry>,
        scope: TreeScope,
        sheet: Option<Sheet>,
    }

    impl Harness {
        fn new() -> Self {
            let mut h = Self {
                state: State::default(),
                ids: SequentialIds::new(),
                clock: ManualClock::new(UnixMillis(1_000)),
                resolver: FakeRootResolver::new()
                    .with_git("/src/repo", "/src/repo/.git")
                    .with_git("/src/repo-wt", "/src/repo/.git")
                    .with(
                        "/src/missing",
                        Err(RootError::NotFound {
                            path: "/src/missing".into(),
                        }),
                    ),
                registry: registry(),
                scope: TreeScope::All,
                sheet: None,
            };
            let mut ctx = Ctx::new(&h.clock, &mut h.ids, &h.registry);
            if let Some(outcome) = startup(&h.state, &mut ctx).unwrap() {
                h.state.apply_all(&outcome.changes);
            }
            h
        }

        fn main(&self) -> WorkspaceId {
            self.state.workspaces_in_order()[0].id
        }

        fn command(&mut self, command: Command) -> Result<Outcome, CoreError> {
            let scope = command.in_scope(self.scope);
            scope.precheck()?;
            let prepared = command.prepare(&Io::new(&self.resolver, &Cancel::new()))?;
            scope.check(&self.state)?;
            self.handle(prepared)
        }

        fn handle(&mut self, prepared: PreparedCommand) -> Result<Outcome, CoreError> {
            let before = self.state.clone();
            let mut ctx = Ctx::new(&self.clock, &mut self.ids, &self.registry)
                .with_scope(self.scope)
                .with_sheet(self.sheet.as_ref());
            let result = handle(&self.state, prepared, &mut ctx);
            match &result {
                Ok(outcome) => {
                    self.state.apply_all(&outcome.changes);
                    assert_eq!(self.state.check_invariants(), Vec::new());
                }
                Err(_) => assert_eq!(self.state, before),
            }
            result
        }

        fn add(&mut self, workspace: WorkspaceId, roots: &[&str]) -> CommandValue {
            self.command(Command::ProjectAdd {
                workspace,
                roots: roots.iter().map(PathBuf::from).collect(),
                title: None,
            })
            .unwrap()
            .value
        }

        fn add_one(&mut self, workspace: WorkspaceId, path: &str) -> ProjectId {
            match self.add(workspace, &[path]) {
                CommandValue::Project { project, .. } => project,
                other => panic!("неожиданное значение {other:?}"),
            }
        }

        fn workspace(&mut self, name: &str) -> WorkspaceId {
            match self
                .command(Command::WorkspaceCreate { title: name.into() })
                .unwrap()
                .value
            {
                CommandValue::Workspace { workspace } => workspace,
                other => panic!("неожиданное значение {other:?}"),
            }
        }

        fn title(&self, project: ProjectId) -> &str {
            self.state.projects[&project].title.as_str()
        }

        fn open(&mut self, project: ProjectId, probe: Option<RootProbe>) -> Outcome {
            self.handle(PreparedCommand::ProjectOpen { project, probe })
                .unwrap()
        }

        fn present(head: &str) -> Option<RootProbe> {
            Some(RootProbe::Present { head: head.into() })
        }
    }

    fn reason(error: &CoreError) -> Option<&str> {
        error.detail_str("reason")
    }

    fn folders(value: CommandValue) -> Vec<FolderResult> {
        match value {
            CommandValue::Added { added } => added,
            other => panic!("неожиданное значение {other:?}"),
        }
    }

    #[test]
    fn several_folders_are_added_one_by_one_with_their_own_outcomes() {
        let mut h = Harness::new();
        let main = h.main();
        let results = folders(h.add(
            main,
            &[
                "/src/a",
                "/src/missing",
                "/src/repo",
                "/src/repo-wt",
                "/b/a",
            ],
        ));
        let [
            FolderResult::Added(a),
            FolderResult::Refused(missing),
            FolderResult::Added(repo),
            FolderResult::Refused(worktree),
            FolderResult::Added(second_a),
        ] = results.as_slice()
        else {
            panic!("неожиданные исходы {results:?}");
        };
        assert_eq!(missing.error.code(), ErrorCode::InvalidArgument);
        assert_eq!(reason(&missing.error), Some("path_not_found"));
        // Worktree того же репозитория занята проектом, который дала папка той же команды.
        assert_eq!(worktree.error.code(), ErrorCode::RootTaken);
        assert_eq!(
            worktree.error.detail_str("project"),
            Some(repo.project.to_string().as_str())
        );
        assert_eq!(worktree.path, PathBuf::from("/src/repo-wt"));
        // Имя по умолчанию, занятое предыдущей папкой, получает суффикс.
        assert_eq!(h.title(a.project), "a");
        assert_eq!(h.title(second_a.project), "a-2");
        // Явно добавленные папки — в списке, по порядку.
        let positions: Vec<_> = [a, repo, second_a]
            .iter()
            .map(|added| h.state.projects[&added.project].list_position)
            .collect();
        assert_eq!(positions, [Some(0), Some(1), Some(2)]);
    }

    #[test]
    fn default_name_takes_first_free_suffix_and_explicit_name_is_refused() {
        let mut h = Harness::new();
        let main = h.main();
        let first = h.add_one(main, "/src/app");
        let second = h.add_one(main, "/x/APP");
        let third = h.add_one(main, "/y/app");
        assert_eq!(
            [h.title(first), h.title(second), h.title(third)],
            ["app", "APP-2", "app-3"]
        );
        let error = h
            .command(Command::ProjectAdd {
                workspace: main,
                roots: vec!["/z/other".into()],
                title: Some("App-2".into()),
            })
            .unwrap_err();
        assert_eq!(error.code(), ErrorCode::NameTaken);
        // Убранный проект имени не занимает.
        h.state.projects.get_mut(&second).unwrap().removed_at = Some(UnixMillis(5));
        let fourth = h.add_one(main, "/w/app");
        assert_eq!(h.title(fourth), "app-2");
    }

    #[test]
    fn suffixed_name_beyond_max_chars_loses_end_of_stem() {
        let mut h = Harness::new();
        let main = h.main();
        let long = "ж".repeat(Title::MAX_CHARS);
        h.add_one(main, &format!("/a/{long}"));
        let second = h.add_one(main, &format!("/b/{long}"));
        let name = h.title(second);
        assert_eq!(name.chars().count(), Title::MAX_CHARS);
        assert!(name.ends_with("ж-2"));
    }

    #[test]
    fn root_taken_carries_owner_flags_only_under_all() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let owner = h.add_one(work, "/src/repo");
        h.state.projects.get_mut(&owner).unwrap().removed_at = Some(UnixMillis(5));

        let add = || Command::ProjectAdd {
            workspace: main,
            roots: vec!["/src/repo-wt".into()],
            title: None,
        };
        let error = h.command(add()).unwrap_err();
        assert_eq!(error.code(), ErrorCode::RootTaken);
        assert_eq!(error.detail("removed"), Some(&true.into()));
        assert_eq!(error.detail("workspace_deleted"), Some(&false.into()));

        h.state.workspaces.get_mut(&work).unwrap().deleted_at = Some(UnixMillis(6));
        let error = h.command(add()).unwrap_err();
        assert_eq!(error.detail("workspace_deleted"), Some(&true.into()));

        h.scope = TreeScope::Workspace(main);
        let error = h.command(add()).unwrap_err();
        assert_eq!(error.code(), ErrorCode::RootTaken);
        assert_eq!(error.detail("removed"), None);
        assert_eq!(error.detail("workspace_deleted"), None);
        assert_eq!(
            error.detail_str("workspace"),
            Some(work.to_string().as_str())
        );
    }

    #[test]
    fn repeated_path_of_removed_project_restores_it_in_a_batch() {
        let mut h = Harness::new();
        let main = h.main();
        let removed = h.add_one(main, "/src/old");
        h.add_one(main, "/src/live");
        h.state.projects.get_mut(&removed).unwrap().removed_at = Some(UnixMillis(5));
        let results = folders(h.add(main, &["/src/old", "/src/new"]));
        let [FolderResult::Added(old), FolderResult::Added(new)] = results.as_slice() else {
            panic!("неожиданные исходы {results:?}");
        };
        assert_eq!((old.project, old.restored), (removed, true));
        assert!(!new.restored);
        assert!(!h.state.projects[&removed].is_removed());
    }

    fn scan(
        h: &mut Harness,
        workspace: WorkspaceId,
    ) -> (
        Vec<FolderAdded>,
        Vec<FolderRefusal>,
        Vec<FolderRefusal>,
        bool,
    ) {
        match h
            .command(Command::ProjectScan {
                workspace,
                path: "/src".into(),
            })
            .unwrap()
            .value
        {
            CommandValue::Scanned {
                registered,
                taken,
                failed,
                truncated,
            } => (registered, taken, failed, truncated),
            other => panic!("неожиданное значение {other:?}"),
        }
    }

    #[test]
    fn scan_registers_new_finds_off_the_list_and_lists_taken_and_failed() {
        let mut h = Harness::new();
        let main = h.main();
        h.resolver = h
            .resolver
            .clone()
            .with_git("/src/known", "/src/known/.git")
            .with(
                "/src/broken",
                Err(RootError::GitLinkInvalid {
                    path: "/src/broken/.git".into(),
                }),
            )
            .with_scan(
                "/src",
                Finds {
                    paths: [
                        "/src/repo",
                        "/src/repo-wt",
                        "/src/known",
                        "/src/broken",
                        "/src/x/repo",
                    ]
                    .map(PathBuf::from)
                    .to_vec(),
                    truncated: true,
                },
            );
        let known = h.add_one(main, "/src/known");
        let revision_changes = h.state.projects.len();
        let (registered, taken, failed, truncated) = scan(&mut h, main);
        assert!(truncated);
        let paths: Vec<_> = registered.iter().map(|added| added.path.clone()).collect();
        assert_eq!(
            paths,
            [PathBuf::from("/src/repo"), PathBuf::from("/src/x/repo")]
        );
        for added in &registered {
            assert_eq!(h.state.projects[&added.project].list_position, None);
        }
        assert_eq!(h.title(registered[1].project), "repo-2");
        let taken: Vec<_> = taken
            .iter()
            .map(|refusal| {
                (
                    refusal.path.clone(),
                    refusal.error.detail_str("project").map(str::to_owned),
                )
            })
            .collect();
        assert_eq!(
            taken,
            [
                (
                    PathBuf::from("/src/repo-wt"),
                    Some(registered[0].project.to_string())
                ),
                (PathBuf::from("/src/known"), Some(known.to_string())),
            ]
        );
        assert_eq!(failed.len(), 1);
        assert_eq!(reason(&failed[0].error), Some("git_link_invalid"));
        assert_eq!(h.state.projects.len(), revision_changes + 2);

        // Повтор ничего не регистрирует и ничего не меняет.
        let before = h.state.clone();
        let (registered, taken, _, _) = scan(&mut h, main);
        assert!(registered.is_empty());
        assert_eq!(taken.len(), 4);
        assert_eq!(h.state, before);
    }

    #[test]
    fn open_goes_to_last_then_first_then_new_workbench_named_by_head() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let project = h.add_one(work, "/src/repo");

        // Новая первая область с именем ветки, окно переходит в воркспейс проекта.
        let outcome = h.open(project, Harness::present("feature/sso"));
        let CommandValue::ProjectOpened {
            workbench: Some(first),
            outcome: ProjectOpenOutcome::NewWorkbench,
            ..
        } = outcome.value
        else {
            panic!("неожиданное значение {:?}", outcome.value);
        };
        assert_eq!(h.state.workbenches[&first].title.as_str(), "feature/sso");
        assert!(h.state.layouts.contains_key(&first));
        assert_eq!(h.state.window.active_workspace, Some(work));
        assert_eq!(h.state.window.route, Route::Workbench(first));
        assert_eq!(h.state.projects[&project].last_workbench, Some(first));
        assert_eq!(
            h.state.projects[&project].last_opened_at,
            Some(UnixMillis(1_000))
        );

        // Повтор открывает ту же область без изменений.
        let again = h.open(project, Harness::present("other"));
        assert!(again.changes.is_empty());
        assert!(matches!(
            again.value,
            CommandValue::ProjectOpened { workbench: Some(id), outcome: ProjectOpenOutcome::Opened, .. } if id == first
        ));

        // Последняя область проекта.
        let second = match h
            .command(Command::WorkbenchCreate {
                project,
                title: "Ревью".into(),
            })
            .unwrap()
            .value
        {
            CommandValue::Workbench { workbench } => workbench,
            other => panic!("неожиданное значение {other:?}"),
        };
        h.command(Command::WorkbenchOpen { workbench: second })
            .unwrap();
        h.command(Command::WindowFocusWorkspace { workspace: main })
            .unwrap();
        h.open(project, None);
        assert_eq!(h.state.window.route, Route::Workbench(second));

        // Без последней — первая по (position, id).
        h.state.projects.get_mut(&project).unwrap().last_workbench = None;
        h.command(Command::WindowFocusWorkspace { workspace: main })
            .unwrap();
        h.open(project, None);
        assert_eq!(h.state.window.route, Route::Workbench(first));
    }

    #[test]
    fn two_opens_of_project_without_workbenches_share_one_workbench() {
        let mut h = Harness::new();
        let main = h.main();
        let project = h.add_one(main, "/src/repo");
        let first = h.open(project, Harness::present("main"));
        let second = h.open(project, Harness::present("main"));
        let workbench = |outcome: &Outcome| match outcome.value {
            CommandValue::ProjectOpened { workbench, .. } => workbench,
            _ => None,
        };
        assert_eq!(workbench(&first), workbench(&second));
        assert_eq!(h.state.workbenches_in_order(project).len(), 1);
    }

    #[test]
    fn open_of_missing_folder_changes_nothing() {
        let mut h = Harness::new();
        let main = h.main();
        let project = h.add_one(main, "/src/repo");
        let before = h.state.clone();
        let outcome = h.open(project, Some(RootProbe::Missing));
        assert_eq!(
            outcome.value,
            CommandValue::ProjectOpened {
                project,
                workbench: None,
                outcome: ProjectOpenOutcome::FolderMissing,
            }
        );
        assert!(outcome.changes.is_empty());
        assert_eq!(h.state, before);
    }

    #[test]
    fn open_of_removed_or_foreign_project_is_not_found() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let removed = h.add_one(main, "/src/old");
        let foreign = h.add_one(work, "/src/repo");
        h.state.projects.get_mut(&removed).unwrap().removed_at = Some(UnixMillis(5));
        let error = h
            .handle(PreparedCommand::ProjectOpen {
                project: removed,
                probe: None,
            })
            .unwrap_err();
        assert_eq!(error.code(), ErrorCode::NotFound);
        h.scope = TreeScope::Workspace(main);
        let error = h
            .command(Command::ProjectOpen { project: foreign })
            .unwrap_err();
        assert_eq!(error.code(), ErrorCode::NotFound);
    }

    #[test]
    fn open_into_other_workspace_with_open_sheet_is_refused() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let here = h.add_one(main, "/src/here");
        let there = h.add_one(work, "/src/repo");
        h.sheet = Some(Sheet {
            marker: SheetMarker(1),
            projects: Default::default(),
        });
        let error = h
            .handle(PreparedCommand::ProjectOpen {
                project: there,
                probe: None,
            })
            .unwrap_err();
        assert_eq!(reason(&error), Some("sheet_open"));
        assert_eq!(error.detail_str("field"), Some("project"));
        // Открытие в своём воркспейсе воркспейс не меняет и проходит.
        h.open(here, None);
        assert_eq!(h.state.window.active_workspace, Some(main));
    }

    fn folder(h: &mut Harness, path: &str) -> Result<Outcome, CoreError> {
        h.command(Command::FolderOpen {
            path: path.into(),
            workspace: None,
        })
    }

    fn opened(outcome: &Outcome) -> (ProjectId, Option<WorkbenchId>, ProjectOpenOutcome) {
        match outcome.value {
            CommandValue::ProjectOpened {
                project,
                workbench,
                outcome,
            } => (project, workbench, outcome),
            ref other => panic!("неожиданное значение {other:?}"),
        }
    }

    #[test]
    fn folder_open_creates_then_finds_then_restores_in_active_workspace() {
        let mut h = Harness::new();
        h.resolver = h.resolver.clone().with_probe(
            "/src/repo",
            RootProbe::Present {
                head: "topic/x".into(),
            },
        );
        let main = h.main();
        let created = folder(&mut h, "/src/repo").unwrap();
        let (project, workbench, outcome) = opened(&created);
        assert_eq!(outcome, ProjectOpenOutcome::Created);
        let workbench = workbench.unwrap();
        assert_eq!(h.state.projects[&project].workspace, main);
        assert!(h.state.projects[&project].list_position.is_some());
        assert_eq!(h.state.workbenches[&workbench].title.as_str(), "topic/x");
        assert_eq!(h.state.window.route, Route::Workbench(workbench));

        // Повтор с тем же корнем, в том числе через worktree того же репозитория: те же id, новой
        // записи нет.
        for path in ["/src/repo", "/src/repo-wt"] {
            let again = folder(&mut h, path).unwrap();
            assert_eq!(
                opened(&again),
                (project, Some(workbench), ProjectOpenOutcome::Found)
            );
            assert!(again.changes.is_empty(), "{:?}", again.changes);
        }
        assert_eq!(h.state.projects.len(), 1);

        let hidden = h.state.projects[&project].list_position;
        h.state.projects.get_mut(&project).unwrap().removed_at = Some(UnixMillis(5));
        let restored = folder(&mut h, "/src/repo").unwrap();
        assert_eq!(
            opened(&restored),
            (project, Some(workbench), ProjectOpenOutcome::Restored)
        );
        assert!(!h.state.projects[&project].is_removed());
        assert_eq!(h.state.projects[&project].list_position, hidden);
    }

    #[test]
    fn folder_open_of_foreign_root_hides_its_state_under_workspace_scope() {
        #[derive(Clone, Copy, Debug)]
        enum Foreign {
            Live,
            Removed,
            Deleted,
        }
        for state in [Foreign::Live, Foreign::Removed, Foreign::Deleted] {
            for scope_all in [true, false] {
                let mut h = Harness::new();
                let main = h.main();
                let work = h.workspace("Работа");
                let foreign = h.add_one(work, "/src/repo");
                match state {
                    Foreign::Live => {}
                    Foreign::Removed => {
                        h.state.projects.get_mut(&foreign).unwrap().removed_at =
                            Some(UnixMillis(5));
                    }
                    Foreign::Deleted => {
                        h.state.projects.get_mut(&foreign).unwrap().removed_at =
                            Some(UnixMillis(5));
                        h.state.workspaces.get_mut(&work).unwrap().deleted_at = Some(UnixMillis(6));
                    }
                }
                assert_eq!(h.state.window.active_workspace, Some(main));
                let before = h.state.clone();
                h.scope = if scope_all {
                    TreeScope::All
                } else {
                    TreeScope::Workspace(main)
                };
                let result = folder(&mut h, "/src/repo");
                let label = format!("{state:?}, all: {scope_all}");
                if !scope_all {
                    let error = result.unwrap_err();
                    assert_eq!(error.code(), ErrorCode::RootTaken, "{label}");
                    assert_eq!(error.detail_str("reason"), None, "{label}");
                    assert_eq!(
                        error.detail_str("project"),
                        Some(foreign.to_string().as_str()),
                        "{label}"
                    );
                    assert_eq!(
                        error.detail_str("workspace"),
                        Some(work.to_string().as_str()),
                        "{label}"
                    );
                    assert_eq!(error.detail("removed"), None, "{label}");
                    assert_eq!(error.detail("workspace_deleted"), None, "{label}");
                    continue;
                }
                let outcome = result.unwrap();
                let (project, workbench, code) = opened(&outcome);
                assert_eq!(project, foreign, "{label}");
                match state {
                    Foreign::Live => {
                        assert_eq!(code, ProjectOpenOutcome::OtherWorkspace);
                        assert_eq!(h.state.window.active_workspace, Some(work));
                        assert_eq!(h.state.window.route, Route::Workbench(workbench.unwrap()));
                    }
                    Foreign::Removed | Foreign::Deleted => {
                        let expected = match state {
                            Foreign::Removed => ProjectOpenOutcome::ChoiceRequired,
                            _ => ProjectOpenOutcome::WorkspaceDeleted,
                        };
                        assert_eq!(code, expected, "{label}");
                        assert_eq!(workbench, None, "{label}");
                        assert!(outcome.changes.is_empty(), "{label}");
                        assert_eq!(h.state, before, "{label}");
                    }
                }
            }
        }
    }

    #[test]
    fn folder_open_of_missing_folder_changes_nothing() {
        let mut h = Harness::new();
        let main = h.main();
        let known = h.add_one(main, "/src/known");
        h.resolver = h
            .resolver
            .clone()
            .with_probe("/src/known", RootProbe::Missing)
            .with_probe("/src/gone", RootProbe::Missing);
        let outcome = folder(&mut h, "/src/known").unwrap();
        assert_eq!(
            opened(&outcome),
            (known, None, ProjectOpenOutcome::FolderMissing)
        );
        assert!(outcome.changes.is_empty());
        let error = folder(&mut h, "/src/gone").unwrap_err();
        assert_eq!(reason(&error), Some("path_not_found"));
        let error = folder(&mut h, "/src/missing").unwrap_err();
        assert_eq!(reason(&error), Some("path_not_found"));
    }

    #[test]
    fn folder_open_goes_to_given_workspace_and_refuses_switch_with_open_sheet() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let outcome = h
            .command(Command::FolderOpen {
                path: "/src/there".into(),
                workspace: Some(work),
            })
            .unwrap();
        let (there, _, code) = opened(&outcome);
        assert_eq!(code, ProjectOpenOutcome::Created);
        assert_eq!(h.state.projects[&there].workspace, work);
        h.command(Command::WindowFocusWorkspace { workspace: main })
            .unwrap();
        h.sheet = Some(Sheet {
            marker: SheetMarker(1),
            projects: Default::default(),
        });
        let before = h.state.clone();
        let error = folder(&mut h, "/src/there").unwrap_err();
        assert_eq!(reason(&error), Some("sheet_open"));
        assert_eq!(error.detail_str("field"), Some("path"));
        assert_eq!(h.state, before);
        // Папка своего воркспейса воркспейс не меняет и проходит при открытом sheet.
        let (_, _, code) = opened(&folder(&mut h, "/src/here").unwrap());
        assert_eq!(code, ProjectOpenOutcome::Created);
        assert_eq!(h.state.window.active_workspace, Some(main));
    }

    #[test]
    fn workbench_title_falls_back_to_main_and_is_cut_to_max_chars() {
        assert_eq!(workbench_title("dev").unwrap().as_str(), "dev");
        assert_eq!(workbench_title("").unwrap().as_str(), DEFAULT_BRANCH);
        let long = "ветка".repeat(100);
        assert_eq!(
            workbench_title(&long).unwrap().as_str().chars().count(),
            Title::MAX_CHARS
        );
    }

    #[test]
    fn resolved_root_of_fake_is_folder_by_default() {
        let resolver = FakeRootResolver::new();
        let root =
            crate::root::RootResolver::resolve(&resolver, std::path::Path::new("/a")).unwrap();
        assert_eq!(
            (root.kind, root.key),
            (RootKind::Folder, RootKey::new("/a"))
        );
    }
}
