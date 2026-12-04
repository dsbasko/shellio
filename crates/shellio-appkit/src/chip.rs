//! Плашка — правило `.chip` прототипа (`K.chip`, `app.css:258`–`:262`): высота 20, поля 7, радиус
//! `--r-pill`, подпись кеглем `t-sm`. Тон задаёт заливку и цвет подписи: без тона — `chrome-press`
//! и `text-2`, `info` — `info-tint` и `nav-line`, `wait` — `wait-tint` и `warn`, `ok` — `ok-tint` и
//! `ok`, `err` — `err-tint` и `err`. Плашка не нажимается.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityStaticTextRole, NSAttributedStringNSStringDrawing, NSFont,
    NSFontWeightRegular, NSTextField, NSView,
};
use objc2_foundation::NSString;
use shellio_theme::{AppTheme, Colors, Srgb8};

use crate::app::App;
use crate::crumb_bar::{self, name_chip, new_chip, place_chip};
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::style;
use crate::toggle::PartKey;

/// Высота плашки.
pub const CHIP_HEIGHT: f64 = crumb_bar::CHIP_HEIGHT;

/// Тон плашки (`.chip.info`, `.chip.wait`, `.chip.ok`, `.chip.err`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ChipTone {
    /// `.chip` без тона.
    #[default]
    Plain,
    Info,
    Wait,
    Ok,
    Err,
}

/// Краски плашки: заливка и подпись.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChipPaint {
    pub fill: Srgb8,
    pub ink: Srgb8,
}

/// Краски плашки тона `tone` по токенам темы.
#[must_use]
pub fn chip_paint(tone: ChipTone, colors: &Colors) -> ChipPaint {
    let (fill, ink) = match tone {
        ChipTone::Plain => (colors.chrome_press, colors.text_2),
        ChipTone::Info => (colors.status_info_tint, colors.accent_nav_line),
        ChipTone::Wait => (colors.status_wait_tint, colors.status_warn),
        ChipTone::Ok => (colors.status_ok_tint, colors.status_ok),
        ChipTone::Err => (colors.status_error_tint, colors.status_error),
    };
    ChipPaint { fill, ink }
}

/// Узлы плашки: `Chip` и подпись `Label` (`<ck>.label`).
pub(crate) fn chip_keys(id: &str, ck: Option<&str>) -> Vec<PartKey> {
    PartKey::parts(id, ck, "Chip", &[("label", "Label")])
}

/// Плашка на главном потоке. Ширину по подписи даёт [`Chip::width`], высота — [`CHIP_HEIGHT`].
pub struct Chip {
    plate: Retained<NSView>,
    field: Retained<NSTextField>,
    text: RefCell<String>,
    tone: Cell<ChipTone>,
    theme: Cell<AppTheme>,
}

impl Chip {
    #[must_use]
    pub fn new(app: &App, theme: &AppTheme, text: &str, tone: ChipTone) -> Chip {
        let (plate, field) = new_chip(app.mtm());
        // SAFETY: роль доступности — неизменяемая константа AppKit.
        plate.setAccessibilityRole(Some(unsafe { NSAccessibilityStaticTextRole }));
        field.setAccessibilityElement(false);
        let chip = Chip {
            plate,
            field,
            text: RefCell::new(String::new()),
            tone: Cell::new(tone),
            theme: Cell::new(*theme),
        };
        chip.set(text, tone);
        chip
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        &self.plate
    }

    /// Ширина плашки по набору подписи без округления, как у `.chip` прототипа. Набор меряется
    /// по той строке, которую рисует поле: с парным кернингом шрифта, как в браузере.
    #[must_use]
    pub fn width(&self) -> f64 {
        crumb_bar::chip_width(self.field.attributedStringValue().size().width)
    }

    #[must_use]
    pub fn tone(&self) -> ChipTone {
        self.tone.get()
    }

    /// Новая подпись и тон на месте. Кадр плашки по новой ширине ставит владелец.
    pub fn set(&self, text: &str, tone: ChipTone) {
        text.clone_into(&mut self.text.borrow_mut());
        self.tone.set(tone);
        name_chip(&self.plate, &self.field, text);
        let value = NSString::from_str(text);
        // SAFETY: значение AX статического текста — `NSString`.
        unsafe { self.plate.setAccessibilityValue(Some(&value)) };
        self.paint();
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        self.theme.set(*theme);
        self.paint();
    }

