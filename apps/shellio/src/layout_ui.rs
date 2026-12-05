//! Адаптер раскладки обычного окна на главном потоке (ADR-0009, «AppKit-адаптер»): зеркало и
//! размер окна → сцена [`shellio::scene`] → разница → операции над компонентами `shellio-appkit`.
//!
//! Корень — горизонтальный [`SplitView`]: колонка навигатора, плитка левой зоны, столбец центра,
//! правая зона. Столбец центра — вертикальный сплит, центр над нижней зоной. Части каждой зоны —
//! сплит вдоль её оси, в элементе части стоит [`Plate`]. Контейнер панели [`PanelView`] создаётся
//! один раз на `PanelId`: смена вкладки его прячет и показывает, перенос и `zoom` переставляют
//! родителя, уход окна к другой рабочей области паркует его скрытым в корне раскладки. Внутри
//! контейнера фабрика плагина строит тело один раз, пока панель в `ready` (ADR-0008); что тело
//! получает по сцене, решает [`shellio::bodies`]. Развёрнутая панель лежит на отдельной плитке
//! поверх корня, деления под ней не меняются. Перетаскиваемая вкладка подсвечивает цель на её
//! плитке, отпускание — одна команда переноса. На месте тела меньше `min_size` панели и на месте
//! тела панели не в `ready` стоит заглушка [`ExpandStub`]: одна на место тела, контейнер панели под
//! ней скрыт и жив.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use serde_json::Value;
use shellio::bodies::{
    self, Bodies, Build, Holder, KeyOutcome, KeyRefusal, PageTicket, SharedPages, SharedRequests,
    SheetBody, Shell, Ticket,
};
use shellio::empty_workbench;
use shellio::home::{HomePart, HomeRequest, HomeSheet, HomeTicket, KeyTarget};
use shellio::key_router::PanelFocus;
use shellio::plugins::{self, Factories};
use shellio::scene::{
    self, Bench, Host, MenuRow, Op, PanelMenuItem, PartKey, PlateRef, PlateSlot, Scene, SplitId,
    SplitPlan,
};
use shellio_appkit::{
    App, ButtonKeys, EmptyCard, EmptyNote, EmptyPlate, ExpandStub, FILTER_PLACEHOLDER,
    FilterGround, Frame, GripColors, Insets, MainWindow, Menu, MenuEntry, MenuIntent, MenuItem,
    Pane, PanelView, Plate, Presentation, SheetContent, SplitDirection, SplitDrag, SplitSlot,
    SplitSpec, SplitView, StubCard, StubIntent, Tab, TabDrag, TabIntent, TabStatus, TabStripState,
    TextField, TextFieldIntent, TextFieldState, ZoneSide, filter_size,
};
use shellio_control::{
    ComponentState, ComponentView, HomePartView, HomeReceiver, ModeReceiver, PanelNodeView,
    PartNodeView,
};
use shellio_core::{
    CausesView, Command, PanelId, PluginId, Revision, State, WorkspaceId, layout_metrics,
};
use shellio_layout::{Point, Rect, Viewport, Zone, ZoneMap};
use shellio_plugin_api::{
    KeymapProjection, PageRequest, Projections, Registry, SettingsProjection,
};
use shellio_plugin_view::{
    Body, Done, Handled, PageDone, PanelRequest, PluginView, Seed, SheetEvent, ViewIntent,
};
use shellio_theme::{AppTheme, KeyMode, Motion};

use crate::home_ui::{
    FilterOpen, HomeBuild, HomeHost, OnHomeFilter, OnHomeFocus, OnHomePage, OnHomeRequest,
    OnHomeSheet,
};
use crate::window_ui;

/// Id узлов `ui.inspect` раскладки.
const ROOT_ID: &str = "layout";
const ROOT_SPLIT_ID: &str = "layout.split.root";
const COLUMN_SPLIT_ID: &str = "layout.split.column";
const NAVIGATOR_ID: &str = "layout.navigator";
const ZOOM_ID: &str = "layout.zoom";
const NOTE_ID: &str = "layout.note";
/// Плитка пустой рабочей области на месте центра.
const EMPTY_ID: &str = "layout.empty";
const PICKER_ID: &str = "layout.picker";
/// Заголовок меню выбора для новой части (ADR-0031).
const PICKER_TITLE: &str = "Открыть в новой части";

/// Действие в раскладке, которое становится командой ядра.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanelAction {
    /// Щелчок по вкладке — `panel.select`.
    Select(PanelId),
    /// Кнопка закрытия вкладки — `panel.close`.
    Close(PanelId),
    /// Пункт меню «…» плитки — перенос её активной вкладки или закрытие.
    Menu(PlateRef, PanelMenuItem),
    /// Вкладку тянут: подсветка цели под точкой содержимого окна.
    Drag { panel: PanelId, point: Point },
    /// Вкладку отпустили: перенос в цель под точкой или отмена.
    Drop { panel: PanelId, point: Point },
    /// Щелчок в тело панели — `panel.focus`.
    Focus(PanelId),
    /// «Разделить» плитки — `layout.split` её активной вкладки.
    Split(PlateRef),
    /// «Развернуть панель» или «Вернуть раскладку» плитки — `layout.zoom`.
    Zoom(PlateRef),
    /// Пункт выбора «Открыть в новой части» — `layout.split` панели с `open`.
    Open {
        panel: PanelId,
        plugin: &'static str,
    },
    /// Кнопка заглушки «Развернуть» на месте тела — `layout.zoom` её панели.
    Expand(Host),
    /// Щелчок в тело заглушки мимо кнопки — `panel.focus` её панели.
    StubPress(Host),
    /// Кнопка пустой рабочей области по номеру с нуля ([`empty_workbench::Choice`]).
    Empty(usize),
}

/// Запрос тела панели хосту: номер запроса, по которому вернётся исход, и сам запрос.
type OnRequest = Rc<dyn Fn(Ticket, PanelRequest)>;
type OnPage = Rc<dyn Fn(PageTicket, PageRequest)>;
/// Sheet окна, который открывает тело: тело-владелец и состав.
type OnSheet = Rc<dyn Fn(SheetBody, SheetContent)>;

/// Связи тел панелей с окном: запросы, чтения страниц и sheet окна. Все вызываются на главном
/// потоке изнутри AppKit и вызовов тел и не должны синхронно трогать раскладку.
pub struct BodyLinks {
    pub request: OnRequest,
    pub page: OnPage,
    pub sheet: OnSheet,
    /// Запросы и чтения тел вида Home.
    pub home_request: OnHomeRequest,
    pub home_page: OnHomePage,
    /// Щелчок в тело или по вкладке части Home.
    pub home_focus: OnHomeFocus,
    /// Sheet окна, который открывает тело Home.
    pub home_sheet: OnHomeSheet,
    /// Намерения строки фильтра части Home.
    pub home_filter: OnHomeFilter,
}

/// Намерение строки фильтра панели: ввод, `Enter` или `Esc`.
type OnFilter = Rc<dyn Fn(PanelId, TextFieldIntent)>;

/// Строка фильтра хоста над телом панели (ADR-0008, «Уточнено в P1.6 (планирование)»). Поле
/// создаётся при первом открытии и живёт, пока жив контейнер панели: закрытая строка помнит текст.
pub(crate) struct FilterRow {
    pub(crate) field: TextField,
    /// Строка открыта; показана она, пока показано тело её панели.
    pub(crate) open: bool,
}

impl FilterRow {
    /// Текст строки за фильтром вида, который вид сменил сам: контекст показа
    /// ([`PluginView::reopen`]) задаёт фильтр не через строку.
    pub(crate) fn follow(&self, view: &dyn PluginView) {
        if let Some(text) = view.filter_text()
            && text != self.field.state().value
        {
            self.field.set_state(filter_state(&text));
        }
    }
}

/// Контекст показа тела панели плагина `plugin` в воркспейсе `workspace`.
struct Reopen {
    plugin: PluginId,
    workspace: WorkspaceId,
    args: Value,
}

/// Шаг открытой строки фильтра по намерению её поля.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FilterStep {
    /// Ввод: текст фильтра уходит виду, строка остаётся.
    Text(String),
    /// Строка закрывается; `clear` — фильтр снят.
    Close { clear: bool },
}

/// Второй аккорд выхода возвращает ввод в строку фильтра, только если перед первым он шёл в ней и
/// строка всё ещё открыта: ввод из поля тела в открытую строку не уходит.
pub(crate) fn resumes_in_row(in_filter: bool, row_open: bool) -> bool {
    in_filter && row_open
}

/// Получатель клавиш части `part` вида Home поколения `view`.
pub fn home_receiver(view: u64, part: HomePart) -> ModeReceiver {
    ModeReceiver::Home(HomeReceiver {
        part: match part {
            HomePart::Navigator => HomePartView::Navigator,
            HomePart::Catalog => HomePartView::Catalog,
        },
        view,
    })
}

/// Часть Home по части получателя клавиш.
fn home_part(part: HomePartView) -> HomePart {
    match part {
        HomePartView::Navigator => HomePart::Navigator,
        HomePartView::Catalog => HomePart::Catalog,
    }
}

/// `Enter` закрывает строку и оставляет фильтр, `Esc` закрывает её и снимает фильтр.
pub(crate) fn filter_step(intent: TextFieldIntent) -> FilterStep {
    match intent {
        TextFieldIntent::Changed(text) => FilterStep::Text(text),
        TextFieldIntent::Submitted(_) => FilterStep::Close { clear: false },
        TextFieldIntent::Cancelled => FilterStep::Close { clear: true },
    }
}

/// Текст, который получает строка фильтра при открытии. `explicit` — текст действия: он встаёт в
/// строку всегда. Без него строку поправляет текст фильтра вида `view`, если он разошёлся с её
/// текстом `current`: фильтр снимает плашка тела, а фильтр, общий для нескольких панелей, меняет
/// другая панель. `None` — строка открывается с прежним текстом.
pub(crate) fn opening_text(
    explicit: Option<&str>,
    view: Option<String>,
    current: &str,
) -> Option<String> {
    match explicit {
        Some(text) => Some(text.to_owned()),
        None => view.filter(|text| text != current),
    }
}

/// Кадр строки фильтра колонки навигатора в точках контейнера её панели: контейнер занимает тело
/// `body`, плитки у колонки нет.
pub(crate) fn column_filter_frame(body: Rect, size: (f64, f64)) -> Rect {
    scene::relative(scene::filter_rect(Host::Navigator, body, size), body)
}

/// Открытую строку фильтра закрывает её вид, которому фильтровать нечего (`filterable` вида;
/// `None` — тела нет, строку уберёт сцена).
pub(crate) fn declines_row(open: bool, filterable: Option<bool>) -> bool {
    open && filterable == Some(false)
}

/// Место строки фильтра: плитка части или контейнер панели колонки навигатора.
enum FilterPlace<'a> {
    Plate(&'a Plate),
    Column(&'a PanelView),
}

impl FilterPlace<'_> {
    /// Основание строки на этом месте: от него её заливка.
    const fn ground(&self) -> FilterGround {
        match self {
            FilterPlace::Plate(_) => FilterGround::Plate,
            FilterPlace::Column(_) => FilterGround::Column,
        }
    }
}

pub(crate) fn filter_state(text: &str) -> TextFieldState {
    TextFieldState {
        value: text.to_owned(),
        placeholder: FILTER_PLACEHOLDER.to_owned(),
        editable: true,
    }
}

/// Клавиши кнопок строки вкладок из действующей таблицы keymap: деление по оси зоны и разворот.
/// У кнопки меню «…» действия keymap нет, её подсказка остаётся «Клавиша не назначена».
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StripKeys {
    /// `layout.split` с осью `row`: центр и нижняя зона.
    pub row: Option<String>,
    /// `layout.split` с осью `stack`: левая и правая зоны.
    pub stack: Option<String>,
    /// `layout.zoom`.
    pub zoom: Option<String>,
}

impl StripKeys {
    /// Клавиши кнопок строки вкладок зоны `zone`.
    fn of(&self, zone: Zone) -> ButtonKeys {
        let split = match zone {
            Zone::Left | Zone::Right => &self.stack,
            Zone::Center | Zone::Bottom => &self.row,
        };
        ButtonKeys {
            split: split.clone(),
            zoom: self.zoom.clone(),
            menu: None,
        }
    }
}

/// Раскладка обычного окна.
pub struct LayoutUi {
    // Порядок полей — порядок освобождения: сначала заглушки, тела, контейнеры панелей и плитки,
    // затем сплиты и контейнер.
    /// Строки фильтра по панелям: стоят в плитках над телами.
    filters: BTreeMap<PanelId, FilterRow>,
    /// Заглушки по месту тела: создаются при первой нужде и переиспользуются.
    stubs: BTreeMap<Host, ExpandStub>,
    /// Тела вида Home: стоят над областью зон, пока окно на Home.
    home: HomeHost,
    /// Тела плагинов в контейнерах панелей.
    bodies: Bodies,
    /// Контейнеры панелей: показанной рабочей области и припаркованные.
    views: BTreeMap<PanelId, PanelView>,
    plates: BTreeMap<PartKey, Plate>,
    zoom: Option<Plate>,
    note: EmptyNote,
    /// Плитка пустой рабочей области: вне колонки навигатора панелей нет.
    empty: EmptyPlate,
    /// Выбор «Открыть в новой части»: одно меню на окно, открывается у кнопки «Разделить».
    /// `None` — меню не построено: отказ `split_needs_panel` идёт в строку статуса.
    picker: Option<Menu>,
    /// Панель, которую делит открытый выбор.
    picker_panel: Rc<Cell<Option<PanelId>>>,
    /// Плитка с подсветкой цели и перетаскиваемая панель.
    drop_at: Cell<Option<PartKey>>,
    dragging: Cell<Option<PanelId>>,
    zones: ZoneMap<SplitView>,
    column: SplitView,
    root: SplitView,
    container: Pane,
    scene: Option<Scene>,
    theme: AppTheme,
    motion: Motion,
    on_panel: Rc<dyn Fn(PanelAction)>,
    links: BodyLinks,
    on_filter: OnFilter,
    /// Реестр плагинов процесса: `min_size` панелей сцены, модели и значки плагинов.
    registry: Arc<Registry>,
    /// Контекст показа, который ждёт тело панели плагина: [`LayoutUi::reopen`].
    reopen: Option<Reopen>,
    /// Фабрики тел по plugin id; `None` — список регистраций неверен, тела не строятся.
    factories: Option<Factories>,
    /// Окно было видимо при последней доставке.
    visible: bool,
    /// Панели в режиме `Input`: тон плитки с фокусом и линия под её вкладкой берут цвет режима.
    input: BTreeSet<PanelId>,
    /// Клавиши кнопок строк вкладок из действующей таблицы keymap.
    keys: StripKeys,
}

