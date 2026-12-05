//! Закрытый список намерений вида (ADR-0008, «Намерения `PanelSink`»): действие каталога, которое
//! вид или строка поиска просит у хоста. Хост переводит намерение в команду ядра и сам выбирает
//! её область. Изменение параметра, переключение зоны и переключатель «Проект и рабочая область»
//! (ADR-0008, «Уточнено в P1.8 (планирование): настройки») хост исполняет тем же обработчиком, что
//! клавиша и CLI. Запись сочетания и снятие привязки цели редактора клавиш (ADR-0008, «Уточнено в
//! P1.8 (планирование): редактор клавиш») — тем же обработчиком, что `keymap.record` и
//! `keymap.unbind`.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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
    /// Оконное действие хоста: форма добавления каталога на вкладке из `args` ([`AddTab`]).
    ProjectAddForm,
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
    /// Оконное действие хоста: форма новой рабочей области в проекте с фокусом.
    WorkbenchNew,
    WorkspaceDelete,
    WorkspaceOrder,
    WorkspaceRename,
    /// Изменение параметра настроек: `args` — `{key, value}`
    /// ([`crate::SettingsProjection::set_args`]).
    SettingsSet,
    /// Переключение левой зоны рабочей области панели.
    LayoutToggleNavigator,
    /// Переключение правой зоны рабочей области панели.
    LayoutToggleRight,
    /// Переключение нижней зоны рабочей области панели.
    LayoutToggleBottom,
    /// Оконное действие хоста: переключатель «Проект и рабочая область».
    WorkbenchSwitcher,
    /// Запись сочетания цели: sheet «Записать сочетание» окна. `args` — `{action, args?}`
    /// ([`crate::EditorRowView::target_args`]).
    KeymapRecord,
    /// Снятие привязки цели во всех контекстах редактора: `args` — `{action, args?}`.
    KeymapUnbind,
}

impl Intent {
    /// Все намерения списка.
    pub const ALL: [Intent; 31] = [
        Intent::FolderOpen,
        Intent::ProjectAdd,
        Intent::ProjectForget,
        Intent::ProjectHide,
        Intent::ProjectMove,
        Intent::ProjectOpen,
        Intent::ProjectOrder,
        Intent::ProjectPicker,
        Intent::ProjectAddForm,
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
        Intent::WorkbenchNew,
        Intent::WorkspaceDelete,
        Intent::WorkspaceOrder,
        Intent::WorkspaceRename,
        Intent::SettingsSet,
        Intent::LayoutToggleNavigator,
        Intent::LayoutToggleRight,
        Intent::LayoutToggleBottom,
        Intent::WorkbenchSwitcher,
        Intent::KeymapRecord,
        Intent::KeymapUnbind,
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
            Intent::ProjectAddForm => "project.add_form",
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
            Intent::WorkbenchNew => "workbench.new",
            Intent::WorkspaceDelete => "workspace.delete",
            Intent::WorkspaceOrder => "workspace.order",
            Intent::WorkspaceRename => "workspace.rename",
            Intent::SettingsSet => "settings.set",
            Intent::LayoutToggleNavigator => "layout.toggle.navigator",
            Intent::LayoutToggleRight => "layout.toggle.right",
            Intent::LayoutToggleBottom => "layout.toggle.bottom",
            Intent::WorkbenchSwitcher => "workbench.switcher",
            Intent::KeymapRecord => "keymap.record",
            Intent::KeymapUnbind => "keymap.unbind",
        }
    }

    /// Намерение по имени. `None` — имени в закрытом списке нет.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|intent| intent.name() == name)
    }
}

/// Вкладка формы добавления каталога в `args` намерения `project.add_form`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AddTab {
    /// «Папки».
    Folders,
    /// «Найти в папке».
    Scan,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddTabArgs {
    tab: AddTab,
}

impl AddTab {
    /// `args` намерения `project.add_form` с этой вкладкой.
    #[must_use]
    pub fn args(self) -> Value {
        json!({ "tab": self })
    }

    /// Вкладка из `args` намерения `project.add_form`. Без вкладки, с чужим полем или не объект —
    /// ошибка разбора.
    pub fn from_args(args: &Value) -> Result<Self, serde_json::Error> {
        AddTabArgs::deserialize(args).map(|args| args.tab)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn add_tab_args_round_trip_and_reject_the_rest() {
        for (tab, name) in [(AddTab::Folders, "folders"), (AddTab::Scan, "scan")] {
            assert_eq!(tab.args(), json!({ "tab": name }));
            assert_eq!(AddTab::from_args(&tab.args()).unwrap(), tab);
        }
        for wrong in [
            json!({}),
            json!({"tab": "clone"}),
            json!({"tab": "scan", "query": "x"}),
            json!("scan"),
        ] {
            assert!(AddTab::from_args(&wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn list_is_closed_and_names_are_unique() {
        let names: BTreeSet<_> = Intent::ALL.iter().map(|intent| intent.name()).collect();
        assert_eq!(names.len(), Intent::ALL.len());
        for intent in Intent::ALL {
            assert_eq!(Intent::from_name(intent.name()), Some(intent));
        }
        // Команды без цели, кроме назначенных, и произвольные команды ядра в список не входят.
        for outside in [
            "workspace.create",
            "workspace.restore",
            "panel.close",
            "settings.reload",
            "layout.toggle.side",
            "layout.toggle.plate",
            "keymap.bind",
            "keymap.reload",
            "",
        ] {
            assert_eq!(Intent::from_name(outside), None, "{outside}");
        }
    }
}
