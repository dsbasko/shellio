//! `TextArea` — многострочное поле (`textarea.field` прототипа) на `NSTextView` в `NSScrollView`.
//! Текстовый вид не редактор поля: `Enter` переводит строку, ответчик окна — сам вид
//! ([`crate::KeyResponder::TextArea`]). Подложка — правило `.field`: заливка `surface`, линия
//! `line-2`, в фокусе линия и кольцо снаружи кадра цветом `nav-line`; плейсхолдер `text-3` лежит
//! под прозрачным текстовым видом, пока текста нет. Значение от владельца ставится, только если
//! оно другое: эхо введённого каретку не трогает.

use std::cell::{Cell, RefCell};

use objc2::rc::{self, Retained};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions, NSFont, NSMutableParagraphStyle, NSResponder,
    NSScrollView, NSText, NSTextField, NSTextView, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::CALayer;
use shellio_theme::AppTheme;

use crate::components::text_field::{FIELD_PAD_X, FIELD_PAD_Y, TextFieldState, set_substitutions};
use crate::counters::{Live, counter};
use crate::inspect::{self, InspectNode, NodeState};
use crate::layer::{self, without_actions};
use crate::panel_stub::lined_text;
use crate::surface::LINE_WIDTH;

counter!(AREA_TEXT, Class, "ShellioTextArea");

/// Высота поля в `lines` строк текста с отступами и линией (`<textarea rows>`).
#[must_use]
pub fn text_area_height(theme: &AppTheme, lines: usize) -> f64 {
    lines.max(1) as f64 * theme.metrics.line_height.body + 2.0 * (FIELD_PAD_Y + LINE_WIDTH)
}

/// Получатель текста после правки пользователя.
type OnChange = Box<dyn Fn(String)>;

struct AreaIvars {
    _live: Live,
    /// Подложка: перекрашивается при входе ввода и уходе.
    plate: rc::Weak<NSView>,
    ring: Retained<CALayer>,
    placeholder: Retained<NSTextField>,
    theme: Cell<AppTheme>,
    on_change: RefCell<Option<OnChange>>,
}

define_class!(
    // SAFETY: NSTextView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop`
    // у класса нет.
    #[unsafe(super(NSTextView, NSText, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioTextArea"]
    #[ivars = AreaIvars]
    struct AreaText;

    impl AreaText {
        // SAFETY: селектор и результат — как у `didChangeText` NSText: его зовёт только правка
        // пользователя, `setString:` владельца — нет.
        #[unsafe(method(didChangeText))]
        fn did_change_text(&self) {
            // SAFETY: тот же селектор у суперкласса без аргументов: он рассылает уведомление.
            let _: () = unsafe { msg_send![super(self), didChangeText] };
            let value = self.string().to_string();
            self.ivars().placeholder.setHidden(!value.is_empty());
            if let Some(on_change) = self.ivars().on_change.borrow().as_ref() {
                on_change(value);
            }
        }

        // SAFETY: селектор и результат — как у `becomeFirstResponder` NSResponder.
        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            // SAFETY: тот же селектор у суперкласса без аргументов.
            let became: bool = unsafe { msg_send![super(self), becomeFirstResponder] };
            if became {
                self.paint(true);
            }
            became
        }

        // SAFETY: селектор и результат — как у `resignFirstResponder` NSResponder.
        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            // SAFETY: тот же селектор у суперкласса без аргументов.
            let resigned: bool = unsafe { msg_send![super(self), resignFirstResponder] };
            if resigned {
                self.paint(false);
            }
            resigned
        }
    }
);

impl AreaText {
    fn new(
        mtm: MainThreadMarker,
        plate: &NSView,
        ring: Retained<CALayer>,
        placeholder: Retained<NSTextField>,
        theme: &AppTheme,
    ) -> Retained<AreaText> {
        let this = AreaText::alloc(mtm).set_ivars(AreaIvars {
            _live: AREA_TEXT.live(),
            plate: rc::Weak::new(plate),
            ring,
            placeholder,
            theme: Cell::new(*theme),
            on_change: RefCell::new(None),
        });
        // SAFETY: назначенный инициализатор NSTextView со своим набором текста, ivars уже заданы.
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }

    fn focused(&self) -> bool {
        self.window()
            .and_then(|window| window.firstResponder())
            .is_some_and(|responder| {
                let responder: &AnyObject = &responder;
                let own: &AnyObject = self.as_ref();
                std::ptr::eq(responder, own)
            })
    }

