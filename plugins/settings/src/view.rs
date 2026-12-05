//! Вид «Настроек» из компонентов `shellio-appkit`: строка контекста «Разделы» над списком разделов,
//! строка раздела с кнопкой «К разделам» над списком строк, линия колонок, пустые выдачи фильтра,
//! пояснение и блок «Предпросмотр темы» раздела «Оформление», баннер «Сохранено» и поле «Найти
//! команду» над строками раздела «Клавиши». Что показывать, решает чистое ядро [`Screen`] и
//! [`Face`], где стоят части — [`frames`]; вид только раскладывает компоненты. Одни и те же
//! компоненты служат всем трём представлениям: перенос панели строки не пересоздаёт.
//!
//! Курсор — данные панели: вид показывает свой курсор сразу и записывает его действиями
//! `settings.cursor`, `settings.section` и `settings.back`. Значения строк — только проекции хоста:
//! изменение уходит намерением закрытого списка, и переключатель меняет новый снимок, а не вид.
//! Фильтр живёт в виде: открытие раздела, «К разделам» и «Сбросить фильтр» его снимают. Запрос поля
//! «Найти команду» — данные панели: ввод пишет его действием `settings.cursor`, снимает его только
//! «Сбросить фильтр». Сообщение раздела живёт в теле своего поколения ([`model::Notice`]).
//!
//! Действия строки раздела «Клавиши» — запись, снятие и ввод в поле — вид исполняет сам
//! ([`PluginView::key`]): цель под курсором и поле знает только он.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use serde::Deserialize;
use serde_json::{Value, json};
use shellio_appkit::{
    Banner, BannerIntent, BannerState, BannerTone, BarButton, ButtonKind, CHIP_HEIGHT,
    CONTEXT_HEIGHT, Caption, CaptionKind, Chip, ChipTone, ContextBar, ContextBarIntent,
    ContextBarState, ContextItem, EmptyAction, EmptyCard, EmptyKeyed, EmptyState, FocusLayer,
    Frame, InspectNode, ItemControl, ItemIntent, ItemKeys, ItemList, ItemListState, ItemRow,
    OverviewLines, Piece, RowHeight, Rule, Surface, SurfaceFill, SurfaceRadius, SurfaceSpec,
    TextField, TextFieldIntent, TextFieldState, caption_height, empty_block_height,
    item_list_row_height, text_field_height,
};
use shellio_layout::{Geometry, SizeClass};
use shellio_plugin_api::{
    KeymapProjection, Presentation, Projections, SettingsProjection, ZonesProjection,
};
use shellio_plugin_view::{
    Answer, Handled, KeyAnswer, ListMove, PanelRequest, PanelSink, PluginView, ViewCtx,
    ViewFactory, ViewIntent,
};
use shellio_theme::{AppTheme, Motion};

use crate::model::{
    self, APPEARANCE_NOTE, Act, Activation, Area, BACK, CLEAR_FILTER, CURSOR, Control, DIVIDER,
    Facts, KeyCommand, Layout, MANIFEST, Model, Move, NO_ROWS, NO_SECTION, NOTICE_DISMISS,
    NOTICE_TITLE, Notice, QUERY_LABEL, QUERY_PLACEHOLDER, Row, SECTION, SECTIONS_TITLE, SectionId,
    State, TO_SECTIONS, unbound_notice,
};

/// Заголовок блока предпросмотра (`K.sec`).
pub const PREVIEW_TITLE: &str = "Предпросмотр темы";
/// Плашки предпросмотра по порядку прототипа.
pub const PREVIEW_CHIPS: [(&str, ChipTone); 3] = [
    ("Выбрано", ChipTone::Info),
    ("В работе", ChipTone::Wait),
    ("Готово", ChipTone::Ok),
];
/// Строка предпросмотра под курсором (`K.row` с `on` и `quiet`).
pub const PREVIEW_ROW: &str = "Строка в фокусе";
pub const PREVIEW_SUB: &str = "Тема применяется сразу ко всему приложению";
/// Id строки предпросмотра.
const PREVIEW_ID: &str = "preview";
/// Поле строки плашек (`.pad`).
pub const PREVIEW_PAD: f64 = 12.0;
/// Промежуток плашек: пробел между плашками строки `.pad` кеглем `t-body`, замер паспорта
/// `settings-appearance`.
pub const CHIP_GAP: f64 = 3.585_937_5;
/// Отступ заголовка `.sec` сверху (`margin-top: 4px`).
pub const SECTION_MARGIN: f64 = 4.0;
/// Id кнопки «К разделам» строки раздела.
const BACK_BUTTON: &str = "back";
/// Id кнопки «Закрыть» баннера «Сохранено».
pub const DISMISS_BUTTON: &str = "dismiss";
/// Ключи сверки частей раздела «Клавиши» от ключа тела: баннер, подпись и поле «Найти команду».
pub const BANNER_KEY: &str = "banner";
pub const QUERY_LABEL_KEY: &str = "form.label";
pub const QUERY_FIELD_KEY: &str = "form.field";
/// Поле блока «Найти команду» со всех сторон (`.pad`).
pub const QUERY_PAD: f64 = 12.0;
/// Поля подписи `.form-l` сверху и снизу: подпись обнимает поле, нижнее поле стоит под ним
/// (`settings.js`: `<label class="form-l">…<input></label>`).
pub const QUERY_LABEL_TOP: f64 = 10.0;
pub const QUERY_LABEL_BOTTOM: f64 = 4.0;

/// Фабрика тела панели на главном потоке.
#[must_use]
pub fn factory() -> Box<dyn ViewFactory> {
    Box::new(Factory {
        model: Model::SHIPPED,
    })
}

struct Factory {
    model: Model,
}

impl ViewFactory for Factory {
    fn plugin(&self) -> &'static str {
        MANIFEST.id
    }

    fn build(&self, ctx: ViewCtx<'_>, state: &Value) -> Box<dyn PluginView> {
        Box::new(SettingsView::new(&ctx, self.model, state))
    }
}

/// Курсор, который показывает тело: данные панели и свои записи курсора, данных которых тело ещё
/// не видело.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub state: State,
    /// Свои записи курсора по порядку отправки. Последняя — курсор, который тело показывает, и
    /// следующее движение считается от неё.
    sent: Vec<State>,
    /// Хост принял последнюю запись: в пути только её данные.
    settled: bool,
}

impl Shown {
    #[must_use]
    pub fn new(state: State) -> Shown {
        Shown {
            state,
            sent: Vec::new(),
            settled: false,
        }
    }

    /// Курсор, который показывает тело.
    #[must_use]
    pub fn cursor(&self) -> State {
        self.sent
            .last()
            .cloned()
            .unwrap_or_else(|| self.state.clone())
    }

    fn push(&mut self, next: State) {
        self.sent.push(next);
        self.settled = false;
    }

    /// Новые данные панели. Данные приходят по порядку ревизий: совпавшие данные подтверждают
    /// самую раннюю свою запись с ними, а курсор, который тело показывает, уходит только со своими
    /// данными. Чужие данные после принятой записи снимают все свои. `false` — данные прежние.
    pub fn update(&mut self, state: State) -> bool {
        if self.state == state {
            return false;
        }
        match self.sent.iter().position(|sent| *sent == state) {
            Some(own) => {
                self.sent.drain(..=own);
            }
            None if self.settled => self.sent.clear(),
            None => {}
        }
        self.state = state;
        true
    }

    /// Исход последней записи. Отказ возвращает курсор данных панели.
    pub fn done(&mut self, accepted: bool) {
        if accepted {
            self.settled = true;
        } else {
            self.sent.clear();
        }
    }
}

