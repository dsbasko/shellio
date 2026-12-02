//! Кнопка `.btn` прототипа: высота 26, поля 11, линия 1, радиус контрола. Варианты — обычная,
//! главная (`primary`), опасная (`danger`) и плоская (`flat`); недоступная бледнеет до 0,45.
//! Чистая часть — краска и ширина, вид — `NSButton` без рамки со своим слоем и полем подписи.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSControl, NSEvent, NSFont, NSFontWeightMedium, NSFontWeightRegular,
    NSLineBreakMode, NSResponder, NSTextField, NSTrackingArea, NSTrackingAreaOptions, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use shellio_theme::{AppTheme, Colors, Srgb8};

use crate::chrome_bar::Frame;
use crate::counters::{Live, counter};
use crate::layer::{self, without_actions};
use crate::style;

counter!(BUTTON_VIEW, Class, "ShellioButton");

/// Высота кнопки (`.btn { height: 26px }`).
pub const BUTTON_HEIGHT: f64 = 26.0;
/// Поле и линия кнопки (`.btn { padding: 0 11px; border: 1px }`).
pub(crate) const BUTTON_PAD: f64 = 11.0;
pub(crate) const BUTTON_BORDER: f64 = 1.0;
/// Промежуток подписи и клавиши (`.btn { gap: 6px }`) и поле клавиши главной кнопки
/// (`.btn.primary .btn-k { margin-left: 4px }`).
pub(crate) const KEY_GAP: f64 = 6.0;
pub(crate) const PRIMARY_KEY_MARGIN: f64 = 4.0;
/// Доля недоступной кнопки (`.btn:disabled { opacity: .45 }`).
const DISABLED_ALPHA: f64 = 0.45;
/// Малая кнопка (`.btn.small { height: 22px; padding: 0 8px; font-size: var(--t-sm) }`).
pub const SMALL_BUTTON_HEIGHT: f64 = 22.0;
const SMALL_BUTTON_PAD: f64 = 8.0;

/// Размер кнопки: обычная `.btn` или малая `.btn.small`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonSize {
    #[default]
    Regular,
    Small,
}

impl ButtonSize {
    /// Высота кнопки.
    pub fn height(self) -> f64 {
        match self {
            ButtonSize::Regular => BUTTON_HEIGHT,
            ButtonSize::Small => SMALL_BUTTON_HEIGHT,
        }
    }

    /// Поле подписи у каждого края без линии.
    pub fn pad(self) -> f64 {
        match self {
            ButtonSize::Regular => BUTTON_PAD,
            ButtonSize::Small => SMALL_BUTTON_PAD,
        }
    }
}

/// Вариант кнопки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Plain,
    Primary,
    Danger,
    Flat,
}

/// Состояние указателя над кнопкой.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonPress {
    Rest,
    Hover,
    Pressed,
}

/// Краска кнопки: заливка и линия (`None` — прозрачные), цвет и вес подписи, доля всей кнопки.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonPaint {
    pub fill: Option<Srgb8>,
    pub line: Option<Srgb8>,
    pub text: Srgb8,
    pub medium: bool,
    pub alpha: f64,
}

