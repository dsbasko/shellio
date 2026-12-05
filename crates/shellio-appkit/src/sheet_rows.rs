//! Строки тела sheet — `.sec`, `.row.quiet`, `.pad` и `.opt` прототипа в `.sheet-b` (`K.sec`,
//! `K.row`, `K.pad`, `K.radio`, `K.toggle`): заголовок раздела с числом справа, строка со значком,
//! названием, подписью под ним и текстом или малой кнопкой справа, текст в поле 12, выбор с радио
//! или переключателем. Курсора
//! строки не держат: нажимаются выбор и малая кнопка строки. Чистая часть — раскладка [`sheet_rows_layout`] и намерение
//! [`rows_intent`], вид — [`SheetRows`] в содержимом тела sheet.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityCheckBoxRole, NSAccessibilityRadioButtonRole,
    NSAccessibilityStaticTextRole, NSControl, NSFont, NSFontWeightMedium, NSFontWeightRegular,
    NSFontWeightSemibold, NSImageView, NSLineBreakMode, NSTextAlignment, NSTextField, NSView,
};
use objc2_foundation::{NSRect, NSString};
use shellio_theme::AppTheme;

use crate::button::{ButtonKind, ButtonPress, ButtonSize, HoverFill, PushButton, button_paint};
use crate::chrome_bar::Frame;
use crate::crumb_bar::{centered, place_small, single, small_width};
use crate::icon;
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::overview::{
    GLYPH, OverviewLines, ROW_GAP, ROW_ICON, SECTION_HEIGHT, SECTION_KERN, SECTION_MARGIN,
    SECTION_PAD, overview_row_slots,
};
use crate::own::{Callback, Detach, bind_target};
use crate::panel_stub::{layered, lined_text};
use crate::piece::ns_rect;
use crate::popover_rows::{ROW_MARGIN, ROW_PAD_Y, put_in, typeset};
use crate::sheet_folders::SheetFolders;
use crate::sheet_form::{SheetForm, SheetFormButton, SheetFormIntent};
use crate::sheet_record::SheetRecord;
use crate::style;

/// Поля `.opt`: `padding: 8px 10px`, `gap: 10px`, `border-radius: 8px` (`prototype/css/app.css`,
/// `.opt`); радиуса 8 среди токенов нет.
const OPT_PAD_Y: f64 = 8.0;
const OPT_PAD_X: f64 = 10.0;
const OPT_GAP: f64 = 10.0;
const OPT_RADIUS: f64 = 8.0;
/// Поле над отделённым выбором.
const OPT_SPACE: f64 = 8.0;
/// `.radio`: круг 14 с внутренней линией 1,25 цветом `text-3`, выбранный — 4,5 цветом `nav-chip`.
const RADIO: f64 = 14.0;
const RADIO_LINE: f64 = 1.25;
const RADIO_LINE_ON: f64 = 4.5;
/// `.toggle`: дорожка 30 × 18 с радиусом 9, ручка 14 в 2 от края, включённая сдвинута на 12.
const TOGGLE: (f64, f64) = (30.0, 18.0);
const KNOB: f64 = 14.0;
const KNOB_INSET: f64 = 2.0;
const KNOB_SHIFT: f64 = 12.0;
/// Недоступный выбор приглушён, как недоступная кнопка (`.opt.dis { opacity: .45 }`).
const OPTION_DISABLED_ALPHA: f64 = 0.45;
/// Поле текста `.pad { padding: 12px }`.
const PAD_INSET: f64 = 12.0;

/// Строка `.row.quiet` тела sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetRow {
    /// Id строки в имени узла `ui.inspect`.
    pub id: String,
    /// Значок набора прототипа (`.row-g`, 15 в месте 16) цветом `text-2`.
    pub icon: Option<String>,
    pub title: String,
    /// Подпись под названием (`.row-s`).
    pub sub: Option<String>,
    /// Текст справа (`.row-r`). Пустой текст держит место справа с зазором, узла не даёт.
    pub trail: Option<String>,
    /// Малая кнопка справа (`K.btn` с `small` в `.row-r`) вместо текста. Нажатие —
    /// [`SheetFormIntent::RowButton`] с id строки и номером 0.
    pub button: Option<SheetFormButton>,
}

/// Контрол выбора слева от названия.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionControl {
    /// `.radio`: один из группы.
    Radio,
    /// `.toggle`: включено или выключено.
    Toggle,
}

impl OptionControl {
    /// Ширина и высота контрола.
    #[must_use]
    pub fn size(self) -> (f64, f64) {
        match self {
            Self::Radio => (RADIO, RADIO),
            Self::Toggle => TOGGLE,
        }
    }
}

/// Выбор `.opt` тела sheet: радио или переключатель, название `b` и подпись `.s` под ним, которая
/// переносится по ширине. Нажатие доступного — [`SheetFormIntent::RowButton`] с id выбора и номером 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetOption {
    /// Id выбора в имени узла `ui.inspect`.
    pub id: String,
    pub title: String,
    pub sub: Option<String>,
    /// Выбран или включён (`.opt.on`, `.radio.on`, `.toggle.on`).
    pub on: bool,
    pub control: OptionControl,
    /// Недоступный выбор (`.opt.dis`) приглушён, не нажимается и объясняет себя подсказкой `help`.
    pub enabled: bool,
    pub help: Option<String>,
    /// Выбор отделён от предыдущего полем 8 (`margin-top: 8px`).
    pub spaced: bool,
}

impl SheetOption {
    /// Поле над выбором.
    fn space(&self) -> f64 {
        if self.spaced { OPT_SPACE } else { 0.0 }
    }
}

/// Часть тела sheet сверху вниз.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SheetPart {
    /// Заголовок `.sec`, набранный прописными, с числом справа (`.sec-r`).
    Section {
        title: String,
        count: Option<String>,
    },
    Row(SheetRow),
    /// Текст `K.pad` во всю ширину с полем 12: одна строка набором `t-body` цветом `text`.
    Pad {
        text: String,
    },
    Option(SheetOption),
}

/// Межстрочные интервалы строк тела sheet: строки — как у обзора, подпись выбора — `--lh-sm`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetLines {
    pub rows: OverviewLines,
    pub small: f64,
}

/// Тело sheet: место под компонент владельца ([`crate::Sheet::set_body`]) высотой содержимого,
/// строки самого sheet, высоту которых даёт их раскладка, форма самого sheet, форма папок или
/// запись сочетания.
#[derive(Debug, Clone, PartialEq)]
pub enum SheetBodyContent {
    Blank(f64),
    Parts(Vec<SheetPart>),
    Form(SheetForm),
    Folders(SheetFolders),
    Record(SheetRecord),
}

impl SheetBodyContent {
    /// Высота содержимого тела без полей при межстрочных интервалах `lines`. У форм и записи набор
    /// примечания и ширины кнопок меряет вид sheet: здесь их высоты нет.
    #[must_use]
    pub fn height(&self, lines: SheetLines) -> Option<f64> {
        match self {
            Self::Blank(height) => Some(*height),
            Self::Parts(parts) => Some(sheet_rows_layout(0.0, parts, lines, &[]).1),
            Self::Form(_) | Self::Folders(_) | Self::Record(_) => None,
        }
    }
}

/// Верхнее поле первой части, которое схлопывается за край содержимого тела: у заголовка
/// `margin-top: 4px`, у строки и выбора поля нет.
#[must_use]
pub fn sheet_rows_lead(parts: &[SheetPart]) -> f64 {
    match parts.first() {
        Some(SheetPart::Section { .. }) => SECTION_MARGIN,
        Some(SheetPart::Option(option)) => option.space(),
        Some(SheetPart::Row(_) | SheetPart::Pad { .. }) | None => 0.0,
    }
}

