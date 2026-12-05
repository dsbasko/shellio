//! Вид sheet: затемнение всего окна и плашка верхним слоем главного окна по раскладке
//! [`crate::sheet::layout`]. Затемнение принимает щелчки само: до вида под ним они не доходят и
//! sheet не закрывают.
//!
//! Показ отдаёт плашке ввод окна (`tabindex="-1"` прототипа), скрытие возвращает его прежнему
//! ответчику, пока ввод ещё внутри sheet. Нажатие кнопки подвала отдаёт владельцу номер действия.
//! Тело выше своего места прокручивается колёсиком и фокусом клавиатуры; кнопки подвала стоят на
//! пикселях экрана и перекрашиваются под указателем.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::{self, Retained};
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSControl, NSEvent, NSFont, NSFontWeightRegular, NSFontWeightSemibold, NSImageView,
    NSResponder, NSText, NSTextAlignment, NSTextField, NSView,
};
use objc2_foundation::{NSAlignmentOptions, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::CALayer;
use shellio_theme::{AppTheme, Shadow, Tint};

use crate::app::App;
use crate::button::{
    BUTTON_BORDER, BUTTON_HEIGHT, BUTTON_PAD, ButtonKind, ButtonPress, KEY_GAP, PRIMARY_KEY_MARGIN,
    PushButton, button_paint, button_width,
};
use crate::chrome_bar::Frame;
use crate::counters::{Live, counter};
use crate::icon;
use crate::inspect::{self, InspectNode};
use crate::key_badge::KeyMark;
use crate::layer::{self, without_actions};
use crate::own::{Callback, Detach, bind_target};
use crate::panel_stub::lined_text;
use crate::piece::{Piece, ns_rect};
use crate::popover_view::input_view;
use crate::sheet::{
    SHEET_WIDTH, SheetAction, SheetFocus, SheetSpec, focus_cycle, layout, note_width, reveal,
    scroll_by, sub_block, sub_width,
};
use crate::sheet_folders::SheetFoldersView;
use crate::sheet_form::{FORM_LEAD, SheetFormIntent, SheetFormView};
use crate::sheet_record::SheetRecordView;
use crate::sheet_rows::{SheetBodyContent, SheetPart, SheetRows, sheet_lines, sheet_rows_lead};
use crate::status_line::key_badges;
use crate::style::{self, Side};
use crate::window::MainWindow;

counter!(SHEET_OWNER, Owner, "Sheet");
counter!(SHEET_BOX, Class, "ShellioSheetBox");

/// Линия плашки и подвала.
const BORDER: f64 = 1.0;
/// Значок шапки (`icon(spec.icon, 18)`).
const ICON: f64 = 18.0;
/// Поле тела над содержимым (`.sheet-b { padding-top: 4px }`): прокручивается вместе с ним.
const BODY_TOP: f64 = 4.0;
/// Промежуток соседних клавиш кнопки (`kbd + kbd { margin-left: 3px }`).
const KEYS_GAP: f64 = 3.0;
/// Шаг колёсика без точных сдвигов, в точках на строку.
const WHEEL_LINE: f64 = 10.0;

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
    /// Значок шапки по имени набора прототипа; `None` — без значка.
    pub icon: Option<String>,
    pub title: String,
    /// Пояснение под заголовком (`.sheet-sub`); `None` — без пояснения.
    pub sub: Option<String>,
    /// Примечание подвала слева от кнопок (`.sheet-f .note`); `None` — без примечания.
    pub note: Option<String>,
    /// Ширина плашки вместе с линиями; `None` — [`SHEET_WIDTH`].
    pub width: Option<f64>,
    /// Тело: место под компонент владельца или строки самого sheet.
    pub body: SheetBodyContent,
    pub buttons: Vec<SheetButton>,
}

struct BoxIvars {
    _live: Live,
    /// Вид принимает ввод окна: плашка держит его, пока sheet открыт.
    focusable: bool,
    /// Сдвиг прокрутки и его предел у видимой области тела; у прочих видов предел нулевой.
    offset: Cell<f64>,
    range: Cell<f64>,
    /// Начало содержимого в видимой области тела без прокрутки: поле тела и верхнее поле
    /// первого элемента содержимого.
    top: Cell<f64>,
    /// Колёсико идёт следующему ответчику: так содержимое тела отдаёт его видимой области.
    passes_wheel: bool,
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

