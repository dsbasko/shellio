//! Вид sheet: затемнение всего окна и плашка верхним слоем главного окна по раскладке
//! [`crate::sheet::layout`]. Затемнение принимает щелчки само: до вида под ним они не доходят и
//! sheet не закрывают.
//!
//! Показ отдаёт плашке ввод окна (`tabindex="-1"` прототипа), скрытие возвращает его прежнему
//! ответчику, пока ввод ещё внутри sheet. Нажатие кнопки подвала отдаёт владельцу номер действия.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::{self, Retained};
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSControl, NSEvent, NSFont, NSFontWeightSemibold, NSResponder, NSText, NSTextField, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::CALayer;
use shellio_theme::{AppTheme, Shadow};

use crate::app::App;
use crate::button::{ButtonKind, ButtonPress, PushButton, button_paint, button_width};
use crate::chrome_bar::Frame;
use crate::counters::{Live, counter};
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::own::{Callback, Detach, bind_target};
use crate::piece::Piece;
use crate::popover_view::input_view;
use crate::sheet::{SHEET_WIDTH, SheetAction, SheetFocus, SheetSpec, focus_cycle, layout};
use crate::style::{self, Side};
use crate::window::MainWindow;

counter!(SHEET_OWNER, Owner, "Sheet");
counter!(SHEET_BOX, Class, "ShellioSheetBox");

/// Линия плашки и подвала.
const BORDER: f64 = 1.0;

/// Кнопка подвала. Скрытое действие кнопки не получает: номер действия — номер кнопки.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetButton {
    pub title: String,
    pub kind: ButtonKind,
    pub enabled: bool,
    /// Клавиша действия записью keymap.
    pub key: Option<String>,
}

/// Состав sheet. `ck` — ключ сверки плашки и начало ключей её частей.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetContent {
    pub ck: String,
    pub title: String,
    /// Ширина плашки вместе с линиями; `None` — [`SHEET_WIDTH`].
    pub width: Option<f64>,
    /// Высота содержимого тела без полей.
    pub body: f64,
    pub buttons: Vec<SheetButton>,
}

struct BoxIvars {
    _live: Live,
    /// Вид принимает ввод окна: плашка держит его, пока sheet открыт.
    focusable: bool,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioSheetBox"]
    #[ivars = BoxIvars]
    struct SheetBox;

    impl SheetBox {
        // SAFETY: селектор и результат — как у `isFlipped` NSView.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // SAFETY: селектор и результат — как у `acceptsFirstResponder` NSResponder.
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            self.ivars().focusable
        }

        // SAFETY: селектор и результат — как у `mouseDownCanMoveWindow` NSView: затемнение над
        // полосой заголовка окно не двигает.
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn mouse_down_can_move_window(&self) -> bool {
            false
        }

        // SAFETY: селектор и аргумент — как у `mouseDown:` NSResponder. Щелчок по затемнению и
        // плашке остаётся здесь: по цепочке ответчиков к видам под sheet он не уходит.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {}
    }
);

