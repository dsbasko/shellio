//! Вид `TreeList` на главном потоке.
//!
//! Дерево — view-based `NSOutlineView` в `NSScrollView` без заголовка и фона: под строками видна
//! подложка. Узлы — объекты Objective-C, по одному на id на всю жизнь дерева: детей держит
//! родитель, корни и узлы по id держит Rust-часть (P0.2, инвариант 7). Поэтому раскрытие и выбор
//! переживают перезагрузку детей, а прежние узлы живут до конца применения операций. Источник
//! данных и делегат — один объект, его держит владелец и снимает в `Drop` (инвариант 1).
//!
//! Раскрытие и выбор принадлежат модели. Системный треугольник раскрытия скрыт (его цвет не из
//! токенов, P0.2, находка 5), свой треугольник рисуется токеном `text_3` и отдаёт намерение
//! `toggle`. Щелчок по строке, Up, Down, Left и Right отдают намерения, дерево меняется только по
//! новому состоянию.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel,
};
use objc2_app_kit::NSAttributedStringNSStringDrawing;
use objc2_app_kit::{
    NSAccessibility, NSBezierPath, NSColor, NSControl, NSControlTextEditingDelegate, NSEvent,
    NSFocusRingType, NSFont, NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold,
    NSImageView, NSLineBreakMode, NSOutlineView, NSOutlineViewDataSource, NSOutlineViewDelegate,
    NSResponder, NSScrollView, NSTableCellView, NSTableColumn, NSTableColumnResizingOptions,
    NSTableRowView, NSTableView, NSTableViewGridLineStyle, NSTableViewSelectionHighlightStyle,
    NSTableViewStyle, NSTextAlignment, NSTextField, NSTrackingArea, NSTrackingAreaOptions,
    NSUserInterfaceItemIdentification, NSView,
};
use objc2_foundation::{NSIndexSet, NSInteger, NSPoint, NSRange, NSRect, NSSize, NSString};
use shellio_theme::{AppTheme, Colors, KeyMode, Srgb8};

use super::model::{
    self, TreeFlag, TreeListError, TreeListIntent, TreeListKey, TreeListState, TreeLook, TreeNode,
    TreeOp, TreeRowKind,
};
use super::parts::{self, TreeKeys, TreePart};
use super::row_layout::{self, Size, TreeRowInput, TreeRowPlan, TreeSlot, TreeStyle};
use crate::Frame;
use crate::app::App;
use crate::button::{ButtonKind, ButtonPaint, ButtonPress, ButtonSize, PushButton, button_paint};
use crate::components::text_field::{FilterGround, TextField, TextFieldIntent, TextFieldState};
use crate::components::virtual_list::model::{reveal, visible_rows};
use crate::counters::{Live, counter};
use crate::crumb_bar::{place_small, small_width};
use crate::icon;
use crate::icon_button::IconButton;
use crate::inspect::{self, InspectNode, NodeState, Transition, TransitionPath};
use crate::key_badge::KeyMark;
use crate::layer;
use crate::own::{Callback, ComponentId, View};
use crate::panel_stub::lined_text;
use crate::pointer::{self, Pointer};
use crate::runloop;
use crate::style;

counter!(TREE_OWNER, Owner, "TreeList");
counter!(TREE_OUTLINE, Class, "ShellioTreeOutline");
counter!(TREE_SOURCE, Class, "ShellioTreeSource");
counter!(TREE_ITEM, Class, "ShellioTreeItem");
counter!(TREE_ROW, Class, "ShellioTreeRow");
counter!(TREE_CELL, Class, "ShellioTreeCell");
counter!(TREE_DISCLOSURE, Class, "ShellioTreeDisclosure");

/// Идентификаторы переиспользования вида строки и вида ячейки.
const ROW_ID: &str = "shellio.tree.row";
const CELL_ID: &str = "shellio.tree.cell";
const COLUMN_ID: &str = "shellio.tree.column";
/// Сдвиг уровня: `.tree.l1` прототипа сдвинут на 16 точек от корня.
const INDENT: f64 = 16.0;
/// Сторона треугольника раскрытия.
const TRIANGLE: f64 = 7.0;
/// Разрядка заголовка раздела в долях кегля: `.sect` прототипа, `letter-spacing: .06em`.
const SECTION_KERN: f64 = 0.06;

/// Видимая строка дерева в `ui.inspect`: значения читаются у `NSOutlineView`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeRowFacts {
    pub index: usize,
    pub id: String,
    pub text: String,
    pub level: usize,
    pub expandable: bool,
    pub expanded: bool,
}

/// Состояние дерева для `ui.inspect`. Выбор и раскрытие читаются у `NSOutlineView`.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeListFacts {
    pub label: String,
    /// Строк у `NSOutlineView`.
    pub count: usize,
    /// Узлов во всём дереве.
    pub nodes: usize,
    /// Узел выбранной строки.
    pub selected: Option<String>,
    /// Раскрытые узлы в прямом порядке, включая прокрученные за край.
    pub expanded: Vec<String>,
    /// Смещение прокрутки в точках и его предел.
    pub offset: f64,
    pub max_offset: f64,
    /// Дерево стиля `Plain` — first responder окна. Дерево стиля `Nav` first responder не берёт:
    /// его панель держит клавиатурный фокус, выбранная строка показывает линию курсора.
    pub keyboard_focus: bool,
    /// Созданные виды строк и ячеек за жизнь дерева.
    pub row_views_created: u64,
    pub cell_views_created: u64,
    /// Видимые строки по порядку.
    pub visible: Vec<TreeRowFacts>,
}

/// Rust-часть дерева. Виды и источник читают её через слабую ссылку.
struct TreeModel {
    id: ComponentId,
    /// Стиль строк: задаётся при создании дерева.
    style: TreeStyle,
    /// Первая строка дерева — первая строка списка. `false` — дерево продолжает список,
    /// начатый выше: заголовок раздела первой строкой сохраняет большое поле сверху.
    leading: bool,
    /// Панель дерева держит клавиатурный фокус: выбранная строка стиля `Nav` показывает курсор.
    keyboard: Cell<bool>,
    /// Основание дерева: колонка навигатора или плитка панели. Строка с полем имени берёт его
    /// заливку (`.tree-edit { background: var(--surface) }`, в плитке `--surface` — цвет панели).
    ground: Cell<FilterGround>,
    /// Общие цвета: виды строк и ячеек читают их при отрисовке и выдаче.
    theme: Cell<AppTheme>,
    /// Растёт со сменой ячейки: вид строки с прежней эпохой перекрашивается при выдаче.
    epoch: Cell<u64>,
    /// Показанное состояние; `None` — дерево ещё не наполнялось.
    shown: RefCell<Option<TreeListState>>,
    /// Объекты корней; детей держат родители.
    roots: RefCell<Vec<Retained<TreeItem>>>,
    /// Объекты всех узлов по id: один объект на id на всю жизнь дерева.
    items: RefCell<HashMap<String, Retained<TreeItem>>>,
    row_views: Cell<u64>,
    cell_views: Cell<u64>,
    /// Поле имени строки с `TreeLook::edit`: одно на дерево, создаётся с первой такой строкой и
    /// стоит над строками, а не в ячейке — перезагрузка строк его не трогает.
    edit: RefCell<Option<TextField>>,
    /// Узел, имя которого сейчас правит поле.
    editing: RefCell<Option<String>>,
    /// Дерево само снимает ввод с поля: намерения `Leave` это не даёт.
    closing: Cell<bool>,
    on_intent: Box<dyn Fn(TreeListIntent)>,
}

impl TreeModel {
    fn item(&self, id: &str) -> Option<Retained<TreeItem>> {
        self.items.borrow().get(id).cloned()
    }

    /// Намерение поля имени: `Enter` и `Escape`. Текст поле ведёт само.
    fn edit_intent(&self, intent: TextFieldIntent) {
        let Some(id) = self.editing.borrow().clone() else {
            return;
        };
        match intent {
            TextFieldIntent::Changed(_) => {}
            TextFieldIntent::Submitted(text) => {
                (self.on_intent)(TreeListIntent::Commit { id, text })
            }
            TextFieldIntent::Cancelled => (self.on_intent)(TreeListIntent::Cancel { id }),
        }
    }

    /// Ввод в поле имени закончился.
    fn edit_left(&self, text: String) {
        if self.closing.get() {
            return;
        }
        if let Some(id) = self.editing.borrow().clone() {
            (self.on_intent)(TreeListIntent::Leave { id, text });
        }
    }

    /// Нажатие в дереве снимает ввод с поля имени: поле отдаёт `Leave` раньше намерения нажатия.
    fn leave_edit(&self) {
        if self.editing.borrow().is_none() {
            return;
        }
        if let Some(field) = self.edit.borrow().as_ref() {
            field.resign_focus();
        }
    }

    /// Поле имени закрывается: ввод уходит окну без намерения `Leave`.
    fn close_edit(&self) {
        if self.editing.take().is_none() {
            return;
        }
        if let Some(field) = self.edit.borrow().as_ref() {
            self.closing.set(true);
            field.resign_focus();
            self.closing.set(false);
            field.set_hidden(true);
        }
    }

    /// Вид показанного поля имени.
    fn edit_view(&self) -> Option<Retained<NSView>> {
        self.editing.borrow().as_ref()?;
        self.edit
            .borrow()
            .as_ref()
            .map(|field| field.ns_view().retain())
    }

    /// Щелчок по строке узла: строки без выбора его не принимают.
    fn click(&self, id: &str) {
        let intent = self
            .shown
            .borrow()
            .as_ref()
            .and_then(|state| model::click_intent(state, id));
        if let Some(intent) = intent {
            self.leave_edit();
            (self.on_intent)(intent);
        }
    }

    /// Нажатие кнопки `action` строки узла: намерение даёт только кнопка из оформления узла.
    fn action(&self, id: &str, action: &str) {
        let intent = self
            .shown
            .borrow()
            .as_ref()
            .and_then(|state| model::action_intent(state, id, action));
        if let Some(intent) = intent {
            self.leave_edit();
            (self.on_intent)(intent);
        }
    }

    fn key(&self, key: TreeListKey) {
        let intent = self
            .shown
            .borrow()
            .as_ref()
            .and_then(|state| model::key_intent(state, key));
        if let Some(intent) = intent {
            (self.on_intent)(intent);
        }
    }

    /// Узел — первая строка дерева: заголовок раздела встаёт без большого поля сверху. Читается у
    /// модели, а не у `NSOutlineView`: высоту строки дерево спрашивает посреди своей раскладки.
    fn is_leading(&self, item: &TreeItem) -> bool {
        if !self.leading {
            return false;
        }
        let roots = self.roots.borrow();
        let is = |root: Option<&Retained<TreeItem>>| {
            root.is_some_and(|root| std::ptr::eq::<TreeItem>(&**root, item))
        };
        // Заголовок сразу за плашкой запроса большого поля тоже не получает
        // (`.nav-top > .nav-filter + .sect`).
        let after_query = roots
            .first()
            .is_some_and(|first| first.ivars().look.borrow().kind == TreeRowKind::Query);
        is(roots.first()) || (after_query && is(roots.get(1)))
    }

    /// Высота строки узла в стиле `Nav` при ширине дерева `width`.
    fn nav_height(&self, mtm: MainThreadMarker, item: &TreeItem, width: f64) -> f64 {
        let look = item.ivars().look.borrow();
        let text = match look.kind {
            TreeRowKind::Note => Size::new(
                0.0,
                note_height(
                    mtm,
                    &item.ivars().text.borrow(),
                    &self.theme.get(),
                    row_layout::note_text_width(width),
                ),
            ),
            TreeRowKind::Item | TreeRowKind::Section | TreeRowKind::Query => Size::default(),
        };
        let input = TreeRowInput {
            style: TreeStyle::Nav,
            width,
            leading: self.is_leading(item),
            text,
            ..TreeRowInput::default()
        };
        let titled = row_layout::note_titled(&look, self.theme.get().metrics.line_height.small);
        row_layout::row_height(&look, &input, &titled)
    }

    /// Объекты узлов приводятся к `roots`: узел с прежним id остаётся тем же объектом, новый
    /// создаётся. Возвращает прежние объекты по id: они живут, пока вид не применит операции.
    fn graft(
        &self,
        mtm: MainThreadMarker,
        roots: &[TreeNode],
    ) -> HashMap<String, Retained<TreeItem>> {
        let old = self.items.take();
        let mut items = HashMap::with_capacity(old.len());
        let grafted = roots
            .iter()
            .map(|node| graft_node(mtm, node, &old, &mut items))
            .collect();
        self.roots.replace(grafted);
        self.items.replace(items);
        old
    }
}

fn graft_node(
    mtm: MainThreadMarker,
    node: &TreeNode,
    old: &HashMap<String, Retained<TreeItem>>,
    items: &mut HashMap<String, Retained<TreeItem>>,
) -> Retained<TreeItem> {
    let item = old
        .get(&node.id)
        .cloned()
        .unwrap_or_else(|| TreeItem::new(mtm, &node.id));
    if *item.ivars().text.borrow() != node.text {
        item.ivars().text.replace(node.text.clone());
    }
    item.ivars().chevron.set(node.look.chevron);
    if *item.ivars().look.borrow() != node.look {
        item.ivars().look.replace(node.look.clone());
    }
    let children = node
        .children
        .iter()
        .map(|child| graft_node(mtm, child, old, items))
        .collect();
    item.ivars().children.replace(children);
    items.insert(node.id.clone(), item.clone());
    item
}

/// Дерево на главном потоке. Освобождение снимает источник и делегата и убирает вид из иерархии.
pub struct TreeList {
    view: View<NSScrollView, TreeModel>,
    outline: Retained<TreeOutline>,
}

