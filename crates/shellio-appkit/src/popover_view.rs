//! Вид поповера: плашка верхним слоем главного окна по размещению [`crate::popover::layout`], без
//! затемнения. Щелчок мимо плашки поповер не забирает: он доходит до вида под ним, а закрывает
//! поповер владелец — как в прототипе, где щелчок мимо и закрывает поповер, и нажимает цель.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{NSEvent, NSFont, NSFontWeightSemibold, NSResponder, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::CALayer;
use shellio_theme::{AppTheme, Shadow};

use crate::app::App;
use crate::chrome_bar::Frame;
use crate::counters::{Live, counter};
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::piece::Piece;
use crate::popover::{Anchor, POPOVER_WIDTH, PopoverSpec, layout};
use crate::style;
use crate::window::MainWindow;

counter!(POPOVER_OWNER, Owner, "Popover");
counter!(POPOVER_BOX, Class, "ShellioPopoverBox");

/// Линия плашки.
const BORDER: f64 = 1.0;

/// Состав поповера. `ck` — ключ сверки плашки и начало ключей её частей.
#[derive(Clone, Debug, PartialEq)]
pub struct PopoverContent {
    pub ck: String,
    /// Заголовок шапки; `None` — шапки нет.
    pub title: Option<String>,
    /// Ширина плашки вместе с линиями; `None` — [`POPOVER_WIDTH`].
    pub width: Option<f64>,
    /// Высота содержимого тела без полей.
    pub body: f64,
}

struct BoxIvars {
    _live: Live,
    /// Вид сам щелчков не принимает: щелчок мимо его подвидов уходит виду под ним.
    through: bool,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioPopoverBox"]
    #[ivars = BoxIvars]
    struct PopoverBox;

    impl PopoverBox {
        // SAFETY: селектор и результат — как у `isFlipped` NSView.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // SAFETY: селектор и результат — как у `mouseDownCanMoveWindow` NSView: плашка над
        // полосой заголовка окно не двигает.
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn mouse_down_can_move_window(&self) -> bool {
            false
        }

        // SAFETY: селектор, аргумент и результат — как у `hitTest:` NSView.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            // SAFETY: реализация `hitTest:` NSView с тем же аргументом.
            let hit: *mut NSView = unsafe { msg_send![super(self), hitTest: point] };
            let ours: &NSView = self;
            if self.ivars().through && std::ptr::eq(hit.cast_const(), ours) {
                std::ptr::null_mut()
            } else {
                hit
            }
        }

        // SAFETY: селектор и аргумент — как у `mouseDown:` NSResponder. Щелчок по плашке мимо её
        // контролов остаётся здесь: по цепочке ответчиков к видам под поповером он не уходит.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {}
    }
);

