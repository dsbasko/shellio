//! Вид таблицы тела — `.tbl` прототипа в окне: строка заголовков высотой 26 закреплена над
//! прокруткой (`position: sticky`), поэтому она — полоса над списком, а не его строка; строки —
//! поставщик видов [`RowViews`] списка [`VirtualList`]: курсор, прокрутка и переиспользование видов
//! остаются у списка. Ячейки — флажок, название с отметкой, подпись, пустая и кнопки-значки
//! ([`crate::table_model`]). Щелчок и `AXPress` флажка, общего флажка и кнопок строки отдают свои
//! намерения и строку не выбирают.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSFont, NSFontWeightMedium, NSFontWeightRegular, NSLineBreakMode, NSResponder, NSTextAlignment,
    NSTextField, NSView,
};
use objc2_foundation::{NSRect, NSSize, NSString};
use shellio_theme::{AppTheme, Srgb8};

use crate::app::App;
use crate::check_box::{CheckBox, CheckState};
use crate::chrome_bar::Frame;
use crate::components::virtual_list::model::{ListIntent, ListState, Row};
use crate::components::virtual_list::{RowViews, VirtualList};
use crate::counters::{Live, counter};
use crate::font;
use crate::icon_button::IconButton;
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::style;
use crate::table_model::{
    CellPart, TABLE_ACTION, TABLE_ACTION_ICON, TABLE_HEAD_HEIGHT, TABLE_LINE, TABLE_ROW_HEIGHT,
    TableAction, TableCell, TableColumn, TableHead, TableKeys, TableRow, cell_parts,
    table_action_frames, table_check_top, table_columns_layout, table_height, table_middle,
    table_row_text,
};

counter!(TABLE_BOX, Class, "ShellioTableBox");
counter!(TABLE_CELL, Class, "ShellioTableRow");

/// Идентификатор переиспользования вида строки.
const ROW_VIEW: &str = "shellio.table.row";
/// Промежуток названия и отметки (`.cat-t { gap: 6px }`).
const MARK_GAP: f64 = 6.0;
/// AX-имя флажка строки и общего флажка.
const CHECK_LABEL: &str = "Выбрать";
const CHECK_ALL_LABEL: &str = "Выбрать все";

/// Что показывает таблица.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableState {
    /// AX-имя таблицы.
    pub label: String,
    pub columns: Vec<TableColumn>,
    pub rows: Vec<TableRow>,
    /// Строка под курсором (`tr.on`).
    pub selected: Option<String>,
}

/// Намерение таблицы. Вызывается на главном потоке изнутри AppKit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableIntent {
    /// Щелчок по строке, Up и Down при фокусе в таблице.
    Select { id: String },
    /// `Enter` при фокусе в таблице.
    Activate { id: String },
    /// `Escape` при фокусе в таблице.
    Cancel,
    /// Флажок строки.
    Check { id: String },
    /// Общий флажок заголовка.
    CheckAll,
    /// Кнопка строки `row` с id `action`.
    Action { row: String, action: String },
}

/// Ревизия содержимого строки для списка: её смена перезагружает вид строки. Колонки входят в неё:
/// их ширины и состав меняют раскладку ячеек.
#[must_use]
pub fn table_row_revision(row: &TableRow, columns: &[TableColumn]) -> u64 {
    let mut hasher = DefaultHasher::new();
    row.hash(&mut hasher);
    for column in columns {
        column.key.hash(&mut hasher);
        column.head.hash(&mut hasher);
        column.width.map(f64::to_bits).hash(&mut hasher);
        column.numeric.hash(&mut hasher);
    }
    hasher.finish()
}

/// Строки списка по состоянию таблицы: id строки, текст для чтений и ревизия содержимого.
#[must_use]
pub fn table_list_state(state: &TableState) -> ListState {
    ListState {
        label: state.label.clone(),
        rows: state
            .rows
            .iter()
            .map(|row| Row {
                content: table_row_revision(row, &state.columns),
                ..Row::new(&row.id, &table_row_text(row))
            })
            .collect(),
        selected: state.selected.clone(),
    }
}

/// Часть таблицы, которую читают виды строк и заголовка.
struct TableShared {
    theme: Cell<AppTheme>,
    columns: RefCell<Vec<TableColumn>>,
    /// Строки по id с номером в выдаче: номер — ключ сверки строки.
    rows: RefCell<HashMap<String, (usize, TableRow)>>,
    on_intent: Rc<dyn Fn(TableIntent)>,
    head: Retained<TableBox>,
    head_line: Retained<NSView>,
    head_check: CheckBox,
    /// Подписи заголовков по колонкам; у колонки без подписи — `None`.
    head_labels: RefCell<Vec<Option<Retained<NSTextField>>>>,
    scroll: Retained<NSView>,
}

