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
//! Тела стоят над областью зон по кадрам [`HomeFrames`] сцены: колонка навигатора слева в
//! контейнере панели, тело каталога — в плитке части центра ([`Plate`]) со строкой вкладок из
//! одной вкладки «Все проекты» и тоном фокуса, как часть центра рабочей области (`groupHtml`
//! прототипа). Ядро панелей для Home не создаёт, поэтому кнопки строки вкладок, кроме выбора
//! вкладки, на Home ничего не делают.

use std::cell::Cell;
use std::rc::Rc;

use serde_json::Value;
use shellio::home::{self, HomeKey, HomePages, HomePart, HomeRequest, HomeRequests, HomeTicket};
use shellio::plugins::Factories;
use shellio::scene::{self, HomeFrames};
use shellio_appkit::{
    App, ButtonKeys, InspectNode, Pane, PanelView, Plate, Presentation as StripPresentation, Tab,
    TabIntent, TabStatus, TabStripState,
};
use shellio_core::WorkspaceId;
use shellio_layout::{Geometry, Rect, Zone};
use shellio_plugin_api::{PageRequest, PluginId, Presentation, Projections, Registry};
use shellio_plugin_view::{Body, Done, Handled, PageDone, PanelRequest, PluginView, ViewIntent};
use shellio_theme::{AppTheme, Motion};

use crate::layout_ui::{derived, frame, icon, keyed, side, strip_label, to_insets, zone_ck};

/// Запрос тела Home окну: номер запроса, воркспейс Home и сам запрос.
pub type OnHomeRequest = Rc<dyn Fn(HomeRequest, WorkspaceId, PanelRequest)>;
/// Чтение страницы каталога видом Home.
pub type OnHomePage = Rc<dyn Fn(HomeTicket, PageRequest)>;
/// Щелчок в тело или по вкладке части Home: окно отдаёт фокус части позже, вне вызова AppKit.
pub type OnHomeFocus = Rc<dyn Fn(HomePart)>;

/// Ключ сверки колонки навигатора Home: первая часть левой зоны, как у колонки рабочей области.
const NAVIGATOR_CK: &str = "zone.left.part.1";
/// Ключ сверки плитки каталога Home: единственная часть центра.
const CATALOG_CK: &str = "zone.center.part.1";
/// Id вкладки каталога в строке вкладок Home: панели ядра у неё нет.
const CATALOG_TAB: &str = "home.catalog";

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

/// Построенный вид Home одного воркспейса. Порядок полей — порядок освобождения: контейнеры тел
/// уходят из плитки раньше неё.
struct HomeView {
    owner: HomeKey,
    /// Тела частей; часть без фабрики не строится.
    parts: Vec<HomeBody>,
    /// Плитка части центра с телом каталога; `None` — тела каталога нет или плитка не построена.
    plate: Option<Plate>,
    /// Плитка стоит в окне по кадру части центра.
    plate_shown: bool,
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
    /// Клавиши кнопок строки вкладок центра из действующего keymap.
    keys: ButtonKeys,
}

/// Что нужно, чтобы построить тела Home.
pub struct HomeBuild<'a> {
    pub app: &'a App,
    pub theme: &'a AppTheme,
    pub motion: Motion,
    pub registry: &'a Registry,
    pub factories: Option<&'a Factories>,
    pub on_request: &'a OnHomeRequest,
    pub on_page: &'a OnHomePage,
    pub on_focus: &'a OnHomeFocus,
}

/// Строка вкладок плитки каталога Home: одна вкладка «Все проекты» со значком плагина, выбрана,
/// тон и линия под ней — у части с фокусом. Меню «…» без пунктов: панелей ядра у Home нет.
pub fn catalog_strip(registry: &Registry, focused: bool, keys: ButtonKeys) -> TabStripState {
    let part = HomePart::Catalog;
    let presentation = StripPresentation {
        zone: side(Zone::Center),
        navigator: false,
        zoomed: false,
    };
    let mut state = TabStripState::new(&strip_label(Zone::Center, 0, 1, false), presentation);
    state.tabs = vec![Tab::new(
        CATALOG_TAB,
        part.title(),
        part.plugin(),
        icon(registry, part.plugin()),
        TabStatus::None,
    )];
    state.selected = Some(CATALOG_TAB.to_owned());
    state.focused = focused;
    state.keys = keys;
    state
}

