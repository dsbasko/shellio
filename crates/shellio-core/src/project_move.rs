//! Перенос проектов между воркспейсами (ADR-0025, «Уточнено в P1.7 (планирование)», «Перенос» и
//! «Замок sheet и признак открытого sheet»).

use std::collections::{BTreeMap, BTreeSet};

use crate::change::Change;
use crate::command::CommandValue;
use crate::error::{CoreError, Entity};
use crate::handler::{Ctx, Outcome, workspace_route};
use crate::ids::{ProjectId, WorkbenchId, WorkspaceId};
use crate::model::{Project, Route, State, Workspace};
use crate::positions::arrange;
use crate::project_cmd::{Edits, distinct, list_changes};
use crate::title::Title;
use crate::wire::Origin;

const COMMAND: &str = "project.move";

/// Проект набора, чьё имя занято в целевом воркспейсе живым проектом или другим участником.
struct Conflict<'a> {
    project: ProjectId,
    title: &'a Title,
    existing: ProjectId,
}

/// `project.move {projects, workspace, preview}`. Область уже проверена: только `all`.
///
/// Исполнение пересчитывает препятствия на своём снимке. Отказы идут по порядку: замок sheet
/// (`move_sheet_open`), препятствия (`move_blocked`), имя (`name_taken`); любой ничего не меняет.
/// Перенос в свой же воркспейс ничего не меняет.
pub(crate) fn project_move(
    state: &State,
    projects: &[ProjectId],
    workspace: WorkspaceId,
    preview: bool,
    ctx: &Ctx<'_>,
) -> Result<Outcome, CoreError> {
    let set = distinct(projects.to_vec());
    let target = state
        .live_workspace(workspace)
        .ok_or_else(|| CoreError::not_found(Entity::Workspace, workspace))?;
    let mut source = None;
    for &project in &set {
        let record = state
            .projects
            .get(&project)
            .filter(|record| state.live_workspace(record.workspace).is_some())
            .ok_or_else(|| CoreError::not_found(Entity::Project, project))?;
        if *source.get_or_insert(record.workspace) != record.workspace {
            return Err(CoreError::workspaces_mixed(COMMAND));
        }
    }
    let Some(source) = source else {
        return Err(CoreError::projects_empty(COMMAND));
    };
    if source == target.id {
        return Ok(Outcome::new(
            if preview {
                CommandValue::MovePreview {
                    moving: Vec::new(),
                    obstacles: Vec::new(),
                    conflicts: Vec::new(),
                }
            } else {
                moved(Vec::new(), source, target.id)
            },
            Vec::new(),
        ));
    }
    let members: BTreeSet<ProjectId> = set.iter().copied().collect();
    let obstacles = ctx.causes.move_obstacles(&members);
    let conflicts = conflicts(state, &set, &members, target.id);
    if preview {
        return Ok(Outcome::new(
            CommandValue::MovePreview {
                moving: set,
                obstacles,
                conflicts: conflicts.iter().map(|conflict| conflict.project).collect(),
            },
            Vec::new(),
        ));
    }
    if let Some(sheet) = ctx.foreign_sheet() {
        let locked: Vec<ProjectId> = set
            .iter()
            .copied()
            .filter(|project| sheet.projects.contains(project))
            .collect();
        if !locked.is_empty() {
            return Err(CoreError::move_sheet_open(&locked));
        }
    }
    if !obstacles.is_empty() {
        return Err(CoreError::move_blocked(&obstacles));
    }
    if let Some(conflict) = conflicts.first() {
        return Err(CoreError::name_taken(
            Entity::Project,
            conflict.title,
            conflict.existing,
        ));
    }
    let changes = move_changes(state, source, target, &set, ctx.entry.origin)?;
    Ok(Outcome::new(moved(set, source, target.id), changes))
}

const fn moved(moved: Vec<ProjectId>, from: WorkspaceId, to: WorkspaceId) -> CommandValue {
    CommandValue::Moved { moved, from, to }
}

