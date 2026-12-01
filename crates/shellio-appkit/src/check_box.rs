//! Флажок — правило `.check` прототипа (`K.check`): квадрат 14 с радиусом 4 и внутренней линией
//! 1,25 цветом `text-3`; включённый — заливка `nav-chip` и галочка 10 цветом `nav-ink`; частичный —
//! линия `nav-chip` и черта 8×2 с радиусом 1 того же цвета. Один вид на строку и общий флажок
//! таблицы: состояние меняется на месте. Щелчок и `AXPress` (метка `f`) зовут одну функцию
//! нажатия, которую задаёт владелец; без неё флажок нажатия не принимает.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityCheckBoxRole, NSEvent, NSImageView, NSResponder, NSView,
};
use objc2_foundation::{NSNumber, NSRect, NSString};
use shellio_theme::{Colors, Srgb8};

use crate::chrome_bar::Frame;
use crate::counters::{Live, counter};
use crate::icon;
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};

counter!(CHECK_PLATE, Class, "ShellioCheckBox");

/// Сторона флажка.
pub const CHECK_SIDE: f64 = 14.0;
const RADIUS: f64 = 4.0;
const RING: f64 = 1.25;
const TICK: f64 = 10.0;
const BAR_WIDTH: f64 = 8.0;
const BAR_HEIGHT: f64 = 2.0;
const BAR_RADIUS: f64 = 1.0;

/// Состояние флажка: общий флажок таблицы бывает частичным.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CheckState {
    #[default]
    Off,
    Mixed,
    On,
}

impl CheckState {
    /// Значение AX флажка: 0 — выключен, 1 — включён, 2 — частичный (`aria-checked`).
    #[must_use]
    pub fn ax_value(self) -> i32 {
        match self {
            Self::Off => 0,
            Self::On => 1,
            Self::Mixed => 2,
        }
    }
}

/// Знак внутри флажка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckGlyph {
    None,
    Tick,
    Bar,
}

/// Краски флажка в состоянии: заливка, внутренняя линия и знак.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckPaint {
    pub fill: Option<Srgb8>,
    pub ring: Option<Srgb8>,
    pub glyph: CheckGlyph,
    /// Цвет знака: галочки — `nav-ink`, черты — `nav-chip`.
    pub ink: Srgb8,
}

/// Краски флажка `state` по токенам темы.
#[must_use]
pub fn check_paint(state: CheckState, colors: &Colors) -> CheckPaint {
    match state {
        CheckState::Off => CheckPaint {
            fill: None,
            ring: Some(colors.text_3),
            glyph: CheckGlyph::None,
            ink: colors.accent_nav_ink,
        },
        CheckState::Mixed => CheckPaint {
            fill: None,
            ring: Some(colors.accent_nav),
            glyph: CheckGlyph::Bar,
            ink: colors.accent_nav,
        },
        CheckState::On => CheckPaint {
            fill: Some(colors.accent_nav),
            ring: None,
            glyph: CheckGlyph::Tick,
            ink: colors.accent_nav_ink,
        },
    }
}

/// Кадры галочки и черты внутри флажка: по середине квадрата (`place-items: center`).
#[must_use]
pub fn check_glyph_frames() -> (Frame, Frame) {
    let at = |side: f64| (CHECK_SIDE - side) / 2.0;
    (
        Frame::new(at(TICK), at(TICK), TICK, TICK),
        Frame::new(at(BAR_WIDTH), at(BAR_HEIGHT), BAR_WIDTH, BAR_HEIGHT),
    )
}

struct PlateIvars {
    _live: Live,
    on_press: RefCell<Option<Rc<dyn Fn()>>>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioCheckBox"]
    #[ivars = PlateIvars]
    struct CheckPlate;

    impl CheckPlate {
        // SAFETY: селектор и аргумент — как у `mouseDown:` NSResponder. Щелчок по флажку дальше
        // не идёт: строка таблицы под ним не выбирается.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            self.press();
        }

        // SAFETY: селектор и результат — как у `accessibilityPerformPress` NSAccessibility:
        // `AXPress` флажка — то же нажатие, что щелчок.
        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_perform_press(&self) -> bool {
            self.press()
        }

        // SAFETY: селектор и результат — как у `mouseDownCanMoveWindow` NSView.
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn mouse_down_can_move_window(&self) -> bool {
            false
        }
    }
);

