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
use std::collections::BTreeSet;
use std::rc::Rc;

use serde_json::Value;
use shellio::bodies::{self, Holder, KeyOutcome, KeyRefusal};
use shellio::home::{
    self, HomeKey, HomePages, HomePart, HomeRequest, HomeRequests, HomeSheet, HomeTicket,
};
use shellio::plugins::Factories;
use shellio::scene::{self, HomeFrames, Host, PartKey};
use shellio_appkit::{
    App, ButtonKeys, ExpandStub, FilterGround, InspectNode, Pane, PanelView, Plate,
    Presentation as StripPresentation, SheetContent, StubCard, Tab, TabIntent, TabStatus,
    TabStripState, TextField, TextFieldIntent,
};
use shellio_core::WorkspaceId;
use shellio_layout::{Geometry, Rect, Zone};
use shellio_plugin_api::{
    KeymapProjection, PageRequest, PluginId, Presentation, Projections, Registry,
    SettingsProjection, ZonesProjection,
};
use shellio_plugin_view::{
    Body, Done, Handled, PageDone, PanelRequest, PluginView, Seed, SheetEvent, ViewIntent,
};
use shellio_theme::{AppTheme, KeyMode, Motion};

use crate::layout_ui::{
    COLUMN_PART, FilterRow, FilterStep, column_filter_frame, declines_row, derived, filter_state,
    filter_step, frame, icon, keyed, opening_text, resumes_in_row, side, strip_label, stub_ck,
    to_insets, zone_ck,
};

/// Запрос тела Home окну: номер запроса, воркспейс Home и сам запрос.
pub type OnHomeRequest = Rc<dyn Fn(HomeRequest, WorkspaceId, PanelRequest)>;
/// Чтение страницы каталога видом Home.
pub type OnHomePage = Rc<dyn Fn(HomeTicket, PageRequest)>;
/// Щелчок в тело или по вкладке части Home: окно отдаёт фокус части позже, вне вызова AppKit.
pub type OnHomeFocus = Rc<dyn Fn(HomePart)>;
/// Sheet окна, который открывает тело Home: тело-владелец и состав.
pub type OnHomeSheet = Rc<dyn Fn(HomeSheet, SheetContent)>;
/// Намерение строки фильтра части Home: поколение вида Home, часть и намерение поля.
pub type OnHomeFilter = Rc<dyn Fn(u64, HomePart, TextFieldIntent)>;

/// Ключ сверки колонки навигатора Home: первая часть левой зоны, как у колонки рабочей области.
const NAVIGATOR_CK: &str = "zone.left.part.1";
/// Ключ сверки плитки каталога Home: единственная часть центра.
const CATALOG_CK: &str = "zone.center.part.1";
/// Id вкладки каталога в строке вкладок Home: панели ядра у неё нет.
const CATALOG_TAB: &str = "home.catalog";

/// Тело части Home в своём контейнере.
struct HomeBody {
    part: HomePart,
    /// Заглушка «Развернуть» на месте тела меньше `min_size`: тело под ней скрыто и живо.
    stub: ExpandStub,
    /// Тело стоит под заглушкой.
    stubbed: bool,
    body: Body,
    view: PanelView,
    /// Геометрия и представление, которые тело уже получило.
    adapted: Option<(Geometry, Presentation)>,
    active: bool,
    focused: bool,
    /// Строка фильтра хоста над телом: создаётся при первом открытии `/` и уходит с видом Home.
    filter: Option<FilterRow>,
    /// Открыта ли строка, по сведениям вида: вид узнаёт о смене один раз.
    filter_told: bool,
    /// Кадр строки фильтра в её месте — плитке каталога или контейнере колонки навигатора — по
    /// последнему размещению. `None` — тело не показано или стоит под заглушкой.
    row_at: Option<shellio_appkit::Frame>,
}

impl HomeBody {
    /// Вид узнаёт, открыта ли над ним строка фильтра.
    fn tell_filter(&mut self, open: bool) {
        if self.filter_told != open {
            self.filter_told = open;
            self.body.view_mut().set_filter_open(open);
        }
    }

    /// Строка открыта и в ней идёт ввод.
    fn filter_typing(&self) -> bool {
        self.filter
            .as_ref()
            .is_some_and(|row| row.open && row.field.is_editing())
    }

    /// Закрывает открытую строку: `clear` — фильтр снят (`Esc`), иначе остаётся (`Enter`). Ввод
    /// возвращается телу.
    fn close_filter(&mut self, clear: bool) {
        if let Some(row) = self.filter.as_mut() {
            row.open = false;
            if clear {
                row.field.set_state(filter_state(""));
            }
            row.field.set_hidden(true);
        }
        self.tell_filter(false);
        if clear && self.active {
            let intent = ViewIntent::Filter {
                text: String::new(),
            };
            self.body.view_mut().intent(&intent);
        }
        self.body.view().focus_preferred();
    }

