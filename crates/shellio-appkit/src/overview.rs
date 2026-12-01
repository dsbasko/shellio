//! Обзор проекта — тело центральной зоны навигатора прототипа (`overview`, `navigator.js:149`):
//! поле `18px 20px` шириной не больше 880 по центру, строка названия (`t-large`, строка 26, 600) с
//! плашкой и малой кнопкой, строка под ней (`text-2`), затем колонки `K.cols` с линией `.div-v`:
//! заголовки `.sec`, строки `.row.tall` с подписью и заметки `.pad`. Чистая часть — раскладка
//! [`overview_layout`] и места частей строки [`overview_row_slots`], вид — [`ProjectOverview`].
//! Курсор по строкам ведёт владелец ([`OverviewState::selected`]), он виден только после ввода с
//! клавиатуры. Поле имени ([`OverviewState::edit`]) встаёт в строку названия.

use std::cell::{Cell, RefCell};

use objc2::Message;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityButtonRole, NSAccessibilityGroupRole, NSControl, NSEvent,
    NSFont, NSFontWeightRegular, NSFontWeightSemibold, NSImageView, NSResponder, NSScrollView,
    NSTextField, NSView,
};
use objc2_foundation::{NSAlignmentOptions, NSObject, NSPoint, NSRect, NSSize, NSString};
use shellio_theme::AppTheme;

use crate::app::App;
use crate::button::{ButtonSize, PushButton};
use crate::chrome_bar::Frame;
use crate::components::text_field::{TextField, TextFieldIntent, TextFieldState};
use crate::counters::{Live, counter};
use crate::crumb_bar::{
    BarButton, CHIP_HEIGHT, centered, chip_typeset_width, dress_small, name_chip, new_chip,
    paint_chip, paint_small, place_chip, place_small, single, small_width,
};
use crate::icon;
use crate::inspect::{self, InspectNode};
use crate::key_badge::KeyBadge;
use crate::layer::{self, without_actions};
use crate::own::{Callback, ComponentId, View};
use crate::panel_stub::layered;
use crate::piece::ns_rect;
use crate::style;

counter!(OVERVIEW_OWNER, Owner, "ProjectOverview");
counter!(OVERVIEW_VIEW, Class, "ShellioProjectOverview");
counter!(OVERVIEW_DOC, Class, "ShellioProjectOverviewDoc");

/// Поле обзора (`max-width: 880px; padding: 18px 20px`, `box-sizing: border-box`).
const MAX_WIDTH: f64 = 880.0;
const PAD_X: f64 = 20.0;
const PAD_Y: f64 = 18.0;
/// Строка названия: межстрочный интервал 26 и промежуток частей 8.
const HEAD_LINE: f64 = 26.0;
const HEAD_GAP: f64 = 8.0;
/// Отступ под строкой воркспейса и чисел (`margin-bottom: 12px`).
const SUB_GAP: f64 = 12.0;
/// Заголовок `.sec`: высота 30, поля 12, отступ сверху 4, межбуквенный интервал 0,06 em.
pub(crate) const SECTION_HEIGHT: f64 = 30.0;
pub(crate) const SECTION_PAD: f64 = 12.0;
pub(crate) const SECTION_MARGIN: f64 = 4.0;
pub(crate) const SECTION_KERN: f64 = 0.06;
/// Заметка `.pad`.
const NOTE_PAD: f64 = 12.0;
/// Строка `.row.tall`: поля по краям 4, внутри 5 и 8, промежуток 8, место значка 16, значок 15,
/// точка статуса 7.
const ROW_MARGIN: f64 = 4.0;
const ROW_PAD_X: f64 = 8.0;
const ROW_PAD_Y: f64 = 5.0;
pub(crate) const ROW_GAP: f64 = 8.0;
pub(crate) const GLYPH: f64 = 16.0;
pub(crate) const ROW_ICON: f64 = 15.0;
const DOT: f64 = 7.0;
/// Колонка без своей ширины уже этой встаёт под предыдущей: колонки идут одна под другой.
const STACK_BELOW: f64 = 300.0;

/// Тон точки статуса строки (`K.status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverviewTone {
    /// `.st-wait`.
    Wait,
    /// `.st-err`.
    Error,
}

/// Знак строки в месте `.row-g`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverviewGlyph {
    None,
    /// Значок набора прототипа цветом `text-2`.
    Icon(String),
    /// Точка статуса.
    Status(OverviewTone),
}

/// Строка `.row.tall`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverviewRow {
    /// Id нажатия и курсора, он же часть имени узла `ui.inspect`.
    pub id: String,
    pub glyph: OverviewGlyph,
    pub title: String,
    /// Подпись под названием (`.row-s`).
    pub sub: Option<String>,
    /// Текст справа (`.row-r`). Пустой текст держит место справа с зазором, узла не даёт.
    pub trail: Option<String>,
}

/// Часть колонки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverviewPart {
    /// Заголовок `.sec` с числом справа.
    Section {
        title: String,
        count: Option<String>,
    },
    /// Заметка `.pad` цветом `text-2`.
    Note {
        text: String,
    },
    Row(OverviewRow),
}

/// Колонка `K.cols`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OverviewColumn {
    /// Своя ширина (`flex: 0 0 <w>`); `None` — делит свободное место (`flex: 1 1 0`).
    pub width: Option<f64>,
    pub parts: Vec<OverviewPart>,
}

/// Что показывает обзор.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OverviewState {
    /// AX-имя обзора.
    pub label: String,
    /// Id строки названия для курсора.
    pub head: String,
    pub title: String,
    /// Плашка за названием.
    pub chip: Option<String>,
    /// Малая кнопка за названием.
    pub button: Option<BarButton>,
    /// Строка под названием.
    pub sub: String,
    pub columns: Vec<OverviewColumn>,
    /// Id строки под курсором владельца или [`OverviewState::head`].
    pub selected: Option<String>,
    /// Поле имени в строке названия открыто; значение — AX-имя поля.
    pub edit: Option<String>,
}

impl OverviewState {
    /// Те же части: отличаются только курсор или поле имени.
    fn same_parts(&self, other: &OverviewState) -> bool {
        self.label == other.label
            && self.title == other.title
            && self.chip == other.chip
            && self.button == other.button
            && self.sub == other.sub
            && self.columns == other.columns
    }
}

/// Намерение обзора.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverviewIntent {
    /// Нажата строка или кнопка с этим id.
    Press { id: String },
    /// `Enter` в поле имени.
    Commit { text: String },
    /// `Escape` в поле имени.
    Cancel,
    /// Ввод ушёл из поля имени в другое место.
    Leave { text: String },
}

/// Вид части колонки для раскладки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartSize {
    Section,
    Note,
    Row { sub: bool },
}

impl PartSize {
    fn of(part: &OverviewPart) -> Self {
        match part {
            OverviewPart::Section { .. } => Self::Section,
            OverviewPart::Note { .. } => Self::Note,
            OverviewPart::Row(row) => Self::Row {
                sub: row.sub.is_some(),
            },
        }
    }
}

/// Межстрочные интервалы темы: текст, подпись, наименьшая высота строки.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverviewLines {
    pub body: f64,
    pub caption: f64,
    pub row: f64,
}

impl OverviewLines {
    fn of(theme: &AppTheme) -> Self {
        Self {
            body: theme.metrics.line_height.body,
            caption: theme.metrics.line_height.caption,
            row: theme.metrics.row,
        }
    }
}

/// Ширины частей строки названия.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeadSizes {
    pub title: f64,
    pub chip: Option<f64>,
    pub button: Option<f64>,
}