/// Краска кнопки по правилам `.btn` прототипа. `surface` — фон поверхности под обычной кнопкой:
/// она берёт его в покое. Недоступная кнопка указателя не видит и красится как в покое.
pub fn button_paint(
    kind: ButtonKind,
    press: ButtonPress,
    enabled: bool,
    surface: Srgb8,
    colors: &Colors,
) -> ButtonPaint {
    let press = if enabled { press } else { ButtonPress::Rest };
    let alpha = if enabled { 1.0 } else { DISABLED_ALPHA };
    let plain = |text: Srgb8| ButtonPaint {
        fill: Some(match press {
            ButtonPress::Rest => surface,
            ButtonPress::Hover => colors.hover,
            ButtonPress::Pressed => colors.chrome_press,
        }),
        line: Some(colors.line_2),
        text,
        medium: false,
        alpha,
    };
    match kind {
        ButtonKind::Plain => plain(colors.text),
        ButtonKind::Danger => plain(colors.status_error),
        ButtonKind::Primary => ButtonPaint {
            fill: Some(match press {
                ButtonPress::Rest => colors.accent_nav,
                ButtonPress::Hover => colors.accent_nav_hover,
                ButtonPress::Pressed => colors.accent_nav_press,
            }),
            line: Some(colors.accent_nav),
            text: colors.accent_nav_ink,
            medium: true,
            alpha,
        },
        // `.btn.flat:hover` точнее `.btn:active`: нажатая плоская кнопка красится как под
        // указателем.
        ButtonKind::Flat => match press {
            ButtonPress::Rest => ButtonPaint {
                fill: None,
                line: None,
                text: colors.text_2,
                medium: false,
                alpha,
            },
            ButtonPress::Hover | ButtonPress::Pressed => ButtonPaint {
                fill: Some(colors.hover),
                line: None,
                text: colors.text,
                medium: false,
                alpha,
            },
        },
    }
}

/// Ширина кнопки с набором подписи `title` и клавишей шириной `key`: поля, линии, промежуток до
/// клавиши, у главной кнопки ещё поле клавиши.
pub fn button_width(kind: ButtonKind, title: f64, key: Option<f64>) -> f64 {
    sized_button_width(ButtonSize::Regular, kind, title, key)
}

/// Ширина кнопки размера `size`, как [`button_width`].
pub fn sized_button_width(size: ButtonSize, kind: ButtonKind, title: f64, key: Option<f64>) -> f64 {
    let key = key.map_or(0.0, |key| {
        let margin = match kind {
            ButtonKind::Primary => PRIMARY_KEY_MARGIN,
            ButtonKind::Plain | ButtonKind::Danger | ButtonKind::Flat => 0.0,
        };
        KEY_GAP + margin + key
    });
    title + key + 2.0 * (size.pad() + BUTTON_BORDER)
}

/// Место набора подписи высотой `title_height` в кнопке шириной `width` без клавиши: по центру,
/// не шире кнопки без полей и линий.
pub fn button_label(width: f64, title_width: f64, title_height: f64) -> Frame {
    let room = (width - 2.0 * (BUTTON_PAD + BUTTON_BORDER)).max(0.0);
    let label = title_width.clamp(0.0, room);
    Frame::new(
        (width - label) / 2.0,
        (BUTTON_HEIGHT - title_height) / 2.0,
        label,
        title_height,
    )
}

/// Что нужно кнопке, чтобы перекраситься самой под указателем.
#[derive(Clone, Copy)]
struct PointerPaint {
    kind: ButtonKind,
    surface: Srgb8,
    theme: AppTheme,
}

/// Заливка кнопки-строки под указателем (`.opt:hover`): в покое — `rest`, под указателем —
/// `hover`; линия, радиус и подпись остаются, как их поставил владелец.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HoverFill {
    pub rest: Option<Srgb8>,
    pub hover: Srgb8,
}

pub(crate) struct ButtonIvars {
    _live: Live,
    /// Краска под указателем: `None` — кнопка за указателем не следит.
    pointer: Cell<Option<PointerPaint>>,
    /// Заливка строки под указателем: `None` — кнопка перекрашивается краской `pointer`.
    hover_fill: Cell<Option<HoverFill>>,
    press: Cell<ButtonPress>,
    /// Подпись кнопки: поле внутри неё, ячейка кнопки подписи не рисует.
    label: Retained<NSTextField>,
    /// Кнопка берёт фокус клавиатуры и входит в цикл Tab. Кнопку строки списка ведут клавиши
    /// панели, фокус она не берёт.
    focusable: bool,
}

