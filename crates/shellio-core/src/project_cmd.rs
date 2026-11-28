//! Видимость, порядок и имя проектов, порядок воркспейсов (ADR-0025, «Уточнено в P1.7
//! (планирование)», «Видимость и отмена», «Порядок и уплотнение»).

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;

use crate::change::Change;
use crate::command::{CommandValue, ListSlot, scoped_project};
use crate::error::{CoreError, Entity};
use crate::handler::{Outcome, next_position, parse_title};
use crate::ids::{ProjectId, WorkspaceId};
use crate::model::State;
use crate::positions::{OrderError, Slot, arrange};
use crate::tree::TreeScope;

/// Позиции списка после правки: проект → новая позиция, `None` — вне списка.
pub(crate) type Edits = BTreeMap<ProjectId, Option<u32>>;

/// Место с единицы — индекс с нуля. Место вне `usize` — места нет.
fn place_index(to: NonZeroU32) -> usize {
    usize::try_from(to.get() - 1).unwrap_or(usize::MAX)
}

fn order_error(error: OrderError, not_found: impl FnOnce() -> CoreError) -> CoreError {
    match error {
        OrderError::NotLive => not_found(),
        OrderError::OutOfRange { live, .. } => CoreError::place_out_of_range(live),
    }
}

/// Дельты позиций списка воркспейса: правка `edits`, затем уплотнение всех записей с позицией.
/// Итог сравнивается с состоянием, поэтому дельту получает каждая запись, чья позиция
/// изменилась, в том числе показанная, скрытая и сдвинутая уплотнением.
pub(crate) fn list_changes(state: &State, workspace: WorkspaceId, edits: &Edits) -> Vec<Change> {
    let edited = |project: &crate::model::Project| {
        edits
            .get(&project.id)
            .copied()
            .unwrap_or(project.list_position)
    };
    let members = || {
        state
            .projects
            .values()
            .filter(move |project| project.workspace == workspace)
    };
    let slots: Vec<Slot<ProjectId>> = members()
        .filter_map(|project| {
            Some(Slot {
                id: project.id,
                position: edited(project)?,
                live: !project.is_removed(),
            })
        })
        .collect();
    let compacted: BTreeMap<ProjectId, u32> = arrange(slots, None)
        .unwrap_or_default()
        .into_iter()
        .collect();
    members()
        .filter_map(|project| {
            let to = edited(project)
                .map(|position| compacted.get(&project.id).copied().unwrap_or(position));
            (to != project.list_position).then_some(Change::ProjectPositionSet {
                project: project.id,
                workspace,
                from: project.list_position,
                to,
            })
        })
        .collect()
}

/// Итоговая позиция проекта по дельтам, иначе текущая.
fn final_position(state: &State, changes: &[Change], project: ProjectId) -> Option<u32> {
    changes
        .iter()
        .find_map(|change| match change {
            Change::ProjectPositionSet {
                project: changed,
                to,
                ..
            } if *changed == project => Some(*to),
            _ => None,
        })
        .unwrap_or_else(|| {
            state
                .projects
                .get(&project)
                .and_then(|record| record.list_position)
        })
}

/// Набор без повторов в порядке запроса.
pub(crate) fn distinct(projects: Vec<ProjectId>) -> Vec<ProjectId> {
    let mut seen = BTreeSet::new();
    projects
        .into_iter()
        .filter(|project| seen.insert(*project))
        .collect()
}

/// Воркспейс области должен быть жив: иначе отказ, как у любой команды этой области.
pub(crate) fn check_scope(state: &State, scope: TreeScope) -> Result<(), CoreError> {
    match scope {
        TreeScope::Workspace(workspace) if state.live_workspace(workspace).is_none() => {
            Err(CoreError::not_found(Entity::Workspace, workspace))
        }
        TreeScope::Workspace(_) | TreeScope::All => Ok(()),
    }
}

/// Строгий набор `project.show` и `project.hide`: не пуст, каждый проект в области, жив и в
/// одном воркспейсе с остальными. Чужой проект неотличим от несуществующего, убранный —
/// `not_found`.
fn strict_set(
    state: &State,
    scope: TreeScope,
    command: &str,
    projects: Vec<ProjectId>,
) -> Result<(WorkspaceId, Vec<ProjectId>), CoreError> {
    let projects = distinct(projects);
    check_scope(state, scope)?;
    let mut workspace = None;
    for &project in &projects {
        scoped_project(state, scope, project)?;
        let record = state
            .live_project(project)
            .ok_or_else(|| CoreError::not_found(Entity::Project, project))?;
        if *workspace.get_or_insert(record.workspace) != record.workspace {
            return Err(CoreError::workspaces_mixed(command));
        }
    }
    let workspace = workspace.ok_or_else(|| CoreError::projects_empty(command))?;
    Ok((workspace, projects))
}

