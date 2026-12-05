//! Список строк `.row` прототипа (`K.row`, `app.css:232`) с частями: флажок слева (`lead`), знак
//! 16 со значком 15 (`.row-g`), название и подпись под ним столбиком (`.row-m`), справа (`.row-r`)
//! плашки клавиш (`kbd`) или «Не назначено», число, переключатель или радио-кнопка и кнопки-значки
//! через 6. Строка — поле 4 по краям, отступ
//! 8, промежуток 8, заливка курсора `sel` с радиусом 5; бледная строка (`.row.dim`) красит `text-3`
//! только название; высокая строка (`.row.tall`) — отступ 5 сверху и снизу.
//!
//! Чистая часть — высота [`item_list_row_height`] и места частей [`item_row_slots`]; вид —
//! поставщик видов [`RowViews`] списка [`VirtualList`]: курсор, прокрутка, переиспользование видов
//! и наведение остаются у списка. Щелчок и `AXPress` флажка, переключателя, радио-кнопки и кнопок
//! строки отдают свои намерения и строку не выбирают.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSFont, NSFontWeightRegular, NSImageView, NSLineBreakMode, NSResponder, NSTextField, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use shellio_theme::{AppTheme, Appearance, Cell as ThemeCell, Contrast, Motion, Srgb8};

use crate::app::App;
use crate::check_box::{CHECK_SIDE, CheckBox, CheckState};
use crate::chrome_bar::Frame;
use crate::components::virtual_list::model::{ListIntent, ListState, Row};
use crate::components::virtual_list::{RowViews, VirtualList};
use crate::counters::{Live, counter};
use crate::icon;
use crate::icon_button::IconButton;
use crate::inspect::{self, InspectNode};
use crate::key_badge::{KEY_SIZE, KeyBadge};
use crate::layer::{self, without_actions};
use crate::overview::{GLYPH, OverviewLines, ROW_GAP, ROW_ICON};
use crate::popover_rows::{ROW_MARGIN, ROW_PAD_Y};
use crate::radio::{RADIO_SIDE, Radio};
use crate::sheet_rows::lines;
use crate::status_line::key_badges;
use crate::style;
use crate::table_model::{TABLE_ACTION, TABLE_ACTION_ICON, TableAction};
use crate::toggle::{TOGGLE_SIZE, Toggle};

counter!(ITEM_ROW, Class, "ShellioItemRow");

/// Идентификатор переиспользования вида строки.
const ROW_VIEW: &str = "shellio.items.row";
/// Отступ строки слева и справа (`.row { padding: 2px 8px }`).
const ROW_PAD_X: f64 = 8.0;
/// Отступ высокой строки сверху и снизу (`.row.tall { padding: 5px 8px }`).
const TALL_PAD_Y: f64 = 5.0;
/// Промежуток частей справа (`.row-r { gap: 6px }`).
const TRAIL_GAP: f64 = 6.0;
/// Промежуток соседних плашек клавиш справа: `gap` части справа и `kbd + kbd { margin-left: 3px }`.
/// Пробел между последовательностями в части справа (`inline-flex`) места не берёт.
const KEYS_GAP: f64 = TRAIL_GAP + 3.0;
/// Текст части справа у цели без привязок.
pub const UNBOUND_TEXT: &str = "Не назначено";
/// Радиус строки и её заливки курсора (`.row { border-radius: 5px }`).
const ROW_RADIUS: f64 = 5.0;
/// AX-имя флажка строки.
const CHECK_LABEL: &str = "Выбрать";

/// Строка списка.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ItemRow {
    /// Устойчивый id строки: имя узла и id нажатия.
    pub id: String,
    /// Флажок слева (`lead`): отмечен ли; `None` — флажка нет.
    pub check: Option<bool>,
    /// Значок набора в знаке `.row-g` цветом `text-2`.
    pub icon: Option<String>,
    pub title: String,
    /// Подпись под названием (`.row-s`); пустая узла не даёт.
    pub sub: Option<String>,
    /// Число справа (`.meta` в `.row-r`); `None` — числа нет.
    pub count: Option<String>,
    /// Кнопки-значки справа по порядку (`K.iconBtn`, `.btn.only` 22).
    pub actions: Vec<TableAction>,
    /// Бледная строка (`.row.dim`): название цветом `text-3`.
    pub dim: bool,
    /// Переключатель или радио-кнопка справа между числом и кнопками; `None` — их нет.
    pub control: Option<ItemControl>,
    /// Плашки клавиш или «Не назначено» в начале части справа; `None` — их нет.
    pub keys: Option<ItemKeys>,
}

/// Клавиши справа в строке: последовательности по порядку слотов плашками `kbd` или текст
/// [`UNBOUND_TEXT`] цветом `text-3`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ItemKeys {
    /// Последовательности, каждая — аккорды в записи keymap (`Cmd-k`, `Space`, `Ctrl-w`).
    Bound(Vec<Vec<String>>),
    Unbound,
}

impl ItemKeys {
    /// Последовательности слотов; без последовательностей — [`ItemKeys::Unbound`].
    #[must_use]
    pub fn of(sequences: Vec<Vec<String>>) -> ItemKeys {
        if sequences.iter().all(Vec::is_empty) {
            ItemKeys::Unbound
        } else {
            ItemKeys::Bound(sequences)
        }
    }

    /// Подписи плашек по правилу `K.kbd` подряд через все последовательности.
    #[must_use]
    pub fn badges(&self) -> Vec<String> {
        match self {
            ItemKeys::Bound(sequences) => sequences
                .iter()
                .flat_map(|sequence| key_badges(sequence))
                .collect(),
            ItemKeys::Unbound => Vec::new(),
        }
    }
}

/// Контрол справа в строке: переключатель (`K.toggle`) или радио-кнопка (`K.radio`) с состоянием.
/// Нажатие контрола — намерение [`ItemIntent::Toggle`] строки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ItemControl {
    Toggle(bool),
    Radio(bool),
}

impl ItemControl {
    /// Ширина и высота контрола.
    #[must_use]
    pub fn size(self) -> (f64, f64) {
        match self {
            ItemControl::Toggle(_) => TOGGLE_SIZE,
            ItemControl::Radio(_) => (RADIO_SIDE, RADIO_SIDE),
        }
    }
}

impl ItemRow {
    /// Справа что-то есть: клавиши, число, контрол или кнопки (`.row-r` с ключом `.trail`).
    #[must_use]
    pub fn has_trail(&self) -> bool {
        self.keys.is_some()
            || self.count.is_some()
            || self.control.is_some()
            || !self.actions.is_empty()
    }

    /// Часть справа несёт ключ сверки `.trail`, если в ней не один контрол и не одни плашки
    /// клавиш: `.row-r` прототипа с одним переключателем, радио-кнопкой или плашками — контейнер без
    /// текста, ключи получают контрол и плашки. «Не назначено» — текст самой части справа.
    #[must_use]
    pub fn trail_keyed(&self) -> bool {
        self.count.is_some()
            || !self.actions.is_empty()
            || matches!(self.keys, Some(ItemKeys::Unbound))
    }

    fn has_sub(&self) -> bool {
        self.sub.as_deref().is_some_and(|sub| !sub.is_empty())
    }
}

/// Высота строк списка — выбор владельца: одна на весь список.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RowHeight {
    /// Высокие строки (`.row.tall`).
    pub tall: bool,
    /// Место под строку подписи.
    pub sub: bool,
}

impl Default for RowHeight {
    /// Обычные строки с подписью: высота списков до высоких строк.
    fn default() -> RowHeight {
        RowHeight {
            tall: false,
            sub: true,
        }
    }
}

/// Что показывает список.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ItemListState {
    /// AX-имя списка.
    pub label: String,
    pub rows: Vec<ItemRow>,
    /// Строка под курсором (`.row.on`).
    pub selected: Option<String>,
    pub height: RowHeight,
}

/// Намерение списка. Вызывается на главном потоке изнутри AppKit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemIntent {
    /// Щелчок по строке, Up и Down при фокусе в списке.
    Select { id: String },
    /// `Enter` при фокусе в списке.
    Activate { id: String },
    /// `Escape` при фокусе в списке.
    Cancel,
    /// Флажок строки.
    Check { id: String },
    /// Кнопка строки `row` с id `action`.
    Action { row: String, action: String },
    /// Переключатель или радио-кнопка строки.
    Toggle { id: String },
}

