//! Строка крошек — полоса нижней зоны навигатора прототипа (`strip`, `navigator.js:174`): крошки
//! `K.crumbs`, плашки `K.chip`, малые кнопки `.btn.small` и кнопки-значки `.btn.only` в одну
//! строку с переносом (`display: flex; gap: 6px; padding: 8px 10px; flex-wrap: wrap`). Растяжка
//! `.grow` забирает свободное место своей строки. Чистая часть — раскладка [`crumb_bar_layout`],
//! вид — [`CrumbBar`]. Кнопки фокус клавиатуры не берут: курсор по ним ведёт владелец
//! ([`CrumbBarState::selected`]), линия курсора видна только после ввода с клавиатуры.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSControl, NSFont, NSFontWeightMedium,
    NSFontWeightRegular, NSLineBreakMode, NSResponder, NSTextField, NSView,
};
use objc2_foundation::{NSAlignmentOptions, NSObject, NSPoint, NSRect, NSSize, NSString};
use shellio_theme::AppTheme;

use crate::app::App;
use crate::button::{
    BUTTON_BORDER, ButtonKind, ButtonPress, ButtonSize, KEY_GAP, PRIMARY_KEY_MARGIN, PushButton,
    button_paint, sized_button_width,
};
use crate::chrome_bar::Frame;
use crate::counters::{Live, counter};
use crate::icon_button::IconButton;
use crate::inspect::{self, InspectNode};
use crate::key_badge::KeyMark;
use crate::layer::{self, without_actions};
use crate::own::{Callback, ComponentId, View};
use crate::panel_stub::{label, layered};
use crate::piece::ns_rect;
use crate::status_line::key_badges;
use crate::style;

counter!(BAR_OWNER, Owner, "CrumbBar");
counter!(BAR_VIEW, Class, "ShellioCrumbBar");

/// Поля строки (`padding: 8px 10px`) и промежуток частей и строк (`gap: 6px`).
const PAD_X: f64 = 10.0;
const PAD_Y: f64 = 8.0;
const GAP: f64 = 6.0;
/// Промежуток крошек и разделителей (`.crumb { gap: 5px }`).
const CRUMB_GAP: f64 = 5.0;
/// Плашка (`.chip { height: 20px; padding: 0 7px }`).
pub(crate) const CHIP_HEIGHT: f64 = 20.0;
const CHIP_PAD: f64 = 7.0;
/// Кнопка-значок (`.btn.only { width: 22px; height: 22px }`) и её значок (`K.btn`: 13).
const ONLY_SIDE: f64 = 22.0;
const ONLY_ICON: f64 = 13.0;
/// Промежуток соседних плашек клавиш (`kbd + kbd { margin-left: 3px }`).
const KEYS_GAP: f64 = 3.0;
/// Линия курсора кнопки: обводка клавиатурного фокуса кнопки прототипа
/// (`button:focus-visible { outline: 2px solid var(--nav-line); outline-offset: 1px }`).
const CURSOR_WIDTH: f64 = 2.0;
const CURSOR_OFFSET: f64 = 1.0;
/// Разделитель крошек (`<i>/</i>`).
const SEPARATOR: &str = "/";

/// Кнопка строки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarButton {
    /// Id нажатия, он же часть имени узла `ui.inspect`.
    pub id: String,
    /// Подпись, она же AX-имя. Пустая — кнопка-значок `.btn.only`.
    pub title: String,
    /// Значок кнопки-значка.
    pub icon: Option<String>,
    pub kind: ButtonKind,
    /// Аккорды клавиши в записи keymap: плашки за подписью (`K.btn`, `key`).
    pub keys: Vec<String>,
    /// Подсказка под указателем и `accessibilityHelp`; у кнопки-значка ещё и AX-имя.
    pub tip: String,
}

/// Часть строки после крошек.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BarItem {
    /// Плашка `.chip`.
    Chip {
        text: String,
    },
    Button(BarButton),
    /// Растяжка `.grow`: забирает свободное место своей строки.
    Grow,
}

/// Что показывает строка.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CrumbBarState {
    /// AX-имя строки.
    pub label: String,
    /// Крошки по порядку; последняя — текущая.
    pub crumbs: Vec<String>,
    pub items: Vec<BarItem>,
    /// Части, которым нет места, переходят в следующую строку (`flex-wrap: wrap`).
    pub wrap: bool,
    /// Id кнопки под курсором владельца.
    pub selected: Option<String>,
}

impl CrumbBarState {
    fn button(&self, id: &str) -> Option<&BarButton> {
        self.items.iter().find_map(|item| match item {
            BarItem::Button(button) if button.id == id => Some(button),
            BarItem::Button(_) | BarItem::Chip { .. } | BarItem::Grow => None,
        })
    }
}

/// Намерение строки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrumbBarIntent {
    /// Нажата кнопка с этим id.
    Press { id: String },
}

/// Размер части для раскладки.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BarSize {
    Fixed { width: f64, height: f64 },
    Grow,
}

/// Кадры строки в точках места с началом сверху слева.
#[derive(Debug, Clone, PartialEq)]
pub struct BarFrames {
    /// Крошки: ширина не больше места строки, набор за ней обрезан (`.crumb { min-width: 0;
    /// overflow: hidden }`).
    pub crumbs: Frame,
    /// Наборы крошек и разделителей по порядку внутри крошек: крошка, разделитель, крошка…
    pub crumb_parts: Vec<Frame>,
    /// Части по порядку `items`; у растяжки — её место.
    pub items: Vec<Frame>,
    /// Высота строки с полями.
    pub height: f64,
}

