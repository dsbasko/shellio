//! Чистая часть маршрутизатора клавиш (ADR-0010, «Уточнено в P1.6 (планирование)»): решение о
//! нажатии по действующей таблице, режиму панели с фокусом и тому, кто держит ввод в окне.
//!
//! Монитор событий отвечает AppKit сразу, а действие исполняется позже, поэтому всё, от чего
//! зависит следующее решение, меняется внутри самого решения: набранный префикс, режим панели и
//! автомат аккорда выхода. На одно событие приходится не больше одного действия.
//!
//! Модальный слой наложений (палитра, метки, командная строка) стоит перед таблицей: пока
//! наложение открыто, клавиши получает оно, под него не проходит ничего, кроме `Cmd-q` и `Cmd-w`.
//! Открытие и закрытие клавишей меняют слой в самом решении.
//!
//! Поповер — немодальный слой между наложением и таблицей (`S.popover` прототипа): его клавиши
//! разбирает [`popover_key_intent`], аккорд с `Cmd` проходит к таблице, щелчок мимо и потеря фокуса
//! закрывают его со стороны окна. Курсор строк поповера тоже меняется в самом решении.
//!
//! Sheet — свой модальный слой окна (`S.sheet` прототипа): его клавиши разбирает
//! [`sheet_key_intent`], под него не проходит ничего, кроме `Cmd-q`, `Cmd-w` и номеров воркспейсов
//! `Cmd-<n>`: номера принадлежат приложению и получают отказ `sheet_open` у обработчика.
//!
//! Захват — слой над sheet «Записать сочетание» (ADR-0010, «Уточнено в P1.8 (планирование):
//! редактор клавиш»): пока он открыт, каждое нажатие идёт сеансу записи и действий не исполняет,
//! даже `Cmd-q` и `Cmd-w`. Автоповтор поглощается, составление текста в IME проходит к нему.
//! `Esc` снимает захват вместе с sheet под ним, а закрытие и замена sheet снимают захват.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use shellio_appkit::{
    PopoverFocus, PopoverIntent, PopoverKey, SheetAction, SheetFocus, SheetIntent, SheetKey,
    SwitcherIntent, popover_key_intent, popover_list_key_intent, sheet_key_intent,
    switcher_key_intent,
};
use shellio_core::OverlayKind;
use shellio_keymap::{
    Cancel, Chord, Context, ExitChord, KeyCode, KeyDown, Keymap, Lookup, Mode, RecordKey,
};

/// Перевести панель с фокусом в `Navigation`.
pub const MODE_NAVIGATION: &str = "mode.navigation";
/// Перевести панель с фокусом в `Input`.
pub const MODE_INPUT: &str = "mode.input";
/// Сменить режим панели с фокусом.
pub const MODE_TOGGLE: &str = "mode.toggle";

const SPACE: KeyCode = KeyCode(0x31);
const ENTER: KeyCode = KeyCode(0x24);
const ESCAPE: KeyCode = KeyCode(0x35);

/// Действия, которые действуют и при открытом наложении.
const THROUGH_OVERLAY: [&str; 2] = ["app.quit", "window.close"];

/// Действия, которые действуют и при открытом sheet: номера воркспейсов прототип разбирает до
/// наложений (`keyboard.js`), обработчик отказывает им `sheet_open` (ADR-0010).
const THROUGH_SHEET: [&str; 3] = ["app.quit", "window.close", "workspace.focus.index"];

/// Клавиши управления наложением, пока ввод держит его поле: выбор, выполнение и категории.
/// Остальное поле редактирует само.
const OVERLAY_KEYS: [&str; 9] = [
    "Up",
    "Down",
    "Enter",
    "Tab",
    "Shift-Tab",
    "Ctrl-n",
    "Ctrl-p",
    "Ctrl-j",
    "Ctrl-k",
];

/// Кто держит ввод в ключевом окне в момент события.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Responder {
    /// Ключевого окна нет: действуют только привязки контекста `global`.
    None,
    /// Тело панели или само окно.
    Body,
    /// Поле с редактором: печатаемые клавиши без `Cmd` и `Ctrl` принадлежат ему.
    Field,
    /// Полоса вкладок с клавиатурным фокусом: `Space` и `Enter` подтверждают вкладку.
    TabStrip,
    /// Кнопка с кольцом фокуса: `Space` и `Enter` нажимают её.
    Button,
    /// Поле открытого наложения: запрос палитры или строка `:`.
    OverlayField,
    /// Многострочное поле: печатаемые клавиши и `Enter` принадлежат ему.
    TextArea,
}

/// Панель с фокусом видимой части открытой рабочей области.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelFocus<R> {
    /// Получатель ввода: ему возвращается пара аккорда выхода, по нему хранится режим.
    pub receiver: R,
    pub plugin: String,
    /// У панели есть получатель `Input`: без него `mode.input` и `mode.toggle` не действуют.
    pub input: bool,
}

/// Что маршрутизатор знает об окне в момент события.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Focus<R> {
    pub responder: Responder,
    /// Первый ответчик составляет текст в IME: клавиша принадлежит composition.
    pub composing: bool,
    pub panel: Option<PanelFocus<R>>,
    /// Ввод держит строка фильтра панели: закрытие наложения возвращает его туда же.
    pub in_filter: bool,
}

/// Действие привязки: имя keymap и её `args`.
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub name: String,
    pub args: Option<Value>,
}

/// Решение о событии.
#[derive(Debug, PartialEq)]
pub enum Decision<R, E> {
    /// Событие идёт AppKit без изменений.
    Pass,
    /// Событие поглощено, действия нет.
    Swallow,
    /// Событие поглощено, исполняется одно действие.
    Run(Action),
    /// Второй аккорд выхода: получатель получает сохранённую пару, его режим уже `Input`.
    Replay { receiver: R, event: E },
    /// Клавиша открытого наложения: её обрабатывает само наложение.
    Overlay { kind: OverlayKind, chord: Chord },
    /// Клавиша закрыла наложение: источнику возвращаются фокус и режим.
    Close(Modal<R>),
    /// Клавиша открытого поповера. `Cancel` уже снял слой, `Cursor` уже поставил курсор.
    Popover(PopoverIntent),
    /// Клавиша открытого sheet. `Cancel` уже снял слой; `Run` его не снимает: закрывает ли
    /// действие sheet, решает владелец.
    Sheet(SheetIntent),
    /// Клавиша открытого переключателя «Проект и рабочая область». `Cancel` уже снял слой.
    Switcher(SwitcherIntent),
    /// Клавиша слоя захвата.
    Capture(Capture<R>),
}

/// Нажатие при открытом захвате.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Capture<R> {
    /// Клавиша идёт сеансу записи: аккорд, `Ctrl-Enter`, `Backspace` или `Enter`. Слой открыт:
    /// закрывает ли его сохранение, решает владелец.
    Key(RecordKey),
    /// `Esc` снял захват и sheet под ним: источнику возвращаются фокус и режим.
    Close(OverlaySource<R>),
}

/// Открытый sheet: действия подвала в порядке кнопок.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SheetLayer {
    pub actions: Vec<SheetAction>,
}

/// Открытый поповер: число строк, которые ведёт курсор (строки с действием), и курсор.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PopoverLayer {
    pub rows: usize,
    pub cursor: Option<usize>,
    /// Список с полем запроса (выбор проектов): клавиши разбирает [`popover_list_key_intent`].
    pub list: bool,
}

/// Кому возвращаются фокус и режим, когда наложение закрыто без действия.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverlaySource<R> {
    /// Получатель панели с фокусом; `None` — панели не было или она закрыта.
    pub receiver: Option<R>,
    /// Режим панели в момент открытия.
    pub mode: Mode,
    /// Ввод держало поле панели.
    pub field: bool,
    /// Ввод держала строка фильтра панели.
    pub in_filter: bool,
}

/// Открытое модальное наложение.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Modal<R> {
    pub kind: OverlayKind,
    pub source: OverlaySource<R>,
    /// В поле наложения есть текст: повторный аккорд открытия его не закрывает.
    pub typed: bool,
}

/// `R` — получатель ввода панели, `E` — исходное событие нажатия для повтора.
#[derive(Debug)]
pub struct KeyRouter<R, E> {
    pending: Vec<Chord>,
    exit: ExitChord<R, E>,
    /// Панели в `Input`; остальные в `Navigation`.
    input: BTreeMap<R, ()>,
    /// Клавиши, чьё нажатие получателю не ушло: их отпускание он тоже не получает.
    held: BTreeSet<KeyCode>,
    /// Клавиши, нажатые при открытом наложении или открывшие его: их автоповтор под
    /// наложение не проходит.
    latched: BTreeSet<KeyCode>,
    modal: Option<Modal<R>>,
    popover: Option<PopoverLayer>,
    /// Свои клавиши открытого поповера (`onKey` прототипа).
    popover_keys: Vec<String>,
    /// Открытый поповер — переключатель: клавиши разбирает [`switcher_key_intent`], курсор
    /// держит его модель.
    switcher: bool,
    sheet: Option<SheetLayer>,
    /// Открытый захват: кому вернуть фокус и режим после него.
    capture: Option<OverlaySource<R>>,
}

impl<R, E> Default for KeyRouter<R, E> {
    fn default() -> Self {
        Self {
            pending: Vec::new(),
            exit: ExitChord::default(),
            input: BTreeMap::new(),
            held: BTreeSet::new(),
            latched: BTreeSet::new(),
            modal: None,
            popover: None,
            popover_keys: Vec::new(),
            switcher: false,
            sheet: None,
            capture: None,
        }
    }
}

/// Клавиша, которую получатель обрабатывает сам, пока префикс не набран.
fn native(responder: Responder, chord: Chord) -> bool {
    let bare = chord.mods == shellio_keymap::Mods::NONE;
    match responder {
        Responder::Field | Responder::TextArea => chord.types_text(),
        Responder::TabStrip | Responder::Button => {
            bare && (chord.key == SPACE || chord.key == ENTER)
        }
        Responder::None | Responder::Body | Responder::OverlayField => false,
    }
}

/// Наложение, которое открывает действие.
pub fn overlay_of(action: &str) -> Option<OverlayKind> {
    OverlayKind::ALL
        .into_iter()
        .find(|kind| kind.keymap_name() == action)
}

fn enter_chord() -> Chord {
    Chord {
        key: ENTER,
        mods: shellio_keymap::Mods::NONE,
    }
}

/// Клавиша управления наложением, а не правка его поля.
fn overlay_key(chord: Chord) -> bool {
    OVERLAY_KEYS
        .iter()
        .filter_map(|name| Chord::parse(name).ok())
        .any(|key| key == chord)
}

/// Клавиша поповера по аккорду: `Esc`, `Tab`, `Shift-Tab`, `Enter`, `Space` и стрелки — свои
/// варианты, остальное — имя аккорда.
pub fn popover_key(chord: Chord) -> PopoverKey {
    let bare = chord.mods == shellio_keymap::Mods::NONE;
    let shift = chord.mods
        == shellio_keymap::Mods {
            shift: true,
            ..shellio_keymap::Mods::NONE
        };
    let named = |name: &str| Chord::parse(name).is_ok_and(|key| key.key == chord.key);
    match () {
        () if bare && chord.key == ESCAPE => PopoverKey::Escape,
        () if bare && named("Tab") => PopoverKey::Tab,
        () if shift && named("Tab") => PopoverKey::BackTab,
        () if bare && chord.key == ENTER => PopoverKey::Enter,
        () if bare && chord.key == SPACE => PopoverKey::Space,
        () if bare && named("Down") => PopoverKey::Down,
        () if bare && named("Up") => PopoverKey::Up,
        () => PopoverKey::Other(chord.to_string()),
    }
}

/// Клавиша sheet по аккорду: `Esc`, `Tab`, `Shift-Tab`, `Enter`, `Cmd-Enter` и `Space` — свои
/// варианты, остальное — имя аккорда.
pub fn sheet_key(chord: Chord) -> SheetKey {
    let cmd = chord.mods
        == shellio_keymap::Mods {
            cmd: true,
            ..shellio_keymap::Mods::NONE
        };
    match popover_key(chord) {
        PopoverKey::Escape => SheetKey::Escape,
        PopoverKey::Tab => SheetKey::Tab,
        PopoverKey::BackTab => SheetKey::BackTab,
        PopoverKey::Enter => SheetKey::Enter,
        PopoverKey::Space => SheetKey::Space,
        PopoverKey::Down | PopoverKey::Up => SheetKey::Other(chord.to_string()),
        PopoverKey::Other(_) if cmd && chord.key == ENTER => SheetKey::CmdEnter,
        PopoverKey::Other(name) => SheetKey::Other(name),
    }
}

/// Что держит фокус внутри sheet по ответчику окна. Кнопка подвала — нажимаемый контрол: её
/// нажатие исполняет действие той же целью, что щелчок, а недоступная кнопка фокус не берёт.
/// В многострочном поле `Enter` переводит строку.
fn sheet_focus(responder: Responder) -> SheetFocus {
    match responder {
        Responder::Field | Responder::OverlayField => SheetFocus::Field { multiline: false },
        Responder::TextArea => SheetFocus::Field { multiline: true },
        Responder::Button => SheetFocus::Control,
        Responder::None | Responder::Body | Responder::TabStrip => SheetFocus::Plate,
    }
}

/// Что держит фокус внутри поповера по ответчику окна.
fn popover_focus(responder: Responder) -> PopoverFocus {
    match responder {
        Responder::Field | Responder::OverlayField | Responder::TextArea => PopoverFocus::Field,
        Responder::Button => PopoverFocus::Control,
        Responder::None | Responder::Body | Responder::TabStrip => PopoverFocus::Plate,
    }
}

/// Действует ли привязка у этой панели: режим `Input` есть только у панели с получателем ввода.
fn applies<R>(action: &str, focus: &Focus<R>) -> bool {
    match action {
        MODE_INPUT | MODE_TOGGLE => focus.panel.as_ref().is_some_and(|panel| panel.input),
        _ => true,
    }
}