/// Запрос хосту после ввода.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// Запись курсора: её исход ведёт [`Shown::done`].
    Cursor(PanelRequest),
    /// Намерение строки: исход показывает новый снимок проекций.
    Ask(PanelRequest),
}

/// Порядок запросов тела. Хост отдаёт исход только последнему запросу тела, поэтому намерение
/// строки, отправленное за записью курсора, ждёт её исхода: иначе отказ записи не дошёл бы до
/// [`Shown::done`], и курсор тела остался бы впереди данных панели.
#[derive(Debug, Default)]
pub struct Outbox {
    /// В пути запрос, чей исход тело ждёт: запись курсора или снятие привязки.
    cursor_pending: bool,
    held: Vec<PanelRequest>,
}

impl Outbox {
    /// Запрос, который уходит хосту сейчас; `None` — намерение придержано до исхода курсора.
    pub fn post(&mut self, out: Out) -> Option<Out> {
        match out {
            Out::Cursor(_) => {
                self.cursor_pending = true;
                Some(out)
            }
            Out::Ask(request) if self.cursor_pending => {
                self.held.push(request);
                None
            }
            Out::Ask(_) => Some(out),
        }
    }

    /// Исход записи курсора пришёл: придержанные намерения уходят по порядку.
    pub fn settle(&mut self) -> Vec<PanelRequest> {
        self.cursor_pending = false;
        std::mem::take(&mut self.held)
    }

    /// Запрос, исход которого нужен телу, уходит сейчас, в вызове клавиши: квитанцию клавиши хост
    /// пишет по исходу первого запроса этого вызова. Придержанные намерения ждут уже его исхода.
    /// `true` — запрос вытеснил исход записи курсора в пути: тот не придёт.
    pub fn direct(&mut self) -> bool {
        std::mem::replace(&mut self.cursor_pending, true)
    }
}

fn command(name: &str, args: Value) -> PanelRequest {
    PanelRequest::Command {
        name: name.to_owned(),
        args,
    }
}

fn ask(ask: model::Ask) -> Out {
    Out::Ask(PanelRequest::Intent {
        intent: ask.intent,
        args: ask.args,
    })
}

/// Движение модели для движения списка хоста. `page` — число строк, которые видно.
#[must_use]
pub fn step_of(step: ListMove, page: usize) -> Option<Move> {
    match step {
        ListMove::Down => Some(Move::Down),
        ListMove::Up => Some(Move::Up),
        ListMove::Top => Some(Move::Top),
        ListMove::Bottom => Some(Move::Bottom),
        ListMove::PageDown => Some(Move::PageDown(page)),
        ListMove::PageUp => Some(Move::PageUp(page)),
        ListMove::Collapse | ListMove::Expand | ListMove::Activate => None,
    }
}

/// Строк в высоте списка: шаг `list.page_*`, не меньше одной.
#[must_use]
pub fn page(height: f64, row: f64) -> usize {
    if row <= 0.0 {
        return 1;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "число целых строк в неотрицательной высоте"
    )]
    let rows = ((height - CONTEXT_HEIGHT).max(0.0) / row).floor() as usize;
    rows.max(1)
}

/// Действие раздела «Клавиши», вызванное клавишей.
#[derive(Clone, Debug, PartialEq)]
pub enum Keyed {
    /// «Записать сочетание»: намерение уходит хосту ответом на клавишу, исход приходит
    /// сообщением [`PluginView::keymap_saved`].
    Record(PanelRequest),
    /// «Убрать привязку команды»: тело отправляет намерение само и по его исходу показывает
    /// сообщение о снятии привязки команды `title`.
    Unbind {
        request: PanelRequest,
        title: String,
    },
    /// Ввод в поле «Найти команду».
    Find,
    /// Содержимое раздела не видно или строки нет.
    NotApplicable,
}

/// Чистое ядро вида: модель, курсор, обстановка из проекций, фильтр и сообщение раздела.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub model: Model,
    pub shown: Shown,
    pub facts: Facts,
    pub filter: String,
    pub notice: Notice,
}

impl Screen {
    #[must_use]
    pub fn new(model: Model, state: State, facts: Facts) -> Screen {
        Screen {
            model,
            shown: Shown::new(state),
            facts,
            filter: String::new(),
            notice: Notice::default(),
        }
    }

    /// Что показать при раскладке `layout`; `narrow` — класс размера `Narrow`.
    #[must_use]
    pub fn face(&self, layout: Layout, narrow: bool) -> Face {
        let state = self.shown.cursor();
        let notice = (state.section == SectionId::Keys)
            .then(|| self.notice.text().map(str::to_owned))
            .flatten();
        Face {
            layout,
            narrow,
            sections: self.model.sections(&state, &self.filter),
            rows: self.model.rows(&state, &self.facts, &self.filter),
            notice,
            state,
        }
    }

    /// Курсор, который показывает тело, ушёл из раздела «Клавиши»: сообщение раздела снято.
    pub fn settle_notice(&mut self) {
        let cursor = self.cursor();
        self.notice.cursor(&cursor);
    }

    /// Новые строки редактора клавиш. `false` — снимок прежний: тело не будится, сообщение
    /// остаётся.
    pub fn set_keymap(&mut self, keymap: &KeymapProjection) -> bool {
        if self.facts.keymap == *keymap {
            return false;
        }
        let before = std::mem::replace(&mut self.facts.keymap, keymap.clone());
        self.notice.keymap(&before, keymap);
        true
    }

    /// Исход записи сочетания: сообщение «Сохранено» с текстом хоста.
    pub fn saved(&mut self, message: &str) {
        self.notice.show(message);
    }

    /// Привязка команды `title` снята.
    pub fn unbound(&mut self, title: &str) {
        self.notice.show(unbound_notice(title));
    }

    /// «Закрыть» баннера.
    pub fn dismiss(&mut self) {
        self.notice.dismiss();
    }

    /// Ввод в поле «Найти команду»: запрос пишется курсором, курсор встаёт на первую строку выдачи.
    pub fn find(&mut self, text: &str) -> Vec<Out> {
        let cursor = self.cursor();
        if cursor.section != SectionId::Keys || cursor.query == text {
            return Vec::new();
        }
        self.write(cursor.find(text))
    }

    /// Действие раздела «Клавиши» ([`model::keys_action`]) при раскладке `layout`; `None` у
    /// `layout` — тело ещё не показано. Чужое действие — `None`.
    #[must_use]
    pub fn key(&self, action: &str, layout: Option<&Layout>) -> Option<Keyed> {
        if !model::keys_action(action) {
            return None;
        }
        let Some(layout) = layout else {
            return Some(Keyed::NotApplicable);
        };
        let cursor = self.cursor();
        let Some(command) = KeyCommand::of(action) else {
            return Some(if self.model.keys_visible(&cursor, layout) {
                Keyed::Find
            } else {
                Keyed::NotApplicable
            });
        };
        let Some(asked) = self
            .model
            .key_ask(&cursor, &self.facts, &self.filter, layout, command)
        else {
            return Some(Keyed::NotApplicable);
        };
        let request = PanelRequest::Intent {
            intent: asked.ask.intent,
            args: asked.ask.args,
        };
        Some(match command {
            KeyCommand::Record => Keyed::Record(request),
            KeyCommand::Unbind => Keyed::Unbind {
                request,
                title: asked.title,
            },
        })
    }

    fn cursor(&self) -> State {
        self.shown.cursor()
    }

    fn write(&mut self, next: State) -> Vec<Out> {
        if next == self.cursor() {
            return Vec::new();
        }
        let args = next.cursor_args();
        self.shown.push(next);
        vec![Out::Cursor(command(CURSOR, args))]
    }