impl LayoutUi {
    /// Пустая раскладка в содержимом окна `window`. `on_drag` получает конец перетаскивания
    /// разделителя, `on_panel` — щелчки по вкладкам и телам панелей, `links` — запросы, чтения и
    /// sheet тел плагинов, `on_filter` — намерения строки фильтра панели; все вызываются на главном
    /// потоке изнутри AppKit и не должны синхронно трогать раскладку.
    pub fn new(
        app: &App,
        window: &MainWindow,
        on_drag: impl Fn(SplitId, SplitDrag) + 'static,
        on_panel: impl Fn(PanelAction) + 'static,
        links: BodyLinks,
        on_filter: impl Fn(PanelId, TextFieldIntent) + 'static,
    ) -> LayoutUi {
        let selection = window.selection();
        let theme = selection.theme();
        let on_drag: Rc<dyn Fn(SplitId, SplitDrag)> = Rc::new(on_drag);
        let split = |id: SplitId, direction: SplitDirection| {
            let on_drag = Rc::clone(&on_drag);
            SplitView::new(app, direction, move |drag| on_drag(id, drag))
        };
        let container = Pane::new(app);
        let root = split(SplitId::Root, SplitDirection::Columns);
        let column = split(SplitId::Column, SplitDirection::Rows);
        let zones = ZoneMap {
            left: split(SplitId::Zone(Zone::Left), SplitDirection::Rows),
            right: split(SplitId::Zone(Zone::Right), SplitDirection::Rows),
            center: split(SplitId::Zone(Zone::Center), SplitDirection::Columns),
            bottom: split(SplitId::Zone(Zone::Bottom), SplitDirection::Columns),
        };
        let note = EmptyNote::new(app, &theme, scene::NO_WORKBENCH);
        let (width, height) = window.content_size();
        // Без верного списка плагинов владелец не запустится и скажет причину сам: окну до его
        // отказа хватает пустого реестра без фабрик.
        let registry = plugins::shared_registry().unwrap_or_default();
        let factories = plugins::factories(&registry).ok();
        let empty = Scene::of(
            &State::default(),
            &registry,
            scene::viewport_of(width, height),
            layout_metrics(),
        );
        window.place(&container, frame(empty.area));
        container.place(&root, Insets::ZERO);
        root.apply(&spec(&empty.splits().root));
        root.with_pane(2, |pane| pane.place(&column, Insets::ZERO));
        column.apply(&spec(&empty.splits().column));
        root.with_pane(1, |pane| pane.place(&zones.left, Insets::ZERO));
        root.with_pane(3, |pane| pane.place(&zones.right, Insets::ZERO));
        column.with_pane(0, |pane| pane.place(&zones.center, Insets::ZERO));
        column.with_pane(1, |pane| pane.place(&zones.bottom, Insets::ZERO));
        container.place(&note, Insets::ZERO);
        let on_panel: Rc<dyn Fn(PanelAction)> = Rc::new(on_panel);
        let empty = {
            let on_panel = Rc::clone(&on_panel);
            EmptyPlate::new(app, &theme, empty_workbench::card(None), move |index| {
                on_panel(PanelAction::Empty(index));
            })
        };
        container.place(empty.surface(), Insets::ZERO);
        empty.set_hidden(true);
        let picker_panel = Rc::new(Cell::new(None));
        let picker = picker_menu(
            app,
            &registry,
            Rc::clone(&on_panel),
            Rc::clone(&picker_panel),
        );
        LayoutUi {
            filters: BTreeMap::new(),
            stubs: BTreeMap::new(),
            home: HomeHost::default(),
            bodies: Bodies::default(),
            views: BTreeMap::new(),
            plates: BTreeMap::new(),
            zoom: None,
            note,
            empty,
            picker,
            picker_panel,
            drop_at: Cell::new(None),
            dragging: Cell::new(None),
            zones,
            column,
            root,
            container,
            scene: None,
            theme,
            motion: selection.motion,
            on_panel,
            links,
            on_filter: Rc::new(on_filter),
            registry,
            reopen: None,
            factories,
            visible: false,
            input: BTreeSet::new(),
            keys: StripKeys::default(),
        }
    }

    /// Где тело `body` — владелец sheet окна — по последней сцене.
    pub fn sheet_holder(&self, body: SheetBody) -> Holder {
        self.bodies.holder(body)
    }

    /// Исход sheet окна телу `body`, если оно живо.
    pub fn sheet_event(&mut self, body: SheetBody, event: SheetEvent) -> bool {
        self.bodies.sheet(body, event)
    }

    /// Где тело Home `sheet` — владелец sheet окна: вид Home закрыт — `Gone`.
    pub fn home_sheet_holder(&self, sheet: HomeSheet) -> Holder {
        self.home.sheet_holder(sheet)
    }

    /// Исход sheet окна телу Home `sheet`, если оно живо.
    pub fn home_sheet_event(&mut self, sheet: HomeSheet, event: SheetEvent) -> bool {
        self.home.sheet_event(sheet, event)
    }

    /// Обратный вызов исхода запроса `ticket`, если тело его ещё ждёт.
    pub fn take_done(&self, ticket: Ticket) -> Option<Done> {
        bodies::settle_request(&self.bodies.requests(), ticket)
    }

    /// Обратный вызов исхода чтения страницы `ticket`, если тело его ещё ждёт.
    pub fn take_page(&self, ticket: PageTicket) -> Option<PageDone> {
        bodies::settle_page(&self.bodies.pages(), ticket)
    }

    /// Обратный вызов исхода запроса тела Home `ticket`, если оно его ещё ждёт.
    pub fn take_home_done(&self, ticket: HomeRequest) -> Option<Done> {
        self.home.take_done(ticket)
    }

    /// Обратный вызов исхода чтения страницы видом Home, если он его ещё ждёт.
    pub fn take_home_page(&self, ticket: HomeTicket) -> Option<PageDone> {
        self.home.take_page(ticket)
    }

    /// Сколько тел построено в контейнере каждой панели: живые и припаркованные контейнеры.
    pub fn bodies_built(&self) -> Vec<(PanelId, u64)> {
        self.bodies.built()
    }

    /// Открывает выбор «Открыть в новой части» у кнопки «Разделить» плитки панели `panel`: пункты
    /// и их доступность — по состоянию `state` на момент открытия. `false` — панель не стоит в
    /// плитке: выбор не открыт.
    pub fn open_picker(&self, state: &State, panel: PanelId) -> bool {
        let (Some(plate), Some(picker)) = (self.plate_of(panel), &self.picker) else {
            return false;
        };
        let items = scene::picker_items(state, &self.registry, Some(panel));
        if let Err(error) = picker.set_entries(picker_entries(&items)) {
            shellio::owner::say_err(format_args!(
                "shellio: выбор новой части не обновлён: {error}"
            ));
        }
        self.picker_panel.set(Some(panel));
        plate.pop_up_choice(picker);
        true
    }

    /// Закрывает немодальные поповеры раскладки: выбор «Открыть в новой части» и меню «…» плиток.
    pub fn close_popovers(&self) {
        if let Some(picker) = &self.picker {
            picker.close();
        }
        self.picker_panel.set(None);
        for plate in self.plates.values() {
            plate.strip().menu().menu().close();
        }
        if let Some(zoom) = &self.zoom {
            zoom.strip().menu().menu().close();
        }
    }

    /// Плитка, в которой стоит вид панели `panel`.
    fn plate_of(&self, panel: PanelId) -> Option<&Plate> {
        let bench = self.scene.as_ref()?.bench.as_ref()?;
        match bench.views.get(&panel)?.host {
            Host::Part(key) => self.plates.get(&key),
            Host::Zoom => self.zoom.as_ref(),
            Host::Navigator => None,
        }
    }

    /// Плитка, у которой открыт или был открыт выбор новой части.
    fn picker_plate(&self) -> Option<&Plate> {
        self.picker_panel
            .get()
            .and_then(|panel| self.plate_of(panel))
    }

    /// Намерение виду панели с фокусом. `None` — действовать не на что: рабочая область не
    /// открыта, вид панели не показан или её плагин признак намерения не объявил.
    pub fn intent(&mut self, intent: &ViewIntent) -> Option<Handled> {
        let scene = self.scene.as_ref()?;
        if scene.home.is_some() {
            return self.home.intent(&self.registry, intent);
        }
        let panel = scene::intent_target(scene, &self.registry, intent)?;
        self.bodies.intent(panel, intent)
    }

    /// Контекст показа `args` телу панели плагина `plugin` в воркспейсе `workspace`
    /// ([`PluginView::reopen`]): построенное тело показанной рабочей области получает его на
    /// ближайшем `render`, ещё не построенное — когда построится. Новый контекст заменяет
    /// прежний; показ другого воркспейса его снимает.
    pub fn reopen(&mut self, plugin: PluginId, workspace: WorkspaceId, args: Value) {
        self.reopen = Some(Reopen {
            plugin,
            workspace,
            args,
        });
    }

    /// Снимает контекст показа панели плагина `plugin`: её открытие отклонено.
    pub fn drop_reopen(&mut self, plugin: &str) {
        if self
            .reopen
            .as_ref()
            .is_some_and(|reopen| reopen.plugin.as_str() == plugin)
        {
            self.reopen = None;
        }
    }

    /// Отдаёт ждущий контекст показа телу его панели в показанной рабочей области `bench`
    /// состояния `state`; строка фильтра панели следует за фильтром вида.
    fn deliver_reopen(&mut self, state: &State, bench: Option<&Bench>) {
        let Some(reopen) = &self.reopen else {
            return;
        };
        let Some(bench) = bench else {
            return;
        };
        if state.workbench_workspace(bench.workbench) != Some(reopen.workspace) {
            self.reopen = None;
            return;
        }
        let panel = bench.views.keys().copied().find(|panel| {
            state
                .panels
                .get(panel)
                .is_some_and(|record| record.plugin == reopen.plugin)
        });
        let Some(panel) = panel else {
            return;
        };
        if !self.bodies.reopen(panel, &reopen.args) {
            return;
        }
        self.reopen = None;
        if let (Some(row), Some(view)) = (self.filters.get(&panel), self.bodies.view(panel)) {
            row.follow(view);
        }
    }

    /// Фокус тела каталога Home: «Управление проектами…» на Home. `false` — окно не на Home.
    pub fn focus_home_catalog(&mut self) -> bool {
        self.scene
            .as_ref()
            .is_some_and(|scene| scene.home.is_some())
            && self.home.focus_catalog(&self.registry)
    }

    /// Контекст показа `args` телу каталога Home. `false` — окно не на Home или тела нет.
    pub fn reopen_home_catalog(&mut self, args: &Value) -> bool {
        self.scene
            .as_ref()
            .is_some_and(|scene| scene.home.is_some())
            && self.home.reopen_catalog(args)
    }

    /// Фокус части Home после щелчка в её тело или по вкладке. `false` — окно не на Home.
    pub fn focus_home_part(&mut self, part: HomePart) -> bool {
        self.scene
            .as_ref()
            .is_some_and(|scene| scene.home.is_some())
            && self.home.focus(&self.registry, part)
    }

    /// Панель для действий `mode.*` и клавиш и признак получателя ввода её плагина: панель, чьё
    /// поле держит ввод, иначе панель с фокусом. Поле панели без фокуса держит ввод, когда обход
    /// `Tab` довёл ввод до поля, а команда фокуса ещё в пути, и когда фокус ушёл командой на панель,
    /// которая ввод себе не берёт, а строка фильтра прежней панели его не отдала.
    pub fn mode_target(&self) -> Option<(PanelId, bool)> {
        let scene = self.scene.as_ref()?;
        self.typing()
            .and_then(|panel| scene::panel_target(scene, &self.registry, panel))
            .or_else(|| scene::mode_target(scene, &self.registry))
    }

    /// Панель для решения о клавише ([`Self::mode_target`]): получатель ввода, плагин её контекста
    /// keymap и признак получателя ввода. `None` — вид панели не показан.
    pub fn key_focus(&self) -> Option<PanelFocus<ModeReceiver>> {
        let scene = self.scene.as_ref()?;
        if let Some(home) = &scene.home {
            // Поле части без фокуса держит ввод, пока фокус части ещё не догнал его.
            let (view, focus) = self.home.key_part()?;
            let focus = self.home.typing().map_or(focus, |(_, part)| part);
            let (part, input) = scene::home_target(home, &self.registry, focus)?;
            return Some(PanelFocus {
                receiver: home_receiver(view, part),
                plugin: part.plugin().to_owned(),
                input,
            });
        }
        let (panel, input) = self.mode_target()?;
        let plugin = scene.bench.as_ref()?.views.get(&panel)?.plugin.to_string();
        Some(PanelFocus {
            receiver: ModeReceiver::Panel(panel),
            plugin,
            input,
        })
    }

    /// Получатель `receiver` жив: панель — по `alive`, часть Home — пока стоит вид Home того же
    /// поколения.
    pub fn home_alive(&self, receiver: HomeReceiver) -> bool {
        self.scene
            .as_ref()
            .is_some_and(|scene| scene.home.is_some())
            && self.home.generation() == Some(receiver.view)
    }

    /// Последний ввод окна — клавиатура или мышь: тела панелей рисуют курсор строки только после
    /// клавиши.
    pub fn set_keyboard(&mut self, keyboard: bool) {
        self.bodies.set_keyboard(keyboard);
    }

    /// Панель, чьё поле держит ввод: открытая строка фильтра или поле тела.
    pub fn typing(&self) -> Option<PanelId> {
        self.filter_typing().or_else(|| {
            self.views
                .iter()
                .find(|(_, view)| view.holds_field())
                .map(|(&panel, _)| panel)
        })
    }

    /// Состояние строки вкладок плитки с режимом её активной панели.
    fn strip(
        &self,
        zone: Zone,
        index: usize,
        count: usize,
        slot: &PlateSlot,
        bench: &Bench,
        zoomed: bool,
    ) -> TabStripState {
        let mut state = strip_state(&self.registry, zone, index, count, slot, bench, zoomed);
        state.mode = plate_mode(&self.input, slot.active);
        state.keys = self.keys.of(zone);
        state
    }

    /// Клавиши кнопок строк вкладок из действующей таблицы keymap. `true` — клавиши изменились.
    pub fn set_button_keys(&mut self, keys: StripKeys) -> bool {
        if self.keys == keys {
            return false;
        }
        self.keys = keys;
        self.restrip();
        self.home
            .set_keys(&self.registry, self.keys.of(Zone::Center));
        for stub in self.stubs.values() {
            stub.set_key(self.keys.zoom.as_deref());
        }
        true
    }

    /// Карточка пустой рабочей области по действующей таблице keymap. `true` — карточка изменилась.
    pub fn set_empty_card(&mut self, card: EmptyCard) -> bool {
        if self.empty.card() == card {
            return false;
        }
        self.empty.set_card(card)
    }

    /// Панели в режиме `Input` по маршрутизатору клавиш: строки вкладок показанных плиток получают
    /// режим своей активной панели. `true` — набор изменился.
    pub fn set_input_panels(&mut self, panels: BTreeSet<PanelId>) -> bool {
        if self.input == panels {
            return false;
        }
        self.input = panels;
        self.restrip();
        self.paint_grips();
        true
    }

