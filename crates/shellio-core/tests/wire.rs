//! Эталоны JSON транспортной границы в `tests/wire/*.json`.
//!
//! Каждый эталон сравнивается со своим образцом в обе стороны: сериализация образца равна
//! эталону как значение JSON, разбор эталона даёт образец. Значения сравниваются, а не текст:
//! порядок ключей карты деталей ошибки зависит от функций `serde_json` в сборке.
//! Эталон меняется только вместе с записью причины в плане.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;
use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use shellio_core::test_support::{SequentialIds, registry};
use shellio_core::{Blocked, MemberState, Origin, SetMember};
use shellio_core::{
    CATALOG_LIMIT, CatalogMatch, CatalogOrder, CatalogSection, Cause, CauseKind, CauseProvider,
    Causes, SnapshotId, Snapshots, Volatile, read_volatile,
};
use shellio_core::{
    Change, Command, CommandValue, CoreError, Diagnostic, Entity, ErrorCode, Event, EventsSince,
    IdGen, ListSlot, OpenOutcome, Panel, PanelData, PanelId, PanelStatus, PluginId, Project,
    ProjectId, ProjectRoot, ProjectRootId, Query, Reply, ReplyValue, Revision, RootError, RootKey,
    RootKind, Route, Snapshot, State, StorageInfo, Title, TreeScope, TreeView, UnixMillis,
    WindowState, Workbench, WorkbenchId, WorkbenchLayout, Workspace, WorkspaceId, read,
};
use shellio_core::{FolderAdded, FolderRefusal, FolderResult, ProjectOpenOutcome};
use shellio_layout::{Dimension, Direction, Edge, Hideable, Viewport, Zone};

fn wire_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/wire")
}

/// Образец эталона любого сериализуемого типа.
trait Sample {
    /// Сверить образец с текстом эталона. `Err` — описание расхождения.
    fn check(&self, text: &str) -> Result<(), String>;
    fn pretty(&self) -> String;
}

impl<T: Serialize + DeserializeOwned + PartialEq + Debug> Sample for T {
    fn check(&self, text: &str) -> Result<(), String> {
        let expected: Value =
            serde_json::from_str(text).map_err(|error| format!("эталон не JSON: {error}"))?;
        let actual = serde_json::to_value(self).map_err(|error| error.to_string())?;
        if expected != actual {
            return Err(format!(
                "сериализация расходится с эталоном, получено:\n{}",
                self.pretty()
            ));
        }
        let parsed: T = serde_json::from_str(text)
            .map_err(|error| format!("эталон не разбирается: {error}"))?;
        if parsed != *self {
            return Err(format!(
                "разбор эталона расходится с образцом:\n{parsed:#?}\n!=\n{self:#?}"
            ));
        }
        Ok(())
    }

    fn pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|error| error.to_string())
    }
}

type Samples = Vec<(String, Box<dyn Sample>)>;

fn sample<T: Sample + 'static>(name: impl Into<String>, value: T) -> (String, Box<dyn Sample>) {
    (name.into(), Box::new(value))
}

fn check_goldens(samples: &Samples) -> Vec<String> {
    let mut failures = Vec::new();
    for (name, sample) in samples {
        let path = wire_dir().join(format!("{name}.json"));
        match fs::read_to_string(&path) {
            Ok(text) => {
                if let Err(reason) = sample.check(&text) {
                    failures.push(format!("{name}: {reason}"));
                }
            }
            Err(error) => failures.push(format!(
                "{name}: нет эталона {} ({error}), образец:\n{}",
                path.display(),
                sample.pretty()
            )),
        }
    }
    failures
}

