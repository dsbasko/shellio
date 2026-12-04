//! Внимание других воркспейсов (ADR-0025, «Сигналы между воркспейсами»; `S.crossAttention`
//! прототипа, `prototype/js/core/projects.js`). По умолчанию сигналов нет: активный воркспейс
//! остаётся тихим. Настройка «Показывать внимание других воркспейсов» (параметр
//! `workspaces.cross_attention` файла `settings.toml`) даёт число без имён на кнопке воркспейса и
//! разбор этого числа по воркспейсам в его поповере. Активный воркспейс в число не входит.

use std::collections::BTreeMap;

use shellio_core::{CausesView, State, WorkspaceId};

use crate::projections::attention_of;

/// Число внимания по воркспейсам, кроме активного, при включённой настройке `shown`. Воркспейс без
/// причин внимания в разбор не входит; выключенная настройка — разбор пуст.
#[must_use]
pub fn by_workspace(state: &State, causes: &CausesView, shown: bool) -> BTreeMap<WorkspaceId, u32> {
    if !shown {
        return BTreeMap::new();
    }
    state
        .workspaces_in_order()
        .into_iter()
        .filter(|workspace| state.window.active_workspace != Some(workspace.id))
        .filter_map(|workspace| {
            let count = attention_of(state, causes, workspace.id);
            (count > 0).then_some((workspace.id, count))
        })
        .collect()
}

/// Число на кнопке воркспейса: сумма разбора (`S.crossTotal` прототипа).
#[must_use]
pub fn total(marks: &BTreeMap<WorkspaceId, u32>) -> u32 {
    marks
        .values()
        .fold(0_u32, |sum, count| sum.saturating_add(*count))
}

#[cfg(test)]
mod tests {
    use shellio_core::{Cause, CauseKind, Project, ProjectId, Title, UnixMillis, Workspace};

    use super::*;

    fn ws(n: u32) -> WorkspaceId {
        format!("00000000-0000-0000-0000-{n:012}").parse().unwrap()
    }

    fn pr(n: u32) -> ProjectId {
        format!("00000000-0000-0000-0001-{n:012}").parse().unwrap()
    }

    /// «Работа» (1) активна, «Личное» (2) и «Песочница» (3) — другие, «Старое» (4) удалено.
    /// Проект n лежит в воркспейсе из `homes`.
    fn world(homes: &[(u32, u32)]) -> State {
        let mut state = State::default();
        for (n, title, deleted) in [
            (1, "Работа", false),
            (2, "Личное", false),
            (3, "Песочница", false),
            (4, "Старое", true),
        ] {
            state.workspaces.insert(
                ws(n),
                Workspace {
                    id: ws(n),
                    title: Title::new(title).unwrap(),
                    position: n,
                    last_workbench: None,
                    deleted_at: deleted.then_some(UnixMillis(5)),
                },
            );
        }
        for &(n, workspace) in homes {
            state.projects.insert(
                pr(n),
                Project {
                    id: pr(n),
                    workspace: ws(workspace),
                    title: Title::new(&format!("p{n}")).unwrap(),
                    list_position: None,
                    removed_at: None,
                    last_opened_at: None,
                    last_workbench: None,
                },
            );
        }
        state.window.active_workspace = Some(ws(1));
        state
    }

    fn causes(set: &[(&str, CauseKind, u32)]) -> CausesView {
        CausesView {
            causes: set
                .iter()
                .map(|&(id, kind, project)| Cause {
                    id: id.to_owned(),
                    kind,
                    project: pr(project),
                    title: id.to_owned(),
                    related: Vec::new(),
                })
                .collect(),
            attention: Vec::new(),
        }
    }

    #[test]
    fn signals_of_other_workspaces_stay_hidden_by_default() {
        let state = world(&[(1, 1), (2, 2)]);
        let set = causes(&[("w", CauseKind::AgentWaiting, 2)]);
        let marks = by_workspace(&state, &set, false);
        assert!(marks.is_empty(), "активный воркспейс тихий");
        assert_eq!(total(&marks), 0);
    }

    #[test]
    fn only_attention_causes_of_other_workspaces_are_counted() {
        let state = world(&[(1, 1), (2, 2), (3, 2), (4, 3), (5, 4)]);
        let set = causes(&[
            ("own", CauseKind::AgentWaiting, 1),
            ("wait", CauseKind::AgentWaiting, 2),
            ("fail", CauseKind::RunFailed, 3),
            ("task", CauseKind::Assignment, 2),
            ("write", CauseKind::ExternalWrite, 4),
            ("live", CauseKind::LiveSession, 4),
            ("deleted", CauseKind::RunFailed, 5),
            ("gone", CauseKind::RunFailed, 9),
        ]);
        let marks = by_workspace(&state, &set, true);
        assert_eq!(
            marks.into_iter().collect::<Vec<_>>(),
            [(ws(2), 2)],
            "активный, удалённый, препятствия и проект без записи в число не входят"
        );
    }

    #[test]
    fn the_button_shows_the_sum_of_the_breakdown() {
        let state = world(&[(2, 2), (3, 3)]);
        let set = causes(&[
            ("a", CauseKind::AgentWaiting, 2),
            ("b", CauseKind::RunFailed, 2),
            ("c", CauseKind::RunFailed, 3),
        ]);
        let marks = by_workspace(&state, &set, true);
        assert_eq!(
            marks.clone().into_iter().collect::<Vec<_>>(),
            [(ws(2), 2), (ws(3), 1)]
        );
        assert_eq!(total(&marks), 3);
    }

    #[test]
    fn the_count_follows_the_project_and_the_active_workspace() {
        let mut state = world(&[(2, 2)]);
        let set = causes(&[("a", CauseKind::AgentWaiting, 2)]);
        assert_eq!(total(&by_workspace(&state, &set, true)), 1);
        // Перенос проекта в активный воркспейс дельты причин не даёт: число уходит по зеркалу.
        if let Some(project) = state.projects.get_mut(&pr(2)) {
            project.workspace = ws(1);
        }
        assert_eq!(total(&by_workspace(&state, &set, true)), 0);
        // Переход в «Личное» делает «Работу» другим воркспейсом.
        state.window.active_workspace = Some(ws(2));
        assert_eq!(
            by_workspace(&state, &set, true)
                .into_iter()
                .collect::<Vec<_>>(),
            [(ws(1), 1)]
        );
    }
}
