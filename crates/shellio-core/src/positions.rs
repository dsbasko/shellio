//! Порядок и уплотнение позиций внутри родителя (ADR-0025, «Уточнено в P1.7 (планирование)»,
//! «Порядок и уплотнение»).
//!
//! Родитель — список проектов воркспейса или порядок воркспейсов. Уплотнение перенумеровывает
//! все записи родителя с позицией, включая убранные и удалённые, в `0..n-1` с сохранением
//! порядка `(position, id)`. Перестановка двигает живую запись среди живых и раскладывает живые
//! записи по их собственным местам: места неживых не меняются. Результат — только записи, чья
//! позиция изменилась; пустой результат — позиции уже уплотнены.

use crate::ids::{ProjectId, WorkspaceId};
use crate::model::State;

/// Запись родителя с позицией.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot<K> {
    pub id: K,
    pub position: u32,
    /// Живая запись адресуется перестановкой: участник списка без `removed_at` или
    /// неудалённый воркспейс.
    pub live: bool,
}

/// Перестановка: запись `id` встаёт на место `to` среди живых записей родителя, считая с 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reorder<K> {
    pub id: K,
    pub to: usize,
}

/// Отказ перестановки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderError {
    /// Запись не живая или не принадлежит родителю.
    NotLive,
    /// Места `to` среди `live` живых записей нет.
    OutOfRange { to: usize, live: usize },
}

/// Новые позиции записей родителя после необязательной перестановки и уплотнения.
///
/// Записи упорядочиваются по `(position, id)`: совпавшие позиции загруженных записей тоже
/// получают разные номера.
///
/// # Errors
///
/// [`OrderError`], если перестановку выполнить нельзя; тогда позиции не меняются.
pub fn arrange<K: Ord + Copy>(
    slots: impl IntoIterator<Item = Slot<K>>,
    reorder: Option<Reorder<K>>,
) -> Result<Vec<(K, u32)>, OrderError> {
    let mut sequence: Vec<Slot<K>> = slots.into_iter().collect();
    sequence.sort_by_key(|slot| (slot.position, slot.id));

    if let Some(Reorder { id, to }) = reorder {
        let places: Vec<usize> = sequence
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.live)
            .map(|(index, _)| index)
            .collect();
        let mut live: Vec<Slot<K>> = places.iter().map(|&index| sequence[index]).collect();
        let from = live
            .iter()
            .position(|slot| slot.id == id)
            .ok_or(OrderError::NotLive)?;
        if to >= live.len() {
            return Err(OrderError::OutOfRange {
                to,
                live: live.len(),
            });
        }
        let moved = live.remove(from);
        live.insert(to, moved);
        for (&index, slot) in places.iter().zip(live) {
            sequence[index] = slot;
        }
    }

    Ok((0_u32..)
        .zip(sequence)
        .filter(|(position, slot)| *position != slot.position)
        .map(|(position, slot)| (slot.id, position))
        .collect())
}

impl State {
    /// Записи списка проектов воркспейса с позицией, включая убранные.
    pub fn project_list_slots(&self, workspace: WorkspaceId) -> Vec<Slot<ProjectId>> {
        self.projects
            .values()
            .filter(|project| project.workspace == workspace)
            .filter_map(|project| {
                Some(Slot {
                    id: project.id,
                    position: project.list_position?,
                    live: !project.is_removed(),
                })
            })
            .collect()
    }

    /// Все воркспейсы, включая удалённые.
    pub fn workspace_slots(&self) -> Vec<Slot<WorkspaceId>> {
        self.workspaces
            .values()
            .map(|workspace| Slot {
                id: workspace.id,
                position: workspace.position,
                live: !workspace.is_deleted(),
            })
            .collect()
    }

    /// Уплотнение списка проектов воркспейса.
    pub fn compact_project_list(&self, workspace: WorkspaceId) -> Vec<(ProjectId, u32)> {
        arrange(self.project_list_slots(workspace), None).unwrap_or_default()
    }

    /// Уплотнение порядка воркспейсов.
    pub fn compact_workspaces(&self) -> Vec<(WorkspaceId, u32)> {
        arrange(self.workspace_slots(), None).unwrap_or_default()
    }