/// Намерение нажатия контрола строки `shown`: у строки без контрола (вид уже переиспользован)
/// намерения нет.
#[must_use]
pub fn control_intent(shown: Option<&ItemRow>) -> Option<ItemIntent> {
    shown
        .filter(|row| row.control.is_some())
        .map(|row| ItemIntent::Toggle { id: row.id.clone() })
}

/// Id и ключ сверки узла контрола строки `id` с ключом `ck`: `<id>.toggle` и `<ck>.toggle` или
/// `<id>.radio` и `<ck>.radio` — от строки, не от части справа, как `K.toggle` и `K.radio`.
fn control_node(id: &str, ck: Option<&str>, control: ItemControl) -> (String, Option<String>) {
    let part = match control {
        ItemControl::Toggle(_) => "toggle",
        ItemControl::Radio(_) => "radio",
    };
    (format!("{id}.{part}"), ck.map(|ck| format!("{ck}.{part}")))
}

/// Ключи сверки плашек клавиш строки с ключом `ck` по правилу `K.kbd`: одна плашка — `<ck>.key`,
/// несколько — `<ck>.key.<n>` по порядку через все последовательности.
fn badge_keys(ck: Option<&str>, count: usize) -> Vec<Option<String>> {
    (1..=count)
        .map(|n| {
            ck.map(|ck| match count {
                1 => format!("{ck}.key"),
                _ => format!("{ck}.key.{n}"),
            })
        })
        .collect()
}

/// Высота строки при межстрочных интервалах `lines`: не меньше `--row`, строка с подписью выше на
/// строку подписи (`.row { min-height: var(--row); padding: 2px 8px }`).
#[must_use]
pub fn item_row_height(lines: OverviewLines, sub: bool) -> f64 {
    item_list_row_height(lines, RowHeight { tall: false, sub })
}

/// Высота строк списка `height`: высокая строка — с отступом 5 вместо 2, не меньше `--row`.
#[must_use]
pub fn item_list_row_height(lines: OverviewLines, height: RowHeight) -> f64 {
    let pad = if height.tall { TALL_PAD_Y } else { ROW_PAD_Y };
    let text = lines.body + if height.sub { lines.caption } else { 0.0 };
    (2.0 * pad + text).max(lines.row)
}

/// Места частей строки в точках вида строки с началом сверху слева.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemSlots {
    /// Сама строка `.row`: поле 4 по краям, во всю высоту.
    pub row: Frame,
    pub check: Option<Frame>,
    /// Знак `.row-g` 16; значок 15 стоит в нём по середине.
    pub glyph: Option<Frame>,
    pub title: Frame,
    pub sub: Option<Frame>,
    /// Часть справа `.row-r`: число, контрол и кнопки.
    pub trail: Option<Frame>,
    pub count: Option<Frame>,
    /// Переключатель или радио-кнопка.
    pub control: Option<Frame>,
    pub actions: Vec<Frame>,
    /// Плашки клавиш по порядку или место текста «Не назначено».
    pub keys: Vec<Frame>,
}

/// Часть в части справа строки.
#[derive(Clone, Copy, PartialEq)]
enum TrailPart {
    Badge,
    Unbound,
    Count,
    Control,
    Action,
}

/// Части строки `row` в виде шириной `width` и высотой `height`: флажок, знак, столбик названия и
/// подписи по середине высоты, справа клавиши шириной `keys` (плашки по порядку или текст «Не
/// назначено»), число шириной `count`, контрол и кнопки через 6 у правого поля; соседние плашки —
/// через 9; всё по середине высоты (`align-items: center`). Часть справа не сжимается
/// (`.row-r { flex: none }`): узкой строке столбик текста уступает место до нуля, а часть справа
/// уходит за правый край и обрезается списком.
#[must_use]
pub fn item_row_slots(
    (width, height): (f64, f64),
    lines: OverviewLines,
    row: &ItemRow,
    count: f64,
    keys: &[f64],
) -> ItemSlots {
    let middle = |size: f64| (height - size) / 2.0;
    let row_frame = Frame::new(ROW_MARGIN, 0.0, (width - 2.0 * ROW_MARGIN).max(0.0), height);
    let mut x = ROW_MARGIN + ROW_PAD_X;
    let check = row.check.map(|_| {
        let frame = Frame::new(x, middle(CHECK_SIDE), CHECK_SIDE, CHECK_SIDE);
        x += CHECK_SIDE + ROW_GAP;
        frame
    });
    let glyph = row.icon.as_ref().map(|_| {
        let frame = Frame::new(x, middle(GLYPH), GLYPH, GLYPH);
        x += GLYPH + ROW_GAP;
        frame
    });
    let end = width - ROW_MARGIN - ROW_PAD_X;
    // Части справа по порядку: клавиши, число, контрол, кнопки.
    let mut parts: Vec<(TrailPart, f64, f64)> = Vec::new();
    match row.keys {
        Some(ItemKeys::Bound(_)) => {
            parts.extend(
                keys.iter()
                    .map(|width| (TrailPart::Badge, *width, KEY_SIZE)),
            );
        }
        Some(ItemKeys::Unbound) => parts.push((
            TrailPart::Unbound,
            keys.first().copied().unwrap_or_default(),
            lines.body,
        )),
        None => {}
    }
    if row.count.is_some() {
        parts.push((TrailPart::Count, count, lines.body));
    }
    if let Some(control) = row.control {
        let (width, height) = control.size();
        parts.push((TrailPart::Control, width, height));
    }
    parts.extend(
        row.actions
            .iter()
            .map(|_| (TrailPart::Action, TABLE_ACTION, TABLE_ACTION)),
    );
    let gap = |before: TrailPart, after: TrailPart| {
        if before == TrailPart::Badge && after == TrailPart::Badge {
            KEYS_GAP
        } else {
            TRAIL_GAP
        }
    };
    let mut slots = ItemSlots {
        row: row_frame,
        check,
        glyph,
        title: Frame::new(x, 0.0, 0.0, 0.0),
        sub: None,
        trail: None,
        count: None,
        control: None,
        actions: Vec::new(),
        keys: Vec::new(),
    };
    if let Some(first) = parts.first() {
        let mut trail_width = first.1;
        for pair in parts.windows(2) {
            trail_width += gap(pair[0].0, pair[1].0) + pair[1].1;
        }
        let trail_height = parts.iter().map(|part| part.2).fold(0.0, f64::max);
        let start = (end - trail_width).max(x);
        slots.trail = Some(Frame::new(
            start,
            middle(trail_height),
            trail_width,
            trail_height,
        ));
        let mut at = start;
        let mut before = None;
        for (part, width, part_height) in parts {
            if let Some(before) = before {
                at += gap(before, part);
            }
            let frame = Frame::new(at, middle(part_height), width, part_height);
            match part {
                TrailPart::Badge | TrailPart::Unbound => slots.keys.push(frame),
                TrailPart::Count => slots.count = Some(frame),
                TrailPart::Control => slots.control = Some(frame),
                TrailPart::Action => slots.actions.push(frame),
            }
            at += width;
            before = Some(part);
        }
    }
    let main_end = slots.trail.map_or(end, |trail| trail.x - ROW_GAP);
    let main = (main_end - x).max(0.0);
    let sub = row.has_sub();
    let text = lines.body + if sub { lines.caption } else { 0.0 };
    let top = middle(text);
    slots.title = Frame::new(x, top, main, lines.body);
    slots.sub = sub.then(|| Frame::new(x, top + lines.body, main, lines.caption));
    slots
}

/// Ревизия содержимого строки для списка: её смена перезагружает вид строки.
#[must_use]
pub fn item_row_revision(row: &ItemRow) -> u64 {
    let mut hasher = DefaultHasher::new();
    row.hash(&mut hasher);
    hasher.finish()
}

/// Строки списка по состоянию: id строки, название для чтений и ревизия содержимого. Смена высоты
/// строк меняет ревизию каждой строки: список перезагружает их вместе с высотой.
#[must_use]
pub fn item_list_state(state: &ItemListState) -> ListState {
    let height = state.height;
    ListState {
        label: state.label.clone(),
        rows: state
            .rows
            .iter()
            .map(|row| Row {
                content: if height == RowHeight::default() {
                    item_row_revision(row)
                } else {
                    let mut hasher = DefaultHasher::new();
                    (row, height).hash(&mut hasher);
                    hasher.finish()
                },
                ..Row::new(&row.id, &row.title)
            })
            .collect(),
        selected: state.selected.clone(),
    }
}

