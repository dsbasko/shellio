//! Строка действий над телом панели — `.ctx` прототипа (`K.ctx`, `app.css:206`): левая часть
//! (`.ctx-l`, `flex: 1; overflow: hidden`) и правая (`.ctx-r`, `flex: none`) через промежуток 10,
//! части внутри — через 8, поля `3px 8px 3px 12px`, высота не меньше 34 и линия снизу. В частях —
//! сегменты `K.seg` со счётчиками, подпись и малые кнопки `.btn.small`. Чистая часть — раскладка
//! [`context_bar_layout`] и сегментов [`segments_layout`], вид — [`ContextBar`]. Левой части не
//! хватает места — она обрезается, правая ширины не теряет.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSControl, NSFont, NSFontWeightMedium,
    NSFontWeightRegular, NSImageView, NSResponder, NSTextField, NSView,
};
use objc2_foundation::{NSAlignmentOptions, NSObject, NSPoint, NSRect, NSSize, NSString};
use shellio_theme::AppTheme;

use crate::app::App;
use crate::button::{
    BUTTON_BORDER, ButtonPress, ButtonSize, PushButton, button_paint, icon_only_tones,
};
use crate::chrome_bar::Frame;
use crate::counters::{Live, counter};
use crate::crumb_bar::{
    BarButton, centered, dress_small, paint_small, place_small, single, small_width,
};
use crate::icon;
use crate::icon_button::IconButton;
use crate::inspect::{self, InspectNode};
use crate::key_badge::KeyMark;
use crate::layer::{self, without_actions};
use crate::own::{Callback, ComponentId, View};
use crate::panel_stub::layered;
use crate::piece::ns_rect;
use crate::pointer;
use crate::style;

counter!(CONTEXT_OWNER, Owner, "ContextBar");
counter!(CONTEXT_VIEW, Class, "ShellioContextBar");

/// Наименьшая высота строки с линией снизу (`min-height: 34px`, `box-sizing: border-box`).
pub const CONTEXT_HEIGHT: f64 = 34.0;
/// Поля строки (`padding: 3px 8px 3px 12px`).
const PAD_LEFT: f64 = 12.0;
const PAD_RIGHT: f64 = 8.0;
const PAD_Y: f64 = 3.0;
/// Промежуток левой и правой частей (`.ctx { gap: 10px }`) и частей внутри них (`gap: 8px`).
const SIDES_GAP: f64 = 10.0;
const GAP: f64 = 8.0;
/// Линия снизу (`border-bottom: 1px`).
const LINE: f64 = 1.0;
/// Сегмент (`.seg-i { height: 22px; padding: 0 9px; gap: 4px }`) в рамке 1.
const SEGMENT_HEIGHT: f64 = 22.0;
const SEGMENT_PAD: f64 = 9.0;
const SEGMENT_GAP: f64 = 4.0;
const SEGMENT_BORDER: f64 = 1.0;
/// Значок кнопки с подписью (`K.btn` с `icon`: значок 13) и промежуток до подписи (`.btn { gap:
/// 6px }`).
pub const BUTTON_ICON: f64 = 13.0;
pub const BUTTON_ICON_GAP: f64 = 6.0;
/// Кнопка-значок (`.btn.only { width: 22px; height: 22px }`).
const ONLY_SIDE: f64 = 22.0;
/// Промежуток крошек и разделителей (`.crumb { gap: 5px }`) и разделитель (`<i>/</i>`).
const CRUMB_GAP: f64 = 5.0;
const SEPARATOR: &str = "/";

/// Прибавка к ширине малой кнопки со значком перед подписью.
#[must_use]
pub(crate) fn button_icon_room(icon: bool) -> f64 {
    if icon {
        BUTTON_ICON + BUTTON_ICON_GAP
    } else {
        0.0
    }
}

/// Сегмент `.seg-i`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// Id нажатия, он же часть имени узла `ui.inspect`.
    pub id: String,
    pub label: String,
    /// Счётчик за подписью (`.seg-n`).
    pub count: Option<String>,
    /// Текущий сегмент (`.on`).
    pub on: bool,
}

/// Часть строки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextItem {
    /// Сегменты `K.seg`; `key` — имя группы в узлах и ключах сверки.
    Segments { key: String, items: Vec<Segment> },
    /// Подпись цвета `text`; `key` — её имя. `strong` — вес 500 (`<b style="font-weight:500">`),
    /// иначе обычный вес (`<span>`).
    Text {
        key: String,
        text: String,
        strong: bool,
    },
    /// Малая кнопка `.btn.small`; с пустой подписью — кнопка-значок `.btn.only` 22×22.
    Button(BarButton),
    /// Кнопка со своим ключом сверки `<основа>.<key>` вне счёта `button.<n>`: компактная кнопка
    /// раздела (`toolbar.section`), «К списку» деталей (`detail.back`).
    Named { key: String, button: BarButton },
    /// Крошки `K.crumbs` (`.crumb`): последняя — `text` весом 500, прочие `text-2` через `/`;
    /// `key` — имя в узлах и ключах сверки.
    Crumbs { key: String, items: Vec<String> },
}

impl ContextItem {
    /// Кнопка части, если часть — кнопка.
    fn button(&self) -> Option<&BarButton> {
        match self {
            Self::Button(button) | Self::Named { button, .. } => Some(button),
            Self::Segments { .. } | Self::Text { .. } | Self::Crumbs { .. } => None,
        }
    }
}

