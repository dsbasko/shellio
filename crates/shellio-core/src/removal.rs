//! «Убрать», «вернуть», «забыть» и удаление воркспейса (ADR-0025, «Уточнено в P1.7
//! (планирование)», «Убрать, вернуть, забыть», «Удаление и возврат воркспейса»).

use std::collections::BTreeSet;

use crate::change::Change;
use crate::command::{Blocked, CommandValue, MemberState, SetAction, SetMember, scoped_project};
use crate::error::{CoreError, Entity};
use crate::handler::{Ctx, Outcome, workspace_route};
use crate::ids::{ProjectId, WorkbenchId, WorkspaceId};
use crate::model::{Route, State};
use crate::project_cmd::{Edits, check_scope, distinct, list_changes};
use crate::tree::TreeScope;

/// Набор массовой команды после проверки области: воркспейс набора, существующие участники по
/// порядку запроса и исчезнувшие.
struct Members {
    workspace: Option<WorkspaceId>,
    present: Vec<ProjectId>,
    missing: Vec<ProjectId>,
}

/// Проверка набора: не пуст, каждый проект в области, существующие — в одном воркспейсе. Чужой
/// проект в области воркспейса неотличим от несуществующего (`not_found`). В области всех
/// воркспейсов проект, которого нет или чей воркспейс удалён, — исчезнувший участник.
fn members(
    state: &State,
    scope: TreeScope,
    action: SetAction,
    projects: Vec<ProjectId>,
) -> Result<Members, CoreError> {
    let projects = distinct(projects);
    check_scope(state, scope)?;
    if projects.is_empty() {
        return Err(CoreError::projects_empty(action.command()));
    }
    let mut set = Members {
        workspace: None,
        present: Vec::new(),
        missing: Vec::new(),
    };
    for project in projects {
        scoped_project(state, scope, project)?;
        let Some(record) = state
            .projects
            .get(&project)
            .filter(|record| state.live_workspace(record.workspace).is_some())
        else {
            set.missing.push(project);
            continue;
        };
        if *set.workspace.get_or_insert(record.workspace) != record.workspace {
            return Err(CoreError::workspaces_mixed(action.command()));
        }
        set.present.push(project);
    }
    Ok(set)
}

fn member(project: ProjectId, state: MemberState) -> SetMember {
    SetMember { project, state }
}

/// `project.remove`, `project.restore` и `project.forget`.
pub(crate) fn project_set(
    state: &State,
    action: SetAction,
    projects: Vec<ProjectId>,
    preview: bool,
    ctx: &Ctx<'_>,
) -> Result<Outcome, CoreError> {
    let set = members(state, ctx.scope, action, projects)?;
    match action {
        SetAction::Remove | SetAction::Restore => visibility(state, action, &set, preview, ctx),
        SetAction::Forget => forget(state, &set, preview, ctx),
    }
}

/// Убрать или вернуть: участники, которые пройдут, и не проходящие с причиной.
fn split(state: &State, action: SetAction, set: &Members) -> (Vec<ProjectId>, Vec<SetMember>) {
    let mut ready = Vec::new();
    let mut refused: Vec<SetMember> = set
        .missing
        .iter()
        .map(|&project| member(project, MemberState::Missing))
        .collect();
    for &project in &set.present {
        let Some(record) = state.projects.get(&project) else {
            refused.push(member(project, MemberState::Missing));
            continue;
        };
        let target = match action {
            SetAction::Remove => !record.is_removed(),
            SetAction::Restore | SetAction::Forget => record.is_removed(),
        };
        if !target {
            refused.push(member(project, MemberState::Unchanged));
            continue;
        }
        if action == SetAction::Restore {
            // Имя занято живым проектом воркспейса или уже принятым участником этого возврата.
            let taken = state.projects.values().any(|other| {
                other.id != project
                    && other.workspace == record.workspace
                    && (!other.is_removed() || ready.contains(&other.id))
                    && other.title.same_name(&record.title)
            });
            if taken {
                refused.push(member(project, MemberState::NameTaken));
                continue;
            }
        }
        ready.push(project);
    }
    (ready, refused)
}

