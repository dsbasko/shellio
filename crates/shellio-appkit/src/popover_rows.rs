//! Строки тела поповера — `.row` прототипа в `.pop-b` (`K.row`): знак слева (отметка `.ws-check`,
//! флажок `.check` или значок `.row-g`), название, подпись под ним, текст и плашка клавиши справа, разделитель
//! `.pop-sep` над строкой. Курсор ведут только строки с действием (`menuRows` прототипа берёт
//! `.row[data-do]`), его ставит владелец по [`crate::popover_key_intent`], заливка курсора —
//! `.pop .row.kb`. Щелчок по строке с действием отдаёт намерение, строка без действия щелчок
//! поглощает. Чистая часть — раскладка [`popover_rows_layout`] и прокрутка к строке [`reveal`].

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityButtonRole, NSAccessibilityStaticTextRole, NSEvent, NSFont,
    NSFontWeightRegular, NSImageView, NSResponder, NSTextField, NSView,
};
use objc2_foundation::{NSArray, NSObject, NSRect, NSSize, NSString};
use shellio_theme::AppTheme;

use crate::app::App;
use crate::check_box::{CHECK_SIDE, CheckBox, CheckState};
use crate::chrome_bar::Frame;
use crate::count_badge::{COUNT_MARGIN, COUNT_SIZE, CountBadge};
use crate::counters::{Live, counter};
use crate::crumb_bar::{centered, single};
use crate::icon;
use crate::inspect::{self, InspectNode};
use crate::key_badge::{KEY_SIZE, KeyBadge};
use crate::layer::{self, without_actions};
use crate::overview::{GLYPH, OverviewLines, ROW_GAP, ROW_ICON, overview_row_slots};
use crate::own::{Callback, ComponentId, View};
use crate::panel_stub::layered;
use crate::piece::ns_rect;
use crate::pointer;
use crate::style;

counter!(ROWS_OWNER, Owner, "PopoverRows");
counter!(ROWS_VIEW, Class, "ShellioPopoverRows");
counter!(ROW_VIEW, Class, "ShellioPopoverRow");

/// Строка `.row`: поля по краям 4, внутри 2 сверху и снизу.
pub(crate) const ROW_MARGIN: f64 = 4.0;
pub(crate) const ROW_PAD_Y: f64 = 2.0;

/// Разделитель `.pop-sep`: линия 1 с полями 5 сверху и снизу.
pub(crate) const SEPARATOR_MARGIN: f64 = 5.0;
/// Место отметки `.ws-check` и сторона её значка.
pub(crate) const CHECK_SLOT: f64 = 15.0;
pub(crate) const CHECK_ICON: f64 = 13.0;
/// Промежуток между текстом и плашкой справа (`.row-r`, `gap: 6px`).
pub(crate) const TRAIL_GAP: f64 = 6.0;

/// Знак слева от названия.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopoverLead {
    /// Место отметки `.ws-check`: `true` — галочка, `false` — пустое место той же ширины.
    Check(bool),
    /// Флажок `.check` (`K.check`): рамка у каждой строки, у включённого — заливка и галочка.
    Box(bool),
    /// Значок набора `.row-g`.
    Icon(String),
}

/// Строка тела поповера.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PopoverRow {
    /// Id строки в чтениях и в имени узла `ui.inspect`.
    pub id: String,
    pub title: String,
    /// Подпись под названием (`.row-s`).
    pub sub: Option<String>,
    /// Текст справа (`.row-r`).
    pub trail: Option<String>,
    /// Число внимания справа (`.ws-n` в `.row-r`) вместо текста справа; `0` — числа нет.
    pub count: u32,
    /// У строки есть действие: её ведёт курсор и нажимает щелчок.
    pub action: bool,
    /// Знак слева.
    pub lead: Option<PopoverLead>,
    /// Клавиша справа плашкой `kbd` после текста справа.
    pub key: Option<String>,
    /// Над строкой — разделитель `.pop-sep`.
    pub separated: bool,
}

/// Что показывают строки.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PopoverRowsState {
    pub rows: Vec<PopoverRow>,
    /// Курсор — номер среди строк с действием.
    pub cursor: Option<usize>,
}

impl PopoverRowsState {
    /// Число строк с действием: столько строк ведёт курсор.
    pub fn actions(&self) -> usize {
        self.rows.iter().filter(|row| row.action).count()
    }

    /// Строка с действием номер `at`.
    pub fn action_row(&self, at: usize) -> Option<&PopoverRow> {
        self.rows.iter().filter(|row| row.action).nth(at)
    }

