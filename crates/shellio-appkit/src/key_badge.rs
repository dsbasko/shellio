//! Плашка клавиши — правило `kbd` прототипа: высота и наименьшая ширина 17, поля 4, линия 1,
//! радиус 4, моноширинный кегль 10,5. Один вид на все плашки клавиш окна: поле поиска
//! заголовка, префикс строки статуса, which-key, sheet.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSFont, NSFontWeightRegular, NSLineBreakMode, NSTextField, NSView,
    NSViewLayerContentsRedrawPolicy,
};
use objc2_foundation::{NSRect, NSString};
use shellio_theme::{Colors, Srgb8};

use crate::button::ButtonKind;
use crate::chrome_bar::Frame;
use crate::font;
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::style;

/// Высота и наименьшая ширина плашки.
pub(crate) const KEY_SIZE: f64 = 17.0;
const KEY_PAD: f64 = 4.0;
const KEY_RADIUS: f64 = 4.0;
const KEY_FONT: f64 = 10.5;

/// Ширина плашки клавиши с набором подписи `text_width`, вверх до пикселя экрана с масштабом 2:
/// `Space` прототипа — 41,5, целая точка уводила ряд кнопок на полточки за плашку.
pub(crate) fn key_width(text_width: f64) -> f64 {
    ((text_width.max(0.0) + 2.0 * KEY_PAD + 2.0) * 2.0)
        .ceil()
        .max(2.0 * KEY_SIZE)
        / 2.0
}

/// Ширина плашки с набором подписи `text_width` без округления до пикселя: ряд плашек через
/// промежуток ставит по сетке экрана края, а не ширины, иначе округление копится к концу ряда.
pub(crate) fn key_extent(text_width: f64) -> f64 {
    (text_width.max(0.0) + 2.0 * KEY_PAD + 2.0).max(KEY_SIZE)
}

/// Плашка с подписью внутри.
pub(crate) struct KeyBadge {
    plate: Retained<NSView>,
    label: Retained<NSTextField>,
}

impl KeyBadge {
    /// Плашка с подписью `text`; цвета и шрифт ставит [`KeyBadge::apply_theme`].
    pub(crate) fn new(mtm: MainThreadMarker, text: &str) -> Self {
        let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
        let plate = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        plate.setWantsLayer(true);
        plate.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::OnSetNeedsDisplay);
        plate.addSubview(&label);
        Self { plate, label }
    }

    pub(crate) fn view(&self) -> &NSView {
        &self.plate
    }

    /// Новая подпись плашки; место ставит следующий [`KeyBadge::place`].
    pub(crate) fn set_text(&self, text: &str) {
        if self.text() != text {
            self.label.setStringValue(&NSString::from_str(text));
        }
    }

    /// Подпись плашки.
    pub(crate) fn text(&self) -> String {
        self.label.stringValue().to_string()
    }

    /// Ширина плашки по набору подписи: `intrinsicContentSize` округляет набор до целой точки.
    pub(crate) fn width(&self) -> f64 {
        key_width(self.text_width())
    }

    /// Ширина плашки без округления до пикселя, [`key_extent`].
    pub(crate) fn extent(&self) -> f64 {
        key_extent(self.text_width())
    }

    fn text_width(&self) -> f64 {
        objc2_app_kit::NSAttributedStringNSStringDrawing::size(&*self.label.attributedStringValue())
            .width
    }

    /// Ставит плашку левым верхним углом в (`x`, `y`) вида-родителя, подпись — по её середине.
    pub(crate) fn place(&self, x: f64, y: f64) {
        self.place_sized(x, y, self.width());
    }

    /// Ставит плашку шириной `box_width` левым верхним углом в (`x`, `y`) вида-родителя.
    pub(crate) fn place_sized(&self, x: f64, y: f64, box_width: f64) {
        let natural = self.label.intrinsicContentSize();
        let width = natural.width + 2.0 * style::LABEL_INSET;
        self.plate
            .setFrame(Frame::new(x, y, box_width, KEY_SIZE).rect());
        self.label.setFrame(
            Frame::new(
                ((box_width - width) / 2.0).round(),
                ((KEY_SIZE - natural.height) / 2.0).round(),
                width,
                natural.height,
            )
            .rect(),
        );
    }

    pub(crate) fn apply_theme(&self, colors: &Colors) {
        self.label
            .setTextColor(Some(&layer::ns_color(colors.text_2)));
        self.label.setFont(Some(&font::mono(KEY_FONT)));
        if let Some(layer) = self.plate.layer() {
            without_actions(|| {
                layer::set_fill(&layer, colors.kbd);
                layer::set_line(&layer, Some((colors.line_2, 1.0)));
                layer::set_radius(&layer, KEY_RADIUS);
            });
        }
    }

    /// Узел плашки в `ui.inspect` с текстом подписи.
    pub(crate) fn node(&self, id: &str, parent: &str) -> InspectNode {
        inspect::node(id, "KeyBadge", Some(parent), &self.plate, None, None)
            .with_text_of(&self.label)
    }
}

