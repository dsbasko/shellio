//! Команды ядра и их подготовка до актора.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::num::NonZeroU32;

use shellio_layout::{Axis, Dimension, Direction, Edge, Hideable, Zone};

use crate::catalog::SnapshotId;
use crate::causes::Cause;
use crate::error::{CoreError, Entity};
use crate::ids::{PanelId, ProjectId, ProjectRootId, WorkbenchId, WorkspaceId};
use crate::model::{Route, State};
use crate::root::{ResolvedRoot, RootProbe, RootResolver};
use crate::scan::Cancel;
use crate::tree::TreeScope;

/// Внешняя команда ядра. Имена в теге `cmd` стабильны.
///
/// Имена приходят строкой как есть: их проверяет обработчик и отвечает `invalid_argument`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", deny_unknown_fields)]
pub enum Command {
    /// Новый воркспейс в конец списка.
    #[serde(rename = "workspace.create")]
    WorkspaceCreate { title: String },
    /// Переименование воркспейса.
    #[serde(rename = "workspace.rename")]
    WorkspaceRename {
        workspace: WorkspaceId,
        title: String,
    },
    /// Проекты по одной или нескольким папкам в конец списка воркспейса: папка — один проект с
    /// одним корнем. `title` — только у одной папки.
    #[serde(rename = "project.add")]
    ProjectAdd {
        workspace: WorkspaceId,
        roots: Vec<PathBuf>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    /// Найти репозитории в папке `path` и зарегистрировать новые вне списка воркспейса.
    #[serde(rename = "project.scan")]
    ProjectScan {
        workspace: WorkspaceId,
        path: PathBuf,
    },
    /// Открыть проект: последняя рабочая область, иначе первая, иначе новая первая.
    #[serde(rename = "project.open")]
    ProjectOpen { project: ProjectId },
    /// Открыть папку `path` проектом воркспейса `workspace`: найти, добавить или вернуть проект и
    /// открыть его. Без `workspace` — воркспейс области, в области всех воркспейсов — активный.
    #[serde(rename = "folder.open")]
    FolderOpen {
        path: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workspace: Option<WorkspaceId>,
    },
    /// Показ проектов в списке воркспейса: в конец списка, с `restore` — отмена скрытия.
    #[serde(rename = "project.show")]
    ProjectShow {
        projects: Vec<ProjectId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        restore: Option<Vec<ListSlot>>,
    },
    /// Скрытие проектов из списка воркспейса.
    #[serde(rename = "project.hide")]
    ProjectHide { projects: Vec<ProjectId> },
    /// Место `to` (с единицы) проекта среди живых участников списка.
    #[serde(rename = "project.order")]
    ProjectOrder { project: ProjectId, to: NonZeroU32 },
    /// Новое показанное имя проекта.
    #[serde(rename = "project.rename")]
    ProjectRename { project: ProjectId, title: String },
    /// Место `to` (с единицы) воркспейса среди неудалённых.
    #[serde(rename = "workspace.order")]
    WorkspaceOrder {
        workspace: WorkspaceId,
        to: NonZeroU32,
    },
    /// Убрать проекты одного воркспейса из каталога. `preview` — только состав.
    #[serde(rename = "project.remove")]
    ProjectRemove {
        projects: Vec<ProjectId>,
        #[serde(default, skip_serializing_if = "is_false")]
        preview: bool,
    },
    /// Вернуть убранные проекты одного воркспейса. `preview` — состав и конфликты имени.
    #[serde(rename = "project.restore")]
    ProjectRestore {
        projects: Vec<ProjectId>,
        #[serde(default, skip_serializing_if = "is_false")]
        preview: bool,
    },
    /// Забыть убранные проекты одного воркспейса. `preview` — свободные и занятые.
    #[serde(rename = "project.forget")]
    ProjectForget {
        projects: Vec<ProjectId>,
        #[serde(default, skip_serializing_if = "is_false")]
        preview: bool,
    },
    /// Перенести проекты одного воркспейса в воркспейс `workspace`. `preview` — состав и
    /// препятствия.
    #[serde(rename = "project.move")]
    ProjectMove {
        projects: Vec<ProjectId>,
        workspace: WorkspaceId,
        #[serde(default, skip_serializing_if = "is_false")]
        preview: bool,
    },
    /// Удалить пустой воркспейс.
    #[serde(rename = "workspace.delete")]
    WorkspaceDelete { workspace: WorkspaceId },
    /// Вернуть удалённый воркспейс вместе с его убранными проектами.
    #[serde(rename = "workspace.restore")]
    WorkspaceRestore { workspace: WorkspaceId },
    /// Новая рабочая область в конец проекта.
    #[serde(rename = "workbench.create")]
    WorkbenchCreate { project: ProjectId, title: String },
    /// Переименование рабочей области.
    #[serde(rename = "workbench.rename")]
    WorkbenchRename {
        workbench: WorkbenchId,
        title: String,
    },
    /// Открыть рабочую область в окне.
    #[serde(rename = "workbench.open")]
    WorkbenchOpen { workbench: WorkbenchId },
    /// Сделать воркспейс активным.
    #[serde(rename = "window.focus_workspace")]
    WindowFocusWorkspace { workspace: WorkspaceId },
    /// Деление части панели вдоль оси зоны. `open` — plugin id новой панели новой части. `axis` —
    /// ось, которую ждёт вызывающий: не совпала с осью зоны — отказ `split_wrong_axis`.
    #[serde(rename = "layout.split")]
    LayoutSplit {
        panel: PanelId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        open: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        axis: Option<SplitAxis>,
    },
    /// Фокус на панель (`panel`) или на соседнюю плитку по направлению (`direction`).
    #[serde(rename = "panel.focus")]
    PanelFocus {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        panel: Option<PanelId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workbench: Option<WorkbenchId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        direction: Option<Direction>,
    },
    /// Сделать вкладку активной в своей части.
    #[serde(rename = "panel.select")]
    PanelSelect { panel: PanelId },
    /// Перенос панели в последнюю активную часть зоны.
    #[serde(rename = "panel.move")]
    PanelMove { panel: PanelId, zone: Zone },
    /// Перенос вкладки в часть якоря, с `edge` — в новую часть рядом с ней.
    #[serde(rename = "panel.move_part")]
    PanelMovePart {
        panel: PanelId,
        anchor: PanelId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        edge: Option<Edge>,
    },
    /// Закрытие вида панели. Сессии у панели до P2.1 нет, поэтому панель удаляется.
    #[serde(rename = "panel.close")]
    PanelClose { panel: PanelId },
    /// Размер зоны в точках, с `part_of` — доля части этой панели в тысячных.
    #[serde(rename = "layout.resize")]
    LayoutResize {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workbench: Option<WorkbenchId>,
        zone: Zone,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        part_of: Option<PanelId>,
        size: u32,
    },
    /// Размер места панели на `delta` точек: `target` — панель, без неё панель с фокусом рабочей
    /// области (`workbench` или открытой в окне).
    #[serde(rename = "layout.resize_by")]
    LayoutResizeBy {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<PanelId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workbench: Option<WorkbenchId>,
        dimension: Dimension,
        delta: i32,
    },
    /// Предыдущая вкладка части панели с фокусом, по кругу.
    #[serde(rename = "tab.prev")]
    TabPrev { workbench: WorkbenchId },
    /// Следующая вкладка части панели с фокусом, по кругу.
    #[serde(rename = "tab.next")]
    TabNext { workbench: WorkbenchId },
    /// Вкладка с номером `index` (с единицы) части панели с фокусом.
    #[serde(rename = "tab.select")]
    TabSelect {
        workbench: WorkbenchId,
        index: NonZeroU32,
    },
    /// Равные доли частей зоны.
    #[serde(rename = "layout.equal")]
    LayoutEqual {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workbench: Option<WorkbenchId>,
        zone: Zone,
    },
    /// Разворот панели (`panel`) или его снятие (`off: true`).
    #[serde(rename = "layout.zoom")]
    LayoutZoom {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        panel: Option<PanelId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workbench: Option<WorkbenchId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        off: Option<bool>,
    },
    /// Видна только зона с фокусом; повтор возвращает прежнее скрытие.
    #[serde(rename = "layout.only")]
    LayoutOnly {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workbench: Option<WorkbenchId>,
    },
    /// Показ или скрытие колонки навигатора, плитки, правой или нижней зоны.
    #[serde(rename = "layout.visibility")]
    LayoutVisibility {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workbench: Option<WorkbenchId>,
        target: Hideable,
        visible: bool,
    },
    /// Открыть панель плагина по правилу его кардинальности (`open-or-focus`). `args` — контекст
    /// `init` новой панели и `reopen` существующей.
    #[serde(rename = "panel.open")]
    PanelOpen {
        plugin: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workbench: Option<WorkbenchId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        zone: Option<Zone>,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        args: Option<Value>,
    },
    /// Действие плагина над данными панели. `name` — полное имя действия манифеста.
    #[serde(rename = "panel.command")]
    PanelCommand {
        panel: PanelId,
        name: String,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        args: Option<Value>,
    },
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "сигнатура skip_serializing_if у serde"
)]
const fn is_false(value: &bool) -> bool {
    !*value
}

