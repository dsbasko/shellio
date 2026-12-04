//! Переключатель — правило `.toggle` прототипа (`K.toggle`, `app.css:271`–`:273`): дорожка 30×18
//! с радиусом 9 цветом `chrome-press`, включённая — `nav-chip`; ручка 14 цветом `nav-ink` в 2 от
//! края, у включённого сдвинута на 12. Смена состояния идёт переходом `--dur` и `--ease`, при
//! Reduce Motion — сразу. Своего тона наведения и нажатия нет, как в прототипе. Щелчок и `AXPress`
//! зовут функцию нажатия владельца; без неё щелчок уходит виду под переключателем.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityCheckBoxRole, NSAccessibilitySwitchSubrole, NSEvent,
    NSResponder, NSView,
};
use objc2_foundation::{NSNumber, NSRect, NSString};
use objc2_quartz_core::{CABasicAnimation, CALayer, CAMediaTiming, CAMediaTimingFunction};
use shellio_theme::{AppTheme, Colors, Motion, Srgb8};

use crate::app::App;
use crate::chrome_bar::Frame;
use crate::counters::{Live, counter};
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::piece::ns_rect;

counter!(PRESS_PLATE, Class, "ShellioPressPlate");

/// Ширина и высота дорожки переключателя.
pub const TOGGLE_SIZE: (f64, f64) = (30.0, 18.0);
/// Сторона ручки.
pub const TOGGLE_KNOB: f64 = 14.0;
const KNOB_INSET: f64 = 2.0;
const KNOB_SHIFT: f64 = 12.0;
const KNOB_ANIMATION: &str = "shellio.toggle.knob";
const FADE_ANIMATION: &str = "shellio.toggle.fade";

/// Краски переключателя: дорожка и ручка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TogglePaint {
    pub track: Srgb8,
    pub knob: Srgb8,
}

/// Краски переключателя `on` по токенам темы.
#[must_use]
pub fn toggle_paint(on: bool, colors: &Colors) -> TogglePaint {
    TogglePaint {
        track: if on {
            colors.accent_nav
        } else {
            colors.chrome_press
        },
        knob: colors.accent_nav_ink,
    }
}

/// Кадр ручки в дорожке: в 2 от края, у включённого сдвинут на 12.
#[must_use]
pub fn toggle_knob_frame(on: bool) -> Frame {
    let x = KNOB_INSET + if on { KNOB_SHIFT } else { 0.0 };
    Frame::new(x, KNOB_INSET, TOGGLE_KNOB, TOGGLE_KNOB)
}

/// Смена `was` → `now` идёт переходом: состояние изменилось и движение не уменьшено.
#[must_use]
pub fn toggle_animates(was: bool, now: bool, motion: Motion) -> bool {
    was != now
        && match motion {
            Motion::Normal => true,
            Motion::Reduced => false,
        }
}

/// Узел контрола в `ui.inspect`: id, класс и ключ сверки.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PartKey {
    pub id: String,
    pub class: &'static str,
    pub ck: Option<String>,
}