fn assert_goldens(samples: &Samples) {
    let failures = check_goldens(samples);
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

fn title(name: &str) -> Result<Title, String> {
    Title::new(name).map_err(|error| error.to_string())
}

/// Идентификаторы образцов: последовательные, поэтому эталоны читаемы.
struct Ids {
    workspace: WorkspaceId,
    project: ProjectId,
    root: ProjectRootId,
    workbench: WorkbenchId,
    second_workspace: WorkspaceId,
    second_project: ProjectId,
    second_root: ProjectRootId,
    second_workbench: WorkbenchId,
    navigator: PanelId,
    terminal: PanelId,
}

fn ids() -> Ids {
    let mut generator = SequentialIds::new();
    let generator: &mut dyn IdGen = &mut generator;
    Ids {
        workspace: WorkspaceId::generate(generator),
        project: ProjectId::generate(generator),
        root: ProjectRootId::generate(generator),
        workbench: WorkbenchId::generate(generator),
        second_workspace: WorkspaceId::generate(generator),
        second_project: ProjectId::generate(generator),
        second_root: ProjectRootId::generate(generator),
        second_workbench: WorkbenchId::generate(generator),
        navigator: PanelId::generate(generator),
        terminal: PanelId::generate(generator),
    }
}

fn panel(ids: &Ids, id: PanelId, plugin: &str, name: &str) -> Result<Panel, String> {
    Ok(Panel {
        id,
        workbench: ids.workbench,
        plugin: PluginId::new(plugin).map_err(|error| error.to_string())?,
        title: title(name)?,
        created_at: UnixMillis(1_795_000_000_000),
    })
}

fn command_golden(command: &Command) -> &'static str {
    match command {
        Command::WorkspaceCreate { .. } => "command.workspace.create",
        Command::WorkspaceRename { .. } => "command.workspace.rename",
        Command::ProjectAdd { .. } => "command.project.add",
        Command::ProjectScan { .. } => "command.project.scan",
        Command::ProjectOpen { .. } => "command.project.open",
        Command::FolderOpen { .. } => "command.folder.open",
        Command::ProjectShow { .. } => "command.project.show",
        Command::ProjectHide { .. } => "command.project.hide",
        Command::ProjectOrder { .. } => "command.project.order",
        Command::ProjectRename { .. } => "command.project.rename",
        Command::WorkspaceOrder { .. } => "command.workspace.order",
        Command::ProjectRemove { .. } => "command.project.remove",
        Command::ProjectRestore { .. } => "command.project.restore",
        Command::ProjectForget { .. } => "command.project.forget",
        Command::ProjectMove { .. } => "command.project.move",
        Command::WorkspaceDelete { .. } => "command.workspace.delete",
        Command::WorkspaceRestore { .. } => "command.workspace.restore",
        Command::WorkbenchCreate { .. } => "command.workbench.create",
        Command::WorkbenchRename { .. } => "command.workbench.rename",
        Command::WorkbenchOpen { .. } => "command.workbench.open",
        Command::WindowFocusWorkspace { .. } => "command.window.focus_workspace",
        Command::LayoutSplit { .. } => "command.layout.split",
        Command::PanelFocus { .. } => "command.panel.focus",
        Command::PanelSelect { .. } => "command.panel.select",
        Command::PanelMove { .. } => "command.panel.move",
        Command::PanelMovePart { .. } => "command.panel.move_part",
        Command::PanelClose { .. } => "command.panel.close",
        Command::LayoutResize { .. } => "command.layout.resize",
        Command::LayoutResizeBy { .. } => "command.layout.resize_by",
        Command::TabPrev { .. } => "command.tab.prev",
        Command::TabNext { .. } => "command.tab.next",
        Command::TabSelect { .. } => "command.tab.select",
        Command::LayoutEqual { .. } => "command.layout.equal",
        Command::LayoutZoom { .. } => "command.layout.zoom",
        Command::LayoutOnly { .. } => "command.layout.only",
        Command::LayoutVisibility { .. } => "command.layout.visibility",
        Command::PanelOpen { .. } => "command.panel.open",
        Command::PanelCommand { .. } => "command.panel.command",
    }
}

fn commands() -> Vec<Command> {
    let ids = ids();
    vec![
        Command::WorkspaceCreate {
            title: "Работа".into(),
        },
        Command::WorkspaceRename {
            workspace: ids.workspace,
            title: "Дом".into(),
        },
        Command::ProjectAdd {
            workspace: ids.workspace,
            roots: vec!["/src/shellio".into()],
            title: Some("shellio".into()),
        },
        Command::WorkbenchCreate {
            project: ids.project,
            title: "Ревью".into(),
        },
        Command::WorkbenchRename {
            workbench: ids.workbench,
            title: "Основная".into(),
        },
        Command::WorkbenchOpen {
            workbench: ids.workbench,
        },
        Command::WindowFocusWorkspace {
            workspace: ids.workspace,
        },
        Command::LayoutSplit {
            panel: ids.terminal,
            open: Some("terminal".into()),
            axis: None,
        },
        Command::PanelFocus {
            panel: None,
            workbench: Some(ids.workbench),
            direction: Some(Direction::Left),
        },
        Command::PanelSelect {
            panel: ids.terminal,
        },
        Command::PanelMove {
            panel: ids.terminal,
            zone: Zone::Right,
        },
        Command::PanelMovePart {
            panel: ids.terminal,
            anchor: ids.navigator,
            edge: Some(Edge::After),
        },
        Command::PanelClose {
            panel: ids.terminal,
        },
        Command::LayoutResize {
            workbench: None,
            zone: Zone::Center,
            part_of: Some(ids.terminal),
            size: 500,
        },
        Command::LayoutResizeBy {
            target: Some(ids.terminal),
            workbench: None,
            dimension: Dimension::Width,
            delta: -40,
        },
        Command::TabPrev {
            workbench: ids.workbench,
        },
        Command::TabNext {
            workbench: ids.workbench,
        },
        Command::TabSelect {
            workbench: ids.workbench,
            index: NonZeroU32::MIN.saturating_add(2),
        },
        Command::LayoutEqual {
            workbench: Some(ids.workbench),
            zone: Zone::Bottom,
        },
        Command::LayoutZoom {
            panel: None,
            workbench: Some(ids.workbench),
            off: Some(true),
        },
        Command::LayoutOnly { workbench: None },
        Command::LayoutVisibility {
            workbench: Some(ids.workbench),
            target: Hideable::Plate,
            visible: false,
        },
        Command::PanelOpen {
            plugin: "demo-list".into(),
            workbench: Some(ids.workbench),
            zone: Some(Zone::Right),
            args: Some(serde_json::json!({"key": "c"})),
        },
        Command::PanelCommand {
            panel: ids.terminal,
            name: "demo-list.select".into(),
            args: Some(serde_json::json!({"key": "d"})),
        },
        Command::ProjectShow {
            projects: vec![ids.project, ids.second_project],
            restore: Some(vec![ListSlot {
                project: ids.project,
                workspace: ids.workspace,
                position: 1,
            }]),
        },
        Command::ProjectHide {
            projects: vec![ids.project],
        },
        Command::ProjectOrder {
            project: ids.project,
            to: NonZeroU32::MIN,
        },
        Command::ProjectRename {
            project: ids.project,
            title: "Приложение".into(),
        },
        Command::WorkspaceOrder {
            workspace: ids.second_workspace,
            to: NonZeroU32::MIN,
        },
        Command::ProjectRemove {
            projects: vec![ids.project],
            preview: false,
        },
        Command::ProjectRestore {
            projects: vec![ids.project, ids.second_project],
            preview: true,
        },
        Command::ProjectForget {
            projects: vec![ids.project],
            preview: true,
        },
        Command::ProjectMove {
            projects: vec![ids.project],
            workspace: ids.second_workspace,
            preview: true,
        },
        Command::ProjectScan {
            workspace: ids.workspace,
            path: "/src".into(),
        },
        Command::ProjectOpen {
            project: ids.project,
        },
        Command::FolderOpen {
            path: "/src/shellio".into(),
            workspace: Some(ids.workspace),
        },
        Command::WorkspaceDelete {
            workspace: ids.second_workspace,
        },
        Command::WorkspaceRestore {
            workspace: ids.second_workspace,
        },
    ]
}