/// Поле `args`, если оно есть в запросе. `null` остаётся значением, а не отсутствием: его
/// отвергает подготовка команды.
fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}

/// `args` команды — объект JSON.
fn object_args(command: &str, args: Option<Value>) -> Result<Option<Value>, CoreError> {
    match args {
        None | Some(Value::Object(_)) => Ok(args),
        Some(_) => Err(CoreError::invalid_argument(
            "args",
            "args_invalid",
            format!("{command}: args — не объект JSON"),
        )),
    }
}

impl Command {
    /// Стабильное имя команды, оно же значение тега `cmd`.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::WorkspaceCreate { .. } => "workspace.create",
            Self::WorkspaceRename { .. } => "workspace.rename",
            Self::ProjectAdd { .. } => "project.add",
            Self::ProjectScan { .. } => "project.scan",
            Self::ProjectOpen { .. } => "project.open",
            Self::FolderOpen { .. } => "folder.open",
            Self::ProjectShow { .. } => "project.show",
            Self::ProjectHide { .. } => "project.hide",
            Self::ProjectOrder { .. } => "project.order",
            Self::ProjectRename { .. } => "project.rename",
            Self::WorkspaceOrder { .. } => "workspace.order",
            Self::ProjectRemove { .. } => "project.remove",
            Self::ProjectRestore { .. } => "project.restore",
            Self::ProjectForget { .. } => "project.forget",
            Self::ProjectMove { .. } => "project.move",
            Self::WorkspaceDelete { .. } => "workspace.delete",
            Self::WorkspaceRestore { .. } => "workspace.restore",
            Self::WorkbenchCreate { .. } => "workbench.create",
            Self::WorkbenchRename { .. } => "workbench.rename",
            Self::WorkbenchOpen { .. } => "workbench.open",
            Self::WindowFocusWorkspace { .. } => "window.focus_workspace",
            Self::LayoutSplit { .. } => "layout.split",
            Self::PanelFocus { .. } => "panel.focus",
            Self::PanelSelect { .. } => "panel.select",
            Self::PanelMove { .. } => "panel.move",
            Self::PanelMovePart { .. } => "panel.move_part",
            Self::PanelClose { .. } => "panel.close",
            Self::LayoutResize { .. } => "layout.resize",
            Self::LayoutResizeBy { .. } => "layout.resize_by",
            Self::TabPrev { .. } => "tab.prev",
            Self::TabNext { .. } => "tab.next",
            Self::TabSelect { .. } => "tab.select",
            Self::LayoutEqual { .. } => "layout.equal",
            Self::LayoutZoom { .. } => "layout.zoom",
            Self::LayoutOnly { .. } => "layout.only",
            Self::LayoutVisibility { .. } => "layout.visibility",
            Self::PanelOpen { .. } => "panel.open",
            Self::PanelCommand { .. } => "panel.command",
        }
    }

    /// Нужен ли команде блокирующий ввод-вывод до актора.
    pub const fn needs_io(&self) -> bool {
        match self {
            Self::ProjectAdd { .. }
            | Self::ProjectScan { .. }
            | Self::ProjectOpen { .. }
            | Self::FolderOpen { .. } => true,
            Self::WorkspaceCreate { .. }
            | Self::WorkspaceRename { .. }
            | Self::ProjectShow { .. }
            | Self::ProjectHide { .. }
            | Self::ProjectOrder { .. }
            | Self::ProjectRename { .. }
            | Self::WorkspaceOrder { .. }
            | Self::ProjectRemove { .. }
            | Self::ProjectRestore { .. }
            | Self::ProjectForget { .. }
            | Self::ProjectMove { .. }
            | Self::WorkspaceDelete { .. }
            | Self::WorkspaceRestore { .. }
            | Self::WorkbenchCreate { .. }
            | Self::WorkbenchRename { .. }
            | Self::WorkbenchOpen { .. }
            | Self::WindowFocusWorkspace { .. }
            | Self::LayoutSplit { .. }
            | Self::PanelFocus { .. }
            | Self::PanelSelect { .. }
            | Self::PanelMove { .. }
            | Self::PanelMovePart { .. }
            | Self::PanelClose { .. }
            | Self::LayoutResize { .. }
            | Self::LayoutResizeBy { .. }
            | Self::TabPrev { .. }
            | Self::TabNext { .. }
            | Self::TabSelect { .. }
            | Self::LayoutEqual { .. }
            | Self::LayoutZoom { .. }
            | Self::LayoutOnly { .. }
            | Self::LayoutVisibility { .. }
            | Self::PanelOpen { .. }
            | Self::PanelCommand { .. } => false,
        }
    }

    /// Область `scope` с целью команды. Цель берётся до подготовки: `prepare` меняет только
    /// корни `project.add` и `project.scan` и пробу `project.open`, от которых цель не зависит.
    pub(crate) const fn in_scope(&self, scope: TreeScope) -> CommandScope {
        CommandScope {
            scope,
            target: self.target(),
        }
    }

    const fn target(&self) -> Target {
        match self {
            // Перенос, включая `preview`, только в области всех воркспейсов: отказ до раскрытия
            // состава и причин.
            Self::WorkspaceCreate { .. }
            | Self::WorkspaceOrder { .. }
            | Self::WorkspaceRestore { .. }
            | Self::ProjectMove { .. } => Target::Global(self.name()),
            Self::WorkspaceRename { workspace, .. }
            | Self::ProjectAdd { workspace, .. }
            | Self::ProjectScan { workspace, .. }
            | Self::WorkspaceDelete { workspace }
            | Self::WindowFocusWorkspace { workspace }
            | Self::FolderOpen {
                workspace: Some(workspace),
                ..
            } => Target::Workspace(*workspace),
            Self::WorkbenchCreate { project, .. }
            | Self::ProjectOrder { project, .. }
            | Self::ProjectRename { project, .. }
            | Self::ProjectOpen { project } => Target::Project(*project),
            Self::WorkbenchRename { workbench, .. }
            | Self::WorkbenchOpen { workbench }
            | Self::TabPrev { workbench }
            | Self::TabNext { workbench }
            | Self::TabSelect { workbench, .. } => Target::Workbench(*workbench),
            Self::LayoutSplit { panel, .. }
            | Self::PanelFocus {
                panel: Some(panel), ..
            }
            | Self::PanelSelect { panel }
            | Self::PanelMove { panel, .. }
            | Self::PanelMovePart { panel, .. }
            | Self::PanelClose { panel }
            | Self::PanelCommand { panel, .. }
            | Self::LayoutResize {
                part_of: Some(panel),
                ..
            }
            | Self::LayoutResizeBy {
                target: Some(panel),
                ..
            }
            | Self::LayoutZoom {
                panel: Some(panel), ..
            } => Target::Panel(*panel),
            Self::PanelFocus {
                panel: None,
                workbench,
                ..
            }
            | Self::LayoutResize {
                part_of: None,
                workbench,
                ..
            }
            | Self::LayoutResizeBy {
                target: None,
                workbench,
                ..
            }
            | Self::LayoutEqual { workbench, .. }
            | Self::LayoutZoom {
                panel: None,
                workbench,
                ..
            }
            | Self::LayoutOnly { workbench }
            | Self::LayoutVisibility { workbench, .. } => match workbench {
                Some(workbench) => Target::Workbench(*workbench),
                None => Target::OpenWorkbench,
            },
            // Набор проектов проверяет обработчик: цель одна, проектов много. Папка без воркспейса
            // целится в воркспейс области или в активный: его выбирает обработчик.
            Self::PanelOpen { .. }
            | Self::FolderOpen {
                workspace: None, ..
            }
            | Self::ProjectShow { .. }
            | Self::ProjectHide { .. }
            | Self::ProjectRemove { .. }
            | Self::ProjectRestore { .. }
            | Self::ProjectForget { .. } => Target::Handler,
        }
    }

    /// Подготовить команду для обработчика. Блокирует только для команд с [`Self::needs_io`]:
    /// корни `project.add` и находки `project.scan` разрешаются здесь, корень `project.open`
    /// проверяется пробой. Ошибка разрешения единственной папки `project.add` и папки
    /// `project.scan` — `invalid_argument`, папки из нескольких — исход этой папки.
    pub(crate) fn prepare(self, io: &Io<'_>) -> Result<PreparedCommand, CoreError> {
        let resolver = io.resolver;
        Ok(match self {
            Self::WorkspaceCreate { title } => PreparedCommand::WorkspaceCreate { title },
            Self::WorkspaceRename { workspace, title } => {
                PreparedCommand::WorkspaceRename { workspace, title }
            }
            Self::ProjectAdd {
                workspace,
                roots,
                title,
            } => PreparedCommand::ProjectAdd {
                workspace,
                roots: prepare_roots(resolver, roots, title.is_some())?,
                title,
            },
            Self::ProjectScan { workspace, path } => {
                let dir = resolver.resolve(&path)?.path;
                let finds = resolver
                    .find_repos(&dir, io.cancel)
                    .map_err(|_| CoreError::scan_cancelled())?;
                let resolved = finds
                    .paths
                    .into_iter()
                    .map(|path| Resolution::of(resolver, path))
                    .collect();
                if io.cancel.is_cancelled() {
                    return Err(CoreError::scan_cancelled());
                }
                PreparedCommand::ProjectScan {
                    workspace,
                    finds: resolved,
                    truncated: finds.truncated,
                }
            }
            Self::ProjectOpen { project } => PreparedCommand::ProjectOpen {
                project,
                probe: io.open_root.map(|path| resolver.probe(path)),
            },
            Self::FolderOpen { path, workspace } => {
                let root = resolver.resolve(&path)?;
                let probe = resolver.probe(&root.path);
                PreparedCommand::FolderOpen {
                    workspace,
                    root,
                    probe,
                }
            }
            Self::ProjectShow { projects, restore } => {
                PreparedCommand::ProjectShow { projects, restore }
            }
            Self::ProjectHide { projects } => PreparedCommand::ProjectHide { projects },
            Self::ProjectOrder { project, to } => PreparedCommand::ProjectOrder { project, to },
            Self::ProjectRename { project, title } => {
                PreparedCommand::ProjectRename { project, title }
            }
            Self::WorkspaceOrder { workspace, to } => {
                PreparedCommand::WorkspaceOrder { workspace, to }
            }
            Self::ProjectRemove { projects, preview } => PreparedCommand::ProjectSet {
                action: SetAction::Remove,
                projects,
                preview,
            },
            Self::ProjectRestore { projects, preview } => PreparedCommand::ProjectSet {
                action: SetAction::Restore,
                projects,
                preview,
            },
            Self::ProjectForget { projects, preview } => PreparedCommand::ProjectSet {
                action: SetAction::Forget,
                projects,
                preview,
            },
            Self::ProjectMove {
                projects,
                workspace,
                preview,
            } => PreparedCommand::ProjectMove {
                projects,
                workspace,
                preview,
            },
            Self::WorkspaceDelete { workspace } => PreparedCommand::WorkspaceDelete { workspace },
            Self::WorkspaceRestore { workspace } => PreparedCommand::WorkspaceRestore { workspace },
            Self::WorkbenchCreate { project, title } => {
                PreparedCommand::WorkbenchCreate { project, title }
            }
            Self::WorkbenchRename { workbench, title } => {
                PreparedCommand::WorkbenchRename { workbench, title }
            }
            Self::WorkbenchOpen { workbench } => PreparedCommand::WorkbenchOpen { workbench },
            Self::WindowFocusWorkspace { workspace } => {
                PreparedCommand::WindowFocusWorkspace { workspace }
            }
            Self::LayoutSplit { panel, open, axis } => {
                PreparedCommand::Layout(LayoutCommand::Split { panel, open, axis })
            }
            Self::PanelFocus {
                panel,
                workbench,
                direction,
            } => PreparedCommand::Layout(match (panel, direction) {
                (Some(panel), None) if workbench.is_none() => LayoutCommand::Focus { panel },
                (None, Some(direction)) => LayoutCommand::FocusDirection {
                    workbench,
                    direction,
                },
                (Some(_), Some(_)) => {
                    return Err(CoreError::arguments_conflict(
                        "direction",
                        "panel.focus: panel и direction не задаются вместе",
                    ));
                }
                (Some(_), None) => {
                    return Err(CoreError::arguments_conflict(
                        "workbench",
                        "panel.focus: рабочая область берётся у панели, workbench не задаётся",
                    ));
                }
                (None, None) => {
                    return Err(CoreError::arguments_conflict(
                        "panel",
                        "panel.focus: нужен panel или direction",
                    ));
                }
            }),
            Self::PanelSelect { panel } => PreparedCommand::Layout(LayoutCommand::Select { panel }),
            Self::PanelMove { panel, zone } => {
                PreparedCommand::Layout(LayoutCommand::Move { panel, zone })
            }
            Self::PanelMovePart {
                panel,
                anchor,
                edge,
            } => PreparedCommand::Layout(LayoutCommand::MovePart {
                panel,
                anchor,
                edge,
            }),
            Self::PanelClose { panel } => PreparedCommand::Layout(LayoutCommand::Close { panel }),
            Self::LayoutResize {
                workbench,
                zone,
                part_of,
                size,
            } => PreparedCommand::Layout(LayoutCommand::Resize {
                workbench,
                zone,
                part_of,
                size,
            }),
            Self::LayoutResizeBy {
                target,
                workbench,
                dimension,
                delta,
            } => {
                if target.is_some() && workbench.is_some() {
                    return Err(CoreError::arguments_conflict(
                        "workbench",
                        "layout.resize_by: рабочая область берётся у панели, workbench не задаётся",
                    ));
                }
                PreparedCommand::Layout(LayoutCommand::ResizeBy {
                    target,
                    workbench,
                    dimension,
                    delta,
                })
            }
            Self::TabPrev { workbench } => PreparedCommand::Layout(LayoutCommand::Tab {
                workbench,
                tab: TabTarget::Prev,
            }),
            Self::TabNext { workbench } => PreparedCommand::Layout(LayoutCommand::Tab {
                workbench,
                tab: TabTarget::Next,
            }),
            Self::TabSelect { workbench, index } => PreparedCommand::Layout(LayoutCommand::Tab {
                workbench,
                tab: TabTarget::At(index),
            }),
            Self::LayoutEqual { workbench, zone } => {
                PreparedCommand::Layout(LayoutCommand::Equal { workbench, zone })
            }
            Self::LayoutZoom {
                panel,
                workbench,
                off,
            } => PreparedCommand::Layout(match (panel, off) {
                (Some(panel), None) if workbench.is_none() => LayoutCommand::Zoom { panel },
                (None, Some(true)) => LayoutCommand::Unzoom { workbench },
                (None, Some(false)) => {
                    return Err(CoreError::arguments_conflict(
                        "off",
                        "layout.zoom: off принимает только true",
                    ));
                }
                (Some(_), Some(_)) => {
                    return Err(CoreError::arguments_conflict(
                        "off",
                        "layout.zoom: panel и off не задаются вместе",
                    ));
                }
                (Some(_), None) => {
                    return Err(CoreError::arguments_conflict(
                        "workbench",
                        "layout.zoom: рабочая область берётся у панели, workbench не задаётся",
                    ));
                }
                (None, None) => {
                    return Err(CoreError::arguments_conflict(
                        "panel",
                        "layout.zoom: нужен panel или off",
                    ));
                }
            }),
            Self::LayoutOnly { workbench } => {
                PreparedCommand::Layout(LayoutCommand::Only { workbench })
            }
            Self::LayoutVisibility {
                workbench,
                target,
                visible,
            } => PreparedCommand::Layout(LayoutCommand::Visibility {
                workbench,
                target,
                visible,
            }),
            Self::PanelOpen {
                plugin,
                workbench,
                zone,
                args,
            } => PreparedCommand::PanelOpen {
                plugin,
                workbench,
                zone,
                args: object_args("panel.open", args)?,
            },
            Self::PanelCommand { panel, name, args } => PreparedCommand::PanelCommand {
                panel,
                name,
                args: object_args("panel.command", args)?,
            },
        })
    }
}