/// Что показывает строка.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContextBarState {
    /// AX-имя строки.
    pub label: String,
    pub left: Vec<ContextItem>,
    pub right: Vec<ContextItem>,
}

impl ContextBarState {
    fn items(&self) -> impl Iterator<Item = &ContextItem> {
        self.left.iter().chain(&self.right)
    }
}

/// Намерение строки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextBarIntent {
    /// Нажата кнопка или сегмент с этим id.
    Press { id: String },
}

/// Кадры строки в точках места с началом сверху слева.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextFrames {
    /// Левая часть: всё, что за её краем, обрезано.
    pub left: Frame,
    /// Части левой по порядку внутри левой части.
    pub left_items: Vec<Frame>,
    /// Части правой по порядку в строке.
    pub right_items: Vec<Frame>,
    /// Высота строки с линией снизу.
    pub height: f64,
}

/// Раскладка строки шириной `width` с частями размеров `(ширина, высота)`: левые слева через 8,
/// правые у правого поля через 8; части стоят по середине высоты над линией.
#[must_use]
pub fn context_bar_layout(width: f64, left: &[(f64, f64)], right: &[(f64, f64)]) -> ContextFrames {
    let tallest = left
        .iter()
        .chain(right)
        .map(|(_, height)| *height)
        .fold(0.0, f64::max);
    let height = CONTEXT_HEIGHT.max(tallest + 2.0 * PAD_Y + LINE);
    let inner = height - LINE;
    let span = |parts: &[(f64, f64)]| {
        parts.iter().map(|(width, _)| *width).sum::<f64>()
            + GAP * parts.len().saturating_sub(1) as f64
    };
    let row = |parts: &[(f64, f64)], start: f64| {
        let mut x = start;
        parts
            .iter()
            .map(|(width, height)| {
                let frame = Frame::new(x, (inner - height) / 2.0, *width, *height);
                x += width + GAP;
                frame
            })
            .collect::<Vec<_>>()
    };
    let right_span = span(right);
    // Левая часть сжимается до нуля, а правая ширины не теряет: не помещаясь, она выходит за правый
    // край строки (`.ctx-l { flex: 1; min-width: 0 }`, `.ctx-r { flex: none }`), а не за левый.
    let right_start = (width - PAD_RIGHT - right_span).max(PAD_LEFT + SIDES_GAP);
    let left_width = (right_start - SIDES_GAP - PAD_LEFT).max(0.0);
    ContextFrames {
        left: Frame::new(PAD_LEFT, 0.0, left_width, inner),
        left_items: row(left, 0.0),
        right_items: row(right, right_start),
        height,
    }
}

/// Раскладка сегментов с наборами `(подпись, счётчик)`: кадры сегментов внутри рамки, места
/// подписи и счётчика внутри сегмента и размер группы с рамкой 1 и линиями между сегментами.
#[must_use]
pub fn segments_layout(texts: &[(f64, Option<f64>)]) -> (Vec<(Frame, f64, Option<f64>)>, NSSize) {
    let mut x = SEGMENT_BORDER;
    let mut parts = Vec::new();
    for (index, (label, count)) in texts.iter().enumerate() {
        if index > 0 {
            x += SEGMENT_BORDER;
        }
        let count_at = count.map(|_| SEGMENT_PAD + label + SEGMENT_GAP);
        let width = 2.0 * SEGMENT_PAD + label + count.map_or(0.0, |count| SEGMENT_GAP + count);
        parts.push((
            Frame::new(x, SEGMENT_BORDER, width, SEGMENT_HEIGHT),
            SEGMENT_PAD,
            count_at,
        ));
        x += width;
    }
    let size = NSSize::new(x + SEGMENT_BORDER, SEGMENT_HEIGHT + 2.0 * SEGMENT_BORDER);
    (parts, size)
}

/// Виды части строки.
enum Part {
    Segments {
        group: Retained<NSView>,
        items: Vec<(Retained<PushButton>, Option<Retained<NSTextField>>)>,
        separators: Vec<Retained<NSView>>,
    },
    Text(Retained<NSTextField>),
    Button {
        button: Retained<PushButton>,
        /// Значок перед подписью; у кнопки без значка его нет.
        icon: Option<Retained<NSImageView>>,
        keys: Vec<KeyMark>,
    },
    /// Кнопка-значок `.btn.only`.
    Icon(Retained<IconButton>),
    Crumbs {
        host: Retained<NSView>,
        texts: Vec<Retained<NSTextField>>,
        separators: Vec<Retained<NSTextField>>,
    },
}

impl Part {
    fn view(&self) -> &NSView {
        match self {
            Part::Segments { group, .. } => group,
            Part::Text(field) => field,
            Part::Button { button, .. } => button,
            Part::Icon(button) => button,
            Part::Crumbs { host, .. } => host,
        }
    }
}

struct ContextModel {
    id: ComponentId,
    theme: Cell<AppTheme>,
    state: RefCell<ContextBarState>,
    on_intent: Box<dyn Fn(ContextBarIntent)>,
}

/// Строка действий на главном потоке. Владелец держит одну и переиспользует её; новые части
/// собираются заново только при смене состава.
pub struct ContextBar {
    view: View<ContextView, ContextModel>,
}

