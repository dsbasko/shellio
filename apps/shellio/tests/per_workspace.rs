//! Первый продуктовый потребитель `PerWorkspace` (ADR-0008): каталог «Все проекты» на ядре в памяти с
//! настоящим реестром приложения. Открытие из другой рабочей области того же воркспейса переносит
//! ту же панель (`moved`), другой воркспейс получает свой экземпляр.

// allow-unwrap-in-tests не распространяется на вспомогательные функции интеграционного теста.
#![allow(clippy::unwrap_used)]

use std::error::Error;

use shellio::plugins;
use shellio_core::test_support::{FakeRootResolver, ManualClock, MemoryPersist, SequentialIds};
use shellio_core::{
    Command, CommandValue, Core, CoreHandle, OpenOutcome, PanelId, ReplyValue, State, UnixMillis,
    WorkbenchId, WorkspaceId,
};
use shellio_layout::Viewport;
use shellio_plugin_api::Cardinality;
use tokio::runtime::Handle;

type TestResult<T> = Result<T, Box<dyn Error>>;

const NOW: UnixMillis = UnixMillis(1_795_000_000_000);
const CATALOG: &str = "projects";

async fn value(core: &CoreHandle, command: Command) -> TestResult<CommandValue> {
    match core.request(command).await?.value {
        ReplyValue::Command(value) => Ok(value),
        other => Err(format!("ожидался ответ команды, получено {other:?}").into()),
    }
}

async fn state(core: &CoreHandle) -> TestResult<State> {
    Ok(State::clone(&core.subscribe().await?.0.state))
}

/// Проект воркспейса и его рабочие области с названиями `titles`.
async fn benches(
    core: &CoreHandle,
    workspace: WorkspaceId,
    root: &str,
    titles: &[&str],
) -> TestResult<Vec<WorkbenchId>> {
    let add = Command::ProjectAdd {
        workspace,
        roots: vec![root.into()],
        title: None,
    };
    let CommandValue::Project { project, .. } = value(core, add).await? else {
        return Err("ожидался проект".into());
    };
    let mut out = Vec::new();
    for title in titles {
        let create = Command::WorkbenchCreate {
            project,
            title: (*title).into(),
        };
        let CommandValue::Workbench { workbench } = value(core, create).await? else {
            return Err("ожидалась рабочая область".into());
        };
        out.push(workbench);
    }
    Ok(out)
}

/// `panel.open` каталога в рабочей области: панель, где она стоит, и исход.
async fn open(
    core: &CoreHandle,
    workbench: WorkbenchId,
) -> TestResult<(PanelId, WorkbenchId, OpenOutcome)> {
    let command = Command::PanelOpen {
        plugin: CATALOG.into(),
        workbench: Some(workbench),
        zone: None,
        args: None,
    };
    match value(core, command).await? {
        CommandValue::Opened {
            panel,
            workbench,
            outcome,
        } => Ok((panel, workbench, outcome)),
        other => Err(format!("ожидался исход открытия, получено {other:?}").into()),
    }
}

fn placed(state: &State, workbench: WorkbenchId, panel: PanelId) -> bool {
    state.layouts[&workbench]
        .panels()
        .any(|known| known == panel)
}

#[tokio::test]
async fn catalog_moves_within_its_workspace_and_each_workspace_has_its_own() -> TestResult<()> {
    let registry = plugins::shared_registry()?;
    assert_eq!(
        plugin_projects::model::MANIFEST.cardinality,
        Cardinality::PerWorkspace,
        "каталог зарегистрирован с кардинальностью «одна на воркспейс»"
    );
    let core = Core::start(
        &Handle::current(),
        Box::new(MemoryPersist::new()),
        Box::new(ManualClock::new(NOW)),
        Box::new(SequentialIds::new()),
        std::sync::Arc::new(FakeRootResolver::new()),
        registry,
    )?;
    core.set_viewport(Some(Viewport {
        width: 1180,
        height: 720,
    }));
    let home = state(&core)
        .await?
        .window
        .active_workspace
        .ok_or("нет активного воркспейса")?;
    let CommandValue::Workspace { workspace: other } = value(
        &core,
        Command::WorkspaceCreate {
            title: "Другой".into(),
        },
    )
    .await?
    else {
        return Err("ожидался воркспейс".into());
    };
    let own = benches(&core, home, "/src/home", &["Первая", "Вторая"]).await?;
    let alien = benches(&core, other, "/src/other", &["Чужая"]).await?;

    let (panel, at, outcome) = open(&core, own[0]).await?;
    assert_eq!((at, outcome), (own[0], OpenOutcome::Created));

    // Вторая рабочая область того же воркспейса: та же панель переезжает к вызывающей.
    let (moved, at, outcome) = open(&core, own[1]).await?;
    assert_eq!((moved, at, outcome), (panel, own[1], OpenOutcome::Moved));
    let after = state(&core).await?;
    assert_eq!(after.panels[&panel].workbench, own[1]);
    assert!(
        !placed(&after, own[0], panel),
        "в прежней области панели нет"
    );
    assert!(placed(&after, own[1], panel));

    // Повтор из той же области ничего не переносит.
    let (again, at, outcome) = open(&core, own[1]).await?;
    assert_eq!((again, at), (panel, own[1]));
    assert_ne!(outcome, OpenOutcome::Moved);

    // Другой воркспейс получает свой экземпляр, панель первого не тронута.
    let (separate, at, outcome) = open(&core, alien[0]).await?;
    assert_ne!(separate, panel);
    assert_eq!((at, outcome), (alien[0], OpenOutcome::Created));
    let last = state(&core).await?;
    assert_eq!(last.panels[&panel].workbench, own[1]);
    assert!(placed(&last, own[1], panel));
    assert!(placed(&last, alien[0], separate));
    let catalogs = last
        .panels
        .values()
        .filter(|known| known.plugin.as_str() == CATALOG)
        .count();
    assert_eq!(catalogs, 2, "по одному каталогу на воркспейс");
    Ok(())
}