impl TreeList {
    /// Дерево с состоянием `state`. `on_intent` вызывается на главном потоке изнутри AppKit и не
    /// должен синхронно менять дерево.
    pub fn new(
        app: &App,
        theme: &AppTheme,
        state: TreeListState,
        on_intent: impl Fn(TreeListIntent) + 'static,
    ) -> Result<TreeList, TreeListError> {
        TreeList::with_style(app, theme, TreeStyle::Plain, state, on_intent)
    }

    /// Дерево со строками стиля `style`: стиль `Nav` рисует оформление узлов (`TreeLook`).
    pub fn with_style(
        app: &App,
        theme: &AppTheme,
        style: TreeStyle,
        state: TreeListState,
        on_intent: impl Fn(TreeListIntent) + 'static,
    ) -> Result<TreeList, TreeListError> {
        TreeList::build(app, theme, style, true, state, Box::new(on_intent))
    }

    /// Дерево, которое продолжает список, начатый выше него (нижняя часть колонки навигатора):
    /// заголовок раздела его первой строкой сохраняет большое поле сверху.
    pub fn continued(
        app: &App,
        theme: &AppTheme,
        style: TreeStyle,
        state: TreeListState,
        on_intent: impl Fn(TreeListIntent) + 'static,
    ) -> Result<TreeList, TreeListError> {
        TreeList::build(app, theme, style, false, state, Box::new(on_intent))
    }

    fn build(
        app: &App,
        theme: &AppTheme,
        style: TreeStyle,
        leading: bool,
        state: TreeListState,
        on_intent: Box<dyn Fn(TreeListIntent)>,
    ) -> Result<TreeList, TreeListError> {
        model::check(&state)?;
        let mtm = app.mtm();
        let model = TreeModel {
            id: ComponentId::next(),
            style,
            leading,
            keyboard: Cell::new(false),
            ground: Cell::new(FilterGround::Column),
            theme: Cell::new(*theme),
            epoch: Cell::new(0),
            shown: RefCell::new(None),
            roots: RefCell::new(Vec::new()),
            items: RefCell::new(HashMap::new()),
            row_views: Cell::new(0),
            cell_views: Cell::new(0),
            edit: RefCell::new(None),
            editing: RefCell::new(None),
            closing: Cell::new(false),
            on_intent,
        };
        let mut outline_slot = None;
        let mut view = View::new(&TREE_OWNER, model, "TreeList.outline", |owner| {
            let outline = TreeOutline::new(mtm, owner, theme, style);
            let scroll = NSScrollView::new(mtm);
            scroll.setWantsLayer(true);
            scroll.setDrawsBackground(false);
            scroll.setHasVerticalScroller(true);
            scroll.setHasHorizontalScroller(false);
            scroll.setAutohidesScrollers(true);
            scroll.contentView().setDrawsBackground(false);
            scroll.setDocumentView(Some(&outline));
            outline_slot = Some(outline);
            scroll
        });
        let Some(outline) = outline_slot else {
            unreachable!("View::new вызывает построение вида ровно один раз");
        };
        let source = TreeSource::new(mtm, view.callback("TreeList.source"), style);
        // SAFETY: источник реализует методы протоколов с их сигнатурами; его держит владелец до
        // снятия в шаге отвязки.
        unsafe {
            outline.setDataSource(Some(ProtocolObject::from_ref(&*source)));
            outline.setDelegate(Some(ProtocolObject::from_ref(&*source)));
        }
        let detached = outline.clone();
        view.on_detach(move || {
            // SAFETY: снятие источника и делегата до их освобождения.
            unsafe {
                detached.setDelegate(None);
                detached.setDataSource(None);
            }
            drop(source);
        });
        let tree = TreeList { view, outline };
        tree.set_state(state)?;
        Ok(tree)
    }

    pub fn id(&self) -> ComponentId {
        self.view.rust().id
    }

    pub fn state(&self) -> TreeListState {
        self.view.rust().shown.borrow().clone().unwrap_or_default()
    }

    /// Новое состояние: свёртка по прежним узлам, затем узлы приводятся к новому дереву,
    /// перезагружаются изменённые дети, раскрытие и выбор восстанавливаются по id.
    pub fn set_state(&self, state: TreeListState) -> Result<(), TreeListError> {
        model::check(&state)?;
        let model = self.view.rust();
        let ops = model::diff(model.shown.borrow().as_ref(), &state);
        let outline: &NSOutlineView = &self.outline;
        let mtm = self.outline.mtm();
        // Те же корни — те же объекты узлов: смена раскрытия или выбора их не перестраивает.
        let regraft = !model
            .shown
            .borrow()
            .as_ref()
            .is_some_and(|shown| Rc::ptr_eq(&shown.roots, &state.roots));
        let mut previous = None;
        let mut disclosures = false;
        for op in ops {
            if regraft
                && previous.is_none()
                && !matches!(op, TreeOp::Label(_) | TreeOp::Collapse(_))
            {
                previous = Some(model.graft(mtm, &state.roots));
            }
            match op {
                TreeOp::Label(label) => {
                    outline.setAccessibilityLabel(Some(&NSString::from_str(&label)));
                }
                TreeOp::Fill => outline.reloadData(),
                TreeOp::Collapse(ids) => {
                    for id in ids {
                        let Some(item) = model.item(&id) else {
                            continue;
                        };
                        // SAFETY: узел — объект источника, живой до конца применения операций.
                        unsafe {
                            if outline.isItemExpanded(Some(&item)) {
                                outline.collapseItem_collapseChildren(Some(&item), true);
                            }
                        }
                    }
                    disclosures = true;
                }
                TreeOp::Reload(keys) => {
                    for key in keys {
                        let item = key.as_deref().and_then(|id| model.item(id));
                        if key.is_some() && item.is_none() {
                            continue;
                        }
                        let item: Option<&AnyObject> = item.as_deref().map(|item| &***item);
                        // SAFETY: узел — объект источника, `None` — корень.
                        unsafe { outline.reloadItem_reloadChildren(item, true) };
                    }
                    disclosures = true;
                }
                TreeOp::Text(ids) => {
                    for id in ids {
                        if let Some(item) = model.item(&id) {
                            // SAFETY: узел — объект источника.
                            unsafe { outline.reloadItem(Some(&item)) };
                            // Новое оформление меняет высоту строки стиля `Nav`.
                            // SAFETY: тот же узел.
                            let row = unsafe { outline.rowForItem(Some(&item)) };
                            if model.style == TreeStyle::Nav && row >= 0 {
                                outline.noteHeightOfRowsWithIndexesChanged(
                                    &NSIndexSet::indexSetWithIndex(row.unsigned_abs()),
                                );
                            }
                        }
                    }
                }
                TreeOp::Expand(ids) => {
                    for id in ids {
                        let Some(item) = model.item(&id) else {
                            continue;
                        };
                        // SAFETY: узел — объект источника; родитель раскрыт раньше ребёнка.
                        unsafe {
                            if !outline.isItemExpanded(Some(&item)) {
                                outline.expandItem(Some(&item));
                            }
                        }
                    }
                    disclosures = true;
                }
                TreeOp::Select { id, reveal } => {
                    let row = id
                        .as_deref()
                        .and_then(|id| model.item(id))
                        // SAFETY: узел — объект источника.
                        .map(|item| unsafe { outline.rowForItem(Some(&item)) })
                        .filter(|row| *row >= 0);
                    match row {
                        Some(row) => {
                            let rows = NSIndexSet::indexSetWithIndex(row.unsigned_abs());
                            outline.selectRowIndexes_byExtendingSelection(&rows, false);
                            if reveal {
                                self.reveal(row.unsigned_abs());
                            }
                        }
                        // SAFETY: `deselectAll:` без отправителя на главном потоке.
                        None => unsafe { outline.deselectAll(None) },
                    }
                    // Кнопки строки стиля `Nav` видны под курсором: прежняя и новая выбранные
                    // строки раскладываются заново.
                    if model.style == TreeStyle::Nav {
                        self.relayout_cells();
                    }
                }
            }
        }
        if regraft && previous.is_none() {
            previous = Some(model.graft(mtm, &state.roots));
        }
        model.shown.replace(Some(state));
        if disclosures {
            self.refresh_disclosures();
        }
        // Прежние узлы больше не нужны виду: удалённые из дерева освобождаются здесь.
        drop(previous);
        if model.style == TreeStyle::Nav {
            self.sync_edit();
        }
        Ok(())
    }

    /// Поле имени приводится к показанному состоянию: строка с `TreeLook::edit` открывает его со
    /// своим текстом и отдаёт ему ввод, та же строка в новом состоянии только ставит его на
    /// место — набранный текст остаётся, без такой строки поле закрывается.
    fn sync_edit(&self) {
        let model = self.view.rust();
        let target = model
            .shown
            .borrow()
            .as_ref()
            .and_then(model::edit_node)
            .and_then(|node| {
                let label = node.look.edit.clone()?;
                Some((node.id.clone(), node.text.clone(), label))
            });
        let Some((id, text, label)) = target else {
            model.close_edit();
            return;
        };
        if model.edit.borrow().is_none() {
            let (on_intent, on_left) = (
                self.view.callback("TreeList.edit"),
                self.view.callback("TreeList.edit.left"),
            );
            let field = TextField::inline(
                &App::at(self.outline.mtm()),
                &model.theme.get(),
                &text,
                &label,
                move |intent| {
                    on_intent.call(|model| model.edit_intent(intent));
                },
                move |text| {
                    on_left.call(|model| model.edit_left(text));
                },
            );
            // Виды строк дерево добавляет поверх прежних подвидов: поле остаётся над ними слоем,
            // а нажатие в его кадре отдаёт ему `hitTest:` дерева.
            if let Some(layer) = field.ns_view().layer() {
                layer.setZPosition(1.0);
            }
            self.outline.addSubview(field.ns_view());
            model.edit.replace(Some(field));
        }
        let fresh = model.editing.borrow().as_deref() != Some(id.as_str());
        if fresh {
            model.editing.replace(Some(id));
        }
        let edit = model.edit.borrow();
        let Some(field) = edit.as_ref() else {
            return;
        };
        if fresh {
            field.set_label(&label);
            field.set_state(TextFieldState {
                value: text,
                placeholder: String::new(),
                editable: true,
            });
        }
        field.set_hidden(false);
        place_edit(&self.outline, model);
        if fresh {
            if !field.is_editing() {
                field.focus();
            }
            field.select_all();
        }
    }

    /// Новая ячейка темы: видимые и подготовленные виды перекрашиваются, виды из очереди
    /// переиспользования — при выдаче. Возвращает смену для журнала анимаций.
    pub fn set_theme(&self, theme: &AppTheme) -> Transition {
        let before = self.animations();
        self.repaint(theme);
        Transition {
            path: TransitionPath::Instant,
            added: inspect::added_animations(&before, &self.animations()),
        }
    }

    /// Клавиатурный фокус панели дерева: в стиле `Nav` выбранная строка получает линию курсора.
    /// Само дерево этого стиля first responder не берёт.
    pub fn set_keyboard(&self, keyboard: bool) {
        if self.view.rust().keyboard.replace(keyboard) == keyboard {
            return;
        }
        let block = RcBlock::new(move |row: NonNull<NSTableRowView>, _index: NSInteger| {
            // SAFETY: AppKit передаёт живой вид строки на время вызова блока.
            let row = unsafe { row.as_ref() };
            row.setNeedsDisplay(true);
            for view in row.subviews().iter() {
                if let Some(cell) = view.downcast_ref::<TreeCell>() {
                    cell.ivars().shown.borrow_mut().keyboard = keyboard;
                    cell.setNeedsLayout(true);
                }
            }
        });
        self.outline.enumerateAvailableRowViewsUsingBlock(&block);
    }

    /// Основание дерева: строка с полем имени перекрашивается под него. Дерево создаётся один раз
    /// и переезжает вместе с панелью, поэтому основание называет тот, кто ставит его на место.
    pub fn set_ground(&self, ground: FilterGround) {
        if self.view.rust().ground.replace(ground) == ground {
            return;
        }
        let block = RcBlock::new(|row: NonNull<NSTableRowView>, _index: NSInteger| {
            // SAFETY: AppKit передаёт живой вид строки на время вызова блока.
            let row = unsafe { row.as_ref() };
            row.setNeedsDisplay(true);
        });
        self.outline.enumerateAvailableRowViewsUsingBlock(&block);
    }

    /// Основание дерева.
    pub fn ground(&self) -> FilterGround {
        self.view.rust().ground.get()
    }

    /// Раскладка ячеек показанных строк заново.
    fn relayout_cells(&self) {
        let block = RcBlock::new(|row: NonNull<NSTableRowView>, _index: NSInteger| {
            // SAFETY: AppKit передаёт живой вид строки на время вызова блока.
            let row = unsafe { row.as_ref() };
            for view in row.subviews().iter() {
                if let Some(cell) = view.downcast_ref::<TreeCell>() {
                    cell.setNeedsLayout(true);
                }
            }
        });
        self.outline.enumerateAvailableRowViewsUsingBlock(&block);
    }

    fn animations(&self) -> Vec<(usize, String, usize)> {
        self.view
            .view()
            .layer()
            .map(|layer| inspect::animation_set(&layer))
            .unwrap_or_default()
    }

    fn repaint(&self, theme: &AppTheme) {
        let model = self.view.rust();
        if model.theme.get() == *theme {
            return;
        }
        model.theme.set(*theme);
        if let Some(field) = model.edit.borrow().as_ref() {
            field.set_theme(theme);
        }
        model.epoch.set(model.epoch.get() + 1);
        let epoch = model.epoch.get();
        let theme = *theme;
        let block = RcBlock::new(move |row: NonNull<NSTableRowView>, _index: NSInteger| {
            // SAFETY: AppKit передаёт живой вид строки на время вызова блока.
            let row = unsafe { row.as_ref() };
            repaint_row(row, &theme, epoch);
        });
        self.outline.enumerateAvailableRowViewsUsingBlock(&block);
    }