impl TableShared {
    fn intent(&self, intent: TableIntent) {
        (self.on_intent)(intent);
    }

    /// Полоса заголовков сверху, список под ней.
    fn place(&self, size: NSSize) {
        let width = size.width.max(0.0);
        let head = TABLE_HEAD_HEIGHT.min(size.height.max(0.0));
        without_actions(|| {
            self.head.setFrame(Frame::new(0.0, 0.0, width, head).rect());
            self.scroll
                .setFrame(Frame::new(0.0, head, width, (size.height - head).max(0.0)).rect());
            self.head_line
                .setFrame(Frame::new(0.0, head - TABLE_LINE, width, TABLE_LINE).rect());
        });
        self.place_head(width);
    }

    /// Части заголовка по колонкам: общий флажок у поля ячейки, подписи по месту содержимого,
    /// числовые — к правому полю.
    fn place_head(&self, width: f64) {
        let columns = self.columns.borrow();
        let spans = table_columns_layout(width, &columns);
        let labels = self.head_labels.borrow();
        let mut check = false;
        for ((column, span), label) in columns.iter().zip(&spans).zip(labels.iter()) {
            let content = span.content();
            match (&column.head, label) {
                (TableHead::Check(_), _) => {
                    check = true;
                    self.head_check
                        .place(content.x, table_check_top(TABLE_HEAD_HEIGHT));
                }
                (TableHead::Label(_), Some(field)) => {
                    place_text(
                        &self.head,
                        field,
                        content.x,
                        content.width,
                        TABLE_HEAD_HEIGHT - TABLE_LINE,
                        column.numeric,
                    );
                }
                _ => {}
            }
        }
        self.head_check.view().setHidden(!check);
    }

    /// Свойства ячейки заголовка: фон полосы и её линия снизу — внутренней тенью `0 -1` каждой
    /// ячейки (`.tbl th { box-shadow: inset 0 -1px 0 var(--line) }`).
    fn head_cell_style(&self) -> Option<style::Style> {
        let fill = self
            .head
            .layer()
            .and_then(|head| style::layer_style(&head).fill);
        let line = self
            .head_line
            .layer()
            .and_then(|line| style::layer_style(&line).fill);
        let head = style::Style {
            fill,
            shadow: line
                .map(|color| style::ShadowFacts {
                    color,
                    x: 0.0,
                    y: -TABLE_LINE,
                    blur: 0.0,
                    spread: 0.0,
                    inset: true,
                })
                .into_iter()
                .collect(),
            ..style::Style::default()
        };
        (!head.is_empty()).then_some(head)
    }

    /// Подписи заголовка заводятся заново при смене колонок, краски и тексты — по теме.
    fn show_head(&self) {
        let mtm = self.head.mtm();
        let theme = self.theme.get();
        let columns = self.columns.borrow();
        {
            let mut labels = self.head_labels.borrow_mut();
            for field in labels.drain(..).flatten() {
                field.removeFromSuperview();
            }
            for column in columns.iter() {
                labels.push(match &column.head {
                    TableHead::Label(text) if !text.is_empty() => {
                        let field = label(mtm);
                        self.head.addSubview(&field);
                        set_text(
                            &field,
                            text,
                            &medium(theme.metrics.font.small),
                            theme.colors.text_3,
                        );
                        Some(field)
                    }
                    TableHead::Label(_) | TableHead::Check(_) | TableHead::Blank => None,
                });
            }
        }
        let check = columns.iter().find_map(|column| match column.head {
            TableHead::Check(state) => Some(state),
            TableHead::Label(_) | TableHead::Blank => None,
        });
        self.head_check
            .set_state(check.unwrap_or(CheckState::Off), &theme.colors);
        if let Some(line) = self.head_line.layer() {
            without_actions(|| layer::set_fill(&line, theme.colors.line));
        }
        // Закреплённый `th` — фон `surface`, в плитке это `panel` (`.panel { --surface: var(--panel) }`):
        // строки под ним при прокрутке не просвечивают.
        if let Some(head) = self.head.layer() {
            without_actions(|| layer::set_fill(&head, theme.colors.panel));
        }
        drop(columns);
        self.place_head(self.head.frame().size.width);
    }
}

struct BoxIvars {
    _live: Live,
    /// У корня — таблица, чьи части он ставит по своему размеру; у полосы заголовков — нет.
    shared: RefCell<Weak<TableShared>>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioTableBox"]
    #[ivars = BoxIvars]
    struct TableBox;