    /// Открыть раздел: курсор в его содержимом, фильтр снят (прототип: `navigate`).
    fn open(&mut self, section: SectionId) -> Vec<Out> {
        self.filter.clear();
        let cursor = self.cursor();
        let next = cursor.open(section);
        if next == cursor {
            return Vec::new();
        }
        self.shown.push(next);
        vec![Out::Cursor(command(SECTION, json!({"id": section.id()})))]
    }

    /// К разделам: из содержимого, фильтр снят (прототип: действие `back`).
    fn back(&mut self) -> Vec<Out> {
        let cursor = self.cursor();
        if cursor.area != Area::Content {
            return Vec::new();
        }
        self.filter.clear();
        self.shown.push(cursor.back());
        vec![Out::Cursor(command(BACK, json!({})))]
    }

    /// Намерение хоста: движения списка, `l`, `Enter`, `h` и текст фильтра.
    pub fn intent(&mut self, intent: &ViewIntent, page: usize) -> Vec<Out> {
        let cursor = self.cursor();
        match intent {
            ViewIntent::Filter { text } => {
                if *text == self.filter {
                    return Vec::new();
                }
                text.clone_into(&mut self.filter);
                let next = self.model.refilter(&cursor, &self.facts, &self.filter);
                self.write(next)
            }
            ViewIntent::List(ListMove::Collapse) => self.back(),
            ViewIntent::List(ListMove::Expand | ListMove::Activate) => {
                match self.model.activate(&cursor, &self.facts, &self.filter) {
                    Activation::Cursor(next) => self.open(next.section),
                    Activation::Ask(row) => vec![ask(row)],
                    Activation::Nothing => Vec::new(),
                }
            }
            ViewIntent::List(step) => match step_of(*step, page) {
                Some(step) => {
                    let next = self.model.step(&cursor, &self.facts, &self.filter, step);
                    self.write(next)
                }
                None => Vec::new(),
            },
        }
    }

    fn section(&self, id: &str) -> Option<SectionId> {
        self.model
            .all_sections()
            .into_iter()
            .find(|section| section.id() == id)
    }

    fn row(&self, id: &str) -> Option<Row> {
        self.model
            .rows(&self.cursor(), &self.facts, &self.filter)
            .into_iter()
            .find(|row| row.id.id() == id)
    }

    /// Щелчок по строке раздела: раздел открыт.
    pub fn press_section(&mut self, id: &str) -> Vec<Out> {
        match self.section(id) {
            Some(section) => self.open(section),
            None => Vec::new(),
        }
    }

    /// Щелчок по строке содержимого: курсор на ней, строка изменена (прототип: `activate`).
    pub fn press_row(&mut self, id: &str) -> Vec<Out> {
        let Some(row) = self.row(id) else {
            return Vec::new();
        };
        let next = State {
            area: Area::Content,
            row: Some(row.id),
            ..self.cursor()
        };
        let mut out = self.write(next);
        match row.act {
            Act::Ask(row) => out.push(ask(row)),
            Act::Open(section) => out.extend(self.open(section)),
        }
        out
    }

    /// Нажатие переключателя или радио-кнопки строки `id`: строка изменена, курсор не двигается.
    pub fn toggle_row(&mut self, id: &str) -> Vec<Out> {
        match self.row(id) {
            Some(Row {
                control: Some(_),
                act: Act::Ask(row),
                ..
            }) => vec![ask(row)],
            Some(_) | None => Vec::new(),
        }
    }

    /// Фильтр снят: открытие раздела и повторное открытие с разделом. Запрос поля остаётся.
    pub fn clear_filter(&mut self) {
        self.filter.clear();
    }

    /// «Сбросить фильтр»: снят и фильтр, и запрос поля «Найти команду» (прототип: `clearFilter`).
    pub fn reset_filter(&mut self) -> Vec<Out> {
        self.filter.clear();
        let cursor = self.cursor();
        if cursor.section == SectionId::Keys && !cursor.query.is_empty() {
            self.write(cursor.find(""))
        } else {
            Vec::new()
        }
    }

    /// Обстановка сменилась: строка под курсором могла уйти.
    pub fn refacts(&mut self) -> Vec<Out> {
        let next = self
            .model
            .refilter(&self.cursor(), &self.facts, &self.filter);
        self.write(next)
    }

    /// `args` действия манифеста, вызванного клавишей без своих `args`.
    #[must_use]
    pub fn resolve(&self, action: &str) -> Option<Value> {
        let cursor = self.cursor();
        match action {
            BACK => Some(json!({})),
            SECTION => Some(json!({"id": cursor.section.id()})),
            CURSOR => Some(cursor.cursor_args()),
            _ => None,
        }
    }
}

/// Что показывает тело при раскладке.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub layout: Layout,
    /// Класс размера `Narrow`: строка раздела показывает «К разделам» (прототип: `geo.size ===
    /// 'Narrow'`).
    pub narrow: bool,
    pub state: State,
    /// Разделы списка после фильтра.
    pub sections: Vec<SectionId>,
    /// Строки содержимого после фильтра.
    pub rows: Vec<Row>,
    /// Сообщение раздела «Клавиши»: баннер «Сохранено» над полем.
    pub notice: Option<String>,
}

fn item_row(row: &Row) -> ItemRow {
    ItemRow {
        id: row.id.id(),
        check: None,
        icon: row.icon.clone(),
        title: row.title.clone(),
        sub: row.sub.clone(),
        count: None,
        actions: Vec::new(),
        dim: false,
        control: row.control.map(|control| match control {
            Control::Toggle(on) => ItemControl::Toggle(on),
            Control::Radio(on) => ItemControl::Radio(on),
        }),
        keys: row.keys.clone().map(ItemKeys::of),
    }
}

fn empty_card(title: &str) -> EmptyCard {
    EmptyCard {
        icon: None,
        title: title.to_owned(),
        hint: String::new(),
        actions: vec![EmptyAction {
            title: CLEAR_FILTER.to_owned(),
            keys: Vec::new(),
            unavailable: None,
            primary: false,
        }],
    }
}

/// Пустая выдача списка разделов.
#[must_use]
pub fn sections_empty_card() -> EmptyCard {
    empty_card(NO_SECTION)
}

/// Пустая выдача содержимого раздела.
#[must_use]
pub fn content_empty_card() -> EmptyCard {
    empty_card(NO_ROWS)
}

fn title_bar(label: &str, right: Vec<ContextItem>) -> ContextBarState {
    ContextBarState {
        label: label.to_owned(),
        left: vec![ContextItem::Text {
            key: "title".to_owned(),
            text: label.to_owned(),
            strong: false,
        }],
        right,
    }
}

impl Face {
    /// Список разделов виден: в колонках всегда, вглубь — когда курсор в списке.
    #[must_use]
    pub fn shows_sections(&self) -> bool {
        self.layout.columns.is_some() || self.state.area == Area::List
    }

    /// Содержимое раздела видно: в колонках всегда, вглубь — когда курсор в содержимом.
    #[must_use]
    pub fn shows_content(&self) -> bool {
        self.layout.columns.is_some() || self.state.area == Area::Content
    }

    /// Поле «Найти команду» над строками: раздел «Клавиши» и его содержимое видно.
    #[must_use]
    pub fn query(&self) -> bool {
        self.state.section == SectionId::Keys && self.shows_content()
    }

    /// Баннер «Сохранено» над полем.
    #[must_use]
    pub fn banner_state(&self) -> Option<BannerState> {
        let text = self.notice.as_ref().filter(|_| self.query())?;
        Some(notice_banner(Some(text.clone())))
    }

    /// Поле «Найти команду» с запросом курсора.
    #[must_use]
    pub fn field_state(&self) -> TextFieldState {
        TextFieldState {
            value: self.state.query.clone(),
            placeholder: QUERY_PLACEHOLDER.to_owned(),
            editable: true,
        }
    }