/// Кадры частей шириной `width` в точках с началом сверху слева и высота всех частей. Заголовок —
/// во всю ширину ниже отступа `margin-top: 4px`; у первого заголовка отступ схлопнут за край
/// содержимого ([`sheet_rows_lead`]). Строка — без полей по краям (`margin: 0 4px`),
/// высотой не меньше `--row`; строка с подписью выше на строку подписи. Текст — во всю ширину
/// высотой строки `--lh-body` с полем 12 сверху и снизу. Выбор — во всю ширину
/// ниже своего поля, высотой полей и текста, но не ниже контрола с полями: название и подпись под
/// ним. Высота подписи `n`-го выбора — `subs[n]`, без неё — одна строка `--lh-sm`.
#[must_use]
pub fn sheet_rows_layout(
    width: f64,
    parts: &[SheetPart],
    lines: SheetLines,
    subs: &[f64],
) -> (Vec<Frame>, f64) {
    let width = width.max(0.0);
    let small = lines.small;
    let mut option_at = 0;
    let lines = lines.rows;
    let mut y = -sheet_rows_lead(parts);
    let frames = parts
        .iter()
        .map(|part| match part {
            SheetPart::Section { .. } => {
                let frame = Frame::new(0.0, y + SECTION_MARGIN, width, SECTION_HEIGHT);
                y += SECTION_MARGIN + SECTION_HEIGHT;
                frame
            }
            SheetPart::Row(row) => {
                let text = lines.body
                    + if row.sub.is_some() {
                        lines.caption
                    } else {
                        0.0
                    };
                let height = (2.0 * ROW_PAD_Y + text).max(lines.row);
                let frame = Frame::new(ROW_MARGIN, y, (width - 2.0 * ROW_MARGIN).max(0.0), height);
                y += height;
                frame
            }
            SheetPart::Pad { .. } => {
                let height = 2.0 * PAD_INSET + lines.body;
                let frame = Frame::new(0.0, y, width, height);
                y += height;
                frame
            }
            SheetPart::Option(option) => {
                let sub = subs.get(option_at).copied().unwrap_or(small);
                option_at += 1;
                y += option.space();
                let text = lines.body + if option.sub.is_some() { sub } else { 0.0 };
                let control = option.control.size().1;
                let height = (2.0 * OPT_PAD_Y + text).max(2.0 * OPT_PAD_Y + control);
                let frame = Frame::new(0.0, y, width, height);
                y += height;
                frame
            }
        })
        .collect();
    (frames, y)
}

/// Ширина места текста выбора шириной `width` с контролом `control`: без полей, контрола и зазора.
#[must_use]
pub fn option_text_room(width: f64, control: OptionControl) -> f64 {
    (width - 2.0 * OPT_PAD_X - control.size().0 - OPT_GAP).max(0.0)
}

/// Места частей выбора шириной `width` от его верха слева: контрол у верхнего поля, название и
/// подпись высотой `sub` правее через зазор.
#[must_use]
pub fn sheet_option_slots(
    width: f64,
    control: OptionControl,
    lines: SheetLines,
    sub: Option<f64>,
) -> (Frame, Frame, Option<Frame>) {
    let (control_width, control_height) = control.size();
    let x = OPT_PAD_X + control_width + OPT_GAP;
    let text = option_text_room(width, control);
    (
        Frame::new(OPT_PAD_X, OPT_PAD_Y, control_width, control_height),
        Frame::new(x, OPT_PAD_Y, text, lines.rows.body),
        sub.map(|sub| Frame::new(x, OPT_PAD_Y + lines.rows.body, text, sub)),
    )
}

/// Ширина столбца названия и подписи выбора: блок без растяжения в `.opt` (`display: flex`)
/// шириной большего набора, не шире места текста `room`.
#[must_use]
pub fn option_column(room: f64, title: f64, sub: Option<f64>) -> f64 {
    title.max(sub.unwrap_or(0.0)).min(room.max(0.0))
}

/// Нажимаемая часть строк: номер по порядку среди частей своего вида, как в запасе видов.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowControl {
    /// Выбор `n`.
    Option(usize),
    /// Малая кнопка строки `n`.
    Button(usize),
}

/// Намерение нажатия `control` в составе `parts`: id выбора или строки с номером кнопки 0.
/// Недоступные выбор и кнопка и часть, которой в составе нет, намерения не дают.
#[must_use]
pub fn rows_intent(parts: &[SheetPart], control: RowControl) -> Option<SheetFormIntent> {
    let id = match control {
        RowControl::Option(at) => parts
            .iter()
            .filter_map(|part| match part {
                SheetPart::Option(option) => Some(option),
                SheetPart::Section { .. } | SheetPart::Row(_) | SheetPart::Pad { .. } => None,
            })
            .nth(at)
            .filter(|option| option.enabled)
            .map(|option| option.id.clone()),
        RowControl::Button(at) => parts
            .iter()
            .filter_map(|part| match part {
                SheetPart::Row(row) => Some(row),
                SheetPart::Section { .. } | SheetPart::Pad { .. } | SheetPart::Option(_) => None,
            })
            .nth(at)
            .filter(|row| row.button.as_ref().is_some_and(|button| button.enabled))
            .map(|row| row.id.clone()),
    }?;
    Some(SheetFormIntent::RowButton { row: id, button: 0 })
}

/// Межстрочные интервалы темы для строк тела sheet.
pub(crate) fn sheet_lines(theme: &AppTheme) -> SheetLines {
    SheetLines {
        rows: lines(theme),
        small: theme.metrics.line_height.small,
    }
}

/// Межстрочные интервалы темы для строк.
pub(crate) fn lines(theme: &AppTheme) -> OverviewLines {
    OverviewLines {
        body: theme.metrics.line_height.body,
        caption: theme.metrics.line_height.caption,
        row: theme.metrics.row,
    }
}

struct SectionViews {
    title: Retained<NSTextField>,
    count: Retained<NSTextField>,
}

/// Виды строки: подложка без переворота оси, значок и тексты в ней, малая кнопка справа — в хосте.
struct RowViews {
    fill: Retained<NSView>,
    icon: Retained<NSImageView>,
    title: Retained<NSTextField>,
    sub: Retained<NSTextField>,
    trail: Retained<NSTextField>,
    button: Retained<PushButton>,
}

/// Виды текста: подложка без переворота оси во весь текст с полями и набор в ней.
struct PadViews {
    fill: Retained<NSView>,
    text: Retained<NSTextField>,
}

/// Виды выбора: кнопка во весь выбор без переворота оси, внутри — контрол (радио или дорожка
/// переключателя с ручкой) и тексты. Элемент доступности и нажатие — сама кнопка.
struct OptionViews {
    fill: Retained<PushButton>,
    radio: Retained<NSView>,
    knob: Retained<NSView>,
    title: Retained<NSTextField>,
    sub: Retained<NSTextField>,
}

/// Вид части по порядку состава: место в запасе своего вида.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Section(usize),
    Row(usize),
    Pad(usize),
    Option(usize),
}

/// Состав и получатель намерений: их читают цели контролов в момент нажатия.
struct Press {
    parts: RefCell<Vec<SheetPart>>,
    on_intent: Callback<Box<dyn Fn(SheetFormIntent)>>,
}

impl Press {
    fn press(&self, control: RowControl) {
        let intent = rows_intent(&self.parts.borrow(), control);
        if let Some(intent) = intent {
            self.on_intent.call(|on_intent| on_intent(intent));
        }
    }
}