impl<R: Ord + Clone, E> KeyRouter<R, E> {
    /// Набранное начало последовательности: его показывает строка статуса.
    pub fn pending(&self) -> &[Chord] {
        &self.pending
    }

    /// Режим панели. Панель, о которой маршрутизатор не знает, в `Navigation`.
    pub fn mode(&self, receiver: &R) -> Mode {
        if self.input.contains_key(receiver) {
            Mode::Input
        } else {
            Mode::Navigation
        }
    }

    /// Получатели в режиме `Input`: по ним окно красит плитку с фокусом и линию под вкладкой.
    pub fn inputs(&self) -> impl Iterator<Item = &R> {
        self.input.keys()
    }

    /// Режим панели задаёт окно: первым ответчиком стало поле или перестало им быть.
    pub fn set_mode(&mut self, receiver: R, mode: Mode) {
        match mode {
            Mode::Input => {
                self.input.insert(receiver, ());
            }
            Mode::Navigation => {
                self.input.remove(&receiver);
            }
        }
    }

    /// Режим вслед за полем: `typing` — получатель, чьё поле держит ввод, `None` — ввода в полях
    /// нет. Записанные режимы приводятся к этому факту. Совпадение ничего не меняет, поэтому
    /// смена первого ответчика, которую вызвало само действие `mode.*` или повтор пары, ожидание
    /// второго аккорда не снимает; расхождение — чужая смена ответчика, она ожидание снимает.
    /// `true` — режимы изменились.
    pub fn follow_field(&mut self, typing: Option<&R>) -> bool {
        self.follow_field_in(typing, |_| true)
    }

    /// [`Self::follow_field`] для показанных получателей: `shown` — получатель стоит в показанной
    /// рабочей области. Режим панели другой области факт окна не опровергает: он хранится до её
    /// возвращения (ADR-0010, «Уточнено в P1.7 (планирование)», «Режим при смене воркспейса»).
    pub fn follow_field_in(&mut self, typing: Option<&R>, shown: impl Fn(&R) -> bool) -> bool {
        // Поле наложения или sheet держит ввод вместо поля источника: режим источника ждёт
        // закрытия, а закрытие sheet само возвращает ввод прежнему ответчику. Поповер режим не
        // держит: ввод уходит к нему и возвращается полю обычной сменой ответчика.
        if self.modal.is_some() || self.sheet.is_some() || self.capture.is_some() {
            return false;
        }
        let mut visible = self.input.keys().filter(|receiver| shown(receiver));
        let agrees = match typing {
            Some(receiver) => visible.next() == Some(receiver) && visible.next().is_none(),
            None => visible.next().is_none(),
        };
        if agrees {
            return false;
        }
        self.input.retain(|receiver, ()| !shown(receiver));
        if let Some(receiver) = typing {
            self.input.insert(receiver.clone(), ());
        }
        self.cancel(Cancel::Responder);
        true
    }

    /// Режим панели после действия `mode.*`, которое пришло не клавишей: меню, кнопка или CLI.
    /// Клавиша режим меняет в самом решении, и её действие целевой режим не считает заново.
    /// `None` — действие у панели не действует: `input` — есть ли у неё получатель ввода.
    pub fn target_mode(&self, receiver: &R, input: bool, action: &str) -> Option<Mode> {
        match action {
            MODE_NAVIGATION => Some(Mode::Navigation),
            MODE_INPUT => input.then_some(Mode::Input),
            MODE_TOGGLE => input.then(|| match self.mode(receiver) {
                Mode::Navigation => Mode::Input,
                Mode::Input => Mode::Navigation,
            }),
            _ => None,
        }
    }

    /// Получатель, которому второй аккорд выхода вернёт пару.
    pub fn exit_armed(&self) -> Option<&R> {
        self.exit.receiver()
    }

    /// Открытое модальное наложение.
    pub fn modal(&self) -> Option<&Modal<R>> {
        self.modal.as_ref()
    }

    /// Источник наложения по тому, кто держит ввод в момент открытия.
    pub fn source_of(&self, focus: &Focus<R>) -> OverlaySource<R> {
        let receiver = focus.panel.as_ref().map(|panel| panel.receiver.clone());
        let field = focus.responder == Responder::Field && receiver.is_some();
        OverlaySource {
            mode: receiver
                .as_ref()
                .map_or(Mode::Navigation, |receiver| self.mode(receiver)),
            field,
            in_filter: field && focus.in_filter,
            receiver,
        }
    }

    /// Открыть наложение. Открытие снимает ожидание аккорда выхода, префикс и поповер. Открытое
    /// того же вида не меняется, другое вид заменяет: его источник остаётся источником нового.
    /// `true` — наложение открыто этим вызовом.
    pub fn open(&mut self, kind: OverlayKind, focus: &Focus<R>) -> bool {
        if self.modal.as_ref().is_some_and(|modal| modal.kind == kind) {
            return false;
        }
        self.popover = None;
        let source = match self.modal.take() {
            Some(previous) => previous.source,
            None => self.source_of(focus),
        };
        self.cancel(Cancel::Overlay);
        self.modal = Some(Modal {
            kind,
            source,
            typed: false,
        });
        true
    }

    /// Закрыть открытое наложение: источнику возвращается режим. Первого ответчика возвращает
    /// окно по [`OverlaySource`]. `None` — наложения не было.
    pub fn close(&mut self) -> Option<Modal<R>> {
        let modal = self.modal.take()?;
        if let Some(receiver) = &modal.source.receiver {
            self.set_mode(receiver.clone(), modal.source.mode);
        }
        Some(modal)
    }

    /// Открытый поповер.
    pub fn popover(&self) -> Option<&PopoverLayer> {
        self.popover.as_ref()
    }

    /// Открыть поповер с `rows` строками без курсора; открытый заменяется. Открытие снимает
    /// ожидание аккорда выхода и префикс.
    pub fn open_popover(&mut self, rows: usize) {
        self.cancel(Cancel::Overlay);
        self.popover = Some(PopoverLayer {
            rows,
            cursor: None,
            list: false,
        });
        self.popover_keys.clear();
        self.switcher = false;
    }

    /// Открыть поповер со списком и полем запроса: `rows` строк списка, курсор `cursor`;
    /// открытый заменяется.
    pub fn open_list_popover(&mut self, rows: usize, cursor: Option<usize>) {
        self.cancel(Cancel::Overlay);
        self.popover = Some(PopoverLayer {
            rows,
            cursor,
            list: true,
        });
        self.popover_keys.clear();
        self.switcher = false;
    }

    /// Открыть переключатель «Проект и рабочая область»: курсор и колонки держит его модель,
    /// слой только разбирает клавиши. Открытый поповер заменяется.
    pub fn open_switcher(&mut self) {
        self.cancel(Cancel::Overlay);
        self.popover = Some(PopoverLayer {
            rows: 0,
            cursor: None,
            list: false,
        });
        self.popover_keys.clear();
        self.switcher = true;
    }

    /// Открытый поповер — переключатель.
    pub fn switcher_open(&self) -> bool {
        self.switcher && self.popover.is_some()
    }

    /// Новый состав и курсор открытого поповера, когда курсор держит его владелец.
    pub fn set_popover_list(&mut self, rows: usize, cursor: Option<usize>) {
        if let Some(layer) = self.popover.as_mut() {
            layer.rows = rows;
            layer.cursor = cursor.filter(|at| *at < rows);
        }
    }

    /// Свои клавиши открытого поповера: клавиша из списка приходит его номером
    /// ([`PopoverIntent::Key`]).
    pub fn set_popover_keys(&mut self, keys: Vec<String>) {
        if self.popover.is_some() {
            self.popover_keys = keys;
        }
    }

    /// Новый состав открытого поповера: курсор за его краем снимается.
    pub fn set_popover_rows(&mut self, rows: usize) {
        if let Some(layer) = self.popover.as_mut() {
            layer.rows = rows;
            layer.cursor = layer.cursor.filter(|at| *at < rows);
        }
    }

    /// Закрыть поповер. `None` — его не было.
    pub fn close_popover(&mut self) -> Option<PopoverLayer> {
        self.popover.take()
    }

    /// Открытый sheet.
    pub fn sheet(&self) -> Option<&SheetLayer> {
        self.sheet.as_ref()
    }

    /// Открыть sheet с действиями `actions`; открытый заменяется. Открытие снимает ожидание
    /// аккорда выхода, префикс и поповер; модальное наложение закрывает окно до открытия.
    pub fn open_sheet(&mut self, actions: Vec<SheetAction>) {
        self.cancel(Cancel::Overlay);
        self.popover = None;
        self.capture = None;
        self.sheet = Some(SheetLayer { actions });
    }

    /// Новые действия открытого sheet: доступность и состав кнопок.
    pub fn set_sheet_actions(&mut self, actions: Vec<SheetAction>) {
        if let Some(layer) = self.sheet.as_mut() {
            layer.actions = actions;
        }
    }

    /// Закрыть sheet. `None` — его не было. Захват над ним снимается тоже.
    pub fn close_sheet(&mut self) -> Option<SheetLayer> {
        self.capture = None;
        self.sheet.take()
    }

    /// Открытый захват: источник, которому вернутся фокус и режим.
    pub fn capture(&self) -> Option<&OverlaySource<R>> {
        self.capture.as_ref()
    }

    /// Открыть захват над открытым sheet записи. Открытие снимает ожидание аккорда выхода,
    /// префикс и поповер. Открытый захват не меняется. `false` — sheet нет или захват уже открыт.
    pub fn open_capture(&mut self, focus: &Focus<R>) -> bool {
        let source = self.source_of(focus);
        self.open_capture_from(source)
    }

    /// Открыть захват с источником `source`, снятым раньше: sheet записи, открытый заново после
    /// sheet конфликта, возвращает ввод панели, начавшей запись, а не sheet.
    pub fn open_capture_from(&mut self, source: OverlaySource<R>) -> bool {
        if self.sheet.is_none() || self.capture.is_some() {
            return false;
        }
        self.cancel(Cancel::Overlay);
        self.popover = None;
        self.capture = Some(source);
        true
    }

    /// Снять захват: источнику возвращается режим, первого ответчика возвращает окно по
    /// [`OverlaySource`]. Sheet под ним закрывает владелец. `None` — захвата не было.
    pub fn close_capture(&mut self) -> Option<OverlaySource<R>> {
        let source = self.capture.take()?;
        if let Some(receiver) = &source.receiver {
            self.set_mode(receiver.clone(), source.mode);
        }
        Some(source)
    }

    /// Клавиша при открытом захвате: автоповтор поглощается, `Esc` снимает захват и sheet под
    /// ним, остальное идёт сеансу записи.
    fn decide_capture(&mut self, chord: Chord, repeat: bool) -> Option<Decision<R, E>> {
        self.capture.as_ref()?;
        Some(match RecordKey::of(chord, repeat, false) {
            RecordKey::Ignore => Decision::Swallow,
            RecordKey::Cancel => {
                self.sheet = None;
                let source = self.close_capture()?;
                Decision::Capture(Capture::Close(source))
            }
            key @ (RecordKey::Add(_)
            | RecordKey::AddEnter
            | RecordKey::Backspace
            | RecordKey::Save) => Decision::Capture(Capture::Key(key)),
        })
    }

    /// Клавиша открытого sheet: `Cmd-q`, `Cmd-w` и `Cmd-<n>` действуют, другие аккорды таблицы
    /// поглощаются (из поля их поймал бы эквивалент пункта главного меню), остальное разбирает
    /// [`sheet_key_intent`]. Автоповтор ведёт только фокус и поле.
    fn decide_sheet(
        &mut self,
        keymap: &Keymap,
        focus: &Focus<R>,
        chord: Chord,
        repeat: bool,
    ) -> Option<Decision<R, E>> {
        let layer = self.sheet.as_ref()?;
        if chord.mods.cmd
            && let Lookup::Exact(binding) = keymap.lookup(&[Context::Global], &[chord])
        {
            if repeat || !THROUGH_SHEET.contains(&binding.action.as_str()) {
                return Some(Decision::Swallow);
            }
            return Some(Decision::Run(Action {
                name: binding.action.clone(),
                args: binding.args.clone(),
            }));
        }
        let intent = sheet_key_intent(
            &layer.actions,
            sheet_focus(focus.responder),
            &sheet_key(chord),
        );
        Some(match intent {
            SheetIntent::Field => Decision::Pass,
            SheetIntent::FocusNext | SheetIntent::FocusPrevious => Decision::Sheet(intent),
            _ if repeat => Decision::Swallow,
            SheetIntent::Cancel => {
                self.sheet = None;
                Decision::Sheet(intent)
            }
            SheetIntent::Run(_) | SheetIntent::Press | SheetIntent::Swallow => {
                Decision::Sheet(intent)
            }
        })
    }