fn command_samples() -> Samples {
    commands()
        .into_iter()
        .map(|command| sample(command_golden(&command), command))
        .collect()
}

fn query_golden(query: &Query) -> &'static str {
    match query {
        Query::Tree {
            scope: TreeScope::Workspace(_),
        } => "query.tree.workspace",
        Query::Tree {
            scope: TreeScope::All,
        } => "query.tree.all",
        Query::Status {} => "query.status",
        Query::Layout { .. } => "query.layout",
        Query::Panel { .. } => "query.panel",
        Query::Plugins {} => "query.plugins",
        Query::Catalog { .. } => "query.catalog",
        Query::Causes { .. } => "query.causes",
    }
}

fn query_samples() -> Samples {
    let ids = ids();
    [
        Query::Tree {
            scope: TreeScope::Workspace(ids.workspace),
        },
        Query::Tree {
            scope: TreeScope::All,
        },
        Query::Status {},
        Query::Layout {
            scope: TreeScope::Workspace(ids.workspace),
            workbench: Some(ids.workbench),
        },
        Query::Panel {
            scope: TreeScope::All,
            panel: ids.terminal,
        },
        Query::Plugins {},
        Query::Catalog {
            scope: TreeScope::Workspace(ids.workspace),
            workspace: ids.workspace,
            section: CatalogSection::Listed,
            order: CatalogOrder::Picker,
            search: Some("app".into()),
            matching: CatalogMatch::Substring,
            snapshot: Some(SnapshotId(3)),
            offset: 0,
            limit: CATALOG_LIMIT,
        },
        Query::Causes {
            scope: TreeScope::All,
        },
    ]
    .into_iter()
    .map(|query| sample(query_golden(&query), query))
    .collect()
}

fn change_golden(change: &Change) -> &'static str {
    match change {
        Change::WorkspaceInserted { .. } => "change.workspace_inserted",
        Change::CausesChanged {} => "change.causes_changed",
        Change::WorkspaceRenamed { .. } => "change.workspace_renamed",
        Change::WorkspaceLastWorkbenchSet { .. } => "change.workspace_last_workbench_set",
        Change::WorkspaceDeleted { .. } => "change.workspace_deleted",
        Change::WorkspaceRestored { .. } => "change.workspace_restored",
        Change::ProjectRemoved { .. } => "change.project_removed",
        Change::ProjectRestored { .. } => "change.project_restored",
        Change::ProjectForgotten { .. } => "change.project_forgotten",
        Change::ProjectMoved { .. } => "change.project_moved",
        Change::ProjectInserted { .. } => "change.project_inserted",
        Change::ProjectOpened { .. } => "change.project_opened",
        Change::ProjectLastWorkbenchSet { .. } => "change.project_last_workbench_set",
        Change::ProjectRenamed { .. } => "change.project_renamed",
        Change::ProjectPositionSet { .. } => "change.project_position_set",
        Change::WorkspacePositionSet { .. } => "change.workspace_position_set",
        Change::WorkbenchInserted { .. } => "change.workbench_inserted",
        Change::WorkbenchRenamed { .. } => "change.workbench_renamed",
        Change::WindowSet { .. } => "change.window_set",
        Change::PanelAdd { .. } => "change.panel_add",
        Change::PanelRemove { .. } => "change.panel_remove",
        Change::PanelRehome { .. } => "change.panel_rehome",
        Change::PanelData { .. } => "change.panel_data",
        Change::PanelOpenedFrom { .. } => "change.panel_opened_from",
        Change::PanelStatus { .. } => "change.panel_status",
        Change::LayoutSet { .. } => "change.layout_set",
    }
}