/// Часть списка, которую читают виды строк.
struct ItemShared {
    theme: Cell<AppTheme>,
    /// Движение для перехода переключателей.
    motion: Cell<Motion>,
    height: Cell<RowHeight>,
    /// Строки по id с номером в выдаче: номер — ключ сверки строки.
    rows: RefCell<HashMap<String, (usize, ItemRow)>>,
    on_intent: Box<dyn Fn(ItemIntent)>,
}

impl ItemShared {
    fn intent(&self, intent: ItemIntent) {
        (self.on_intent)(intent);
    }
}

fn label(mtm: MainThreadMarker) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&NSString::from_str(""), mtm);
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    field.setMaximumNumberOfLines(1);
    field
}

fn regular(size: f64) -> Retained<NSFont> {
    // SAFETY: вес шрифта — неизменяемая константа AppKit.
    NSFont::systemFontOfSize_weight(size, unsafe { NSFontWeightRegular })
}

/// Текст подписи шрифтом `font` цветом `color`. Строка простая, а не атрибутная: атрибутная без
/// стиля абзаца рисуется с переносом по словам, и длинная подпись обрывалась бы на слове вместо
/// многоточия (`text-overflow: ellipsis`). Межбуквенного атрибута нет, парный кернинг шрифта
/// остаётся, как у браузера.
fn set_text(field: &NSTextField, text: &str, font: &NSFont, color: Srgb8) {
    field.setFont(Some(font));
    field.setTextColor(Some(&layer::ns_color(color)));
    field.setStringValue(&NSString::from_str(text));
}

/// Ширина набора подписи.
fn typeset(field: &NSTextField) -> f64 {
    if field.stringValue().length() == 0 {
        0.0
    } else {
        objc2_app_kit::NSAttributedStringNSStringDrawing::size(&*field.attributedStringValue())
            .width
    }
}

/// Подпись в месте `slot` по середине его высоты.
fn place_text(host: &NSView, field: &NSTextField, slot: Frame) {
    let line = field.fittingSize().height.ceil();
    field.setFrame(style::label_field_rect(
        host,
        Frame::new(
            slot.x,
            slot.y + (slot.height - line) / 2.0,
            slot.width,
            line,
        ),
    ));
}

struct RowIvars {
    _live: Live,
    shared: Weak<ItemShared>,
    /// Id показанной строки: его читают нажатия флажка и кнопок переиспользованного вида.
    id: Rc<RefCell<String>>,
    /// Номер строки в выдаче и её содержимое: его читает нажатие контрола.
    shown: Rc<RefCell<Option<(usize, ItemRow)>>>,
    check: CheckBox,
    /// Один переключатель и одна радио-кнопка на вид: строка показывает нужный, другой скрыт.
    toggle: Toggle,
    radio: Radio,
    icon: Retained<NSImageView>,
    title: Retained<NSTextField>,
    sub: Retained<NSTextField>,
    count: Retained<NSTextField>,
    buttons: RefCell<Vec<Retained<IconButton>>>,
    /// Плашки клавиш показанной строки по порядку.
    badges: RefCell<Vec<KeyBadge>>,
    /// Текст «Не назначено»: не обрезается, узкая строка уступает место названием.
    unbound: Retained<NSTextField>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioItemRow"]
    #[ivars = RowIvars]
    struct ItemRowView;

    impl ItemRowView {
        // SAFETY: селектор и результат — как у `isFlipped` NSView.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // SAFETY: селектор и результат — как у `layout` NSView.
        #[unsafe(method(layout))]
        fn layout(&self) {
            // SAFETY: `layout` у NSView без аргументов.
            let _: () = unsafe { msg_send![super(self), layout] };
            self.place();
        }

        // SAFETY: селектор и аргумент — как у действия контрола AppKit: отправитель — кнопка
        // строки, подвид этого вида. Щелчок и `AXPress` приходят сюда одним путём.
        #[unsafe(method(itemAction:))]
        fn item_action(&self, sender: &AnyObject) {
            let ivars = self.ivars();
            let action = {
                let buttons = ivars.buttons.borrow();
                let shown = ivars.shown.borrow();
                buttons
                    .iter()
                    .position(|button| {
                        std::ptr::eq(Retained::as_ptr(button).cast::<AnyObject>(), sender)
                    })
                    .and_then(|index| {
                        shown
                            .as_ref()
                            .and_then(|(_, row)| row.actions.get(index))
                            .map(|action| action.id.clone())
                    })
            };
            if let (Some(action), Some(shared)) = (action, ivars.shared.upgrade()) {
                let row = ivars.id.borrow().clone();
                shared.intent(ItemIntent::Action { row, action });
            }
        }
    }
);

