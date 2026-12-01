//! Детали записи — тело `detail` каталога прототипа (`projects.js:96`) в прокрутке: поле `.pad` 12
//! со списком пар `K.kv` (`.kv`, `app.css:300`: первая колонка по самому широкому названию,
//! промежуток колонок 12, строк 3, кегль `t-sm` на строке 18, название `text-3`, значение с
//! многоточием) и ряд малых кнопок `.cat-actions` (`app.css:603`: поля `0 12px 12px`, промежуток 6,
//! перенос на следующую строку). Чистая часть — раскладка [`fact_sheet_layout`], вид —
//! [`FactSheet`].

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSControl, NSFont, NSFontWeightRegular, NSResponder,
    NSScrollView, NSScrollerStyle, NSTextField, NSView,
};
use objc2_foundation::{NSAlignmentOptions, NSObject, NSPoint, NSRect, NSSize, NSString};
use shellio_theme::{AppTheme, Srgb8};

use crate::app::App;
use crate::button::{ButtonSize, PushButton};
use crate::chrome_bar::Frame;
use crate::counters::{Live, counter};
use crate::crumb_bar::{BarButton, dress_small, paint_small, place_small, small_width};
use crate::font;
use crate::inspect::{self, InspectNode};
use crate::key_badge::KeyMark;
use crate::layer::{self, without_actions};
use crate::own::{Callback, ComponentId, View};
use crate::panel_stub::label;
use crate::piece::ns_rect;
use crate::style;

counter!(FACT_SHEET_OWNER, Owner, "FactSheet");
counter!(FACT_SHEET_VIEW, Class, "ShellioFactSheet");
counter!(FACT_SHEET_DOC, Class, "ShellioFactSheetDoc");

/// Поле `.pad` и поля ряда кнопок слева, справа и снизу.
pub const FACT_PAD: f64 = 12.0;
/// Промежуток колонок пар (`gap: 3px 12px`).
const KEY_GAP: f64 = 12.0;
/// Промежуток строк пар.
const FACT_ROW_GAP: f64 = 3.0;
/// Промежуток кнопок ряда по обеим осям (`.cat-actions { gap: 6px }`).
const ACTION_GAP: f64 = 6.0;

/// Пара «название — значение».
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    pub key: String,
    pub value: String,
    /// Значение моноширинным (`.mono`): путь.
    pub mono: bool,
}

/// Что показывают детали.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FactSheetState {
    /// AX-имя деталей.
    pub label: String,
    pub facts: Vec<Fact>,
    /// Малые кнопки ряда по порядку.
    pub actions: Vec<BarButton>,
}

/// Намерение деталей. Вызывается на главном потоке изнутри AppKit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FactSheetIntent {
    /// Кнопка ряда с id `id`.
    Press { id: String },
}

/// Кадры частей деталей в точках документа с началом сверху слева.
#[derive(Debug, Clone, PartialEq)]
pub struct FactSheetFrames {
    /// Список пар `dl.kv`.
    pub list: Frame,
    /// Ячейки названий и значений по строкам.
    pub keys: Vec<Frame>,
    pub values: Vec<Frame>,
    pub actions: Vec<Frame>,
    /// Высота содержимого с полями.
    pub height: f64,
}

/// Раскладка деталей шириной `width` при строке `line`: `keys` — ширины набора названий, `buttons`
/// — ширины кнопок ряда. Кнопка, которой не хватает места в строке, начинает следующую; кнопка шире
/// всего ряда стоит в своей строке и выходит за поле, как `flex: none` прототипа.
#[must_use]
pub fn fact_sheet_layout(width: f64, line: f64, keys: &[f64], buttons: &[f64]) -> FactSheetFrames {
    let width = width.max(0.0);
    let rows = keys.len();
    let list_height = if rows == 0 {
        0.0
    } else {
        rows as f64 * line + (rows - 1) as f64 * FACT_ROW_GAP
    };
    let list = Frame::new(
        FACT_PAD,
        FACT_PAD,
        (width - 2.0 * FACT_PAD).max(0.0),
        list_height,
    );
    let key_width = keys.iter().copied().fold(0.0, f64::max);
    let value_x = FACT_PAD + key_width + KEY_GAP;
    let value_width = (width - FACT_PAD - value_x).max(0.0);
    let top = |row: usize| FACT_PAD + row as f64 * (line + FACT_ROW_GAP);
    let key_frames = (0..rows)
        .map(|row| Frame::new(FACT_PAD, top(row), key_width, line))
        .collect();
    let value_frames = (0..rows)
        .map(|row| Frame::new(value_x, top(row), value_width, line))
        .collect();
    let first = list.y + list.height + FACT_PAD;
    let height = ButtonSize::Small.height();
    let right = width - FACT_PAD;
    let (mut x, mut y) = (FACT_PAD, first);
    let actions: Vec<Frame> = buttons
        .iter()
        .map(|button| {
            if x > FACT_PAD && x + button > right {
                x = FACT_PAD;
                y += height + ACTION_GAP;
            }
            let frame = Frame::new(x, y, *button, height);
            x += button + ACTION_GAP;
            frame
        })
        .collect();
    let bottom = actions.last().map_or(first, |frame| frame.y + frame.height);
    FactSheetFrames {
        list,
        keys: key_frames,
        values: value_frames,
        actions,
        height: bottom + FACT_PAD,
    }
}