/// Ось деления в запросе `layout.split`: `row` — части рядом, `stack` — одна над другой.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitAxis {
    Row,
    Stack,
}

impl SplitAxis {
    /// Значение на проводе и в `keymap.toml`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Row => "row",
            Self::Stack => "stack",
        }
    }

    /// Ось деления зоны (ADR-0031).
    pub const fn of(zone: Zone) -> Self {
        match zone.axis() {
            Axis::SideBySide => Self::Row,
            Axis::Stacked => Self::Stack,
        }
    }
}

/// Шаг относительного размера: имена keymap `layout.grow`, `layout.shrink`, `layout.wider` и
/// `layout.narrower` (ADR-0010, «Уточнено в P1.6 (планирование)»).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResizeStep {
    Grow,
    Shrink,
    Wider,
    Narrower,
}

impl ResizeStep {
    pub const ALL: [Self; 4] = [Self::Grow, Self::Shrink, Self::Wider, Self::Narrower];

    /// Шаг одного нажатия в точках.
    pub const POINTS: i32 = 40;

    /// Имя действия в keymap.
    pub const fn keymap_name(self) -> &'static str {
        match self {
            Self::Grow => "layout.grow",
            Self::Shrink => "layout.shrink",
            Self::Wider => "layout.wider",
            Self::Narrower => "layout.narrower",
        }
    }

    /// Шаг по имени в keymap.
    pub fn from_keymap_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|step| step.keymap_name() == name)
    }

    /// Команда `layout.resize_by` шага для панели `target`.
    pub const fn command(self, target: PanelId) -> Command {
        let (dimension, delta) = match self {
            Self::Grow => (Dimension::Height, Self::POINTS),
            Self::Shrink => (Dimension::Height, -Self::POINTS),
            Self::Wider => (Dimension::Width, Self::POINTS),
            Self::Narrower => (Dimension::Width, -Self::POINTS),
        };
        Command::LayoutResizeBy {
            target: Some(target),
            workbench: None,
            dimension,
            delta,
        }
    }
}