    /// Цвета полоски разделителей: под указателем `line-2`, при перетаскивании — цвет фокуса
    /// (`--focus` прототипа): цвет режима панели с фокусом.
    fn paint_grips(&self) {
        let mode = match self.mode_target() {
            Some((panel, _)) if self.input.contains(&panel) => KeyMode::Input,
            Some(_) | None => KeyMode::Navigation,
        };
        let colors = GripColors {
            hover: self.theme.colors.line_2,
            drag: self.theme.mode_color(mode),
        };
        self.root.set_grip_colors(colors);
        self.column.set_grip_colors(colors);
        for zone in Zone::ALL {
            self.zones.get(zone).set_grip_colors(colors);
        }
    }

    /// Строки вкладок показанных плиток и развёрнутой панели заново по текущему состоянию.
    fn restrip(&self) {
        let Some(bench) = self.scene.as_ref().and_then(|scene| scene.bench.as_ref()) else {
            return;
        };
        for (key, slot) in &bench.plates {
            let Some(plate) = self.plates.get(key) else {
                continue;
            };
            let count = bench.layout.zones.get(key.zone).parts.len();
            let state = self.strip(key.zone, key.index, count, slot, bench, false);
            if let Err(error) = plate.set_state(state) {
                shellio::owner::say_err(format_args!(
                    "shellio: режим строки вкладок части {key:?} не обновлён: {error:?}"
                ));
            }
        }
        if let (Some(zoomed), Some(zoom)) = (&bench.zoomed, &self.zoom) {
            let slot = zoom_slot(bench, zoomed);
            let state = self.strip(Zone::Center, 0, 1, &slot, bench, true);
            if let Err(error) = zoom.set_state(state) {
                shellio::owner::say_err(format_args!(
                    "shellio: режим строки вкладок развёрнутой панели не обновлён: {error:?}"
                ));
            }
        }
    }

    /// Режим панели на первом ответчике: `input` ставит ввод в предпочтительный вид её показанного
    /// тела, иначе поле панели отдаёт ввод окну.
    pub fn set_input(&self, panel: PanelId, input: bool) {
        if input {
            if self.bodies.active(panel)
                && let Some(view) = self.bodies.view(panel)
            {
                view.focus_preferred();
            }
            return;
        }
        if self
            .filters
            .get(&panel)
            .is_some_and(|row| row.field.resign_focus())
        {
            return;
        }
        if let Some(view) = self.views.get(&panel)
            && view.holds_field()
        {
            view.resign_focus();
        }
    }

    /// Ввод панели после второго аккорда выхода. `in_filter` — перед первым аккордом ввод шёл в
    /// строке фильтра панели: он возвращается в неё, пока строка открыта над показанным телом.
    /// Иначе — как `mode.input` ([`Self::set_input`]).
    pub fn resume_input(&self, panel: PanelId, in_filter: bool) {
        let row = self
            .filters
            .get(&panel)
            .filter(|row| resumes_in_row(in_filter, row.open && self.bodies.active(panel)));
        if row.is_some_and(|row| row.field.focus()) {
            return;
        }
        self.set_input(panel, true);
    }

    /// Запрос действия `name` плагина для панели с фокусом, вызванного клавишей: `args` привязки
    /// или аргументы её вида.
    /// На Home действие получает часть Home с фокусом ([`Self::key_focus`]), часть под заглушкой —
    /// отказ [`KeyRefusal::NoBody`].
    pub fn key_request(
        &self,
        name: &str,
        args: Option<Value>,
    ) -> Result<(KeyTarget, KeyOutcome), KeyRefusal> {
        let scene = self.scene.as_ref().ok_or(KeyRefusal::NoBody)?;
        if let Some(home) = &scene.home {
            let (_, focus) = self.home.key_part().ok_or(KeyRefusal::NoBody)?;
            let (part, _) =
                scene::home_target(home, &self.registry, focus).ok_or(KeyRefusal::NoBody)?;
            return self
                .home
                .key_request(part, name, args)
                .map(|(workspace, outcome)| (KeyTarget::Home(workspace), outcome));
        }
        let (panel, _) = self.mode_target().ok_or(KeyRefusal::NoBody)?;
        self.bodies
            .key_request(panel, name, args)
            .map(|request| (KeyTarget::Panel(panel), request))
    }

    /// Запрос действия `name` плагина панели `panel`, запомненной наложением: палитра обращается к
    /// своей панели-источнику, а не к панели с фокусом. Закрытая или не показанная панель —
    /// [`KeyRefusal::NoBody`].
    pub fn key_request_for(
        &self,
        panel: PanelId,
        name: &str,
        args: Option<Value>,
    ) -> Result<KeyOutcome, KeyRefusal> {
        let placed = self
            .scene
            .as_ref()
            .and_then(|scene| scene.bench.as_ref())
            .is_some_and(|bench| bench.layout.locate(panel).is_some());
        if !placed {
            return Err(KeyRefusal::NoBody);
        }
        self.bodies.key_request(panel, name, args)
    }

    /// Аргументы действия `name` от вида панели `panel` (`resolve_args`). `None` — тела нет или
    /// вид аргументов не дал.
    pub fn resolve_args(&self, panel: PanelId, name: &str) -> Option<Value> {
        self.bodies
            .view(panel)
            .filter(|_| self.bodies.active(panel))?
            .resolve_args(name)
    }

    /// Действие `panel.filter` для панели с фокусом: открывает строку фильтра над её телом и
    /// ставит в неё ввод. `text` — текст фильтра: он уходит виду намерением и встаёт в строку;
    /// без него строка открывается с прежним текстом или с текстом фильтра вида, если вид его
    /// называет ([`opening_text`]). `None` — действовать не на что: рабочая область не открыта,
    /// тело панели не показано или её плагин фильтр не объявил. `Handled::No` — вид фильтровать
    /// нечего ([`PluginView::filterable`]). В колонке навигатора строка
    /// стоит над телом её панели, вид узнаёт о ней и оставляет под неё место.
    pub fn open_filter(&mut self, app: &App, text: Option<&str>) -> Option<Handled> {
        let scene = self.scene.as_ref()?;
        // На Home строка встаёт над телом части с фокусом.
        if let Some(home) = &scene.home {
            let (_, focus) = self.home.key_part()?;
            let (part, _) = scene::home_target(home, &self.registry, focus)?;
            let open = FilterOpen {
                app,
                theme: &self.theme,
                registry: &self.registry,
                on_filter: &self.links.home_filter,
            };
            return self.home.open_filter(open, part, text);
        }
        let probe = ViewIntent::Filter {
            text: String::new(),
        };
        let panel = scene::intent_target(scene, &self.registry, &probe)?;
        if !self.bodies.active(panel) {
            return None;
        }
        if !self.bodies.view(panel)?.filterable() {
            return Some(Handled::No);
        }
        if let Some(text) = text {
            let intent = ViewIntent::Filter {
                text: text.to_owned(),
            };
            if self.bodies.intent(panel, &intent)? == Handled::No {
                return Some(Handled::No);
            }
        }
        let row = self.filters.entry(panel).or_insert_with(|| {
            let on_filter = Rc::clone(&self.on_filter);
            FilterRow {
                field: TextField::filter(app, &self.theme, "", move |intent| {
                    on_filter(panel, intent);
                }),
                open: false,
            }
        });
        let held = self.bodies.view(panel).and_then(|view| view.filter_text());
        if let Some(text) = opening_text(text, held, &row.field.state().value) {
            row.field.set_state(filter_state(&text));
        }
        row.open = true;
        self.bodies.set_filter_open(panel, true);
        self.place_filters(Some(panel));
        Some(Handled::Yes)
    }

    /// Намерение строки фильтра панели `panel`. Ввод уходит виду текстом фильтра. `Enter`
    /// закрывает строку и оставляет фильтр, `Esc` закрывает её и снимает фильтр; оба возвращают
    /// ввод телу панели. `true` — строка закрыта: ввод в ней прерван без события поля, режим
    /// панели согласует вызывающий.
    pub fn filter_intent(&mut self, panel: PanelId, intent: TextFieldIntent) -> bool {
        if !self.filters.get(&panel).is_some_and(|row| row.open) {
            return false;
        }
        let clear = match filter_step(intent) {
            FilterStep::Text(text) => {
                self.bodies.intent(panel, &ViewIntent::Filter { text });
                return false;
            }
            FilterStep::Close { clear } => clear,
        };
        if let Some(row) = self.filters.get_mut(&panel) {
            row.open = false;
            if clear {
                row.field.set_state(filter_state(""));
            }
            row.field.set_hidden(true);
        }
        self.bodies.set_filter_open(panel, false);
        if clear {
            let intent = ViewIntent::Filter {
                text: String::new(),
            };
            self.bodies.intent(panel, &intent);
        }
        if let Some(view) = self.bodies.view(panel) {
            view.focus_preferred();
        }
        true
    }

    /// Намерение строки фильтра части `part` вида Home поколения `view`
    /// ([`HomeHost::filter_intent`]). `true` — строка закрыта.
    pub fn home_filter_intent(
        &mut self,
        view: u64,
        part: HomePart,
        intent: TextFieldIntent,
    ) -> bool {
        self.home.filter_intent(view, part, intent)
    }

    /// Получатель, чьё поле держит ввод: панель ([`Self::typing`]) или часть Home.
    pub fn typing_receiver(&self) -> Option<ModeReceiver> {
        self.typing().map(ModeReceiver::Panel).or_else(|| {
            self.home
                .typing()
                .map(|(view, part)| home_receiver(view, part))
        })
    }

    /// Ввод получателя `receiver` идёт в его открытой строке фильтра.
    pub fn in_filter(&self, receiver: &ModeReceiver) -> bool {
        match receiver {
            ModeReceiver::Panel(panel) => self.filter_typing() == Some(*panel),
            ModeReceiver::Home(home) => self
                .home
                .filter_typing()
                .is_some_and(|(view, part)| home_receiver(view, part) == ModeReceiver::Home(*home)),
            ModeReceiver::GalleryInput(_) => false,
        }
    }

    /// Часть Home, чьё поле взяло ввод, если фокус у другой части: щелчок в строку фильтра или
    /// обход `Tab` переводят фокус к ней.
    pub fn home_typing_moved(&self) -> Option<HomePart> {
        let (_, typing) = self.home.typing()?;
        let (_, focus) = self.home.key_part()?;
        (typing != focus).then_some(typing)
    }

    /// Режим части Home `home` на первом ответчике ([`HomeHost::set_input`]); ушедший вид не
    /// трогается.
    pub fn set_home_input(&self, home: HomeReceiver, input: bool) {
        if self.home_alive(home) {
            self.home.set_input(home_part(home.part), input);
        }
    }

    /// Ввод части Home `home` после второго аккорда выхода или закрытия наложения
    /// ([`HomeHost::resume_input`]).
    pub fn resume_home_input(&self, home: HomeReceiver, in_filter: bool) {
        if self.home_alive(home) {
            self.home.resume_input(home_part(home.part), in_filter);
        }
    }

    /// Части Home в режиме `Input` по маршрутизатору: строка вкладок каталога берёт режим. Части
    /// ушедшего вида не считаются. `true` — набор изменился.
    pub fn set_home_inputs(&mut self, inputs: &[HomeReceiver]) -> bool {
        let parts = inputs
            .iter()
            .filter(|home| self.home_alive(**home))
            .map(|home| home_part(home.part))
            .collect();
        self.home.set_input_parts(&self.registry, parts)
    }

    /// Панель, в чьей открытой строке фильтра идёт ввод.
    pub fn filter_typing(&self) -> Option<PanelId> {
        self.filters
            .iter()
            .find(|(_, row)| row.open && row.field.is_editing())
            .map(|(&panel, _)| panel)
    }

    /// Строки фильтра по последней сцене: открытая строка панели с показанным телом стоит у
    /// правого верхнего угла её плитки поверх строки вкладок, в колонке навигатора — у верхнего
    /// края контейнера панели во всю его ширину, остальные скрыты. `typing` — панель, строка которой держит ввод: перестановка
    /// плитки его сбрасывает, строка получает его обратно, пока фокус на её панели. Фокус, ушедший
    /// с панели, ввод строке не возвращает: иначе ввод в поле панели без фокуса вернул бы фокус к ней.
    fn place_filters(&mut self, typing: Option<PanelId>) {
        let bench = self.scene.as_ref().and_then(|scene| scene.bench.as_ref());
        let typing = typing.filter(|&panel| bench.and_then(|bench| bench.focus) == Some(panel));
        let size = filter_size(&self.theme);
        for (panel, row) in &self.filters {
            let place = bench
                .filter(|_| row.open && self.bodies.active(*panel))
                .and_then(|bench| {
                    let slot = bench.views.get(panel)?;
                    let body = slot.body?;
                    let (plate, part) = match slot.host {
                        Host::Navigator => {
                            let view = self.views.get(panel)?;
                            let rect = column_filter_frame(body, size);
                            return Some((FilterPlace::Column(view), frame(rect)));
                        }
                        Host::Part(key) => (
                            self.plates.get(&key)?,
                            bench.plates.get(&key)?.frame.as_ref()?,
                        ),
                        Host::Zoom => (self.zoom.as_ref()?, bench.zoomed.as_ref()?),
                    };
                    let inner = scene::plate_inner(part.tab_strip, part.body);
                    let rect = scene::filter_rect(slot.host, inner, size);
                    Some((
                        FilterPlace::Plate(plate),
                        frame(scene::relative(rect, part.frame)),
                    ))
                });
            match place {
                Some((place, frame)) => {
                    row.field.set_ground(place.ground());
                    match place {
                        FilterPlace::Plate(plate) => plate.place_over(&row.field, frame),
                        FilterPlace::Column(view) => view.place_over(&row.field, frame),
                    }
                    row.field.set_hidden(false);
                    if typing == Some(*panel) && !row.field.is_editing() {
                        row.field.focus();
                    }
                }
                None => row.field.set_hidden(true),
            }
        }
    }

    /// Последняя применённая сцена.
    pub fn scene(&self) -> Option<&Scene> {
        self.scene.as_ref()
    }

    /// Проекции воркспейса `workspace` из кэша тел по зеркалу `state` ревизии `revision` и
    /// причинам `causes`: тот же снимок, что получают панели, без новой сборки на той же ревизии.
    /// `None` — воркспейса нет или он удалён.
    pub fn projections_of(
        &mut self,
        state: &State,
        revision: Revision,
        causes: &CausesView,
        workspace: WorkspaceId,
    ) -> Option<Rc<Projections>> {
        let frame = bodies::Frame {
            state,
            revision,
            causes,
            registry: &self.registry,
            bench: None,
            visible: false,
            held: None,
        };
        self.bodies.projections_of(&frame, workspace)
    }

    /// Вкладку панели `panel` тянут через точку `point`: подсветка цели на её плитке, вне цели
    /// подсветки нет.
    pub fn drag_over(&self, panel: PanelId, point: Point) {
        self.dragging.set(Some(panel));
        let plan = self
            .scene
            .as_ref()
            .and_then(|scene| scene::drop_plan(scene, panel, point));
        self.show_drop(plan.map(|plan| (plan.part, plan.highlight)));
    }