    /// Номер строки `index` среди строк с действием; `None` — у строки действия нет.
    fn action_of(&self, index: usize) -> Option<usize> {
        let row = self.rows.get(index)?;
        row.action
            .then(|| self.rows[..index].iter().filter(|row| row.action).count())
    }

    /// Номер в общем порядке строки под курсором.
    fn cursor_index(&self) -> Option<usize> {
        let at = self.cursor?;
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.action)
            .nth(at)
            .map(|(index, _)| index)
    }
}

/// Намерение строк.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopoverRowsIntent {
    /// Щелчок по строке с действием: номер среди строк с действием.
    Activate(usize),
}

/// Раскладка строк: кадры строк и разделителей в точках с началом сверху слева, высота всех строк.
#[derive(Debug, Clone, PartialEq)]
pub struct PopoverRowsLayout {
    pub rows: Vec<Frame>,
    pub separators: Vec<Frame>,
    pub height: f64,
}

/// Раскладка строк шириной `width`. `shapes` — есть ли у строки подпись и разделитель над ней:
/// строка с подписью выше на строку подписи, разделитель занимает свою линию и поля во всю ширину
/// тела.
pub fn popover_rows_layout(
    width: f64,
    shapes: impl IntoIterator<Item = (bool, bool)>,
    lines: OverviewLines,
) -> PopoverRowsLayout {
    let mut y = 0.0;
    let mut separators = Vec::new();
    let rows = shapes
        .into_iter()
        .map(|(sub, separated)| {
            if separated {
                separators.push(Frame::new(0.0, y + SEPARATOR_MARGIN, width.max(0.0), 1.0));
                y += 2.0 * SEPARATOR_MARGIN + 1.0;
            }
            let text = lines.body + if sub { lines.caption } else { 0.0 };
            let height = (2.0 * ROW_PAD_Y + text).max(lines.row);
            let frame = Frame::new(ROW_MARGIN, y, (width - 2.0 * ROW_MARGIN).max(0.0), height);
            y += height;
            frame
        })
        .collect();
    PopoverRowsLayout {
        rows,
        separators,
        height: y,
    }
}

/// Ширина места знака слева.
fn lead_width(lead: &PopoverLead) -> f64 {
    match lead {
        PopoverLead::Check(_) => CHECK_SLOT,
        PopoverLead::Box(_) => CHECK_SIDE,
        PopoverLead::Icon(_) => GLYPH,
    }
}

/// Места частей строки размером `size`: знак слева шириной `lead`, текст справа шириной `trail`
/// и плашка клавиши шириной `key` после него.
fn row_slots(
    size: (f64, f64),
    lines: OverviewLines,
    lead: Option<f64>,
    sub: bool,
    trail: Option<f64>,
    key: Option<f64>,
) -> PopoverRowSlots {
    let right = match (trail, key) {
        (None, None) => None,
        (Some(trail), None) => Some(trail),
        (None, Some(key)) => Some(key),
        (Some(trail), Some(key)) => Some(trail + TRAIL_GAP + key),
    };
    let base = overview_row_slots(size, lines, false, sub, right);
    let shift = lead.map_or(0.0, |lead| lead + ROW_GAP);
    let shifted = |frame: Frame| {
        Frame::new(
            frame.x + shift,
            frame.y,
            (frame.width - shift).max(0.0),
            frame.height,
        )
    };
    let height = size.1;
    let lead = lead.map(|lead| Frame::new(base.title.x, (height - lead) / 2.0, lead, lead));
    let right_x = base.trail.map(|frame| frame.x);
    PopoverRowSlots {
        lead,
        title: shifted(base.title),
        sub: base.sub.map(shifted),
        trail: trail
            .zip(right_x)
            .map(|(trail, x)| Frame::new(x, (height - lines.body) / 2.0, trail, lines.body)),
        key: key.zip(right_x).map(|(key, x)| {
            let x = x + trail.map_or(0.0, |trail| trail + TRAIL_GAP);
            Frame::new(x, (height - KEY_SIZE) / 2.0, key, KEY_SIZE)
        }),
    }
}

/// Места частей строки с началом сверху слева.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PopoverRowSlots {
    lead: Option<Frame>,
    title: Frame,
    sub: Option<Frame>,
    trail: Option<Frame>,
    key: Option<Frame>,
}

/// Прокрутка видимой области высотой `visible`, при которой строка `row` видна целиком, — ближайшая
/// к прежней `scroll` (`scrollIntoView({block: 'nearest'})`).
pub fn reveal(scroll: f64, visible: f64, row: Frame) -> f64 {
    let bottom = row.y + row.height;
    if row.y < scroll {
        row.y
    } else if bottom > scroll + visible {
        (bottom - visible).min(row.y)
    } else {
        scroll
    }
}

