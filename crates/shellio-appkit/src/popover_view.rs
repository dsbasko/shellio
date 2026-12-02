//! Вид поповера: плашка верхним слоем главного окна по размещению [`crate::popover::layout`], без
//! затемнения. Щелчок мимо плашки поповер не забирает: он доходит до вида под ним, а закрывает
//! поповер владелец — как в прототипе, где щелчок мимо и закрывает поповер, и нажимает цель.
//!
//! Показ отдаёт плашке ввод окна (`tabindex="-1"` прототипа), скрытие возвращает его прежнему
//! ответчику, только пока ввод ещё у поповера: щелчок мимо и потеря фокуса ввод уже увели.

use std::cell::{Cell, RefCell};

use objc2::rc::{self, Retained};
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSAttributedStringNSStringDrawing, NSEvent, NSFont, NSFontWeightSemibold, NSResponder, NSText,
    NSTextField, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::CALayer;
use shellio_theme::{AppTheme, Shadow};

use crate::app::App;
use crate::chrome_bar::Frame;
use crate::counters::{Live, counter};
use crate::inspect::{self, InspectNode};
use crate::key_badge::{KEY_SIZE, KeyBadge};
use crate::layer::{self, without_actions};
use crate::piece::Piece;
use crate::popover::{Anchor, POPOVER_WIDTH, PopoverLayout, PopoverSpec, layout};
use crate::popover_rows::reveal;
use crate::style;
use crate::window::MainWindow;

counter!(POPOVER_OWNER, Owner, "Popover");
counter!(POPOVER_BOX, Class, "ShellioPopoverBox");

/// Линия плашки.
const BORDER: f64 = 1.0;
/// Шаг колёсика без точных сдвигов, как у тела sheet.
const WHEEL_LINE: f64 = 10.0;
/// Промежуток между плашкой клавиши и текстом подсказки шапки: пробел строчного набора.
const HINT_GAP: f64 = 4.0;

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
    /// Подсказка справа в шапке (`head` прототипа, `.meter`); без шапки не видна.
    pub hint: Option<PopoverHint>,
}

/// Подсказка шапки: плашка клавиши и текст после неё (`<span class="meter"><kbd>…</kbd> …</span>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopoverHint {
    /// Клавиша записью keymap.
    pub key: String,
    pub text: String,
}

/// Группа подсказки шапки из нескольких групп: плашки клавиш подряд и текст после них.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopoverMeterGroup {
    /// Клавиши записью keymap.
    pub keys: Vec<String>,
    /// Текст после плашек вместе с пробелами вокруг, как в разметке прототипа.
    pub text: String,
}

/// Промежуток перед плашкой клавиши после другой плашки (`kbd + kbd { margin-left: 3px }`):
/// соседство считается по элементам, текст между ними его не снимает.
const METER_KEY_GAP: f64 = 3.0;

/// Часть подсказки шапки из нескольких групп по ширине.
#[derive(Clone, Copy, Debug, PartialEq)]
enum MeterPart {
    Key(f64),
    /// Текст: ширина и высота набора.
    Text(f64, f64),
}

/// Кадры частей подсказки шапки из нескольких групп в строке заголовка `title`: подряд у правого
/// края строки, плашка после плашки — через 3; плашки и текст — по середине строки.
fn meter_frames(title: Frame, parts: &[MeterPart]) -> Vec<Frame> {
    let mut keys = 0;
    let gaps: Vec<f64> = parts
        .iter()
        .map(|part| match part {
            MeterPart::Key(_) => {
                keys += 1;
                if keys > 1 { METER_KEY_GAP } else { 0.0 }
            }
            MeterPart::Text(..) => 0.0,
        })
        .collect();
    let total: f64 = parts
        .iter()
        .zip(&gaps)
        .map(|(part, gap)| {
            gap + match part {
                MeterPart::Key(width) | MeterPart::Text(width, _) => width,
            }
        })
        .sum();
    let mut x = title.x + title.width - total;
    parts
        .iter()
        .zip(&gaps)
        .map(|(part, gap)| {
            x += gap;
            let frame = match *part {
                MeterPart::Key(width) => Frame::new(
                    x,
                    title.y + (title.height - KEY_SIZE) / 2.0,
                    width,
                    KEY_SIZE,
                ),
                MeterPart::Text(width, height) => {
                    Frame::new(x, title.y + (title.height - height) / 2.0, width, height)
                }
            };
            x += frame.width;
            frame
        })
        .collect()
}

