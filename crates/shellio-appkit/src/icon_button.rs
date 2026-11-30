//! Кнопка-значок без рамки: `NSButton` с одной картинкой, AX-именем и подсказкой. Общий контрол
//! кнопок полосы вкладок и кнопок строк дерева. Краску значка задаёт владелец через
//! `contentTintColor`.

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSCellImagePosition, NSControl, NSImageScaling, NSResponder, NSView,
};
use objc2_foundation::{NSRect, NSString};

use crate::counters::{Live, counter};
use crate::icon;

counter!(ICON_BUTTON, Class, "ShellioIconButton");

pub(crate) struct IconButtonIvars {
    _live: Live,
    /// Кнопка берёт фокус клавиатуры и входит в цикл Tab. Кнопка строки списка его не берёт:
    /// строку и её действия ведут клавиши панели.
    focusable: bool,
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
    }
);

impl IconButton {
    /// Кнопка без значка. `focusable` — берёт ли она фокус клавиатуры.
    pub(crate) fn new(mtm: MainThreadMarker, focusable: bool) -> Retained<IconButton> {
        let this = IconButton::alloc(mtm).set_ivars(IconButtonIvars {
            _live: ICON_BUTTON.live(),
            focusable,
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
}