fn change_samples() -> Result<Samples, String> {
    let ids = ids();
    let changes = [
        Change::WorkspaceInserted {
            workspace: Workspace {
                id: ids.workspace,
                title: title("Работа")?,
                position: 0,
                last_workbench: None,
                deleted_at: None,
            },
        },
        Change::WorkspaceRenamed {
            workspace: ids.workspace,
            title: title("Дом")?,
        },
        Change::WorkspaceLastWorkbenchSet {
            workspace: ids.workspace,
            workbench: Some(ids.workbench),
        },
        Change::ProjectInserted {
            project: Project {
                id: ids.project,
                workspace: ids.workspace,
                title: title("shellio")?,
                list_position: Some(0),
                removed_at: None,
                last_opened_at: None,
                last_workbench: None,
            },
            roots: vec![ProjectRoot {
                id: ids.root,
                project: ids.project,
                path: "/src/shellio".into(),
                kind: RootKind::Git,
                key: RootKey::new("/src/shellio/.git"),
            }],
        },
        Change::ProjectOpened {
            project: ids.project,
            at: UnixMillis(1_795_000_000_000),
        },
        Change::ProjectLastWorkbenchSet {
            project: ids.project,
            workbench: Some(ids.workbench),
        },
        Change::ProjectRenamed {
            project: ids.project,
            title: title("Приложение")?,
        },
        Change::ProjectPositionSet {
            project: ids.project,
            workspace: ids.workspace,
            from: Some(2),
            to: None,
        },
        Change::WorkspacePositionSet {
            workspace: ids.second_workspace,
            from: 1,
            to: 0,
        },
        Change::WorkbenchInserted {
            workbench: Workbench {
                id: ids.workbench,
                project: ids.project,
                title: title("Основная")?,
                position: 0,
            },
        },
        Change::WorkbenchRenamed {
            workbench: ids.workbench,
            title: title("Ревью")?,
        },
        Change::WindowSet {
            active: ids.workspace,
            route: Route::WorkspaceHome,
        },
        Change::PanelAdd {
            panel: panel(&ids, ids.terminal, "terminal", "Терминал")?,
        },
        Change::PanelRemove {
            panel: ids.terminal,
        },
        Change::PanelRehome {
            panel: ids.terminal,
            workbench: ids.second_workbench,
        },
        Change::PanelData {
            panel: ids.terminal,
            version: 2,
            data: r#"{"key":"c","history":["a"]}"#.to_owned(),
        },
        Change::PanelOpenedFrom {
            panel: ids.terminal,
            opened_from: Some(ids.navigator),
        },
        Change::PanelStatus {
            panel: ids.terminal,
            status: PanelStatus::StateNewer,
        },
        Change::LayoutSet {
            workbench: ids.workbench,
            layout: WorkbenchLayout::default_for(ids.navigator, ids.terminal),
        },
        Change::CausesChanged {},
        Change::WorkspaceDeleted {
            workspace: ids.second_workspace,
            at: UnixMillis(1_795_000_000_000),
        },
        Change::WorkspaceRestored {
            workspace: ids.second_workspace,
        },
        Change::ProjectRemoved {
            project: ids.project,
            workspace: ids.workspace,
            at: UnixMillis(1_795_000_000_000),
        },
        Change::ProjectRestored {
            project: ids.project,
            workspace: ids.workspace,
        },
        Change::ProjectForgotten {
            project: ids.project,
            workspace: ids.workspace,
        },
        Change::ProjectMoved {
            project: ids.project,
            from: ids.workspace,
            to: ids.second_workspace,
            position: Some(0),
        },
    ];
    Ok(changes
        .into_iter()
        .map(|change| sample(change_golden(&change), change))
        .collect())
}

fn error_sample(code: ErrorCode) -> Result<CoreError, String> {
    let ids = ids();
    Ok(match code {
        ErrorCode::InvalidArgument => CoreError::from(RootError::NotAbsolute {
            path: "src/shellio".into(),
        }),
        ErrorCode::NotFound => CoreError::not_found(Entity::Workspace, ids.workspace),
        ErrorCode::NameTaken => {
            CoreError::name_taken(Entity::Project, &title("shellio")?, ids.project)
        }
        ErrorCode::RootTaken => CoreError::root_taken(
            &RootKey::new("/src/shellio/.git"),
            ids.project,
            ids.workspace,
        ),
        ErrorCode::StorageUnavailable => {
            CoreError::storage_unavailable("запись в state.db не удалась: disk I/O error")
        }
        ErrorCode::StorageConflict => {
            CoreError::storage_conflict("ревизия базы 5 не совпадает с ревизией ядра 4")
        }
        ErrorCode::Busy => CoreError::busy(),
        ErrorCode::ShuttingDown => CoreError::shutting_down(),
        ErrorCode::NoUi => CoreError::no_ui("layout.split"),
    })
}

fn error_samples() -> Result<Samples, String> {
    ErrorCode::ALL
        .into_iter()
        .map(|code| {
            let error = error_sample(code)?;
            assert_eq!(error.code(), code);
            Ok(sample(format!("error.{code}"), error))
        })
        .collect()
}