    /// Пояснение и предпросмотр под строками раздела «Оформление».
    #[must_use]
    pub fn extras(&self) -> bool {
        self.state.section == SectionId::Appearance && !self.rows.is_empty()
    }

    /// Место под подпись у строк содержимого: высота одна на весь список.
    #[must_use]
    pub fn content_sub(&self) -> bool {
        self.rows.iter().any(|row| row.sub.is_some())
    }

    /// Список разделов: раздел курсора отмечен всегда (прототип: `on` у раздела, `quiet` вне
    /// списка), строки обычной высоты без подписи.
    #[must_use]
    pub fn sections_state(&self) -> ItemListState {
        ItemListState {
            label: SECTIONS_TITLE.to_owned(),
            rows: self
                .sections
                .iter()
                .map(|section| ItemRow {
                    id: section.id().to_owned(),
                    check: None,
                    icon: Some(section.icon().to_owned()),
                    title: section.title().to_owned(),
                    sub: None,
                    count: None,
                    actions: Vec::new(),
                    dim: false,
                    control: None,
                    keys: None,
                })
                .collect(),
            selected: self
                .sections
                .contains(&self.state.section)
                .then(|| self.state.section.id().to_owned()),
            height: RowHeight {
                tall: false,
                sub: false,
            },
        }
    }

    /// Строки раздела: курсор строки виден, только когда курсор в содержимом; высокие строки вне
    /// `ShortBar`.
    #[must_use]
    pub fn content_state(&self) -> ItemListState {
        let selected = (self.state.area == Area::Content)
            .then(|| Model::row_at(&self.state, &self.rows))
            .flatten()
            .map(|at| self.rows[at].id.id());
        ItemListState {
            label: self.state.section.title().to_owned(),
            rows: self.rows.iter().map(item_row).collect(),
            selected,
            height: RowHeight {
                tall: self.layout.tall,
                sub: self.content_sub(),
            },
        }
    }

    /// Строка контекста над списком разделов (`K.ctx('Разделы')`).
    #[must_use]
    pub fn sections_bar(&self) -> ContextBarState {
        title_bar(SECTIONS_TITLE, Vec::new())
    }

    /// Строка контекста раздела: название и в классе `Narrow` плоская малая кнопка «К разделам».
    #[must_use]
    pub fn content_bar(&self) -> ContextBarState {
        let back = self.narrow.then(|| ContextItem::Named {
            key: "back".to_owned(),
            button: BarButton {
                id: BACK_BUTTON.to_owned(),
                title: TO_SECTIONS.to_owned(),
                icon: None,
                kind: ButtonKind::Flat,
                keys: Vec::new(),
                tip: String::new(),
            },
        });
        title_bar(self.state.section.title(), back.into_iter().collect())
    }
}

/// Баннер «Сохранено» с текстом `text` и кнопкой «Закрыть» (`settings.js:240`).
#[must_use]
pub fn notice_banner(text: Option<String>) -> BannerState {
    BannerState {
        tone: BannerTone::Ok,
        title: NOTICE_TITLE.to_owned(),
        text,
        actions: vec![BarButton {
            id: DISMISS_BUTTON.to_owned(),
            title: NOTICE_DISMISS.to_owned(),
            icon: None,
            kind: ButtonKind::Plain,
            keys: Vec::new(),
            tip: String::new(),
        }],
    }
}

/// Строка предпросмотра: всегда под курсором.
#[must_use]
pub fn preview_state() -> ItemListState {
    ItemListState {
        label: PREVIEW_TITLE.to_owned(),
        rows: vec![ItemRow {
            id: PREVIEW_ID.to_owned(),
            check: None,
            icon: None,
            title: PREVIEW_ROW.to_owned(),
            sub: Some(PREVIEW_SUB.to_owned()),
            count: None,
            actions: Vec::new(),
            dim: false,
            control: None,
            keys: None,
        }],
        selected: Some(PREVIEW_ID.to_owned()),
        height: RowHeight {
            tall: false,
            sub: true,
        },
    }
}

/// Высоты частей по теме.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heights {
    pub content_row: f64,
    pub preview_row: f64,
    pub note: f64,
    pub section: f64,
    /// Пустая выдача: блок без значка и пояснения с одной кнопкой «Сбросить фильтр».
    pub empty: f64,
    /// Подпись поля «Найти команду».
    pub label: f64,
    /// Поле «Найти команду»: высоту даёт тема ([`text_field_height`]).
    pub field: f64,
    /// Баннер «Сохранено» шириной содержимого: высоту меряет баннер.
    pub banner: f64,
}

impl Heights {
    /// Высоты при межстрочных интервалах `lines` для строк содержимого `face`. Поле и баннер
    /// меряет вид и ставит сам.
    #[must_use]
    pub fn of(lines: OverviewLines, face: &Face) -> Heights {
        Heights {
            content_row: item_list_row_height(lines, face.content_state().height),
            preview_row: item_list_row_height(lines, preview_state().height),
            note: caption_height(CaptionKind::Note, lines),
            section: caption_height(CaptionKind::Section, lines),
            empty: empty_block_height(false, lines.body, None, 1),
            label: caption_height(CaptionKind::Label, lines),
            field: 0.0,
            banner: 0.0,
        }
    }

    /// Высота блока «Найти команду»: поле `.pad`, подпись с полями и поле.
    #[must_use]
    pub fn query_block(&self) -> f64 {
        2.0 * QUERY_PAD + QUERY_LABEL_TOP + self.label + self.field + QUERY_LABEL_BOTTOM
    }
}

/// Межстрочные интервалы темы.
#[must_use]
pub fn lines(theme: &AppTheme) -> OverviewLines {
    OverviewLines {
        body: theme.metrics.line_height.body,
        caption: theme.metrics.line_height.caption,
        row: theme.metrics.row,
    }
}

/// Кадры частей тела в точках с началом сверху слева. `None` — часть скрыта.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frames {
    pub sections_bar: Option<Frame>,
    pub sections: Option<Frame>,
    pub sections_empty: Option<Frame>,
    /// Линия колонок (`.div-v`).
    pub divider: Option<Frame>,
    pub content_bar: Option<Frame>,
    /// Баннер «Сохранено» раздела «Клавиши».
    pub banner: Option<Frame>,
    /// Подпись и поле «Найти команду».
    pub query_label: Option<Frame>,
    pub query_field: Option<Frame>,
    pub content: Option<Frame>,
    pub content_empty: Option<Frame>,
    pub note: Option<Frame>,
    pub preview_title: Option<Frame>,
    /// Строка плашек `.pad`: плашки стоят в ней с полем [`PREVIEW_PAD`].
    pub chips: Option<Frame>,
    pub preview_row: Option<Frame>,
}

/// Колонка разделов и начало содержимого в теле шириной `width`: в колонках — ширина колонки
/// раскладки и линия, вглубь — вся ширина и ноль.
#[must_use]
pub fn columns(face: &Face, width: f64) -> (f64, f64) {
    let width = width.max(0.0);
    match face.layout.columns {
        Some(column) => {
            let column = column.min(width);
            (column, (column + DIVIDER).min(width))
        }
        None => (width, 0.0),
    }
}