define_class!(
    // SAFETY: NSButton не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSButton, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioButton"]
    #[ivars = ButtonIvars]
    pub(crate) struct PushButton;

    impl PushButton {
        // SAFETY: селектор и результат — как у `acceptsFirstResponder` NSResponder: кнопка
        // получает фокус клавиатуры независимо от Full Keyboard Access.
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            self.ivars().focusable && self.isEnabled()
        }

        // SAFETY: селектор и результат — как у `canBecomeKeyView` NSView.
        #[unsafe(method(canBecomeKeyView))]
        fn can_become_key_view(&self) -> bool {
            self.ivars().focusable && self.isEnabled() && !self.isHiddenOrHasHiddenAncestor()
        }

        // SAFETY: селектор и результат — как у `mouseDownCanMoveWindow` NSView.
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn mouse_down_can_move_window(&self) -> bool {
            false
        }

        // SAFETY: селектор и аргумент — как у `mouseEntered:` NSResponder.
        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.set_press(ButtonPress::Hover);
        }

        // SAFETY: селектор и аргумент — как у `mouseExited:` NSResponder.
        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.set_press(ButtonPress::Rest);
        }

        // SAFETY: селектор и аргумент — как у `mouseDown:` NSResponder. `mouseDown:` NSButton ведёт
        // нажатие до отпускания и только потом возвращается: всё это время кнопка нажата
        // (`.btn:active`).
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.set_press(ButtonPress::Pressed);
            // SAFETY: тот же селектор у суперкласса с тем же аргументом.
            let _: () = unsafe { msg_send![super(self), mouseDown: event] };
            let inside = self.window().is_some_and(|window| {
                let point = self.convertPoint_fromView(
                    window.mouseLocationOutsideOfEventStream(),
                    None,
                );
                let bounds = self.bounds();
                point.x >= 0.0
                    && point.y >= 0.0
                    && point.x < bounds.size.width
                    && point.y < bounds.size.height
            });
            self.set_press(if inside {
                ButtonPress::Hover
            } else {
                ButtonPress::Rest
            });
        }

        // SAFETY: селектор, аргумент и результат — как у `hitTest:` NSView. Подпись внутри кнопки
        // нажатий не получает: адресат — вся кнопка.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            let frame = self.frame();
            let inside = point.x >= frame.origin.x
                && point.x < frame.origin.x + frame.size.width
                && point.y >= frame.origin.y
                && point.y < frame.origin.y + frame.size.height;
            if inside && !self.isHidden() {
                let view: &NSView = self;
                std::ptr::from_ref(view).cast_mut()
            } else {
                std::ptr::null_mut()
            }
        }
    }
);

impl PushButton {
    /// Кнопка с подписью `title`: она же AX-имя. Подсказку ставит [`PushButton::set_hint`], краску —
    /// [`PushButton::apply`].
    pub(crate) fn new(mtm: MainThreadMarker, title: &str) -> Retained<PushButton> {
        PushButton::with_focus(mtm, title, true)
    }

    /// Кнопка как [`PushButton::new`]; `focusable` — берёт ли она фокус клавиатуры.
    pub(crate) fn with_focus(
        mtm: MainThreadMarker,
        title: &str,
        focusable: bool,
    ) -> Retained<PushButton> {
        let title = NSString::from_str(title);
        let label = NSTextField::labelWithString(&title, mtm);
        label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        label.setAccessibilityElement(false);
        let this = PushButton::alloc(mtm).set_ivars(ButtonIvars {
            _live: BUTTON_VIEW.live(),
            pointer: Cell::new(None),
            hover_fill: Cell::new(None),
            press: Cell::new(ButtonPress::Rest),
            label,
            focusable,
        });
        // SAFETY: назначенный инициализатор NSButton (через NSControl), ivars уже заданы.
        let button: Retained<PushButton> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        button.setBordered(false);
        button.setWantsLayer(true);
        button.setTitle(&NSString::from_str(""));
        button.addSubview(&button.ivars().label);
        button.setAccessibilityLabel(Some(&title));
        button
    }