impl ItemRowView {
    fn new(
        mtm: MainThreadMarker,
        shared: Weak<ItemShared>,
        theme: &AppTheme,
        motion: Motion,
    ) -> Retained<ItemRowView> {
        let id = Rc::new(RefCell::new(String::new()));
        let check = CheckBox::new(mtm, CHECK_LABEL);
        let pressed = Rc::clone(&id);
        let owner = shared.clone();
        check.on_press(move || {
            if let Some(shared) = owner.upgrade() {
                shared.intent(ItemIntent::Check {
                    id: pressed.borrow().clone(),
                });
            }
        });
        let shown: Rc<RefCell<Option<(usize, ItemRow)>>> = Rc::default();
        let app = App::at(mtm);
        let toggle = Toggle::new(&app, theme, motion, "", false);
        let radio = Radio::new(&app, theme, "", false);
        let press = |shown: &Rc<RefCell<Option<(usize, ItemRow)>>>| {
            let shown = Rc::clone(shown);
            let owner = shared.clone();
            move || {
                let intent = control_intent(shown.borrow().as_ref().map(|(_, row)| row));
                if let (Some(intent), Some(shared)) = (intent, owner.upgrade()) {
                    shared.intent(intent);
                }
            }
        };
        toggle.on_press(press(&shown));
        radio.on_press(press(&shown));
        let this = ItemRowView::alloc(mtm).set_ivars(RowIvars {
            _live: ITEM_ROW.live(),
            shared,
            id,
            shown,
            check,
            toggle,
            radio,
            icon: NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO),
            title: label(mtm),
            sub: label(mtm),
            count: label(mtm),
            buttons: RefCell::new(Vec::new()),
            badges: RefCell::new(Vec::new()),
            unbound: {
                let field = label(mtm);
                field.setLineBreakMode(NSLineBreakMode::ByClipping);
                field
            },
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<ItemRowView> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        let ivars = view.ivars();
        view.addSubview(ivars.check.view());
        view.addSubview(ivars.toggle.ns_view());
        view.addSubview(ivars.radio.ns_view());
        view.addSubview(&ivars.icon);
        for field in [&ivars.title, &ivars.sub, &ivars.count, &ivars.unbound] {
            view.addSubview(field);
        }
        view
    }

    /// Плашки с подписями `texts`: лишние снимаются, недостающие заводятся, подписи и цвета —
    /// по строке и теме.
    fn fit_badges(&self, texts: &[String], colors: &shellio_theme::Colors) {
        let mut badges = self.ivars().badges.borrow_mut();
        while badges.len() > texts.len() {
            if let Some(badge) = badges.pop() {
                badge.view().removeFromSuperview();
            }
        }
        while badges.len() < texts.len() {
            let badge = KeyBadge::new(self.mtm(), "");
            self.addSubview(badge.view());
            badges.push(badge);
        }
        for (badge, text) in badges.iter().zip(texts) {
            badge.set_text(text);
            badge.apply_theme(colors);
        }
    }

    /// Кнопок столько, сколько у строки: лишние снимаются, недостающие заводятся.
    fn fit(&self, count: usize) {
        let mut buttons = self.ivars().buttons.borrow_mut();
        while buttons.len() > count {
            if let Some(button) = buttons.pop() {
                button.removeFromSuperview();
            }
        }
        while buttons.len() < count {
            let button = IconButton::new(self.mtm(), false);
            // SAFETY: цель — вид строки, кнопка — его подвид и живёт не дольше него; селектор
            // объявлен у класса строки с сигнатурой действия контрола.
            unsafe {
                button.setTarget(Some(self));
                button.setAction(Some(sel!(itemAction:)));
            }
            self.addSubview(&button);
            buttons.push(button);
        }
    }

    fn show(&self, index: usize, row: &ItemRow, theme: &AppTheme, motion: Motion) {
        self.fit(row.actions.len());
        let ivars = self.ivars();
        row.id.clone_into(&mut ivars.id.borrow_mut());
        let before = ivars
            .shown
            .borrow()
            .as_ref()
            .and_then(|(_, shown)| (shown.id == row.id).then_some(shown.control))
            .flatten();
        self.show_control(row, before, theme, motion);
        let colors = &theme.colors;
        let sizes = &theme.metrics.font;
        ivars.check.view().setHidden(row.check.is_none());
        let state = if row.check == Some(true) {
            CheckState::On
        } else {
            CheckState::Off
        };
        ivars.check.set_state(state, colors);
        let image = row.icon.as_deref().map(|name| {
            icon::colored(
                name,
                ROW_ICON,
                colors.text_2,
                colors.text_2,
                &NSString::from_str(""),
            )
        });
        ivars.icon.setImage(image.as_deref());
        ivars.icon.setHidden(row.icon.is_none());
        let ink = if row.dim { colors.text_3 } else { colors.text };
        set_text(&ivars.title, &row.title, &regular(sizes.body), ink);
        set_text(
            &ivars.sub,
            row.sub.as_deref().unwrap_or_default(),
            &regular(sizes.caption),
            colors.text_3,
        );
        ivars.sub.setHidden(!row.has_sub());
        set_text(
            &ivars.count,
            row.count.as_deref().unwrap_or_default(),
            &regular(sizes.small),
            colors.text_3,
        );
        ivars.count.setHidden(row.count.is_none());
        let badges = row.keys.as_ref().map(ItemKeys::badges).unwrap_or_default();
        self.fit_badges(&badges, colors);
        set_text(
            &ivars.unbound,
            UNBOUND_TEXT,
            &regular(sizes.small),
            colors.text_3,
        );
        ivars
            .unbound
            .setHidden(!matches!(row.keys, Some(ItemKeys::Unbound)));
        // Значок любой кнопки строки — `text-2` (`.row svg.i`), а не `text-3` кнопки-значка.
        let tint = layer::ns_color(colors.text_2);
        for (button, action) in ivars.buttons.borrow().iter().zip(&row.actions) {
            button.describe(
                &action.icon,
                TABLE_ACTION_ICON,
                &action.tip,
                &action.tip,
                &action.tip,
            );
            button.setContentTintColor(Some(&tint));
        }
        ivars.shown.replace(Some((index, row.clone())));
        self.place();
    }

    /// Контрол строки: переход переключателя идёт, только если вид показывает ту же строку с тем
    /// же контролом (`before`); переиспользованный под другую строку вид встаёт сразу.
    fn show_control(
        &self,
        row: &ItemRow,
        before: Option<ItemControl>,
        theme: &AppTheme,
        motion: Motion,
    ) {
        let ivars = self.ivars();
        let (toggle, radio) = (&ivars.toggle, &ivars.radio);
        toggle.set_theme(theme);
        toggle.set_motion(motion);
        radio.set_theme(theme);
        toggle
            .ns_view()
            .setHidden(!matches!(row.control, Some(ItemControl::Toggle(_))));
        radio
            .ns_view()
            .setHidden(!matches!(row.control, Some(ItemControl::Radio(_))));
        match row.control {
            Some(ItemControl::Toggle(on)) => {
                toggle.set_label(&row.title);
                if matches!(before, Some(ItemControl::Toggle(_))) {
                    toggle.set_on(on);
                } else {
                    toggle.set_on_now(on);
                }
            }
            Some(ItemControl::Radio(on)) => {
                radio.set_label(&row.title);
                radio.set_on(on);
            }
            None => {}
        }
    }

    fn slots(&self) -> Option<ItemSlots> {
        let ivars = self.ivars();
        let shown = ivars.shown.borrow();
        let (_, row) = shown.as_ref()?;
        let shared = ivars.shared.upgrade()?;
        let size = self.bounds().size;
        let keys: Vec<f64> = match row.keys {
            Some(ItemKeys::Bound(_)) => ivars.badges.borrow().iter().map(KeyBadge::width).collect(),
            Some(ItemKeys::Unbound) => vec![typeset(&ivars.unbound)],
            None => Vec::new(),
        };
        Some(item_row_slots(
            (size.width, size.height),
            lines(&shared.theme.get()),
            row,
            typeset(&ivars.count),
            &keys,
        ))
    }

    /// Части по [`item_row_slots`] на размере вида.
    fn place(&self) {
        let Some(slots) = self.slots() else {
            return;
        };
        let ivars = self.ivars();
        without_actions(|| {
            if let Some(check) = slots.check {
                ivars.check.place(check.x, check.y);
            }
            if let Some(glyph) = slots.glyph {
                let inset = (GLYPH - ROW_ICON) / 2.0;
                ivars.icon.setFrame(
                    Frame::new(glyph.x + inset, glyph.y + inset, ROW_ICON, ROW_ICON).rect(),
                );
            }
            place_text(self, &ivars.title, slots.title);
            if let Some(sub) = slots.sub {
                place_text(self, &ivars.sub, sub);
            }
            if let Some(count) = slots.count {
                place_text(self, &ivars.count, count);
            }
            if let Some(control) = slots.control {
                ivars.toggle.ns_view().setFrame(control.rect());
                ivars.radio.ns_view().setFrame(control.rect());
            }
            for (button, frame) in ivars.buttons.borrow().iter().zip(&slots.actions) {
                button.setFrame(frame.rect());
            }
            let shown_keys = ivars
                .shown
                .borrow()
                .as_ref()
                .and_then(|(_, row)| row.keys.clone());
            match shown_keys {
                Some(ItemKeys::Bound(_)) => {
                    for (badge, frame) in ivars.badges.borrow().iter().zip(&slots.keys) {
                        badge.place(frame.x, frame.y);
                    }
                }
                Some(ItemKeys::Unbound) => {
                    if let Some(frame) = slots.keys.first() {
                        place_text(self, &ivars.unbound, *frame);
                    }
                }
                None => {}
            }
        });
    }

    /// Прямоугольник `frame` вида строки в точках окна.
    fn window_frame(&self, frame: Frame) -> Frame {
        inspect::frame_of(self.convertRect_toView(frame.rect(), None))
    }

    /// Узлы строки под списком `parent`: строка `<id>` — прямоугольник `.row`, флажок `.check`,
    /// значок `.icon`, название `.label`, подпись `.sub`, часть справа `.trail` с плашками клавиш
    /// `.key.<n>` (у «Не назначено» текст несёт сама часть справа), числом `.sessions`, переключателем `.toggle` и его ручкой `.toggle.knob` или радио-кнопкой
    /// `.radio` и кнопками `.action.<id кнопки>`. С ключом `ck` части получают ключи сверки
    /// `K.row`: кнопки нумеруются по порядку, ключи контрола — от ключа строки, не части справа.
    fn nodes(
        &self,
        id: &str,
        parent: &str,
        ck: Option<&str>,
        theme: &AppTheme,
    ) -> Vec<InspectNode> {
        let Some(slots) = self.slots() else {
            return Vec::new();
        };
        let ivars = self.ivars();
        let shown = ivars.shown.borrow();
        let Some((_, row)) = shown.as_ref() else {
            return Vec::new();
        };
        // SAFETY: надвид вида ячейки — вид строки таблицы, пока вид показан.
        let Some(row_view) = (unsafe { self.superview() }) else {
            return Vec::new();
        };
        let key = |part: &str| ck.map(|ck| format!("{ck}.{part}"));
        let with = |node: InspectNode, key: Option<String>| match key {
            Some(key) => node.with_ck(key),
            None => node,
        };
        // Кадр строки — прямоугольник `.row` целиком, а не видимая часть: строку у края прокрутки
        // прототип мерит целиком.
        let mut node = inspect::node(id, "ListRow", Some(parent), &row_view, None, None);
        node.facts.frame = self.window_frame(slots.row);
        node.facts.role = Some("AXRow".to_owned());
        node.facts.label = Some(row.title.clone());
        let selected = row_view
            .downcast_ref::<objc2_app_kit::NSTableRowView>()
            .is_some_and(|row| row.isSelected());
        node.facts.selected = Some(selected);
        let fill = selected
            .then(|| style::rgba(&layer::ns_color(theme.colors.selection)))
            .flatten();
        let row_style = node.style.get_or_insert_with(style::Style::default);
        row_style.fill = fill;
        row_style.radius = Some(ROW_RADIUS);
        let mut nodes = vec![with(node, ck.map(str::to_owned))];
        if row.check.is_some() {
            nodes.push(with(
                ivars.check.node(&format!("{id}.check"), id),
                key("check"),
            ));
        }
        if let Some(name) = row.icon.as_deref() {
            let ink = style::rgba(&layer::ns_color(theme.colors.text_2));
            nodes.push(with(
                inspect::node(
                    &format!("{id}.icon"),
                    "Icon",
                    Some(id),
                    &ivars.icon,
                    None,
                    None,
                )
                .with_icon(name, ROW_ICON, ink),
                key("icon"),
            ));
        }
        nodes.push(with(
            inspect::typeset_node(&format!("{id}.label"), "Label", id, &ivars.title),
            key("label"),
        ));
        if row.has_sub() {
            nodes.push(with(
                inspect::typeset_node(&format!("{id}.sub"), "Label", id, &ivars.sub),
                key("sub"),
            ));
        }
        let Some(trail) = slots.trail else {
            return nodes;
        };
        let trail_id = format!("{id}.trail");
        let trail_node = if matches!(row.keys, Some(ItemKeys::Unbound)) {
            inspect::typeset_node(&trail_id, "RowTrail", id, &ivars.unbound)
        } else {
            inspect::rect_node(
                &trail_id,
                "RowTrail",
                id,
                inspect::object_id(self),
                self.window_frame(trail),
            )
        };
        nodes.push(with(
            trail_node,
            row.trail_keyed().then(|| key("trail")).flatten(),
        ));
        if matches!(row.keys, Some(ItemKeys::Bound(_))) {
            let badges = ivars.badges.borrow();
            for (n, badge_key) in badge_keys(ck, badges.len()).into_iter().enumerate() {
                nodes.push(with(
                    badges[n].node(&format!("{id}.key.{}", n + 1), &trail_id),
                    badge_key,
                ));
            }
        }
        if row.count.is_some() {
            nodes.push(with(
                inspect::typeset_node(&format!("{id}.sessions"), "Label", &trail_id, &ivars.count),
                key("sessions"),
            ));
        }
        if let Some(control) = row.control {
            let (control_id, control_key) = control_node(id, ck, control);
            let parent = Some(trail_id.as_str());
            match control {
                ItemControl::Toggle(_) => nodes.extend(ivars.toggle.inspect_keyed(
                    &control_id,
                    parent,
                    control_key.as_deref(),
                )),
                ItemControl::Radio(_) => nodes.push(ivars.radio.inspect_keyed(
                    &control_id,
                    parent,
                    control_key.as_deref(),
                )),
            }
        }
        for (n, (button, action)) in ivars.buttons.borrow().iter().zip(&row.actions).enumerate() {
            let tint = button
                .contentTintColor()
                .and_then(|color| style::rgba(&color));
            let action_id = format!("{id}.action.{}", action.id);
            let action_key = key(&format!("action.{}", n + 1));
            nodes.push(with(
                inspect::node(
                    &action_id,
                    "IconButton",
                    Some(&trail_id),
                    button,
                    Some(button.isEnabled()),
                    None,
                )
                .with_icon(&action.icon, TABLE_ACTION_ICON, tint),
                action_key.clone(),
            ));
            // Значок кнопки — свой узел `<кнопка>.icon`, как `K.iconBtn` прототипа.
            if let Some(icon) = inspect::button_image(
                &format!("{action_id}.icon"),
                &action_id,
                button,
                &action.icon,
            ) {
                nodes.push(with(icon, action_key.map(|key| format!("{key}.icon"))));
            }
        }
        nodes
    }
}

/// Поставщик видов строк: содержимое строки ищется по id в общем наборе.
struct ItemRows {
    shared: Weak<ItemShared>,
}

impl RowViews for ItemRows {
    fn heights(&self) -> (f64, f64) {
        let height = self.shared.upgrade().map_or(0.0, |shared| {
            item_list_row_height(lines(&shared.theme.get()), shared.height.get())
        });
        (height, height)
    }