    /// Вкладку панели `panel` отпустили в точке `point`: подсветка уходит, ответ — команда
    /// переноса в цель; `None` — отмена.
    pub fn drop_at(&self, panel: PanelId, point: Point) -> Option<Command> {
        self.dragging.set(None);
        self.show_drop(None);
        let scene = self.scene.as_ref()?;
        scene::drop_plan(scene, panel, point).map(|plan| plan.command)
    }

    /// Подсветка цели перетаскивания на плитке `target`; прежняя подсветка снимается.
    fn show_drop(&self, target: Option<(PartKey, Rect)>) {
        let key = target.map(|(key, _)| key);
        if let Some(previous) = self.drop_at.replace(key)
            && Some(previous) != key
            && let Some(plate) = self.plates.get(&previous)
        {
            plate.set_drop(None);
        }
        if let Some((key, rect)) = target
            && let Some(plate) = self.plates.get(&key)
        {
            plate.set_drop(Some(frame(rect)));
        }
    }

    /// Показывает зеркало ядра `world` — состояние и его ревизию (`None` — снимка ещё нет) — и
    /// причины окна `causes` при размере содержимого `viewport`; `visible` — окно видимо: тела
    /// скрытого окна неактивны.
    pub fn render(
        &mut self,
        app: &App,
        world: Option<(&State, Revision)>,
        causes: &CausesView,
        viewport: Viewport,
        visible: bool,
    ) {
        let empty = State::default();
        let (state, revision) = world.unwrap_or((&empty, Revision::default()));
        let next = Scene::of(state, &self.registry, viewport, layout_metrics());
        let before = self.scene.as_ref().and_then(|scene| scene.bench.as_ref());
        let ops = scene::diff(before, next.bench.as_ref());
        if let Some(bench) = &next.bench {
            for op in &ops {
                if let Op::AddPlate(key) = *op {
                    self.add_plate(app, key, bench);
                }
            }
            // Контейнер панели, которую окно уже показывало, припаркован и встаёт на место без
            // пересоздания; новый создаётся здесь.
            for (&panel, slot) in &bench.views {
                if !self.views.contains_key(&panel) {
                    let on_panel = Rc::clone(&self.on_panel);
                    let view = PanelView::new(app, &self.theme, &slot.title, move || {
                        on_panel(PanelAction::Focus(panel));
                    });
                    self.views.insert(panel, view);
                }
            }
        }
        // Перестановка контейнера вместе с родителем сбрасывает first responder окна: кто держал
        // ввод, запоминается до неё.
        let held = self
            .views
            .iter()
            .find(|(_, view)| view.holds_focus())
            .map(|(&panel, _)| panel);
        let typing = self.filter_typing();
        self.place(app, &next);
        let gone = self.dragging.get().is_some_and(|panel| {
            next.bench
                .as_ref()
                .is_none_or(|bench| !bench.views.contains_key(&panel))
        });
        if gone {
            self.dragging.set(None);
            self.show_drop(None);
        }
        for op in &ops {
            match *op {
                Op::Show(panel) => self.set_view_hidden(panel, false),
                Op::Hide(panel) => self.set_view_hidden(panel, true),
                Op::AddPlate(_) | Op::RemovePlate(_) => {}
            }
        }
        // Тела получают сцену, когда контейнеры уже стоят в окне: `focus_preferred` переводит ввод в
        // вид внутри окна. Контейнер панели, ушедшей из показанной рабочей области, паркуется или
        // освобождается здесь, до удаления плитки, в которой он стоял.
        let mut hosts = Hosts {
            app,
            theme: &self.theme,
            motion: self.motion,
            views: &mut self.views,
            factories: self.factories.as_ref(),
            parking: &self.container,
            requests: self.bodies.requests(),
            links: &self.links,
            pages: self.bodies.pages(),
        };
        let frame = bodies::Frame {
            state,
            revision,
            causes,
            registry: &self.registry,
            bench: next.bench.as_ref(),
            visible,
            held,
        };
        self.bodies.sync(&frame, &mut hosts);
        // Окно без показанной рабочей области — Home активного воркспейса.
        let home = next
            .home
            .as_ref()
            .map(|home| home.workspace)
            .and_then(|workspace| {
                let projections = self.bodies.projections_of(&frame, workspace)?;
                Some((workspace, projections))
            });
        self.home.sync(
            &HomeBuild {
                app,
                theme: &self.theme,
                motion: self.motion,
                registry: &self.registry,
                factories: self.factories.as_ref(),
                on_request: &self.links.home_request,
                on_page: &self.links.home_page,
                on_focus: &self.links.home_focus,
                on_sheet: &self.links.home_sheet,
            },
            home,
        );
        if let Some(home) = &next.home {
            self.home.place(
                &self.container,
                next.area,
                home,
                &self.registry,
                visible,
                filter_size(&self.theme),
            );
        }
        self.deliver_reopen(state, next.bench.as_ref());
        for op in ops {
            if let Op::RemovePlate(key) = op {
                self.stubs.remove(&Host::Part(key));
                self.plates.remove(&key);
                if self.drop_at.get() == Some(key) {
                    self.drop_at.set(None);
                }
            }
        }
        self.scene = Some(next);
        self.visible = visible;
        if let (Some(picker), Some(panel)) = (&self.picker, self.picker_panel.get())
            && !scene::picker_stays(
                self.scene.as_ref().and_then(|scene| scene.bench.as_ref()),
                panel,
            )
        {
            picker.close();
            self.picker_panel.set(None);
        }
        // Строка фильтра уходит вместе с контейнером своей панели.
        self.filters
            .retain(|panel, _| self.views.contains_key(panel));
        // Вид, которому фильтровать нечего (панель ушла в зону, где список не показан), строку
        // фильтра теряет: она закрывается, как по `Enter`, и фильтр остаётся.
        let declined: Vec<PanelId> = self
            .filters
            .iter()
            .filter(|&(&panel, row)| {
                declines_row(
                    row.open,
                    self.bodies.view(panel).map(PluginView::filterable),
                )
            })
            .map(|(&panel, _)| panel)
            .collect();
        for panel in declined {
            let text = self
                .filters
                .get(&panel)
                .map(|row| row.field.state().value)
                .unwrap_or_default();
            self.filter_intent(panel, TextFieldIntent::Submitted(text));
        }
        // Тело, построенное при открытой строке, о ней ещё не знает.
        for (&panel, row) in &self.filters {
            self.bodies.set_filter_open(panel, row.open);
        }
        self.place_filters(typing);
    }

    /// Новый снимок службы настроек: тела панелей и Home получают значения настроек до ответа
    /// действия, которое его вызвало.
    pub fn set_settings(&mut self, settings: SettingsProjection) {
        self.bodies.set_settings(settings);
        self.home.set_settings(settings);
    }

    /// Новый снимок службы keymap: тела панелей и Home получают строки редактора клавиш до ответа
    /// действия, которое его вызвало. `true` — хотя бы одно тело получило новые строки.
    pub fn set_keymap_rows(&mut self, keymap: &Rc<KeymapProjection>) -> bool {
        let bodies = self.bodies.set_keymap(keymap);
        let home = self.home.set_keymap(keymap);
        bodies || home
    }

    /// Тело панели `panel` как источник записи сочетания. `None` — тела нет.
    pub fn body_origin(&self, panel: PanelId) -> Option<SheetBody> {
        self.bodies.origin(panel)
    }

    /// Исход записи сочетания телу `body`, если оно живо.
    pub fn keymap_saved(&mut self, body: SheetBody, message: &str) -> bool {
        self.bodies.keymap_saved(body, message)
    }

    /// Новая ячейка темы и движение.
    pub fn set_theme(&mut self, theme: &AppTheme, motion: Motion) {
        self.theme = *theme;
        self.motion = motion;
        for plate in self.plates.values().chain(self.zoom.as_ref()) {
            plate.set_theme(theme);
            plate.set_motion(motion);
        }
        for view in self.views.values() {
            view.set_theme(theme);
        }
        for body in self.bodies.views_mut() {
            body.set_theme(theme);
            body.set_motion(motion);
        }
        self.home.set_theme(theme, motion);
        for stub in self.stubs.values() {
            stub.set_theme(theme);
        }
        for row in self.filters.values() {
            row.field.set_theme(theme);
        }
        self.note.set_theme(theme);
        self.empty.set_theme(theme);
        self.paint_grips();
    }

    /// Узлы `ui.inspect` раскладки.
    pub fn inspect(&self) -> Vec<ComponentView> {
        let mut nodes = vec![window_ui::component(
            self.container.inspect(ROOT_ID, "Layout", None),
        )];
        let push = |nodes: &mut Vec<ComponentView>, list: Vec<shellio_appkit::InspectNode>| {
            nodes.extend(list.into_iter().map(window_ui::component));
        };
        let bench = self.scene.as_ref().and_then(|scene| scene.bench.as_ref());
        // Под развёрнутой панелью плитки частей скрыты: ключи сверки несёт только она.
        let zoomed = bench.is_some_and(|bench| bench.zoomed.is_some());
        // Контейнеры зон для сверки: кадр каждого — объединение кадров плиток его зоны.
        let mut zones: Vec<(Zone, ComponentView, Option<shellio_control::Rect>)> = Vec::new();
        push(&mut nodes, self.root.inspect(ROOT_SPLIT_ID, Some(ROOT_ID)));
        push(
            &mut nodes,
            self.root
                .with_pane(0, |pane| {
                    vec![pane.inspect(NAVIGATOR_ID, "NavigatorColumn", Some(ROOT_SPLIT_ID))]
                })
                .unwrap_or_default(),
        );
        push(
            &mut nodes,
            self.column.inspect(COLUMN_SPLIT_ID, Some(ROOT_SPLIT_ID)),
        );
        for zone in Zone::ALL {
            let parent = match zone {
                Zone::Left | Zone::Right => ROOT_SPLIT_ID,
                Zone::Center | Zone::Bottom => COLUMN_SPLIT_ID,
            };
            let id = split_id(zone);
            let shown = !zoomed
                && bench.is_some_and(|bench| bench.plates.keys().any(|key| key.zone == zone));
            let list = self.zones.get(zone).inspect(&id, Some(parent));
            if let Some(split) = list.iter().find(|node| node.id == id)
                && shown
                && split.facts.visible
            {
                zones.push((zone, window_ui::component(zone_node(split, zone)), None));
            }
            push(&mut nodes, list);
        }
        if let Some(bench) = bench {
            let mut plates = Vec::new();
            for (key, plate) in &self.plates {
                let Some(slot) = bench.plates.get(key) else {
                    continue;
                };
                let id = part_id(*key);
                let base = host_ck(Host::Part(*key), zoomed);
                let zone = zones.iter_mut().find(|(zone, ..)| *zone == key.zone);
                let parent = match &zone {
                    Some((_, zone, _)) => zone.id.clone(),
                    None => split_id(key.zone),
                };
                let mut list = keyed(plate.inspect(&id, Some(&parent)), &id, base.as_deref());
                if let Some(first) = list.first_mut() {
                    let view = part_view(key.zone, key.index, slot, false);
                    let mut component = window_ui::component(first.clone());
                    component.state = Some(ComponentState::Part(Box::new(view)));
                    if let Some((.., frame)) = zone {
                        *frame = Some(match *frame {
                            Some(frame) => bounds(frame, component.frame),
                            None => component.frame,
                        });
                    }
                    plates.push(component);
                    list.remove(0);
                }
                plates.extend(list.into_iter().map(window_ui::component));
            }
            // Зона без кадра плитки контейнера не получает.
            nodes.extend(zones.into_iter().filter_map(|(_, mut zone, frame)| {
                zone.frame = frame?;
                zone.object = 0;
                Some(zone)
            }));
            nodes.extend(plates);
            if let (Some(zoom), Some(zoomed)) = (&self.zoom, &bench.zoomed) {
                let base = host_ck(Host::Zoom, true);
                let mut list = keyed(
                    zoom.inspect(ZOOM_ID, Some(ROOT_ID)),
                    ZOOM_ID,
                    base.as_deref(),
                );
                if !list.is_empty() {
                    let zone = zoom_zone(&list[0]).map(window_ui::component);
                    let mut component = window_ui::component(list.remove(0));
                    if let Some(zone) = zone {
                        component.parent = Some(zone.id.clone());
                        nodes.push(zone);
                    }
                    let slot = PlateSlot {
                        tabs: vec![zoomed.active],
                        active: zoomed.active,
                        frame: Some(zoomed.clone()),
                        focused: bench.focus == Some(zoomed.active),
                    };
                    component.state = Some(ComponentState::Part(Box::new(part_view(
                        Zone::Center,
                        0,
                        &slot,
                        true,
                    ))));
                    nodes.push(component);
                }
                nodes.extend(list.into_iter().map(window_ui::component));
            }
            for (panel, view) in &self.views {
                let Some(slot) = bench.views.get(panel) else {
                    continue;
                };
                let parent = host_id(slot.host);
                let node = view.inspect(&panel_id(*panel), Some(&parent));
                let host =
                    host_ck(slot.host, zoomed).filter(|_| slot.shown() && node.facts.visible);
                let body_ck = host.as_ref().map(|host| format!("{host}.body"));
                // Своей плитки у колонки навигатора нет: место части — контейнер её панели, а
                // тело — производный узел того же кадра.
                let (node, body) = match (slot.host, host) {
                    (Host::Navigator, Some(host)) => {
                        let body = column_body(&node, &host);
                        (node.with_root_ck(host), Some(body))
                    }
                    (_, Some(host)) => (node.with_ck(format!("{host}.body")), None),
                    (_, None) => (node, None),
                };
                let mut component = window_ui::component(node);
                component.state = Some(ComponentState::Panel(Box::new(PanelNodeView {
                    panel: *panel,
                    component: view.id().get(),
                    plugin: slot.plugin.clone(),
                    title: slot.title.clone(),
                    shown: slot.shown(),
                    zone: slot.geometry.map(|geometry| geometry.zone),
                    size: slot.geometry.map(|geometry| geometry.size),
                    status: slot.status,
                    active: self.bodies.active(*panel),
                    focused: bench.focus == Some(*panel),
                    variant: self.bodies.variant(*panel).map(str::to_owned),
                })));
                nodes.push(component);
                let column = body.as_ref().map(|body| body.id.clone());
                nodes.extend(body.map(window_ui::component));
                if let Some(body) = self.bodies.view(*panel) {
                    nodes.extend(body_nodes(
                        *panel,
                        body,
                        body_ck.as_deref(),
                        column.as_deref(),
                    ));
                }
            }
            for (panel, row) in &self.filters {
                let Some(slot) = bench.views.get(panel) else {
                    continue;
                };
                // Строка колонки навигатора стоит в контейнере её панели: место части — он.
                let parent = if matches!(slot.host, Host::Navigator) {
                    panel_id(*panel)
                } else {
                    host_id(slot.host)
                };
                let id = format!("{}.filter", panel_id(*panel));
                let base = host_ck(slot.host, zoomed).filter(|_| row.open);
                let list = row.field.inspect(&id, Some(&parent));
                nodes.extend(list.into_iter().map(|node| {
                    let ck = base
                        .as_deref()
                        .filter(|_| node.facts.visible)
                        .map(|base| format!("{base}.filter{}", &node.id[id.len()..]));
                    window_ui::component(match ck {
                        Some(ck) => node.with_ck(ck),
                        None => node,
                    })
                }));
            }
            for host in bench.stubs().keys() {
                if let Some(stub) = self.stubs.get(host) {
                    let parent = host_id(*host);
                    let id = format!("{parent}.stub");
                    let key = host_ck(*host, zoomed);
                    let base = key.as_ref().map(|host| format!("{host}.body.stub"));
                    let list = stub.inspect(&id, Some(&parent));
                    let place = match (&key, list.first()) {
                        (Some(key), Some(root)) if root.facts.visible => {
                            stub_place(root, *host, key)
                        }
                        _ => Vec::new(),
                    };
                    let body = place.last().map(|body| body.id.clone());
                    // Фокус колонки навигатора несёт состояние её панели: под заглушкой панель
                    // скрыта, состояние переходит к производному месту части.
                    let panel = nodes
                        .iter()
                        .find(|node| {
                            node.parent.as_deref() == Some(parent.as_str())
                                && matches!(node.state, Some(ComponentState::Panel(_)))
                        })
                        .and_then(|node| node.state.clone());
                    nodes.extend(place.into_iter().map(|node| {
                        let part = node.class == COLUMN_PART;
                        let mut component = window_ui::component(node);
                        if part {
                            component.state = panel.clone();
                        }
                        component
                    }));
                    nodes.extend(list.into_iter().map(|node| {
                        let ck = base
                            .as_deref()
                            .filter(|_| node.facts.visible)
                            .and_then(|base| stub_ck(base, &node.id[id.len()..]));
                        let root = node.id == id;
                        let mut component = window_ui::component(node);
                        component.ck = ck;
                        if let (true, Some(body)) = (root, &body) {
                            component.parent = Some(body.clone());
                        }
                        component
                    }));
                }
            }
        }
        nodes.extend(
            self.home
                .inspect(ROOT_ID)
                .into_iter()
                .map(window_ui::component),
        );
        if self.scene.as_ref().and_then(Scene::note).is_some() {
            // Сообщение стоит над областью зон, а не в части зоны: ключ `workbench.empty`.
            nodes.push(window_ui::component(
                self.note
                    .inspect(NOTE_ID, Some(ROOT_ID))
                    .with_root_ck(NOTE_CK),
            ));
        }
        if self.scene.as_ref().and_then(Scene::empty_place).is_some() {
            nodes.extend(
                empty_nodes(self.empty.inspect(EMPTY_ID, Some(ROOT_ID)))
                    .into_iter()
                    .map(window_ui::component),
            );
        }
        if let Some(picker) = &self.picker {
            let node = match self.picker_plate() {
                Some(plate) => picker.inspect_at(PICKER_ID, Some(ROOT_ID), plate.strip()),
                None => picker.inspect_at(PICKER_ID, Some(ROOT_ID), &self.container),
            };
            // Выбор — меню AppKit: ключ несёт узел его состояния, кадр — место привязки.
            let node = if node.facts.visible {
                node.with_ck(PICKER_CK)
            } else {
                node
            };
            nodes.push(window_ui::component(node));
        }
        with_dividers(nodes)
    }