/// Ширина крошек с наборами `texts` и разделителем шириной `separator`.
pub fn crumbs_width(texts: &[f64], separator: f64) -> f64 {
    let joints = texts.len().saturating_sub(1) as f64;
    texts.iter().sum::<f64>() + joints * (separator + 2.0 * CRUMB_GAP)
}

/// Раскладка строки шириной `width`: крошки с наборами `texts`, разделителем `separator` и строкой
/// высотой `line`, затем части `items`. Части переносятся по ширине места без полей, если `wrap`;
/// в каждой строке растяжка забирает свободное место, а при нехватке места сжимаются крошки. Части
/// стоят по середине высоты своей строки.
pub fn crumb_bar_layout(
    width: f64,
    texts: &[f64],
    separator: f64,
    line: f64,
    items: &[BarSize],
    wrap: bool,
) -> BarFrames {
    let room = (width - 2.0 * PAD_X).max(0.0);
    let crumbs = crumbs_width(texts, separator);
    // Части по порядку: крошки, затем `items`.
    let sizes: Vec<(f64, f64, bool)> = std::iter::once((crumbs, line, false))
        .chain(items.iter().map(|size| match size {
            BarSize::Fixed { width, height } => (*width, *height, false),
            BarSize::Grow => (0.0, 0.0, true),
        }))
        .collect();
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut used = 0.0;
    for (index, (part, _, _)) in sizes.iter().enumerate() {
        match lines.last_mut() {
            Some(row) if !wrap || used + GAP + part <= room => {
                row.push(index);
                used += GAP + part;
            }
            _ => {
                lines.push(vec![index]);
                used = *part;
            }
        }
    }
    let mut frames = vec![Frame::new(0.0, 0.0, 0.0, 0.0); sizes.len()];
    let mut top = PAD_Y;
    for row in &lines {
        let span = row.iter().map(|index| sizes[*index].0).sum::<f64>()
            + GAP * row.len().saturating_sub(1) as f64;
        let free = room - span;
        let height = row.iter().map(|index| sizes[*index].1).fold(0.0, f64::max);
        let mut x = PAD_X;
        for index in row {
            let (natural, own, grow) = sizes[*index];
            let width = if grow {
                free.max(0.0)
            } else if *index == 0 && free < 0.0 {
                (natural + free).max(0.0)
            } else {
                natural
            };
            // Растяжка занимает всю высоту своей строки.
            let own = if grow { height } else { own };
            frames[*index] = Frame::new(x, top + (height - own) / 2.0, width, own);
            x += width + GAP;
        }
        top += height + GAP;
    }
    let height = top - GAP + PAD_Y;
    let shown = frames.remove(0);
    let mut crumb_parts = Vec::new();
    let mut x = 0.0;
    for (index, text) in texts.iter().enumerate() {
        if index > 0 {
            crumb_parts.push(Frame::new(x, 0.0, separator, line));
            x += separator + CRUMB_GAP;
        }
        crumb_parts.push(Frame::new(x, 0.0, *text, line));
        x += text + CRUMB_GAP;
    }
    BarFrames {
        crumbs: shown,
        crumb_parts,
        items: frames,
        height: if lines.is_empty() {
            2.0 * PAD_Y
        } else {
            height
        },
    }
}

/// Ширина плашки с набором подписи `text`.
pub(crate) fn chip_width(text: f64) -> f64 {
    text + 2.0 * CHIP_PAD
}

/// Ширина плашек клавиш шириной `keys` через промежуток.
fn keys_width(keys: &[f64]) -> Option<f64> {
    (!keys.is_empty())
        .then(|| keys.iter().sum::<f64>() + KEYS_GAP * keys.len().saturating_sub(1) as f64)
}

/// Вид части строки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Chip(usize),
    Text(usize),
    Icon(usize),
    Grow,
}

struct BarModel {
    id: ComponentId,
    theme: Cell<AppTheme>,
    state: RefCell<CrumbBarState>,
    keyboard: Cell<bool>,
    on_intent: Box<dyn Fn(CrumbBarIntent)>,
}

/// Строка крошек на главном потоке. Владелец держит одну и переиспользует её: виды частей берутся
/// из запаса строки, лишние прячутся. Освобождение убирает её из иерархии.
pub struct CrumbBar {
    view: View<BarView, BarModel>,
}

impl CrumbBar {
    /// Строка; `on_intent` получает нажатие на главном потоке изнутри AppKit и не должен синхронно
    /// менять строку.
    pub fn new(
        app: &App,
        theme: &AppTheme,
        state: CrumbBarState,
        on_intent: impl Fn(CrumbBarIntent) + 'static,
    ) -> CrumbBar {
        let mtm = app.mtm();
        let model = BarModel {
            id: ComponentId::next(),
            theme: Cell::new(*theme),
            state: RefCell::new(state),
            keyboard: Cell::new(false),
            on_intent: Box::new(on_intent),
        };
        let view = View::new(&BAR_OWNER, model, "CrumbBar.view", |owner| {
            BarView::new(mtm, owner)
        });
        let bar = CrumbBar { view };
        bar.show_state();
        bar
    }

    pub fn id(&self) -> ComponentId {
        self.view.rust().id
    }

    pub fn state(&self) -> CrumbBarState {
        self.view.rust().state.borrow().clone()
    }

