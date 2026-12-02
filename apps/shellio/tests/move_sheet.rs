//! Sheet переноса на ядре в памяти (ADR-0025, «Уточнено в P1.7 (планирование): навигатор», «Sheet
//! переноса»): замок держит весь набор, пока sheet открыт, «Перенести вместе» расширяет его,
//! исполнение с маркером sheet пересчитывает препятствия и уводит окно за проектом, каждый исход
//! снимает замок.

// allow-unwrap-in-tests не распространяется на вспомогательные функции интеграционного теста.
#![allow(clippy::unwrap_used)]

use std::error::Error;
use std::sync::Arc;

use shellio::move_sheet::{Effect, MoveLock, MoveSheet, Stage};
use shellio_core::test_support::{
    FakeRootResolver, ManualClock, MemoryPersist, SequentialIds, registry_of,
};
use shellio_core::{
    Cause, CauseKind, CauseProvider, Command, CommandValue, Core, CoreError, CoreHandle, Delivery,
    Event, Mirror, MirrorStep, ProjectId, ReplyValue, Revision, Route, UnixMillis, WorkspaceId,
};
use tokio::runtime::Handle;
use tokio::sync::broadcast::Receiver;

type TestResult<T> = Result<T, Box<dyn Error>>;

const NOW: UnixMillis = UnixMillis(1_795_000_000_000);

/// Ядро в памяти, зеркало окна и замок sheet переноса.
struct Link {
    core: CoreHandle,
    mirror: Mirror,
    events: Receiver<Event>,
    lock: MoveLock,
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
            lock: MoveLock::default(),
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

    /// Команда управляющего сокета.
    async fn socket(&mut self, command: Command) -> Result<CommandValue, CoreError> {
        let reply = self.core.request(command).await?;
        self.catch_up(reply.revision).await.unwrap();
        match reply.value {
            ReplyValue::Command(value) => Ok(value),
            other => panic!("ожидался ответ команды, получено {other:?}"),
        }
    }

    /// Команда sheet с маркером замка, как её подаёт окно.
    async fn in_sheet(&mut self, command: Command) -> Result<CommandValue, CoreError> {
        let marker = self.lock.marker().unwrap();
        let reply = self
            .core
            .try_request_in_sheet(marker, command)?
            .await
            .unwrap()?;
        self.catch_up(reply.revision).await.unwrap();
        match reply.value {
            ReplyValue::Command(value) => Ok(value),
            other => panic!("ожидался ответ команды, получено {other:?}"),
        }
    }

    /// Исполняет шаги sheet по порядку, как окно; ответ команды уходит обратно в sheet.
    async fn run(&mut self, sheet: &mut MoveSheet, effects: Vec<Effect>) -> Vec<String> {
        let mut said = Vec::new();
        let mut queue = std::collections::VecDeque::from(effects);
        while let Some(effect) = queue.pop_front() {
            match effect {
                Effect::Lock(projects) => self.lock.lock(&self.core, projects).unwrap(),
                Effect::Preview(command) | Effect::Execute(command) => {
                    let answer = self.in_sheet(command).await;
                    let state = self.mirror.state().clone();
                    queue.extend(sheet.answered(&state, answer.as_ref()));
                }
                Effect::Close => self.lock.release(&self.core).unwrap(),
                Effect::Say(message) => said.push(message),
            }
        }
        said
    }

    fn active(&self) -> Option<WorkspaceId> {
        self.mirror.state().window.active_workspace
    }

    async fn add(&mut self, workspace: WorkspaceId, name: &str) -> TestResult<ProjectId> {
        match self
            .socket(Command::ProjectAdd {
                workspace,
                roots: vec![format!("/src/{name}").into()],
                title: None,
            })
            .await?
        {
            CommandValue::Project { project, .. } => Ok(project),
            other => Err(format!("ожидался проект, получено {other:?}").into()),
        }
    }

    async fn causes(&self, causes: Vec<Cause>) -> TestResult<()> {
        self.core.set_causes(CauseProvider::Fixture, causes).await?;
        Ok(())
    }
}

/// Основной воркспейс с проектами `a`, `b`, `c` и открытым `a`, «Работа» — цель.
async fn world() -> TestResult<(Link, WorkspaceId, WorkspaceId, [ProjectId; 3])> {
    let mut link = Link::start().await?;
    let main = link.active().ok_or("нет активного воркспейса")?;
    let CommandValue::Workspace { workspace: work } = link
        .socket(Command::WorkspaceCreate {
            title: "Работа".into(),
        })
        .await?
    else {
        return Err("воркспейс не создан".into());
    };
    let a = link.add(main, "a").await?;
    let b = link.add(main, "b").await?;
    let c = link.add(main, "c").await?;
    link.socket(Command::ProjectOpen { project: a }).await?;
    Ok((link, main, work, [a, b, c]))
}

fn cause(id: &str, kind: CauseKind, project: ProjectId, related: &[ProjectId]) -> Cause {
    Cause {
        id: id.to_owned(),
        kind,
        project,
        title: id.to_owned(),
        related: related.to_vec(),
    }
}

fn reason(error: &CoreError) -> Option<&str> {
    error.detail_str("reason")
}

fn mv(projects: &[ProjectId], workspace: WorkspaceId) -> Command {
    Command::ProjectMove {
        projects: projects.to_vec(),
        workspace,
        preview: false,
    }
}