    fn add_plate(&mut self, app: &App, key: PartKey, bench: &Bench) {
        let Some(slot) = bench.plates.get(&key) else {
            return;
        };
        let count = bench.layout.zones.get(key.zone).parts.len();
        let state = self.strip(key.zone, key.index, count, slot, bench, false);
        let intent = self.tab_intent(PlateRef::Part(key));
        match Plate::new(app, &self.theme, self.motion, state, intent) {
            Ok(plate) => {
                plate.set_drag_handler(self.tab_drag());
                self.plates.insert(key, plate);
            }
            Err(error) => shellio::owner::say_err(format_args!(
                "shellio: плитка части {key:?} не построена: {error:?}"
            )),
        }
    }

    /// Намерения строки вкладок плитки `plate`: щелчок по вкладке — `panel.select`, её кнопка
    /// закрытия — `panel.close`, «Разделить», «Развернуть панель» / «Вернуть раскладку» и пункты
    /// меню «…» — команда с явной целью этой плитки. Плитка адресуется местом: панель берётся из
    /// сцены в момент действия.
    fn tab_intent(&self, plate: PlateRef) -> impl Fn(TabIntent) + 'static {
        let on_panel = Rc::clone(&self.on_panel);
        move |intent| match intent {
            TabIntent::Select { id } => {
                if let Ok(panel) = id.parse::<PanelId>() {
                    on_panel(PanelAction::Select(panel));
                }
            }
            TabIntent::Close { id } => {
                if let Ok(panel) = id.parse::<PanelId>() {
                    on_panel(PanelAction::Close(panel));
                }
            }
            TabIntent::Split(_) => on_panel(PanelAction::Split(plate)),
            TabIntent::Zoom | TabIntent::Restore => on_panel(PanelAction::Zoom(plate)),
            TabIntent::Menu { id } => {
                if let Some(item) = PanelMenuItem::of_id(&id) {
                    on_panel(PanelAction::Menu(plate, item));
                }
            }
        }
    }

    /// Перетаскивание вкладок строки: движения и отпускание с панелью вкладки.
    fn tab_drag(&self) -> impl Fn(TabDrag) + 'static {
        let on_panel = Rc::clone(&self.on_panel);
        move |drag| {
            let (id, point, dropped) = match drag {
                TabDrag::Moved { id, point } => (id, point, false),
                TabDrag::Dropped { id, point } => (id, point, true),
            };
            let Ok(panel) = id.parse::<PanelId>() else {
                return;
            };
            let point = Point {
                x: point.x,
                y: point.y,
            };
            on_panel(if dropped {
                PanelAction::Drop { panel, point }
            } else {
                PanelAction::Drag { panel, point }
            });
        }
    }

    fn set_view_hidden(&self, panel: PanelId, hidden: bool) {
        if let Some(view) = self.views.get(&panel) {
            view.set_hidden(hidden);
        }
    }

    /// Сплиты, плитки, виды панелей и сообщение по сцене `next`.
    fn place(&mut self, app: &App, next: &Scene) {
        let splits = next.splits();
        let area = next.area;
        self.root.apply(&spec(&splits.root));
        self.column.apply(&spec(&splits.column));
        for zone in Zone::ALL {
            self.zones.get(zone).apply(&spec(splits.zones.get(zone)));
        }
        self.paint_grips();
        let bench = next.bench.as_ref();
        let zoomed = bench.and_then(|bench| bench.zoomed.as_ref());
        self.root.set_hidden(bench.is_none() || zoomed.is_some());

        if let Some(bench) = bench {
            for (key, slot) in &bench.plates {
                let Some(plate) = self.plates.get(key) else {
                    continue;
                };
                let pane = splits.part_panes.get(key).copied();
                let insets = match (&slot.frame, pane) {
                    (Some(frame), Some(pane)) => to_insets(scene::insets(frame.frame, pane)),
                    _ => Insets::ZERO,
                };
                self.zones
                    .get(key.zone)
                    .with_pane(key.index, |pane| pane.place(plate, insets));
                if let Some(frame) = &slot.frame {
                    plate.set_strip_frame(self::frame(scene::relative(
                        frame.tab_strip,
                        frame.frame,
                    )));
                }
                let count = bench.layout.zones.get(key.zone).parts.len();
                let state = self.strip(key.zone, key.index, count, slot, bench, false);
                if let Err(error) = plate.set_state(state) {
                    shellio::owner::say_err(format_args!(
                        "shellio: строка вкладок части {key:?} не обновлена: {error:?}"
                    ));
                }
            }
        }

        match (bench, zoomed) {
            (Some(bench), Some(zoomed)) => {
                let slot = zoom_slot(bench, zoomed);
                let state = self.strip(Zone::Center, 0, 1, &slot, bench, true);
                if self.zoom.is_none() {
                    let intent = self.tab_intent(PlateRef::Zoom);
                    match Plate::new(app, &self.theme, self.motion, state.clone(), intent) {
                        Ok(plate) => {
                            plate.set_drag_handler(self.tab_drag());
                            self.zoom = Some(plate);
                        }
                        Err(error) => shellio::owner::say_err(format_args!(
                            "shellio: плитка развёрнутой панели не построена: {error:?}"
                        )),
                    }
                }
                if let Some(zoom) = &self.zoom {
                    self.container
                        .place(zoom, to_insets(scene::insets(zoomed.frame, area)));
                    zoom.set_strip_frame(frame(scene::relative(zoomed.tab_strip, zoomed.frame)));
                    if let Err(error) = zoom.set_state(state) {
                        shellio::owner::say_err(format_args!(
                            "shellio: строка вкладок развёрнутой панели не обновлена: {error:?}"
                        ));
                    }
                    zoom.set_hidden(false);
                }
            }
            _ => {
                if let Some(zoom) = &self.zoom {
                    zoom.set_hidden(true);
                }
            }
        }

        if let Some(bench) = bench {
            for (panel, slot) in &bench.views {
                let Some(view) = self.views.get(panel) else {
                    continue;
                };
                view.set_title(&slot.title);
                view.set_flat(slot.host == Host::Navigator);
                match slot.host {
                    Host::Navigator => {
                        let insets = slot
                            .body
                            .zip(splits.root_panes.first().copied())
                            .map_or(Insets::ZERO, |(body, pane)| {
                                to_insets(scene::insets(body, pane))
                            });
                        self.root.with_pane(0, |pane| pane.place(view, insets));
                    }
                    Host::Part(key) => {
                        let Some(plate) = self.plates.get(&key) else {
                            continue;
                        };
                        let body = bench
                            .plates
                            .get(&key)
                            .and_then(|plate| plate.frame.as_ref())
                            .zip(slot.body)
                            .map_or(Frame::new(0.0, 0.0, 0.0, 0.0), |(plate, body)| {
                                frame(scene::relative(body, plate.frame))
                            });
                        plate.place_body(view, body);
                    }
                    Host::Zoom => {
                        if let (Some(zoom), Some(zoomed), Some(body)) =
                            (&self.zoom, zoomed, slot.body)
                        {
                            zoom.place_body(view, frame(scene::relative(body, zoomed.frame)));
                        }
                    }
                }
            }
        }

        self.place_stubs(app, next, &splits);

        match next.note() {
            Some((text, rect)) => {
                self.note.set_text(text);
                self.container
                    .place(&self.note, to_insets(scene::insets(rect, area)));
                self.note.set_hidden(false);
            }
            None => self.note.set_hidden(true),
        }
        match next.empty_place() {
            Some(rect) => {
                self.container
                    .place(self.empty.surface(), to_insets(scene::insets(rect, area)));
                self.empty.fit();
                self.empty.set_hidden(false);
            }
            None => self.empty.set_hidden(true),
        }
    }
}

impl LayoutUi {
    /// Заглушки по сцене `next`: на месте тела меньше `min_size` панели и тела панели не в `ready`
    /// — заглушка этого места поверх скрытого контейнера, остальные заглушки скрыты.
    fn place_stubs(&mut self, app: &App, next: &Scene, splits: &scene::Splits) {
        let bench = next.bench.as_ref();
        let stubs = bench.map(Bench::stubs).unwrap_or_default();
        for (&host, stub) in &stubs {
            let card = StubCard {
                title: stub.title.clone(),
                expandable: stub.expandable,
                status: stub.status.clone(),
            };
            if !self.stubs.contains_key(&host) {
                let on_panel = Rc::clone(&self.on_panel);
                let view = ExpandStub::new(app, &self.theme, card.clone(), move |intent| {
                    on_panel(match intent {
                        StubIntent::Expand => PanelAction::Expand(host),
                        StubIntent::Press => PanelAction::StubPress(host),
                    });
                });
                view.set_key(self.keys.zoom.as_deref());
                self.stubs.insert(host, view);
            }
            let Some(view) = self.stubs.get(&host) else {
                continue;
            };
            view.set_card(card);
            view.set_flat(host == Host::Navigator);
            match host {
                Host::Navigator => {
                    let insets = splits.root_panes.first().map_or(Insets::ZERO, |pane| {
                        to_insets(scene::insets(stub.body, *pane))
                    });
                    self.root.with_pane(0, |pane| pane.place(view, insets));
                }
                Host::Part(key) => {
                    let plate_frame = bench
                        .and_then(|bench| bench.plates.get(&key))
                        .and_then(|slot| slot.frame.as_ref());
                    if let (Some(plate), Some(plate_frame)) = (self.plates.get(&key), plate_frame) {
                        plate
                            .place_body(view, frame(scene::relative(stub.body, plate_frame.frame)));
                    }
                }
                Host::Zoom => {
                    let zoomed = bench.and_then(|bench| bench.zoomed.as_ref());
                    if let (Some(zoom), Some(zoomed)) = (&self.zoom, zoomed) {
                        zoom.place_body(view, frame(scene::relative(stub.body, zoomed.frame)));
                    }
                }
            }
            view.set_hidden(false);
        }
        for (host, view) in &self.stubs {
            if !stubs.contains_key(host) {
                view.set_hidden(true);
            }
        }
    }
}

fn picker_entries(items: &[scene::PickerItem]) -> Vec<MenuEntry> {
    items
        .iter()
        .map(|item| {
            MenuEntry::Item(MenuItem {
                enabled: item.enabled,
                ..MenuItem::new(item.plugin, &item.title)
            })
        })
        .collect()
}

/// Меню выбора «Открыть в новой части»: плагины реестра, `terminal` первым; id пункта — plugin id.
/// Выбор уходит действием [`PanelAction::Open`] для панели открытого выбора, `Esc` закрывает меню
/// без действия.
fn picker_menu(
    app: &App,
    registry: &Arc<Registry>,
    on_panel: Rc<dyn Fn(PanelAction)>,
    panel: Rc<Cell<Option<PanelId>>>,
) -> Option<Menu> {
    let entries = picker_entries(&scene::picker_items(&State::default(), registry, None));
    let known = Arc::clone(registry);
    let chosen = move |intent| match intent {
        MenuIntent::Chosen { id } => {
            let plugin = known
                .iter()
                .map(|plugin| plugin.manifest().id)
                .find(|plugin| *plugin == id);
            if let (Some(plugin), Some(panel)) = (plugin, panel.take()) {
                on_panel(PanelAction::Open { panel, plugin });
            }
        }
    };
    Menu::new(app, PICKER_TITLE, entries, chosen)
        .map_err(|error| {
            shellio::owner::say_err(format_args!(
                "shellio: выбор новой части не построен: {error}"
            ));
        })
        .ok()
}

fn spec(plan: &SplitPlan) -> SplitSpec {
    SplitSpec {
        slots: plan
            .spans
            .iter()
            .map(|span| SplitSlot {
                start: span.start,
                length: span.length,
                collapsed: span.collapsed,
            })
            .collect(),
        grips: plan.grips.clone(),
    }
}

pub(crate) fn frame(rect: Rect) -> Frame {
    Frame::new(rect.x, rect.y, rect.width, rect.height)
}