    fn identifier(&self, _row: &Row) -> &'static str {
        ROW_VIEW
    }

    fn make(&self, mtm: MainThreadMarker, _row: &Row) -> Retained<NSView> {
        let (theme, motion) = self.shared.upgrade().map_or_else(
            || {
                let cell = ThemeCell::new(Appearance::Light, Contrast::Normal);
                (AppTheme::for_cell(cell), Motion::Reduced)
            },
            |shared| (shared.theme.get(), shared.motion.get()),
        );
        Retained::into_super(ItemRowView::new(mtm, self.shared.clone(), &theme, motion))
    }

    fn show(&self, view: &NSView, row: &Row, _selected: bool, theme: &AppTheme) {
        let (Some(view), Some(shared)) =
            (view.downcast_ref::<ItemRowView>(), self.shared.upgrade())
        else {
            return;
        };
        if let Some((index, spec)) = shared.rows.borrow().get(&row.id) {
            view.show(*index, spec, theme, shared.motion.get());
        }
    }

    fn selection(&self, bounds: NSRect) -> (NSRect, f64) {
        (
            NSRect::new(
                NSPoint::new(bounds.origin.x + ROW_MARGIN, bounds.origin.y),
                NSSize::new(
                    (bounds.size.width - 2.0 * ROW_MARGIN).max(0.0),
                    bounds.size.height,
                ),
            ),
            ROW_RADIUS,
        )
    }

    fn hover(&self) -> bool {
        true
    }
}

/// Список строк на главном потоке. Владелец держит один и переиспользует его.
pub struct ItemList {
    list: VirtualList,
    shared: Rc<ItemShared>,
}

impl ItemList {
    /// Пустой список; `on_intent` получает намерения на главном потоке изнутри AppKit и не должен
    /// синхронно менять список.
    pub fn new(app: &App, theme: &AppTheme, on_intent: impl Fn(ItemIntent) + 'static) -> ItemList {
        let shared = Rc::new(ItemShared {
            theme: Cell::new(*theme),
            motion: Cell::new(Motion::Reduced),
            height: Cell::new(RowHeight::default()),
            rows: RefCell::new(HashMap::new()),
            on_intent: Box::new(on_intent),
        });
        let picks = Rc::downgrade(&shared);
        let list = VirtualList::with_row_views(
            app,
            theme,
            ListState::default(),
            Rc::new(ItemRows {
                shared: Rc::downgrade(&shared),
            }),
            move |intent| {
                if let Some(shared) = picks.upgrade() {
                    shared.intent(match intent {
                        ListIntent::Select { id } => ItemIntent::Select { id },
                        ListIntent::Activate { id } => ItemIntent::Activate { id },
                        ListIntent::Cancel => ItemIntent::Cancel,
                    });
                }
            },
        )
        .unwrap_or_else(|_| unreachable!("пустое состояние списка проходит проверку"));
        list.keep_overlay_scroller();
        ItemList { list, shared }
    }

    /// Высота строки по теме и высоте строк состояния: шаг страницы владельца.
    #[must_use]
    pub fn row_height(&self) -> f64 {
        item_list_row_height(lines(&self.shared.theme.get()), self.shared.height.get())
    }

    #[must_use]
    pub fn state(&self) -> ItemListState {
        let list = self.list.state();
        let rows = self.shared.rows.borrow();
        let mut ordered: Vec<&(usize, ItemRow)> = rows.values().collect();
        ordered.sort_by_key(|(index, _)| *index);
        ItemListState {
            label: list.label,
            rows: ordered.into_iter().map(|(_, row)| row.clone()).collect(),
            selected: list.selected,
            height: self.shared.height.get(),
        }
    }

    /// Новое состояние: набор строк и высота меняются до списка — список показывает строки по
    /// ним.
    pub fn set_state(&self, state: &ItemListState) {
        self.shared.height.set(state.height);
        self.shared.rows.replace(
            state
                .rows
                .iter()
                .enumerate()
                .map(|(index, row)| (row.id.clone(), (index, row.clone())))
                .collect(),
        );
        // Дубли id строк владелец не выдаёт: модель отбрасывает их до вида.
        let _ = self.list.set_state(item_list_state(state));
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        if self.shared.theme.get() == *theme {
            return;
        }
        self.shared.theme.set(*theme);
        let _ = self.list.set_theme(theme);
    }

