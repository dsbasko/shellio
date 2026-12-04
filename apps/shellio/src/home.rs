//! Пути хоста `WorkspaceHome` (ADR-0025, «Home без рабочей области»): оконное действие
//! «Управление проектами…», команды без цели, которые подаёт только окно, намерения и чтения
//! страниц тела каталога Home, у которого нет панели.
//!
//! Ядро для Home панелей не создаёт, поэтому воркспейс намерения и чтения Home — воркспейс,
//! который Home показывает, а не воркспейс панели. Проекции Home дают тела окна
//! ([`crate::bodies::Bodies::projections_of`]): тот же кэш и те же ревизии каталогов.

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::Value;
use shellio_appkit::SheetContent;
use shellio_core::{Command, PanelId, Query, State, TreeScope, WorkspaceId};
use shellio_plugin_api::{Intent, PageRequest, Refusal};
use shellio_plugin_view::{Done, PageDone, PageReader, PanelRequest, PanelSink};

use crate::bodies::{self, Read, Reads, Requests, Ticket};
use crate::intents::{self, Routed};
use crate::scene;

/// Владелец читателя страниц Home: воркспейс Home и поколение его вида. Новый вид Home того же
/// воркспейса — новый владелец: чтения прежнего исхода не получат.
pub type HomeKey = (WorkspaceId, u64);
/// Чтение страницы Home в пути.
pub type HomeTicket = Read<HomeKey>;
/// Чтения страниц видов Home окна.
pub type HomePages = Rc<RefCell<Reads<HomeKey, PageDone>>>;

/// Читатель страниц вида Home `owner`: тот же [`PageReader`], что у тела панели, со своим
/// владельцем.
pub fn page_reader(
    owner: HomeKey,
    pages: HomePages,
    on_page: impl Fn(HomeTicket, PageRequest) + 'static,
) -> PageReader {
    bodies::page_reader(owner, pages, on_page)
}

/// Тело вида Home: колонка навигатора или тело каталога. У Home нет панелей, поэтому тело
/// называет его часть, а не `PanelId`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HomePart {
    Navigator,
    Catalog,
}

impl HomePart {
    pub const ALL: [HomePart; 2] = [HomePart::Navigator, HomePart::Catalog];

    /// Плагин, фабрика которого строит тело части: та же, что строит тела его панелей, поэтому
    /// положение списков и просмотр каталога по воркспейсу у Home и у панелей общие.
    #[must_use]
    pub const fn plugin(self) -> &'static str {
        match self {
            HomePart::Navigator => shellio_core::NAVIGATOR_PLUGIN,
            HomePart::Catalog => PROJECTS_PLUGIN,
        }
    }

    /// Имя части в узлах `ui.inspect`: `home.<имя>`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            HomePart::Navigator => "navigator",
            HomePart::Catalog => "catalog",
        }
    }

    /// AX-имя контейнера части: название панели её плагина.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            HomePart::Navigator => "Навигатор",
            HomePart::Catalog => "Все проекты",
        }
    }
}

/// Запрос тела Home в пути: часть, поколение вида Home и номер запроса.
pub type HomeRequest = Ticket<HomePart>;
/// Исходы запросов тел Home окна: исход получает только последний запрос живого тела.
pub type HomeRequests = Rc<RefCell<Requests<Done, HomePart>>>;

/// Тело Home, от имени которого открыт sheet окна: вид Home и его часть. Новый вид Home — новый
/// владелец: исход sheet прежнего вида телу нового не уходит.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HomeSheet {
    pub owner: HomeKey,
    pub part: HomePart,
}

/// Отправитель запросов тела части `part` вида Home `owner`: запрос получает номер и уходит в
/// `on_request` вместе с воркспейсом Home, исход ждёт в `requests`. Запрос тела, которого уже нет,
/// не уходит. Sheet окна тело открывает через `on_sheet` со своим видом и частью: живо ли тело к
/// открытию, проверяет окно.
pub fn sink(
    owner: HomeKey,
    part: HomePart,
    requests: HomeRequests,
    on_request: impl Fn(HomeRequest, WorkspaceId, PanelRequest) + 'static,
    on_sheet: impl Fn(HomeSheet, SheetContent) + 'static,
) -> PanelSink {
    let (workspace, generation) = owner;
    PanelSink::new(move |request, done| {
        if let Some(ticket) = bodies::begin_request(&requests, part, generation, done) {
            on_request(ticket, workspace, request);
        }
    })
    .with_sheet(move |content| on_sheet(HomeSheet { owner, part }, content))
}

