//! Пути хоста `WorkspaceHome` на ядре в памяти (ADR-0025, «Home без рабочей области»): команды
//! окна `workspace.create` и `workspace.restore` — те же команды, что у CLI, в области всех
//! воркспейсов, чтение страницы Home — `query.catalog` воркспейса Home, а намерение тела Home
//! исполняется в воркспейсе Home.

// allow-unwrap-in-tests не распространяется на вспомогательные функции интеграционного теста.
#![allow(clippy::unwrap_used)]

use std::error::Error;
use std::sync::Arc;

use serde_json::json;
use shellio::home::{self, HostCommand};
use shellio::intents::Routed;
use shellio::projections;
use shellio_core::test_support::{
    FakeRootResolver, ManualClock, MemoryPersist, SequentialIds, registry_of,
};
use shellio_core::{
    Command, CommandValue, Core, CoreHandle, Delivery, Event, Mirror, MirrorStep, ReplyValue,
    Revision, TreeScope, UnixMillis, WorkspaceId,
};
use shellio_plugin_api::{Intent, PageMatch, PageOrder, PageRequest, PageSection};
use shellio_plugin_view::PanelRequest;
use tokio::runtime::Handle;
use tokio::sync::broadcast::Receiver;

type TestResult<T> = Result<T, Box<dyn Error>>;

const NOW: UnixMillis = UnixMillis(1_795_000_000_000);

/// Ядро в памяти и зеркало, которое ведут его события, как у окна владельца.
struct Link {
    core: CoreHandle,
    mirror: Mirror,
    events: Receiver<Event>,
}

impl Link {
    async fn start() -> TestResult<Link> {
        let core = Core::start(
            &Handle::current(),
            Box::new(MemoryPersist::new()),
            Box::new(ManualClock::new(NOW)),
            Box::new(SequentialIds::new()),
            Arc::new(FakeRootResolver::new()),
            registry_of(Vec::new()),
        )?;
        let (snapshot, events) = core.subscribe().await?;
        Ok(Link {
            core,
            mirror: Mirror::from_snapshot(snapshot),
            events,
        })
    }

    async fn catch_up(&mut self, to: Revision) -> TestResult<()> {
        while self.mirror.revision() < to {
            let event = self.events.recv().await?;
            assert_eq!(
                self.mirror.apply(Delivery::Event(event)),
                MirrorStep::Applied
            );
        }
        Ok(())
    }

    /// Команда окна путём хоста: команда и область из [`HostCommand::routed`].
    async fn host(&mut self, host: HostCommand) -> TestResult<CommandValue> {
        let Routed::Core { command, scope } = host.routed() else {
            return Err("команда окна должна уйти ядру".into());
        };
        let reply = self.core.request_in(scope, command).await?;
        self.catch_up(reply.revision).await?;
        match reply.value {
            ReplyValue::Command(value) => Ok(value),
            other => Err(format!("ожидался ответ команды, получено {other:?}").into()),
        }
    }

    async fn run(&mut self, command: Command) -> TestResult<CommandValue> {
        let reply = self.core.request(command).await?;
        self.catch_up(reply.revision).await?;
        match reply.value {
            ReplyValue::Command(value) => Ok(value),
            other => Err(format!("ожидался ответ команды, получено {other:?}").into()),
        }
    }

    fn live(&self) -> Vec<WorkspaceId> {
        self.mirror
            .state()
            .workspaces
            .values()
            .filter(|workspace| workspace.deleted_at.is_none())
            .map(|workspace| workspace.id)
            .collect()
    }
}

fn request() -> PageRequest {
    PageRequest {
        section: PageSection::All,
        order: PageOrder::Opened,
        query: None,
        matching: PageMatch::Substring,
        offset: 0,
        limit: 100,
    }
}