fn visibility(
    state: &State,
    action: SetAction,
    set: &Members,
    preview: bool,
    ctx: &Ctx<'_>,
) -> Result<Outcome, CoreError> {
    let (ready, refused) = split(state, action, set);
    if preview {
        return Ok(Outcome::new(
            CommandValue::Composition { ready, refused },
            Vec::new(),
        ));
    }
    if !refused.is_empty() {
        return Err(CoreError::set_changed(action.command(), &refused));
    }
    let Some(workspace) = set.workspace else {
        return Ok(Outcome::unchanged());
    };
    let at = ctx.clock.now();
    let mut changes: Vec<Change> = ready
        .iter()
        .map(|&project| match action {
            SetAction::Remove => Change::ProjectRemoved {
                project,
                workspace,
                at,
            },
            SetAction::Restore | SetAction::Forget => {
                Change::ProjectRestored { project, workspace }
            }
        })
        .collect();
    let value = match action {
        SetAction::Remove => CommandValue::Removed { removed: ready },
        SetAction::Restore | SetAction::Forget => {
            changes.extend(list_changes(state, workspace, &Edits::new()));
            CommandValue::Restored { restored: ready }
        }
    };
    Ok(Outcome::new(value, changes))
}

fn forget(
    state: &State,
    set: &Members,
    preview: bool,
    ctx: &Ctx<'_>,
) -> Result<Outcome, CoreError> {
    let mut refused: Vec<SetMember> = set
        .missing
        .iter()
        .map(|&project| member(project, MemberState::Missing))
        .collect();
    let mut free = Vec::new();
    let mut blocked = Vec::new();
    for &project in &set.present {
        if !state
            .projects
            .get(&project)
            .is_some_and(|record| record.is_removed())
        {
            refused.push(member(project, MemberState::NotRemoved));
            continue;
        }
        let causes = ctx.causes.forget_obstacles(project);
        if causes.is_empty() {
            free.push(project);
        } else {
            blocked.push(Blocked { project, causes });
        }
    }
    if preview {
        return Ok(Outcome::new(
            CommandValue::ForgetPreview {
                free,
                blocked,
                refused,
            },
            Vec::new(),
        ));
    }
    if !refused.is_empty() {
        return Err(CoreError::set_changed(
            SetAction::Forget.command(),
            &refused,
        ));
    }
    if let ([], [single]) = (free.as_slice(), blocked.as_slice()) {
        return Err(CoreError::forget_blocked(single.project, &single.causes));
    }
    let kept = blocked.into_iter().map(|blocked| blocked.project).collect();
    let Some(workspace) = set.workspace.filter(|_| !free.is_empty()) else {
        return Ok(Outcome::new(
            CommandValue::Forgotten {
                forgotten: free,
                kept,
            },
            Vec::new(),
        ));
    };
    let changes = forget_changes(state, workspace, &free);
    Ok(Outcome::new(
        CommandValue::Forgotten {
            forgotten: free,
            kept,
        },
        changes,
    ))
}

/// Дельты стирания проектов `forgotten` воркспейса `workspace`: мягкие ссылки и маршрут окна,
/// уплотнение списка без стёртых, затем сами записи.
fn forget_changes(state: &State, workspace: WorkspaceId, forgotten: &[ProjectId]) -> Vec<Change> {
    let gone: BTreeSet<WorkbenchId> = state
        .workbenches
        .values()
        .filter(|workbench| forgotten.contains(&workbench.project))
        .map(|workbench| workbench.id)
        .collect();
    let mut changes = Vec::new();
    if let Some(record) = state.workspaces.get(&workspace) {
        let mut fixed = record.clone();
        if fixed
            .last_workbench
            .is_some_and(|last| gone.contains(&last))
        {
            fixed.last_workbench = None;
            changes.push(Change::WorkspaceLastWorkbenchSet {
                workspace,
                workbench: None,
            });
        }
        if let Route::Workbench(open) = state.window.route
            && gone.contains(&open)
            && state.window.active_workspace == Some(workspace)
        {
            changes.push(Change::WindowSet {
                active: workspace,
                route: workspace_route(state, &fixed),
            });
        }
    }
    let edits: Edits = forgotten.iter().map(|&project| (project, None)).collect();
    changes.extend(
        list_changes(state, workspace, &edits)
            .into_iter()
            .filter(|change| {
                !matches!(change, Change::ProjectPositionSet { project, .. } if forgotten.contains(project))
            }),
    );
    changes.extend(
        forgotten
            .iter()
            .map(|&project| Change::ProjectForgotten { project, workspace }),
    );
    changes
}