    /// Перестановка проекта среди живых участников списка его воркспейса с уплотнением.
    ///
    /// # Errors
    ///
    /// [`OrderError::NotLive`] — проекта нет, он вне списка или убран;
    /// [`OrderError::OutOfRange`] — места `to` нет.
    pub fn order_project(
        &self,
        project: ProjectId,
        to: usize,
    ) -> Result<Vec<(ProjectId, u32)>, OrderError> {
        let workspace = self
            .projects
            .get(&project)
            .ok_or(OrderError::NotLive)?
            .workspace;
        arrange(
            self.project_list_slots(workspace),
            Some(Reorder { id: project, to }),
        )
    }

    /// Перестановка воркспейса среди неудалённых с уплотнением.
    ///
    /// # Errors
    ///
    /// [`OrderError::NotLive`] — воркспейса нет или он удалён;
    /// [`OrderError::OutOfRange`] — места `to` нет.
    pub fn order_workspace(
        &self,
        workspace: WorkspaceId,
        to: usize,
    ) -> Result<Vec<(WorkspaceId, u32)>, OrderError> {
        arrange(self.workspace_slots(), Some(Reorder { id: workspace, to }))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::clock::UnixMillis;
    use crate::ids::{IdGen, SequentialIds};
    use crate::model::{Project, Workspace};
    use crate::title::Title;

    fn slot(id: u8, position: u32, live: bool) -> Slot<u8> {
        Slot { id, position, live }
    }

    fn apply(slots: &[Slot<u8>], moved: &[(u8, u32)]) -> Vec<(u8, u32)> {
        let moved: BTreeMap<u8, u32> = moved.iter().copied().collect();
        let mut result: Vec<(u8, u32)> = slots
            .iter()
            .map(|slot| {
                (
                    slot.id,
                    moved.get(&slot.id).copied().unwrap_or(slot.position),
                )
            })
            .collect();
        result.sort_by_key(|&(id, position)| (position, id));
        result
    }

    #[test]
    fn compaction_renumbers_every_kind_of_record_keeping_order() {
        // Живая 0, убранная 3, живая 7, удалённая 9: убранная и удалённая сохраняют место.
        let slots = [
            slot(1, 0, true),
            slot(2, 3, false),
            slot(3, 7, true),
            slot(4, 9, false),
        ];
        let moved = arrange(slots, None).unwrap();
        assert_eq!(moved, [(2, 1), (3, 2), (4, 3)]);
        assert_eq!(apply(&slots, &moved), [(1, 0), (2, 1), (3, 2), (4, 3)]);
    }

    #[test]
    fn compacted_positions_are_unchanged() {
        let slots = [slot(5, 1, true), slot(1, 0, false), slot(9, 2, true)];
        assert_eq!(arrange(slots, None).unwrap(), []);
        assert_eq!(arrange(Vec::<Slot<u8>>::new(), None).unwrap(), []);
    }

    #[test]
    fn colliding_positions_are_split_by_id() {
        let slots = [slot(7, 4, true), slot(3, 4, false), slot(9, 1, true)];
        let moved = arrange(slots, None).unwrap();
        assert_eq!(apply(&slots, &moved), [(9, 0), (3, 1), (7, 2)]);
    }

    #[test]
    fn reorder_moves_live_records_over_their_own_places() {
        // Пример правила «Порядок»: A(0), убранный R(1), B(2); B на строку вверх.
        let (a, r, b) = (1, 2, 3);
        let slots = [slot(a, 0, true), slot(r, 1, false), slot(b, 2, true)];
        let moved = arrange(slots, Some(Reorder { id: b, to: 0 })).unwrap();
        assert_eq!(apply(&slots, &moved), [(b, 0), (r, 1), (a, 2)]);
    }

    #[test]
    fn reorder_compacts_in_the_same_pass() {
        let slots = [
            slot(1, 2, true),
            slot(2, 5, false),
            slot(3, 6, true),
            slot(4, 8, true),
        ];
        let moved = arrange(slots, Some(Reorder { id: 1, to: 2 })).unwrap();
        assert_eq!(apply(&slots, &moved), [(3, 0), (2, 1), (4, 2), (1, 3)]);
        // Место совпадает с текущим: остаётся только уплотнение.
        let moved = arrange(slots, Some(Reorder { id: 3, to: 1 })).unwrap();
        assert_eq!(apply(&slots, &moved), [(1, 0), (2, 1), (3, 2), (4, 3)]);
    }

    #[test]
    fn reorder_refuses_dead_and_missing_records_and_bad_places() {
        let slots = [slot(1, 0, true), slot(2, 1, false), slot(3, 2, true)];
        assert_eq!(
            arrange(slots, Some(Reorder { id: 2, to: 0 })),
            Err(OrderError::NotLive)
        );
        assert_eq!(
            arrange(slots, Some(Reorder { id: 8, to: 0 })),
            Err(OrderError::NotLive)
        );
        assert_eq!(
            arrange(slots, Some(Reorder { id: 1, to: 2 })),
            Err(OrderError::OutOfRange { to: 2, live: 2 })
        );
    }

    fn title(name: &str) -> Title {
        Title::new(name).unwrap()
    }

    struct Fixture {
        state: State,
        work: WorkspaceId,
        deleted: WorkspaceId,
        home: WorkspaceId,
        a: ProjectId,
        r: ProjectId,
        b: ProjectId,
        unlisted: ProjectId,
    }

    fn fixture() -> Fixture {
        let mut ids = SequentialIds::new();
        let ids: &mut dyn IdGen = &mut ids;
        let work = WorkspaceId::generate(ids);
        let deleted = WorkspaceId::generate(ids);
        let home = WorkspaceId::generate(ids);
        let [a, r, b, unlisted] = [(); 4].map(|()| ProjectId::generate(ids));
        let workspace = |id, name: &str, position, deleted_at| Workspace {
            id,
            title: title(name),
            position,
            last_workbench: None,
            deleted_at,
        };
        let project = |id, name: &str, list_position, removed_at| Project {
            id,
            workspace: work,
            title: title(name),
            list_position,
            removed_at,
            last_opened_at: None,
            last_workbench: None,
        };
        let state = State {
            workspaces: BTreeMap::from([
                (work, workspace(work, "Работа", 0, None)),
                (deleted, workspace(deleted, "Архив", 4, Some(UnixMillis(1)))),
                (home, workspace(home, "Дом", 6, None)),
            ]),
            projects: BTreeMap::from([
                (a, project(a, "a", Some(0), None)),
                (r, project(r, "r", Some(1), Some(UnixMillis(2)))),
                (b, project(b, "b", Some(5), None)),
                (unlisted, project(unlisted, "u", None, None)),
            ]),
            ..State::default()
        };
        Fixture {
            state,
            work,
            deleted,
            home,
            a,
            r,
            b,
            unlisted,
        }
    }

    #[test]
    fn project_list_holds_removed_and_skips_unlisted() {
        let f = fixture();
        let mut slots = f.state.project_list_slots(f.work);
        slots.sort_by_key(|slot| slot.position);
        assert_eq!(
            slots,
            [
                Slot {
                    id: f.a,
                    position: 0,
                    live: true
                },
                Slot {
                    id: f.r,
                    position: 1,
                    live: false
                },
                Slot {
                    id: f.b,
                    position: 5,
                    live: true
                },
            ]
        );
        assert_eq!(f.state.compact_project_list(f.work), [(f.b, 2)]);
        assert_eq!(f.state.compact_project_list(f.home), []);
    }

    #[test]
    fn project_order_follows_the_rule_example() {
        let f = fixture();
        assert_eq!(f.state.order_project(f.b, 0), Ok(vec![(f.b, 0), (f.a, 2)]));
        assert_eq!(f.state.order_project(f.r, 0), Err(OrderError::NotLive));
        assert_eq!(
            f.state.order_project(f.unlisted, 0),
            Err(OrderError::NotLive)
        );
        assert_eq!(
            f.state.order_project(f.a, 2),
            Err(OrderError::OutOfRange { to: 2, live: 2 })
        );
    }

    #[test]
    fn workspace_order_skips_deleted_but_compacts_them() {
        let f = fixture();
        assert_eq!(f.state.compact_workspaces(), [(f.deleted, 1), (f.home, 2)]);
        // «Дом» вперёд: удалённый «Архив» остаётся между ними.
        assert_eq!(
            f.state.order_workspace(f.home, 0),
            Ok(vec![(f.home, 0), (f.deleted, 1), (f.work, 2)])
        );
        assert_eq!(
            f.state.order_workspace(f.deleted, 0),
            Err(OrderError::NotLive)
        );
    }
}