    /// Треугольники видимых и подготовленных строк приводятся к раскрытию `NSOutlineView`.
    fn refresh_disclosures(&self) {
        let outline = self.outline.clone();
        let block = RcBlock::new(move |row: NonNull<NSTableRowView>, index: NSInteger| {
            // SAFETY: AppKit передаёт живой вид строки на время вызова блока.
            let row = unsafe { row.as_ref() };
            let expanded = outline
                .itemAtRow(index)
                // SAFETY: узел, который дерево само отдало для этой строки.
                .is_some_and(|item| unsafe { outline.isItemExpanded(Some(&item)) });
            for view in row.subviews().iter() {
                if let Some(cell) = view.downcast_ref::<TreeCell>() {
                    cell.set_expanded(expanded);
                }
            }
        });
        self.outline.enumerateAvailableRowViewsUsingBlock(&block);
    }

    /// Отдаёт дереву клавиатурный фокус: Up, Down, Left и Right меняют выбор и раскрытие. Дерево
    /// стиля `Nav` его не берёт: выбор и раскрытие ведёт владелец дерева.
    pub fn focus(&self) -> bool {
        if self.view.rust().style == TreeStyle::Nav {
            return false;
        }
        let outline: &NSView = &self.outline;
        outline
            .window()
            .is_some_and(|window| window.makeFirstResponder(Some(outline)))
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        self.view.view()
    }

    /// Созданные виды строк за жизнь дерева.
    pub fn row_views_created(&self) -> u64 {
        self.view.rust().row_views.get()
    }

    /// Дерево и его видимые строки для `ui.inspect`: дерево (`<id>`) с ролью и именем и кадром
    /// видимой части, строки (`<id>.row.<id узла>`) с выбором, раскрытием и текстом ячейки. В
    /// стиле `Nav` за строкой идут её показанные части: значок треугольника (`.chevron`), значок
    /// (`.icon`), название (`.title`), отметка (`.mark`) и кнопки (`.action.<id действия>` со
    /// значком `.icon`); у заголовка раздела — полоса без внешних полей (`.band`) с названием,
    /// подписью (`.detail`) и кнопками.
    pub fn inspect(&self, id: &str, parent: Option<&str>) -> Vec<InspectNode> {
        self.inspect_rows(id, parent, None)
    }

    /// То же с ключами сверки списка тела (ADR-0037) у видимых узлов стиля `Nav`: строка —
    /// `<тело>.row.{n}`, полоса заголовка раздела — `<тело>.section.{n}`, части — по их ключу.
    /// `keys` проходит все строки дерева: следующее дерево того же тела продолжает номера.
    pub fn inspect_keyed(
        &self,
        id: &str,
        parent: Option<&str>,
        keys: &mut TreeKeys,
    ) -> Vec<InspectNode> {
        self.inspect_rows(id, parent, Some(keys))
    }

    fn inspect_rows(
        &self,
        id: &str,
        parent: Option<&str>,
        keys: Option<&mut TreeKeys>,
    ) -> Vec<InspectNode> {
        let scroll = self.view.view();
        let outline: &NSView = &self.outline;
        let facts = self.facts();
        let rows: Vec<TreeRowFacts> = facts.visible.clone();
        let nav = self.view.rust().style == TreeStyle::Nav;
        // Номер даёт место строки в дереве, а не на экране: счёт идёт и по прокрученным строкам.
        let row_keys: Vec<Option<String>> = match keys {
            Some(keys) if nav => (0..facts.count)
                .map(|row| {
                    self.item_at(row)
                        .and_then(|item| keys.take_row(&item.ivars().look.borrow()))
                })
                .collect(),
            _ => Vec::new(),
        };
        let mut tree = inspect::node(
            id,
            "TreeList",
            parent,
            outline,
            None,
            Some(NodeState::TreeList(Box::new(facts))),
        );
        tree.facts.frame = inspect::frame_of(scroll.convertRect_toView(scroll.bounds(), None));
        let mut nodes = vec![tree];
        for row in rows {
            let Ok(index) = NSInteger::try_from(row.index) else {
                break;
            };
            let Some(row_view) = self.outline.rowViewAtRow_makeIfNecessary(index, false) else {
                continue;
            };
            let mut node = inspect::node(
                &format!("{id}.row.{}", row.id),
                "TreeRow",
                Some(id),
                &row_view,
                None,
                None,
            );
            let shown = row_view.visibleRect();
            node.facts.frame = inspect::frame_of(row_view.convertRect_toView(shown, None));
            // Внешний обход видит строку элементом AXRow дерева: имя строки у него — текст ячейки.
            node.facts.role = Some("AXRow".to_owned());
            node.facts.selected = Some(row_view.isSelected());
            node.facts.expanded = row.expandable.then_some(row.expanded);
            node.facts.label = Some(row.text);
            let cell = row_view
                .subviews()
                .iter()
                .find_map(|view| view.downcast::<TreeCell>().ok())
                .filter(|_| nav);
            match cell {
                Some(cell) => {
                    let key = row_keys.get(row.index).and_then(Option::as_deref);
                    let model = self.view.rust();
                    let edit = model.edit.borrow();
                    let editing = model.editing.borrow().as_deref() == Some(row.id.as_str());
                    let field = edit.as_ref().filter(|_| editing);
                    nodes.extend(cell.inspect_row(node, id, key, field));
                }
                None => nodes.push(node),
            }
        }
        nodes
    }

    fn facts(&self) -> TreeListFacts {
        let model = self.view.rust();
        let outline: &NSOutlineView = &self.outline;
        let clip = self.view.view().contentView();
        let bounds = clip.bounds();
        let count = usize::try_from(outline.numberOfRows()).unwrap_or(0);
        let content = match model.style {
            TreeStyle::Plain => count as f64 * outline.rowHeight(),
            TreeStyle::Nav => self.rows_bottom(count),
        };
        let selected = usize::try_from(outline.selectedRow())
            .ok()
            .and_then(|row| self.item_at(row))
            .map(|item| item.ivars().id.clone());
        let mut expanded = Vec::new();
        let roots = model.roots.borrow().clone();
        let mut stack: Vec<Retained<TreeItem>> = roots.into_iter().rev().collect();
        while let Some(item) = stack.pop() {
            let children = item.ivars().children.borrow().clone();
            // SAFETY: узел — объект источника.
            if unsafe { outline.isItemExpanded(Some(&item)) } {
                expanded.push(item.ivars().id.clone());
                stack.extend(children.into_iter().rev());
            }
        }
        let label = model
            .shown
            .borrow()
            .as_ref()
            .map(|state| state.label.clone())
            .unwrap_or_default();
        TreeListFacts {
            label,
            count,
            nodes: model.items.borrow().len(),
            selected,
            expanded,
            offset: bounds.origin.y,
            max_offset: (content - bounds.size.height).max(0.0),
            keyboard_focus: match model.style {
                TreeStyle::Plain => self.outline.is_key_focus(),
                TreeStyle::Nav => model.keyboard.get(),
            },
            row_views_created: model.row_views.get(),
            cell_views_created: model.cell_views.get(),
            visible: self
                .visible_range(count)
                .filter_map(|index| self.row_facts(index))
                .collect(),
        }
    }

    fn item_at(&self, row: usize) -> Option<Retained<TreeItem>> {
        let row = NSInteger::try_from(row).ok()?;
        self.outline
            .itemAtRow(row)
            .and_then(|item| item.downcast::<TreeItem>().ok())
    }

    fn row_facts(&self, index: usize) -> Option<TreeRowFacts> {
        let item = self.item_at(index)?;
        let row = NSInteger::try_from(index).ok()?;
        let outline: &NSOutlineView = &self.outline;
        // Текст — то, что показывает ячейка строки: чтение доказывает, что вид получил новый текст.
        let shown = self
            .outline
            .rowViewAtRow_makeIfNecessary(row, false)
            .and_then(|row_view| {
                row_view.subviews().iter().find_map(|view| {
                    view.downcast_ref::<TreeCell>()
                        .map(|cell| cell.ivars().label.stringValue().to_string())
                })
            });
        Some(TreeRowFacts {
            index,
            id: item.ivars().id.clone(),
            text: shown.unwrap_or_else(|| item.ivars().text.borrow().clone()),
            level: usize::try_from(outline.levelForRow(row)).unwrap_or(0),
            // SAFETY: узел, который дерево само отдало для этой строки.
            expandable: unsafe { outline.isExpandable(Some(&item)) },
            // SAFETY: то же.
            expanded: unsafe { outline.isItemExpanded(Some(&item)) },
        })
    }

    /// Нижний край последней строки: высота содержимого дерева со строками разной высоты.
    fn rows_bottom(&self, count: usize) -> f64 {
        let Some(last) = count
            .checked_sub(1)
            .and_then(|row| NSInteger::try_from(row).ok())
        else {
            return 0.0;
        };
        let rect = self.outline.rectOfRow(last);
        rect.origin.y + rect.size.height
    }

    fn visible_range(&self, count: usize) -> Range<usize> {
        let clip = self.view.view().contentView();
        let bounds = clip.bounds();
        if self.view.rust().style == TreeStyle::Nav {
            let rows: NSRange = self.outline.rowsInRect(bounds);
            return rows.location.min(count)..(rows.location + rows.length).min(count);
        }
        visible_rows(
            self.outline.rowHeight(),
            bounds.origin.y,
            bounds.size.height,
            count,
        )
    }

    fn reveal(&self, index: usize) {
        let scroll = self.view.view();
        let clip = scroll.contentView();
        let bounds = clip.bounds();
        let offset = match self.view.rust().style {
            TreeStyle::Plain => reveal(
                index,
                self.outline.rowHeight(),
                bounds.origin.y,
                bounds.size.height,
            ),
            TreeStyle::Nav => NSInteger::try_from(index).ok().and_then(|row| {
                let rect = self.outline.rectOfRow(row);
                row_layout::reveal_span(
                    rect.origin.y,
                    rect.size.height,
                    bounds.origin.y,
                    bounds.size.height,
                )
            }),
        };
        if let Some(offset) = offset {
            clip.scrollToPoint(NSPoint::new(0.0, offset));
            scroll.reflectScrolledClipView(&clip);
        }
    }
}

/// Ставит показанное поле имени на место текста его строки. Строки нет среди показанных — поле
/// остаётся на прежнем месте.
fn place_edit(outline: &NSOutlineView, model: &TreeModel) {
    let edit = model.edit.borrow();
    let (Some(field), Some(id)) = (edit.as_ref(), model.editing.borrow().clone()) else {
        return;
    };
    let Some(item) = model.item(&id) else {
        return;
    };
    // SAFETY: узел — объект источника.
    let (row, level) = unsafe {
        (
            outline.rowForItem(Some(&item)),
            outline.levelForItem(Some(&item)),
        )
    };
    if row < 0 {
        return;
    }
    let rect = outline.rectOfRow(row);
    let input = TreeRowInput {
        style: TreeStyle::Nav,
        level: usize::try_from(level).unwrap_or(0),
        width: rect.size.width,
        ..TreeRowInput::default()
    };
    let slot = row_layout::row_plan(&item.ivars().look.borrow(), &input, &[]).text;
    // Дерево — вид с переворотом оси: место строки и место поля в ней считаются сверху.
    let frame = NSRect::new(
        NSPoint::new(rect.origin.x + slot.x, rect.origin.y + slot.y),
        NSSize::new(slot.width, slot.height),
    );
    layer::without_actions(|| field.ns_view().setFrame(frame));
}

/// Вид строки получает новые цвета: перерисовка заливки, текст и треугольник ячейки.
fn repaint_row(row: &NSTableRowView, theme: &AppTheme, epoch: u64) {
    if let Some(row) = row.downcast_ref::<TreeRow>() {
        row.ivars().epoch.set(epoch);
    }
    row.setNeedsDisplay(true);
    for view in row.subviews().iter() {
        if let Some(cell) = view.downcast_ref::<TreeCell>() {
            cell.paint(theme);
        }
    }
}

struct ItemIvars {
    _live: Live,
    id: String,
    text: RefCell<String>,
    /// Узел раскрывается и без детей (`TreeLook::chevron`).
    chevron: Cell<bool>,
    /// Оформление узла: его рисует стиль `Nav`.
    look: RefCell<TreeLook>,
    /// Дети узла: их держит родитель, ссылки на родителя нет.
    children: RefCell<Vec<Retained<TreeItem>>>,
}

define_class!(
    // SAFETY: NSObject не требует от подкласса ничего сверх `init`, `Drop` у класса нет.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioTreeItem"]
    #[ivars = ItemIvars]
    struct TreeItem;
);

impl TreeItem {
    fn new(mtm: MainThreadMarker, id: &str) -> Retained<TreeItem> {
        let this = TreeItem::alloc(mtm).set_ivars(ItemIvars {
            _live: TREE_ITEM.live(),
            id: id.to_owned(),
            text: RefCell::new(String::new()),
            chevron: Cell::new(false),
            look: RefCell::new(TreeLook::default()),
            children: RefCell::new(Vec::new()),
        });
        // SAFETY: `init` у NSObject, ivars уже заданы.
        unsafe { msg_send![super(this), init] }
    }

    /// Раскрыть можно узел с детьми и узел с собственным треугольником.
    fn is_expandable(&self) -> bool {
        self.ivars().chevron.get() || !self.ivars().children.borrow().is_empty()
    }
}

fn tree_item(item: Option<&AnyObject>) -> Option<&TreeItem> {
    item?.downcast_ref::<TreeItem>()
}

struct OutlineIvars {
    _live: Live,
    owner: Callback<TreeModel>,
    style: TreeStyle,
    /// Ширина, для которой посчитаны высоты строк стиля `Nav`.
    width: Cell<f64>,
    /// Пересчёт высот строк уже стоит в цикле главного потока.
    heights_due: Cell<bool>,
}