/// Строки тела sheet в виде-хосте с перевёрнутой осью. Виды берутся из запаса, лишние прячутся.
pub(crate) struct SheetRows {
    host: Retained<NSView>,
    theme: Cell<AppTheme>,
    press: Rc<Press>,
    targets: RefCell<Detach>,
    sections: RefCell<Vec<SectionViews>>,
    rows: RefCell<Vec<RowViews>>,
    pads: RefCell<Vec<PadViews>>,
    options: RefCell<Vec<OptionViews>>,
    slots: RefCell<Vec<Slot>>,
}

impl SheetRows {
    /// `on_intent` получает нажатия выбора и малой кнопки строки на главном потоке изнутри AppKit
    /// и не должен синхронно трогать sheet.
    pub(crate) fn new(
        host: Retained<NSView>,
        theme: &AppTheme,
        on_intent: &Rc<Box<dyn Fn(SheetFormIntent)>>,
    ) -> Self {
        SheetRows {
            host,
            theme: Cell::new(*theme),
            press: Rc::new(Press {
                parts: RefCell::new(Vec::new()),
                on_intent: Callback::new(on_intent, "SheetRows.press"),
            }),
            targets: RefCell::new(Detach::default()),
            sections: RefCell::new(Vec::new()),
            rows: RefCell::new(Vec::new()),
            pads: RefCell::new(Vec::new()),
            options: RefCell::new(Vec::new()),
            slots: RefCell::new(Vec::new()),
        }
    }

    /// Цель контрола: нажатие разбирает [`rows_intent`] по составу в момент нажатия.
    fn bind(&self, control: &NSControl, at: RowControl) {
        let press = Rc::downgrade(&self.press);
        bind_target(
            &mut self.targets.borrow_mut(),
            MainThreadMarker::from(&*self.host),
            control,
            Box::new(move || {
                if let Some(press) = press.upgrade() {
                    press.press(at);
                }
            }),
        );
    }

    /// Новый состав: виды частей получают тексты, место им даёт [`SheetRows::place`].
    pub(crate) fn set_parts(&self, parts: &[SheetPart]) {
        if *self.press.parts.borrow() == parts {
            return;
        }
        let mtm = self.host.mtm();
        let mut sections = self.sections.borrow_mut();
        let mut rows = self.rows.borrow_mut();
        let mut pads = self.pads.borrow_mut();
        let mut options = self.options.borrow_mut();
        let mut slots = Vec::with_capacity(parts.len());
        let (mut section_at, mut row_at, mut pad_at, mut option_at) = (0, 0, 0, 0);
        for part in parts {
            match part {
                SheetPart::Section { title, count } => {
                    if sections.len() <= section_at {
                        sections.push(self.section_views(mtm));
                    }
                    let views = &sections[section_at];
                    views.title.setHidden(false);
                    views
                        .title
                        .setStringValue(&NSString::from_str(&title.to_uppercase()));
                    views
                        .title
                        .setAccessibilityLabel(Some(&NSString::from_str(title)));
                    views.count.setHidden(count.is_none());
                    views
                        .count
                        .setStringValue(&NSString::from_str(count.as_deref().unwrap_or("")));
                    slots.push(Slot::Section(section_at));
                    section_at += 1;
                }
                SheetPart::Row(row) => {
                    if rows.len() <= row_at {
                        let views = self.row_views(mtm, row_at);
                        rows.push(views);
                    }
                    let views = &rows[row_at];
                    views.fill.setHidden(false);
                    views
                        .fill
                        .setAccessibilityLabel(Some(&NSString::from_str(&row.title)));
                    views.icon.setHidden(row.icon.is_none());
                    views.title.setStringValue(&NSString::from_str(&row.title));
                    views.sub.setHidden(row.sub.is_none());
                    views
                        .sub
                        .setStringValue(&NSString::from_str(row.sub.as_deref().unwrap_or("")));
                    views.trail.setHidden(row.trail.is_none());
                    views
                        .trail
                        .setStringValue(&NSString::from_str(row.trail.as_deref().unwrap_or("")));
                    views.button.setHidden(row.button.is_none());
                    if let Some(spec) = &row.button {
                        let title = NSString::from_str(&spec.title);
                        views.button.label().setStringValue(&title);
                        views.button.setAccessibilityLabel(Some(&title));
                        views.button.setEnabled(spec.enabled);
                    }
                    slots.push(Slot::Row(row_at));
                    row_at += 1;
                }
                SheetPart::Pad { text } => {
                    if pads.len() <= pad_at {
                        pads.push(self.pad_views(mtm));
                    }
                    let views = &pads[pad_at];
                    views.fill.setHidden(false);
                    let text = NSString::from_str(text);
                    views.fill.setAccessibilityLabel(Some(&text));
                    views.text.setStringValue(&text);
                    slots.push(Slot::Pad(pad_at));
                    pad_at += 1;
                }
                SheetPart::Option(option) => {
                    if options.len() <= option_at {
                        let views = self.option_views(mtm, option_at);
                        options.push(views);
                    }
                    let views = &options[option_at];
                    views.fill.setHidden(false);
                    let title = NSString::from_str(&option.title);
                    // SAFETY: роли доступности — неизменяемые константы AppKit.
                    let role = unsafe {
                        match option.control {
                            OptionControl::Radio => NSAccessibilityRadioButtonRole,
                            OptionControl::Toggle => NSAccessibilityCheckBoxRole,
                        }
                    };
                    views.fill.setAccessibilityRole(Some(role));
                    views.fill.setAccessibilityLabel(Some(&title));
                    views.fill.setAccessibilitySelected(option.on);
                    views.fill.setEnabled(option.enabled);
                    // Объяснение недоступного — под указателем и в `accessibilityHelp`, как у кнопки.
                    let help = option.help.as_deref().map(NSString::from_str);
                    views.fill.setToolTip(help.as_deref());
                    views.fill.setAccessibilityHelp(help.as_deref());
                    views
                        .knob
                        .setHidden(option.control != OptionControl::Toggle);
                    views.title.setStringValue(&title);
                    views.sub.setHidden(option.sub.is_none());
                    views
                        .sub
                        .setStringValue(&NSString::from_str(option.sub.as_deref().unwrap_or("")));
                    slots.push(Slot::Option(option_at));
                    option_at += 1;
                }
            }
        }
        for views in sections.iter().skip(section_at) {
            views.title.setHidden(true);
            views.count.setHidden(true);
        }
        for views in rows.iter().skip(row_at) {
            views.fill.setHidden(true);
            views.button.setHidden(true);
        }
        for views in pads.iter().skip(pad_at) {
            views.fill.setHidden(true);
        }
        for views in options.iter().skip(option_at) {
            views.fill.setHidden(true);
        }
        drop((sections, rows, pads, options));
        *self.press.parts.borrow_mut() = parts.to_vec();
        *self.slots.borrow_mut() = slots;
        self.apply_theme();
    }

    pub(crate) fn set_theme(&self, theme: &AppTheme) {
        self.theme.set(*theme);
        self.apply_theme();
    }

    fn section_views(&self, mtm: MainThreadMarker) -> SectionViews {
        let views = SectionViews {
            title: single(mtm),
            count: single(mtm),
        };
        self.host.addSubview(&views.title);
        self.host.addSubview(&views.count);
        views
    }

