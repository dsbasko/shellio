//! Баннер `.banner` прототипа (`K.banner`, `app.css:282`–`:290`): заливка тона (`info-tint`,
//! `ok-tint`, `wait-tint`, `err-tint`), линия `line` снизу, поле 8 сверху и снизу и 12 по бокам,
//! промежуток 9. Слева значок тона 15 на точку ниже верха (`info` цветом `nav-line`, `check` —
//! `ok`, `warn` — `warn` у ожидания и `err` у ошибки), затем столбик: заголовок кеглем `t-body`
//! весом 600 цветом `text` и текст кеглем `t-sm` строками `lh-sm` цветом `text-2`; оба переносятся
//! по словам. Справа малые кнопки через 6. Части прижаты к верху (`align-items: flex-start`), высота
//! — по самой высокой части.
//!
//! Чистая часть — раскладка [`banner_layout`] и ключи частей; вид — [`Banner`]: нажатие кнопки
//! отдаёт [`BannerIntent::Press`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSControl, NSFont, NSFontWeightRegular,
    NSFontWeightSemibold, NSImageView, NSLineBreakMode, NSResponder, NSTextAlignment, NSTextField,
    NSView,
};
use objc2_foundation::{NSObject, NSRect, NSSize, NSString};
use shellio_theme::{AppTheme, Colors, Srgb8};

use crate::app::App;
use crate::button::{PushButton, SMALL_BUTTON_HEIGHT};
use crate::chrome_bar::Frame;
use crate::counters::{Live, counter};
use crate::crumb_bar::{BarButton, dress_small, paint_small, place_small, small_width};
use crate::icon;
use crate::inspect::{self, InspectNode};
use crate::key_badge::KeyMark;
use crate::layer::{self, without_actions};
use crate::own::Callback;
use crate::panel_stub::{label, layered, lined_text};
use crate::piece::ns_rect;
use crate::style;
use crate::toggle::PartKey;

counter!(BANNER_OWNER, Owner, "Banner");
counter!(BANNER_VIEW, Class, "ShellioBanner");

/// Поле баннера слева и справа (`.banner { padding: 8px 12px }`).
const PAD_X: f64 = 12.0;
/// Поле баннера сверху и снизу.
const PAD_Y: f64 = 8.0;
/// Промежуток значка, столбика и кнопок (`gap: 9px`).
const GAP: f64 = 9.0;
/// Значок тона и его сдвиг вниз (`margin-top: 1px`).
const ICON: f64 = 15.0;
const ICON_TOP: f64 = 1.0;
/// Промежуток кнопок справа (`.banner-a { gap: 6px }`).
const ACTIONS_GAP: f64 = 6.0;
/// Линия снизу (`border-bottom: 1px`).
const LINE: f64 = 1.0;

/// Тон баннера.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BannerTone {
    Info,
    Ok,
    Wait,
    Err,
}

impl BannerTone {
    /// Значок тона (`K.banner`).
    #[must_use]
    pub fn icon(self) -> &'static str {
        match self {
            BannerTone::Info => "info",
            BannerTone::Ok => "check",
            BannerTone::Wait | BannerTone::Err => "warn",
        }
    }

    /// Заливка баннера.
    #[must_use]
    pub fn fill(self, colors: &Colors) -> Srgb8 {
        match self {
            BannerTone::Info => colors.status_info_tint,
            BannerTone::Ok => colors.status_ok_tint,
            BannerTone::Wait => colors.status_wait_tint,
            BannerTone::Err => colors.status_error_tint,
        }
    }

    /// Цвет значка.
    #[must_use]
    pub fn ink(self, colors: &Colors) -> Srgb8 {
        match self {
            BannerTone::Info => colors.accent_nav_line,
            BannerTone::Ok => colors.status_ok,
            BannerTone::Wait => colors.status_warn,
            BannerTone::Err => colors.status_error,
        }
    }
}

/// Что показывает баннер.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BannerState {
    pub tone: BannerTone,
    pub title: String,
    /// Текст под заголовком; `None` — только заголовок.
    pub text: Option<String>,
    /// Малые кнопки справа по порядку.
    pub actions: Vec<BarButton>,
}

/// Намерение баннера. Вызывается на главном потоке изнутри AppKit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BannerIntent {
    /// Кнопка с id `id`.
    Press { id: String },
}