    /// Поле подписи: его кадр — место набора.
    pub(crate) fn label(&self) -> &NSTextField {
        &self.ivars().label
    }

    /// Подсказка под указателем и `accessibilityHelp`.
    pub(crate) fn set_hint(&self, tooltip: &str, help: &str) {
        self.setToolTip(Some(&NSString::from_str(tooltip)));
        self.setAccessibilityHelp(Some(&NSString::from_str(help)));
    }

    /// Кнопка вида `kind` на поверхности `surface` сама перекрашивается под указателем и при
    /// нажатии (`.btn:hover`, `.btn:active`); красит её сразу по текущему положению указателя.
    /// Остальные кнопки за указателем не следят.
    pub(crate) fn track_pointer(&self, kind: ButtonKind, surface: Srgb8, theme: &AppTheme) {
        let first = self.ivars().pointer.get().is_none() && self.ivars().hover_fill.get().is_none();
        self.ivars().pointer.set(Some(PointerPaint {
            kind,
            surface,
            theme: *theme,
        }));
        if first {
            self.add_pointer_area();
        }
        self.repaint();
    }

    /// Положение указателя забыто: кнопка в покое, пока он снова не войдёт. Скрытие вида
    /// `mouseExited:` не присылает.
    pub(crate) fn reset_pointer(&self) {
        self.set_press(ButtonPress::Rest);
    }

    fn set_press(&self, press: ButtonPress) {
        if let Some(fill) = self.ivars().hover_fill.get() {
            self.ivars().press.set(press);
            self.paint_hover_fill(fill);
            return;
        }
        if self.ivars().pointer.get().is_none() || self.ivars().press.replace(press) == press {
            return;
        }
        self.repaint();
    }

    /// Кнопка-строка следит за указателем и меняет только заливку слоя (`.opt:hover`): `fill`
    /// ставится сразу по текущему положению указателя.
    pub(crate) fn track_hover_fill(&self, fill: HoverFill) {
        let first = self.ivars().hover_fill.replace(Some(fill)).is_none()
            && self.ivars().pointer.get().is_none();
        if first {
            self.add_pointer_area();
        }
        self.paint_hover_fill(fill);
    }

    fn paint_hover_fill(&self, fill: HoverFill) {
        let Some(layer) = self.layer() else {
            return;
        };
        // Недоступная кнопка указатель не замечает (`pointer-events: none`).
        let color = match self.ivars().press.get() {
            ButtonPress::Hover | ButtonPress::Pressed if self.isEnabled() => Some(fill.hover),
            ButtonPress::Rest | ButtonPress::Hover | ButtonPress::Pressed => fill.rest,
        };
        without_actions(|| match color {
            Some(color) => layer::set_fill(&layer, color),
            None => layer.setBackgroundColor(None),
        });
    }