/// Вкладка команд `tab.*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabTarget {
    Prev,
    Next,
    /// Номер с единицы.
    At(NonZeroU32),
}

/// Команда раскладки после проверки сочетания полей. Рабочую область выбирает обработчик.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LayoutCommand {
    Split {
        panel: PanelId,
        open: Option<String>,
        axis: Option<SplitAxis>,
    },
    Focus {
        panel: PanelId,
    },
    FocusDirection {
        workbench: Option<WorkbenchId>,
        direction: Direction,
    },
    Select {
        panel: PanelId,
    },
    Move {
        panel: PanelId,
        zone: Zone,
    },
    MovePart {
        panel: PanelId,
        anchor: PanelId,
        edge: Option<Edge>,
    },
    Close {
        panel: PanelId,
    },
    Resize {
        workbench: Option<WorkbenchId>,
        zone: Zone,
        part_of: Option<PanelId>,
        size: u32,
    },
    ResizeBy {
        target: Option<PanelId>,
        workbench: Option<WorkbenchId>,
        dimension: Dimension,
        delta: i32,
    },
    Tab {
        workbench: WorkbenchId,
        tab: TabTarget,
    },
    Equal {
        workbench: Option<WorkbenchId>,
        zone: Zone,
    },
    Zoom {
        panel: PanelId,
    },
    Unzoom {
        workbench: Option<WorkbenchId>,
    },
    Only {
        workbench: Option<WorkbenchId>,
    },
    Visibility {
        workbench: Option<WorkbenchId>,
        target: Hideable,
        visible: bool,
    },
}

/// Массовое действие над набором проектов каталога.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SetAction {
    Remove,
    Restore,
    Forget,
}

impl SetAction {
    /// Имя команды.
    pub(crate) const fn command(self) -> &'static str {
        match self {
            Self::Remove => "project.remove",
            Self::Restore => "project.restore",
            Self::Forget => "project.forget",
        }
    }
}