/// Кадры обзора в точках с началом сверху слева.
#[derive(Debug, Clone, PartialEq)]
pub struct OverviewFrames {
    /// Строка названия.
    pub head: Frame,
    /// Название: шириной набора, но не шире места до плашки и кнопки.
    pub title: Frame,
    pub chip: Option<Frame>,
    pub button: Option<Frame>,
    pub sub: Frame,
    pub columns: Vec<Frame>,
    /// Линии между соседними колонками; у колонок одна под другой линий нет.
    pub dividers: Vec<Frame>,
    /// Части по колонкам: заголовок — без отступа сверху, строка — без полей по краям.
    pub parts: Vec<Vec<Frame>>,
    /// Высота содержимого с полями.
    pub height: f64,
}

/// Высота части колонки с её отступами.
fn part_height(size: PartSize, lines: OverviewLines) -> f64 {
    match size {
        PartSize::Section => SECTION_MARGIN + SECTION_HEIGHT,
        PartSize::Note => 2.0 * NOTE_PAD + lines.body,
        PartSize::Row { sub } => {
            let text = lines.body + if sub { lines.caption } else { 0.0 };
            (2.0 * ROW_PAD_Y + text).max(lines.row)
        }
    }
}

/// Раскладка обзора шириной `width`. Колонки без своей ширины делят место, оставшееся от колонок
/// со своей шириной и линий; если такой колонке достаётся меньше [`STACK_BELOW`], колонки идут
/// одна под другой во всю ширину поля.
pub fn overview_layout(
    width: f64,
    lines: OverviewLines,
    head: HeadSizes,
    columns: &[(Option<f64>, Vec<PartSize>)],
) -> OverviewFrames {
    let width = width.max(0.0);
    let block = width.min(MAX_WIDTH);
    let left = (width - block) / 2.0 + PAD_X;
    let room = (block - 2.0 * PAD_X).max(0.0);

    let head_frame = Frame::new(left, PAD_Y, room, HEAD_LINE);
    let tail = |part: Option<f64>| part.map_or(0.0, |part| HEAD_GAP + part);
    let title_width = head
        .title
        .min(room - tail(head.chip) - tail(head.button))
        .max(0.0);
    let title = Frame::new(left, PAD_Y, title_width, HEAD_LINE);
    let mut x = left + title_width;
    let chip = head.chip.map(|chip| {
        let frame = Frame::new(
            x + HEAD_GAP,
            PAD_Y + (HEAD_LINE - CHIP_HEIGHT) / 2.0,
            chip,
            CHIP_HEIGHT,
        );
        x = frame.x + chip;
        frame
    });
    let button = head.button.map(|button| {
        let side = ButtonSize::Small.height();
        Frame::new(x + HEAD_GAP, PAD_Y + (HEAD_LINE - side) / 2.0, button, side)
    });
    let sub = Frame::new(left, PAD_Y + HEAD_LINE, room, lines.body);
    let top = sub.y + sub.height + SUB_GAP;

    let fixed: f64 = columns.iter().filter_map(|(width, _)| *width).sum();
    let flexible = columns.iter().filter(|(width, _)| width.is_none()).count();
    let joints = columns.len().saturating_sub(1) as f64;
    let share = (flexible > 0).then(|| (room - fixed - joints) / flexible as f64);
    let stacked = share.is_some_and(|share| share < STACK_BELOW);

    let heights: Vec<f64> = columns
        .iter()
        .map(|(_, parts)| parts.iter().map(|part| part_height(*part, lines)).sum())
        .collect();
    let mut boxes = Vec::new();
    let mut dividers = Vec::new();
    if stacked {
        let mut y = top;
        for height in &heights {
            boxes.push(Frame::new(left, y, room, *height));
            y += height;
        }
    } else {
        let tallest = heights.iter().copied().fold(0.0, f64::max);
        let mut x = left;
        for (index, (own, _)) in columns.iter().enumerate() {
            if index > 0 {
                dividers.push(Frame::new(x, top, 1.0, tallest));
                x += 1.0;
            }
            let span = own.or(share).unwrap_or(0.0).max(0.0);
            boxes.push(Frame::new(x, top, span, heights[index]));
            x += span;
        }
    }
    let parts = columns
        .iter()
        .zip(&boxes)
        .map(|((_, parts), column)| {
            let mut y = column.y;
            parts
                .iter()
                .map(|part| {
                    let height = part_height(*part, lines);
                    let frame = match part {
                        PartSize::Section => {
                            Frame::new(column.x, y + SECTION_MARGIN, column.width, SECTION_HEIGHT)
                        }
                        PartSize::Note => Frame::new(column.x, y, column.width, height),
                        PartSize::Row { .. } => Frame::new(
                            column.x + ROW_MARGIN,
                            y,
                            (column.width - 2.0 * ROW_MARGIN).max(0.0),
                            height,
                        ),
                    };
                    y += height;
                    frame
                })
                .collect()
        })
        .collect();
    let body = if stacked {
        heights.iter().sum::<f64>()
    } else {
        heights.iter().copied().fold(0.0, f64::max)
    };
    OverviewFrames {
        head: head_frame,
        title,
        chip,
        button,
        sub,
        columns: boxes,
        dividers,
        parts,
        height: top + body + PAD_Y,
    }
}

/// Места частей строки в её точках с началом сверху слева.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowSlots {
    pub glyph: Option<Frame>,
    pub title: Frame,
    pub sub: Option<Frame>,
    pub trail: Option<Frame>,
}

/// Части строки размером `size`: знак слева, название и подпись столбиком по середине высоты,
/// текст справа шириной `trail` у правого поля.
pub fn overview_row_slots(
    size: (f64, f64),
    lines: OverviewLines,
    glyph: bool,
    sub: bool,
    trail: Option<f64>,
) -> RowSlots {
    let (width, height) = size;
    let mut x = ROW_PAD_X;
    let glyph = glyph.then(|| {
        let frame = Frame::new(x, (height - GLYPH) / 2.0, GLYPH, GLYPH);
        x += GLYPH + ROW_GAP;
        frame
    });
    let trail = trail.map(|trail| {
        Frame::new(
            (width - ROW_PAD_X - trail).max(x),
            (height - lines.body) / 2.0,
            trail,
            lines.body,
        )
    });
    let end = trail.map_or(width - ROW_PAD_X, |trail| trail.x - ROW_GAP);
    let main = (end - x).max(0.0);
    let text = lines.body + if sub { lines.caption } else { 0.0 };
    let y = (height - text) / 2.0;
    RowSlots {
        glyph,
        title: Frame::new(x, y, main, lines.body),
        sub: sub.then(|| Frame::new(x, y + lines.body, main, lines.caption)),
        trail,
    }
}

/// Виды заголовка `.sec`.
struct SectionViews {
    title: Retained<NSTextField>,
    count: Retained<NSTextField>,
}

/// Виды строки: заливка курсора, знак и тексты.
struct RowViews {
    fill: Retained<NSView>,
    icon: Retained<NSImageView>,
    dot: Retained<NSView>,
    title: Retained<NSTextField>,
    sub: Retained<NSTextField>,
    trail: Retained<NSTextField>,
}

impl RowViews {
    fn hide(&self) {
        for view in [
            &*self.fill,
            &self.icon,
            &*self.dot,
            &self.title,
            &self.sub,
            &self.trail,
        ] {
            view.setHidden(true);
        }
    }
}

/// Вид части колонки по порядку состояния: место в запасе своего вида.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Section(usize),
    Note(usize),
    Row(usize),
}