/// Места частей баннера в точках баннера с началом сверху слева.
#[derive(Debug, Clone, PartialEq)]
pub struct BannerFrames {
    pub icon: Frame,
    pub title: Frame,
    pub text: Option<Frame>,
    pub actions: Vec<Frame>,
    /// Линия снизу.
    pub line: Frame,
    pub height: f64,
}

fn actions_width(actions: &[f64]) -> Option<f64> {
    (!actions.is_empty())
        .then(|| actions.iter().sum::<f64>() + ACTIONS_GAP * (actions.len() - 1) as f64)
}

/// Ширина столбика текста баннера шириной `width` с кнопками шириной `actions`.
#[must_use]
pub fn banner_text_room(width: f64, actions: &[f64]) -> f64 {
    let start = PAD_X + ICON + GAP;
    let end = width - PAD_X - actions_width(actions).map_or(0.0, |width| width + GAP);
    (end - start).max(0.0)
}

/// Части баннера шириной `width`: заголовок высотой `title`, текст высотой `text`, кнопки шириной
/// `actions`; высота — поле, самая высокая из частей и линия.
#[must_use]
pub fn banner_layout(width: f64, title: f64, text: Option<f64>, actions: &[f64]) -> BannerFrames {
    let x = PAD_X + ICON + GAP;
    let room = banner_text_room(width, actions);
    let mut at = width - PAD_X - actions_width(actions).unwrap_or_default();
    let action_frames = actions
        .iter()
        .map(|action| {
            let frame = Frame::new(at, PAD_Y, *action, SMALL_BUTTON_HEIGHT);
            at += action + ACTIONS_GAP;
            frame
        })
        .collect();
    let column = title + text.unwrap_or_default();
    let buttons = if actions.is_empty() {
        0.0
    } else {
        SMALL_BUTTON_HEIGHT
    };
    let height = 2.0 * PAD_Y + column.max(ICON_TOP + ICON).max(buttons) + LINE;
    BannerFrames {
        icon: Frame::new(PAD_X, PAD_Y + ICON_TOP, ICON, ICON),
        title: Frame::new(x, PAD_Y, room, title),
        text: text.map(|text| Frame::new(x, PAD_Y + title, room, text)),
        actions: action_frames,
        line: Frame::new(0.0, height - LINE, width.max(0.0), LINE),
        height,
    }
}

/// Узлы баннера: сам баннер `Banner` с ключом `ck`, значок `.icon`, заголовок `.title`, текст
/// `.text`; кнопки `<id>.action.<id кнопки>` с ключами `<ck>.action.<n>` по порядку и подписями
/// `.label`.
pub(crate) fn banner_keys(id: &str, ck: Option<&str>, state: &BannerState) -> Vec<PartKey> {
    let mut parts = vec![("icon", "Icon"), ("title", "Label")];
    if state.text.is_some() {
        parts.push(("text", "Label"));
    }
    let mut keys = PartKey::parts(id, ck, "Banner", &parts);
    for (n, action) in state.actions.iter().enumerate() {
        let node = format!("{id}.action.{}", action.id);
        let key = ck.map(|ck| format!("{ck}.action.{}", n + 1));
        keys.push(PartKey {
            id: node.clone(),
            class: "BannerButton",
            ck: key.clone(),
        });
        keys.push(PartKey {
            id: format!("{node}.label"),
            class: "Label",
            ck: key.map(|key| format!("{key}.label")),
        });
    }
    keys
}

struct BannerModel {
    theme: Cell<AppTheme>,
    state: RefCell<BannerState>,
    on_intent: Box<dyn Fn(BannerIntent)>,
}

struct BannerIvars {
    _live: Live,
    owner: Callback<BannerModel>,
    icon: Retained<NSImageView>,
    title: Retained<NSTextField>,
    text: Retained<NSTextField>,
    line: Retained<NSView>,
    /// Кнопки по порядку состояния с плашками клавиш.
    buttons: RefCell<Vec<(Retained<PushButton>, Vec<KeyMark>)>>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioBanner"]
    #[ivars = BannerIvars]
    struct BannerView;

    impl BannerView {
        // SAFETY: селектор и результат — как у `isFlipped` NSView.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // SAFETY: селектор и аргумент — как у `resizeSubviewsWithOldSize:` NSView: новый размер
        // от владельца ставит части на место без ожидания прохода раскладки.
        #[unsafe(method(resizeSubviewsWithOldSize:))]
        fn resize_subviews_with_old_size(&self, old_size: NSSize) {
            // SAFETY: `resizeSubviewsWithOldSize:` у NSView с тем же размером.
            let _: () = unsafe { msg_send![super(self), resizeSubviewsWithOldSize: old_size] };
            self.place();
        }