/// Путь запроса тела Home воркспейса `workspace` по зеркалу `state`. Намерение — тот же выбор
/// пути и области, что у тела панели, с воркспейсом Home. Команды своей панели и открытия панели у
/// Home нет: панели нет, а `panel.open` требует открытой рабочей области.
pub fn request(
    state: Option<&State>,
    workspace: WorkspaceId,
    request: PanelRequest,
) -> Result<Routed, Refusal> {
    match request {
        PanelRequest::Intent { intent, args } => route(state, workspace, intent, args),
        PanelRequest::Command { name, .. } => Err(Refusal::new(
            "name",
            "no_panel",
            format!("«{name}» не выполнено: у Home нет панели"),
        )),
        PanelRequest::Open { plugin, .. } => Err(Refusal::new(
            "plugin",
            "no_workbench",
            format!("Панель «{plugin}» не открыта: рабочая область не открыта"),
        )),
    }
}

/// Чьё тело ответило на действие плагина, вызванное клавишей: панель или часть Home воркспейса.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyTarget {
    Panel(PanelId),
    Home(WorkspaceId),
}

/// Путь запроса, которым вид ответил на клавишу, по зеркалу `state`: запрос тела панели — путём
/// панели ([`bodies::request_command`]), тела Home — путём Home ([`request`]).
pub fn key_route(
    state: Option<&State>,
    target: KeyTarget,
    asked: PanelRequest,
) -> Result<Routed, Refusal> {
    match target {
        KeyTarget::Panel(panel) => bodies::request_command(state, panel, asked),
        KeyTarget::Home(workspace) => request(state, workspace, asked),
    }
}

/// Чтение страницы каталога Home `owner` по зеркалу `state`: `query.catalog` воркспейса Home, а не
/// активного. Воркспейс Home, которого больше нет, чтения не даёт.
pub fn page_route(
    state: Option<&State>,
    owner: HomeKey,
    request: &PageRequest,
) -> Result<Query, Refusal> {
    let (workspace, _) = owner;
    let Some(workspace) = home_workspace(state, workspace) else {
        return Err(no_home());
    };
    bodies::catalog_query(workspace, request)
}

/// Плагин каталога, который `projects.manage` открывает в рабочей области.
pub const PROJECTS_PLUGIN: &str = plugin_projects::model::MANIFEST.id;

/// Что делает «Управление проектами…» в момент вызова.
#[derive(Clone, Debug, PartialEq)]
pub enum Manage {
    /// Окно на Home воркспейса: фокус тела каталога Home.
    FocusCatalog(WorkspaceId),
    /// Окно в открытой рабочей области: штатное открытие панели каталога.
    Open(Command),
}

/// Решение «Управления проектами…» по зеркалу `state`. `source` — воркспейс намерения панели:
/// действие из воркспейса, который окно уже не показывает, не исполняется в новом активном.
/// Рабочая область, недоступная командам, читается как Home, так же как у ядра
/// (`open_workbench`): `panel.open` без неё ядро отвергает.
pub fn manage(state: &State, source: Option<WorkspaceId>) -> Result<Manage, Refusal> {
    let Some(active) = state
        .window
        .active_workspace
        .and_then(|workspace| state.live_workspace(workspace))
        .map(|workspace| workspace.id)
    else {
        return Err(Refusal::new("", "no_workspace", "Воркспейс не открыт"));
    };
    if source.is_some_and(|source| source != active) {
        return Err(Refusal::new(
            "",
            "stale",
            "Воркспейс уже сменился: действие не выполнено",
        ));
    }
    // Маршрут в область чужого воркспейса окно показывает как Home активного, так же его разбирают
    // заголовок окна и проекции: панель туда не открывается.
    let shown = |command: &Command| match command {
        Command::PanelOpen {
            workbench: Some(workbench),
            ..
        } => state.workbench_workspace(*workbench) == Some(active),
        _ => false,
    };
    Ok(match scene::open_panel_command(state, PROJECTS_PLUGIN) {
        Some(command) if shown(&command) => Manage::Open(command),
        Some(_) | None => Manage::FocusCatalog(active),
    })
}

/// Команда без цели, которую подаёт только окно: формы «Новый воркспейс» и возврата воркспейса.
/// Ядро принимает их только в области всех воркспейсов, а намерениям плагинов эта область не
/// назначена (ADR-0008, «Намерения `PanelSink`»), поэтому в [`Intent`] их нет. Список закрыт.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostCommand {
    WorkspaceCreate { title: String },
    WorkspaceRestore { workspace: WorkspaceId },
}