/// Ввод-вывод подготовки команды.
pub(crate) struct Io<'a> {
    pub(crate) resolver: &'a dyn RootResolver,
    /// Флаг отмены `project.scan`.
    pub(crate) cancel: &'a Cancel,
    /// Корень `project.open`, найденный актором: первый по `(path, id)`. `None` — у проекта нет
    /// корня.
    pub(crate) open_root: Option<&'a Path>,
}

impl<'a> Io<'a> {
    /// Подготовка без отмены и без корня `project.open`.
    pub(crate) const fn new(resolver: &'a dyn RootResolver, cancel: &'a Cancel) -> Self {
        Self {
            resolver,
            cancel,
            open_root: None,
        }
    }
}

/// Папка `project.add` или находка `project.scan` с итогом её разрешения.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Resolution {
    pub(crate) path: PathBuf,
    pub(crate) root: Result<ResolvedRoot, CoreError>,
}

impl Resolution {
    fn of(resolver: &dyn RootResolver, path: PathBuf) -> Self {
        let root = resolver.resolve(&path).map_err(CoreError::from);
        Self { path, root }
    }
}

/// Папки `project.add`. Одна папка разрешается с отказом команды, как до P1.7, каждая из
/// нескольких — со своим итогом. Пустой набор и имя у нескольких папок — `invalid_argument`.
fn prepare_roots(
    resolver: &dyn RootResolver,
    roots: Vec<PathBuf>,
    titled: bool,
) -> Result<Vec<Resolution>, CoreError> {
    match roots.as_slice() {
        [] => Err(CoreError::invalid_argument(
            "roots",
            "roots_empty",
            "project.add: нужна хотя бы одна папка".to_owned(),
        )),
        [path] => Ok(vec![Resolution {
            root: Ok(resolver.resolve(path)?),
            path: path.clone(),
        }]),
        _ if titled => Err(CoreError::invalid_argument(
            "title",
            "title_needs_one_root",
            "project.add: имя проекта задаётся только для одной папки".to_owned(),
        )),
        _ => Ok(roots
            .into_iter()
            .map(|path| Resolution::of(resolver, path))
            .collect()),
    }
}

/// Команда, готовая к чистому обработчику: весь ввод-вывод выполнен до актора.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PreparedCommand {
    WorkspaceCreate {
        title: String,
    },
    WorkspaceRename {
        workspace: WorkspaceId,
        title: String,
    },
    /// `project.add` с уже разрешёнными папками.
    ProjectAdd {
        workspace: WorkspaceId,
        roots: Vec<Resolution>,
        title: Option<String>,
    },
    /// `project.scan` с разрешёнными находками.
    ProjectScan {
        workspace: WorkspaceId,
        finds: Vec<Resolution>,
        truncated: bool,
    },
    /// `project.open` с пробой первого корня. `None` — у проекта нет корня.
    ProjectOpen {
        project: ProjectId,
        probe: Option<RootProbe>,
    },
    /// `folder.open` с разрешённым корнем и пробой его каталога.
    FolderOpen {
        workspace: Option<WorkspaceId>,
        root: ResolvedRoot,
        probe: RootProbe,
    },
    ProjectShow {
        projects: Vec<ProjectId>,
        restore: Option<Vec<ListSlot>>,
    },
    ProjectHide {
        projects: Vec<ProjectId>,
    },
    ProjectOrder {
        project: ProjectId,
        to: NonZeroU32,
    },
    ProjectRename {
        project: ProjectId,
        title: String,
    },
    WorkspaceOrder {
        workspace: WorkspaceId,
        to: NonZeroU32,
    },
    /// `project.remove`, `project.restore` и `project.forget`.
    ProjectSet {
        action: SetAction,
        projects: Vec<ProjectId>,
        preview: bool,
    },
    ProjectMove {
        projects: Vec<ProjectId>,
        workspace: WorkspaceId,
        preview: bool,
    },
    WorkspaceDelete {
        workspace: WorkspaceId,
    },
    WorkspaceRestore {
        workspace: WorkspaceId,
    },
    WorkbenchCreate {
        project: ProjectId,
        title: String,
    },
    WorkbenchRename {
        workbench: WorkbenchId,
        title: String,
    },
    WorkbenchOpen {
        workbench: WorkbenchId,
    },
    WindowFocusWorkspace {
        workspace: WorkspaceId,
    },
    Layout(LayoutCommand),
    PanelOpen {
        plugin: String,
        workbench: Option<WorkbenchId>,
        zone: Option<Zone>,
        args: Option<Value>,
    },
    PanelCommand {
        panel: PanelId,
        name: String,
        args: Option<Value>,
    },
}

/// Цель команды для проверки области.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    /// Команда без цели: допустима только в области всех воркспейсов.
    Global(&'static str),
    Workspace(WorkspaceId),
    Project(ProjectId),
    Workbench(WorkbenchId),
    /// Рабочая область панели.
    Panel(PanelId),
    /// Рабочая область, открытая в окне.
    OpenWorkbench,
    /// Область проверяет обработчик: у `panel.open` она идёт после проверки plugin id.
    Handler,
}

/// Область команды и её цель: проверяются до подготовки и в акторе.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CommandScope {
    scope: TreeScope,
    target: Target,
}

impl CommandScope {
    /// Область команды.
    pub(crate) const fn scope(self) -> TreeScope {
        self.scope
    }

    /// Часть проверки, которой не нужно состояние. Идёт до подготовки, поэтому прямой
    /// воркспейс `project.add` вне области отвергается без разрешения корня. Прямой воркспейс
    /// вне области отвергается раньше проверки самой области: так отказ одинаков до и после
    /// подготовки.
    pub(crate) fn precheck(self) -> Result<(), CoreError> {
        let scope = match self.scope {
            TreeScope::All => return Ok(()),
            TreeScope::Workspace(scope) => scope,
        };
        match self.target {
            Target::Global(command) => Err(CoreError::scope_requires_all(command)),
            Target::Workspace(workspace) if workspace != scope => {
                Err(CoreError::not_found(Entity::Workspace, workspace))
            }
            Target::Workspace(_)
            | Target::Project(_)
            | Target::Workbench(_)
            | Target::Panel(_)
            | Target::OpenWorkbench
            | Target::Handler => Ok(()),
        }
    }

    /// Полная проверка на снимке, на котором затем выполняется обработчик. Цель вне области —
    /// `not_found`, как у несуществующей записи.
    pub(crate) fn check(self, state: &State) -> Result<(), CoreError> {
        self.precheck()?;
        let scope = match (self.scope, self.target) {
            (TreeScope::All, _) | (_, Target::Handler) => return Ok(()),
            (TreeScope::Workspace(scope), _) => scope,
        };
        if state.live_workspace(scope).is_none() {
            return Err(CoreError::not_found(Entity::Workspace, scope));
        }
        match self.target {
            Target::Global(_) | Target::Workspace(_) | Target::Handler => Ok(()),
            Target::Project(project) => {
                if state
                    .projects
                    .get(&project)
                    .is_some_and(|record| record.workspace == scope)
                {
                    Ok(())
                } else {
                    Err(CoreError::not_found(Entity::Project, project))
                }
            }
            Target::Workbench(workbench) => {
                if state.workbench_workspace(workbench) == Some(scope) {
                    Ok(())
                } else {
                    Err(CoreError::not_found(Entity::Workbench, workbench))
                }
            }
            Target::Panel(panel) => {
                let owner = state
                    .panels
                    .get(&panel)
                    .and_then(|record| state.workbench_workspace(record.workbench));
                if owner == Some(scope) {
                    Ok(())
                } else {
                    Err(CoreError::not_found(Entity::Panel, panel))
                }
            }
            Target::OpenWorkbench => match open_workbench(state) {
                Some(workbench) if state.workbench_workspace(workbench) != Some(scope) => {
                    Err(CoreError::open_workbench_hidden())
                }
                Some(_) | None => Ok(()),
            },
        }
    }
}