/// Часть Home, которой намерение строки вкладок отдаёт фокус: выбор вкладки каталога. Закрытие,
/// деление, разворот и меню на Home ничего не делают — панелей ядра у Home нет (ADR-0025).
fn strip_focus(intent: &TabIntent) -> Option<HomePart> {
    match intent {
        TabIntent::Select { id } if id == CATALOG_TAB => Some(HomePart::Catalog),
        TabIntent::Select { .. }
        | TabIntent::Close { .. }
        | TabIntent::Split(_)
        | TabIntent::Zoom
        | TabIntent::Restore
        | TabIntent::Menu { .. } => None,
    }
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
            let on_focus = Rc::clone(build.on_focus);
            let view = PanelView::new(build.app, build.theme, part.title(), move || {
                pressed.set(part);
                on_focus(part);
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
        let plate = parts
            .iter()
            .any(|part| part.part == HomePart::Catalog)
            .then(|| self.build_plate(build, focus.get() == HomePart::Catalog))
            .flatten();
        self.view = Some(HomeView {
            owner,
            parts,
            plate,
            plate_shown: false,
            projections,
            focus,
            unfocused: true,
        });
    }

    fn build_plate(&self, build: &HomeBuild<'_>, focused: bool) -> Option<Plate> {
        let state = catalog_strip(build.registry, focused, self.keys.clone());
        let on_focus = Rc::clone(build.on_focus);
        let plate = Plate::new(build.app, build.theme, build.motion, state, move |intent| {
            if let Some(part) = strip_focus(&intent) {
                on_focus(part);
            }
        });
        match plate {
            Ok(plate) => {
                plate.set_hidden(true);
                Some(plate)
            }
            Err(error) => {
                shellio::owner::say_err(format_args!(
                    "shellio: плитка каталога Home не построена: {error:?}"
                ));
                None
            }
        }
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
        let plate = view.plate.as_ref().zip(home.plate());
        view.plate_shown = plate.is_some();
        match plate {
            Some((plate, part)) => {
                container.place(plate, to_insets(scene::insets(part.frame, area)));
                plate.set_strip_frame(frame(scene::relative(part.tab_strip, part.frame)));
                plate.set_hidden(false);
            }
            None => {
                if let Some(plate) = &view.plate {
                    plate.set_hidden(true);
                }
            }
        }
        for part in &mut view.parts {
            let Some((_, rect, geometry)) = home.body(part.part) else {
                part.view.set_hidden(true);
                continue;
            };
            match (part.part, plate) {
                (HomePart::Catalog, Some((plate, frames))) => {
                    plate.place_body(&part.view, frame(scene::relative(rect, frames.frame)));
                }
                (HomePart::Catalog, None) | (HomePart::Navigator, _) => {
                    container.place(&part.view, to_insets(scene::insets(rect, area)));
                }
            }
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
    pub fn focus_catalog(&mut self, registry: &Registry) -> bool {
        let found = self.focus(registry, HomePart::Catalog);
        if let Some(part) = self.view.as_ref().and_then(|view| {
            view.parts
                .iter()
                .find(|part| part.part == HomePart::Catalog)
        }) {
            part.body.view().focus_preferred();
        }
        found
    }

    /// Фокус части `focus` Home: тела узнают о нём, плитка каталога получает тон или вуаль.
    /// `false` — вида Home или тела этой части нет.
    pub fn focus(&mut self, registry: &Registry, focus: HomePart) -> bool {
        let Some(view) = self.view.as_mut() else {
            return false;
        };
        view.focus.set(focus);
        let mut found = false;
        for part in &mut view.parts {
            let focused = part.part == focus;
            found |= focused;
            if part.focused != focused {
                part.focused = focused;
                part.body.view_mut().set_focused(focused);
            }
        }
        self.restrip(registry);
        found
    }

    /// Новые клавиши кнопок строки вкладок центра.
    pub fn set_keys(&mut self, registry: &Registry, keys: ButtonKeys) {
        if self.keys != keys {
            self.keys = keys;
            self.restrip(registry);
        }
    }

    /// Строка вкладок плитки каталога заново по фокусу и клавишам.
    fn restrip(&self, registry: &Registry) {
        let Some(view) = self.view.as_ref() else {
            return;
        };
        let Some(plate) = &view.plate else {
            return;
        };
        let focused = view.focus.get() == HomePart::Catalog;
        if let Err(error) = plate.set_state(catalog_strip(registry, focused, self.keys.clone())) {
            shellio::owner::say_err(format_args!(
                "shellio: строка вкладок каталога Home не обновлена: {error:?}"
            ));
        }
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

    /// Узлы `ui.inspect` вида Home под `parent` с ключами сверки по прототипу (`groupHtml`):
    /// колонка навигатора `home.navigator` — `zone.left.part.1` с производным телом
    /// `home.navigator.column`; каталог — производный контейнер зоны `home.zone.center`, плитка
    /// `home.catalog.part` (`zone.center.part.1` со строкой вкладок) и контейнер тела
    /// `home.catalog`. Тела — `home.<часть>.body…` с ключами от ключа тела части.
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
            match part.part {
                HomePart::Navigator => {
                    let node = part.view.inspect(&id, Some(parent));
                    let ck = format!("{NAVIGATOR_CK}.body");
                    let mut column = derived(
                        &node,
                        format!("{id}.column"),
                        "ColumnBody",
                        ck.clone(),
                        None,
                    );
                    column.parent = Some(id.clone());
                    let column_id = column.id.clone();
                    nodes.push(node.with_root_ck(NAVIGATOR_CK));
                    nodes.push(column);
                    nodes.extend(body_nodes(&id, part.body.view(), &ck, Some(&column_id)));
                }
                HomePart::Catalog => {
                    let holder = match view.plate.as_ref().filter(|_| view.plate_shown) {
                        Some(plate) => {
                            let plate_id = format!("{id}.part");
                            let mut list =
                                keyed(plate.inspect(&plate_id, None), &plate_id, Some(CATALOG_CK));
                            if let Some(first) = list.first_mut() {
                                let mut zone = derived(
                                    first,
                                    "home.zone.center".to_owned(),
                                    "Zone",
                                    zone_ck(Zone::Center),
                                    first.behind,
                                );
                                zone.parent = Some(parent.to_owned());
                                first.parent = Some(zone.id.clone());
                                nodes.push(zone);
                            }
                            nodes.extend(list);
                            plate_id
                        }
                        None => parent.to_owned(),
                    };
                    let ck = format!("{CATALOG_CK}.body");
                    nodes.push(part.view.inspect(&id, Some(&holder)).with_ck(ck.clone()));
                    nodes.extend(body_nodes(&id, part.body.view(), &ck, None));
                }
            }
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
        // Контейнеры тел уже освобождены: плитка уходит последней.
        if let Some(plate) = view.plate {
            plate.set_hidden(true);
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

    /// Новая ячейка темы и движение телам и плитке Home.
    pub fn set_theme(&mut self, theme: &AppTheme, motion: Motion) {
        let Some(view) = self.view.as_mut() else {
            return;
        };
        if let Some(plate) = &view.plate {
            plate.set_theme(theme);
            plate.set_motion(motion);
        }
        for part in &mut view.parts {
            part.view.set_theme(theme);
            part.body.view_mut().set_theme(theme);
        }
    }
}

/// Узлы тела части `holder` с ключами от ключа тела `ck`: префикс с точкой, как у тел панелей
/// (`layout.panel.<id>.`), поэтому тело — `<holder>.body`. Узлы без родителя и узлы под
/// контейнером части встают под `column` — производное тело колонки, если оно есть, иначе под
/// контейнер части.
fn body_nodes(
    holder: &str,
    body: &dyn PluginView,
    ck: &str,
    column: Option<&str>,
) -> Vec<InspectNode> {
    let under = column.unwrap_or(holder);
    body.inspect_keyed(&format!("{holder}."), Some(ck))
        .into_iter()
        .map(|mut node| {
            if node.parent.as_deref().is_none_or(|parent| parent == holder) {
                node.parent = Some(under.to_owned());
            }
            node
        })
        .collect()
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

    /// Строка вкладок каталога Home — одна выбранная вкладка «Все проекты» со значком плагина
    /// `projects`; тон и линия под вкладкой идут за фокусом части, меню «…» пустое.
    #[test]
    fn catalog_strip_has_one_selected_tab_and_follows_the_focus_of_the_part() {
        let registry = shellio::plugins::registry().expect("реестр плагинов");
        let keys = ButtonKeys {
            split: Some("Ctrl-w v".to_owned()),
            zoom: Some("Ctrl-w z".to_owned()),
            menu: None,
        };
        let state = catalog_strip(&registry, true, keys.clone());
        assert_eq!(state.tabs.len(), 1);
        let tab = &state.tabs[0];
        assert_eq!(
            (tab.id.as_str(), tab.title.as_str(), tab.kind.as_str()),
            (CATALOG_TAB, "Все проекты", "projects")
        );
        assert_eq!(tab.icon, icon(&registry, "projects"));
        assert_eq!(state.selected_index(), Some(0));
        assert_eq!(state.label, strip_label(Zone::Center, 0, 1, false));
        assert!(state.focused && state.actions.is_empty());
        assert_eq!(state.keys, keys);
        assert!(!state.presentation.zoomed && !state.presentation.navigator);
        assert!(!catalog_strip(&registry, false, keys).focused);
    }

    /// Фокус части даёт только выбор вкладки каталога: остальные кнопки строки на Home ничего не
    /// делают.
    #[test]
    fn only_the_catalog_tab_gives_the_focus_of_the_part() {
        assert_eq!(
            strip_focus(&TabIntent::Select {
                id: CATALOG_TAB.to_owned()
            }),
            Some(HomePart::Catalog)
        );
        for intent in [
            TabIntent::Select { id: "1".to_owned() },
            TabIntent::Close {
                id: CATALOG_TAB.to_owned(),
            },
            TabIntent::Zoom,
            TabIntent::Restore,
            TabIntent::Menu { id: "x".to_owned() },
        ] {
            assert_eq!(strip_focus(&intent), None, "{intent:?}");
        }
    }

    #[test]
    fn column_body_takes_the_top_nodes_of_the_navigator() {
        let nodes = body_nodes(
            "home.navigator",
            &FakeBody,
            "zone.left.part.1.body",
            Some("home.navigator.column"),
        );
        let ids: Vec<_> = nodes
            .iter()
            .map(|node| (node.id.as_str(), node.parent.as_deref()))
            .collect();
        assert_eq!(
            ids,
            [
                ("home.navigator.body", Some("home.navigator.column")),
                ("home.navigator.list.row.1", Some("home.navigator.column")),
            ]
        );
    }

    #[test]
    fn body_nodes_take_the_part_prefix_with_a_dot() {
        let nodes = body_nodes("home.catalog", &FakeBody, "zone.center.part.1.body", None);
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