impl HostCommand {
    /// Команда ядра и её область: тот же разбор, что у CLI, в области всех воркспейсов.
    pub fn routed(self) -> Routed {
        let command = match self {
            HostCommand::WorkspaceCreate { title } => Command::WorkspaceCreate { title },
            HostCommand::WorkspaceRestore { workspace } => Command::WorkspaceRestore { workspace },
        };
        Routed::Core {
            command,
            scope: TreeScope::All,
        }
    }
}

/// Воркспейс Home: неудалённый воркспейс `workspace`. `None` — Home показывать нечего.
pub fn home_workspace(state: Option<&State>, workspace: WorkspaceId) -> Option<WorkspaceId> {
    state?
        .live_workspace(workspace)
        .map(|workspace| workspace.id)
}

/// Намерение тела каталога Home воркспейса `workspace`: тот же выбор пути и области, что у
/// намерения панели, с воркспейсом Home вместо воркспейса панели.
pub fn route(
    state: Option<&State>,
    workspace: WorkspaceId,
    intent: Intent,
    args: Value,
) -> Result<Routed, Refusal> {
    let Some((state, source)) = state.zip(home_workspace(state, workspace)) else {
        return Err(no_home());
    };
    intents::route_in(state, source, None, intent, args)
}

/// Отказ чтения или намерения Home удалённого или неизвестного воркспейса.
pub fn no_home() -> Refusal {
    Refusal::new("", "no_source", "Воркспейса Home больше нет")
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use shellio_core::{Route, Title, UnixMillis, Workspace};

    use super::*;
    use crate::intents::HostIntent;
    use crate::scene::tests::{Fixture, fixture, id};

    const OTHER: u8 = 0x51;

    /// Фикстура со вторым воркспейсом без проектов.
    fn world() -> Fixture {
        let mut fixture = fixture();
        let workspace: WorkspaceId = id(OTHER);
        fixture.state.workspaces.insert(
            workspace,
            Workspace {
                id: workspace,
                title: Title::new("Личное").unwrap(),
                position: 1,
                last_workbench: None,
                deleted_at: None,
            },
        );
        fixture
    }

    fn refused(outcome: Result<Manage, Refusal>) -> String {
        outcome.unwrap_err().reason
    }

    #[test]
    fn manage_opens_the_catalog_panel_in_the_open_workbench() {
        let world = world();
        let expected = Manage::Open(Command::PanelOpen {
            plugin: "projects".to_owned(),
            workbench: Some(world.workbench),
            zone: None,
            args: None,
        });
        assert_eq!(manage(&world.state, None), Ok(expected.clone()));
        // Намерение панели того же воркспейса — то же открытие.
        assert_eq!(manage(&world.state, Some(id(1))), Ok(expected));
    }

    #[test]
    fn manage_on_home_focuses_the_catalog_and_sends_nothing() {
        let mut world = world();
        world.state.window.route = Route::WorkspaceHome;
        assert_eq!(manage(&world.state, None), Ok(Manage::FocusCatalog(id(1))));
        // Пустой воркспейс без проектов — тоже Home.
        world.state.window.active_workspace = Some(id(OTHER));
        assert_eq!(
            manage(&world.state, None),
            Ok(Manage::FocusCatalog(id(OTHER)))
        );
    }

    /// Маршрут в область, недоступную командам, — Home: `panel.open` ядро отвергло бы.
    #[test]
    fn unreachable_workbench_reads_as_home() {
        let mut world = world();
        world.state.window.route = Route::Workbench(id(0x7f));
        assert_eq!(manage(&world.state, None), Ok(Manage::FocusCatalog(id(1))));
        // Область чужого воркспейса окну недоступна.
        world.state.window.route = Route::Workbench(world.workbench);
        world.state.window.active_workspace = Some(id(OTHER));
        assert_eq!(
            manage(&world.state, None),
            Ok(Manage::FocusCatalog(id(OTHER)))
        );
    }

    #[test]
    fn manage_from_a_workspace_no_longer_shown_is_refused() {
        let mut world = world();
        assert_eq!(refused(manage(&world.state, Some(id(OTHER)))), "stale");
        world.state.workspaces.get_mut(&id(1)).unwrap().deleted_at = Some(UnixMillis(1));
        assert_eq!(refused(manage(&world.state, None)), "no_workspace");
        world.state.window.active_workspace = None;
        assert_eq!(refused(manage(&world.state, None)), "no_workspace");
    }

    /// Команды окна — те же команды, что собирает сокет CLI, в области всех воркспейсов.
    #[test]
    fn host_commands_are_the_cli_commands_in_the_all_scope() {
        let workspace: WorkspaceId = id(OTHER);
        for (host, frame) in [
            (
                HostCommand::WorkspaceCreate {
                    title: "Песочница".to_owned(),
                },
                json!({"cmd": "workspace.create", "title": "Песочница"}),
            ),
            (
                HostCommand::WorkspaceRestore { workspace },
                json!({"cmd": "workspace.restore", "workspace": workspace.to_string()}),
            ),
        ] {
            let wire: Command = serde_json::from_value(frame).unwrap();
            assert_eq!(
                host.routed(),
                Routed::Core {
                    command: wire,
                    scope: TreeScope::All,
                }
            );
        }
    }

    /// Намерение Home привязано к воркспейсу Home, а не к активному и не к панели.
    #[test]
    fn home_intents_are_bound_to_the_home_workspace() {
        let world = world();
        let state = Some(&world.state);
        let workspace: WorkspaceId = id(OTHER);
        let args = json!({"workspace": workspace.to_string(), "roots": ["/tmp/repo"]});
        let Ok(Routed::Core { command, scope }) =
            route(state, workspace, Intent::ProjectAdd, args.clone())
        else {
            panic!("project.add Home");
        };
        assert_eq!(command.name(), "project.add");
        assert_eq!(scope, TreeScope::Workspace(workspace));
        assert_eq!(
            route(state, workspace, Intent::ProjectsManage, json!({})),
            Ok(Routed::Host {
                intent: HostIntent::ProjectsManage,
                source: workspace,
                args: json!({}),
            })
        );
        // Кнопки добавления каталога Home просят форму у окна в воркспейсе Home.
        assert_eq!(
            route(
                state,
                workspace,
                Intent::ProjectAddForm,
                json!({"tab": "scan"})
            ),
            Ok(Routed::Host {
                intent: HostIntent::ProjectAddForm,
                source: workspace,
                args: json!({"tab": "scan"}),
            })
        );
        let gone = |state: Option<&State>, workspace| {
            route(state, workspace, Intent::ProjectAdd, args.clone())
                .map_err(|refusal| refusal.reason)
        };
        assert_eq!(gone(None, workspace), Err("no_source".to_owned()));
        assert_eq!(gone(state, id(0x7f)), Err("no_source".to_owned()));
        let mut deleted = world.state.clone();
        deleted.workspaces.get_mut(&workspace).unwrap().deleted_at = Some(UnixMillis(1));
        assert_eq!(gone(Some(&deleted), workspace), Err("no_source".to_owned()));
    }

    /// Обработчик запросов тел Home: намерение — путь Home, команда панели и открытие панели —
    /// отказ без ядра: у Home нет ни панели, ни рабочей области.
    #[test]
    fn home_requests_route_intents_and_refuse_panel_requests() {
        let world = world();
        let state = Some(&world.state);
        let workspace: WorkspaceId = id(OTHER);
        let args = json!({"workspace": workspace.to_string(), "roots": ["/tmp/repo"]});
        let intent = PanelRequest::Intent {
            intent: Intent::ProjectAdd,
            args: args.clone(),
        };
        assert_eq!(
            request(state, workspace, intent.clone()),
            route(state, workspace, Intent::ProjectAdd, args)
        );
        let Ok(Routed::Core { scope, .. }) = request(state, workspace, intent.clone()) else {
            panic!("project.add Home");
        };
        assert_eq!(scope, TreeScope::Workspace(workspace));
        let reason = |state: Option<&State>, workspace, asked: PanelRequest| {
            request(state, workspace, asked).map_err(|refusal| refusal.reason)
        };
        assert_eq!(reason(state, id(0x7f), intent), Err("no_source".to_owned()));
        let command = PanelRequest::Command {
            name: "projects.sort".to_owned(),
            args: json!({}),
        };
        assert_eq!(
            reason(state, workspace, command),
            Err("no_panel".to_owned())
        );
        let open = PanelRequest::Open {
            plugin: "terminal".to_owned(),
            args: None,
        };
        assert_eq!(
            reason(state, workspace, open),
            Err("no_workbench".to_owned())
        );
    }

    /// Запрос, которым вид ответил на клавишу, идёт путём своего тела: у части Home — путём Home
    /// с её воркспейсом, а не путём панели.
    #[test]
    fn key_request_of_a_home_part_goes_the_home_way() {
        let world = world();
        let state = Some(&world.state);
        let workspace: WorkspaceId = id(OTHER);
        let args = json!({"workspace": workspace.to_string(), "roots": ["/tmp/repo"]});
        let intent = PanelRequest::Intent {
            intent: Intent::ProjectAdd,
            args,
        };
        assert_eq!(
            key_route(state, KeyTarget::Home(workspace), intent.clone()),
            request(state, workspace, intent)
        );
        let command = PanelRequest::Command {
            name: "projects.sort".to_owned(),
            args: json!({}),
        };
        assert_eq!(
            key_route(state, KeyTarget::Home(workspace), command.clone())
                .map_err(|refusal| refusal.reason),
            Err("no_panel".to_owned())
        );
        let panel = id(0x21);
        assert_eq!(
            key_route(state, KeyTarget::Panel(panel), command.clone()),
            bodies::request_command(state, panel, command)
        );
    }

    /// Отправитель тела Home шлёт запрос с воркспейсом Home и частью тела; исход получает только
    /// последний запрос живого тела, запрос пересобранного вида — нет.
    #[test]
    fn home_sink_answers_the_last_request_of_its_live_body() {
        let workspace: WorkspaceId = id(OTHER);
        let requests = HomeRequests::default();
        let sent: Rc<RefCell<Vec<(HomeRequest, WorkspaceId)>>> = Rc::default();
        let sink_of = |owner: HomeKey, part| {
            let sent = Rc::clone(&sent);
            sink(
                owner,
                part,
                Rc::clone(&requests),
                move |ticket, workspace, _| {
                    sent.borrow_mut().push((ticket, workspace));
                },
                |_, _| {},
            )
        };
        let answered: Rc<RefCell<Vec<&'static str>>> = Rc::default();
        let done = |tag: &'static str| {
            let answered = Rc::clone(&answered);
            Box::new(move |_| answered.borrow_mut().push(tag)) as Done
        };
        let ask = || PanelRequest::Intent {
            intent: Intent::ProjectsManage,
            args: json!({}),
        };

        let first = (workspace, 1);
        for part in HomePart::ALL {
            requests.borrow_mut().open(part, first.1);
        }
        let catalog = sink_of(first, HomePart::Catalog);
        let navigator = sink_of(first, HomePart::Navigator);
        catalog.send(ask(), done("catalog-1"));
        catalog.send(ask(), done("catalog-2"));
        navigator.send(ask(), done("navigator"));
        let flying: Vec<(HomeRequest, WorkspaceId)> = sent.borrow_mut().drain(..).collect();
        assert_eq!(flying.len(), 3);
        assert!(flying.iter().all(|(_, to)| *to == workspace));
        for (ticket, _) in flying {
            if let Some(done) = bodies::settle_request(&requests, ticket) {
                done(Err(no_home()));
            }
        }
        // Первый запрос каталога вытеснен вторым, у навигатора — свой последний запрос.
        assert_eq!(*answered.borrow(), ["catalog-2", "navigator"]);

        // Вид Home пересобран: запрос прежнего в пути исхода не получит, прежний отправитель не шлёт.
        catalog.send(ask(), done("stale"));
        let (stale, _) = sent.borrow_mut().pop().unwrap();
        for part in HomePart::ALL {
            drop(requests.borrow_mut().close(part));
            requests.borrow_mut().open(part, 2);
        }
        assert!(bodies::settle_request(&requests, stale).is_none());
        catalog.send(ask(), done("old"));
        assert!(sent.borrow().is_empty());
        assert_eq!(answered.borrow().len(), 2);
    }

    /// Sheet тела Home уходит окну с видом Home и частью тела: исход sheet окно отдаёт только
    /// телу того же вида.
    #[test]
    fn home_sink_opens_the_sheet_on_behalf_of_its_view_and_part() {
        let owner: HomeKey = (id(OTHER), 3);
        let opened: Rc<RefCell<Vec<(HomeSheet, String)>>> = Rc::default();
        let sink = {
            let opened = Rc::clone(&opened);
            sink(
                owner,
                HomePart::Catalog,
                HomeRequests::default(),
                |_, _, _| {},
                move |sheet, content| opened.borrow_mut().push((sheet, content.ck)),
            )
        };
        let content = SheetContent {
            ck: "projects.remove".into(),
            icon: None,
            title: "Убрать".into(),
            sub: None,
            note: None,
            width: None,
            body: shellio_appkit::SheetBodyContent::Blank(0.0),
            buttons: Vec::new(),
        };
        assert!(sink.open_sheet(content), "хост Home sheet принимает");
        assert_eq!(
            *opened.borrow(),
            [(
                HomeSheet {
                    owner,
                    part: HomePart::Catalog
                },
                "projects.remove".to_owned()
            )]
        );
    }

    /// Тела Home строят фабрики плагинов их панелей.
    #[test]
    fn home_parts_are_built_by_the_panel_plugins() {
        let registry = crate::plugins::registry().unwrap();
        for part in HomePart::ALL {
            let plugin = shellio_plugin_api::PluginId::new(part.plugin()).unwrap();
            assert!(registry.get(&plugin).is_some(), "{plugin}");
        }
    }

    fn page_request(limit: u32) -> PageRequest {
        PageRequest {
            section: shellio_plugin_api::PageSection::All,
            order: shellio_plugin_api::PageOrder::Opened,
            query: None,
            matching: shellio_plugin_api::PageMatch::Substring,
            offset: 0,
            limit,
        }
    }

    /// Чтение Home — `query.catalog` воркспейса Home, а не активного и не панели.
    #[test]
    fn home_page_is_the_catalog_of_the_home_workspace() {
        let world = world();
        let state = Some(&world.state);
        let workspace: WorkspaceId = id(OTHER);
        let request = page_request(100);
        assert_eq!(
            page_route(state, (workspace, 1), &request),
            Ok(crate::projections::page_query(workspace, &request))
        );
        let reason = |state: Option<&State>, workspace, request: &PageRequest| {
            page_route(state, (workspace, 1), request).map_err(|refusal| refusal.reason)
        };
        let no_source = Err("no_source".to_owned());
        assert_eq!(reason(None, workspace, &request), no_source);
        assert_eq!(reason(state, id(0x7f), &request), no_source);
        let mut deleted = world.state.clone();
        deleted.workspaces.get_mut(&workspace).unwrap().deleted_at = Some(UnixMillis(1));
        assert_eq!(reason(Some(&deleted), workspace, &request), no_source);
        for limit in [0, shellio_plugin_api::PAGE_LIMIT + 1] {
            assert_eq!(
                reason(state, workspace, &page_request(limit)),
                Err("invalid_args".to_owned())
            );
        }
    }

    /// Читатель Home отдаёт исход каждому чтению живого вида; новый вид Home того же воркспейса
    /// чтений прежнего не получает, а чтение закрытого вида не уходит.
    #[test]
    fn home_reader_answers_only_its_live_view() {
        use std::cell::Cell;

        let workspace: WorkspaceId = id(OTHER);
        let pages = HomePages::default();
        let sent: Rc<RefCell<Vec<HomeTicket>>> = Rc::default();
        let reader_of = |owner: HomeKey| {
            let sent = Rc::clone(&sent);
            page_reader(owner, Rc::clone(&pages), move |ticket, _| {
                sent.borrow_mut().push(ticket);
            })
        };
        let answered = Rc::new(Cell::new(0));
        let done = || {
            let answered = Rc::clone(&answered);
            Box::new(move |_| answered.set(answered.get() + 1)) as PageDone
        };

        let first = (workspace, 1);
        pages.borrow_mut().open(first);
        let reader = reader_of(first);
        reader.read(page_request(100), done());
        reader.read(page_request(100), done());
        let tickets: Vec<HomeTicket> = sent.borrow_mut().drain(..).collect();
        assert_eq!(tickets.len(), 2);
        assert!(tickets.iter().all(|ticket| ticket.owner == first));
        for ticket in tickets {
            let done = bodies::settle_page(&pages, ticket).unwrap();
            done(Err(no_home()));
        }
        assert_eq!(answered.get(), 2);

        // Вид пересобран: чтение прежнего в пути исхода не получит.
        reader.read(page_request(100), done());
        let stale = sent.borrow_mut().pop().unwrap();
        drop(pages.borrow_mut().close(first));
        pages.borrow_mut().open((workspace, 2));
        assert!(bodies::settle_page(&pages, stale).is_none());
        // Закрытый вид чтения не шлёт.
        reader.read(page_request(100), done());
        assert!(sent.borrow().is_empty());
        assert_eq!(answered.get(), 2);
    }
}