    /// Подложка `.field` и кольцо `.field:focus`.
    fn paint(&self, focused: bool) {
        let Some(plate) = self.ivars().plate.load() else {
            return;
        };
        let theme = self.ivars().theme.get();
        let colors = &theme.colors;
        let radius = theme.metrics.radius.control;
        let line = if focused {
            colors.accent_nav_line
        } else {
            colors.line_2
        };
        let ring = &self.ivars().ring;
        without_actions(|| {
            if let Some(layer) = plate.layer() {
                layer::set_fill(&layer, colors.surface);
                layer::set_line(&layer, Some((line, LINE_WIDTH)));
                // Кольцо лежит снаружи кадра: обрезка по кадру его срезала бы.
                layer::set_corner(&layer, radius);
            }
            layer::set_line(
                ring,
                focused.then_some((colors.accent_nav_line, LINE_WIDTH)),
            );
            layer::set_corner(ring, radius + LINE_WIDTH);
        });
    }
}

/// Многострочное поле на главном потоке. Виды строятся один раз.
pub(crate) struct TextArea {
    plate: Retained<NSView>,
    scroll: Retained<NSScrollView>,
    text: Retained<AreaText>,
    placeholder_text: RefCell<String>,
}

impl TextArea {
    /// `on_change` получает текст после каждой правки пользователя на главном потоке изнутри
    /// AppKit.
    pub(crate) fn new(
        mtm: MainThreadMarker,
        theme: &AppTheme,
        label: &str,
        on_change: impl Fn(String) + 'static,
    ) -> TextArea {
        let plate = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        plate.setWantsLayer(true);
        let ring = CALayer::new();
        if let Some(layer) = plate.layer() {
            layer.addSublayer(&ring);
        }
        // Плейсхолдер под прозрачным текстовым видом: щелчок по нему достаётся полю.
        let placeholder = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        placeholder.setAccessibilityElement(false);
        plate.addSubview(&placeholder);
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::ZERO);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        plate.addSubview(&scroll);
        let text = AreaText::new(mtm, &plate, ring, placeholder, theme);
        text.setRichText(false);
        text.setDrawsBackground(false);
        text.setAllowsUndo(true);
        text.setVerticallyResizable(true);
        text.setHorizontallyResizable(false);
        text.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        text.setMinSize(NSSize::new(0.0, 0.0));
        text.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
        text.setTextContainerInset(NSSize::new(FIELD_PAD_X, FIELD_PAD_Y));
        // SAFETY: контейнер текста текстового вида читается на главном потоке и удерживается;
        // `setLineFragmentPadding:` принимает CGFloat: текст начинается от отступа `.field`.
        unsafe {
            if let Some(container) = text.textContainer() {
                container.setLineFragmentPadding(0.0);
            }
        }
        // Пути в поле буквальные: типографские кавычки и тире, замены и исправления их испортили бы.
        set_substitutions(&text, false);
        text.setAccessibilityLabel(Some(&NSString::from_str(label)));
        scroll.setDocumentView(Some(&text));
        text.ivars().on_change.replace(Some(Box::new(on_change)));
        let area = TextArea {
            plate,
            scroll,
            text,
            placeholder_text: RefCell::new(String::new()),
        };
        area.apply_theme();
        area
    }

    pub(crate) fn view(&self) -> &NSView {
        &self.plate
    }

    /// Текст поля, включая ввод пользователя.
    pub(crate) fn value(&self) -> String {
        self.text.string().to_string()
    }

    /// Значение от владельца; то же, что в поле, ничего не меняет.
    pub(crate) fn set_value(&self, value: &str) {
        if self.value() == value {
            return;
        }
        self.text.setString(&NSString::from_str(value));
        self.text.ivars().placeholder.setHidden(!value.is_empty());
    }

    pub(crate) fn set_placeholder(&self, placeholder: &str) {
        if *self.placeholder_text.borrow() == placeholder {
            return;
        }
        placeholder.clone_into(&mut self.placeholder_text.borrow_mut());
        self.apply_theme();
    }

    /// AX-имя поля.
    pub(crate) fn set_label(&self, label: &str) {
        self.text
            .setAccessibilityLabel(Some(&NSString::from_str(label)));
    }

    pub(crate) fn set_theme(&self, theme: &AppTheme) {
        if self.text.ivars().theme.get() == *theme {
            return;
        }
        self.text.ivars().theme.set(*theme);
        self.apply_theme();
    }

    /// Отдаёт ввод полю. `false` — поле не в окне или окно отказало.
    pub(crate) fn focus(&self) -> bool {
        if self.text.focused() {
            return true;
        }
        self.text
            .window()
            .is_some_and(|window| window.makeFirstResponder(Some(&self.text)))
    }

    /// Ввод у поля.
    pub(crate) fn is_editing(&self) -> bool {
        self.text.focused()
    }

    fn apply_theme(&self) {
        let theme = self.text.ivars().theme.get();
        let colors = &theme.colors;
        let font = NSFont::systemFontOfSize(theme.metrics.font.tab);
        let line = theme.metrics.line_height.body;
        let paragraph = NSMutableParagraphStyle::new();
        paragraph.setMinimumLineHeight(line);
        paragraph.setMaximumLineHeight(line);
        let ink = layer::ns_color(colors.text);
        self.text.setFont(Some(&font));
        self.text.setTextColor(Some(&ink));
        self.text.setInsertionPointColor(Some(&ink));
        self.text.setDefaultParagraphStyle(Some(&paragraph));
        let placeholder = &self.text.ivars().placeholder;
        let muted = layer::ns_color(colors.text_3);
        placeholder.setFont(Some(&font));
        placeholder.setTextColor(Some(&muted));
        placeholder.setAttributedStringValue(&lined_text(
            &self.placeholder_text.borrow(),
            &font,
            &muted,
            line,
            objc2_app_kit::NSTextAlignment::Natural,
        ));
        self.text.paint(self.text.focused());
        self.place();
    }

    /// Части по кадру подложки: прокрутка внутри линии, плейсхолдер — на месте первой строки.
    pub(crate) fn place(&self) {
        let bounds = self.plate.bounds();
        let (width, height) = (bounds.size.width, bounds.size.height);
        let line = self.text.ivars().theme.get().metrics.line_height.body;
        let inner = NSRect::new(
            NSPoint::new(LINE_WIDTH, LINE_WIDTH),
            NSSize::new(
                (width - 2.0 * LINE_WIDTH).max(0.0),
                (height - 2.0 * LINE_WIDTH).max(0.0),
            ),
        );
        without_actions(|| {
            self.text.ivars().ring.setFrame(NSRect::new(
                NSPoint::new(-LINE_WIDTH, -LINE_WIDTH),
                NSSize::new(width + 2.0 * LINE_WIDTH, height + 2.0 * LINE_WIDTH),
            ));
            self.scroll.setFrame(inner);
            let size = self.scroll.contentSize();
            let mut frame = self.text.frame();
            frame.size.width = size.width;
            frame.size.height = frame.size.height.max(size.height);
            self.text.setFrame(frame);
            // Подложка без переворота оси: первая строка — от её верха.
            let x = LINE_WIDTH + FIELD_PAD_X - crate::style::LABEL_INSET;
            let y = height - LINE_WIDTH - FIELD_PAD_Y - line;
            self.text.ivars().placeholder.setFrame(NSRect::new(
                NSPoint::new(x, y),
                NSSize::new(
                    (width - 2.0 * (LINE_WIDTH + FIELD_PAD_X) + 2.0 * crate::style::LABEL_INSET)
                        .max(0.0),
                    line,
                ),
            ));
        });
    }

    /// Узел поля для `ui.inspect`: кадр подложки, кольцо фокуса тенью-кольцом, AX-имя, ввод и
    /// состояние.
    pub(crate) fn inspect(&self, id: &str, parent: Option<&str>) -> InspectNode {
        let state = NodeState::TextField {
            state: TextFieldState {
                value: self.value(),
                placeholder: self.placeholder_text.borrow().clone(),
                editable: true,
            },
            editing: self.is_editing(),
        };
        let mut node = inspect::node(id, "TextArea", parent, &self.plate, Some(true), Some(state))
            .with_shadow_layers(&[], &self.text.ivars().ring);
        node.facts.label = inspect::text(self.text.accessibilityLabel());
        node.facts.first_responder = self.is_editing();
        // Набор поля — у текстового вида: шрифт, цвет и строка абзаца по умолчанию. Длинный текст
        // прокручивается, а не обрезается многоточием, как `<textarea>` паспорта.
        let style = node.style.get_or_insert_with(Default::default);
        style.font = self.text.font().as_deref().map(crate::style::font_facts);
        style.color = self
            .text
            .textColor()
            .and_then(|color| crate::style::rgba(&color));
        style.line_height = self
            .text
            .defaultParagraphStyle()
            .map(|paragraph| paragraph.minimumLineHeight())
            .filter(|line| *line > 0.0);
        node.truncated = Some(false);
        node
    }
}

#[cfg(test)]
mod tests {
    use shellio_theme::{Appearance, Cell as ThemeCell, Contrast};

    use super::*;

    /// Три строки `textarea` — три строки текста с отступами `.field` и линией; одна строка —
    /// высота однострочного поля формы.
    #[test]
    fn height_counts_lines_padding_and_line() {
        let theme = AppTheme::for_cell(ThemeCell::new(Appearance::Light, Contrast::Normal));
        let line = theme.metrics.line_height.body;
        assert_eq!(text_area_height(&theme, 3), 3.0 * line + 14.0);
        assert_eq!(
            text_area_height(&theme, 1),
            crate::components::text_field::preferred_height(&theme)
        );
        assert_eq!(text_area_height(&theme, 0), text_area_height(&theme, 1));
    }
}
