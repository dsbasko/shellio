//! Дельты состояния: их пишет хранилище, применяет память и несёт событие.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::clock::UnixMillis;
use crate::ids::{PanelId, ProjectId, WorkbenchId, WorkspaceId};
use crate::model::{Project, ProjectRoot, Route, State, WindowState, Workbench, Workspace};
use crate::panel::{Panel, PanelData, PanelStatus, WorkbenchLayout};
use crate::title::Title;

/// Изменение состояния. Закрытый перечень: каждое место, которое его разбирает,
/// делает это исчерпывающим `match` без `_`.
///
/// Дельта самодостаточна: несёт записи целиком с идентификаторами, позициями и временем,
/// поэтому применение ничего не вычисляет заново.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    /// Новый воркспейс.
    WorkspaceInserted { workspace: Workspace },
    /// Причины пересчитаны: поверхности перечитывают `query.causes`. Сами причины не хранятся,
    /// дельта ничего не пишет и состояния не меняет.
    CausesChanged {},
    /// Новое имя воркспейса.
    WorkspaceRenamed {
        workspace: WorkspaceId,
        title: Title,
    },
    /// Позиция воркспейса в порядке воркспейсов: `from` — прежняя, `to` — новая.
    WorkspacePositionSet {
        workspace: WorkspaceId,
        from: u32,
        to: u32,
    },
    /// Воркспейс удалён в момент `at`: его убранные проекты уходят вместе с ним.
    WorkspaceDeleted {
        workspace: WorkspaceId,
        at: UnixMillis,
    },
    /// Удалённый воркспейс возвращён вместе со своими убранными проектами.
    WorkspaceRestored { workspace: WorkspaceId },
    /// Последняя открытая рабочая область воркспейса.
    WorkspaceLastWorkbenchSet {
        workspace: WorkspaceId,
        workbench: Option<WorkbenchId>,
    },
    /// Новый проект вместе с корнями.
    ProjectInserted {
        project: Project,
        roots: Vec<ProjectRoot>,
    },
    /// Новое показанное имя проекта.
    ProjectRenamed { project: ProjectId, title: Title },
    /// Позиция проекта в списке воркспейса `workspace`: `from` — прежняя, `to` — новая, `None` —
    /// вне списка. Прежняя позиция и воркспейс нужны подписчикам для уведомления и отмены.
    ProjectPositionSet {
        project: ProjectId,
        workspace: WorkspaceId,
        from: Option<u32>,
        to: Option<u32>,
    },
    /// Проект воркспейса `workspace` убран из каталога в момент `at`: позиция, корни и рабочие
    /// области сохраняются.
    ProjectRemoved {
        project: ProjectId,
        workspace: WorkspaceId,
        at: UnixMillis,
    },
    /// Убранный проект воркспейса `workspace` возвращён в каталог с прежней видимостью.
    ProjectRestored {
        project: ProjectId,
        workspace: WorkspaceId,
    },
    /// Убранный проект воркспейса `workspace` забыт: запись стирается вместе с корнями, рабочими
    /// областями, их панелями, данными панелей и раскладками.
    ProjectForgotten {
        project: ProjectId,
        workspace: WorkspaceId,
    },
    /// Проект перенесён из воркспейса `from` в воркспейс `to` с позицией списка `position`.
    /// Перенос снимает `removed_at`.
    ProjectMoved {
        project: ProjectId,
        from: WorkspaceId,
        to: WorkspaceId,
        position: Option<u32>,
    },
    /// Проект открыт в момент `at`.
    ProjectOpened { project: ProjectId, at: UnixMillis },
    /// Последняя открытая рабочая область проекта. `None` — ссылки больше нет.
    ProjectLastWorkbenchSet {
        project: ProjectId,
        workbench: Option<WorkbenchId>,
    },
    /// Новая рабочая область.
    WorkbenchInserted { workbench: Workbench },
    /// Новое имя рабочей области.
    WorkbenchRenamed {
        workbench: WorkbenchId,
        title: Title,
    },
    /// Активный воркспейс и маршрут окна.
    WindowSet { active: WorkspaceId, route: Route },
    /// Новая панель рабочей области.
    PanelAdd { panel: Panel },
    /// Панель удалена вместе с данными, статусом и записью о вызывающей.
    PanelRemove { panel: PanelId },
    /// Панель переехала в другую рабочую область с тем же `PanelId`.
    PanelRehome {
        panel: PanelId,
        workbench: WorkbenchId,
    },
    /// Данные панели версии `version` исходным текстом JSON.
    PanelData {
        panel: PanelId,
        version: u32,
        data: String,
    },
    /// Вызывающая панель. `None` — записи больше нет.
    PanelOpenedFrom {
        panel: PanelId,
        opened_from: Option<PanelId>,
    },
    /// Статус панели. Хранилище его не пишет.
    PanelStatus { panel: PanelId, status: PanelStatus },
    /// Раскладка рабочей области целиком.
    LayoutSet {
        workbench: WorkbenchId,
        layout: WorkbenchLayout,
    },
}