struct OverviewModel {
    id: ComponentId,
    theme: Cell<AppTheme>,
    state: RefCell<OverviewState>,
    keyboard: Cell<bool>,
    /// Поле имени: одно на обзор, создаётся при первом открытии.
    field: RefCell<Option<TextField>>,
    /// Поле имени открыто.
    editing: Cell<bool>,
    /// Обзор сам снимает ввод с поля: намерения `Leave` это не даёт.
    closing: Cell<bool>,
    on_intent: Box<dyn Fn(OverviewIntent)>,
}

impl OverviewModel {
    fn field_intent(&self, intent: TextFieldIntent) {
        if !self.editing.get() {
            return;
        }
        match intent {
            TextFieldIntent::Changed(_) => {}
            TextFieldIntent::Submitted(text) => (self.on_intent)(OverviewIntent::Commit { text }),
            TextFieldIntent::Cancelled => (self.on_intent)(OverviewIntent::Cancel),
        }
    }

    fn field_left(&self, text: String) {
        if self.closing.get() || !self.editing.get() {
            return;
        }
        (self.on_intent)(OverviewIntent::Leave { text });
    }

    /// Нажатие в обзоре снимает ввод с поля имени: поле отдаёт `Leave` раньше намерения нажатия.
    fn leave_field(&self) {
        if !self.editing.get() {
            return;
        }
        if let Some(field) = self.field.borrow().as_ref() {
            field.resign_focus();
        }
    }

    /// Поле имени закрывается: ввод уходит окну без намерения `Leave`.
    fn close_field(&self) {
        if !self.editing.replace(false) {
            return;
        }
        if let Some(field) = self.field.borrow().as_ref() {
            self.closing.set(true);
            field.resign_focus();
            self.closing.set(false);
            field.set_hidden(true);
        }
    }

    fn press(&self, id: String) {
        self.leave_field();
        (self.on_intent)(OverviewIntent::Press { id });
    }
}

/// Обзор проекта на главном потоке. Владелец держит один и переиспользует его: виды частей
/// берутся из запаса, лишние прячутся. Освобождение убирает его из иерархии.
pub struct ProjectOverview {
    view: View<OverviewView, OverviewModel>,
}

impl ProjectOverview {
    /// Обзор; `on_intent` получает нажатия и ввод поля имени на главном потоке изнутри AppKit и
    /// не должен синхронно менять обзор.
    pub fn new(
        app: &App,
        theme: &AppTheme,
        state: OverviewState,
        on_intent: impl Fn(OverviewIntent) + 'static,
    ) -> ProjectOverview {
        let mtm = app.mtm();
        let model = OverviewModel {
            id: ComponentId::next(),
            theme: Cell::new(*theme),
            state: RefCell::new(state),
            keyboard: Cell::new(false),
            field: RefCell::new(None),
            editing: Cell::new(false),
            closing: Cell::new(false),
            on_intent: Box::new(on_intent),
        };
        let view = View::new(&OVERVIEW_OWNER, model, "ProjectOverview.view", |owner| {
            OverviewView::new(mtm, owner)
        });
        let overview = ProjectOverview { view };
        overview.show_state();
        overview
    }

    pub fn id(&self) -> ComponentId {
        self.view.rust().id
    }

    pub fn state(&self) -> OverviewState {
        self.view.rust().state.borrow().clone()
    }

    /// Новое состояние. Смена курсора не пересобирает части.
    pub fn set_state(&self, state: OverviewState) {
        let model = self.view.rust();
        if *model.state.borrow() == state {
            return;
        }
        let same = model.state.borrow().same_parts(&state);
        model.state.replace(state);
        if same {
            self.view.view().doc().place_cursor();
        } else {
            self.show_state();
        }
        self.sync_field();
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        let model = self.view.rust();
        if model.theme.get() != *theme {
            model.theme.set(*theme);
            if let Some(field) = model.field.borrow().as_ref() {
                field.set_theme(theme);
            }
            self.apply_theme();
        }
    }

    /// Последний ввод окна — клавиатура: строка под курсором получает заливку курсора.
    pub fn set_keyboard(&self, keyboard: bool) {
        if self.view.rust().keyboard.replace(keyboard) != keyboard {
            self.view.view().doc().place_cursor();
        }
    }