/// Перенос снимает `removed_at`, поэтому каждый участник станет живым проектом цели: его имя не
/// должно совпадать ни с живым проектом цели, ни с уже принятым участником.
fn conflicts<'a>(
    state: &'a State,
    set: &[ProjectId],
    members: &BTreeSet<ProjectId>,
    target: WorkspaceId,
) -> Vec<Conflict<'a>> {
    let mut accepted: Vec<&Project> = Vec::new();
    let mut out = Vec::new();
    for record in set.iter().filter_map(|project| state.projects.get(project)) {
        let existing = state
            .projects
            .values()
            .find(|other| {
                other.workspace == target
                    && !other.is_removed()
                    && !members.contains(&other.id)
                    && other.title.same_name(&record.title)
            })
            .or_else(|| {
                accepted
                    .iter()
                    .copied()
                    .find(|other| other.title.same_name(&record.title))
            });
        match existing {
            Some(existing) => out.push(Conflict {
                project: record.id,
                title: &record.title,
                existing: existing.id,
            }),
            None => accepted.push(record),
        }
    }
    out
}

/// Дельты переноса набора `set` из `source` в `target` одной транзакцией.
///
/// Бывшие в списке встают в конец списка цели одним блоком с прежним взаимным порядком
/// `(position, id)`, вне списка остаются вне списка; оба списка уплотняются. Мягкая ссылка
/// `last_workbench` исходного воркспейса на область набора сбрасывается. Текущий проект из
/// интерфейса уводит окно за собой, из сокета окно остаётся в исходном воркспейсе на его
/// последней допустимой области или на `WorkspaceHome`.
fn move_changes(
    state: &State,
    source: WorkspaceId,
    target: &Workspace,
    set: &[ProjectId],
    origin: Origin,
) -> Result<Vec<Change>, CoreError> {
    let gone: BTreeSet<WorkbenchId> = state
        .workbenches
        .values()
        .filter(|workbench| set.contains(&workbench.project))
        .map(|workbench| workbench.id)
        .collect();
    let edits: Edits = set.iter().map(|&project| (project, None)).collect();
    let mut changes: Vec<Change> = list_changes(state, source, &edits)
        .into_iter()
        .filter(|change| {
            !matches!(change, Change::ProjectPositionSet { project, .. } if set.contains(project))
        })
        .collect();

    let existing = state.project_list_slots(target.id);
    let mut carried: Vec<&Project> = set
        .iter()
        .filter_map(|project| state.projects.get(project))
        .filter(|record| record.list_position.is_some())
        .collect();
    carried.sort_by_key(|record| (record.list_position, record.id));
    let compacted: BTreeMap<ProjectId, u32> = arrange(existing.iter().copied(), None)
        .unwrap_or_default()
        .into_iter()
        .collect();
    for slot in &existing {
        if let Some(&to) = compacted.get(&slot.id) {
            changes.push(Change::ProjectPositionSet {
                project: slot.id,
                workspace: target.id,
                from: Some(slot.position),
                to: Some(to),
            });
        }
    }
    let mut block = BTreeMap::new();
    for (offset, record) in carried.iter().enumerate() {
        let position = u32::try_from(existing.len() + offset)
            .map_err(|_| CoreError::position_exhausted("projects"))?;
        block.insert(record.id, position);
    }
    changes.extend(set.iter().map(|&project| Change::ProjectMoved {
        project,
        from: source,
        to: target.id,
        position: block.get(&project).copied(),
    }));

    let Some(record) = state.workspaces.get(&source) else {
        return Ok(changes);
    };
    let mut fixed = record.clone();
    if fixed
        .last_workbench
        .is_some_and(|last| gone.contains(&last))
    {
        fixed.last_workbench = None;
        changes.push(Change::WorkspaceLastWorkbenchSet {
            workspace: source,
            workbench: None,
        });
    }
    if let Route::Workbench(open) = state.window.route
        && gone.contains(&open)
        && state.window.active_workspace == Some(source)
    {
        match origin {
            Origin::Interface => {
                changes.push(Change::WindowSet {
                    active: target.id,
                    route: Route::Workbench(open),
                });
                if target.last_workbench != Some(open) {
                    changes.push(Change::WorkspaceLastWorkbenchSet {
                        workspace: target.id,
                        workbench: Some(open),
                    });
                }
            }
            Origin::Socket => changes.push(Change::WindowSet {
                active: source,
                route: workspace_route(state, &fixed),
            }),
        }
    }
    Ok(changes)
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
    use crate::sheet::{Entry, Sheet, SheetMarker};
    use crate::test_support::{FakeRootResolver, ManualClock, SequentialIds, registry};
    use crate::tree::TreeScope;

    struct Harness {
        state: State,
        ids: SequentialIds,
        clock: ManualClock,
        resolver: FakeRootResolver,
        registry: Arc<Registry>,
        scope: TreeScope,
        causes: Causes,
        entry: Entry,
        sheet: Option<Sheet>,
    }

    impl Harness {
        fn new() -> Self {
            let mut resolver = FakeRootResolver::new();
            for name in ["a", "b", "c", "d", "x", "y"] {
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
                entry: Entry::SOCKET,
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
                .with_causes(&self.causes)
                .with_entry(self.entry)
                .with_sheet(self.sheet.as_ref());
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

        fn causes(&mut self, causes: Vec<Cause>) {
            self.causes = Causes::default()
                .replaced(CauseProvider::Fixture, causes)
                .unwrap()
                .unwrap_or_default();
        }

        fn lock(&mut self, marker: u64, projects: &[ProjectId]) {
            self.sheet = Some(Sheet {
                marker: SheetMarker(marker),
                projects: projects.iter().copied().collect(),
            });
        }

        fn project(&self, project: ProjectId) -> &Project {
            &self.state.projects[&project]
        }
    }

    /// Участники списка воркспейса по порядку, включая убранных.
    fn list_order(state: &State, workspace: WorkspaceId) -> Vec<ProjectId> {
        let mut slots = state.project_list_slots(workspace);
        slots.sort_by_key(|slot| (slot.position, slot.id));
        slots.into_iter().map(|slot| slot.id).collect()
    }

    fn mv(projects: &[ProjectId], workspace: WorkspaceId, preview: bool) -> Command {
        Command::ProjectMove {
            projects: projects.to_vec(),
            workspace,
            preview,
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

    fn reason(error: &CoreError) -> Option<&str> {
        error.detail_str("reason")
    }

    #[test]
    fn listed_members_go_to_the_end_of_target_as_one_block_and_both_lists_compact() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let [a, b, c, d] = ["a", "b", "c", "d"].map(|name| h.add(main, name));
        let x = h.add(work, "x");
        h.ok(Command::ProjectHide { projects: vec![c] });
        let outcome = h.ok(mv(&[d, c, b], work, false));
        assert_eq!(
            outcome.value,
            CommandValue::Moved {
                moved: vec![d, c, b],
                from: main,
                to: work,
            }
        );
        assert_eq!(list_order(&h.state, main), [a]);
        assert_eq!(h.project(a).list_position, Some(0));
        assert_eq!(
            list_order(&h.state, work),
            [x, b, d],
            "блок в прежнем взаимном порядке"
        );
        assert_eq!(h.project(c).workspace, work);
        assert_eq!(
            h.project(c).list_position,
            None,
            "вне списка остаётся вне списка"
        );
        assert!(outcome.changes.contains(&Change::ProjectMoved {
            project: c,
            from: main,
            to: work,
            position: None,
        }));
    }

    #[test]
    fn preview_shows_composition_and_obstacles_without_changes() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let [a, b, c] = ["a", "b", "c"].map(|name| h.add(main, name));
        let x = h.add(work, "x");
        let outside = cause("out", CauseKind::Assignment, a, &[c]);
        let inside = cause("in", CauseKind::Assignment, b, &[a]);
        let foreign = cause("ws", CauseKind::Assignment, x, &[b]);
        h.causes(vec![outside.clone(), inside, foreign.clone()]);
        let outcome = h.ok(mv(&[a, b], work, true));
        assert_eq!(outcome.changes, Vec::new());
        assert_eq!(
            outcome.value,
            CommandValue::MovePreview {
                moving: vec![a, b],
                obstacles: vec![outside.clone(), foreign.clone()],
                conflicts: Vec::new(),
            },
            "связь внутри набора не препятствие, связь с проектом вне набора — в любом направлении"
        );
        let error = h.err(mv(&[a, b], work, false));
        assert_eq!(reason(&error), Some("move_blocked"));
        assert_eq!(
            error.detail("causes"),
            Some(&serde_json::to_value([outside, foreign]).unwrap())
        );
    }

    #[test]
    fn linked_projects_move_together_and_external_write_blocks() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let [a, b] = ["a", "b"].map(|name| h.add(main, name));
        h.causes(vec![cause("link", CauseKind::Assignment, a, &[b])]);
        assert_eq!(reason(&h.err(mv(&[a], work, false))), Some("move_blocked"));
        h.ok(mv(&[a, b], work, false));
        assert_eq!(h.project(a).workspace, work);
        assert_eq!(h.project(b).workspace, work);

        h.causes(vec![cause("w", CauseKind::ExternalWrite, a, &[])]);
        assert_eq!(reason(&h.err(mv(&[a], main, false))), Some("move_blocked"));
        h.causes(vec![
            cause("s", CauseKind::LiveSession, a, &[]),
            cause("r", CauseKind::RunFailed, a, &[]),
        ]);
        h.ok(mv(&[a], main, false));
        assert_eq!(
            h.project(a).workspace,
            main,
            "сессия и внимание перенос не держат"
        );
    }

    #[test]
    fn current_project_from_interface_takes_the_window_along() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let a = h.add(main, "a");
        let review = h.workbench(a, "review");
        h.open(review);
        h.entry = Entry::INTERFACE;
        let outcome = h.ok(mv(&[a], work, false));
        assert_eq!(h.state.window.active_workspace, Some(work));
        assert_eq!(h.state.window.route, Route::Workbench(review));
        assert_eq!(h.state.workspaces[&work].last_workbench, Some(review));
        assert_eq!(h.state.workspaces[&main].last_workbench, None);
        assert!(outcome.changes.contains(&Change::WindowSet {
            active: work,
            route: Route::Workbench(review),
        }));
    }

    #[test]
    fn current_project_from_socket_leaves_the_window_in_source() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let [a, b] = ["a", "b"].map(|name| h.add(main, name));
        let draft = h.workbench(b, "draft");
        let review = h.workbench(a, "review");
        h.open(draft);
        h.open(review);
        h.ok(mv(&[a], work, false));
        assert_eq!(h.state.window.active_workspace, Some(main));
        assert_eq!(
            h.state.window.route,
            Route::WorkspaceHome,
            "последняя область ушла с проектом"
        );
        assert_eq!(h.state.workspaces[&main].last_workbench, None);
        assert_eq!(
            h.project(a).last_workbench,
            Some(review),
            "своя область остаётся у проекта"
        );
    }

    #[test]
    fn socket_move_keeps_window_on_other_project_and_fixes_last_workbench_of_inactive_source() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let [a, b] = ["a", "b"].map(|name| h.add(main, name));
        let review = h.workbench(a, "review");
        let draft = h.workbench(b, "draft");
        h.open(review);
        h.open(draft);
        h.ok(mv(&[a], work, false));
        assert_eq!(h.state.window.route, Route::Workbench(draft));
        assert_eq!(h.state.workspaces[&main].last_workbench, Some(draft));

        let x = h.add(work, "x");
        let notes = h.workbench(x, "notes");
        h.open(notes);
        h.ok(Command::WindowFocusWorkspace { workspace: main });
        h.ok(mv(&[x], main, false));
        assert_eq!(
            h.state.workspaces[&work].last_workbench, None,
            "мягкая ссылка неактивного воркспейса сброшена"
        );
        assert_eq!(h.state.window.route, Route::Workbench(draft));
    }

    #[test]
    fn removed_member_comes_back_with_its_visibility_and_name_is_checked() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let [a, b] = ["a", "b"].map(|name| h.add(main, name));
        h.ok(Command::ProjectRemove {
            projects: vec![a],
            preview: false,
        });
        h.ok(mv(&[a], work, false));
        assert!(!h.project(a).is_removed(), "перенос снимает removed_at");
        assert_eq!(list_order(&h.state, work), [a]);

        h.ok(Command::ProjectRename {
            project: b,
            title: "A".into(),
        });
        let error = h.err(mv(&[b], work, false));
        assert_eq!(error.code(), ErrorCode::NameTaken);
        let preview = h.ok(mv(&[b], work, true));
        assert_eq!(
            preview.value,
            CommandValue::MovePreview {
                moving: vec![b],
                obstacles: Vec::new(),
                conflicts: vec![b],
            }
        );
    }

    #[test]
    fn names_inside_the_set_must_differ() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let [a, b] = ["a", "b"].map(|name| h.add(main, name));
        h.ok(Command::ProjectRemove {
            projects: vec![a],
            preview: false,
        });
        h.ok(Command::ProjectRename {
            project: b,
            title: "a".into(),
        });
        let error = h.err(mv(&[a, b], work, false));
        assert_eq!(error.code(), ErrorCode::NameTaken);
        assert_eq!(error.detail_str("existing"), Some(a.to_string().as_str()));
    }

    #[test]
    fn workspace_scope_is_refused_before_composition_even_for_preview() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let a = h.add(main, "a");
        h.scope = TreeScope::Workspace(main);
        for preview in [true, false] {
            let error = h.err(mv(&[a], work, preview));
            assert_eq!(reason(&error), Some("scope_requires_all"));
        }
        let ghost = ProjectId::generate(&mut h.ids);
        let error = h.err(mv(&[ghost], work, true));
        assert_eq!(
            reason(&error),
            Some("scope_requires_all"),
            "состав не раскрывается"
        );
    }

    #[test]
    fn invalid_sets_and_targets_are_refused() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let a = h.add(main, "a");
        let x = h.add(work, "x");
        let ghost = ProjectId::generate(&mut h.ids);
        assert_eq!(reason(&h.err(mv(&[], work, false))), Some("projects_empty"));
        assert_eq!(
            reason(&h.err(mv(&[a, x], work, false))),
            Some("workspaces_mixed")
        );
        assert_eq!(h.err(mv(&[ghost], work, false)).code(), ErrorCode::NotFound);
        let gone = WorkspaceId::generate(&mut h.ids);
        assert_eq!(h.err(mv(&[a], gone, false)).code(), ErrorCode::NotFound);
        let same = h.ok(mv(&[a], main, false));
        assert_eq!(
            same.changes,
            Vec::new(),
            "перенос в свой воркспейс ничего не меняет"
        );
    }

    #[test]
    fn sheet_lock_covers_the_whole_set_and_its_own_confirmation_passes() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let [a, b, c] = ["a", "b", "c"].map(|name| h.add(main, name));
        h.lock(7, &[a, b]);
        let error = h.err(mv(&[b, c], work, false));
        assert_eq!(reason(&error), Some("move_sheet_open"));
        assert_eq!(
            error.detail("projects"),
            Some(&serde_json::to_value([b]).unwrap())
        );
        h.entry = Entry::INTERFACE;
        assert_eq!(
            reason(&h.err(mv(&[a], work, false))),
            Some("move_sheet_open"),
            "без маркера sheet замок держит и интерфейс"
        );
        h.entry = Entry::sheet(SheetMarker(8));
        assert_eq!(
            reason(&h.err(mv(&[a], work, false))),
            Some("move_sheet_open"),
            "маркер другого sheet"
        );
        h.entry = Entry::SOCKET;
        h.ok(mv(&[a], work, true));
        h.ok(mv(&[c], work, false));
        h.entry = Entry::sheet(SheetMarker(7));
        h.ok(mv(&[a, b], work, false));
        assert_eq!(h.project(a).workspace, work);
        h.sheet = None;
        h.entry = Entry::SOCKET;
        h.ok(mv(&[a], main, false));
    }

    #[test]
    fn open_sheet_refuses_every_workspace_switch() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let a = h.add(main, "a");
        let x = h.add(work, "x");
        let review = h.workbench(a, "review");
        let notes = h.workbench(x, "notes");
        let draft = h.workbench(a, "draft");
        h.open(review);
        h.lock(1, &[]);
        for entry in [
            Entry::SOCKET,
            Entry::INTERFACE,
            Entry::sheet(SheetMarker(2)),
        ] {
            h.entry = entry;
            let error = h.err(Command::WindowFocusWorkspace { workspace: work });
            assert_eq!(reason(&error), Some("sheet_open"));
            assert_eq!(error.detail_str("field"), Some("workspace"));
            let error = h.err(Command::WorkbenchOpen { workbench: notes });
            assert_eq!(reason(&error), Some("sheet_open"));
            assert_eq!(error.detail_str("field"), Some("workbench"));
        }
        h.entry = Entry::INTERFACE;
        h.ok(Command::WorkbenchOpen { workbench: draft });
        h.ok(Command::WindowFocusWorkspace { workspace: main });
        assert_eq!(
            h.state.window.route,
            Route::Workbench(draft),
            "свой воркспейс не переключение"
        );
        h.lock(1, &[a]);
        assert_eq!(
            reason(&h.err(mv(&[a], work, false))),
            Some("move_sheet_open")
        );
        h.entry = Entry::sheet(SheetMarker(1));
        h.ok(mv(&[a], work, false));
        assert_eq!(
            h.state.window.active_workspace,
            Some(work),
            "подтверждение sheet уводит окно за проектом"
        );
        h.sheet = None;
        h.entry = Entry::SOCKET;
        h.ok(Command::WindowFocusWorkspace { workspace: main });
    }
}