define_class!(
    // SAFETY: NSOutlineView не требует от подкласса ничего сверх переопределённых ниже методов,
    // `Drop` у класса нет.
    #[unsafe(super(NSOutlineView, NSTableView, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioTreeOutline"]
    #[ivars = OutlineIvars]
    struct TreeOutline;

    impl TreeOutline {
        // SAFETY: селектор и аргумент — как у `keyDown:` NSResponder. Дерево стиля `Nav` своих
        // клавиш не имеет: клавиша, дошедшая по цепочке от подвида, идёт дальше.
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if self.ivars().style == TreeStyle::Nav {
                // SAFETY: следующий ответчик цепочки дерева в окне — живой вид или окно.
                if let Some(next) = unsafe { self.nextResponder() } {
                    next.keyDown(event);
                }
                return;
            }
            let Some(key) = tree_key(event) else {
                // SAFETY: `keyDown:` у NSOutlineView с тем же событием.
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
                return;
            };
            self.ivars().owner.call(|model| model.key(key));
        }

        // SAFETY: селектор и результат — как у `acceptsFirstResponder` NSResponder. Дерево стиля
        // `Nav` first responder не берёт: его строки ведёт владелец, а собственные стрелки дерева
        // пошли бы мимо него.
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            // SAFETY: `acceptsFirstResponder` у NSOutlineView без аргументов.
            self.ivars().style != TreeStyle::Nav
                && unsafe { msg_send![super(self), acceptsFirstResponder] }
        }

        // SAFETY: селектор и результат — как у `becomeFirstResponder` NSResponder.
        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            // SAFETY: `becomeFirstResponder` у NSOutlineView без аргументов.
            self.ivars().style != TreeStyle::Nav
                && unsafe { msg_send![super(self), becomeFirstResponder] }
        }

        // SAFETY: селектор и результат — как у `canBecomeKeyView` NSView.
        #[unsafe(method(canBecomeKeyView))]
        fn can_become_key_view(&self) -> bool {
            // SAFETY: `canBecomeKeyView` у NSOutlineView без аргументов.
            self.ivars().style != TreeStyle::Nav
                && unsafe { msg_send![super(self), canBecomeKeyView] }
        }

        // SAFETY: селектор и аргумент — как у `mouseDown:` NSResponder. Щелчок по подписи строки
        // сам дерево first responder не делает (P0.2, находка 4).
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if self.ivars().style != TreeStyle::Nav
                && let Some(window) = self.window()
            {
                window.makeFirstResponder(Some(self));
            }
            // SAFETY: `mouseDown:` у NSOutlineView с тем же событием.
            let _: () = unsafe { msg_send![super(self), mouseDown: event] };
        }

        // SAFETY: селектор и аргумент — как у `setFrameSize:` NSView. Высота текста без выбора
        // зависит от ширины дерева: новая ширина пересчитывает высоты строк стиля `Nav`.
        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: `setFrameSize:` у NSOutlineView с тем же размером.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            let ivars = self.ivars();
            if ivars.style != TreeStyle::Nav || ivars.width.replace(size.width) == size.width {
                return;
            }
            // Размер дереву ставит и оно само посреди своей раскладки: пересчёт высот оттуда
            // AppKit считает повторным входом. Он идёт следующим блоком цикла главного потока.
            if ivars.heights_due.replace(true) {
                return;
            }
            let outline = self.retain();
            App::at(self.mtm()).perform_in_loop(move |_| outline.note_heights());
        }

        // SAFETY: селектор, аргумент и результат — как у `hitTest:` NSView: точка в координатах
        // надвида. Нажатие в кадре поля имени получает поле: виды строк стоят в порядке подвидов
        // над ним.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            match self.edit_hit(point) {
                Some(view) => Some(view),
                // SAFETY: `hitTest:` у NSOutlineView с той же точкой.
                None => unsafe { msg_send![super(self), hitTest: point] },
            }
        }

        // SAFETY: селектор, аргумент и результат — как у `frameOfOutlineCellAtRow:` NSOutlineView.
        // Пустой кадр скрывает системный треугольник раскрытия: его рисует ячейка токеном.
        #[unsafe(method(frameOfOutlineCellAtRow:))]
        fn frame_of_outline_cell(&self, _row: NSInteger) -> NSRect {
            NSRect::ZERO
        }
    }
);

impl TreeOutline {
    /// Вид под точкой `point` надвида дерева в кадре показанного поля имени.
    fn edit_hit(&self, point: NSPoint) -> Option<Retained<NSView>> {
        let field = self
            .ivars()
            .owner
            .call(TreeModel::edit_view)
            .flatten()
            .filter(|field| !field.isHidden())?;
        // SAFETY: надвид дерева читается на главном потоке у живого вида.
        let parent = unsafe { self.superview() };
        let local = self.convertPoint_fromView(point, parent.as_deref());
        let frame = field.frame();
        let inside = local.x >= frame.origin.x
            && local.x < frame.origin.x + frame.size.width
            && local.y >= frame.origin.y
            && local.y < frame.origin.y + frame.size.height;
        if inside { field.hitTest(local) } else { None }
    }

    fn new(
        mtm: MainThreadMarker,
        owner: Callback<TreeModel>,
        theme: &AppTheme,
        style: TreeStyle,
    ) -> Retained<Self> {
        let this = TreeOutline::alloc(mtm).set_ivars(OutlineIvars {
            _live: TREE_OUTLINE.live(),
            owner,
            style,
            width: Cell::new(0.0),
            heights_due: Cell::new(false),
        });
        // SAFETY: назначенный инициализатор NSOutlineView, ivars уже заданы.
        let outline: Retained<TreeOutline> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        let column = NSTableColumn::initWithIdentifier(
            NSTableColumn::alloc(mtm),
            &NSString::from_str(COLUMN_ID),
        );
        column.setResizingMask(NSTableColumnResizingOptions::AutoresizingMask);
        outline.addTableColumn(&column);
        // SAFETY: колонка добавлена в это дерево и живёт вместе с ним.
        unsafe { outline.setOutlineTableColumn(Some(&column)) };
        outline.setHeaderView(None);
        outline.setStyle(NSTableViewStyle::Plain);
        outline.setIntercellSpacing(NSSize::new(0.0, 0.0));
        match style {
            TreeStyle::Plain => {
                outline.setRowHeight(theme.metrics.row);
                outline.setIndentationPerLevel(INDENT);
            }
            // Сдвиг уровня даёт раскладка строки: ячейка занимает всю строку.
            TreeStyle::Nav => {
                outline.setRowHeight(nav_row_height());
                outline.setIndentationPerLevel(0.0);
            }
        }
        outline.setIndentationMarkerFollowsCell(false);
        outline.setAutoresizesOutlineColumn(false);
        outline.setBackgroundColor(&NSColor::clearColor());
        outline.setGridStyleMask(NSTableViewGridLineStyle::GridNone);
        outline.setSelectionHighlightStyle(NSTableViewSelectionHighlightStyle::Regular);
        outline.setFocusRingType(NSFocusRingType::None);
        outline.setAllowsEmptySelection(true);
        outline.setAllowsMultipleSelection(false);
        outline.setUsesAlternatingRowBackgroundColors(false);
        outline
    }

    /// Высоты всех строк считаются заново: у текста без выбора высота зависит от ширины.
    fn note_heights(&self) {
        self.ivars().heights_due.set(false);
        let rows = usize::try_from(self.numberOfRows()).unwrap_or(0);
        if rows > 0 {
            self.noteHeightOfRowsWithIndexesChanged(&NSIndexSet::indexSetWithIndexesInRange(
                NSRange::new(0, rows),
            ));
        }
        // Новая ширина дерева — новая ширина поля имени.
        self.ivars().owner.call(|model| place_edit(self, model));
    }

    fn is_key_focus(&self) -> bool {
        self.window()
            .and_then(|window| window.firstResponder())
            .is_some_and(|responder| {
                std::ptr::eq(
                    std::ptr::from_ref::<NSResponder>(&responder).cast::<u8>(),
                    std::ptr::from_ref::<TreeOutline>(self).cast::<u8>(),
                )
            })
    }
}

fn tree_key(event: &NSEvent) -> Option<TreeListKey> {
    match event.keyCode() {
        126 => Some(TreeListKey::Up),
        125 => Some(TreeListKey::Down),
        123 => Some(TreeListKey::Left),
        124 => Some(TreeListKey::Right),
        36 | 76 => Some(TreeListKey::Enter),
        _ => None,
    }
}

struct SourceIvars {
    _live: Live,
    owner: Callback<TreeModel>,
    style: TreeStyle,
}

define_class!(
    // SAFETY: NSObject не требует от подкласса ничего сверх `init`, `Drop` у класса нет.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioTreeSource"]
    #[ivars = SourceIvars]
    struct TreeSource;

    impl TreeSource {
        // SAFETY: селектор, аргумент и результат — как у `respondsToSelector:` NSObject. Дерево
        // читает набор методов делегата при его назначении: источник стиля `Plain` метода высоты
        // строки не объявляет, и такое дерево остаётся на одной высоте `rowHeight`.
        #[unsafe(method(respondsToSelector:))]
        fn responds_to(&self, selector: Sel) -> bool {
            let hidden = selector == sel!(outlineView:heightOfRowByItem:)
                && self.ivars().style == TreeStyle::Plain;
            // SAFETY: `respondsToSelector:` у NSObject с тем же селектором.
            !hidden && unsafe { msg_send![super(self), respondsToSelector: selector] }
        }
    }

    // SAFETY: протокол NSObject реализует суперкласс NSObject.
    unsafe impl NSObjectProtocol for TreeSource {}

    // SAFETY: методы ниже совпадают с объявлениями протокола.
    unsafe impl NSOutlineViewDataSource for TreeSource {
        // SAFETY: селектор, аргументы и результат — как у `outlineView:numberOfChildrenOfItem:`.
        #[unsafe(method(outlineView:numberOfChildrenOfItem:))]
        fn number_of_children(
            &self,
            _outline: &NSOutlineView,
            item: Option<&AnyObject>,
        ) -> NSInteger {
            let count = match item {
                None => self
                    .ivars()
                    .owner
                    .call(|model| model.roots.borrow().len())
                    .unwrap_or(0),
                Some(_) => tree_item(item).map_or(0, |item| item.ivars().children.borrow().len()),
            };
            NSInteger::try_from(count).unwrap_or(NSInteger::MAX)
        }

        // SAFETY: селектор, аргументы и результат — как у `outlineView:child:ofItem:`.
        #[unsafe(method_id(outlineView:child:ofItem:))]
        fn child(
            &self,
            _outline: &NSOutlineView,
            index: NSInteger,
            item: Option<&AnyObject>,
        ) -> Option<Retained<AnyObject>> {
            self.child_of(index, item)
                .map(|child| Retained::into_super(Retained::into_super(child)))
        }

        // SAFETY: селектор, аргументы и результат — как у `outlineView:isItemExpandable:`.
        #[unsafe(method(outlineView:isItemExpandable:))]
        fn is_expandable(&self, _outline: &NSOutlineView, item: &AnyObject) -> bool {
            tree_item(Some(item)).is_some_and(TreeItem::is_expandable)
        }
    }

    // SAFETY: протокол требует только необязательные методы.
    unsafe impl NSControlTextEditingDelegate for TreeSource {}

    // SAFETY: методы ниже совпадают с объявлениями протокола.
    unsafe impl NSOutlineViewDelegate for TreeSource {
        // SAFETY: селектор, аргументы и результат — как у `outlineView:viewForTableColumn:item:`.
        #[unsafe(method_id(outlineView:viewForTableColumn:item:))]
        fn view_for(
            &self,
            outline: &NSOutlineView,
            _column: Option<&NSTableColumn>,
            item: &AnyObject,
        ) -> Option<Retained<NSView>> {
            self.cell_for(outline, item)
        }

        // SAFETY: селектор, аргументы и результат — как у `outlineView:heightOfRowByItem:`. Метод
        // виден дереву только в стиле `Nav` (`respondsToSelector:`); стиль `Plain` и при вызове
        // получает прежнюю высоту `rowHeight`.
        #[unsafe(method(outlineView:heightOfRowByItem:))]
        fn height_of_row(&self, outline: &NSOutlineView, item: &AnyObject) -> f64 {
            if self.ivars().style == TreeStyle::Plain {
                return outline.rowHeight();
            }
            let width = outline.bounds().size.width;
            tree_item(Some(item))
                .and_then(|item| {
                    self.ivars()
                        .owner
                        .call(|model| model.nav_height(outline.mtm(), item, width))
                })
                .unwrap_or_else(|| outline.rowHeight())
        }

        // SAFETY: селектор, аргументы и результат — как у `outlineView:rowViewForItem:`.
        #[unsafe(method_id(outlineView:rowViewForItem:))]
        fn row_view_for(
            &self,
            outline: &NSOutlineView,
            _item: &AnyObject,
        ) -> Option<Retained<NSTableRowView>> {
            self.row_for(outline)
        }

        // SAFETY: селектор и аргументы — как у `outlineView:didAddRowView:forRow:`. Вид строки из
        // очереди переиспользования с прежней эпохой цветов перекрашивается.
        #[unsafe(method(outlineView:didAddRowView:forRow:))]
        fn did_add_row_view(
            &self,
            _outline: &NSOutlineView,
            row: &NSTableRowView,
            _index: NSInteger,
        ) {
            // Вид строки из очереди мог уйти в неё под указателем: признак не переносится.
            if let Some(row) = row.downcast_ref::<TreeRow>() {
                row.ivars().hover.set(false);
            }
            self.ivars().owner.call(|model| {
                let stale = row
                    .downcast_ref::<TreeRow>()
                    .is_some_and(|row| row.ivars().epoch.get() != model.epoch.get());
                if stale {
                    repaint_row(row, &model.theme.get(), model.epoch.get());
                }
            });
        }

        // SAFETY: селектор, аргументы и результат — как у `outlineView:shouldSelectItem:`. Выбор
        // принадлежит модели: щелчок отдаёт намерение, дерево меняется по новому состоянию.
        // Заголовок раздела и текст без выбора намерения не дают.
        #[unsafe(method(outlineView:shouldSelectItem:))]
        fn should_select_item(&self, _outline: &NSOutlineView, item: &AnyObject) -> bool {
            if let Some(item) = tree_item(Some(item)) {
                let id = &item.ivars().id;
                self.ivars().owner.call(|model| model.click(id));
            }
            false
        }
    }
);

