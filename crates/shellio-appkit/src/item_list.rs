//! Список строк `.row` прототипа (`K.row`, `app.css:232`) с частями: флажок слева (`lead`), знак
//! 16 со значком 15 (`.row-g`), название и подпись под ним столбиком (`.row-m`), справа (`.row-r`)
//! число и кнопки-значки через 6. Строка — поле 4 по краям, отступ 8, промежуток 8, заливка
//! курсора `sel` с радиусом 5; бледная строка (`.row.dim`) красит `text-3` только название.
//!
//! Чистая часть — высота [`item_row_height`] и места частей [`item_row_slots`]; вид — поставщик
//! видов [`RowViews`] списка [`VirtualList`]: курсор, прокрутка и переиспользование видов
//! остаются у списка. Щелчок и `AXPress` флажка и кнопок строки отдают свои намерения и строку не
//! выбирают.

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
use shellio_theme::{AppTheme, Srgb8};

use crate::app::App;
use crate::check_box::{CHECK_SIDE, CheckBox, CheckState};
use crate::chrome_bar::Frame;
use crate::components::virtual_list::model::{ListIntent, ListState, Row};
use crate::components::virtual_list::{RowViews, VirtualList};
use crate::counters::{Live, counter};
use crate::icon;
use crate::icon_button::IconButton;
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::overview::{GLYPH, OverviewLines, ROW_GAP, ROW_ICON};
use crate::popover_rows::{ROW_MARGIN, ROW_PAD_Y};
use crate::sheet_rows::lines;
use crate::style;
use crate::table_model::{TABLE_ACTION, TABLE_ACTION_ICON, TableAction};

counter!(ITEM_ROW, Class, "ShellioItemRow");

/// Идентификатор переиспользования вида строки.
const ROW_VIEW: &str = "shellio.items.row";
/// Отступ строки слева и справа (`.row { padding: 2px 8px }`).
const ROW_PAD_X: f64 = 8.0;
/// Промежуток частей справа (`.row-r { gap: 6px }`).
const TRAIL_GAP: f64 = 6.0;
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
}

impl ItemRow {
    /// Справа что-то есть: число или кнопки (`.row-r` с ключом `.trail`).
    #[must_use]
    pub fn has_trail(&self) -> bool {
        self.count.is_some() || !self.actions.is_empty()
    }