/// «Новый воркспейс» и возврат воркспейса окно подаёт в области всех воркспейсов: в области
/// воркспейса ядро их отвергает, поэтому намерениям плагинов их не выдают.
#[tokio::test]
async fn host_commands_create_and_restore_a_workspace() -> TestResult<()> {
    let mut link = Link::start().await?;
    let first = link.live();
    let [work] = first[..] else {
        return Err(format!("ожидался один воркспейс запуска, получено {first:?}").into());
    };

    let narrow = Command::WorkspaceCreate {
        title: "Песочница".into(),
    };
    assert!(
        link.core
            .request_in(TreeScope::Workspace(work), narrow)
            .await
            .is_err(),
        "workspace.create вне области всех воркспейсов"
    );
    assert_eq!(link.live(), first);

    link.host(HostCommand::WorkspaceCreate {
        title: "Песочница".into(),
    })
    .await?;
    let sandbox = link
        .live()
        .into_iter()
        .find(|workspace| *workspace != work)
        .ok_or("воркспейс не создан")?;
    assert_eq!(
        link.mirror.state().workspaces[&sandbox].title.as_str(),
        "Песочница"
    );

    link.run(Command::WorkspaceDelete { workspace: sandbox })
        .await?;
    assert_eq!(link.live(), [work]);
    let narrow = Command::WorkspaceRestore { workspace: sandbox };
    assert!(
        link.core
            .request_in(TreeScope::Workspace(work), narrow)
            .await
            .is_err(),
        "workspace.restore вне области всех воркспейсов"
    );
    link.host(HostCommand::WorkspaceRestore { workspace: sandbox })
        .await?;
    assert!(link.live().contains(&sandbox));
    Ok(())
}

/// Страница Home — ответ `query.catalog` CLI воркспейса Home, даже когда активен другой.
#[tokio::test]
async fn home_page_is_the_query_catalog_of_its_workspace() -> TestResult<()> {
    let mut link = Link::start().await?;
    let work = link.live()[0];
    link.run(Command::ProjectAdd {
        workspace: work,
        roots: vec!["/src/atlas".into()],
        title: None,
    })
    .await?;
    link.host(HostCommand::WorkspaceCreate {
        title: "Песочница".into(),
    })
    .await?;
    let sandbox = link
        .live()
        .into_iter()
        .find(|workspace| *workspace != work)
        .ok_or("воркспейс не создан")?;
    assert_eq!(link.mirror.state().window.active_workspace, Some(work));

    for (workspace, rows) in [(work, 1), (sandbox, 0)] {
        let query = home::page_route(Some(link.mirror.state()), (workspace, 1), &request())
            .map_err(|refusal| refusal.to_string())?;
        assert_eq!(query, projections::page_query(workspace, &request()));
        let reply = link.core.query(query).await?;
        let ReplyValue::Catalog(view) = reply.value else {
            return Err("ожидался каталог".into());
        };
        let page = projections::page(reply.revision, request(), &view);
        assert_eq!(page.workspace, workspace.to_string());
        assert_eq!(page.rows.len(), rows, "{workspace}");
    }

    link.run(Command::WorkspaceDelete { workspace: sandbox })
        .await?;
    let gone = home::page_route(Some(link.mirror.state()), (sandbox, 1), &request());
    assert_eq!(
        gone.map_err(|refusal| refusal.reason),
        Err("no_source".into())
    );
    Ok(())
}

/// Оконный обработчик действий каталога Home: намерение тела Home исполняется в воркспейсе Home,
/// даже когда активен другой; цель чужого воркспейса ядро в области Home не принимает.
#[tokio::test]
async fn home_intent_lands_in_the_home_workspace() -> TestResult<()> {
    let mut link = Link::start().await?;
    let work = link.live()[0];
    link.host(HostCommand::WorkspaceCreate {
        title: "Песочница".into(),
    })
    .await?;
    let sandbox = link
        .live()
        .into_iter()
        .find(|workspace| *workspace != work)
        .ok_or("воркспейс не создан")?;
    assert_eq!(link.mirror.state().window.active_workspace, Some(work));

    let add = |workspace: WorkspaceId, root: &str| PanelRequest::Intent {
        intent: Intent::ProjectAdd,
        args: json!({"workspace": workspace.to_string(), "roots": [root]}),
    };
    let routed = home::request(
        Some(link.mirror.state()),
        sandbox,
        add(sandbox, "/src/beta"),
    )
    .map_err(|refusal| refusal.to_string())?;
    let Routed::Core { command, scope } = routed else {
        return Err("project.add Home должен уйти ядру".into());
    };
    assert_eq!(scope, TreeScope::Workspace(sandbox));
    let reply = link.core.request_in(scope, command).await?;
    link.catch_up(reply.revision).await?;
    let homes: Vec<WorkspaceId> = link
        .mirror
        .state()
        .projects
        .values()
        .map(|project| project.workspace)
        .collect();
    assert_eq!(homes, [sandbox]);

    // Тело Home «Песочницы» не добавляет проект в «Работу».
    let foreign = home::request(Some(link.mirror.state()), sandbox, add(work, "/src/gamma"));
    if let Ok(Routed::Core { command, scope }) = foreign {
        assert!(
            link.core.request_in(scope, command).await.is_err(),
            "цель чужого воркспейса в области Home"
        );
    }
    assert_eq!(link.mirror.state().projects.len(), 1);
    Ok(())
}