    /// Ставит строку фильтра на её место: каталог — в плитку `plate` у правого верхнего угла, как
    /// у части центра, навигатор — в контейнер колонки во всю ширину. Закрытая строка, тело под
    /// заглушкой и неактивное тело строку скрывают. `refocus` — строка держала ввод до
    /// перестановки и получает его обратно.
    fn place_filter(&self, plate: Option<&Plate>, refocus: bool) {
        let Some(row) = &self.filter else {
            return;
        };
        let at = self.row_at.filter(|_| row.open && self.active);
        match (self.part, at, plate) {
            (HomePart::Catalog, Some(at), Some(plate)) => {
                row.field.set_ground(FilterGround::Plate);
                plate.place_over(&row.field, at);
            }
            (HomePart::Navigator, Some(at), _) => {
                row.field.set_ground(FilterGround::Column);
                self.view.place_over(&row.field, at);
            }
            (HomePart::Catalog, Some(_), None) | (_, None, _) => {
                row.field.set_hidden(true);
                return;
            }
        }
        row.field.set_hidden(false);
        if refocus && !row.field.is_editing() {
            row.field.focus();
        }
    }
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
    /// Части Home в режиме `Input` по маршрутизатору: тон плитки каталога и линия под её вкладкой
    /// берут цвет режима.
    input: BTreeSet<HomePart>,
    /// Значения настроек последнего снимка службы: новое тело получает их при построении.
    settings: SettingsProjection,
    /// Строки редактора клавиш последнего снимка службы keymap: новое тело получает их при
    /// построении.
    keymap: Rc<KeymapProjection>,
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
    pub on_sheet: &'a OnHomeSheet,
}

/// Что нужно, чтобы построить строку фильтра части Home при первом открытии.
pub struct FilterOpen<'a> {
    pub app: &'a App,
    pub theme: &'a AppTheme,
    pub registry: &'a Registry,
    pub on_filter: &'a OnHomeFilter,
}

/// Строка вкладок плитки каталога Home: одна вкладка «Все проекты» со значком плагина, выбрана,
/// тон и линия под ней — у части с фокусом, в цвете режима `mode` каталога. Меню «…» без пунктов:
/// панелей ядра у Home нет.
pub fn catalog_strip(
    registry: &Registry,
    focused: bool,
    keys: ButtonKeys,
    mode: KeyMode,
) -> TabStripState {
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
    state.mode = mode;
    state
}

/// Место строки фильтра каталога Home для [`scene::filter_rect`]: единственная часть центра.
const CATALOG_HOST: Host = Host::Part(PartKey {
    zone: Zone::Center,
    index: 0,
});

/// Кадры плитки каталога Home в точках окна: плитка, строка вкладок и тело.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PlateRects {
    frame: Rect,
    tab_strip: Rect,
    body: Rect,
}

/// Кадр строки фильтра части `part` размера `size` в её месте: у каталога — в точках плитки у
/// правого верхнего угла над строкой вкладок, как у части центра; у навигатора — в точках
/// контейнера колонки (тело `body`) во всю ширину. `None` — тело под заглушкой или плитки
/// каталога нет.
fn filter_at(
    part: HomePart,
    stubbed: bool,
    plate: Option<PlateRects>,
    body: Rect,
    size: (f64, f64),
) -> Option<Rect> {
    if stubbed {
        return None;
    }
    match part {
        HomePart::Catalog => {
            let plate = plate?;
            let inner = scene::plate_inner(plate.tab_strip, plate.body);
            let rect = scene::filter_rect(CATALOG_HOST, inner, size);
            Some(scene::relative(rect, plate.frame))
        }
        HomePart::Navigator => Some(column_filter_frame(body, size)),
    }
}

/// Ключ сверки места строки фильтра части: место части, как у строки фильтра панели.
fn place_ck(part: HomePart) -> &'static str {
    match part {
        HomePart::Navigator => NAVIGATOR_CK,
        HomePart::Catalog => CATALOG_CK,
    }
}

/// Узлы строки фильтра части под местом `parent`: ключ — `<ключ места>.filter…` у видимого узла
/// открытой строки (`open`), как у строки фильтра панели.
fn filter_nodes(
    list: Vec<InspectNode>,
    id: &str,
    parent: &str,
    place: &str,
    open: bool,
) -> Vec<InspectNode> {
    list.into_iter()
        .map(|mut node| {
            if node.id == id {
                node.parent = Some(parent.to_owned());
            }
            node.ck = (open && node.facts.visible)
                .then(|| format!("{place}.filter{}", &node.id[id.len()..]));
            node
        })
        .collect()
}

