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
//! Тела стоят в контейнерах панелей над областью зон по кадрам [`HomeFrames`] сцены: колонка
//! навигатора слева и тело каталога в части центра. Строку вкладок части центра Home ещё не рисует.

use std::cell::Cell;
use std::rc::Rc;

use serde_json::Value;
use shellio::home::{self, HomeKey, HomePages, HomePart, HomeRequest, HomeRequests, HomeTicket};
use shellio::plugins::Factories;
use shellio::scene::{self, HomeFrames};
use shellio_appkit::{App, Insets, InspectNode, Pane, PanelView};
use shellio_core::WorkspaceId;
use shellio_layout::{Geometry, Rect};
use shellio_plugin_api::{PageRequest, PluginId, Presentation, Projections, Registry};
use shellio_plugin_view::{Body, Done, Handled, PageDone, PanelRequest, PluginView, ViewIntent};
use shellio_theme::AppTheme;

/// Запрос тела Home окну: номер запроса, воркспейс Home и сам запрос.
pub type OnHomeRequest = Rc<dyn Fn(HomeRequest, WorkspaceId, PanelRequest)>;
/// Чтение страницы каталога видом Home.
pub type OnHomePage = Rc<dyn Fn(HomeTicket, PageRequest)>;

/// Тело части Home в своём контейнере.
struct HomeBody {
    part: HomePart,
    body: Body,
    view: PanelView,
    /// Геометрия и представление, которые тело уже получило.
    adapted: Option<(Geometry, Presentation)>,
    active: bool,
    focused: bool,
}

/// Построенный вид Home одного воркспейса.
struct HomeView {
    owner: HomeKey,
    /// Тела частей; часть без фабрики не строится.
    parts: Vec<HomeBody>,
    /// Проекции воркспейса Home, которые тела уже получили.
    projections: Rc<Projections>,
    /// Часть с фокусом: щелчок в тело ставит её изнутри AppKit, тело узнаёт об этом при
    /// следующем размещении.
    focus: Rc<Cell<HomePart>>,
    /// Ввод ещё не передан виду Home: передаётся при первом размещении в видимом окне.
    unfocused: bool,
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
                        for part in &mut view.parts {
                            part.body.view_mut().project(&view.projections);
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
        // Home открывается с фокусом в каталоге, как `S.land` прототипа.
        let focus = Rc::new(Cell::new(HomePart::Catalog));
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
            let pressed = Rc::clone(&focus);
            let view = PanelView::new(build.app, build.theme, part.title(), move || {
                pressed.set(part);
            });
            // Колонка навигатора плоская, без плитки, как у панели навигатора.
            view.set_flat(part == HomePart::Navigator);
            view.set_body(body.view().body());
            view.set_hidden(true);
            parts.push(HomeBody {
                part,
                body,
                view,
                adapted: None,
                active: false,
                focused: false,
            });
        }
        self.view = Some(HomeView {
            owner,
            parts,
            projections,
            focus,
            unfocused: true,
        });
    }

    /// Ставит тела Home в `container` над областью зон `area` по кадрам `home`: размер, геометрия
    /// и представление модели, активность и фокус. Первое размещение в видимом окне передаёт ввод
    /// телу с фокусом, как фокус панели в открытой рабочей области.
    pub fn place(
        &mut self,
        container: &Pane,
        area: Rect,
        home: &HomeFrames,
        registry: &Registry,
        visible: bool,
    ) {
        let Some(view) = self.view.as_mut() else {
            return;
        };
        let focus = view.focus.get();
        for part in &mut view.parts {
            let Some((_, rect, geometry)) = home.body(part.part) else {
                part.view.set_hidden(true);
                continue;
            };
            container.place(&part.view, to_insets(scene::insets(rect, area)));
            part.view.set_hidden(false);
            let model = PluginId::new(part.part.plugin())
                .ok()
                .and_then(|plugin| registry.get(&plugin))
                .map(|plugin| plugin.model());
            if let Some(Ok(presentation)) = model.map(|model| model.adapt(&geometry, "null"))
                && part.adapted.as_ref() != Some(&(geometry, presentation.clone()))
            {
                part.body.view_mut().adapt(&geometry, &presentation);
                part.adapted = Some((geometry, presentation));
            }
            if part.active != visible {
                part.active = visible;
                part.body.view_mut().set_active(visible);
            }
            let focused = part.part == focus;
            if part.focused != focused {
                part.focused = focused;
                part.body.view_mut().set_focused(focused);
            }
        }
        if visible && view.unfocused {
            view.unfocused = false;
            if let Some(part) = view.parts.iter().find(|part| part.part == focus) {
                part.body.view().focus_preferred();
            }
        }
    }

    /// Фокус тела каталога Home: «Управление проектами…» на Home. `false` — вида Home или тела
    /// каталога нет.
    pub fn focus_catalog(&mut self) -> bool {
        let Some(view) = self.view.as_mut() else {
            return false;
        };
        view.focus.set(HomePart::Catalog);
        let mut found = false;
        for part in &mut view.parts {
            let focused = part.part == HomePart::Catalog;
            if part.focused != focused {
                part.focused = focused;
                part.body.view_mut().set_focused(focused);
            }
            if focused {
                found = true;
                part.body.view().focus_preferred();
            }
        }
        found
    }

    /// Намерение телу Home с фокусом, если его плагин объявил признак намерения в манифесте.
    pub fn intent(&mut self, registry: &Registry, intent: &ViewIntent) -> Option<Handled> {
        let view = self.view.as_mut()?;
        let focus = view.focus.get();
        let part = view.parts.iter_mut().find(|part| part.part == focus)?;
        if part.view.is_hidden() {
            return None;
        }
        let manifest = PluginId::new(focus.plugin())
            .ok()
            .and_then(|plugin| registry.get(&plugin))?
            .manifest();
        let declared = match intent {
            ViewIntent::List(_) => manifest.list_keys,
            ViewIntent::Filter { .. } => manifest.filter,
        };
        declared.then(|| part.body.view_mut().intent(intent))
    }

    /// Узлы `ui.inspect` вида Home под `parent`: контейнер части `home.<часть>` и узлы её тела.
    pub fn inspect(&self, parent: &str) -> Vec<InspectNode> {
        let Some(view) = self.view.as_ref() else {
            return Vec::new();
        };
        let mut nodes = Vec::new();
        for part in &view.parts {
            if part.view.is_hidden() {
                continue;
            }
            let id = format!("home.{}", part.part.name());
            nodes.push(part.view.inspect(&id, Some(parent)));
            nodes.extend(body_nodes(&id, part.body.view()));
        }
        nodes
    }

    /// Закрывает вид Home: запросы и чтения в пути исходов не получат, работа тел отменена.
    fn close(&mut self) {
        let Some(view) = self.view.take() else {
            return;
        };
        // Запрос и чтение, которые тело шлёт из `close_view`, исхода уже не получат.
        for part in &view.parts {
            drop(self.requests.borrow_mut().close(part.part));
        }
        drop(self.pages.borrow_mut().close(view.owner));
        for part in view.parts {
            part.view.set_hidden(true);
            part.body.close();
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
        for part in self.view.iter_mut().flat_map(|view| view.parts.iter_mut()) {
            part.view.set_theme(theme);
            part.body.view_mut().set_theme(theme);
        }
    }
}