/// Раскладка тела шириной `width` и высотой `height`: колонка разделов шириной колонки раскладки,
/// линия и содержимое рядом, вглубь — одна колонка во всю ширину. В колонке строка контекста
/// сверху, под ней список или пустая выдача; в «Оформлении» под строками — пояснение, заголовок
/// предпросмотра, плашки и строка в фокусе, если помещаются; в «Клавишах» над строками — баннер
/// «Сохранено», если он есть, и блок «Найти команду».
#[must_use]
pub fn frames(face: &Face, heights: Heights, width: f64, height: f64) -> Frames {
    let width = width.max(0.0);
    let height = height.max(0.0);
    let bar = CONTEXT_HEIGHT.min(height);
    let room = height - bar;
    let (column, content_x) = columns(face, width);
    let mut frames = Frames::default();
    if face.shows_sections() {
        frames.sections_bar = Some(Frame::new(0.0, 0.0, column, bar));
        // Пустая выдача стоит от верха места своей высотой, как `.empty` в прокрутке прототипа.
        if face.sections.is_empty() {
            frames.sections_empty = Some(Frame::new(0.0, bar, column, heights.empty.min(room)));
        } else {
            frames.sections = Some(Frame::new(0.0, bar, column, room));
        }
    }
    if face.layout.columns.is_some() {
        frames.divider = Some(Frame::new(column, 0.0, content_x - column, height));
    }
    if face.shows_content() {
        let content_width = width - content_x;
        frames.content_bar = Some(Frame::new(content_x, 0.0, content_width, bar));
        let mut top = bar;
        if face.banner_state().is_some() {
            let banner = heights.banner.min(height - top);
            frames.banner = Some(Frame::new(content_x, top, content_width, banner));
            top += banner;
        }
        if face.query() {
            let inner = (content_width - 2.0 * QUERY_PAD).max(0.0);
            let label = top + QUERY_PAD + QUERY_LABEL_TOP;
            frames.query_label = Some(Frame::new(
                content_x + QUERY_PAD,
                label,
                inner,
                heights.label,
            ));
            frames.query_field = Some(Frame::new(
                content_x + QUERY_PAD,
                label + heights.label,
                inner,
                heights.field,
            ));
            top = (top + heights.query_block()).min(height);
        }
        let room = height - top;
        if face.rows.is_empty() {
            frames.content_empty = Some(Frame::new(
                content_x,
                top,
                content_width,
                heights.empty.min(room),
            ));
        } else if face.extras() {
            #[expect(clippy::cast_precision_loss, reason = "строк раздела единицы")]
            let rows = face.rows.len() as f64 * heights.content_row;
            // Строки важнее пояснения и предпросмотра: в низкой части они не сжимаются, а то, что
            // под ними не помещается целиком, скрыто. Предпросмотр — один блок.
            let list = rows.min(room);
            frames.content = Some(Frame::new(content_x, bar, content_width, list));
            let place = |y: f64, height: f64| Frame::new(content_x, y, content_width, height);
            let mut y = bar + list;
            if y + heights.note <= height {
                frames.note = Some(place(y, heights.note));
                y += heights.note;
                let title = y + SECTION_MARGIN;
                let chips = title + heights.section;
                let row = chips + 2.0 * PREVIEW_PAD + CHIP_HEIGHT;
                if row + heights.preview_row <= height {
                    frames.preview_title = Some(place(title, heights.section));
                    frames.chips = Some(place(chips, 2.0 * PREVIEW_PAD + CHIP_HEIGHT));
                    frames.preview_row = Some(place(row, heights.preview_row));
                }
            }
        } else {
            frames.content = Some(Frame::new(content_x, top, content_width, room));
        }
    }
    frames
}

/// Кадры плашек шириной `widths` в строке плашек `band`.
#[must_use]
pub fn chip_frames(band: Frame, widths: &[f64]) -> Vec<Frame> {
    let mut x = band.x + PREVIEW_PAD;
    widths
        .iter()
        .map(|&width| {
            let frame = Frame::new(x, band.y + PREVIEW_PAD, width, CHIP_HEIGHT);
            x += width + CHIP_GAP;
            frame
        })
        .collect()
}

