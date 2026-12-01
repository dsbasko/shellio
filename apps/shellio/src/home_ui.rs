//! Вид `WorkspaceHome` на главном потоке (ADR-0025, «Home без рабочей области»): колонка
//! навигатора и тело каталога воркспейса, у которого окно не показывает рабочую область. Тела
//! строят фабрики плагинов `navigator` и `projects` окна — те же, что строят тела их панелей,
//! поэтому положение списков, раздел, сортировки и фильтр каталога по `WorkspaceId` у Home и у
//! панелей общие: первая панель каталога воркспейса начинает с просмотра его Home.
//!
//! Ядро панелей для Home не создаёт: запросы и чтения тел идут путями [`shellio::home`] с
//! воркспейсом Home, исходы ждут в [`HomeRequests`] и [`HomePages`] по поколению вида. Вид Home
//! другого воркспейса — новый вид с новым поколением: проекции чужого воркспейса прежнему не
//! отдаются, его чтения и запросы в пути исходов не получат.
//!
//! Окно вид ещё не показывает: тела живут вне иерархии окна, на месте Home стоит прежняя заметка
//! раскладки.

use std::rc::Rc;

use serde_json::Value;
use shellio::home::{self, HomeKey, HomePages, HomePart, HomeRequest, HomeRequests, HomeTicket};
use shellio::plugins::Factories;
use shellio_appkit::App;
use shellio_core::WorkspaceId;
use shellio_plugin_api::{PageRequest, PluginId, Projections};
use shellio_plugin_view::{Body, Done, PageDone, PanelRequest};
use shellio_theme::AppTheme;

/// Запрос тела Home окну: номер запроса, воркспейс Home и сам запрос.
pub type OnHomeRequest = Rc<dyn Fn(HomeRequest, WorkspaceId, PanelRequest)>;
/// Чтение страницы каталога видом Home.
pub type OnHomePage = Rc<dyn Fn(HomeTicket, PageRequest)>;

/// Построенный вид Home одного воркспейса.
struct HomeView {
    owner: HomeKey,
    /// Тела частей; часть без фабрики не строится.
    parts: Vec<(HomePart, Body)>,
    /// Проекции воркспейса Home, которые тела уже получили.
    projections: Rc<Projections>,
}

/// Вид Home окна и исходы его запросов и чтений.
#[derive(Default)]
pub struct HomeHost {
    view: Option<HomeView>,
    generation: u64,
    requests: HomeRequests,
    pages: HomePages,
}

/// Что нужно, чтобы построить тела Home.
pub struct HomeBuild<'a> {
    pub app: &'a App,
    pub theme: &'a AppTheme,
    pub factories: Option<&'a Factories>,
    pub on_request: &'a OnHomeRequest,
    pub on_page: &'a OnHomePage,
}

impl HomeHost {
    /// Приводит вид Home к сцене: `want` — воркспейс Home и его проекции, `None` — окно не на
    /// Home. Вид другого воркспейса закрывается и строится заново; новые проекции того же
    /// воркспейса уходят телам, только если изменились их данные.
    pub fn sync(&mut self, build: &HomeBuild<'_>, want: Option<(WorkspaceId, Rc<Projections>)>) {
        let keep = matches!(
            (&self.view, &want),
            (Some(view), Some((workspace, _))) if view.owner.0 == *workspace
        );
        if !keep {
            self.close();
        }
        let Some((workspace, projections)) = want else {
            return;
        };
        match self.view.as_mut() {
            Some(view) => {
                if !Rc::ptr_eq(&view.projections, &projections) {
                    let changed = !view.projections.same_data(&projections);
                    view.projections = projections;
                    if changed {
                        for (_, body) in &mut view.parts {
                            body.view_mut().project(&view.projections);
                        }
                    }
                }
            }
            None => self.open(build, workspace, projections),
        }
    }

    fn open(
        &mut self,
        build: &HomeBuild<'_>,
        workspace: WorkspaceId,
        projections: Rc<Projections>,
    ) {
        self.generation += 1;
        let owner = (workspace, self.generation);
        // Тело может прочитать страницу и прислать запрос уже из фабрики.
        self.pages.borrow_mut().open(owner);
        let mut parts = Vec::new();
        for part in HomePart::ALL {
            let factory = PluginId::new(part.plugin())
                .ok()
                .and_then(|plugin| build.factories?.get(&plugin));
            let Some(factory) = factory else {
                continue;
            };
            self.requests.borrow_mut().open(part, owner.1);
            let on_request = Rc::clone(build.on_request);
            let sink = home::sink(
                owner,
                part,
                Rc::clone(&self.requests),
                move |ticket, to, asked| {
                    on_request(ticket, to, asked);
                },
            );
            let on_page = Rc::clone(build.on_page);
            let pages = home::page_reader(owner, Rc::clone(&self.pages), move |ticket, request| {
                on_page(ticket, request);
            });
            let body = Body::build(
                factory,
                build.app,
                build.theme,
                sink,
                pages,
                &projections,
                &Value::Null,
            );
            parts.push((part, body));
        }
        self.view = Some(HomeView {
            owner,
            parts,
            projections,
        });
    }

    /// Закрывает вид Home: запросы и чтения в пути исходов не получат, работа тел отменена.
    fn close(&mut self) {
        let Some(view) = self.view.take() else {
            return;
        };
        // Запрос и чтение, которые тело шлёт из `close_view`, исхода уже не получат.
        for (part, _) in &view.parts {
            drop(self.requests.borrow_mut().close(*part));
        }
        drop(self.pages.borrow_mut().close(view.owner));
        for (_, body) in view.parts {
            body.close();
        }
    }

    /// Обратный вызов исхода запроса `ticket`, если тело Home его ещё ждёт.
    pub fn take_done(&self, ticket: HomeRequest) -> Option<Done> {
        shellio::bodies::settle_request(&self.requests, ticket)
    }

    /// Обратный вызов исхода чтения страницы `ticket`, если вид Home его ещё ждёт.
    pub fn take_page(&self, ticket: HomeTicket) -> Option<PageDone> {
        shellio::bodies::settle_page(&self.pages, ticket)
    }

    /// Новая ячейка темы телам Home.
    pub fn set_theme(&mut self, theme: &AppTheme) {
        for (_, body) in self.view.iter_mut().flat_map(|view| view.parts.iter_mut()) {
            body.view_mut().set_theme(theme);
        }
    }
}