pub(crate) fn to_insets([left, top, right, bottom]: [f64; 4]) -> Insets {
    Insets {
        left,
        top,
        right,
        bottom,
    }
}

fn zone_name(zone: Zone) -> &'static str {
    match zone {
        Zone::Left => "left",
        Zone::Right => "right",
        Zone::Center => "center",
        Zone::Bottom => "bottom",
    }
}

fn split_id(zone: Zone) -> String {
    format!("layout.split.{}", zone_name(zone))
}

fn part_id(key: PartKey) -> String {
    format!("layout.part.{}.{}", zone_name(key.zone), key.index)
}

/// Id узла `ui.inspect` места тела: колонки навигатора, плитки части или развёрнутой плитки.
fn host_id(host: Host) -> String {
    match host {
        Host::Navigator => NAVIGATOR_ID.to_owned(),
        Host::Part(key) => part_id(key),
        Host::Zoom => ZOOM_ID.to_owned(),
    }
}

/// Ключ сверки сообщения пустой рабочей области (таблица `shellio-conformance`).
const NOTE_CK: &str = "workbench.empty";

/// Ключ сверки выбора «Открыть в новой части».
const PICKER_CK: &str = "picker";

/// Ключ сверки контейнера зоны.
pub(crate) fn zone_ck(zone: Zone) -> String {
    format!("zone.{}", zone_name(zone))
}

/// Номер части на экране с единицы: колонка навигатора — первая часть левой зоны, плитки левой
/// зоны идут со второй.
fn part_number(key: PartKey) -> usize {
    let column = usize::from(key.zone == Zone::Left);
    key.index + 1 + column
}

/// Ключ сверки места тела; `None` — место скрыто развёрнутой панелью. Развёрнутая панель —
/// первая часть центра, как в паспорте.
fn host_ck(host: Host, zoomed: bool) -> Option<String> {
    match host {
        Host::Zoom => Some("zone.center.part.1".to_owned()),
        Host::Navigator | Host::Part(_) if zoomed => None,
        Host::Navigator => Some("zone.left.part.1".to_owned()),
        Host::Part(key) => Some(format!("{}.part.{}", zone_ck(key.zone), part_number(key))),
    }
}

/// Ключ сверки плитки пустой рабочей области: прототип рисует её первой частью центра.
const EMPTY_CK: &str = "zone.center.part.1";

/// Ключ узла плитки пустой рабочей области по хвосту его id; `None` — плашка клавиши: ключа у неё
/// в прототипе нет.
fn empty_ck(suffix: &str) -> Option<String> {
    let part = match suffix {
        "" => return Some(EMPTY_CK.to_owned()),
        ".body" => return Some(format!("{EMPTY_CK}.body")),
        ".body.block" => return Some(format!("{EMPTY_CK}.body.empty")),
        _ => suffix.strip_prefix(".body.block.")?,
    };
    (!part.contains(".key.")).then(|| format!("{EMPTY_CK}.body.empty.{part}"))
}

/// Узлы плитки пустой рабочей области с ключами сверки: перед плиткой — производный контейнер
/// зоны центра того же кадра, плитка — его ребёнок.
fn empty_nodes(list: Vec<shellio_appkit::InspectNode>) -> Vec<shellio_appkit::InspectNode> {
    let mut nodes = Vec::with_capacity(list.len() + 1);
    for mut node in list {
        let ck = empty_ck(node.id.get(EMPTY_ID.len()..).unwrap_or_default())
            .filter(|_| node.facts.visible);
        if node.id == EMPTY_ID && ck.is_some() {
            let mut zone = derived(
                &node,
                zone_id(Zone::Center),
                "Zone",
                zone_ck(Zone::Center),
                node.behind,
            );
            zone.parent = node.parent.clone();
            node.parent = Some(zone.id.clone());
            nodes.push(zone);
        }
        nodes.push(match ck {
            Some(ck) => node.with_ck(ck),
            None => node,
        });
    }
    nodes
}

/// Производный узел сверки без собственного вида: кадр и видимость — вида `source`, из свойств
/// только заливка `fill`.
pub(crate) fn derived(
    source: &shellio_appkit::InspectNode,
    id: String,
    class: &'static str,
    ck: String,
    fill: Option<shellio_appkit::Rgba>,
) -> shellio_appkit::InspectNode {
    let mut node = source.clone();
    node.id = id;
    node.class = class;
    node.ck = Some(ck);
    node.style = fill.map(|fill| shellio_appkit::Style {
        fill: Some(fill),
        ..shellio_appkit::Style::default()
    });
    node.truncated = None;
    node.state = None;
    node.facts.role = None;
    node.facts.label = None;
    node.facts.help = None;
    node.facts.first_responder = false;
    node.facts.animation_keys = 0;
    node
}

/// Контейнер центра под развёрнутой панелью для сверки. Отдельного вида у него нет: область зон
/// скрыта, развёрнутая плитка — ребёнок корня раскладки. Его кадр — кадр плитки, заливка — та,
/// что видна за ней. `None` — плитка не показана.
fn zoom_zone(plate: &shellio_appkit::InspectNode) -> Option<shellio_appkit::InspectNode> {
    plate.ck.as_ref()?;
    Some(derived(
        plate,
        format!("{}.zone", plate.id),
        "ZoomZone",
        zone_ck(Zone::Center),
        plate.behind,
    ))
}

pub(crate) fn zone_id(zone: Zone) -> String {
    format!("layout.zone.{}", zone_name(zone))
}

/// Контейнер зоны для сверки. Вид деления зоны держит ещё и промежутки вокруг плиток, поэтому
/// контейнер — производный узел: ребёнок вида деления с заливкой, видимой под ним. Кадр ему
/// даёт объединение кадров плиток зоны.
fn zone_node(split: &shellio_appkit::InspectNode, zone: Zone) -> shellio_appkit::InspectNode {
    let mut node = derived(split, zone_id(zone), "Zone", zone_ck(zone), split.under);
    node.parent = Some(split.id.clone());
    node
}

/// Тело колонки навигатора для сверки: производный узел с кадром контейнера панели, его ребёнок.
fn column_body(panel: &shellio_appkit::InspectNode, host: &str) -> shellio_appkit::InspectNode {
    let mut node = derived(
        panel,
        format!("{NAVIGATOR_ID}.body"),
        "ColumnBody",
        format!("{host}.body"),
        None,
    );
    node.parent = Some(panel.id.clone());
    node
}

/// Класс производного места части колонки навигатора под заглушкой.
pub(crate) const COLUMN_PART: &str = "ColumnPart";

/// Производные узлы места под показанной заглушкой для сверки: контейнер панели под ней скрыт и
/// ключей не несёт. Тело части — узел с кадром заглушки, её родитель. У колонки навигатора плитки
/// нет, поэтому перед телом идёт место части того же кадра. Последний узел — тело.
fn stub_place(
    stub: &shellio_appkit::InspectNode,
    host: Host,
    key: &str,
) -> Vec<shellio_appkit::InspectNode> {
    let holder = host_id(host);
    let column = matches!(host, Host::Navigator);
    let mut nodes = Vec::new();
    let mut parent = holder.clone();
    if column {
        let mut part = derived(
            stub,
            format!("{holder}.part"),
            COLUMN_PART,
            key.to_owned(),
            None,
        );
        part.parent = Some(parent);
        parent = part.id.clone();
        nodes.push(part);
    }
    let class = if column { "ColumnBody" } else { "PartBody" };
    let mut body = derived(
        stub,
        format!("{holder}.body"),
        class,
        format!("{key}.body"),
        None,
    );
    body.parent = Some(parent);
    nodes.push(body);
    nodes
}

/// Наименьший кадр, который вмещает оба.
fn bounds(a: shellio_control::Rect, b: shellio_control::Rect) -> shellio_control::Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    shellio_control::Rect {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}

/// Промежуток между кадрами соседних частей: части рядом — по горизонтали, одна над другой —
/// по вертикали (начало кадра внизу слева, первая часть выше).
fn gap(first: shellio_control::Rect, second: shellio_control::Rect) -> shellio_control::Rect {
    if second.x >= first.x + first.width {
        shellio_control::Rect {
            x: first.x + first.width,
            y: first.y,
            width: second.x - (first.x + first.width),
            height: first.height,
        }
    } else {
        let top = second.y + second.height;
        shellio_control::Rect {
            x: first.x,
            y: top,
            width: first.width,
            height: first.y - top,
        }
    }
}

/// Разделители частей зоны для сверки. Вида у разделителя нет: его кадр — промежуток между
/// кадрами соседних плиток зоны. Колонка навигатора плиткой не считается: между ней и плиткой
/// левой зоны разделителя частей нет.
fn with_dividers(mut nodes: Vec<ComponentView>) -> Vec<ComponentView> {
    let mut dividers = Vec::new();
    for zone in Zone::ALL {
        let base = zone_ck(zone);
        let first = 1 + usize::from(zone == Zone::Left);
        let part = |number: usize| {
            let ck = format!("{base}.part.{number}");
            nodes
                .iter()
                .find(|node| node.ck.as_deref() == Some(ck.as_str()))
        };
        let mut number = first;
        while let (Some(above), Some(below)) = (part(number), part(number + 1)) {
            let index = number - first + 1;
            dividers.push(ComponentView {
                id: format!("{}.divider.{index}", split_id(zone)),
                class: "Divider".to_owned(),
                object: 0,
                parent: above.parent.clone(),
                ck: Some(format!("{base}.divider.{index}")),
                frame: gap(above.frame, below.frame),
                visible: above.visible && below.visible,
                first_responder: false,
                enabled: None,
                role: None,
                label: None,
                help: None,
                selected: None,
                expanded: None,
                animation_keys: 0,
                style: None,
                truncated: None,
                state: None,
            });
            number += 1;
        }
    }
    nodes.extend(dividers);
    nodes
}

/// Ключ сверки узла плитки: `suffix` — остаток имени узла после имени плитки, `class` — класс
/// узла, `tab` — номер вкладки на экране с единицы. Узлы вне таблицы ключей (нагрузка строки,
/// пункты меню) ключа не получают.
fn plate_ck(base: &str, suffix: &str, class: &str, tab: u32) -> Option<String> {
    match (suffix, class) {
        ("", _) => Some(base.to_owned()),
        (".tabs", _) => Some(format!("{base}.tabs")),
        (".tabs.split" | ".tabs.zoom" | ".tabs.restore" | ".tabs.menu", _) => {
            Some(format!("{base}{suffix}"))
        }
        (".tabs.split.icon" | ".tabs.zoom.icon" | ".tabs.restore.icon" | ".tabs.menu.icon", _) => {
            Some(format!("{base}{suffix}"))
        }
        (_, "Tab") => Some(format!("{base}.tabs.tab.{tab}")),
        (_, "TabCloseIcon") => Some(format!("{base}.tabs.tab.{tab}.close.icon")),
        (_, "TabIcon") => Some(format!("{base}.tabs.tab.{tab}.icon")),
        (_, "TabLabel") => Some(format!("{base}.tabs.tab.{tab}.label")),
        (_, "TabClose") => Some(format!("{base}.tabs.tab.{tab}.close")),
        (_, "TabUnderline") => Some(format!("{base}.tabs.tab.{tab}::after")),
        _ => None,
    }
}

/// Ключ сверки узла заглушки «Развернуть».
pub(crate) fn stub_ck(base: &str, suffix: &str) -> Option<String> {
    match suffix {
        "" => Some(base.to_owned()),
        ".label" | ".expand" | ".expand.label" => Some(format!("{base}{suffix}")),
        _ => None,
    }
}

/// Узлы плитки с ключами сверки по месту `base`; без него узлы остаются без ключей.
pub(crate) fn keyed(
    list: Vec<shellio_appkit::InspectNode>,
    id: &str,
    base: Option<&str>,
) -> Vec<shellio_appkit::InspectNode> {
    let Some(base) = base else {
        return list;
    };
    let mut tab = 0;
    list.into_iter()
        .map(|node| {
            let suffix = node.id.get(id.len()..).unwrap_or_default().to_owned();
            if node.class == "Tab" {
                tab += 1;
            }
            match plate_ck(base, &suffix, node.class, tab) {
                Some(ck) if node.facts.visible => node.with_ck(ck),
                _ => node,
            }
        })
        .collect()
}

fn panel_id(panel: PanelId) -> String {
    format!("layout.panel.{panel}")
}

pub(crate) fn side(zone: Zone) -> ZoneSide {
    match zone {
        Zone::Left | Zone::Right => ZoneSide::Side,
        Zone::Center => ZoneSide::Center,
        Zone::Bottom => ZoneSide::Bottom,
    }
}

/// AX-имя строки вкладок части.
pub(crate) fn strip_label(zone: Zone, index: usize, count: usize, zoomed: bool) -> String {
    if zoomed {
        return "Вкладки развёрнутой панели".to_owned();
    }
    let zone = match zone {
        Zone::Left => "левой зоны",
        Zone::Right => "правой зоны",
        Zone::Center => "центра",
        Zone::Bottom => "нижней зоны",
    };
    if count > 1 {
        format!("Вкладки {zone}, часть {}", index + 1)
    } else {
        format!("Вкладки {zone}")
    }
}

/// Системный значок типа панели: из манифеста плагина, у незарегистрированного — пунктирный
/// квадрат.
pub(crate) fn icon(registry: &Registry, plugin: &str) -> &'static str {
    PluginId::new(plugin)
        .ok()
        .and_then(|id| registry.get(&id).map(|plugin| plugin.manifest().icon))
        .unwrap_or(shellio_theme::icons::FALLBACK)
}

/// Узлы тела панели для `ui.inspect`: id начинаются с `layout.panel.<PanelId>.`, кадры тело уже
/// отдаёт в точках окна, поэтому перевод один — тот же, что у остальных узлов окна. `ck` — ключ
/// сверки тела: от него вид строит ключи своих узлов. `column` — производное тело колонки
/// навигатора: ключ тела несёт оно, поэтому узлы вида, стоящие под контейнером панели, встают
/// под него.
fn body_nodes(
    panel: PanelId,
    body: &dyn PluginView,
    ck: Option<&str>,
    column: Option<&str>,
) -> Vec<ComponentView> {
    let holder = panel_id(panel);
    body.inspect_keyed(&format!("{holder}."), ck)
        .into_iter()
        .map(|mut node| {
            if let Some(column) = column
                && node.parent.as_deref() == Some(holder.as_str())
            {
                node.parent = Some(column.to_owned());
            }
            window_ui::component(node)
        })
        .collect()
}

/// Контейнеры панелей и фабрики тел на время одной доставки сцены.
struct Hosts<'a> {
    app: &'a App,
    theme: &'a AppTheme,
    motion: Motion,
    views: &'a mut BTreeMap<PanelId, PanelView>,
    factories: Option<&'a Factories>,
    /// Корень раскладки: в нём стоят припаркованные контейнеры.
    parking: &'a Pane,
    requests: SharedRequests,
    links: &'a BodyLinks,
    pages: SharedPages,
}