    impl TableBox {
        // SAFETY: селектор и результат — как у `isFlipped` NSView.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // SAFETY: селектор и аргумент — как у `setFrameSize:` NSView.
        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: `setFrameSize:` у NSView с тем же размером.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            if let Some(shared) = self.ivars().shared.borrow().upgrade() {
                shared.place(size);
            }
        }
    }
);

impl TableBox {
    fn new(mtm: MainThreadMarker) -> Retained<TableBox> {
        let this = TableBox::alloc(mtm).set_ivars(BoxIvars {
            _live: TABLE_BOX.live(),
            shared: RefCell::new(Weak::new()),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<TableBox> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        view.setWantsLayer(true);
        view
    }
}

fn label(mtm: MainThreadMarker) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&NSString::from_str(""), mtm);
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    field.setMaximumNumberOfLines(1);
    field
}

// Цифры таблицы — табличные (`.tbl { font-variant-numeric: tabular-nums }`).
fn regular(size: f64) -> Retained<NSFont> {
    // SAFETY: вес шрифта — неизменяемая константа AppKit.
    NSFont::monospacedDigitSystemFontOfSize_weight(size, unsafe { NSFontWeightRegular })
}

fn medium(size: f64) -> Retained<NSFont> {
    // SAFETY: вес шрифта — неизменяемая константа AppKit.
    NSFont::monospacedDigitSystemFontOfSize_weight(size, unsafe { NSFontWeightMedium })
}

