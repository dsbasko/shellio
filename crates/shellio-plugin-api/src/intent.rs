//! Закрытый список намерений вида (ADR-0008, «Намерения `PanelSink`»): действие каталога, которое
//! вид или строка поиска просит у хоста. Хост переводит намерение в команду ядра и сам выбирает
//! её область.

/// Намерение из закрытого списка. Имя совпадает с именем действия keymap и команды ядра.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Intent {
    FolderOpen,
    ProjectAdd,
    ProjectForget,
    ProjectHide,
    ProjectMove,
    ProjectOpen,
    ProjectOrder,
    /// Оконное действие хоста «Проекты в списке».
    ProjectPicker,
    ProjectRemove,
    ProjectRename,
    ProjectRestore,
    ProjectScan,
    ProjectShow,
    /// Оконное действие хоста «Управление проектами…».
    ProjectsManage,
    /// Уведомление в поток воркспейса-источника.
    Notify,
    /// Переход окна в воркспейс.
    WorkspaceFocus,
    WorkbenchCreate,
    WorkbenchOpen,
    WorkbenchRename,
    WorkspaceDelete,
    WorkspaceOrder,
    WorkspaceRename,
}

impl Intent {
    /// Все намерения списка.
    pub const ALL: [Intent; 22] = [
        Intent::FolderOpen,
        Intent::ProjectAdd,
        Intent::ProjectForget,
        Intent::ProjectHide,
        Intent::ProjectMove,
        Intent::ProjectOpen,
        Intent::ProjectOrder,
        Intent::ProjectPicker,
        Intent::ProjectRemove,
        Intent::ProjectRename,
        Intent::ProjectRestore,
        Intent::ProjectScan,
        Intent::ProjectShow,
        Intent::ProjectsManage,
        Intent::Notify,
        Intent::WorkspaceFocus,
        Intent::WorkbenchCreate,
        Intent::WorkbenchOpen,
        Intent::WorkbenchRename,
        Intent::WorkspaceDelete,
        Intent::WorkspaceOrder,
        Intent::WorkspaceRename,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Intent::FolderOpen => "folder.open",
            Intent::ProjectAdd => "project.add",
            Intent::ProjectForget => "project.forget",
            Intent::ProjectHide => "project.hide",
            Intent::ProjectMove => "project.move",
            Intent::ProjectOpen => "project.open",
            Intent::ProjectOrder => "project.order",
            Intent::ProjectPicker => "project.picker",
            Intent::ProjectRemove => "project.remove",
            Intent::ProjectRename => "project.rename",
            Intent::ProjectRestore => "project.restore",
            Intent::ProjectScan => "project.scan",
            Intent::ProjectShow => "project.show",
            Intent::ProjectsManage => "projects.manage",
            Intent::Notify => "notification.post",
            Intent::WorkspaceFocus => "window.focus_workspace",
            Intent::WorkbenchCreate => "workbench.create",
            Intent::WorkbenchOpen => "workbench.open",
            Intent::WorkbenchRename => "workbench.rename",
            Intent::WorkspaceDelete => "workspace.delete",
            Intent::WorkspaceOrder => "workspace.order",
            Intent::WorkspaceRename => "workspace.rename",
        }
    }

    /// Намерение по имени. `None` — имени в закрытом списке нет.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|intent| intent.name() == name)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn list_is_closed_and_names_are_unique() {
        let names: BTreeSet<_> = Intent::ALL.iter().map(|intent| intent.name()).collect();
        assert_eq!(names.len(), Intent::ALL.len());
        for intent in Intent::ALL {
            assert_eq!(Intent::from_name(intent.name()), Some(intent));
        }
        // Команды без цели, кроме назначенных, и произвольные команды ядра в список не входят.
        for outside in ["workspace.create", "workspace.restore", "panel.close", ""] {
            assert_eq!(Intent::from_name(outside), None, "{outside}");
        }
    }
}