impl PartKey {
    /// Корень `id` с ключом `ck` и части `<id>.<суффикс>` с ключами `<ck>.<суффикс>`.
    pub(crate) fn parts(
        id: &str,
        ck: Option<&str>,
        root: &'static str,
        parts: &[(&str, &'static str)],
    ) -> Vec<PartKey> {
        let mut keys = vec![PartKey {
            id: id.to_owned(),
            class: root,
            ck: ck.map(str::to_owned),
        }];
        keys.extend(parts.iter().map(|(suffix, class)| PartKey {
            id: format!("{id}.{suffix}"),
            class,
            ck: ck.map(|ck| format!("{ck}.{suffix}")),
        }));
        keys
    }

    /// Узел с ключом сверки этой части, если он есть.
    pub(crate) fn keyed(&self, node: InspectNode) -> InspectNode {
        match &self.ck {
            Some(ck) => node.with_ck(ck.clone()),
            None => node,
        }
    }
}

/// Узлы переключателя: дорожка `Toggle` и ручка `ToggleKnob` (`<ck>.knob`).
pub(crate) fn toggle_keys(id: &str, ck: Option<&str>) -> Vec<PartKey> {
    PartKey::parts(id, ck, "Toggle", &[("knob", "ToggleKnob")])
}

/// Значение AX переключателя и радио-кнопки: 0 — выключен, 1 — включён.
pub(crate) fn ax_value(view: &NSView, on: bool) {
    let value = NSNumber::new_i32(i32::from(on));
    // SAFETY: значение AX переключателя — `NSNumber`, как у `NSButton` с типом переключателя.
    unsafe { view.setAccessibilityValue(Some(&value)) };
}

pub(crate) struct PlateIvars {
    _live: Live,
    on_press: RefCell<Option<Rc<dyn Fn()>>>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioPressPlate"]
    #[ivars = PlateIvars]
    pub(crate) struct PressPlate;

    impl PressPlate {
        // SAFETY: селектор и аргумент — как у `mouseDown:` NSResponder. Без функции нажатия
        // щелчок уходит дальше по цепочке ответчиков: строка под контролом получает его сама.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if !self.press() {
                // SAFETY: тот же селектор у суперкласса NSView с тем же событием.
                let () = unsafe { msg_send![super(self), mouseDown: event] };
            }
        }

        // SAFETY: селектор и результат — как у `accessibilityPerformPress` NSAccessibility:
        // `AXPress` — то же нажатие, что щелчок.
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

impl PressPlate {
    /// Слоистая подложка контрола с ролью `role`, подролью `subrole` и AX-именем `label`.
    pub(crate) fn new(
        mtm: MainThreadMarker,
        role: &objc2_app_kit::NSAccessibilityRole,
        subrole: Option<&objc2_app_kit::NSAccessibilitySubrole>,
        label: &str,
    ) -> Retained<PressPlate> {
        let this = PressPlate::alloc(mtm).set_ivars(PlateIvars {
            _live: PRESS_PLATE.live(),
            on_press: RefCell::new(None),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let plate: Retained<PressPlate> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        plate.setWantsLayer(true);
        plate.setAccessibilityElement(true);
        plate.setAccessibilityRole(Some(role));
        plate.setAccessibilitySubrole(subrole);
        plate.setAccessibilityLabel(Some(&NSString::from_str(label)));
        plate
    }

    pub(crate) fn set_on_press(&self, on_press: Rc<dyn Fn()>) {
        self.ivars().on_press.replace(Some(on_press));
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

/// Переключатель на главном потоке. Один вид на строку: состояние меняется на месте.
pub struct Toggle {
    plate: Retained<PressPlate>,
    /// Прежний цвет дорожки на время перехода: гаснет поверх нового.
    fade: Retained<NSView>,
    knob: Retained<NSView>,
    on: Cell<bool>,
    theme: Cell<AppTheme>,
    motion: Cell<Motion>,
}

impl Toggle {
    /// Переключатель в состоянии `on` с AX-именем `label`. Первое состояние ставится без перехода.
    #[must_use]
    pub fn new(app: &App, theme: &AppTheme, motion: Motion, label: &str, on: bool) -> Toggle {
        let mtm = app.mtm();
        // SAFETY: роль и подроль доступности — неизменяемые константы AppKit.
        let (role, subrole) =
            unsafe { (NSAccessibilityCheckBoxRole, NSAccessibilitySwitchSubrole) };
        let plate = PressPlate::new(mtm, role, Some(subrole), label);
        let (width, height) = TOGGLE_SIZE;
        let bounds = Frame::new(0.0, 0.0, width, height);
        let fade = NSView::initWithFrame(NSView::alloc(mtm), ns_rect(bounds));
        fade.setWantsLayer(true);
        fade.setAccessibilityElement(false);
        fade.setAlphaValue(0.0);
        let knob = NSView::initWithFrame(NSView::alloc(mtm), ns_rect(toggle_knob_frame(on)));
        knob.setWantsLayer(true);
        knob.setAccessibilityElement(false);
        plate.addSubview(&fade);
        plate.addSubview(&knob);
        let toggle = Toggle {
            plate,
            fade,
            knob,
            on: Cell::new(on),
            theme: Cell::new(*theme),
            motion: Cell::new(motion),
        };
        toggle.paint();
        toggle
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        &self.plate
    }

    #[must_use]
    pub fn is_on(&self) -> bool {
        self.on.get()
    }

    /// Функция нажатия: её зовут щелчок и `AXPress`. Вызывается на главном потоке изнутри AppKit
    /// и не должна синхронно освобождать переключатель.
    pub fn on_press(&self, on_press: impl Fn() + 'static) {
        self.plate.set_on_press(Rc::new(on_press));
    }

    /// Меняет состояние на месте: ручка и дорожка сразу стоят в новом состоянии, переход идёт
    /// поверх по правилу [`toggle_animates`].
    pub fn set_on(&self, on: bool) {
        let was = self.on.replace(on);
        if was == on {
            return;
        }
        let colors = self.theme.get().colors;
        let from_track = toggle_paint(was, &colors).track;
        self.paint();
        if toggle_animates(was, on, self.motion.get()) {
            self.animate(was, from_track);
        }
    }

    /// Состояние сразу, без перехода: вид, переиспользованный под другое содержимое, не
    /// показывает чужую смену.
    pub(crate) fn set_on_now(&self, on: bool) {
        self.on.set(on);
        self.stop();
        self.paint();
    }

    /// AX-имя: у переиспользованного вида оно меняется вместе с содержимым.
    pub(crate) fn set_label(&self, label: &str) {
        self.plate
            .setAccessibilityLabel(Some(&NSString::from_str(label)));
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        self.theme.set(*theme);
        self.paint();
    }

    /// Движение: при `Reduced` идущий переход снимается, переключатель сразу в своём состоянии.
    pub fn set_motion(&self, motion: Motion) {
        self.motion.set(motion);
        if motion == Motion::Reduced {
            self.stop();
        }
    }

    /// Узлы `ui.inspect`: дорожка `<id>` и ручка `<id>.knob`; с ключом `ck` — ключи сверки `<ck>`
    /// и `<ck>.knob`.
    #[must_use]
    pub fn inspect_keyed(
        &self,
        id: &str,
        parent: Option<&str>,
        ck: Option<&str>,
    ) -> Vec<InspectNode> {
        let keys = toggle_keys(id, ck);
        let views: [&NSView; 2] = [&self.plate, &self.knob];
        let mut nodes: Vec<InspectNode> = keys
            .iter()
            .zip(views)
            .enumerate()
            .map(|(at, (key, view))| {
                let parent = if at == 0 { parent } else { Some(id) };
                key.keyed(inspect::node(&key.id, key.class, parent, view, None, None))
            })
            .collect();
        if let Some(track) = nodes.first_mut() {
            track.facts.selected = Some(self.on.get());
        }
        nodes
    }

    fn paint(&self) {
        let on = self.on.get();
        let paint = toggle_paint(on, &self.theme.get().colors);
        ax_value(&self.plate, on);
        without_actions(|| {
            self.knob.setFrame(ns_rect(toggle_knob_frame(on)));
            if let Some(track) = self.plate.layer() {
                layer::set_line(&track, None);
                layer::set_fill(&track, paint.track);
                layer::set_radius(&track, TOGGLE_SIZE.1 / 2.0);
            }
            if let Some(fade) = self.fade.layer() {
                layer::set_radius(&fade, TOGGLE_SIZE.1 / 2.0);
            }
            if let Some(knob) = self.knob.layer() {
                layer::set_fill(&knob, paint.knob);
                layer::set_radius(&knob, TOGGLE_KNOB / 2.0);
            }
        });
    }

    /// Ручка едет из прежнего места, прежний цвет дорожки гаснет поверх нового.
    fn animate(&self, was: bool, from_track: Srgb8) {
        let tokens = AppTheme::motion(Motion::Normal);
        let timing = |animation: &CABasicAnimation| {
            animation.setDuration(tokens.duration_ms / 1000.0);
            let easing = tokens.easing;
            animation.setTimingFunction(Some(&CAMediaTimingFunction::functionWithControlPoints(
                easing.x1 as f32,
                easing.y1 as f32,
                easing.x2 as f32,
                easing.y2 as f32,
            )));
        };
        let shift = toggle_knob_frame(was).x - toggle_knob_frame(self.on.get()).x;
        if let Some(knob) = self.knob.layer() {
            add_animation(
                &knob,
                "transform.translation.x",
                shift,
                0.0,
                KNOB_ANIMATION,
                timing,
            );
        }
        if let Some(fade) = self.fade.layer() {
            without_actions(|| layer::set_fill(&fade, from_track));
            add_animation(&fade, "opacity", 1.0, 0.0, FADE_ANIMATION, timing);
        }
    }

    fn stop(&self) {
        if let Some(knob) = self.knob.layer() {
            knob.removeAnimationForKey(&NSString::from_str(KNOB_ANIMATION));
        }
        if let Some(fade) = self.fade.layer() {
            fade.removeAnimationForKey(&NSString::from_str(FADE_ANIMATION));
        }
    }
}

/// Явная анимация числового свойства `path` слоя от `from` к `to` под ключом `key`.
fn add_animation(
    layer: &CALayer,
    path: &str,
    from: f64,
    to: f64,
    key: &str,
    timing: impl Fn(&CABasicAnimation),
) {
    let animation = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str(path)));
    let (from, to) = (NSNumber::new_f64(from), NSNumber::new_f64(to));
    // SAFETY: значения — NSNumber, как ждут числовые ключи `transform.translation.x` и `opacity`.
    unsafe {
        animation.setFromValue(Some(&from));
        animation.setToValue(Some(&to));
    }
    timing(&animation);
    layer.addAnimation_forKey(&animation, Some(&NSString::from_str(key)));
}

#[cfg(test)]
mod tests {
    use shellio_theme::{Appearance, Cell as ThemeCell, Contrast};

    use super::*;

    /// Выключенная дорожка — `chrome-press`, включённая — `nav-chip`, ручка — `nav-ink` в обеих
    /// темах.
    #[test]
    fn paint_follows_the_prototype_rule() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let colors = AppTheme::for_cell(ThemeCell::new(appearance, Contrast::Normal)).colors;
            assert_eq!(
                toggle_paint(false, &colors),
                TogglePaint {
                    track: colors.chrome_press,
                    knob: colors.accent_nav_ink
                }
            );
            assert_eq!(
                toggle_paint(true, &colors),
                TogglePaint {
                    track: colors.accent_nav,
                    knob: colors.accent_nav_ink
                }
            );
        }
    }

    /// Дорожка 30×18, ручка 14 в 2 от края, у включённого — на 12 правее: справа тоже 2.
    #[test]
    fn knob_sits_two_points_inside_and_shifts_twelve() {
        assert_eq!(TOGGLE_SIZE, (30.0, 18.0));
        assert_eq!(toggle_knob_frame(false), Frame::new(2.0, 2.0, 14.0, 14.0));
        let on = toggle_knob_frame(true);
        assert_eq!(on, Frame::new(14.0, 2.0, 14.0, 14.0));
        assert_eq!(TOGGLE_SIZE.0 - (on.x + on.width), 2.0);
        assert_eq!(TOGGLE_SIZE.1 - (on.y + on.height), 2.0);
    }

    /// Дорожка несёт ключ строки, ручка — `<ck>.knob`; без ключа узлы ключей не несут.
    #[test]
    fn toggle_nodes_are_the_track_and_its_knob() {
        let keyed = toggle_keys("row.toggle", Some("zone.center.part.1.body.row.4.toggle"));
        assert_eq!(
            keyed,
            [
                PartKey {
                    id: "row.toggle".to_owned(),
                    class: "Toggle",
                    ck: Some("zone.center.part.1.body.row.4.toggle".to_owned()),
                },
                PartKey {
                    id: "row.toggle.knob".to_owned(),
                    class: "ToggleKnob",
                    ck: Some("zone.center.part.1.body.row.4.toggle.knob".to_owned()),
                },
            ]
        );
        assert!(toggle_keys("t", None).iter().all(|key| key.ck.is_none()));
        assert_eq!(toggle_keys("t", None)[1].id, "t.knob");
    }

    /// Переход только при смене состояния и обычном движении: Reduce Motion — сразу.
    #[test]
    fn transition_only_on_change_with_normal_motion() {
        assert!(toggle_animates(false, true, Motion::Normal));
        assert!(toggle_animates(true, false, Motion::Normal));
        assert!(!toggle_animates(false, true, Motion::Reduced));
        assert!(!toggle_animates(true, false, Motion::Reduced));
        assert!(!toggle_animates(true, true, Motion::Normal));
    }
}