/// Состояние для эталона дерева: воркспейс с проектом в списке и проектом вне списка,
/// открытая рабочая область и пустой второй воркспейс.
fn tree_state(ids: &Ids) -> Result<State, String> {
    let mut state = State {
        window: WindowState {
            active_workspace: Some(ids.workspace),
            route: Route::Workbench(ids.workbench),
        },
        ..State::default()
    };
    for (id, name, position, last_workbench) in [
        (ids.workspace, "Работа", 0, Some(ids.workbench)),
        (ids.second_workspace, "Дом", 1, None),
    ] {
        state.workspaces.insert(
            id,
            Workspace {
                id,
                title: title(name)?,
                position,
                last_workbench,
                deleted_at: None,
            },
        );
    }
    for (id, name, list_position, last_opened_at) in [
        (
            ids.project,
            "shellio",
            Some(0),
            Some(UnixMillis(1_795_000_000_000)),
        ),
        (ids.second_project, "notes", None, None),
    ] {
        state.projects.insert(
            id,
            Project {
                id,
                workspace: ids.workspace,
                title: title(name)?,
                list_position,
                removed_at: None,
                last_opened_at,
                last_workbench: None,
            },
        );
    }
    for (id, project, path, kind, key) in [
        (
            ids.root,
            ids.project,
            "/src/shellio",
            RootKind::Git,
            "/src/shellio/.git",
        ),
        (
            ids.second_root,
            ids.second_project,
            "/src/notes",
            RootKind::Folder,
            "/src/notes",
        ),
    ] {
        state.roots.insert(
            id,
            ProjectRoot {
                id,
                project,
                path: path.into(),
                kind,
                key: RootKey::new(key),
            },
        );
    }
    for (id, name, position) in [
        (ids.workbench, "Основная", 0),
        (ids.second_workbench, "Ревью", 1),
    ] {
        state.workbenches.insert(
            id,
            Workbench {
                id,
                project: ids.project,
                title: title(name)?,
                position,
            },
        );
    }
    assert_eq!(state.check_invariants(), Vec::new());
    Ok(state)
}

fn storage() -> StorageInfo {
    StorageInfo {
        schema_version: 1,
        state_db: "/state/state.db".into(),
    }
}

fn reply_golden(reply: &Reply) -> &'static str {
    match &reply.value {
        ReplyValue::Tree(TreeView { route: Some(_), .. }) => "reply.tree",
        ReplyValue::Tree(TreeView { route: None, .. }) => "reply.tree.scoped_inactive",
        ReplyValue::Status(_) => "reply.status",
        ReplyValue::Layout(_) => "reply.layout",
        ReplyValue::Panel(_) => "reply.panel_view",
        ReplyValue::Plugins(_) => "reply.plugins",
        ReplyValue::Catalog(_) => "reply.catalog",
        ReplyValue::Causes(_) => "reply.causes",
        ReplyValue::Command(CommandValue::Snapshot { .. }) => "reply.snapshot",
        ReplyValue::Command(CommandValue::Opened { .. }) => "reply.opened",
        ReplyValue::Command(CommandValue::Panel { .. }) => "reply.panel",
        ReplyValue::Command(CommandValue::Workspace { .. }) => "reply.workspace",
        ReplyValue::Command(CommandValue::Project { restored: true, .. }) => {
            "reply.project.restored"
        }
        ReplyValue::Command(CommandValue::Project {
            restored: false, ..
        }) => "reply.project",
        ReplyValue::Command(CommandValue::Workbench { .. }) => "reply.workbench",
        ReplyValue::Command(CommandValue::Added { .. }) => "reply.added",
        ReplyValue::Command(CommandValue::Scanned { .. }) => "reply.scanned",
        ReplyValue::Command(CommandValue::ProjectOpened { .. }) => "reply.project_opened",
        ReplyValue::Command(CommandValue::Hidden { .. }) => "reply.hidden",
        ReplyValue::Command(CommandValue::Shown { .. }) => "reply.shown",
        ReplyValue::Command(CommandValue::Composition { .. }) => "reply.composition",
        ReplyValue::Command(CommandValue::ForgetPreview { .. }) => "reply.forget_preview",
        ReplyValue::Command(CommandValue::Removed { .. }) => "reply.removed",
        ReplyValue::Command(CommandValue::Restored { .. }) => "reply.restored",
        ReplyValue::Command(CommandValue::Forgotten { .. }) => "reply.forgotten",
        ReplyValue::Command(CommandValue::MovePreview { .. }) => "reply.move_preview",
        ReplyValue::Command(CommandValue::Moved { .. }) => "reply.moved",
        ReplyValue::Command(CommandValue::None) => "reply.none",
    }
}