impl TreeSource {
    fn new(
        mtm: MainThreadMarker,
        owner: Callback<TreeModel>,
        style: TreeStyle,
    ) -> Retained<TreeSource> {
        let this = TreeSource::alloc(mtm).set_ivars(SourceIvars {
            _live: TREE_SOURCE.live(),
            owner,
            style,
        });
        // SAFETY: `init` у NSObject, ivars уже заданы.
        unsafe { msg_send![super(this), init] }
    }

    /// Ребёнок `index` узла `item`; `None` у узла — корень.
    fn child_of(&self, index: NSInteger, item: Option<&AnyObject>) -> Option<Retained<TreeItem>> {
        let index = usize::try_from(index).ok()?;
        match item {
            None => self
                .ivars()
                .owner
                .call(|model| model.roots.borrow().get(index).cloned())
                .flatten(),
            Some(_) => {
                tree_item(item).and_then(|item| item.ivars().children.borrow().get(index).cloned())
            }
        }
    }

    /// Вид ячейки узла: из очереди переиспользования или новый.
    fn cell_for(&self, outline: &NSOutlineView, item: &AnyObject) -> Option<Retained<NSView>> {
        let item = tree_item(Some(item))?;
        let owner = self.ivars().owner.clone();
        self.ivars().owner.call(|model| {
            let cell = reuse::<TreeCell>(outline, CELL_ID).unwrap_or_else(|| {
                model.cell_views.set(model.cell_views.get() + 1);
                TreeCell::new(outline.mtm(), owner)
            });
            let ivars = item.ivars();
            // SAFETY: узел, который дерево само отдало для этой строки.
            let (expanded, level) = unsafe {
                (
                    outline.isItemExpanded(Some(item)),
                    outline.levelForItem(Some(item)),
                )
            };
            let shown = CellShown {
                style: model.style,
                look: ivars.look.borrow().clone(),
                level: usize::try_from(level).unwrap_or(0),
                expandable: item.is_expandable(),
                leading: model.is_leading(item),
                keyboard: model.keyboard.get(),
            };
            cell.show(
                &ivars.id,
                &ivars.text.borrow(),
                shown,
                expanded,
                &model.theme.get(),
            );
            Retained::into_super(Retained::into_super(cell))
        })
    }

    /// Вид строки: из очереди переиспользования или новый, новый считается.
    fn row_for(&self, outline: &NSOutlineView) -> Option<Retained<NSTableRowView>> {
        self.ivars().owner.call(|model| {
            let row = reuse::<TreeRow>(outline, ROW_ID).unwrap_or_else(|| {
                model.row_views.set(model.row_views.get() + 1);
                TreeRow::new(
                    outline.mtm(),
                    self.ivars().owner.clone(),
                    model.epoch.get(),
                    model.style,
                )
            });
            Retained::into_super(row)
        })
    }
}

/// Вид из очереди переиспользования дерева по идентификатору.
fn reuse<T: objc2::DowncastTarget>(
    outline: &NSOutlineView,
    identifier: &str,
) -> Option<Retained<T>> {
    // SAFETY: владельца у вида нет (`None`), дерево отдаёт вид из своей очереди или `nil`.
    let view =
        unsafe { outline.makeViewWithIdentifier_owner(&NSString::from_str(identifier), None) };
    view.and_then(|view| view.downcast::<T>().ok())
}

struct RowIvars {
    _live: Live,
    owner: Callback<TreeModel>,
    /// Эпоха цветов, с которой вид последний раз перекрашен.
    epoch: Cell<u64>,
    /// Строка стиля `Nav` под указателем.
    hover: Cell<bool>,
}

define_class!(
    // SAFETY: NSTableRowView не требует от подкласса ничего сверх переопределённых ниже методов,
    // `Drop` у класса нет.
    #[unsafe(super(NSTableRowView, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioTreeRow"]
    #[ivars = RowIvars]
    struct TreeRow;

    impl TreeRow {
        // SAFETY: селектор и аргумент — как у `drawRect:` NSView.
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            // SAFETY: `drawRect:` у NSTableRowView с той же областью.
            let _: () = unsafe { msg_send![super(self), drawRect: dirty] };
            self.ivars().owner.call(|model| runloop::mark_draw(model.id));
        }

        // SAFETY: селектор и аргумент — как у `drawBackgroundInRect:` NSTableRowView: фона у строки
        // нет, под ней видна подложка. В стиле `Nav` заливку получает запись маршрута.
        #[unsafe(method(drawBackgroundInRect:))]
        fn draw_background(&self, _dirty: NSRect) {
            let Some((theme, style, ground)) = self
                .paint_facts()
                .map(|facts| (facts.0, facts.1, facts.3))
            else {
                return;
            };
            if style != TreeStyle::Nav {
                return;
            }
            let Some((kind, current, edit)) = self.cell_facts() else {
                return;
            };
            if edit {
                // `.tree-edit`: заливка основания и линия режима ввода внутри полосы — поле строки
                // держит ввод.
                layer::ns_color(ground.fill(&theme.colors)).setFill();
                self.band(&theme, 0.0).fill();
                let line = theme.metrics.line;
                let ring = self.band(&theme, line / 2.0);
                ring.setLineWidth(line);
                layer::ns_color(theme.mode_color(KeyMode::Input)).setStroke();
                ring.stroke();
                return;
            }
            if let Some(fill) = parts::band_fill(kind, current, self.ivars().hover.get()) {
                layer::ns_color(band_color(&theme, fill)).setFill();
                self.band(&theme, 0.0).fill();
            }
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

        // SAFETY: селектор и аргумент — как у `drawSelectionInRect:` NSTableRowView. В стиле `Nav`
        // выбранная строка — курсор: линия внутри полосы при клавиатурном фокусе панели.
        #[unsafe(method(drawSelectionInRect:))]
        fn draw_selection(&self, _dirty: NSRect) {
            let Some((theme, style, keyboard, _)) = self.paint_facts() else {
                return;
            };
            match style {
                TreeStyle::Plain => {
                    layer::ns_color(theme.colors.selection).setFill();
                    objc2_app_kit::NSRectFill(self.bounds());
                }
                TreeStyle::Nav => {
                    // Строка с полем имени линию курсора не показывает: у неё своя линия.
                    let edit = self.cell_facts().is_some_and(|facts| facts.2);
                    if keyboard && !edit {
                        let line = theme.metrics.line;
                        let ring = self.band(&theme, line / 2.0);
                        ring.setLineWidth(line);
                        layer::ns_color(theme.colors.accent_nav_line).setStroke();
                        ring.stroke();
                    }
                }
            }
        }
    }
);

impl TreeRow {
    /// Вид строки. В стиле `Nav` он следит за указателем: под ним строка показывает заливку и
    /// свои кнопки.
    fn new(
        mtm: MainThreadMarker,
        owner: Callback<TreeModel>,
        epoch: u64,
        style: TreeStyle,
    ) -> Retained<TreeRow> {
        let this = TreeRow::alloc(mtm).set_ivars(RowIvars {
            _live: TREE_ROW.live(),
            owner,
            epoch: Cell::new(epoch),
            hover: Cell::new(false),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let row: Retained<TreeRow> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        row.setIdentifier(Some(&NSString::from_str(ROW_ID)));
        if style == TreeStyle::Nav {
            let options = NSTrackingAreaOptions::MouseEnteredAndExited
                | NSTrackingAreaOptions::ActiveInKeyWindow
                | NSTrackingAreaOptions::InVisibleRect;
            let target: &NSObject = &row;
            // SAFETY: владелец области — сам вид строки, он держит область до освобождения;
            // область не держит владельца, и после освобождения вида события ей не приходят.
            let area = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    NSTrackingArea::alloc(),
                    NSRect::ZERO,
                    options,
                    Some(target.as_ref()),
                    None,
                )
            };
            row.addTrackingArea(&area);
        }
        row
    }

    /// Указатель вошёл в строку или вышел из неё: заливка, цвет текста и кнопки строки.
    fn set_hover(&self, hover: bool) {
        if self.ivars().hover.replace(hover) == hover {
            return;
        }
        self.setNeedsDisplay(true);
        let theme = self.ivars().owner.call(|model| model.theme.get());
        for view in self.subviews().iter() {
            if let Some(cell) = view.downcast_ref::<TreeCell>() {
                if let Some(theme) = &theme {
                    cell.paint(theme);
                }
                cell.setNeedsLayout(true);
            }
        }
    }

    fn paint_facts(&self) -> Option<(AppTheme, TreeStyle, bool, FilterGround)> {
        self.ivars().owner.call(|model| {
            (
                model.theme.get(),
                model.style,
                model.keyboard.get(),
                model.ground.get(),
            )
        })
    }

    /// Вид строки ячейки, признак записи маршрута и признак строки с полем имени.
    fn cell_facts(&self) -> Option<(TreeRowKind, bool, bool)> {
        self.subviews().iter().find_map(|view| {
            view.downcast_ref::<TreeCell>().map(|cell| {
                let shown = cell.ivars().shown.borrow();
                (shown.look.kind, shown.look.current, shows_edit(&shown))
            })
        })
    }

    /// Полоса плашки запроса: строка без поля снизу. У других строк полоса — вся строка.
    fn query_band(&self) -> Option<NSRect> {
        let bounds = self.bounds();
        self.subviews().iter().find_map(|view| {
            let cell = view.downcast_ref::<TreeCell>()?;
            if cell.ivars().shown.borrow().look.kind != TreeRowKind::Query {
                return None;
            }
            let band = cell.ivars().plan.borrow().band;
            let y = if self.isFlipped() {
                band.y
            } else {
                band.y_from_bottom(bounds.size.height)
            };
            Some(NSRect::new(
                NSPoint::new(bounds.origin.x + band.x, bounds.origin.y + y),
                NSSize::new(band.width, band.height),
            ))
        })
    }

    /// Полоса строки со скруглением токена `radius.row`, сжатая на `inset` с каждой стороны.
    fn band(&self, theme: &AppTheme, inset: f64) -> Retained<NSBezierPath> {
        let bounds = self.query_band().unwrap_or_else(|| self.bounds());
        let rect = NSRect::new(
            NSPoint::new(bounds.origin.x + inset, bounds.origin.y + inset),
            NSSize::new(
                (bounds.size.width - 2.0 * inset).max(0.0),
                (bounds.size.height - 2.0 * inset).max(0.0),
            ),
        );
        let radius = (theme.metrics.radius.row - inset).max(0.0);
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius)
    }
}

/// Цвет заливки полосы строки стиля `Nav`.
fn band_color(theme: &AppTheme, fill: parts::BandFill) -> Srgb8 {
    match fill {
        parts::BandFill::Selection => theme.colors.selection,
        parts::BandFill::Hover => theme.colors.hover,
    }
}

/// Высота строки проекта стиля `Nav`: оценка для дерева, высоту каждой строки даёт источник.
fn nav_row_height() -> f64 {
    let input = TreeRowInput {
        style: TreeStyle::Nav,
        ..TreeRowInput::default()
    };
    row_layout::row_height(&TreeLook::default(), &input, &[])
}

/// Что ячейка знает о своей строке.
#[derive(Default)]
struct CellShown {
    style: TreeStyle,
    look: TreeLook,
    level: usize,
    expandable: bool,
    /// Строка первая в дереве: заголовок раздела встаёт без большого поля сверху.
    leading: bool,
    keyboard: bool,
}

struct CellIvars {
    _live: Live,
    label: Retained<NSTextField>,
    /// Текст узла как его дал владелец: заголовок раздела набран прописными, а имя у него прежнее.
    title: RefCell<String>,
    /// Подпись заголовка раздела и отметка у правого края: только в стиле `Nav`.
    sub: Retained<NSTextField>,
    trail: Retained<NSTextField>,
    /// Точка отметки внимания у правого края: только в стиле `Nav`.
    dot: Retained<NSView>,
    icon: Retained<NSImageView>,
    disclosure: Retained<TreeDisclosure>,
    /// Кнопки строки стиля `Nav` по порядку `TreeLook::actions`: создаются по нужде и остаются у
    /// ячейки. Кнопка действия без значка скрыта.
    buttons: RefCell<Vec<Retained<IconButton>>>,
    /// Кнопки с подписью строки `Note` по порядку `TreeLook::actions`: у других строк их нет.
    titled: RefCell<Vec<NoteButton>>,
    shown: RefCell<CellShown>,
    /// Раскладка, по которой подвиды поставлены в последний раз: по ней чтение называет части.
    plan: RefCell<TreeRowPlan>,
}