/// Подсказка шапки из нескольких групп на главном потоке.
struct Meter {
    groups: Vec<(Vec<KeyBadge>, Retained<NSTextField>)>,
}

pub(crate) struct BoxIvars {
    _live: Live,
    /// Вид сам щелчков не принимает: щелчок мимо его подвидов уходит виду под ним.
    through: bool,
    /// Вид принимает ввод окна: плашка держит его, пока поповер открыт.
    focusable: bool,
    /// Колёсико над видом: сдвиг в точках вниз. Без обработчика колёсико идёт дальше по цепочке
    /// ответчиков.
    wheel: RefCell<Option<Wheel>>,
}

/// Обработчик колёсика: сдвиг в точках вниз.
type Wheel = Box<dyn Fn(f64)>;

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioPopoverBox"]
    #[ivars = BoxIvars]
    pub(crate) struct PopoverBox;

    impl PopoverBox {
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

        // SAFETY: селектор и аргумент — как у `scrollWheel:` NSResponder.
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let step = if event.hasPreciseScrollingDeltas() {
                1.0
            } else {
                WHEEL_LINE
            };
            if let Some(wheel) = self.ivars().wheel.borrow().as_ref() {
                wheel(-event.scrollingDeltaY() * step);
                return;
            }
            // SAFETY: тот же селектор у суперкласса с тем же аргументом: NSResponder отдаёт
            // событие следующему ответчику.
            let _: () = unsafe { msg_send![super(self), scrollWheel: event] };
        }
    }
);

impl PopoverBox {
    pub(crate) fn new(mtm: MainThreadMarker, through: bool) -> Retained<Self> {
        Self::with_focus(mtm, through, false)
    }

