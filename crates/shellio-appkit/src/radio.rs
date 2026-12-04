//! Радио-кнопка — правило `.radio` прототипа (`K.radio`, `app.css:269`–`:270`): круг 14 с
//! внутренней линией 1,25 цветом `text-3`, выбранный — линия 4,5 цветом `nav-chip`. Заливки нет,
//! своего тона наведения и нажатия тоже, как в прототипе. Щелчок и `AXPress` зовут функцию нажатия
//! владельца; без неё щелчок уходит виду под радио-кнопкой.

use std::cell::Cell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility, NSAccessibilityRadioButtonRole, NSView};
use shellio_theme::{AppTheme, Colors, Srgb8};

use crate::app::App;
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::toggle::{PartKey, PressPlate, ax_value};

/// Сторона радио-кнопки.
pub const RADIO_SIDE: f64 = 14.0;
const LINE: f64 = 1.25;
const LINE_ON: f64 = 4.5;

/// Линия радио-кнопки по краю круга: цвет и толщина.
#[must_use]
pub fn radio_line(on: bool, colors: &Colors) -> (Srgb8, f64) {
    if on {
        (colors.accent_nav, LINE_ON)
    } else {
        (colors.text_3, LINE)
    }
}

/// Узел радио-кнопки: `Radio` с ключом строки, частей нет.
pub(crate) fn radio_keys(id: &str, ck: Option<&str>) -> Vec<PartKey> {
    PartKey::parts(id, ck, "Radio", &[])
}

/// Радио-кнопка на главном потоке. Один вид на строку: состояние меняется на месте.
pub struct Radio {
    plate: Retained<PressPlate>,
    on: Cell<bool>,
    theme: Cell<AppTheme>,
}

impl Radio {
    /// Радио-кнопка в состоянии `on` с AX-именем `label`.
    #[must_use]
    pub fn new(app: &App, theme: &AppTheme, label: &str, on: bool) -> Radio {
        // SAFETY: роль доступности — неизменяемая константа AppKit.
        let role = unsafe { NSAccessibilityRadioButtonRole };
        let radio = Radio {
            plate: PressPlate::new(app.mtm(), role, None, label),
            on: Cell::new(on),
            theme: Cell::new(*theme),
        };
        radio.paint();
        radio
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        &self.plate
    }

    #[must_use]
    pub fn is_on(&self) -> bool {
        self.on.get()
    }

    /// Функция нажатия: её зовут щелчок и `AXPress`. Вызывается на главном потоке изнутри AppKit
    /// и не должна синхронно освобождать радио-кнопку.
    pub fn on_press(&self, on_press: impl Fn() + 'static) {
        self.plate.set_on_press(Rc::new(on_press));
    }

    /// Меняет состояние на месте, без перехода: у `.radio` прототипа его нет.
    pub fn set_on(&self, on: bool) {
        if self.on.replace(on) != on {
            self.paint();
        }
    }

    /// AX-имя: у переиспользованного вида оно меняется вместе с содержимым.
    pub(crate) fn set_label(&self, label: &str) {
        self.plate
            .setAccessibilityLabel(Some(&objc2_foundation::NSString::from_str(label)));
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        self.theme.set(*theme);
        self.paint();
    }

    /// Узел `ui.inspect` `<id>`: выбрана ли радио-кнопка; с ключом `ck` — его ключ сверки.
    #[must_use]
    pub fn inspect_keyed(&self, id: &str, parent: Option<&str>, ck: Option<&str>) -> InspectNode {
        let keys = radio_keys(id, ck);
        let key = &keys[0];
        let mut node = key.keyed(inspect::node(
            &key.id,
            key.class,
            parent,
            &self.plate,
            None,
            None,
        ));
        node.facts.selected = Some(self.on.get());
        node
    }

    fn paint(&self) {
        let on = self.on.get();
        let line = radio_line(on, &self.theme.get().colors);
        ax_value(&self.plate, on);
        if let Some(plate) = self.plate.layer() {
            without_actions(|| {
                plate.setBackgroundColor(None);
                layer::set_line(&plate, Some(line));
                layer::set_radius(&plate, RADIO_SIDE / 2.0);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use shellio_theme::{Appearance, Cell as ThemeCell, Contrast};

    use super::*;

    #[test]
    fn radio_node_is_one_keyed_plate() {
        let keys = radio_keys("row.radio", Some("zone.right.part.2.body.row.1.radio"));
        assert_eq!(
            keys,
            [PartKey {
                id: "row.radio".to_owned(),
                class: "Radio",
                ck: Some("zone.right.part.2.body.row.1.radio".to_owned()),
            }]
        );
        assert_eq!(radio_keys("r", None)[0].ck, None);
    }

    /// Невыбранная — линия 1,25 цветом `text-3`, выбранная — 4,5 цветом `nav-chip`: внутри
    /// остаётся круг 5 без заливки.
    #[test]
    fn line_follows_the_prototype_rule() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let colors = AppTheme::for_cell(ThemeCell::new(appearance, Contrast::Normal)).colors;
            assert_eq!(radio_line(false, &colors), (colors.text_3, 1.25));
            let (color, width) = radio_line(true, &colors);
            assert_eq!(color, colors.accent_nav);
            assert_eq!(RADIO_SIDE - 2.0 * width, 5.0);
        }
    }
}