fn reply_samples() -> Result<Samples, String> {
    let ids = ids();
    let mut state = tree_state(&ids)?;
    let registry = registry();
    let causes = Causes::default()
        .replaced(
            CauseProvider::Fixture,
            vec![Cause {
                id: "c1".into(),
                kind: CauseKind::AgentWaiting,
                project: ids.project,
                title: "Агент ждёт ответа".into(),
                related: Vec::new(),
            }],
        )
        .map_err(|error| error.to_string())?
        .unwrap_or_default();
    let snapshots = Snapshots::default();
    let volatile = Volatile {
        causes: &causes,
        snapshots: &snapshots,
    };
    let tree = read_volatile(
        &state,
        &registry,
        Revision(12),
        &storage(),
        None,
        volatile,
        &Query::Tree {
            scope: TreeScope::All,
        },
    )
    .map_err(|error| error.to_string())?;
    // Область неактивного воркспейса: поля окна пусты, активный воркспейс не раскрыт.
    let scoped_inactive = read_volatile(
        &state,
        &registry,
        Revision(12),
        &storage(),
        None,
        volatile,
        &Query::Tree {
            scope: TreeScope::Workspace(ids.second_workspace),
        },
    )
    .map_err(|error| error.to_string())?;
    state.diagnostics.push(Diagnostic {
        table: "projects".into(),
        rowid: 7,
        reason: "висячая ссылка workspace_id".into(),
    });
    let status = read_volatile(
        &state,
        &registry,
        Revision(12),
        &storage(),
        None,
        volatile,
        &Query::Status {},
    )
    .map_err(|error| error.to_string())?;
    with_default_layout(&ids, &mut state)?;
    // Окно 1180×720, как при первом запуске: кадры раскладки по умолчанию.
    let layout = read(
        &state,
        &registry,
        Revision(12),
        &storage(),
        Some(Viewport {
            width: 1180,
            height: 720,
        }),
        &Query::Layout {
            scope: TreeScope::All,
            workbench: None,
        },
    )
    .map_err(|error| error.to_string())?;
    state.apply(&Change::PanelData {
        panel: ids.terminal,
        version: 1,
        data: "null".into(),
    });
    state.apply(&Change::PanelOpenedFrom {
        panel: ids.terminal,
        opened_from: Some(ids.navigator),
    });
    let panel = read_volatile(
        &state,
        &registry,
        Revision(12),
        &storage(),
        None,
        volatile,
        &Query::Panel {
            scope: TreeScope::All,
            panel: ids.terminal,
        },
    )
    .map_err(|error| error.to_string())?;
    let plugins = read_volatile(
        &state,
        &registry,
        Revision(12),
        &storage(),
        None,
        volatile,
        &Query::Plugins {},
    )
    .map_err(|error| error.to_string())?;
    let catalog = read_volatile(
        &state,
        &registry,
        Revision(12),
        &storage(),
        None,
        volatile,
        &Query::Catalog {
            scope: TreeScope::All,
            workspace: ids.workspace,
            section: CatalogSection::All,
            order: CatalogOrder::Name,
            search: None,
            matching: CatalogMatch::Substring,
            snapshot: None,
            offset: 0,
            limit: CATALOG_LIMIT,
        },
    )
    .map_err(|error| error.to_string())?;
    let causes_reply = read_volatile(
        &state,
        &registry,
        Revision(12),
        &storage(),
        None,
        volatile,
        &Query::Causes {
            scope: TreeScope::All,
        },
    )
    .map_err(|error| error.to_string())?;
    let command = |revision, value: CommandValue| Reply {
        revision: Revision(revision),
        value: value.into(),
    };
    let replies = [
        tree,
        scoped_inactive,
        status,
        layout,
        panel,
        plugins,
        catalog,
        causes_reply,
        command(
            12,
            CommandValue::Snapshot {
                snapshot: SnapshotId(1),
            },
        ),
        command(
            14,
            CommandValue::Opened {
                panel: ids.terminal,
                workbench: ids.workbench,
                outcome: OpenOutcome::Moved,
            },
        ),
        command(
            13,
            CommandValue::Panel {
                panel: ids.terminal,
            },
        ),
        command(
            1,
            CommandValue::Workspace {
                workspace: ids.workspace,
            },
        ),
        command(
            2,
            CommandValue::Project {
                project: ids.project,
                root: ids.root,
                restored: false,
            },
        ),
        command(
            17,
            CommandValue::Project {
                project: ids.project,
                root: ids.root,
                restored: true,
            },
        ),
        command(
            18,
            CommandValue::Added {
                added: vec![
                    FolderResult::Added(FolderAdded {
                        path: "/src/shellio".into(),
                        project: ids.project,
                        root: ids.root,
                        restored: false,
                    }),
                    FolderResult::Refused(FolderRefusal {
                        path: "/src/orbit".into(),
                        error: CoreError::root_taken(
                            &RootKey::new("/src/orbit/.git"),
                            ids.second_project,
                            ids.second_workspace,
                        ),
                    }),
                ],
            },
        ),
        command(
            19,
            CommandValue::Scanned {
                registered: vec![FolderAdded {
                    path: "/src/shellio".into(),
                    project: ids.project,
                    root: ids.root,
                    restored: false,
                }],
                taken: vec![FolderRefusal {
                    path: "/src/orbit".into(),
                    error: CoreError::root_taken_flagged(
                        &RootKey::new("/src/orbit/.git"),
                        ids.second_project,
                        ids.second_workspace,
                        true,
                        false,
                    ),
                }],
                failed: vec![FolderRefusal {
                    path: "/src/broken".into(),
                    error: CoreError::from(RootError::GitLinkInvalid {
                        path: "/src/broken/.git".into(),
                    }),
                }],
                truncated: false,
            },
        ),
        command(
            20,
            CommandValue::ProjectOpened {
                project: ids.project,
                workbench: Some(ids.workbench),
                outcome: ProjectOpenOutcome::NewWorkbench,
            },
        ),
        command(
            12,
            CommandValue::Composition {
                ready: vec![ids.project],
                refused: vec![SetMember {
                    project: ids.second_project,
                    state: MemberState::NameTaken,
                }],
            },
        ),
        command(
            12,
            CommandValue::ForgetPreview {
                free: vec![ids.project],
                blocked: vec![Blocked {
                    project: ids.second_project,
                    causes: vec![Cause {
                        id: "s1".into(),
                        kind: CauseKind::LiveSession,
                        project: ids.second_project,
                        title: "Живая сессия".into(),
                        related: Vec::new(),
                    }],
                }],
                refused: vec![SetMember {
                    project: ProjectId::from_bytes([0xee; 16]),
                    state: MemberState::Missing,
                }],
            },
        ),
        command(
            18,
            CommandValue::Removed {
                removed: vec![ids.project],
            },
        ),
        command(
            19,
            CommandValue::Restored {
                restored: vec![ids.project],
            },
        ),
        command(
            20,
            CommandValue::Forgotten {
                forgotten: vec![ids.project],
                kept: vec![ids.second_project],
            },
        ),
        command(
            21,
            CommandValue::MovePreview {
                moving: vec![ids.project, ids.second_project],
                obstacles: vec![Cause {
                    id: "a1".into(),
                    kind: CauseKind::Assignment,
                    project: ids.project,
                    title: "Поручение".into(),
                    related: vec![ProjectId::from_bytes([0xee; 16])],
                }],
                conflicts: vec![ids.second_project],
            },
        ),
        command(
            22,
            CommandValue::Moved {
                moved: vec![ids.project],
                from: ids.workspace,
                to: ids.second_workspace,
            },
        ),
        command(
            3,
            CommandValue::Workbench {
                workbench: ids.workbench,
            },
        ),
        command(
            15,
            CommandValue::Hidden {
                hidden: vec![ListSlot {
                    project: ids.project,
                    workspace: ids.workspace,
                    position: 1,
                }],
            },
        ),
        command(
            16,
            CommandValue::Shown {
                shown: vec![ListSlot {
                    project: ids.project,
                    workspace: ids.workspace,
                    position: 2,
                }],
            },
        ),
        command(12, CommandValue::None),
    ];
    Ok(replies
        .into_iter()
        .map(|reply| sample(reply_golden(&reply), reply))
        .collect())
}