/// Рабочая область, открытая в окне, если она доступна: живая или текущий вид убранного проекта.
pub fn open_workbench(state: &State) -> Option<WorkbenchId> {
    match state.window.route {
        Route::Workbench(workbench) if state.reachable_workbench(workbench).is_some() => {
            Some(workbench)
        }
        Route::Workbench(_) | Route::WorkspaceHome => None,
    }
}

/// Рабочая область команды или чтения раскладки без проверки области доступа: явная доступная,
/// иначе открытая в окне, иначе `no_open_workbench`.
pub(crate) fn chosen_workbench(
    state: &State,
    workbench: Option<WorkbenchId>,
) -> Result<WorkbenchId, CoreError> {
    match workbench {
        Some(workbench) => state
            .reachable_workbench(workbench)
            .map(|record| record.id)
            .ok_or_else(|| CoreError::not_found(Entity::Workbench, workbench)),
        None => open_workbench(state).ok_or_else(CoreError::no_open_workbench),
    }
}

/// Рабочая область чтения `query.layout` в области `scope`: та же проверка области доступа, что у
/// команды без панели, затем тот же выбор рабочей области.
pub(crate) fn scoped_workbench(
    state: &State,
    scope: TreeScope,
    workbench: Option<WorkbenchId>,
) -> Result<WorkbenchId, CoreError> {
    let target = workbench.map_or(Target::OpenWorkbench, Target::Workbench);
    CommandScope { scope, target }.check(state)?;
    chosen_workbench(state, workbench)
}

/// Проверка области по явному проекту: как у команды с проектом.
pub(crate) fn scoped_project(
    state: &State,
    scope: TreeScope,
    project: ProjectId,
) -> Result<(), CoreError> {
    CommandScope {
        scope,
        target: Target::Project(project),
    }
    .check(state)
}

/// Проверка области по явной панели: как у команды с панелью.
pub(crate) fn scoped_panel(
    state: &State,
    scope: TreeScope,
    panel: PanelId,
) -> Result<WorkbenchId, CoreError> {
    CommandScope {
        scope,
        target: Target::Panel(panel),
    }
    .check(state)?;
    panel_workbench(state, panel)
}

/// Рабочая область панели доступной рабочей области. Панель скрытой рабочей области не найдена.
pub(crate) fn panel_workbench(state: &State, panel: PanelId) -> Result<WorkbenchId, CoreError> {
    state
        .panels
        .get(&panel)
        .map(|record| record.workbench)
        .filter(|&workbench| state.reachable_workbench(workbench).is_some())
        .ok_or_else(|| CoreError::not_found(Entity::Panel, panel))
}

/// Исход `panel.open`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenOutcome {
    /// Новая панель.
    Created,
    /// Канонический экземпляр получил фокус на месте.
    Focused,
    /// Канонический экземпляр переехал в целевую рабочую область.
    Moved,
    /// Окно перешло к рабочей области владельца экземпляра.
    Routed,
}

/// Место проекта в списке воркспейса: ответ `project.hide` и `project.show` и вход отмены
/// скрытия (`project.show {restore}`). `position` — позиция в списке `workspace`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListSlot {
    pub project: ProjectId,
    pub workspace: WorkspaceId,
    pub position: u32,
}

/// Почему участник массовой команды не проходит: `set_changed` исполнения и состав `preview`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemberState {
    /// Проекта нет: забыт, не существовал или его воркспейс удалён.
    Missing,
    /// Проект уже в целевом состоянии: убран у `project.remove`, не убран у `project.restore`.
    Unchanged,
    /// Имя возвращаемого проекта занято живым проектом воркспейса или другим участником набора.
    NameTaken,
    /// Забыть можно только убранный проект.
    NotRemoved,
}

/// Участник массовой команды, который не проходит, и причина.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetMember {
    pub project: ProjectId,
    pub state: MemberState,
}

/// Проект с препятствиями «забыть».
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blocked {
    pub project: ProjectId,
    pub causes: Vec<Cause>,
}

/// Папка, ставшая проектом или вернувшая убранный.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FolderAdded {
    pub path: PathBuf,
    pub project: ProjectId,
    pub root: ProjectRootId,
    #[serde(default, skip_serializing_if = "is_false")]
    pub restored: bool,
}

/// Папка, которая не стала проектом, и отказ.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FolderRefusal {
    pub path: PathBuf,
    pub error: CoreError,
}

/// Исход одной папки `project.add` с несколькими папками.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FolderResult {
    Added(FolderAdded),
    Refused(FolderRefusal),
}

/// Исход `project.open` и `folder.open`: у ответов одна форма `{project, workbench, outcome}`,
/// поэтому исходы — одно перечисление, каждая команда даёт своё подмножество.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectOpenOutcome {
    /// `project.open`: открыта существующая рабочая область, последняя или первая.
    Opened,
    /// `project.open`: у проекта не было рабочих областей, создана и открыта первая.
    NewWorkbench,
    /// Каталога корня нет: ничего не изменилось.
    FolderMissing,
    /// `folder.open`: новый корень стал проектом целевого воркспейса и открыт.
    Created,
    /// `folder.open`: проект целевого воркспейса открыт, видимость прежняя.
    Found,
    /// `folder.open`: убранный проект целевого воркспейса возвращён и открыт.
    Restored,
    /// `folder.open`: проект другого воркспейса открыт там. Только в области всех воркспейсов.
    OtherWorkspace,
    /// `folder.open`: корень у убранного проекта другого воркспейса, выбор за вызывающим; ничего не
    /// изменилось. Только в области всех воркспейсов.
    ChoiceRequired,
    /// `folder.open`: корень у проекта удалённого воркспейса; ничего не изменилось. Только в области
    /// всех воркспейсов.
    WorkspaceDeleted,
}