/// `project.show`. Без `restore` набор строгий, показ ставит в конец списка в порядке запроса.
/// С `restore` это отмена скрытия: проект вне области, исчезнувший или убранный пропускается,
/// набор делится по текущим воркспейсам, проект получает прежнюю позицию в своём исходном
/// воркспейсе, если она свободна, иначе конец.
pub(crate) fn project_show(
    state: &State,
    scope: TreeScope,
    projects: Vec<ProjectId>,
    restore: Option<&[ListSlot]>,
) -> Result<Outcome, CoreError> {
    let groups: BTreeMap<WorkspaceId, Vec<ProjectId>> = match restore {
        None => {
            let (workspace, projects) = strict_set(state, scope, "project.show", projects)?;
            BTreeMap::from([(workspace, projects)])
        }
        Some(_) => {
            if projects.is_empty() {
                return Err(CoreError::projects_empty("project.show"));
            }
            check_scope(state, scope)?;
            let mut groups: BTreeMap<WorkspaceId, Vec<ProjectId>> = BTreeMap::new();
            for project in distinct(projects) {
                let Some(record) = state.live_project(project) else {
                    continue;
                };
                if scoped_project(state, scope, project).is_ok() {
                    groups.entry(record.workspace).or_default().push(project);
                }
            }
            groups
        }
    };
    let mut changes = Vec::new();
    let mut shown = Vec::new();
    for (workspace, projects) in groups {
        let hidden: Vec<ProjectId> = projects
            .into_iter()
            .filter(|project| {
                state
                    .projects
                    .get(project)
                    .is_some_and(|record| record.list_position.is_none())
            })
            .collect();
        if hidden.is_empty() {
            continue;
        }
        let mut taken: BTreeSet<u32> = state
            .projects
            .values()
            .filter(|project| project.workspace == workspace)
            .filter_map(|project| project.list_position)
            .collect();
        // Сначала прежние места, затем конец: место судится по состоянию до отмены, а не по
        // проектам этой же отмены, ушедшим в конец.
        let mut edits = Edits::new();
        for &project in &hidden {
            let previous = restore.and_then(|slots| {
                slots
                    .iter()
                    .find(|slot| slot.project == project && slot.workspace == workspace)
                    .map(|slot| slot.position)
            });
            if let Some(position) = previous.filter(|position| taken.insert(*position)) {
                edits.insert(project, Some(position));
            }
        }
        for &project in &hidden {
            if let Entry::Vacant(entry) = edits.entry(project) {
                let position = next_position(taken.iter().copied(), "project_list")?;
                taken.insert(position);
                entry.insert(Some(position));
            }
        }
        let group = list_changes(state, workspace, &edits);
        for project in hidden {
            if let Some(position) = final_position(state, &group, project) {
                shown.push(ListSlot {
                    project,
                    workspace,
                    position,
                });
            }
        }
        changes.extend(group);
    }
    Ok(Outcome::new(CommandValue::Shown { shown }, changes))
}

/// `project.hide`: участники списка уходят из него, остальные записи уплотняются. Ответ несёт
/// прежнюю позицию каждого скрытого — вход отмены.
pub(crate) fn project_hide(
    state: &State,
    scope: TreeScope,
    projects: Vec<ProjectId>,
) -> Result<Outcome, CoreError> {
    let (workspace, projects) = strict_set(state, scope, "project.hide", projects)?;
    let hidden: Vec<ListSlot> = projects
        .into_iter()
        .filter_map(|project| {
            let position = state.projects.get(&project)?.list_position?;
            Some(ListSlot {
                project,
                workspace,
                position,
            })
        })
        .collect();
    let edits: Edits = hidden.iter().map(|slot| (slot.project, None)).collect();
    let changes = if edits.is_empty() {
        Vec::new()
    } else {
        list_changes(state, workspace, &edits)
    };
    Ok(Outcome::new(CommandValue::Hidden { hidden }, changes))
}

