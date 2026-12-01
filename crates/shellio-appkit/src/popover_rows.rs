//! Строки тела поповера — `.row` прототипа в `.pop-b` (`K.row`): название, подпись под ним и
//! текст справа. Курсор ведут только строки с действием (`menuRows` прототипа берёт
//! `.row[data-do]`), его ставит владелец по [`crate::popover_key_intent`], заливка курсора —
//! `.pop .row.kb`. Щелчок по строке с действием отдаёт намерение, строка без действия щелчок
//! поглощает. Чистая часть — раскладка [`popover_rows_layout`] и прокрутка к строке [`reveal`].

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityButtonRole, NSAccessibilityStaticTextRole, NSEvent, NSFont,
    NSFontWeightRegular, NSResponder, NSTextField, NSView,
};
use objc2_foundation::{NSObject, NSRect, NSSize, NSString};
use shellio_theme::AppTheme;

use crate::app::App;
use crate::chrome_bar::Frame;
use crate::counters::{Live, counter};
use crate::crumb_bar::{centered, single};
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::overview::{OverviewLines, overview_row_slots};
use crate::own::{Callback, ComponentId, View};
use crate::panel_stub::layered;
use crate::piece::ns_rect;
use crate::style;

counter!(ROWS_OWNER, Owner, "PopoverRows");
counter!(ROWS_VIEW, Class, "ShellioPopoverRows");

/// Строка `.row`: поля по краям 4, внутри 2 сверху и снизу.
pub(crate) const ROW_MARGIN: f64 = 4.0;
pub(crate) const ROW_PAD_Y: f64 = 2.0;

/// Строка тела поповера.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopoverRow {
    /// Id строки в чтениях и в имени узла `ui.inspect`.
    pub id: String,
    pub title: String,
    /// Подпись под названием (`.row-s`).
    pub sub: Option<String>,
    /// Текст справа (`.row-r`).
    pub trail: Option<String>,
    /// У строки есть действие: её ведёт курсор и нажимает щелчок.
    pub action: bool,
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

/// Кадры строк шириной `width` в точках с началом сверху слева и высота всех строк. `subs` —
/// есть ли у строки подпись: строка с подписью выше на строку подписи.
pub fn popover_rows_layout(
    width: f64,
    subs: impl IntoIterator<Item = bool>,
    lines: OverviewLines,
) -> (Vec<Frame>, f64) {
    let mut y = 0.0;
    let frames = subs
        .into_iter()
        .map(|sub| {
            let text = lines.body + if sub { lines.caption } else { 0.0 };
            let height = (2.0 * ROW_PAD_Y + text).max(lines.row);
            let frame = Frame::new(ROW_MARGIN, y, (width - 2.0 * ROW_MARGIN).max(0.0), height);
            y += height;
            frame
        })
        .collect();
    (frames, y)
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

/// Виды строки: заливка курсора и тексты.
struct RowViews {
    fill: Retained<NSView>,
    title: Retained<NSTextField>,
    sub: Retained<NSTextField>,
    trail: Retained<NSTextField>,
}

struct ViewIvars {
    _live: Live,
    owner: Callback<RowsModel>,
    rows: RefCell<Vec<RowViews>>,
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
            self.ivars().owner.call(|model| {
                let at = model.state.borrow().action_of(index);
                if let Some(at) = at {
                    (model.on_intent)(PopoverRowsIntent::Activate(at));
                }
            });
        }
    }
);