    /// Клавиша открытого поповера без модального наложения. `None` — клавиша идёт таблице:
    /// аккорд с `Cmd` поповер не забирает.
    fn decide_popover(
        &mut self,
        focus: &Focus<R>,
        chord: Chord,
        repeat: bool,
    ) -> Option<Decision<R, E>> {
        let layer = self.popover.as_mut()?;
        if self.switcher {
            let intent = switcher_key_intent(popover_focus(focus.responder), &popover_key(chord));
            return Some(match intent {
                SwitcherIntent::Pass => return None,
                SwitcherIntent::Field => Decision::Pass,
                // Автоповтор ведёт курсор и фокус и только их.
                SwitcherIntent::Step(_)
                | SwitcherIntent::FocusNext
                | SwitcherIntent::FocusPrevious => Decision::Switcher(intent),
                _ if repeat => Decision::Swallow,
                SwitcherIntent::Cancel => {
                    self.popover = None;
                    Decision::Switcher(intent)
                }
                SwitcherIntent::Press
                | SwitcherIntent::Open
                | SwitcherIntent::Column(_)
                | SwitcherIntent::Swallow => Decision::Switcher(intent),
            });
        }
        let intent = if layer.list {
            popover_list_key_intent(
                layer.rows,
                layer.cursor,
                popover_focus(focus.responder),
                &popover_key(chord),
            )
        } else {
            popover_key_intent(
                layer.rows,
                layer.cursor,
                popover_focus(focus.responder),
                &self.popover_keys,
                &popover_key(chord),
            )
        };
        Some(match intent {
            PopoverIntent::Pass => return None,
            PopoverIntent::Field => Decision::Pass,
            // Автоповтор ведёт курсор и только его.
            PopoverIntent::Cursor(at) => {
                layer.cursor = Some(at);
                Decision::Popover(intent)
            }
            _ if repeat => Decision::Swallow,
            PopoverIntent::Cancel => {
                self.popover = None;
                Decision::Popover(intent)
            }
            PopoverIntent::FocusNext
            | PopoverIntent::FocusPrevious
            | PopoverIntent::Press
            | PopoverIntent::Activate(_)
            | PopoverIntent::Key(_)
            | PopoverIntent::Swallow => Decision::Popover(intent),
        })
    }

    /// В поле наложения появился текст или поле опустело.
    pub fn set_typed(&mut self, typed: bool) {
        if let Some(modal) = self.modal.as_mut() {
            modal.typed = typed;
        }
    }

    /// Клавиша при открытом наложении: `Cmd-q` и `Cmd-w` действуют, `Esc` и повторный аккорд
    /// открытия при пустом поле закрывают, клавиши управления получает наложение, текст — его
    /// поле. Под наложение не проходит ничего.
    fn decide_modal(
        &mut self,
        keymap: &Keymap,
        focus: &Focus<R>,
        chord: Chord,
        repeat: bool,
    ) -> Decision<R, E> {
        let Some(modal) = self.modal.as_ref() else {
            return Decision::Pass;
        };
        let kind = modal.kind;
        // Автоповтор при наложении: перемещение по выдаче и текст поля повторяются, аккорд
        // открытия, `Esc`, `Enter` и буквы меток — нет. Аккорд открытия из контекста панели
        // (`:`, второй `Space`) в глобальном поиске не найти: его держит `latched`.
        if repeat {
            let field_text = focus.responder == Responder::OverlayField
                && !self.latched.contains(&chord.key)
                && !overlay_key(chord)
                && matches!(keymap.lookup(&[Context::Global], &[chord]), Lookup::None)
                && !(chord.key == ESCAPE && chord.mods == shellio_keymap::Mods::NONE);
            if field_text {
                return Decision::Pass;
            }
            if overlay_key(chord) && chord != enter_chord() {
                return Decision::Overlay { kind, chord };
            }
            return Decision::Swallow;
        }
        if let Lookup::Exact(binding) = keymap.lookup(&[Context::Global], &[chord]) {
            if THROUGH_OVERLAY.contains(&binding.action.as_str()) {
                return Decision::Run(Action {
                    name: binding.action.clone(),
                    args: binding.args.clone(),
                });
            }
            // Повторный аккорд открытия закрывает пустое наложение; при тексте его получает
            // наложение, а не поле.
            if overlay_of(&binding.action) == Some(kind) {
                if modal.typed {
                    return Decision::Overlay { kind, chord };
                }
                return self.close().map_or(Decision::Swallow, Decision::Close);
            }
            // Глобальный аккорд под наложение не проходит: из поля наложения его поймал бы
            // эквивалент пункта главного меню.
            return Decision::Swallow;
        }
        if chord.key == ESCAPE && chord.mods == shellio_keymap::Mods::NONE {
            return self.close().map_or(Decision::Swallow, Decision::Close);
        }
        if focus.responder == Responder::OverlayField && !overlay_key(chord) {
            return Decision::Pass;
        }
        Decision::Overlay { kind, chord }
    }

    /// Режим, по которому разбирается событие: поле с вводом — всегда `Input`.
    fn effective(&self, focus: &Focus<R>) -> Mode {
        if matches!(focus.responder, Responder::Field | Responder::TextArea) {
            return Mode::Input;
        }
        focus
            .panel
            .as_ref()
            .map_or(Mode::Navigation, |panel| self.mode(&panel.receiver))
    }

    /// Нажатие клавиши, не модификатора. `event` — исходное событие: его хранит автомат аккорда
    /// выхода до второго аккорда.
    pub fn key_down(
        &mut self,
        keymap: &Keymap,
        focus: &Focus<R>,
        chord: Chord,
        repeat: bool,
        event: E,
    ) -> Decision<R, E> {
        let modal_before = self.modal.is_some() || self.sheet.is_some() || self.capture.is_some();
        let decision = self.decide(keymap, focus, chord, repeat, event);
        // Клавиша, которая закрыла поповер или исполнила его строку, автоповтором под него не идёт.
        let popover_done = matches!(
            decision,
            Decision::Popover(
                PopoverIntent::Cancel
                    | PopoverIntent::Press
                    | PopoverIntent::Activate(_)
                    | PopoverIntent::Key(_)
            ) | Decision::Switcher(
                SwitcherIntent::Cancel | SwitcherIntent::Press | SwitcherIntent::Open
            )
        );
        if !repeat
            && !matches!(decision, Decision::Pass)
            && (modal_before || self.modal.is_some() || self.sheet.is_some() || popover_done)
        {
            self.latched.insert(chord.key);
        }
        match decision {
            // Новое нажатие ушло получателю: его отпускание принадлежит ему же. Автоповтор
            // клавиши, чьё первое нажатие поглощено, отпускание получателю не возвращает.
            Decision::Pass => {
                if !repeat {
                    self.held.remove(&chord.key);
                }
            }
            Decision::Swallow
            | Decision::Run(_)
            | Decision::Replay { .. }
            | Decision::Overlay { .. }
            | Decision::Close(_)
            | Decision::Popover(_)
            | Decision::Sheet(_)
            | Decision::Switcher(_)
            | Decision::Capture(_) => {
                self.held.insert(chord.key);
            }
        }
        decision
    }