    fn row_views(&self, mtm: MainThreadMarker, at: usize) -> RowViews {
        let fill = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        layered(&fill);
        fill.setAccessibilityElement(true);
        // SAFETY: роль доступности — неизменяемая константа AppKit.
        fill.setAccessibilityRole(Some(unsafe { NSAccessibilityStaticTextRole }));
        let views = RowViews {
            fill,
            icon: NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO),
            title: single(mtm),
            sub: single(mtm),
            trail: single(mtm),
            button: PushButton::new(mtm, ""),
        };
        views.fill.addSubview(&views.icon);
        for label in [&views.title, &views.sub, &views.trail] {
            views.fill.addSubview(label);
            label.setAccessibilityElement(false);
        }
        self.host.addSubview(&views.fill);
        views.button.setHidden(true);
        self.host.addSubview(&views.button);
        self.bind(&views.button, RowControl::Button(at));
        views
    }

    fn pad_views(&self, mtm: MainThreadMarker) -> PadViews {
        let fill = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        layered(&fill);
        fill.setAccessibilityElement(true);
        // SAFETY: роль доступности — неизменяемая константа AppKit.
        fill.setAccessibilityRole(Some(unsafe { NSAccessibilityStaticTextRole }));
        let views = PadViews {
            fill,
            text: single(mtm),
        };
        views.text.setAccessibilityElement(false);
        views.fill.addSubview(&views.text);
        self.host.addSubview(&views.fill);
        views
    }

    fn option_views(&self, mtm: MainThreadMarker, at: usize) -> OptionViews {
        let fill = PushButton::new(mtm, "");
        let radio = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        layered(&radio);
        radio.setAccessibilityElement(false);
        let knob = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        layered(&knob);
        knob.setAccessibilityElement(false);
        let views = OptionViews {
            fill,
            radio,
            knob,
            title: single(mtm),
            sub: single(mtm),
        };
        views.fill.addSubview(&views.radio);
        views.radio.addSubview(&views.knob);
        for label in [&views.title, &views.sub] {
            views.fill.addSubview(label);
            label.setAccessibilityElement(false);
        }
        self.host.addSubview(&views.fill);
        self.bind(&views.fill, RowControl::Option(at));
        views
    }

    /// Шрифты, цвета и значки по теме, затем части встают на место.
    fn apply_theme(&self) {
        let theme = self.theme.get();
        let colors = &theme.colors;
        let sizes = &theme.metrics.font;
        // SAFETY: веса шрифта — неизменяемые константы AppKit.
        let (regular, medium, semibold) = unsafe {
            (
                NSFontWeightRegular,
                NSFontWeightMedium,
                NSFontWeightSemibold,
            )
        };
        let font = |size, weight| NSFont::systemFontOfSize_weight(size, weight);
        let set = |field: &NSTextField, font: &NSFont, color, kern: f64| {
            let color = layer::ns_color(color);
            field.setFont(Some(font));
            field.setTextColor(Some(&color));
            let text = field.stringValue().to_string();
            field.setAttributedStringValue(&style::typeset_text(&text, font, &color, kern));
        };
        let caption_bold = font(sizes.caption, semibold);
        let small = font(sizes.small, regular);
        let body = font(sizes.body, regular);
        let body_medium = font(sizes.body, medium);
        let caption = font(sizes.caption, regular);
        for views in self.sections.borrow().iter() {
            set(
                &views.title,
                &caption_bold,
                colors.text_3,
                SECTION_KERN * sizes.caption,
            );
            set(&views.count, &small, colors.text_3, 0.0);
        }
        let parts = self.press.parts.borrow();
        let rows = self.rows.borrow();
        let pads = self.pads.borrow();
        let options = self.options.borrow();
        for (part, slot) in parts.iter().zip(self.slots.borrow().iter()) {
            match (part, slot) {
                (SheetPart::Pad { .. }, Slot::Pad(at)) => {
                    if let Some(views) = pads.get(*at) {
                        set(&views.text, &body, colors.text, 0.0);
                    }
                }
                (SheetPart::Row(row), Slot::Row(at)) => {
                    let Some(views) = rows.get(*at) else {
                        continue;
                    };
                    set(&views.title, &body, colors.text, 0.0);
                    set(&views.sub, &caption, colors.text_3, 0.0);
                    set(&views.trail, &small, colors.text_3, 0.0);
                    let image = row.icon.as_deref().map(|name| {
                        icon::colored(
                            name,
                            ROW_ICON,
                            colors.text_2,
                            colors.text_2,
                            &NSString::from_str(""),
                        )
                    });
                    views.icon.setImage(image.as_deref());
                    if row.button.is_some() {
                        let paint = button_paint(
                            ButtonKind::Plain,
                            ButtonPress::Rest,
                            views.button.isEnabled(),
                            colors.surface,
                            colors,
                        );
                        views.button.apply_sized(&paint, &theme, ButtonSize::Small);
                        views.button.track_pointer_sized(
                            ButtonKind::Plain,
                            ButtonSize::Small,
                            colors.surface,
                            &theme,
                        );
                    }
                }
                (SheetPart::Option(option), Slot::Option(at)) => {
                    let Some(views) = options.get(*at) else {
                        continue;
                    };
                    set(views.fill.label(), &body, colors.text, 0.0);
                    set(&views.title, &body_medium, colors.text, 0.0);
                    set(&views.sub, &small, colors.text_2, 0.0);
                    // `.opt.on` — заливка выбора, `.opt:hover` — заливка под указателем,
                    // недоступный указатель не замечает.
                    views.fill.track_hover_fill(HoverFill {
                        rest: option.on.then_some(colors.selection),
                        hover: if option.on {
                            colors.selection
                        } else {
                            colors.hover
                        },
                    });
                    views.fill.setAlphaValue(if option.enabled {
                        1.0
                    } else {
                        OPTION_DISABLED_ALPHA
                    });
                    without_actions(|| {
                        if let Some(fill) = views.fill.layer() {
                            layer::set_line(&fill, None);
                            layer::set_radius(&fill, OPT_RADIUS);
                        }
                        if let Some(radio) = views.radio.layer() {
                            match option.control {
                                OptionControl::Radio => {
                                    let line = if option.on {
                                        (colors.accent_nav, RADIO_LINE_ON)
                                    } else {
                                        (colors.text_3, RADIO_LINE)
                                    };
                                    radio.setBackgroundColor(None);
                                    layer::set_line(&radio, Some(line));
                                    layer::set_radius(&radio, RADIO / 2.0);
                                }
                                OptionControl::Toggle => {
                                    // `.toggle` — `--chrome-press`, включённый — `--nav-chip`.
                                    let track = if option.on {
                                        colors.accent_nav
                                    } else {
                                        colors.chrome_press
                                    };
                                    layer::set_line(&radio, None);
                                    layer::set_fill(&radio, track);
                                    layer::set_radius(&radio, TOGGLE.1 / 2.0);
                                }
                            }
                        }
                        if let Some(knob) = views.knob.layer() {
                            layer::set_fill(&knob, colors.accent_nav_ink);
                            layer::set_radius(&knob, KNOB / 2.0);
                        }
                    });
                }
                _ => {}
            }
        }
        drop((parts, rows, pads, options));
        self.place();
    }

    /// Положение указателя забыто: выборы в покое, пока он снова не войдёт. Скрытие sheet
    /// `mouseExited:` не присылает.
    pub(crate) fn reset_pointer(&self) {
        for views in self.options.borrow().iter() {
            views.fill.reset_pointer();
        }
    }

    /// Подпись выбора в месте текста шириной `room`: одной строкой, если набор помещается, иначе
    /// с переносом строками `--lh-sm`. Высота подписи.
    fn fit_sub(&self, views: &OptionViews, room: f64) -> f64 {
        let theme = self.theme.get();
        let line = theme.metrics.line_height.small;
        let field = &views.sub;
        let wraps = typeset(field) > room;
        if wraps == (field.maximumNumberOfLines() == 1) {
            field.setMaximumNumberOfLines(if wraps { 0 } else { 1 });
            field.setLineBreakMode(if wraps {
                NSLineBreakMode::ByWordWrapping
            } else {
                NSLineBreakMode::ByClipping
            });
            if let Some(cell) = field.cell() {
                cell.setWraps(wraps);
            }
        }
        if !wraps {
            return line;
        }
        // SAFETY: вес шрифта — неизменяемая константа AppKit.
        let regular = unsafe { NSFontWeightRegular };
        let font = NSFont::systemFontOfSize_weight(theme.metrics.font.small, regular);
        let text = field.stringValue().to_string();
        field.setAttributedStringValue(&lined_text(
            &text,
            &font,
            &layer::ns_color(theme.colors.text_2),
            line,
            NSTextAlignment::Natural,
        ));
        style::wrapped_height(field, room + 2.0 * style::LABEL_INSET)
    }

    /// Высоты подписей выборов шириной `width` по порядку выборов; у выбора без подписи — строка.
    fn subs(&self, width: f64, parts: &[SheetPart], options: &[OptionViews]) -> Vec<f64> {
        let small = self.theme.get().metrics.line_height.small;
        parts
            .iter()
            .zip(self.slots.borrow().iter())
            .filter_map(|(part, slot)| match (part, slot) {
                (SheetPart::Option(option), Slot::Option(at)) => {
                    Some(match (option.sub.is_some(), options.get(*at)) {
                        (true, Some(views)) => {
                            self.fit_sub(views, option_text_room(width, option.control))
                        }
                        _ => small,
                    })
                }
                _ => None,
            })
            .collect()
    }

    /// Высота частей шириной `width` с переносом подписей выборов.
    pub(crate) fn height(&self, width: f64) -> f64 {
        let parts = self.press.parts.borrow();
        let options = self.options.borrow();
        let subs = self.subs(width, &parts, &options);
        sheet_rows_layout(width, &parts, sheet_lines(&self.theme.get()), &subs).1
    }

    /// Части по [`sheet_rows_layout`] на ширине хоста.
    pub(crate) fn place(&self) {
        let theme = self.theme.get();
        let sheet = sheet_lines(&theme);
        let lines = sheet.rows;
        let width = self.host.frame().size.width;
        let parts = self.press.parts.borrow();
        let sections = self.sections.borrow();
        let rows = self.rows.borrow();
        let pads = self.pads.borrow();
        let options = self.options.borrow();
        let subs = self.subs(width, &parts, &options);
        let (frames, _) = sheet_rows_layout(width, &parts, sheet, &subs);
        let host: &NSView = &self.host;
        without_actions(|| {
            for ((part, slot), frame) in parts.iter().zip(self.slots.borrow().iter()).zip(&frames) {
                match (part, slot) {
                    (SheetPart::Section { .. }, Slot::Section(at)) => {
                        let Some(views) = sections.get(*at) else {
                            continue;
                        };
                        let count = typeset(&views.count);
                        let right = frame.x + frame.width - SECTION_PAD;
                        let place = |field: &NSTextField, slot: Frame| {
                            field.setFrame(style::label_field_rect(host, centered(field, slot)));
                        };
                        place(
                            &views.count,
                            Frame::new(right - count, frame.y, count, frame.height),
                        );
                        let gap = if views.count.isHidden() {
                            0.0
                        } else {
                            count + ROW_GAP
                        };
                        let room = (frame.width - 2.0 * SECTION_PAD - gap).max(0.0);
                        place(
                            &views.title,
                            Frame::new(
                                frame.x + SECTION_PAD,
                                frame.y,
                                typeset(&views.title).min(room),
                                frame.height,
                            ),
                        );
                    }
                    (SheetPart::Row(row), Slot::Row(at)) => {
                        let Some(views) = rows.get(*at) else {
                            continue;
                        };
                        views.fill.setFrame(ns_rect(*frame));
                        let button = row.button.as_ref().map(|_| {
                            small_width(ButtonKind::Plain, views.button.title_size().width, &[])
                        });
                        let trail =
                            button.or_else(|| row.trail.as_ref().map(|_| typeset(&views.trail)));
                        let slots = overview_row_slots(
                            (frame.width, frame.height),
                            lines,
                            row.icon.is_some(),
                            row.sub.is_some(),
                            trail,
                        );
                        if let Some(glyph) = slots.glyph {
                            let inset = (GLYPH - ROW_ICON) / 2.0;
                            // Подложка строки без переворота оси: верх места — от её верха.
                            let top = glyph.y + inset;
                            views.icon.setFrame(ns_rect(Frame::new(
                                glyph.x + inset,
                                frame.height - top - ROW_ICON,
                                ROW_ICON,
                                ROW_ICON,
                            )));
                        }
                        put_in(&views.title, &views.fill, slots.title, frame.height);
                        if let Some(sub) = slots.sub {
                            put_in(&views.sub, &views.fill, sub, frame.height);
                        }
                        match (button, slots.trail) {
                            (Some(width), Some(trail)) => {
                                let height = ButtonSize::Small.height();
                                let button = Frame::new(
                                    frame.x + trail.x,
                                    frame.y + (frame.height - height) / 2.0,
                                    width,
                                    height,
                                );
                                views.button.setFrame(host.backingAlignedRect_options(
                                    button.rect(),
                                    objc2_foundation::NSAlignmentOptions::AlignAllEdgesNearest,
                                ));
                                place_small(
                                    &views.button,
                                    ButtonKind::Plain,
                                    views.button.title_size(),
                                    &[],
                                );
                            }
                            (None, Some(trail)) => {
                                put_in(&views.trail, &views.fill, trail, frame.height);
                            }
                            _ => {}
                        }
                    }
                    (SheetPart::Pad { .. }, Slot::Pad(at)) => {
                        let Some(views) = pads.get(*at) else {
                            continue;
                        };
                        views.fill.setFrame(ns_rect(*frame));
                        let room = (frame.width - 2.0 * PAD_INSET).max(0.0);
                        let slot = Frame::new(
                            PAD_INSET,
                            PAD_INSET,
                            typeset(&views.text).min(room),
                            lines.body,
                        );
                        put_in(&views.text, &views.fill, slot, frame.height);
                    }
                    (SheetPart::Option(option), Slot::Option(at)) => {
                        let Some(views) = options.get(*at) else {
                            continue;
                        };
                        views.fill.setFrame(ns_rect(*frame));
                        let (control, title, sub) = sheet_option_slots(
                            frame.width,
                            option.control,
                            sheet,
                            option
                                .sub
                                .as_ref()
                                .map(|_| subs.get(*at).copied().unwrap_or(sheet.small)),
                        );
                        // Кнопка с перевёрнутой осью (`NSButton`): место ставится от её верха как есть.
                        views.radio.setFrame(ns_rect(control));
                        // Ручка — в дорожке без переворота оси, по середине её высоты.
                        let knob_x = KNOB_INSET + if option.on { KNOB_SHIFT } else { 0.0 };
                        views
                            .knob
                            .setFrame(ns_rect(Frame::new(knob_x, KNOB_INSET, KNOB, KNOB)));
                        views.fill.label().setFrame(NSRect::ZERO);
                        let column = option_column(
                            title.width,
                            typeset(&views.title),
                            sub.map(|_| typeset(&views.sub)),
                        );
                        let place = |field: &NSTextField, slot: Frame| {
                            let slot = Frame::new(slot.x, slot.y, column, slot.height);
                            let slot = if field.maximumNumberOfLines() == 1 {
                                centered(field, slot)
                            } else {
                                slot
                            };
                            field.setFrame(style::label_field_rect(&views.fill, slot));
                        };
                        place(&views.title, title);
                        if let Some(sub) = sub {
                            place(&views.sub, sub);
                        }
                    }
                    _ => {}
                }
            }
        });
    }

    /// Узлы частей для `ui.inspect` под узлом `parent`: заголовки `<parent>.section.<n>` с
    /// `.title` (имя узла — название как есть) и `.detail`, строки `<parent>.row.<id>` с `.icon`,
    /// `.title`, `.sub`, `.trail` и кнопкой `.button.1` с `.label`, тексты `<parent>.pad.<n>` с
    /// `.label`, выборы `<parent>.opt.<id>` с
    /// `.radio` или `.toggle` и его `.knob`, `.title` и `.sub`. Пустой текст справа узла не даёт. Ключи сверки — как у
    /// `bodyKeys` прототипа: заголовки, строки и выборы нумеруются по порядку тела, подпись —
    /// `<ключ>.label`.
    pub(crate) fn inspect(&self, parent: &str) -> Vec<InspectNode> {
        let ink = style::rgba(&layer::ns_color(self.theme.get().colors.text_2));
        let parts = self.press.parts.borrow();
        let sections = self.sections.borrow();
        let rows = self.rows.borrow();
        let pads = self.pads.borrow();
        let options = self.options.borrow();
        let mut nodes = Vec::new();
        let keys = part_keys(parent, &parts);
        for ((part, slot), key) in parts.iter().zip(self.slots.borrow().iter()).zip(keys) {
            match (part, slot) {
                (SheetPart::Section { title, count }, Slot::Section(at)) => {
                    let Some(views) = sections.get(*at) else {
                        continue;
                    };
                    let id = key;
                    let title_id = format!("{id}.title");
                    let mut node =
                        inspect::typeset_node(&title_id, "SectionTitle", parent, &views.title)
                            .with_ck(title_id.clone());
                    node.facts.label = Some(title.clone());
                    nodes.push(node);
                    if count.is_some() {
                        let detail = format!("{id}.detail");
                        nodes.push(
                            inspect::typeset_node(&detail, "SectionDetail", parent, &views.count)
                                .with_ck(detail.clone()),
                        );
                    }
                }
                (SheetPart::Row(row), Slot::Row(at)) => {
                    let Some(views) = rows.get(*at) else {
                        continue;
                    };
                    let id = format!("{parent}.row.{}", row.id);
                    let ck = key;
                    let mut node =
                        inspect::node(&id, "SheetRow", Some(parent), &views.fill, None, None)
                            .with_ck(ck.clone());
                    node.facts.label = Some(row.title.clone());
                    nodes.push(node);
                    if let Some(name) = row.icon.as_deref() {
                        nodes.push(
                            inspect::node(
                                &format!("{id}.icon"),
                                "Icon",
                                Some(&id),
                                &views.icon,
                                None,
                                None,
                            )
                            .with_icon(name, ROW_ICON, ink)
                            .with_ck(format!("{ck}.icon")),
                        );
                    }
                    nodes.push(
                        inspect::typeset_node(&format!("{id}.title"), "Label", &id, &views.title)
                            .with_ck(format!("{ck}.label")),
                    );
                    if row.sub.is_some() {
                        nodes.push(
                            inspect::typeset_node(&format!("{id}.sub"), "Label", &id, &views.sub)
                                .with_ck(format!("{ck}.sub")),
                        );
                    }
                    if row.button.is_some() {
                        let button_id = format!("{id}.button.1");
                        let button_ck = format!("{ck}.button.1");
                        nodes.push(
                            inspect::node(
                                &button_id,
                                "Button",
                                Some(&id),
                                &views.button,
                                Some(views.button.isEnabled()),
                                None,
                            )
                            .with_ck(button_ck.clone()),
                        );
                        nodes.push(
                            inspect::typeset_node(
                                &format!("{button_id}.label"),
                                "Label",
                                &button_id,
                                views.button.label(),
                            )
                            .with_ck(format!("{button_ck}.label")),
                        );
                    } else if row.trail.as_deref().is_some_and(|trail| !trail.is_empty()) {
                        nodes.push(
                            inspect::typeset_node(
                                &format!("{id}.trail"),
                                "Label",
                                &id,
                                &views.trail,
                            )
                            .with_ck(format!("{ck}.trail")),
                        );
                    }
                }
                (SheetPart::Pad { text }, Slot::Pad(at)) => {
                    let Some(views) = pads.get(*at) else {
                        continue;
                    };
                    let id = key;
                    let mut node =
                        inspect::node(&id, "SheetPad", Some(parent), &views.fill, None, None)
                            .with_ck(id.clone());
                    node.facts.label = Some(text.clone());
                    nodes.push(node);
                    let label = format!("{id}.label");
                    nodes.push(
                        inspect::typeset_node(&label, "Label", &id, &views.text)
                            .with_ck(label.clone()),
                    );
                }
                (SheetPart::Option(option), Slot::Option(at)) => {
                    let Some(views) = options.get(*at) else {
                        continue;
                    };
                    let id = format!("{parent}.opt.{}", option.id);
                    let ck = key;
                    let mut node = inspect::node(
                        &id,
                        "SheetOption",
                        Some(parent),
                        &views.fill,
                        Some(option.enabled),
                        None,
                    )
                    .with_ck(ck.clone());
                    node.facts.label = Some(option.title.clone());
                    node.facts.selected = Some(option.on);
                    nodes.push(node);
                    let (name, class) = match option.control {
                        OptionControl::Radio => ("radio", "Radio"),
                        OptionControl::Toggle => ("toggle", "Toggle"),
                    };
                    let control_id = format!("{id}.{name}");
                    let control_ck = format!("{ck}.{name}");
                    let mut control =
                        inspect::node(&control_id, class, Some(&id), &views.radio, None, None)
                            .with_ck(control_ck.clone());
                    control.facts.selected = Some(option.on);
                    nodes.push(control);
                    if option.control == OptionControl::Toggle {
                        nodes.push(
                            inspect::node(
                                &format!("{control_id}.knob"),
                                "ToggleKnob",
                                Some(&control_id),
                                &views.knob,
                                None,
                                None,
                            )
                            .with_ck(format!("{control_ck}.knob")),
                        );
                    }
                    nodes.push(
                        inspect::typeset_node(&format!("{id}.title"), "Label", &id, &views.title)
                            .with_ck(format!("{ck}.label")),
                    );
                    if option.sub.is_some() {
                        nodes.push(
                            inspect::typeset_node(&format!("{id}.sub"), "Label", &id, &views.sub)
                                .with_ck(format!("{ck}.sub")),
                        );
                    }
                }
                _ => {}
            }
        }
        nodes
    }
}