    fn has_sub(&self) -> bool {
        self.sub.as_deref().is_some_and(|sub| !sub.is_empty())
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
}

/// Высота строки при межстрочных интервалах `lines`: не меньше `--row`, строка с подписью выше на
/// строку подписи (`.row { min-height: var(--row); padding: 2px 8px }`).
#[must_use]
pub fn item_row_height(lines: OverviewLines, sub: bool) -> f64 {
    let text = lines.body + if sub { lines.caption } else { 0.0 };
    (2.0 * ROW_PAD_Y + text).max(lines.row)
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
    /// Часть справа `.row-r`: число и кнопки.
    pub trail: Option<Frame>,
    pub count: Option<Frame>,
    pub actions: Vec<Frame>,
}

/// Части строки `row` в виде шириной `width` и высотой `height`: флажок, знак, столбик названия и
/// подписи по середине высоты, справа число шириной `count` и кнопки через 6 у правого поля; всё
/// по середине высоты (`align-items: center`).
#[must_use]
pub fn item_row_slots(
    (width, height): (f64, f64),
    lines: OverviewLines,
    row: &ItemRow,
    count: f64,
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
    let mut widths: Vec<f64> = Vec::new();
    if row.count.is_some() {
        widths.push(count);
    }
    widths.extend(row.actions.iter().map(|_| TABLE_ACTION));
    let (trail, count_frame, actions) = if widths.is_empty() {
        (None, None, Vec::new())
    } else {
        let gaps = TRAIL_GAP * (widths.len() - 1) as f64;
        let trail_width = widths.iter().sum::<f64>() + gaps;
        let trail_height = if row.actions.is_empty() {
            lines.body
        } else {
            TABLE_ACTION.max(if row.count.is_some() { lines.body } else { 0.0 })
        };
        let start = (end - trail_width).max(x);
        let trail = Frame::new(start, middle(trail_height), trail_width, trail_height);
        let mut at = start;
        let count_frame = row.count.as_ref().map(|_| {
            let frame = Frame::new(at, middle(lines.body), count, lines.body);
            at += count + TRAIL_GAP;
            frame
        });
        let actions = row
            .actions
            .iter()
            .map(|_| {
                let frame = Frame::new(at, middle(TABLE_ACTION), TABLE_ACTION, TABLE_ACTION);
                at += TABLE_ACTION + TRAIL_GAP;
                frame
            })
            .collect();
        (Some(trail), count_frame, actions)
    };
    let main_end = trail.map_or(end, |trail| trail.x - ROW_GAP);
    let main = (main_end - x).max(0.0);
    let sub = row.has_sub();
    let text = lines.body + if sub { lines.caption } else { 0.0 };
    let top = middle(text);
    ItemSlots {
        row: row_frame,
        check,
        glyph,
        title: Frame::new(x, top, main, lines.body),
        sub: sub.then(|| Frame::new(x, top + lines.body, main, lines.caption)),
        trail,
        count: count_frame,
        actions,
    }
}

/// Ревизия содержимого строки для списка: её смена перезагружает вид строки.
#[must_use]
pub fn item_row_revision(row: &ItemRow) -> u64 {
    let mut hasher = DefaultHasher::new();
    row.hash(&mut hasher);
    hasher.finish()
}

/// Строки списка по состоянию: id строки, название для чтений и ревизия содержимого.
#[must_use]
pub fn item_list_state(state: &ItemListState) -> ListState {
    ListState {
        label: state.label.clone(),
        rows: state
            .rows
            .iter()
            .map(|row| Row {
                content: item_row_revision(row),
                ..Row::new(&row.id, &row.title)
            })
            .collect(),
        selected: state.selected.clone(),
    }
}

/// Часть списка, которую читают виды строк.
struct ItemShared {
    theme: Cell<AppTheme>,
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
    /// Номер строки в выдаче и её содержимое.
    shown: RefCell<Option<(usize, ItemRow)>>,
    check: CheckBox,
    icon: Retained<NSImageView>,
    title: Retained<NSTextField>,
    sub: Retained<NSTextField>,
    count: Retained<NSTextField>,
    buttons: RefCell<Vec<Retained<IconButton>>>,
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
    fn new(mtm: MainThreadMarker, shared: Weak<ItemShared>) -> Retained<ItemRowView> {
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
        let this = ItemRowView::alloc(mtm).set_ivars(RowIvars {
            _live: ITEM_ROW.live(),
            shared,
            id,
            shown: RefCell::new(None),
            check,
            icon: NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO),
            title: label(mtm),
            sub: label(mtm),
            count: label(mtm),
            buttons: RefCell::new(Vec::new()),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<ItemRowView> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        let ivars = view.ivars();
        view.addSubview(ivars.check.view());
        view.addSubview(&ivars.icon);
        for field in [&ivars.title, &ivars.sub, &ivars.count] {
            view.addSubview(field);
        }
        view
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

    fn show(&self, index: usize, row: &ItemRow, theme: &AppTheme) {
        self.fit(row.actions.len());
        let ivars = self.ivars();
        row.id.clone_into(&mut ivars.id.borrow_mut());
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

    fn slots(&self) -> Option<ItemSlots> {
        let ivars = self.ivars();
        let shown = ivars.shown.borrow();
        let (_, row) = shown.as_ref()?;
        let shared = ivars.shared.upgrade()?;
        let size = self.bounds().size;
        Some(item_row_slots(
            (size.width, size.height),
            lines(&shared.theme.get()),
            row,
            typeset(&ivars.count),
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
            for (button, frame) in ivars.buttons.borrow().iter().zip(&slots.actions) {
                button.setFrame(frame.rect());
            }
        });
    }

    /// Прямоугольник `frame` вида строки в точках окна.
    fn window_frame(&self, frame: Frame) -> Frame {
        inspect::frame_of(self.convertRect_toView(frame.rect(), None))
    }

    /// Узлы строки под списком `parent`: строка `<id>` — прямоугольник `.row`, флажок `.check`,
    /// значок `.icon`, название `.label`, подпись `.sub`, часть справа `.trail` с числом
    /// `.sessions` и кнопками `.action.<id кнопки>`. С ключом `ck` части получают ключи сверки
    /// `K.row`: кнопки нумеруются по порядку.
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
        nodes.push(with(
            inspect::rect_node(
                &trail_id,
                "RowTrail",
                id,
                inspect::object_id(self),
                self.window_frame(trail),
            ),
            key("trail"),
        ));
        if row.count.is_some() {
            nodes.push(with(
                inspect::typeset_node(&format!("{id}.sessions"), "Label", &trail_id, &ivars.count),
                key("sessions"),
            ));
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
            item_row_height(lines(&shared.theme.get()), true)
        });
        (height, height)
    }

    fn identifier(&self, _row: &Row) -> &'static str {
        ROW_VIEW
    }

    fn make(&self, mtm: MainThreadMarker, _row: &Row) -> Retained<NSView> {
        Retained::into_super(ItemRowView::new(mtm, self.shared.clone()))
    }

    fn show(&self, view: &NSView, row: &Row, _selected: bool, theme: &AppTheme) {
        let (Some(view), Some(shared)) =
            (view.downcast_ref::<ItemRowView>(), self.shared.upgrade())
        else {
            return;
        };
        if let Some((index, spec)) = shared.rows.borrow().get(&row.id) {
            view.show(*index, spec, theme);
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

    /// Высота строки по теме: шаг страницы владельца.
    #[must_use]
    pub fn row_height(&self) -> f64 {
        item_row_height(lines(&self.shared.theme.get()), true)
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
        }
    }

    /// Новое состояние: набор строк меняется до списка — список показывает строки по нему.
    pub fn set_state(&self, state: &ItemListState) {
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
        }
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
        let slots = item_row_slots((300.0, 36.0), LINES, &row(&["minus", "more"]), 0.0);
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
        let slots = item_row_slots((200.0, 26.0), LINES, &bare, 7.0);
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
        let slots = item_row_slots((200.0, 26.0), LINES, &none, 0.0);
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
}