impl State {
    /// Применить дельту к состоянию, по которому её построил обработчик.
    ///
    /// Вставка заменяет запись с тем же `id`. Изменение записи, которой нет, пропускается:
    /// расхождение с ядром зеркало обнаруживает по ревизии.
    pub fn apply(&mut self, change: &Change) {
        match change {
            Change::WorkspaceInserted { workspace } => {
                self.workspaces.insert(workspace.id, workspace.clone());
            }
            Change::WorkspaceRenamed { workspace, title } => {
                if let Some(record) = self.workspaces.get_mut(workspace) {
                    record.title = title.clone();
                }
            }
            Change::WorkspacePositionSet { workspace, to, .. } => {
                if let Some(record) = self.workspaces.get_mut(workspace) {
                    record.position = *to;
                }
            }
            Change::WorkspaceDeleted { workspace, at } => {
                if let Some(record) = self.workspaces.get_mut(workspace) {
                    record.deleted_at = Some(*at);
                }
            }
            Change::WorkspaceRestored { workspace } => {
                if let Some(record) = self.workspaces.get_mut(workspace) {
                    record.deleted_at = None;
                }
            }
            Change::WorkspaceLastWorkbenchSet {
                workspace,
                workbench,
            } => {
                if let Some(record) = self.workspaces.get_mut(workspace) {
                    record.last_workbench = *workbench;
                }
            }
            Change::ProjectInserted { project, roots } => {
                self.projects.insert(project.id, project.clone());
                for root in roots {
                    self.roots.insert(root.id, root.clone());
                }
            }
            Change::ProjectRenamed { project, title } => {
                if let Some(record) = self.projects.get_mut(project) {
                    record.title = title.clone();
                }
            }
            Change::CausesChanged {} => {}
            Change::ProjectPositionSet { project, to, .. } => {
                if let Some(record) = self.projects.get_mut(project) {
                    record.list_position = *to;
                }
            }
            Change::ProjectRemoved { project, at, .. } => {
                if let Some(record) = self.projects.get_mut(project) {
                    record.removed_at = Some(*at);
                }
            }
            Change::ProjectRestored { project, .. } => {
                if let Some(record) = self.projects.get_mut(project) {
                    record.removed_at = None;
                }
            }
            Change::ProjectForgotten { project, .. } => self.forget_project(*project),
            Change::ProjectMoved {
                project,
                to,
                position,
                ..
            } => {
                if let Some(record) = self.projects.get_mut(project) {
                    record.workspace = *to;
                    record.list_position = *position;
                    record.removed_at = None;
                }
            }
            Change::ProjectOpened { project, at } => {
                if let Some(record) = self.projects.get_mut(project) {
                    record.last_opened_at = Some(*at);
                }
            }
            Change::ProjectLastWorkbenchSet { project, workbench } => {
                if let Some(record) = self.projects.get_mut(project) {
                    record.last_workbench = *workbench;
                }
            }
            Change::WorkbenchInserted { workbench } => {
                self.workbenches.insert(workbench.id, workbench.clone());
            }
            Change::WorkbenchRenamed { workbench, title } => {
                if let Some(record) = self.workbenches.get_mut(workbench) {
                    record.title = title.clone();
                }
            }
            Change::WindowSet { active, route } => {
                self.window = WindowState {
                    active_workspace: Some(*active),
                    route: *route,
                };
            }
            Change::PanelAdd { panel } => {
                self.panels.insert(panel.id, panel.clone());
            }
            Change::PanelRemove { panel } => {
                self.panels.remove(panel);
                self.panel_data.remove(panel);
                self.panel_status.remove(panel);
                self.opened_from.remove(panel);
            }
            Change::PanelRehome { panel, workbench } => {
                if let Some(record) = self.panels.get_mut(panel) {
                    record.workbench = *workbench;
                }
            }
            Change::PanelData {
                panel,
                version,
                data,
            } => {
                if self.panels.contains_key(panel) {
                    self.panel_data.insert(
                        *panel,
                        PanelData::Text {
                            version: *version,
                            raw: data.clone(),
                        },
                    );
                }
            }
            Change::PanelOpenedFrom { panel, opened_from } => {
                if self.panels.contains_key(panel) {
                    match opened_from {
                        Some(caller) => self.opened_from.insert(*panel, *caller),
                        None => self.opened_from.remove(panel),
                    };
                }
            }
            Change::PanelStatus { panel, status } => {
                if self.panels.contains_key(panel) {
                    match status {
                        PanelStatus::Ready => self.panel_status.remove(panel),
                        PanelStatus::PluginMissing
                        | PanelStatus::Duplicate
                        | PanelStatus::StateCorrupt
                        | PanelStatus::InitFailed
                        | PanelStatus::MigrateFailed
                        | PanelStatus::StateNewer => self.panel_status.insert(*panel, *status),
                    };
                }
            }
            Change::LayoutSet { workbench, layout } => {
                self.layouts.insert(*workbench, layout.clone());
            }
        }
    }