    fn with_focus(mtm: MainThreadMarker, through: bool, focusable: bool) -> Retained<Self> {
        let this = PopoverBox::alloc(mtm).set_ivars(BoxIvars {
            _live: POPOVER_BOX.live(),
            through,
            focusable,
            wheel: RefCell::new(None),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<PopoverBox> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        view.setWantsLayer(true);
        view
    }

    /// Обработчик колёсика над видом и его подвидами без своего колёсика.
    pub(crate) fn set_wheel(&self, wheel: impl Fn(f64) + 'static) {
        *self.ivars().wheel.borrow_mut() = Some(Box::new(wheel));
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
    hint_key: KeyBadge,
    hint_text: Retained<NSTextField>,
    /// Подсказка из нескольких групп (`.meter` переключателя); пусто — её нет.
    meter: RefCell<Meter>,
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
    /// Размещение последнего показа.
    frames: Cell<Option<PopoverLayout>>,
    /// Вид, который держал ввод окна до показа (у редактора поля — само поле): скрытие
    /// возвращает ему ввод.
    previous: RefCell<Option<rc::Weak<NSView>>>,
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
        let plate = PopoverBox::with_focus(mtm, false, true);
        root.addSubview(&plate);
        let title = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        plate.addSubview(&title);
        let hint_key = KeyBadge::new(mtm, "");
        plate.addSubview(hint_key.view());
        let hint_text = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        plate.addSubview(&hint_text);
        hint_key.view().setHidden(true);
        hint_text.setHidden(true);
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
            hint_key,
            hint_text,
            meter: RefCell::new(Meter { groups: Vec::new() }),
            clip,
            document,
            body: RefCell::new(None),
            content: RefCell::new(PopoverContent {
                ck: String::new(),
                title: None,
                width: None,
                body: 0.0,
                hint: None,
            }),
            anchor: Cell::new(None),
            scroll: Cell::new(0.0),
            theme: Cell::new(*theme),
            shown: Cell::new(false),
            frames: Cell::new(None),
            previous: RefCell::new(None),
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
        let hint = content.hint.as_ref().filter(|_| content.title.is_some());
        if let Some(hint) = hint {
            let key = crate::status_line::key_badges(std::slice::from_ref(&hint.key));
            self.hint_key
                .set_text(key.first().map_or(hint.key.as_str(), String::as_str));
            self.hint_text
                .setStringValue(&NSString::from_str(&hint.text));
        }
        self.hint_key.view().setHidden(hint.is_none());
        self.hint_text.setHidden(hint.is_none());
        *self.content.borrow_mut() = content;
        self.scroll.set(0.0);
    }

    /// Подсказка шапки из нескольких групп вместо [`PopoverHint`]; пусто — её нет. Видна только
    /// с заголовком и без [`PopoverContent::hint`]; место ей даёт следующий показ.
    pub fn set_meter(&self, groups: &[PopoverMeterGroup]) {
        let mtm = MainThreadMarker::from(&*self.plate);
        let mut meter = self.meter.borrow_mut();
        for (keys, text) in meter.groups.drain(..) {
            for key in keys {
                key.view().removeFromSuperview();
            }
            text.removeFromSuperview();
        }
        for group in groups {
            let keys = crate::status_line::key_badges(&group.keys)
                .iter()
                .map(|key| {
                    let badge = KeyBadge::new(mtm, key);
                    self.plate.addSubview(badge.view());
                    badge
                })
                .collect();
            let text = NSTextField::labelWithString(&NSString::from_str(&group.text), mtm);
            self.plate.addSubview(&text);
            meter.groups.push((keys, text));
        }
        drop(meter);
        self.apply_theme();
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
    /// середине окна. Первый показ отдаёт ввод окна плашке и запоминает прежнего ответчика.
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
        self.place(window);
        if self.shown.replace(true) {
            return;
        }
        if let Some(window) = self.root.window() {
            // Поле ищется сейчас: уход ввода снимает редактор поля с его места в иерархии.
            let previous = window.firstResponder();
            *self.previous.borrow_mut() = previous
                .as_deref()
                .and_then(input_view)
                .as_deref()
                .map(rc::Weak::new);
            window.makeFirstResponder(Some(&self.plate));
        }
    }

    /// Прячет поповер. Ввод, который ещё у поповера, возвращается прежнему ответчику, пока тот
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

    /// Ввод окна у плашки или у вида внутри неё.
    pub fn holds_focus(&self) -> bool {
        if !self.shown.get() {
            return false;
        }
        let Some(responder) = self
            .root
            .window()
            .and_then(|window| window.firstResponder())
        else {
            return false;
        };
        let Some(view) = responder.downcast_ref::<NSView>() else {
            return false;
        };
        // Редактор поля внутри плашки — тоже её ввод.
        view.isDescendantOf(&self.plate)
    }

    /// Лежит ли точка окна `location` (начало внизу слева, как `locationInWindow`) на видимой
    /// плашке.
    pub fn on_plate(&self, location: (f64, f64)) -> bool {
        if !self.shown.get() {
            return false;
        }
        let (x, y) = location;
        let point = self.plate.convertPoint_fromView(NSPoint::new(x, y), None);
        let size = self.plate.bounds().size;
        (0.0..=size.width).contains(&point.x) && (0.0..=size.height).contains(&point.y)
    }

    /// Прокручивает тело так, чтобы часть содержимого `part` (точки тела с началом сверху) была
    /// видна целиком, ближайшим сдвигом.
    pub fn reveal(&self, window: &MainWindow, part: Frame) {
        let Some(frames) = self.frames.get() else {
            return;
        };
        let visible = frames.body.height;
        self.scroll
            .set(reveal(self.scroll.get(), visible, part).min(frames.max_scroll()));
        if self.shown.get() {
            self.place(window);
        }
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
        // SAFETY: вес шрифта — неизменяемая константа AppKit.
        let regular = unsafe { objc2_app_kit::NSFontWeightRegular };
        self.hint_text
            .setFont(Some(&NSFont::systemFontOfSize_weight(
                theme.metrics.font.meta,
                regular,
            )));
        self.hint_text
            .setTextColor(Some(&layer::ns_color(colors.text_3)));
        self.hint_key.apply_theme(colors);
        let meta = NSFont::systemFontOfSize_weight(theme.metrics.font.meta, regular);
        let content = self.content.borrow();
        let meter_shown = content.title.is_some() && content.hint.is_none();
        drop(content);
        for (keys, text) in &self.meter.borrow().groups {
            text.setFont(Some(&meta));
            text.setTextColor(Some(&layer::ns_color(colors.text_3)));
            text.setHidden(!meter_shown);
            for key in keys {
                key.apply_theme(colors);
                key.view().setHidden(!meter_shown);
            }
        }
    }

    fn place(&self, window: &MainWindow) {
        let (width, height) = window.content_size();
        let content = self.content.borrow();
        // Строка шапки — интерлиньяж шрифта заголовка (`.pop-h`), а не высота поля.
        let line = self.theme.get().metrics.line_height.body;
        let spec = PopoverSpec {
            width: content.width.unwrap_or(POPOVER_WIDTH),
            title_line: content.title.as_ref().map(|_| line),
            body: content.body,
        };
        let frames = layout(width, height, self.anchor.get(), &spec);
        self.frames.set(Some(frames));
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
                // Заголовок — строчный элемент шапки: ширина набора, не шире места, по середине
                // строки высотой самого поля.
                let title = inside(title, plate);
                let typeset =
                    NSAttributedStringNSStringDrawing::size(&*self.title.attributedStringValue())
                        .width;
                let height = self.title.intrinsicContentSize().height;
                self.title.setFrame(
                    Frame::new(
                        title.x - style::LABEL_INSET,
                        title.y + (title.height - height) / 2.0,
                        typeset.min(title.width) + 2.0 * style::LABEL_INSET,
                        height,
                    )
                    .rect(),
                );
                if content.hint.is_some() {
                    // Ширина — набор, как у заголовка: округлённый `intrinsicContentSize` уже
                    // набора и усекает текст.
                    let typeset = NSAttributedStringNSStringDrawing::size(
                        &*self.hint_text.attributedStringValue(),
                    )
                    .width;
                    let height = self.hint_text.intrinsicContentSize().height;
                    let (text, key) = hint_frames(title, (typeset, height), self.hint_key.width());
                    self.hint_text.setFrame(
                        Frame::new(
                            text.x - style::LABEL_INSET,
                            text.y,
                            text.width + 2.0 * style::LABEL_INSET,
                            text.height,
                        )
                        .rect(),
                    );
                    self.hint_key.place(key.x, key.y);
                }
                self.place_meter(title, content.hint.is_none());
            }
            self.clip.setFrame(inside(frames.body, plate).rect());
            let document = scrolled(frames.content, frames.body, scroll);
            self.document.setFrame(document.rect());
            if let Some(body) = self.body.borrow().as_deref() {
                body.setFrame(Frame::new(0.0, 0.0, document.width, document.height).rect());
            }
        });
    }

    /// Подсказка из нескольких групп в строке заголовка `title` в системе координат плашки.
    fn place_meter(&self, title: Frame, shown: bool) {
        let meter = self.meter.borrow();
        let mut parts = Vec::new();
        for (keys, text) in &meter.groups {
            for key in keys {
                key.view().setHidden(!shown);
                parts.push(MeterPart::Key(key.width()));
            }
            text.setHidden(!shown);
            let typeset =
                NSAttributedStringNSStringDrawing::size(&*text.attributedStringValue()).width;
            parts.push(MeterPart::Text(typeset, text.intrinsicContentSize().height));
        }
        if !shown || parts.is_empty() {
            return;
        }
        let mut frames = meter_frames(title, &parts).into_iter();
        for (keys, text) in &meter.groups {
            for key in keys {
                if let Some(frame) = frames.next() {
                    key.place(frame.x, frame.y);
                }
            }
            if let Some(frame) = frames.next() {
                text.setFrame(
                    Frame::new(
                        frame.x - style::LABEL_INSET,
                        frame.y,
                        frame.width + 2.0 * style::LABEL_INSET,
                        frame.height,
                    )
                    .rect(),
                );
            }
        }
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
            if content.hint.is_some() {
                let (key, text) = (format!("{ck}.hint.key"), format!("{ck}.hint.text"));
                nodes.push(self.hint_key.node(&key, ck).with_ck(key.clone()));
                nodes.push(
                    inspect::typeset_node(&text, "Label", ck, &self.hint_text)
                        .with_ck(text.clone()),
                );
            } else {
                // Ключи плашек — `<ck>.hint.<группа>.key.<n>` с единицы. Текст групп у прототипа —
                // голый текст между `kbd`: обёртка сняла бы `kbd + kbd`, ключа у него нет.
                for (at, (keys, text)) in self.meter.borrow().groups.iter().enumerate() {
                    let group = format!("{ck}.meter.{at}");
                    let keyed = format!("{ck}.hint.{}", at + 1);
                    for (n, key) in keys.iter().enumerate() {
                        nodes.push(
                            key.node(&format!("{group}.key.{n}"), ck)
                                .with_ck(format!("{keyed}.key.{}", n + 1)),
                        );
                    }
                    nodes.push(inspect::typeset_node(
                        &format!("{group}.text"),
                        "Label",
                        ck,
                        text,
                    ));
                }
            }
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

/// Вид, который держит ввод окна: ответчик-вид, у редактора поля — его поле.
pub(crate) fn input_view(responder: &NSResponder) -> Option<Retained<NSView>> {
    let mut view = responder.downcast_ref::<NSView>()?.retain();
    // Многострочное поле — сам текстовый вид; редактор поля стоит за своим полем.
    if responder
        .downcast_ref::<NSText>()
        .is_some_and(NSText::isFieldEditor)
    {
        loop {
            // SAFETY: предок вида читается на главном потоке, пока вид жив; результат удерживается.
            view = unsafe { view.superview() }?;
            if view.downcast_ref::<NSTextField>().is_some() {
                break;
            }
        }
    }
    Some(view)
}

/// Кадры подсказки шапки в строке заголовка `title`: текст набором `text` (ширина, высота) у
/// правого края строки (`justify-content: space-between`), плашка клавиши шириной `key` слева от
/// него через пробел; обе по середине строки.
fn hint_frames(title: Frame, text: (f64, f64), key: f64) -> (Frame, Frame) {
    let (width, height) = text;
    let text_x = title.x + title.width - width;
    (
        Frame::new(
            text_x,
            title.y + (title.height - height) / 2.0,
            width,
            height,
        ),
        Frame::new(
            text_x - HINT_GAP - key,
            title.y + (title.height - KEY_SIZE) / 2.0,
            key,
            KEY_SIZE,
        ),
    )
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

    /// Подсказка шапки стоит у правого края строки заголовка, плашка клавиши — слева от текста
    /// через пробел; обе по середине строки.
    #[test]
    fn hint_sits_at_the_right_of_the_title_line() {
        let title = Frame::new(13.0, 11.0, 354.0, 18.0);
        let (text, key) = hint_frames(title, (180.0, 14.0), 34.0);
        assert_eq!(text, Frame::new(187.0, 13.0, 180.0, 14.0));
        assert_eq!(key.x + key.width + HINT_GAP, text.x);
        assert_eq!(key.y, 11.0 + (18.0 - KEY_SIZE) / 2.0);
    }

    /// Подсказка из трёх групп: части подряд до правого края строки, плашка после плашки через 3,
    /// в том числе через текст; всё по середине строки.
    #[test]
    fn meter_groups_end_at_the_right_of_the_title_line() {
        let title = Frame::new(13.0, 11.0, 494.0, 18.0);
        let parts = [
            MeterPart::Key(17.0),
            MeterPart::Key(17.0),
            MeterPart::Text(50.0, 14.0),
            MeterPart::Key(17.0),
            MeterPart::Text(40.0, 14.0),
        ];
        let frames = meter_frames(title, &parts);
        assert_eq!(frames[0].x + 17.0 + 3.0, frames[1].x);
        assert_eq!(frames[1].x + 17.0, frames[2].x);
        assert_eq!(frames[2].x + 50.0 + 3.0, frames[3].x);
        assert_eq!(frames[4].x + frames[4].width, 13.0 + 494.0);
        assert_eq!(frames[0].y, 11.0 + (18.0 - KEY_SIZE) / 2.0);
        assert_eq!(frames[2].y, 13.0);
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