/// Узлы тела части `holder`: префикс с точкой, как у тел панелей (`layout.panel.<id>.`), поэтому
/// тело — `<holder>.body`, а узлы без родителя встают под контейнер части.
fn body_nodes(holder: &str, body: &dyn PluginView) -> Vec<InspectNode> {
    body.inspect(&format!("{holder}."))
        .into_iter()
        .map(|mut node| {
            if node.parent.is_none() {
                node.parent = Some(holder.to_owned());
            }
            node
        })
        .collect()
}

fn to_insets([left, top, right, bottom]: [f64; 4]) -> Insets {
    Insets {
        left,
        top,
        right,
        bottom,
    }
}

#[cfg(test)]
mod tests {
    use shellio_appkit::{Frame, Piece, ViewFacts};

    use super::*;

    /// Тело, которое называет узлы от префикса, как виды плагинов: `<префикс>body` под
    /// `<префикс>` без точки и строка списка без родителя.
    struct FakeBody;

    fn node(id: &str, parent: Option<&str>) -> InspectNode {
        InspectNode {
            id: id.to_owned(),
            class: "Surface",
            object: 1,
            parent: parent.map(str::to_owned),
            ck: None,
            style: None,
            truncated: None,
            under: None,
            behind: None,
            facts: ViewFacts {
                frame: Frame::new(0.0, 0.0, 1.0, 1.0),
                visible: true,
                first_responder: false,
                enabled: None,
                role: None,
                label: None,
                help: None,
                selected: None,
                expanded: None,
                animation_keys: 0,
            },
            state: None,
        }
    }

    impl PluginView for FakeBody {
        fn body(&self) -> Piece<'_> {
            unimplemented!("тесты без NSApplication тело не размещают")
        }
        fn adapt(&mut self, _geometry: &Geometry, _presentation: &Presentation) {}
        fn update(&mut self, _state: &Value) {}
        fn set_theme(&mut self, _theme: &AppTheme) {}
        fn set_active(&mut self, _active: bool) {}
        fn set_focused(&mut self, _focused: bool) {}
        fn focus_preferred(&self) {}
        fn inspect(&self, prefix: &str) -> Vec<InspectNode> {
            let parent = prefix.strip_suffix('.').unwrap_or(prefix);
            vec![
                node(&format!("{prefix}body"), Some(parent)),
                node(&format!("{prefix}list.row.1"), None),
            ]
        }
        fn close_view(&mut self) {}
    }

    #[test]
    fn body_nodes_take_the_part_prefix_with_a_dot() {
        let nodes = body_nodes("home.catalog", &FakeBody);
        let ids: Vec<_> = nodes
            .iter()
            .map(|node| (node.id.as_str(), node.parent.as_deref()))
            .collect();
        assert_eq!(
            ids,
            [
                ("home.catalog.body", Some("home.catalog")),
                ("home.catalog.list.row.1", Some("home.catalog")),
            ]
        );
    }
}
