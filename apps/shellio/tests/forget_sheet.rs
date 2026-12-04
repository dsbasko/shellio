//! Массовый «Забыть» на ядре в памяти (ADR-0025, «Уточнено в P1.7 (планирование)», «Убрать,
//! вернуть, забыть»; пункт `forget-bulk` плана `navigator-panel`): sheet подтверждает только
//! показанных свободных, а исполнение пересчитывает причины. Свободный, у которого причина
//! появилась до подтверждения, сохраняется, занятый, у которого она исчезла, тоже: его в
//! подтверждении нет.

// allow-unwrap-in-tests не распространяется на вспомогательные функции интеграционного теста.
#![allow(clippy::unwrap_used)]

use std::error::Error;
use std::sync::Arc;

use plugin_projects::bulk::{Action, Ask, Composition, Flow};
use shellio::intents::{Routed, route_in};
use shellio::projections;
use shellio_core::test_support::{
    FakeRootResolver, ManualClock, MemoryPersist, SequentialIds, registry_of,
};
use shellio_core::{
    Cause, CauseKind, CauseProvider, Command, CommandValue, Core, CoreHandle, ProjectId, Reply,
    ReplyValue, State, UnixMillis, WorkspaceId,
};
use shellio_plugin_view::Answer;
use tokio::runtime::Handle;

type TestResult<T> = Result<T, Box<dyn Error>>;

const NOW: UnixMillis = UnixMillis(1_795_000_000_000);

async fn start() -> TestResult<CoreHandle> {
    Ok(Core::start(
        &Handle::current(),
        Box::new(MemoryPersist::new()),
        Box::new(ManualClock::new(NOW)),
        Box::new(SequentialIds::new()),
        Arc::new(FakeRootResolver::new()),
        registry_of(Vec::new()),
    )?)
}

async fn state(core: &CoreHandle) -> TestResult<Arc<State>> {
    Ok(core.subscribe().await?.0.state)
}

/// Шаг массового действия путём намерения тела: воркспейс-источник, затем ядро.
async fn ask(core: &CoreHandle, workspace: WorkspaceId, ask: Ask) -> TestResult<Reply> {
    let state = state(core).await?;
    let Routed::Core { command, scope } = route_in(&state, workspace, None, ask.intent, ask.args)
        .map_err(|refusal| refusal.message.clone())?
    else {
        return Err("«Забыть» исполняет ядро".into());
    };
    Ok(core.request_in(scope, command).await?)
}

fn cause(id: &str, project: ProjectId) -> Cause {
    Cause {
        id: id.to_owned(),
        kind: CauseKind::Assignment,
        project,
        title: id.to_owned(),
        related: Vec::new(),
    }
}

#[tokio::test]
async fn forget_erases_only_the_shown_free_projects_still_free_at_execution() -> TestResult<()> {
    let core = start().await?;
    let workspace = state(&core)
        .await?
        .window
        .active_workspace
        .ok_or("нет активного воркспейса")?;
    let mut set = Vec::new();
    for name in ["x", "y", "z"] {
        let reply = core
            .request(Command::ProjectAdd {
                workspace,
                roots: vec![format!("/src/{name}").into()],
                title: None,
            })
            .await?;
        let ReplyValue::Command(CommandValue::Project { project, .. }) = reply.value else {
            return Err("проект не добавлен".into());
        };
        set.push(project);
    }
    let [x, y, z] = set[..] else {
        unreachable!("три проекта");
    };
    core.request(Command::ProjectRemove {
        projects: set.clone(),
        preview: false,
    })
    .await?;
    core.set_causes(CauseProvider::Fixture, vec![cause("busy", z)])
        .await?;

    let ids: Vec<String> = set.iter().map(ToString::to_string).collect();
    let (mut flow, preview) = Flow::start(Action::Forget, ids).ok_or("набор пуст")?;
    let reply = ask(&core, workspace, preview).await?;
    let Answer::Composition(composition) = projections::answer(&reply) else {
        return Err("`preview` без состава".into());
    };
    let Composition::Forget { free, blocked, .. } = &composition else {
        return Err("не состав «Забыть»".into());
    };
    assert_eq!(free, &[x.to_string(), y.to_string()]);
    assert_eq!(blocked.len(), 1);
    assert_eq!(blocked[0].project, z.to_string());
    flow.composition(composition)
        .map_err(|_| "состав не принят")?;

    // До подтверждения у свободного `x` появилась причина, у занятого `z` она исчезла.
    core.set_causes(CauseProvider::Fixture, vec![cause("late", x)])
        .await?;
    let confirm = flow.confirm().ok_or("свободные есть")?;
    assert_eq!(
        confirm.args["projects"],
        serde_json::json!([x.to_string(), y.to_string()]),
        "подтверждение несёт показанных свободных"
    );
    ask(&core, workspace, confirm).await?;

    let after = state(&core).await?;
    assert!(
        !after.projects.contains_key(&y),
        "стёрт оставшийся свободным"
    );
    assert!(
        after.projects.contains_key(&x),
        "получивший причину сохранён"
    );
    assert!(
        after.projects.contains_key(&z),
        "освободившийся не показан свободным и сохранён"
    );
    Ok(())
}