struct FactSheetModel {
    id: ComponentId,
    theme: Cell<AppTheme>,
    state: RefCell<FactSheetState>,
    on_intent: Box<dyn Fn(FactSheetIntent)>,
}

/// Детали на главном потоке. Владелец держит одни и переиспользует их; части собираются заново при
/// смене состава. Освобождение убирает их из иерархии.
pub struct FactSheet {
    view: View<FactSheetView, FactSheetModel>,
}

impl FactSheet {
    /// Пустые детали; `on_intent` получает нажатия на главном потоке изнутри AppKit и не должен
    /// синхронно менять детали.
    pub fn new(
        app: &App,
        theme: &AppTheme,
        on_intent: impl Fn(FactSheetIntent) + 'static,
    ) -> FactSheet {
        let mtm = app.mtm();
        let model = FactSheetModel {
            id: ComponentId::next(),
            theme: Cell::new(*theme),
            state: RefCell::new(FactSheetState::default()),
            on_intent: Box::new(on_intent),
        };
        let view = View::new(&FACT_SHEET_OWNER, model, "FactSheet.view", |owner| {
            FactSheetView::new(mtm, owner)
        });
        let sheet = FactSheet { view };
        sheet.show_state();
        sheet
    }

    pub fn id(&self) -> ComponentId {
        self.view.rust().id
    }

    pub fn state(&self) -> FactSheetState {
        self.view.rust().state.borrow().clone()
    }

    pub fn set_state(&self, state: FactSheetState) {
        let model = self.view.rust();
        if *model.state.borrow() == state {
            return;
        }
        model.state.replace(state);
        self.show_state();
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        let model = self.view.rust();
        if model.theme.get() != *theme {
            model.theme.set(*theme);
            self.apply_theme();
        }
    }