        // SAFETY: действие AppKit: один аргумент-отправитель, результата нет. Отправитель —
        // кнопка баннера, её метка — место кнопки в состоянии.
        #[unsafe(method(bannerAction:))]
        fn banner_action(&self, sender: Option<&AnyObject>) {
            let Some(control) = sender.and_then(|sender| sender.downcast_ref::<NSControl>()) else {
                return;
            };
            let Ok(index) = usize::try_from(control.tag()) else {
                return;
            };
            self.ivars().owner.call(|model| {
                let id = model.state.borrow().actions.get(index).map(|action| action.id.clone());
                if let Some(id) = id {
                    (model.on_intent)(BannerIntent::Press { id });
                }
            });
        }
    }
);

/// Подпись `field` текстом `text` в столбике шириной `room` строками `line`: одной строкой, если
/// набор помещается, иначе с переносом по словам. Высота подписи.
fn fit_text(
    field: &NSTextField,
    text: &str,
    font: &NSFont,
    color: Srgb8,
    line: f64,
    room: f64,
) -> f64 {
    let ink = layer::ns_color(color);
    field.setFont(Some(font));
    field.setTextColor(Some(&ink));
    let wraps = style::typeset_width(text, font) > room;
    field.setMaximumNumberOfLines(if wraps { 0 } else { 1 });
    field.setLineBreakMode(if wraps {
        NSLineBreakMode::ByWordWrapping
    } else {
        NSLineBreakMode::ByClipping
    });
    if let Some(cell) = field.cell() {
        cell.setWraps(wraps);
    }
    if !wraps {
        field.setStringValue(&NSString::from_str(text));
        return line;
    }
    field.setAttributedStringValue(&lined_text(
        text,
        font,
        &ink,
        line,
        NSTextAlignment::Natural,
    ));
    style::wrapped_height(field, room + 2.0 * style::LABEL_INSET).max(line)
}

/// Подпись в месте `slot`: одна строка — по середине его высоты, перенос — во весь кадр.
fn place_text(host: &NSView, field: &NSTextField, slot: Frame) {
    let height = if field.maximumNumberOfLines() == 1 {
        field.fittingSize().height.ceil()
    } else {
        slot.height
    };
    let typeset = Frame::new(
        slot.x,
        slot.y + (slot.height - height) / 2.0,
        slot.width,
        height,
    );
    field.setFrame(style::label_field_rect(host, typeset));
}