define_class!(
    // SAFETY: NSTableCellView не требует от подкласса ничего сверх переопределённых ниже методов,
    // `Drop` у класса нет.
    #[unsafe(super(NSTableCellView, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioTreeCell"]
    #[ivars = CellIvars]
    struct TreeCell;

    impl TreeCell {
        // SAFETY: селектор и результат — как у `layout` NSView.
        #[unsafe(method(layout))]
        fn layout(&self) {
            // SAFETY: `layout` у NSView без аргументов.
            let _: () = unsafe { msg_send![super(self), layout] };
            self.place();
        }

        // SAFETY: селектор и аргумент — как у действия контрола AppKit: отправитель — кнопка
        // строки, подвид этой ячейки. Нажатие и `AXPress` приходят сюда одним путём.
        #[unsafe(method(rowAction:))]
        fn row_action(&self, sender: &AnyObject) {
            let ivars = self.ivars();
            let index = ivars
                .buttons
                .borrow()
                .iter()
                .position(|button| {
                    std::ptr::eq(Retained::as_ptr(button).cast::<AnyObject>(), sender)
                })
                .or_else(|| {
                    ivars.titled.borrow().iter().position(|titled| {
                        std::ptr::eq(Retained::as_ptr(&titled.button).cast::<AnyObject>(), sender)
                    })
                });
            let action = index.and_then(|index| {
                let shown = ivars.shown.borrow();
                shown.look.actions.get(index).map(|action| action.id.clone())
            });
            if let Some(action) = action {
                let disclosure = ivars.disclosure.ivars();
                let id = disclosure.id.borrow().clone();
                disclosure.owner.call(|model| model.action(&id, &action));
            }
        }
    }
);

/// Знак отказа отметки внимания (`.f-err` прототипа).
const FAILED_MARK: &str = "✕";

/// Отметки внимания строки стиля `Nav`: их показывает только обычная строка.
fn shown_flags(shown: &CellShown) -> Option<&[TreeFlag]> {
    (shown.style == TreeStyle::Nav
        && shown.look.kind == TreeRowKind::Item
        && !shown.look.flags.is_empty())
    .then_some(&shown.look.flags[..])
}

/// Строка стиля `Nav` с полем имени вместо названия.
fn shows_edit(shown: &CellShown) -> bool {
    shown.style == TreeStyle::Nav
        && shown.look.kind == TreeRowKind::Item
        && shown.look.edit.is_some()
}

/// Размер подписи одной строкой, до целых точек вверх.
fn measured(field: &NSTextField) -> Size {
    let size = field.fittingSize();
    Size::new(size.width.ceil(), size.height.ceil())
}

/// Набор подписи одной строкой без полей ячейки: естественная ширина текста с его интервалом,
/// высота — до целых точек вверх.
fn typeset(field: &NSTextField) -> Size {
    Size::new(
        field.attributedStringValue().size().width,
        field.fittingSize().height.ceil(),
    )
}

/// Высота текста без выбора с переносом по ширине места набора `width`: кегль `small`, строки
/// высотой `line_height.small`, до целых точек вверх.
fn note_height(mtm: MainThreadMarker, text: &str, theme: &AppTheme, width: f64) -> f64 {
    let field = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
    // SAFETY: вес шрифта — неизменяемая константа AppKit.
    let weight = unsafe { NSFontWeightRegular };
    let font = NSFont::systemFontOfSize_weight(theme.metrics.font.small, weight);
    field.setFont(Some(&font));
    field.setAttributedStringValue(&lined_text(
        text,
        &font,
        &NSColor::textColor(),
        theme.metrics.line_height.small,
        NSTextAlignment::Natural,
    ));
    // Поле шире места набора на поля ячейки, как его ставит раскладка.
    field.setPreferredMaxLayoutWidth(width + 2.0 * style::LABEL_INSET);
    field.fittingSize().height.ceil()
}

/// Узел подписи стиля `Nav`: кадр — место набора без полей ячейки, обрезка — набор шире места.
fn typeset_part(mut node: InspectNode, field: &NSTextField) -> InspectNode {
    let bounds = field.bounds();
    let width = (bounds.size.width - 2.0 * style::LABEL_INSET).max(0.0);
    let rect = NSRect::new(
        NSPoint::new(bounds.origin.x + style::LABEL_INSET, bounds.origin.y),
        NSSize::new(width, bounds.size.height),
    );
    node.facts.frame = inspect::frame_of(field.convertRect_toView(rect, None));
    node.truncated = Some(field.attributedStringValue().size().width > width + 0.5);
    node
}

fn label(mtm: MainThreadMarker) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    label
}

impl TreeCell {
    fn new(mtm: MainThreadMarker, owner: Callback<TreeModel>) -> Retained<TreeCell> {
        let disclosure = TreeDisclosure::new(mtm, owner);
        let this = TreeCell::alloc(mtm).set_ivars(CellIvars {
            _live: TREE_CELL.live(),
            label: label(mtm),
            title: RefCell::new(String::new()),
            sub: label(mtm),
            trail: label(mtm),
            dot: NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO),
            icon: NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO),
            disclosure,
            buttons: RefCell::new(Vec::new()),
            titled: RefCell::new(Vec::new()),
            shown: RefCell::new(CellShown::default()),
            plan: RefCell::new(TreeRowPlan::default()),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let cell: Retained<TreeCell> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        let ivars = cell.ivars();
        cell.addSubview(&ivars.disclosure);
        cell.addSubview(&ivars.icon);
        cell.addSubview(&ivars.label);
        cell.addSubview(&ivars.sub);
        cell.addSubview(&ivars.trail);
        // Точка отметки входит в ячейку с первой отметкой: ячейки без отметок её не несут.
        ivars.dot.setWantsLayer(true);
        ivars.dot.setHidden(true);
        ivars.icon.setHidden(true);
        ivars.sub.setHidden(true);
        ivars.trail.setHidden(true);
        // SAFETY: подпись — подвид ячейки, ячейка держит её в ivars.
        unsafe { cell.setTextField(Some(&ivars.label)) };
        cell.setIdentifier(Some(&NSString::from_str(CELL_ID)));
        cell
    }

    fn show(&self, id: &str, text: &str, shown: CellShown, expanded: bool, theme: &AppTheme) {
        let ivars = self.ivars();
        ivars.label.setStringValue(&NSString::from_str(text));
        text.clone_into(&mut ivars.title.borrow_mut());
        let disclosure = ivars.disclosure.ivars();
        disclosure.id.replace(id.to_owned());
        disclosure.expandable.set(shown.expandable);
        disclosure.expanded.set(expanded);
        let nav_chevron = shown.style == TreeStyle::Nav && shown.expandable;
        ivars.shown.replace(shown);
        ivars.disclosure.setNeedsDisplay(true);
        if nav_chevron {
            ivars.disclosure.track(&theme.colors);
        }
        self.fit_buttons();
        self.paint(theme);
        self.setNeedsLayout(true);
    }

    /// Кнопки строки стиля `Nav` приводятся к действиям оформления: недостающие создаются,
    /// каждая получает значок, AX-имя и подсказку своего действия.
    fn fit_buttons(&self) {
        let ivars = self.ivars();
        let shown = ivars.shown.borrow();
        if shown.style != TreeStyle::Nav {
            return;
        }
        let mut buttons = ivars.buttons.borrow_mut();
        while buttons.len() < shown.look.actions.len() {
            let button = IconButton::new(self.mtm(), false);
            button.setHidden(true);
            // SAFETY: цель — ячейка, кнопка — её подвид и живёт не дольше ячейки; селектор
            // объявлен у класса ячейки с сигнатурой действия контрола.
            unsafe {
                button.setTarget(Some(self));
                button.setAction(Some(sel!(rowAction:)));
            }
            self.addSubview(&button);
            buttons.push(button);
        }
        for (button, action) in buttons.iter().zip(&shown.look.actions) {
            if let Some(icon) = &action.icon {
                button.describe(
                    icon,
                    row_layout::action_icon(shown.look.kind),
                    &action.tip,
                    &action.tip,
                    &action.tip,
                );
            }
        }
        drop(buttons);
        self.fit_titled(&shown.look);
    }

    /// Кнопки с подписью строки `Note` приводятся к её действиям: при другом наборе прежние
    /// уходят, новые строятся с подписью, клавишей и подсказкой.
    fn fit_titled(&self, look: &TreeLook) {
        let wanted: Vec<NoteSpec> = if look.kind == TreeRowKind::Note {
            look.actions
                .iter()
                .map(|action| NoteSpec {
                    title: action.title.clone().unwrap_or_default(),
                    key: action.key.clone(),
                    link: action.link,
                    tip: action.tip.clone(),
                })
                .collect()
        } else {
            Vec::new()
        };
        let mut titled = self.ivars().titled.borrow_mut();
        if titled.iter().map(|titled| &titled.spec).eq(wanted.iter()) {
            return;
        }
        for old in titled.drain(..) {
            old.button.removeFromSuperview();
        }
        for spec in wanted {
            let button = NoteButton::new(self.mtm(), spec);
            // SAFETY: цель — ячейка, кнопка — её подвид и живёт не дольше ячейки; селектор
            // объявлен у класса ячейки с сигнатурой действия контрола.
            unsafe {
                button.button.setTarget(Some(self));
                button.button.setAction(Some(sel!(rowAction:)));
            }
            button.button.setHidden(true);
            self.addSubview(&button.button);
            titled.push(button);
        }
    }

    fn set_expanded(&self, expanded: bool) {
        let disclosure = &self.ivars().disclosure;
        if disclosure.ivars().expanded.replace(expanded) != expanded {
            disclosure.setNeedsDisplay(true);
        }
    }

    /// Подвиды встают по раскладке строки. У стиля `Plain` поле треугольника занято всегда: его
    /// щелчок у листа строку не выбирает.
    fn place(&self) {
        let bounds = self.bounds();
        let ivars = self.ivars();
        let shown = ivars.shown.borrow();
        // SAFETY: надвид ячейки — живой вид строки дерева.
        let row = unsafe { self.superview() }.and_then(|row| row.downcast::<NSTableRowView>().ok());
        let selected = row.as_ref().is_some_and(|row| row.isSelected());
        let hover = self.is_hovered();
        // Заливку записи маршрута рисует вид строки: новое оформление ячейки его перерисовывает.
        if shown.style == TreeStyle::Nav
            && let Some(row) = &row
        {
            row.setNeedsDisplay(true);
        }
        // Подписи стиля `Nav` встают по месту набора: поле шире него на поля ячейки, у текста без
        // выбора тоже (`.nav-none` набирает текст от края своих полей). Стиль `Plain` ставит поле
        // как есть.
        let inset = shown.style == TreeStyle::Nav;
        let size = |field: &NSTextField| {
            if inset {
                typeset(field)
            } else {
                measured(field)
            }
        };
        let part = |text: &Option<String>, field: &NSTextField| {
            text.as_ref().map(|_| size(field)).unwrap_or_default()
        };
        // Отметки внимания занимают место отметки, когда текстовой отметки нет: знак отказа
        // показывает та же подпись.
        let flags = shown_flags(&shown).filter(|_| shown.look.trail.is_none());
        let failed = flags
            .filter(|flags| flags.contains(&TreeFlag::Failed))
            .map(|_| size(&ivars.trail))
            .unwrap_or_default();
        let input = TreeRowInput {
            style: shown.style,
            level: shown.level,
            expandable: shown.expandable || shown.style == TreeStyle::Plain,
            width: bounds.size.width,
            row: bounds.size.height,
            leading: shown.leading,
            selected,
            keyboard: shown.keyboard,
            hover,
            text: match (shown.style, shown.look.kind) {
                (TreeStyle::Nav, TreeRowKind::Note) => ivars
                    .disclosure
                    .ivars()
                    .owner
                    .call(|model| model.theme.get())
                    .map_or_else(
                        || measured(&ivars.label),
                        |theme| {
                            Size::new(
                                0.0,
                                note_height(
                                    self.mtm(),
                                    &ivars.label.stringValue().to_string(),
                                    &theme,
                                    row_layout::note_text_width(bounds.size.width),
                                ),
                            )
                        },
                    ),
                _ => size(&ivars.label),
            },
            sub: part(&shown.look.sub, &ivars.sub),
            trail: match flags {
                Some(flags) => row_layout::flags_size(flags, failed),
                None => part(&shown.look.trail, &ivars.trail),
            },
        };
        let titled = ivars.titled.borrow();
        let line = ivars
            .disclosure
            .ivars()
            .owner
            .call(|model| model.theme.get().metrics.line_height.small)
            .unwrap_or_default();
        let mut sizes = row_layout::note_titled(&shown.look, line);
        for (size, button) in sizes.iter_mut().zip(titled.iter()) {
            size.size.width = button.width();
        }
        let plan = row_layout::row_plan(&shown.look, &input, &sizes);
        let put = |view: &NSView, slot: Option<TreeSlot>| {
            view.setHidden(slot.is_none());
            if let Some(slot) = slot {
                view.setFrame(NSRect::new(
                    NSPoint::new(slot.x, slot.y_from_bottom(bounds.size.height)),
                    NSSize::new(slot.width, slot.height),
                ));
            }
        };
        let put_label = |field: &NSTextField, slot: Option<TreeSlot>| match slot {
            Some(slot) if inset => {
                field.setHidden(false);
                field.setFrame(style::label_field_rect(
                    self,
                    Frame::new(
                        slot.x,
                        slot.y_from_bottom(bounds.size.height),
                        slot.width,
                        slot.height,
                    ),
                ));
            }
            slot => put(field, slot),
        };
        put(&ivars.disclosure, plan.chevron);
        put(&ivars.icon, plan.icon);
        // Место названия строки с полем имени занимает поле дерева.
        put_label(&ivars.label, (!shows_edit(&shown)).then_some(plan.text));
        put_label(&ivars.sub, plan.sub);
        match (flags, plan.trail) {
            (Some(flags), Some(trail)) => {
                let (dot, mark) = row_layout::flag_slots(flags, &trail, failed);
                // SAFETY: надвид точки читается на главном потоке у живого вида.
                if dot.is_some() && unsafe { ivars.dot.superview() }.is_none() {
                    self.addSubview(&ivars.dot);
                }
                put(&ivars.dot, dot);
                put_label(&ivars.trail, mark);
            }
            (_, trail) => {
                ivars.dot.setHidden(true);
                put_label(&ivars.trail, trail);
            }
        }
        for (index, button) in ivars.buttons.borrow().iter().enumerate() {
            let slot = plan
                .actions
                .iter()
                .find(|(action, _)| *action == index)
                .filter(|_| {
                    shown
                        .look
                        .actions
                        .get(index)
                        .is_some_and(|action| action.icon.is_some())
                })
                .map(|(_, slot)| *slot);
            put(button, slot);
            if slot.is_none() {
                button.reset_pointer();
            }
        }
        for (index, button) in titled.iter().enumerate() {
            let slot = plan
                .actions
                .iter()
                .find(|(action, _)| *action == index)
                .map(|(_, slot)| *slot);
            put(&button.button, slot);
            if slot.is_some() {
                button.place();
            }
        }
        drop(titled);
        ivars.plan.replace(plan);
    }