/// Ключи сверки всех узлов частей `parts` под узлом `parent` в порядке чтения
/// ([`SheetRows::inspect`]): заголовок `.title` и `.detail`, строка со значком `.icon`, `.label`,
/// `.sub` и кнопкой `.button.1` с `.label` или непустым текстом справа `.trail`, текст с `.label`,
/// выбор с контролом, `.label` и `.sub`.
#[must_use]
pub fn sheet_rows_keys(parent: &str, parts: &[SheetPart]) -> Vec<String> {
    let mut keys = Vec::new();
    for (part, key) in parts.iter().zip(part_keys(parent, parts)) {
        match part {
            SheetPart::Section { count, .. } => {
                keys.push(format!("{key}.title"));
                if count.is_some() {
                    keys.push(format!("{key}.detail"));
                }
            }
            SheetPart::Row(row) => {
                keys.push(key.clone());
                if row.icon.is_some() {
                    keys.push(format!("{key}.icon"));
                }
                keys.push(format!("{key}.label"));
                if row.sub.is_some() {
                    keys.push(format!("{key}.sub"));
                }
                if row.button.is_some() {
                    keys.push(format!("{key}.button.1"));
                    keys.push(format!("{key}.button.1.label"));
                } else if row.trail.as_deref().is_some_and(|trail| !trail.is_empty()) {
                    keys.push(format!("{key}.trail"));
                }
            }
            SheetPart::Pad { .. } => {
                let label = format!("{key}.label");
                keys.extend([key, label]);
            }
            SheetPart::Option(option) => {
                keys.push(key.clone());
                match option.control {
                    OptionControl::Radio => keys.push(format!("{key}.radio")),
                    OptionControl::Toggle => {
                        keys.push(format!("{key}.toggle"));
                        keys.push(format!("{key}.toggle.knob"));
                    }
                }
                keys.push(format!("{key}.label"));
                if option.sub.is_some() {
                    keys.push(format!("{key}.sub"));
                }
            }
        }
    }
    keys
}