impl CheckPlate {
    fn new(mtm: MainThreadMarker) -> Retained<CheckPlate> {
        let this = CheckPlate::alloc(mtm).set_ivars(PlateIvars {
            _live: CHECK_PLATE.live(),
            on_press: RefCell::new(None),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }

    /// Нажатие уходит владельцу; `false` — функции нажатия нет.
    fn press(&self) -> bool {
        let on_press = self.ivars().on_press.borrow().clone();
        match on_press {
            Some(on_press) => {
                on_press();
                true
            }
            None => false,
        }
    }
}

/// Вид флажка.
pub struct CheckBox {
    plate: Retained<CheckPlate>,
    tick: Retained<NSImageView>,
    bar: Retained<NSView>,
    state: Cell<CheckState>,
}

impl CheckBox {
    /// Выключенный флажок с AX-именем `label`; краски ставит [`CheckBox::apply_theme`].
    #[must_use]
    pub fn new(mtm: MainThreadMarker, label: &str) -> Self {
        let plate = CheckPlate::new(mtm);
        plate.setWantsLayer(true);
        plate.setAccessibilityElement(true);
        // SAFETY: неизменяемая строковая константа AppKit.
        plate.setAccessibilityRole(Some(unsafe { NSAccessibilityCheckBoxRole }));
        plate.setAccessibilityLabel(Some(&NSString::from_str(label)));
        let (tick_frame, bar_frame) = check_glyph_frames();
        let tick = NSImageView::initWithFrame(NSImageView::alloc(mtm), tick_frame.rect());
        tick.setImage(icon::image("check", TICK, &NSString::from_str(label)).as_deref());
        tick.setHidden(true);
        let bar = NSView::initWithFrame(NSView::alloc(mtm), bar_frame.rect());
        bar.setWantsLayer(true);
        bar.setHidden(true);
        plate.addSubview(&tick);
        plate.addSubview(&bar);
        Self {
            plate,
            tick,
            bar,
            state: Cell::new(CheckState::Off),
        }
    }

    #[must_use]
    pub fn view(&self) -> &NSView {
        &self.plate
    }

    /// Функция нажатия: её зовут щелчок и `AXPress`. Вызывается на главном потоке изнутри AppKit
    /// и не должна синхронно освобождать флажок.
    pub fn on_press(&self, on_press: impl Fn() + 'static) {
        self.plate.ivars().on_press.replace(Some(Rc::new(on_press)));
    }

    #[must_use]
    pub fn state(&self) -> CheckState {
        self.state.get()
    }

    /// Ставит флажок левым верхним углом в (`x`, `y`) вида-родителя.
    pub fn place(&self, x: f64, y: f64) {
        self.plate
            .setFrame(Frame::new(x, y, CHECK_SIDE, CHECK_SIDE).rect());
    }

    /// Меняет состояние на месте; краски — по теме `colors`.
    pub fn set_state(&self, state: CheckState, colors: &Colors) {
        self.state.set(state);
        self.apply_theme(colors);
    }

    pub fn apply_theme(&self, colors: &Colors) {
        let paint = check_paint(self.state.get(), colors);
        self.tick.setHidden(paint.glyph != CheckGlyph::Tick);
        self.bar.setHidden(paint.glyph != CheckGlyph::Bar);
        self.tick
            .setContentTintColor(Some(&layer::ns_color(paint.ink)));
        let value = NSNumber::new_i32(self.state.get().ax_value());
        // SAFETY: значение AX флажка — `NSNumber`, как у `NSButton` с типом переключателя.
        unsafe { self.plate.setAccessibilityValue(Some(&value)) };
        without_actions(|| {
            if let Some(plate) = self.plate.layer() {
                match paint.fill {
                    Some(fill) => layer::set_fill(&plate, fill),
                    None => plate.setBackgroundColor(None),
                }
                layer::set_line(&plate, paint.ring.map(|ring| (ring, RING)));
                layer::set_radius(&plate, RADIUS);
            }
            if let Some(bar) = self.bar.layer() {
                layer::set_fill(&bar, paint.ink);
                layer::set_radius(&bar, BAR_RADIUS);
            }
        });
    }

    /// Узел флажка в `ui.inspect`: выбран ли он, у частичного — `None`.
    #[must_use]
    pub fn node(&self, id: &str, parent: &str) -> InspectNode {
        let mut node = inspect::node(id, "CheckBox", Some(parent), &self.plate, None, None);
        node.facts.selected = match self.state.get() {
            CheckState::Off => Some(false),
            CheckState::Mixed => None,
            CheckState::On => Some(true),
        };
        node
    }
}

#[cfg(test)]
mod tests {
    use shellio_theme::{AppTheme, Appearance, Cell as ThemeCell, Contrast};

    use super::*;

    /// Выключенный — только линия `text-3`, включённый — заливка и галочка без линии, частичный —
    /// линия и черта цветом `nav-chip`.
    #[test]
    fn paint_follows_the_prototype_rule() {
        let colors = AppTheme::for_cell(ThemeCell::new(Appearance::Light, Contrast::Normal)).colors;
        let off = check_paint(CheckState::Off, &colors);
        assert_eq!(
            (off.fill, off.ring, off.glyph),
            (None, Some(colors.text_3), CheckGlyph::None)
        );
        let on = check_paint(CheckState::On, &colors);
        assert_eq!(
            (on.fill, on.ring, on.glyph, on.ink),
            (
                Some(colors.accent_nav),
                None,
                CheckGlyph::Tick,
                colors.accent_nav_ink
            )
        );
        let mixed = check_paint(CheckState::Mixed, &colors);
        assert_eq!(
            (mixed.fill, mixed.ring, mixed.glyph, mixed.ink),
            (
                None,
                Some(colors.accent_nav),
                CheckGlyph::Bar,
                colors.accent_nav
            )
        );
    }

    /// Галочка 10 и черта 8×2 стоят по середине квадрата 14.
    #[test]
    fn glyphs_sit_in_the_middle() {
        let (tick, bar) = check_glyph_frames();
        assert_eq!(tick, Frame::new(2.0, 2.0, 10.0, 10.0));
        assert_eq!(bar, Frame::new(3.0, 6.0, 8.0, 2.0));
    }

    #[test]
    fn ax_values_follow_the_checkbox_convention() {
        assert_eq!(
            [CheckState::Off, CheckState::On, CheckState::Mixed].map(CheckState::ax_value),
            [0, 1, 2]
        );
    }
}