/// Клавиша кнопки: у обычной кнопки — плашка `kbd`, у главной — набор шрифтом и цветом подписи
/// весом 400 без плашки (`.btn.primary kbd`). У набора без плашки — высота строки подписи: `kbd`
/// наследует её (`line-height: inherit`), это его кадр.
pub(crate) enum KeyMark {
    Badge(KeyBadge),
    Bare(Retained<NSTextField>, Cell<f64>),
}

impl KeyMark {
    pub(crate) fn new(mtm: MainThreadMarker, text: &str, kind: ButtonKind) -> KeyMark {
        match kind {
            ButtonKind::Primary => {
                let field = NSTextField::labelWithString(&NSString::from_str(text), mtm);
                field.setLineBreakMode(NSLineBreakMode::ByClipping);
                KeyMark::Bare(field, Cell::new(0.0))
            }
            ButtonKind::Plain | ButtonKind::Danger | ButtonKind::Flat => {
                KeyMark::Badge(KeyBadge::new(mtm, text))
            }
        }
    }

    pub(crate) fn view(&self) -> &NSView {
        match self {
            KeyMark::Badge(badge) => badge.view(),
            KeyMark::Bare(field, _) => field,
        }
    }

    pub(crate) fn width(&self) -> f64 {
        match self {
            KeyMark::Badge(badge) => badge.width(),
            KeyMark::Bare(field, _) => field.font().map_or(0.0, |font| {
                style::typeset_width(&field.stringValue().to_string(), &font)
            }),
        }
    }

    /// Плашка — по теме, набор без плашки — кеглем подписи `size` со строкой `line` цветом подписи
    /// `ink`.
    pub(crate) fn apply_theme(&self, colors: &Colors, ink: Srgb8, size: f64, line: f64) {
        match self {
            KeyMark::Badge(badge) => badge.apply_theme(colors),
            KeyMark::Bare(field, height) => {
                height.set(line);
                // SAFETY: вес шрифта — неизменяемая константа AppKit.
                let regular = unsafe { NSFontWeightRegular };
                field.setFont(Some(&NSFont::systemFontOfSize_weight(size, regular)));
                field.setTextColor(Some(&layer::ns_color(ink)));
            }
        }
    }

    /// Ставит клавишу в кнопку `button` высотой `height` с левого края `x` по середине высоты.
    pub(crate) fn place(&self, button: &NSView, x: f64, height: f64) {
        match self {
            KeyMark::Badge(badge) => badge.place(x, (height - KEY_SIZE) / 2.0),
            KeyMark::Bare(field, _) => {
                let line = field.intrinsicContentSize().height;
                let typeset = Frame::new(x, (height - line) / 2.0, self.width(), line);
                field.setFrame(style::label_field_rect(button, typeset));
            }
        }
    }

    pub(crate) fn node(&self, id: &str, parent: &str) -> InspectNode {
        match self {
            KeyMark::Badge(badge) => badge.node(id, parent),
            KeyMark::Bare(field, line) => {
                let mut node = inspect::typeset_node(id, "ButtonKey", parent, field);
                let frame = &mut node.facts.frame;
                frame.y += (frame.height - line.get()) / 2.0;
                frame.height = line.get();
                node
            }
        }
    }
}
