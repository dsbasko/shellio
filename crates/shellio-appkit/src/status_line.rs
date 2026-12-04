//! Строка статуса — нижняя строка окна (ADR-0024, ADR-0043): плашка режима, затем набранный
//! префикс значками клавиш, сообщение, уведомление или пустой слот. Отказ команды раскладки из интерфейса показывается
//! в ней текстом ADR-0031, следующее действие пользователя его убирает.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityButtonRole, NSAccessibilityStaticTextRole, NSEvent, NSFont,
    NSFontWeightBold, NSFontWeightRegular, NSLineBreakMode, NSResponder, NSTextField, NSView,
    NSViewLayerContentsRedrawPolicy,
};
use objc2_foundation::{NSObject, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::CALayer;
use shellio_theme::{AppTheme, Colors, KeyMode, Srgb8};

use crate::app::App;
use crate::button::{ButtonPaint, ButtonSize, PushButton};
use crate::chrome_bar::Frame;
use crate::counters::{Live, counter};
use crate::inspect::{self, InspectNode};
use crate::key_badge::{KEY_SIZE, KeyBadge};
use crate::layer::{self, without_actions};
use crate::own::{Callback, ComponentId, View};
use crate::piece::ns_rect;
use crate::pointer;
use crate::popover::Anchor;
use crate::runloop;
use crate::style;

counter!(STATUS_OWNER, Owner, "StatusLine");
counter!(STATUS_VIEW, Class, "ShellioStatusLine");
counter!(STATUS_MODE_VIEW, Class, "ShellioStatusMode");

/// Отступ текста и значков префикса от края своего слота (`.sb-msg`, `.sb-prefix { padding: 0 12px }`
/// прототипа).
const PAD: f64 = 12.0;
/// Высота строки текста.
const LINE: f64 = 16.0;
/// Межстрочный интервал сообщения: высота слота (`line-height` прототипа).
const MESSAGE_LINE: f64 = 18.0;
/// Ширина плашки режима (`.mode { width: 56px }` прототипа).
pub const MODE_WIDTH: f64 = 56.0;
/// Межбуквенный интервал подписи плашки режима в долях кегля (`.mode { letter-spacing: .08em }`).
const MODE_SPACING: f64 = 0.08;
/// Промежуток между значками префикса (`.sb-prefix .h { gap: 3px }`).
const KEY_GAP: f64 = 3.0;

/// Слот сообщения в строке статуса `width`×`height` с линией `line` сверху, в точках строки с
/// началом сверху слева (`.sb-msg { padding: 0 12px }` прототипа): от правого края плашки режима
/// `left`, шириной в набор текста `text_width` с отступами, но не дальше края строки, по середине
/// высоты под линией.
pub fn message_frame(left: f64, width: f64, height: f64, line: f64, text_width: f64) -> Frame {
    Frame::new(
        left,
        line + (height - line - MESSAGE_LINE) / 2.0,
        (text_width.max(0.0) + 2.0 * PAD).min((width - left).max(0.0)),
        MESSAGE_LINE,
    )
}

/// Поля уведомления слева и справа от линии (`.toast { padding: 0 10px }` прототипа).
const TOAST_PAD: f64 = 10.0;
/// Промежуток между частями уведомления с действием или счётчиком (`.toast.act { gap: 8px }`).
const TOAST_GAP: f64 = 8.0;
/// Точка тона (`.dot { width: 7px; height: 7px }`).
pub const TOAST_DOT: f64 = 7.0;
/// От точки до заголовка у уведомления без действия (`.toast .dot { margin-right: 6px }`).
const TOAST_DOT_GAP: f64 = 6.0;
/// Подъём точки над базовой линией у уведомления без действия (`vertical-align: 1px`).
const TOAST_DOT_RAISE: f64 = 1.0;
/// Поля кнопки действия (`.lnk { padding: 2px 6px }`).
const TOAST_ACTION_PAD: (f64, f64) = (6.0, 2.0);
/// Поля и высота счётчика `+N` (`.toast .toast-n { height: 18px; padding: 0 5px }`).
const TOAST_MORE_PAD: f64 = 5.0;
const TOAST_MORE_HEIGHT: f64 = 18.0;
/// Сжатие заголовка и текста, когда уведомлению не хватает места (`flex: 0 1 auto` и
/// `flex: 0 10 auto`).
const TOAST_SHRINK: (f64, f64) = (1.0, 10.0);
/// Радиус кнопки действия и счётчика (`.lnk`, `.toast .toast-n { border-radius: 4px }`).
const TOAST_BUTTON_RADIUS: f64 = 4.0;
/// Правое поле строки (`.status { padding-right: 6px }`): уведомление до него не доходит.
const STATUS_END_PAD: f64 = 6.0;

/// Тон уведомления: у `Info` точки нет, `Ok` и `Wait` красят точку (`toastHtml` прототипа).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastTone {
    Info,
    Ok,
    Wait,
}

/// Цвет точки тона (`.dot.ok`, `.dot.wait`); `None` — точки нет.
pub fn toast_tone_color(tone: ToastTone, colors: &Colors) -> Option<Srgb8> {
    match tone {
        ToastTone::Info => None,
        ToastTone::Ok => Some(colors.status_ok),
        ToastTone::Wait => Some(colors.status_warn),
    }
}

/// Уведомление в слоте строки статуса: тон, заголовок, текст, подпись действия и число
/// уведомлений за показанным (`+N`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusToast {
    /// Id уведомления у владельца: его получает обработчик действия.
    pub id: u64,
    pub tone: ToastTone,
    pub title: String,
    pub text: Option<String>,
    pub action: Option<String>,
    pub more: usize,
}

impl StatusToast {
    /// Текст после заголовка; пустой — текста нет.
    pub fn shown_text(&self) -> Option<&str> {
        self.text.as_deref().filter(|text| !text.is_empty())
    }

    /// Подпись кнопки действия; пустая — кнопки нет.
    pub fn action_label(&self) -> Option<&str> {
        self.action.as_deref().filter(|label| !label.is_empty())
    }

    /// Подпись счётчика `+N`; `None` — других уведомлений нет.
    pub fn more_label(&self) -> Option<String> {
        (self.more > 0).then(|| format!("+{}", self.more))
    }

    /// Имя счётчика для доступности: число всех уведомлений (`aria-label` прототипа).
    pub fn more_help(&self) -> String {
        format!("Все уведомления: {}", self.more + 1)
    }

    /// Ширины частей для [`toast_frames`]: `measure` — ширина набора строки шрифтом строки
    /// статуса, у кнопки действия — её шрифтом.
    pub fn widths(
        &self,
        measure: impl Fn(&str) -> f64,
        measure_action: impl Fn(&str) -> f64,
    ) -> ToastWidths {
        ToastWidths {
            tone: toast_has_dot(self.tone),
            title: measure(&self.title),
            text: self.shown_text().map(&measure),
            space: measure(" "),
            action: self.action_label().map(measure_action),
            more: self.more_label().map(|label| measure(&label)),
        }
    }
}

fn toast_has_dot(tone: ToastTone) -> bool {
    match tone {
        ToastTone::Info => false,
        ToastTone::Ok | ToastTone::Wait => true,
    }
}

/// Что показывает слот после плашки режима (ADR-0043, «Слот сообщения»): набранное начало
/// последовательности важнее сообщения, сообщение важнее уведомления. Более важное временно
/// закрывает уведомление, но не снимает его. Подсказок клавиш в слоте нет.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusSlot {
    Prefix,
    Message,
    Toast,
    /// Слот пуст: строка ничего не рисует после плашки.
    Empty,
}

impl StatusSlot {
    pub fn of(prefix: bool, message: bool, toast: bool) -> StatusSlot {
        match (prefix, message, toast) {
            (true, _, _) => StatusSlot::Prefix,
            (false, true, _) => StatusSlot::Message,
            (false, false, true) => StatusSlot::Toast,
            (false, false, false) => StatusSlot::Empty,
        }
    }

    /// В слоте текстовое поле сообщения.
    pub fn shows_text(self) -> bool {
        match self {
            StatusSlot::Message => true,
            StatusSlot::Prefix | StatusSlot::Toast | StatusSlot::Empty => false,
        }
    }
}

