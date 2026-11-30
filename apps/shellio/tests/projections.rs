//! Проекции воркспейса на ядре в памяти (ADR-0008, «Уточнено в P1.7 (планирование): навигатор»,
//! «Проекции `ViewCtx`»): зеркало ведут события ядра, проекция собирается по зеркалу и ответу
//! `query.causes`, дерево равно `query.tree` в области воркспейса, страница каталога — ответу
//! `query.catalog` CLI.

// allow-unwrap-in-tests не распространяется на вспомогательные функции интеграционного теста.
#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::error::Error;
use std::sync::Arc;

use shellio::projections;
use shellio_core::test_support::{
    FakeRootResolver, ManualClock, MemoryPersist, SequentialIds, registry_of,
};
use shellio_core::{
    Cause, CauseKind, CauseProvider, CausesView, Command, CommandValue, Core, CoreHandle, Delivery,
    Event, Mirror, MirrorStep, ProjectId, Query, ReplyValue, Revision, TreeScope, TreeView,
    UnixMillis, WorkbenchId, WorkspaceId,
};
use shellio_plugin_api::{
    CatalogPage, CauseKindView, PageMatch, PageOrder, PageRequest, PageSection, Projections,
    RouteView,
};
use tokio::runtime::Handle;
use tokio::sync::broadcast::Receiver;

type TestResult<T> = Result<T, Box<dyn Error>>;

const NOW: UnixMillis = UnixMillis(1_795_000_000_000);

/// Ядро в памяти и зеркало, которое ведут его события, как у окна владельца.
struct Link {
    core: CoreHandle,
    mirror: Mirror,
    events: Receiver<Event>,
    /// Ревизии каталогов, как их держит окно между событиями.
    catalogs: RefCell<projections::CatalogStamps>,
}

/// Воркспейс запуска с проектом и рабочей областью.
struct World {
    link: Link,
    home: WorkspaceId,
    project: ProjectId,
    workbench: WorkbenchId,
}

impl World {
    async fn start() -> TestResult<World> {
        let core = Core::start(
            &Handle::current(),
            Box::new(MemoryPersist::new()),
            Box::new(ManualClock::new(NOW)),
            Box::new(SequentialIds::new()),
            Arc::new(FakeRootResolver::new()),
            registry_of(Vec::new()),
        )?;
        let (snapshot, events) = core.subscribe().await?;
        let mirror = Mirror::from_snapshot(snapshot);
        let home = mirror
            .state()
            .window
            .active_workspace
            .ok_or("нет активного воркспейса")?;
        let mut link = Link {
            core,
            mirror,
            events,
            catalogs: RefCell::default(),
        };
        let project = link.add(home, "/src/home").await?;
        let create = Command::WorkbenchCreate {
            project,
            title: "main".into(),
        };
        let CommandValue::Workbench { workbench } = link.run(create).await? else {
            return Err("ожидалась рабочая область".into());
        };
        Ok(World {
            link,
            home,
            project,
            workbench,
        })
    }
}

impl Link {
    /// Доводит зеркало до ревизии `to` событиями подписки.
    async fn catch_up(&mut self, to: Revision) -> TestResult<()> {
        while self.mirror.revision() < to {
            let event = self.events.recv().await?;
            let step = self.mirror.apply(Delivery::Event(event));
            assert_eq!(step, MirrorStep::Applied);
        }
        Ok(())
    }

    /// Команда CLI в области всех воркспейсов; зеркало догоняет её ревизию.
    async fn run(&mut self, command: Command) -> TestResult<CommandValue> {
        let reply = self.core.request(command).await?;
        self.catch_up(reply.revision).await?;
        match reply.value {
            ReplyValue::Command(value) => Ok(value),
            other => Err(format!("ожидался ответ команды, получено {other:?}").into()),
        }
    }

    async fn add(&mut self, workspace: WorkspaceId, root: &str) -> TestResult<ProjectId> {
        let add = Command::ProjectAdd {
            workspace,
            roots: vec![root.into()],
            title: None,
        };
        match self.run(add).await? {
            CommandValue::Project { project, .. } => Ok(project),
            other => Err(format!("ожидался проект, получено {other:?}").into()),
        }
    }