    /// Новое состояние. Смена одного курсора части не пересобирает.
    pub fn set_state(&self, state: CrumbBarState) {
        let model = self.view.rust();
        if *model.state.borrow() == state {
            return;
        }
        let parts_same = {
            let old = model.state.borrow();
            old.crumbs == state.crumbs
                && old.items == state.items
                && old.wrap == state.wrap
                && old.label == state.label
        };
        model.state.replace(state);
        if parts_same {
            self.view.view().place_cursor();
        } else {
            self.show_state();
        }
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        let model = self.view.rust();
        if model.theme.get() != *theme {
            model.theme.set(*theme);
            self.apply_theme();
        }
    }

    /// Последний ввод окна — клавиатура: кнопка под курсором показывает линию курсора.
    pub fn set_keyboard(&self, keyboard: bool) {
        if self.view.rust().keyboard.replace(keyboard) != keyboard {
            self.view.view().place_cursor();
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

    /// Высота строки с полями по последней раскладке.
    pub fn content_height(&self) -> f64 {
        self.view.view().ivars().height.get()
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        self.view.view()
    }

    /// Узлы `ui.inspect`, как [`CrumbBar::inspect_keyed`] без ключей сверки.
    pub fn inspect(&self, id: &str, parent: Option<&str>) -> Vec<InspectNode> {
        self.inspect_keyed(id, parent, None)
    }

    /// Узлы `ui.inspect`: строка `<id>`, крошки `<id>.crumbs` с наборами `.crumbs.<n>` и
    /// разделителями `.crumbs.sep.<n>`, плашки `<id>.chip.<n>` с подписью `.label`, кнопки
    /// `<id>.button.<id кнопки>` с подписью `.label`, значком `.icon` и плашками клавиш `.key.<k>`,
    /// линия курсора `<id>.cursor`, пока она видна. Номера с единицы. С ключом тела `ck` части
    /// получают ключи сверки (ADR-0037): `<ck>.crumbs`, `<ck>.crumbs.<n>`, `<ck>.crumbs.sep.<n>`,
    /// `<ck>.chip.<n>`, `<ck>.button.<n>` по порядку кнопок с частями `.label` и `.icon`, как у
    /// `K.btn` прототипа.
    pub fn inspect_keyed(
        &self,
        id: &str,
        parent: Option<&str>,
        ck: Option<&str>,
    ) -> Vec<InspectNode> {
        let view = self.view.view();
        let parts = view.ivars();
        let state = self.view.rust().state.borrow();
        let keyed = |node: InspectNode, key: String| match ck {
            Some(base) => node.with_ck(format!("{base}.{key}")),
            None => node,
        };
        let mut root = inspect::node(id, "CrumbBar", parent, view, None, None);
        root.facts.label = Some(state.label.clone());
        let mut nodes = vec![root];
        let crumbs = format!("{id}.crumbs");
        nodes.push(keyed(
            inspect::node(&crumbs, "Crumbs", Some(id), &parts.crumbs, None, None),
            "crumbs".to_owned(),
        ));
        let texts = parts.texts.borrow();
        let separators = parts.separators.borrow();
        for (index, field) in texts.iter().take(state.crumbs.len()).enumerate() {
            let n = index + 1;
            if index > 0
                && let Some(separator) = separators.get(index - 1)
            {
                nodes.push(keyed(
                    inspect::typeset_node(
                        &format!("{crumbs}.sep.{index}"),
                        "CrumbSeparator",
                        &crumbs,
                        separator,
                    ),
                    format!("crumbs.sep.{index}"),
                ));
            }
            nodes.push(keyed(
                inspect::typeset_node(&format!("{crumbs}.{n}"), "Crumb", &crumbs, field),
                format!("crumbs.{n}"),
            ));
        }
        let chips = parts.chips.borrow();
        let buttons = parts.buttons.borrow();
        let icons = parts.icons.borrow();
        let keys = parts.keys.borrow();
        let slots = parts.slots.borrow();
        let mut chip_count = 0;
        let mut button_count = 0;
        for (item, slot) in state.items.iter().zip(slots.iter()) {
            match (item, slot) {
                (BarItem::Chip { .. }, Slot::Chip(at)) => {
                    let Some((plate, text)) = chips.get(*at) else {
                        continue;
                    };
                    chip_count += 1;
                    let chip = format!("{id}.chip.{chip_count}");
                    nodes.push(keyed(
                        inspect::node(&chip, "Chip", Some(id), plate, None, None),
                        format!("chip.{chip_count}"),
                    ));
                    nodes.push(keyed(
                        inspect::typeset_node(&format!("{chip}.label"), "Label", &chip, text),
                        format!("chip.{chip_count}.label"),
                    ));
                }
                (BarItem::Button(spec), Slot::Text(at)) => {
                    let Some(button) = buttons.get(*at) else {
                        continue;
                    };
                    button_count += 1;
                    let node_id = format!("{id}.button.{}", spec.id);
                    let mut node = inspect::node(
                        &node_id,
                        "BarButton",
                        Some(id),
                        button,
                        Some(button.isEnabled()),
                        None,
                    );
                    node.facts.selected = Some(state.selected.as_deref() == Some(&spec.id));
                    nodes.push(keyed(node, format!("button.{button_count}")));
                    nodes.push(keyed(
                        inspect::typeset_node(
                            &format!("{node_id}.label"),
                            "Label",
                            &node_id,
                            button.label(),
                        ),
                        format!("button.{button_count}.label"),
                    ));
                    for (place, key) in keys.get(*at).into_iter().flatten().enumerate() {
                        nodes.push(key.node(&format!("{node_id}.key.{}", place + 1), &node_id));
                    }
                }
                (BarItem::Button(spec), Slot::Icon(at)) => {
                    let Some(button) = icons.get(*at) else {
                        continue;
                    };
                    button_count += 1;
                    let node_id = format!("{id}.button.{}", spec.id);
                    let mut node = inspect::node(
                        &node_id,
                        "BarButton",
                        Some(id),
                        button,
                        Some(button.isEnabled()),
                        None,
                    );
                    node.facts.selected = Some(state.selected.as_deref() == Some(&spec.id));
                    nodes.push(keyed(node, format!("button.{button_count}")));
                    if let Some(icon) = spec.icon.as_deref()
                        && let Some(image) = inspect::button_image(
                            &format!("{node_id}.icon"),
                            &node_id,
                            button,
                            icon,
                        )
                    {
                        nodes.push(keyed(image, format!("button.{button_count}.icon")));
                    }
                }
                _ => {}
            }
        }
        if !parts.cursor.isHidden() {
            let node = inspect::node(
                &format!("{id}.cursor"),
                "Cursor",
                Some(id),
                &parts.cursor,
                None,
                None,
            );
            nodes.push(match parts.cursor.layer() {
                Some(ring) => node.with_ring_layer(&ring),
                None => node,
            });
        }
        nodes
    }

    /// Части по состоянию: виды берутся из запаса, лишние прячутся, плашки клавиш собираются
    /// заново.
    fn show_state(&self) {
        let view = self.view.view();
        let mtm = view.mtm();
        let parts = view.ivars();
        let state = self.view.rust().state.borrow();
        view.setAccessibilityLabel(Some(&NSString::from_str(&state.label)));
        {
            let mut texts = parts.texts.borrow_mut();
            while texts.len() < state.crumbs.len() {
                let field = single(mtm);
                parts.crumbs.addSubview(&field);
                texts.push(field);
            }
            for (index, field) in texts.iter().enumerate() {
                field.setHidden(index >= state.crumbs.len());
            }
            let mut separators = parts.separators.borrow_mut();
            let joints = state.crumbs.len().saturating_sub(1);
            while separators.len() < joints {
                let field = single(mtm);
                parts.crumbs.addSubview(&field);
                separators.push(field);
            }
            for (index, field) in separators.iter().enumerate() {
                field.setHidden(index >= joints);
            }
        }
        let mut chips = parts.chips.borrow_mut();
        let mut buttons = parts.buttons.borrow_mut();
        let mut icons = parts.icons.borrow_mut();
        let mut keys = parts.keys.borrow_mut();
        for badge in keys.iter().flatten() {
            badge.view().removeFromSuperview();
        }
        keys.clear();
        let mut slots = Vec::new();
        let (mut chip_at, mut text_at, mut icon_at) = (0, 0, 0);
        for (index, item) in state.items.iter().enumerate() {
            let tag = isize::try_from(index).unwrap_or(isize::MAX);
            match item {
                BarItem::Grow => slots.push(Slot::Grow),
                BarItem::Chip { text } => {
                    if chips.len() <= chip_at {
                        let chip = new_chip(mtm);
                        view.addSubview(&chip.0);
                        chips.push(chip);
                    }
                    let (plate, field) = &chips[chip_at];
                    plate.setHidden(false);
                    name_chip(plate, field, text);
                    slots.push(Slot::Chip(chip_at));
                    chip_at += 1;
                }
                BarItem::Button(spec) if spec.title.is_empty() => {
                    if icons.len() <= icon_at {
                        let button = IconButton::new(mtm, false);
                        bind(&button, view);
                        view.addSubview(&button);
                        icons.push(button);
                    }
                    let button = &icons[icon_at];
                    button.setHidden(false);
                    button.setTag(tag);
                    button.describe(
                        spec.icon.as_deref().unwrap_or_default(),
                        ONLY_ICON,
                        &spec.tip,
                        &spec.tip,
                        &spec.tip,
                    );
                    slots.push(Slot::Icon(icon_at));
                    icon_at += 1;
                }
                BarItem::Button(spec) => {
                    if buttons.len() <= text_at {
                        let button = PushButton::with_focus(mtm, &spec.title, false);
                        bind(&button, view);
                        view.addSubview(&button);
                        buttons.push(button);
                    }
                    let button = &buttons[text_at];
                    button.setHidden(false);
                    button.setTag(tag);
                    let badges = dress_small(button, spec);
                    while keys.len() < text_at {
                        keys.push(Vec::new());
                    }
                    keys.push(badges);
                    slots.push(Slot::Text(text_at));
                    text_at += 1;
                }
            }
        }
        for (plate, _) in chips.iter().skip(chip_at) {
            plate.setHidden(true);
        }
        for button in buttons.iter().skip(text_at) {
            button.setHidden(true);
        }
        for button in icons.iter().skip(icon_at) {
            button.setHidden(true);
        }
        parts.slots.replace(slots);
        drop((chips, buttons, icons, keys, state));
        self.apply_theme();
    }

    /// Шрифты, цвета и набор по теме; затем части встают на место.
    fn apply_theme(&self) {
        let view = self.view.view();
        let model = self.view.rust();
        let theme = model.theme.get();
        let state = model.state.borrow();
        let parts = view.ivars();
        // SAFETY: веса шрифта — неизменяемые константы AppKit.
        let (regular, medium) = unsafe { (NSFontWeightRegular, NSFontWeightMedium) };
        let set = |field: &NSTextField, text: &str, font: &NSFont, color| {
            let color = layer::ns_color(color);
            field.setFont(Some(font));
            field.setTextColor(Some(&color));
            // Набор без абзаца: однострочное поле обрезает его, а не переносит.

            field.setAttributedStringValue(&style::typeset_text(text, font, &color, 0.0));
        };
        let body = NSFont::systemFontOfSize_weight(theme.metrics.font.body, regular);
        let current = NSFont::systemFontOfSize_weight(theme.metrics.font.body, medium);

        let last = state.crumbs.len().saturating_sub(1);
        for (index, (field, text)) in parts.texts.borrow().iter().zip(&state.crumbs).enumerate() {
            // `.crumb span:last-child { color: var(--text); font-weight: 500 }`.
            if index == last {
                set(field, text, &current, theme.colors.text);
            } else {
                set(field, text, &body, theme.colors.text_2);
            }
        }
        for field in parts.separators.borrow().iter() {
            set(field, SEPARATOR, &body, theme.colors.text_3);
        }
        let slots = parts.slots.borrow();
        let chips = parts.chips.borrow();
        let buttons = parts.buttons.borrow();
        let icons = parts.icons.borrow();
        let keys = parts.keys.borrow();
        for (item, slot) in state.items.iter().zip(slots.iter()) {
            match (item, slot) {
                (BarItem::Chip { text }, Slot::Chip(at)) => {
                    if let Some((plate, field)) = chips.get(*at) {
                        paint_chip(plate, field, text, &theme);
                    }
                }
                (BarItem::Button(spec), Slot::Text(at)) => {
                    if let Some(button) = buttons.get(*at) {
                        paint_small(
                            button,
                            spec.kind,
                            keys.get(*at).map_or(&[], Vec::as_slice),
                            &theme,
                        );
                    }
                }
                (BarItem::Button(spec), Slot::Icon(at)) => {
                    if let Some(button) = icons.get(*at) {
                        // `.btn.only` красит значок `--text-3`, фона у плоской кнопки в покое нет.
                        let paint = button_paint(
                            spec.kind,
                            ButtonPress::Rest,
                            true,
                            theme.colors.panel,
                            &theme.colors,
                        );
                        button.setContentTintColor(Some(&layer::ns_color(theme.colors.text_3)));
                        button.setWantsLayer(true);
                        if let Some(fill) = button.layer() {
                            without_actions(|| {
                                match paint.fill {
                                    Some(color) => layer::set_fill(&fill, color),
                                    None => fill.setBackgroundColor(None),
                                }
                                layer::set_line(
                                    &fill,
                                    paint.line.map(|color| (color, theme.metrics.line)),
                                );
                                layer::set_radius(&fill, theme.metrics.radius.control);
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(ring) = parts.cursor.layer() {
            without_actions(|| {
                ring.setBackgroundColor(None);
                layer::set_line(&ring, Some((theme.colors.accent_nav_line, CURSOR_WIDTH)));
                layer::set_radius(
                    &ring,
                    theme.metrics.radius.control + CURSOR_OFFSET + CURSOR_WIDTH,
                );
            });
        }
        drop((slots, chips, buttons, icons, keys, state));
        view.place();
    }
}

/// Место набора поля в строке `frame`: по середине её высоты высотой самого поля.
pub(crate) fn centered(field: &NSTextField, frame: Frame) -> Frame {
    let height = field.intrinsicContentSize().height;
    Frame::new(
        frame.x,
        frame.y + (frame.height - height) / 2.0,
        frame.width,
        height,
    )
}

/// Плашка `.chip`: подложка и подпись в ней.
pub(crate) fn new_chip(mtm: MainThreadMarker) -> (Retained<NSView>, Retained<NSTextField>) {
    let plate = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
    layered(&plate);
    let field = single(mtm);
    plate.addSubview(&field);
    (plate, field)
}

/// Подпись плашки и её AX-имя.
pub(crate) fn name_chip(plate: &NSView, field: &NSTextField, text: &str) {
    field.setStringValue(&NSString::from_str(text));
    plate.setAccessibilityElement(true);
    plate.setAccessibilityLabel(Some(&NSString::from_str(text)));
}

/// Плашка по теме: `chrome-press`, подпись `text-2` кеглем `t-sm`.
pub(crate) fn paint_chip(plate: &NSView, field: &NSTextField, text: &str, theme: &AppTheme) {
    // SAFETY: вес шрифта — неизменяемая константа AppKit.
    let regular = unsafe { NSFontWeightRegular };
    let font = NSFont::systemFontOfSize_weight(theme.metrics.font.small, regular);
    let color = layer::ns_color(theme.colors.text_2);
    field.setFont(Some(&font));
    field.setTextColor(Some(&color));
    field.setAttributedStringValue(&style::spaced_text(text, &font, &color, 0.0));
    if let Some(fill) = plate.layer() {
        without_actions(|| {
            layer::set_fill(&fill, theme.colors.chrome_press);
            layer::set_radius(&fill, theme.metrics.radius.pill.min(CHIP_HEIGHT / 2.0));
        });
    }
}

/// Ширина плашки по набору её подписи.
pub(crate) fn chip_typeset_width(field: &NSTextField) -> f64 {
    chip_width(field.font().map_or(0.0, |font| {
        style::typeset_width(&field.stringValue().to_string(), &font)
    }))
}

/// Подпись плашки шириной `width` встаёт по середине её высоты.
pub(crate) fn place_chip(plate: &NSView, field: &NSTextField, width: f64) {
    let text = Frame::new(CHIP_PAD, 0.0, width - 2.0 * CHIP_PAD, CHIP_HEIGHT);
    field.setFrame(style::label_field_rect(plate, centered(field, text)));
}

/// Малая кнопка `.btn.small` по описанию: подпись, AX-имя, подсказка и плашки клавиш за подписью.
pub(crate) fn dress_small(button: &PushButton, spec: &BarButton) -> Vec<KeyMark> {
    let title = NSString::from_str(&spec.title);
    button.label().setStringValue(&title);
    button.setAccessibilityLabel(Some(&title));
    let help = if spec.keys.is_empty() {
        spec.tip.clone()
    } else {
        spec.keys.join(" ")
    };
    button.set_hint(&spec.tip, &help);
    let badges: Vec<KeyMark> = key_badges(&spec.keys)
        .iter()
        .map(|text| KeyMark::new(button.mtm(), text, spec.kind))
        .collect();
    for badge in &badges {
        button.addSubview(badge.view());
    }
    badges
}

/// Малая кнопка по теме. Кнопка берёт фон своей поверхности: она стоит в плитке панели.
pub(crate) fn paint_small(
    button: &PushButton,
    kind: ButtonKind,
    keys: &[KeyMark],
    theme: &AppTheme,
) {
    let paint = button_paint(
        kind,
        ButtonPress::Rest,
        true,
        theme.colors.panel,
        &theme.colors,
    );
    button.apply_sized(&paint, theme, ButtonSize::Small);
    for mark in keys {
        mark.apply_theme(
            &theme.colors,
            paint.text,
            theme.metrics.font.small,
            theme.metrics.line_height.body,
        );
    }
}

/// Ширина малой кнопки с подписью шириной `title` и плашками клавиш `keys`.
pub(crate) fn small_width(kind: ButtonKind, title: f64, keys: &[KeyMark]) -> f64 {
    let badges: Vec<f64> = keys.iter().map(KeyMark::width).collect();
    sized_button_width(ButtonSize::Small, kind, title, keys_width(&badges))
}

/// Подпись и плашки клавиш внутри поставленной малой кнопки.
pub(crate) fn place_small(button: &PushButton, kind: ButtonKind, title: NSSize, keys: &[KeyMark]) {
    let height = ButtonSize::Small.height();
    let start = ButtonSize::Small.pad() + BUTTON_BORDER;
    let typeset = Frame::new(
        start,
        (height - title.height) / 2.0,
        title.width,
        title.height,
    );
    button
        .label()
        .setFrame(style::label_field_rect(button, typeset));
    let margin = match kind {
        ButtonKind::Primary => PRIMARY_KEY_MARGIN,
        ButtonKind::Plain | ButtonKind::Danger | ButtonKind::Flat => 0.0,
    };
    let mut x = start + title.width + KEY_GAP + margin;
    for badge in keys {
        badge.place(button, x, height);
        x += badge.width() + KEYS_GAP;
    }
}

/// Поле подписи в одну строку, набор за краем обрезается.
pub(crate) fn single(mtm: MainThreadMarker) -> Retained<NSTextField> {
    let field = label(mtm);
    field.setLineBreakMode(NSLineBreakMode::ByClipping);
    field.setMaximumNumberOfLines(1);
    field
}

/// Кнопка шлёт нажатие строке: цель — вид строки, кнопка — его подвид и живёт не дольше него.
fn bind(control: &NSControl, bar: &BarView) {
    // SAFETY: цель — вид строки, кнопка — его подвид и живёт не дольше строки; селектор объявлен
    // у класса строки с сигнатурой действия контрола.
    unsafe {
        control.setTarget(Some(bar));
        control.setAction(Some(sel!(barAction:)));
    }
}

struct BarIvars {
    _live: Live,
    owner: Callback<BarModel>,
    /// Крошки: набор за их краем обрезан.
    crumbs: Retained<NSView>,
    texts: RefCell<Vec<Retained<NSTextField>>>,
    separators: RefCell<Vec<Retained<NSTextField>>>,
    chips: RefCell<Vec<(Retained<NSView>, Retained<NSTextField>)>>,
    buttons: RefCell<Vec<Retained<PushButton>>>,
    icons: RefCell<Vec<Retained<IconButton>>>,
    /// Плашки клавиш кнопок с подписью по их месту в запасе.
    keys: RefCell<Vec<Vec<KeyMark>>>,
    /// Вид каждой части по порядку состояния.
    slots: RefCell<Vec<Slot>>,
    /// Линия курсора кнопки.
    cursor: Retained<NSView>,
    /// Кадры кнопок по их id последней раскладки.
    placed: RefCell<Vec<(String, Frame)>>,
    height: Cell<f64>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioCrumbBar"]
    #[ivars = BarIvars]
    struct BarView;

    impl BarView {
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
        // кнопка строки, её метка — место части в состоянии.
        #[unsafe(method(barAction:))]
        fn bar_action(&self, sender: Option<&AnyObject>) {
            let Some(control) = sender.and_then(|sender| sender.downcast_ref::<NSControl>()) else {
                return;
            };
            let Ok(index) = usize::try_from(control.tag()) else {
                return;
            };
            self.ivars().owner.call(|model| {
                let id = match model.state.borrow().items.get(index) {
                    Some(BarItem::Button(button)) => button.id.clone(),
                    Some(BarItem::Chip { .. } | BarItem::Grow) | None => return,
                };
                (model.on_intent)(CrumbBarIntent::Press { id });
            });
        }
    }
);

impl BarView {
    fn new(mtm: MainThreadMarker, owner: Callback<BarModel>) -> Retained<BarView> {
        let crumbs = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        crumbs.setClipsToBounds(true);
        let cursor = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        layered(&cursor);
        cursor.setHidden(true);
        let this = BarView::alloc(mtm).set_ivars(BarIvars {
            _live: BAR_VIEW.live(),
            owner,
            crumbs,
            texts: RefCell::new(Vec::new()),
            separators: RefCell::new(Vec::new()),
            chips: RefCell::new(Vec::new()),
            buttons: RefCell::new(Vec::new()),
            icons: RefCell::new(Vec::new()),
            keys: RefCell::new(Vec::new()),
            slots: RefCell::new(Vec::new()),
            cursor,
            placed: RefCell::new(Vec::new()),
            height: Cell::new(2.0 * PAD_Y),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<BarView> = unsafe {
            msg_send![super(this), initWithFrame: NSRect::new(NSPoint::ZERO, NSSize::new(2.0 * PAD_X, 2.0 * PAD_Y))]
        };
        let parts = view.ivars();
        view.addSubview(&parts.crumbs);
        view.addSubview(&parts.cursor);
        view.setAccessibilityElement(true);
        // SAFETY: роль доступности — неизменяемая константа AppKit.
        view.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
        view
    }

    /// Части по [`crumb_bar_layout`] для текущего размера.
    fn place(&self) {
        let parts = self.ivars();
        let Some((theme, state)) = parts
            .owner
            .call(|model| (model.theme.get(), model.state.borrow().clone()))
        else {
            return;
        };
        // Ширина набора самого поля, со всеми его атрибутами: место по одному шрифту может
        // оказаться уже набора и обрезать крошку.
        let width_of = |field: &NSTextField| {
            if field.stringValue().length() == 0 {
                0.0
            } else {
                objc2_app_kit::NSAttributedStringNSStringDrawing::size(
                    &*field.attributedStringValue(),
                )
                .width
            }
        };
        let texts = parts.texts.borrow();
        let crumb_widths: Vec<f64> = texts
            .iter()
            .take(state.crumbs.len())
            .map(|field| width_of(field))
            .collect();
        let separator = parts
            .separators
            .borrow()
            .first()
            .map_or(0.0, |field| width_of(field));
        let slots = parts.slots.borrow();
        let chips = parts.chips.borrow();
        let buttons = parts.buttons.borrow();
        let keys = parts.keys.borrow();
        let titles: Vec<NSSize> = buttons.iter().map(|button| button.title_size()).collect();
        let sizes: Vec<BarSize> = state
            .items
            .iter()
            .zip(slots.iter())
            .map(|(item, slot)| match (item, slot) {
                (BarItem::Chip { .. }, Slot::Chip(at)) => BarSize::Fixed {
                    width: chips
                        .get(*at)
                        .map_or(0.0, |(_, field)| chip_typeset_width(field)),
                    height: CHIP_HEIGHT,
                },
                (BarItem::Button(spec), Slot::Text(at)) => BarSize::Fixed {
                    width: small_width(
                        spec.kind,
                        titles.get(*at).map_or(0.0, |title| title.width),
                        keys.get(*at).map_or(&[], Vec::as_slice),
                    ),
                    height: ButtonSize::Small.height(),
                },
                (BarItem::Button(_), Slot::Icon(_)) => BarSize::Fixed {
                    width: ONLY_SIDE,
                    height: ONLY_SIDE,
                },
                _ => BarSize::Grow,
            })
            .collect();
        let line = theme.metrics.line_height.body;
        let frames = crumb_bar_layout(
            self.bounds().size.width,
            &crumb_widths,
            separator,
            line,
            &sizes,
            state.wrap,
        );
        parts.height.set(frames.height);
        let aligned = |host: &NSView, frame: Frame| {
            host.backingAlignedRect_options(
                ns_rect(frame),
                NSAlignmentOptions::AlignAllEdgesNearest,
            )
        };
        parts.crumbs.setFrame(aligned(self, frames.crumbs));
        let separators = parts.separators.borrow();
        let mut fields = Vec::new();
        for (index, field) in texts.iter().take(state.crumbs.len()).enumerate() {
            if index > 0
                && let Some(separator) = separators.get(index - 1)
            {
                fields.push(separator);
            }
            fields.push(field);
        }
        for (field, frame) in fields.into_iter().zip(&frames.crumb_parts) {
            field.setFrame(style::label_field_rect(
                &parts.crumbs,
                centered(field, *frame),
            ));
        }
        let icons = parts.icons.borrow();
        let mut placed = Vec::new();
        for ((item, slot), frame) in state.items.iter().zip(slots.iter()).zip(&frames.items) {
            match (item, slot) {
                (BarItem::Chip { .. }, Slot::Chip(at)) => {
                    if let Some((plate, field)) = chips.get(*at) {
                        plate.setFrame(aligned(self, *frame));
                        place_chip(plate, field, frame.width);
                    }
                }
                (BarItem::Button(spec), Slot::Text(at)) => {
                    let Some(button) = buttons.get(*at) else {
                        continue;
                    };
                    button.setFrame(aligned(self, *frame));
                    placed.push((spec.id.clone(), *frame));
                    place_small(
                        button,
                        spec.kind,
                        titles.get(*at).copied().unwrap_or(NSSize::ZERO),
                        keys.get(*at).map_or(&[], Vec::as_slice),
                    );
                }
                (BarItem::Button(spec), Slot::Icon(at)) => {
                    if let Some(button) = icons.get(*at) {
                        button.setFrame(aligned(self, *frame));
                        placed.push((spec.id.clone(), *frame));
                    }
                }
                _ => {}
            }
        }
        parts.placed.replace(placed);
        drop((texts, separators, slots, chips, buttons, icons, keys));
        self.place_cursor();
    }

    /// Линия курсора вокруг кнопки под курсором владельца, пока последний ввод — клавиатура.
    fn place_cursor(&self) {
        let parts = self.ivars();
        let selected = parts.owner.call(|model| {
            let state = model.state.borrow();
            state
                .selected
                .clone()
                .filter(|id| model.keyboard.get() && state.button(id).is_some())
        });
        let frame = selected.flatten().and_then(|id| {
            parts
                .placed
                .borrow()
                .iter()
                .find(|(placed, _)| *placed == id)
                .map(|(_, frame)| *frame)
        });
        without_actions(|| match frame {
            Some(frame) => {
                let out = CURSOR_OFFSET + CURSOR_WIDTH;
                parts.cursor.setFrame(ns_rect(Frame::new(
                    frame.x - out,
                    frame.y - out,
                    frame.width + 2.0 * out,
                    frame.height + 2.0 * out,
                )));
                parts.cursor.setHidden(false);
            }
            None => parts.cursor.setHidden(true),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(width: f64, height: f64) -> BarSize {
        BarSize::Fixed { width, height }
    }

    /// Крошки: наборы через разделитель с промежутками 5.
    #[test]
    fn crumbs_join_their_texts_with_separators() {
        assert_eq!(crumbs_width(&[40.0, 30.0, 20.0], 5.0), 90.0 + 2.0 * 15.0);
        assert_eq!(crumbs_width(&[40.0], 5.0), 40.0);
        assert_eq!(crumbs_width(&[], 5.0), 0.0);
        let frames = crumb_bar_layout(400.0, &[40.0, 30.0], 5.0, 18.0, &[], true);
        assert_eq!(
            frames.crumb_parts,
            [
                Frame::new(0.0, 0.0, 40.0, 18.0),
                Frame::new(45.0, 0.0, 5.0, 18.0),
                Frame::new(55.0, 0.0, 30.0, 18.0),
            ]
        );
    }

    /// Одна строка: поля 10 и 8, части через 6 по середине строки высотой 22, растяжка забирает
    /// свободное место и сама занимает два промежутка.
    #[test]
    fn grow_pushes_the_following_parts_to_the_right_edge() {
        let items = [
            fixed(50.0, 20.0),
            BarSize::Grow,
            fixed(60.0, 22.0),
            fixed(22.0, 22.0),
        ];
        let frames = crumb_bar_layout(400.0, &[100.0], 5.0, 18.0, &items, true);
        assert_eq!(frames.crumbs, Frame::new(10.0, 10.0, 100.0, 18.0));
        assert_eq!(frames.items[0], Frame::new(116.0, 9.0, 50.0, 20.0));
        // Свободно: 380 − (100 + 50 + 0 + 60 + 22 + 4 · 6) = 124.
        assert_eq!(frames.items[1], Frame::new(172.0, 8.0, 124.0, 22.0));
        assert_eq!(frames.items[2], Frame::new(302.0, 8.0, 60.0, 22.0));
        assert_eq!(frames.items[3], Frame::new(368.0, 8.0, 22.0, 22.0));
        assert_eq!(frames.items[3].x + 22.0, 390.0, "у правого поля");
        assert_eq!(frames.height, 38.0);
    }

    /// Частям, которым нет места, — следующая строка через промежуток 6; растяжка забирает место
    /// только своей строки, части следующей стоят от левого поля.
    #[test]
    fn parts_wrap_into_lines_and_the_grow_stays_on_its_line() {
        let items = [BarSize::Grow, fixed(80.0, 22.0), fixed(80.0, 22.0)];
        let frames = crumb_bar_layout(220.0, &[100.0], 5.0, 18.0, &items, true);
        // Место 200: крошки, растяжка и первая кнопка — 100 + 0 + 80 + 2 · 6 = 192.
        assert_eq!(frames.items[0], Frame::new(116.0, 8.0, 8.0, 22.0));
        assert_eq!(frames.items[1], Frame::new(130.0, 8.0, 80.0, 22.0));
        assert_eq!(frames.items[2], Frame::new(10.0, 36.0, 80.0, 22.0));
        assert_eq!(frames.height, 8.0 + 22.0 + 6.0 + 22.0 + 8.0);
    }

    /// Без переноса нехватку места забирают крошки, кнопки ширины не теряют.
    #[test]
    fn crumbs_shrink_when_the_line_cannot_wrap() {
        let items = [BarSize::Grow, fixed(120.0, 22.0)];
        let frames = crumb_bar_layout(200.0, &[150.0], 5.0, 18.0, &items, false);
        // Место 180: 150 + 0 + 120 + 12 = 282, крошки теряют 102.
        assert_eq!(frames.crumbs, Frame::new(10.0, 10.0, 48.0, 18.0));
        assert_eq!(frames.items[0].width, 0.0);
        assert_eq!(frames.items[1], Frame::new(70.0, 8.0, 120.0, 22.0));
        assert_eq!(frames.height, 38.0);
        // Крошки шире места и одни в строке с переносом: сжаты до места.
        let frames = crumb_bar_layout(100.0, &[150.0], 5.0, 18.0, &[fixed(40.0, 22.0)], true);
        assert_eq!(frames.crumbs.width, 80.0);
        assert_eq!(frames.items[0], Frame::new(10.0, 32.0, 40.0, 22.0));
    }

    /// Плашка: набор и поля 7; плашки клавиш — через 3.
    #[test]
    fn chip_and_keys_count_their_paddings_and_gaps() {
        assert_eq!(chip_width(40.0), 54.0);
        assert_eq!(keys_width(&[]), None);
        assert_eq!(keys_width(&[17.0]), Some(17.0));
        assert_eq!(keys_width(&[41.5, 17.0]), Some(61.5));
    }
}