    fn add_pointer_area(&self) {
        let options = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveInKeyWindow
            | NSTrackingAreaOptions::InVisibleRect;
        let owner: &NSObject = self;
        // SAFETY: владелец области — сама кнопка, она держит область до освобождения; область
        // не держит владельца, и после освобождения кнопки события ей не приходят.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                options,
                Some(owner.as_ref()),
                None,
            )
        };
        self.addTrackingArea(&area);
    }

    fn repaint(&self) {
        let Some(paint) = self.ivars().pointer.get() else {
            return;
        };
        let colors = &paint.theme.colors;
        self.apply(
            &button_paint(
                paint.kind,
                self.ivars().press.get(),
                self.isEnabled(),
                paint.surface,
                colors,
            ),
            &paint.theme,
        );
    }

    /// Красит кнопку: заливка, линия и радиус слоя, цвет и вес подписи, доля недоступной.
    pub(crate) fn apply(&self, paint: &ButtonPaint, theme: &AppTheme) {
        self.apply_sized(paint, theme, ButtonSize::Regular);
    }

    /// Как [`PushButton::apply`] для кнопки размера `size`: малая набирает подпись кеглем `t-sm`.
    pub(crate) fn apply_sized(&self, paint: &ButtonPaint, theme: &AppTheme, size: ButtonSize) {
        // SAFETY: веса шрифта — неизменяемые константы AppKit.
        let weight = unsafe {
            if paint.medium {
                NSFontWeightMedium
            } else {
                NSFontWeightRegular
            }
        };
        let label = self.label();
        let font = match size {
            ButtonSize::Regular => theme.metrics.font.tab,
            ButtonSize::Small => theme.metrics.font.small,
        };
        label.setFont(Some(&NSFont::systemFontOfSize_weight(font, weight)));
        label.setTextColor(Some(&layer::ns_color(paint.text)));
        if let Some(fill) = self.layer() {
            without_actions(|| {
                match paint.fill {
                    Some(color) => layer::set_fill(&fill, color),
                    None => fill.setBackgroundColor(None),
                }
                layer::set_line(&fill, paint.line.map(|color| (color, theme.metrics.line)));
                layer::set_radius(&fill, theme.metrics.radius.control);
            });
        }
        self.setAlphaValue(paint.alpha);
    }

    /// Размер набора подписи её шрифтом: ширина без полей ячейки, высота строки поля.
    pub(crate) fn title_size(&self) -> NSSize {
        let label = self.label();
        let width = label.font().map_or(0.0, |font| {
            style::typeset_width(&label.stringValue().to_string(), &font)
        });
        NSSize::new(width, label.intrinsicContentSize().height)
    }

    /// Ставит поле подписи по [`button_label`] для текущей ширины кнопки.
    pub(crate) fn place_label(&self, title: NSSize) {
        let frame = button_label(self.bounds().size.width, title.width, title.height);
        self.label().setFrame(style::label_field_rect(self, frame));
    }
}

#[cfg(test)]
mod tests {
    use shellio_theme::{Appearance, Cell as ThemeCell, Contrast};

    use super::*;

    fn colors() -> Colors {
        AppTheme::for_cell(ThemeCell::new(Appearance::Dark, Contrast::Normal)).colors
    }

    /// `.btn`: фон поверхности и линия `--line-2` в покое, `--hover` под указателем,
    /// `--chrome-press` при нажатии; `.btn.danger` меняет только цвет подписи.
    #[test]
    fn plain_and_danger_take_the_surface_and_differ_by_text() {
        let colors = colors();
        let rest = button_paint(
            ButtonKind::Plain,
            ButtonPress::Rest,
            true,
            colors.panel,
            &colors,
        );
        assert_eq!(
            rest,
            ButtonPaint {
                fill: Some(colors.panel),
                line: Some(colors.line_2),
                text: colors.text,
                medium: false,
                alpha: 1.0,
            }
        );
        let paint = |press| button_paint(ButtonKind::Plain, press, true, colors.panel, &colors);
        assert_eq!(paint(ButtonPress::Hover).fill, Some(colors.hover));
        assert_eq!(paint(ButtonPress::Pressed).fill, Some(colors.chrome_press));
        let danger = button_paint(
            ButtonKind::Danger,
            ButtonPress::Rest,
            true,
            colors.panel,
            &colors,
        );
        assert_eq!(
            danger,
            ButtonPaint {
                text: colors.status_error,
                ..rest
            }
        );
    }

    /// `.btn.primary`: плашка цвета Навигации с её чернилами и весом 500, линия не меняется под
    /// указателем.
    #[test]
    fn primary_is_the_navigation_chip() {
        let colors = colors();
        let paint = |press| button_paint(ButtonKind::Primary, press, true, colors.surface, &colors);
        assert_eq!(
            paint(ButtonPress::Rest),
            ButtonPaint {
                fill: Some(colors.accent_nav),
                line: Some(colors.accent_nav),
                text: colors.accent_nav_ink,
                medium: true,
                alpha: 1.0,
            }
        );
        assert_eq!(
            paint(ButtonPress::Hover).fill,
            Some(colors.accent_nav_hover)
        );
        assert_eq!(
            paint(ButtonPress::Pressed).fill,
            Some(colors.accent_nav_press)
        );
        assert_eq!(paint(ButtonPress::Pressed).line, Some(colors.accent_nav));
    }