/// `workspace.delete`: пустой воркспейс без препятствий у убранных проектов, не последний.
/// Удаление активного фокусирует первый неудалённый по `(position, id)`.
pub(crate) fn workspace_delete(
    state: &State,
    workspace: WorkspaceId,
    ctx: &Ctx<'_>,
) -> Result<Outcome, CoreError> {
    if state.live_workspace(workspace).is_none() {
        return Err(CoreError::not_found(Entity::Workspace, workspace));
    }
    let projects = || {
        state
            .projects
            .values()
            .filter(move |project| project.workspace == workspace)
    };
    if projects().any(|project| !project.is_removed()) {
        return Err(CoreError::workspace_not_empty(workspace));
    }
    let causes: Vec<_> = projects()
        .flat_map(|project| ctx.causes.forget_obstacles(project.id))
        .collect();
    if !causes.is_empty() {
        return Err(CoreError::delete_blocked(workspace, &causes));
    }
    let Some(next) = state
        .workspaces_in_order()
        .into_iter()
        .find(|other| other.id != workspace)
    else {
        return Err(CoreError::last_workspace(workspace));
    };
    let mut changes = vec![Change::WorkspaceDeleted {
        workspace,
        at: ctx.clock.now(),
    }];
    changes.extend(workspace_positions(state));
    if state.window.active_workspace == Some(workspace) {
        changes.push(Change::WindowSet {
            active: next.id,
            route: workspace_route(state, next),
        });
    }
    Ok(Outcome::new(CommandValue::None, changes))
}

/// `workspace.restore`: имя не занято неудалённым воркспейсом. Неудалённый воркспейс — без
/// изменений.
pub(crate) fn workspace_restore(
    state: &State,
    workspace: WorkspaceId,
) -> Result<Outcome, CoreError> {
    let record = state
        .workspaces
        .get(&workspace)
        .ok_or_else(|| CoreError::not_found(Entity::Workspace, workspace))?;
    if !record.is_deleted() {
        return Ok(Outcome::unchanged());
    }
    if let Some(taken) = state.workspaces.values().find(|other| {
        other.id != workspace && !other.is_deleted() && other.title.same_name(&record.title)
    }) {
        return Err(CoreError::name_taken(
            Entity::Workspace,
            &record.title,
            taken.id,
        ));
    }
    let mut changes = vec![Change::WorkspaceRestored { workspace }];
    changes.extend(workspace_positions(state));
    Ok(Outcome::new(CommandValue::None, changes))
}