/// Кадры значков набранного префикса в строке `width`×`height` с линией `line` сверху: от правого
/// края плашки режима `left` с отступом слота, через [`KEY_GAP`], по середине высоты под линией
/// (`.sb-prefix`, `.sb-prefix .h` и `kbd` прототипа). Значок не сжимается: `None` — значок не помещается
/// целиком до отступа слота у правого поля строки и не рисуется.
pub fn prefix_frames(
    left: f64,
    width: f64,
    height: f64,
    line: f64,
    keys: &[f64],
) -> Vec<Option<Frame>> {
    let top = line + (height - line - KEY_SIZE) / 2.0;
    let end = width - STATUS_END_PAD - PAD;
    let mut x = left + PAD;
    keys.iter()
        .map(|key| {
            let frame = (x + key <= end).then(|| Frame::new(x, top, *key, KEY_SIZE));
            x += key + KEY_GAP;
            frame
        })
        .collect()
}

/// Id узлов `ui.inspect` значков префикса строки `id` по порядку: `<id>.prefix.{n}`.
pub fn prefix_ids(id: &str, count: usize) -> Vec<String> {
    (1..=count).map(|n| format!("{id}.prefix.{n}")).collect()
}

/// Ключи сверки значков префикса по порядку, по правилу `K.kbd`: один значок — `status.prefix`,
/// несколько — `status.prefix.{n}`.
pub fn prefix_cks(count: usize) -> Vec<String> {
    let ck = inspect::ck::STATUS_PREFIX;
    match count {
        1 => vec![ck.to_owned()],
        _ => (1..=count).map(|n| format!("{ck}.{n}")).collect(),
    }
}

/// Ширины частей уведомления: точки тона, набора заголовка и текста, подписи действия и
/// счётчика `+N`; `space` — ширина пробела между заголовком и текстом у уведомления без действия.
#[derive(Clone, Debug, PartialEq)]
pub struct ToastWidths {
    pub tone: bool,
    pub title: f64,
    pub text: Option<f64>,
    pub space: f64,
    pub action: Option<f64>,
    pub more: Option<f64>,
}

/// Кадры уведомления в точках строки с началом сверху слева. Заголовок и текст — места набора
/// после сжатия; линия слева — первая точка `group` толщиной линии строки.
#[derive(Clone, Debug, PartialEq)]
pub struct ToastFrames {
    pub group: Frame,
    pub dot: Option<Frame>,
    pub title: Frame,
    pub text: Option<Frame>,
    pub action: Option<Frame>,
    pub more: Option<Frame>,
}

/// Кадры уведомления строки `height` с линией `line` сверху: от `left` (правый край плашки
/// режима) до `right` (край свободного места строки). `baseline` — от верха строки текста до
/// базовой линии шрифта: по ней стоит точка уведомления без действия. Уведомление с действием или
/// счётчиком — ряд с промежутками 8, все части по середине высоты, при нехватке места сжимаются
/// заголовок и текст (текст вдесятеро быстрее); без них — строка текста, обрезанная по краю
/// (`.toast` и `.toast.act` прототипа).
pub fn toast_frames(
    left: f64,
    right: f64,
    height: f64,
    line: f64,
    baseline: f64,
    widths: &ToastWidths,
) -> ToastFrames {
    let middle = line + (height - line) / 2.0;
    let text_top = middle - MESSAGE_LINE / 2.0;
    let start = left + line + TOAST_PAD;
    let room = (right - left).max(0.0);
    let row = widths.action.is_some() || widths.more.is_some();
    if !row {
        let content_right = (left + room - TOAST_PAD).max(start);
        let clip = |frame: Frame| {
            let width = (content_right - frame.x).clamp(0.0, frame.width);
            Frame::new(frame.x, frame.y, width, frame.height)
        };
        let mut x = start;
        let dot = widths.tone.then(|| {
            let dot = Frame::new(
                x,
                text_top + baseline - TOAST_DOT_RAISE - TOAST_DOT,
                TOAST_DOT,
                TOAST_DOT,
            );
            x += TOAST_DOT + TOAST_DOT_GAP;
            dot
        });
        let title = Frame::new(x, text_top, widths.title.max(0.0), MESSAGE_LINE);
        x += title.width;
        let text = widths.text.map(|text| {
            x += widths.space;
            let frame = Frame::new(x, text_top, text.max(0.0), MESSAGE_LINE);
            x += frame.width;
            frame
        });
        let width = (x - left + TOAST_PAD).min(room);
        return ToastFrames {
            group: Frame::new(left, text_top, width, MESSAGE_LINE),
            dot: dot.map(clip),
            title: clip(title),
            text: text.map(clip),
            action: None,
            more: None,
        };
    }
    let action = widths.action.map(|label| {
        (
            label + 2.0 * TOAST_ACTION_PAD.0,
            MESSAGE_LINE + 2.0 * TOAST_ACTION_PAD.1,
        )
    });
    let more = widths
        .more
        .map(|label| (label + 2.0 * TOAST_MORE_PAD, TOAST_MORE_HEIGHT));
    let fixed: Vec<f64> = [
        widths.tone.then_some(TOAST_DOT),
        action.map(|(width, _)| width),
        more.map(|(width, _)| width),
    ]
    .into_iter()
    .flatten()
    .collect();
    let parts = fixed.len() + 1 + usize::from(widths.text.is_some());
    let gaps = TOAST_GAP * (parts - 1) as f64;
    let (title, text) = shrink(
        widths.title.max(0.0),
        widths.text.map(|text| text.max(0.0)),
        room - line - 2.0 * TOAST_PAD - gaps - fixed.iter().sum::<f64>(),
    );
    let tall = action.map_or(MESSAGE_LINE, |(_, height)| height);
    let mut x = start;
    let mut place = |width: f64, height: f64| {
        let frame = Frame::new(x, middle - height / 2.0, width, height);
        x += width + TOAST_GAP;
        frame
    };
    let dot = widths.tone.then(|| place(TOAST_DOT, TOAST_DOT));
    let title = place(title, MESSAGE_LINE);
    let text = text.map(|text| place(text, MESSAGE_LINE));
    let action = action.map(|(width, height)| place(width, height));
    let more = more.map(|(width, height)| place(width, height));
    let width = x - TOAST_GAP + TOAST_PAD - left;
    ToastFrames {
        group: Frame::new(left, middle - tall / 2.0, width.min(room), tall),
        dot,
        title,
        text,
        action,
        more,
    }
}

/// Сжатие заголовка и текста до `room` по правилу `flex-shrink`: недостача делится в долях
/// `коэффициент × ширина`, часть, дошедшая до нуля, замирает, остаток делит другая.
fn shrink(title: f64, text: Option<f64>, room: f64) -> (f64, Option<f64>) {
    let total = title + text.unwrap_or(0.0);
    let lack = total - room.max(0.0);
    if lack <= 0.0 {
        return (title, text);
    }
    let Some(text) = text else {
        return ((title - lack).max(0.0), None);
    };
    let (title_weight, text_weight) = (TOAST_SHRINK.0 * title, TOAST_SHRINK.1 * text);
    let weights = title_weight + text_weight;
    if weights <= 0.0 {
        return (title, Some(text));
    }
    let text_cut = lack * text_weight / weights;
    if text_cut >= text {
        return ((title - (lack - text)).max(0.0), Some(0.0));
    }
    let title_cut = lack * title_weight / weights;
    if title_cut >= title {
        return (0.0, Some((text - (lack - title)).max(0.0)));
    }
    (title - title_cut, Some(text - text_cut))
}

/// Подпись клавиши без модификаторов-знаков (`KEY` прототипа).
fn key_name(key: &str) -> Option<&'static str> {
    match key {
        "Esc" => Some("esc"),
        "Enter" => Some("⏎"),
        "Up" => Some("↑"),
        "Down" => Some("↓"),
        "Left" => Some("←"),
        "Right" => Some("→"),
        _ => None,
    }
}

/// Подписи плашек клавиш по записи аккордов keymap (правило `K.kbd` прототипа): клавиша без
/// модификаторов — одна плашка, `Ctrl` — отдельная плашка перед клавишей, `Alt`, `Shift` и `Cmd`
/// — знаки `⌥⇧⌘` в одной плашке с клавишей, буква при знаке — прописная.
pub fn key_badges(keys: &[String]) -> Vec<String> {
    const MODS: [&str; 4] = ["Ctrl-", "Alt-", "Shift-", "Cmd-"];
    let mut badges = Vec::new();
    for chord in keys {
        let mut key = chord.as_str();
        let mut held = [false; 4];
        while let Some((index, rest)) = MODS.iter().enumerate().find_map(|(index, prefix)| {
            key.strip_prefix(prefix)
                .filter(|rest| !rest.is_empty())
                .map(|rest| (index, rest))
        }) {
            held[index] = true;
            key = rest;
        }
        if held[0] {
            badges.push("Ctrl".to_owned());
        }
        let signs: String = [(1, '⌥'), (2, '⇧'), (3, '⌘')]
            .iter()
            .filter(|(index, _)| held[*index])
            .map(|(_, sign)| *sign)
            .collect();
        let name = match key_name(key) {
            Some(name) => name.to_owned(),
            None if !signs.is_empty() && key.chars().count() == 1 => key.to_uppercase(),
            None => key.to_owned(),
        };
        badges.push(format!("{signs}{name}"));
    }
    badges
}