/// Ключи сверки частей тела под узлом `parent` по `bodyKeys` прототипа: заголовки —
/// `<parent>.section.<n>`, строки — `<parent>.row.<n>`, тексты — `<parent>.pad.<n>`, выборы —
/// `<parent>.opt.<n>`, каждый ряд нумеруется по порядку тела.
#[must_use]
pub(crate) fn part_keys(parent: &str, parts: &[SheetPart]) -> Vec<String> {
    let (mut sections, mut rows, mut pads, mut options) = (0, 0, 0, 0);
    parts
        .iter()
        .map(|part| match part {
            SheetPart::Section { .. } => {
                sections += 1;
                format!("{parent}.section.{sections}")
            }
            SheetPart::Row(_) => {
                rows += 1;
                format!("{parent}.row.{rows}")
            }
            SheetPart::Pad { .. } => {
                pads += 1;
                format!("{parent}.pad.{pads}")
            }
            SheetPart::Option(_) => {
                options += 1;
                format!("{parent}.opt.{options}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINES: SheetLines = SheetLines {
        rows: OverviewLines {
            body: 18.0,
            caption: 15.0,
            row: 26.0,
        },
        small: 16.0,
    };

    fn section(title: &str, count: Option<&str>) -> SheetPart {
        SheetPart::Section {
            title: title.to_owned(),
            count: count.map(str::to_owned),
        }
    }

    fn row(id: &str, sub: Option<&str>) -> SheetPart {
        SheetPart::Row(SheetRow {
            id: id.to_owned(),
            icon: None,
            title: id.to_owned(),
            sub: sub.map(str::to_owned),
            trail: None,
            button: None,
        })
    }

    fn option(id: &str, sub: Option<&str>, on: bool) -> SheetPart {
        SheetPart::Option(SheetOption {
            id: id.to_owned(),
            title: id.to_owned(),
            sub: sub.map(str::to_owned),
            on,
            control: OptionControl::Radio,
            enabled: true,
            help: None,
            spaced: false,
        })
    }

    fn toggle(id: &str, enabled: bool, spaced: bool) -> SheetPart {
        SheetPart::Option(SheetOption {
            id: id.to_owned(),
            title: id.to_owned(),
            sub: Some("Работа в каталоге проекта".to_owned()),
            on: false,
            control: OptionControl::Toggle,
            enabled,
            help: (!enabled).then(|| "Позже".to_owned()),
            spaced,
        })
    }

    fn with_button(id: &str, enabled: bool) -> SheetPart {
        SheetPart::Row(SheetRow {
            id: id.to_owned(),
            icon: None,
            title: id.to_owned(),
            sub: Some("Поручение".to_owned()),
            trail: None,
            button: Some(SheetFormButton {
                title: "Вместе с billing".to_owned(),
                enabled,
            }),
        })
    }

    /// Выбор `.opt` — во всю ширину без полей строки: 8 + 18 + 16 + 8 с подписью, без подписи не
    /// ниже радио с полями; радио у верхнего поля, текст правее него через 10.
    #[test]
    fn options_take_the_whole_width_at_the_prototype_heights() {
        let parts = [
            section("В воркспейс", None),
            option("a", Some("2 проекта"), true),
            option("b", None, false),
        ];
        let (frames, height) = sheet_rows_layout(482.0, &parts, LINES, &[]);
        assert_eq!(
            frames,
            vec![
                Frame::new(0.0, 0.0, 482.0, 30.0),
                Frame::new(0.0, 30.0, 482.0, 50.0),
                Frame::new(0.0, 80.0, 482.0, 34.0),
            ]
        );
        assert_eq!(height, 114.0);
        let (radio, title, sub) =
            sheet_option_slots(482.0, OptionControl::Radio, LINES, Some(16.0));
        assert_eq!(radio, Frame::new(10.0, 8.0, 14.0, 14.0));
        assert_eq!(title, Frame::new(34.0, 8.0, 438.0, 18.0));
        assert_eq!(sub, Some(Frame::new(34.0, 26.0, 438.0, 16.0)));
    }

    /// Форма новой рабочей области: три выбора с радио (у первого подпись в две строки), выбор с
    /// переключателем 30 × 18 через поле 8; текст переключателя правее него через 10.
    #[test]
    fn toggle_option_sits_below_its_margin_with_the_text_past_the_track() {
        let parts = [
            option("empty", Some("Один терминал"), true),
            option("agent", Some("Агент"), false),
            option("review", Some("Ревью"), false),
            toggle("worktree", false, true),
        ];
        let (frames, height) = sheet_rows_layout(442.0, &parts, LINES, &[32.0, 16.0, 16.0, 16.0]);
        assert_eq!(
            frames,
            vec![
                Frame::new(0.0, 0.0, 442.0, 66.0),
                Frame::new(0.0, 66.0, 442.0, 50.0),
                Frame::new(0.0, 116.0, 442.0, 50.0),
                Frame::new(0.0, 174.0, 442.0, 50.0),
            ]
        );
        assert_eq!(height, 224.0);
        assert_eq!(option_text_room(442.0, OptionControl::Radio), 398.0);
        assert_eq!(option_text_room(442.0, OptionControl::Toggle), 382.0);
        let (track, title, sub) =
            sheet_option_slots(442.0, OptionControl::Toggle, LINES, Some(16.0));
        assert_eq!(track, Frame::new(10.0, 8.0, 30.0, 18.0));
        assert_eq!(title, Frame::new(50.0, 8.0, 382.0, 18.0));
        assert_eq!(sub, Some(Frame::new(50.0, 26.0, 382.0, 16.0)));
        // Без подписи выбор не ниже дорожки с полями; поле первого выбора уходит за край.
        let mut bare = toggle("worktree", true, true);
        if let SheetPart::Option(option) = &mut bare {
            option.sub = None;
        }
        assert_eq!(sheet_rows_lead(std::slice::from_ref(&bare)), 8.0);
        let (frames, height) = sheet_rows_layout(442.0, &[bare], LINES, &[]);
        assert_eq!(frames, vec![Frame::new(0.0, 0.0, 442.0, 34.0)]);
        assert_eq!(height, 34.0);
    }

    /// Sheet «Конфликт клавиш»: текст `K.pad` во всю ширину высотой строки с полем 12 сверху и
    /// снизу между заголовками, верхнего поля у первого текста нет; строки с подписью — под вторым
    /// заголовком. Ключи нумеруют тексты своим рядом, нажимать в тексте нечего.
    #[test]
    fn pad_takes_the_whole_width_with_its_padding() {
        let pad = SheetPart::Pad {
            text: "Палитра команд".to_owned(),
        };
        assert_eq!(sheet_rows_lead(std::slice::from_ref(&pad)), 0.0);
        let parts = [
            section("Изменяемая команда", None),
            pad.clone(),
            section("Будут сняты пересекающиеся привязки", None),
            row("1", Some("Cmd-k")),
            row("2", Some("Space Space")),
        ];
        let (frames, height) = sheet_rows_layout(442.0, &parts, LINES, &[]);
        assert_eq!(
            frames,
            vec![
                Frame::new(0.0, 0.0, 442.0, 30.0),
                Frame::new(0.0, 30.0, 442.0, 42.0),
                Frame::new(0.0, 76.0, 442.0, 30.0),
                Frame::new(4.0, 106.0, 434.0, 37.0),
                Frame::new(4.0, 143.0, 434.0, 37.0),
            ]
        );
        assert_eq!(height, 180.0);
        assert_eq!(
            SheetBodyContent::Parts(parts.to_vec()).height(LINES),
            Some(180.0)
        );
        let (frames, height) = sheet_rows_layout(442.0, std::slice::from_ref(&pad), LINES, &[]);
        assert_eq!(frames, vec![Frame::new(0.0, 0.0, 442.0, 42.0)]);
        assert_eq!(height, 42.0);
        assert_eq!(
            part_keys("sheet.body.content", &[pad.clone(), parts[0].clone(), pad]),
            [
                "sheet.body.content.pad.1",
                "sheet.body.content.section.1",
                "sheet.body.content.pad.2",
            ]
        );
        assert_eq!(rows_intent(&parts, RowControl::Button(0)), None);
        assert_eq!(rows_intent(&parts, RowControl::Option(0)), None);
        let mut trailed = row("1", Some("Cmd-k"));
        if let SheetPart::Row(row) = &mut trailed {
            row.trail = Some("Везде".to_owned());
        }
        assert_eq!(
            sheet_rows_keys(
                "sheet.body.content",
                &[parts[0].clone(), parts[1].clone(), trailed]
            ),
            [
                "sheet.body.content.section.1.title",
                "sheet.body.content.pad.1",
                "sheet.body.content.pad.1.label",
                "sheet.body.content.row.1",
                "sheet.body.content.row.1.label",
                "sheet.body.content.row.1.sub",
                "sheet.body.content.row.1.trail",
            ]
        );
    }

    /// Недоступный выбор не нажимается; доступный переключатель нажимается с id выбора.
    #[test]
    fn disabled_options_give_no_intent() {
        let parts = [toggle("off", false, false), toggle("on", true, false)];
        assert_eq!(rows_intent(&parts, RowControl::Option(0)), None);
        assert_eq!(
            rows_intent(&parts, RowControl::Option(1)),
            Some(SheetFormIntent::RowButton {
                row: "on".to_owned(),
                button: 0,
            })
        );
    }

    /// Название и подпись выбора — столбец шириной большего набора, не шире места текста.
    #[test]
    fn option_column_is_as_wide_as_the_wider_text() {
        assert_eq!(option_column(438.0, 65.5, Some(60.0)), 65.5);
        assert_eq!(option_column(438.0, 40.0, Some(71.5)), 71.5);
        assert_eq!(option_column(438.0, 40.0, None), 40.0);
        assert_eq!(option_column(100.0, 240.0, Some(10.0)), 100.0);
    }

    /// Выбор и доступная малая кнопка строки нажимаются с id своей части; недоступная кнопка,
    /// строка без кнопки и часть вне состава намерения не дают.
    #[test]
    fn options_and_row_buttons_press_with_their_ids() {
        let parts = [
            section("В воркспейс", None),
            option("target.a", None, true),
            option("target.b", None, false),
            row("plain", None),
            with_button("task", true),
            with_button("mr", false),
        ];
        let pressed = |control| rows_intent(&parts, control);
        let intent = |id: &str| {
            Some(SheetFormIntent::RowButton {
                row: id.to_owned(),
                button: 0,
            })
        };
        assert_eq!(pressed(RowControl::Option(1)), intent("target.b"));
        assert_eq!(pressed(RowControl::Button(1)), intent("task"));
        assert_eq!(pressed(RowControl::Button(0)), None);
        assert_eq!(pressed(RowControl::Button(2)), None);
        assert_eq!(pressed(RowControl::Option(2)), None);
    }

    /// Заголовок — 4 + 30 во всю ширину (у первого 4 схлопнуты за край содержимого), строка —
    /// `--row` с полями 4 по краям, строка с подписью — 2 + 18 + 15 + 2.
    #[test]
    fn parts_stack_at_the_prototype_heights() {
        let parts = [
            section("Состав", Some("2")),
            row("a", None),
            row("b", Some("Поручение")),
            section("Будут забыты", None),
            row("c", None),
        ];
        let (frames, height) = sheet_rows_layout(442.0, &parts, LINES, &[]);
        assert_eq!(
            frames,
            vec![
                Frame::new(0.0, 0.0, 442.0, 30.0),
                Frame::new(4.0, 30.0, 434.0, 26.0),
                Frame::new(4.0, 56.0, 434.0, 37.0),
                Frame::new(0.0, 97.0, 442.0, 30.0),
                Frame::new(4.0, 127.0, 434.0, 26.0),
            ]
        );
        assert_eq!(height, 153.0);
    }

    /// Поле первого заголовка уходит за край содержимого; строка и выбор сверху поля не дают.
    #[test]
    fn lead_is_the_margin_of_a_leading_section() {
        assert_eq!(
            sheet_rows_lead(&[section("Состав", None), row("a", None)]),
            4.0
        );
        assert_eq!(
            sheet_rows_lead(&[row("a", None), section("Состав", None)]),
            0.0
        );
        assert_eq!(sheet_rows_lead(&[option("a", None, true)]), 0.0);
        assert_eq!(sheet_rows_lead(&[]), 0.0);
        let (frames, _) =
            sheet_rows_layout(442.0, &[row("a", None), section("Б", None)], LINES, &[]);
        assert_eq!(frames[1], Frame::new(0.0, 30.0, 442.0, 30.0));
    }

    /// Высота тела из строк не зависит от ширины; пустое место — высота владельца.
    #[test]
    fn body_height_comes_from_the_parts_or_the_owner() {
        let parts = vec![section("Состав", Some("1")), row("a", None)];
        assert_eq!(SheetBodyContent::Parts(parts).height(LINES), Some(56.0));
        assert_eq!(SheetBodyContent::Parts(Vec::new()).height(LINES), Some(0.0));
        assert_eq!(SheetBodyContent::Blank(900.0).height(LINES), Some(900.0));
    }

    /// Строка выше `--row`, если текст с полями выше её.
    #[test]
    fn tall_text_grows_the_row() {
        let lines = SheetLines {
            rows: OverviewLines {
                body: 24.0,
                caption: 0.0,
                row: 26.0,
            },
            small: 16.0,
        };
        let (frames, height) = sheet_rows_layout(100.0, &[row("a", None)], lines, &[]);
        assert_eq!(frames, vec![Frame::new(4.0, 0.0, 92.0, 28.0)]);
        assert_eq!(height, 28.0);
    }

    /// Ключи — `bodyKeys` прототипа: заголовки и строки нумеруются каждый своим счётом по порядку
    /// тела, а не по id строки.
    #[test]
    fn keys_number_sections_and_rows_in_body_order() {
        let parts = [
            section("Сначала завершите работу", None),
            section("alpha", None),
            row("alpha:c1", Some("Поручение")),
            section("Будут забыты", Some("2")),
            row("beta", None),
            row("gamma", None),
            option("target.a", None, true),
            option("target.b", None, false),
        ];
        assert_eq!(
            part_keys("sheet.body.content", &parts),
            [
                "sheet.body.content.section.1",
                "sheet.body.content.section.2",
                "sheet.body.content.row.1",
                "sheet.body.content.section.3",
                "sheet.body.content.row.2",
                "sheet.body.content.row.3",
                "sheet.body.content.opt.1",
                "sheet.body.content.opt.2",
            ]
        );
    }
}