impl RowsView {
    fn new(mtm: MainThreadMarker, owner: Callback<RowsModel>) -> Retained<RowsView> {
        let this = RowsView::alloc(mtm).set_ivars(ViewIvars {
            _live: ROWS_VIEW.live(),
            owner,
            rows: RefCell::new(Vec::new()),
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
        let (frames, _) =
            popover_rows_layout(width, state.rows.iter().map(|row| row.sub.is_some()), lines);
        let cursor = state.cursor_index();
        let rows = parts.rows.borrow();
        without_actions(|| {
            for (index, ((row, views), frame)) in
                state.rows.iter().zip(rows.iter()).zip(&frames).enumerate()
            {
                views.fill.setFrame(ns_rect(*frame));
                let trail = row.trail.as_ref().map(|_| typeset(&views.trail));
                let slots = overview_row_slots(
                    (frame.width, frame.height),
                    lines,
                    false,
                    row.sub.is_some(),
                    trail,
                );
                put_in(&views.title, &views.fill, slots.title, frame.height);
                if let Some(sub) = slots.sub {
                    put_in(&views.sub, &views.fill, sub, frame.height);
                }
                if let Some(trail) = slots.trail {
                    put_in(&views.trail, &views.fill, trail, frame.height);
                }
                if let Some(fill) = views.fill.layer() {
                    if cursor == Some(index) {
                        layer::set_fill(&fill, theme.colors.selection);
                    } else {
                        fill.setBackgroundColor(None);
                    }
                    layer::set_radius(&fill, theme.metrics.radius.row);
                }
            }
        });
        parts.placed.replace(frames);
    }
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
        let subs = state.rows.iter().map(|row| row.sub.is_some());
        popover_rows_layout(0.0, subs, lines(&model.theme.get())).1
    }

    /// Кадр строки под курсором в точках строк; `None` — курсора нет.
    pub fn cursor_frame(&self) -> Option<Frame> {
        let model = self.view.rust();
        let index = model.state.borrow().cursor_index()?;
        let width = self.view.view().frame().size.width;
        let state = model.state.borrow();
        let subs = state.rows.iter().map(|row| row.sub.is_some());
        popover_rows_layout(width, subs, lines(&model.theme.get()))
            .0
            .get(index)
            .copied()
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        self.view.view()
    }

    /// Узлы строк для `ui.inspect`: `<id>.row.<id строки>` с названием, подписью и текстом справа.
    /// Строка под курсором отмечена `selected`. С ключом сверки поповера `ck` строки несут ключи
    /// `<ck>.row.<n>` по порядку сверху вниз и части `.label`, `.sub`, `.trail` (`K.row`
    /// прототипа).
    pub fn inspect(&self, id: &str, parent: Option<&str>, ck: Option<&str>) -> Vec<InspectNode> {
        let root = self.view.view();
        let model = self.view.rust();
        let state = model.state.borrow();
        let cursor = state.cursor_index();
        let mut nodes = vec![inspect::node(id, "PopoverRows", parent, root, None, None)];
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
            if row.trail.is_some() {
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
            let fill = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
            layered(&fill);
            let views = RowViews {
                fill,
                title: single(mtm),
                sub: single(mtm),
                trail: single(mtm),
            };
            for label in [&views.title, &views.sub, &views.trail] {
                views.fill.addSubview(label);
                label.setAccessibilityElement(false);
            }
            root.addSubview(&views.fill);
            rows.push(views);
        }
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
            views.trail.setHidden(row.trail.is_none());
            views
                .trail
                .setStringValue(&NSString::from_str(row.trail.as_deref().unwrap_or("")));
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
        for views in root.ivars().rows.borrow().iter() {
            set(&views.title, &body, colors.text);
            set(&views.sub, &caption, colors.text_3);
            set(&views.trail, &small, colors.text_3);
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
            sub: None,
            trail: None,
            action,
        }
    }

    /// Строка без подписи — высоты `--row`, с подписью — 2 + 18 + 15 + 2; поля по краям 4.
    #[test]
    fn rows_stack_at_the_prototype_heights() {
        let (frames, height) = popover_rows_layout(358.0, [false, true, false], LINES);
        assert_eq!(
            frames,
            vec![
                Frame::new(4.0, 0.0, 350.0, 28.0),
                Frame::new(4.0, 28.0, 350.0, 37.0),
                Frame::new(4.0, 65.0, 350.0, 28.0),
            ]
        );
        assert_eq!(height, 93.0);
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