    async fn workspace(&mut self, title: &str) -> TestResult<WorkspaceId> {
        let before: Vec<WorkspaceId> = self.mirror.state().workspaces.keys().copied().collect();
        self.run(Command::WorkspaceCreate {
            title: title.into(),
        })
        .await?;
        self.mirror
            .state()
            .workspaces
            .keys()
            .copied()
            .find(|workspace| !before.contains(workspace))
            .ok_or_else(|| "воркспейс не создан".into())
    }

    /// `query.causes` области всех воркспейсов; зеркало догоняет ревизию ответа.
    async fn causes(&mut self) -> TestResult<CausesView> {
        let reply = self
            .core
            .query(Query::Causes {
                scope: TreeScope::All,
            })
            .await?;
        self.catch_up(reply.revision).await?;
        match reply.value {
            ReplyValue::Causes(causes) => Ok(causes),
            other => Err(format!("ожидались причины, получено {other:?}").into()),
        }
    }

    async fn tree(&mut self, workspace: WorkspaceId) -> TestResult<TreeView> {
        let scope = TreeScope::Workspace(workspace);
        let reply = self.core.query(Query::Tree { scope }).await?;
        self.catch_up(reply.revision).await?;
        match reply.value {
            ReplyValue::Tree(tree) => Ok(tree),
            other => Err(format!("ожидалось дерево, получено {other:?}").into()),
        }
    }

    fn projections(&self, causes: &CausesView, workspace: WorkspaceId) -> Option<Projections> {
        let catalog = self.catalogs.borrow_mut().stamp(
            self.mirror.state(),
            self.mirror.revision(),
            workspace,
        );
        projections::build(
            self.mirror.state(),
            self.mirror.revision(),
            causes,
            workspace,
            catalog,
        )
    }

    fn quiet(&self, workspace: WorkspaceId) -> Projections {
        self.projections(&no_causes(), workspace).unwrap()
    }
}

fn no_causes() -> CausesView {
    CausesView {
        causes: Vec::new(),
        attention: Vec::new(),
    }
}

fn cause(id: &str, kind: CauseKind, project: ProjectId, related: Vec<ProjectId>) -> Cause {
    Cause {
        id: id.into(),
        kind,
        project,
        title: format!("причина {id}"),
        related,
    }
}