    /// Прячет или показывает обзор без неявных анимаций. Спрятанный обзор закрывает поле имени.
    pub fn set_hidden(&self, hidden: bool) {
        let view = self.view.view();
        if view.isHidden() != hidden {
            without_actions(|| view.setHidden(hidden));
        }
        if hidden {
            self.view.rust().close_field();
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.view.view().isHidden()
    }

    /// Высота содержимого с полями по последней раскладке.
    pub fn content_height(&self) -> f64 {
        self.view.view().doc().ivars().height.get()
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        self.view.view()
    }

    /// Узлы `ui.inspect`, как [`ProjectOverview::inspect_keyed`] без ключей сверки.
    pub fn inspect(&self, id: &str, parent: Option<&str>) -> Vec<InspectNode> {
        self.inspect_keyed(id, parent, None)
    }

    /// Узлы `ui.inspect`: обзор `<id>`, название `<id>.title`, плашка `<id>.chip` с подписью
    /// `.label`, кнопка `<id>.button.<id кнопки>` с подписью `.label` и плашками клавиш
    /// `.key.<k>`, поле имени `<id>.field`, строка под названием `<id>.sub`, колонки
    /// `<id>.column.<n>`, линии `<id>.divider.<n>`, заголовки `<id>.section.<n>` с `.title` и
    /// `.detail`, заметки `<id>.note.<n>`, строки `<id>.row.<id строки>` (`selected` — строка под
    /// курсором) с `.icon` или `.status`, `.label`, `.sub` и `.trail`, заливка курсора
    /// `<id>.cursor`, пока она видна. Номера с единицы, сквозные через колонки. С ключом тела `ck`
    /// части получают ключи сверки (ADR-0037): `<ck>.title`, `<ck>.chip`, `<ck>.chip.label`,
    /// `<ck>.button`, `<ck>.button.label`, `<ck>.input`, `<ck>.sub`, `<ck>.divider.<n>`,
    /// `<ck>.section.<n>` с `.title` и `.detail`, `<ck>.note.<n>`, `<ck>.row.<n>` по порядку строк
    /// с `.icon`, `.status`, `.label`, `.sub` и `.trail`.
    pub fn inspect_keyed(
        &self,
        id: &str,
        parent: Option<&str>,
        ck: Option<&str>,
    ) -> Vec<InspectNode> {
        let root = self.view.view();
        let doc = root.doc();
        let parts = doc.ivars();
        let model = self.view.rust();
        let state = model.state.borrow();
        let keyed = |node: InspectNode, key: &str| match ck {
            Some(base) => node.with_ck(format!("{base}.{key}")),
            None => node,
        };
        let icon_ink = style::rgba(&layer::ns_color(model.theme.get().colors.text_2));
        let mut head = inspect::node(id, "ProjectOverview", parent, root, None, None);
        head.facts.label = Some(state.label.clone());
        let mut nodes = vec![head];
        let editing = model.editing.get();
        if !editing {
            nodes.push(keyed(
                inspect::typeset_node(&format!("{id}.title"), "Title", id, &parts.title),
                "title",
            ));
        }
        if let Some(field) = model.field.borrow().as_ref().filter(|_| editing) {
            let field_id = format!("{id}.field");
            let mut field_nodes = field.inspect(&field_id, Some(id));
            if let Some(first) = field_nodes.first_mut()
                && let Some(base) = ck
            {
                first.ck = Some(format!("{base}.input"));
            }
            nodes.append(&mut field_nodes);
        }
        if state.chip.is_some() {
            let chip = format!("{id}.chip");
            nodes.push(keyed(
                inspect::node(&chip, "Chip", Some(id), &parts.chip.0, None, None),
                "chip",
            ));
            nodes.push(keyed(
                inspect::typeset_node(&format!("{chip}.label"), "Label", &chip, &parts.chip.1),
                "chip.label",
            ));
        }
        if let Some(spec) = &state.button {
            let button = &parts.button;
            let node_id = format!("{id}.button.{}", spec.id);
            nodes.push(keyed(
                inspect::node(
                    &node_id,
                    "OverviewButton",
                    Some(id),
                    button,
                    Some(button.isEnabled()),
                    None,
                ),
                "button",
            ));
            nodes.push(keyed(
                inspect::typeset_node(
                    &format!("{node_id}.label"),
                    "Label",
                    &node_id,
                    button.label(),
                ),
                "button.label",
            ));
            for (place, key) in parts.keys.borrow().iter().enumerate() {
                nodes.push(key.node(&format!("{node_id}.key.{}", place + 1), &node_id));
            }
        }
        nodes.push(keyed(
            inspect::typeset_node(&format!("{id}.sub"), "Subtitle", id, &parts.sub),
            "sub",
        ));
        for (index, divider) in parts.dividers.borrow().iter().enumerate() {
            if divider.isHidden() {
                continue;
            }
            let n = index + 1;
            nodes.push(keyed(
                inspect::node(
                    &format!("{id}.divider.{n}"),
                    "Divider",
                    Some(id),
                    divider,
                    None,
                    None,
                ),
                &format!("divider.{n}"),
            ));
        }
        let sections = parts.sections.borrow();
        let notes = parts.notes.borrow();
        let rows = parts.rows.borrow();
        let slots = parts.slots.borrow();
        let (mut section_n, mut note_n, mut row_n) = (0, 0, 0);
        let all = state.columns.iter().flat_map(|column| &column.parts);
        for (part, slot) in all.zip(slots.iter().flatten()) {
            match (part, slot) {
                (OverviewPart::Section { title, count }, Slot::Section(at)) => {
                    let Some(views) = sections.get(*at) else {
                        continue;
                    };
                    section_n += 1;
                    let key = format!("section.{section_n}");
                    let node_id = format!("{id}.{key}");
                    let mut node = inspect::typeset_node(
                        &format!("{node_id}.title"),
                        "SectionTitle",
                        id,
                        &views.title,
                    );
                    // Название набрано прописными, имя узла — название как есть.
                    node.facts.label = Some(title.clone());
                    nodes.push(keyed(node, &format!("{key}.title")));
                    if count.is_some() {
                        nodes.push(keyed(
                            inspect::typeset_node(
                                &format!("{node_id}.detail"),
                                "SectionDetail",
                                id,
                                &views.count,
                            ),
                            &format!("{key}.detail"),
                        ));
                    }
                }
                (OverviewPart::Note { .. }, Slot::Note(at)) => {
                    let Some(field) = notes.get(*at) else {
                        continue;
                    };
                    note_n += 1;
                    let key = format!("note.{note_n}");
                    nodes.push(keyed(
                        inspect::typeset_node(&format!("{id}.{key}"), "Note", id, field),
                        &key,
                    ));
                }
                (OverviewPart::Row(row), Slot::Row(at)) => {
                    let Some(views) = rows.get(*at) else {
                        continue;
                    };
                    row_n += 1;
                    let key = format!("row.{row_n}");
                    let node_id = format!("{id}.row.{}", row.id);
                    let mut node =
                        inspect::node(&node_id, "OverviewRow", Some(id), &views.fill, None, None);
                    node.facts.label = Some(row.title.clone());
                    node.facts.selected = Some(state.selected.as_deref() == Some(&row.id));
                    nodes.push(keyed(node, &key));
                    match &row.glyph {
                        OverviewGlyph::Icon(name) => nodes.push(keyed(
                            inspect::node(
                                &format!("{node_id}.icon"),
                                "Icon",
                                Some(&node_id),
                                &views.icon,
                                None,
                                None,
                            )
                            .with_icon(name, ROW_ICON, icon_ink),
                            &format!("{key}.icon"),
                        )),
                        OverviewGlyph::Status(_) => nodes.push(keyed(
                            inspect::node(
                                &format!("{node_id}.status"),
                                "Status",
                                Some(&node_id),
                                &views.dot,
                                None,
                                None,
                            ),
                            &format!("{key}.status"),
                        )),
                        OverviewGlyph::None => {}
                    }
                    nodes.push(keyed(
                        inspect::typeset_node(
                            &format!("{node_id}.label"),
                            "Label",
                            &node_id,
                            &views.title,
                        ),
                        &format!("{key}.label"),
                    ));
                    if row.sub.is_some() {
                        nodes.push(keyed(
                            inspect::typeset_node(
                                &format!("{node_id}.sub"),
                                "Sub",
                                &node_id,
                                &views.sub,
                            ),
                            &format!("{key}.sub"),
                        ));
                    }
                    if row.trail.as_deref().is_some_and(|trail| !trail.is_empty()) {
                        nodes.push(keyed(
                            inspect::typeset_node(
                                &format!("{node_id}.trail"),
                                "Trail",
                                &node_id,
                                &views.trail,
                            ),
                            &format!("{key}.trail"),
                        ));
                    }
                }
                _ => {}
            }
        }
        if !parts.head_fill.isHidden() {
            nodes.push(inspect::node(
                &format!("{id}.cursor"),
                "Cursor",
                Some(id),
                &parts.head_fill,
                None,
                None,
            ));
        }
        nodes
    }

    /// Части по состоянию: виды берутся из запаса, лишние прячутся.
    fn show_state(&self) {
        let root = self.view.view();
        let doc = root.doc();
        let mtm = doc.mtm();
        let parts = doc.ivars();
        let state = self.view.rust().state.borrow();
        root.setAccessibilityLabel(Some(&NSString::from_str(&state.label)));
        parts
            .title
            .setStringValue(&NSString::from_str(&state.title));
        parts.sub.setStringValue(&NSString::from_str(&state.sub));
        match &state.chip {
            Some(text) => {
                parts.chip.0.setHidden(false);
                name_chip(&parts.chip.0, &parts.chip.1, text);
            }
            None => parts.chip.0.setHidden(true),
        }
        {
            let mut keys = parts.keys.borrow_mut();
            for badge in keys.iter() {
                badge.view().removeFromSuperview();
            }
            keys.clear();
            match &state.button {
                Some(spec) => {
                    parts.button.setHidden(false);
                    *keys = dress_small(&parts.button, spec);
                }
                None => parts.button.setHidden(true),
            }
        }
        let mut sections = parts.sections.borrow_mut();
        let mut notes = parts.notes.borrow_mut();
        let mut rows = parts.rows.borrow_mut();
        let mut dividers = parts.dividers.borrow_mut();
        let (mut section_at, mut note_at, mut row_at) = (0, 0, 0);
        let mut slots = Vec::new();
        for column in &state.columns {
            let mut column_slots = Vec::new();
            for part in &column.parts {
                match part {
                    OverviewPart::Section { title, count } => {
                        if sections.len() <= section_at {
                            let views = SectionViews {
                                title: single(mtm),
                                count: single(mtm),
                            };
                            doc.addSubview(&views.title);
                            doc.addSubview(&views.count);
                            sections.push(views);
                        }
                        let views = &sections[section_at];
                        views.title.setHidden(false);
                        views
                            .title
                            .setStringValue(&NSString::from_str(&title.to_uppercase()));
                        views.count.setHidden(count.is_none());
                        views
                            .count
                            .setStringValue(&NSString::from_str(count.as_deref().unwrap_or("")));
                        column_slots.push(Slot::Section(section_at));
                        section_at += 1;
                    }
                    OverviewPart::Note { text } => {
                        if notes.len() <= note_at {
                            let field = single(mtm);
                            doc.addSubview(&field);
                            notes.push(field);
                        }
                        let field = &notes[note_at];
                        field.setHidden(false);
                        field.setStringValue(&NSString::from_str(text));
                        column_slots.push(Slot::Note(note_at));
                        note_at += 1;
                    }
                    OverviewPart::Row(row) => {
                        if rows.len() <= row_at {
                            let views = row_views(mtm);
                            doc.addSubview(&views.fill);
                            for view in [
                                &*views.icon as &NSView,
                                &views.dot,
                                &views.title,
                                &views.sub,
                                &views.trail,
                            ] {
                                views.fill.addSubview(view);
                            }
                            rows.push(views);
                        }
                        let views = &rows[row_at];
                        views.fill.setHidden(false);
                        views.fill.setAccessibilityElement(true);
                        // SAFETY: роль доступности — неизменяемая константа AppKit.
                        views
                            .fill
                            .setAccessibilityRole(Some(unsafe { NSAccessibilityButtonRole }));
                        views
                            .fill
                            .setAccessibilityLabel(Some(&NSString::from_str(&row.title)));
                        views
                            .icon
                            .setHidden(!matches!(row.glyph, OverviewGlyph::Icon(_)));
                        views
                            .dot
                            .setHidden(!matches!(row.glyph, OverviewGlyph::Status(_)));
                        views.title.setHidden(false);
                        views.title.setStringValue(&NSString::from_str(&row.title));
                        views.sub.setHidden(row.sub.is_none());
                        views
                            .sub
                            .setStringValue(&NSString::from_str(row.sub.as_deref().unwrap_or("")));
                        views.trail.setHidden(row.trail.is_none());
                        views.trail.setStringValue(&NSString::from_str(
                            row.trail.as_deref().unwrap_or(""),
                        ));
                        column_slots.push(Slot::Row(row_at));
                        row_at += 1;
                    }
                }
            }
            slots.push(column_slots);
        }
        for views in sections.iter().skip(section_at) {
            views.title.setHidden(true);
            views.count.setHidden(true);
        }
        for field in notes.iter().skip(note_at) {
            field.setHidden(true);
        }
        for views in rows.iter().skip(row_at) {
            views.hide();
        }
        let joints = state.columns.len().saturating_sub(1);
        while dividers.len() < joints {
            let line = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
            layered(&line);
            doc.addSubview(&line);
            dividers.push(line);
        }
        for (index, line) in dividers.iter().enumerate() {
            line.setHidden(index >= joints);
        }
        parts.slots.replace(slots);
        drop((sections, notes, rows, dividers, state));
        self.apply_theme();
    }

    /// Шрифты, цвета и набор по теме; затем части встают на место.
    fn apply_theme(&self) {
        let root = self.view.view();
        let doc = root.doc();
        let model = self.view.rust();
        let theme = model.theme.get();
        let colors = &theme.colors;
        let sizes = &theme.metrics.font;
        let state = model.state.borrow();
        let parts = doc.ivars();
        // SAFETY: веса шрифта — неизменяемые константы AppKit.
        let (regular, semibold) = unsafe { (NSFontWeightRegular, NSFontWeightSemibold) };
        let font = |size, weight| NSFont::systemFontOfSize_weight(size, weight);
        let set = |field: &NSTextField, font: &NSFont, color, kern: f64| {
            let color = layer::ns_color(color);
            field.setFont(Some(font));
            field.setTextColor(Some(&color));
            let text = field.stringValue().to_string();
            field.setAttributedStringValue(&style::typeset_text(&text, font, &color, kern));
        };
        set(&parts.title, &font(sizes.large, semibold), colors.text, 0.0);
        set(&parts.sub, &font(sizes.body, regular), colors.text_2, 0.0);
        if let Some(text) = &state.chip {
            paint_chip(&parts.chip.0, &parts.chip.1, text, &theme);
        }
        if let Some(spec) = &state.button {
            paint_small(&parts.button, spec.kind, &parts.keys.borrow(), &theme);
        }
        let caption = font(sizes.caption, semibold);
        let small = font(sizes.small, regular);
        let body = font(sizes.body, regular);
        let cap = font(sizes.caption, regular);
        for views in parts.sections.borrow().iter() {
            set(
                &views.title,
                &caption,
                colors.text_3,
                SECTION_KERN * sizes.caption,
            );
            set(&views.count, &small, colors.text_3, 0.0);
        }
        for field in parts.notes.borrow().iter() {
            set(field, &body, colors.text_2, 0.0);
        }
        let rows = parts.rows.borrow();
        let slots = parts.slots.borrow();
        let all = state.columns.iter().flat_map(|column| &column.parts);
        for (part, slot) in all.zip(slots.iter().flatten()) {
            let (OverviewPart::Row(row), Slot::Row(at)) = (part, slot) else {
                continue;
            };
            let Some(views) = rows.get(*at) else {
                continue;
            };
            set(&views.title, &body, colors.text, 0.0);
            set(&views.sub, &cap, colors.text_3, 0.0);
            set(&views.trail, &small, colors.text_3, 0.0);
            match &row.glyph {
                OverviewGlyph::Icon(name) => {
                    let image = icon::colored(
                        name,
                        ROW_ICON,
                        colors.text_2,
                        colors.text_2,
                        &NSString::from_str(""),
                    );
                    views.icon.setImage(Some(&image));
                }
                OverviewGlyph::Status(tone) => {
                    let ink = match tone {
                        OverviewTone::Wait => colors.status_warn,
                        OverviewTone::Error => colors.status_error,
                    };
                    if let Some(dot) = views.dot.layer() {
                        without_actions(|| {
                            layer::set_fill(&dot, ink);
                            layer::set_radius(&dot, DOT / 2.0);
                        });
                    }
                }
                OverviewGlyph::None => {}
            }
        }
        for line in parts.dividers.borrow().iter() {
            if let Some(fill) = line.layer() {
                without_actions(|| layer::set_fill(&fill, colors.line));
            }
        }
        drop((rows, slots, state));
        doc.place();
    }

    /// Поле имени приводится к состоянию: открытое состояние открывает его с названием и отдаёт
    /// ему ввод, закрытое — закрывает без намерения `Leave`.
    fn sync_field(&self) {
        let model = self.view.rust();
        let (label, title) = {
            let state = model.state.borrow();
            (state.edit.clone(), state.title.clone())
        };
        let Some(label) = label else {
            model.close_field();
            self.view.view().doc().place();
            return;
        };
        let doc = self.view.view().doc();
        if model.field.borrow().is_none() {
            let (on_intent, on_left) = (
                self.view.callback("ProjectOverview.field"),
                self.view.callback("ProjectOverview.field.left"),
            );
            let field = TextField::inline(
                &App::at(doc.mtm()),
                &model.theme.get(),
                &title,
                &label,
                move |intent| {
                    on_intent.call(|model| model.field_intent(intent));
                },
                move |text| {
                    on_left.call(|model| model.field_left(text));
                },
            );
            doc.addSubview(field.ns_view());
            model.field.replace(Some(field));
        }
        let fresh = !model.editing.replace(true);
        let field = model.field.borrow();
        let Some(field) = field.as_ref() else {
            return;
        };
        if fresh {
            field.set_label(&label);
            field.set_state(TextFieldState {
                value: title,
                placeholder: String::new(),
                editable: true,
            });
        }
        field.set_hidden(false);
        doc.place();
        if fresh {
            if !field.is_editing() {
                field.focus();
            }
            field.select_all();
        }
    }
}

fn row_views(mtm: MainThreadMarker) -> RowViews {
    let fill = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
    layered(&fill);
    let dot = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
    layered(&dot);
    RowViews {
        fill,
        icon: NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO),
        dot,
        title: single(mtm),
        sub: single(mtm),
        trail: single(mtm),
    }
}