impl Shell for Hosts<'_> {
    fn build(&mut self, order: Build<'_>) -> Option<Body> {
        let factory = self.factories?.get(order.plugin)?;
        let view = self.views.get(&order.panel)?;
        let on_request = Rc::clone(&self.links.request);
        let on_sheet = Rc::clone(&self.links.sheet);
        let sink = bodies::sink(
            order.panel,
            order.generation,
            Rc::clone(&self.requests),
            move |ticket, request| on_request(ticket, request),
            move |body, content| on_sheet(body, content),
        );
        let on_page = Rc::clone(&self.links.page);
        let pages = bodies::page_reader(
            (order.panel, order.generation),
            Rc::clone(&self.pages),
            move |ticket, request| on_page(ticket, request),
        );
        let body = Body::build(
            factory,
            Seed {
                app: self.app,
                theme: self.theme,
                motion: self.motion,
                sink,
                pages,
                projections: order.projections,
                settings: order.settings,
                zones: order.zones,
                keymap: order.keymap,
            },
            order.data,
        );
        view.set_body(body.view().body());
        Some(body)
    }

    fn resign(&mut self, panel: PanelId) {
        if let Some(view) = self.views.get(&panel) {
            view.resign_focus();
        }
    }

    fn holds_input(&self, panel: PanelId) -> bool {
        self.views.get(&panel).is_some_and(PanelView::holds_focus)
    }

    fn park(&mut self, panel: PanelId) {
        if let Some(view) = self.views.get(&panel) {
            view.set_hidden(true);
            self.parking.place(view, Insets::ZERO);
        }
    }

    fn release(&mut self, panel: PanelId) {
        self.views.remove(&panel);
    }
}

fn strip_state(
    registry: &Registry,
    zone: Zone,
    index: usize,
    count: usize,
    slot: &PlateSlot,
    bench: &Bench,
    zoomed: bool,
) -> TabStripState {
    let presentation = Presentation {
        zone: side(zone),
        navigator: false,
        zoomed,
    };
    let mut state = TabStripState::new(&strip_label(zone, index, count, zoomed), presentation);
    state.tabs = slot
        .tabs
        .iter()
        .filter_map(|panel| {
            bench.views.get(panel).map(|view| {
                Tab::new(
                    &panel.to_string(),
                    &view.title,
                    &view.plugin,
                    icon(registry, &view.plugin),
                    TabStatus::None,
                )
            })
        })
        .collect();
    let active = slot.active.to_string();
    state.selected = state
        .tabs
        .iter()
        .any(|tab| tab.id == active)
        .then_some(active);
    state.focused = slot.focused;
    state.actions = scene::panel_menu(&bench.layout, slot.active)
        .into_iter()
        .map(|row| match row {
            MenuRow::Item(item, title) => MenuEntry::Item(MenuItem::new(item.id(), title)),
            MenuRow::Separator(id) => MenuEntry::Separator { id: id.to_owned() },
        })
        .collect();
    state
}

/// Плитка развёрнутой панели: одна вкладка на всю область зон.
fn zoom_slot(bench: &Bench, zoomed: &shellio_layout::PartFrame<PanelId>) -> PlateSlot {
    PlateSlot {
        tabs: vec![zoomed.active],
        active: zoomed.active,
        frame: Some(zoomed.clone()),
        focused: bench.focus == Some(zoomed.active),
    }
}

/// Режим плитки — режим её активной панели (ADR-0024): плитка с фокусом и линия под активной
/// вкладкой берут его цвет.
fn plate_mode(input: &BTreeSet<PanelId>, active: PanelId) -> KeyMode {
    if input.contains(&active) {
        KeyMode::Input
    } else {
        KeyMode::Navigation
    }
}