    /// Движение для перехода переключателей строк; до первого вызова перехода нет. При `Reduced`
    /// идущие переходы снимаются.
    pub fn set_motion(&self, motion: Motion) {
        if self.shared.motion.replace(motion) == motion {
            return;
        }
        for (_, view) in self.list.shown_views() {
            if let Some(view) = view.downcast_ref::<ItemRowView>() {
                view.ivars().toggle.set_motion(motion);
            }
        }
    }

    /// Прячет список или показывает его снова.
    pub fn set_hidden(&self, hidden: bool) {
        self.list.set_hidden(hidden);
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        self.list.ns_view()
    }

    /// Узлы `ui.inspect`: список `<id>` с фактами списка и видимые строки `<id>.row.<id строки>`
    /// с частями. С ключом `ck` строки получают ключи `<ck>.row.<n>` по номеру в выдаче, как
    /// строки `K.row` прототипа.
    #[must_use]
    pub fn inspect_keyed(
        &self,
        id: &str,
        parent: Option<&str>,
        ck: Option<&str>,
    ) -> Vec<InspectNode> {
        let mut nodes: Vec<InspectNode> =
            self.list.inspect(id, parent).into_iter().take(1).collect();
        let theme = self.shared.theme.get();
        for (_, view) in self.list.shown_views() {
            let Some(view) = view.downcast_ref::<ItemRowView>() else {
                continue;
            };
            let Some((index, row_id)) = view
                .ivars()
                .shown
                .borrow()
                .as_ref()
                .map(|(index, row)| (*index, row.id.clone()))
            else {
                continue;
            };
            let key = ck.map(|ck| format!("{ck}.row.{}", index + 1));
            nodes.extend(view.nodes(&format!("{id}.row.{row_id}"), id, key.as_deref(), &theme));
        }
        nodes
    }

    /// [`ItemList::inspect_keyed`] списка из `CLIP_LISTS` съёмщика прототипа (`.set-list`): узел,
    /// целиком лежащий за краем видимой области списка, теряет ключ сверки, как элемент `clipped`
    /// паспорта. Часть строки у края зоны видна системе, но не человеку.
    #[must_use]
    pub fn inspect_keyed_clipped(
        &self,
        id: &str,
        parent: Option<&str>,
        ck: Option<&str>,
    ) -> Vec<InspectNode> {
        let mut nodes = self.inspect_keyed(id, parent, ck);
        if let Some(seen) = nodes.first().map(|list| list.facts.frame) {
            unkey_clipped(nodes.iter_mut().skip(1), seen);
        }
        nodes
    }
}