/// `project.order`: место среди живых участников списка, позиции убранных не трогаются.
pub(crate) fn project_order(
    state: &State,
    project: ProjectId,
    to: NonZeroU32,
) -> Result<Outcome, CoreError> {
    let not_found = || CoreError::not_found(Entity::Project, project);
    let record = state.live_project(project).ok_or_else(not_found)?;
    let workspace = record.workspace;
    if record.list_position.is_none() {
        return Err(CoreError::not_listed(project));
    }
    let moved = state
        .order_project(project, place_index(to))
        .map_err(|error| order_error(error, not_found))?;
    let changes = moved
        .into_iter()
        .map(|(id, position)| Change::ProjectPositionSet {
            project: id,
            workspace,
            from: state
                .projects
                .get(&id)
                .and_then(|record| record.list_position),
            to: Some(position),
        })
        .collect();
    Ok(Outcome::new(CommandValue::None, changes))
}

/// `workspace.order`: место среди неудалённых воркспейсов, удалённые не трогаются.
pub(crate) fn workspace_order(
    state: &State,
    workspace: WorkspaceId,
    to: NonZeroU32,
) -> Result<Outcome, CoreError> {
    let not_found = || CoreError::not_found(Entity::Workspace, workspace);
    let moved = state
        .order_workspace(workspace, place_index(to))
        .map_err(|error| order_error(error, not_found))?;
    let changes = moved
        .into_iter()
        .filter_map(|(id, position)| {
            Some(Change::WorkspacePositionSet {
                workspace: id,
                from: state.workspaces.get(&id)?.position,
                to: position,
            })
        })
        .collect();
    Ok(Outcome::new(CommandValue::None, changes))
}