    /// Узел строки `row` и узлы её показанных частей в стиле `Nav`. `tree` — узел дерева, `key` —
    /// ключ сверки строки или заголовка раздела; ключи получают только видимые узлы.
    /// `field` — поле имени дерева, если оно правит имя этой строки.
    fn inspect_row(
        &self,
        mut row: InspectNode,
        tree: &str,
        key: Option<&str>,
        field: Option<&TextField>,
    ) -> Vec<InspectNode> {
        let ivars = self.ivars();
        let shown = ivars.shown.borrow();
        let plan = ivars.plan.borrow();
        let disclosure = &ivars.disclosure;
        let row_shown = row.facts.visible;
        let key = key.filter(|_| row_shown);
        let seen = |view: &NSView| {
            let rect = view.visibleRect();
            row_shown && rect.size.width > 0.0 && rect.size.height > 0.0
        };
        let mut nodes = Vec::new();
        // Узел, который держит части: строка или полоса заголовка раздела.
        let holder = match shown.look.kind {
            TreeRowKind::Note => {
                let id = row.id.clone();
                row.ck = key.map(str::to_owned);
                let mut nodes = vec![row];
                if key.is_some() {
                    // Текст пустого списка — свой узел: место набора с переносом.
                    let mut hint = inspect::typeset_node(
                        &format!("{id}{}", parts::EMPTY_HINT),
                        "TreeLabel",
                        &id,
                        &ivars.label,
                    );
                    hint.facts.visible &= seen(&ivars.label);
                    hint.ck = key
                        .map(|key| format!("{key}{}", parts::EMPTY_HINT))
                        .filter(|_| hint.facts.visible);
                    nodes.push(hint);
                }
                for (place, button) in ivars.titled.borrow().iter().enumerate() {
                    let suffix = format!(".action.{}", place + 1);
                    let ck = key.map(|key| format!("{key}{suffix}"));
                    nodes.extend(button.nodes(
                        &format!("{id}{suffix}"),
                        &id,
                        row_shown,
                        ck.as_deref(),
                    ));
                }
                return nodes;
            }
            TreeRowKind::Item => {
                // Заливку и скругление полосы рисует вид строки: свойствами вида они не читаются.
                if let Some((theme, ground)) = disclosure
                    .ivars()
                    .owner
                    .call(|model| (model.theme.get(), model.ground.get()))
                {
                    let style = row.style.get_or_insert_with(style::Style::default);
                    style.radius = Some(theme.metrics.radius.row);
                    let fill =
                        parts::band_fill(shown.look.kind, shown.look.current, self.is_hovered());
                    if shows_edit(&shown) {
                        style.fill = style::rgba(&layer::ns_color(ground.fill(&theme.colors)));
                        style.line_color =
                            style::rgba(&layer::ns_color(theme.mode_color(KeyMode::Input)));
                        style.line_width = Some(theme.metrics.line);
                    } else {
                        if let Some(fill) = fill {
                            style.fill = style::rgba(&layer::ns_color(band_color(&theme, fill)));
                        }
                        // Линию курсора рисует вид строки при клавиатурном фокусе панели.
                        if row.facts.selected == Some(true) && shown.keyboard {
                            style.line_color =
                                style::rgba(&layer::ns_color(theme.colors.accent_nav_line));
                            style.line_width = Some(theme.metrics.line);
                            style.line_sides = style::Side::ALL.to_vec();
                        }
                    }
                }
                row.ck = key.map(str::to_owned);
                let id = row.id.clone();
                nodes.push(row);
                id
            }
            TreeRowKind::Section | TreeRowKind::Query => {
                let query = shown.look.kind == TreeRowKind::Query;
                let id = format!("{}.band", row.id);
                let bounds = self.bounds();
                let band = NSRect::new(
                    NSPoint::new(
                        bounds.origin.x + plan.band.x,
                        bounds.origin.y + plan.band.y_from_bottom(bounds.size.height),
                    ),
                    NSSize::new(plan.band.width, plan.band.height),
                );
                let part = objc2_foundation::NSIntersectionRect(band, self.visibleRect());
                let class = if query { "TreeQuery" } else { "TreeSection" };
                let mut node = inspect::node(&id, class, Some(tree), self, None, None);
                if query
                    && let Some(theme) = disclosure.ivars().owner.call(|model| model.theme.get())
                {
                    // Заливку и скругление плашки рисует вид строки, как у обычной строки.
                    let style = node.style.get_or_insert_with(style::Style::default);
                    style.radius = Some(theme.metrics.radius.row);
                    let fill = parts::band_fill(shown.look.kind, false, self.is_hovered());
                    if let Some(fill) = fill {
                        style.fill = style::rgba(&layer::ns_color(band_color(&theme, fill)));
                    }
                }
                node.facts.frame = inspect::frame_of(self.convertRect_toView(part, None));
                node.facts.visible &= row_shown && part.size.width > 0.0 && part.size.height > 0.0;
                node.facts.role = None;
                node.facts.label = None;
                node.ck = key.filter(|_| node.facts.visible).map(str::to_owned);
                nodes.push(row);
                nodes.push(node);
                id
            }
        };
        let ink = disclosure
            .ivars()
            .ink
            .get()
            .and_then(|ink| style::rgba(&layer::ns_color(ink)));
        let buttons = ivars.buttons.borrow();
        for part in parts::row_parts(&shown.look, &plan, disclosure.ivars().expanded.get()) {
            if part == TreePart::Input {
                // Узел поля имени — узел самого поля: состояние, ввод и текст читаются у него.
                let id = format!("{holder}{}", part.id_suffix());
                for mut node in field
                    .map(|field| field.inspect(&id, Some(&holder)))
                    .unwrap_or_default()
                {
                    node.facts.visible &= row_shown;
                    node.ck = key
                        .map(|key| format!("{key}{}", part.key_suffix()))
                        .filter(|_| node.facts.visible);
                    nodes.push(node);
                }
                continue;
            }
            let view: &NSView = match &part {
                TreePart::Chevron { .. } => disclosure,
                TreePart::Icon { .. } => &ivars.icon,
                TreePart::Title => &ivars.label,
                TreePart::Detail => &ivars.sub,
                TreePart::Mark => &ivars.trail,
                TreePart::Label | TreePart::Input => &ivars.label,
                TreePart::Action { index, .. } => match buttons.get(*index) {
                    Some(button) => button,
                    None => continue,
                },
                TreePart::Clear { .. } => match buttons.first() {
                    Some(button) => button,
                    None => continue,
                },
            };
            let id = format!("{holder}{}", part.id_suffix());
            let part_key = key.map(|key| format!("{key}{}", part.key_suffix()));
            let enabled = match &part {
                TreePart::Action { index, .. } => {
                    buttons.get(*index).map(|button| button.isEnabled())
                }
                _ => None,
            };
            let mut node = inspect::node(&id, part.class(), Some(&holder), view, enabled, None);
            node.facts.visible &= seen(view);
            node.ck = part_key.clone().filter(|_| node.facts.visible);
            match &part {
                TreePart::Chevron { icon } => {
                    // Значок стоит по центру поля треугольника: кадр узла — место значка.
                    let bounds = view.bounds();
                    let slot =
                        row_layout::chevron_slot(Size::new(bounds.size.width, bounds.size.height));
                    let rect = NSRect::new(
                        NSPoint::new(
                            bounds.origin.x + slot.x,
                            bounds.origin.y + slot.y_from_bottom(bounds.size.height),
                        ),
                        NSSize::new(slot.width, slot.height),
                    );
                    node.facts.frame = inspect::frame_of(view.convertRect_toView(rect, None));
                    nodes.push(node.with_icon(icon, row_layout::NAV_CHEVRON_ICON, ink));
                }
                TreePart::Icon { name } => {
                    let side = match shown.look.kind {
                        TreeRowKind::Query => row_layout::QUERY_ICON,
                        TreeRowKind::Item | TreeRowKind::Section | TreeRowKind::Note => {
                            row_layout::NAV_ICON
                        }
                    };
                    nodes.push(node.with_icon(name, side, ink));
                }
                TreePart::Mark => {
                    // Группа отметок внимания — точка и знак: кадр узла — место группы.
                    if let (Some(_), Some(trail)) = (
                        shown_flags(&shown).filter(|_| shown.look.trail.is_none()),
                        plan.trail,
                    ) {
                        let bounds = self.bounds();
                        let rect = NSRect::new(
                            NSPoint::new(
                                bounds.origin.x + trail.x,
                                bounds.origin.y + trail.y_from_bottom(bounds.size.height),
                            ),
                            NSSize::new(trail.width, trail.height),
                        );
                        node.facts.frame = inspect::frame_of(self.convertRect_toView(rect, None));
                        node.facts.visible = row_shown;
                        node.ck = part_key.filter(|_| node.facts.visible);
                    } else if let Some(field) = view.downcast_ref::<NSTextField>() {
                        node = typeset_part(node, field);
                    }
                    nodes.push(node);
                }
                TreePart::Title | TreePart::Detail | TreePart::Label | TreePart::Input => {
                    if let Some(field) = view.downcast_ref::<NSTextField>() {
                        node = typeset_part(node, field);
                    }
                    if part == TreePart::Title && shown.look.kind == TreeRowKind::Section {
                        // Название раздела набрано прописными, имя узла — название как есть.
                        node.facts.label = Some(ivars.title.borrow().clone());
                    }
                    nodes.push(node);
                }
                TreePart::Clear { icon } => {
                    // Знак сброса — значок кнопки: узел несёт кадр и цвет картинки.
                    let image = buttons
                        .first()
                        .and_then(|button| inspect::button_image(&id, &holder, button, icon));
                    if let Some(mut image) = image {
                        image.class = part.class();
                        image.facts.visible &= node.facts.visible;
                        image.ck = part_key.filter(|_| image.facts.visible);
                        nodes.push(image);
                    }
                }
                TreePart::Action { index, icon, .. } => {
                    let shown = node.facts.visible;
                    nodes.push(node);
                    let image = buttons.get(*index).and_then(|button| {
                        inspect::button_image(
                            &format!("{id}{}", parts::ACTION_ICON),
                            &id,
                            button,
                            icon,
                        )
                    });
                    if let Some(mut image) = image {
                        image.facts.visible &= shown;
                        image.ck = part_key
                            .map(|key| format!("{key}{}", parts::ACTION_ICON))
                            .filter(|_| image.facts.visible);
                        nodes.push(image);
                    }
                }
            }
        }
        nodes
    }

    /// Строка ячейки под указателем: признак держит вид строки стиля `Nav`.
    fn is_hovered(&self) -> bool {
        // SAFETY: надвид ячейки — живой вид строки дерева.
        unsafe { self.superview() }
            .and_then(|row| row.downcast::<TreeRow>().ok())
            .is_some_and(|row| row.ivars().hover.get())
    }

