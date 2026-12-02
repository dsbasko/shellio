//! Число внимания — правило `.ws-n` прототипа: высота и наименьшая ширина 15, поля 4, отступ слева
//! 3, скругление пилюлей, заливка `--warn`, набор цветом `--surface` кеглем `--t-meta` весом 600 с
//! цифрами одной ширины. Один вид на кнопку воркспейса заголовка и строки его поповера.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSFont, NSFontWeightSemibold, NSLineBreakMode, NSTextField, NSView,
    NSViewLayerContentsRedrawPolicy,
};
use objc2_foundation::{NSRect, NSString};
use shellio_theme::AppTheme;

use crate::chrome_bar::Frame;
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::style;

/// Высота и наименьшая ширина плашки.
pub(crate) const COUNT_SIZE: f64 = 15.0;
const COUNT_PAD: f64 = 4.0;
/// Отступ плашки от текста слева (`margin-left`).
pub(crate) const COUNT_MARGIN: f64 = 3.0;

/// Ширина плашки с набором числа `text_width`.
pub(crate) fn count_width(text_width: f64) -> f64 {
    (text_width.max(0.0) + 2.0 * COUNT_PAD).max(COUNT_SIZE)
}

/// Текст числа: `None` — числа нет.
pub(crate) fn count_text(count: u32) -> Option<String> {
    (count > 0).then(|| count.to_string())
}

/// Плашка числа с набором внутри.
pub(crate) struct CountBadge {
    plate: Retained<NSView>,
    label: Retained<NSTextField>,
}

impl CountBadge {
    /// Скрытая плашка без числа; цвета и шрифт ставит [`CountBadge::apply_theme`].
    pub(crate) fn new(mtm: MainThreadMarker) -> Self {
        let label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        label.setLineBreakMode(NSLineBreakMode::ByClipping);
        label.setAccessibilityElement(false);
        let plate = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        plate.setWantsLayer(true);
        plate.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::OnSetNeedsDisplay);
        plate.setAccessibilityElement(false);
        plate.addSubview(&label);
        plate.setHidden(true);
        Self { plate, label }
    }

    pub(crate) fn view(&self) -> &NSView {
        &self.plate
    }

    /// Новое число: `0` скрывает плашку. Место ставит следующий [`CountBadge::place`].
    pub(crate) fn set_count(&self, count: u32) {
        let text = count_text(count);
        self.plate.setHidden(text.is_none());
        let text = NSString::from_str(text.as_deref().unwrap_or(""));
        if *self.label.stringValue() != *text {
            self.label.setStringValue(&text);
        }
    }

    /// Плашка видна: число больше нуля.
    pub(crate) fn shown(&self) -> bool {
        !self.plate.isHidden()
    }

    /// Ширина плашки по набору числа; скрытая плашка места не занимает.
    pub(crate) fn width(&self) -> Option<f64> {
        if !self.shown() {
            return None;
        }
        let text = self.label.stringValue().to_string();
        let width = self
            .label
            .font()
            .map_or(0.0, |font| style::typeset_width(&text, &font));
        Some(count_width(width))
    }

    /// Ставит плашку кадром `frame` вида-родителя, набор — по её середине.
    pub(crate) fn place(&self, frame: Frame) {
        let natural = self.label.intrinsicContentSize();
        let width = natural.width + 2.0 * style::LABEL_INSET;
        without_actions(|| {
            self.plate.setFrame(frame.rect());
            self.label.setFrame(
                Frame::new(
                    (frame.width - width) / 2.0,
                    ((frame.height - natural.height) / 2.0).round(),
                    width,
                    natural.height,
                )
                .rect(),
            );
        });
    }

    pub(crate) fn apply_theme(&self, theme: &AppTheme) {
        let colors = &theme.colors;
        self.label
            .setTextColor(Some(&layer::ns_color(colors.surface)));
        // SAFETY: вес шрифта — неизменяемая константа AppKit.
        let semibold = unsafe { NSFontWeightSemibold };
        self.label
            .setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
                theme.metrics.font.meta,
                semibold,
            )));
        if let Some(layer) = self.plate.layer() {
            without_actions(|| {
                layer::set_fill(&layer, colors.status_warn);
                layer::set_radius(&layer, theme.metrics.radius.pill.min(COUNT_SIZE / 2.0));
            });
        }
    }

    /// Узел плашки в `ui.inspect` с текстом числа; скрытая плашка узла не даёт.
    pub(crate) fn node(&self, id: &str, parent: &str) -> Option<InspectNode> {
        self.shown().then(|| {
            inspect::node(id, "CountBadge", Some(parent), &self.plate, None, None)
                .with_text_of(&self.label)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_is_a_pill_at_least_as_wide_as_it_is_tall() {
        assert_eq!(count_width(5.0), COUNT_SIZE, "одна цифра — круг 15");
        assert_eq!(count_width(14.0), 22.0, "поля 4 с каждой стороны");
        assert_eq!(count_width(-1.0), COUNT_SIZE);
    }

    #[test]
    fn zero_shows_no_count() {
        assert_eq!(count_text(0), None);
        assert_eq!(count_text(3).as_deref(), Some("3"));
    }
}