/// `project.rename`: имя уникально без учёта регистра среди живых проектов воркспейса.
pub(crate) fn project_rename(
    state: &State,
    project: ProjectId,
    raw: &str,
) -> Result<Outcome, CoreError> {
    let record = state
        .live_project(project)
        .ok_or_else(|| CoreError::not_found(Entity::Project, project))?;
    let title = parse_title(raw)?;
    if record.title == title {
        return Ok(Outcome::unchanged());
    }
    if let Some(taken) = state.projects.values().find(|other| {
        other.id != project
            && other.workspace == record.workspace
            && !other.is_removed()
            && other.title.same_name(&title)
    }) {
        return Err(CoreError::name_taken(Entity::Project, &title, taken.id));
    }
    Ok(Outcome::new(
        CommandValue::None,
        vec![Change::ProjectRenamed { project, title }],
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use shellio_plugin_api::Registry;

    use super::*;
    use crate::clock::UnixMillis;
    use crate::command::Command;
    use crate::error::ErrorCode;
    use crate::handler::{Ctx, handle, startup};
    use crate::test_support::{FakeRootResolver, ManualClock, SequentialIds, registry};

    struct Harness {
        state: State,
        ids: SequentialIds,
        clock: ManualClock,
        resolver: FakeRootResolver,
        registry: Arc<Registry>,
        scope: TreeScope,
    }

    impl Harness {
        fn new() -> Self {
            let mut resolver = FakeRootResolver::new();
            for name in ["a", "b", "c", "d", "e", "x", "y"] {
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
            };
            let mut ctx = Ctx::new(&h.clock, &mut h.ids, &h.registry);
            let outcome = startup(&h.state, &mut ctx).unwrap().unwrap();
            h.state.apply_all(&outcome.changes);
            h
        }

        fn main(&self) -> WorkspaceId {
            self.state.workspaces_in_order()[0].id
        }

        fn run(&mut self, command: Command) -> Result<Outcome, CoreError> {
            let prepared = command.prepare(&crate::command::Io::new(
                &self.resolver,
                &crate::scan::Cancel::new(),
            ))?;
            let mut ctx =
                Ctx::new(&self.clock, &mut self.ids, &self.registry).with_scope(self.scope);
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

        fn show(&mut self, projects: &[ProjectId]) -> Outcome {
            self.ok(Command::ProjectShow {
                projects: projects.to_vec(),
                restore: None,
            })
        }

        fn hide(&mut self, projects: &[ProjectId]) -> Vec<ListSlot> {
            match self
                .ok(Command::ProjectHide {
                    projects: projects.to_vec(),
                })
                .value
            {
                CommandValue::Hidden { hidden } => hidden,
                other => panic!("неожиданное значение {other:?}"),
            }
        }

        fn undo(&mut self, slots: &[ListSlot]) -> Outcome {
            self.ok(Command::ProjectShow {
                projects: slots.iter().map(|slot| slot.project).collect(),
                restore: Some(slots.to_vec()),
            })
        }

        /// Позиции проектов воркспейса по `(position, id)`, убранные помечены.
        fn list(&self, workspace: WorkspaceId) -> Vec<(ProjectId, u32)> {
            let mut list: Vec<(ProjectId, u32)> = self
                .state
                .projects
                .values()
                .filter(|project| project.workspace == workspace)
                .filter_map(|project| Some((project.id, project.list_position?)))
                .collect();
            list.sort_by_key(|&(id, position)| (position, id));
            list
        }

        fn order(&self, workspace: WorkspaceId) -> Vec<ProjectId> {
            self.list(workspace).into_iter().map(|(id, _)| id).collect()
        }

        fn remove(&mut self, project: ProjectId) {
            self.state.projects.get_mut(&project).unwrap().removed_at = Some(UnixMillis(5));
        }
    }

    fn to(place: u32) -> NonZeroU32 {
        NonZeroU32::new(place).unwrap()
    }

    fn assert_reason(error: &CoreError, code: ErrorCode, reason: Option<&str>) {
        assert_eq!(error.code(), code, "{error}");
        if let Some(reason) = reason {
            assert_eq!(error.detail_str("reason"), Some(reason), "{error}");
        }
    }

    #[test]
    fn hide_compacts_and_reports_previous_slots() {
        let mut h = Harness::new();
        let main = h.main();
        let [a, b, c] = ["a", "b", "c"].map(|name| h.add(main, name));
        let outcome = h.ok(Command::ProjectHide {
            projects: vec![b, b],
        });
        assert_eq!(
            outcome.value,
            CommandValue::Hidden {
                hidden: vec![ListSlot {
                    project: b,
                    workspace: main,
                    position: 1,
                }],
            }
        );
        assert_eq!(
            outcome.changes,
            vec![
                Change::ProjectPositionSet {
                    project: b,
                    workspace: main,
                    from: Some(1),
                    to: None,
                },
                Change::ProjectPositionSet {
                    project: c,
                    workspace: main,
                    from: Some(2),
                    to: Some(1),
                },
            ]
        );
        assert_eq!(h.list(main), vec![(a, 0), (c, 1)]);

        // Повтор ничего не меняет: пустой список скрытых и ни одной дельты.
        let again = h.ok(Command::ProjectHide { projects: vec![b] });
        assert_eq!(again.value, CommandValue::Hidden { hidden: Vec::new() });
        assert_eq!(again.changes, Vec::new());
    }

    #[test]
    fn show_appends_to_the_end_and_is_idempotent() {
        let mut h = Harness::new();
        let main = h.main();
        let [a, b, c] = ["a", "b", "c"].map(|name| h.add(main, name));
        h.hide(&[a, b]);
        assert_eq!(h.order(main), vec![c]);
        // Показ ставит в конец в порядке запроса.
        let outcome = h.show(&[b, a, c]);
        assert_eq!(
            outcome.value,
            CommandValue::Shown {
                shown: vec![
                    ListSlot {
                        project: b,
                        workspace: main,
                        position: 1,
                    },
                    ListSlot {
                        project: a,
                        workspace: main,
                        position: 2,
                    },
                ],
            }
        );
        assert_eq!(h.list(main), vec![(c, 0), (b, 1), (a, 2)]);
        let again = h.show(&[a, b]);
        assert_eq!(again.value, CommandValue::Shown { shown: Vec::new() });
        assert_eq!(again.changes, Vec::new());
    }

    #[test]
    fn idempotent_call_on_uncompacted_list_changes_nothing() {
        let mut h = Harness::new();
        let main = h.main();
        let [a, b] = ["a", "b"].map(|name| h.add(main, name));
        h.state.projects.get_mut(&b).unwrap().list_position = Some(7);
        assert_eq!(h.show(&[a, b]).changes, Vec::new());
        let hidden = h.hide(&[a]);
        assert_eq!(hidden.len(), 1);
        // Изменение уплотняет весь список.
        assert_eq!(h.list(main), vec![(b, 0)]);
    }

    #[test]
    fn undo_takes_free_previous_slot_and_restores_order() {
        let mut h = Harness::new();
        let main = h.main();
        let [a, b, c, d] = ["a", "b", "c", "d"].map(|name| h.add(main, name));
        // Хвостовые проекты: их прежние места после уплотнения свободны.
        let hidden = h.hide(&[c, d]);
        assert_eq!(h.order(main), vec![a, b]);
        let reversed: Vec<ListSlot> = hidden.iter().rev().copied().collect();
        let outcome = h.undo(&reversed);
        assert_eq!(h.list(main), vec![(a, 0), (b, 1), (c, 2), (d, 3)]);
        assert_eq!(
            outcome.value,
            CommandValue::Shown {
                shown: vec![
                    ListSlot {
                        project: d,
                        workspace: main,
                        position: 3,
                    },
                    ListSlot {
                        project: c,
                        workspace: main,
                        position: 2,
                    },
                ],
            }
        );
    }

    #[test]
    fn undo_with_taken_previous_slot_goes_to_the_end() {
        let mut h = Harness::new();
        let main = h.main();
        let [a, b, c] = ["a", "b", "c"].map(|name| h.add(main, name));
        let hidden = h.hide(&[a]);
        assert_eq!(h.list(main), vec![(b, 0), (c, 1)]);
        h.undo(&hidden);
        assert_eq!(h.list(main), vec![(b, 0), (c, 1), (a, 2)]);
    }

    #[test]
    fn undo_skips_removed_missing_and_foreign_and_splits_by_workspace() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let [a, b] = ["a", "b"].map(|name| h.add(main, name));
        let x = h.add(work, "x");
        let mut hidden = h.hide(&[a, b]);
        hidden.extend(h.hide(&[x]));
        // Перенос вручную: проект `b` теперь в `work`, слот исходного воркспейса не действует.
        h.state.projects.get_mut(&b).unwrap().workspace = work;
        let ghost = ProjectId::generate(&mut h.ids);
        hidden.push(ListSlot {
            project: ghost,
            workspace: main,
            position: 0,
        });
        let removed = h.add(main, "c");
        let removed_slot = h.hide(&[removed]);
        h.remove(removed);
        hidden.extend(removed_slot);

        h.undo(&hidden);
        assert_eq!(h.order(main), vec![a]);
        // `x` — на прежнем месте 0, `b` — в конец нового воркспейса.
        assert_eq!(h.order(work), vec![x, b]);
        assert_eq!(h.state.projects[&removed].list_position, None);

        // В области воркспейса проект другого воркспейса пропускается без отказа.
        let hidden = h.hide(&[a]);
        h.scope = TreeScope::Workspace(work);
        let outcome = h.undo(&hidden);
        assert_eq!(outcome.changes, Vec::new());
        assert_eq!(h.state.projects[&a].list_position, None);
    }

    #[test]
    fn strict_show_and_hide_refuse_removed_mixed_and_empty_sets() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let [a, b] = ["a", "b"].map(|name| h.add(main, name));
        let x = h.add(work, "x");
        h.remove(b);
        let hide = |projects: Vec<ProjectId>| Command::ProjectHide { projects };
        let show = |projects: Vec<ProjectId>| Command::ProjectShow {
            projects,
            restore: None,
        };
        let error = h.err(hide(vec![a, b]));
        assert_eq!(error, CoreError::not_found(Entity::Project, b));
        let error = h.err(show(vec![b]));
        assert_eq!(error, CoreError::not_found(Entity::Project, b));
        let error = h.err(hide(vec![a, x]));
        assert_reason(&error, ErrorCode::InvalidArgument, Some("workspaces_mixed"));
        let error = h.err(show(Vec::new()));
        assert_reason(&error, ErrorCode::InvalidArgument, Some("projects_empty"));
        let error = h.err(Command::ProjectShow {
            projects: Vec::new(),
            restore: Some(Vec::new()),
        });
        assert_reason(&error, ErrorCode::InvalidArgument, Some("projects_empty"));

        // В области воркспейса чужой проект неотличим от несуществующего.
        h.scope = TreeScope::Workspace(main);
        let ghost = ProjectId::generate(&mut h.ids);
        assert_eq!(
            h.err(hide(vec![x])),
            CoreError::not_found(Entity::Project, x)
        );
        assert_eq!(
            h.err(hide(vec![ghost])),
            CoreError::not_found(Entity::Project, ghost)
        );
        h.ok(hide(vec![a]));
    }

    #[test]
    fn order_moves_among_live_members_keeping_removed_slots() {
        let mut h = Harness::new();
        let main = h.main();
        let [a, r, b] = ["a", "b", "c"].map(|name| h.add(main, name));
        h.remove(r);
        // Пример правила: A(0), убранный R(1), B(2); B на строку вверх — B(0), R(1), A(2).
        let outcome = h.ok(Command::ProjectOrder {
            project: b,
            to: to(1),
        });
        assert_eq!(h.list(main), vec![(b, 0), (r, 1), (a, 2)]);
        assert_eq!(
            outcome.changes,
            vec![
                Change::ProjectPositionSet {
                    project: b,
                    workspace: main,
                    from: Some(2),
                    to: Some(0),
                },
                Change::ProjectPositionSet {
                    project: a,
                    workspace: main,
                    from: Some(0),
                    to: Some(2),
                },
            ]
        );
        // То же место — ни одной дельты.
        let same = h.ok(Command::ProjectOrder {
            project: b,
            to: to(1),
        });
        assert_eq!(same.changes, Vec::new());
        // Конец списка — второе живое место.
        h.ok(Command::ProjectOrder {
            project: b,
            to: to(2),
        });
        assert_eq!(h.order(main), vec![a, r, b]);

        let error = h.err(Command::ProjectOrder {
            project: a,
            to: to(3),
        });
        assert_reason(
            &error,
            ErrorCode::InvalidArgument,
            Some("place_out_of_range"),
        );
        assert_eq!(error.detail("places"), Some(&serde_json::Value::from(2)));
        assert_eq!(
            h.err(Command::ProjectOrder {
                project: r,
                to: to(1)
            }),
            CoreError::not_found(Entity::Project, r)
        );
        h.hide(&[a]);
        let error = h.err(Command::ProjectOrder {
            project: a,
            to: to(1),
        });
        assert_reason(&error, ErrorCode::InvalidArgument, Some("not_listed"));
    }

    #[test]
    fn workspace_order_moves_among_live_workspaces() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let home = h.workspace("Дом");
        h.state.workspaces.get_mut(&work).unwrap().deleted_at = Some(UnixMillis(5));
        let outcome = h.ok(Command::WorkspaceOrder {
            workspace: home,
            to: to(1),
        });
        assert_eq!(
            outcome.changes,
            vec![
                Change::WorkspacePositionSet {
                    workspace: home,
                    from: 2,
                    to: 0,
                },
                Change::WorkspacePositionSet {
                    workspace: main,
                    from: 0,
                    to: 2,
                },
            ]
        );
        let order: Vec<WorkspaceId> = h.state.workspaces_in_order().iter().map(|w| w.id).collect();
        assert_eq!(order, vec![home, main]);
        assert_eq!(h.state.workspaces[&work].position, 1);
        let error = h.err(Command::WorkspaceOrder {
            workspace: main,
            to: to(3),
        });
        assert_reason(
            &error,
            ErrorCode::InvalidArgument,
            Some("place_out_of_range"),
        );
        assert_eq!(
            h.err(Command::WorkspaceOrder {
                workspace: work,
                to: to(1),
            }),
            CoreError::not_found(Entity::Workspace, work)
        );
    }

    #[test]
    fn rename_checks_names_of_live_projects_of_the_workspace() {
        let mut h = Harness::new();
        let main = h.main();
        let work = h.workspace("Работа");
        let [a, b, c] = ["a", "b", "c"].map(|name| h.add(main, name));
        let x = h.add(work, "x");
        let rename = |project, title: &str| Command::ProjectRename {
            project,
            title: title.into(),
        };
        let outcome = h.ok(rename(a, "  Приложение "));
        assert_eq!(
            outcome.changes,
            vec![Change::ProjectRenamed {
                project: a,
                title: crate::title::Title::new("Приложение").unwrap(),
            }]
        );
        assert_eq!(h.ok(rename(a, "Приложение")).changes, Vec::new());
        // Смена только регистра — настоящее изменение.
        assert_eq!(h.ok(rename(a, "ПРИЛОЖЕНИЕ")).changes.len(), 1);

        let error = h.err(rename(b, "приложение"));
        assert_eq!(error.code(), ErrorCode::NameTaken, "{error}");
        // Имя проекта другого воркспейса и убранного проекта не занято.
        h.ok(rename(b, "x"));
        h.remove(c);
        h.ok(rename(x, "c"));
        assert_eq!(
            h.err(rename(c, "Новое")),
            CoreError::not_found(Entity::Project, c)
        );
        let error = h.err(rename(b, " "));
        assert_eq!(error.code(), ErrorCode::InvalidArgument, "{error}");
    }
}