fn event_sample() -> Event {
    let ids = ids();
    Event {
        revision: Revision(12),
        changes: vec![
            Change::WorkspaceLastWorkbenchSet {
                workspace: ids.workspace,
                workbench: Some(ids.workbench),
            },
            Change::WindowSet {
                active: ids.workspace,
                route: Route::Workbench(ids.workbench),
            },
        ],
        origin: Some(Origin::Socket),
    }
}

fn event_samples() -> Samples {
    vec![sample("event", event_sample())]
}

fn events_since_golden(since: &EventsSince) -> &'static str {
    match since {
        EventsSince::Events(_) => "events_since.events",
        EventsSince::Reset(_) => "events_since.reset",
    }
}

/// Панели навигатора и терминала и раскладка по умолчанию открытой рабочей области.
fn with_default_layout(ids: &Ids, state: &mut State) -> Result<(), String> {
    for (id, plugin, name) in [
        (ids.navigator, "navigator", "Навигатор"),
        (ids.terminal, "terminal", "Терминал"),
    ] {
        state.panels.insert(id, panel(ids, id, plugin, name)?);
    }
    state.layouts.insert(
        ids.workbench,
        WorkbenchLayout::default_for(ids.navigator, ids.terminal),
    );
    Ok(())
}

fn events_since_samples() -> Result<Samples, String> {
    let ids = ids();
    let mut state = tree_state(&ids)?;
    with_default_layout(&ids, &mut state)?;
    // Данные, статус и вызывающая панель входят в снимок: текст данных, нечитаемая строка и
    // статус панели не в `ready`.
    state.panel_data.insert(
        ids.navigator,
        PanelData::Text {
            version: 1,
            raw: "null".to_owned(),
        },
    );
    state
        .panel_data
        .insert(ids.terminal, PanelData::Unreadable {});
    state
        .panel_status
        .insert(ids.terminal, PanelStatus::StateCorrupt);
    state.opened_from.insert(ids.terminal, ids.navigator);
    assert_eq!(state.check_invariants(), Vec::new());
    state.diagnostics.push(Diagnostic {
        table: "workspaces".into(),
        rowid: 3,
        reason: "висячая ссылка last_workbench_id".into(),
    });
    let samples = [
        EventsSince::Events(vec![event_sample()]),
        EventsSince::Reset(Snapshot {
            revision: Revision(12),
            state: Arc::new(state),
        }),
    ];
    Ok(samples
        .into_iter()
        .map(|since| sample(events_since_golden(&since), since))
        .collect())
}

fn all_samples() -> Result<Samples, String> {
    Ok([
        command_samples(),
        query_samples(),
        change_samples()?,
        error_samples()?,
        reply_samples()?,
        event_samples(),
        events_since_samples()?,
    ]
    .into_iter()
    .flatten()
    .collect())
}

#[test]
fn commands_match_goldens() {
    assert_goldens(&command_samples());
}

#[test]
fn command_golden_names_follow_command_names() {
    for command in commands() {
        assert_eq!(
            command_golden(&command),
            format!("command.{}", command.name())
        );
    }
}

#[test]
fn queries_match_goldens() {
    assert_goldens(&query_samples());
}

#[test]
fn changes_match_goldens() {
    assert_goldens(&change_samples().unwrap());
}

#[test]
fn errors_match_goldens() {
    assert_goldens(&error_samples().unwrap());
}

#[test]
fn replies_match_goldens() {
    assert_goldens(&reply_samples().unwrap());
}

#[test]
fn events_match_goldens() {
    assert_goldens(&event_samples());
}

#[test]
fn events_since_match_goldens() {
    assert_goldens(&events_since_samples().unwrap());
}