/// Запись клавиш строкой текста (правило `K.keyLine` прототипа): знаки `⌥⇧⌘` вместе с клавишей,
/// `Ctrl` — приставкой `Ctrl-`, аккорды через пробел.
pub fn key_line(keys: &[String]) -> String {
    keys.iter()
        .map(|chord| {
            let badges = key_badges(std::slice::from_ref(chord));
            match badges.as_slice() {
                [ctrl, key] if ctrl == "Ctrl" => format!("Ctrl-{key}"),
                _ => badges.concat(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Подписи плашек клавиш строки палитры (правило `K.keyChips` прототипа): как [`key_badges`], но
/// каждый знак `⌥⇧⌘` — отдельная плашка перед клавишей.
pub fn chip_badges(keys: &[String]) -> Vec<String> {
    const SIGNS: [char; 3] = ['⌥', '⇧', '⌘'];
    key_badges(keys)
        .into_iter()
        .flat_map(|badge| {
            let key = badge.trim_start_matches(SIGNS);
            if key.is_empty() || key.len() == badge.len() {
                return vec![badge];
            }
            let mut chips: Vec<String> = badge[..badge.len() - key.len()]
                .chars()
                .map(String::from)
                .collect();
            chips.push(key.to_owned());
            chips
        })
        .collect()
}

/// Подпись плашки режима.
pub fn mode_title(mode: KeyMode) -> &'static str {
    match mode {
        KeyMode::Navigation => "НАВИ",
        KeyMode::Input => "ВВОД",
    }
}

/// Имя плашки режима для доступности (`aria-label` прототипа): полное название режима, отдельно
/// от короткой подписи.
pub fn mode_ax_name(mode: KeyMode) -> &'static str {
    match mode {
        KeyMode::Navigation => "Режим клавиатуры: навигация",
        KeyMode::Input => "Режим клавиатуры: ввод",
    }
}

/// Обработчик кнопки действия уведомления: получает id уведомления.
type ToastAction = Rc<dyn Fn(u64)>;

struct StatusModel {
    id: ComponentId,
    theme: Cell<AppTheme>,
    /// Ширина плашки режима: [`MODE_WIDTH`] у строки окна, 0 у подписи в теле панели.
    left: f64,
    mode: Cell<KeyMode>,
    /// Плашка режима нажата указателем.
    pressed: Cell<bool>,
    on_mode: RefCell<Option<Rc<dyn Fn()>>>,
    message: RefCell<Option<String>>,
    /// Набранное начало последовательности, по строке на аккорд: замещает сообщение и
    /// уведомление. Пусто — префикса нет.
    prefix: RefCell<Vec<String>>,
    /// Уведомление слота: префикс и сообщение его закрывают, но не снимают.
    toast: RefCell<Option<StatusToast>>,
    on_toast_action: RefCell<Option<ToastAction>>,
    on_toast_more: RefCell<Option<Rc<dyn Fn()>>>,
}

impl StatusModel {
    fn slot(&self) -> StatusSlot {
        StatusSlot::of(
            !self.prefix.borrow().is_empty(),
            self.message.borrow().is_some(),
            self.toast.borrow().is_some(),
        )
    }
}

/// Виды уведомления: заводятся при первом уведомлении и дальше только прячутся. Части стоят в
/// строке рядом с видом группы: группа несёт линию слева и кадр уведомления.
struct ToastViews {
    group: Retained<NSView>,
    line: Retained<CALayer>,
    dot: Retained<NSView>,
    title: Retained<NSTextField>,
    text: Retained<NSTextField>,
    action: Retained<PushButton>,
    more: Retained<PushButton>,
}

impl ToastViews {
    /// Видны части уведомления `toast`; `None` прячет все.
    fn show(&self, toast: Option<&StatusToast>) {
        self.group.setHidden(toast.is_none());
        self.title.setHidden(toast.is_none());
        self.dot
            .setHidden(!toast.is_some_and(|toast| toast_has_dot(toast.tone)));
        self.text
            .setHidden(toast.and_then(StatusToast::shown_text).is_none());
        self.action
            .setHidden(toast.and_then(StatusToast::action_label).is_none());
        self.more
            .setHidden(toast.is_none_or(|toast| toast.more == 0));
    }
}

/// Строка статуса на главном потоке. Освобождение убирает её из иерархии.
pub struct StatusLine {
    view: View<StatusView, StatusModel>,
}

impl StatusLine {
    /// Подпись без плашки режима: тот же компонент в теле панели.
    pub fn new(app: &App, theme: &AppTheme) -> StatusLine {
        StatusLine::build(app, theme, 0.0)
    }

    /// Строка статуса окна: слева плашка режима.
    pub fn with_mode(app: &App, theme: &AppTheme) -> StatusLine {
        StatusLine::build(app, theme, MODE_WIDTH)
    }

    fn build(app: &App, theme: &AppTheme, left: f64) -> StatusLine {
        let mtm = app.mtm();
        let model = StatusModel {
            id: ComponentId::next(),
            theme: Cell::new(*theme),
            left,
            mode: Cell::new(KeyMode::Navigation),
            pressed: Cell::new(false),
            on_mode: RefCell::new(None),
            message: RefCell::new(None),
            prefix: RefCell::new(Vec::new()),
            toast: RefCell::new(None),
            on_toast_action: RefCell::new(None),
            on_toast_more: RefCell::new(None),
        };
        let view = View::new(&STATUS_OWNER, model, "StatusLine.updateLayer", |owner| {
            StatusView::new(mtm, owner)
        });
        let line = StatusLine { view };
        line.view.view().ivars().mode_box.setHidden(left == 0.0);
        line.apply_theme();
        line
    }

    pub fn id(&self) -> ComponentId {
        self.view.rust().id
    }

    /// Текст сообщения; пустая строка — сообщения нет.
    pub fn message(&self) -> String {
        self.view
            .rust()
            .message
            .borrow()
            .clone()
            .unwrap_or_default()
    }

    /// Сообщение после плашки режима; `None` убирает его. Набранный префикс его закрывает.
    pub fn set_message(&self, message: Option<&str>) {
        let model = self.view.rust();
        if model.message.borrow().as_deref() == message {
            return;
        }
        *model.message.borrow_mut() = message.map(str::to_owned);
        self.show_text();
    }

    /// Уведомление в слоте; `None` убирает его. `true` — что-то изменилось.
    pub fn set_toast(&self, toast: Option<&StatusToast>) -> bool {
        let model = self.view.rust();
        if model.toast.borrow().as_ref() == toast {
            return false;
        }
        *model.toast.borrow_mut() = toast.cloned();
        if let Some(toast) = toast {
            self.view.view().dress_toast(toast);
        }
        self.apply_theme();
        self.show_text();
        true
    }

    /// Показанное уведомление.
    pub fn toast(&self) -> Option<StatusToast> {
        self.view.rust().toast.borrow().clone()
    }

    /// Id уведомления, которое слот показывает сейчас; `None` — слот пуст или его закрывают
    /// набранный префикс либо сообщение.
    pub fn toast_in_slot(&self) -> Option<u64> {
        let model = self.view.rust();
        match model.slot() {
            StatusSlot::Toast => model.toast.borrow().as_ref().map(|toast| toast.id),
            StatusSlot::Prefix | StatusSlot::Message | StatusSlot::Empty => None,
        }
    }

    /// Нажатие кнопки действия уведомления: обработчик получает id уведомления.
    pub fn on_toast_action(&self, handler: impl Fn(u64) + 'static) {
        *self.view.rust().on_toast_action.borrow_mut() = Some(Rc::new(handler));
    }

    /// Нажатие счётчика `+N`.
    pub fn on_toast_more(&self, handler: impl Fn() + 'static) {
        *self.view.rust().on_toast_more.borrow_mut() = Some(Rc::new(handler));
    }

    /// Счётчик `+N` в точках вида содержимого окна — источник поповера «Уведомления». `None` —
    /// счётчик не виден.
    pub fn toast_more_anchor(&self) -> Option<Anchor> {
        let view = self.view.view();
        let toasts = view.ivars().toast.borrow();
        let more = &toasts.as_ref()?.more;
        if more.isHiddenOrHasHiddenAncestor() {
            return None;
        }
        let content = view.window()?.contentView()?;
        let rect = more.convertRect_toView(more.bounds(), Some(&content));
        Some(Anchor {
            left: rect.origin.x,
            right: rect.origin.x + rect.size.width,
            top: rect.origin.y,
            bottom: rect.origin.y + rect.size.height,
        })
    }

    /// Нажатие плашки режима.
    pub fn on_mode(&self, handler: impl Fn() + 'static) {
        *self.view.rust().on_mode.borrow_mut() = Some(Rc::new(handler));
    }

    /// Режим на плашке и набранный префикс — по строке на аккорд, как их пишет keymap («Space»,
    /// «Ctrl-w»); пустой срез — префикса нет. `true` — что-то изменилось.
    pub fn set_left(&self, mode: KeyMode, prefix: &[String]) -> bool {
        let model = self.view.rust();
        let view = self.view.view();
        let mut changed = false;
        if model.mode.get() != mode {
            model.mode.set(mode);
            let name = NSString::from_str(mode_ax_name(mode));
            view.ivars().mode_box.setAccessibilityLabel(Some(&name));
            changed = true;
        }
        if model.prefix.borrow().as_slice() != prefix {
            *model.prefix.borrow_mut() = prefix.to_vec();
            view.dress_prefix(&key_badges(prefix), &model.theme.get().colors);
            changed = true;
        }
        if changed {
            self.show_text();
            self.apply_theme();
            view.place();
        }
        changed
    }

    /// Слот по [`StatusSlot`]: значки набранного префикса, иначе сообщение в текстовом поле,
    /// иначе уведомление, иначе ничего.
    fn show_text(&self) {
        let model = self.view.rust();
        let view = self.view.view();
        let slot = model.slot();
        let label = &view.ivars().text;
        let value = NSString::from_str(model.message.borrow().as_deref().unwrap_or(""));
        label.setStringValue(&value);
        label.setAccessibilityLabel(Some(&value));
        label.setHidden(!slot.shows_text());
        if let Some(views) = view.ivars().toast.borrow().as_ref() {
            let toast = model.toast.borrow();
            views.show(toast.as_ref().filter(|_| slot == StatusSlot::Toast));
        }
        view.place();
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        let model = self.view.rust();
        if model.theme.get() != *theme {
            model.theme.set(*theme);
            self.apply_theme();
        }
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        self.view.view()
    }

    /// Строка, плашка режима и содержимое слота для `ui.inspect`. Сообщение — узел
    /// `<id>.message` с текстом и кадром [`message_frame`], а не кадром поля: слот несёт отступы
    /// текста. Набранный префикс — значки `<id>.prefix.{n}` по порядку с ключами [`prefix_cks`].
    /// Пустой слот узлов не даёт.
    /// Линию над строкой рисует отдельный слой. Плашка несёт свой ключ сверки.
    pub fn inspect(&self, id: &str, parent: Option<&str>) -> Vec<InspectNode> {
        let view = self.view.view();
        let model = self.view.rust();
        let parts = view.ivars();
        let slot = model.slot();
        let mut nodes = vec![
            inspect::node(id, "StatusLine", parent, view, None, None)
                .with_line_layer(&parts.line, &[style::Side::Top]),
        ];
        if model.left > 0.0 {
            nodes.push(
                inspect::node(
                    &format!("{id}.mode"),
                    "StatusMode",
                    Some(id),
                    &parts.mode_box,
                    Some(true),
                    None,
                )
                .with_ck(inspect::ck::STATUS_MODE)
                .with_text_of(&parts.mode),
            );
        }
        match slot {
            StatusSlot::Prefix => {
                let badges = parts.prefix.borrow();
                let names = prefix_ids(id, badges.len())
                    .into_iter()
                    .zip(prefix_cks(badges.len()));
                for (badge, (node_id, ck)) in badges.iter().zip(names) {
                    if !badge.view().isHidden() {
                        nodes.push(badge.node(&node_id, id).with_ck(ck));
                    }
                }
            }
            StatusSlot::Message => {
                let text = &parts.text;
                let mut message = inspect::node(
                    &format!("{id}.message"),
                    "StatusMessage",
                    Some(id),
                    text,
                    None,
                    None,
                );
                let bounds = view.bounds().size;
                let text_width = text.font().map_or(0.0, |font| {
                    style::typeset_width(&text.stringValue().to_string(), &font)
                });
                let frame = message_frame(
                    model.left,
                    bounds.width,
                    bounds.height,
                    model.theme.get().metrics.line,
                    text_width,
                );
                message.facts.frame =
                    inspect::frame_of(view.convertRect_toView(ns_rect(frame), None));
                nodes.push(message);
            }
            StatusSlot::Toast => {
                let toast = model.toast.borrow();
                let views = parts.toast.borrow();
                if let (Some(toast), Some(views)) = (toast.as_ref(), views.as_ref()) {
                    nodes.extend(toast_nodes(id, toast, views));
                }
            }
            StatusSlot::Empty => {}
        }
        nodes
    }

    fn apply_theme(&self) {
        let view = self.view.view();
        let theme = self.view.rust().theme.get();
        let parts = view.ivars();
        // SAFETY: веса шрифта — неизменяемые константы AppKit.
        let (regular, bold) = unsafe { (NSFontWeightRegular, NSFontWeightBold) };
        let small = NSFont::systemFontOfSize_weight(theme.metrics.font.small, regular);
        parts
            .text
            .setTextColor(Some(&layer::ns_color(theme.colors.text_2)));
        parts.text.setFont(Some(&small));
        let mode = self.view.rust().mode.get();
        let ink = layer::ns_color(match mode {
            KeyMode::Navigation => theme.colors.accent_nav_ink,
            KeyMode::Input => theme.colors.accent_input_ink,
        });
        let caption = NSFont::systemFontOfSize_weight(theme.metrics.font.caption, bold);
        parts.mode.setTextColor(Some(&ink));
        parts.mode.setFont(Some(&caption));
        // Подпись плашки собирается только здесь: интервал несёт атрибут текста, и новая строка
        // без атрибутов его стёрла бы.
        parts.mode.setAttributedStringValue(&style::spaced_text(
            mode_title(mode),
            &caption,
            &ink,
            theme.metrics.font.caption * MODE_SPACING,
        ));
        for badge in parts.prefix.borrow().iter() {
            badge.apply_theme(&theme.colors);
        }
        if let Some(views) = parts.toast.borrow().as_ref() {
            let tone = self
                .view
                .rust()
                .toast
                .borrow()
                .as_ref()
                .map(|toast| toast.tone);
            paint_toast(views, tone, &theme, &small);
        }
        view.setNeedsDisplay(true);
        view.place();
    }
}

/// Краска уведомления: линия слева `--line`, точка тона, заголовок `--text`, текст `--text-3`,
/// кнопка действия `.lnk` (`--text-2`, вес 500) и счётчик `.toast-n` (`--text-3`) без заливки в
/// покое.
fn paint_toast(views: &ToastViews, tone: Option<ToastTone>, theme: &AppTheme, font: &NSFont) {
    let colors = &theme.colors;
    without_actions(|| {
        layer::set_fill(&views.line, colors.line);
        if let Some(dot) = views.dot.layer() {
            match tone.and_then(|tone| toast_tone_color(tone, colors)) {
                Some(color) => layer::set_fill(&dot, color),
                None => dot.setBackgroundColor(None),
            }
            layer::set_radius(&dot, TOAST_DOT / 2.0);
        }
    });
    views.title.setFont(Some(font));
    views
        .title
        .setTextColor(Some(&layer::ns_color(colors.text)));
    views.text.setFont(Some(font));
    views
        .text
        .setTextColor(Some(&layer::ns_color(colors.text_3)));
    for (button, text, medium) in [
        (&views.action, colors.text_2, true),
        (&views.more, colors.text_3, false),
    ] {
        let paint = ButtonPaint {
            fill: None,
            line: None,
            text,
            medium,
            alpha: 1.0,
        };
        button.apply_sized(&paint, theme, ButtonSize::Small);
        if let Some(fill) = button.layer() {
            without_actions(|| layer::set_radius(&fill, TOAST_BUTTON_RADIUS));
        }
    }
    // Под указателем действие (`.lnk:hover`) и счётчик (`.toast .toast-n:hover`) берут `hover`
    // и `text`.
    views.action.track_tones(pointer::lnk(colors));
    views.more.track_tones(pointer::toast_n(colors));
}

/// Поле подписи на месте набора `typeset`; пустое место — поле нулевой ширины, без многоточия.
fn toast_field_rect(host: &NSView, typeset: Frame) -> NSRect {
    if typeset.width <= 0.0 {
        return Frame::new(typeset.x, typeset.y, 0.0, typeset.height).rect();
    }
    style::label_field_rect(host, typeset)
}

/// От верха строки текста высотой [`MESSAGE_LINE`] до базовой линии шрифта `font`: половина
/// интерлиньяжа и верхний выносной элемент, как у строки CSS.
fn text_baseline(font: &NSFont) -> f64 {
    let (ascender, descender) = (font.ascender(), font.descender());
    (MESSAGE_LINE - (ascender - descender)) / 2.0 + ascender
}

/// Подпись кнопки уведомления с полем `pad` по середине её высоты.
fn place_toast_button(button: &PushButton, pad: f64) {
    let size = button.bounds().size;
    let title = button.title_size();
    let typeset = Frame::new(
        pad,
        (size.height - title.height) / 2.0,
        title.width.min((size.width - 2.0 * pad).max(0.0)),
        title.height,
    );
    button
        .label()
        .setFrame(style::label_field_rect(button, typeset));
}

/// Узлы уведомления `<id>.toast` с ключами `status.toast`: группа с линией слева, точка тона,
/// заголовок и текст местами набора, кнопка действия и счётчик.
fn toast_nodes(id: &str, toast: &StatusToast, views: &ToastViews) -> Vec<InspectNode> {
    let ck = inspect::ck::STATUS_TOAST;
    let toast_id = format!("{id}.toast");
    let part = |name: &str| (format!("{toast_id}.{name}"), format!("{ck}.{name}"));
    let mut nodes = vec![
        inspect::node(&toast_id, "StatusToast", Some(id), &views.group, None, None)
            .with_line_layer(&views.line, &[style::Side::Left])
            .with_ck(ck),
    ];
    if toast_has_dot(toast.tone) {
        let (node_id, key) = part("tone");
        nodes.push(
            inspect::node(
                &node_id,
                "StatusToastTone",
                Some(&toast_id),
                &views.dot,
                None,
                None,
            )
            .with_ck(key),
        );
    }
    let (node_id, key) = part("title");
    nodes.push(inspect::typeset_node(&node_id, "Label", &toast_id, &views.title).with_ck(key));
    if toast.shown_text().is_some() {
        let (node_id, key) = part("text");
        nodes.push(inspect::typeset_node(&node_id, "Label", &toast_id, &views.text).with_ck(key));
    }
    let buttons: [(&str, &'static str, &PushButton, bool); 2] = [
        (
            "action",
            "StatusToastAction",
            &views.action,
            toast.action_label().is_some(),
        ),
        ("more", "StatusToastMore", &views.more, toast.more > 0),
    ];
    for (name, class, button, shown) in buttons {
        if shown {
            let (node_id, key) = part(name);
            nodes.push(
                inspect::node(&node_id, class, Some(&toast_id), button, Some(true), None)
                    .with_text_of(button.label())
                    .with_ck(key),
            );
        }
    }
    nodes
}

/// Зовёт обработчик плашки режима. `false` — обработчика или владельца нет.
fn press_mode(owner: &Callback<StatusModel>) -> bool {
    let handler = owner.call(|model| model.on_mode.borrow().clone()).flatten();
    match handler {
        Some(handler) => {
            handler();
            true
        }
        None => false,
    }
}

struct ModeIvars {
    _live: Live,
    owner: Callback<StatusModel>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённого ниже метода, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioStatusMode"]
    #[ivars = ModeIvars]
    struct ModeView;

    impl ModeView {
        // SAFETY: селектор и результат — как у `accessibilityPerformPress` NSAccessibility:
        // `AXPress` плашки переключает режим, как нажатие указателем.
        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_perform_press(&self) -> bool {
            press_mode(&self.ivars().owner)
        }
    }
);

impl ModeView {
    /// Плашка как обычный вид: строке нужен только её кадр и слой.
    fn plate(mtm: MainThreadMarker, owner: Callback<StatusModel>) -> Retained<NSView> {
        let this = ModeView::alloc(mtm).set_ivars(ModeIvars {
            _live: STATUS_MODE_VIEW.live(),
            owner,
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<ModeView> =
            unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        Retained::into_super(view)
    }
}

struct StatusIvars {
    _live: Live,
    owner: Callback<StatusModel>,
    text: Retained<NSTextField>,
    /// Плашка режима (`.mode` прототипа) с подписью внутри.
    mode_box: Retained<NSView>,
    mode: Retained<NSTextField>,
    /// Значки набранного префикса: переиспользуются, лишние уходят из иерархии.
    prefix: RefCell<Vec<KeyBadge>>,
    /// Виды уведомления после первого уведомления.
    toast: RefCell<Option<ToastViews>>,
    /// Линия над строкой (`.status { border-top }` прототипа).
    line: Retained<CALayer>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioStatusLine"]
    #[ivars = StatusIvars]
    struct StatusView;

    impl StatusView {
        // SAFETY: селектор и результат — как у `isFlipped` NSView.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // SAFETY: селектор и результат — как у `wantsUpdateLayer` NSView.
        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            true
        }

        // SAFETY: селектор и результат — как у `updateLayer` NSView.
        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            let Some((theme, mode, pressed)) = self.ivars().owner.call(|model| {
                runloop::mark_draw(model.id);
                (model.theme.get(), model.mode.get(), model.pressed.get())
            }) else {
                return;
            };
            let chip = match (pressed, mode) {
                (true, _) => theme.colors.chrome_press,
                (false, KeyMode::Navigation) => theme.colors.accent_nav,
                (false, KeyMode::Input) => theme.colors.accent_input,
            };
            if let Some(layer) = self.layer() {
                without_actions(|| {
                    layer::set_fill(&layer, theme.colors.chrome);
                    layer::set_fill(&self.ivars().line, theme.colors.line);
                    if let Some(mode) = self.ivars().mode_box.layer() {
                        layer::set_fill(&mode, chip);
                    }
                });
            }
        }

        // SAFETY: селектор и аргумент — как у `mouseDown:` NSResponder.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if self.on_mode(event) {
                self.press(true);
            } else {
                // Вне плашки строка нажатие не обрабатывает: оно идёт дальше по цепочке ответчиков.
                // SAFETY: `mouseDown:` у NSResponder с тем же событием.
                let _: () = unsafe { msg_send![super(self), mouseDown: event] };
            }
        }

        // SAFETY: селектор и аргумент — как у `mouseUp:` NSResponder.
        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let pressed = self.ivars().owner.call(|model| model.pressed.get()) == Some(true);
            if !pressed {
                // SAFETY: `mouseUp:` у NSResponder с тем же событием.
                let _: () = unsafe { msg_send![super(self), mouseUp: event] };
                return;
            }
            self.press(false);
            if self.on_mode(event) {
                press_mode(&self.ivars().owner);
            }
        }

        // SAFETY: действие AppKit: один аргумент-отправитель, результата нет. Отправитель — кнопка
        // действия уведомления.
        #[unsafe(method(toastAction:))]
        fn toast_action(&self, _sender: Option<&AnyObject>) {
            let handler = self.ivars().owner.call(|model| {
                let id = model.toast.borrow().as_ref().map(|toast| toast.id)?;
                Some((model.on_toast_action.borrow().clone()?, id))
            });
            if let Some((handler, id)) = handler.flatten() {
                handler(id);
            }
        }

        // SAFETY: действие AppKit: один аргумент-отправитель, результата нет. Отправитель —
        // счётчик `+N`.
        #[unsafe(method(toastMore:))]
        fn toast_more(&self, _sender: Option<&AnyObject>) {
            let handler = self
                .ivars()
                .owner
                .call(|model| model.on_toast_more.borrow().clone());
            if let Some(handler) = handler.flatten() {
                handler();
            }
        }

        // SAFETY: селектор и результат — как у `layout` NSView.
        #[unsafe(method(layout))]
        fn layout(&self) {
            // SAFETY: `layout` у NSView без аргументов.
            let _: () = unsafe { msg_send![super(self), layout] };
            let (width, line) = self.ivars().owner.call(|model| {
                (self.bounds().size.width, model.theme.get().metrics.line)
            }).unwrap_or((0.0, 0.0));
            without_actions(|| {
                self.ivars().line.setFrame(NSRect::new(
                    NSPoint::ZERO,
                    NSSize::new(width, line),
                ));
            });
            self.place();
        }
    }
);

impl StatusView {
    fn new(mtm: MainThreadMarker, owner: Callback<StatusModel>) -> Retained<StatusView> {
        let text = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        text.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        text.setHidden(true);
        // SAFETY: роль доступности — неизменяемая константа AppKit.
        text.setAccessibilityRole(Some(unsafe { NSAccessibilityStaticTextRole }));
        let title = NSString::from_str(mode_title(KeyMode::Navigation));
        let mode = NSTextField::labelWithString(&title, mtm);
        let mode_box = ModeView::plate(mtm, owner.clone());
        mode_box.setWantsLayer(true);
        mode_box.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::OnSetNeedsDisplay);
        mode_box.addSubview(&mode);
        mode_box.setAccessibilityElement(true);
        // SAFETY: роль доступности — неизменяемая константа AppKit.
        mode_box.setAccessibilityRole(Some(unsafe { NSAccessibilityButtonRole }));
        mode_box
            .setAccessibilityLabel(Some(&NSString::from_str(mode_ax_name(KeyMode::Navigation))));
        mode_box.setAccessibilityHelp(Some(&NSString::from_str("Переключить режим")));
        let this = StatusView::alloc(mtm).set_ivars(StatusIvars {
            _live: STATUS_VIEW.live(),
            owner,
            text,
            mode_box,
            mode,
            prefix: RefCell::new(Vec::new()),
            toast: RefCell::new(None),
            line: CALayer::new(),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<StatusView> = unsafe {
            msg_send![super(this), initWithFrame: NSRect::new(NSPoint::ZERO, NSSize::new(2.0 * PAD, 2.0 * LINE))]
        };
        view.setWantsLayer(true);
        view.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::OnSetNeedsDisplay);
        if let Some(layer) = view.layer() {
            layer.addSublayer(&view.ivars().line);
        }
        view.addSubview(&view.ivars().mode_box);
        view.addSubview(&view.ivars().text);
        view
    }

    /// Указатель события над плашкой режима.
    fn on_mode(&self, event: &NSEvent) -> bool {
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        let frame = self.ivars().mode_box.frame();
        point.x >= frame.origin.x
            && point.x < frame.origin.x + frame.size.width
            && point.y >= frame.origin.y
            && point.y < frame.origin.y + frame.size.height
    }

    fn press(&self, pressed: bool) {
        let changed = self
            .ivars()
            .owner
            .call(|model| model.pressed.replace(pressed) != pressed);
        if changed == Some(true) {
            self.setNeedsDisplay(true);
        }
    }

    /// Подписи видов уведомления по `toast`; виды заводятся при первом уведомлении.
    fn dress_toast(&self, toast: &StatusToast) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        if self.ivars().toast.borrow().is_none() {
            let views = self.toast_views(mtm);
            *self.ivars().toast.borrow_mut() = Some(views);
        }
        let views = self.ivars().toast.borrow();
        let Some(views) = views.as_ref() else {
            return;
        };
        let title = NSString::from_str(&toast.title);
        views.title.setStringValue(&title);
        views.title.setAccessibilityLabel(Some(&title));
        let text = NSString::from_str(toast.shown_text().unwrap_or(""));
        views.text.setStringValue(&text);
        views.text.setAccessibilityLabel(Some(&text));
        views.text.setToolTip(toast.shown_text().map(|_| &*text));
        let action = NSString::from_str(toast.action_label().unwrap_or(""));
        views.action.label().setStringValue(&action);
        views.action.setAccessibilityLabel(Some(&action));
        let more = NSString::from_str(&toast.more_label().unwrap_or_default());
        views.more.label().setStringValue(&more);
        views.more.set_hint("Все уведомления", &toast.more_help());
        views
            .more
            .setAccessibilityLabel(Some(&NSString::from_str(&toast.more_help())));
    }

    /// Виды уведомления в строке: группа с линией слева, точка тона, заголовок, текст, кнопка
    /// действия и счётчик. Кнопки фокус не берут и шлют нажатие строке.
    fn toast_views(&self, mtm: MainThreadMarker) -> ToastViews {
        let group = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        group.setWantsLayer(true);
        let line = CALayer::new();
        if let Some(layer) = group.layer() {
            layer.addSublayer(&line);
        }
        let dot = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        dot.setWantsLayer(true);
        let field = || {
            let field = NSTextField::labelWithString(&NSString::from_str(""), mtm);
            field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            // SAFETY: роль доступности — неизменяемая константа AppKit.
            field.setAccessibilityRole(Some(unsafe { NSAccessibilityStaticTextRole }));
            field
        };
        let (title, text) = (field(), field());
        let action = PushButton::with_focus(mtm, "", false);
        let more = PushButton::with_focus(mtm, "", false);
        // SAFETY: цель — вид строки, кнопки — его подвиды и живут не дольше строки; селекторы
        // объявлены у класса строки с сигнатурой действия контрола.
        unsafe {
            action.setTarget(Some(self));
            action.setAction(Some(sel!(toastAction:)));
            more.setTarget(Some(self));
            more.setAction(Some(sel!(toastMore:)));
        }
        self.addSubview(&group);
        for view in [&*dot, &**title, &**text] {
            self.addSubview(view);
        }
        self.addSubview(&action);
        self.addSubview(&more);
        let views = ToastViews {
            group,
            line,
            dot,
            title,
            text,
            action,
            more,
        };
        views.show(None);
        views
    }

    /// Подписи значков префикса `badges`: прежние значки получают новые подписи, недостающие
    /// заводятся, лишние уходят из иерархии.
    fn dress_prefix(&self, badges: &[String], colors: &Colors) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let mut views = self.ivars().prefix.borrow_mut();
        let keep = badges.len().min(views.len());
        for badge in views.drain(keep..) {
            badge.view().removeFromSuperview();
        }
        for (badge, text) in views.iter().zip(badges) {
            badge.set_text(text);
        }
        for text in &badges[views.len()..] {
            let badge = KeyBadge::new(mtm, text);
            badge.apply_theme(colors);
            self.addSubview(badge.view());
            views.push(badge);
        }
    }

    /// Плашка режима, текстовый слот и значки префикса по размеру строки.
    fn place(&self) {
        let parts = self.ivars();
        let size = self.bounds().size;
        let (line, left, slot) = parts
            .owner
            .call(|model| (model.theme.get().metrics.line, model.left, model.slot()))
            .unwrap_or((0.0, 0.0, StatusSlot::Empty));
        let under = (size.height - line).max(0.0);
        let badges = parts.prefix.borrow();
        let widths: Vec<f64> = badges.iter().map(KeyBadge::width).collect();
        let frames = prefix_frames(left, size.width, size.height, line, &widths);
        without_actions(|| {
            parts
                .mode_box
                .setFrame(Frame::new(0.0, line, left, under).rect());
            // Поле подписи шире набора на поля ячейки: поле в ширину `intrinsicContentSize`
            // обрезало последнюю букву подписи с разрядкой.
            let mode = parts.mode.intrinsicContentSize();
            let typeset = objc2_app_kit::NSAttributedStringNSStringDrawing::size(
                &*parts.mode.attributedStringValue(),
            )
            .width;
            parts.mode.setFrame(style::label_field_rect(
                &parts.mode_box,
                Frame::new(
                    (left - typeset) / 2.0,
                    ((under - mode.height) / 2.0).round(),
                    typeset,
                    mode.height,
                ),
            ));
            let text = parts.text.intrinsicContentSize();
            parts.text.setFrame(
                Frame::new(
                    left + PAD - style::LABEL_INSET,
                    line + ((under - text.height.max(LINE)) / 2.0).round(),
                    (size.width - left - 2.0 * PAD + 2.0 * style::LABEL_INSET).max(0.0),
                    text.height.max(LINE),
                )
                .rect(),
            );
            for (badge, frame) in badges.iter().zip(&frames) {
                if let Some(frame) = frame {
                    badge.place(frame.x, frame.y);
                }
                badge
                    .view()
                    .setHidden(slot != StatusSlot::Prefix || frame.is_none());
            }
            let toast = parts
                .owner
                .call(|model| model.toast.borrow().clone())
                .flatten();
            if let (Some(views), Some(toast)) = (parts.toast.borrow().as_ref(), toast) {
                self.place_toast(views, &toast, left, line);
            }
        });
    }

    /// Части уведомления по [`toast_frames`] от плашки режима до правого поля строки.
    fn place_toast(&self, views: &ToastViews, toast: &StatusToast, left: f64, line: f64) {
        let size = self.bounds().size;
        let font = views.title.font();
        let measure = |text: &str| {
            font.as_ref()
                .map_or(0.0, |font| style::typeset_width(text, font))
        };
        let action_font = views.action.label().font();
        let measure_action = |text: &str| {
            action_font
                .as_ref()
                .map_or(0.0, |font| style::typeset_width(text, font))
        };
        let widths = toast.widths(measure, measure_action);
        let baseline = font.as_deref().map_or(0.0, text_baseline);
        let frames = toast_frames(
            left,
            size.width - STATUS_END_PAD,
            size.height,
            line,
            baseline,
            &widths,
        );
        views.group.setFrame(frames.group.rect());
        views.line.setFrame(NSRect::new(
            NSPoint::ZERO,
            NSSize::new(line, frames.group.height),
        ));
        if let Some(dot) = frames.dot {
            views.dot.setFrame(dot.rect());
        }
        views.title.setFrame(toast_field_rect(self, frames.title));
        if let Some(text) = frames.text {
            views.text.setFrame(toast_field_rect(self, text));
        }
        if let Some(action) = frames.action {
            views.action.setFrame(action.rect());
            place_toast_button(&views.action, TOAST_ACTION_PAD.0);
        }
        if let Some(more) = frames.more {
            views.more.setFrame(more.rect());
            place_toast_button(&views.more, TOAST_MORE_PAD);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key_badge::key_width;

    #[test]
    fn message_slot_wraps_the_text_with_its_padding() {
        // Паспорт `status-split-no-room`: строка (0, 694, 1180×26), слот после плашки режима
        // (56, 698,5, 802,210938×18).
        let slot = message_frame(MODE_WIDTH, 1180.0, 26.0, 1.0, 778.210938);
        assert_eq!((slot.x, slot.y, slot.height), (56.0, 4.5, 18.0));
        assert!((slot.width - 802.210938).abs() < 1e-9);
        // Подпись в теле панели — без плашки, от левого края.
        assert_eq!(
            message_frame(0.0, 1180.0, 26.0, 1.0, 485.59375),
            Frame::new(0.0, 4.5, 509.59375, 18.0)
        );
        assert_eq!(
            slot.y + slot.height / 2.0,
            1.0 + 25.0 / 2.0,
            "по середине высоты под линией"
        );
    }

    #[test]
    fn slot_shows_the_prefix_then_the_message_then_the_toast() {
        assert_eq!(StatusSlot::of(true, true, true), StatusSlot::Prefix);
        assert_eq!(StatusSlot::of(true, false, false), StatusSlot::Prefix);
        assert_eq!(StatusSlot::of(false, true, true), StatusSlot::Message);
        assert_eq!(StatusSlot::of(false, false, true), StatusSlot::Toast);
        assert_eq!(StatusSlot::of(false, false, false), StatusSlot::Empty);
    }

    #[test]
    fn toast_waits_under_the_prefix_and_the_message_and_the_empty_slot_shows_nothing() {
        let slot = |prefix, message, toast| {
            let slot = StatusSlot::of(prefix, message, toast);
            (slot.shows_text(), slot == StatusSlot::Toast)
        };
        // Префикс рисуется значками, текстовое поле занимает только сообщение; уведомление
        // остаётся за обоими.
        assert_eq!(slot(true, false, true), (false, false));
        assert_eq!(slot(true, true, false), (false, false));
        assert_eq!(slot(false, true, true), (true, false));
        assert_eq!(slot(false, false, true), (false, true));
        // Пустой слот: ни текста, ни уведомления.
        assert_eq!(slot(false, false, false), (false, false));
    }

    fn toast(
        tone: ToastTone,
        text: Option<&str>,
        action: Option<&str>,
        more: usize,
    ) -> StatusToast {
        StatusToast {
            id: 7,
            tone,
            title: "Проект «shellio» скрыт из списка".to_owned(),
            text: text.map(str::to_owned),
            action: action.map(str::to_owned),
            more,
        }
    }

    #[test]
    fn toast_parts_follow_its_state() {
        let measure = |text: &str| text.chars().count() as f64;
        let action = |text: &str| 2.0 * text.chars().count() as f64;
        let full = toast(ToastTone::Ok, Some("Готово"), Some("Показать"), 2);
        assert_eq!(
            full.widths(measure, action),
            ToastWidths {
                tone: true,
                title: 32.0,
                text: Some(6.0),
                space: 1.0,
                action: Some(16.0),
                more: Some(2.0),
            }
        );
        assert_eq!(full.more_label().as_deref(), Some("+2"));
        assert_eq!(full.more_help(), "Все уведомления: 3");
        // Тон `info` без точки; пустые текст и подпись — частей нет; без других уведомлений
        // счётчика нет.
        let plain = toast(ToastTone::Info, Some(""), Some(""), 0);
        let widths = plain.widths(measure, action);
        assert!(!widths.tone);
        assert_eq!(
            (widths.text, widths.action, widths.more),
            (None, None, None)
        );
        assert_eq!(plain.more_label(), None);
        assert_eq!(plain.more_help(), "Все уведомления: 1");
    }

    #[test]
    fn toast_tone_paints_the_dot_with_status_tokens() {
        let colors = shellio_theme::AppTheme::for_cell(shellio_theme::Cell::new(
            shellio_theme::Appearance::Light,
            shellio_theme::Contrast::Normal,
        ))
        .colors;
        assert_eq!(toast_tone_color(ToastTone::Info, &colors), None);
        assert_eq!(
            toast_tone_color(ToastTone::Ok, &colors),
            Some(colors.status_ok)
        );
        assert_eq!(
            toast_tone_color(ToastTone::Wait, &colors),
            Some(colors.status_warn)
        );
    }

    fn row(text: Option<f64>, action: Option<f64>, more: Option<f64>) -> ToastWidths {
        ToastWidths {
            tone: true,
            title: 100.0,
            text,
            space: 3.3,
            action,
            more,
        }
    }

    #[test]
    fn toast_with_an_action_is_a_row_after_the_mode_plate() {
        // Линия 1 и поля 10 слева, части через 8, кнопка действия с полями 6×2, счётчик 18 с
        // полями 5; все по середине высоты под линией.
        let frames = toast_frames(
            MODE_WIDTH,
            1174.0,
            26.0,
            1.0,
            13.0,
            &row(Some(80.0), Some(60.0), Some(15.0)),
        );
        assert_eq!(frames.dot, Some(Frame::new(67.0, 10.0, 7.0, 7.0)));
        assert_eq!(frames.title, Frame::new(82.0, 4.5, 100.0, 18.0));
        assert_eq!(frames.text, Some(Frame::new(190.0, 4.5, 80.0, 18.0)));
        assert_eq!(frames.action, Some(Frame::new(278.0, 2.5, 72.0, 22.0)));
        assert_eq!(frames.more, Some(Frame::new(358.0, 4.5, 25.0, 18.0)));
        assert_eq!(frames.group, Frame::new(56.0, 2.5, 337.0, 22.0));
        // Без действия, но со счётчиком — тот же ряд высотой строки текста.
        let more_only = toast_frames(
            MODE_WIDTH,
            1174.0,
            26.0,
            1.0,
            13.0,
            &row(None, None, Some(15.0)),
        );
        assert_eq!(more_only.more, Some(Frame::new(190.0, 4.5, 25.0, 18.0)));
        assert_eq!(more_only.group, Frame::new(56.0, 4.5, 169.0, 18.0));
    }

    #[test]
    fn narrow_toast_shrinks_the_text_ten_times_faster_than_the_title() {
        let widths = row(Some(80.0), Some(60.0), Some(15.0));
        // Не хватает 33: доли 100 и 800.
        let frames = toast_frames(MODE_WIDTH, 56.0 + 304.0, 26.0, 1.0, 13.0, &widths);
        assert!((frames.title.width - (100.0 - 33.0 / 9.0)).abs() < 1e-9);
        let text = frames.text.map_or(0.0, |text| text.width);
        assert!((text - (80.0 - 33.0 * 8.0 / 9.0)).abs() < 1e-9);
        assert!((frames.group.width - 304.0).abs() < 1e-9);
        // Текст кончился раньше заголовка: остаток недостачи забирает заголовок.
        let frames = toast_frames(MODE_WIDTH, 56.0 + 187.0, 26.0, 1.0, 13.0, &widths);
        assert_eq!(frames.text.map(|text| text.width), Some(0.0));
        assert!((frames.title.width - 30.0).abs() < 1e-9);
        let action = frames.action.unwrap_or(Frame::new(0.0, 0.0, 0.0, 0.0));
        assert_eq!(action.width, 72.0, "кнопка не сжимается");
    }

    #[test]
    fn plain_toast_is_a_line_of_text_cut_at_the_edge() {
        let widths = row(Some(80.0), None, None);
        let frames = toast_frames(MODE_WIDTH, 1174.0, 26.0, 1.0, 13.0, &widths);
        // Точка на базовой линии, поднятая на 1, и 6 до заголовка; пробел перед текстом.
        assert_eq!(frames.dot, Some(Frame::new(67.0, 9.5, 7.0, 7.0)));
        assert_eq!(frames.title, Frame::new(80.0, 4.5, 100.0, 18.0));
        let text = frames.text.unwrap_or(Frame::new(0.0, 0.0, 0.0, 0.0));
        assert!((text.x - 183.3).abs() < 1e-9 && text.width == 80.0);
        assert!((frames.group.width - 217.3).abs() < 1e-9);
        assert_eq!((frames.action, frames.more), (None, None));
        let cut = toast_frames(MODE_WIDTH, 144.0, 26.0, 1.0, 13.0, &widths);
        assert_eq!(cut.group.width, 88.0);
        assert_eq!(cut.title.width, 54.0);
        assert_eq!(cut.text.map(|text| text.width), Some(0.0));
    }

    #[test]
    fn message_slot_is_never_wider_than_the_line() {
        let slot = message_frame(0.0, 300.0, 26.0, 1.0, 485.59375);
        assert_eq!((slot.x, slot.width), (0.0, 300.0));
        let empty = message_frame(0.0, 300.0, 26.0, 1.0, 0.0);
        assert_eq!(empty.width, 2.0 * PAD);
        assert_eq!(message_frame(0.0, 0.0, 26.0, 1.0, 40.0).width, 0.0);
        let after_mode = message_frame(MODE_WIDTH, 300.0, 26.0, 1.0, 485.59375);
        assert_eq!((after_mode.x, after_mode.width), (56.0, 244.0));
    }

    #[test]
    fn toast_of_the_notification_list_follows_the_mode_plate() {
        // Паспорт `notification-list`: уведомление (56, 696,5) высотой 22, заголовок с 67.
        let widths = ToastWidths {
            tone: false,
            title: 271.75,
            text: Some(290.242188),
            space: 3.3,
            action: Some(51.890625),
            more: Some(13.125),
        };
        let frames = toast_frames(MODE_WIDTH, 1174.0, 26.0, 1.0, 13.0, &widths);
        assert_eq!(frames.group.x, 56.0);
        assert_eq!(frames.group.y, 2.5);
        assert_eq!(frames.title.x, 67.0);
        assert!((frames.text.map_or(0.0, |text| text.x) - 346.75).abs() < 1e-5);
        assert!((frames.action.map_or(0.0, |action| action.x) - 644.992188).abs() < 1e-5);
        assert!((frames.more.map_or(0.0, |more| more.x) - 716.882812).abs() < 1e-5);
    }

    #[test]
    fn prefix_keys_follow_the_mode_plate() {
        // Значки `kbd` прототипа: с 56 + 12, через 3, высотой 17 по середине под линией 1.
        let frames = prefix_frames(MODE_WIDTH, 1180.0, 26.0, 1.0, &[41.5]);
        assert_eq!(frames, [Some(Frame::new(68.0, 5.0, 41.5, 17.0))]);
        let frames = prefix_frames(MODE_WIDTH, 1180.0, 26.0, 1.0, &[27.0, 17.0]);
        assert_eq!(
            frames,
            [
                Some(Frame::new(68.0, 5.0, 27.0, 17.0)),
                Some(Frame::new(98.0, 5.0, 17.0, 17.0)),
            ]
        );
        assert!(prefix_frames(MODE_WIDTH, 1180.0, 26.0, 1.0, &[]).is_empty());
    }

    #[test]
    fn narrow_line_drops_the_prefix_keys_that_do_not_fit_whole() {
        // До правого поля 6 и отступа слота 12: в строке 150 помещается до 132.
        let frames = prefix_frames(MODE_WIDTH, 150.0, 26.0, 1.0, &[27.0, 17.0, 17.0]);
        assert_eq!(
            frames,
            [
                Some(Frame::new(68.0, 5.0, 27.0, 17.0)),
                Some(Frame::new(98.0, 5.0, 17.0, 17.0)),
                None,
            ]
        );
        // Значок не сжимается: строка уже первого значка не рисует ни одного.
        assert_eq!(prefix_frames(MODE_WIDTH, 100.0, 26.0, 1.0, &[41.5]), [None]);
    }

    #[test]
    fn prefix_keys_follow_the_kbd_rule() {
        assert_eq!(prefix_cks(1), ["status.prefix"]);
        assert_eq!(prefix_cks(2), ["status.prefix.1", "status.prefix.2"]);
        assert_eq!(
            prefix_cks(3),
            ["status.prefix.1", "status.prefix.2", "status.prefix.3"]
        );
        assert!(prefix_cks(0).is_empty());
        // «Ctrl-w» — два значка и два ключа, «Space» — один значок с ключом без номера.
        assert_eq!(
            prefix_cks(key_badges(&["Ctrl-w".to_owned()]).len()),
            ["status.prefix.1", "status.prefix.2"]
        );
        assert_eq!(
            prefix_cks(key_badges(&["Space".to_owned()]).len()),
            ["status.prefix"]
        );
    }

    #[test]
    fn prefix_nodes_are_numbered_in_order() {
        assert_eq!(prefix_ids("status", 1), ["status.prefix.1"]);
        assert_eq!(
            prefix_ids("status", 2),
            ["status.prefix.1", "status.prefix.2"]
        );
        assert!(prefix_ids("status", 0).is_empty());
    }

    #[test]
    fn key_plate_is_never_narrower_than_its_height() {
        assert_eq!(key_width(6.3), 17.0);
        assert_eq!(key_width(0.0), 17.0);
        assert_eq!(key_width(12.6), 23.0);
        assert_eq!(key_width(31.5), 41.5);
        assert_eq!(key_width(31.6), 42.0);
    }

    #[test]
    fn mode_plate_names_the_mode() {
        assert_eq!(MODE_WIDTH, 56.0);
        assert_eq!(mode_title(KeyMode::Navigation), "НАВИ");
        assert_eq!(mode_title(KeyMode::Input), "ВВОД");
        // Имя для доступности — полное название режима, а не подпись плашки.
        assert_eq!(
            mode_ax_name(KeyMode::Navigation),
            "Режим клавиатуры: навигация"
        );
        assert_eq!(mode_ax_name(KeyMode::Input), "Режим клавиатуры: ввод");
    }

    #[test]
    fn key_line_follows_the_prototype_rule() {
        let line =
            |keys: &[&str]| key_line(&keys.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>());
        assert_eq!(line(&["Cmd-k"]), "⌘K");
        assert_eq!(line(&["Ctrl-w", "v"]), "Ctrl-w v");
        assert_eq!(line(&["Space", "Space"]), "Space Space");
        assert_eq!(line(&["Cmd-Shift-p"]), "⇧⌘P");
    }

    #[test]
    fn key_badges_follow_the_prototype_rule() {
        let keys =
            |keys: &[&str]| key_badges(&keys.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>());
        assert_eq!(keys(&["h", "j", "k", "l"]), ["h", "j", "k", "l"]);
        assert_eq!(keys(&["Esc"]), ["esc"]);
        assert_eq!(keys(&["Enter", "Up"]), ["⏎", "↑"]);
        assert_eq!(keys(&["Cmd-k"]), ["⌘K"]);
        assert_eq!(keys(&["Cmd-Alt-0"]), ["⌥⌘0"]);
        assert_eq!(keys(&["Ctrl-w"]), ["Ctrl", "w"]);
        assert_eq!(keys(&["Ctrl-\\"]), ["Ctrl", "\\"]);
        assert_eq!(keys(&["Ctrl-Shift-Esc"]), ["Ctrl", "⇧esc"]);
        assert_eq!(keys(&["-", "Ctrl--"]), ["-", "Ctrl", "-"]);
    }

    #[test]
    fn chip_badges_split_every_sign() {
        let chips =
            |keys: &[&str]| chip_badges(&keys.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>());
        assert_eq!(chips(&["Cmd-Alt-t"]), ["⌥", "⌘", "T"]);
        assert_eq!(chips(&["Cmd-q"]), ["⌘", "Q"]);
        assert_eq!(chips(&["Ctrl-\\"]), ["Ctrl", "\\"]);
        assert_eq!(chips(&["Ctrl-w", "v"]), ["Ctrl", "w", "v"]);
        assert_eq!(chips(&["Ctrl-Shift-Esc"]), ["Ctrl", "⇧", "esc"]);
        assert_eq!(chips(&["Esc", "h"]), ["esc", "h"]);
    }
}