/// Уплотнение порядка воркспейсов.
fn workspace_positions(state: &State) -> Vec<Change> {
    state
        .compact_workspaces()
        .into_iter()
        .filter_map(|(workspace, to)| {
            Some(Change::WorkspacePositionSet {
                workspace,
                from: state.workspaces.get(&workspace)?.position,
                to,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use shellio_plugin_api::Registry;

    use super::*;
    use crate::causes::{Cause, CauseKind, CauseProvider, Causes};
    use crate::clock::UnixMillis;
    use crate::command::Command;
    use crate::error::ErrorCode;
    use crate::handler::{handle, startup};
    use crate::ids::PanelId;
    use crate::test_support::{FakeRootResolver, ManualClock, SequentialIds, registry};

    struct Harness {
        state: State,
        ids: SequentialIds,
        clock: ManualClock,
        resolver: FakeRootResolver,
        registry: Arc<Registry>,
        scope: TreeScope,
        causes: Causes,
    }

    impl Harness {
        fn new() -> Self {
            let mut resolver = FakeRootResolver::new();
            for name in ["a", "b", "c", "d", "x"] {
                let path = format!("/src/{name}");
                resolver = resolver.with_git(&path, format!("{path}/.git"));
            }
            let mut h = Self {
                state: State::default(),
                ids: SequentialIds::new(),
                clock: ManualClock::new(UnixMillis(1_000)),
                resolver,
                registry: registry(),
                scope: TreeScope::All,
                causes: Causes::default(),
            };
            h.boot();
            h
        }

        /// Внутренние команды запуска ядра: как при новом запуске владельца.
        fn boot(&mut self) {
            let mut ctx = Ctx::new(&self.clock, &mut self.ids, &self.registry);
            if let Some(outcome) = startup(&self.state, &mut ctx).unwrap() {
                self.state.apply_all(&outcome.changes);
            }
        }

        fn main(&self) -> WorkspaceId {
            self.state.workspaces_in_order()[0].id
        }

        fn run(&mut self, command: Command) -> Result<Outcome, CoreError> {
            let scope = command.in_scope(self.scope);
            scope.precheck()?;
            let prepared = command.prepare(&crate::command::Io::new(
                &self.resolver,
                &crate::scan::Cancel::new(),
            ))?;
            scope.check(&self.state)?;
            let mut ctx = Ctx::new(&self.clock, &mut self.ids, &self.registry)
                .with_scope(self.scope)
                .with_causes(&self.causes);
            let outcome = handle(&self.state, prepared, &mut ctx)?;
            self.state.apply_all(&outcome.changes);
            assert_eq!(self.state.check_invariants(), Vec::new());
            Ok(outcome)
        }

        fn ok(&mut self, command: Command) -> Outcome {
            self.run(command).unwrap()
        }

        /// Отказ без изменения состояния.
        fn err(&mut self, command: Command) -> CoreError {
            let before = self.state.clone();
            let error = self.run(command).unwrap_err();
            assert_eq!(self.state, before, "{error}");
            error
        }

        fn add(&mut self, workspace: WorkspaceId, name: &str) -> ProjectId {
            match self
                .ok(Command::ProjectAdd {
                    workspace,
                    roots: vec![format!("/src/{name}").into()],
                    title: None,
                })
                .value
            {
                CommandValue::Project { project, .. } => project,
                other => panic!("неожиданное значение {other:?}"),
            }
        }

        fn workspace(&mut self, name: &str) -> WorkspaceId {
            match self
                .ok(Command::WorkspaceCreate { title: name.into() })
                .value
            {
                CommandValue::Workspace { workspace } => workspace,
                other => panic!("неожиданное значение {other:?}"),
            }
        }

        fn workbench(&mut self, project: ProjectId, name: &str) -> WorkbenchId {
            match self
                .ok(Command::WorkbenchCreate {
                    project,
                    title: name.into(),
                })
                .value
            {
                CommandValue::Workbench { workbench } => workbench,
                other => panic!("неожиданное значение {other:?}"),
            }
        }

        fn open(&mut self, workbench: WorkbenchId) {
            self.ok(Command::WorkbenchOpen { workbench });
        }

        fn focus(&mut self, workspace: WorkspaceId) {
            self.ok(Command::WindowFocusWorkspace { workspace });
        }

        fn remove(&mut self, projects: &[ProjectId]) -> Outcome {
            self.ok(Command::ProjectRemove {
                projects: projects.to_vec(),
                preview: false,
            })
        }

        fn causes(&mut self, causes: Vec<Cause>) {
            self.causes = Causes::default()
                .replaced(CauseProvider::Fixture, causes)
                .unwrap()
                .unwrap_or_default();
        }

        fn panels(&self, workbench: WorkbenchId) -> Vec<PanelId> {
            self.state
                .workbench_panels(workbench)
                .map(|panel| panel.id)
                .collect()
        }
    }

    fn cause(id: &str, kind: CauseKind, project: ProjectId, related: &[ProjectId]) -> Cause {
        Cause {
            id: id.into(),
            kind,
            project,
            title: format!("причина {id}"),
            related: related.to_vec(),
        }
    }

    fn assert_reason(error: &CoreError, reason: &str) {
        assert_eq!(error.code(), ErrorCode::InvalidArgument, "{error}");
        assert_eq!(error.detail_str("reason"), Some(reason), "{error}");
    }

    fn members_of(error: &CoreError) -> Vec<SetMember> {
        serde_json::from_value(error.detail("projects").cloned().unwrap()).unwrap()
    }

    // --- убрать и вернуть ---

    #[test]
    fn remove_keeps_position_roots_and_workbenches_and_restore_brings_previous_visibility() {
        let mut h = Harness::new();
        let main = h.main();
        let [a, b, c] = ["a", "b", "c"].map(|name| h.add(main, name));
        h.ok(Command::ProjectHide { projects: vec![c] });
        let bench = h.workbench(b, "Основная");
        let outcome = h.remove(&[b, c]);
        assert_eq!(
            outcome.value,
            CommandValue::Removed {
                removed: vec![b, c]
            }
        );
        assert_eq!(
            outcome.changes,
            vec![
                Change::ProjectRemoved {
                    project: b,
                    workspace: main,
                    at: UnixMillis(1_000),
                },
                Change::ProjectRemoved {
                    project: c,
                    workspace: main,
                    at: UnixMillis(1_000),
                },
            ]
        );
        assert_eq!(h.state.projects[&b].list_position, Some(1));
        assert!(h.state.workbenches.contains_key(&bench));
        assert_eq!(h.state.roots.len(), 3);

        let outcome = h.ok(Command::ProjectRestore {
            projects: vec![c, b],
            preview: false,
        });
        assert_eq!(
            outcome.value,
            CommandValue::Restored {
                restored: vec![c, b]
            }
        );
        // Прежняя видимость: `b` на своём месте в списке, `c` вне списка.
        assert_eq!(h.state.projects[&a].list_position, Some(0));
        assert_eq!(h.state.projects[&b].list_position, Some(1));
        assert_eq!(h.state.projects[&c].list_position, None);
        assert!(!h.state.projects[&b].is_removed());
    }

    #[test]
    fn restore_compacts_the_list() {
        let mut h = Harness::new();
        let main = h.main();
        let [a, b] = ["a", "b"].map(|name| h.add(main, name));
        h.remove(&[a]);
        h.state.projects.get_mut(&b).unwrap().list_position = Some(5);
        h.ok(Command::ProjectRestore {
            projects: vec![a],
            preview: false,
        });
        assert_eq!(h.state.projects[&a].list_position, Some(0));
        assert_eq!(h.state.projects[&b].list_position, Some(1));
    }

    #[test]
    fn changed_set_is_refused_whole_and_preview_shows_the_composition() {
        let mut h = Harness::new();
        let main = h.main();
        let [a, b] = ["a", "b"].map(|name| h.add(main, name));
        h.remove(&[b]);
        let ghost = ProjectId::generate(&mut h.ids);
        let remove = |preview| Command::ProjectRemove {
            projects: vec![a, b, ghost],
            preview,
        };
        let outcome = h.ok(remove(true));
        assert_eq!(outcome.changes, Vec::new());
        let refused = vec![
            member(ghost, MemberState::Missing),
            member(b, MemberState::Unchanged),
        ];
        assert_eq!(
            outcome.value,
            CommandValue::Composition {
                ready: vec![a],
                refused: refused.clone(),
            }
        );
        let error = h.err(remove(false));
        assert_reason(&error, "set_changed");
        assert_eq!(members_of(&error), refused);

        // Одиночный вызов идёт тем же путём: уже убранный проект — `set_changed`.
        let error = h.err(Command::ProjectRemove {
            projects: vec![b],
            preview: false,
        });
        assert_eq!(members_of(&error), vec![member(b, MemberState::Unchanged)]);
        let error = h.err(Command::ProjectRestore {
            projects: vec![a],
            preview: false,
        });
        assert_eq!(members_of(&error), vec![member(a, MemberState::Unchanged)]);
    }

    #[test]
    fn restore_checks_names_against_live_projects_and_the_set_itself() {
        let mut h = Harness::new();
        let main = h.main();
        let [a, b, c] = ["a", "b", "c"].map(|name| h.add(main, name));
        h.remove(&[a, b]);
        let rename = |project, title: &str| Command::ProjectRename {
            project,
            title: title.into(),
        };
        // Имя убранного свободно: живой `c` занимает имя `a`.
        h.ok(rename(c, "A"));
        let restore =
            |projects: Vec<ProjectId>, preview| Command::ProjectRestore { projects, preview };
        let outcome = h.ok(restore(vec![a, b], true));
        assert_eq!(
            outcome.value,
            CommandValue::Composition {
                ready: vec![b],
                refused: vec![member(a, MemberState::NameTaken)],
            }
        );
        let error = h.err(restore(vec![a, b], false));
        assert_eq!(members_of(&error), vec![member(a, MemberState::NameTaken)]);

        // Два убранных с одним именем: второй участник конфликтует с первым.
        h.ok(rename(c, "c"));
        let x = h.add(main, "x");
        h.remove(&[x]);
        h.state.projects.get_mut(&x).unwrap().title = crate::title::Title::new("A").unwrap();
        let outcome = h.ok(restore(vec![a, x], true));
        assert_eq!(
            outcome.value,
            CommandValue::Composition {
                ready: vec![a],
                refused: vec![member(x, MemberState::NameTaken)],
            }
        );
    }

    #[test]
    fn set_rules_follow_the_scope_matrix() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let a = h.add(main, "a");
        let x = h.add(work, "x");
        let ghost = ProjectId::generate(&mut h.ids);
        let remove = |projects: Vec<ProjectId>| Command::ProjectRemove {
            projects,
            preview: true,
        };
        let error = h.err(remove(vec![a, x]));
        assert_reason(&error, "workspaces_mixed");
        let error = h.err(remove(Vec::new()));
        assert_reason(&error, "projects_empty");

        // В области воркспейса чужой и несуществующий проект неотличимы.
        h.scope = TreeScope::Workspace(main);
        for command in [
            remove(vec![a, x]),
            Command::ProjectRestore {
                projects: vec![x],
                preview: false,
            },
            Command::ProjectForget {
                projects: vec![x],
                preview: true,
            },
        ] {
            assert_eq!(h.err(command), CoreError::not_found(Entity::Project, x));
        }
        assert_eq!(
            h.err(remove(vec![ghost])),
            CoreError::not_found(Entity::Project, ghost)
        );
        h.remove(&[a]);
        assert!(h.state.projects[&a].is_removed());
    }

    // --- забыть ---

    #[test]
    fn forget_erases_project_with_roots_workbenches_panels_and_layouts() {
        let mut h = Harness::new();
        let main = h.main();
        let [a, b] = ["a", "b"].map(|name| h.add(main, name));
        let bench = h.workbench(a, "Основная");
        let panels = h.panels(bench);
        assert_eq!(panels.len(), 2);
        // Данные панели есть у навигатора: стираются вместе с ним.
        assert!(
            panels
                .iter()
                .any(|panel| h.state.panel_data.contains_key(panel))
        );
        h.remove(&[a]);
        let error = h.err(Command::ProjectForget {
            projects: vec![b],
            preview: false,
        });
        assert_eq!(members_of(&error), vec![member(b, MemberState::NotRemoved)]);

        let outcome = h.ok(Command::ProjectForget {
            projects: vec![a],
            preview: false,
        });
        assert_eq!(
            outcome.value,
            CommandValue::Forgotten {
                forgotten: vec![a],
                kept: Vec::new(),
            }
        );
        assert!(!h.state.projects.contains_key(&a));
        assert!(!h.state.workbenches.contains_key(&bench));
        assert!(!h.state.layouts.contains_key(&bench));
        assert!(h.state.roots.values().all(|root| root.project != a));
        for panel in panels {
            assert!(!h.state.panels.contains_key(&panel));
            assert!(!h.state.panel_data.contains_key(&panel));
        }
        // Уплотнение без стёртого: `b` первый.
        assert_eq!(h.state.projects[&b].list_position, Some(0));
        // Корень свободен: путь добавляется новым проектом.
        let again = h.add(main, "a");
        assert_ne!(again, a);
    }

    #[test]
    fn single_forget_with_an_obstacle_is_refused_with_its_causes() {
        let mut h = Harness::new();
        let main = h.main();
        let [a, b] = ["a", "b"].map(|name| h.add(main, name));
        h.remove(&[a]);
        // Внимание не мешает, поручение в другую сторону мешает.
        h.causes(vec![
            cause("w", CauseKind::AgentWaiting, a, &[]),
            cause("t", CauseKind::Assignment, b, &[a]),
        ]);
        let forget = |preview| Command::ProjectForget {
            projects: vec![a],
            preview,
        };
        let error = h.err(forget(false));
        assert_reason(&error, "forget_blocked");
        let causes: Vec<Cause> =
            serde_json::from_value(error.detail("causes").cloned().unwrap()).unwrap();
        assert_eq!(causes, vec![cause("t", CauseKind::Assignment, b, &[a])]);
        let outcome = h.ok(forget(true));
        assert_eq!(
            outcome.value,
            CommandValue::ForgetPreview {
                free: Vec::new(),
                blocked: vec![Blocked {
                    project: a,
                    causes: vec![cause("t", CauseKind::Assignment, b, &[a])],
                }],
                refused: Vec::new(),
            }
        );
        h.causes(vec![cause("s", CauseKind::LiveSession, a, &[])]);
        assert_reason(&h.err(forget(false)), "forget_blocked");
        h.causes(vec![cause("e", CauseKind::ExternalWrite, a, &[])]);
        assert_reason(&h.err(forget(false)), "forget_blocked");
        h.causes(Vec::new());
        h.ok(forget(false));
        assert!(!h.state.projects.contains_key(&a));
    }

    #[test]
    fn mass_forget_erases_only_projects_free_at_preview_and_now() {
        let mut h = Harness::new();
        let main = h.main();
        let [a, b, c] = ["a", "b", "c"].map(|name| h.add(main, name));
        h.remove(&[a, b, c]);
        h.causes(vec![cause("s", CauseKind::LiveSession, c, &[])]);
        let preview = h.ok(Command::ProjectForget {
            projects: vec![a, b, c],
            preview: true,
        });
        let CommandValue::ForgetPreview { free, blocked, .. } = preview.value else {
            panic!("неожиданное значение {:?}", preview.value);
        };
        assert_eq!(free, vec![a, b]);
        assert_eq!(blocked.len(), 1);
        // Между показом и подтверждением препятствия поменялись местами: у `a` появилось, у `c`
        // исчезло. Подтверждение несёт свободные при показе.
        h.causes(vec![cause("s", CauseKind::LiveSession, a, &[])]);
        let outcome = h.ok(Command::ProjectForget {
            projects: free,
            preview: false,
        });
        assert_eq!(
            outcome.value,
            CommandValue::Forgotten {
                forgotten: vec![b],
                kept: vec![a],
            }
        );
        assert!(h.state.projects.contains_key(&a));
        assert!(!h.state.projects.contains_key(&b));
        assert!(h.state.projects.contains_key(&c));

        // Все занятые: ничего не стирается, записи нет.
        h.causes(vec![
            cause("s", CauseKind::LiveSession, a, &[]),
            cause("t", CauseKind::LiveSession, c, &[]),
        ]);
        let outcome = h.ok(Command::ProjectForget {
            projects: vec![a, c],
            preview: false,
        });
        assert_eq!(outcome.changes, Vec::new());
    }

    #[test]
    fn forgetting_the_routed_project_moves_the_route_by_the_focus_rule() {
        let mut h = Harness::new();
        let main = h.main();
        let [a, b] = ["a", "b"].map(|name| h.add(main, name));
        let other = h.workbench(b, "Основная");
        let bench = h.workbench(a, "Основная");
        h.open(other);
        h.open(bench);
        h.remove(&[a]);
        assert_eq!(h.state.window.route, Route::Workbench(bench));
        let outcome = h.ok(Command::ProjectForget {
            projects: vec![a],
            preview: false,
        });
        assert!(
            outcome
                .changes
                .contains(&Change::WorkspaceLastWorkbenchSet {
                    workspace: main,
                    workbench: None,
                })
        );
        assert_eq!(h.state.window.route, Route::WorkspaceHome);
        assert_eq!(h.state.workspaces[&main].last_workbench, None);
        // Новый запуск состояние не меняет: ссылок в стёртое нет.
        let before = h.state.clone();
        h.boot();
        assert_eq!(h.state, before);
    }

    // --- текущий вид убранного проекта ---

    #[test]
    fn removed_current_project_keeps_its_open_workbench_until_leaving() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let a = h.add(main, "a");
        let bench = h.workbench(a, "Основная");
        let second = h.workbench(a, "Ревью");
        h.open(bench);
        let [navigator, terminal] = <[PanelId; 2]>::try_from(h.panels(bench)).unwrap();
        h.remove(&[a]);
        assert_eq!(h.state.window.route, Route::Workbench(bench));
        assert_eq!(crate::command::open_workbench(&h.state), Some(bench));

        // Раскладка и панели открытой области доступны с обычной проверкой области.
        h.ok(Command::LayoutZoom {
            panel: Some(terminal),
            workbench: None,
            off: None,
        });
        h.ok(Command::LayoutZoom {
            panel: None,
            workbench: None,
            off: Some(true),
        });
        h.ok(Command::PanelFocus {
            panel: Some(terminal),
            workbench: None,
            direction: None,
        });
        h.ok(Command::PanelFocus {
            panel: Some(navigator),
            workbench: None,
            direction: None,
        });
        h.ok(Command::TabNext { workbench: bench });
        h.scope = TreeScope::Workspace(work);
        assert_eq!(
            h.err(Command::PanelFocus {
                panel: Some(terminal),
                workbench: None,
                direction: None,
            }),
            CoreError::not_found(Entity::Panel, terminal)
        );
        h.scope = TreeScope::All;

        // Вторая область того же проекта недоступна, открыть заново тоже нельзя.
        for command in [
            Command::WorkbenchOpen { workbench: second },
            Command::LayoutOnly {
                workbench: Some(second),
            },
            Command::WorkbenchOpen { workbench: bench },
        ] {
            let error = h.err(command);
            assert_eq!(error.code(), ErrorCode::NotFound, "{error}");
        }

        // Уход с маршрута делает область недоступной, возврат ведёт на главную.
        h.focus(work);
        h.focus(main);
        assert_eq!(h.state.window.route, Route::WorkspaceHome);
        assert_eq!(crate::command::open_workbench(&h.state), None);
        let error = h.err(Command::PanelFocus {
            panel: Some(terminal),
            workbench: None,
            direction: None,
        });
        assert_eq!(error, CoreError::not_found(Entity::Panel, terminal));
    }

    #[test]
    fn restart_with_the_old_route_into_a_removed_project_goes_home() {
        let mut h = Harness::new();
        let main = h.main();
        let a = h.add(main, "a");
        let bench = h.workbench(a, "Основная");
        h.open(bench);
        h.remove(&[a]);
        assert_eq!(h.state.window.route, Route::Workbench(bench));
        h.boot();
        assert_eq!(h.state.window.route, Route::WorkspaceHome);
        assert_eq!(h.state.window.active_workspace, Some(main));
    }

    // --- повторное добавление ---

    #[test]
    fn readding_the_root_of_a_removed_project_restores_it() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let [a, b] = ["a", "b"].map(|name| h.add(main, name));
        h.remove(&[a]);
        let add = |workspace| Command::ProjectAdd {
            workspace,
            roots: vec!["/src/a".into()],
            title: Some("Другое".into()),
        };
        // Другой воркспейс — по-прежнему `root_taken`.
        assert_eq!(h.err(add(work)).code(), ErrorCode::RootTaken);
        // Имя занято живым проектом — отказ.
        h.ok(Command::ProjectRename {
            project: b,
            title: "a".into(),
        });
        assert_eq!(h.err(add(main)).code(), ErrorCode::NameTaken);
        h.ok(Command::ProjectRename {
            project: b,
            title: "b".into(),
        });
        let outcome = h.ok(add(main));
        let root = h
            .state
            .roots
            .values()
            .find(|root| root.project == a)
            .unwrap()
            .id;
        assert_eq!(
            outcome.value,
            CommandValue::Project {
                project: a,
                root,
                restored: true,
            }
        );
        assert!(!h.state.projects[&a].is_removed());
        // Явное имя к возвращённому проекту не применяется.
        assert_eq!(h.state.projects[&a].title.as_str(), "a");
        assert_eq!(h.state.projects[&a].list_position, Some(0));
    }

    // --- удаление и возврат воркспейса ---

    #[test]
    fn workspace_delete_refuses_registered_projects_obstacles_and_the_last_one() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let x = h.add(work, "x");
        let delete = |workspace| Command::WorkspaceDelete { workspace };
        assert_reason(&h.err(delete(work)), "workspace_not_empty");
        h.remove(&[x]);
        h.causes(vec![cause("s", CauseKind::LiveSession, x, &[])]);
        let error = h.err(delete(work));
        assert_reason(&error, "delete_blocked");
        assert!(error.detail("causes").is_some());
        h.causes(vec![cause("w", CauseKind::RunFailed, x, &[])]);
        h.ok(delete(work));
        assert!(h.state.workspaces[&work].is_deleted());
        // Убранный проект ушёл вместе с воркспейсом и командам не виден.
        let error = h.err(Command::ProjectRestore {
            projects: vec![x],
            preview: false,
        });
        assert_eq!(members_of(&error), vec![member(x, MemberState::Missing)]);
        assert_reason(&h.err(delete(main)), "last_workspace");
        assert_eq!(
            h.err(delete(work)),
            CoreError::not_found(Entity::Workspace, work)
        );
    }

    #[test]
    fn deleting_the_active_workspace_focuses_the_first_live_one() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let home = h.workspace("Дом");
        let x = h.add(home, "x");
        let bench = h.workbench(x, "Основная");
        h.open(bench);
        h.focus(work);
        h.ok(Command::WorkspaceOrder {
            workspace: home,
            to: std::num::NonZeroU32::MIN,
        });
        let outcome = h.ok(Command::WorkspaceDelete { workspace: work });
        assert!(outcome.changes.contains(&Change::WindowSet {
            active: home,
            route: Route::Workbench(bench),
        }));
        assert_eq!(h.state.window.active_workspace, Some(home));
        // Удаление неактивного фокус не трогает.
        let x2 = h.add(main, "a");
        h.remove(&[x2]);
        h.ok(Command::WorkspaceDelete { workspace: main });
        assert_eq!(h.state.window.active_workspace, Some(home));
    }

    #[test]
    fn workspace_restore_checks_the_name_and_brings_removed_projects_back() {
        let mut h = Harness::new();
        let work = h.workspace("Работа");
        let x = h.add(work, "x");
        h.remove(&[x]);
        h.ok(Command::WorkspaceDelete { workspace: work });
        let restore = Command::WorkspaceRestore { workspace: work };
        h.scope = TreeScope::Workspace(h.main());
        let error = h.err(restore.clone());
        assert_reason(&error, "scope_requires_all");
        h.scope = TreeScope::All;
        let taken = h.workspace("работа");
        assert_eq!(h.err(restore.clone()).code(), ErrorCode::NameTaken);
        h.ok(Command::WorkspaceRename {
            workspace: taken,
            title: "Другое".into(),
        });
        let outcome = h.ok(restore.clone());
        assert_eq!(
            outcome.changes[0],
            Change::WorkspaceRestored { workspace: work }
        );
        assert!(!h.state.workspaces[&work].is_deleted());
        // Проект вернулся убранным и возвращается своей командой.
        assert!(h.state.projects[&x].is_removed());
        h.ok(Command::ProjectRestore {
            projects: vec![x],
            preview: false,
        });
        // Повтор над неудалённым — без изменений.
        assert_eq!(h.ok(restore).changes, Vec::new());
    }

    #[test]
    fn workspace_delete_and_restore_compact_positions() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        h.state.workspaces.get_mut(&work).unwrap().position = 7;
        let outcome = h.ok(Command::WorkspaceDelete { workspace: work });
        assert!(outcome.changes.contains(&Change::WorkspacePositionSet {
            workspace: work,
            from: 7,
            to: 1,
        }));
        assert_eq!(h.state.workspaces[&main].position, 0);
        h.ok(Command::WorkspaceRestore { workspace: work });
        assert_eq!(h.state.workspaces[&work].position, 1);
    }
}