#[tokio::test]
async fn tree_is_the_query_tree_of_the_workspace() -> TestResult<()> {
    let World {
        link: mut w, home, ..
    } = World::start().await?;
    let second = w.add(home, "/src/second").await?;
    let third = w.add(home, "/src/third").await?;
    w.run(Command::ProjectHide {
        projects: vec![second],
    })
    .await?;
    let other = w.workspace("Личное").await?;
    let foreign = w.add(other, "/src/foreign").await?;

    let tree = w.tree(home).await?;
    let projections = w.quiet(home);
    assert_eq!(projections.workspace, home.to_string());
    let expected: Vec<_> = tree.workspaces[0]
        .projects
        .iter()
        .map(|project| {
            (
                project.id.to_string(),
                project.title.as_str().to_owned(),
                project.list_position,
                project.last_opened_at.map(|at| at.0),
                project
                    .roots
                    .iter()
                    .map(|root| root.path.clone())
                    .collect::<Vec<_>>(),
                project
                    .workbenches
                    .iter()
                    .map(|workbench| {
                        (
                            workbench.id.to_string(),
                            workbench.title.as_str().to_owned(),
                        )
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    let got: Vec<_> = projections
        .projects
        .iter()
        .map(|project| {
            (
                project.id.clone(),
                project.title.clone(),
                project.list_position,
                project.last_opened_at,
                project.roots.clone(),
                project
                    .workbenches
                    .iter()
                    .map(|workbench| (workbench.id.clone(), workbench.title.clone()))
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(got, expected);
    assert_eq!(got.len(), 3);
    // Скрытый проект остаётся в дереве вне списка, проект другого воркспейса в него не входит.
    let hidden = projections.project(&second.to_string()).unwrap();
    assert_eq!(hidden.list_position, None);
    assert!(projections.project(&third.to_string()).is_some());
    assert!(projections.project(&foreign.to_string()).is_none());
    Ok(())
}

#[tokio::test]
async fn projections_follow_the_events_of_the_core() -> TestResult<()> {
    let World {
        link: mut w,
        home,
        project,
        ..
    } = World::start().await?;
    let before = w.quiet(home);
    assert_eq!(before.revision, w.mirror.revision().0);

    // Событие команды CLI доходит до зеркала, и проекция новой ревизии несёт новое имя.
    w.run(Command::ProjectRename {
        project,
        title: "переименован".into(),
    })
    .await?;
    let after = w.quiet(home);
    assert!(after.revision > before.revision);
    assert_ne!(after, before);
    let title = |projections: &Projections| {
        projections
            .project(&project.to_string())
            .map(|project| project.title.clone())
    };
    assert_eq!(title(&after).as_deref(), Some("переименован"));
    assert_ne!(title(&before), title(&after));

    // Причины в состояние не входят: их несёт новое чтение `query.causes` после дельты
    // `causes_changed`.
    let quiet = w.causes().await?;
    assert_eq!(w.projections(&quiet, home), Some(w.quiet(home)));
    w.core
        .set_causes(
            CauseProvider::Fixture,
            vec![cause("a1", CauseKind::AgentWaiting, project, Vec::new())],
        )
        .await?;
    let waiting = w.causes().await?;
    let signalled = w.projections(&waiting, home).unwrap();
    assert_eq!(signalled.causes.len(), 1);
    assert_eq!(signalled.causes[0].kind, CauseKindView::AgentWaiting);
    assert_eq!(signalled.workspaces[0].attention, 1);
    assert_ne!(signalled, w.quiet(home));
    Ok(())
}

#[tokio::test]
async fn hidden_and_removed_current_project_stay_described() -> TestResult<()> {
    let World {
        link: mut w,
        home,
        project,
        workbench,
    } = World::start().await?;
    w.run(Command::WorkbenchOpen { workbench }).await?;
    let route = RouteView::Workbench {
        project: project.to_string(),
        workbench: workbench.to_string(),
    };
    let id = project.to_string();

    // «Вне списка»: скрытый текущий проект остаётся в дереве без позиции.
    w.run(Command::ProjectHide {
        projects: vec![project],
    })
    .await?;
    let hidden = w.quiet(home);
    assert_eq!(hidden.route.as_ref(), Some(&route));
    assert_eq!(hidden.removed_current, None);
    let current = hidden.current().ok_or("нет текущего проекта")?;
    assert_eq!(
        (current.id.as_str(), current.list_position),
        (id.as_str(), None)
    );

    // «Убран»: дерево проект не отдаёт, его описывает отдельное поле, пока область открыта.
    w.run(Command::ProjectRemove {
        projects: vec![project],
        preview: false,
    })
    .await?;
    let tree = w.tree(home).await?;
    assert!(tree.workspaces[0].projects.is_empty());
    let removed = w.quiet(home);
    assert!(removed.projects.is_empty());
    assert_eq!(removed.route.as_ref(), Some(&route));
    let described = removed.removed_current.as_ref().ok_or("нет убранного")?;
    assert_eq!(described.id, id);
    assert_eq!(described.workbenches.len(), 1);
    assert_eq!(described.workbenches[0].id, workbench.to_string());
    assert_eq!(described.roots, [std::path::PathBuf::from("/src/home")]);
    assert_eq!(removed.current(), Some(described));
    assert_eq!(removed.workspaces[0].projects, 0);
    Ok(())
}

#[tokio::test]
async fn other_workspaces_give_only_a_brief_line() -> TestResult<()> {
    let World {
        link: mut w,
        home,
        project,
        ..
    } = World::start().await?;
    let other = w.workspace("Личное").await?;
    let foreign = w.add(other, "/src/foreign").await?;
    w.add(other, "/src/foreign-two").await?;
    w.core
        .set_causes(
            CauseProvider::Fixture,
            vec![
                cause("a1", CauseKind::AgentWaiting, foreign, Vec::new()),
                cause("s1", CauseKind::Assignment, project, vec![foreign]),
            ],
        )
        .await?;
    let causes = w.causes().await?;

    let own = w.projections(&causes, home).unwrap();
    let lines: Vec<_> = own
        .workspaces
        .iter()
        .map(|line| {
            (
                line.id.clone(),
                line.number,
                line.projects,
                line.attention,
                line.active,
            )
        })
        .collect();
    assert_eq!(
        lines,
        [
            (home.to_string(), Some(1), 1, 0, true),
            (other.to_string(), Some(2), 2, 1, false),
        ]
    );
    assert_eq!(own.workspaces[1].title, "Личное");
    // Причина чужого проекта видна только числом, связанный чужой проект — только id.
    assert_eq!(own.causes.len(), 1);
    assert_eq!(own.causes[0].id, "s1");
    assert_eq!(own.causes[0].related, [foreign.to_string()]);
    assert!(own.project(&foreign.to_string()).is_none());

    // Окно в другом воркспейсе: маршрута у проекции нет.
    let away = w.projections(&causes, other).unwrap();
    assert_eq!(away.route, None);
    assert_eq!(away.projects.len(), 2);
    assert_eq!(away.causes.len(), 1);
    assert_eq!(away.causes[0].id, "a1");
    assert_eq!(own.route, Some(RouteView::Home));

    // Удалённый воркспейс проекций не даёт.
    let empty = w.workspace("Пустой").await?;
    w.run(Command::WorkspaceDelete { workspace: empty }).await?;
    assert_eq!(w.projections(&causes, empty), None);
    Ok(())
}

#[tokio::test]
async fn attention_follows_a_move_without_a_new_read() -> TestResult<()> {
    let World {
        link: mut w, home, ..
    } = World::start().await?;
    let other = w.workspace("Личное").await?;
    let foreign = w.add(other, "/src/foreign").await?;
    w.core
        .set_causes(
            CauseProvider::Fixture,
            vec![cause("a1", CauseKind::AgentWaiting, foreign, Vec::new())],
        )
        .await?;
    let before = w.causes().await?;
    let attention = |projections: &Projections| -> Vec<u32> {
        projections
            .workspaces
            .iter()
            .map(|line| line.attention)
            .collect()
    };
    assert_eq!(attention(&w.projections(&before, home).unwrap()), [0, 1]);

    // Перенос дельты `causes_changed` не даёт: окно причины не перечитывает, а число внимания
    // уходит за проектом по состоянию зеркала.
    w.run(Command::ProjectMove {
        projects: vec![foreign],
        workspace: home,
        preview: false,
    })
    .await?;
    let stale = w.projections(&before, home).unwrap();
    assert_eq!(attention(&stale), [1, 0]);
    assert_eq!(stale.causes.len(), 1);

    // То же даёт новое чтение `query.causes`: агрегат ядра равен счёту проекции.
    let after = w.causes().await?;
    let counts: Vec<_> = after
        .attention
        .iter()
        .map(|count| (count.workspace, count.count))
        .collect();
    assert_eq!(counts, [(home, 1)]);
    let fresh = w.projections(&after, home).unwrap();
    assert!(fresh.same_data(&stale));
    Ok(())
}

#[tokio::test]
async fn catalog_page_is_the_query_catalog_of_the_cli() -> TestResult<()> {
    let World {
        link: mut w,
        home,
        project,
        ..
    } = World::start().await?;
    let second = w.add(home, "/src/second").await?;
    let third = w.add(home, "/src/third").await?;
    let fourth = w.add(home, "/src/fourth").await?;
    w.run(Command::ProjectHide {
        projects: vec![second],
    })
    .await?;
    w.run(Command::ProjectRemove {
        projects: vec![third],
        preview: false,
    })
    .await?;
    let other = w.workspace("Личное").await?;
    let foreign = w.add(other, "/src/foreign").await?.to_string();

    let sections = [
        (PageSection::All, "all"),
        (PageSection::Listed, "listed"),
        (PageSection::Removed, "removed"),
    ];
    let orders = [
        (PageOrder::Name, "name"),
        (PageOrder::Opened, "opened"),
        (PageOrder::List, "list"),
        (PageOrder::Picker, "picker"),
    ];
    let substring = PageMatch::Substring;
    let windows = [
        (None, substring, 0, 100),
        (None, substring, 1, 2),
        (Some("sec"), substring, 0, 100),
        (Some("sec"), PageMatch::Score, 0, 100),
    ];
    let mut seen = Vec::new();
    for (section, section_name) in sections {
        for (order, order_name) in orders {
            for (search, matching, offset, limit) in windows {
                let request = PageRequest {
                    section,
                    order,
                    query: search.map(str::to_owned),
                    matching,
                    offset,
                    limit,
                };
                // Проводная форма `shellioctl catalog` в области воркспейса.
                let mut wire = serde_json::json!({
                    "query": "catalog",
                    "scope": {"workspace": home},
                    "workspace": home,
                    "section": section_name,
                    "order": order_name,
                    "offset": offset,
                    "limit": limit,
                });
                if let Some(search) = search {
                    wire["search"] = search.into();
                }
                // Подстрока на проводе опускается, правило балла названо.
                if matching == PageMatch::Score {
                    wire["matching"] = "score".into();
                }
                let cli: Query = serde_json::from_value(wire)?;
                assert_eq!(projections::page_query(home, &request), cli);

                let reply = w.core.query(cli).await?;
                let ReplyValue::Catalog(view) = reply.value else {
                    return Err("ожидался каталог".into());
                };
                let page = projections::page(reply.revision, request.clone(), &view);
                assert_eq!(page.revision, reply.revision.0);
                assert_eq!(page.workspace, home.to_string());
                assert_eq!(page.request, request);
                let rows: Vec<_> = page
                    .rows
                    .iter()
                    .map(|row| {
                        (
                            row.id.clone(),
                            row.title.clone(),
                            row.roots.clone(),
                            (row.listed, row.position, row.removed),
                            row.last_opened_at,
                            row.workbenches,
                        )
                    })
                    .collect();
                let cli_rows: Vec<_> = view
                    .rows
                    .iter()
                    .map(|row| {
                        (
                            row.id.to_string(),
                            row.title.as_str().to_owned(),
                            row.roots.clone(),
                            (row.listed, row.position, row.removed),
                            row.last_opened_at.map(|at| at.0),
                            row.workbenches,
                        )
                    })
                    .collect();
                assert_eq!(rows, cli_rows);
                assert_eq!(
                    (
                        page.totals.listed,
                        page.totals.registered,
                        page.totals.removed,
                        page.totals.found
                    ),
                    (
                        view.totals.listed,
                        view.totals.registered,
                        view.totals.removed,
                        view.totals.found
                    )
                );
                // Проект другого воркспейса в страницу не входит.
                assert!(page.rows.iter().all(|row| row.id != foreign));
                if order == PageOrder::Name && matching == substring {
                    let ids: Vec<_> = page.rows.iter().map(|row| row.id.clone()).collect();
                    seen.push(((section, search, offset), ids, page.totals.found));
                }
            }
        }
    }

    // Раздел, запрос и страница применены ко всей выборке на стороне ядра.
    let of = |key| {
        seen.iter()
            .find(|(seen, ..)| *seen == key)
            .map(|(_, ids, found)| (ids.clone(), *found))
            .unwrap()
    };
    let id = |project: ProjectId| project.to_string();
    assert_eq!(
        of((PageSection::All, None, 0)),
        (vec![id(fourth), id(project), id(second)], 3)
    );
    assert_eq!(
        of((PageSection::All, None, 1)),
        (vec![id(project), id(second)], 3)
    );
    assert_eq!(
        of((PageSection::Listed, None, 0)),
        (vec![id(fourth), id(project)], 2)
    );
    assert_eq!(of((PageSection::Removed, None, 0)), (vec![id(third)], 1));
    assert_eq!(
        of((PageSection::All, Some("sec"), 0)),
        (vec![id(second)], 1)
    );
    assert_eq!(of((PageSection::Removed, Some("sec"), 0)), (Vec::new(), 0));
    Ok(())
}

/// Страницы трёх разделов каталога воркспейса без ревизии: то, что вид показал бы после чтения.
async fn pages(link: &Link, workspace: WorkspaceId) -> TestResult<Vec<CatalogPage>> {
    let mut pages = Vec::new();
    for section in [PageSection::All, PageSection::Listed, PageSection::Removed] {
        let request = PageRequest {
            section,
            order: PageOrder::Opened,
            query: None,
            matching: PageMatch::Substring,
            offset: 0,
            limit: 100,
        };
        let reply = link
            .core
            .query(projections::page_query(workspace, &request))
            .await?;
        let ReplyValue::Catalog(view) = reply.value else {
            return Err("ожидался каталог".into());
        };
        pages.push(projections::page(Revision(0), request, &view));
    }
    Ok(pages)
}

#[tokio::test]
async fn catalog_revision_moves_with_every_change_of_a_page() -> TestResult<()> {
    let World {
        link: mut w,
        home,
        project,
        ..
    } = World::start().await?;
    let unlisted = w.add(home, "/src/unlisted").await?;
    let gone = w.add(home, "/src/gone").await?;
    w.run(Command::ProjectHide {
        projects: vec![unlisted],
    })
    .await?;
    w.run(Command::ProjectRemove {
        projects: vec![gone],
        preview: false,
    })
    .await?;
    let other = w.workspace("Личное").await?;
    let foreign = w.add(other, "/src/foreign").await?;

    let mut held = w.quiet(home);
    let mut shown = pages(&w, home).await?;

    // Изменения каталога своего воркспейса. Забытый убранный проект и время открытия проекта вне
    // списка дерево проекций не меняют: о них вид узнаёт только по ревизии каталога.
    let changes = [
        (
            "project.rename",
            Command::ProjectRename {
                project,
                title: "другое".into(),
            },
        ),
        (
            "workbench.create",
            Command::WorkbenchCreate {
                project,
                title: "вторая".into(),
            },
        ),
        ("project.open", Command::ProjectOpen { project: unlisted }),
        (
            "project.forget",
            Command::ProjectForget {
                projects: vec![gone],
                preview: false,
            },
        ),
    ];
    for (name, command) in changes {
        w.run(command).await?;
        let next = w.quiet(home);
        let fresh = pages(&w, home).await?;
        assert_ne!(fresh, shown, "{name} меняет страницу каталога");
        assert!(
            next.catalog > held.catalog,
            "{name} двигает ревизию каталога"
        );
        assert_eq!(next.catalog, next.revision, "{name}");
        assert!(!held.same_data(&next), "{name} будит вид");
        // Страница, показанная до изменения, устарела; прочитанная после — нет.
        let read_at = held.revision;
        assert!(
            CatalogPage {
                revision: read_at,
                ..shown[0].clone()
            }
            .is_stale(next.catalog),
            "{name}"
        );
        assert!(
            !CatalogPage {
                revision: next.revision,
                ..fresh[0].clone()
            }
            .is_stale(next.catalog),
            "{name}"
        );
        held = next;
        shown = fresh;
    }
    // Забытый проект и до команды не входил в дерево.
    assert!(held.project(&gone.to_string()).is_none());

    // Изменения чужого воркспейса страницы не меняют и ревизию каталога не двигают.
    let quiet = [
        Command::ProjectRename {
            project: foreign,
            title: "чужое".into(),
        },
        Command::WorkbenchCreate {
            project: foreign,
            title: "main".into(),
        },
    ];
    for command in quiet {
        let name = command.name();
        w.run(command).await?;
        let next = w.quiet(home);
        assert_eq!(pages(&w, home).await?, shown, "{name}");
        assert!(next.revision > held.revision, "{name}");
        assert_eq!(next.catalog, held.catalog, "{name}");
        assert!(held.same_data(&next), "{name} вид не будит");
        held = next;
    }

    // Перенос в воркспейс меняет его каталог.
    w.run(Command::ProjectMove {
        projects: vec![foreign],
        workspace: home,
        preview: false,
    })
    .await?;
    let moved = w.quiet(home);
    assert_ne!(pages(&w, home).await?, shown);
    assert!(moved.catalog > held.catalog);
    Ok(())
}