    /// Стереть проект вместе с корнями, рабочими областями, их панелями и раскладками.
    fn forget_project(&mut self, project: ProjectId) {
        self.projects.remove(&project);
        self.roots.retain(|_, root| root.project != project);
        let workbenches: BTreeSet<WorkbenchId> = self
            .workbenches
            .values()
            .filter(|workbench| workbench.project == project)
            .map(|workbench| workbench.id)
            .collect();
        self.workbenches.retain(|id, _| !workbenches.contains(id));
        self.layouts.retain(|id, _| !workbenches.contains(id));
        let panels: BTreeSet<PanelId> = self
            .panels
            .values()
            .filter(|panel| workbenches.contains(&panel.workbench))
            .map(|panel| panel.id)
            .collect();
        for panel in &panels {
            self.panels.remove(panel);
            self.panel_data.remove(panel);
            self.panel_status.remove(panel);
            self.opened_from.remove(panel);
        }
    }

    /// Применить дельты по порядку.
    pub fn apply_all<'a>(&mut self, changes: impl IntoIterator<Item = &'a Change>) {
        for change in changes {
            self.apply(change);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::ids::{IdGen, ProjectRootId, SequentialIds};
    use crate::panel::{NAVIGATOR_PLUGIN, PluginId, TERMINAL_PLUGIN};
    use crate::root::{RootKey, RootKind};

    fn title(name: &str) -> Title {
        Title::new(name).unwrap()
    }

    #[test]
    fn every_change_applies_to_its_record() {
        let mut ids = SequentialIds::new();
        let ids: &mut dyn IdGen = &mut ids;
        let workspace = WorkspaceId::generate(ids);
        let project = ProjectId::generate(ids);
        let root = ProjectRootId::generate(ids);
        let workbench = WorkbenchId::generate(ids);

        let workspace_record = Workspace {
            id: workspace,
            title: title("Работа"),
            position: 0,
            last_workbench: None,
            deleted_at: None,
        };
        let project_record = Project {
            id: project,
            workspace,
            title: title("shellio"),
            list_position: Some(0),
            removed_at: None,
            last_opened_at: None,
            last_workbench: None,
        };
        let root_record = ProjectRoot {
            id: root,
            project,
            path: PathBuf::from("/src/shellio"),
            kind: RootKind::Git,
            key: RootKey::new("/src/shellio/.git"),
        };
        let workbench_record = Workbench {
            id: workbench,
            project,
            title: title("Основная"),
            position: 0,
        };

        let mut state = State::default();
        state.apply_all(&[
            Change::WorkspaceInserted {
                workspace: workspace_record.clone(),
            },
            Change::WindowSet {
                active: workspace,
                route: Route::WorkspaceHome,
            },
            Change::ProjectInserted {
                project: project_record.clone(),
                roots: vec![root_record.clone()],
            },
            Change::WorkbenchInserted {
                workbench: workbench_record.clone(),
            },
        ]);
        assert_eq!(state.workspaces[&workspace], workspace_record);
        assert_eq!(state.projects[&project], project_record);
        assert_eq!(state.roots[&root], root_record);
        assert_eq!(state.workbenches[&workbench], workbench_record);
        assert_eq!(state.window.active_workspace, Some(workspace));
        assert_eq!(state.check_invariants(), Vec::new());

        state.apply_all(&[
            Change::WorkspaceRenamed {
                workspace,
                title: title("Дом"),
            },
            Change::WorkbenchRenamed {
                workbench,
                title: title("Ревью"),
            },
            Change::ProjectOpened {
                project,
                at: UnixMillis(42),
            },
            Change::WorkspaceLastWorkbenchSet {
                workspace,
                workbench: Some(workbench),
            },
            Change::ProjectLastWorkbenchSet {
                project,
                workbench: Some(workbench),
            },
            Change::WindowSet {
                active: workspace,
                route: Route::Workbench(workbench),
            },
            Change::ProjectRenamed {
                project,
                title: title("app"),
            },
            Change::ProjectPositionSet {
                project,
                workspace,
                from: Some(0),
                to: None,
            },
            Change::WorkspacePositionSet {
                workspace,
                from: 0,
                to: 3,
            },
        ]);
        assert_eq!(state.projects[&project].title, title("app"));
        assert_eq!(state.projects[&project].list_position, None);
        assert_eq!(state.workspaces[&workspace].position, 3);
        assert_eq!(state.workspaces[&workspace].title, title("Дом"));
        assert_eq!(state.workbenches[&workbench].title, title("Ревью"));
        assert_eq!(
            state.projects[&project].last_opened_at,
            Some(UnixMillis(42))
        );
        assert_eq!(state.workspaces[&workspace].last_workbench, Some(workbench));
        assert_eq!(state.projects[&project].last_workbench, Some(workbench));
        assert_eq!(state.window.route, Route::Workbench(workbench));
        assert_eq!(state.check_invariants(), Vec::new());

        state.apply(&Change::WorkspaceLastWorkbenchSet {
            workspace,
            workbench: None,
        });
        assert_eq!(state.workspaces[&workspace].last_workbench, None);
        state.apply(&Change::ProjectLastWorkbenchSet {
            project,
            workbench: None,
        });
        assert_eq!(state.projects[&project].last_workbench, None);

        let navigator = PanelId::generate(ids);
        let terminal = PanelId::generate(ids);
        let panel = |id, plugin: &str| Panel {
            id,
            workbench,
            plugin: PluginId::new(plugin).unwrap(),
            title: title(plugin),
            created_at: UnixMillis(43),
        };
        let layout = WorkbenchLayout::default_for(navigator, terminal);
        state.apply_all(&[
            Change::PanelAdd {
                panel: panel(navigator, NAVIGATOR_PLUGIN),
            },
            Change::PanelAdd {
                panel: panel(terminal, TERMINAL_PLUGIN),
            },
            Change::LayoutSet {
                workbench,
                layout: layout.clone(),
            },
        ]);
        assert_eq!(state.panels[&navigator], panel(navigator, NAVIGATOR_PLUGIN));
        assert_eq!(state.layouts[&workbench], layout);
        assert_eq!(state.check_invariants(), Vec::new());

        let mut without_terminal = layout;
        without_terminal.zones.center.parts.clear();
        without_terminal.focus = vec![navigator];
        state.apply_all(&[
            Change::LayoutSet {
                workbench,
                layout: without_terminal.clone(),
            },
            Change::PanelRemove { panel: terminal },
        ]);
        assert!(!state.panels.contains_key(&terminal));
        assert_eq!(state.layouts[&workbench], without_terminal);
        assert_eq!(state.check_invariants(), Vec::new());
    }

    #[test]
    fn change_of_missing_record_is_skipped() {
        let mut ids = SequentialIds::new();
        let ids: &mut dyn IdGen = &mut ids;
        let mut state = State::default();
        state.apply_all(&[
            Change::WorkspaceRenamed {
                workspace: WorkspaceId::generate(ids),
                title: title("Нет"),
            },
            Change::WorkspaceLastWorkbenchSet {
                workspace: WorkspaceId::generate(ids),
                workbench: None,
            },
            Change::ProjectOpened {
                project: ProjectId::generate(ids),
                at: UnixMillis(1),
            },
            Change::ProjectLastWorkbenchSet {
                project: ProjectId::generate(ids),
                workbench: None,
            },
            Change::WorkbenchRenamed {
                workbench: WorkbenchId::generate(ids),
                title: title("Нет"),
            },
            Change::ProjectRenamed {
                project: ProjectId::generate(ids),
                title: title("Нет"),
            },
            Change::ProjectPositionSet {
                project: ProjectId::generate(ids),
                workspace: WorkspaceId::generate(ids),
                from: None,
                to: Some(0),
            },
            Change::WorkspacePositionSet {
                workspace: WorkspaceId::generate(ids),
                from: 0,
                to: 1,
            },
            Change::PanelRemove {
                panel: PanelId::generate(ids),
            },
        ]);
        assert_eq!(state, State::default());
    }

    #[test]
    fn change_tag_is_snake_case() {
        let mut ids = SequentialIds::new();
        let change = Change::ProjectOpened {
            project: ProjectId::generate(&mut ids),
            at: UnixMillis(7),
        };
        let json = serde_json::to_value(&change).unwrap();
        assert_eq!(json["change"], "project_opened");
        assert_eq!(json["at"], 7);
        assert_eq!(serde_json::from_value::<Change>(json).unwrap(), change);

        let panel = PanelId::generate(&mut ids);
        let json = serde_json::to_value(Change::PanelRemove { panel }).unwrap();
        assert_eq!(json["change"], "panel_remove");
    }
}