    fn decide(
        &mut self,
        keymap: &Keymap,
        focus: &Focus<R>,
        chord: Chord,
        repeat: bool,
        event: E,
    ) -> Decision<R, E> {
        if focus.composing {
            return Decision::Pass;
        }
        // Захват стоит над sheet: `Cmd-q`, `Cmd-w` и клавиши кнопок sheet он забирает себе.
        if let Some(decision) = self.decide_capture(chord, repeat) {
            return decision;
        }
        if self.modal.is_some() {
            return self.decide_modal(keymap, focus, chord, repeat);
        }
        // Автоповтор клавиши, которая закрыла наложение или выполнила его строку, под ним
        // ничего не делает.
        if let Some(decision) = self.decide_sheet(keymap, focus, chord, repeat) {
            return decision;
        }
        if repeat && self.latched.contains(&chord.key) {
            return Decision::Swallow;
        }
        if let Some(decision) = self.decide_popover(focus, chord, repeat) {
            return decision;
        }
        match self.exit.key_down(chord, repeat) {
            KeyDown::Swallow => return Decision::Swallow,
            KeyDown::Replay { receiver, event } => {
                self.pending.clear();
                self.set_mode(receiver.clone(), Mode::Input);
                return Decision::Replay { receiver, event };
            }
            KeyDown::Pass => {}
        }
        if self.pending.is_empty() && native(focus.responder, chord) {
            return Decision::Pass;
        }

        let mode = self.effective(focus);
        let contexts = match focus.responder {
            Responder::None => vec![Context::Global],
            Responder::Body
            | Responder::Field
            | Responder::TabStrip
            | Responder::Button
            | Responder::OverlayField
            | Responder::TextArea => {
                let plugin = focus.panel.as_ref().map(|panel| panel.plugin.as_str());
                Keymap::contexts(mode, plugin)
            }
        };
        let mut typed = self.pending.clone();
        typed.push(chord);

        let mut found = None;
        let mut prefix = false;
        for context in &contexts {
            match keymap.lookup(std::slice::from_ref(context), &typed) {
                Lookup::Exact(binding) if applies(&binding.action, focus) => {
                    found = Some(binding);
                    break;
                }
                // Привязка, которая у этой панели не действует, клавишу не занимает.
                Lookup::Exact(_) | Lookup::None => {}
                Lookup::Prefix => {
                    prefix = true;
                    break;
                }
            }
        }

        if let Some(binding) = found {
            self.pending.clear();
            let single = binding.sequence.chords().len() == 1;
            let exit = binding.context == Context::Input && single;
            return self.run(
                &binding.action,
                binding.args.clone(),
                focus,
                exit,
                chord,
                repeat,
                event,
            );
        }
        if prefix {
            self.pending = typed;
            return Decision::Swallow;
        }
        if !self.pending.is_empty() {
            self.pending.clear();
            return Decision::Swallow;
        }
        // Буква без привязки в `Navigation` никому не печатается: тело панели её не получает.
        let stray = mode == Mode::Navigation
            && focus.responder == Responder::Body
            && focus.panel.is_some()
            && chord.types_text();
        if stray {
            Decision::Swallow
        } else {
            Decision::Pass
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run(
        &mut self,
        action: &str,
        args: Option<Value>,
        focus: &Focus<R>,
        exit: bool,
        chord: Chord,
        repeat: bool,
        event: E,
    ) -> Decision<R, E> {
        if let Some(panel) = &focus.panel {
            match action {
                MODE_NAVIGATION => {
                    // Аккорд выхода: автоповтор автомат не взводит и режим не меняет.
                    if exit && !self.exit.arm(panel.receiver.clone(), event, chord, repeat) {
                        return Decision::Swallow;
                    }
                    self.set_mode(panel.receiver.clone(), Mode::Navigation);
                }
                MODE_INPUT => self.set_mode(panel.receiver.clone(), Mode::Input),
                MODE_TOGGLE => {
                    let next = match self.effective(focus) {
                        Mode::Navigation => Mode::Input,
                        Mode::Input => Mode::Navigation,
                    };
                    self.set_mode(panel.receiver.clone(), next);
                }
                _ => {}
            }
        }
        if let Some(kind) = overlay_of(action) {
            self.open(kind, focus);
        }
        Decision::Run(Action {
            name: action.to_owned(),
            args,
        })
    }

    /// Отпускание клавиши действий не исполняет. `Swallow` — отпускание клавиши, чьё нажатие
    /// получателю не ушло: он не получает отпускание без нажатия. Пару аккорда выхода получателю
    /// доставляет повтор.
    pub fn key_up(&mut self, key: KeyCode) -> Decision<R, E> {
        let held = self.held.remove(&key);
        self.latched.remove(&key);
        if self.exit.key_up(key) || held {
            Decision::Swallow
        } else {
            Decision::Pass
        }
    }

    /// Смена модификаторов: не клавиша, ожидание и префикс остаются.
    pub fn flags_changed(&self) -> Decision<R, E> {
        self.exit.flags_changed();
        Decision::Pass
    }

    /// Событие окна, которое снимает ожидание второго аккорда. Прокрутка набранный префикс не
    /// трогает, остальное сбрасывает и его: контексты под ним могли смениться. `true` — ожидание
    /// было и снято.
    pub fn cancel(&mut self, cause: Cancel) -> bool {
        match cause {
            Cancel::ScrollWheel => {}
            Cancel::Responder | Cancel::Focus | Cancel::MouseDown | Cancel::Overlay => {
                self.pending.clear()
            }
            // Отпускание клавиши, удержанной при уходе приложения, может не прийти.
            Cancel::Resigned => {
                self.pending.clear();
                self.held.clear();
                self.latched.clear();
            }
        }
        self.exit.cancel(cause)
    }

    /// Остаются только получатели, для которых `alive` истинно: остальные закрыты.
    pub fn retain(&mut self, alive: impl Fn(&R) -> bool) {
        self.input.retain(|receiver, ()| alive(receiver));
        self.forget_source(&alive);
        if let Some(receiver) = self.exit.receiver().cloned()
            && !alive(&receiver)
        {
            self.exit.receiver_closed(&receiver);
        }
    }

    /// Панель закрыта: её режим и её ожидание второго аккорда забыты, источником наложения она
    /// больше не считается.
    pub fn closed(&mut self, receiver: &R) {
        self.input.remove(receiver);
        self.exit.receiver_closed(receiver);
        self.forget_source(|source| source != receiver);
    }

    fn forget_source(&mut self, alive: impl Fn(&R) -> bool) {
        let sources = self
            .modal
            .as_mut()
            .map(|modal| &mut modal.source)
            .into_iter()
            .chain(self.capture.as_mut());
        for source in sources {
            if source
                .receiver
                .as_ref()
                .is_some_and(|receiver| !alive(receiver))
            {
                source.receiver = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use shellio_keymap::{KeyDefault, PanelKeys};

    use super::*;

    type Router = KeyRouter<u8, &'static str>;

    const LIST: u8 = 1;
    const FIELD: u8 = 2;
    const TERMINAL: u8 = 3;

    fn keymap() -> Keymap {
        Keymap::defaults(&[
            PanelKeys {
                plugin: "demo-list".to_owned(),
                list_keys: true,
                defaults: vec![KeyDefault {
                    sequence: "u".to_owned(),
                    action: "demo-list.back".to_owned(),
                }],
            },
            PanelKeys {
                plugin: "demo-native".to_owned(),
                list_keys: false,
                defaults: vec![KeyDefault {
                    sequence: "s".to_owned(),
                    action: "demo-native.set".to_owned(),
                }],
            },
        ])
        .unwrap()
    }

    fn chord(name: &str) -> Chord {
        Chord::parse(name).unwrap()
    }

    fn focus(responder: Responder, receiver: u8) -> Focus<u8> {
        let (plugin, input) = match receiver {
            LIST => ("demo-list", false),
            FIELD => ("demo-native", true),
            _ => ("terminal", false),
        };
        Focus {
            responder,
            composing: false,
            in_filter: false,
            panel: Some(PanelFocus {
                receiver,
                plugin: plugin.to_owned(),
                input,
            }),
        }
    }

    fn body(receiver: u8) -> Focus<u8> {
        focus(Responder::Body, receiver)
    }

    fn down(
        router: &mut Router,
        focus: &Focus<u8>,
        key: &'static str,
    ) -> Decision<u8, &'static str> {
        router.key_down(&keymap(), focus, chord(key), false, key)
    }

    fn held(
        router: &mut Router,
        focus: &Focus<u8>,
        key: &'static str,
    ) -> Decision<u8, &'static str> {
        router.key_down(&keymap(), focus, chord(key), true, key)
    }

    fn ran(name: &str) -> Decision<u8, &'static str> {
        Decision::Run(Action {
            name: name.to_owned(),
            args: None,
        })
    }

    #[test]
    fn panel_context_goes_first_then_mode_then_global() {
        let mut router = Router::default();
        // Панель со списком держит `j` у себя, панель без списка отдаёт её фокусу.
        assert_eq!(down(&mut router, &body(LIST), "j"), ran("list.down"));
        assert_eq!(down(&mut router, &body(LIST), "u"), ran("demo-list.back"));
        assert_eq!(
            down(&mut router, &body(LIST), "Enter"),
            ran("list.activate")
        );
        assert_eq!(
            down(&mut router, &body(TERMINAL), "j"),
            ran("panel.focus.down")
        );
        // Привязки `navigation` и `global` видны из-под контекста панели.
        assert_eq!(down(&mut router, &body(LIST), "L"), ran("tab.next"));
        assert_eq!(
            down(&mut router, &body(LIST), "Cmd-0"),
            ran("layout.toggle.navigator")
        );
        // В `Input` действуют только `input` и `global`, остальное уходит получателю.
        router.set_mode(FIELD, Mode::Input);
        assert_eq!(down(&mut router, &body(FIELD), "j"), Decision::Pass);
        assert_eq!(down(&mut router, &body(FIELD), "s"), Decision::Pass);
        assert_eq!(
            down(&mut router, &body(FIELD), "Cmd-j"),
            ran("layout.toggle.bottom")
        );
    }

    #[test]
    fn prefix_waits_and_a_stray_key_drops_it_without_an_action() {
        let mut router = Router::default();
        assert_eq!(
            down(&mut router, &body(TERMINAL), "Ctrl-w"),
            Decision::Swallow
        );
        assert_eq!(router.pending(), [chord("Ctrl-w")]);
        assert_eq!(
            down(&mut router, &body(TERMINAL), "l"),
            ran("panel.focus.right")
        );
        assert!(router.pending().is_empty());

        assert_eq!(
            down(&mut router, &body(TERMINAL), "Ctrl-w"),
            Decision::Swallow
        );
        assert_eq!(down(&mut router, &body(TERMINAL), "x"), Decision::Swallow);
        assert!(router.pending().is_empty());

        assert_eq!(
            down(&mut router, &body(TERMINAL), "Ctrl-w"),
            Decision::Swallow
        );
        assert_eq!(down(&mut router, &body(TERMINAL), "Esc"), Decision::Swallow);
        assert!(router.pending().is_empty());
        // Без префикса `Esc` не привязан и идёт AppKit.
        assert_eq!(down(&mut router, &body(TERMINAL), "Esc"), Decision::Pass);

        // Более длинная последовательность панели скрывает короткую ниже.
        assert_eq!(down(&mut router, &body(LIST), "g"), Decision::Swallow);
        assert_eq!(down(&mut router, &body(LIST), "g"), ran("list.top"));
    }

    #[test]
    fn a_sequence_runs_exactly_one_action_with_its_args() {
        let mut router = Router::default();
        let decisions = [
            down(&mut router, &body(TERMINAL), "Ctrl-w"),
            down(&mut router, &body(TERMINAL), "v"),
        ];
        assert_eq!(decisions[0], Decision::Swallow);
        assert_eq!(
            decisions[1],
            Decision::Run(Action {
                name: "layout.split".to_owned(),
                args: Some(json!({ "axis": "row" })),
            })
        );
        assert_eq!(
            down(&mut router, &body(TERMINAL), "2"),
            Decision::Run(Action {
                name: "tab.select".to_owned(),
                args: Some(json!({ "index": 2 })),
            })
        );
    }

    #[test]
    fn stray_letter_in_navigation_reaches_nobody() {
        let mut router = Router::default();
        assert_eq!(down(&mut router, &body(TERMINAL), "x"), Decision::Swallow);
        assert_eq!(down(&mut router, &body(TERMINAL), "Up"), Decision::Pass);
        assert_eq!(down(&mut router, &body(TERMINAL), "Tab"), Decision::Pass);
        // Без панели буква идёт AppKit: в галерее и в пустой рабочей области клавиши компонентов
        // остаются штатными.
        let window = Focus {
            responder: Responder::Body,
            composing: false,
            in_filter: false,
            panel: None,
        };
        assert_eq!(down(&mut router, &window, "x"), Decision::Pass);
        assert_eq!(down(&mut router, &window, "j"), ran("panel.focus.down"));
    }

    #[test]
    fn field_keeps_printable_keys_and_obeys_input_and_global() {
        let mut router = Router::default();
        let field = focus(Responder::Field, FIELD);
        for key in ["j", "s", "Space", "H", "/", "1", "Alt-a"] {
            assert_eq!(down(&mut router, &field, key), Decision::Pass, "{key}");
        }
        for key in [
            "Enter",
            "Esc",
            "Tab",
            "Backspace",
            "Left",
            "Cmd-c",
            "Ctrl-w",
        ] {
            assert_eq!(down(&mut router, &field, key), Decision::Pass, "{key}");
        }
        assert!(
            router.pending().is_empty(),
            "префикс `navigation` в поле не копится"
        );
        assert_eq!(
            down(&mut router, &field, "Cmd-Alt-t"),
            ran("ui.appearance.cycle")
        );
        // Поле с вводом — `Input`, даже если режим панели ещё не обновлён.
        assert_eq!(router.mode(&FIELD), Mode::Navigation);
        assert_eq!(down(&mut router, &field, "Ctrl-\\"), ran("mode.navigation"));
        assert_eq!(router.exit_armed(), Some(&FIELD));
    }

    #[test]
    fn mode_action_from_menu_or_cli_resolves_its_target_mode() {
        let mut router = Router::default();
        assert_eq!(
            router.target_mode(&FIELD, true, MODE_NAVIGATION),
            Some(Mode::Navigation)
        );
        assert_eq!(
            router.target_mode(&FIELD, true, MODE_INPUT),
            Some(Mode::Input)
        );
        assert_eq!(
            router.target_mode(&FIELD, true, MODE_TOGGLE),
            Some(Mode::Input)
        );
        router.set_mode(FIELD, Mode::Input);
        assert_eq!(
            router.target_mode(&FIELD, true, MODE_TOGGLE),
            Some(Mode::Navigation)
        );
        // Панель без получателя ввода остаётся в `Navigation`.
        assert_eq!(
            router.target_mode(&LIST, false, MODE_NAVIGATION),
            Some(Mode::Navigation)
        );
        assert_eq!(router.target_mode(&LIST, false, MODE_INPUT), None);
        assert_eq!(router.target_mode(&LIST, false, MODE_TOGGLE), None);
        assert_eq!(router.target_mode(&FIELD, true, "layout.zoom"), None);
    }

    #[test]
    fn focused_title_button_keeps_space_and_enter() {
        let mut router = Router::default();
        // У панели с вводом `Enter` на кнопке не становится `mode.input`.
        let button = focus(Responder::Button, FIELD);
        assert_eq!(down(&mut router, &button, "Space"), Decision::Pass);
        assert_eq!(down(&mut router, &button, "Enter"), Decision::Pass);
        assert!(router.pending().is_empty(), "лидер с кнопки не срабатывает");
        assert_eq!(router.mode(&FIELD), Mode::Navigation);
        // Остальные клавиши действуют как в теле панели.
        assert_eq!(down(&mut router, &button, "Ctrl-w"), Decision::Swallow);
        assert_eq!(down(&mut router, &button, "z"), ran("layout.zoom"));
        assert_eq!(down(&mut router, &button, "Shift-Enter"), Decision::Pass);
    }

    #[test]
    fn focused_tab_strip_keeps_space_and_enter_and_the_leader_works_from_the_body() {
        let mut router = Router::default();
        let strip = focus(Responder::TabStrip, LIST);
        assert_eq!(down(&mut router, &strip, "Space"), Decision::Pass);
        // `Enter` полосы — подтверждение вкладки, а не `list.activate` панели.
        assert_eq!(down(&mut router, &strip, "Enter"), Decision::Pass);
        assert!(router.pending().is_empty());
        assert_eq!(down(&mut router, &strip, "L"), ran("tab.next"));

        assert_eq!(down(&mut router, &body(LIST), "Space"), Decision::Swallow);
        assert_eq!(down(&mut router, &body(LIST), "z"), Decision::Swallow);
        assert_eq!(
            router.pending(),
            [chord("Space"), chord("z")],
            "префикс лидера из тела"
        );
        assert_eq!(
            down(&mut router, &body(LIST), "j"),
            ran("layout.toggle.bottom")
        );
        // После набранного префикса `Space` полосе не отдаётся: он завершает или сбрасывает набор.
        assert_eq!(down(&mut router, &strip, "Ctrl-w"), Decision::Swallow);
        assert_eq!(down(&mut router, &strip, "Space"), Decision::Swallow);
        assert!(router.pending().is_empty());
    }

    #[test]
    fn composition_takes_every_key() {
        let mut router = Router::default();
        router.set_mode(FIELD, Mode::Input);
        let mut composing = focus(Responder::Field, FIELD);
        composing.composing = true;
        for key in ["j", "Enter", "Esc", "Cmd-0", "Ctrl-\\", "Ctrl-w"] {
            assert_eq!(down(&mut router, &composing, key), Decision::Pass, "{key}");
        }
        assert_eq!(router.mode(&FIELD), Mode::Input);
        assert_eq!(router.exit_armed(), None);
        assert!(router.pending().is_empty());
    }

    #[test]
    fn key_up_and_modifiers_never_run_an_action() {
        let mut router = Router::default();
        for key in ["j", "Cmd-q", "Ctrl-\\", "Enter"] {
            assert_eq!(router.key_up(chord(key).key), Decision::Pass, "{key}");
        }
        assert_eq!(
            down(&mut router, &body(TERMINAL), "Ctrl-w"),
            Decision::Swallow
        );
        assert_eq!(router.key_up(chord("w").key), Decision::Swallow);
        assert_eq!(router.flags_changed(), Decision::Pass);
        assert_eq!(
            router.pending(),
            [chord("Ctrl-w")],
            "отпускание префикс не трогает"
        );
        assert_eq!(down(&mut router, &body(TERMINAL), "q"), ran("panel.close"));
    }

    #[test]
    fn key_up_follows_its_key_down() {
        let mut router = Router::default();
        let j = chord("j").key;
        let i = chord("i").key;
        let up = chord("Up").key;

        // Нажатие исполнило действие: отпускание получателю не идёт, и только один раз.
        assert_eq!(
            down(&mut router, &body(TERMINAL), "j"),
            ran("panel.focus.down")
        );
        assert_eq!(
            held(&mut router, &body(TERMINAL), "j"),
            ran("panel.focus.down")
        );
        assert_eq!(router.key_up(j), Decision::Swallow);
        assert_eq!(router.key_up(j), Decision::Pass);

        // Клавиша без привязки идёт получателю обеими половинами.
        assert_eq!(down(&mut router, &body(TERMINAL), "Up"), Decision::Pass);
        assert_eq!(router.key_up(up), Decision::Pass);

        // Клавиша вернула панель в `Input`: её автоповтор уже печатает, отпускание — нет.
        assert_eq!(down(&mut router, &body(FIELD), "i"), ran("mode.input"));
        assert_eq!(router.mode(&FIELD), Mode::Input);
        assert_eq!(held(&mut router, &body(FIELD), "i"), Decision::Pass);
        assert_eq!(router.key_up(i), Decision::Swallow);
        // Следующее нажатие той же клавиши — обычный ввод с отпусканием.
        assert_eq!(down(&mut router, &body(FIELD), "i"), Decision::Pass);
        assert_eq!(router.key_up(i), Decision::Pass);

        // Отпускание не пришло: новое пропущенное нажатие клавишу забывает.
        router.set_mode(FIELD, Mode::Navigation);
        assert_eq!(down(&mut router, &body(FIELD), "i"), ran("mode.input"));
        assert_eq!(down(&mut router, &body(FIELD), "i"), Decision::Pass);
        assert_eq!(router.key_up(i), Decision::Pass);

        // Приложение ушло с удержанной клавишей: её отпускание могло не прийти.
        assert_eq!(
            down(&mut router, &body(TERMINAL), "j"),
            ran("panel.focus.down")
        );
        router.cancel(Cancel::Resigned);
        assert_eq!(router.key_up(j), Decision::Pass);
        // Остальные события окна удержанную клавишу помнят.
        for cause in [
            Cancel::Responder,
            Cancel::Focus,
            Cancel::MouseDown,
            Cancel::ScrollWheel,
            Cancel::Overlay,
        ] {
            assert_eq!(
                down(&mut router, &body(TERMINAL), "j"),
                ran("panel.focus.down"),
                "{cause:?}"
            );
            router.cancel(cause);
            assert_eq!(router.key_up(j), Decision::Swallow, "{cause:?}");
        }
    }

    #[test]
    fn exit_chord_leaves_input_and_the_second_one_replays_the_pair() {
        let mut router = Router::default();
        router.set_mode(FIELD, Mode::Input);
        let backslash = chord("\\").key;

        assert_eq!(
            down(&mut router, &body(FIELD), "Ctrl-\\"),
            ran("mode.navigation")
        );
        assert_eq!(router.mode(&FIELD), Mode::Navigation);
        assert_eq!(router.exit_armed(), Some(&FIELD));
        assert_eq!(
            held(&mut router, &body(FIELD), "Ctrl-\\"),
            Decision::Swallow
        );
        assert_eq!(router.key_up(backslash), Decision::Swallow);
        // Модификатор между аккордами ожидание не снимает.
        assert_eq!(router.flags_changed(), Decision::Pass);

        assert_eq!(
            down(&mut router, &body(FIELD), "Ctrl-\\"),
            Decision::Replay {
                receiver: FIELD,
                event: "Ctrl-\\",
            }
        );
        assert_eq!(router.mode(&FIELD), Mode::Input);
        assert_eq!(router.exit_armed(), None);
        // Автоповтор второго аккорда ничего не взводит и режим не меняет.
        assert_eq!(
            held(&mut router, &body(FIELD), "Ctrl-\\"),
            Decision::Swallow
        );
        assert_eq!(router.mode(&FIELD), Mode::Input);
        assert_eq!(router.exit_armed(), None);
        assert_eq!(router.key_up(backslash), Decision::Swallow);
        assert_eq!(router.key_up(backslash), Decision::Pass);
    }

    #[test]
    fn another_key_or_a_window_event_cancels_the_exit_chord() {
        let mut router = Router::default();
        let cancels = [
            Cancel::Responder,
            Cancel::Focus,
            Cancel::MouseDown,
            Cancel::ScrollWheel,
            Cancel::Overlay,
            Cancel::Resigned,
        ];
        for cause in cancels {
            router.set_mode(FIELD, Mode::Input);
            assert_eq!(
                down(&mut router, &body(FIELD), "Ctrl-\\"),
                ran("mode.navigation")
            );
            assert!(router.cancel(cause), "{cause:?}");
            assert!(!router.cancel(cause), "{cause:?}: снято один раз");
            // Без ожидания аккорд — обычная привязка `navigation`: пары получателю нет.
            assert_eq!(
                down(&mut router, &body(FIELD), "Ctrl-\\"),
                ran("mode.toggle")
            );
            assert_eq!(router.mode(&FIELD), Mode::Input);
            assert_eq!(router.exit_armed(), None);
        }

        router.set_mode(FIELD, Mode::Input);
        assert_eq!(
            down(&mut router, &body(FIELD), "Ctrl-\\"),
            ran("mode.navigation")
        );
        assert_eq!(
            down(&mut router, &body(FIELD), "j"),
            ran("panel.focus.down")
        );
        assert_eq!(router.exit_armed(), None);
        assert_eq!(router.mode(&FIELD), Mode::Navigation);
    }

    #[test]
    fn window_events_drop_the_prefix_except_scrolling() {
        let mut router = Router::default();
        assert_eq!(
            down(&mut router, &body(TERMINAL), "Ctrl-w"),
            Decision::Swallow
        );
        assert!(!router.cancel(Cancel::ScrollWheel));
        assert_eq!(router.pending(), [chord("Ctrl-w")]);
        assert!(!router.cancel(Cancel::Focus));
        assert!(router.pending().is_empty());
    }

    #[test]
    fn mode_bindings_act_only_on_a_panel_with_an_input_receiver() {
        let mut router = Router::default();
        // Без получателя ввода привязка клавишу не занимает: буква глохнет, `Enter` и аккорд
        // выхода идут AppKit.
        assert_eq!(down(&mut router, &body(TERMINAL), "i"), Decision::Swallow);
        assert_eq!(down(&mut router, &body(TERMINAL), "Enter"), Decision::Pass);
        assert_eq!(
            down(&mut router, &body(TERMINAL), "Ctrl-\\"),
            Decision::Pass
        );
        assert_eq!(router.mode(&TERMINAL), Mode::Navigation);

        assert_eq!(down(&mut router, &body(FIELD), "i"), ran("mode.input"));
        assert_eq!(router.mode(&FIELD), Mode::Input);
        // Следующая клавиша судится уже по новому режиму.
        assert_eq!(down(&mut router, &body(FIELD), "i"), Decision::Pass);
        router.set_mode(FIELD, Mode::Navigation);
        assert_eq!(down(&mut router, &body(FIELD), "Enter"), ran("mode.input"));
        assert_eq!(router.mode(&FIELD), Mode::Input);
        // Режим у каждой панели свой.
        assert_eq!(router.mode(&LIST), Mode::Navigation);
        assert_eq!(down(&mut router, &body(LIST), "j"), ran("list.down"));
    }

    #[test]
    fn without_a_key_window_only_global_bindings_act() {
        let mut router = Router::default();
        let nothing = Focus {
            responder: Responder::None,
            composing: false,
            in_filter: false,
            panel: None,
        };
        assert_eq!(down(&mut router, &nothing, "Cmd-q"), ran("app.quit"));
        assert_eq!(down(&mut router, &nothing, "j"), Decision::Pass);
        assert_eq!(down(&mut router, &nothing, "Ctrl-w"), Decision::Pass);
        assert!(router.pending().is_empty());
    }

    #[test]
    fn closed_panel_takes_its_mode_and_its_exit_chord_away() {
        let mut router = Router::default();
        router.set_mode(FIELD, Mode::Input);
        router.set_mode(LIST, Mode::Input);
        assert_eq!(
            down(&mut router, &body(FIELD), "Ctrl-\\"),
            ran("mode.navigation")
        );
        router.closed(&LIST);
        assert_eq!(router.exit_armed(), Some(&FIELD), "чужое ожидание остаётся");
        assert_eq!(router.mode(&LIST), Mode::Navigation);
        router.set_mode(FIELD, Mode::Input);
        router.closed(&FIELD);
        assert_eq!(router.exit_armed(), None);
        assert_eq!(router.mode(&FIELD), Mode::Navigation);
    }

    /// Правило «Режим панели»: новая и восстановленная панели начинают в `Navigation`, панель,
    /// открытая с автоматическим вводом в поле, сразу в `Input`.
    #[test]
    fn new_and_restored_panels_start_in_navigation_and_autofocus_gives_input() {
        // Новая панель: маршрутизатор о ней не знает.
        let mut router = Router::default();
        assert_eq!(router.mode(&TERMINAL), Mode::Navigation);
        assert_eq!(router.mode(&FIELD), Mode::Navigation);
        assert_eq!(
            down(&mut router, &body(TERMINAL), "h"),
            ran("panel.focus.left")
        );

        // Восстановленная панель: режимы в базу не пишутся, новый процесс начинает с пустых, даже
        // если прежний оставил её в `Input`.
        router.set_mode(FIELD, Mode::Input);
        let restored = Router::default();
        assert_eq!(restored.mode(&FIELD), Mode::Navigation);
        assert_eq!(restored.exit_armed(), None);

        // Открытие с вводом в поле: `Input` без клавиши, печатаемое идёт полю.
        let mut opened = Router::default();
        assert!(opened.follow_field(Some(&FIELD)));
        assert_eq!(opened.mode(&FIELD), Mode::Input);
        let field = focus(Responder::Field, FIELD);
        assert_eq!(down(&mut opened, &field, "h"), Decision::Pass);
    }

    #[test]
    fn only_living_receivers_keep_their_mode_and_exit_chord() {
        let mut router = Router::default();
        router.set_mode(FIELD, Mode::Input);
        router.set_mode(LIST, Mode::Input);
        down(&mut router, &body(FIELD), "Ctrl-\\");
        router.retain(|receiver| *receiver == FIELD);
        assert_eq!(router.exit_armed(), Some(&FIELD));
        assert_eq!(router.mode(&LIST), Mode::Navigation);
        router.retain(|receiver| *receiver == LIST);
        assert_eq!(router.exit_armed(), None);
    }

    #[test]
    fn mode_follows_the_field_and_only_a_foreign_change_disarms() {
        let mut router = Router::default();
        assert!(!router.follow_field(None), "ввода нет и режимов нет");
        // Поле панели получило ввод: открытие с автофокусом, `Tab` или щелчок.
        assert!(router.follow_field(Some(&FIELD)));
        assert_eq!(router.mode(&FIELD), Mode::Input);
        assert!(
            !router.follow_field(Some(&FIELD)),
            "повтор ничего не меняет"
        );

        // Аккорд выхода сам увёл ввод из поля: режим уже `Navigation`, ожидание остаётся.
        let field = focus(Responder::Field, FIELD);
        assert_eq!(down(&mut router, &field, "Ctrl-\\"), ran("mode.navigation"));
        assert!(!router.follow_field(None));
        assert_eq!(router.exit_armed(), Some(&FIELD));

        // Ввод ушёл в чужое поле: режимы переставлены, ожидание снято.
        assert!(router.follow_field(Some(&LIST)));
        assert_eq!(router.exit_armed(), None);
        assert_eq!(router.mode(&FIELD), Mode::Navigation);
        assert_eq!(router.mode(&LIST), Mode::Input);
        assert_eq!(
            router.inputs().collect::<Vec<_>>(),
            [&LIST],
            "тон режима «ВВОД» получает одна панель"
        );

        // Повтор пары вернул `Input` получателю: поле с вводом ожидание уже не трогает.
        let mut router = Router::default();
        router.follow_field(Some(&FIELD));
        down(&mut router, &field, "Ctrl-\\");
        assert!(matches!(
            down(&mut router, &body(FIELD), "Ctrl-\\"),
            Decision::Replay {
                receiver: FIELD,
                ..
            }
        ));
        assert!(!router.follow_field(Some(&FIELD)));
        assert_eq!(router.mode(&FIELD), Mode::Input);
    }

    #[test]
    fn mode_of_a_panel_outside_the_shown_workbench_waits_for_its_return() {
        let mut router = Router::default();
        // Поле панели первой области держит ввод.
        let first = |receiver: &u8| *receiver != TERMINAL;
        assert!(router.follow_field_in(Some(&FIELD), first));
        assert_eq!(router.mode(&FIELD), Mode::Input);

        // Другой воркспейс: показана область терминала, поле первой ушло из окна.
        let second = |receiver: &u8| *receiver == TERMINAL;
        assert!(
            !router.follow_field_in(None, second),
            "факт показанной области не расходится"
        );
        assert_eq!(router.mode(&FIELD), Mode::Input, "режим хранится на панель");

        // Во второй области своё поле получило ввод: режим первой не трогается.
        assert!(router.follow_field_in(Some(&TERMINAL), second));
        assert_eq!(router.mode(&TERMINAL), Mode::Input);
        assert_eq!(router.mode(&FIELD), Mode::Input);

        // Возврат: поле первой снова держит ввод, терминал другой области хранит свой режим.
        assert!(!router.follow_field_in(Some(&FIELD), first));
        assert_eq!(router.mode(&FIELD), Mode::Input);
        assert_eq!(router.mode(&TERMINAL), Mode::Input);

        // В показанной области правило «режим вслед за полем» прежнее.
        assert!(router.follow_field_in(Some(&LIST), first));
        assert_eq!(router.mode(&FIELD), Mode::Navigation);
        assert_eq!(router.mode(&LIST), Mode::Input);
        assert!(router.follow_field_in(None, first));
        assert_eq!(router.mode(&LIST), Mode::Navigation);
        assert_eq!(router.inputs().collect::<Vec<_>>(), [&TERMINAL]);
    }

    #[test]
    fn cmd_digits_reach_the_workspace_through_input_and_fields() {
        let mut router = Router::default();
        let index = |n: u8| {
            Decision::Run(Action {
                name: "workspace.focus.index".to_owned(),
                args: Some(json!({ "index": n })),
            })
        };
        assert_eq!(down(&mut router, &body(LIST), "Cmd-2"), index(2));
        router.set_mode(FIELD, Mode::Input);
        assert_eq!(down(&mut router, &body(FIELD), "Cmd-1"), index(1));
        let field = focus(Responder::Field, FIELD);
        assert_eq!(down(&mut router, &field, "Cmd-9"), index(9));
        assert_eq!(
            router.mode(&FIELD),
            Mode::Input,
            "клавиша воркспейса режим не меняет"
        );
        // Аккорд воркспейса после начала последовательности её обрывает и ничего не делает.
        assert_eq!(down(&mut router, &body(LIST), "Ctrl-w"), Decision::Swallow);
        assert_eq!(down(&mut router, &body(LIST), "Cmd-3"), Decision::Swallow);
        assert!(router.pending().is_empty());
    }

    /// Таблица с привязками наложений из `keymap.toml`.
    fn overlay_keymap() -> Keymap {
        let file = r#"
[global]
"Cmd-k" = "palette.open"
[navigation]
"<leader> <leader>" = "palette.open"
"f" = "hints.open"
":" = "cmdline.open"
"#;
        let any = |_: &Context, _: &str, _: Option<&Value>| Ok(());
        let base = keymap();
        let panels = [
            PanelKeys {
                plugin: "demo-list".to_owned(),
                list_keys: true,
                defaults: Vec::new(),
            },
            PanelKeys {
                plugin: "demo-native".to_owned(),
                list_keys: false,
                defaults: Vec::new(),
            },
        ];
        let table = base.apply(Some(file), &panels, &any).unwrap();
        assert!(table.diagnostics().is_empty(), "{:?}", table.diagnostics());
        table
    }

    fn press(
        router: &mut Router,
        table: &Keymap,
        focus: &Focus<u8>,
        key: &'static str,
    ) -> Decision<u8, &'static str> {
        router.key_down(table, focus, chord(key), false, key)
    }

    fn opened(kind: OverlayKind) -> Decision<u8, &'static str> {
        ran(kind.keymap_name())
    }