fn part_view(zone: Zone, index: usize, slot: &PlateSlot, zoomed: bool) -> PartNodeView {
    PartNodeView {
        zone,
        index: u32::try_from(index).unwrap_or(u32::MAX),
        tabs: slot.tabs.clone(),
        active: slot.active,
        shown: slot.frame.is_some(),
        focused: slot.focused,
        zoomed,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;
    use shellio_appkit::{InspectNode, Piece, ViewFacts};
    use shellio_layout::Geometry;

    use super::*;

    /// Оба закрытия строки фильтра — `Enter` и `Esc` — отдают шаг закрытия: по нему окно
    /// согласует режим панели. Ввод строку не закрывает.
    #[test]
    fn opening_filter_row_takes_the_text_of_the_action_or_the_filter_of_the_view() {
        // Текст действия встаёт в строку всегда.
        assert_eq!(
            opening_text(Some("ета"), Some("другое".into()), "ета"),
            Some("ета".to_owned())
        );
        assert_eq!(opening_text(Some(""), None, "ета"), Some(String::new()));
        // Плашка тела сняла фильтр: закрытая строка открывается пустой.
        assert_eq!(
            opening_text(None, Some(String::new()), "ета"),
            Some(String::new())
        );
        // Фильтр, общий для панелей, сменила другая панель.
        assert_eq!(
            opening_text(None, Some("альфа".into()), ""),
            Some("альфа".to_owned())
        );
        // Вид текста не называет или текст тот же: строка открывается с прежним.
        assert_eq!(opening_text(None, None, "ета"), None);
        assert_eq!(opening_text(None, Some("ета".into()), "ета"), None);
    }

    #[test]
    fn filter_row_of_the_navigator_column_spans_the_container_of_its_panel() {
        let body = Rect {
            x: 8.0,
            y: 44.0,
            width: 222.0,
            height: 640.0,
        };
        let row = column_filter_frame(body, (205.0, 26.0));
        assert_eq!(
            (row.x, row.y, row.width, row.height),
            (
                scene::FILTER_COLUMN_SIDE,
                0.0,
                222.0 - 2.0 * scene::FILTER_COLUMN_SIDE,
                26.0
            )
        );
        // Контейнер ниже строки сжимает её до своей высоты.
        let short = Rect {
            height: 20.0,
            ..body
        };
        assert_eq!(column_filter_frame(short, (205.0, 26.0)).height, 20.0);
    }

    #[test]
    fn open_filter_row_is_closed_only_by_a_view_that_has_nothing_to_filter() {
        assert!(declines_row(true, Some(false)));
        assert!(!declines_row(true, Some(true)));
        assert!(!declines_row(true, None), "без тела строку убирает сцена");
        assert!(!declines_row(false, Some(false)));
    }

    #[test]
    fn enter_and_esc_close_the_filter_row_and_typing_keeps_it() {
        assert_eq!(
            filter_step(TextFieldIntent::Submitted("ета".into())),
            FilterStep::Close { clear: false }
        );
        assert_eq!(
            filter_step(TextFieldIntent::Cancelled),
            FilterStep::Close { clear: true }
        );
        assert_eq!(
            filter_step(TextFieldIntent::Changed("ета".into())),
            FilterStep::Text("ета".into())
        );
    }

    /// Второй аккорд выхода возвращает ввод в строку фильтра, только когда перед первым ввод шёл в
    /// ней и строка открыта; ввод тела в открытую строку не уходит.
    #[test]
    fn second_exit_chord_resumes_in_the_row_only_when_the_row_held_input() {
        assert!(resumes_in_row(true, true));
        assert!(!resumes_in_row(true, false));
        assert!(!resumes_in_row(false, true));
        assert!(!resumes_in_row(false, false));
    }

    /// Каждый ключ сверки, который назначают заголовок, строка статуса и раскладка, есть в
    /// таблице шаблонов `shellio-conformance`.
    /// Разделитель — промежуток между соседними плитками зоны; колонка навигатора не плитка.
    #[test]
    fn zone_frame_is_the_bounds_of_its_plates_without_the_gaps() {
        let rect = |x, y, width, height| shellio_control::Rect {
            x,
            y,
            width,
            height,
        };
        // Две части правой зоны одна над другой с промежутком 6 точек.
        assert_eq!(
            bounds(
                rect(802.0, 356.0, 372.0, 318.0),
                rect(802.0, 32.0, 372.0, 318.0)
            ),
            rect(802.0, 32.0, 372.0, 642.0)
        );
        // Две части центра рядом; порядок кадров исход не меняет.
        assert_eq!(
            bounds(
                rect(519.0, 274.0, 277.0, 400.0),
                rect(236.0, 274.0, 277.0, 400.0)
            ),
            rect(236.0, 274.0, 560.0, 400.0)
        );
    }

    #[test]
    fn dividers_fill_the_gaps_between_zone_plates() {
        use shellio_conformance::keys::check_key;

        let plate = |ck: &str, x: f64, y: f64, width: f64, height: f64| ComponentView {
            id: ck.to_owned(),
            class: "Plate".to_owned(),
            object: 1,
            parent: Some("layout.split".to_owned()),
            ck: Some(ck.to_owned()),
            frame: shellio_control::Rect {
                x,
                y,
                width,
                height,
            },
            visible: true,
            first_responder: false,
            enabled: None,
            role: None,
            label: None,
            help: None,
            selected: None,
            expanded: None,
            animation_keys: 0,
            style: None,
            truncated: None,
            state: None,
        };
        let nodes = with_dividers(vec![
            plate("zone.left.part.1", 8.0, 34.0, 222.0, 640.0),
            plate("zone.left.part.2", 236.0, 34.0, 372.0, 642.0),
            plate("zone.center.part.1", 236.0, 274.0, 277.0, 400.0),
            plate("zone.center.part.2", 519.0, 274.0, 277.0, 400.0),
            plate("zone.right.part.1", 802.0, 356.0, 372.0, 318.0),
            plate("zone.right.part.2", 802.0, 32.0, 372.0, 318.0),
            plate("zone.right.part.3", 802.0, 0.0, 372.0, 26.0),
        ]);
        let divider = |ck: &str| {
            nodes
                .iter()
                .find(|node| node.ck.as_deref() == Some(ck))
                .map(|node| {
                    assert_eq!(node.class, "Divider");
                    assert_eq!(node.parent.as_deref(), Some("layout.split"));
                    check_key(ck).unwrap();
                    (
                        node.frame.x,
                        node.frame.y,
                        node.frame.width,
                        node.frame.height,
                    )
                })
        };
        assert_eq!(divider("zone.left.divider.1"), None, "колонка — не плитка");
        assert_eq!(
            divider("zone.center.divider.1"),
            Some((513.0, 274.0, 6.0, 400.0))
        );
        assert_eq!(
            divider("zone.right.divider.1"),
            Some((802.0, 350.0, 372.0, 6.0))
        );
        assert_eq!(
            divider("zone.right.divider.2"),
            Some((802.0, 26.0, 372.0, 6.0))
        );
        assert_eq!(nodes.len(), 10);
    }

    #[test]
    fn every_assigned_key_is_in_the_template_table() {
        use shellio_conformance::keys::{check_key, check_unique};

        let mut keys: Vec<String> = shellio_appkit::ck::ALL
            .into_iter()
            .map(str::to_owned)
            .collect();
        keys.push(NOTE_CK.to_owned());
        keys.push(PICKER_CK.to_owned());
        let mut hosts = vec![Host::Navigator];
        for zone in Zone::ALL {
            keys.push(zone_ck(zone));
            for index in 0..3 {
                hosts.push(Host::Part(PartKey { zone, index }));
            }
        }
        for host in hosts {
            let base = host_ck(host, false).unwrap();
            assert_eq!(
                host_ck(host, true),
                None,
                "под развёрнутой панелью ключа нет"
            );
            keys.push(format!("{base}.body"));
            // Ключи списка тела: их строит вид от ключа тела (`TreeList::inspect_keyed`).
            keys.push(shellio_appkit::TreeKeys::new(format!("{base}.body")).query());
            for suffix in [
                ".query.icon",
                ".query.label",
                ".query.clear",
                ".section.1",
                ".section.1.title",
                ".section.1.detail",
                ".section.2.action.1",
                ".section.2.action.1.icon",
                ".row.1",
                ".row.1.chevron",
                ".row.1.icon",
                ".row.1.title",
                ".row.1.mark",
                ".row.1.action.1",
                ".row.1.action.2.icon",
                ".row.12.input",
            ] {
                keys.push(format!("{base}.body{suffix}"));
            }
            for suffix in ["", ".label", ".expand", ".expand.label"] {
                keys.push(stub_ck(&format!("{base}.body.stub"), suffix).unwrap());
            }
            for (suffix, class, tab) in [
                ("", "Plate", 0),
                (".tabs", "TabStrip", 0),
                (".tabs.tab.a", "Tab", 1),
                (".tabs.tab.a.icon", "TabIcon", 1),
                (".tabs.tab.a.label", "TabLabel", 1),
                (".tabs.tab.a.close", "TabClose", 1),
                (".tabs.tab.a.close.icon", "TabCloseIcon", 1),
                (".tabs.tab.a.underline", "TabUnderline", 1),
                (".tabs.split.icon", "ButtonIcon", 2),
                (".tabs.zoom.icon", "ButtonIcon", 2),
                (".tabs.restore.icon", "ButtonIcon", 2),
                (".tabs.menu.icon", "ButtonIcon", 2),
                (".tabs.tab.b", "Tab", 2),
                (".tabs.tab.b.label", "TabLabel", 2),
                (".tabs.split", "StripButton", 2),
                (".tabs.zoom", "StripButton", 2),
                (".tabs.restore", "StripButton", 2),
                (".tabs.menu", "MenuButton", 2),
            ] {
                keys.push(plate_ck(&base, suffix, class, tab).unwrap());
            }
            assert_eq!(plate_ck(&base, ".tabs.payload", "Payload", 0), None);
            assert_eq!(plate_ck(&base, ".tabs.menu.item", "Menu", 0), None);
            assert_eq!(stub_ck(&base, ".text"), None);
        }
        for key in &keys {
            check_key(key).unwrap();
        }
        check_unique(keys.iter().map(String::as_str)).unwrap();
        assert_eq!(
            host_ck(Host::Zoom, true).as_deref(),
            Some("zone.center.part.1")
        );
    }

    /// Номер части — порядок на экране: колонка навигатора — первая часть левой зоны.
    #[test]
    fn part_numbers_follow_the_screen_order() {
        let key = |zone, index| PartKey { zone, index };
        assert_eq!(
            host_ck(Host::Navigator, false).as_deref(),
            Some("zone.left.part.1")
        );
        assert_eq!(
            host_ck(Host::Part(key(Zone::Left, 0)), false).as_deref(),
            Some("zone.left.part.2")
        );
        assert_eq!(
            host_ck(Host::Part(key(Zone::Center, 0)), false).as_deref(),
            Some("zone.center.part.1")
        );
        assert_eq!(
            host_ck(Host::Part(key(Zone::Right, 1)), false).as_deref(),
            Some("zone.right.part.2")
        );
    }

    /// Корень поверхности отдаёт заливку, которую видно под ним; у остальных узлов заливка своя.
    #[test]
    fn root_key_takes_the_fill_seen_under_the_view() {
        let under = shellio_appkit::Rgba {
            r: 30,
            g: 29,
            b: 27,
            a: 1.0,
        };
        let plain = InspectNode {
            under: Some(under),
            ..node(
                "layout.split.center",
                "layout",
                Frame::new(0.0, 0.0, 1.0, 1.0),
            )
        };
        let child = plain.clone().with_ck("zone.center.part.1");
        assert_eq!(child.ck.as_deref(), Some("zone.center.part.1"));
        assert_eq!(
            child.style, None,
            "узел с родителем заливку предков не берёт"
        );
        let root = plain.clone().with_root_ck("zone.center");
        assert_eq!(root.ck.as_deref(), Some("zone.center"));
        assert_eq!(root.style.and_then(|style| style.fill), Some(under));
        let bare = InspectNode {
            under: None,
            ..plain
        }
        .with_root_ck("zone.center");
        assert_eq!(
            bare.style, None,
            "без непрозрачной заливки под видом поля нет"
        );
    }

    fn classed(class: &'static str, mut node: InspectNode) -> InspectNode {
        node.class = class;
        node
    }

    /// Вкладки получают номера по порядку узлов, нагрузка и скрытые узлы — без ключа.
    #[test]
    fn plate_nodes_are_keyed_by_place() {
        let list = vec![
            node("p", "x", Frame::new(0.0, 0.0, 1.0, 1.0)),
            node("p.tabs", "p", Frame::new(0.0, 0.0, 1.0, 1.0)),
            classed(
                "Tab",
                node("p.tabs.tab.7f", "p.tabs", Frame::new(0.0, 0.0, 1.0, 1.0)),
            ),
            classed(
                "TabLabel",
                node(
                    "p.tabs.tab.7f.label",
                    "p.tabs.tab.7f",
                    Frame::new(0.0, 0.0, 1.0, 1.0),
                ),
            ),
            classed(
                "Tab",
                node("p.tabs.tab.1c", "p.tabs", Frame::new(0.0, 0.0, 1.0, 1.0)),
            ),
            classed(
                "TabUnderline",
                node(
                    "p.tabs.tab.1c.underline",
                    "p.tabs.tab.1c",
                    Frame::new(0.0, 0.0, 1.0, 1.0),
                ),
            ),
            classed(
                "TabClose",
                node(
                    "p.tabs.tab.1c.close",
                    "p.tabs.tab.1c",
                    Frame::new(0.0, 0.0, 1.0, 1.0),
                ),
            ),
            node("p.tabs.payload", "p.tabs", Frame::new(0.0, 0.0, 1.0, 1.0)),
            node("p.tabs.zoom", "p.tabs", Frame::new(0.0, 0.0, 1.0, 1.0)),
        ];
        let keys: Vec<Option<String>> = keyed(list.clone(), "p", Some("zone.right.part.1"))
            .into_iter()
            .map(|node| node.ck)
            .collect();
        let expected = [
            Some("zone.right.part.1"),
            Some("zone.right.part.1.tabs"),
            Some("zone.right.part.1.tabs.tab.1"),
            Some("zone.right.part.1.tabs.tab.1.label"),
            Some("zone.right.part.1.tabs.tab.2"),
            Some("zone.right.part.1.tabs.tab.2::after"),
            Some("zone.right.part.1.tabs.tab.2.close"),
            None,
            Some("zone.right.part.1.tabs.zoom"),
        ];
        assert_eq!(keys, expected.map(|key| key.map(str::to_owned)).to_vec());
        assert!(keyed(list, "p", None).iter().all(|node| node.ck.is_none()));
    }

    /// Узлы плитки пустой рабочей области: каждый выданный ключ — ключ словаря сверки, плашка
    /// клавиши ключа не несёт, контейнер зоны центра стоит перед плиткой и держит её.
    #[test]
    fn empty_plate_nodes_take_the_keys_of_the_first_center_part() {
        use shellio_conformance::keys::check_key;

        let frame = Frame::new(236.0, 32.0, 938.0, 642.0);
        let ids = [
            ("layout.empty", "layout"),
            ("layout.empty.body", "layout.empty"),
            ("layout.empty.body.block", "layout.empty.body"),
            ("layout.empty.body.block.icon", "layout.empty.body.block"),
            ("layout.empty.body.block.title", "layout.empty.body.block"),
            ("layout.empty.body.block.hint", "layout.empty.body.block"),
            (
                "layout.empty.body.block.action.1",
                "layout.empty.body.block",
            ),
            (
                "layout.empty.body.block.action.1.label",
                "layout.empty.body.block.action.1",
            ),
            (
                "layout.empty.body.block.action.1.key.1",
                "layout.empty.body.block.action.1",
            ),
        ];
        let nodes = empty_nodes(ids.map(|(id, parent)| node(id, parent, frame)).to_vec());
        let seen: Vec<_> = nodes
            .iter()
            .map(|node| (node.id.as_str(), node.parent.as_deref(), node.ck.as_deref()))
            .collect();
        let base = "zone.center.part.1";
        assert_eq!(
            seen[..3],
            [
                ("layout.zone.center", Some("layout"), Some("zone.center")),
                ("layout.empty", Some("layout.zone.center"), Some(base)),
                (
                    "layout.empty.body",
                    Some("layout.empty"),
                    Some("zone.center.part.1.body")
                ),
            ]
        );
        let keys: Vec<_> = nodes.iter().map(|node| node.ck.as_deref()).collect();
        assert_eq!(
            keys[3..],
            [
                Some("zone.center.part.1.body.empty"),
                Some("zone.center.part.1.body.empty.icon"),
                Some("zone.center.part.1.body.empty.title"),
                Some("zone.center.part.1.body.empty.hint"),
                Some("zone.center.part.1.body.empty.action.1"),
                Some("zone.center.part.1.body.empty.action.1.label"),
                None,
            ]
        );
        for key in keys.into_iter().flatten() {
            assert_eq!(check_key(key), Ok(()), "{key}");
        }
        // Скрытая плитка ключей не несёт, контейнера зоны нет.
        let mut hidden = node("layout.empty", "layout", frame);
        hidden.facts.visible = false;
        let nodes = empty_nodes(vec![hidden]);
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].ck, None);
    }

    /// Под показанной заглушкой тело части — производный узел с её кадром, родитель заглушки;
    /// у колонки навигатора перед ним стоит место части с тем же кадром.
    #[test]
    fn stub_place_gives_the_body_and_the_column_part_their_keys() {
        use shellio_conformance::keys::check_key;

        let frame = Frame::new(517.0, 275.0, 135.0, 364.0);
        let key = PartKey {
            zone: Zone::Center,
            index: 1,
        };
        let mut stub = node("layout.part.center.1.stub", "layout.part.center.1", frame);
        stub.facts.label = Some("Развернуть".to_owned());
        let place = stub_place(&stub, Host::Part(key), "zone.center.part.2");
        let seen: Vec<_> = place
            .iter()
            .map(|node| {
                (
                    node.id.as_str(),
                    node.class,
                    node.parent.as_deref(),
                    node.ck.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            seen,
            [(
                "layout.part.center.1.body",
                "PartBody",
                Some("layout.part.center.1"),
                Some("zone.center.part.2.body")
            )]
        );
        let body = &place[0];
        assert_eq!(body.facts.frame, frame);
        assert!(body.facts.visible);
        assert_eq!((body.facts.label.as_deref(), &body.style), (None, &None));

        let column = stub_place(
            &node("layout.navigator.stub", NAVIGATOR_ID, frame),
            Host::Navigator,
            "zone.left.part.1",
        );
        let seen: Vec<_> = column
            .iter()
            .map(|node| {
                (
                    node.id.as_str(),
                    node.class,
                    node.parent.as_deref(),
                    node.ck.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                (
                    "layout.navigator.part",
                    COLUMN_PART,
                    Some(NAVIGATOR_ID),
                    Some("zone.left.part.1")
                ),
                (
                    "layout.navigator.body",
                    "ColumnBody",
                    Some("layout.navigator.part"),
                    Some("zone.left.part.1.body")
                ),
            ]
        );
        for node in place.iter().chain(&column) {
            assert_eq!(node.facts.frame, frame);
            check_key(node.ck.as_deref().unwrap()).unwrap();
        }
    }

    /// Тело без AppKit: узел тела с кадром `frame` в точках окна и вложенный узел со смещением
    /// `offset` от него.
    struct FakeBody {
        frame: Frame,
        offset: (f64, f64),
    }

    fn node(id: &str, parent: &str, frame: Frame) -> InspectNode {
        InspectNode {
            id: id.to_owned(),
            class: "Surface",
            object: 1,
            parent: Some(parent.to_owned()),
            ck: None,
            style: None,
            truncated: None,
            under: None,
            behind: None,
            facts: ViewFacts {
                frame,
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
        fn adapt(
            &mut self,
            _geometry: &Geometry,
            _presentation: &shellio_plugin_api::Presentation,
        ) {
        }
        fn update(&mut self, _state: &Value) {}
        fn set_theme(&mut self, _theme: &AppTheme) {}
        fn set_active(&mut self, _active: bool) {}
        fn set_focused(&mut self, _focused: bool) {}
        fn focus_preferred(&self) {}
        fn inspect(&self, prefix: &str) -> Vec<InspectNode> {
            let parent = prefix.strip_suffix('.').unwrap_or(prefix);
            let body = format!("{prefix}body");
            let nested = Frame::new(
                self.frame.x + self.offset.0,
                self.frame.y + self.offset.1,
                self.frame.width - self.offset.0,
                self.frame.height - self.offset.1,
            );
            vec![
                node(&body, parent, self.frame),
                node(&format!("{prefix}list"), &body, nested),
            ]
        }
        fn inspect_keyed(&self, prefix: &str, ck: Option<&str>) -> Vec<InspectNode> {
            let mut nodes = self.inspect(prefix);
            nodes[1].ck = ck.map(|ck| format!("{ck}.row.1"));
            nodes
        }
        fn close_view(&mut self) {}
    }

    fn panel(n: u8) -> PanelId {
        format!("00000000-0000-0000-0000-{n:012x}").parse().unwrap()
    }

    #[test]
    fn two_bodies_of_one_plugin_get_different_node_ids() {
        let body = FakeBody {
            frame: Frame::new(900.0, 40.0, 280.0, 600.0),
            offset: (0.0, 0.0),
        };
        let (first, second) = (panel(1), panel(2));
        let ids = |panel| -> Vec<String> {
            body_nodes(panel, &body, None, None)
                .into_iter()
                .map(|node| node.id)
                .collect()
        };
        assert_eq!(
            ids(first),
            [
                format!("layout.panel.{first}.body"),
                format!("layout.panel.{first}.list")
            ]
        );
        assert!(
            ids(first).iter().all(|id| !ids(second).contains(id)),
            "id узлов двух панелей одного плагина не совпадают"
        );
        let nodes = body_nodes(second, &body, None, None);
        assert_eq!(
            nodes[0].parent.as_deref(),
            Some(format!("layout.panel.{second}").as_str()),
            "узел тела стоит под узлом контейнера панели"
        );
        assert_eq!(nodes[1].parent.as_deref(), Some(nodes[0].id.as_str()));
    }

    #[test]
    fn body_builds_the_keys_of_its_nodes_from_the_key_of_the_body() {
        let body = FakeBody {
            frame: Frame::new(0.0, 40.0, 222.0, 600.0),
            offset: (0.0, 0.0),
        };
        let keys = |ck| -> Vec<Option<String>> {
            body_nodes(panel(1), &body, ck, None)
                .into_iter()
                .map(|node| node.ck)
                .collect()
        };
        assert_eq!(
            keys(Some("zone.left.part.1.body")),
            [None, Some("zone.left.part.1.body.row.1".to_owned())],
            "ключ самого тела ставит хост, ключи узлов под ним — вид"
        );
        assert_eq!(keys(None), [None, None], "без ключа тела ключей узлов нет");
    }

    #[test]
    fn column_body_holds_the_top_nodes_of_the_view() {
        let body = FakeBody {
            frame: Frame::new(0.0, 40.0, 222.0, 600.0),
            offset: (0.0, 0.0),
        };
        let nodes = body_nodes(
            panel(1),
            &body,
            Some("zone.left.part.1.body"),
            Some("layout.navigator.body"),
        );
        assert_eq!(
            nodes[0].parent.as_deref(),
            Some("layout.navigator.body"),
            "узел вида под контейнером панели встаёт под производное тело колонки"
        );
        assert_eq!(
            nodes[1].parent.as_deref(),
            Some(nodes[0].id.as_str()),
            "вложенный узел родителя не меняет"
        );
    }

    #[test]
    fn nested_node_keeps_its_window_frame_without_a_second_shift() {
        let body = FakeBody {
            frame: Frame::new(900.0, 40.0, 280.0, 600.0),
            offset: (112.0, 36.0),
        };
        let nodes = body_nodes(panel(1), &body, None, None);
        let (outer, nested) = (&nodes[0].frame, &nodes[1].frame);
        assert_eq!(
            (outer.x, outer.y),
            (900.0, 40.0),
            "кадр тела — как отдал вид"
        );
        assert_eq!(
            (nested.x, nested.y, nested.width, nested.height),
            (
                outer.x + 112.0,
                outer.y + 36.0,
                outer.width - 112.0,
                outer.height - 36.0
            ),
            "кадр вложенного узла — кадр тела плюс его смещение"
        );
    }

    #[test]
    fn plate_takes_the_mode_of_its_active_panel() {
        let input = BTreeSet::from([panel(2)]);
        assert_eq!(plate_mode(&input, panel(2)), KeyMode::Input);
        assert_eq!(plate_mode(&input, panel(1)), KeyMode::Navigation);
        assert_eq!(
            plate_mode(&BTreeSet::new(), panel(2)),
            KeyMode::Navigation,
            "панель, о которой маршрутизатор не знает, в Навигации"
        );
    }

    #[test]
    fn strip_keys_follow_the_axis_of_the_zone() {
        let keys = StripKeys {
            row: Some("Ctrl-w v".to_owned()),
            stack: Some("Ctrl-w s".to_owned()),
            zoom: Some("Ctrl-w z".to_owned()),
        };
        for (zone, split) in [
            (Zone::Left, "Ctrl-w s"),
            (Zone::Right, "Ctrl-w s"),
            (Zone::Center, "Ctrl-w v"),
            (Zone::Bottom, "Ctrl-w v"),
        ] {
            let buttons = keys.of(zone);
            assert_eq!(buttons.split.as_deref(), Some(split), "{zone:?}");
            assert_eq!(buttons.zoom.as_deref(), Some("Ctrl-w z"));
            assert_eq!(buttons.menu, None);
        }
        assert_eq!(StripKeys::default().of(Zone::Center), ButtonKeys::default());
    }

    #[test]
    fn tab_icon_comes_from_the_manifest() {
        let registry = plugins::registry().unwrap();
        for plugin in registry.iter() {
            assert_eq!(
                icon(&registry, plugin.id().as_str()),
                plugin.manifest().icon
            );
        }
        assert_eq!(icon(&registry, "terminal"), "term");
        assert_eq!(icon(&registry, "navigator"), "grid");
        assert_eq!(icon(&registry, "gone-plugin"), "file");
        assert_eq!(icon(&registry, "Не id"), "file");
    }
}