impl BannerView {
    fn new(mtm: MainThreadMarker, owner: Callback<BannerModel>) -> Retained<BannerView> {
        let line = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        layered(&line);
        let this = BannerView::alloc(mtm).set_ivars(BannerIvars {
            _live: BANNER_VIEW.live(),
            owner,
            icon: NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO),
            title: label(mtm),
            text: label(mtm),
            line,
            buttons: RefCell::new(Vec::new()),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<BannerView> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        layered(&view);
        let parts = view.ivars();
        // Заголовок и текст — элементы доступности: VoiceOver читает баннер целиком.
        parts.title.setAccessibilityElement(true);
        parts.text.setAccessibilityElement(true);
        view.addSubview(&parts.icon);
        view.addSubview(&parts.title);
        view.addSubview(&parts.text);
        view.addSubview(&parts.line);
        view.setAccessibilityElement(true);
        // SAFETY: роль доступности — неизменяемая константа AppKit.
        view.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
        view
    }

    /// Кнопки по состоянию: лишние снимаются, недостающие заводятся, подписи и плашки — заново.
    fn show_buttons(&self, state: &BannerState) {
        let mut buttons = self.ivars().buttons.borrow_mut();
        while buttons.len() > state.actions.len() {
            if let Some((button, _)) = buttons.pop() {
                button.removeFromSuperview();
            }
        }
        while buttons.len() < state.actions.len() {
            // Кнопку ведут клавиши панели, фокус клавиатуры она не берёт, как кнопки строки крошек.
            let button = PushButton::with_focus(self.mtm(), "", false);
            button.setTag(buttons.len() as isize);
            // SAFETY: цель — вид баннера, кнопка — его подвид и живёт не дольше него; селектор
            // объявлен у класса баннера с сигнатурой действия контрола.
            unsafe {
                button.setTarget(Some(self));
                button.setAction(Some(sel!(bannerAction:)));
            }
            self.addSubview(&button);
            buttons.push((button, Vec::new()));
        }
        for ((button, keys), spec) in buttons.iter_mut().zip(&state.actions) {
            for mark in keys.drain(..) {
                mark.view().removeFromSuperview();
            }
            *keys = dress_small(button, spec);
        }
    }

    fn paint(&self) {
        let Some((theme, state)) = self
            .ivars()
            .owner
            .call(|model| (model.theme.get(), model.state.borrow().clone()))
        else {
            return;
        };
        let parts = self.ivars();
        let colors = &theme.colors;
        let ink = state.tone.ink(colors);
        let image = icon::colored(state.tone.icon(), ICON, ink, ink, &NSString::from_str(""));
        parts.icon.setImage(Some(&image));
        self.setAccessibilityLabel(Some(&NSString::from_str(&state.title)));
        without_actions(|| {
            if let Some(layer) = self.layer() {
                layer::set_fill(&layer, state.tone.fill(colors));
            }
            if let Some(layer) = parts.line.layer() {
                layer::set_fill(&layer, colors.line);
            }
        });
        for ((button, keys), spec) in parts.buttons.borrow().iter().zip(&state.actions) {
            paint_small(button, spec.kind, keys, &theme);
        }
        self.place();
    }

    /// Ширины кнопок по порядку.
    fn action_widths(&self, state: &BannerState) -> Vec<f64> {
        self.ivars()
            .buttons
            .borrow()
            .iter()
            .zip(&state.actions)
            .map(|((button, keys), spec)| small_width(spec.kind, button.title_size().width, keys))
            .collect()
    }

    /// Подписи по ширине `width` и раскладка частей.
    fn measure(&self, width: f64) -> Option<(BannerFrames, BannerState)> {
        let (theme, state) = self
            .ivars()
            .owner
            .call(|model| (model.theme.get(), model.state.borrow().clone()))?;
        let parts = self.ivars();
        let actions = self.action_widths(&state);
        let room = banner_text_room(width, &actions);
        // SAFETY: веса шрифта — неизменяемые константы AppKit.
        let (regular, semibold) = unsafe { (NSFontWeightRegular, NSFontWeightSemibold) };
        let sizes = &theme.metrics.font;
        let lines = &theme.metrics.line_height;
        let title = fit_text(
            &parts.title,
            &state.title,
            &NSFont::systemFontOfSize_weight(sizes.body, semibold),
            theme.colors.text,
            lines.body,
            room,
        );
        let text = state.text.as_deref().map(|text| {
            fit_text(
                &parts.text,
                text,
                &NSFont::systemFontOfSize_weight(sizes.small, regular),
                theme.colors.text_2,
                lines.small,
                room,
            )
        });
        parts.text.setHidden(text.is_none());
        Some((banner_layout(width, title, text, &actions), state))
    }

    fn place(&self) {
        let width = self.bounds().size.width;
        let Some((frames, state)) = self.measure(width) else {
            return;
        };
        let parts = self.ivars();
        without_actions(|| {
            parts.icon.setFrame(ns_rect(frames.icon));
            place_text(self, &parts.title, frames.title);
            if let Some(text) = frames.text {
                place_text(self, &parts.text, text);
            }
            parts.line.setFrame(ns_rect(frames.line));
            for (((button, keys), spec), frame) in parts
                .buttons
                .borrow()
                .iter()
                .zip(&state.actions)
                .zip(&frames.actions)
            {
                button.setFrame(ns_rect(*frame));
                place_small(button, spec.kind, button.title_size(), keys);
            }
        });
    }
}

/// Баннер на главном потоке. Владелец держит один на место и меняет его состояние.
pub struct Banner {
    view: Retained<BannerView>,
    model: Rc<BannerModel>,
    _live: Live,
}

impl Banner {
    /// Баннер по состоянию `state`; `on_intent` получает нажатия кнопок на главном потоке изнутри
    /// AppKit и не должен синхронно менять баннер.
    pub fn new(
        app: &App,
        theme: &AppTheme,
        state: BannerState,
        on_intent: impl Fn(BannerIntent) + 'static,
    ) -> Banner {
        let model = Rc::new(BannerModel {
            theme: Cell::new(*theme),
            state: RefCell::new(state.clone()),
            on_intent: Box::new(on_intent),
        });
        let view = BannerView::new(app.mtm(), Callback::new(&model, "Banner"));
        view.show_buttons(&state);
        view.paint();
        Banner {
            view,
            model,
            _live: BANNER_OWNER.live(),
        }
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        &self.view
    }