impl SheetBox {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        Self::with_focus(mtm, false)
    }

    fn with_focus(mtm: MainThreadMarker, focusable: bool) -> Retained<Self> {
        let this = SheetBox::alloc(mtm).set_ivars(BoxIvars {
            _live: SHEET_BOX.live(),
            focusable,
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<SheetBox> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        view.setWantsLayer(true);
        view
    }
}

/// Sheet на главном потоке. Один вид на всё время окна: состав меняет [`Sheet::set_content`],
/// показ — [`Sheet::show`] и [`Sheet::hide`].
pub struct Sheet {
    /// Цели кнопок подвала: снимаются с кнопок до их освобождения.
    targets: RefCell<Detach>,
    on_action: Rc<Box<dyn Fn(usize)>>,
    _live: Live,
    /// Затемнение на всё содержимое окна.
    root: Retained<SheetBox>,
    casters: Vec<Retained<NSView>>,
    shadows: Vec<Retained<CALayer>>,
    ring: Retained<CALayer>,
    /// Прямоугольная обрезка в кадре плашки: срезает верхнюю линию и верхние скругления кожи.
    plate: Retained<SheetBox>,
    /// Заливка, линия и радиус плашки; выше кадра обрезки на радиус и линию.
    skin: Retained<SheetBox>,
    title: Retained<NSTextField>,
    /// Видимая область тела: обрезает содержимое при прокрутке.
    clip: Retained<SheetBox>,
    /// Содержимое тела во всю свою высоту.
    document: Retained<SheetBox>,
    body: RefCell<Option<Retained<NSView>>>,
    footer: Retained<SheetBox>,
    footer_line: Retained<SheetBox>,
    buttons: RefCell<Vec<Retained<PushButton>>>,
    content: RefCell<SheetContent>,
    theme: Cell<AppTheme>,
    shown: Cell<bool>,
    /// Вид, который держал ввод окна до показа (у редактора поля — само поле): скрытие
    /// возвращает ему ввод.
    previous: RefCell<Option<rc::Weak<NSView>>>,
}

impl Sheet {
    /// `on_action` получает номер нажатой кнопки подвала на главном потоке изнутри AppKit и не
    /// должен синхронно трогать sheet. Недоступная кнопка его не вызывает.
    pub fn new(app: &App, theme: &AppTheme, on_action: impl Fn(usize) + 'static) -> Self {
        let mtm = app.mtm();
        let root = SheetBox::new(mtm);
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
        let plate = SheetBox::with_focus(mtm, true);
        root.addSubview(&plate);
        let skin = SheetBox::new(mtm);
        plate.addSubview(&skin);
        let title = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        skin.addSubview(&title);
        let clip = SheetBox::new(mtm);
        skin.addSubview(&clip);
        let document = SheetBox::new(mtm);
        clip.addSubview(&document);
        let footer = SheetBox::new(mtm);
        skin.addSubview(&footer);
        let footer_line = SheetBox::new(mtm);
        footer.addSubview(&footer_line);
        root.setHidden(true);
        let sheet = Sheet {
            targets: RefCell::new(Detach::default()),
            on_action: Rc::new(Box::new(on_action)),
            _live: SHEET_OWNER.live(),
            root,
            casters,
            shadows,
            ring: CALayer::new(),
            plate,
            skin,
            title,
            clip,
            document,
            body: RefCell::new(None),
            footer,
            footer_line,
            buttons: RefCell::new(Vec::new()),
            content: RefCell::new(SheetContent {
                ck: String::new(),
                title: String::new(),
                width: None,
                body: 0.0,
                buttons: Vec::new(),
            }),
            theme: Cell::new(*theme),
            shown: Cell::new(false),
            previous: RefCell::new(None),
        };
        sheet.apply_theme();
        sheet
    }

    /// Показан ли sheet.
    pub fn is_shown(&self) -> bool {
        self.shown.get()
    }

    /// Новый состав. Кнопки подвала строятся заново только при смене их набора.
    pub fn set_content(&self, content: SheetContent) {
        if *self.content.borrow() == content {
            return;
        }
        let mtm = MainThreadMarker::from(&*self.root);
        self.title
            .setStringValue(&NSString::from_str(&content.title));
        if self.content.borrow().buttons != content.buttons {
            let mut buttons = self.buttons.borrow_mut();
            let mut targets = self.targets.borrow_mut();
            targets.run();
            for button in buttons.drain(..) {
                button.removeFromSuperview();
            }
            for (index, spec) in content.buttons.iter().enumerate() {
                let button = PushButton::new(mtm, &spec.title);
                button.setEnabled(spec.enabled);
                self.skin.addSubview(&button);
                let callback = Callback::new(&self.on_action, "Sheet.action");
                let control: &NSControl = &button;
                bind_target(
                    &mut targets,
                    mtm,
                    control,
                    Box::new(move || {
                        callback.call(|on_action| on_action(index));
                    }),
                );
                buttons.push(button);
            }
        }
        *self.content.borrow_mut() = content;
        self.apply_theme();
    }

    /// Ставит компонент телом sheet вместо прежнего; место ему даёт следующий показ.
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

    /// Ставит sheet верхним слоем окна `window` по размеру его содержимого.
    pub fn show(&self, window: &MainWindow) {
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
        self.root.setHidden(false);
        let first = !self.shown.replace(true);
        self.place(window);
        if !first {
            return;
        }
        if let Some(window) = self.root.window() {
            // Поле ищется сейчас: уход ввода снимает редактор поля с его места в иерархии.
            let previous = window.firstResponder();
            *self.previous.borrow_mut() = previous
                .as_deref()
                .and_then(input_view)
                .filter(|view| !view.isDescendantOf(&self.root))
                .as_deref()
                .map(rc::Weak::new);
            window.makeFirstResponder(Some(&self.plate));
        }
    }

    /// Прячет sheet. Ввод, который ещё внутри него, возвращается прежнему ответчику, пока тот
    /// виден в окне, иначе отдаётся окну.
    pub fn hide(&self) {
        let previous = self.previous.take().and_then(|weak| weak.load());
        if let Some(window) = self.root.window()
            && self.holds_focus()
        {
            let back = previous.filter(|view| {
                view.window()
                    .is_some_and(|own| std::ptr::eq(&*own, &*window))
                    && !view.isHiddenOrHasHiddenAncestor()
                    && !view.isDescendantOf(&self.root)
            });
            match back {
                Some(view) => window.makeFirstResponder(Some(&view)),
                None => window.makeFirstResponder(None),
            };
        }
        self.root.setHidden(true);
        self.shown.set(false);
    }

    /// Первый ответчик окна, пока он внутри плашки.
    fn responder(&self) -> Option<Retained<NSResponder>> {
        if !self.shown.get() {
            return None;
        }
        let responder = self.root.window()?.firstResponder()?;
        let view = responder.downcast_ref::<NSView>()?;
        // Редактор поля внутри плашки — тоже её ввод.
        view.isDescendantOf(&self.plate).then_some(responder)
    }

    /// Ввод окна у плашки или у вида внутри неё.
    pub fn holds_focus(&self) -> bool {
        self.responder().is_some()
    }

    /// Действия подвала для разбора клавиш в порядке кнопок.
    pub fn actions(&self) -> Vec<SheetAction> {
        self.content
            .borrow()
            .buttons
            .iter()
            .map(|button| SheetAction {
                key: button.key.clone(),
                primary: button.kind == ButtonKind::Primary,
                enabled: button.enabled,
                hidden: false,
            })
            .collect()
    }

    /// Что держит фокус внутри sheet. Ввод вне sheet — плашка: клавиши всё равно получает sheet.
    pub fn focus(&self) -> SheetFocus {
        let Some(responder) = self.responder() else {
            return SheetFocus::Plate;
        };
        if let Some(text) = responder.downcast_ref::<NSText>() {
            return SheetFocus::Field {
                multiline: !text.isFieldEditor(),
            };
        }
        let Some(view) = responder.downcast_ref::<NSView>() else {
            return SheetFocus::Plate;
        };
        if let Some(index) = self.buttons.borrow().iter().position(|button| {
            let button: &NSView = button;
            std::ptr::eq(button, view)
        }) {
            return SheetFocus::Action(index);
        }
        if view.downcast_ref::<NSControl>().is_some() {
            return SheetFocus::Control;
        }
        SheetFocus::Plate
    }

    /// Номер кнопки подвала под фокусом.
    pub fn focused_action(&self) -> Option<usize> {
        match self.focus() {
            SheetFocus::Action(index) => Some(index),
            SheetFocus::Plate | SheetFocus::Field { .. } | SheetFocus::Control => None,
        }
    }

    /// Переводит фокус на следующий (`forward`) или предыдущий контрол sheet по кругу: тело, затем
    /// кнопки подвала. `false` — контролов нет.
    pub fn focus_step(&self, forward: bool) -> bool {
        let Some(window) = self.root.window() else {
            return false;
        };
        let mut items = Vec::new();
        key_views(&self.plate, &mut items);
        let current = self.responder().as_deref().and_then(input_view);
        let at = current.and_then(|current| {
            items
                .iter()
                .position(|item| std::ptr::eq::<NSView>(&**item, &*current))
        });
        let Some(next) = focus_cycle(items.len(), at, forward) else {
            return false;
        };
        window.makeFirstResponder(Some(&items[next]))
    }

    /// Нажимает контрол sheet под фокусом. `false` — фокус не на доступном контроле.
    pub fn press(&self) -> bool {
        let Some(responder) = self.responder() else {
            return false;
        };
        let Some(control) = responder.downcast_ref::<NSControl>() else {
            return false;
        };
        if !control.isEnabled() {
            return false;
        }
        // SAFETY: `performClick:` с пустым отправителем на главном потоке; цель кнопки держит sheet.
        unsafe { control.performClick(None) };
        true
    }

    fn apply_theme(&self) {
        let theme = self.theme.get();
        let colors = &theme.colors;
        let radius = theme.metrics.radius.float;
        without_actions(|| {
            if let Some(dim) = self.root.layer() {
                layer::set_tint(&dim, theme.scrim);
            }
            for (shadow, token) in self.shadows.iter().zip(theme.shadow) {
                layer::set_fill(shadow, colors.surface);
                layer::set_corner(shadow, radius);
                layer::set_shadow(shadow, down(token));
            }
            if let Some(plate) = self.plate.layer() {
                plate.setMasksToBounds(true);
            }
            if let Some(skin) = self.skin.layer() {
                layer::set_fill(&skin, colors.surface);
                layer::set_line(&skin, Some((colors.line_2, BORDER)));
                layer::set_radius(&skin, radius);
            }
            if let Some(clip) = self.clip.layer() {
                clip.setMasksToBounds(true);
            }
            if let Some(footer) = self.footer.layer() {
                layer::set_fill(&footer, colors.head);
            }
            if let Some(line) = self.footer_line.layer() {
                layer::set_fill(&line, colors.line);
            }
        });
        // SAFETY: вес шрифта — неизменяемая константа AppKit.
        let semibold = unsafe { NSFontWeightSemibold };
        self.title.setFont(Some(&NSFont::systemFontOfSize_weight(
            theme.metrics.font.title,
            semibold,
        )));
        self.title.setTextColor(Some(&layer::ns_color(colors.text)));
        let content = self.content.borrow();
        for (button, spec) in self.buttons.borrow().iter().zip(&content.buttons) {
            button.apply(
                &button_paint(
                    spec.kind,
                    ButtonPress::Rest,
                    spec.enabled,
                    colors.surface,
                    colors,
                ),
                &theme,
            );
        }
    }

    fn place(&self, window: &MainWindow) {
        let (width, height) = window.content_size();
        let theme = self.theme.get();
        let content = self.content.borrow();
        let buttons = self.buttons.borrow();
        let titles: Vec<NSSize> = buttons.iter().map(|button| button.title_size()).collect();
        let spec = SheetSpec {
            width: content.width.unwrap_or(SHEET_WIDTH),
            icon: false,
            title_line: self.title.intrinsicContentSize().height,
            sub: None,
            body: content.body,
            note: false,
            buttons: content
                .buttons
                .iter()
                .zip(&titles)
                .map(|(spec, title)| button_width(spec.kind, title.width, None))
                .collect(),
        };
        let frames = layout(width, height, &spec);
        let plate = frames.plate;
        // Кожа выше обрезки на радиус и линию: её верхняя линия и верхние углы за кадром плашки.
        let lift = theme.metrics.radius.float + BORDER;
        let local = |frame: Frame| in_skin(frame, plate, lift);
        without_actions(|| {
            self.root
                .setFrame(Frame::new(0.0, 0.0, width, height).rect());
            self.plate.setFrame(plate.rect());
            self.skin.setFrame(skin_frame(plate, lift).rect());
            for caster in &self.casters {
                caster.setFrame(plate.rect());
            }
            for shadow in &self.shadows {
                shadow.setFrame(NSRect::new(
                    NSPoint::ZERO,
                    NSSize::new(plate.width, plate.height),
                ));
            }
            let title = local(frames.title);
            self.title.setFrame(
                Frame::new(
                    title.x - style::LABEL_INSET,
                    title.y,
                    title.width + 2.0 * style::LABEL_INSET,
                    title.height,
                )
                .rect(),
            );
            self.clip.setFrame(local(frames.body).rect());
            let document = Frame::new(
                frames.content.x - frames.body.x,
                frames.content.y - frames.body.y,
                frames.content.width,
                frames.content.height,
            );
            self.document.setFrame(document.rect());
            if let Some(body) = self.body.borrow().as_deref() {
                body.setFrame(Frame::new(0.0, 0.0, document.width, document.height).rect());
            }
            let footer = local(frames.footer);
            self.footer.setFrame(footer.rect());
            self.footer_line
                .setFrame(Frame::new(0.0, 0.0, footer.width, BORDER).rect());
            for ((button, frame), title) in buttons.iter().zip(&frames.buttons).zip(&titles) {
                button.setFrame(local(*frame).rect());
                button.place_label(*title);
            }
        });
    }

    /// Узлы sheet для `ui.inspect` с ключами сверки; пусто, пока он скрыт. Кадр плашки — кадр
    /// обрезки, её заливка, линия и радиус — кожи, линия — без верхней стороны.
    pub fn inspect(&self) -> Vec<InspectNode> {
        if !self.shown.get() {
            return Vec::new();
        }
        let content = self.content.borrow();
        let ck = content.ck.as_str();
        let mut nodes = Vec::new();
        let dim = format!("{ck}.dim");
        nodes.push(
            inspect::node(&dim, "SheetDim", None, &self.root, None, None).with_ck(dim.clone()),
        );
        let mut plate = inspect::node(ck, "Sheet", None, &self.plate, None, None)
            .with_ck(ck)
            .with_shadow_layers(&self.shadows, &self.ring);
        let mut skin = style::view_style(&self.skin);
        skin.line_sides = vec![Side::Right, Side::Bottom, Side::Left];
        // Слои хранят сдвиг с обратным знаком (`down`): чтение отдаёт его, как в CSS.
        skin.shadow = plate
            .style
            .take()
            .map(|style| style.shadow)
            .unwrap_or_default()
            .into_iter()
            .map(|mut shadow| {
                if shadow.y != 0.0 {
                    shadow.y = -shadow.y;
                }
                shadow
            })
            .collect();
        plate.style = Some(skin);
        nodes.push(plate);
        let title = format!("{ck}.title");
        nodes.push(inspect::typeset_node(&title, "Label", ck, &self.title).with_ck(title.clone()));
        let footer = format!("{ck}.footer");
        nodes.push(
            inspect::node(&footer, "SheetFooter", Some(ck), &self.footer, None, None)
                .with_line(&self.footer_line, Side::Top)
                .with_ck(footer.clone()),
        );
        for (index, button) in self.buttons.borrow().iter().enumerate() {
            let id = format!("{ck}.action.{}", index + 1);
            nodes.push(
                inspect::node(
                    &id,
                    "Button",
                    Some(&footer),
                    button,
                    Some(button.isEnabled()),
                    None,
                )
                .with_ck(id.clone()),
            );
            let label = format!("{id}.label");
            nodes.push(
                inspect::typeset_node(&label, "Label", &id, button.label()).with_ck(label.clone()),
            );
        }
        nodes
    }
}

/// Контролы, которые берут фокус клавиатуры, в порядке иерархии: внутрь такого контрола обход
/// не спускается.
fn key_views(view: &NSView, out: &mut Vec<Retained<NSView>>) {
    for child in view.subviews() {
        if child.isHidden() {
            continue;
        }
        if child.canBecomeKeyView() {
            out.push(child);
        } else {
            key_views(&child, out);
        }
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        self.targets.borrow_mut().run();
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

/// Кадр кожи в координатах обрезки плашки `plate`: выше её на `lift`, чтобы верхняя линия и верхние
/// скругления остались за кадром.
fn skin_frame(plate: Frame, lift: f64) -> Frame {
    Frame::new(0.0, -lift, plate.width, plate.height + lift)
}

/// Кадр части `frame` из системы координат окна в системе координат кожи.
fn in_skin(frame: Frame, plate: Frame, lift: f64) -> Frame {
    Frame::new(
        frame.x - plate.x,
        frame.y - plate.y + lift,
        frame.width,
        frame.height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Верхняя линия и верхние скругления кожи лежат выше кадра плашки, низ и бока совпадают с ним.
    #[test]
    fn skin_hides_its_top_line_and_corners_above_the_plate() {
        let plate = Frame::new(360.0, 0.0, 460.0, 224.0);
        let (radius, line) = (10.0, BORDER);
        let skin = skin_frame(plate, radius + line);
        assert!(skin.y + radius.max(line) <= 0.0);
        assert_eq!(skin.x, 0.0);
        assert_eq!(skin.width, plate.width);
        assert_eq!(skin.y + skin.height, plate.height);
    }

    /// Часть, поставленная в кожу, остаётся на своём месте в окне.
    #[test]
    fn part_keeps_its_window_frame_inside_the_skin() {
        let plate = Frame::new(360.5, 0.0, 459.0, 224.0);
        let lift = 11.0;
        let part = Frame::new(617.0, 187.0, 80.0, 26.0);
        let local = in_skin(part, plate, lift);
        let skin = skin_frame(plate, lift);
        assert_eq!(plate.x + skin.x + local.x, part.x);
        assert_eq!(plate.y + skin.y + local.y, part.y);
        assert_eq!((local.width, local.height), (part.width, part.height));
    }
}
