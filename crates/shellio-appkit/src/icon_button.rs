//! Кнопка-значок без рамки: `NSButton` с одной картинкой, AX-именем и подсказкой. Общий контрол
//! кнопок полосы вкладок и кнопок строк дерева. Краску значка задаёт владелец через
//! `contentTintColor` или тонами [`IconButton::track`]: тогда кнопка перекрашивается сама под
//! указателем (`.ib:hover`, `.tree-more:hover`).

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSCellImagePosition, NSControl, NSEvent, NSImageScaling,
    NSResponder, NSView,
};
use objc2_foundation::{NSRect, NSString};

use crate::button::ButtonPress;
use crate::counters::{Live, counter};
use crate::icon;
use crate::pointer::{self, Pointer, Tone, Tones};

counter!(ICON_BUTTON, Class, "ShellioIconButton");

pub(crate) struct IconButtonIvars {
    _live: Live,
    /// Кнопка берёт фокус клавиатуры и входит в цикл Tab. Кнопка строки списка его не берёт:
    /// строку и её действия ведут клавиши панели.
    focusable: bool,
    /// Положение указателя и тоны кнопки, если она за ним следит.
    pointer: Pointer,
    /// Скругление заливки под указателем.
    radius: Cell<f64>,
}

define_class!(
    // SAFETY: NSButton не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSButton, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioIconButton"]
    #[ivars = IconButtonIvars]
    pub(crate) struct IconButton;

    impl IconButton {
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
            self.repaint(self.ivars().pointer.set(ButtonPress::Hover, self.isEnabled()));
        }

        // SAFETY: селектор и аргумент — как у `mouseExited:` NSResponder.
        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.repaint(self.ivars().pointer.set(ButtonPress::Rest, self.isEnabled()));
        }

        // SAFETY: селектор и аргумент — как у `mouseDown:` NSResponder. `mouseDown:` NSButton ведёт
        // нажатие до отпускания и только потом возвращается: всё это время кнопка нажата.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.repaint(self.ivars().pointer.set(ButtonPress::Pressed, self.isEnabled()));
            // SAFETY: тот же селектор у суперкласса с тем же аргументом.
            let _: () = unsafe { msg_send![super(self), mouseDown: event] };
            self.repaint(self.ivars().pointer.release(self, self.isEnabled()));
        }
    }
);

impl IconButton {
    /// Кнопка без значка. `focusable` — берёт ли она фокус клавиатуры.
    pub(crate) fn new(mtm: MainThreadMarker, focusable: bool) -> Retained<IconButton> {
        let this = IconButton::alloc(mtm).set_ivars(IconButtonIvars {
            _live: ICON_BUTTON.live(),
            focusable,
            pointer: Pointer::default(),
            radius: Cell::new(0.0),
        });
        // SAFETY: назначенный инициализатор NSButton (через NSControl), ivars уже заданы.
        let button: Retained<IconButton> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        button.setBordered(false);
        button.setTitle(&NSString::from_str(""));
        button.setImagePosition(NSCellImagePosition::ImageOnly);
        button.setImageScaling(NSImageScaling::ScaleProportionallyDown);
        button
    }

    /// Значок темы `icon` со стороной `size`, AX-имя `label`, подсказка `tip` и AX-help `help`.
    pub(crate) fn describe(&self, icon: &str, size: f64, label: &str, tip: &str, help: &str) {
        let label = NSString::from_str(label);
        self.setImage(icon::image(icon, size, &label).as_deref());
        self.setAccessibilityLabel(Some(&label));
        self.setToolTip(Some(&NSString::from_str(tip)));
        self.setAccessibilityHelp(Some(&NSString::from_str(help)));
    }

    /// Кнопка сама красится тонами `tones` по положению указателя: заливка со скруглением
    /// `radius` и цвет значка. Красит её сразу по текущему положению указателя.
    pub(crate) fn track(&self, tones: Tones, radius: f64) {
        self.ivars().radius.set(radius);
        let tone = self.ivars().pointer.track(self, tones, self.isEnabled());
        self.repaint(Some(tone));
    }

    /// Положение указателя забыто: кнопка в покое, пока он снова не войдёт. Скрытие вида
    /// `mouseExited:` не присылает.
    pub(crate) fn reset_pointer(&self) {
        self.repaint(self.ivars().pointer.reset(self.isEnabled()));
    }

    fn repaint(&self, tone: Option<Tone>) {
        if let Some(tone) = tone {
            pointer::paint_button(self, tone, self.ivars().radius.get());
        }
    }
}