    /// `.btn.flat`: без заливки и линии, подпись `--text-2`; под указателем и при нажатии —
    /// `--hover` и `--text`.
    #[test]
    fn flat_shows_its_fill_only_under_the_pointer() {
        let colors = colors();
        let paint = |press| button_paint(ButtonKind::Flat, press, true, colors.surface, &colors);
        let rest = paint(ButtonPress::Rest);
        assert_eq!(
            (rest.fill, rest.line, rest.text),
            (None, None, colors.text_2)
        );
        for press in [ButtonPress::Hover, ButtonPress::Pressed] {
            let over = paint(press);
            assert_eq!(
                (over.fill, over.line, over.text),
                (Some(colors.hover), None, colors.text)
            );
        }
    }

    /// `.btn:disabled`: доля 0,45 и краска покоя при любом положении указателя.
    #[test]
    fn disabled_button_fades_and_ignores_the_pointer() {
        let colors = colors();
        for kind in [
            ButtonKind::Plain,
            ButtonKind::Primary,
            ButtonKind::Danger,
            ButtonKind::Flat,
        ] {
            let rest = button_paint(kind, ButtonPress::Rest, false, colors.surface, &colors);
            assert_eq!(rest.alpha, 0.45);
            for press in [ButtonPress::Hover, ButtonPress::Pressed] {
                assert_eq!(
                    button_paint(kind, press, false, colors.surface, &colors),
                    rest
                );
            }
            let enabled = button_paint(kind, ButtonPress::Rest, true, colors.surface, &colors);
            assert_eq!(
                rest,
                ButtonPaint {
                    alpha: 0.45,
                    ..enabled
                }
            );
        }
    }

    /// Ширина: подпись, поля 11 и линии 1; клавиша добавляет промежуток 6, у главной кнопки ещё
    /// поле 4.
    #[test]
    fn width_counts_paddings_borders_and_the_key() {
        assert_eq!(button_width(ButtonKind::Plain, 69.9375, None), 93.9375);
        assert_eq!(button_width(ButtonKind::Plain, 60.0, Some(17.0)), 107.0);
        assert_eq!(button_width(ButtonKind::Flat, 60.0, Some(17.0)), 107.0);
        assert_eq!(button_width(ButtonKind::Primary, 60.0, Some(17.0)), 111.0);
        assert_eq!(button_width(ButtonKind::Primary, 60.0, None), 84.0);
    }

    /// Малая кнопка: высота 22 и поля 8, клавиша — как у обычной.
    #[test]
    fn small_button_takes_its_own_height_and_paddings() {
        assert_eq!(ButtonSize::Small.height(), 22.0);
        assert_eq!(ButtonSize::Regular.height(), BUTTON_HEIGHT);
        let small = |kind, key| sized_button_width(ButtonSize::Small, kind, 60.0, key);
        assert_eq!(small(ButtonKind::Plain, None), 78.0);
        assert_eq!(small(ButtonKind::Plain, Some(17.0)), 101.0);
        assert_eq!(small(ButtonKind::Primary, Some(17.0)), 105.0);
        assert_eq!(
            sized_button_width(ButtonSize::Regular, ButtonKind::Plain, 60.0, None),
            button_width(ButtonKind::Plain, 60.0, None)
        );
    }

    /// Подпись стоит по середине кнопки и не шире её без полей и линий.
    #[test]
    fn label_is_centered_and_clamped() {
        assert_eq!(
            button_label(93.9375, 69.9375, 18.0),
            Frame::new(12.0, 4.0, 69.9375, 18.0)
        );
        assert_eq!(
            button_label(56.0, 60.0, 15.0),
            Frame::new(12.0, 5.5, 32.0, 15.0)
        );
    }
}