#[test]
fn every_golden_has_exactly_one_sample() {
    let mut names = BTreeMap::new();
    for (name, _) in all_samples().unwrap() {
        *names.entry(name).or_insert(0_u32) += 1;
    }
    let duplicates: Vec<_> = names.iter().filter(|(_, count)| **count > 1).collect();
    assert!(
        duplicates.is_empty(),
        "эталоны с несколькими образцами: {duplicates:?}"
    );

    let files: BTreeSet<String> = fs::read_dir(wire_dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    let expected: BTreeSet<String> = names.keys().map(|name| format!("{name}.json")).collect();
    let orphans: Vec<_> = files.difference(&expected).collect();
    assert!(orphans.is_empty(), "эталоны без образца: {orphans:?}");
    let missing: Vec<_> = expected.difference(&files).collect();
    assert!(missing.is_empty(), "образцы без эталона: {missing:?}");
}

/// Разбор отвергается, и причина — ожидаемая.
fn assert_rejected<T: DeserializeOwned + Debug>(json: &str, reason: &str) {
    match serde_json::from_str::<T>(json) {
        Ok(value) => panic!("{json} разобран как {value:?}"),
        Err(error) => assert!(
            error.to_string().contains(reason),
            "{json}: «{error}» не содержит «{reason}»"
        ),
    }
}

const ID: &str = "00000000-0000-0000-0000-000000000001";

#[test]
fn unknown_command_is_rejected() {
    assert_rejected::<Command>(
        &format!(r#"{{"cmd":"workspace.archive","workspace":"{ID}"}}"#),
        "unknown variant `workspace.archive`",
    );
    assert_rejected::<Command>(r#"{"title":"Работа"}"#, "missing field `cmd`");
}

#[test]
fn extra_command_field_is_rejected() {
    assert_rejected::<Command>(
        r#"{"cmd":"workspace.create","title":"Работа","extra":1}"#,
        "unknown field `extra`",
    );
    assert_rejected::<Command>(
        &format!(r#"{{"cmd":"workbench.open","workbench":"{ID}","workspace":"{ID}"}}"#),
        "unknown field `workspace`",
    );
    assert_rejected::<Command>(
        &format!(r#"{{"cmd":"project.add","workspace":"{ID}","roots":["/src"],"root":"/src"}}"#),
        "unknown field `root`",
    );
}

#[test]
fn unknown_query_and_extra_query_field_are_rejected() {
    assert_rejected::<Query>(r#"{"query":"tree.all"}"#, "unknown variant `tree.all`");
    assert_rejected::<Query>(r#"{"query":"status","extra":1}"#, "unknown field `extra`");
    assert_rejected::<Query>(
        r#"{"query":"tree","scope":"all","extra":1}"#,
        "unknown field `extra`",
    );
    assert_rejected::<Query>(
        &format!(r#"{{"query":"tree","scope":{{"workspace":"{ID}","extra":1}}}}"#),
        "expected map with a single key",
    );
    assert_rejected::<Query>(
        r#"{"query":"tree","scope":"none"}"#,
        "unknown variant `none`",
    );
    assert_rejected::<Query>(r#"{"query":"tree"}"#, "missing field `scope`");
}

#[test]
fn extra_fields_of_outgoing_messages_are_rejected() {
    assert_rejected::<Reply>(
        &format!(r#"{{"revision":1,"value":{{"workspace":"{ID}","extra":1}}}}"#),
        "did not match any variant",
    );
    assert_rejected::<Reply>(
        r#"{"revision":1,"value":null,"extra":1}"#,
        "unknown field `extra`",
    );
    assert_rejected::<Event>(
        r#"{"revision":1,"changes":[],"extra":1}"#,
        "unknown field `extra`",
    );
    assert_rejected::<Change>(
        &format!(r#"{{"change":"workspace_renamed","workspace":"{ID}","title":"Дом","extra":1}}"#),
        "unknown field `extra`",
    );
    assert_rejected::<CoreError>(
        r#"{"code":"busy","message":"","retryable":true,"details":{},"extra":1}"#,
        "unknown field `extra`",
    );
    let state = serde_json::to_string(&State::default()).unwrap();
    assert_rejected::<Snapshot>(
        &format!(r#"{{"revision":1,"state":{state},"extra":1}}"#),
        "unknown field `extra`",
    );
    assert_rejected::<EventsSince>(r#"{"events":[],"extra":1}"#, "expected value");
    assert_rejected::<EventsSince>(r#"{"snapshot":{}}"#, "unknown variant `snapshot`");
}

#[test]
fn scoped_inactive_tree_does_not_reveal_other_workspace() {
    let ids = ids();
    let text = fs::read_to_string(wire_dir().join("reply.tree.scoped_inactive.json")).unwrap();
    let json: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["value"]["active_workspace"], Value::Null);
    assert_eq!(json["value"]["route"], Value::Null);
    for hidden in [
        ids.workspace.to_string(),
        ids.project.to_string(),
        ids.workbench.to_string(),
    ] {
        assert!(!text.contains(&hidden), "эталон раскрывает {hidden}");
    }
}

#[test]
fn command_reply_without_value_is_null() {
    let reply = Reply {
        revision: Revision(4),
        value: CommandValue::None.into(),
    };
    assert_eq!(
        serde_json::to_string(&reply).unwrap(),
        r#"{"revision":4,"value":null}"#
    );
}