    /// Прячет или показывает плашку без неявных анимаций.
    pub fn set_hidden(&self, hidden: bool) {
        if self.plate.isHidden() != hidden {
            without_actions(|| self.plate.setHidden(hidden));
        }
    }

    /// Узлы `ui.inspect`: плашка `<id>` и подпись `<id>.label`; с ключом `ck` — ключи сверки
    /// `<ck>` и `<ck>.label`.
    #[must_use]
    pub fn inspect_keyed(
        &self,
        id: &str,
        parent: Option<&str>,
        ck: Option<&str>,
    ) -> Vec<InspectNode> {
        let keys = chip_keys(id, ck);
        let (plate, label) = (&keys[0], &keys[1]);
        vec![
            plate.keyed(inspect::node(
                &plate.id,
                plate.class,
                parent,
                &self.plate,
                None,
                None,
            )),
            label.keyed(inspect::typeset_node(
                &label.id,
                label.class,
                id,
                &self.field,
            )),
        ]
    }

    fn paint(&self) {
        let theme = self.theme.get();
        let paint = chip_paint(self.tone.get(), &theme.colors);
        // SAFETY: вес шрифта — неизменяемая константа AppKit.
        let regular = unsafe { NSFontWeightRegular };
        let font = NSFont::systemFontOfSize_weight(theme.metrics.font.small, regular);
        let color = layer::ns_color(paint.ink);
        let text = self.text.borrow();
        self.field.setFont(Some(&font));
        self.field.setTextColor(Some(&color));
        self.field
            .setAttributedStringValue(&style::typeset_text(&text, &font, &color, 0.0));
        if let Some(fill) = self.plate.layer() {
            without_actions(|| {
                layer::set_fill(&fill, paint.fill);
                // Слой с обрезкой по краю и радиусом больше половины высоты плашку не рисует.
                layer::set_radius(&fill, theme.metrics.radius.pill.min(CHIP_HEIGHT / 2.0));
            });
        }
        place_chip(&self.plate, &self.field, self.width());
    }
}

#[cfg(test)]
mod tests {
    use shellio_theme::{Appearance, Cell as ThemeCell, Contrast};

    use super::*;

    /// Тоны берут пары токенов правил `.chip`, `.chip.info`, `.chip.wait`, `.chip.ok`, `.chip.err`
    /// в обеих темах.
    #[test]
    fn tones_follow_the_prototype_rules() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let c = AppTheme::for_cell(ThemeCell::new(appearance, Contrast::Normal)).colors;
            let pairs = [
                (ChipTone::Plain, c.chrome_press, c.text_2),
                (ChipTone::Info, c.status_info_tint, c.accent_nav_line),
                (ChipTone::Wait, c.status_wait_tint, c.status_warn),
                (ChipTone::Ok, c.status_ok_tint, c.status_ok),
                (ChipTone::Err, c.status_error_tint, c.status_error),
            ];
            for (tone, fill, ink) in pairs {
                assert_eq!(chip_paint(tone, &c), ChipPaint { fill, ink }, "{tone:?}");
            }
        }
    }

    #[test]
    fn chip_nodes_are_the_plate_and_its_label() {
        let keys = chip_keys("chip", Some("zone.center.part.1.body.chip"));
        assert_eq!(
            keys.iter()
                .map(|key| (key.id.as_str(), key.class, key.ck.as_deref()))
                .collect::<Vec<_>>(),
            [
                ("chip", "Chip", Some("zone.center.part.1.body.chip")),
                (
                    "chip.label",
                    "Label",
                    Some("zone.center.part.1.body.chip.label")
                ),
            ]
        );
        assert!(chip_keys("chip", None).iter().all(|key| key.ck.is_none()));
    }

    /// Высота 20 и поля 7 по сторонам подписи.
    #[test]
    fn chip_is_twenty_high_with_seven_point_sides() {
        assert_eq!(CHIP_HEIGHT, 20.0);
        assert_eq!(crumb_bar::chip_width(40.0), 54.0);
    }
}