/// Замок держит весь набор: CLI получает `move_sheet_open`, смена воркспейса — `sheet_open`.
/// «Перенести вместе» расширяет замок на связанный проект; препятствие, появившееся к исполнению,
/// возвращает sheet с новым списком, замок при этом стоит. Перенос с маркером уводит окно за
/// текущим проектом на ту же рабочую область, и исход снимает замок.
#[tokio::test]
async fn move_sheet_locks_grows_rechecks_and_follows_the_project() -> TestResult<()> {
    let (mut link, main, work, [a, b, c]) = world().await?;
    let Route::Workbench(workbench) = link.mirror.state().window.route else {
        return Err("`a` не открыт".into());
    };
    link.causes(vec![cause("task", CauseKind::Assignment, a, &[b])])
        .await?;

    let state = link.mirror.state().clone();
    let (mut sheet, effects) = MoveSheet::start(&state, &[a], None).map_err(|e| e.message())?;
    assert_eq!(sheet.target(), work);
    assert_eq!(link.run(&mut sheet, effects).await, Vec::<String>::new());
    let face = sheet.face(link.mirror.state()).ok_or("нет вида")?;
    assert!(!face.ready, "поручение `a` → `b` держит перенос");
    assert_eq!(face.obstacles[0].peer.as_ref().map(|peer| peer.0), Some(b));

    let locked = link.socket(mv(&[a], work)).await.unwrap_err();
    assert_eq!(reason(&locked), Some("move_sheet_open"));
    let switch = Command::WindowFocusWorkspace { workspace: work };
    let refused = link.socket(switch.clone()).await.unwrap_err();
    assert_eq!(reason(&refused), Some("sheet_open"));
    assert_eq!(link.active(), Some(main));

    // `b` вне замка до «Перенести вместе»: его перенос из CLI в `preview` проходит.
    link.socket(Command::ProjectMove {
        projects: vec![b],
        workspace: work,
        preview: true,
    })
    .await?;
    let together = sheet.together(b);
    link.run(&mut sheet, together).await;
    let locked = link.socket(mv(&[b], work)).await.unwrap_err();
    assert_eq!(
        reason(&locked),
        Some("move_sheet_open"),
        "замок расширен на `b`"
    );
    assert!(sheet.face(link.mirror.state()).ok_or("нет вида")?.ready);

    // Между составом и подтверждением появилась публикация `a`: исполнение её находит.
    link.causes(vec![
        cause("task", CauseKind::Assignment, a, &[b]),
        cause("mr", CauseKind::ExternalWrite, a, &[]),
    ])
    .await?;
    let confirm = sheet.confirm();
    assert_eq!(link.run(&mut sheet, confirm).await, Vec::<String>::new());
    let Stage::Shown(shown) = sheet.stage() else {
        return Err("sheet не вернулся с новым списком".into());
    };
    assert_eq!(
        shown
            .obstacles
            .iter()
            .map(|obstacle| obstacle.cause.id.as_str())
            .collect::<Vec<_>>(),
        ["mr"]
    );
    let locked = link.socket(mv(&[a], work)).await.unwrap_err();
    assert_eq!(reason(&locked), Some("move_sheet_open"), "замок стоит");

    link.core
        .clear_cause(CauseProvider::Fixture, "mr".into())
        .await?;
    // Причины сменились: окно спрашивает состав заново, публикации больше нет.
    assert!(
        sheet.choose(link.mirror.state(), work).is_empty(),
        "та же цель"
    );
    let refresh = sheet.refresh();
    link.run(&mut sheet, refresh).await;
    let confirm = sheet.confirm();
    assert!(!confirm.is_empty(), "список пуст — «Перенести» доступно");
    link.run(&mut sheet, confirm).await;
    assert_eq!(link.lock.marker(), None, "перенос снял замок");

    let state = link.mirror.state();
    assert_eq!(state.projects[&a].workspace, work);
    assert_eq!(state.projects[&b].workspace, work);
    assert_eq!(state.projects[&c].workspace, main);
    assert_eq!(link.active(), Some(work), "окно ушло за проектом");
    assert_eq!(state.window.route, Route::Workbench(workbench));
    link.socket(Command::WindowFocusWorkspace { workspace: main })
        .await?;
    link.socket(mv(&[c], work)).await?;
    Ok(())
}

/// «Отменить» и отказ исполнения снимают замок: CLI и смена воркспейса снова проходят.
#[tokio::test]
async fn every_outcome_releases_the_lock() -> TestResult<()> {
    let (mut link, main, work, [a, _, c]) = world().await?;
    let state = link.mirror.state().clone();
    let (mut sheet, effects) = MoveSheet::start(&state, &[a], None).map_err(|e| e.message())?;
    link.run(&mut sheet, effects).await;
    assert!(link.lock.marker().is_some());
    let cancel = sheet.cancel();
    link.run(&mut sheet, cancel).await;
    assert_eq!(link.lock.marker(), None);
    link.socket(Command::WindowFocusWorkspace { workspace: work })
        .await?;
    link.socket(Command::WindowFocusWorkspace { workspace: main })
        .await?;

    // Проект забыт из CLI между составом и подтверждением: отказ закрывает sheet с сообщением.
    let state = link.mirror.state().clone();
    let (mut sheet, effects) = MoveSheet::start(&state, &[c], None).map_err(|e| e.message())?;
    link.run(&mut sheet, effects).await;
    link.socket(Command::ProjectRemove {
        projects: vec![c],
        preview: false,
    })
    .await?;
    link.socket(Command::ProjectForget {
        projects: vec![c],
        preview: false,
    })
    .await?;
    let confirm = sheet.confirm();
    let said = link.run(&mut sheet, confirm).await;
    assert_eq!(said.len(), 1, "сообщение отказа: {said:?}");
    assert_eq!(link.lock.marker(), None, "отказ снял замок");
    link.socket(mv(&[a], work)).await?;
    Ok(())
}