    #[must_use]
    pub fn state(&self) -> BannerState {
        self.model.state.borrow().clone()
    }

    pub fn set_state(&self, state: &BannerState) {
        if *self.model.state.borrow() == *state {
            return;
        }
        self.model.state.replace(state.clone());
        self.view.show_buttons(state);
        self.view.paint();
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        if self.model.theme.get() == *theme {
            return;
        }
        self.model.theme.set(*theme);
        self.view.paint();
    }

    /// Прячет или показывает баннер без неявных анимаций.
    pub fn set_hidden(&self, hidden: bool) {
        if self.view.isHidden() != hidden {
            without_actions(|| self.view.setHidden(hidden));
        }
    }

    /// Высота баннера шириной `width` с переносом заголовка и текста.
    #[must_use]
    pub fn height(&self, width: f64) -> f64 {
        self.view
            .measure(width)
            .map_or(0.0, |(frames, _)| frames.height)
    }

    /// Узлы `ui.inspect` по [`banner_keys`]: баннер с заливкой тона и линией снизу, AX-ролью и
    /// заголовком, значок с именем и размером, подписи с набором, кнопки с подписями.
    #[must_use]
    pub fn inspect_keyed(
        &self,
        id: &str,
        parent: Option<&str>,
        ck: Option<&str>,
    ) -> Vec<InspectNode> {
        let state = self.model.state.borrow();
        let theme = self.model.theme.get();
        let parts = self.view.ivars();
        let keys = banner_keys(id, ck, &state);
        let mut keys = keys.into_iter();
        let mut nodes = Vec::new();
        let Some(root) = keys.next() else {
            return nodes;
        };
        let mut node = inspect::node(&root.id, root.class, parent, &self.view, None, None)
            .with_line(&parts.line, style::Side::Bottom);
        node.facts.role = Some("AXGroup".to_owned());
        node.facts.label = Some(state.title.clone());
        nodes.push(root.keyed(node));
        if let Some(icon) = keys.next() {
            let ink = style::rgba(&layer::ns_color(state.tone.ink(&theme.colors)));
            nodes.push(icon.keyed(
                inspect::node(&icon.id, icon.class, Some(id), &parts.icon, None, None).with_icon(
                    state.tone.icon(),
                    ICON,
                    ink,
                ),
            ));
        }
        if let Some(title) = keys.next() {
            nodes.push(title.keyed(inspect::typeset_node(
                &title.id,
                title.class,
                id,
                &parts.title,
            )));
        }
        if state.text.is_some()
            && let Some(text) = keys.next()
        {
            nodes.push(text.keyed(inspect::typeset_node(&text.id, text.class, id, &parts.text)));
        }
        let buttons = parts.buttons.borrow();
        for (button, keyed) in buttons
            .iter()
            .map(|(button, _)| button)
            .zip(keys.collect::<Vec<_>>().chunks(2))
        {
            let [node_key, label_key] = keyed else {
                continue;
            };
            nodes.push(node_key.keyed(inspect::node(
                &node_key.id,
                node_key.class,
                Some(id),
                button,
                Some(button.isEnabled()),
                None,
            )));
            nodes.push(label_key.keyed(inspect::typeset_node(
                &label_key.id,
                label_key.class,
                &node_key.id,
                button.label(),
            )));
        }
        nodes
    }
}

#[cfg(test)]
mod tests {
    use shellio_theme::{Appearance, Cell as ThemeCell, Contrast};

    use super::*;
    use crate::button::ButtonKind;

    fn close() -> BarButton {
        BarButton {
            id: "dismiss".to_owned(),
            title: "Закрыть".to_owned(),
            icon: None,
            kind: ButtonKind::Plain,
            keys: Vec::new(),
            tip: "Закрыть".to_owned(),
        }
    }

    /// Баннер «Сохранено» в 600: значок 15 у поля 12 на точку ниже поля 8, столбик от 36 до
    /// промежутка 9 перед кнопкой у правого поля; высота — поле, столбик 18 + 16 и линия.
    #[test]
    fn layout_follows_the_banner_of_the_prototype() {
        let frames = banner_layout(600.0, 18.0, Some(16.0), &[64.0]);
        assert_eq!(frames.icon, Frame::new(12.0, 9.0, 15.0, 15.0));
        assert_eq!(frames.title, Frame::new(36.0, 8.0, 479.0, 18.0));
        assert_eq!(frames.text, Some(Frame::new(36.0, 26.0, 479.0, 16.0)));
        assert_eq!(frames.actions, [Frame::new(524.0, 8.0, 64.0, 22.0)]);
        assert_eq!(frames.height, 51.0);
        assert_eq!(frames.line, Frame::new(0.0, 50.0, 600.0, 1.0));
    }