    /// Прячет или показывает детали без неявных анимаций.
    pub fn set_hidden(&self, hidden: bool) {
        let view = self.view.view();
        if view.isHidden() != hidden {
            without_actions(|| view.setHidden(hidden));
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

    /// Узлы `ui.inspect`, как [`FactSheet::inspect_keyed`] без ключей сверки.
    pub fn inspect(&self, id: &str, parent: Option<&str>) -> Vec<InspectNode> {
        self.inspect_keyed(id, parent, None)
    }

    /// Узлы `ui.inspect`: детали `<id>`, список пар `<id>.fact` с ячейками `<id>.fact.<n>.key` и
    /// `.value` (кадр — ячейка сетки, а не набор), кнопки `<id>.action.<id кнопки>` с подписью
    /// `.label` и плашками клавиш `.key.<k>`. С ключом `ck` части получают ключи сверки `K.kv` и
    /// `K.btn` прототипа: `<ck>.fact`, `<ck>.fact.<n>.key|value`, `<ck>.action.<n>` с `.label` и
    /// `.key` (одна плашка). Сам узел деталей ключа не несёт: прокрутка `K.scroll` прототипа без
    /// ключа, родитель частей в сверке — тело.
    pub fn inspect_keyed(
        &self,
        id: &str,
        parent: Option<&str>,
        ck: Option<&str>,
    ) -> Vec<InspectNode> {
        let view = self.view.view();
        let doc = view.doc();
        let parts = doc.ivars();
        let state = self.view.rust().state.borrow();
        let keyed = |node: InspectNode, part: Option<&str>| match (ck, part) {
            (Some(ck), Some(part)) => node.with_ck(format!("{ck}.{part}")),
            _ => node,
        };
        let mut root = inspect::node(id, "FactSheet", parent, view, None, None);
        root.facts.label = Some(state.label.clone());
        let mut nodes = vec![root];
        let frames = parts.frames.borrow();
        let Some(frames) = frames.as_ref() else {
            return nodes;
        };
        let window = |frame: Frame| inspect::frame_of(doc.convertRect_toView(ns_rect(frame), None));
        if !state.facts.is_empty() {
            let list_id = format!("{id}.fact");
            nodes.push(keyed(
                inspect::rect_node(
                    &list_id,
                    "FactList",
                    id,
                    inspect::object_id(doc),
                    window(frames.list),
                ),
                Some("fact"),
            ));
            let fields = parts.facts.borrow();
            for (index, ((key, value), (key_frame, value_frame))) in fields
                .iter()
                .zip(frames.keys.iter().zip(&frames.values))
                .enumerate()
            {
                let n = index + 1;
                for (part, field, frame) in [("key", key, key_frame), ("value", value, value_frame)]
                {
                    let mut node = inspect::typeset_node(
                        &format!("{list_id}.{n}.{part}"),
                        "Label",
                        &list_id,
                        field,
                    );
                    node.facts.frame = window(*frame);
                    nodes.push(keyed(node, Some(&format!("fact.{n}.{part}"))));
                }
            }
        }
        let buttons = parts.buttons.borrow();
        for (index, (spec, (button, keys))) in state.actions.iter().zip(buttons.iter()).enumerate()
        {
            let n = index + 1;
            let node_id = format!("{id}.action.{}", spec.id);
            let key = format!("action.{n}");
            nodes.push(keyed(
                inspect::node(
                    &node_id,
                    "BarButton",
                    Some(id),
                    button,
                    Some(button.isEnabled()),
                    None,
                ),
                Some(&key),
            ));
            nodes.push(keyed(
                inspect::typeset_node(
                    &format!("{node_id}.label"),
                    "Label",
                    &node_id,
                    button.label(),
                ),
                Some(&format!("{key}.label")),
            ));
            for (place, mark) in keys.iter().enumerate() {
                let node = mark.node(&format!("{node_id}.key.{}", place + 1), &node_id);
                nodes.push(if keys.len() == 1 {
                    keyed(node, Some(&format!("{key}.key")))
                } else {
                    node
                });
            }
        }
        nodes
    }

    /// Части по составу собираются заново: он меняется со строкой под курсором.
    fn show_state(&self) {
        let view = self.view.view();
        let doc = view.doc();
        let mtm = doc.mtm();
        let parts = doc.ivars();
        let state = self.view.rust().state.borrow();
        view.setAccessibilityLabel(Some(&NSString::from_str(&state.label)));
        let mut facts = parts.facts.borrow_mut();
        for (key, value) in facts.drain(..) {
            key.removeFromSuperview();
            value.removeFromSuperview();
        }
        for fact in &state.facts {
            let key = label(mtm);
            let value = label(mtm);
            key.setStringValue(&NSString::from_str(&fact.key));
            value.setStringValue(&NSString::from_str(&fact.value));
            doc.addSubview(&key);
            doc.addSubview(&value);
            facts.push((key, value));
        }
        let mut buttons = parts.buttons.borrow_mut();
        for (button, _) in buttons.drain(..) {
            button.removeFromSuperview();
        }
        for (tag, spec) in state.actions.iter().enumerate() {
            let button = PushButton::with_focus(mtm, &spec.title, false);
            // SAFETY: цель — документ деталей, кнопка — его подвид и живёт не дольше него;
            // селектор объявлен у класса документа с сигнатурой действия контрола.
            unsafe {
                let control: &NSControl = &button;
                control.setTarget(Some(doc));
                control.setAction(Some(sel!(factAction:)));
            }
            button.setTag(isize::try_from(tag).unwrap_or(isize::MAX));
            let keys = dress_small(&button, spec);
            doc.addSubview(&button);
            buttons.push((button, keys));
        }
        drop((facts, buttons, state));
        self.apply_theme();
    }

    /// Шрифты и цвета по теме; затем части встают на место.
    fn apply_theme(&self) {
        let model = self.view.rust();
        let theme = model.theme.get();
        let state = model.state.borrow();
        let parts = self.view.view().doc().ivars();
        let size = theme.metrics.font.small;
        // SAFETY: вес шрифта — неизменяемая константа AppKit.
        let regular = NSFont::systemFontOfSize_weight(size, unsafe { NSFontWeightRegular });
        let mono = font::mono(size);
        for (fact, (key, value)) in state.facts.iter().zip(parts.facts.borrow().iter()) {
            set_text(key, &regular, theme.colors.text_3);
            set_text(
                value,
                if fact.mono { &mono } else { &regular },
                theme.colors.text,
            );
        }
        for (spec, (button, keys)) in state.actions.iter().zip(parts.buttons.borrow().iter()) {
            paint_small(button, spec.kind, keys, &theme);
        }
        drop(state);
        self.view.view().place();
    }
}

/// Шрифт и цвет подписи. Строка простая, а не атрибутная: атрибутная без стиля абзаца обрывалась
/// бы на слове вместо многоточия.
fn set_text(field: &NSTextField, font: &NSFont, color: Srgb8) {
    field.setFont(Some(font));
    field.setTextColor(Some(&layer::ns_color(color)));
}

/// Ширина набора подписи.
fn typeset(field: &NSTextField) -> f64 {
    field.font().map_or(0.0, |font| {
        style::typeset_width(&field.stringValue().to_string(), &font)
    })
}

struct DocIvars {
    _live: Live,
    owner: Callback<FactSheetModel>,
    /// Поля названия и значения по строкам.
    facts: RefCell<Vec<(Retained<NSTextField>, Retained<NSTextField>)>>,
    buttons: RefCell<Vec<(Retained<PushButton>, Vec<KeyMark>)>>,
    /// Кадры последней раскладки.
    frames: RefCell<Option<FactSheetFrames>>,
    height: Cell<f64>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioFactSheetDoc"]
    #[ivars = DocIvars]
    struct FactSheetDoc;

    impl FactSheetDoc {
        // SAFETY: селектор и результат — как у `isFlipped` NSView.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // SAFETY: действие AppKit: один аргумент-отправитель, результата нет. Отправитель — кнопка
        // ряда, метка — её номер по порядку.
        #[unsafe(method(factAction:))]
        fn fact_action(&self, sender: Option<&AnyObject>) {
            let Some(control) = sender.and_then(|sender| sender.downcast_ref::<NSControl>()) else {
                return;
            };
            let Ok(index) = usize::try_from(control.tag()) else {
                return;
            };
            self.ivars().owner.call(|model| {
                let id = model
                    .state
                    .borrow()
                    .actions
                    .get(index)
                    .map(|action| action.id.clone());
                if let Some(id) = id {
                    (model.on_intent)(FactSheetIntent::Press { id });
                }
            });
        }
    }
);

impl FactSheetDoc {
    fn new(mtm: MainThreadMarker, owner: Callback<FactSheetModel>) -> Retained<FactSheetDoc> {
        let this = FactSheetDoc::alloc(mtm).set_ivars(DocIvars {
            _live: FACT_SHEET_DOC.live(),
            owner,
            facts: RefCell::new(Vec::new()),
            buttons: RefCell::new(Vec::new()),
            frames: RefCell::new(None),
            height: Cell::new(2.0 * FACT_PAD),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }

    /// Части по [`fact_sheet_layout`] на ширину прокрутки; высота документа — не меньше видимой.
    fn place(&self) {
        let parts = self.ivars();
        let Some(line) = parts
            .owner
            .call(|model| model.theme.get().metrics.line_height.body)
        else {
            return;
        };
        // SAFETY: надвид документа — клип прокрутки, пока документ в ней.
        let Some(clip) = (unsafe { self.superview() }) else {
            return;
        };
        let visible = clip.bounds().size;
        let facts = parts.facts.borrow();
        let buttons = parts.buttons.borrow();
        let Some(kinds) = parts.owner.call(|model| {
            model
                .state
                .borrow()
                .actions
                .iter()
                .map(|action| action.kind)
                .collect::<Vec<_>>()
        }) else {
            return;
        };
        let keys: Vec<f64> = facts.iter().map(|(key, _)| typeset(key)).collect();
        let widths: Vec<f64> = buttons
            .iter()
            .zip(&kinds)
            .map(|((button, keys), kind)| small_width(*kind, button.title_size().width, keys))
            .collect();
        let frames = fact_sheet_layout(visible.width, line, &keys, &widths);
        let aligned = |frame: Frame| {
            self.backingAlignedRect_options(
                ns_rect(frame),
                NSAlignmentOptions::AlignAllEdgesNearest,
            )
        };
        without_actions(|| {
            self.setFrame(NSRect::new(
                NSPoint::ZERO,
                NSSize::new(visible.width, frames.height.max(visible.height)),
            ));
            for ((key, value), (key_frame, value_frame)) in
                facts.iter().zip(frames.keys.iter().zip(&frames.values))
            {
                put(self, key, *key_frame);
                put(self, value, *value_frame);
            }
            for (((button, keys), frame), kind) in buttons.iter().zip(&frames.actions).zip(&kinds) {
                button.setFrame(aligned(*frame));
                place_small(button, *kind, button.title_size(), keys);
            }
        });
        parts.height.set(frames.height);
        parts.frames.replace(Some(frames));
    }
}

/// Подпись в ячейке `slot` по середине её высоты.
fn put(host: &NSView, field: &NSTextField, slot: Frame) {
    let line = field.intrinsicContentSize().height;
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

struct ViewIvars {
    _live: Live,
    scroll: Retained<NSScrollView>,
    doc: Retained<FactSheetDoc>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioFactSheet"]
    #[ivars = ViewIvars]
    struct FactSheetView;

    impl FactSheetView {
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
            self.ivars().scroll.setFrame(self.bounds());
            self.place();
        }
    }
);

impl FactSheetView {
    fn new(mtm: MainThreadMarker, owner: Callback<FactSheetModel>) -> Retained<FactSheetView> {
        let doc = FactSheetDoc::new(mtm, owner);
        let scroll = NSScrollView::new(mtm);
        scroll.setWantsLayer(true);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        scroll.setHasHorizontalScroller(false);
        scroll.setAutohidesScrollers(true);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        scroll.contentView().setDrawsBackground(false);
        scroll.setDocumentView(Some(&doc));
        let this = FactSheetView::alloc(mtm).set_ivars(ViewIvars {
            _live: FACT_SHEET_VIEW.live(),
            scroll,
            doc,
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<FactSheetView> = unsafe {
            msg_send![super(this), initWithFrame: NSRect::new(NSPoint::ZERO, NSSize::new(2.0 * FACT_PAD, 2.0 * FACT_PAD))]
        };
        view.addSubview(&view.ivars().scroll);
        view.setAccessibilityElement(true);
        // SAFETY: роль доступности — неизменяемая константа AppKit.
        view.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
        view
    }

    fn doc(&self) -> &FactSheetDoc {
        &self.ivars().doc
    }

    /// Раскладывает документ по ширине клипа. Полоса прокрутки накладная при любой настройке
    /// системы: постоянная полоса при подключённой мыши отнимала бы у пар и кнопок её ширину, а
    /// стиль AppKit возвращает из настройки при её пересчёте, поэтому он ставится перед каждой
    /// раскладкой, как у `VirtualList`.
    fn place(&self) {
        let scroll = &self.ivars().scroll;
        if scroll.scrollerStyle() != NSScrollerStyle::Overlay {
            scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        }
        self.doc().place();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Пары: первая колонка по самому широкому названию, значение — от промежутка 12 до поля 12,
    /// строки 18 через 3; ряд кнопок — под полем `.pad`.
    #[test]
    fn facts_take_the_widest_key_column_and_rows_of_the_line() {
        let frames = fact_sheet_layout(300.0, 18.0, &[40.0, 95.5, 60.0], &[]);
        assert_eq!(frames.list, Frame::new(12.0, 12.0, 276.0, 60.0));
        assert_eq!(
            frames.keys,
            [
                Frame::new(12.0, 12.0, 95.5, 18.0),
                Frame::new(12.0, 33.0, 95.5, 18.0),
                Frame::new(12.0, 54.0, 95.5, 18.0),
            ]
        );
        assert_eq!(frames.values[1], Frame::new(119.5, 33.0, 168.5, 18.0));
        // 12 + 60 + 12 (низ `.pad`) + 12 (низ ряда кнопок без кнопок).
        assert_eq!(frames.height, 96.0);
    }

    /// Кнопки идут через 6 от поля 12; не влезающая в строку начинает следующую через 6, кнопка
    /// шире ряда стоит одна; высота — до низа последней строки и поля 12.
    #[test]
    fn buttons_wrap_into_rows_with_the_gap() {
        let frames = fact_sheet_layout(240.0, 18.0, &[50.0], &[80.0, 100.0, 60.0, 300.0]);
        let top = 12.0 + 18.0 + 12.0;
        assert_eq!(
            frames.actions,
            [
                Frame::new(12.0, top, 80.0, 22.0),
                Frame::new(98.0, top, 100.0, 22.0),
                Frame::new(12.0, top + 28.0, 60.0, 22.0),
                Frame::new(12.0, top + 56.0, 300.0, 22.0),
            ]
        );
        assert_eq!(frames.height, top + 56.0 + 22.0 + 12.0);
    }

    /// Без пар список пуст по высоте, значения не уходят в отрицательную ширину.
    #[test]
    fn empty_and_narrow_sheets_stay_non_negative() {
        let frames = fact_sheet_layout(10.0, 18.0, &[], &[40.0]);
        assert_eq!(frames.list, Frame::new(12.0, 12.0, 0.0, 0.0));
        assert_eq!(frames.actions, [Frame::new(12.0, 24.0, 40.0, 22.0)]);
        let narrow = fact_sheet_layout(50.0, 18.0, &[80.0], &[]);
        assert_eq!(narrow.values[0].width, 0.0);
    }
}