impl PopoverBox {
    fn new(mtm: MainThreadMarker, through: bool) -> Retained<Self> {
        let this = PopoverBox::alloc(mtm).set_ivars(BoxIvars {
            _live: POPOVER_BOX.live(),
            through,
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<PopoverBox> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        view.setWantsLayer(true);
        view
    }
}

/// Поповер на главном потоке. Один вид на всё время окна: состав меняет
/// [`Popover::set_content`], тело — [`Popover::set_body`], показ — [`Popover::show`] и
/// [`Popover::hide`].
pub struct Popover {
    _live: Live,
    /// Слой на всё содержимое окна: сам щелчков не принимает.
    root: Retained<PopoverBox>,
    casters: Vec<Retained<NSView>>,
    shadows: Vec<Retained<CALayer>>,
    ring: Retained<CALayer>,
    plate: Retained<PopoverBox>,
    title: Retained<NSTextField>,
    /// Видимая область тела: обрезает содержимое при прокрутке.
    clip: Retained<PopoverBox>,
    /// Содержимое тела во всю свою высоту.
    document: Retained<PopoverBox>,
    body: RefCell<Option<Retained<NSView>>>,
    content: RefCell<PopoverContent>,
    anchor: Cell<Option<Anchor>>,
    scroll: Cell<f64>,
    theme: Cell<AppTheme>,
    shown: Cell<bool>,
}

impl Popover {
    pub fn new(app: &App, theme: &AppTheme) -> Self {
        let mtm = app.mtm();
        let root = PopoverBox::new(mtm, true);
        let (casters, shadows): (Vec<_>, Vec<_>) = theme
            .shadow
            .iter()
            .map(|_| {
                // Тень несёт подслой слоя-хоста, как у палитры: у слоя самого вида AppKit
                // сбрасывает `shadowOpacity` по `NSView.shadow`.
                let shadow = CALayer::new();
                let host = CALayer::new();
                host.addSublayer(&shadow);
                let caster = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
                caster.setLayer(Some(&host));
                caster.setWantsLayer(true);
                root.addSubview(&caster);
                (caster, shadow)
            })
            .unzip();
        let plate = PopoverBox::new(mtm, false);
        root.addSubview(&plate);
        let title = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        plate.addSubview(&title);
        let clip = PopoverBox::new(mtm, false);
        plate.addSubview(&clip);
        let document = PopoverBox::new(mtm, false);
        clip.addSubview(&document);
        root.setHidden(true);
        let popover = Popover {
            _live: POPOVER_OWNER.live(),
            root,
            casters,
            shadows,
            ring: CALayer::new(),
            plate,
            title,
            clip,
            document,
            body: RefCell::new(None),
            content: RefCell::new(PopoverContent {
                ck: String::new(),
                title: None,
                width: None,
                body: 0.0,
            }),
            anchor: Cell::new(None),
            scroll: Cell::new(0.0),
            theme: Cell::new(*theme),
            shown: Cell::new(false),
        };
        popover.apply_theme();
        popover
    }

    /// Показан ли поповер.
    pub fn is_shown(&self) -> bool {
        self.shown.get()
    }

    /// Новый состав. Прокрутка тела возвращается к началу.
    pub fn set_content(&self, content: PopoverContent) {
        if *self.content.borrow() == content {
            return;
        }
        self.title
            .setStringValue(&NSString::from_str(content.title.as_deref().unwrap_or("")));
        self.title.setHidden(content.title.is_none());
        *self.content.borrow_mut() = content;
        self.scroll.set(0.0);
    }

    /// Ставит компонент телом поповера вместо прежнего; место ему даёт следующий показ.
    pub fn set_body(&self, piece: Piece<'_>) {
        let view = piece.ns_view();
        let mut body = self.body.borrow_mut();
        if body.as_deref().is_some_and(|old| std::ptr::eq(old, view)) {
            return;
        }
        if let Some(old) = body.take() {
            old.removeFromSuperview();
        }
        self.document.addSubview(view);
        *body = Some(view.retain());
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        self.theme.set(*theme);
        self.apply_theme();
    }

    /// Ставит поповер верхним слоем окна `window` у источника `anchor`; без источника — по
    /// середине окна.
    pub fn show(&self, window: &MainWindow, anchor: Option<Anchor>) {
        let root = window.root_view();
        let ours: &NSView = &self.root;
        let on_top = root
            .subviews()
            .lastObject()
            .is_some_and(|top| std::ptr::eq(&*top, ours));
        // Повторное добавление поднимает вид над видами, поставленными после него.
        if !on_top {
            root.addSubview(ours);
        }
        self.anchor.set(anchor);
        self.root.setHidden(false);
        self.shown.set(true);
        self.place(window);
    }

    pub fn hide(&self) {
        self.root.setHidden(true);
        self.shown.set(false);
    }

    /// Прокручивает тело на `offset` от начала в пределах содержимого; место меняет следующий
    /// показ.
    pub fn set_scroll(&self, offset: f64) {
        self.scroll.set(offset.max(0.0));
    }

    fn apply_theme(&self) {
        let theme = self.theme.get();
        let colors = &theme.colors;
        let radius = theme.metrics.radius.float;
        without_actions(|| {
            for (shadow, token) in self.shadows.iter().zip(theme.shadow) {
                layer::set_fill(shadow, colors.surface);
                layer::set_corner(shadow, radius);
                layer::set_shadow(shadow, down(token));
            }
            if let Some(plate) = self.plate.layer() {
                layer::set_fill(&plate, colors.surface);
                layer::set_line(&plate, Some((colors.line_2, BORDER)));
                layer::set_radius(&plate, radius);
                plate.setMasksToBounds(true);
            }
            if let Some(clip) = self.clip.layer() {
                clip.setMasksToBounds(true);
            }
        });
        // SAFETY: вес шрифта — неизменяемая константа AppKit.
        let semibold = unsafe { NSFontWeightSemibold };
        self.title.setFont(Some(&NSFont::systemFontOfSize_weight(
            theme.metrics.font.body,
            semibold,
        )));
        self.title.setTextColor(Some(&layer::ns_color(colors.text)));
    }

    fn place(&self, window: &MainWindow) {
        let (width, height) = window.content_size();
        let content = self.content.borrow();
        let spec = PopoverSpec {
            width: content.width.unwrap_or(POPOVER_WIDTH),
            title_line: content
                .title
                .as_ref()
                .map(|_| self.title.intrinsicContentSize().height),
            body: content.body,
        };
        let frames = layout(width, height, self.anchor.get(), &spec);
        let plate = frames.plate;
        let scroll = self.scroll.get().min(frames.max_scroll());
        self.scroll.set(scroll);
        without_actions(|| {
            self.root
                .setFrame(Frame::new(0.0, 0.0, width, height).rect());
            self.plate.setFrame(plate.rect());
            for caster in &self.casters {
                caster.setFrame(plate.rect());
            }
            for shadow in &self.shadows {
                shadow.setFrame(NSRect::new(
                    NSPoint::ZERO,
                    NSSize::new(plate.width, plate.height),
                ));
            }
            if let Some(title) = frames.title {
                let title = inside(title, plate);
                self.title.setFrame(
                    Frame::new(
                        title.x - style::LABEL_INSET,
                        title.y,
                        title.width + 2.0 * style::LABEL_INSET,
                        title.height,
                    )
                    .rect(),
                );
            }
            self.clip.setFrame(inside(frames.body, plate).rect());
            let document = scrolled(frames.content, frames.body, scroll);
            self.document.setFrame(document.rect());
            if let Some(body) = self.body.borrow().as_deref() {
                body.setFrame(Frame::new(0.0, 0.0, document.width, document.height).rect());
            }
        });
    }

    /// Узлы поповера для `ui.inspect` с ключами сверки; пусто, пока он скрыт. Тело ключа сверки
    /// не несёт: в прототипе его нет у `.pop-b`.
    pub fn inspect(&self) -> Vec<InspectNode> {
        if !self.shown.get() {
            return Vec::new();
        }
        let content = self.content.borrow();
        let ck = content.ck.as_str();
        let mut nodes = Vec::new();
        let mut plate = inspect::node(ck, "Popover", None, &self.plate, None, None)
            .with_ck(ck)
            .with_shadow_layers(&self.shadows, &self.ring);
        // Слои хранят сдвиг с обратным знаком (`down`): чтение отдаёт его, как в CSS.
        if let Some(style) = plate.style.as_mut() {
            for shadow in &mut style.shadow {
                if shadow.y != 0.0 {
                    shadow.y = -shadow.y;
                }
            }
        }
        nodes.push(plate);
        if content.title.is_some() {
            let title = format!("{ck}.title");
            nodes.push(
                inspect::typeset_node(&title, "Label", ck, &self.title).with_ck(title.clone()),
            );
        }
        nodes.push(inspect::node(
            &format!("{ck}.body"),
            "PopoverBody",
            Some(ck),
            &self.clip,
            None,
            None,
        ));
        nodes
    }
}

impl Drop for Popover {
    fn drop(&mut self) {
        self.root.removeFromSuperview();
    }
}

/// Сдвиг тени CSS вниз ставится с обратным знаком, как у палитры.
fn down(token: Shadow) -> Shadow {
    Shadow {
        y: -token.y,
        ..token
    }
}

/// Кадр части `frame` из системы координат окна в системе координат плашки `plate`.
fn inside(frame: Frame, plate: Frame) -> Frame {
    Frame::new(
        frame.x - plate.x,
        frame.y - plate.y,
        frame.width,
        frame.height,
    )
}

/// Кадр содержимого тела `content` в системе координат его видимой области `body` при прокрутке
/// на `scroll` от начала.
fn scrolled(content: Frame, body: Frame, scroll: f64) -> Frame {
    Frame::new(
        content.x - body.x,
        content.y - body.y - scroll,
        content.width,
        content.height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Часть, поставленная в плашку, остаётся на своём месте в окне.
    #[test]
    fn part_keeps_its_window_frame_inside_the_plate() {
        let plate = Frame::new(852.0, 46.0, 320.0, 138.0);
        let part = Frame::new(865.0, 57.0, 294.0, 18.0);
        let local = inside(part, plate);
        assert_eq!(plate.x + local.x, part.x);
        assert_eq!(plate.y + local.y, part.y);
        assert_eq!((local.width, local.height), (part.width, part.height));
    }

    /// Содержимое тела начинается в начале видимой области и уходит вверх на прокрутку, не меняя
    /// размера.
    #[test]
    fn content_moves_up_by_the_scroll_inside_its_clip() {
        let body = Frame::new(853.0, 81.0, 318.0, 200.0);
        let content = Frame::new(853.0, 81.0, 318.0, 640.0);
        assert_eq!(
            scrolled(content, body, 0.0),
            Frame::new(0.0, 0.0, 318.0, 640.0)
        );
        assert_eq!(
            scrolled(content, body, 448.0),
            Frame::new(0.0, -448.0, 318.0, 640.0)
        );
    }
}