    /// Без текста и кнопок высоту держит заголовок; перенесённый текст растит баннер; кнопки
    /// идут через 6 и держат высоту одного заголовка не меньше 22.
    #[test]
    fn height_follows_the_tallest_part() {
        let bare = banner_layout(400.0, 18.0, None, &[]);
        assert_eq!(bare.text, None);
        assert_eq!(bare.title.width, 352.0);
        assert_eq!(bare.height, 35.0);
        let wrapped = banner_layout(400.0, 18.0, Some(48.0), &[]);
        assert_eq!(wrapped.height, 2.0 * 8.0 + 66.0 + 1.0);
        let two = banner_layout(400.0, 18.0, None, &[50.0, 70.0]);
        assert_eq!(
            two.actions,
            [
                Frame::new(262.0, 8.0, 50.0, 22.0),
                Frame::new(318.0, 8.0, 70.0, 22.0)
            ]
        );
        assert_eq!(two.title.width, 400.0 - 36.0 - 12.0 - 126.0 - 9.0);
        assert_eq!(two.height, 39.0);
        assert_eq!(banner_text_room(30.0, &[64.0]), 0.0);
    }

    /// Тона: значок и цвет значка `K.banner`, заливка тона; у ожидания и ошибки значок `warn`.
    #[test]
    fn tones_take_their_icon_tint_and_ink() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let colors = AppTheme::for_cell(ThemeCell::new(appearance, Contrast::Normal)).colors;
            let table = [
                (
                    BannerTone::Info,
                    "info",
                    colors.status_info_tint,
                    colors.accent_nav_line,
                ),
                (
                    BannerTone::Ok,
                    "check",
                    colors.status_ok_tint,
                    colors.status_ok,
                ),
                (
                    BannerTone::Wait,
                    "warn",
                    colors.status_wait_tint,
                    colors.status_warn,
                ),
                (
                    BannerTone::Err,
                    "warn",
                    colors.status_error_tint,
                    colors.status_error,
                ),
            ];
            for (tone, icon, fill, ink) in table {
                assert_eq!(tone.icon(), icon);
                assert_eq!(tone.fill(&colors), fill);
                assert_eq!(tone.ink(&colors), ink);
                assert!(shellio_theme::icons::shapes(icon).is_some(), "{icon}");
            }
        }
    }

    /// Ключи частей: баннер, значок, заголовок, текст, кнопки по порядку с подписями; без текста
    /// узла текста нет, без ключа ключей нет.
    #[test]
    fn keys_follow_the_parts() {
        let state = BannerState {
            tone: BannerTone::Ok,
            title: "Сохранено".to_owned(),
            text: Some("Привязка уже действует.".to_owned()),
            actions: vec![close()],
        };
        let base = "zone.center.part.1.body.banner";
        let keys = banner_keys("p.banner", Some(base), &state);
        let pairs: Vec<(&str, &str, Option<&str>)> = keys
            .iter()
            .map(|key| (key.id.as_str(), key.class, key.ck.as_deref()))
            .collect();
        assert_eq!(
            pairs,
            [
                ("p.banner", "Banner", Some(base)),
                (
                    "p.banner.icon",
                    "Icon",
                    Some("zone.center.part.1.body.banner.icon")
                ),
                (
                    "p.banner.title",
                    "Label",
                    Some("zone.center.part.1.body.banner.title")
                ),
                (
                    "p.banner.text",
                    "Label",
                    Some("zone.center.part.1.body.banner.text")
                ),
                (
                    "p.banner.action.dismiss",
                    "BannerButton",
                    Some("zone.center.part.1.body.banner.action.1")
                ),
                (
                    "p.banner.action.dismiss.label",
                    "Label",
                    Some("zone.center.part.1.body.banner.action.1.label")
                ),
            ]
        );
        let bare = BannerState {
            text: None,
            actions: Vec::new(),
            ..state
        };
        let keys = banner_keys("p.banner", None, &bare);
        assert_eq!(keys.len(), 3);
        assert!(keys.iter().all(|key| key.ck.is_none()));
    }
}