/// Текст подписи шрифтом `font` цветом `color`, набранный как в браузере.
fn set_text(field: &NSTextField, text: &str, font: &NSFont, color: Srgb8) {
    let color = layer::ns_color(color);
    field.setFont(Some(font));
    field.setTextColor(Some(&color));
    field.setAttributedStringValue(&style::typeset_text(text, font, &color, 0.0));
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

/// Подпись в месте `x`…`x + width` строки высотой `height` по середине; набор шире места
/// обрезается многоточием, числовая встаёт к правому краю места.
fn place_text(host: &NSView, field: &NSTextField, x: f64, width: f64, height: f64, numeric: bool) {
    let natural = typeset(field);
    let shown = natural.min(width.max(0.0));
    let line = field.fittingSize().height.ceil();
    let start = if numeric { x + width - shown } else { x };
    field.setAlignment(if numeric {
        NSTextAlignment::Right
    } else {
        NSTextAlignment::Left
    });
    field.setFrame(style::label_field_rect(
        host,
        Frame::new(start, table_middle(height, line), shown, line),
    ));
}

/// Виды ячейки по её виду в строке.
enum CellView {
    Check(CheckBox),
    Title {
        label: Retained<NSTextField>,
        mark: Retained<NSTextField>,
    },
    Text(Retained<NSTextField>),
    Blank,
    Actions(Vec<Retained<IconButton>>),
}

impl CellView {
    fn fits(&self, cell: &TableCell) -> bool {
        match (self, cell) {
            (CellView::Check(_), TableCell::Check(_))
            | (CellView::Title { .. }, TableCell::Title { .. })
            | (CellView::Text(_), TableCell::Text { .. })
            | (CellView::Blank, TableCell::Blank) => true,
            (CellView::Actions(buttons), TableCell::Actions(actions)) => {
                buttons.len() == actions.len()
            }
            _ => false,
        }
    }

    fn remove(&self) {
        match self {
            CellView::Check(check) => check.view().removeFromSuperview(),
            CellView::Title { label, mark } => {
                label.removeFromSuperview();
                mark.removeFromSuperview();
            }
            CellView::Text(field) => field.removeFromSuperview(),
            CellView::Blank => {}
            CellView::Actions(buttons) => {
                for button in buttons {
                    button.removeFromSuperview();
                }
            }
        }
    }
}

/// Строка, которую показывает вид: номер в выдаче, содержимое и колонки.
#[derive(Default)]
struct Shown {
    index: usize,
    row: Option<TableRow>,
    columns: Vec<TableColumn>,
}

struct CellIvars {
    _live: Live,
    shared: Weak<TableShared>,
    /// Id показанной строки: его читают нажатия флажка и кнопок переиспользованного вида.
    id: Rc<RefCell<String>>,
    shown: RefCell<Shown>,
    parts: RefCell<Vec<CellView>>,
    line: Retained<NSView>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioTableRow"]
    #[ivars = CellIvars]
    struct TableRowView;

    impl TableRowView {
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
        #[unsafe(method(rowAction:))]
        fn row_action(&self, sender: &AnyObject) {
            let ivars = self.ivars();
            let action = {
                let parts = ivars.parts.borrow();
                let shown = ivars.shown.borrow();
                let cells = shown.row.as_ref().map(|row| row.cells.as_slice()).unwrap_or_default();
                parts.iter().zip(cells).find_map(|(part, cell)| match (part, cell) {
                    (CellView::Actions(buttons), TableCell::Actions(actions)) => buttons
                        .iter()
                        .position(|button| {
                            std::ptr::eq(Retained::as_ptr(button).cast::<AnyObject>(), sender)
                        })
                        .and_then(|index| actions.get(index))
                        .map(|action| action.id.clone()),
                    _ => None,
                })
            };
            if let (Some(action), Some(shared)) = (action, ivars.shared.upgrade()) {
                let row = ivars.id.borrow().clone();
                shared.intent(TableIntent::Action { row, action });
            }
        }
    }
);

impl TableRowView {
    fn new(mtm: MainThreadMarker, shared: Weak<TableShared>) -> Retained<TableRowView> {
        let line = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        line.setWantsLayer(true);
        let this = TableRowView::alloc(mtm).set_ivars(CellIvars {
            _live: TABLE_CELL.live(),
            shared,
            id: Rc::new(RefCell::new(String::new())),
            shown: RefCell::new(Shown::default()),
            parts: RefCell::new(Vec::new()),
            line,
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<TableRowView> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        view.addSubview(&view.ivars().line);
        view
    }

    /// Виды ячеек приводятся к ячейкам строки: несовпавшие заводятся заново.
    fn fit(&self, row: &TableRow) {
        let mtm = self.mtm();
        let ivars = self.ivars();
        let mut parts = ivars.parts.borrow_mut();
        while parts.len() > row.cells.len() {
            if let Some(part) = parts.pop() {
                part.remove();
            }
        }
        for (index, cell) in row.cells.iter().enumerate() {
            if parts.get(index).is_some_and(|part| part.fits(cell)) {
                continue;
            }
            let part = match cell {
                TableCell::Check(_) => {
                    let check = CheckBox::new(mtm, CHECK_LABEL);
                    let id = Rc::clone(&ivars.id);
                    let shared = ivars.shared.clone();
                    check.on_press(move || {
                        if let Some(shared) = shared.upgrade() {
                            shared.intent(TableIntent::Check {
                                id: id.borrow().clone(),
                            });
                        }
                    });
                    self.addSubview(check.view());
                    CellView::Check(check)
                }
                TableCell::Title { .. } => {
                    let (title, mark) = (label(mtm), label(mtm));
                    self.addSubview(&title);
                    self.addSubview(&mark);
                    CellView::Title { label: title, mark }
                }
                TableCell::Text { .. } => {
                    let field = label(mtm);
                    self.addSubview(&field);
                    CellView::Text(field)
                }
                TableCell::Blank => CellView::Blank,
                TableCell::Actions(actions) => CellView::Actions(
                    actions
                        .iter()
                        .map(|_| {
                            let button = IconButton::new(mtm, false);
                            // SAFETY: цель — вид строки, кнопка — его подвид и живёт не дольше
                            // него; селектор объявлен у класса строки с сигнатурой действия
                            // контрола.
                            unsafe {
                                button.setTarget(Some(self));
                                button.setAction(Some(sel!(rowAction:)));
                            }
                            self.addSubview(&button);
                            button
                        })
                        .collect(),
                ),
            };
            match parts.get_mut(index) {
                Some(old) => {
                    old.remove();
                    *old = part;
                }
                None => parts.push(part),
            }
        }
    }

    fn show(&self, index: usize, row: &TableRow, columns: &[TableColumn], theme: &AppTheme) {
        self.fit(row);
        let ivars = self.ivars();
        row.id.clone_into(&mut ivars.id.borrow_mut());
        let colors = &theme.colors;
        let ink = if row.dim { colors.text_3 } else { colors.text };
        let small = theme.metrics.font.small;
        for (part, cell) in ivars.parts.borrow().iter().zip(&row.cells) {
            match (part, cell) {
                (CellView::Check(check), TableCell::Check(on)) => {
                    let state = if *on { CheckState::On } else { CheckState::Off };
                    check.set_state(state, colors);
                }
                (
                    CellView::Title { label, mark },
                    TableCell::Title {
                        label: text,
                        mark: tag,
                    },
                ) => {
                    set_text(label, text, &medium(small), ink);
                    set_text(
                        mark,
                        tag.as_deref().unwrap_or_default(),
                        &regular(theme.metrics.font.meta),
                        colors.text_3,
                    );
                    mark.setHidden(tag.as_deref().is_none_or(str::is_empty));
                }
                (CellView::Text(field), TableCell::Text { text, mono }) => {
                    let face = if *mono {
                        font::mono(small)
                    } else {
                        regular(small)
                    };
                    set_text(field, text, &face, ink);
                    field.setHidden(text.is_empty());
                }
                (CellView::Actions(buttons), TableCell::Actions(actions)) => {
                    for (button, action) in buttons.iter().zip(actions) {
                        describe(button, action);
                        button.setContentTintColor(Some(&layer::ns_color(colors.text_3)));
                    }
                }
                _ => {}
            }
        }
        if let Some(line) = ivars.line.layer() {
            without_actions(|| layer::set_fill(&line, colors.line));
        }
        ivars.shown.replace(Shown {
            index,
            row: Some(row.clone()),
            columns: columns.to_vec(),
        });
        self.place();
    }

    /// Части по ширине вида: ячейки по раскладке колонок, линия снизу внутри строки.
    fn place(&self) {
        let ivars = self.ivars();
        let bounds = self.bounds().size;
        let shown = ivars.shown.borrow();
        let spans = table_columns_layout(bounds.width, &shown.columns);
        let height = bounds.height;
        without_actions(|| {
            ivars.line.setFrame(
                Frame::new(
                    0.0,
                    (height - TABLE_LINE).max(0.0),
                    bounds.width,
                    TABLE_LINE,
                )
                .rect(),
            );
            let columns = shown.columns.iter().zip(&spans);
            for (part, (column, span)) in ivars.parts.borrow().iter().zip(columns) {
                let content = span.content();
                match part {
                    CellView::Check(check) => {
                        check.place(content.x, table_check_top(height));
                    }
                    CellView::Title { label, mark } => {
                        let room = if mark.isHidden() {
                            content.width
                        } else {
                            (content.width - typeset(mark) - MARK_GAP).max(0.0)
                        };
                        place_text(self, label, content.x, room, height, false);
                        let title = typeset(label).min(room);
                        place_text(
                            self,
                            mark,
                            content.x + title + MARK_GAP,
                            typeset(mark),
                            height,
                            false,
                        );
                    }
                    CellView::Text(field) => {
                        place_text(
                            self,
                            field,
                            content.x,
                            content.width,
                            height,
                            column.numeric,
                        );
                    }
                    CellView::Blank => {}
                    CellView::Actions(buttons) => {
                        let frames = table_action_frames(*span, height, buttons.len());
                        for (button, (x, y)) in buttons.iter().zip(frames) {
                            button.setFrame(
                                Frame::new(x, y.round(), TABLE_ACTION, TABLE_ACTION).rect(),
                            );
                        }
                    }
                }
            }
        });
    }

    /// Узлы строки под ключом таблицы: строка `<id>`, ячейки `<id>.<колонка>` и их части. С
    /// ключами `keys` части получают ключи сверки, как `K.table` прототипа.
    fn nodes(
        &self,
        id: &str,
        parent: &str,
        keys: Option<&TableKeys>,
        theme: &AppTheme,
    ) -> Vec<InspectNode> {
        let ivars = self.ivars();
        let shown = ivars.shown.borrow();
        let Some(row) = shown.row.as_ref() else {
            return Vec::new();
        };
        let index = shown.index;
        // SAFETY: надвид вида ячейки — вид строки таблицы, пока вид показан.
        let Some(row_view) = (unsafe { self.superview() }) else {
            return Vec::new();
        };
        // Кадр строки — весь, а не видимая часть: строку у края прокрутки прототип мерит целиком.
        let mut node = inspect::node(id, "ListRow", Some(parent), &row_view, None, None);
        node.facts.role = Some("AXRow".to_owned());
        node.facts.label = Some(table_row_text(row));
        let selected = row_view
            .downcast_ref::<objc2_app_kit::NSTableRowView>()
            .is_some_and(|row| row.isSelected());
        node.facts.selected = Some(selected);
        if selected {
            node.style.get_or_insert_with(style::Style::default).fill =
                style::rgba(&layer::ns_color(theme.colors.selection));
        }
        if let Some(keys) = keys {
            node = node.with_ck(keys.row(index));
        }
        let mut nodes = vec![node];
        let spans = table_columns_layout(self.bounds().size.width, &shown.columns);
        let object = inspect::object_id(self);
        let parts = ivars.parts.borrow();
        for (((column, span), cell), part) in shown
            .columns
            .iter()
            .zip(&spans)
            .zip(&row.cells)
            .zip(parts.iter())
        {
            let cell_id = format!("{id}.{}", column.key);
            let rect = Frame::new(span.x, 0.0, span.width, self.bounds().size.height);
            let frame = inspect::frame_of(self.convertRect_toView(rect.rect(), None));
            // Линия строки — `border-bottom` каждой ячейки (`.tbl td`).
            let mut cell_node = inspect::rect_node(&cell_id, "TableCell", id, object, frame)
                .with_line(&ivars.line, style::Side::Bottom);
            if let Some(keys) = keys {
                cell_node = cell_node.with_ck(keys.cell(index, &column.key));
            }
            nodes.push(cell_node);
            for piece in cell_parts(cell) {
                let mut part_node = match (&piece, part) {
                    (CellPart::Box, CellView::Check(check)) => {
                        check.node(&format!("{cell_id}.box"), &cell_id)
                    }
                    (CellPart::Label, CellView::Title { label, .. }) => {
                        inspect::typeset_node(&format!("{cell_id}.label"), "Label", &cell_id, label)
                    }
                    (CellPart::Mark, CellView::Title { mark, .. }) => {
                        inspect::typeset_node(&format!("{cell_id}.mark"), "Label", &cell_id, mark)
                    }
                    (CellPart::Text, CellView::Text(field)) => {
                        inspect::typeset_node(&format!("{cell_id}.label"), "Label", &cell_id, field)
                    }
                    (CellPart::Action { index: at, action }, CellView::Actions(buttons)) => {
                        let Some(button) = buttons.get(*at) else {
                            continue;
                        };
                        let tint = button
                            .contentTintColor()
                            .and_then(|color| style::rgba(&color));
                        let action_id = format!("{id}.action.{}", action.id);
                        let mut button_node = inspect::node(
                            &action_id,
                            "IconButton",
                            Some(&cell_id),
                            button,
                            Some(button.isEnabled()),
                            None,
                        )
                        .with_icon(&action.icon, TABLE_ACTION_ICON, tint);
                        let key = keys.map(|keys| keys.part(index, &column.key, &piece));
                        if let Some(key) = &key {
                            button_node = button_node.with_ck(key.clone());
                        }
                        nodes.push(button_node);
                        // Значок кнопки — свой узел `<кнопка>.icon`, как `K.iconBtn` прототипа.
                        if let Some(icon) = inspect::button_image(
                            &format!("{action_id}.icon"),
                            &action_id,
                            button,
                            &action.icon,
                        ) {
                            nodes.push(icon.with_ck_opt(key.map(|key| format!("{key}.icon"))));
                        }
                        continue;
                    }
                    _ => continue,
                };
                if let Some(keys) = keys {
                    part_node = part_node.with_ck(keys.part(index, &column.key, &piece));
                }
                nodes.push(part_node);
            }
        }
        nodes
    }
}

/// Значок, AX-имя и подсказка кнопки строки.
fn describe(button: &IconButton, action: &TableAction) {
    button.describe(
        &action.icon,
        TABLE_ACTION_ICON,
        &action.tip,
        &action.tip,
        &action.tip,
    );
}

/// Поставщик видов строк таблицы: содержимое строки ищется по id в общем наборе.
struct TableRows {
    shared: Weak<TableShared>,
}

impl RowViews for TableRows {
    fn heights(&self) -> (f64, f64) {
        (TABLE_ROW_HEIGHT, TABLE_ROW_HEIGHT)
    }

    fn identifier(&self, _row: &Row) -> &'static str {
        ROW_VIEW
    }

    fn make(&self, mtm: MainThreadMarker, _row: &Row) -> Retained<NSView> {
        Retained::into_super(TableRowView::new(mtm, self.shared.clone()))
    }

    fn show(&self, view: &NSView, row: &Row, _selected: bool, theme: &AppTheme) {
        let (Some(view), Some(shared)) =
            (view.downcast_ref::<TableRowView>(), self.shared.upgrade())
        else {
            return;
        };
        let columns = shared.columns.borrow();
        if let Some((index, spec)) = shared.rows.borrow().get(&row.id) {
            view.show(*index, spec, &columns, theme);
        }
    }

    fn selection(&self, bounds: NSRect) -> (NSRect, f64) {
        (bounds, 0.0)
    }

    fn hover(&self) -> bool {
        true
    }
}

/// Таблица на главном потоке. Владелец держит одну и переиспользует её.
pub struct DataTable {
    root: Retained<TableBox>,
    list: VirtualList,
    shared: Rc<TableShared>,
}

impl DataTable {
    /// Пустая таблица; `on_intent` получает намерения на главном потоке изнутри AppKit и не должен
    /// синхронно менять таблицу.
    pub fn new(
        app: &App,
        theme: &AppTheme,
        on_intent: impl Fn(TableIntent) + 'static,
    ) -> DataTable {
        let mtm = app.mtm();
        let root = TableBox::new(mtm);
        let head = TableBox::new(mtm);
        let head_line = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        head_line.setWantsLayer(true);
        head.addSubview(&head_line);
        let head_check = CheckBox::new(mtm, CHECK_ALL_LABEL);
        head.addSubview(head_check.view());
        let on_intent: Rc<dyn Fn(TableIntent)> = Rc::new(on_intent);
        let mut built = None;
        let shared = Rc::new_cyclic(|weak: &Weak<TableShared>| {
            let picks = Rc::clone(&on_intent);
            let list = VirtualList::with_row_views(
                app,
                theme,
                ListState::default(),
                Rc::new(TableRows {
                    shared: weak.clone(),
                }),
                move |intent| {
                    picks(match intent {
                        ListIntent::Select { id } => TableIntent::Select { id },
                        ListIntent::Activate { id } => TableIntent::Activate { id },
                        ListIntent::Cancel => TableIntent::Cancel,
                    });
                },
            )
            .unwrap_or_else(|_| unreachable!("пустое состояние списка проходит проверку"));
            let scroll = list.ns_view().retain();
            built = Some(list);
            let all = weak.clone();
            head_check.on_press(move || {
                if let Some(shared) = all.upgrade() {
                    shared.intent(TableIntent::CheckAll);
                }
            });
            TableShared {
                theme: Cell::new(*theme),
                columns: RefCell::new(Vec::new()),
                rows: RefCell::new(HashMap::new()),
                on_intent: Rc::clone(&on_intent),
                head,
                head_line,
                head_check,
                head_labels: RefCell::new(Vec::new()),
                scroll,
            }
        });
        let Some(list) = built else {
            unreachable!("Rc::new_cyclic строит таблицу ровно один раз");
        };
        root.addSubview(&shared.scroll);
        root.addSubview(&shared.head);
        root.ivars().shared.replace(Rc::downgrade(&shared));
        list.keep_overlay_scroller();
        let table = DataTable { root, list, shared };
        table.shared.show_head();
        table
    }

    pub fn state(&self) -> TableState {
        let list = self.list.state();
        let rows = self.shared.rows.borrow();
        let mut ordered: Vec<&(usize, TableRow)> = rows.values().collect();
        ordered.sort_by_key(|(index, _)| *index);
        TableState {
            label: list.label,
            columns: self.shared.columns.borrow().clone(),
            rows: ordered.into_iter().map(|(_, row)| row.clone()).collect(),
            selected: list.selected,
        }
    }

    /// Новое состояние: колонки и заголовок, затем строки списка. Набор строк меняется до
    /// списка: список показывает строки по нему.
    pub fn set_state(&self, state: &TableState) {
        let columns_changed = *self.shared.columns.borrow() != state.columns;
        if columns_changed {
            self.shared.columns.replace(state.columns.clone());
            self.shared.show_head();
        }
        self.shared.rows.replace(
            state
                .rows
                .iter()
                .enumerate()
                .map(|(index, row)| (row.id.clone(), (index, row.clone())))
                .collect(),
        );
        // Дубли id строк каталог не выдаёт: модель отбрасывает их до вида.
        let _ = self.list.set_state(table_list_state(state));
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        if self.shared.theme.get() == *theme {
            return;
        }
        self.shared.theme.set(*theme);
        self.shared.show_head();
        let _ = self.list.set_theme(theme);
    }

    /// Прячет таблицу или показывает её снова.
    pub fn set_hidden(&self, hidden: bool) {
        if self.root.isHidden() != hidden {
            without_actions(|| self.root.setHidden(hidden));
        }
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        &self.root
    }

    /// Узлы `ui.inspect`: таблица `<id>` с фактами списка, заголовок `<id>.head` с ячейками
    /// `<id>.head.<колонка>` и их частями, видимые строки `<id>.row.<id строки>` с ячейками и
    /// частями. С ключом `ck` — ключи сверки `K.table` ([`TableKeys`]): строки по номеру в выдаче.
    pub fn inspect_keyed(
        &self,
        id: &str,
        parent: Option<&str>,
        ck: Option<&str>,
    ) -> Vec<InspectNode> {
        let keys = ck.map(|ck| TableKeys { ck: ck.to_owned() });
        let mut table = self
            .list
            .inspect(id, parent)
            .into_iter()
            .next()
            .unwrap_or_else(|| inspect::node(id, "DataTable", parent, &self.root, None, None));
        table.class = "DataTable";
        // Кадр таблицы — вся таблица (`table.tbl` в прокрутке), а не видимая часть.
        let bounds = self.root.bounds();
        let whole = Frame::new(
            0.0,
            0.0,
            bounds.size.width,
            table_height(self.shared.rows.borrow().len()),
        );
        table.facts.frame = inspect::frame_of(self.root.convertRect_toView(whole.rect(), None));
        if let Some(keys) = &keys {
            table = table.with_ck(keys.ck.clone());
        }
        let mut nodes = vec![table];
        let head_id = format!("{id}.head");
        let head = &self.shared.head;
        nodes.push(
            inspect::node(&head_id, "TableHead", Some(id), head, None, None)
                .with_line(&self.shared.head_line, style::Side::Bottom),
        );
        let columns = self.shared.columns.borrow();
        let spans = table_columns_layout(head.bounds().size.width, &columns);
        let object = inspect::object_id(&**head);
        let head_style = self.shared.head_cell_style();
        let labels = self.shared.head_labels.borrow();
        for ((column, span), label) in columns.iter().zip(&spans).zip(labels.iter()) {
            let cell_id = format!("{head_id}.{}", column.key);
            let rect = Frame::new(span.x, 0.0, span.width, TABLE_HEAD_HEIGHT);
            let frame = inspect::frame_of(head.convertRect_toView(rect.rect(), None));
            let mut cell = inspect::rect_node(&cell_id, "TableHeadCell", &head_id, object, frame);
            cell.style = head_style.clone();
            if let Some(keys) = &keys {
                cell = cell.with_ck(keys.head(&column.key));
            }
            nodes.push(cell);
            let part = match (&column.head, label) {
                (TableHead::Check(_), _) => Some(
                    self.shared
                        .head_check
                        .node(&format!("{cell_id}.box"), &cell_id)
                        .with_ck_opt(
                            keys.as_ref()
                                .map(|keys| format!("{}.box", keys.head(&column.key))),
                        ),
                ),
                (TableHead::Label(_), Some(field)) => Some(
                    inspect::typeset_node(&format!("{cell_id}.label"), "Label", &cell_id, field)
                        .with_ck_opt(
                            keys.as_ref()
                                .map(|keys| format!("{}.label", keys.head(&column.key))),
                        ),
                ),
                _ => None,
            };
            nodes.extend(part);
        }
        drop((columns, labels));
        let theme = self.shared.theme.get();
        for (_, view) in self.list.shown_views() {
            let Some(view) = view.downcast_ref::<TableRowView>() else {
                continue;
            };
            let Some(row_id) = view
                .ivars()
                .shown
                .borrow()
                .row
                .as_ref()
                .map(|row| row.id.clone())
            else {
                continue;
            };
            nodes.extend(view.nodes(&format!("{id}.row.{row_id}"), id, keys.as_ref(), &theme));
        }
        nodes
    }
}

trait WithCkOpt {
    fn with_ck_opt(self, ck: Option<String>) -> Self;
}

impl WithCkOpt for InspectNode {
    fn with_ck_opt(self, ck: Option<String>) -> Self {
        match ck {
            Some(ck) => self.with_ck(ck),
            None => self,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, on: bool) -> TableRow {
        TableRow {
            id: id.to_owned(),
            cells: vec![
                TableCell::Check(on),
                TableCell::Title {
                    label: id.to_uppercase(),
                    mark: None,
                },
                TableCell::Actions(vec![TableAction {
                    id: "more".to_owned(),
                    icon: "more".to_owned(),
                    tip: "Действия".to_owned(),
                }]),
            ],
            on: false,
            dim: false,
        }
    }

    fn column(key: &str, width: Option<f64>) -> TableColumn {
        TableColumn {
            key: key.to_owned(),
            head: TableHead::Label(key.to_owned()),
            width,
            numeric: false,
        }
    }

    /// Строки списка несут id и текст строки таблицы; флажок и колонки меняют ревизию, и вид строки
    /// перезагружается, хотя текст прежний.
    #[test]
    fn list_rows_reload_when_a_box_or_the_columns_change() {
        let columns = vec![column("check", Some(34.0)), column("title", None)];
        let state = TableState {
            label: "Все проекты".to_owned(),
            columns: columns.clone(),
            rows: vec![row("a", false), row("b", false)],
            selected: Some("b".to_owned()),
        };
        let list = table_list_state(&state);
        assert_eq!(list.label, "Все проекты");
        assert_eq!(list.selected.as_deref(), Some("b"));
        let ids: Vec<&str> = list.rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(list.rows[0].text, "A");
        let checked = table_row_revision(&row("a", true), &columns);
        assert_ne!(list.rows[0].content, checked);
        assert_eq!(table_row_text(&row("a", true)), list.rows[0].text);
        let wider = vec![column("check", Some(34.0)), column("title", Some(200.0))];
        assert_ne!(
            table_row_revision(&row("a", false), &wider),
            list.rows[0].content
        );
        assert_eq!(
            table_row_revision(&row("a", false), &columns),
            list.rows[0].content
        );
    }
}