/// Режим строки вкладок каталога по частям Home в `Input`.
fn catalog_mode(input: &BTreeSet<HomePart>) -> KeyMode {
    if input.contains(&HomePart::Catalog) {
        KeyMode::Input
    } else {
        KeyMode::Navigation
    }
}

/// Карточка заглушки части Home: подпись «<название>: здесь тесно» и кнопка «Развернуть», как у
/// заглушки части рабочей области без развёрнутой панели (`stub` в `shell.js`).
fn stub_card(part: HomePart) -> StubCard {
    StubCard {
        title: part.title().to_owned(),
        expandable: true,
        status: None,
    }
}

/// Вид, который встаёт на место тела части Home: контейнер тела или его заглушка.
trait PlaceIn {
    fn in_plate(&self, plate: &Plate, frame: shellio_appkit::Frame);
    fn in_pane(&self, pane: &Pane, insets: shellio_appkit::Insets);
}

impl PlaceIn for PanelView {
    fn in_plate(&self, plate: &Plate, frame: shellio_appkit::Frame) {
        plate.place_body(self, frame);
    }
    fn in_pane(&self, pane: &Pane, insets: shellio_appkit::Insets) {
        pane.place(self, insets);
    }
}

impl PlaceIn for ExpandStub {
    fn in_plate(&self, plate: &Plate, frame: shellio_appkit::Frame) {
        plate.place_body(self, frame);
    }
    fn in_pane(&self, pane: &Pane, insets: shellio_appkit::Insets) {
        pane.place(self, insets);
    }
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
            let on_sheet = Rc::clone(build.on_sheet);
            let sink = home::sink(
                owner,
                part,
                Rc::clone(&self.requests),
                move |ticket, to, asked| {
                    on_request(ticket, to, asked);
                },
                move |body, content| on_sheet(body, content),
            );
            let on_page = Rc::clone(build.on_page);
            let pages = home::page_reader(owner, Rc::clone(&self.pages), move |ticket, request| {
                on_page(ticket, request);
            });
            // У Home нет рабочей области: зоны тела скрыты.
            let body = Body::build(
                factory,
                Seed {
                    app: build.app,
                    theme: build.theme,
                    motion: build.motion,
                    sink,
                    pages,
                    projections: &projections,
                    settings: &self.settings,
                    zones: &ZonesProjection::default(),
                    keymap: &self.keymap,
                },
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
            let stub = self.build_stub(build, part, &focus);
            parts.push(HomeBody {
                part,
                stub,
                stubbed: false,
                body,
                view,
                adapted: None,
                active: false,
                focused: false,
                filter: None,
                filter_told: false,
                row_at: None,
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

    /// Заглушка части `part`: щелчок в неё и кнопка «Развернуть» отдают фокус части. Развернуть на
    /// Home нечего — панелей ядра у Home нет (ADR-0025), как у кнопки «Развернуть» строки вкладок.
    fn build_stub(
        &self,
        build: &HomeBuild<'_>,
        part: HomePart,
        focus: &Rc<Cell<HomePart>>,
    ) -> ExpandStub {
        let pressed = Rc::clone(focus);
        let on_focus = Rc::clone(build.on_focus);
        let stub = ExpandStub::new(build.app, build.theme, stub_card(part), move |_| {
            pressed.set(part);
            on_focus(part);
        });
        stub.set_key(self.keys.zoom.as_deref());
        stub.set_flat(part == HomePart::Navigator);
        stub.set_hidden(true);
        stub
    }

    fn build_plate(&self, build: &HomeBuild<'_>, focused: bool) -> Option<Plate> {
        let state = catalog_strip(
            build.registry,
            focused,
            self.keys.clone(),
            catalog_mode(&self.input),
        );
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
    /// Открытая строка фильтра встаёт над своим телом (`filter` — её размер), строка, которая
    /// держала ввод, получает его обратно, пока у её части фокус.
    pub fn place(
        &mut self,
        container: &Pane,
        area: Rect,
        home: &HomeFrames,
        registry: &Registry,
        visible: bool,
        filter: (f64, f64),
    ) {
        let Some(view) = self.view.as_mut() else {
            return;
        };
        let focus = view.focus.get();
        // Перестановка контейнера сбрасывает first responder окна: кто держал ввод, запоминается
        // до неё.
        let typing = view
            .parts
            .iter()
            .find(|part| part.filter_typing())
            .map(|part| part.part);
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
                part.stub.set_hidden(true);
                part.stubbed = false;
                part.row_at = None;
                continue;
            };
            // Тело меньше `min_size` скрыто под заглушкой и неактивно, как тело панели под ней.
            let stubbed = home.stub(part.part);
            let plate_rects = plate.map(|(_, frames)| PlateRects {
                frame: frames.frame,
                tab_strip: frames.tab_strip,
                body: frames.body,
            });
            part.row_at = filter_at(part.part, stubbed, plate_rects, rect, filter).map(frame);
            let shown: &dyn PlaceIn = if stubbed { &part.stub } else { &part.view };
            match (part.part, plate) {
                (HomePart::Catalog, Some((plate, frames))) => {
                    shown.in_plate(plate, frame(scene::relative(rect, frames.frame)));
                }
                (HomePart::Catalog, None) | (HomePart::Navigator, _) => {
                    shown.in_pane(container, to_insets(scene::insets(rect, area)));
                }
            }
            part.view.set_hidden(stubbed);
            part.stub.set_hidden(!stubbed);
            part.stubbed = stubbed;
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
            let active = visible && !stubbed;
            if part.active != active {
                part.active = active;
                part.body.view_mut().set_active(active);
            }
            let focused = part.part == focus;
            if part.focused != focused {
                part.focused = focused;
                part.body.view_mut().set_focused(focused);
            }
        }
        // Вид, которому фильтровать нечего, строку теряет: она закрывается, как по `Enter`.
        for part in &mut view.parts {
            let open = part.filter.as_ref().is_some_and(|row| row.open);
            if declines_row(open, Some(part.body.view().filterable())) {
                part.close_filter(false);
            }
            part.tell_filter(part.filter.as_ref().is_some_and(|row| row.open));
            let refocus = typing == Some(part.part) && part.part == view.focus.get();
            part.place_filter(view.plate.as_ref().filter(|_| view.plate_shown), refocus);
        }
        if visible && view.unfocused {
            view.unfocused = false;
            if let Some(part) = view
                .parts
                .iter()
                .find(|part| part.part == focus && !part.stubbed)
            {
                part.body.view().focus_preferred();
            }
        }
    }

    /// Действие `panel.filter` для части `part`: открывает строку фильтра хоста над её телом и
    /// ставит в неё ввод, как у панели ([`crate::layout_ui::LayoutUi::open_filter`]). `None` —
    /// тела нет, оно неактивно или плагин части фильтр не объявил; `Handled::No` — виду
    /// фильтровать нечего или он текст не принял. `on_filter` получает намерения новой строки.
    pub fn open_filter(
        &mut self,
        open: FilterOpen<'_>,
        part: HomePart,
        text: Option<&str>,
    ) -> Option<Handled> {
        let declared = PluginId::new(part.plugin())
            .ok()
            .and_then(|plugin| open.registry.get(&plugin))?
            .manifest()
            .filter;
        if !declared {
            return None;
        }
        let view = self.view.as_mut()?;
        let generation = view.owner.1;
        let plate = view.plate.as_ref().filter(|_| view.plate_shown);
        let body = view
            .parts
            .iter_mut()
            .find(|body| body.part == part && body.active)?;
        if !body.body.view().filterable() {
            return Some(Handled::No);
        }
        if let Some(text) = text {
            let intent = ViewIntent::Filter {
                text: text.to_owned(),
            };
            if body.body.view_mut().intent(&intent) == Handled::No {
                return Some(Handled::No);
            }
        }
        let row = body.filter.get_or_insert_with(|| {
            let on_filter = Rc::clone(open.on_filter);
            FilterRow {
                field: TextField::filter(open.app, open.theme, "", move |intent| {
                    on_filter(generation, part, intent);
                }),
                open: false,
            }
        });
        let held = body.body.view().filter_text();
        if let Some(text) = opening_text(text, held, &row.field.state().value) {
            row.field.set_state(filter_state(&text));
        }
        row.open = true;
        body.tell_filter(true);
        body.place_filter(plate, true);
        Some(Handled::Yes)
    }

    /// Намерение строки фильтра части `part` вида Home поколения `generation`: ввод уходит виду
    /// текстом фильтра, `Enter` закрывает строку и оставляет фильтр, `Esc` закрывает её и снимает
    /// фильтр. `true` — строка закрыта: режим части согласует вызывающий. Намерение ушедшего вида
    /// отброшено.
    pub fn filter_intent(
        &mut self,
        generation: u64,
        part: HomePart,
        intent: TextFieldIntent,
    ) -> bool {
        let Some(body) = self
            .view
            .as_mut()
            .filter(|view| view.owner.1 == generation)
            .and_then(|view| view.parts.iter_mut().find(|body| body.part == part))
        else {
            return false;
        };
        if !body.filter.as_ref().is_some_and(|row| row.open) {
            return false;
        }
        match filter_step(intent) {
            FilterStep::Text(text) => {
                if body.active {
                    body.body.view_mut().intent(&ViewIntent::Filter { text });
                }
                false
            }
            FilterStep::Close { clear } => {
                body.close_filter(clear);
                true
            }
        }
    }

    /// Часть Home, в чьей открытой строке фильтра идёт ввод, и поколение вида.
    pub fn filter_typing(&self) -> Option<(u64, HomePart)> {
        let view = self.view.as_ref()?;
        view.parts
            .iter()
            .find(|part| part.filter_typing())
            .map(|part| (view.owner.1, part.part))
    }

    /// Часть Home, чьё поле держит ввод: открытая строка фильтра или поле тела.
    pub fn typing(&self) -> Option<(u64, HomePart)> {
        let view = self.view.as_ref()?;
        view.parts
            .iter()
            .find(|part| part.filter_typing() || part.view.holds_field())
            .map(|part| (view.owner.1, part.part))
    }

    /// Режим части `part` на первом ответчике: `input` ставит ввод в предпочтительный вид её
    /// активного тела, иначе поле части — строка фильтра или поле тела — отдаёт ввод окну.
    pub fn set_input(&self, part: HomePart, input: bool) {
        let Some(body) = self.body(part) else {
            return;
        };
        if input {
            if body.active {
                body.body.view().focus_preferred();
            }
            return;
        }
        if body
            .filter
            .as_ref()
            .is_some_and(|row| row.field.resign_focus())
        {
            return;
        }
        if body.view.holds_field() {
            body.view.resign_focus();
        }
    }

    /// Ввод части после второго аккорда выхода или закрытия наложения: `in_filter` — ввод шёл в
    /// строке фильтра, он возвращается в неё, пока строка открыта над активным телом.
    pub fn resume_input(&self, part: HomePart, in_filter: bool) {
        let row = self.body(part).and_then(|body| {
            let open = body.filter.as_ref().is_some_and(|row| row.open) && body.active;
            body.filter
                .as_ref()
                .filter(|_| resumes_in_row(in_filter, open))
        });
        if row.is_some_and(|row| row.field.focus()) {
            return;
        }
        self.set_input(part, true);
    }

    /// Части Home в режиме `Input`: строка вкладок каталога берёт режим каталога. `true` — набор
    /// изменился.
    pub fn set_input_parts(&mut self, registry: &Registry, input: BTreeSet<HomePart>) -> bool {
        if self.input == input {
            return false;
        }
        self.input = input;
        self.restrip(registry);
        true
    }

    /// Тело части `part` нынешнего вида Home.
    fn body(&self, part: HomePart) -> Option<&HomeBody> {
        self.view
            .as_ref()?
            .parts
            .iter()
            .find(|body| body.part == part)
    }

    /// Контекст показа `args` телу каталога Home ([`PluginView::reopen`]): строка фильтра над ним
    /// следует за фильтром вида. `false` — вида Home или тела каталога нет.
    pub fn reopen_catalog(&mut self, args: &Value) -> bool {
        let Some(part) = self.view.as_mut().and_then(|view| {
            view.parts
                .iter_mut()
                .find(|part| part.part == HomePart::Catalog)
        }) else {
            return false;
        };
        part.body.view_mut().reopen(args);
        if let Some(row) = &part.filter {
            row.follow(part.body.view());
        }
        true
    }

    /// Фокус тела каталога Home: «Управление проектами…» на Home. `false` — вида Home или тела
    /// каталога нет.
    pub fn focus_catalog(&mut self, registry: &Registry) -> bool {
        let found = self.focus(registry, HomePart::Catalog);
        if let Some(part) = self.view.as_ref().and_then(|view| {
            view.parts
                .iter()
                .find(|part| part.part == HomePart::Catalog && !part.stubbed)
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

    /// Поколение вида Home и его часть с фокусом, если у неё есть тело. `None` — вида Home нет.
    pub fn key_part(&self) -> Option<(u64, HomePart)> {
        let view = self.view.as_ref()?;
        let focus = view.focus.get();
        view.parts
            .iter()
            .any(|part| part.part == focus)
            .then_some((view.owner.1, focus))
    }

    /// Поколение нынешнего вида Home; `None` — вида Home нет.
    pub fn generation(&self) -> Option<u64> {
        self.view.as_ref().map(|view| view.owner.1)
    }

    /// Новые клавиши кнопок строки вкладок центра.
    pub fn set_keys(&mut self, registry: &Registry, keys: ButtonKeys) {
        if self.keys != keys {
            self.keys = keys;
            self.restrip(registry);
            for part in self.view.iter().flat_map(|view| &view.parts) {
                part.stub.set_key(self.keys.zoom.as_deref());
            }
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
        let state = catalog_strip(
            registry,
            focused,
            self.keys.clone(),
            catalog_mode(&self.input),
        );
        if let Err(error) = plate.set_state(state) {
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

    /// Исход действия `name` плагина части `part` Home, вызванного клавишей, и воркспейс Home:
    /// тот же разбор, что у тела панели ([`bodies::view_key`]). Тела нет или оно неактивно (окно
    /// скрыто, часть под заглушкой) — [`KeyRefusal::NoBody`].
    pub fn key_request(
        &self,
        part: HomePart,
        name: &str,
        args: Option<Value>,
    ) -> Result<(WorkspaceId, KeyOutcome), KeyRefusal> {
        let view = self.view.as_ref().ok_or(KeyRefusal::NoBody)?;
        let body = view
            .parts
            .iter()
            .find(|body| body.part == part && body.active)
            .ok_or(KeyRefusal::NoBody)?;
        bodies::view_key(body.body.view(), name, args).map(|outcome| (view.owner.0, outcome))
    }

    /// Узлы `ui.inspect` вида Home под `parent` с ключами сверки по прототипу (`groupHtml`):
    /// колонка навигатора `home.navigator` — `zone.left.part.1` с производным телом
    /// `home.navigator.column`; каталог — производный контейнер зоны `home.zone.center`, плитка
    /// `home.catalog.part` (`zone.center.part.1` со строкой вкладок) и контейнер тела
    /// `home.catalog`. Тела — `home.<часть>.body…` с ключами от ключа тела части. Под заглушкой
    /// контейнер тела скрыт: его место — производные узлы с кадром заглушки, а сама она —
    /// `home.<часть>.stub` с ключами `<ключ тела>.stub…`, как у заглушки части рабочей области.
    pub fn inspect(&self, parent: &str) -> Vec<InspectNode> {
        let Some(view) = self.view.as_ref() else {
            return Vec::new();
        };
        let mut nodes = Vec::new();
        for part in &view.parts {
            if part.view.is_hidden() && !part.stubbed {
                continue;
            }
            let id = format!("home.{}", part.part.name());
            match part.part {
                HomePart::Navigator if part.stubbed => {
                    let ck = format!("{NAVIGATOR_CK}.body");
                    let list = part.stub.inspect(&format!("{id}.stub"), None);
                    let Some(root) = list.first() else {
                        continue;
                    };
                    let mut column =
                        derived(root, id.clone(), COLUMN_PART, NAVIGATOR_CK.into(), None);
                    column.parent = Some(parent.to_owned());
                    let mut body =
                        derived(root, format!("{id}.column"), "ColumnBody", ck.clone(), None);
                    body.parent = Some(id.clone());
                    let under = body.id.clone();
                    nodes.push(column);
                    nodes.push(body);
                    nodes.extend(stub_nodes(list, &under, &ck));
                }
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
                    if part.stubbed {
                        let list = part.stub.inspect(&format!("{id}.stub"), None);
                        if let Some(root) = list.first() {
                            let mut body = derived(root, id.clone(), "PartBody", ck.clone(), None);
                            body.parent = Some(holder);
                            nodes.push(body);
                            nodes.extend(stub_nodes(list, &id, &ck));
                        }
                        continue;
                    }
                    nodes.push(part.view.inspect(&id, Some(&holder)).with_ck(ck.clone()));
                    nodes.extend(body_nodes(&id, part.body.view(), &ck, None));
                }
            }
        }
        // Строка фильтра стоит в плитке каталога или в контейнере колонки навигатора.
        for part in &view.parts {
            let Some(row) = &part.filter else {
                continue;
            };
            let name = part.part.name();
            let parent = match part.part {
                HomePart::Catalog if view.plate_shown => format!("home.{name}.part"),
                HomePart::Catalog | HomePart::Navigator => format!("home.{name}"),
            };
            let id = format!("home.{name}.filter");
            let list = row.field.inspect(&id, Some(&parent));
            nodes.extend(filter_nodes(
                list,
                &id,
                &parent,
                place_ck(part.part),
                row.open,
            ));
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
            part.stub.set_hidden(true);
            part.body.close();
        }
        // Контейнеры тел уже освобождены: плитка уходит последней.
        if let Some(plate) = view.plate {
            plate.set_hidden(true);
        }
    }

    /// Где тело Home `sheet` — владелец sheet окна. Вид Home живёт, пока окно на Home, поэтому
    /// припаркованного тела у Home нет: вид того же поколения с этой частью — `Shown`.
    pub fn sheet_holder(&self, sheet: HomeSheet) -> Holder {
        let live = self.view.as_ref().is_some_and(|view| {
            view.owner == sheet.owner && view.parts.iter().any(|part| part.part == sheet.part)
        });
        if live { Holder::Shown } else { Holder::Gone }
    }

    /// Исход sheet окна телу Home `sheet`, если оно живо. `false` — тела этого вида нет: поздний
    /// исход отброшен.
    pub fn sheet_event(&mut self, sheet: HomeSheet, event: SheetEvent) -> bool {
        let part = self
            .view
            .as_mut()
            .filter(|view| view.owner == sheet.owner)
            .and_then(|view| view.parts.iter_mut().find(|part| part.part == sheet.part));
        let Some(part) = part else {
            shellio_appkit::late_callback(bodies::LATE_DONE);
            return false;
        };
        part.body.view_mut().sheet(event);
        true
    }

    /// Обратный вызов исхода запроса `ticket`, если тело Home его ещё ждёт.
    pub fn take_done(&self, ticket: HomeRequest) -> Option<Done> {
        bodies::settle_request(&self.requests, ticket)
    }

    /// Обратный вызов исхода чтения страницы `ticket`, если вид Home его ещё ждёт.
    pub fn take_page(&self, ticket: HomeTicket) -> Option<PageDone> {
        bodies::settle_page(&self.pages, ticket)
    }

    /// Новый снимок службы настроек: тела Home получают другой снимок (версию или значения) один раз.
    pub fn set_settings(&mut self, settings: SettingsProjection) {
        if self.settings == settings {
            return;
        }
        self.settings = settings;
        for part in self.view.iter_mut().flat_map(|view| &mut view.parts) {
            part.body.view_mut().settings(&settings);
        }
    }

    /// Новые строки редактора клавиш: тела Home получают другие строки или версию снимка один раз.
    /// `true` — тела Home получили новые строки.
    pub fn set_keymap(&mut self, keymap: &Rc<KeymapProjection>) -> bool {
        if self.keymap == *keymap {
            return false;
        }
        self.keymap = Rc::clone(keymap);
        let mut woken = false;
        for part in self.view.iter_mut().flat_map(|view| &mut view.parts) {
            part.body.view_mut().keymap(keymap);
            woken = true;
        }
        woken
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
            part.stub.set_theme(theme);
            part.body.view_mut().set_theme(theme);
            part.body.view_mut().set_motion(motion);
            if let Some(row) = &part.filter {
                row.field.set_theme(theme);
            }
        }
    }
}

/// Узлы заглушки части под производным телом `under` с ключами от ключа тела `ck`: корень —
/// `<ck>.stub`, подпись и кнопка — `<ck>.stub.label`, `<ck>.stub.expand`.
fn stub_nodes(list: Vec<InspectNode>, under: &str, ck: &str) -> Vec<InspectNode> {
    let Some(id) = list.first().map(|root| root.id.clone()) else {
        return Vec::new();
    };
    let base = format!("{ck}.stub");
    list.into_iter()
        .map(|mut node| {
            if node.id == id {
                node.parent = Some(under.to_owned());
            }
            node.ck = node
                .facts
                .visible
                .then(|| stub_ck(&base, &node.id[id.len()..]))
                .flatten();
            node
        })
        .collect()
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
        let state = catalog_strip(&registry, true, keys.clone(), KeyMode::Navigation);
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
        assert_eq!(state.mode, KeyMode::Navigation);
        assert!(!catalog_strip(&registry, false, keys.clone(), KeyMode::Navigation).focused);
        let input = catalog_strip(&registry, true, keys, KeyMode::Input);
        assert_eq!(input.mode, KeyMode::Input);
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

    /// Заглушка части Home встаёт под производное тело и получает ключи заглушки от ключа тела;
    /// скрытый узел ключа не несёт.
    #[test]
    fn stub_nodes_hang_under_the_body_with_stub_keys() {
        let mut hidden = node(
            "home.catalog.stub.expand.label",
            Some("home.catalog.stub.expand"),
        );
        hidden.facts.visible = false;
        let list = vec![
            node("home.catalog.stub", None),
            node("home.catalog.stub.label", Some("home.catalog.stub")),
            node("home.catalog.stub.expand", Some("home.catalog.stub")),
            hidden,
        ];
        let nodes = stub_nodes(list, "home.catalog", "zone.center.part.1.body");
        let got: Vec<_> = nodes
            .iter()
            .map(|node| (node.id.as_str(), node.parent.as_deref(), node.ck.as_deref()))
            .collect();
        assert_eq!(
            got,
            [
                (
                    "home.catalog.stub",
                    Some("home.catalog"),
                    Some("zone.center.part.1.body.stub")
                ),
                (
                    "home.catalog.stub.label",
                    Some("home.catalog.stub"),
                    Some("zone.center.part.1.body.stub.label")
                ),
                (
                    "home.catalog.stub.expand",
                    Some("home.catalog.stub"),
                    Some("zone.center.part.1.body.stub.expand")
                ),
                (
                    "home.catalog.stub.expand.label",
                    Some("home.catalog.stub.expand"),
                    None
                ),
            ]
        );
    }

    /// Строка фильтра каталога Home стоит в плитке у правого верхнего угла, как у части центра
    /// рабочей области, навигатора — во всю ширину колонки; под заглушкой и без плитки её нет.
    #[test]
    fn home_filter_row_stands_where_the_row_of_a_panel_would() {
        let size = (205.0, 26.0);
        let plate = PlateRects {
            frame: Rect {
                x: 240.0,
                y: 40.0,
                width: 940.0,
                height: 654.0,
            },
            tab_strip: Rect {
                x: 240.0,
                y: 40.0,
                width: 940.0,
                height: 30.0,
            },
            body: Rect {
                x: 240.0,
                y: 70.0,
                width: 940.0,
                height: 624.0,
            },
        };
        let catalog = filter_at(HomePart::Catalog, false, Some(plate), plate.body, size);
        let inner = scene::plate_inner(plate.tab_strip, plate.body);
        let panel = scene::filter_rect(
            Host::Part(PartKey {
                zone: Zone::Center,
                index: 0,
            }),
            inner,
            size,
        );
        assert_eq!(catalog, Some(scene::relative(panel, plate.frame)));
        assert_eq!(
            filter_at(HomePart::Catalog, false, None, plate.body, size),
            None
        );
        assert_eq!(
            filter_at(HomePart::Catalog, true, Some(plate), plate.body, size),
            None
        );
        let column = Rect {
            x: 0.0,
            y: 40.0,
            width: 240.0,
            height: 654.0,
        };
        assert_eq!(
            filter_at(HomePart::Navigator, false, None, column, size),
            Some(column_filter_frame(column, size))
        );
        assert_eq!(
            filter_at(HomePart::Navigator, true, None, column, size),
            None
        );
    }

    /// Узлы строки фильтра части Home встают под место части и получают ключи
    /// `<ключ места>.filter…`, пока строка открыта; скрытый узел и закрытая строка ключа не несут.
    #[test]
    fn filter_nodes_take_the_key_of_the_place_while_open() {
        let mut hidden = node("home.catalog.filter.clear", Some("home.catalog.filter"));
        hidden.facts.visible = false;
        let list = || {
            vec![
                node("home.catalog.filter", None),
                node("home.catalog.filter.field", Some("home.catalog.filter")),
                hidden.clone(),
            ]
        };
        let nodes = filter_nodes(
            list(),
            "home.catalog.filter",
            "home.catalog.part",
            place_ck(HomePart::Catalog),
            true,
        );
        let got: Vec<_> = nodes
            .iter()
            .map(|node| (node.id.as_str(), node.parent.as_deref(), node.ck.as_deref()))
            .collect();
        assert_eq!(
            got,
            [
                (
                    "home.catalog.filter",
                    Some("home.catalog.part"),
                    Some("zone.center.part.1.filter")
                ),
                (
                    "home.catalog.filter.field",
                    Some("home.catalog.filter"),
                    Some("zone.center.part.1.filter.field")
                ),
                (
                    "home.catalog.filter.clear",
                    Some("home.catalog.filter"),
                    None
                ),
            ]
        );
        let closed = filter_nodes(
            list(),
            "home.catalog.filter",
            "home.catalog.part",
            place_ck(HomePart::Catalog),
            false,
        );
        assert!(closed.iter().all(|node| node.ck.is_none()));
        assert_eq!(place_ck(HomePart::Navigator), "zone.left.part.1");
    }

    /// Строка вкладок каталога берёт режим `Input`, только пока в нём каталог.
    #[test]
    fn catalog_strip_takes_the_mode_of_the_catalog_only() {
        let mut input = BTreeSet::new();
        assert_eq!(catalog_mode(&input), KeyMode::Navigation);
        input.insert(HomePart::Navigator);
        assert_eq!(catalog_mode(&input), KeyMode::Navigation);
        input.insert(HomePart::Catalog);
        assert_eq!(catalog_mode(&input), KeyMode::Input);
    }

    /// Заглушка части Home — подпись с названием части и кнопка «Развернуть» без причины статуса.
    #[test]
    fn stub_card_names_the_part_and_keeps_the_button() {
        for part in HomePart::ALL {
            let card = stub_card(part);
            assert_eq!(card.title, part.title());
            assert!(card.expandable && card.status.is_none(), "{part:?}");
        }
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