        // SAFETY: селектор и аргумент — как у `scrollWheel:` NSResponder. Видимая область тела
        // сдвигает содержимое; содержимое отдаёт колёсико дальше по цепочке ответчиков, то есть ей
        // же, где бы под указателем ни стоял вид тела; остальное колёсико sheet глотает: виды под
        // ним не прокручиваются.
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            if self.ivars().passes_wheel {
                // SAFETY: тот же селектор у суперкласса с тем же аргументом: NSResponder отдаёт
                // событие следующему ответчику.
                let _: () = unsafe { msg_send![super(self), scrollWheel: event] };
                return;
            }
            let range = self.ivars().range.get();
            if range <= 0.0 {
                return;
            }
            let step = if event.hasPreciseScrollingDeltas() {
                1.0
            } else {
                WHEEL_LINE
            };
            let offset = scroll_by(
                self.ivars().offset.get(),
                -event.scrollingDeltaY() * step,
                range,
            );
            self.scroll_to(offset);
        }
    }
);

impl SheetBox {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        Self::build(mtm, false, false)
    }

    fn with_focus(mtm: MainThreadMarker, focusable: bool) -> Retained<Self> {
        Self::build(mtm, focusable, false)
    }

    /// Содержимое тела: колёсико над ним прокручивает видимую область.
    fn document(mtm: MainThreadMarker) -> Retained<Self> {
        Self::build(mtm, false, true)
    }

    fn build(mtm: MainThreadMarker, focusable: bool, passes_wheel: bool) -> Retained<Self> {
        let this = SheetBox::alloc(mtm).set_ivars(BoxIvars {
            _live: SHEET_BOX.live(),
            focusable,
            offset: Cell::new(0.0),
            range: Cell::new(0.0),
            top: Cell::new(BODY_TOP),
            passes_wheel,
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<SheetBox> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        view.setWantsLayer(true);
        view
    }

    /// Ставит сдвиг прокрутки видимой области тела: содержимое (единственный подвид) встаёт выше
    /// своего поля на сдвиг.
    fn scroll_to(&self, offset: f64) {
        let offset = offset.clamp(0.0, self.ivars().range.get().max(0.0));
        self.ivars().offset.set(offset);
        if let Some(document) = self.subviews().firstObject() {
            let mut frame = document.frame();
            frame.origin.y = self.ivars().top.get() - offset;
            without_actions(|| document.setFrame(frame));
        }
    }
}

/// Подпись и клавиши внутри поставленной кнопки: без клавиш подпись по середине, с клавишами —
/// от поля кнопки, клавиши за ней через промежуток `.btn` (у главной ещё поле клавиши).
fn place_button(button: &PushButton, kind: ButtonKind, title: NSSize, marks: &[KeyMark]) {
    if marks.is_empty() {
        button.place_label(title);
        return;
    }
    let start = BUTTON_PAD + BUTTON_BORDER;
    let typeset = Frame::new(
        start,
        (BUTTON_HEIGHT - title.height) / 2.0,
        title.width,
        title.height,
    );
    button
        .label()
        .setFrame(style::label_field_rect(button, typeset));
    let margin = match kind {
        ButtonKind::Primary => PRIMARY_KEY_MARGIN,
        ButtonKind::Plain | ButtonKind::Danger | ButtonKind::Flat => 0.0,
    };
    let mut x = start + title.width + KEY_GAP + margin;
    for mark in marks {
        mark.place(button, x, BUTTON_HEIGHT);
        x += mark.width() + KEYS_GAP;
    }
}

/// Ширина клавиш кнопки с промежутками; `None` — клавиш нет.
fn keys_width(keys: &[KeyMark]) -> Option<f64> {
    (!keys.is_empty()).then(|| {
        keys.iter().map(KeyMark::width).sum::<f64>()
            + KEYS_GAP * keys.len().saturating_sub(1) as f64
    })
}

/// Sheet на главном потоке. Один вид на всё время окна: состав меняет [`Sheet::set_content`],
/// показ — [`Sheet::show`] и [`Sheet::hide`].
pub struct Sheet {
    /// Цели кнопок подвала: снимаются с кнопок до их освобождения.
    targets: RefCell<Detach>,
    on_action: Rc<Box<dyn Fn(usize)>>,
    _live: Live,
    /// Вид на всё содержимое окна: держит затемнение и плашку, принимает щелчки.
    root: Retained<SheetBox>,
    /// Затемнение под плашкой (`.ov-dim`): заливка `--scrim` с непрозрачностью слоя `--scrim-a`.
    dim: Retained<CALayer>,
    casters: Vec<Retained<NSView>>,
    shadows: Vec<Retained<CALayer>>,
    ring: Retained<CALayer>,
    /// Прямоугольная обрезка в кадре плашки: срезает верхнюю линию и верхние скругления кожи.
    plate: Retained<SheetBox>,
    /// Заливка, линия и радиус плашки; выше кадра обрезки на радиус и линию.
    skin: Retained<SheetBox>,
    icon: Retained<NSImageView>,
    title: Retained<NSTextField>,
    sub: Retained<NSTextField>,
    /// Видимая область тела: обрезает содержимое при прокрутке.
    clip: Retained<SheetBox>,
    /// Содержимое тела во всю свою высоту.
    document: Retained<SheetBox>,
    body: RefCell<Option<Retained<NSView>>>,
    /// Строки тела из состава ([`SheetBodyContent::Parts`]) в своём виде внутри содержимого.
    rows_host: Retained<SheetBox>,
    rows: SheetRows,
    /// Форма тела из состава ([`SheetBodyContent::Form`]) в своём виде внутри содержимого;
    /// строится при первой форме.
    form_host: Retained<SheetBox>,
    form: RefCell<Option<SheetFormView>>,
    /// Форма папок из состава ([`SheetBodyContent::Folders`]) в своём виде внутри содержимого;
    /// строится при первой форме папок.
    folders_host: Retained<SheetBox>,
    folders: RefCell<Option<SheetFoldersView>>,
    /// Запись сочетания из состава ([`SheetBodyContent::Record`]) в своём виде внутри содержимого;
    /// строится при первой записи.
    record_host: Retained<SheetBox>,
    record: RefCell<Option<SheetRecordView>>,
    on_form: Rc<Box<dyn Fn(SheetFormIntent)>>,
    app: App,
    footer: Retained<SheetBox>,
    footer_line: Retained<SheetBox>,
    note: Retained<NSTextField>,
    buttons: RefCell<Vec<Retained<PushButton>>>,
    /// Клавиши каждой кнопки подвала в порядке кнопок.
    keys: RefCell<Vec<Vec<KeyMark>>>,
    content: RefCell<SheetContent>,
    theme: Cell<AppTheme>,
    shown: Cell<bool>,
    /// Вид, который держал ввод окна до показа (у редактора поля — само поле): скрытие
    /// возвращает ему ввод.
    previous: RefCell<Option<rc::Weak<NSView>>>,
}

impl Sheet {
    /// `on_action` получает номер нажатой кнопки подвала на главном потоке изнутри AppKit и не
    /// должен синхронно трогать sheet. Недоступная кнопка его не вызывает. `on_form` так же получает
    /// намерения формы тела.
    pub fn new(
        app: &App,
        theme: &AppTheme,
        on_action: impl Fn(usize) + 'static,
        on_form: impl Fn(SheetFormIntent) + 'static,
    ) -> Self {
        let mtm = app.mtm();
        let root = SheetBox::new(mtm);
        let dim = CALayer::new();
        // Ниже слоёв теней и плашки, в каком бы порядке AppKit их ни держал.
        dim.setZPosition(-1.0);
        if let Some(layer) = root.layer() {
            layer.addSublayer(&dim);
        }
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
        let icon = NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO);
        skin.addSubview(&icon);
        let title = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        skin.addSubview(&title);
        let sub = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
        skin.addSubview(&sub);
        let clip = SheetBox::new(mtm);
        skin.addSubview(&clip);
        let document = SheetBox::document(mtm);
        clip.addSubview(&document);
        // Форма ниже строк: выборы формы — строки в её месте и получают щелчки над ней.
        let form_host = SheetBox::document(mtm);
        form_host.setHidden(true);
        document.addSubview(&form_host);
        let rows_host = SheetBox::document(mtm);
        rows_host.setHidden(true);
        document.addSubview(&rows_host);
        let on_form: Rc<Box<dyn Fn(SheetFormIntent)>> = Rc::new(Box::new(on_form));
        let rows = SheetRows::new(Retained::into_super(rows_host.clone()), theme, &on_form);
        let folders_host = SheetBox::document(mtm);
        folders_host.setHidden(true);
        document.addSubview(&folders_host);
        let record_host = SheetBox::document(mtm);
        record_host.setHidden(true);
        document.addSubview(&record_host);
        let footer = SheetBox::new(mtm);
        skin.addSubview(&footer);
        let footer_line = SheetBox::new(mtm);
        footer.addSubview(&footer_line);
        let note = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
        skin.addSubview(&note);
        root.setHidden(true);
        let sheet = Sheet {
            targets: RefCell::new(Detach::default()),
            on_action: Rc::new(Box::new(on_action)),
            _live: SHEET_OWNER.live(),
            root,
            dim,
            casters,
            shadows,
            ring: CALayer::new(),
            plate,
            skin,
            icon,
            title,
            sub,
            clip,
            document,
            body: RefCell::new(None),
            rows_host,
            rows,
            form_host,
            form: RefCell::new(None),
            folders_host,
            folders: RefCell::new(None),
            record_host,
            record: RefCell::new(None),
            on_form,
            app: *app,
            footer,
            footer_line,
            note,
            buttons: RefCell::new(Vec::new()),
            keys: RefCell::new(Vec::new()),
            content: RefCell::new(SheetContent {
                ck: String::new(),
                icon: None,
                title: String::new(),
                sub: None,
                note: None,
                width: None,
                body: SheetBodyContent::Blank(0.0),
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
        self.icon.setHidden(content.icon.is_none());
        self.sub.setHidden(content.sub.is_none());
        self.note.setHidden(content.note.is_none());
        let parts: Option<&[SheetPart]> = match &content.body {
            SheetBodyContent::Parts(parts) => Some(parts),
            SheetBodyContent::Form(form) => form.choices.as_ref().map(|choices| &choices.parts[..]),
            SheetBodyContent::Blank(_)
            | SheetBodyContent::Folders(_)
            | SheetBodyContent::Record(_) => None,
        };
        self.rows_host.setHidden(parts.is_none());
        self.rows.set_parts(parts.unwrap_or_default());
        self.form_host
            .setHidden(!matches!(content.body, SheetBodyContent::Form(_)));
        if let SheetBodyContent::Form(form) = &content.body {
            let mut view = self.form.borrow_mut();
            let view = view.get_or_insert_with(|| {
                SheetFormView::new(
                    &self.app,
                    Retained::into_super(self.form_host.clone()),
                    &self.theme.get(),
                    &self.on_form,
                )
            });
            view.set_form(form);
        }
        self.folders_host
            .setHidden(!matches!(content.body, SheetBodyContent::Folders(_)));
        if let SheetBodyContent::Folders(folders) = &content.body {
            let mut view = self.folders.borrow_mut();
            let view = view.get_or_insert_with(|| {
                SheetFoldersView::new(
                    &self.app,
                    Retained::into_super(self.folders_host.clone()),
                    &self.theme.get(),
                    &self.on_form,
                )
            });
            view.set_folders(folders);
        }
        self.record_host
            .setHidden(!matches!(content.body, SheetBodyContent::Record(_)));
        if let SheetBodyContent::Record(record) = &content.body {
            let mut view = self.record.borrow_mut();
            let view = view.get_or_insert_with(|| {
                SheetRecordView::new(
                    &self.app,
                    Retained::into_super(self.record_host.clone()),
                    &self.theme.get(),
                    &self.on_form,
                )
            });
            view.set_record(record);
        }
        // Другой sheet открывается с начала тела; тот же, пересобранный по состоянию (галочка,
        // доступность кнопки, примечание), сдвиг держит, как `scrollTop` браузера.
        if self.content.borrow().ck != content.ck {
            self.clip.scroll_to(0.0);
        }
        if self.content.borrow().buttons != content.buttons {
            let mut buttons = self.buttons.borrow_mut();
            let mut keys = self.keys.borrow_mut();
            let mut targets = self.targets.borrow_mut();
            targets.run();
            for button in buttons.drain(..) {
                button.removeFromSuperview();
            }
            keys.clear();
            for (index, spec) in content.buttons.iter().enumerate() {
                let button = PushButton::new(mtm, &spec.title);
                button.setEnabled(spec.enabled);
                self.skin.addSubview(&button);
                let marks: Vec<KeyMark> = key_badges(spec.key.as_slice())
                    .iter()
                    .map(|text| KeyMark::new(mtm, text, spec.kind))
                    .collect();
                for mark in &marks {
                    button.addSubview(mark.view());
                }
                keys.push(marks);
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
        self.rows.set_theme(theme);
        if let Some(form) = self.form.borrow().as_ref() {
            form.set_theme(theme);
        }
        if let Some(folders) = self.folders.borrow().as_ref() {
            folders.set_theme(theme);
        }
        if let Some(record) = self.record.borrow().as_ref() {
            record.set_theme(theme);
        }
        self.apply_theme();
    }

    /// Отдаёт ввод полю формы тела (`data-autofocus` прототипа). `false` — формы с полем нет или
    /// sheet скрыт.
    pub fn focus_form(&self) -> bool {
        if !self.shown.get() {
            return false;
        }
        let focused = self.focus_field();
        // Тело без поля, сменившее тело с полем: спрятанное поле унесло ввод, плашка берёт его
        // назад, иначе клавиши sheet ушли бы окну.
        if !focused
            && !self.holds_focus()
            && let Some(window) = self.root.window()
        {
            window.makeFirstResponder(Some(&self.plate));
        }
        focused
    }

    fn focus_field(&self) -> bool {
        match self.content.borrow().body {
            SheetBodyContent::Form(_) => self
                .form
                .borrow()
                .as_ref()
                .is_some_and(SheetFormView::focus),
            SheetBodyContent::Folders(_) => self
                .folders
                .borrow()
                .as_ref()
                .is_some_and(SheetFoldersView::focus),
            // Тело записи поля не держит: ввод остаётся у плашки, нажатия получает слой захвата.
            SheetBodyContent::Blank(_)
            | SheetBodyContent::Parts(_)
            | SheetBodyContent::Record(_) => false,
        }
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
        if first {
            self.clip.scroll_to(0.0);
        }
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
        for button in self.buttons.borrow().iter() {
            button.reset_pointer();
        }
        self.rows.reset_pointer();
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
        // Контрол круга может быть предком ввода: прокрутка многострочного поля берёт фокус за свой
        // текстовый вид, и обход до него не спускается.
        let at =
            current.and_then(|current| items.iter().position(|item| current.isDescendantOf(item)));
        let Some(next) = focus_cycle(items.len(), at, forward) else {
            return false;
        };
        let moved = window.makeFirstResponder(Some(&items[next]));
        if moved {
            self.reveal(&items[next]);
        }
        moved
    }

    /// Прокручивает тело так, чтобы контрол `view` из него был виден; контрол подвала тело не
    /// трогает.
    fn reveal(&self, view: &NSView) {
        if !view.isDescendantOf(&self.document) {
            return;
        }
        let frame = view.convertRect_toView(view.bounds(), Some(&self.document));
        let top = self.clip.ivars().top.get() + frame.origin.y;
        let offset = reveal(
            self.clip.ivars().offset.get(),
            self.clip.bounds().size.height,
            top,
            top + frame.size.height,
            self.clip.ivars().range.get(),
        );
        self.clip.scroll_to(offset);
    }

    /// Сдвиг прокрутки тела.
    pub fn scroll_offset(&self) -> f64 {
        self.clip.ivars().offset.get()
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
            paint_dim(&self.dim, theme.scrim);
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
        let description = NSString::from_str(&content.title);
        self.icon.setImage(
            content
                .icon
                .as_deref()
                .and_then(|name| icon::image(name, ICON, &description))
                .as_deref(),
        );
        self.icon
            .setContentTintColor(Some(&layer::ns_color(colors.text_2)));
        // SAFETY: вес шрифта — неизменяемая константа AppKit.
        let regular = unsafe { NSFontWeightRegular };
        let small = NSFont::systemFontOfSize_weight(theme.metrics.font.small, regular);
        // Шрифт и цвет поля читает `ui.inspect`, набор несёт их в атрибутах. Пояснение идёт
        // строками `lh-sm`, примечание наследует строку тела `lh-body`.
        let lines = [
            (
                &self.sub,
                content.sub.as_deref(),
                colors.text_2,
                theme.metrics.line_height.small,
            ),
            (
                &self.note,
                content.note.as_deref(),
                colors.text_3,
                theme.metrics.line_height.body,
            ),
        ];
        for (field, text, color, line) in lines {
            let color = layer::ns_color(color);
            field.setFont(Some(&small));
            field.setTextColor(Some(&color));
            field.setAttributedStringValue(&lined_text(
                text.unwrap_or_default(),
                &small,
                &color,
                line,
                NSTextAlignment::Natural,
            ));
        }
        let keys = self.keys.borrow();
        for ((button, spec), marks) in self
            .buttons
            .borrow()
            .iter()
            .zip(&content.buttons)
            .zip(keys.iter())
        {
            button.track_pointer(spec.kind, colors.surface, &theme);
            let ink = button_paint(
                spec.kind,
                ButtonPress::Rest,
                spec.enabled,
                colors.surface,
                colors,
            )
            .text;
            for mark in marks {
                mark.apply_theme(
                    &theme.colors,
                    ink,
                    theme.metrics.font.tab,
                    theme.metrics.line_height.body,
                );
            }
        }
    }

    fn place(&self, window: &MainWindow) {
        let (width, height) = window.content_size();
        let theme = self.theme.get();
        let content = self.content.borrow();
        let buttons = self.buttons.borrow();
        let keys = self.keys.borrow();
        let titles: Vec<NSSize> = buttons.iter().map(|button| button.title_size()).collect();
        let sheet_width = content.width.unwrap_or(SHEET_WIDTH);
        let widths: Vec<f64> = content
            .buttons
            .iter()
            .zip(&titles)
            .zip(keys.iter())
            .map(|((spec, title), marks)| button_width(spec.kind, title.width, keys_width(marks)))
            .collect();
        // Поле с переносом шире набора на поля ячейки: набор переносится в ширине части.
        let field = |width: f64| width + 2.0 * style::LABEL_INSET;
        let sub = content
            .sub
            .is_some()
            .then(|| style::wrapped_height(&self.sub, field(sub_width(sheet_width))));
        let note = content
            .note
            .is_some()
            .then(|| style::wrapped_height(&self.note, field(note_width(sheet_width, &widths))));
        let spec = SheetSpec {
            width: sheet_width,
            icon: content.icon.is_some(),
            title_line: self.title.intrinsicContentSize().height,
            sub,
            body: match &content.body {
                SheetBodyContent::Form(_) => self.form.borrow().as_ref().map_or(0.0, |form| {
                    let width = sub_width(sheet_width);
                    form.height(width, self.rows.height(width))
                }),
                SheetBodyContent::Folders(_) => self
                    .folders
                    .borrow()
                    .as_ref()
                    .map_or(0.0, |folders| folders.height(sub_width(sheet_width))),
                SheetBodyContent::Record(_) => self
                    .record
                    .borrow()
                    .as_ref()
                    .map_or(0.0, |record| record.height(sub_width(sheet_width))),
                SheetBodyContent::Parts(_) => self.rows.height(sub_width(sheet_width)),
                SheetBodyContent::Blank(_) => {
                    content.body.height(sheet_lines(&theme)).unwrap_or(0.0)
                }
            },
            lead: match &content.body {
                SheetBodyContent::Form(_) => FORM_LEAD,
                SheetBodyContent::Folders(folders) => folders.lead(),
                SheetBodyContent::Parts(parts) => sheet_rows_lead(parts),
                SheetBodyContent::Blank(_) | SheetBodyContent::Record(_) => 0.0,
            },
            note,
            buttons: widths,
        };
        let frames = layout(width, height, &spec);
        let plate = frames.plate;
        // Кожа выше обрезки на радиус и линию: её верхняя линия и верхние углы за кадром плашки.
        let lift = theme.metrics.radius.float + BORDER;
        let local = |frame: Frame| in_skin(frame, plate, lift);
        // Значок и кнопки встают на пиксели экрана: дробный край размывает линии.
        let aligned = |frame: Frame| {
            self.skin.backingAlignedRect_options(
                ns_rect(local(frame)),
                NSAlignmentOptions::AlignAllEdgesNearest,
            )
        };
        without_actions(|| {
            self.root
                .setFrame(Frame::new(0.0, 0.0, width, height).rect());
            self.dim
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
            if let Some(icon) = frames.icon {
                self.icon.setFrame(aligned(icon));
            }
            let title = local(frames.title);
            // Заголовок шириной своего набора (`.sheet-t` — элемент строки без растяжения), не
            // шире места строки.
            let typeset = crate::popover_rows::typeset(&self.title);
            self.title.setFrame(
                Frame::new(
                    title.x - style::LABEL_INSET,
                    title.y,
                    typeset.min(title.width) + 2.0 * style::LABEL_INSET,
                    title.height,
                )
                .rect(),
            );
            if let Some(sub) = frames.sub {
                self.sub
                    .setFrame(style::label_field_rect(&self.skin, local(sub)));
            }
            self.clip.setFrame(local(frames.body).rect());
            self.clip.ivars().range.set(frames.scroll_range);
            let document = Frame::new(
                frames.content.x - frames.body.x,
                frames.content.y - frames.body.y,
                frames.content.width,
                frames.content.height,
            );
            self.document.setFrame(document.rect());
            self.clip.ivars().top.set(document.y);
            // Сдвиг остаётся в новом пределе: окно могло вырасти.
            self.clip.scroll_to(self.clip.ivars().offset.get());
            let whole = Frame::new(0.0, 0.0, document.width, document.height).rect();
            if let Some(body) = self.body.borrow().as_deref() {
                body.setFrame(whole);
            }
            self.form_host.setFrame(whole);
            let choices = match (&content.body, self.form.borrow().as_ref()) {
                (SheetBodyContent::Form(_), Some(form)) => {
                    form.place(self.rows.height(document.width))
                }
                _ => None,
            };
            self.rows_host.setFrame(choices.map_or(whole, Frame::rect));
            self.rows.place();
            self.folders_host.setFrame(whole);
            if let Some(folders) = self.folders.borrow().as_ref() {
                folders.place();
            }
            self.record_host.setFrame(whole);
            if let Some(record) = self.record.borrow().as_ref() {
                record.place();
            }
            let footer = local(frames.footer);
            self.footer.setFrame(footer.rect());
            self.footer_line
                .setFrame(Frame::new(0.0, 0.0, footer.width, BORDER).rect());
            if let Some(note) = frames.note {
                self.note
                    .setFrame(style::label_field_rect(&self.skin, local(note)));
            }
            for (((button, frame), title), (spec, marks)) in buttons
                .iter()
                .zip(&frames.buttons)
                .zip(&titles)
                .zip(content.buttons.iter().zip(keys.iter()))
            {
                button.setFrame(aligned(*frame));
                place_button(button, spec.kind, *title, marks);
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
        let mut dim_node =
            inspect::node(&dim, "SheetDim", None, &self.root, None, None).with_ck(dim.clone());
        dim_node.style = Some(style::layer_style(&self.dim));
        nodes.push(dim_node);
        let mut plate = inspect::node(ck, "Sheet", None, &self.plate, None, None)
            .with_ck(ck)
            .with_shadow_layers(&self.shadows, &self.ring);
        let mut skin = style::view_style(&self.skin);
        skin.line_sides = vec![Side::Right, Side::Bottom, Side::Left];
        // Верхние углы, как и верхняя линия, за кадром плашки: верхний левый угол прямой
        // (`border-top-left-radius: 0`), скруглены только нижние.
        skin.radius = Some(0.0);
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
        if let Some(name) = content.icon.as_deref() {
            let id = format!("{ck}.icon");
            let tint = self
                .icon
                .contentTintColor()
                .and_then(|color| style::rgba(&color));
            nodes.push(
                inspect::node(&id, "Icon", Some(ck), &self.icon, None, None)
                    .with_icon(name, ICON, tint)
                    .with_ck(id.clone()),
            );
        }
        let title = format!("{ck}.title");
        nodes.push(inspect::typeset_node(&title, "Label", ck, &self.title).with_ck(title.clone()));
        if content.sub.is_some() {
            let id = format!("{ck}.sub");
            // Ключ прототипа стоит на блоке `.sheet-sub` вместе с полями, а не на наборе.
            let mut node = inspect::typeset_node(&id, "SheetSub", ck, &self.sub);
            node.facts.frame = sub_block(node.facts.frame);
            nodes.push(node.with_ck(id.clone()));
        }
        let body = format!("{ck}.body");
        nodes.push(
            inspect::node(&body, "SheetBody", Some(ck), &self.clip, None, None)
                .with_ck(body.clone()),
        );
        // Содержимое тела во всю высоту: его кадр уходит вверх на сдвиг прокрутки.
        let document = format!("{body}.content");
        nodes.push(
            inspect::node(
                &document,
                "SheetContent",
                Some(&body),
                &self.document,
                None,
                None,
            )
            .with_ck(document.clone()),
        );
        match content.body {
            SheetBodyContent::Parts(_) => nodes.extend(self.rows.inspect(&document)),
            SheetBodyContent::Form(_) => {
                if let Some(form) = self.form.borrow().as_ref() {
                    nodes.extend(form.inspect(&document));
                    if form.choices().is_some() {
                        nodes.extend(self.rows.inspect(&document));
                    }
                }
            }
            SheetBodyContent::Folders(_) => {
                if let Some(folders) = self.folders.borrow().as_ref() {
                    nodes.extend(folders.inspect(&document));
                }
            }
            SheetBodyContent::Record(_) => {
                if let Some(record) = self.record.borrow().as_ref() {
                    nodes.extend(record.inspect(&document));
                }
            }
            SheetBodyContent::Blank(_) => {}
        }
        let footer = format!("{ck}.footer");
        nodes.push(
            inspect::node(&footer, "SheetFooter", Some(ck), &self.footer, None, None)
                .with_line(&self.footer_line, Side::Top)
                .with_ck(footer.clone()),
        );
        if content.note.is_some() {
            let id = format!("{ck}.note");
            nodes.push(
                inspect::typeset_node(&id, "SheetNote", &footer, &self.note).with_ck(id.clone()),
            );
        }
        let keys = self.keys.borrow();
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
            // Ключи клавиш — как у `K.kbd`: одна клавиша — `<кнопка>.key`, несколько — с номером.
            let marks = keys.get(index).map_or(&[][..], Vec::as_slice);
            for (number, mark) in marks.iter().enumerate() {
                let key = if marks.len() > 1 {
                    format!("{id}.key.{}", number + 1)
                } else {
                    format!("{id}.key")
                };
                nodes.push(mark.node(&key, &id).with_ck(key.clone()));
            }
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

/// Затемнение `.ov-dim`: непрозрачная заливка цвета вуали и непрозрачность слоя её долей, как
/// `background` и `opacity` прототипа.
fn paint_dim(dim: &CALayer, scrim: Tint) {
    layer::set_fill(dim, scrim.color);
    dim.setOpacity(scrim.alpha as f32);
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

    /// Затемнение читается непрозрачным цветом вуали, как `.ov-dim` паспорта, а её долю несёт
    /// непрозрачность слоя: на экране тот же цвет, что у полупрозрачной заливки.
    #[test]
    fn dim_paints_the_scrim_opaque_under_the_layer_opacity() {
        for cell in shellio_theme::Cell::ALL {
            let theme = AppTheme::for_cell(cell);
            let dim = CALayer::new();
            paint_dim(&dim, theme.scrim);
            let (r, g, b) = (
                theme.scrim.color.r,
                theme.scrim.color.g,
                theme.scrim.color.b,
            );
            assert_eq!(
                style::layer_style(&dim).fill,
                Some(style::Rgba { r, g, b, a: 1.0 }),
                "{cell:?}"
            );
            assert_eq!(dim.opacity(), theme.scrim.alpha as f32, "{cell:?}");
        }
    }
}