    #[test]
    fn opening_chord_opens_the_modal_layer_inside_the_decision() {
        let table = overlay_keymap();
        let mut router = Router::default();
        assert_eq!(
            press(&mut router, &table, &body(LIST), "f"),
            opened(OverlayKind::Hints)
        );
        assert_eq!(
            router.modal().map(|modal| modal.kind),
            Some(OverlayKind::Hints)
        );
        // Следующая быстрая клавиша уже идёт наложению, а не списку под ним.
        assert_eq!(
            press(&mut router, &table, &body(LIST), "a"),
            Decision::Overlay {
                kind: OverlayKind::Hints,
                chord: chord("a"),
            }
        );
        // `Space Space` открывает палитру из `Navigation`; закрытие возвращает источник.
        assert!(matches!(
            press(&mut router, &table, &body(LIST), "Esc"),
            Decision::Close(_)
        ));
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Space"),
            Decision::Swallow
        );
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Space"),
            opened(OverlayKind::Palette)
        );
        assert!(router.pending().is_empty());
    }

    #[test]
    fn keys_under_an_open_overlay_never_reach_the_layer_below() {
        let table = overlay_keymap();
        let mut router = Router::default();
        press(&mut router, &table, &body(TERMINAL), "Cmd-k");
        for key in ["j", "Ctrl-w", "l", "i", "Enter", "Ctrl-\\", "Space"] {
            assert!(
                matches!(
                    press(&mut router, &table, &body(TERMINAL), key),
                    Decision::Overlay { .. }
                ),
                "{key}"
            );
        }
        // Глобальные аккорды зон и оформления поглощаются, наложение их не получает.
        for key in ["Cmd-0", "Cmd-j", "Cmd-Alt-0", "Cmd-Alt-t"] {
            assert_eq!(
                press(&mut router, &table, &body(TERMINAL), key),
                Decision::Swallow,
                "{key}"
            );
        }
        assert!(
            router.pending().is_empty(),
            "префикс под палитрой не копится"
        );
        assert_eq!(router.exit_armed(), None);
        assert_eq!(router.mode(&TERMINAL), Mode::Navigation);
        // `Cmd-q` и `Cmd-w` действуют и при открытом наложении, наложение остаётся.
        assert_eq!(
            press(&mut router, &table, &body(TERMINAL), "Cmd-q"),
            ran("app.quit")
        );
        assert_eq!(
            press(&mut router, &table, &body(TERMINAL), "Cmd-w"),
            ran("window.close")
        );
        assert_eq!(
            router.modal().map(|modal| modal.kind),
            Some(OverlayKind::Palette)
        );
    }

    #[test]
    fn overlay_field_keeps_its_text_and_gives_control_keys_to_the_overlay() {
        let table = overlay_keymap();
        let mut router = Router::default();
        press(&mut router, &table, &body(LIST), "Cmd-k");
        let field = Focus {
            responder: Responder::OverlayField,
            composing: false,
            in_filter: false,
            panel: None,
        };
        // Пробел и буквы — текст запроса: `Space Space` палитру не закрывает и не открывает.
        for key in ["Space", "Space", "j", "f", "Backspace", "Left", "Cmd-a"] {
            assert_eq!(
                press(&mut router, &table, &field, key),
                Decision::Pass,
                "{key}"
            );
        }
        // Глобальный аккорд из поля наложения не уходит в AppKit: его поймал бы пункт меню.
        for key in ["Cmd-0", "Cmd-j", "Cmd-Alt-0", "Cmd-Alt-t"] {
            assert_eq!(
                press(&mut router, &table, &field, key),
                Decision::Swallow,
                "{key}"
            );
        }
        for key in [
            "Up",
            "Down",
            "Enter",
            "Tab",
            "Shift-Tab",
            "Ctrl-n",
            "Ctrl-p",
            "Ctrl-j",
            "Ctrl-k",
        ] {
            assert!(
                matches!(
                    press(&mut router, &table, &field, key),
                    Decision::Overlay { .. }
                ),
                "{key}"
            );
        }
        // При тексте в поле повторный `Cmd-k` палитру не закрывает, при пустом — закрывает.
        router.set_typed(true);
        assert!(matches!(
            press(&mut router, &table, &field, "Cmd-k"),
            Decision::Overlay { .. }
        ));
        router.set_typed(false);
        assert!(matches!(
            press(&mut router, &table, &field, "Cmd-k"),
            Decision::Close(_)
        ));
        assert_eq!(router.modal(), None);
    }

    /// Поле командной строки в окне владельца: текст — полю, `Enter` — строке, `Esc` закрывает.
    #[test]
    fn cmdline_field_types_text_and_gives_enter_to_the_line() {
        let table = overlay_keymap();
        let mut router = Router::default();
        assert_eq!(
            press(&mut router, &table, &body(LIST), ":"),
            opened(OverlayKind::Cmdline)
        );
        let field = Focus {
            responder: Responder::OverlayField,
            composing: false,
            in_filter: false,
            panel: None,
        };
        for key in ["z", "o", "Space", ":", "f", "Backspace"] {
            assert_eq!(
                press(&mut router, &table, &field, key),
                Decision::Pass,
                "{key}"
            );
        }
        assert!(matches!(
            press(&mut router, &table, &field, "Enter"),
            Decision::Overlay {
                kind: OverlayKind::Cmdline,
                ..
            }
        ));
        assert!(matches!(
            press(&mut router, &table, &field, "Esc"),
            Decision::Close(_)
        ));
        assert_eq!(router.modal(), None);
    }

    #[test]
    fn closing_returns_the_source_mode_and_the_field() {
        let table = overlay_keymap();
        let mut router = Router::default();
        // Палитра из поля во `Input`: поле наложения забирает ввод, режим источника ждёт.
        router.follow_field(Some(&FIELD));
        let field = focus(Responder::Field, FIELD);
        assert_eq!(
            press(&mut router, &table, &field, "Cmd-k"),
            opened(OverlayKind::Palette)
        );
        assert!(!router.follow_field(None), "согласование ждёт закрытия");
        assert_eq!(router.mode(&FIELD), Mode::Input);
        // Режим, сменённый под наложением (`mode.*` из CLI или меню), закрытие возвращает.
        router.set_mode(FIELD, Mode::Navigation);
        let Decision::Close(modal) = press(&mut router, &table, &field, "Esc") else {
            panic!("Esc закрывает палитру");
        };
        assert_eq!(
            modal.source,
            OverlaySource {
                receiver: Some(FIELD),
                mode: Mode::Input,
                field: true,
                in_filter: false,
            }
        );
        assert_eq!(router.mode(&FIELD), Mode::Input);

        // Из строки фильтра: признак переживает замену палитры метками и возвращается закрытием.
        let mut router = Router::default();
        let filter = Focus {
            in_filter: true,
            ..focus(Responder::Field, FIELD)
        };
        assert!(router.open(OverlayKind::Palette, &filter));
        assert!(router.open(OverlayKind::Hints, &body(LIST)));
        let modal = router.close().expect("метки открыты");
        assert!(modal.source.field && modal.source.in_filter);

        // Из списка в `Navigation` — обратно в `Navigation`.
        let mut router = Router::default();
        assert_eq!(
            press(&mut router, &table, &body(LIST), ":"),
            opened(OverlayKind::Cmdline)
        );
        router.set_mode(LIST, Mode::Input);
        let modal = router.close().unwrap();
        assert_eq!(router.mode(&LIST), Mode::Navigation);
        assert_eq!(modal.source.receiver, Some(LIST));
        assert_eq!(modal.source.mode, Mode::Navigation);
        assert!(!modal.source.field);
        assert_eq!(router.close(), None, "закрыто один раз");
    }

    #[test]
    fn opening_drops_the_prefix_and_the_exit_chord() {
        let table = overlay_keymap();
        let mut router = Router::default();
        router.set_mode(FIELD, Mode::Input);
        assert_eq!(
            press(&mut router, &table, &body(FIELD), "Ctrl-\\"),
            ran("mode.navigation")
        );
        assert_eq!(router.exit_armed(), Some(&FIELD));
        assert_eq!(
            press(&mut router, &table, &body(FIELD), "Ctrl-w"),
            Decision::Swallow
        );
        // Открытие не клавишей (CLI, кнопка заголовка) снимает то же самое.
        assert!(router.open(OverlayKind::Palette, &body(FIELD)));
        assert_eq!(router.exit_armed(), None);
        assert!(router.pending().is_empty());
        assert!(
            !router.open(OverlayKind::Palette, &body(FIELD)),
            "уже открыта"
        );
        // Другое наложение заменяет открытое и наследует его источник.
        assert!(router.open(OverlayKind::Hints, &body(LIST)));
        assert_eq!(
            router
                .modal()
                .map(|modal| (modal.kind, modal.source.receiver)),
            Some((OverlayKind::Hints, Some(FIELD)))
        );
    }

    #[test]
    fn composition_keeps_its_keys_even_with_an_overlay() {
        let table = overlay_keymap();
        let mut router = Router::default();
        router.open(OverlayKind::Cmdline, &body(LIST));
        let mut composing = focus(Responder::OverlayField, LIST);
        composing.composing = true;
        assert_eq!(
            press(&mut router, &table, &composing, "Esc"),
            Decision::Pass
        );
        assert_eq!(
            press(&mut router, &table, &composing, "Enter"),
            Decision::Pass
        );
        assert!(router.modal().is_some());
    }

    #[test]
    fn closed_source_panel_is_not_restored() {
        let table = overlay_keymap();
        let mut router = Router::default();
        press(&mut router, &table, &body(LIST), "Cmd-k");
        router.closed(&LIST);
        assert_eq!(router.close().unwrap().source.receiver, None);

        press(&mut router, &table, &body(FIELD), "Cmd-k");
        router.retain(|receiver| *receiver != FIELD);
        assert_eq!(router.close().unwrap().source.receiver, None);
        assert_eq!(router.modal(), None);
    }

    #[test]
    fn key_up_of_an_overlay_key_stays_with_the_overlay() {
        let table = overlay_keymap();
        let mut router = Router::default();
        press(&mut router, &table, &body(LIST), "f");
        press(&mut router, &table, &body(LIST), "a");
        assert_eq!(router.key_up(chord("a").key), Decision::Swallow);
        press(&mut router, &table, &body(LIST), "Esc");
        assert_eq!(router.key_up(chord("Esc").key), Decision::Swallow);
    }

    fn repeated(
        router: &mut Router,
        table: &Keymap,
        focus: &Focus<u8>,
        key: &'static str,
    ) -> Decision<u8, &'static str> {
        router.key_down(table, focus, chord(key), true, key)
    }

    #[test]
    fn held_open_and_close_keys_do_not_repeat_into_or_under_the_overlay() {
        let table = overlay_keymap();
        let field = focus(Responder::OverlayField, LIST);
        let mut router = Router::default();

        // Удержанный аккорд открытия палитру не закрывает и не открывает снова.
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Cmd-k"),
            opened(OverlayKind::Palette)
        );
        assert_eq!(
            repeated(&mut router, &table, &field, "Cmd-k"),
            Decision::Swallow
        );
        assert_eq!(
            router.modal().map(|modal| modal.kind),
            Some(OverlayKind::Palette)
        );
        router.key_up(chord("Cmd-k").key);

        // Перемещение по выдаче и текст поля повторяются.
        assert_eq!(
            repeated(&mut router, &table, &field, "Down"),
            Decision::Overlay {
                kind: OverlayKind::Palette,
                chord: chord("Down"),
            }
        );
        assert_eq!(repeated(&mut router, &table, &field, "a"), Decision::Pass);

        // Удержанный `Esc` после закрытия под наложение не уходит.
        assert!(matches!(
            press(&mut router, &table, &field, "Esc"),
            Decision::Close(_)
        ));
        assert_eq!(
            repeated(&mut router, &table, &body(LIST), "Esc"),
            Decision::Swallow
        );
        router.key_up(chord("Esc").key);

        // Удержанная `f` меток не нажимает.
        assert_eq!(
            press(&mut router, &table, &body(LIST), "f"),
            opened(OverlayKind::Hints)
        );
        assert_eq!(
            repeated(&mut router, &table, &body(LIST), "f"),
            Decision::Swallow
        );
        router.close();
        router.key_up(chord("f").key);

        // `Enter`, выполнивший строку `:`, после закрытия ничего не делает в таблице.
        assert_eq!(
            press(&mut router, &table, &body(LIST), ":"),
            opened(OverlayKind::Cmdline)
        );
        // Удержанный `:` из контекста панели в поле строки не набирается.
        assert_eq!(
            repeated(&mut router, &table, &field, ":"),
            Decision::Swallow
        );
        assert!(matches!(
            press(&mut router, &table, &field, "Enter"),
            Decision::Overlay { .. }
        ));
        assert_eq!(
            repeated(&mut router, &table, &field, "Enter"),
            Decision::Swallow
        );
        router.close();
        assert_eq!(
            repeated(&mut router, &table, &body(LIST), "Enter"),
            Decision::Swallow
        );
        router.key_up(chord("Enter").key);
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Enter"),
            ran("list.activate")
        );
        router.key_up(chord("Enter").key);
        router.key_up(chord(":").key);

        // Удержанный второй `Space` палитры в запрос не уходит; отпущенный набирается.
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Space"),
            Decision::Swallow
        );
        router.key_up(chord("Space").key);
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Space"),
            opened(OverlayKind::Palette)
        );
        assert_eq!(
            repeated(&mut router, &table, &field, "Space"),
            Decision::Swallow
        );
        router.key_up(chord("Space").key);
        assert_eq!(press(&mut router, &table, &field, "Space"), Decision::Pass);
        assert_eq!(
            repeated(&mut router, &table, &field, "Space"),
            Decision::Pass
        );
    }

    fn popover(intent: PopoverIntent) -> Decision<u8, &'static str> {
        Decision::Popover(intent)
    }

    /// Поповер со списком и полем (выбор проектов): в поле `Down` и `Enter` ведут курсор и
    /// исполняют строку, буквы достаются полю; вне поля `j` ведёт курсор и у края стоит; курсор,
    /// который ставит владелец, слой держит в пределах строк.
    #[test]
    fn list_popover_moves_its_cursor_from_the_field_and_stops_at_the_edge() {
        let table = overlay_keymap();
        let mut router = Router::default();
        router.open_list_popover(2, Some(0));
        let field = focus(Responder::Field, LIST);
        assert_eq!(
            press(&mut router, &table, &field, "Down"),
            popover(PopoverIntent::Cursor(1))
        );
        assert_eq!(
            press(&mut router, &table, &field, "Down"),
            popover(PopoverIntent::Cursor(1))
        );
        assert_eq!(press(&mut router, &table, &field, "j"), Decision::Pass);
        assert_eq!(
            press(&mut router, &table, &field, "Enter"),
            popover(PopoverIntent::Activate(1))
        );
        assert_eq!(
            press(&mut router, &table, &body(LIST), "k"),
            popover(PopoverIntent::Cursor(0))
        );
        router.set_popover_list(1, Some(4));
        assert_eq!(router.popover().map(|layer| layer.cursor), Some(None));
        router.set_popover_list(1, Some(0));
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Tab"),
            popover(PopoverIntent::FocusNext)
        );
    }

    fn switcher(intent: SwitcherIntent) -> Decision<u8, &'static str> {
        Decision::Switcher(intent)
    }

    /// Переключатель: колонки, шаги и `Enter` действуют и из поля, буквы достаются полю; вне поля
    /// `j` проглочен; автоповтор ведёт только шаг; `Esc` снимает слой. Другой поповер снимает
    /// признак переключателя.
    #[test]
    fn switcher_takes_its_keys_from_the_field_and_esc_closes_it() {
        use shellio_appkit::SwitcherColumn;
        let table = overlay_keymap();
        let mut router = Router::default();
        router.open_switcher();
        assert!(router.switcher_open());
        let field = focus(Responder::Field, LIST);
        assert_eq!(
            press(&mut router, &table, &field, "Right"),
            switcher(SwitcherIntent::Column(SwitcherColumn::Workbenches))
        );
        assert_eq!(
            press(&mut router, &table, &field, "Down"),
            switcher(SwitcherIntent::Step(true))
        );
        assert_eq!(
            repeated(&mut router, &table, &field, "Down"),
            switcher(SwitcherIntent::Step(true))
        );
        assert_eq!(
            press(&mut router, &table, &field, "Ctrl-p"),
            switcher(SwitcherIntent::Step(false))
        );
        assert_eq!(press(&mut router, &table, &field, "j"), Decision::Pass);
        assert_eq!(
            press(&mut router, &table, &field, "Enter"),
            switcher(SwitcherIntent::Open)
        );
        assert_eq!(
            repeated(&mut router, &table, &field, "Enter"),
            Decision::Swallow
        );
        assert_eq!(
            press(&mut router, &table, &body(LIST), "j"),
            switcher(SwitcherIntent::Swallow)
        );
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Tab"),
            switcher(SwitcherIntent::FocusNext)
        );
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Esc"),
            switcher(SwitcherIntent::Cancel)
        );
        assert_eq!(router.popover(), None);
        assert!(!router.switcher_open());
        router.open_switcher();
        router.open_popover(2);
        assert!(!router.switcher_open());
        assert_eq!(
            press(&mut router, &table, &body(LIST), "j"),
            popover(PopoverIntent::Cursor(0))
        );
    }

    /// Свои клавиши поповера (`1`–`9` и буквы поповера воркспейса) приходят номером в его списке,
    /// чужая буква проглочена, удержанная клавиша не повторяется. Новый поповер списка не
    /// наследует.
    #[test]
    fn popover_own_keys_come_with_their_number() {
        let table = overlay_keymap();
        let mut router = Router::default();
        router.set_popover_keys(vec!["1".to_owned()]);
        router.open_popover(3);
        router.set_popover_keys(vec!["1".to_owned(), "2".to_owned(), "n".to_owned()]);
        assert_eq!(
            press(&mut router, &table, &body(LIST), "n"),
            popover(PopoverIntent::Key(2))
        );
        assert_eq!(
            repeated(&mut router, &table, &body(LIST), "n"),
            Decision::Swallow
        );
        assert_eq!(
            press(&mut router, &table, &body(LIST), "2"),
            popover(PopoverIntent::Key(1))
        );
        assert_eq!(
            press(&mut router, &table, &body(LIST), "x"),
            popover(PopoverIntent::Swallow)
        );
        router.open_popover(3);
        assert_eq!(
            press(&mut router, &table, &body(LIST), "1"),
            popover(PopoverIntent::Swallow)
        );
    }

    /// Открытый поповер забирает клавиши строк: `Down`/`j` и `Up`/`k` ведут курсор через край в
    /// самом решении, `Enter` исполняет строку под курсором, чужая буква проглочена и до панели не
    /// доходит, `Esc` снимает слой.
    #[test]
    fn popover_takes_row_keys_and_esc_closes_it() {
        let table = overlay_keymap();
        let mut router = Router::default();
        router.open_popover(3);
        assert_eq!(
            router.popover(),
            Some(&PopoverLayer {
                rows: 3,
                cursor: None,
                list: false,
            })
        );
        assert_eq!(
            press(&mut router, &table, &body(LIST), "j"),
            popover(PopoverIntent::Cursor(0))
        );
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Down"),
            popover(PopoverIntent::Cursor(1))
        );
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Up"),
            popover(PopoverIntent::Cursor(0))
        );
        assert_eq!(
            press(&mut router, &table, &body(LIST), "k"),
            popover(PopoverIntent::Cursor(2))
        );
        assert_eq!(router.popover().and_then(|layer| layer.cursor), Some(2));
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Enter"),
            popover(PopoverIntent::Activate(2))
        );
        // `f` — открытие меток, `l` — привязка списка: под поповер они не проходят.
        for key in ["f", "l", "x"] {
            assert_eq!(
                press(&mut router, &table, &body(LIST), key),
                popover(PopoverIntent::Swallow),
                "{key}"
            );
        }
        assert_eq!(router.modal(), None);
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Tab"),
            popover(PopoverIntent::FocusNext)
        );
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Shift-Tab"),
            popover(PopoverIntent::FocusPrevious)
        );
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Esc"),
            popover(PopoverIntent::Cancel)
        );
        assert_eq!(router.popover(), None);
        router.key_up(chord("Esc").key);
        assert_eq!(
            press(&mut router, &table, &body(LIST), "f"),
            opened(OverlayKind::Hints)
        );
    }

    /// Аккорд с `Cmd` проходит таблице: открытие палитры снимает поповер, `Cmd-q` действует.
    #[test]
    fn command_chords_pass_the_popover_and_a_modal_replaces_it() {
        let table = overlay_keymap();
        let mut router = Router::default();
        router.open_popover(2);
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Cmd-q"),
            ran("app.quit")
        );
        assert!(router.popover().is_some());
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Cmd-k"),
            opened(OverlayKind::Palette)
        );
        assert_eq!(router.popover(), None);
        assert_eq!(
            router.modal().map(|modal| modal.kind),
            Some(OverlayKind::Palette)
        );
    }

    /// Открытие поповера снимает префикс; поле поповера получает свои клавиши, кнопка под
    /// фокусом — `Enter` и `Space`.
    #[test]
    fn popover_drops_the_prefix_and_gives_keys_to_its_field_and_button() {
        let table = overlay_keymap();
        let mut router = Router::default();
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Space"),
            Decision::Swallow
        );
        router.open_popover(2);
        assert!(router.pending().is_empty());
        let field = focus(Responder::Field, LIST);
        for key in ["j", "Enter", "Down", "Cmd-1"] {
            assert_eq!(
                press(&mut router, &table, &field, key),
                Decision::Pass,
                "{key}"
            );
        }
        assert_eq!(
            press(&mut router, &table, &field, "Esc"),
            popover(PopoverIntent::Cancel)
        );
        router.key_up(chord("Esc").key);
        router.open_popover(2);
        let button = focus(Responder::Button, LIST);
        assert_eq!(
            press(&mut router, &table, &button, "Space"),
            popover(PopoverIntent::Press)
        );
    }

    /// Автоповтор ведёт курсор; удержанные `Enter` и `Esc` не повторяются ни в поповере, ни под
    /// ним после закрытия.
    #[test]
    fn held_keys_repeat_the_cursor_only() {
        let table = overlay_keymap();
        let mut router = Router::default();
        router.open_popover(3);
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Down"),
            popover(PopoverIntent::Cursor(0))
        );
        assert_eq!(
            repeated(&mut router, &table, &body(LIST), "Down"),
            popover(PopoverIntent::Cursor(1))
        );
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Enter"),
            popover(PopoverIntent::Activate(1))
        );
        assert_eq!(
            repeated(&mut router, &table, &body(LIST), "Enter"),
            Decision::Swallow
        );
        assert_eq!(router.key_up(chord("Enter").key), Decision::Swallow);
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Esc"),
            popover(PopoverIntent::Cancel)
        );
        assert_eq!(
            repeated(&mut router, &table, &body(LIST), "Esc"),
            Decision::Swallow
        );
        assert_eq!(router.key_up(chord("Esc").key), Decision::Swallow);
    }

    /// Новый состав снимает курсор за краем; режим следует за полем и при открытом поповере.
    #[test]
    fn rows_change_clamps_the_cursor_and_the_mode_follows_the_field() {
        let table = overlay_keymap();
        let mut router = Router::default();
        router.set_mode(FIELD, Mode::Input);
        router.open_popover(3);
        press(&mut router, &table, &body(LIST), "k");
        router.set_popover_rows(2);
        assert_eq!(router.popover().and_then(|layer| layer.cursor), None);
        assert!(router.follow_field(None));
        assert_eq!(router.mode(&FIELD), Mode::Navigation);
        assert!(router.follow_field(Some(&FIELD)));
        assert_eq!(router.mode(&FIELD), Mode::Input);
        assert_eq!(
            router.close_popover(),
            Some(PopoverLayer {
                rows: 2,
                cursor: None,
                list: false,
            })
        );
    }

    #[test]
    fn popover_keys_follow_their_chords() {
        assert_eq!(popover_key(chord("Esc")), PopoverKey::Escape);
        assert_eq!(popover_key(chord("Tab")), PopoverKey::Tab);
        assert_eq!(popover_key(chord("Shift-Tab")), PopoverKey::BackTab);
        assert_eq!(popover_key(chord("Enter")), PopoverKey::Enter);
        assert_eq!(popover_key(chord("Space")), PopoverKey::Space);
        assert_eq!(popover_key(chord("Down")), PopoverKey::Down);
        assert_eq!(popover_key(chord("Up")), PopoverKey::Up);
        assert_eq!(popover_key(chord("j")), PopoverKey::Other("j".to_owned()));
        assert_eq!(
            popover_key(chord("Cmd-1")),
            PopoverKey::Other("Cmd-1".to_owned())
        );
        assert_eq!(
            popover_key(chord("Ctrl-Enter")),
            PopoverKey::Other("Ctrl-Enter".to_owned())
        );
    }

    fn sheet(intent: SheetIntent) -> Decision<u8, &'static str> {
        Decision::Sheet(intent)
    }

    /// Действия пробного sheet: недоступное «Убрать», «Отменить» и главное «Перенести» с `Cmd-Enter`
    /// и «Оставить» с клавишей `o`.
    fn sheet_actions() -> Vec<SheetAction> {
        let action = |key: Option<&str>, primary, enabled| SheetAction {
            key: key.map(str::to_owned),
            primary,
            enabled,
            hidden: false,
        };
        vec![
            action(None, false, false),
            action(None, false, true),
            action(Some("Cmd-Enter"), true, true),
            action(Some("o"), false, true),
        ]
    }

    /// Открытый sheet модален: `Tab` ведёт фокус, `Enter` исполняет главное действие, клавиша
    /// действия — своё, `Enter` и `Space` на кнопке нажимают её, чужая буква и аккорд таблицы
    /// проглочены, `Esc` снимает слой, а действие слой не снимает: закрывает его владелец.
    #[test]
    fn sheet_takes_every_key_and_esc_closes_it() {
        let table = overlay_keymap();
        let mut router = Router::default();
        router.open_sheet(sheet_actions());
        assert_eq!(router.sheet().map(|layer| layer.actions.len()), Some(4));
        let plate = body(LIST);
        assert_eq!(
            press(&mut router, &table, &plate, "Tab"),
            sheet(SheetIntent::FocusNext)
        );
        assert_eq!(
            press(&mut router, &table, &plate, "Shift-Tab"),
            sheet(SheetIntent::FocusPrevious)
        );
        assert_eq!(
            press(&mut router, &table, &plate, "Enter"),
            sheet(SheetIntent::Run(2))
        );
        assert_eq!(
            press(&mut router, &table, &plate, "Cmd-Enter"),
            sheet(SheetIntent::Run(2))
        );
        assert_eq!(
            press(&mut router, &table, &plate, "o"),
            sheet(SheetIntent::Run(3))
        );
        assert!(router.sheet().is_some(), "действие слой не снимает");
        let button = focus(Responder::Button, LIST);
        for key in ["Enter", "Space"] {
            assert_eq!(
                press(&mut router, &table, &button, key),
                sheet(SheetIntent::Press)
            );
        }
        // Буква без действия, лидер и аккорд открытия наложения под sheet не проходят.
        for key in ["j", "f", ":", "Space", "Cmd-k"] {
            assert_eq!(
                press(&mut router, &table, &plate, key),
                if key == "Cmd-k" {
                    Decision::Swallow
                } else {
                    sheet(SheetIntent::Swallow)
                },
                "{key}"
            );
        }
        assert_eq!(router.modal(), None);
        assert!(router.pending().is_empty());
        assert_eq!(
            press(&mut router, &table, &plate, "Esc"),
            sheet(SheetIntent::Cancel)
        );
        assert_eq!(router.sheet(), None);
    }

    /// `Cmd-q`, `Cmd-w` и номера воркспейсов проходят sheet к обработчику (он отказывает номеру
    /// `sheet_open`), остальные аккорды таблицы проглочены и из поля sheet.
    #[test]
    fn sheet_lets_quit_close_and_workspace_digits_through() {
        let mut router = Router::default();
        router.open_sheet(sheet_actions());
        let field = focus(Responder::Field, FIELD);
        assert_eq!(down(&mut router, &field, "Cmd-q"), ran("app.quit"));
        assert_eq!(down(&mut router, &field, "Cmd-w"), ran("window.close"));
        assert_eq!(
            down(&mut router, &field, "Cmd-2"),
            Decision::Run(Action {
                name: "workspace.focus.index".to_owned(),
                args: Some(json!({ "index": 2 })),
            })
        );
        assert_eq!(down(&mut router, &field, "Cmd-j"), Decision::Swallow);
        assert!(router.sheet().is_some());
    }

    /// Многострочное поле sheet набирает буквы и `Enter` (перевод строки), главное действие
    /// исполняет `Cmd-Enter`, `Tab` ведёт фокус sheet.
    #[test]
    fn sheet_text_area_keeps_enter_and_cmd_enter_runs_the_primary_action() {
        let table = overlay_keymap();
        let mut router = Router::default();
        router.open_sheet(sheet_actions());
        let area = focus(Responder::TextArea, FIELD);
        for key in ["a", "o", "Enter", "Space"] {
            assert_eq!(
                press(&mut router, &table, &area, key),
                Decision::Pass,
                "{key}"
            );
        }
        assert_eq!(
            press(&mut router, &table, &area, "Cmd-Enter"),
            sheet(SheetIntent::Run(2))
        );
        assert_eq!(
            press(&mut router, &table, &area, "Tab"),
            sheet(SheetIntent::FocusNext)
        );
        assert!(router.sheet().is_some());
    }

    /// Поле sheet набирает текст и его автоповтор, `Enter` из однострочного поля исполняет главное
    /// действие, недоступное действие клавишу забирает.
    #[test]
    fn sheet_field_types_text_and_enter_runs_the_primary_action() {
        let mut router = Router::default();
        let mut actions = sheet_actions();
        router.open_sheet(actions.clone());
        let field = focus(Responder::Field, FIELD);
        assert_eq!(down(&mut router, &field, "a"), Decision::Pass);
        assert_eq!(held(&mut router, &field, "a"), Decision::Pass);
        assert_eq!(down(&mut router, &field, "o"), Decision::Pass);
        assert_eq!(
            down(&mut router, &field, "Enter"),
            sheet(SheetIntent::Run(2))
        );
        actions[2].enabled = false;
        router.set_sheet_actions(actions);
        assert_eq!(
            down(&mut router, &field, "Enter"),
            sheet(SheetIntent::Swallow)
        );
    }

    /// Открытие sheet снимает префикс и поповер. Автоповтор ведёт только фокус: удержанный `Enter`
    /// действие не повторяет, а клавиша, которая закрыла sheet, автоповтором под него не идёт.
    #[test]
    fn sheet_drops_the_prefix_and_the_popover_and_latches_its_keys() {
        let table = overlay_keymap();
        let mut router = Router::default();
        assert_eq!(
            press(&mut router, &table, &body(LIST), "Space"),
            Decision::Swallow
        );
        assert!(!router.pending().is_empty());
        router.open_popover(2);
        router.open_sheet(sheet_actions());
        assert!(router.pending().is_empty());
        assert_eq!(router.popover(), None);
        let plate = body(LIST);
        assert_eq!(
            repeated(&mut router, &table, &plate, "Tab"),
            sheet(SheetIntent::FocusNext)
        );
        assert_eq!(
            press(&mut router, &table, &plate, "Enter"),
            sheet(SheetIntent::Run(2))
        );
        assert_eq!(
            repeated(&mut router, &table, &plate, "Enter"),
            Decision::Swallow
        );
        assert_eq!(
            press(&mut router, &table, &plate, "Esc"),
            sheet(SheetIntent::Cancel)
        );
        assert_eq!(
            repeated(&mut router, &table, &plate, "Esc"),
            Decision::Swallow
        );
        router.key_up(chord("Esc").key);
        router.key_up(chord("Enter").key);
        assert_eq!(
            press(&mut router, &table, &plate, "Enter"),
            ran("list.activate")
        );
    }

    /// Пока sheet открыт, режим панели не следует за ответчиком: sheet держит ввод вместо поля, а
    /// закрытие возвращает ввод полю, и согласование после него расхождения не видит.
    #[test]
    fn sheet_keeps_the_mode_of_the_source_panel() {
        let mut router = Router::default();
        router.set_mode(FIELD, Mode::Input);
        router.open_sheet(sheet_actions());
        assert!(!router.follow_field(None));
        assert_eq!(router.mode(&FIELD), Mode::Input);
        assert!(router.close_sheet().is_some());
        assert!(!router.follow_field(Some(&FIELD)));
        assert_eq!(router.mode(&FIELD), Mode::Input);
        assert_eq!(router.close_sheet(), None);
    }

    #[test]
    fn sheet_keys_follow_their_chords() {
        assert_eq!(sheet_key(chord("Esc")), SheetKey::Escape);
        assert_eq!(sheet_key(chord("Tab")), SheetKey::Tab);
        assert_eq!(sheet_key(chord("Shift-Tab")), SheetKey::BackTab);
        assert_eq!(sheet_key(chord("Enter")), SheetKey::Enter);
        assert_eq!(sheet_key(chord("Cmd-Enter")), SheetKey::CmdEnter);
        assert_eq!(sheet_key(chord("Space")), SheetKey::Space);
        assert_eq!(sheet_key(chord("Down")), SheetKey::Other("Down".to_owned()));
        assert_eq!(sheet_key(chord("o")), SheetKey::Other("o".to_owned()));
        assert_eq!(
            sheet_key(chord("Ctrl-Enter")),
            SheetKey::Other("Ctrl-Enter".to_owned())
        );
    }

    fn captured(name: &str) -> Decision<u8, &'static str> {
        Decision::Capture(Capture::Key(RecordKey::Add(chord(name))))
    }

    fn capturing(router: &mut Router, from: &Focus<u8>) {
        router.open_sheet(sheet_actions());
        assert!(router.open_capture(from));
    }

    /// Захват забирает каждое нажатие: `Cmd-q`, `Cmd-w`, номер воркспейса, лидер, клавиша панели и
    /// клавиши кнопок sheet идут сеансу, ни одно действие не исполняется, префикс не набирается.
    #[test]
    fn capture_takes_every_key_and_runs_no_action() {
        let mut router = Router::default();
        capturing(&mut router, &body(LIST));
        for from in [body(LIST), focus(Responder::Button, LIST)] {
            for key in [
                "Cmd-q",
                "Cmd-w",
                "Cmd-2",
                "Cmd-k",
                "Space",
                ",",
                "u",
                "j",
                "Tab",
                "Cmd-Enter",
                "Cmd-Backspace",
            ] {
                assert_eq!(down(&mut router, &from, key), captured(key), "{key}");
                assert!(router.pending().is_empty(), "{key}");
            }
            assert_eq!(
                down(&mut router, &from, "Enter"),
                Decision::Capture(Capture::Key(RecordKey::Save))
            );
            assert_eq!(
                down(&mut router, &from, "Ctrl-Enter"),
                Decision::Capture(Capture::Key(RecordKey::AddEnter))
            );
            assert_eq!(
                down(&mut router, &from, "Backspace"),
                Decision::Capture(Capture::Key(RecordKey::Backspace))
            );
        }
        assert!(router.capture().is_some(), "сохранение слой не снимает");
        assert!(router.sheet().is_some());
        assert_eq!(router.modal(), None);
    }

    /// Автоповтор в захвате поглощается и до меню не доходит, составление текста в IME идёт
    /// получателю: в запись не попадает ни то, ни другое.
    #[test]
    fn capture_swallows_autorepeat_and_lets_composition_through() {
        let mut router = Router::default();
        capturing(&mut router, &body(LIST));
        for key in ["Cmd-q", "j", "Enter", "Esc"] {
            assert_eq!(
                held(&mut router, &body(LIST), key),
                Decision::Swallow,
                "{key}"
            );
        }
        assert!(router.capture().is_some());
        let mut composing = body(LIST);
        composing.composing = true;
        assert_eq!(down(&mut router, &composing, "Cmd-q"), Decision::Pass);
        assert_eq!(down(&mut router, &composing, "Esc"), Decision::Pass);
        assert!(router.capture().is_some());
    }

    /// Sheet записи, открытый заново после sheet конфликта, держит источник, снятый при первом
    /// открытии: `Esc` возвращает ввод панели, начавшей запись, а не тому, кто держит его сейчас.
    #[test]
    fn capture_reopened_after_the_conflict_sheet_keeps_the_first_source() {
        let mut router = Router::default();
        router.set_mode(FIELD, Mode::Input);
        let first = router.source_of(&focus(Responder::Field, FIELD));
        router.open_sheet(sheet_actions());
        assert!(router.open_capture_from(first.clone()));
        // Sheet конфликта заменяет sheet записи: захват снят, ввод держит sheet.
        router.open_sheet(sheet_actions());
        assert_eq!(router.capture(), None);
        router.open_sheet(sheet_actions());
        assert!(router.open_capture_from(first.clone()));
        assert!(
            !router.open_capture_from(first.clone()),
            "открытый захват не меняется"
        );
        router.set_mode(FIELD, Mode::Navigation);
        assert_eq!(
            down(&mut router, &focus(Responder::Button, LIST), "Esc"),
            Decision::Capture(Capture::Close(first))
        );
        assert_eq!(router.mode(&FIELD), Mode::Input);
        router.close_sheet();
        assert!(!router.open_capture_from(router.source_of(&body(LIST))));
    }

    /// `Esc` снимает захват вместе с sheet: источник получает прежние режим и поле, его автоповтор
    /// под слой не идёт, и клавиши снова исполняют действия.
    #[test]
    fn esc_closes_capture_with_its_sheet_and_returns_the_mode() {
        let mut router = Router::default();
        router.set_mode(FIELD, Mode::Input);
        let source = focus(Responder::Field, FIELD);
        capturing(&mut router, &source);
        router.set_mode(FIELD, Mode::Navigation);
        assert_eq!(down(&mut router, &body(FIELD), "j"), captured("j"));
        assert_eq!(
            down(&mut router, &body(FIELD), "Esc"),
            Decision::Capture(Capture::Close(OverlaySource {
                receiver: Some(FIELD),
                mode: Mode::Input,
                field: true,
                in_filter: false,
            }))
        );
        assert_eq!(router.capture(), None);
        assert_eq!(router.sheet(), None);
        assert_eq!(router.mode(&FIELD), Mode::Input);
        assert_eq!(held(&mut router, &source, "Esc"), Decision::Swallow);
        assert_eq!(router.key_up(chord("Esc").key), Decision::Swallow);
        assert_eq!(down(&mut router, &source, "Cmd-q"), ran("app.quit"));
        assert_eq!(down(&mut router, &body(LIST), "u"), ran("demo-list.back"));
        assert_eq!(down(&mut router, &body(LIST), "Space"), Decision::Swallow);
        assert_eq!(router.pending(), [chord("Space")]);
    }

    /// Отпускание поглощённой захватом клавиши получателю не идёт, даже если слой снят между
    /// нажатием и отпусканием; клавиша, нажатая до захвата, отпускается получателю.
    #[test]
    fn key_up_follows_its_captured_key_down() {
        let mut router = Router::default();
        router.set_mode(FIELD, Mode::Input);
        let field = focus(Responder::Field, FIELD);
        assert_eq!(down(&mut router, &field, "a"), Decision::Pass);
        capturing(&mut router, &field);
        assert_eq!(down(&mut router, &field, "j"), captured("j"));
        assert_eq!(router.key_up(chord("a").key), Decision::Pass);
        assert!(router.close_capture().is_some());
        router.close_sheet();
        assert_eq!(router.key_up(chord("j").key), Decision::Swallow);
        assert_eq!(router.mode(&FIELD), Mode::Input);
    }

    /// Захват живёт только над sheet: без sheet не открывается, закрытие и замена sheet снимают
    /// его, повторное открытие источник не меняет, уход приложения его не снимает.
    #[test]
    fn capture_lives_only_over_its_sheet() {
        let mut router = Router::default();
        assert!(!router.open_capture(&body(LIST)));
        capturing(&mut router, &body(LIST));
        assert!(!router.open_capture(&body(FIELD)));
        assert_eq!(
            router.capture().and_then(|source| source.receiver),
            Some(LIST)
        );
        router.cancel(Cancel::Resigned);
        assert!(router.capture().is_some());
        assert!(!router.follow_field(Some(&FIELD)));
        assert_eq!(router.mode(&FIELD), Mode::Navigation);
        router.open_sheet(sheet_actions());
        assert_eq!(router.capture(), None, "sheet конфликта захвата не держит");
        assert!(router.open_capture(&body(LIST)));
        router.close_sheet();
        assert_eq!(router.capture(), None);
        assert_eq!(down(&mut router, &body(LIST), "Cmd-q"), ran("app.quit"));
    }

    /// Открытие захвата снимает набранный префикс и ожидание второго аккорда выхода; закрытая
    /// панель источником больше не считается.
    #[test]
    fn opening_capture_drops_the_prefix_and_a_closed_source() {
        let mut router = Router::default();
        router.open_sheet(sheet_actions());
        router.set_mode(FIELD, Mode::Input);
        assert!(router.open_capture(&body(FIELD)));
        assert!(router.pending().is_empty());
        assert_eq!(router.exit_armed(), None);
        router.closed(&FIELD);
        assert_eq!(
            router.close_capture(),
            Some(OverlaySource {
                receiver: None,
                mode: Mode::Input,
                field: false,
                in_filter: false,
            })
        );
        assert_eq!(router.mode(&FIELD), Mode::Navigation);
    }
}