struct RowsModel {
    id: ComponentId,
    theme: Cell<AppTheme>,
    state: RefCell<PopoverRowsState>,
    on_intent: Box<dyn Fn(PopoverRowsIntent)>,
}

/// Виды строки: заливка курсора, знак слева (значок или флажок), тексты и плашка клавиши.
struct RowViews {
    fill: Retained<NSView>,
    lead: Retained<NSImageView>,
    check: CheckBox,
    title: Retained<NSTextField>,
    sub: Retained<NSTextField>,
    trail: Retained<NSTextField>,
    count: CountBadge,
    key: KeyBadge,
}

struct ViewIvars {
    _live: Live,
    owner: Callback<RowsModel>,
    rows: RefCell<Vec<RowViews>>,
    /// Линии разделителей: лишние прячутся.
    separators: RefCell<Vec<Retained<NSView>>>,
    /// Кадры строк последней раскладки по порядку состояния.
    placed: RefCell<Vec<Frame>>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioPopoverRows"]
    #[ivars = ViewIvars]
    struct RowsView;

    impl RowsView {
        // SAFETY: селектор и результат — как у `isFlipped` NSView.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // SAFETY: селектор и аргумент — как у `resizeSubviewsWithOldSize:` NSView: строки встают
        // по новой ширине вида.
        #[unsafe(method(resizeSubviewsWithOldSize:))]
        fn resize_subviews_with_old_size(&self, _old_size: NSSize) {
            self.place();
        }

        // SAFETY: селектор и аргумент — как у `mouseDown:` NSResponder. Щелчок по строке с
        // действием нажимает её; first responder строки не берут.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            let hit = self.ivars().placed.borrow().iter().position(|frame| {
                point.x >= frame.x
                    && point.x < frame.x + frame.width
                    && point.y >= frame.y
                    && point.y < frame.y + frame.height
            });
            let Some(index) = hit else {
                return;
            };
            press_row(&self.ivars().owner, index);
        }
    }
);

/// Нажимает строку `index` по порядку состава, если у неё есть действие. `false` — действия или
/// владельца нет.
fn press_row(owner: &Callback<RowsModel>, index: usize) -> bool {
    owner
        .call(|model| {
            let at = model.state.borrow().action_of(index);
            at.map(|at| (model.on_intent)(PopoverRowsIntent::Activate(at)))
                .is_some()
        })
        .unwrap_or(false)
}

struct RowIvars {
    _live: Live,
    owner: Callback<RowsModel>,
    /// Номер строки в составе: вид строки с этим номером не переходит к другой строке.
    index: usize,
    /// Указатель над строкой (`.row:hover`).
    hover: Cell<bool>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённого ниже метода, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioPopoverRow"]
    #[ivars = RowIvars]
    struct RowView;

    impl RowView {
        // SAFETY: селектор и результат — как у `accessibilityPerformPress` NSAccessibility:
        // `AXPress` строки нажимает её, как щелчок.
        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_perform_press(&self) -> bool {
            press_row(&self.ivars().owner, self.ivars().index)
        }

        // SAFETY: селектор и результат — как у `accessibilityChildren` NSAccessibility. Строка —
        // одна кнопка со своим названием: поля её текстов и плашки клавиши детьми не выходят, иначе
        // их ячейки перехватывают нажатие доступности.
        #[unsafe(method_id(accessibilityChildren))]
        fn accessibility_children(&self) -> Option<Retained<NSArray>> {
            Some(NSArray::new())
        }

        // SAFETY: селектор и аргумент — как у `mouseEntered:` NSResponder.
        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.set_hover(true);
        }

        // SAFETY: селектор и аргумент — как у `mouseExited:` NSResponder.
        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.set_hover(false);
        }
    }
);