impl ContextBar {
    /// Строка; `on_intent` получает нажатие на главном потоке изнутри AppKit и не должен синхронно
    /// менять строку.
    pub fn new(
        app: &App,
        theme: &AppTheme,
        state: ContextBarState,
        on_intent: impl Fn(ContextBarIntent) + 'static,
    ) -> ContextBar {
        let mtm = app.mtm();
        let model = ContextModel {
            id: ComponentId::next(),
            theme: Cell::new(*theme),
            state: RefCell::new(state),
            on_intent: Box::new(on_intent),
        };
        let view = View::new(&CONTEXT_OWNER, model, "ContextBar.view", |owner| {
            ContextView::new(mtm, owner)
        });
        let bar = ContextBar { view };
        bar.show_state();
        bar
    }

    pub fn id(&self) -> ComponentId {
        self.view.rust().id
    }

    pub fn state(&self) -> ContextBarState {
        self.view.rust().state.borrow().clone()
    }

    pub fn set_state(&self, state: ContextBarState) {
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

    /// Прячет или показывает строку без неявных анимаций.
    pub fn set_hidden(&self, hidden: bool) {
        let view = self.view.view();
        if view.isHidden() != hidden {
            without_actions(|| view.setHidden(hidden));
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.view.view().isHidden()
    }

    /// Высота строки по последней раскладке.
    pub fn content_height(&self) -> f64 {
        self.view.view().ivars().height.get()
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        self.view.view()
    }

    /// Узлы `ui.inspect`, как [`ContextBar::inspect_keyed`] без ключей сверки.
    pub fn inspect(&self, id: &str, parent: Option<&str>) -> Vec<InspectNode> {
        self.inspect_keyed(id, parent, None)
    }

    /// Узлы `ui.inspect`: строка `<id>`, сегменты `<id>.<группа>` с сегментами
    /// `<id>.<группа>.<id сегмента>` и частями `.label` и `.count`, подписи `<id>.<имя>`, кнопки
    /// `<id>.button.<id кнопки>` с подписью `.label` и плашками клавиш `.key.<k>`. С ключом строки
    /// `ck` части получают ключи сверки (ADR-0037), как `K.ctx`, `K.seg` и `K.btn` прототипа:
    /// `<ck>.<группа>`, `<ck>.<группа>.<n>` с `.label` и `.count`, `<ck>.<имя>`,
    /// `<ck>.button.<n>` по порядку кнопок обеих частей с `.label` и `.key` (одна плашка).
    pub fn inspect_keyed(
        &self,
        id: &str,
        parent: Option<&str>,
        ck: Option<&str>,
    ) -> Vec<InspectNode> {
        self.inspect_based(id, parent, ck, ck)
    }

    /// Узлы `ui.inspect`, как [`ContextBar::inspect_keyed`], но ключи частей — от своей основы
    /// `base`, а не от ключа строки `ck`: строка деталей прототипа — `detail.toolbar`, её части —
    /// `detail.back` и `detail.crumbs`. Кнопка-значок — узел `BarButton` со значком `.icon`,
    /// крошки — `<id>.<имя>` с подписями `.<n>` и разделителями `.sep.<n>`.
    pub fn inspect_based(
        &self,
        id: &str,
        parent: Option<&str>,
        ck: Option<&str>,
        base: Option<&str>,
    ) -> Vec<InspectNode> {
        let view = self.view.view();
        let state = self.view.rust().state.borrow();
        let keyed = |node: InspectNode, key: Option<String>| match (key, ck, base) {
            (None, Some(ck), _) => node.with_ck(ck.to_owned()),
            (Some(key), _, Some(base)) => node.with_ck(format!("{base}.{key}")),
            _ => node,
        };
        let mut root = inspect::node(id, "ContextBar", parent, view, None, None)
            .with_line(&view.ivars().line, style::Side::Bottom);
        root.facts.label = Some(state.label.clone());
        let mut nodes = vec![keyed(root, None)];
        let parts = view.ivars().parts.borrow();
        let mut button_count = 0;
        for (item, part) in state.items().zip(parts.iter()) {
            match (item, part) {
                (
                    ContextItem::Segments { key, items },
                    Part::Segments {
                        group,
                        items: views,
                        separators,
                    },
                ) => {
                    let group_id = format!("{id}.{key}");
                    nodes.push(keyed(
                        inspect::node(&group_id, "Segments", Some(id), group, None, None),
                        Some(key.clone()),
                    ));
                    for (index, (segment, (button, count))) in items.iter().zip(views).enumerate() {
                        let n = index + 1;
                        let node_id = format!("{group_id}.{}", segment.id);
                        let mut node =
                            inspect::node(&node_id, "Segment", Some(&group_id), button, None, None);
                        node.facts.selected = Some(segment.on);
                        // Линия между сегментами — `border-left` следующего: она входит в его кадр.
                        if let Some(line) = index.checked_sub(1).and_then(|at| separators.get(at)) {
                            node.facts.frame.x -= SEGMENT_BORDER;
                            node.facts.frame.width += SEGMENT_BORDER;
                            node = node.with_line(line, style::Side::Left);
                        }
                        nodes.push(keyed(node, Some(format!("{key}.{n}"))));
                        nodes.push(keyed(
                            inspect::typeset_node(
                                &format!("{node_id}.label"),
                                "Label",
                                &node_id,
                                button.label(),
                            ),
                            Some(format!("{key}.{n}.label")),
                        ));
                        if let Some(count) = count {
                            nodes.push(keyed(
                                inspect::typeset_node(
                                    &format!("{node_id}.count"),
                                    "Label",
                                    &node_id,
                                    count,
                                ),
                                Some(format!("{key}.{n}.count")),
                            ));
                        }
                    }
                }
                (ContextItem::Text { key, .. }, Part::Text(field)) => {
                    nodes.push(keyed(
                        inspect::typeset_node(&format!("{id}.{key}"), "Label", id, field),
                        Some(key.clone()),
                    ));
                }
                (
                    ContextItem::Crumbs { key, .. },
                    Part::Crumbs {
                        host,
                        texts,
                        separators,
                    },
                ) => {
                    let crumbs_id = format!("{id}.{key}");
                    nodes.push(keyed(
                        inspect::node(&crumbs_id, "Crumbs", Some(id), host, None, None),
                        Some(key.clone()),
                    ));
                    for (index, field) in texts.iter().enumerate() {
                        let n = index + 1;
                        nodes.push(keyed(
                            inspect::typeset_node(
                                &format!("{crumbs_id}.{n}"),
                                "Label",
                                &crumbs_id,
                                field,
                            ),
                            Some(format!("{key}.{n}")),
                        ));
                    }
                    for (index, field) in separators.iter().enumerate() {
                        let n = index + 1;
                        nodes.push(keyed(
                            inspect::typeset_node(
                                &format!("{crumbs_id}.sep.{n}"),
                                "Label",
                                &crumbs_id,
                                field,
                            ),
                            Some(format!("{key}.sep.{n}")),
                        ));
                    }
                }
                (item, Part::Icon(button)) => {
                    let Some(spec) = item.button() else {
                        continue;
                    };
                    let key = button_key(item, &mut button_count);
                    let node_id = format!("{id}.button.{}", spec.id);
                    let node = inspect::node(
                        &node_id,
                        "BarButton",
                        Some(id),
                        button,
                        Some(button.isEnabled()),
                        None,
                    );
                    nodes.push(keyed(node, Some(key.clone())));
                    if let Some(icon) = spec.icon.as_deref()
                        && let Some(image) = inspect::button_image(
                            &format!("{node_id}.icon"),
                            &node_id,
                            button,
                            icon,
                        )
                    {
                        nodes.push(keyed(image, Some(format!("{key}.icon"))));
                    }
                }
                (item, Part::Button { button, icon, keys }) => {
                    let Some(spec) = item.button() else {
                        continue;
                    };
                    let key = button_key(item, &mut button_count);
                    let node_id = format!("{id}.button.{}", spec.id);
                    let node = inspect::node(
                        &node_id,
                        "BarButton",
                        Some(id),
                        button,
                        Some(button.isEnabled()),
                        None,
                    );
                    nodes.push(keyed(node, Some(key.clone())));
                    nodes.push(keyed(
                        inspect::typeset_node(
                            &format!("{node_id}.label"),
                            "Label",
                            &node_id,
                            button.label(),
                        ),
                        Some(format!("{key}.label")),
                    ));
                    if let (Some(image), Some(name)) = (icon, spec.icon.as_deref()) {
                        let tint = image
                            .contentTintColor()
                            .and_then(|color| style::rgba(&color));
                        nodes.push(keyed(
                            inspect::node(
                                &format!("{node_id}.icon"),
                                "Icon",
                                Some(&node_id),
                                image,
                                None,
                                None,
                            )
                            .with_icon(name, BUTTON_ICON, tint),
                            Some(format!("{key}.icon")),
                        ));
                    }
                    for (place, mark) in keys.iter().enumerate() {
                        let node = mark.node(&format!("{node_id}.key.{}", place + 1), &node_id);
                        nodes.push(if keys.len() == 1 {
                            keyed(node, Some(format!("{key}.key")))
                        } else {
                            node
                        });
                    }
                }
                _ => {}
            }
        }
        nodes
    }

    /// Части по состоянию собираются заново: состав строки меняется редко (смена раздела, выбор).
    fn show_state(&self) {
        let view = self.view.view();
        let mtm = view.mtm();
        let ivars = view.ivars();
        let state = self.view.rust().state.borrow();
        view.setAccessibilityLabel(Some(&NSString::from_str(&state.label)));
        let mut parts = ivars.parts.borrow_mut();
        for part in parts.drain(..) {
            part.view().removeFromSuperview();
        }
        let sides: [(&Vec<ContextItem>, &NSView); 2] =
            [(&state.left, &ivars.left), (&state.right, view)];
        let mut tag: isize = 0;
        for (items, host) in sides {
            for item in items {
                let part = match item {
                    ContextItem::Segments { items, .. } => {
                        let group = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
                        layered(&group);
                        group.setClipsToBounds(true);
                        group.setAccessibilityElement(true);
                        // SAFETY: роль доступности — неизменяемая константа AppKit.
                        group.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
                        let mut views = Vec::new();
                        for segment in items {
                            let button = PushButton::with_focus(mtm, &segment.label, false);
                            button
                                .label()
                                .setStringValue(&NSString::from_str(&segment.label));
                            bind(&button, view);
                            button.setTag(tag);
                            tag += 1;
                            let count = segment.count.as_ref().map(|text| {
                                let field = single(mtm);
                                field.setStringValue(&NSString::from_str(text));
                                button.addSubview(&field);
                                field
                            });
                            let label = match &segment.count {
                                Some(count) => format!("{} {count}", segment.label),
                                None => segment.label.clone(),
                            };
                            button.setAccessibilityLabel(Some(&NSString::from_str(&label)));
                            group.addSubview(&button);
                            views.push((button, count));
                        }
                        let separators = (1..items.len())
                            .map(|_| {
                                let line = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
                                layered(&line);
                                group.addSubview(&line);
                                line
                            })
                            .collect();
                        Part::Segments {
                            group,
                            items: views,
                            separators,
                        }
                    }
                    ContextItem::Text { text, .. } => {
                        let field = single(mtm);
                        field.setStringValue(&NSString::from_str(text));
                        field.setAccessibilityElement(true);
                        field.setAccessibilityLabel(Some(&NSString::from_str(text)));
                        Part::Text(field)
                    }
                    ContextItem::Button(spec) | ContextItem::Named { button: spec, .. }
                        if spec.title.is_empty() =>
                    {
                        let button = IconButton::new(mtm, false);
                        bind(&button, view);
                        button.setTag(tag);
                        tag += 1;
                        button.describe(
                            spec.icon.as_deref().unwrap_or_default(),
                            BUTTON_ICON,
                            &spec.tip,
                            &spec.tip,
                            &spec.tip,
                        );
                        button.setWantsLayer(true);
                        Part::Icon(button)
                    }
                    ContextItem::Crumbs { items, .. } => {
                        let host = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
                        host.setClipsToBounds(true);
                        let field = |text: &str| {
                            let field = single(mtm);
                            field.setStringValue(&NSString::from_str(text));
                            host.addSubview(&field);
                            field
                        };
                        let texts = items.iter().map(|text| field(text)).collect();
                        let separators = (1..items.len()).map(|_| field(SEPARATOR)).collect();
                        Part::Crumbs {
                            host,
                            texts,
                            separators,
                        }
                    }
                    ContextItem::Button(spec) | ContextItem::Named { button: spec, .. } => {
                        let button = PushButton::with_focus(mtm, &spec.title, false);
                        bind(&button, view);
                        button.setTag(tag);
                        tag += 1;
                        let keys = dress_small(&button, spec);
                        let icon = spec.icon.as_deref().map(|name| {
                            let image = NSImageView::initWithFrame(
                                NSImageView::alloc(mtm),
                                Frame::new(0.0, 0.0, BUTTON_ICON, BUTTON_ICON).rect(),
                            );
                            image.setImage(
                                icon::image(name, BUTTON_ICON, &NSString::from_str(&spec.title))
                                    .as_deref(),
                            );
                            button.addSubview(&image);
                            image
                        });
                        Part::Button { button, icon, keys }
                    }
                };
                host.addSubview(part.view());
                parts.push(part);
            }
        }
        drop((parts, state));
        self.apply_theme();
    }

    /// Шрифты, цвета и набор по теме; затем части встают на место.
    fn apply_theme(&self) {
        let view = self.view.view();
        let model = self.view.rust();
        let theme = model.theme.get();
        let state = model.state.borrow();
        let ivars = view.ivars();
        // SAFETY: веса шрифта — неизменяемые константы AppKit.
        let (regular, medium) = unsafe { (NSFontWeightRegular, NSFontWeightMedium) };
        let set = |field: &NSTextField, font: &NSFont, color| {
            let color = layer::ns_color(color);
            let text = field.stringValue().to_string();
            field.setFont(Some(font));
            field.setTextColor(Some(&color));
            field.setAttributedStringValue(&style::typeset_text(&text, font, &color, 0.0));
        };
        let small = NSFont::systemFontOfSize_weight(theme.metrics.font.small, regular);
        let small_on = NSFont::systemFontOfSize_weight(theme.metrics.font.small, medium);
        let caption = NSFont::systemFontOfSize_weight(theme.metrics.font.caption, regular);
        let caption_on = NSFont::systemFontOfSize_weight(theme.metrics.font.caption, medium);
        let strong = NSFont::systemFontOfSize_weight(theme.metrics.font.body, medium);
        let body = NSFont::systemFontOfSize_weight(theme.metrics.font.body, regular);
        let parts = ivars.parts.borrow();
        for (item, part) in state.items().zip(parts.iter()) {
            match (item, part) {
                (
                    ContextItem::Segments { items, .. },
                    Part::Segments {
                        group,
                        items: views,
                        separators,
                    },
                ) => {
                    if let Some(fill) = group.layer() {
                        without_actions(|| {
                            layer::set_fill(&fill, theme.colors.chrome);
                            layer::set_line(&fill, Some((theme.colors.line, theme.metrics.line)));
                            layer::set_radius(&fill, theme.metrics.radius.control);
                        });
                    }
                    for (segment, (button, count)) in items.iter().zip(views) {
                        // `.seg-i.on`: фон `chrome-hi`, подпись `text` весом 500, счётчик наследует
                        // вес; иначе `text-3`.
                        let (font, count_font, color) = if segment.on {
                            (&small_on, &caption_on, theme.colors.text)
                        } else {
                            (&small, &caption, theme.colors.text_3)
                        };
                        set(button.label(), font, color);
                        if let Some(count) = count {
                            set(count, count_font, theme.colors.text_3);
                        }
                        if let Some(fill) = button.layer() {
                            without_actions(|| layer::set_radius(&fill, 0.0));
                        }
                        // `.seg-i:hover`: под указателем фон `chrome-hi` и подпись `text`.
                        button.track_tones(pointer::seg_i(&theme.colors, segment.on));
                    }
                    for line in separators {
                        if let Some(fill) = line.layer() {
                            without_actions(|| layer::set_fill(&fill, theme.colors.line));
                        }
                    }
                }
                (ContextItem::Text { strong: heavy, .. }, Part::Text(field)) => {
                    set(
                        field,
                        if *heavy { &strong } else { &body },
                        theme.colors.text,
                    );
                }
                (
                    ContextItem::Crumbs { .. },
                    Part::Crumbs {
                        texts, separators, ..
                    },
                ) => {
                    // `.crumb span:last-child { color: var(--text); font-weight: 500 }`.
                    let last = texts.len().saturating_sub(1);
                    for (index, field) in texts.iter().enumerate() {
                        if index == last {
                            set(field, &strong, theme.colors.text);
                        } else {
                            set(field, &body, theme.colors.text_2);
                        }
                    }
                    for field in separators {
                        set(field, &body, theme.colors.text_3);
                    }
                }
                (item, Part::Icon(button)) => {
                    let Some(spec) = item.button() else {
                        continue;
                    };
                    // `.btn.only` красит значок `--text-3`, фона у плоской кнопки в покое нет.
                    let paint = button_paint(
                        spec.kind,
                        ButtonPress::Rest,
                        true,
                        theme.colors.panel,
                        &theme.colors,
                    );
                    button.setWantsLayer(true);
                    if let Some(fill) = button.layer() {
                        without_actions(|| {
                            layer::set_line(
                                &fill,
                                paint.line.map(|color| (color, theme.metrics.line)),
                            );
                        });
                    }
                    // Заливка и значок — по положению указателя (`.btn:hover`).
                    button.track(
                        icon_only_tones(spec.kind, theme.colors.panel, &theme.colors),
                        theme.metrics.radius.control,
                    );
                }
                (item, Part::Button { button, icon, keys }) => {
                    let Some(spec) = item.button() else {
                        continue;
                    };
                    paint_small(button, spec.kind, keys, &theme);
                    if let Some(icon) = icon {
                        // Значок — цвет подписи (`currentColor`).
                        let paint = button_paint(
                            spec.kind,
                            ButtonPress::Rest,
                            true,
                            theme.colors.panel,
                            &theme.colors,
                        );
                        icon.setContentTintColor(Some(&layer::ns_color(paint.text)));
                    }
                }
                _ => {}
            }
        }
        if let Some(fill) = ivars.line.layer() {
            without_actions(|| layer::set_fill(&fill, theme.colors.line));
        }
        drop((parts, state));
        view.place();
    }
}

/// Ключ сверки кнопки от основы: своё имя или следующий номер `button.<n>`.
fn button_key(item: &ContextItem, count: &mut usize) -> String {
    match item {
        ContextItem::Named { key, .. } => key.clone(),
        _ => {
            *count += 1;
            format!("button.{count}")
        }
    }
}

/// Ширина крошек: подписи и разделители через 5 (`.crumb { gap: 5px }`).
fn crumbs_width(texts: &[Retained<NSTextField>], separators: &[Retained<NSTextField>]) -> f64 {
    let fields = texts.len() + separators.len();
    texts
        .iter()
        .chain(separators)
        .map(|field| typeset(field))
        .sum::<f64>()
        + CRUMB_GAP * fields.saturating_sub(1) as f64
}

/// Сдвигает вид вправо на `dx`: подпись и плашки кнопки со значком встают за значком.
fn shift(view: &NSView, dx: f64) {
    let mut frame = view.frame();
    frame.origin.x += dx;
    view.setFrame(frame);
}

/// Ширина набора поля со всеми его атрибутами.
fn typeset(field: &NSTextField) -> f64 {
    if field.stringValue().length() == 0 {
        0.0
    } else {
        objc2_app_kit::NSAttributedStringNSStringDrawing::size(&*field.attributedStringValue())
            .width
    }
}

/// Кнопка и сегмент шлют нажатие строке: цель — вид строки, они — его подвиды и живут не дольше
/// него.
fn bind(control: &NSControl, bar: &ContextView) {
    // SAFETY: цель — вид строки, контрол — его подвид и живёт не дольше строки; селектор объявлен
    // у класса строки с сигнатурой действия контрола.
    unsafe {
        control.setTarget(Some(bar));
        control.setAction(Some(sel!(contextAction:)));
    }
}

struct ContextIvars {
    _live: Live,
    owner: Callback<ContextModel>,
    /// Левая часть: набор за её краем обрезан.
    left: Retained<NSView>,
    /// Линия снизу.
    line: Retained<NSView>,
    /// Виды частей по порядку левой, затем правой части.
    parts: RefCell<Vec<Part>>,
    height: Cell<f64>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioContextBar"]
    #[ivars = ContextIvars]
    struct ContextView;

    impl ContextView {
        // SAFETY: селектор и результат — как у `isFlipped` NSView.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // SAFETY: селектор и аргумент — как у `resizeSubviewsWithOldSize:` NSView: новый размер
        // места от владельца ставит части на место без ожидания прохода раскладки.
        #[unsafe(method(resizeSubviewsWithOldSize:))]
        fn resize_subviews_with_old_size(&self, old_size: NSSize) {
            // SAFETY: `resizeSubviewsWithOldSize:` у NSView с тем же размером.
            let _: () = unsafe { msg_send![super(self), resizeSubviewsWithOldSize: old_size] };
            self.place();
        }

        // SAFETY: действие AppKit: один аргумент-отправитель, результата нет. Отправитель —
        // кнопка или сегмент строки, метка — его номер среди нажимаемых частей по порядку.
        #[unsafe(method(contextAction:))]
        fn context_action(&self, sender: Option<&AnyObject>) {
            let Some(control) = sender.and_then(|sender| sender.downcast_ref::<NSControl>()) else {
                return;
            };
            let Ok(index) = usize::try_from(control.tag()) else {
                return;
            };
            self.ivars().owner.call(|model| {
                let id = {
                    let state = model.state.borrow();
                    let mut ids = state.items().flat_map(|item| match item {
                        ContextItem::Segments { items, .. } => {
                            items.iter().map(|segment| segment.id.clone()).collect()
                        }
                        ContextItem::Button(button) | ContextItem::Named { button, .. } => {
                            vec![button.id.clone()]
                        }
                        ContextItem::Text { .. } | ContextItem::Crumbs { .. } => Vec::new(),
                    });
                    ids.nth(index)
                };
                if let Some(id) = id {
                    (model.on_intent)(ContextBarIntent::Press { id });
                }
            });
        }
    }
);

impl ContextView {
    fn new(mtm: MainThreadMarker, owner: Callback<ContextModel>) -> Retained<ContextView> {
        let left = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        left.setClipsToBounds(true);
        let line = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        layered(&line);
        let this = ContextView::alloc(mtm).set_ivars(ContextIvars {
            _live: CONTEXT_VIEW.live(),
            owner,
            left,
            line,
            parts: RefCell::new(Vec::new()),
            height: Cell::new(CONTEXT_HEIGHT),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<ContextView> = unsafe {
            msg_send![super(this), initWithFrame: NSRect::new(NSPoint::ZERO, NSSize::new(PAD_LEFT + PAD_RIGHT, CONTEXT_HEIGHT))]
        };
        let ivars = view.ivars();
        view.addSubview(&ivars.left);
        view.addSubview(&ivars.line);
        view.setAccessibilityElement(true);
        // SAFETY: роль доступности — неизменяемая константа AppKit.
        view.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
        view
    }

    /// Части по [`context_bar_layout`] для текущего размера.
    fn place(&self) {
        let ivars = self.ivars();
        let Some((state, theme)) = ivars
            .owner
            .call(|model| (model.state.borrow().clone(), model.theme.get()))
        else {
            return;
        };
        let parts = ivars.parts.borrow();
        let left_count = state.left.len();
        // Размер каждой части и раскладка сегментов внутри групп.
        let mut segment_frames = Vec::new();
        let sizes: Vec<(f64, f64)> = state
            .items()
            .zip(parts.iter())
            .map(|(item, part)| match (item, part) {
                (_, Part::Segments { items, .. }) => {
                    let texts: Vec<(f64, Option<f64>)> = items
                        .iter()
                        .map(|(button, count)| {
                            (typeset(button.label()), count.as_deref().map(typeset))
                        })
                        .collect();
                    let (frames, size) = segments_layout(&texts);
                    segment_frames.push(frames);
                    (size.width, size.height)
                }
                (_, Part::Text(field)) => (typeset(field), field.intrinsicContentSize().height),
                (item, Part::Button { button, icon, keys }) => (
                    item.button().map_or(0.0, |spec| {
                        small_width(spec.kind, button.title_size().width, keys)
                    }) + button_icon_room(icon.is_some()),
                    ButtonSize::Small.height(),
                ),
                (_, Part::Icon(_)) => (ONLY_SIDE, ONLY_SIDE),
                (
                    _,
                    Part::Crumbs {
                        texts, separators, ..
                    },
                ) => (
                    crumbs_width(texts, separators),
                    // `.crumb` — строка своего набора (`body` 13/18), а не поле подписи.
                    if texts.is_empty() {
                        0.0
                    } else {
                        theme.metrics.line_height.body
                    },
                ),
            })
            .collect();
        let split = left_count.min(sizes.len());
        let frames = context_bar_layout(self.bounds().size.width, &sizes[..split], &sizes[split..]);
        ivars.height.set(frames.height);
        let aligned = |host: &NSView, frame: Frame| {
            host.backingAlignedRect_options(
                ns_rect(frame),
                NSAlignmentOptions::AlignAllEdgesNearest,
            )
        };
        ivars.left.setFrame(aligned(self, frames.left));
        ivars.line.setFrame(ns_rect(Frame::new(
            0.0,
            frames.height - LINE,
            self.bounds().size.width,
            LINE,
        )));
        let placed = frames.left_items.iter().chain(&frames.right_items);
        let mut groups = segment_frames.into_iter();
        for (((item, part), frame), index) in state.items().zip(parts.iter()).zip(placed).zip(0..) {
            let host: &NSView = if index < split { &ivars.left } else { self };
            match (item, part) {
                (
                    ContextItem::Segments { .. },
                    Part::Segments {
                        group,
                        items,
                        separators,
                    },
                ) => {
                    group.setFrame(aligned(host, *frame));
                    let Some(inner) = groups.next() else {
                        continue;
                    };
                    for (((button, count), (cell, label_x, count_x)), at) in
                        items.iter().zip(&inner).zip(0..)
                    {
                        button.setFrame(aligned(group, *cell));
                        let label_width = typeset(button.label());
                        let label = Frame::new(*label_x, 0.0, label_width, cell.height);
                        button.label().setFrame(style::label_field_rect(
                            button,
                            centered(button.label(), label),
                        ));
                        if let (Some(count), Some(count_x)) = (count, count_x) {
                            let place = Frame::new(*count_x, 0.0, typeset(count), cell.height);
                            count.setFrame(style::label_field_rect(button, centered(count, place)));
                        }
                        if at > 0
                            && let Some(line) = separators.get(at - 1)
                        {
                            line.setFrame(ns_rect(Frame::new(
                                cell.x - SEGMENT_BORDER,
                                cell.y,
                                SEGMENT_BORDER,
                                cell.height,
                            )));
                        }
                    }
                }
                (ContextItem::Text { .. }, Part::Text(field)) => {
                    field.setFrame(style::label_field_rect(host, *frame));
                }
                (_, Part::Icon(button)) => button.setFrame(aligned(host, *frame)),
                (
                    _,
                    Part::Crumbs {
                        host: crumbs,
                        texts,
                        separators,
                    },
                ) => {
                    crumbs.setFrame(aligned(host, *frame));
                    let mut x = 0.0;
                    let mut joints = separators.iter();
                    for (index, field) in texts.iter().enumerate() {
                        let joint = if index > 0 { joints.next() } else { None };
                        for field in joint.into_iter().chain([field]) {
                            let width = typeset(field);
                            let place = Frame::new(x, 0.0, width, frame.height);
                            field.setFrame(style::label_field_rect(crumbs, centered(field, place)));
                            x += width + CRUMB_GAP;
                        }
                    }
                }
                (item, Part::Button { button, icon, keys }) => {
                    let Some(spec) = item.button() else {
                        continue;
                    };
                    button.setFrame(aligned(host, *frame));
                    let room = button_icon_room(icon.is_some());
                    place_small(button, spec.kind, button.title_size(), keys);
                    if let Some(icon) = icon {
                        let start = ButtonSize::Small.pad() + BUTTON_BORDER;
                        let height = ButtonSize::Small.height();
                        icon.setFrame(ns_rect(Frame::new(
                            start,
                            (height - BUTTON_ICON) / 2.0,
                            BUTTON_ICON,
                            BUTTON_ICON,
                        )));
                        shift(button.label(), room);
                        for badge in keys {
                            shift(badge.view(), room);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Правая часть у правого поля 8 через 8, левая — от поля 12 до промежутка 10 перед правой;
    /// части по середине высоты над линией.
    #[test]
    fn right_side_keeps_its_width_and_the_left_one_takes_the_rest() {
        let frames = context_bar_layout(558.0, &[(180.0, 24.0)], &[(90.0, 22.0), (100.0, 22.0)]);
        assert_eq!(frames.height, CONTEXT_HEIGHT);
        // Правая: 90 + 8 + 100 = 198, начало 558 − 8 − 198 = 352.
        assert_eq!(frames.right_items[0], Frame::new(352.0, 5.5, 90.0, 22.0));
        assert_eq!(frames.right_items[1], Frame::new(450.0, 5.5, 100.0, 22.0));
        assert_eq!(frames.left, Frame::new(12.0, 0.0, 330.0, 33.0));
        assert_eq!(frames.left_items[0], Frame::new(0.0, 4.5, 180.0, 24.0));
    }

    /// Узкой строке левая часть сжимается до нуля, правая не теряет ширины; без правой частей
    /// промежуток 10 остаётся (`gap` между `.ctx-l` и пустой `.ctx-r`).
    #[test]
    fn narrow_bar_clips_the_left_side_only() {
        let frames = context_bar_layout(150.0, &[(180.0, 24.0)], &[(140.0, 22.0)]);
        assert_eq!(frames.left.width, 0.0);
        assert_eq!(frames.right_items[0].width, 140.0);
        let alone = context_bar_layout(300.0, &[(100.0, 18.0)], &[]);
        assert_eq!(alone.left.width, 300.0 - 12.0 - 10.0 - 8.0);
    }

    /// Правая часть шире строки (выбор сбоку: «Выбрано: N» и пять кнопок в 370) встаёт за левым
    /// полем и промежутком и выходит за правый край, как переполнение flex-строки прототипа.
    #[test]
    fn right_side_wider_than_the_bar_overflows_to_the_right() {
        let frames = context_bar_layout(370.0, &[(72.0, 16.0)], &[(200.0, 22.0), (240.0, 22.0)]);
        assert_eq!(frames.left.width, 0.0);
        assert_eq!(frames.right_items[0].x, 22.0);
        assert_eq!(frames.right_items[1].x, 230.0);
    }

    /// Высокая часть поднимает строку выше 34: поля 3 и линия 1.
    #[test]
    fn tall_part_grows_the_bar() {
        let frames = context_bar_layout(400.0, &[(50.0, 30.0)], &[]);
        assert_eq!(frames.height, 30.0 + 6.0 + 1.0);
        assert_eq!(frames.left_items[0].y, 3.0);
    }

    /// Сегменты: поля 9, счётчик через 4, линия 1 между сегментами и рамка 1.
    #[test]
    fn segments_count_paddings_gaps_and_lines() {
        let (parts, size) = segments_layout(&[(20.0, Some(7.0)), (50.0, None)]);
        assert_eq!(
            parts[0],
            (Frame::new(1.0, 1.0, 49.0, 22.0), 9.0, Some(33.0))
        );
        assert_eq!(parts[1], (Frame::new(51.0, 1.0, 68.0, 22.0), 9.0, None));
        assert_eq!(size, NSSize::new(120.0, 24.0));
    }
}