/// Значение ответа команды: идентификаторы созданных записей.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum CommandValue {
    /// `project.hide`: скрытые проекты с исходным воркспейсом и прежней позицией.
    Hidden { hidden: Vec<ListSlot> },
    /// `project.show`: показанные проекты с новой позицией.
    Shown { shown: Vec<ListSlot> },
    /// `panel.open`: панель, рабочая область, где она стоит, и исход.
    Opened {
        panel: PanelId,
        workbench: WorkbenchId,
        outcome: OpenOutcome,
    },
    /// `project.remove` и `project.restore` с `preview`: участники, которые пройдут, и те, что не
    /// пройдут, с причиной.
    Composition {
        ready: Vec<ProjectId>,
        refused: Vec<SetMember>,
    },
    /// `project.forget` с `preview`: свободные, занятые с препятствиями и не проходящие участники.
    ForgetPreview {
        free: Vec<ProjectId>,
        blocked: Vec<Blocked>,
        refused: Vec<SetMember>,
    },
    /// `project.move` с `preview`: проекты набора, препятствия переноса и проекты, чьё имя занято
    /// в целевом воркспейсе.
    MovePreview {
        moving: Vec<ProjectId>,
        obstacles: Vec<Cause>,
        conflicts: Vec<ProjectId>,
    },
    /// `project.move`: перенесённые проекты, исходный и целевой воркспейсы.
    Moved {
        moved: Vec<ProjectId>,
        from: WorkspaceId,
        to: WorkspaceId,
    },
    /// `project.remove`: убранные проекты.
    Removed { removed: Vec<ProjectId> },
    /// `project.restore`: возвращённые проекты.
    Restored { restored: Vec<ProjectId> },
    /// `project.forget`: стёртые проекты и сохранённые из-за препятствий.
    Forgotten {
        forgotten: Vec<ProjectId>,
        kept: Vec<ProjectId>,
    },
    /// `project.add` с несколькими папками: исход каждой по порядку.
    Added { added: Vec<FolderResult> },
    /// `project.scan`: новые находки, зарегистрированные вне списка, занятые корни, отказы
    /// разрешения и признак предела.
    Scanned {
        registered: Vec<FolderAdded>,
        taken: Vec<FolderRefusal>,
        failed: Vec<FolderRefusal>,
        truncated: bool,
    },
    /// `project.open` и `folder.open`: проект, открытая рабочая область и исход. У исходов без
    /// изменений области нет.
    ProjectOpened {
        project: ProjectId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workbench: Option<WorkbenchId>,
        outcome: ProjectOpenOutcome,
    },
    /// `project.add`. `restored` — повторное добавление вернуло убранный проект.
    Project {
        project: ProjectId,
        root: ProjectRootId,
        #[serde(default, skip_serializing_if = "is_false")]
        restored: bool,
    },
    /// `workspace.create`.
    Workspace { workspace: WorkspaceId },
    /// `workbench.create`.
    Workbench { workbench: WorkbenchId },
    /// `layout.split` с `open`: новая панель. `panel.command`: панель действия.
    Panel { panel: PanelId },
    /// `catalog.snapshot_open`: снимок порядка выбора.
    Snapshot { snapshot: SnapshotId },
    /// Команды без значения.
    None,
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::error::ErrorCode;
    use crate::ids::{IdGen, SequentialIds};
    use crate::root::{RootError, RootKey, RootKind};
    use crate::test_support::FakeRootResolver;

    fn all_commands() -> Vec<Command> {
        let mut ids = SequentialIds::new();
        let ids: &mut dyn IdGen = &mut ids;
        let workspace = WorkspaceId::generate(ids);
        let project = ProjectId::generate(ids);
        let workbench = WorkbenchId::generate(ids);
        vec![
            Command::WorkspaceCreate {
                title: "Работа".into(),
            },
            Command::WorkspaceRename {
                workspace,
                title: "Дом".into(),
            },
            Command::ProjectAdd {
                workspace,
                roots: vec!["/src/shellio".into(), "/src/notes".into()],
                title: None,
            },
            Command::ProjectScan {
                workspace,
                path: "/src".into(),
            },
            Command::ProjectOpen { project },
            Command::FolderOpen {
                path: "/src/shellio".into(),
                workspace: Some(workspace),
            },
            Command::WorkbenchCreate {
                project,
                title: "Ревью".into(),
            },
            Command::WorkbenchRename {
                workbench,
                title: "Основная".into(),
            },
            Command::WorkbenchOpen { workbench },
            Command::WindowFocusWorkspace { workspace },
            Command::ProjectShow {
                projects: vec![project],
                restore: Some(vec![ListSlot {
                    project,
                    workspace,
                    position: 2,
                }]),
            },
            Command::ProjectHide {
                projects: vec![project],
            },
            Command::ProjectOrder {
                project,
                to: NonZeroU32::MIN,
            },
            Command::ProjectRename {
                project,
                title: "app".into(),
            },
            Command::WorkspaceOrder {
                workspace,
                to: NonZeroU32::MIN,
            },
            Command::ProjectMove {
                projects: vec![project],
                workspace,
                preview: true,
            },
        ]
    }

    #[test]
    fn name_matches_json_tag() {
        let commands = all_commands();
        assert_eq!(commands.len(), 16);
        for command in commands {
            let json = serde_json::to_value(&command).unwrap();
            assert_eq!(json["cmd"], command.name());
            assert_eq!(serde_json::from_value::<Command>(json).unwrap(), command);
        }
    }

    #[test]
    fn only_folder_commands_need_io() {
        for command in all_commands() {
            assert_eq!(
                command.needs_io(),
                matches!(
                    command.name(),
                    "project.add" | "project.scan" | "project.open" | "folder.open"
                )
            );
        }
    }

    fn prepare(
        command: Command,
        resolver: &dyn RootResolver,
    ) -> Result<PreparedCommand, CoreError> {
        command.prepare(&Io::new(resolver, &Cancel::new()))
    }

    #[test]
    fn prepare_resolves_root_of_project_add() {
        let resolver = FakeRootResolver::new().with_git("/src/wt", "/src/main/.git");
        let mut ids = SequentialIds::new();
        let workspace = WorkspaceId::generate(&mut ids);
        let prepared = prepare(
            Command::ProjectAdd {
                workspace,
                roots: vec!["/src/wt".into()],
                title: Some("Ветка".into()),
            },
            &resolver,
        )
        .unwrap();
        assert_eq!(
            prepared,
            PreparedCommand::ProjectAdd {
                workspace,
                roots: vec![Resolution {
                    path: "/src/wt".into(),
                    root: Ok(ResolvedRoot {
                        path: "/src/wt".into(),
                        kind: RootKind::Git,
                        key: RootKey::new("/src/main/.git"),
                    }),
                }],
                title: Some("Ветка".into()),
            }
        );
    }

    #[test]
    fn prepare_keeps_each_folder_result_of_several_and_refuses_bad_sets() {
        let resolver = FakeRootResolver::new().with(
            "/missing",
            Err(RootError::NotFound {
                path: "/missing".into(),
            }),
        );
        let mut ids = SequentialIds::new();
        let workspace = WorkspaceId::generate(&mut ids);
        let add = |roots: Vec<PathBuf>, title: Option<&str>| Command::ProjectAdd {
            workspace,
            roots,
            title: title.map(str::to_owned),
        };
        let PreparedCommand::ProjectAdd { roots, .. } = prepare(
            add(vec!["/a".into(), "/missing".into(), "rel".into()], None),
            &resolver,
        )
        .unwrap() else {
            panic!("ожидался project.add");
        };
        let reasons: Vec<_> = roots
            .iter()
            .map(|resolution| {
                resolution
                    .root
                    .as_ref()
                    .err()
                    .and_then(|error| error.detail_str("reason"))
            })
            .collect();
        assert_eq!(
            reasons,
            [None, Some("path_not_found"), Some("path_not_absolute")]
        );

        for (roots, title, reason) in [
            (Vec::new(), None, "roots_empty"),
            (
                vec!["/a".into(), "/b".into()],
                Some("x"),
                "title_needs_one_root",
            ),
        ] {
            let error = prepare(add(roots, title), &resolver).unwrap_err();
            assert_eq!(error.detail_str("reason"), Some(reason));
        }
    }

    #[test]
    fn prepare_of_scan_resolves_finds_and_honours_cancel() {
        let finds = crate::scan::Finds {
            paths: vec!["/src/a".into(), "/src/b".into()],
            truncated: true,
        };
        let resolver = FakeRootResolver::new()
            .with_git("/src/a", "/src/a/.git")
            .with_scan("/src", finds);
        let mut ids = SequentialIds::new();
        let workspace = WorkspaceId::generate(&mut ids);
        let scan = || Command::ProjectScan {
            workspace,
            path: "/src".into(),
        };
        let PreparedCommand::ProjectScan {
            finds, truncated, ..
        } = prepare(scan(), &resolver).unwrap()
        else {
            panic!("ожидался project.scan");
        };
        assert!(truncated);
        assert_eq!(finds.len(), 2);
        assert_eq!(finds[0].root.as_ref().unwrap().kind, RootKind::Git);

        let cancel = Cancel::new();
        cancel.cancel();
        let error = scan().prepare(&Io::new(&resolver, &cancel)).unwrap_err();
        assert_eq!(error.detail_str("reason"), Some("cancelled"));
        let error = prepare(
            Command::ProjectScan {
                workspace,
                path: "rel".into(),
            },
            &resolver,
        )
        .unwrap_err();
        assert_eq!(error.detail_str("reason"), Some("path_not_absolute"));
    }

    #[test]
    fn prepare_maps_root_errors_to_invalid_argument() {
        let resolver = FakeRootResolver::new()
            .with(
                "/missing",
                Err(RootError::NotFound {
                    path: "/missing".into(),
                }),
            )
            .with(
                "/file",
                Err(RootError::NotADirectory {
                    path: "/file".into(),
                }),
            );
        let mut ids = SequentialIds::new();
        let workspace = WorkspaceId::generate(&mut ids);
        for (path, reason) in [
            ("rel/dir", "path_not_absolute"),
            ("/missing", "path_not_found"),
            ("/file", "not_a_directory"),
        ] {
            let error = prepare(
                Command::ProjectAdd {
                    workspace,
                    roots: vec![path.into()],
                    title: None,
                },
                &resolver,
            )
            .unwrap_err();
            assert_eq!(error.code(), ErrorCode::InvalidArgument);
            assert_eq!(error.detail_str("reason"), Some(reason));
            assert_eq!(error.detail_str("path"), Some(path));
        }
    }

    #[test]
    fn prepare_keeps_other_commands_without_resolving() {
        struct Panicking;
        impl RootResolver for Panicking {
            fn resolve(&self, path: &Path) -> Result<ResolvedRoot, RootError> {
                panic!("разрешение корня {} не ожидалось", path.display())
            }

            fn probe(&self, path: &Path) -> RootProbe {
                panic!("проба корня {} не ожидалась", path.display())
            }

            fn find_repos(
                &self,
                dir: &Path,
                _: &Cancel,
            ) -> Result<crate::scan::Finds, crate::scan::Cancelled> {
                panic!("поиск в {} не ожидался", dir.display())
            }
        }
        for command in all_commands().into_iter().filter(|c| !c.needs_io()) {
            prepare(command, &Panicking).unwrap();
        }
    }

    /// Имена команд, чтений и действий хоста в исходнике до его тестов: строки вида
    /// `<пространство>.<имя>`.
    fn host_names(source: &str) -> Vec<&str> {
        let code = source.split("#[cfg(test)]").next().unwrap_or(source);
        code.split('"')
            .filter(|piece| {
                piece.contains('.')
                    && piece.split('.').all(|segment| {
                        !segment.is_empty()
                            && segment
                                .chars()
                                .all(|ch| ch.is_ascii_lowercase() || ch == '_')
                    })
            })
            .collect()
    }

    #[test]
    fn host_names_stay_in_namespaces_closed_to_plugins() {
        let sources = [
            (include_str!("command.rs"), "panel.close"),
            (include_str!("query.rs"), "query.layout"),
            (include_str!("ui_command.rs"), "app.quit"),
            // Запросы `ui` и команды галереи объявляет crate управления.
            (
                include_str!("../../shellio-control/src/ui.rs"),
                "gallery.cell",
            ),
            (
                include_str!("../../shellio-control/src/keymap.rs"),
                "keymap.reload",
            ),
            (
                include_str!("../../shellio-control/src/settings.rs"),
                "settings.set",
            ),
        ];
        for (source, known) in sources {
            let names = host_names(source);
            assert!(names.contains(&known), "{known}: {names:?}");
            for name in names {
                let namespace = name.split('.').next().unwrap();
                // Имя хоста в пространстве плагина допускается только точным именем из списка.
                assert!(
                    shellio_plugin_api::HOST_NAMESPACES.contains(&namespace)
                        || shellio_plugin_api::HOST_NAMES_IN_PLUGIN_NAMESPACES.contains(&name),
                    "пространства имён «{namespace}» команды «{name}» нет в HOST_NAMESPACES: \
                     плагин с таким id мог бы объявить действие с именем команды хоста"
                );
            }
        }
    }

    #[test]
    fn values_serialize_as_objects_of_ids() {
        let mut ids = SequentialIds::new();
        let ids: &mut dyn IdGen = &mut ids;
        let project = ProjectId::generate(ids);
        let root = ProjectRootId::generate(ids);
        let value = CommandValue::Project {
            project,
            root,
            restored: false,
        };
        let json = serde_json::to_value(&value).unwrap();
        assert_eq!(json["project"], project.to_string());
        assert_eq!(json["root"], root.to_string());
        assert_eq!(serde_json::from_value::<CommandValue>(json).unwrap(), value);
        assert_eq!(
            serde_json::to_value(CommandValue::None).unwrap(),
            serde_json::Value::Null
        );
    }

    #[test]
    fn resize_steps_are_forty_points_by_keymap_name() {
        let mut ids = SequentialIds::new();
        let panel = PanelId::generate(&mut ids);
        for (step, name, dimension, delta) in [
            (ResizeStep::Grow, "layout.grow", Dimension::Height, 40),
            (ResizeStep::Shrink, "layout.shrink", Dimension::Height, -40),
            (ResizeStep::Wider, "layout.wider", Dimension::Width, 40),
            (
                ResizeStep::Narrower,
                "layout.narrower",
                Dimension::Width,
                -40,
            ),
        ] {
            assert_eq!(step.keymap_name(), name);
            assert_eq!(ResizeStep::from_keymap_name(name), Some(step));
            assert_eq!(
                step.command(panel),
                Command::LayoutResizeBy {
                    target: Some(panel),
                    workbench: None,
                    dimension,
                    delta,
                }
            );
        }
        assert_eq!(ResizeStep::from_keymap_name("layout.resize_by"), None);
    }

    #[test]
    fn split_axis_names_follow_the_zone_axis() {
        for (zone, axis, name) in [
            (Zone::Center, SplitAxis::Row, "row"),
            (Zone::Bottom, SplitAxis::Row, "row"),
            (Zone::Left, SplitAxis::Stack, "stack"),
            (Zone::Right, SplitAxis::Stack, "stack"),
        ] {
            assert_eq!(SplitAxis::of(zone), axis, "{zone:?}");
            assert_eq!(axis.as_str(), name);
            assert_eq!(serde_json::to_value(axis).unwrap(), name);
        }
        // Без `axis` кадр `layout.split` прежний.
        let mut ids = SequentialIds::new();
        let split = Command::LayoutSplit {
            panel: PanelId::generate(&mut ids),
            open: None,
            axis: None,
        };
        assert!(serde_json::to_value(&split).unwrap().get("axis").is_none());
    }
}