/// Ширина набора поля с его межбуквенным интервалом.
fn typeset(field: &NSTextField) -> f64 {
    if field.stringValue().length() == 0 {
        return 0.0;
    }
    objc2_app_kit::NSAttributedStringNSStringDrawing::size(&*field.attributedStringValue()).width
}

/// Набранная строка в месте `room` (`span` прототипа): ширина набора, не больше места.
fn typeset_line(field: &NSTextField, room: Frame) -> Frame {
    Frame::new(room.x, room.y, typeset(field).min(room.width), room.height)
}

/// Подпись в месте `slot` части с началом `origin`: по середине его высоты.
fn put(field: &NSTextField, host: &NSView, slot: Frame) {
    field.setFrame(style::label_field_rect(host, centered(field, slot)));
}

struct DocIvars {
    _live: Live,
    owner: Callback<OverviewModel>,
    /// Заливка курсора строки названия.
    head_fill: Retained<NSView>,
    title: Retained<NSTextField>,
    chip: (Retained<NSView>, Retained<NSTextField>),
    button: Retained<PushButton>,
    keys: RefCell<Vec<KeyBadge>>,
    sub: Retained<NSTextField>,
    sections: RefCell<Vec<SectionViews>>,
    notes: RefCell<Vec<Retained<NSTextField>>>,
    rows: RefCell<Vec<RowViews>>,
    dividers: RefCell<Vec<Retained<NSView>>>,
    /// Вид каждой части по колонкам.
    slots: RefCell<Vec<Vec<Slot>>>,
    /// Кадры строк по их id последней раскладки.
    placed: RefCell<Vec<(String, Frame)>>,
    /// Кадр строки названия последней раскладки.
    head: Cell<Frame>,
    height: Cell<f64>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioProjectOverviewDoc"]
    #[ivars = DocIvars]
    struct OverviewDoc;