/// Снимает ключ сверки с узлов вне видимой области списка `seen`.
fn unkey_clipped<'a>(nodes: impl Iterator<Item = &'a mut InspectNode>, seen: Frame) {
    for node in nodes {
        if !crate::picker_view::in_view(node.facts.frame, seen) {
            node.ck = None;
        }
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

    fn action(id: &str) -> TableAction {
        TableAction {
            id: id.to_owned(),
            icon: id.to_owned(),
            tip: id.to_owned(),
        }
    }

    fn row(actions: &[&str]) -> ItemRow {
        ItemRow {
            id: "a".to_owned(),
            check: Some(false),
            icon: Some("folder".to_owned()),
            title: "orbit".to_owned(),
            sub: Some("/src/orbit".to_owned()),
            count: None,
            actions: actions.iter().map(|id| action(id)).collect(),
            dim: false,
            control: None,
            keys: None,
        }
    }

    /// Строка раздела настроек: значок, название, подпись и контрол справа.
    fn control_row(control: ItemControl, sub: bool) -> ItemRow {
        ItemRow {
            id: "zone-left".to_owned(),
            check: None,
            icon: Some("sliders".to_owned()),
            title: "Левая зона".to_owned(),
            sub: sub.then(|| "Показана".to_owned()),
            count: None,
            actions: Vec::new(),
            dim: false,
            control: Some(control),
            keys: None,
        }
    }

    /// Нижняя зона `settings-keys-bottom`: тело списка кончается у y 687, строка `row.6` видна
    /// частью и ключ сохраняет, её значок у y 691,5 и подпись целиком за краем ключи теряют.
    #[test]
    fn parts_beyond_the_list_edge_lose_their_keys() {
        let seen = Frame::new(400.0, 507.0, 520.0, 180.0);
        let keyed = |id: &str, frame| {
            inspect::rect_node(id, "Label", "list", 0, frame).with_ck(format!("b.{id}"))
        };
        let mut nodes = [
            keyed("row.5", Frame::new(400.0, 640.0, 520.0, 36.0)),
            keyed("row.6", Frame::new(400.0, 676.0, 520.0, 36.0)),
            keyed("row.6.icon", Frame::new(412.0, 691.5, 15.0, 15.0)),
            keyed("row.6.sub", Frame::new(435.0, 688.0, 200.0, 14.0)),
        ];
        unkey_clipped(nodes.iter_mut(), seen);
        let keys: Vec<_> = nodes.iter().map(|node| node.ck.as_deref()).collect();
        assert_eq!(keys, [Some("b.row.5"), Some("b.row.6"), None, None]);
    }

    /// Строка с подписью — 2 + 18 + 14 + 2 = 36, без подписи — не меньше `--row` 26.
    #[test]
    fn row_height_follows_the_min_height_and_the_sub_line() {
        assert_eq!(item_row_height(LINES, true), 36.0);
        assert_eq!(item_row_height(LINES, false), 26.0);
    }

    /// `.row` в 300: поле 4, отступ 8, флажок 14, знак 16, столбик текста; справа кнопки 22
    /// через 6 у правого отступа; всё по середине высоты 36.
    #[test]
    fn parts_follow_the_row_of_the_prototype() {
        let slots = item_row_slots((300.0, 36.0), LINES, &row(&["minus", "more"]), 0.0, &[]);
        assert_eq!(slots.row, Frame::new(4.0, 0.0, 292.0, 36.0));
        assert_eq!(slots.check, Some(Frame::new(12.0, 11.0, 14.0, 14.0)));
        assert_eq!(slots.glyph, Some(Frame::new(34.0, 10.0, 16.0, 16.0)));
        // Кнопки: 22 + 6 + 22 = 50 до 288.
        assert_eq!(slots.trail, Some(Frame::new(238.0, 7.0, 50.0, 22.0)));
        assert_eq!(
            slots.actions,
            [
                Frame::new(238.0, 7.0, 22.0, 22.0),
                Frame::new(266.0, 7.0, 22.0, 22.0)
            ]
        );
        // Столбик: от 58 до промежутка перед частью справа.
        assert_eq!(slots.title, Frame::new(58.0, 2.0, 172.0, 18.0));
        assert_eq!(slots.sub, Some(Frame::new(58.0, 20.0, 172.0, 14.0)));
        assert_eq!(slots.count, None);
    }

    /// Число справа стоит перед кнопками через 6; без флажка и значка столбик начинается у
    /// отступа; пустая подпись места не берёт, название — по середине.
    #[test]
    fn count_leads_the_trail_and_missing_parts_take_no_room() {
        let bare = ItemRow {
            check: None,
            icon: None,
            sub: Some(String::new()),
            count: Some("3".to_owned()),
            ..row(&["more"])
        };
        let slots = item_row_slots((200.0, 26.0), LINES, &bare, 7.0, &[]);
        assert_eq!(slots.check, None);
        assert_eq!(slots.glyph, None);
        assert_eq!(slots.sub, None);
        assert_eq!(slots.title.x, 12.0);
        assert_eq!(slots.title.y, 4.0);
        assert_eq!(slots.trail, Some(Frame::new(153.0, 2.0, 35.0, 22.0)));
        assert_eq!(slots.count, Some(Frame::new(153.0, 4.0, 7.0, 18.0)));
        assert_eq!(slots.actions, [Frame::new(166.0, 2.0, 22.0, 22.0)]);
        let none = ItemRow {
            count: None,
            actions: Vec::new(),
            ..bare
        };
        assert!(!none.has_trail());
        let slots = item_row_slots((200.0, 26.0), LINES, &none, 0.0, &[]);
        assert_eq!(slots.trail, None);
        assert_eq!(slots.title.width, 176.0);
    }

    /// Строки списка несут id и название; флажок, бледность и кнопки меняют ревизию, и вид строки
    /// перезагружается, хотя название прежнее.
    #[test]
    fn list_rows_reload_when_a_box_or_the_buttons_change() {
        let state = ItemListState {
            label: "Все проекты".to_owned(),
            rows: vec![row(&["more"])],
            selected: Some("a".to_owned()),
            height: RowHeight::default(),
        };
        let list = item_list_state(&state);
        assert_eq!(list.label, "Все проекты");
        assert_eq!(list.selected.as_deref(), Some("a"));
        assert_eq!(list.rows[0].text, "orbit");
        let base = list.rows[0].content;
        let checked = ItemRow {
            check: Some(true),
            ..row(&["more"])
        };
        assert_ne!(item_row_revision(&checked), base);
        let dim = ItemRow {
            dim: true,
            ..row(&["more"])
        };
        assert_ne!(item_row_revision(&dim), base);
        assert_ne!(item_row_revision(&row(&["plus", "more"])), base);
        assert_eq!(item_row_revision(&row(&["more"])), base);
    }

    /// Высокая строка (`.row.tall`, отступ 5): с подписью 5 + 18 + 14 + 5 = 42, без подписи 28;
    /// обычная — 36 и 26; список по умолчанию — обычные строки с подписью, как до высоких строк.
    #[test]
    fn tall_rows_take_five_points_above_and_below() {
        let height = |tall, sub| item_list_row_height(LINES, RowHeight { tall, sub });
        assert_eq!(height(true, true), 42.0);
        assert_eq!(height(true, false), 28.0);
        assert_eq!(height(false, true), 36.0);
        assert_eq!(height(false, false), 26.0);
        assert_eq!(
            item_list_row_height(LINES, RowHeight::default()),
            item_row_height(LINES, true)
        );
        assert_eq!(ItemListState::default().height, RowHeight::default());
    }

    /// Переключатель 30×18 у правого отступа по середине высокой строки 42; столбик текста
    /// кончается за 8 до него.
    #[test]
    fn toggle_sits_at_the_right_padding_in_a_tall_row() {
        let row = control_row(ItemControl::Toggle(true), true);
        assert!(row.has_trail());
        let slots = item_row_slots((300.0, 42.0), LINES, &row, 0.0, &[]);
        assert_eq!(slots.check, None);
        assert_eq!(slots.glyph, Some(Frame::new(12.0, 13.0, 16.0, 16.0)));
        assert_eq!(slots.trail, Some(Frame::new(258.0, 12.0, 30.0, 18.0)));
        assert_eq!(slots.control, Some(Frame::new(258.0, 12.0, 30.0, 18.0)));
        assert_eq!(slots.count, None);
        assert!(slots.actions.is_empty());
        assert_eq!(slots.title, Frame::new(36.0, 5.0, 214.0, 18.0));
        assert_eq!(slots.sub, Some(Frame::new(36.0, 23.0, 214.0, 14.0)));
    }

    /// Радио-кнопка 14 у правого отступа по середине высокой строки без подписи 28.
    #[test]
    fn radio_sits_at_the_right_padding_in_a_tall_row() {
        let row = control_row(ItemControl::Radio(false), false);
        let slots = item_row_slots((300.0, 28.0), LINES, &row, 0.0, &[]);
        assert_eq!(slots.trail, Some(Frame::new(274.0, 7.0, 14.0, 14.0)));
        assert_eq!(slots.control, Some(Frame::new(274.0, 7.0, 14.0, 14.0)));
        assert_eq!(slots.title, Frame::new(36.0, 5.0, 230.0, 18.0));
        assert_eq!(slots.sub, None);
    }

    /// Справа по порядку: число, контрол, кнопки через 6; часть справа высотой с самую высокую.
    #[test]
    fn control_stands_between_the_count_and_the_buttons() {
        let row = ItemRow {
            count: Some("3".to_owned()),
            actions: vec![action("more")],
            ..control_row(ItemControl::Toggle(false), true)
        };
        let slots = item_row_slots((300.0, 36.0), LINES, &row, 7.0, &[]);
        // 7 + 6 + 30 + 6 + 22 = 71 до 288.
        assert_eq!(slots.trail, Some(Frame::new(217.0, 7.0, 71.0, 22.0)));
        assert_eq!(slots.count, Some(Frame::new(217.0, 9.0, 7.0, 18.0)));
        assert_eq!(slots.control, Some(Frame::new(230.0, 9.0, 30.0, 18.0)));
        assert_eq!(slots.actions, [Frame::new(266.0, 7.0, 22.0, 22.0)]);
    }

    /// Строки без контрола места под него не берут: кадры прежних списков не меняются.
    #[test]
    fn rows_without_a_control_keep_their_frames() {
        let slots = item_row_slots((300.0, 36.0), LINES, &row(&["more"]), 0.0, &[]);
        assert_eq!(slots.control, None);
        assert_eq!(slots.trail, Some(Frame::new(266.0, 7.0, 22.0, 22.0)));
        assert_eq!(slots.title, Frame::new(58.0, 2.0, 200.0, 18.0));
    }

    /// Нажатие контрола — намерение переключения показанной строки; вид, переиспользованный под
    /// строку без контрола, и пустой вид намерения не дают.
    #[test]
    fn control_press_toggles_the_shown_row() {
        for control in [ItemControl::Toggle(false), ItemControl::Radio(true)] {
            assert_eq!(
                control_intent(Some(&control_row(control, true))),
                Some(ItemIntent::Toggle {
                    id: "zone-left".to_owned()
                })
            );
        }
        assert_eq!(control_intent(Some(&row(&["more"]))), None);
        assert_eq!(control_intent(None), None);
    }

    /// Строка с переключателем в покое не залита, под указателем — `hover`, выбранная — `sel`
    /// и под указателем тоже: тон строки от контрола справа не зависит.
    #[test]
    fn row_with_a_control_keeps_the_row_tones() {
        use crate::components::virtual_list::{RowTone, row_tone};
        use shellio_theme::{Appearance, Cell as ThemeCell, Contrast};

        assert!(
            ItemRows {
                shared: Weak::new()
            }
            .hover()
        );
        for appearance in [Appearance::Light, Appearance::Dark] {
            let colors = AppTheme::for_cell(ThemeCell::new(appearance, Contrast::Normal)).colors;
            assert_eq!(row_tone(false, false).fill(&colors), None);
            assert_eq!(row_tone(true, false).fill(&colors), Some(colors.hover));
            assert_eq!(row_tone(false, true).fill(&colors), Some(colors.selection));
            assert_eq!(row_tone(true, true), RowTone::Selected);
            assert_ne!(colors.hover, colors.selection);
        }
    }

    /// Смена состояния контрола и высоты строк меняет ревизию строки; у списка по умолчанию
    /// ревизия — прежняя ревизия содержимого строки.
    #[test]
    fn rows_reload_when_the_control_or_the_height_changes() {
        let on = control_row(ItemControl::Toggle(true), true);
        let off = control_row(ItemControl::Toggle(false), true);
        assert_ne!(item_row_revision(&on), item_row_revision(&off));
        let radio = control_row(ItemControl::Radio(true), true);
        assert_ne!(item_row_revision(&on), item_row_revision(&radio));
        let state = |height| ItemListState {
            label: "Общие".to_owned(),
            rows: vec![on.clone()],
            selected: None,
            height,
        };
        let regular = item_list_state(&state(RowHeight::default()));
        assert_eq!(regular.rows[0].content, item_row_revision(&on));
        let tall = item_list_state(&state(RowHeight {
            tall: true,
            sub: true,
        }));
        assert_ne!(tall.rows[0].content, regular.rows[0].content);
    }

    /// Узлы контрола: переключатель `<ck>.toggle` с ручкой `<ck>.toggle.knob`, радио-кнопка
    /// `<ck>.radio` — шаблоны ключей строки тела `zone.{zone}.part.{n}.body.row.{n}`.
    #[test]
    fn control_nodes_take_the_row_keys() {
        use crate::radio::radio_keys;
        use crate::toggle::toggle_keys;

        let row_ck = "zone.center.part.1.body.row.4";
        let (id, ck) = control_node("s.row.zone-left", Some(row_ck), ItemControl::Toggle(true));
        let keys = toggle_keys(&id, ck.as_deref());
        let pairs: Vec<(&str, &str, Option<&str>)> = keys
            .iter()
            .map(|key| (key.id.as_str(), key.class, key.ck.as_deref()))
            .collect();
        assert_eq!(
            pairs,
            [
                (
                    "s.row.zone-left.toggle",
                    "Toggle",
                    Some("zone.center.part.1.body.row.4.toggle")
                ),
                (
                    "s.row.zone-left.toggle.knob",
                    "ToggleKnob",
                    Some("zone.center.part.1.body.row.4.toggle.knob")
                ),
            ]
        );
        let (id, ck) = control_node("s.row.dark", Some(row_ck), ItemControl::Radio(false));
        let keys = radio_keys(&id, ck.as_deref());
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].id, "s.row.dark.radio");
        assert_eq!(
            keys[0].ck.as_deref(),
            Some("zone.center.part.1.body.row.4.radio")
        );
        assert_eq!(
            control_node("r", None, ItemControl::Radio(true)),
            ("r.radio".to_owned(), None)
        );
    }

    #[test]
    fn a_lone_control_leaves_the_trail_unkeyed() {
        let mut row = ItemRow {
            id: "zone-left".to_owned(),
            check: None,
            icon: None,
            title: "Левая зона".to_owned(),
            sub: None,
            count: None,
            actions: Vec::new(),
            dim: false,
            control: Some(ItemControl::Toggle(true)),
            keys: None,
        };
        assert!(row.has_trail());
        assert!(!row.trail_keyed());
        row.control = Some(ItemControl::Radio(false));
        assert!(!row.trail_keyed());
        row.count = Some("2".to_owned());
        assert!(row.trail_keyed());
        row.control = None;
        assert!(row.trail_keyed());
    }

    /// Строка раздела «Клавиши»: значок, название, подпись — группа, справа клавиши.
    fn key_row(keys: ItemKeys) -> ItemRow {
        ItemRow {
            id: "palette.open".to_owned(),
            check: None,
            icon: Some("keys".to_owned()),
            title: "Палитра команд".to_owned(),
            sub: Some("Команды".to_owned()),
            count: None,
            actions: Vec::new(),
            dim: false,
            control: None,
            keys: Some(keys),
        }
    }

    fn chords(sequences: &[&[&str]]) -> Vec<Vec<String>> {
        sequences
            .iter()
            .map(|sequence| sequence.iter().map(|chord| (*chord).to_owned()).collect())
            .collect()
    }

    /// Подписи плашек — по правилу `K.kbd` подряд через все слоты; без последовательностей —
    /// «Не назначено».
    #[test]
    fn keys_turn_into_badges_of_every_slot() {
        let keys = ItemKeys::of(chords(&[&["Cmd-k"], &["Space", "Space"], &["Ctrl-w", "h"]]));
        assert_eq!(
            keys.badges(),
            ["⌘K", "Space", "Space", "Ctrl", "w", "h"].map(str::to_owned)
        );
        assert_eq!(ItemKeys::of(Vec::new()), ItemKeys::Unbound);
        assert_eq!(ItemKeys::of(vec![Vec::new()]), ItemKeys::Unbound);
        assert!(ItemKeys::Unbound.badges().is_empty());
    }

    /// Плашки 17 у правого отступа по середине строки 36: соседние — через 6 + 3 = 9; столбик
    /// текста кончается за 8 до первой.
    #[test]
    fn badges_stand_nine_apart_at_the_right_padding() {
        let row = key_row(ItemKeys::of(chords(&[&["Cmd-k"], &["Space", "Space"]])));
        assert!(row.has_trail());
        assert!(!row.trail_keyed());
        let slots = item_row_slots((300.0, 36.0), LINES, &row, 0.0, &[24.0, 41.5, 41.5]);
        // 24 + 9 + 41,5 + 9 + 41,5 = 125 до 288.
        assert_eq!(slots.trail, Some(Frame::new(163.0, 9.5, 125.0, 17.0)));
        assert_eq!(
            slots.keys,
            [
                Frame::new(163.0, 9.5, 24.0, 17.0),
                Frame::new(196.0, 9.5, 41.5, 17.0),
                Frame::new(246.5, 9.5, 41.5, 17.0),
            ]
        );
        assert_eq!(slots.title, Frame::new(36.0, 2.0, 119.0, 18.0));
        assert_eq!(slots.count, None);
        assert_eq!(slots.control, None);
    }

    /// «Не назначено» — текст части справа высотой строки текста; часть справа несёт ключ.
    #[test]
    fn unbound_text_is_the_trail_itself() {
        let row = key_row(ItemKeys::Unbound);
        assert!(row.trail_keyed());
        let slots = item_row_slots((300.0, 36.0), LINES, &row, 0.0, &[70.0]);
        assert_eq!(slots.trail, Some(Frame::new(218.0, 9.0, 70.0, 18.0)));
        assert_eq!(slots.keys, [Frame::new(218.0, 9.0, 70.0, 18.0)]);
        assert_eq!(slots.title, Frame::new(36.0, 2.0, 174.0, 18.0));
    }

    /// Узкая строка: часть справа не сжимается, название уступает место до нуля, плашки и «Не
    /// назначено» уходят за правый край целиком и обрезаются списком.
    #[test]
    fn narrow_row_gives_the_title_away_before_the_keys() {
        let row = key_row(ItemKeys::of(chords(&[&["Space", "Space", "Space"]])));
        let slots = item_row_slots((120.0, 36.0), LINES, &row, 0.0, &[41.5, 41.5, 41.5]);
        assert_eq!(slots.title.width, 0.0);
        assert_eq!(slots.trail, Some(Frame::new(36.0, 9.5, 142.5, 17.0)));
        assert_eq!(slots.keys[2], Frame::new(137.0, 9.5, 41.5, 17.0));
        let unbound = key_row(ItemKeys::Unbound);
        let slots = item_row_slots((100.0, 36.0), LINES, &unbound, 0.0, &[70.0]);
        assert_eq!(slots.title.width, 0.0);
        assert_eq!(slots.keys, [Frame::new(36.0, 9.0, 70.0, 18.0)]);
    }

    /// Ключи плашек по правилу `K.kbd`: одна — `<ck>.key`, несколько — `<ck>.key.<n>`.
    #[test]
    fn badge_keys_follow_the_kbd_rule() {
        let ck = "zone.center.part.1.body.row.3";
        assert_eq!(
            badge_keys(Some(ck), 1),
            [Some("zone.center.part.1.body.row.3.key".to_owned())]
        );
        assert_eq!(
            badge_keys(Some(ck), 3),
            (1..=3)
                .map(|n| Some(format!("zone.center.part.1.body.row.3.key.{n}")))
                .collect::<Vec<_>>()
        );
        assert_eq!(badge_keys(None, 2), [None, None]);
    }

    /// Смена клавиш меняет ревизию строки, и вид строки перезагружается.
    #[test]
    fn rows_reload_when_the_keys_change() {
        let bound = key_row(ItemKeys::of(chords(&[&["Cmd-k"]])));
        let other = key_row(ItemKeys::of(chords(&[&["Cmd-j"]])));
        let unbound = key_row(ItemKeys::Unbound);
        assert_ne!(item_row_revision(&bound), item_row_revision(&other));
        assert_ne!(item_row_revision(&bound), item_row_revision(&unbound));
        let none = ItemRow {
            keys: None,
            ..unbound.clone()
        };
        assert_ne!(item_row_revision(&none), item_row_revision(&unbound));
    }

    /// Строка с плашками в покое не залита, под указателем — `hover`, выбранная — `sel` и под
    /// указателем тоже: тон строки от плашек справа не зависит, плашка остаётся `kbd`.
    #[test]
    fn row_with_badges_keeps_the_row_tones() {
        use crate::components::virtual_list::{RowTone, row_tone};
        use shellio_theme::{Appearance, Cell as ThemeCell, Contrast};

        let row = key_row(ItemKeys::of(chords(&[&["Cmd-k"]])));
        assert!(row.keys.is_some());
        for appearance in [Appearance::Light, Appearance::Dark] {
            let colors = AppTheme::for_cell(ThemeCell::new(appearance, Contrast::Normal)).colors;
            assert_eq!(row_tone(false, false).fill(&colors), None);
            assert_eq!(row_tone(true, false).fill(&colors), Some(colors.hover));
            assert_eq!(row_tone(false, true).fill(&colors), Some(colors.selection));
            assert_eq!(row_tone(true, true), RowTone::Selected);
            assert_ne!(colors.kbd, colors.selection);
        }
    }
}
