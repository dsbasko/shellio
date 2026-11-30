//! Состояния списка по воркспейсам (правило «Положение списков при возврате»): навигатор живёт
//! по рабочей области, а курсор, раскрытие и фильтр — по воркспейсу. Хранилище одно на фабрику
//! вида и переживает тело панели: область того же воркспейса и возврат в воркспейс получают
//! прежнее состояние.

use std::collections::HashMap;

use shellio_plugin_api::Projections;

use crate::tree::ListState;

/// Состояния списков всех воркспейсов окна.
#[derive(Clone, Debug, Default)]
pub struct Lists {
    by_workspace: HashMap<String, ListState>,
}

impl Lists {
    /// Состояние списка воркспейса проекций, уже сверенное с ними ([`ListState::sync`]).
    /// Состояния воркспейсов, которых в сводке больше нет, забываются.
    pub fn of(&mut self, projections: &Projections) -> &mut ListState {
        let alive = |id: &str| {
            id == projections.workspace || projections.workspaces.iter().any(|w| w.id == id)
        };
        self.by_workspace.retain(|id, _| alive(id));
        let state = self
            .by_workspace
            .entry(projections.workspace.clone())
            .or_default();
        state.sync(projections);
        state
    }

    /// Число воркспейсов с состоянием.
    #[must_use]
    pub fn len(&self) -> usize {
        self.by_workspace.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_workspace.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use shellio_plugin_api::{ProjectNode, RouteView, WorkbenchNode, WorkspaceBrief};

    use super::*;
    use crate::tree::RowKey;

    fn brief(id: &str) -> WorkspaceBrief {
        WorkspaceBrief {
            id: id.to_owned(),
            title: id.to_uppercase(),
            number: None,
            projects: 1,
            attention: 0,
            active: false,
        }
    }

    /// Воркспейс `workspace` с проектом `p` и областями `w1`, `w2`, открыта `workbench`.
    fn world(workspace: &str, workbench: &str, all: &[&str]) -> Projections {
        Projections {
            workspace: workspace.to_owned(),
            route: Some(RouteView::Workbench {
                project: "p".into(),
                workbench: workbench.to_owned(),
            }),
            projects: vec![ProjectNode {
                id: "p".into(),
                title: "P".into(),
                list_position: Some(0),
                last_opened_at: None,
                roots: Vec::new(),
                workbenches: ["w1", "w2"]
                    .iter()
                    .map(|w| WorkbenchNode {
                        id: (*w).to_owned(),
                        title: (*w).to_owned(),
                    })
                    .collect(),
            }],
            workspaces: all.iter().map(|id| brief(id)).collect(),
            ..Projections::default()
        }
    }

    #[test]
    fn state_outlives_the_body_and_belongs_to_its_workspace() {
        let mut lists = Lists::default();
        assert!(lists.is_empty());
        let work = world("work", "w1", &["work", "home"]);
        let state = lists.of(&work);
        assert_eq!(state.cursor(), Some(&RowKey::Workbench("w1".into())));
        state.set_cursor(RowKey::Project("p".into()));
        state.set_filter("pay");

        // Другой воркспейс начинает со своего состояния.
        let home = world("home", "w2", &["work", "home"]);
        let state = lists.of(&home);
        assert_eq!(state.query(), "");
        assert_eq!(state.cursor(), Some(&RowKey::Workbench("w2".into())));
        assert_eq!(lists.len(), 2);

        // Возврат и другая область того же воркспейса: фильтр на месте, смена маршрута курсор
        // не переносит.
        let state = lists.of(&world("work", "w2", &["work", "home"]));
        assert_eq!(state.query(), "pay");
        assert!(state.is_expanded("p"));
        let rows = state.rows(&work, None);
        assert_eq!(state.resolve(&rows), None);
        state.set_filter("");
        state.sync(&work);
        let rows = state.rows(&work, None);
        assert!(state.resolve(&rows).is_some());
    }

    #[test]
    fn return_to_the_workspace_keeps_a_collapsed_current_project() {
        let mut lists = Lists::default();
        let work = world("work", "w1", &["work", "home"]);
        let state = lists.of(&work);
        assert!(state.is_expanded("p"));
        state.toggle("p");
        // Окно ушло в другой воркспейс: у проекций этого маршрута нет.
        let away = Projections {
            route: None,
            ..work.clone()
        };
        assert!(!lists.of(&away).is_expanded("p"));
        assert!(!lists.of(&work).is_expanded("p"));
        // Новый маршрут раскрывает текущий проект снова.
        assert!(
            lists
                .of(&world("work", "w2", &["work", "home"]))
                .is_expanded("p")
        );
    }

    #[test]
    fn deleted_workspace_is_forgotten() {
        let mut lists = Lists::default();
        lists.of(&world("work", "w1", &["work", "home"]));
        lists.of(&world("home", "w1", &["work", "home"]));
        assert_eq!(lists.len(), 2);
        lists.of(&world("home", "w1", &["home"]));
        assert_eq!(lists.len(), 1);
        // Сводка без своего воркспейса состояние вида не стирает.
        lists.of(&world("home", "w1", &[]));
        assert_eq!(lists.len(), 1);
    }
}