    fn paint(&self, theme: &AppTheme) {
        let ivars = self.ivars();
        let shown = ivars.shown.borrow();
        let hover = self.is_hovered();
        let sizes = theme.metrics.font;
        // SAFETY: веса шрифта — неизменяемые константы AppKit.
        let (regular, medium, semibold) = unsafe {
            (
                NSFontWeightRegular,
                NSFontWeightMedium,
                NSFontWeightSemibold,
            )
        };
        let font = |size: f64, weight: f64| NSFont::systemFontOfSize_weight(size, weight);
        let colors = theme.colors;
        if shown.style == TreeStyle::Nav {
            // Текст без выбора переносится по ширине строки, остальные строки — в одну строку.
            ivars.label.setLineBreakMode(match shown.look.kind {
                TreeRowKind::Note => NSLineBreakMode::ByWordWrapping,
                TreeRowKind::Item | TreeRowKind::Section | TreeRowKind::Query => {
                    NSLineBreakMode::ByTruncatingTail
                }
            });
        }
        match (shown.style, shown.look.kind) {
            (TreeStyle::Plain, _) => {
                ivars
                    .label
                    .setTextColor(Some(&layer::ns_color(colors.text)));
                ivars.label.setFont(Some(&font(sizes.body, regular)));
            }
            (TreeStyle::Nav, TreeRowKind::Item) => {
                // `.tree:hover` и `.tree.sel` прототипа: текст цветом `text`, средний вес — только
                // у записи маршрута.
                let (ink, weight) = match (shown.look.current, hover) {
                    (true, _) => (colors.text, medium),
                    (false, true) => (colors.text, regular),
                    (false, false) => (colors.text_2, regular),
                };
                ivars.label.setTextColor(Some(&layer::ns_color(ink)));
                ivars.label.setFont(Some(&font(sizes.body, weight)));
                ivars.disclosure.ivars().ink.set(Some(ink));
                if let Some(name) = &shown.look.icon {
                    let image = icon::colored(
                        name,
                        row_layout::NAV_ICON,
                        ink,
                        ink,
                        &NSString::from_str(""),
                    );
                    ivars.icon.setImage(Some(&image));
                }
            }
            (TreeStyle::Nav, TreeRowKind::Section) => {
                let face = font(sizes.caption, semibold);
                let ink = layer::ns_color(colors.text_3);
                let title = ivars.title.borrow().to_uppercase();
                // Шрифт и цвет поля — те же, что у строки с интервалом: чтение берёт их у поля.
                ivars.label.setFont(Some(&face));
                ivars.label.setTextColor(Some(&ink));
                ivars.label.setAttributedStringValue(&style::spaced_text(
                    &title,
                    &face,
                    &ink,
                    SECTION_KERN * sizes.caption,
                ));
            }
            (TreeStyle::Nav, TreeRowKind::Note) => {
                // `.nav-none`: строки высотой `--lh-sm`, а не естественной высоты шрифта.
                let face = font(sizes.small, regular);
                let ink = layer::ns_color(colors.text_3);
                ivars.label.setTextColor(Some(&ink));
                ivars.label.setFont(Some(&face));
                ivars.label.setAttributedStringValue(&lined_text(
                    &ivars.title.borrow(),
                    &face,
                    &ink,
                    theme.metrics.line_height.small,
                    NSTextAlignment::Natural,
                ));
            }
            (TreeStyle::Nav, TreeRowKind::Query) => {
                // `.nav-filter`: текст и оба значка цветом `text_2`, кегль `small`.
                let ink = colors.text_2;
                ivars.label.setTextColor(Some(&layer::ns_color(ink)));
                ivars.label.setFont(Some(&font(sizes.small, regular)));
                ivars.disclosure.ivars().ink.set(Some(ink));
                let image = icon::colored(
                    row_layout::QUERY_ICON_NAME,
                    row_layout::QUERY_ICON,
                    ink,
                    ink,
                    &NSString::from_str(""),
                );
                ivars.icon.setImage(Some(&image));
            }
        }
        if shown.style == TreeStyle::Nav {
            ivars
                .sub
                .setStringValue(&NSString::from_str(shown.look.sub.as_deref().unwrap_or("")));
            ivars
                .sub
                .setTextColor(Some(&layer::ns_color(colors.text_2)));
            ivars.sub.setFont(Some(&font(sizes.caption, medium)));
            // Отметки внимания `.flags`: знак отказа — вес 600 цветом ошибки, точка — цветом
            // ожидания. Текстовая отметка их заменяет.
            let flags = shown_flags(&shown).filter(|_| shown.look.trail.is_none());
            let failed = flags.is_some_and(|flags| flags.contains(&TreeFlag::Failed));
            let (mark, ink, weight) = if failed {
                (FAILED_MARK, colors.status_error, semibold)
            } else {
                (
                    shown.look.trail.as_deref().unwrap_or(""),
                    colors.text_3,
                    regular,
                )
            };
            ivars.trail.setStringValue(&NSString::from_str(mark));
            ivars.trail.setTextColor(Some(&layer::ns_color(ink)));
            ivars.trail.setFont(Some(&font(sizes.meta, weight)));
            if let Some(dot) = ivars.dot.layer() {
                layer::without_actions(|| {
                    layer::set_fill(&dot, colors.status_warn);
                    layer::set_radius(&dot, row_layout::FLAG_DOT / 2.0);
                });
            }
            // Действия строки — `.tree-more`, действия раздела — `.btn.flat.only`: под указателем
            // они красятся сами. Сброс фильтра — часть чипа `.nav-filter`, его наведение — у строки.
            for button in ivars.buttons.borrow().iter() {
                match shown.look.kind {
                    TreeRowKind::Query => {
                        button.setContentTintColor(Some(&layer::ns_color(colors.text_2)));
                    }
                    TreeRowKind::Item | TreeRowKind::Note => button.track(
                        pointer::tree_more(&colors, colors.text_3),
                        pointer::TREE_BUTTON_RADIUS,
                    ),
                    TreeRowKind::Section => button.track(
                        pointer::flat_only(&colors, colors.text_3),
                        theme.metrics.radius.control,
                    ),
                }
            }
        }
        let titled = ivars.titled.borrow();
        if !titled.is_empty() {
            // Малая кнопка берёт `--surface` своего основания: в плитке это цвет панели.
            let ground = ivars
                .disclosure
                .ivars()
                .owner
                .call(|model| model.ground.get())
                .unwrap_or_default();
            for button in titled.iter() {
                button.paint(theme, ground.fill(&colors));
            }
        }
        ivars.disclosure.setNeedsDisplay(true);
    }
}

/// Что показывает кнопка с подписью строки `Note`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct NoteSpec {
    title: String,
    key: Option<String>,
    link: bool,
    tip: String,
}

/// Кнопка с подписью строки `Note` стиля `Nav`: малая кнопка `.btn.small` с плашкой клавиши за
/// подписью или ссылка `.lnk` (`--text-2`, вес 500, без заливки в покое).
struct NoteButton {
    button: Retained<PushButton>,
    keys: Vec<KeyMark>,
    spec: NoteSpec,
}

impl NoteButton {
    fn new(mtm: MainThreadMarker, spec: NoteSpec) -> NoteButton {
        let button = PushButton::with_focus(mtm, &spec.title, false);
        let help = spec.key.clone().unwrap_or_else(|| spec.tip.clone());
        button.set_hint(&spec.tip, &help);
        let keys: Vec<KeyMark> = spec
            .key
            .iter()
            .map(|key| KeyMark::new(mtm, key, ButtonKind::Plain))
            .collect();
        for key in &keys {
            button.addSubview(key.view());
        }
        NoteButton { button, keys, spec }
    }

    /// Ширина по набору подписи: у ссылки — с полями, у кнопки — с полями, линиями и клавишей.
    fn width(&self) -> f64 {
        let title = self.button.title_size().width;
        if self.spec.link {
            title + 2.0 * row_layout::NOTE_LINK_PAD.0
        } else {
            small_width(ButtonKind::Plain, title, &self.keys)
        }
    }

    /// Подпись и клавиша внутри поставленной кнопки.
    fn place(&self) {
        let title = self.button.title_size();
        if self.spec.link {
            let size = self.button.bounds().size;
            let pad = row_layout::NOTE_LINK_PAD.0;
            let typeset = Frame::new(
                pad,
                (size.height - title.height) / 2.0,
                title.width.min((size.width - 2.0 * pad).max(0.0)),
                title.height,
            );
            self.button
                .label()
                .setFrame(style::label_field_rect(&self.button, typeset));
        } else {
            place_small(&self.button, ButtonKind::Plain, title, &self.keys);
        }
    }

    /// Краска по теме: кнопка — `.btn` на поверхности `surface`, ссылка — `.lnk` с радиусом 4.
    fn paint(&self, theme: &AppTheme, surface: Srgb8) {
        let colors = &theme.colors;
        let paint = if self.spec.link {
            ButtonPaint {
                fill: None,
                line: None,
                text: colors.text_2,
                medium: true,
                alpha: 1.0,
            }
        } else {
            button_paint(ButtonKind::Plain, ButtonPress::Rest, true, surface, colors)
        };
        self.button.apply_sized(&paint, theme, ButtonSize::Small);
        if self.spec.link {
            if let Some(fill) = self.button.layer() {
                layer::without_actions(|| layer::set_radius(&fill, NOTE_LINK_RADIUS));
            }
            // `.lnk:hover`: под указателем `hover` и `text`.
            self.button.track_tones(pointer::lnk(colors));
        } else {
            // `.btn.small:hover`, `.btn:active` — краской обычной кнопки.
            self.button
                .track_pointer_sized(ButtonKind::Plain, ButtonSize::Small, surface, theme);
        }
        for key in &self.keys {
            key.apply_theme(
                colors,
                paint.text,
                theme.metrics.font.small,
                theme.metrics.line_height.body,
            );
        }
    }

    /// Узлы кнопки `id` под строкой `parent`: кнопка, место набора подписи и клавиши. `shown` —
    /// видна ли строка, `ck` — ключ сверки кнопки: подпись получает `.label`, клавиша — `.key`.
    fn nodes(&self, id: &str, parent: &str, shown: bool, ck: Option<&str>) -> Vec<InspectNode> {
        if self.button.isHidden() {
            return Vec::new();
        }
        let class = if self.spec.link {
            "NoteLink"
        } else {
            "NoteButton"
        };
        let mut button = inspect::node(
            id,
            class,
            Some(parent),
            &self.button,
            Some(self.button.isEnabled()),
            None,
        );
        button.facts.visible &= shown;
        let keyed = |node: &InspectNode, suffix: &str| {
            ck.filter(|_| node.facts.visible)
                .map(|ck| format!("{ck}{suffix}"))
        };
        button.ck = keyed(&button, "");
        let mut label =
            inspect::typeset_node(&format!("{id}.label"), "Label", id, self.button.label());
        label.facts.visible &= shown;
        label.ck = keyed(&label, ".label");
        let mut nodes = vec![button, label];
        // Клавиша кнопки одна: `K.btn` прототипа ключует её `.key` без номера.
        let single = self.keys.len() == 1;
        for (place, key) in self.keys.iter().enumerate() {
            let mut node = key.node(&format!("{id}.key.{}", place + 1), id);
            node.facts.visible &= shown;
            node.ck = keyed(&node, ".key").filter(|_| single);
            nodes.push(node);
        }
        nodes
    }
}

/// Радиус ссылки (`.lnk { border-radius: 4px }`).
const NOTE_LINK_RADIUS: f64 = 4.0;

struct DisclosureIvars {
    _live: Live,
    owner: Callback<TreeModel>,
    /// Узел строки, которую показывает ячейка.
    id: RefCell<String>,
    expandable: Cell<bool>,
    expanded: Cell<bool>,
    /// Цвет значка треугольника стиля `Nav` — цвет текста строки (`currentColor` прототипа). Без
    /// него рисуется прежний треугольник стиля `Plain`.
    ink: Cell<Option<Srgb8>>,
    /// Указатель над шевроном стиля `Nav` (`.tree-chev:hover`).
    pointer: Pointer,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioTreeDisclosure"]
    #[ivars = DisclosureIvars]
    struct TreeDisclosure;

    impl TreeDisclosure {
        // SAFETY: селектор и аргумент — как у `drawRect:` NSView. Треугольник вправо у свёрнутого
        // узла и вниз у раскрытого, цвет — токен `text_3`. В стиле `Nav` — значок набора
        // прототипа цветом текста строки.
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let ivars = self.ivars();
            if !ivars.expandable.get() {
                return;
            }
            let bounds = self.bounds();
            if let Some(ink) = ivars.ink.get() {
                if let Some(fill) = ivars.pointer.tone(true).and_then(|tone| tone.fill) {
                    layer::ns_color(fill).setFill();
                    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                        bounds,
                        pointer::TREE_BUTTON_RADIUS,
                        pointer::TREE_BUTTON_RADIUS,
                    )
                    .fill();
                }
                let slot = row_layout::chevron_slot(Size::new(
                    bounds.size.width,
                    bounds.size.height,
                ));
                let image = icon::colored(
                    row_layout::chevron_icon(ivars.expanded.get()),
                    row_layout::NAV_CHEVRON_ICON,
                    ink,
                    ink,
                    &NSString::from_str(""),
                );
                image.drawInRect(NSRect::new(
                    NSPoint::new(
                        bounds.origin.x + slot.x,
                        bounds.origin.y + slot.y_from_bottom(bounds.size.height),
                    ),
                    NSSize::new(slot.width, slot.height),
                ));
                return;
            }
            let Some(theme) = ivars.owner.call(|model| model.theme.get()) else {
                return;
            };
            let (cx, cy) = (
                bounds.origin.x + bounds.size.width / 2.0,
                bounds.origin.y + bounds.size.height / 2.0,
            );
            let half = TRIANGLE / 2.0;
            let path = NSBezierPath::bezierPath();
            if ivars.expanded.get() {
                path.moveToPoint(NSPoint::new(cx - half, cy + half / 2.0));
                path.lineToPoint(NSPoint::new(cx + half, cy + half / 2.0));
                path.lineToPoint(NSPoint::new(cx, cy - half));
            } else {
                path.moveToPoint(NSPoint::new(cx - half / 2.0, cy - half));
                path.lineToPoint(NSPoint::new(cx - half / 2.0, cy + half));
                path.lineToPoint(NSPoint::new(cx + half, cy));
            }
            path.closePath();
            layer::ns_color(theme.colors.text_3).setFill();
            path.fill();
        }

        // SAFETY: селектор и аргумент — как у `mouseEntered:` NSResponder.
        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.set_pointer(ButtonPress::Hover);
        }

        // SAFETY: селектор и аргумент — как у `mouseExited:` NSResponder.
        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.set_pointer(ButtonPress::Rest);
        }

        // SAFETY: селектор и аргумент — как у `mouseDown:` NSResponder. Щелчок по треугольнику
        // отдаёт `toggle` и строку не выбирает.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            let ivars = self.ivars();
            if !ivars.expandable.get() {
                return;
            }
            let intent = TreeListIntent::Toggle {
                id: ivars.id.borrow().clone(),
                expand: !ivars.expanded.get(),
            };
            ivars.owner.call(|model| {
                model.leave_edit();
                (model.on_intent)(intent);
            });
        }
    }
);

impl TreeDisclosure {
    fn new(mtm: MainThreadMarker, owner: Callback<TreeModel>) -> Retained<TreeDisclosure> {
        let this = TreeDisclosure::alloc(mtm).set_ivars(DisclosureIvars {
            _live: TREE_DISCLOSURE.live(),
            owner,
            id: RefCell::new(String::new()),
            expandable: Cell::new(false),
            expanded: Cell::new(false),
            ink: Cell::new(None),
            pointer: Pointer::default(),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }

    /// Шеврон стиля `Nav` следит за указателем: под ним поле шеврона заливается
    /// (`.tree-chev:hover`). Положение берётся по текущему указателю — ячейку могли взять из
    /// очереди переиспользования.
    fn track(&self, colors: &Colors) {
        self.ivars()
            .pointer
            .track(self, pointer::tree_chev(colors), true);
        self.setNeedsDisplay(true);
    }

    fn set_pointer(&self, press: ButtonPress) {
        if self.ivars().pointer.set(press, true).is_some() {
            self.setNeedsDisplay(true);
        }
    }
}