impl RowView {
    /// Заливка строки как обычный вид: строкам нужны только её кадр, слой и нажатие доступности.
    fn fill(mtm: MainThreadMarker, owner: Callback<RowsModel>, index: usize) -> Retained<NSView> {
        let this = RowView::alloc(mtm).set_ivars(RowIvars {
            _live: ROW_VIEW.live(),
            owner,
            index,
            hover: Cell::new(false),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<RowView> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        pointer::add_area(&view);
        Retained::into_super(view)
    }

    fn set_hover(&self, hover: bool) {
        if self.ivars().hover.replace(hover) == hover {
            return;
        }
        let index = self.ivars().index;
        self.ivars().owner.call(|model| {
            let cursor = model.state.borrow().cursor_index() == Some(index);
            paint_fill(self, cursor, &model.theme.get());
        });
    }
}

/// Заливка строки: курсор — `sel` (`.pop .row.kb`), под указателем — `hover` (`.row:hover`),
/// иначе прозрачная; радиус строки.
fn paint_fill(fill: &NSView, cursor: bool, theme: &AppTheme) {
    let hover = fill
        .downcast_ref::<RowView>()
        .is_some_and(|row| row.ivars().hover.get());
    let Some(layer) = fill.layer() else {
        return;
    };
    without_actions(|| {
        if cursor {
            layer::set_fill(&layer, theme.colors.selection);
        } else if hover {
            layer::set_fill(&layer, theme.colors.hover);
        } else {
            layer.setBackgroundColor(None);
        }
        layer::set_radius(&layer, theme.metrics.radius.row);
    });
}

impl RowsView {
    fn new(mtm: MainThreadMarker, owner: Callback<RowsModel>) -> Retained<RowsView> {
        let this = RowsView::alloc(mtm).set_ivars(ViewIvars {
            _live: ROWS_VIEW.live(),
            owner,
            rows: RefCell::new(Vec::new()),
            separators: RefCell::new(Vec::new()),
            placed: RefCell::new(Vec::new()),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<RowsView> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        layered(&view);
        view
    }

    /// Строки по [`popover_rows_layout`] на ширине вида, заливка — под строкой курсора.
    fn place(&self) {
        let parts = self.ivars();
        let Some((theme, state)) = parts
            .owner
            .call(|model| (model.theme.get(), model.state.borrow().clone()))
        else {
            return;
        };
        let lines = lines(&theme);
        let width = self.frame().size.width;
        let layout = popover_rows_layout(width, shapes(&state), lines);
        let cursor = state.cursor_index();
        let rows = parts.rows.borrow();
        without_actions(|| {
            for (line, frame) in parts.separators.borrow().iter().zip(&layout.separators) {
                line.setFrame(ns_rect(*frame));
            }
            for (index, ((row, views), frame)) in state
                .rows
                .iter()
                .zip(rows.iter())
                .zip(&layout.rows)
                .enumerate()
            {
                views.fill.setFrame(ns_rect(*frame));
                // Число встаёт на место текста справа с отступом `.ws-n` слева.
                let count = views.count.width();
                let trail = match count {
                    Some(count) => Some(COUNT_MARGIN + count),
                    None => row.trail.as_ref().map(|_| typeset(&views.trail)),
                };
                let key = row.key.as_ref().map(|_| views.key.width());
                let slots = row_slots(
                    (frame.width, frame.height),
                    lines,
                    row.lead.as_ref().map(lead_width),
                    row.sub.is_some(),
                    trail,
                    key,
                );
                if let (Some(lead), Some(slot)) = (&row.lead, slots.lead) {
                    let side = lead_icon(lead);
                    // Галочка и флажок стоят у левого края места (`inline-flex`), значок — посередине
                    // `.row-g`.
                    let x = match lead {
                        PopoverLead::Check(_) | PopoverLead::Box(_) => slot.x,
                        PopoverLead::Icon(_) => slot.x + (slot.width - side) / 2.0,
                    };
                    let icon = flip(
                        Frame::new(x, (frame.height - side) / 2.0, side, side),
                        frame.height,
                    );
                    match lead {
                        PopoverLead::Box(_) => views.check.place(icon.x, icon.y),
                        PopoverLead::Check(_) | PopoverLead::Icon(_) => {
                            views.lead.setFrame(ns_rect(icon));
                        }
                    }
                }
                put_in(&views.title, &views.fill, slots.title, frame.height);
                if let Some(sub) = slots.sub {
                    put_in(&views.sub, &views.fill, sub, frame.height);
                }
                match (slots.trail, count) {
                    (Some(trail), Some(count)) => views.count.place(flip(
                        Frame::new(
                            trail.x + COUNT_MARGIN,
                            (frame.height - COUNT_SIZE) / 2.0,
                            count,
                            COUNT_SIZE,
                        ),
                        frame.height,
                    )),
                    (Some(trail), None) => put_in(&views.trail, &views.fill, trail, frame.height),
                    (None, _) => {}
                }
                if let Some(key) = slots.key {
                    let flipped = flip(key, frame.height);
                    views.key.place(flipped.x, flipped.y);
                }
                // Строка могла встать прямо под указатель.
                if let Some(row) = views.fill.downcast_ref::<RowView>() {
                    row.ivars().hover.set(pointer::inside(row));
                }
                paint_fill(&views.fill, cursor == Some(index), &theme);
            }
        });
        parts.placed.replace(layout.rows);
    }
}

/// Подпись и разделитель каждой строки для раскладки.
fn shapes(state: &PopoverRowsState) -> impl Iterator<Item = (bool, bool)> + '_ {
    state
        .rows
        .iter()
        .map(|row| (row.sub.is_some(), row.separated))
}

/// Часть узла знака слева и его значок; без значка — пустое место отметки или флажок.
fn lead_part(lead: &PopoverLead) -> (&'static str, Option<&str>) {
    match lead {
        PopoverLead::Check(on) => ("check", on.then_some("check")),
        PopoverLead::Box(_) => ("check", None),
        PopoverLead::Icon(name) => ("icon", Some(name.as_str())),
    }
}

/// Сторона значка знака слева.
fn lead_icon(lead: &PopoverLead) -> f64 {
    match lead {
        PopoverLead::Check(_) => CHECK_ICON,
        PopoverLead::Box(_) => CHECK_SIDE,
        PopoverLead::Icon(_) => ROW_ICON,
    }
}

/// Кадр с началом сверху слева в кадр вида без переворота оси высотой `height`.
fn flip(frame: Frame, height: f64) -> Frame {
    Frame::new(
        frame.x,
        height - frame.y - frame.height,
        frame.width,
        frame.height,
    )
}

/// Строки тела поповера на главном потоке. Владелец держит одни и переиспользует их: виды строк
/// берутся из запаса, лишние прячутся.
pub struct PopoverRows {
    view: View<RowsView, RowsModel>,
}

impl PopoverRows {
    /// Строки; `on_intent` получает щелчки на главном потоке изнутри AppKit и не должен синхронно
    /// менять строки.
    pub fn new(
        app: &App,
        theme: &AppTheme,
        on_intent: impl Fn(PopoverRowsIntent) + 'static,
    ) -> Self {
        let mtm = app.mtm();
        let model = RowsModel {
            id: ComponentId::next(),
            theme: Cell::new(*theme),
            state: RefCell::new(PopoverRowsState::default()),
            on_intent: Box::new(on_intent),
        };
        let rows = PopoverRows {
            view: View::new(&ROWS_OWNER, model, "PopoverRows", |owner| {
                RowsView::new(mtm, owner)
            }),
        };
        rows.apply_theme();
        rows
    }

    pub fn id(&self) -> ComponentId {
        self.view.rust().id
    }

    pub fn state(&self) -> PopoverRowsState {
        self.view.rust().state.borrow().clone()
    }

    /// Новый состав строк и курсор.
    pub fn set_state(&self, state: PopoverRowsState) {
        if *self.view.rust().state.borrow() == state {
            return;
        }
        let same_rows = self.view.rust().state.borrow().rows == state.rows;
        *self.view.rust().state.borrow_mut() = state;
        if same_rows {
            self.view.view().place();
        } else {
            self.show_rows();
        }
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        self.view.rust().theme.set(*theme);
        self.apply_theme();
    }

    /// Высота всех строк.
    pub fn content_height(&self) -> f64 {
        let model = self.view.rust();
        let state = model.state.borrow();
        popover_rows_layout(0.0, shapes(&state), lines(&model.theme.get())).height
    }

    /// Кадр строки под курсором в точках строк; `None` — курсора нет.
    pub fn cursor_frame(&self) -> Option<Frame> {
        let model = self.view.rust();
        let index = model.state.borrow().cursor_index()?;
        let width = self.view.view().frame().size.width;
        let state = model.state.borrow();
        popover_rows_layout(width, shapes(&state), lines(&model.theme.get()))
            .rows
            .get(index)
            .copied()
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        self.view.view()
    }

    /// Узлы строк для `ui.inspect`: `<id>.row.<id строки>` с названием, подписью и текстом справа.
    /// Строка под курсором отмечена `selected`. С ключом сверки поповера `ck` строки несут ключи
    /// `<ck>.row.<n>` по порядку сверху вниз и части `.label`, `.sub`, `.count`, `.trail` (`K.row`
    /// прототипа).
    pub fn inspect(&self, id: &str, parent: Option<&str>, ck: Option<&str>) -> Vec<InspectNode> {
        let root = self.view.view();
        let model = self.view.rust();
        let state = model.state.borrow();
        let cursor = state.cursor_index();
        let mut nodes = vec![inspect::node(id, "PopoverRows", parent, root, None, None)];
        let icon_ink = style::rgba(&layer::ns_color(model.theme.get().colors.text_2));
        let rows = root.ivars().rows.borrow();
        for (index, (row, views)) in state.rows.iter().zip(rows.iter()).enumerate() {
            let row_id = format!("{id}.row.{}", row.id);
            let mut node = inspect::node(
                &row_id,
                "PopoverRow",
                Some(id),
                &views.fill,
                Some(row.action),
                None,
            );
            node.facts.label = Some(row.title.clone());
            node.facts.selected = Some(cursor == Some(index));
            let row_ck = ck.map(|ck| format!("{ck}.row.{}", index + 1));
            let keyed = |node: InspectNode, part: &str| match &row_ck {
                Some(row_ck) => node.with_ck(format!("{row_ck}.{part}")),
                None => node,
            };
            nodes.push(match &row_ck {
                Some(row_ck) => node.with_ck(row_ck.clone()),
                None => node,
            });
            nodes.push(keyed(
                inspect::typeset_node(&format!("{row_id}.title"), "Label", &row_id, &views.title),
                "label",
            ));
            if row.sub.is_some() {
                nodes.push(keyed(
                    inspect::typeset_node(&format!("{row_id}.sub"), "Label", &row_id, &views.sub),
                    "sub",
                ));
            }
            if let Some(PopoverLead::Box(_)) = &row.lead {
                // Флажок несёт ключ в любом состоянии: у прототипа `K.check` рисует рамку всегда.
                nodes.push(keyed(
                    views.check.node(&format!("{row_id}.check"), &row_id),
                    "check",
                ));
            } else if let Some(lead) = &row.lead {
                let (part, name) = lead_part(lead);
                let node = inspect::node(
                    &format!("{row_id}.{part}"),
                    "Icon",
                    Some(&row_id),
                    &views.lead,
                    None,
                    None,
                );
                // Пустое место отметки ключа не несёт: у прототипа ключ `.check` — у самой галочки.
                nodes.push(match name {
                    Some(name) => keyed(node.with_icon(name, lead_icon(lead), icon_ink), part),
                    None => node,
                });
            }
            if let Some(node) = views.count.node(&format!("{row_id}.count"), &row_id) {
                nodes.push(keyed(node, "count"));
            }
            // Пустой текст справа ключа не несёт: у прототипа ключ `.trail` — только у непустого.
            if row.count == 0 && row.trail.as_deref().is_some_and(|trail| !trail.is_empty()) {
                nodes.push(keyed(
                    inspect::typeset_node(
                        &format!("{row_id}.trail"),
                        "Label",
                        &row_id,
                        &views.trail,
                    ),
                    "trail",
                ));
            }
            if row.key.is_some() {
                nodes.push(keyed(
                    views.key.node(&format!("{row_id}.key"), &row_id),
                    "key",
                ));
            }
        }
        let separators = root.ivars().separators.borrow();
        let shown = state.rows.iter().filter(|row| row.separated).count();
        for (at, line) in separators.iter().take(shown).enumerate() {
            nodes.push(inspect::node(
                &format!("{id}.sep.{}", at + 1),
                "Rule",
                Some(id),
                line,
                None,
                None,
            ));
        }
        nodes
    }

    /// Виды строк по составу: недостающие создаются, лишние прячутся.
    fn show_rows(&self) {
        let root = self.view.view();
        let mtm = root.mtm();
        let state = self.view.rust().state.borrow();
        let mut rows = root.ivars().rows.borrow_mut();
        while rows.len() < state.rows.len() {
            let fill = RowView::fill(mtm, root.ivars().owner.clone(), rows.len());
            layered(&fill);
            let views = RowViews {
                fill,
                lead: NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO),
                check: CheckBox::new(mtm, ""),
                title: single(mtm),
                sub: single(mtm),
                trail: single(mtm),
                count: CountBadge::new(mtm),
                key: KeyBadge::new(mtm, ""),
            };
            views.fill.addSubview(&views.lead);
            views.lead.setAccessibilityElement(false);
            // Строка — одна кнопка: флажок отдельным элементом доступности не выходит.
            views.fill.addSubview(views.check.view());
            views.check.view().setAccessibilityElement(false);
            for label in [&views.title, &views.sub, &views.trail] {
                views.fill.addSubview(label);
                label.setAccessibilityElement(false);
            }
            views.fill.addSubview(views.count.view());
            views.fill.addSubview(views.key.view());
            views.key.view().setAccessibilityElement(false);
            root.addSubview(&views.fill);
            rows.push(views);
        }
        let mut separators = root.ivars().separators.borrow_mut();
        let wanted = state.rows.iter().filter(|row| row.separated).count();
        while separators.len() < wanted {
            let line = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
            layered(&line);
            line.setAccessibilityElement(false);
            root.addSubview(&line);
            separators.push(line);
        }
        for (index, line) in separators.iter().enumerate() {
            line.setHidden(index >= wanted);
        }
        drop(separators);
        for (index, views) in rows.iter().enumerate() {
            let Some(row) = state.rows.get(index) else {
                views.fill.setHidden(true);
                continue;
            };
            views.fill.setHidden(false);
            views.fill.setAccessibilityElement(true);
            // SAFETY: роли доступности — неизменяемые константы AppKit.
            let role = unsafe {
                if row.action {
                    NSAccessibilityButtonRole
                } else {
                    NSAccessibilityStaticTextRole
                }
            };
            views.fill.setAccessibilityRole(Some(role));
            views
                .fill
                .setAccessibilityLabel(Some(&NSString::from_str(&row.title)));
            views.title.setStringValue(&NSString::from_str(&row.title));
            views.sub.setHidden(row.sub.is_none());
            views
                .sub
                .setStringValue(&NSString::from_str(row.sub.as_deref().unwrap_or("")));
            views.trail.setHidden(row.trail.is_none() || row.count > 0);
            views.count.set_count(row.count);
            views
                .trail
                .setStringValue(&NSString::from_str(row.trail.as_deref().unwrap_or("")));
            let boxed = matches!(row.lead, Some(PopoverLead::Box(_)));
            views.lead.setHidden(row.lead.is_none() || boxed);
            views.check.view().setHidden(!boxed);
            views.key.view().setHidden(row.key.is_none());
            views.key.set_text(row.key.as_deref().unwrap_or(""));
        }
        drop((rows, state));
        self.apply_theme();
    }

    /// Шрифты и цвета по теме, затем строки встают на место.
    fn apply_theme(&self) {
        let root = self.view.view();
        let theme = self.view.rust().theme.get();
        let colors = &theme.colors;
        let sizes = &theme.metrics.font;
        // SAFETY: вес шрифта — неизменяемая константа AppKit.
        let regular = unsafe { NSFontWeightRegular };
        let font = |size| NSFont::systemFontOfSize_weight(size, regular);
        let set = |field: &NSTextField, font: &NSFont, color| {
            let color = layer::ns_color(color);
            field.setFont(Some(font));
            field.setTextColor(Some(&color));
            let text = field.stringValue().to_string();
            field.setAttributedStringValue(&style::typeset_text(&text, font, &color, 0.0));
        };
        let (body, caption, small) = (font(sizes.body), font(sizes.caption), font(sizes.small));
        let state = self.view.rust().state.borrow();
        for (index, views) in root.ivars().rows.borrow().iter().enumerate() {
            set(&views.title, &body, colors.text);
            set(&views.sub, &caption, colors.text_3);
            set(&views.trail, &small, colors.text_3);
            views.count.apply_theme(&theme);
            views.key.apply_theme(colors);
            let lead = state.rows.get(index).and_then(|row| row.lead.as_ref());
            let image = match lead {
                Some(PopoverLead::Check(true)) => Some(("check", CHECK_ICON)),
                Some(PopoverLead::Icon(name)) => Some((name.as_str(), ROW_ICON)),
                Some(PopoverLead::Check(false) | PopoverLead::Box(_)) | None => None,
            };
            let check = match lead {
                Some(PopoverLead::Box(true)) => CheckState::On,
                _ => CheckState::Off,
            };
            views.check.set_state(check, colors);
            views.lead.setImage(
                image
                    .map(|(name, side)| {
                        icon::colored(
                            name,
                            side,
                            colors.text_2,
                            colors.text_2,
                            &NSString::from_str(""),
                        )
                    })
                    .as_deref(),
            );
        }
        drop(state);
        for line in root.ivars().separators.borrow().iter() {
            if let Some(layer) = line.layer() {
                without_actions(|| layer::set_fill(&layer, colors.line));
            }
        }
        root.place();
    }
}

fn lines(theme: &AppTheme) -> OverviewLines {
    OverviewLines {
        body: theme.metrics.line_height.body,
        caption: theme.metrics.line_height.caption,
        row: theme.metrics.row,
    }
}

/// Ширина набора поля.
pub(crate) fn typeset(field: &NSTextField) -> f64 {
    if field.stringValue().length() == 0 {
        return 0.0;
    }
    objc2_app_kit::NSAttributedStringNSStringDrawing::size(&*field.attributedStringValue()).width
}

/// Подпись в месте `slot` строки высотой `height`: строка — вид без переворота оси.
pub(crate) fn put_in(field: &NSTextField, host: &NSView, slot: Frame, height: f64) {
    let centered = centered(field, slot);
    let flipped = Frame::new(
        centered.x,
        height - centered.y - centered.height,
        centered.width,
        centered.height,
    );
    field.setFrame(style::label_field_rect(host, flipped));
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINES: OverviewLines = OverviewLines {
        body: 18.0,
        caption: 15.0,
        row: 28.0,
    };

    fn row(id: &str, action: bool) -> PopoverRow {
        PopoverRow {
            id: id.to_owned(),
            title: id.to_owned(),
            action,
            ..PopoverRow::default()
        }
    }

    /// Строка без подписи — высоты `--row`, с подписью — 2 + 18 + 15 + 2; поля по краям 4.
    /// Разделитель `.pop-sep` во всю ширину тела занимает 5 + 1 + 5.
    #[test]
    fn rows_stack_at_the_prototype_heights() {
        let layout =
            popover_rows_layout(358.0, [(false, false), (true, false), (false, true)], LINES);
        assert_eq!(
            layout.rows,
            vec![
                Frame::new(4.0, 0.0, 350.0, 28.0),
                Frame::new(4.0, 28.0, 350.0, 37.0),
                Frame::new(4.0, 76.0, 350.0, 28.0),
            ]
        );
        assert_eq!(layout.separators, vec![Frame::new(0.0, 70.0, 358.0, 1.0)]);
        assert_eq!(layout.height, 104.0);
    }

    /// Строка воркспейса прототипа: место галочки 15 и промежуток 8 перед названием, подпись под
    /// ним, плашка `⌘1` у правого поля. Строка действия: значок 16 и плашка буквы.
    #[test]
    fn lead_and_key_take_their_places_in_the_row() {
        let slots = row_slots(
            (284.0, 37.0),
            LINES,
            Some(CHECK_SLOT),
            true,
            None,
            Some(24.0),
        );
        assert_eq!(slots.lead, Some(Frame::new(8.0, 11.0, 15.0, 15.0)));
        assert_eq!(slots.title, Frame::new(31.0, 2.0, 213.0, 18.0));
        assert_eq!(slots.sub, Some(Frame::new(31.0, 20.0, 213.0, 15.0)));
        assert_eq!(slots.trail, None);
        assert_eq!(slots.key, Some(Frame::new(252.0, 10.0, 24.0, 17.0)));

        let slots = row_slots(
            (284.0, 28.0),
            LINES,
            Some(GLYPH),
            false,
            Some(30.0),
            Some(17.0),
        );
        assert_eq!(slots.title.x, 32.0);
        assert_eq!(slots.trail, Some(Frame::new(223.0, 5.0, 30.0, 18.0)));
        assert_eq!(slots.key, Some(Frame::new(259.0, 5.5, 17.0, 17.0)));
    }

    /// Строка выбора проектов прототипа: флажок 14 у левого поля и промежуток 8 перед названием.
    #[test]
    fn a_check_box_lead_takes_its_side_and_the_row_gap() {
        let slots = row_slots(
            (372.0, 37.0),
            LINES,
            Some(lead_width(&PopoverLead::Box(false))),
            true,
            None,
            None,
        );
        assert_eq!(slots.lead, Some(Frame::new(8.0, 11.5, 14.0, 14.0)));
        assert_eq!(slots.title.x, 30.0);
        assert_eq!(lead_icon(&PopoverLead::Box(true)), CHECK_SIDE);
        assert_eq!(lead_part(&PopoverLead::Box(true)), ("check", None));
    }

    /// Ключ сверки получает только нарисованный знак: пустое место отметки — без значка.
    #[test]
    fn only_a_drawn_lead_has_an_icon() {
        assert_eq!(
            lead_part(&PopoverLead::Check(true)),
            ("check", Some("check"))
        );
        assert_eq!(lead_part(&PopoverLead::Check(false)), ("check", None));
        assert_eq!(
            lead_part(&PopoverLead::Icon("plus".to_owned())),
            ("icon", Some("plus"))
        );
    }

    /// Курсор и щелчок считают только строки с действием.
    #[test]
    fn cursor_counts_rows_with_an_action_only() {
        let state = PopoverRowsState {
            rows: vec![row("a", true), row("b", false), row("c", true)],
            cursor: Some(1),
        };
        assert_eq!(state.actions(), 2);
        assert_eq!(state.action_row(1).map(|row| row.id.as_str()), Some("c"));
        assert_eq!(state.cursor_index(), Some(2));
        assert_eq!(state.action_of(0), Some(0));
        assert_eq!(state.action_of(1), None);
        assert_eq!(state.action_of(2), Some(1));
        assert_eq!(state.action_of(3), None);
    }

    /// Строка над видимой областью встаёт к её верху, под ней — к низу, видимая не двигает.
    #[test]
    fn reveal_scrolls_to_the_nearest_edge() {
        let row = |y| Frame::new(4.0, y, 350.0, 28.0);
        assert_eq!(reveal(100.0, 200.0, row(56.0)), 56.0);
        assert_eq!(reveal(100.0, 200.0, row(150.0)), 100.0);
        assert_eq!(reveal(100.0, 200.0, row(290.0)), 118.0);
        // Строка выше видимой области встаёт верхним краем.
        assert_eq!(reveal(0.0, 20.0, row(40.0)), 40.0);
    }
}