/// Ключ строки `<base>.row.<n>…` со сдвигом номера на `offset`: строки тела считаются одним счётом
/// сверху вниз через колонки. Чужой ключ — `None`.
#[must_use]
pub fn shift_row_key(key: &str, base: &str, offset: usize) -> Option<String> {
    let rest = key.strip_prefix(base)?.strip_prefix(".row.")?;
    let (number, tail) = match rest.find('.') {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    let number: usize = number.parse().ok()?;
    Some(format!("{base}.row.{}{tail}", number + offset))
}

fn shift_rows(nodes: &mut [InspectNode], base: Option<&str>, offset: usize) {
    let Some(base) = base else {
        return;
    };
    if offset == 0 {
        return;
    }
    for node in nodes {
        if let Some(shifted) = node
            .ck
            .as_deref()
            .and_then(|key| shift_row_key(key, base, offset))
        {
            node.ck = Some(shifted);
        }
    }
}

/// Ответ вида на намерение хоста. Плагин объявил `list_keys` и `filter`: вид принимает каждое
/// движение списка и текст фильтра в любой зоне, в том числе когда менять нечего.
#[must_use]
pub fn handled(intent: &ViewIntent) -> Handled {
    match intent {
        ViewIntent::List(_) | ViewIntent::Filter { .. } => Handled::Yes,
    }
}

fn parse(state: &Value) -> Option<State> {
    State::deserialize(state).ok()
}

/// Компоненты тела. Каждый строится один раз и служит всем представлениям.
struct Parts {
    root: Surface,
    sections_bar: ContextBar,
    sections: ItemList,
    sections_empty: EmptyState,
    divider: Rule,
    content_bar: ContextBar,
    banner: Banner,
    query_label: Caption,
    query: TextField,
    content: ItemList,
    content_empty: EmptyState,
    note: Caption,
    preview_title: Caption,
    chips: Vec<Chip>,
    preview: ItemList,
}

/// Часть тела, которую делят вид, обработчики компонентов и исходы запросов.
struct Shared {
    parts: Parts,
    screen: RefCell<Screen>,
    geometry: Cell<Option<Geometry>>,
    theme: Cell<AppTheme>,
    placed: Cell<Option<Frames>>,
    face: RefCell<Option<Face>>,
    sink: PanelSink,
    outbox: RefCell<Outbox>,
    me: Weak<Shared>,
}

/// Откуда пришло намерение компонента.
#[derive(Clone, Copy, Debug)]
enum Source {
    Sections,
    Content,
}

impl Shared {
    /// Строк на страницу: высота показанного списка области курсора, вместе с местом под полем и
    /// баннером.
    fn page(&self) -> usize {
        let Some(geometry) = self.geometry.get() else {
            return 1;
        };
        let face = self.face.borrow();
        let content = face
            .as_ref()
            .is_some_and(|face| face.state.area == Area::Content);
        let row = match face.as_ref() {
            Some(face) if content => Heights::of(lines(&self.theme.get()), face).content_row,
            Some(_) | None => self.parts.sections.row_height(),
        };
        let list = self
            .placed
            .get()
            .and_then(|placed| {
                if content {
                    placed.content
                } else {
                    placed.sections
                }
            })
            .map_or(geometry.height, |list| list.height + CONTEXT_HEIGHT);
        page(list, row)
    }

    /// Части получают состояние ядра и встают по раскладке.
    fn show(&self) {
        let Some(geometry) = self.geometry.get() else {
            return;
        };
        let layout = model::layout(&geometry);
        let face = {
            let mut screen = self.screen.borrow_mut();
            screen.settle_notice();
            screen.face(layout, geometry.size == SizeClass::Narrow)
        };
        let parts = &self.parts;
        parts.sections.set_state(&face.sections_state());
        parts.content.set_state(&face.content_state());
        parts.sections_bar.set_state(face.sections_bar());
        parts.content_bar.set_state(face.content_bar());
        parts.query.set_state(face.field_state());
        let theme = self.theme.get();
        let mut heights = Heights::of(lines(&theme), &face);
        heights.field = text_field_height(&theme);
        if let Some(banner) = face.banner_state() {
            parts.banner.set_state(&banner);
            let (_, content_x) = columns(&face, geometry.width);
            heights.banner = parts.banner.height((geometry.width - content_x).max(0.0));
        }
        let placed = frames(&face, heights, geometry.width, geometry.height);
        *self.face.borrow_mut() = Some(face);
        self.layout(placed);
    }

    fn layout(&self, placed: Frames) {
        let parts = &self.parts;
        parts.sections_bar.set_hidden(placed.sections_bar.is_none());
        parts.sections.set_hidden(placed.sections.is_none());
        parts
            .sections_empty
            .set_hidden(placed.sections_empty.is_none());
        parts.divider.set_hidden(placed.divider.is_none());
        parts.content_bar.set_hidden(placed.content_bar.is_none());
        parts.banner.set_hidden(placed.banner.is_none());
        parts.query_label.set_hidden(placed.query_label.is_none());
        parts.query.set_hidden(placed.query_field.is_none());
        parts.content.set_hidden(placed.content.is_none());
        parts
            .content_empty
            .set_hidden(placed.content_empty.is_none());
        parts.note.set_hidden(placed.note.is_none());
        parts
            .preview_title
            .set_hidden(placed.preview_title.is_none());
        for chip in &parts.chips {
            chip.set_hidden(placed.chips.is_none());
        }
        parts.preview.set_hidden(placed.preview_row.is_none());
        let before = self.placed.replace(Some(placed));
        if before == Some(placed) {
            return;
        }
        let none = Frame::new(0.0, 0.0, 0.0, 0.0);
        let root = &parts.root;
        root.place(&parts.sections_bar, placed.sections_bar.unwrap_or(none));
        root.place(&parts.sections, placed.sections.unwrap_or(none));
        root.place(&parts.sections_empty, placed.sections_empty.unwrap_or(none));
        root.place(&parts.divider, placed.divider.unwrap_or(none));
        root.place(&parts.content_bar, placed.content_bar.unwrap_or(none));
        root.place(&parts.banner, placed.banner.unwrap_or(none));
        parts
            .query_label
            .place(root, placed.query_label.unwrap_or(none));
        // Повторная постановка заново вставляет вид в подложку и снимает ввод с поля: ввод меняет
        // строки и баннер под полем, а не само поле.
        if before.map(|before| before.query_field) != Some(placed.query_field) {
            root.place(&parts.query, placed.query_field.unwrap_or(none));
        }
        root.place(&parts.content, placed.content.unwrap_or(none));
        root.place(&parts.content_empty, placed.content_empty.unwrap_or(none));
        parts.note.place(root, placed.note.unwrap_or(none));
        parts
            .preview_title
            .place(root, placed.preview_title.unwrap_or(none));
        let widths: Vec<f64> = parts.chips.iter().map(Chip::width).collect();
        let chips = chip_frames(placed.chips.unwrap_or(none), &widths);
        for (chip, frame) in parts.chips.iter().zip(chips) {
            root.place(chip, placed.chips.map_or(none, |_| frame));
        }
        root.place(&parts.preview, placed.preview_row.unwrap_or(none));
    }

    /// Запросы уходят хосту после того, как тело показало свой курсор: исход может прийти раньше,
    /// чем вернётся отправка. Порядок держит [`Outbox`].
    fn send(&self, outs: Vec<Out>) {
        self.show();
        for out in outs {
            let posted = self.outbox.borrow_mut().post(out);
            match posted {
                Some(Out::Cursor(request)) => {
                    let me = self.me.clone();
                    self.sink.send(
                        request,
                        Box::new(move |outcome| {
                            if let Some(shared) = me.upgrade() {
                                shared.screen.borrow_mut().shown.done(outcome.is_ok());
                                shared.show();
                                let held = shared.outbox.borrow_mut().settle();
                                for request in held {
                                    shared.sink.send(request, Box::new(|_| {}));
                                }
                            }
                        }),
                    );
                }
                Some(Out::Ask(request)) => self.sink.send(request, Box::new(|_| {})),
                None => {}
            }
        }
    }

    fn item_intent(&self, source: Source, intent: ItemIntent) {
        let outs = {
            let mut screen = self.screen.borrow_mut();
            match (source, intent) {
                (Source::Sections, ItemIntent::Select { id } | ItemIntent::Activate { id }) => {
                    screen.press_section(&id)
                }
                (Source::Content, ItemIntent::Select { id } | ItemIntent::Activate { id }) => {
                    screen.press_row(&id)
                }
                (Source::Content, ItemIntent::Toggle { id }) => screen.toggle_row(&id),
                (Source::Content, ItemIntent::Cancel) => {
                    screen.intent(&ViewIntent::List(ListMove::Collapse), 1)
                }
                // Строки разделов без флажков, контролов и кнопок, `Esc` в списке разделов
                // идти некуда; флажков и кнопок у строк содержимого нет.
                (
                    Source::Sections,
                    ItemIntent::Cancel
                    | ItemIntent::Check { .. }
                    | ItemIntent::Action { .. }
                    | ItemIntent::Toggle { .. },
                )
                | (Source::Content, ItemIntent::Check { .. } | ItemIntent::Action { .. }) => {
                    Vec::new()
                }
            }
        };
        self.send(outs);
    }

    /// Запрос, исход которого нужен телу, уходит в вызове клавиши ([`Outbox::direct`]). Исход
    /// записи курсора, который он вытеснил, считается принятым: данные панели с ним ещё придут, а
    /// чужие снимут свои записи, как после принятой. `done` получает исход, придержанные намерения
    /// уходят после него.
    fn send_direct(&self, request: PanelRequest, done: impl FnOnce(&Shared, bool) + 'static) {
        if self.outbox.borrow_mut().direct() {
            self.screen.borrow_mut().shown.done(true);
        }
        let me = self.me.clone();
        self.sink.send(
            request,
            Box::new(move |outcome| {
                if let Some(shared) = me.upgrade() {
                    done(&shared, matches!(outcome, Ok(Answer::Done)));
                    let held = shared.outbox.borrow_mut().settle();
                    for request in held {
                        shared.sink.send(request, Box::new(|_| {}));
                    }
                }
            }),
        );
    }

    /// Ввод в поле «Найти команду». `Esc` возвращает Навигацию к списку, запрос остаётся;
    /// `Enter` поле не покидает (прототип: `Enter` поля — вводу).
    fn field_intent(&self, intent: TextFieldIntent) {
        match intent {
            TextFieldIntent::Changed(text) => {
                let outs = self.screen.borrow_mut().find(&text);
                self.send(outs);
            }
            TextFieldIntent::Cancelled => {
                self.parts.query.resign_focus();
            }
            TextFieldIntent::Submitted(_) => {}
        }
    }

    fn banner_press(&self, id: &str) {
        if id != DISMISS_BUTTON {
            return;
        }
        self.screen.borrow_mut().dismiss();
        self.show();
    }

    fn bar_press(&self, id: &str) {
        if id != BACK_BUTTON {
            return;
        }
        let outs = self
            .screen
            .borrow_mut()
            .intent(&ViewIntent::List(ListMove::Collapse), 1);
        self.send(outs);
    }

    fn reset_filter(&self) {
        let outs = self.screen.borrow_mut().reset_filter();
        self.send(outs);
    }

    fn refacts(&self) {
        let outs = self.screen.borrow_mut().refacts();
        self.send(outs);
    }
}

struct SettingsView {
    shared: Rc<Shared>,
}

impl SettingsView {
    fn new(ctx: &ViewCtx<'_>, model: Model, state: &Value) -> SettingsView {
        // Хост строит тело только для панели в `ready`, её данные разобраны моделью.
        let state = parse(state).unwrap_or_else(|| State::list(SectionId::General));
        let facts = Facts {
            settings: *ctx.settings,
            zones: *ctx.zones,
            workbench: model::workbench_label(ctx.projections),
            keymap: ctx.keymap.clone(),
        };
        let app = *ctx.app;
        let theme = ctx.theme;
        let root = Surface::new(
            ctx.app,
            theme,
            SurfaceSpec {
                fill: SurfaceFill::Panel,
                line: false,
                radius: SurfaceRadius::None,
                layer: FocusLayer::Plain,
            },
        );
        let shared = Rc::new_cyclic(|weak: &Weak<Shared>| {
            // Компоненты зовут обработчик изнутри AppKit и менять себя синхронно не дают: нажатие
            // исполняется следующим блоком цикла главного потока.
            let list = |source: Source| {
                let weak = weak.clone();
                ItemList::new(ctx.app, theme, move |intent| {
                    let weak = weak.clone();
                    app.perform_in_loop(move |_| {
                        if let Some(shared) = weak.upgrade() {
                            shared.item_intent(source, intent);
                        }
                    });
                })
            };
            let empty = |card: EmptyCard| {
                let weak = weak.clone();
                EmptyState::new(ctx.app, theme, card, move |_| {
                    let weak = weak.clone();
                    app.perform_in_loop(move |_| {
                        if let Some(shared) = weak.upgrade() {
                            shared.reset_filter();
                        }
                    });
                })
            };
            let bar = || {
                let weak = weak.clone();
                ContextBar::new(
                    ctx.app,
                    theme,
                    ContextBarState::default(),
                    move |ContextBarIntent::Press { id }| {
                        let weak = weak.clone();
                        app.perform_in_loop(move |_| {
                            if let Some(shared) = weak.upgrade() {
                                shared.bar_press(&id);
                            }
                        });
                    },
                )
            };
            let preview = ItemList::new(ctx.app, theme, |_| {});
            preview.set_state(&preview_state());
            let banner = {
                let weak = weak.clone();
                Banner::new(
                    ctx.app,
                    theme,
                    notice_banner(None),
                    move |BannerIntent::Press { id }| {
                        let weak = weak.clone();
                        app.perform_in_loop(move |_| {
                            if let Some(shared) = weak.upgrade() {
                                shared.banner_press(&id);
                            }
                        });
                    },
                )
            };
            // Ввод следует полю сразу: значение, которое показывает поле, — запрос курсора, и
            // отложенная запись перебила бы набранное после неё. Уход из поля — следующим блоком.
            let query = {
                let weak = weak.clone();
                TextField::labelled(
                    ctx.app,
                    theme,
                    TextFieldState {
                        value: state.query.clone(),
                        placeholder: QUERY_PLACEHOLDER.to_owned(),
                        editable: true,
                    },
                    QUERY_LABEL,
                    move |intent| match intent {
                        TextFieldIntent::Changed(_) => {
                            if let Some(shared) = weak.upgrade() {
                                shared.field_intent(intent);
                            }
                        }
                        TextFieldIntent::Submitted(_) | TextFieldIntent::Cancelled => {
                            let weak = weak.clone();
                            app.perform_in_loop(move |_| {
                                if let Some(shared) = weak.upgrade() {
                                    shared.field_intent(intent);
                                }
                            });
                        }
                    },
                )
            };
            let parts = Parts {
                sections_bar: bar(),
                sections: list(Source::Sections),
                sections_empty: empty(sections_empty_card()),
                divider: Rule::new(ctx.app, theme),
                content_bar: bar(),
                banner,
                query_label: Caption::new(ctx.app, theme, CaptionKind::Label, QUERY_LABEL),
                query,
                content: list(Source::Content),
                content_empty: empty(content_empty_card()),
                note: Caption::new(ctx.app, theme, CaptionKind::Note, APPEARANCE_NOTE),
                preview_title: Caption::new(ctx.app, theme, CaptionKind::Section, PREVIEW_TITLE),
                chips: PREVIEW_CHIPS
                    .iter()
                    .map(|(text, tone)| Chip::new(ctx.app, theme, text, *tone))
                    .collect(),
                preview,
                root,
            };
            for list in [&parts.sections, &parts.content, &parts.preview] {
                list.set_motion(ctx.motion);
            }
            Shared {
                parts,
                screen: RefCell::new(Screen::new(model, state.clone(), facts)),
                geometry: Cell::new(None),
                theme: Cell::new(*theme),
                placed: Cell::new(None),
                face: RefCell::new(None),
                sink: ctx.sink.clone(),
                outbox: RefCell::new(Outbox::default()),
                me: weak.clone(),
            }
        });
        // До первого представления части стоят в подложке скрытыми.
        shared.layout(Frames::default());
        SettingsView { shared }
    }
}

impl PluginView for SettingsView {
    fn body(&self) -> Piece<'_> {
        Piece::from(&self.shared.parts.root)
    }

    /// Раскладка — по геометрии ([`model::layout`]), область вглубь — по курсору тела: открытие
    /// раздела не ждёт данных панели. Перенос панели тело не пересобирает.
    fn adapt(&mut self, geometry: &Geometry, _presentation: &Presentation) {
        self.shared.geometry.set(Some(*geometry));
        self.shared.show();
    }

    fn update(&mut self, state: &Value) {
        let Some(state) = parse(state) else {
            return;
        };
        let changed = self.shared.screen.borrow_mut().shown.update(state);
        if changed {
            self.shared.show();
        }
    }

    fn project(&mut self, projections: &Projections) {
        self.shared.screen.borrow_mut().facts.workbench = model::workbench_label(projections);
        self.shared.refacts();
    }

    fn settings(&mut self, settings: &SettingsProjection) {
        self.shared.screen.borrow_mut().facts.settings = *settings;
        self.shared.refacts();
    }

    fn zones(&mut self, zones: &ZonesProjection) {
        self.shared.screen.borrow_mut().facts.zones = *zones;
        self.shared.refacts();
    }

    /// Новые строки раздела «Клавиши»: курсор мог уйти со строки, сообщение уходит со следующим
    /// изменением таблицы. Повтор того же снимка тело не будит.
    fn keymap(&mut self, keymap: &KeymapProjection) {
        let changed = self.shared.screen.borrow_mut().set_keymap(keymap);
        if changed {
            self.shared.refacts();
        }
    }

    fn keymap_saved(&mut self, message: &str) {
        self.shared.screen.borrow_mut().saved(message);
        self.shared.show();
    }

    fn set_theme(&mut self, theme: &AppTheme) {
        let parts = &self.shared.parts;
        parts.root.set_theme(theme);
        parts.sections_bar.set_theme(theme);
        parts.sections.set_theme(theme);
        parts.sections_empty.set_theme(theme);
        parts.divider.set_theme(theme);
        parts.content_bar.set_theme(theme);
        parts.banner.set_theme(theme);
        parts.query_label.set_theme(theme);
        parts.query.set_theme(theme);
        parts.content.set_theme(theme);
        parts.content_empty.set_theme(theme);
        parts.note.set_theme(theme);
        parts.preview_title.set_theme(theme);
        for chip in &parts.chips {
            chip.set_theme(theme);
        }
        parts.preview.set_theme(theme);
        self.shared.theme.set(*theme);
        // Высоты строк и ширины плашек идут за темой.
        self.shared.placed.set(None);
        self.shared.show();
    }

    fn set_motion(&mut self, motion: Motion) {
        let parts = &self.shared.parts;
        for list in [&parts.sections, &parts.content, &parts.preview] {
            list.set_motion(motion);
        }
    }

    fn set_active(&mut self, _active: bool) {}

    fn set_focused(&mut self, _focused: bool) {}

    /// Клавиши строк ведёт хост намерениями `list.*`: списки first responder не получают. Ввод в
    /// поле «Найти команду» ставит только `i` ([`model::FIND`]): фокус панели его не начинает, иначе `Esc`
    /// поля возвращал бы ввод обратно.
    fn focus_preferred(&self) {}

    fn inspect(&self, prefix: &str) -> Vec<InspectNode> {
        self.inspect_keyed(prefix, None)
    }

    /// Ключи от ключа тела `ck`: строка контекста разделов — `toolbar` с подписью `toolbar.title`,
    /// строка раздела — `detail.toolbar` с подписью `detail.title` и кнопкой `detail.back`; строки
    /// обоих списков и строка предпросмотра — `row.<n>` одним счётом сверху вниз через колонки,
    /// плашки клавиш строки — `row.<n>.key[.<n>]`, «Не назначено» — `row.<n>.trail`; линия колонок
    /// — `divider.1`; пустая выдача области курсора — `empty`; пояснение — `note.1`, заголовок
    /// предпросмотра — `section.1`, плашки — `chip.<n>`; баннер «Сохранено» — `banner`, подпись и
    /// поле «Найти команду» — `form.label` и `form.field`.
    fn inspect_keyed(&self, prefix: &str, ck: Option<&str>) -> Vec<InspectNode> {
        let parts = &self.shared.parts;
        let parent = prefix.strip_suffix('.').unwrap_or(prefix);
        let body = format!("{prefix}body");
        let mut nodes = parts.root.inspect(&body, Some(parent));
        let (Some(placed), Some(face)) =
            (self.shared.placed.get(), self.shared.face.borrow().clone())
        else {
            return nodes;
        };
        let key = |suffix: &str| ck.map(|ck| format!("{ck}.{suffix}"));
        let id = |suffix: &str| format!("{prefix}{suffix}");
        let mut rows = 0;
        if placed.sections_bar.is_some() {
            let toolbar = key("toolbar");
            nodes.extend(parts.sections_bar.inspect_based(
                &id("sections.bar"),
                Some(&body),
                toolbar.as_deref(),
                toolbar.as_deref(),
            ));
        }
        if placed.sections.is_some() {
            nodes.extend(
                parts
                    .sections
                    .inspect_keyed_clipped(&id("sections"), Some(&body), ck),
            );
            rows = face.sections.len();
        }
        let both_empty = placed.sections_empty.is_some() && placed.content_empty.is_some();
        if placed.sections_empty.is_some() {
            let keyed = !both_empty || face.state.area == Area::List;
            nodes.extend(parts.sections_empty.inspect_keyed_at(
                &id("sections.empty"),
                Some(&body),
                keyed.then(|| key("empty")).flatten().as_deref(),
                EmptyKeyed::Place,
            ));
        }
        if placed.divider.is_some() {
            nodes.push(parts.divider.inspect_keyed(
                &id("divider"),
                Some(&body),
                key("divider.1").as_deref(),
            ));
        }
        if placed.content_bar.is_some() {
            nodes.extend(parts.content_bar.inspect_based(
                &id("content.bar"),
                Some(&body),
                key("detail.toolbar").as_deref(),
                key("detail").as_deref(),
            ));
        }
        if placed.banner.is_some() {
            nodes.extend(parts.banner.inspect_keyed(
                &id("banner"),
                Some(&body),
                key(BANNER_KEY).as_deref(),
            ));
        }
        if placed.query_label.is_some() {
            nodes.extend(parts.query_label.inspect_keyed(
                &id("query.label"),
                Some(&body),
                key(QUERY_LABEL_KEY).as_deref(),
            ));
        }
        if placed.query_field.is_some() {
            let field = id("query.field");
            let mut keyed = parts.query.inspect(&field, Some(&body));
            for node in keyed.iter_mut().filter(|node| node.id == field) {
                node.ck = key(QUERY_FIELD_KEY);
            }
            nodes.extend(keyed);
        }
        if placed.content.is_some() {
            let mut list = parts
                .content
                .inspect_keyed_clipped(&id("content"), Some(&body), ck);
            shift_rows(&mut list, ck, rows);
            nodes.extend(list);
            rows += face.rows.len();
        }
        if placed.content_empty.is_some() {
            let keyed = !both_empty || face.state.area == Area::Content;
            nodes.extend(parts.content_empty.inspect_keyed_at(
                &id("content.empty"),
                Some(&body),
                keyed.then(|| key("empty")).flatten().as_deref(),
                EmptyKeyed::Place,
            ));
        }
        if placed.note.is_some() {
            nodes.extend(parts.note.inspect_keyed(
                &id("note"),
                Some(&body),
                key("note.1").as_deref(),
            ));
        }
        if placed.preview_title.is_some() {
            nodes.extend(parts.preview_title.inspect_keyed(
                &id("preview.title"),
                Some(&body),
                key("section.1").as_deref(),
            ));
        }
        if placed.chips.is_some() {
            for (n, chip) in parts.chips.iter().enumerate() {
                nodes.extend(chip.inspect_keyed(
                    &id(&format!("preview.chip.{}", n + 1)),
                    Some(&body),
                    key(&format!("chip.{}", n + 1)).as_deref(),
                ));
            }
        }
        if placed.preview_row.is_some() {
            let mut list = parts
                .preview
                .inspect_keyed(&id("preview.row"), Some(&body), ck);
            shift_rows(&mut list, ck, rows);
            nodes.extend(list);
        }
        nodes
    }

    fn intent(&mut self, intent: &ViewIntent) -> Handled {
        let page = self.shared.page();
        let outs = self.shared.screen.borrow_mut().intent(intent, page);
        self.shared.send(outs);
        handled(intent)
    }

    /// Повторное открытие с разделом открывает его, как щелчок: фильтр снят. Сам раздел приносят
    /// данные панели.
    fn reopen(&mut self, args: &Value) {
        if args.get("section").is_some() {
            self.shared.screen.borrow_mut().clear_filter();
            self.shared.show();
        }
    }

    /// Фильтр сужает разделы в списке и строки в содержимом: фильтровать есть что в любой области.
    fn filterable(&self) -> bool {
        true
    }

    /// Фильтр снимают открытие раздела, «К разделам» и «Сбросить фильтр»: строка фильтра хоста
    /// открывается с текстом вида.
    fn filter_text(&self) -> Option<String> {
        Some(self.shared.screen.borrow().filter.clone())
    }

    fn resolve_args(&self, action: &str) -> Option<Value> {
        self.shared.screen.borrow().resolve(action)
    }

    /// Действия раздела «Клавиши»: запись уходит хосту ответом на клавишу, снятие тело отправляет
    /// само и по его исходу показывает сообщение, `i` ставит ввод в поле.
    fn key(&self, action: &str) -> Option<KeyAnswer> {
        let layout = self
            .shared
            .geometry
            .get()
            .map(|geometry| model::layout(&geometry));
        let keyed = self.shared.screen.borrow().key(action, layout.as_ref())?;
        Some(match keyed {
            Keyed::Record(request) => KeyAnswer::Request(request),
            Keyed::Unbind { request, title } => {
                self.shared.send_direct(request, move |shared, done| {
                    if done {
                        shared.screen.borrow_mut().unbound(&title);
                        shared.show();
                    }
                });
                KeyAnswer::Sent
            }
            Keyed::Find if self.shared.parts.query.focus() => KeyAnswer::Local,
            Keyed::Find | Keyed::NotApplicable => KeyAnswer::NotApplicable,
        })
    }

    fn close_view(&mut self) {}
}

#[cfg(test)]
mod tests;