    impl OverviewDoc {
        // SAFETY: селектор и результат — как у `isFlipped` NSView.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // SAFETY: селектор и аргумент — как у `mouseDown:` NSResponder. Щелчок по строке нажимает
        // её; first responder обзор не берёт.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            let hit = self
                .ivars()
                .placed
                .borrow()
                .iter()
                .find(|(_, frame)| {
                    point.x >= frame.x
                        && point.x < frame.x + frame.width
                        && point.y >= frame.y
                        && point.y < frame.y + frame.height
                })
                .map(|(id, _)| id.clone());
            if let Some(id) = hit {
                self.ivars().owner.call(|model| model.press(id));
            }
        }

        // SAFETY: действие AppKit: один аргумент-отправитель, результата нет. Отправитель —
        // кнопка строки названия.
        #[unsafe(method(overviewAction:))]
        fn overview_action(&self, _sender: Option<&AnyObject>) {
            self.ivars().owner.call(|model| {
                let id = model.state.borrow().button.as_ref().map(|button| button.id.clone());
                if let Some(id) = id {
                    model.press(id);
                }
            });
        }
    }
);

impl OverviewDoc {
    fn new(mtm: MainThreadMarker, owner: Callback<OverviewModel>) -> Retained<OverviewDoc> {
        let head_fill = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        layered(&head_fill);
        head_fill.setHidden(true);
        let button = PushButton::with_focus(mtm, "", false);
        let this = OverviewDoc::alloc(mtm).set_ivars(DocIvars {
            _live: OVERVIEW_DOC.live(),
            owner,
            head_fill,
            title: single(mtm),
            chip: new_chip(mtm),
            button,
            keys: RefCell::new(Vec::new()),
            sub: single(mtm),
            sections: RefCell::new(Vec::new()),
            notes: RefCell::new(Vec::new()),
            rows: RefCell::new(Vec::new()),
            dividers: RefCell::new(Vec::new()),
            slots: RefCell::new(Vec::new()),
            placed: RefCell::new(Vec::new()),
            head: Cell::new(Frame::new(0.0, 0.0, 0.0, 0.0)),
            height: Cell::new(2.0 * PAD_Y),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<OverviewDoc> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        let parts = view.ivars();
        for part in [
            &*parts.head_fill,
            &parts.title,
            &*parts.chip.0,
            &parts.button,
            &parts.sub,
        ] {
            view.addSubview(part);
        }
        // SAFETY: цель — вид обзора, кнопка — его подвид и живёт не дольше него; селектор объявлен
        // у класса обзора с сигнатурой действия контрола.
        unsafe {
            let control: &NSControl = &parts.button;
            control.setTarget(Some(&view));
            control.setAction(Some(sel!(overviewAction:)));
        }
        view
    }

    /// Части по [`overview_layout`] для ширины `width` и видимой высоты `visible`: высота вида —
    /// не меньше видимой.
    fn place_in(&self, width: f64, visible: f64) {
        let parts = self.ivars();
        let Some((theme, state, editing)) = parts.owner.call(|model| {
            (
                model.theme.get(),
                model.state.borrow().clone(),
                model.editing.get(),
            )
        }) else {
            return;
        };
        let lines = OverviewLines::of(&theme);
        let title_size = parts.button.title_size();
        let keys = parts.keys.borrow();
        let head = HeadSizes {
            title: typeset(&parts.title),
            chip: state
                .chip
                .as_ref()
                .map(|_| chip_typeset_width(&parts.chip.1)),
            button: state
                .button
                .as_ref()
                .map(|spec| small_width(spec.kind, title_size.width, &keys)),
        };
        let columns: Vec<(Option<f64>, Vec<PartSize>)> = state
            .columns
            .iter()
            .map(|column| {
                (
                    column.width,
                    column.parts.iter().map(PartSize::of).collect(),
                )
            })
            .collect();
        let frames = overview_layout(width, lines, head, &columns);
        parts.height.set(frames.height);
        let size = NSSize::new(width, frames.height.max(visible));
        if self.frame().size != size {
            self.setFrameSize(size);
        }
        let aligned = |frame: Frame| {
            self.backingAlignedRect_options(
                ns_rect(frame),
                NSAlignmentOptions::AlignAllEdgesNearest,
            )
        };
        parts.head.set(frames.head);
        parts.title.setHidden(editing);
        put(&parts.title, self, frames.title);
        if let Some(field) = parts
            .owner
            .call(|model| {
                model
                    .field
                    .borrow()
                    .as_ref()
                    .map(|field| field.ns_view().retain())
            })
            .flatten()
        {
            // Поле имени занимает место названия до плашки и кнопки.
            let end = frames
                .chip
                .or(frames.button)
                .map_or(frames.head.x + frames.head.width, |next| next.x - HEAD_GAP);
            field.setFrame(aligned(Frame::new(
                frames.head.x,
                frames.head.y,
                (end - frames.head.x).max(0.0),
                frames.head.height,
            )));
        }
        if let Some(frame) = frames.chip {
            parts.chip.0.setFrame(aligned(frame));
            place_chip(&parts.chip.0, &parts.chip.1, frame.width);
        }
        if let Some(frame) = frames.button {
            parts.button.setFrame(aligned(frame));
            place_small(
                &parts.button,
                state
                    .button
                    .as_ref()
                    .map_or(crate::button::ButtonKind::Plain, |spec| spec.kind),
                title_size,
                &keys,
            );
        }
        put(&parts.sub, self, typeset_line(&parts.sub, frames.sub));
        for (line, frame) in parts.dividers.borrow().iter().zip(&frames.dividers) {
            line.setFrame(aligned(*frame));
        }
        for (index, line) in parts.dividers.borrow().iter().enumerate() {
            line.setHidden(index >= frames.dividers.len());
        }
        let sections = parts.sections.borrow();
        let notes = parts.notes.borrow();
        let rows = parts.rows.borrow();
        let slots = parts.slots.borrow();
        let mut placed = Vec::new();
        for ((column, column_slots), column_frames) in
            state.columns.iter().zip(slots.iter()).zip(&frames.parts)
        {
            for ((part, slot), frame) in column.parts.iter().zip(column_slots).zip(column_frames) {
                match (part, slot) {
                    (OverviewPart::Section { .. }, Slot::Section(at)) => {
                        let Some(views) = sections.get(*at) else {
                            continue;
                        };
                        let count = typeset(&views.count);
                        let right = frame.x + frame.width - SECTION_PAD;
                        put(
                            &views.count,
                            self,
                            Frame::new(right - count, frame.y, count, frame.height),
                        );
                        let room = (frame.width - 2.0 * SECTION_PAD - count - ROW_GAP).max(0.0);
                        put(
                            &views.title,
                            self,
                            Frame::new(
                                frame.x + SECTION_PAD,
                                frame.y,
                                typeset(&views.title).min(room),
                                frame.height,
                            ),
                        );
                    }
                    (OverviewPart::Note { .. }, Slot::Note(at)) => {
                        if let Some(field) = notes.get(*at) {
                            let room = Frame::new(
                                frame.x + NOTE_PAD,
                                frame.y + NOTE_PAD,
                                (frame.width - 2.0 * NOTE_PAD).max(0.0),
                                lines.body,
                            );
                            put(field, self, typeset_line(field, room));
                        }
                    }
                    (OverviewPart::Row(row), Slot::Row(at)) => {
                        let Some(views) = rows.get(*at) else {
                            continue;
                        };
                        views.fill.setFrame(aligned(*frame));
                        placed.push((row.id.clone(), *frame));
                        let trail = row.trail.as_ref().map(|_| typeset(&views.trail));
                        let slots = overview_row_slots(
                            (frame.width, frame.height),
                            lines,
                            !matches!(row.glyph, OverviewGlyph::None),
                            row.sub.is_some(),
                            trail,
                        );
                        if let Some(glyph) = slots.glyph {
                            let icon = Frame::new(
                                glyph.x + (GLYPH - ROW_ICON) / 2.0,
                                glyph.y + (GLYPH - ROW_ICON) / 2.0,
                                ROW_ICON,
                                ROW_ICON,
                            );
                            views.icon.setFrame(ns_rect(flip(icon, frame.height)));
                            let dot = Frame::new(
                                glyph.x + (GLYPH - DOT) / 2.0,
                                glyph.y + (GLYPH - DOT) / 2.0,
                                DOT,
                                DOT,
                            );
                            views.dot.setFrame(ns_rect(flip(dot, frame.height)));
                        }
                        put_in(&views.title, &views.fill, slots.title, frame.height);
                        if let Some(sub) = slots.sub {
                            put_in(&views.sub, &views.fill, sub, frame.height);
                        }
                        if let Some(trail) = slots.trail {
                            put_in(&views.trail, &views.fill, trail, frame.height);
                        }
                    }
                    _ => {}
                }
            }
        }
        parts.placed.replace(placed);
        drop((keys, sections, notes, rows, slots));
        self.place_cursor();
    }

    fn place(&self) {
        let Some(scroll) = self.enclosingScrollView() else {
            return;
        };
        let size = scroll.contentSize();
        self.place_in(size.width, size.height);
    }

    /// Заливка курсора под строкой владельца, пока последний ввод — клавиатура (`.row.on`).
    fn place_cursor(&self) {
        let parts = self.ivars();
        let Some((theme, selected, head_id)) = parts.owner.call(|model| {
            let state = model.state.borrow();
            let selected = state.selected.clone().filter(|_| model.keyboard.get());
            (model.theme.get(), selected, state.head.clone())
        }) else {
            return;
        };
        let paint = |view: &NSView, on: bool| {
            if let Some(fill) = view.layer() {
                without_actions(|| {
                    if on {
                        layer::set_fill(&fill, theme.colors.selection);
                    } else {
                        fill.setBackgroundColor(None);
                    }
                    layer::set_radius(&fill, theme.metrics.radius.row);
                });
            }
        };
        let rows = parts.rows.borrow();
        let placed = parts.placed.borrow();
        for (views, (id, _)) in rows.iter().zip(placed.iter()) {
            paint(&views.fill, selected.as_deref() == Some(id.as_str()));
        }
        let on_head = selected.is_some() && selected.as_deref() == Some(head_id.as_str());
        let head = parts.head.get();
        without_actions(|| {
            parts.head_fill.setFrame(ns_rect(Frame::new(
                head.x - ROW_MARGIN,
                head.y,
                head.width + 2.0 * ROW_MARGIN,
                head.height,
            )));
            parts.head_fill.setHidden(!on_head);
        });
        paint(&parts.head_fill, on_head);
    }
}

/// Кадр в части высотой `height` с началом снизу: части строки — подвиды вида без переворота оси.
fn flip(frame: Frame, height: f64) -> Frame {
    Frame::new(
        frame.x,
        height - frame.y - frame.height,
        frame.width,
        frame.height,
    )
}

/// Подпись в месте `slot` строки высотой `height`: строка — вид без переворота оси.
fn put_in(field: &NSTextField, host: &NSView, slot: Frame, height: f64) {
    let centered = centered(field, slot);
    field.setFrame(style::label_field_rect(host, flip(centered, height)));
}

struct ViewIvars {
    _live: Live,
    scroll: Retained<NSScrollView>,
    doc: Retained<OverviewDoc>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioProjectOverview"]
    #[ivars = ViewIvars]
    struct OverviewView;

    impl OverviewView {
        // SAFETY: селектор и результат — как у `isFlipped` NSView.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // SAFETY: селектор и аргумент — как у `resizeSubviewsWithOldSize:` NSView: новый размер
        // места от владельца ставит прокрутку и части на место без ожидания прохода раскладки.
        #[unsafe(method(resizeSubviewsWithOldSize:))]
        fn resize_subviews_with_old_size(&self, old_size: NSSize) {
            // SAFETY: `resizeSubviewsWithOldSize:` у NSView с тем же размером.
            let _: () = unsafe { msg_send![super(self), resizeSubviewsWithOldSize: old_size] };
            let parts = self.ivars();
            parts.scroll.setFrame(self.bounds());
            parts.doc.place();
        }
    }
);

impl OverviewView {
    fn new(mtm: MainThreadMarker, owner: Callback<OverviewModel>) -> Retained<OverviewView> {
        let doc = OverviewDoc::new(mtm, owner);
        let scroll = NSScrollView::new(mtm);
        scroll.setWantsLayer(true);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        scroll.setHasHorizontalScroller(false);
        scroll.setAutohidesScrollers(true);
        scroll.contentView().setDrawsBackground(false);
        scroll.setDocumentView(Some(&doc));
        let this = OverviewView::alloc(mtm).set_ivars(ViewIvars {
            _live: OVERVIEW_VIEW.live(),
            scroll,
            doc,
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<OverviewView> = unsafe {
            msg_send![super(this), initWithFrame: NSRect::new(NSPoint::ZERO, NSSize::new(2.0 * PAD_X, 2.0 * PAD_Y))]
        };
        view.addSubview(&view.ivars().scroll);
        view.setAccessibilityElement(true);
        // SAFETY: роль доступности — неизменяемая константа AppKit.
        view.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
        view
    }

    fn doc(&self) -> &OverviewDoc {
        &self.ivars().doc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINES: OverviewLines = OverviewLines {
        body: 18.0,
        caption: 14.0,
        row: 26.0,
    };

    fn head(title: f64) -> HeadSizes {
        HeadSizes {
            title,
            chip: None,
            button: None,
        }
    }

    /// Поле 880 по центру, поля 18 и 20; строка названия 26, под ней строка текста и отступ 12.
    #[test]
    fn block_is_centered_up_to_880_points_with_its_paddings() {
        let frames = overview_layout(1000.0, LINES, head(120.0), &[]);
        assert_eq!(frames.head, Frame::new(80.0, 18.0, 840.0, 26.0));
        assert_eq!(frames.title, Frame::new(80.0, 18.0, 120.0, 26.0));
        assert_eq!(frames.sub, Frame::new(80.0, 44.0, 840.0, 18.0));
        assert_eq!(frames.height, 44.0 + 18.0 + 12.0 + 18.0);
        let narrow = overview_layout(500.0, LINES, head(120.0), &[]);
        assert_eq!(narrow.head, Frame::new(20.0, 18.0, 460.0, 26.0));
    }

    /// Плашка и малая кнопка идут за названием через 8 по середине строки 26; длинное название
    /// уступает им место.
    #[test]
    fn chip_and_button_follow_the_title_and_squeeze_it() {
        let sizes = HeadSizes {
            title: 100.0,
            chip: Some(50.0),
            button: Some(80.0),
        };
        let frames = overview_layout(600.0, LINES, sizes, &[]);
        assert_eq!(frames.chip, Some(Frame::new(128.0, 21.0, 50.0, 20.0)));
        assert_eq!(frames.button, Some(Frame::new(186.0, 20.0, 80.0, 22.0)));
        let long = HeadSizes {
            title: 1000.0,
            ..sizes
        };
        let frames = overview_layout(600.0, LINES, long, &[]);
        // Место 560: 560 − (8 + 50) − (8 + 80) = 414.
        assert_eq!(frames.title.width, 414.0);
        assert_eq!(frames.button.unwrap().x + 80.0, 580.0);
    }

    /// Колонка без ширины берёт место, оставшееся от колонки 300 и линии; линия во всю высоту
    /// более высокой колонки. Заголовок — отступ 4 и 30, строка с подписью — 42, без неё — 28,
    /// заметка — 42; строки отступают от краёв колонки на 4.
    #[test]
    fn columns_share_the_room_and_the_divider_spans_the_taller_one() {
        let left = vec![
            PartSize::Section,
            PartSize::Note,
            PartSize::Section,
            PartSize::Row { sub: true },
            PartSize::Row { sub: false },
        ];
        let right = vec![PartSize::Section, PartSize::Section];
        let frames = overview_layout(
            1000.0,
            LINES,
            head(10.0),
            &[(None, left), (Some(300.0), right)],
        );
        let top = 18.0 + 26.0 + 18.0 + 12.0;
        assert_eq!(
            frames.columns[0],
            Frame::new(80.0, top, 539.0, 34.0 + 42.0 + 34.0 + 42.0 + 28.0)
        );
        assert_eq!(frames.dividers, [Frame::new(619.0, top, 1.0, 180.0)]);
        assert_eq!(frames.columns[1], Frame::new(620.0, top, 300.0, 68.0));
        assert_eq!(frames.parts[0][0], Frame::new(80.0, top + 4.0, 539.0, 30.0));
        assert_eq!(
            frames.parts[0][1],
            Frame::new(80.0, top + 34.0, 539.0, 42.0)
        );
        assert_eq!(
            frames.parts[0][3],
            Frame::new(84.0, top + 110.0, 531.0, 42.0)
        );
        assert_eq!(
            frames.parts[0][4],
            Frame::new(84.0, top + 152.0, 531.0, 28.0)
        );
        assert_eq!(
            frames.parts[1][1],
            Frame::new(620.0, top + 38.0, 300.0, 30.0)
        );
        assert_eq!(frames.height, top + 180.0 + 18.0);
    }

    /// Узкое поле: колонка без ширины уже 300 — колонки идут одна под другой во всю ширину, без
    /// линии; при нулевой ширине кадры не отрицательны.
    #[test]
    fn narrow_room_stacks_the_columns_and_frames_stay_non_negative() {
        let columns = [
            (None, vec![PartSize::Section, PartSize::Row { sub: false }]),
            (Some(300.0), vec![PartSize::Section]),
        ];
        let frames = overview_layout(600.0, LINES, head(10.0), &columns);
        let top = 74.0;
        assert!(frames.dividers.is_empty());
        assert_eq!(frames.columns[0], Frame::new(20.0, top, 560.0, 62.0));
        assert_eq!(frames.columns[1], Frame::new(20.0, top + 62.0, 560.0, 34.0));
        assert_eq!(
            frames.parts[1][0],
            Frame::new(20.0, top + 66.0, 560.0, 30.0)
        );
        assert_eq!(frames.height, top + 96.0 + 18.0);
        // Шире 641 — рядом: 641 − 40 − 301 = 300.
        assert_eq!(
            overview_layout(641.0, LINES, head(10.0), &columns)
                .dividers
                .len(),
            1
        );
        let frames = overview_layout(0.0, LINES, head(10.0), &columns);
        for frame in frames
            .parts
            .iter()
            .flatten()
            .chain([&frames.title, &frames.head])
        {
            assert!(frame.width >= 0.0 && frame.height >= 0.0, "{frame:?}");
        }
    }

    /// Строка: знак 16 у поля 8, текст через 8, подпись под названием, справа текст у поля 8;
    /// без знака название начинается у поля.
    #[test]
    fn row_slots_put_the_glyph_texts_and_trail_in_place() {
        let slots = overview_row_slots((400.0, 42.0), LINES, true, true, Some(30.0));
        assert_eq!(slots.glyph, Some(Frame::new(8.0, 13.0, 16.0, 16.0)));
        assert_eq!(slots.trail, Some(Frame::new(362.0, 12.0, 30.0, 18.0)));
        assert_eq!(slots.title, Frame::new(32.0, 5.0, 322.0, 18.0));
        assert_eq!(slots.sub, Some(Frame::new(32.0, 23.0, 322.0, 14.0)));
        let slots = overview_row_slots((400.0, 28.0), LINES, false, false, None);
        assert_eq!(slots.glyph, None);
        assert_eq!(slots.title, Frame::new(8.0, 5.0, 384.0, 18.0));
        assert_eq!(slots.sub, None);
        let tight = overview_row_slots((20.0, 28.0), LINES, true, false, Some(30.0));
        assert!(tight.title.width >= 0.0);
        // Пустой текст справа (`.row-r` без текста) держит зазор: строка 439 — название 391.
        let empty = overview_row_slots((439.0, 28.0), LINES, true, false, Some(0.0));
        assert_eq!(empty.title, Frame::new(32.0, 5.0, 391.0, 18.0));
    }

    #[test]
    fn part_heights_follow_the_prototype() {
        assert_eq!(part_height(PartSize::Section, LINES), 34.0);
        assert_eq!(part_height(PartSize::Note, LINES), 42.0);
        assert_eq!(part_height(PartSize::Row { sub: true }, LINES), 42.0);
        assert_eq!(part_height(PartSize::Row { sub: false }, LINES), 28.0);
        let tight = OverviewLines {
            body: 14.0,
            ..LINES
        };
        assert_eq!(part_height(PartSize::Row { sub: false }, tight), 26.0);
    }
}
