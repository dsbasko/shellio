//! Тела плагинов в контейнерах панелей без AppKit (ADR-0008, «Жизненный цикл вида»): какие тела
//! живы, что каждое уже получило и что ему передать по новой сцене. Адаптер окна даёт сторону
//! AppKit портом [`Shell`]: построить тело фабрикой в контейнере, припарковать и освободить
//! контейнер.
//!
//! - [`Bodies::sync`] — сцена и зеркало → вызовы тел: построение, проекция данных, представление,
//!   активность, фокус, закрытие. Повторная доставка той же сцены вызовов не даёт.
//! - [`Requests`] — исходы запросов тел: исход получает только живое тело своего поколения и только
//!   за последний запрос.
//! - [`request_command`] и [`refusal`] — запрос тела в команду ядра с областью и отказ ядра в отказ
//!   для тела.
//!
//! Контейнер панели создаётся, когда её рабочая область впервые показана, и живёт, пока панель есть
//! хотя бы в одной раскладке. Уход окна к другой рабочей области контейнер паркует, тело остаётся.
//! Тело живёт, пока панель в `ready`: уход из `ready` закрывает его, возврат строит новое.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use serde_json::Value;
use shellio_appkit::SheetContent;
use shellio_core::{
    CausesView, Command, CommandValue, CoreError, ListAction, PanelData, PanelId, PanelStatus,
    PluginId, Query, Reply, ReplyValue, Revision, State, WorkspaceId,
};
use shellio_layout::{Geometry, Layout};
use shellio_plugin_api::{
    KeymapProjection, PAGE_LIMIT, PageRequest, Presentation, Projections, Refusal, Registry,
    SettingsProjection, ZonesProjection,
};
use shellio_plugin_view::{
    Body, Done, Handled, KeyAnswer, ListMove, PageDone, PageReader, PanelRequest, PanelSink,
    PluginView, SheetEvent, ViewIntent,
};

use crate::intents::{self, Routed};
use crate::projections::{self, CatalogStamps};
use crate::scene::Bench;

/// Место поздних запросов в счётчиках `ui.stats`: запрос прислало тело, которого уже нет.
pub const LATE_REQUEST: &str = "PluginHost.request";
/// Место поздних исходов в счётчиках `ui.stats`: исход пришёл телу, которого уже нет.
pub const LATE_DONE: &str = "PluginHost.done";

/// Запрос тела в пути: владелец тела, поколение тела и номер запроса. Владелец — панель тела или
/// часть вида Home ([`crate::home::HomePart`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ticket<K = PanelId> {
    pub owner: K,
    pub generation: u64,
    pub seq: u64,
}

/// Что делать с исходом запроса.
#[derive(Debug, PartialEq, Eq)]
pub enum Settled<D> {
    /// Тело живо, запрос у него последний: исход его.
    Deliver(D),
    /// Тело живо, но после этого запроса оно прислало новый: исход отброшен.
    Superseded,
    /// Тела этого поколения уже нет: поздний обратный вызов.
    Stale,
}

struct Pending<D> {
    generation: u64,
    /// Последний запрос тела: номер и его исход.
    last: Option<(u64, D)>,
}

/// Исходы запросов живых тел. `D` — обратный вызов исхода, `K` — владелец тела.
pub struct Requests<D, K = PanelId> {
    bodies: BTreeMap<K, Pending<D>>,
    seq: u64,
}

impl<D, K> Default for Requests<D, K> {
    fn default() -> Self {
        Self {
            bodies: BTreeMap::new(),
            seq: 0,
        }
    }
}

impl<D, K: Ord + Copy> Requests<D, K> {
    /// Тело владельца `owner` поколения `generation` построено.
    pub fn open(&mut self, owner: K, generation: u64) {
        self.bodies.insert(
            owner,
            Pending {
                generation,
                last: None,
            },
        );
    }

    /// Тело владельца закрыто: его запросы в пути исхода не получат. Возвращает неотданный исход.
    pub fn close(&mut self, owner: K) -> Option<D> {
        self.bodies
            .remove(&owner)
            .and_then(|pending| pending.last)
            .map(|(_, done)| done)
    }

    /// Запрос тела поколения `generation`. `Err` возвращает исход: такого тела уже нет. Прежний
    /// запрос тела исхода не получит.
    pub fn begin(&mut self, owner: K, generation: u64, done: D) -> Result<Ticket<K>, D> {
        match self.bodies.get_mut(&owner) {
            Some(pending) if pending.generation == generation => {
                self.seq += 1;
                pending.last = Some((self.seq, done));
                Ok(Ticket {
                    owner,
                    generation,
                    seq: self.seq,
                })
            }
            Some(_) | None => Err(done),
        }
    }

    /// Исход запроса `ticket` пришёл.
    pub fn settle(&mut self, ticket: Ticket<K>) -> Settled<D> {
        let Some(pending) = self
            .bodies
            .get_mut(&ticket.owner)
            .filter(|pending| pending.generation == ticket.generation)
        else {
            return Settled::Stale;
        };
        match pending.last.take() {
            Some((seq, done)) if seq == ticket.seq => Settled::Deliver(done),
            newer => {
                pending.last = newer;
                Settled::Superseded
            }
        }
    }
}

/// Запросы тел окна: общие для отправителей тел и адаптера.
pub type SharedRequests = Rc<RefCell<Requests<Done>>>;

/// Запрос тела владельца `owner` поколения `generation`. `None` — тела уже нет: запрос не уходит,
/// исход отброшен, поздний вызов посчитан.
pub fn begin_request<D, K: Ord + Copy>(
    requests: &RefCell<Requests<D, K>>,
    owner: K,
    generation: u64,
    done: D,
) -> Option<Ticket<K>> {
    let begun = requests.borrow_mut().begin(owner, generation, done);
    begun
        .map_err(|_done| shellio_appkit::late_callback(LATE_REQUEST))
        .ok()
}

/// Исход запроса `ticket`: обратный вызов, если его ещё ждут. Исход закрытого тела — поздний
/// вызов: он посчитан и отброшен.
pub fn settle_request<D, K: Ord + Copy>(
    requests: &RefCell<Requests<D, K>>,
    ticket: Ticket<K>,
) -> Option<D> {
    let settled = requests.borrow_mut().settle(ticket);
    match settled {
        Settled::Deliver(done) => Some(done),
        Settled::Superseded => None,
        Settled::Stale => {
            shellio_appkit::late_callback(LATE_DONE);
            None
        }
    }
}

/// Отправитель запросов тела панели `panel` поколения `generation`: запрос получает номер и уходит
/// в `on_request`, исход ждёт в `requests`. Запрос тела, которого уже нет, не уходит. Sheet окна
/// тело открывает через `on_sheet` со своей панелью и поколением: живо ли тело к открытию,
/// проверяет окно.
pub fn sink(
    panel: PanelId,
    generation: u64,
    requests: SharedRequests,
    on_request: impl Fn(Ticket, PanelRequest) + 'static,
    on_sheet: impl Fn(SheetBody, SheetContent) + 'static,
) -> PanelSink {
    PanelSink::new(move |request, done| {
        if let Some(ticket) = begin_request(&requests, panel, generation, done) {
            on_request(ticket, request);
        }
    })
    .with_sheet(move |content| on_sheet(SheetBody { panel, generation }, content))
}

/// Тело, от имени которого открыт sheet окна: панель и поколение тела.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SheetBody {
    pub panel: PanelId,
    pub generation: u64,
}

/// Где тело владельца sheet по последней сцене.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
    /// Тело живо, его контейнер в показанной рабочей области.
    Shown,
    /// Тело живо, контейнер припаркован: рабочая область не показана.
    Parked,
    /// Тела этого поколения нет: закрыто, пересобрано или панель ушла.
    Gone,
}

/// Чтение страницы в пути: владелец читателя и номер чтения.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Read<K> {
    pub owner: K,
    pub seq: u64,
}

/// Исходы чтений страниц живых владельцев. В отличие от [`Requests`] исход получает каждое чтение,
/// а не только последнее: вид читает несколько страниц подряд, и ни один ответ не теряется молча.
/// `K` — владелец читателя, `D` — обратный вызов исхода.
pub struct Reads<K, D> {
    owners: BTreeMap<K, BTreeMap<u64, D>>,
    seq: u64,
}

impl<K, D> Default for Reads<K, D> {
    fn default() -> Self {
        Self {
            owners: BTreeMap::new(),
            seq: 0,
        }
    }
}

impl<K: Ord + Copy, D> Reads<K, D> {
    /// Владелец `owner` построен: его чтения получают исходы.
    pub fn open(&mut self, owner: K) {
        self.owners.insert(owner, BTreeMap::new());
    }

    /// Владелец закрыт: его чтения в пути исхода не получат. Возвращает неотданные исходы.
    pub fn close(&mut self, owner: K) -> Vec<D> {
        self.owners
            .remove(&owner)
            .map(|pending| pending.into_values().collect())
            .unwrap_or_default()
    }

    /// Чтение владельца `owner`. `Err` возвращает исход: такого владельца уже нет.
    pub fn begin(&mut self, owner: K, done: D) -> Result<Read<K>, D> {
        match self.owners.get_mut(&owner) {
            Some(pending) => {
                self.seq += 1;
                pending.insert(self.seq, done);
                Ok(Read {
                    owner,
                    seq: self.seq,
                })
            }
            None => Err(done),
        }
    }

    /// Ответ на чтение `read` пришёл: его исход, если владелец ещё жив.
    pub fn settle(&mut self, read: Read<K>) -> Option<D> {
        self.owners.get_mut(&read.owner)?.remove(&read.seq)
    }
}

/// Владелец читателя страниц — тело панели: панель и поколение тела.
pub type BodyKey = (PanelId, u64);
/// Чтение страницы тела панели в пути.
pub type PageTicket = Read<BodyKey>;
/// Чтения страниц тел окна: общие для читателей тел и адаптера.
pub type SharedPages = Rc<RefCell<Reads<BodyKey, PageDone>>>;

/// Читатель страниц владельца `owner` — тела панели или Home ([`crate::home::HomeKey`]): чтение
/// получает номер и уходит в `on_page`, исход ждёт в `pages`. Чтение владельца, которого уже нет,
/// не уходит: исход отброшен, поздний вызов посчитан.
pub fn page_reader<K: Ord + Copy + 'static>(
    owner: K,
    pages: Rc<RefCell<Reads<K, PageDone>>>,
    on_page: impl Fn(Read<K>, PageRequest) + 'static,
) -> PageReader {
    PageReader::new(move |request, done| {
        let begun = pages.borrow_mut().begin(owner, done);
        let ticket = begun
            .map_err(|_done| shellio_appkit::late_callback(LATE_REQUEST))
            .ok();
        if let Some(ticket) = ticket {
            on_page(ticket, request);
        }
    })
}

/// Исход чтения `ticket`, если владелец его ещё ждёт. Ответ закрытому владельцу — поздний вызов:
/// он посчитан и отброшен.
pub fn settle_page<K: Ord + Copy>(
    pages: &RefCell<Reads<K, PageDone>>,
    ticket: Read<K>,
) -> Option<PageDone> {
    let done = pages.borrow_mut().settle(ticket);
    if done.is_none() {
        shellio_appkit::late_callback(LATE_DONE);
    }
    done
}

/// Чтение страницы каталога для тела панели `panel` по состоянию зеркала `state`: `query.catalog`
/// воркспейса панели в момент вызова, того же, к которому хост привязывает её намерения. Без
/// воркспейса чтение не исполняется, размер страницы вне `1..=PAGE_LIMIT` отвергается до ядра.
pub fn page_route(
    state: Option<&State>,
    panel: PanelId,
    request: &PageRequest,
) -> Result<Query, Refusal> {
    let Some(workspace) = intents::source_of(state, panel) else {
        return Err(Refusal::new(
            "",
            "no_source",
            "Панель не привязана к воркспейсу",
        ));
    };
    catalog_query(workspace, request)
}

/// `query.catalog` воркспейса `workspace` по запросу вида: размер страницы вне `1..=PAGE_LIMIT`
/// отвергается до ядра. Воркспейс выбирает хост: у тела — воркспейс панели, у Home — показанный.
pub fn catalog_query(workspace: WorkspaceId, request: &PageRequest) -> Result<Query, Refusal> {
    if request.limit == 0 || request.limit > PAGE_LIMIT {
        return Err(Refusal::new(
            "limit",
            "invalid_args",
            format!("Размер страницы вне границ 1..={PAGE_LIMIT}"),
        ));
    }
    Ok(projections::page_query(workspace, request))
}

/// Почему запрос тела не выполнен.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Отказ ядра, включая ранний `busy`.
    Core(CoreError),
    /// Ядро не ответило.
    NoReply,
    /// Ядро ещё не подключено к окну.
    NoCore,
}

/// Отказ для тела: причина — `details.reason` отказа ядра, без неё — код.
pub fn refusal(failure: &Failure) -> Refusal {
    match failure {
        Failure::Core(error) => Refusal::new(
            error.detail_str("field").unwrap_or_default(),
            error
                .detail_str("reason")
                .unwrap_or_else(|| error.code().as_str()),
            error.message(),
        ),
        Failure::NoReply => Refusal::new("", "no_reply", "Ядро не ответило"),
        Failure::NoCore => Refusal::new("", "no_core", "Ядро ещё не запущено"),
    }
}

/// Путь запроса тела панели `panel` по состоянию зеркала `state`. Команда своей панели и открытие
/// панели — команды интерфейса: рабочая область открытия — та, где панель стоит сейчас, без зеркала
/// и без записи панели её выбирает ядро. Намерение привязывается к воркспейсу панели и без него
/// не исполняется.
pub fn request_command(
    state: Option<&State>,
    panel: PanelId,
    request: PanelRequest,
) -> Result<Routed, Refusal> {
    match request {
        PanelRequest::Command { name, args } => Ok(Routed::interface(Command::PanelCommand {
            panel,
            name,
            args: Some(args),
        })),
        PanelRequest::Open { plugin, args } => Ok(Routed::interface(Command::PanelOpen {
            plugin,
            workbench: state
                .and_then(|state| state.panels.get(&panel))
                .map(|record| record.workbench),
            zone: None,
            args,
        })),
        PanelRequest::Intent { intent, args } => intents::route(state, panel, intent, args),
    }
}

/// Исход действия `name` плагина, вызванного клавишей, у вида `view` активного тела: панели или
/// части Home. `args` привязки идут как есть. Без них действие сначала получает вид
/// ([`PluginView::key`]): цель — строку под курсором — знает только он, и ответ вида заменяет
/// `panel.command`. Вид, который действие сам не исполняет, даёт аргументы
/// ([`PluginView::resolve_args`]). Пример `args` манифеста не подставляется: вид аргументов не
/// дал — действие не выполняется.
pub fn view_key(
    view: &dyn PluginView,
    name: &str,
    args: Option<Value>,
) -> Result<KeyOutcome, KeyRefusal> {
    let args = match args {
        Some(args) => args,
        None => match view.key(name) {
            Some(KeyAnswer::Request(request)) => return Ok(KeyOutcome::Request(request)),
            Some(KeyAnswer::Local) => return Ok(KeyOutcome::Local),
            Some(KeyAnswer::Sent) => return Ok(KeyOutcome::Sent),
            Some(KeyAnswer::NotApplicable) => return Err(KeyRefusal::NotApplicable),
            None => view.resolve_args(name).ok_or(KeyRefusal::NoArgs)?,
        },
    };
    Ok(KeyOutcome::Request(PanelRequest::Command {
        name: name.to_owned(),
        args,
    }))
}

/// Причина отказа модели плагина на действие, которое исполняет вид панели: цель — строку под
/// курсором — знает только он.
pub const VIEW_ACTION: &str = "view_action";

/// Отказ ядра на `panel.command` — действие вида: его исполняет вид панели тем же обработчиком,
/// что клавишу ([`view_key`] без `args`).
pub fn is_view_action(error: &CoreError) -> bool {
    error.detail_str("reason") == Some(VIEW_ACTION)
}

/// Отказ действия вида, вызванного из `panel.command`. `None` — тела нет или оно не показано:
/// клиент получает прежний отказ ядра.
pub fn command_refusal(refusal: KeyRefusal, action: &str) -> Option<Refusal> {
    let reason = match refusal {
        KeyRefusal::NoBody => return None,
        KeyRefusal::NoArgs => "no_args",
        KeyRefusal::NotApplicable => "not_applicable",
    };
    Some(Refusal::new("name", reason, refusal.text(action)))
}

/// Отказ тела в форме отказа модели плагина у `panel.command`: причина, поле и детали — в
/// `details`.
pub fn plugin_error(refusal: &Refusal) -> CoreError {
    CoreError::plugin_refusal(
        None,
        &refusal.reason,
        &refusal.message,
        &refusal.field,
        &refusal.details,
    )
}

/// Отказ ядра или его отсутствие для ответа `panel.command`.
pub fn failure_error(failure: &Failure) -> CoreError {
    match failure {
        Failure::Core(error) => error.clone(),
        Failure::NoReply | Failure::NoCore => plugin_error(&refusal(failure)),
    }
}

/// Ответ `panel.command`, которое исполнил вид панели без команды ядра: та же форма, что у
/// команды ядра, с ревизией, которую главный поток уже применил.
pub fn view_reply(panel: PanelId, revision: Revision) -> Reply {
    Reply {
        revision,
        value: ReplyValue::Command(CommandValue::Panel { panel }),
    }
}

/// Отказ действия плагина, вызванного клавишей (ADR-0008, «Уточнено в P1.6 (планирование)»).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyRefusal {
    /// Тела панели нет или оно не показано.
    NoBody,
    /// Привязка `args` не несёт, а вид панели их не дал.
    NoArgs,
    /// Вид панели действие знает, но к строке под курсором оно не относится.
    NotApplicable,
}

/// Исход действия плагина, вызванного клавишей.
#[derive(Clone, Debug, PartialEq)]
pub enum KeyOutcome {
    /// Запрос хосту: `panel.command` действия или запрос, которым ответил вид.
    Request(PanelRequest),
    /// Вид исполнил действие сам, команды нет.
    Local,
    /// Вид сам отправил запрос через `PanelSink`: квитанцию клавиши пишет его исход.
    Sent,
}

impl KeyRefusal {
    /// Причина для строки статуса: действие `action` не выполнено.
    pub fn text(self, action: &str) -> String {
        match self {
            KeyRefusal::NoBody => format!("«{action}» не выполнено: панель не показана"),
            KeyRefusal::NoArgs => format!("«{action}» не выполнено: панель не дала аргументы"),
            KeyRefusal::NotApplicable => {
                format!("«{action}» не выполнено: к строке под курсором не относится")
            }
        }
    }
}

/// Движение списка вида по действию `list.*`.
pub const fn list_move(action: ListAction) -> ListMove {
    match action {
        ListAction::Down => ListMove::Down,
        ListAction::Up => ListMove::Up,
        ListAction::Top => ListMove::Top,
        ListAction::Bottom => ListMove::Bottom,
        ListAction::PageDown => ListMove::PageDown,
        ListAction::PageUp => ListMove::PageUp,
        ListAction::Collapse => ListMove::Collapse,
        ListAction::Expand => ListMove::Expand,
        ListAction::Activate => ListMove::Activate,
    }
}

/// Заказ тела: фабрика плагина `plugin` строит его по данным `data` в контейнере панели `panel`.
#[derive(Clone, Copy, Debug)]
pub struct Build<'a> {
    pub panel: PanelId,
    pub plugin: &'a PluginId,
    /// Поколение тела: с ним хост привязывает отправитель запросов.
    pub generation: u64,
    pub data: &'a Value,
    /// Проекции воркспейса панели на ревизии сцены.
    pub projections: &'a Projections,
    /// Значения настроек последнего снимка службы.
    pub settings: &'a SettingsProjection,
    /// Видимость зон рабочей области панели.
    pub zones: &'a ZonesProjection,
    /// Строки редактора клавиш последнего снимка службы keymap.
    pub keymap: &'a KeymapProjection,
}

/// Сторона AppKit: контейнеры панелей и фабрики тел.
pub trait Shell {
    /// Строит тело и ставит его в контейнер панели. `None` — фабрики плагина нет.
    fn build(&mut self, order: Build<'_>) -> Option<Body>;
    /// Контейнер отдаёт ввод окну, если держит его.
    fn resign(&mut self, panel: PanelId);
    /// Ввод внутри контейнера панели: first responder окна — вид его тела.
    fn holds_input(&self, panel: PanelId) -> bool;
    /// Контейнер уходит скрытым в корень окна: его рабочая область больше не показана.
    fn park(&mut self, panel: PanelId);
    /// Контейнер освобождается: панели больше нет ни в одной раскладке.
    fn release(&mut self, panel: PanelId);
}

/// Что получает [`Bodies::sync`].
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    pub state: &'a State,
    /// Ревизия зеркала, с которой взято `state`.
    pub revision: Revision,
    /// Последний ответ `query.causes` области всех воркспейсов: причины в состояние не входят.
    pub causes: &'a CausesView,
    pub registry: &'a Registry,
    /// Открытая рабочая область сцены.
    pub bench: Option<&'a Bench>,
    /// Окно видимо.
    pub visible: bool,
    /// Панель, контейнер которой держал ввод до перестановки контейнеров по этой сцене.
    pub held: Option<PanelId>,
}

struct Live {
    body: Body,
    /// Поколение тела: владелец его чтений страниц.
    generation: u64,
    /// Данные панели, которые тело уже получило.
    data: String,
    /// Проекции воркспейса, которые тело уже получило.
    projections: Rc<Projections>,
    /// Значения настроек и видимость зон, которые тело уже получило.
    settings: SettingsProjection,
    zones: ZonesProjection,
    /// Строки редактора клавиш, которые тело уже получило.
    keymap: Rc<KeymapProjection>,
    geometry: Option<Geometry>,
    presentation: Option<Presentation>,
    /// Данные изменились после последнего расчёта представления.
    stale: bool,
    active: bool,
    focused: bool,
    /// Панель в фокусе, и её тело показано: ввод её.
    input: bool,
    /// Тело знает, что строка фильтра хоста над ним открыта.
    filter_open: bool,
    /// Тело знает, что последний ввод окна — клавиатура.
    keyboard: bool,
}

#[derive(Default)]
struct Hosted {
    parked: bool,
    built: u64,
    live: Option<Live>,
}

impl Hosted {
    fn close(
        &mut self,
        panel: PanelId,
        requests: &RefCell<Requests<Done>>,
        pages: &RefCell<Reads<BodyKey, PageDone>>,
    ) {
        if let Some(live) = self.live.take() {
            // Запрос, который тело шлёт из `close_view`, исхода уже не получит.
            let dropped = requests.borrow_mut().close(panel);
            drop(dropped);
            let unread = pages.borrow_mut().close((panel, live.generation));
            drop(unread);
            live.body.close();
        }
    }
}

/// Что панель должна получить по сцене.
#[derive(Clone, Copy, Default)]
struct Want {
    active: bool,
    focused: bool,
    input: bool,
}

/// Проекции воркспейсов одной ревизии и одного ответа `query.causes`: проекция строится один раз
/// на воркспейс, а не на панель, и живёт до следующей ревизии или новых причин.
#[derive(Default)]
struct Projected {
    stamp: Option<(Revision, CausesView)>,
    built: BTreeMap<WorkspaceId, Rc<Projections>>,
    /// Ревизии каталогов воркспейсов: живут дольше одной ревизии зеркала.
    catalogs: CatalogStamps,
    /// Проекции панели без воркспейса: привязать её не к чему.
    empty: Rc<Projections>,
}

impl Projected {
    fn refresh(&mut self, frame: &Frame<'_>) {
        let fresh = self.stamp.as_ref().is_some_and(|(revision, causes)| {
            *revision == frame.revision && causes == frame.causes
        });
        if !fresh {
            self.built.clear();
            self.stamp = Some((frame.revision, frame.causes.clone()));
        }
    }

    /// Проекции воркспейса панели `panel`: того же, к которому хост привязывает её намерения.
    fn of(&mut self, frame: &Frame<'_>, panel: PanelId) -> Rc<Projections> {
        intents::source_of(Some(frame.state), panel)
            .and_then(|workspace| self.of_workspace(frame, workspace))
            .unwrap_or_else(|| Rc::clone(&self.empty))
    }

    /// Проекции воркспейса `workspace` с ревизией его каталога. `None` — воркспейса нет или он
    /// удалён.
    fn of_workspace(
        &mut self,
        frame: &Frame<'_>,
        workspace: WorkspaceId,
    ) -> Option<Rc<Projections>> {
        self.refresh(frame);
        if let Some(built) = self.built.get(&workspace) {
            return Some(Rc::clone(built));
        }
        let catalog = self.catalogs.stamp(frame.state, frame.revision, workspace);
        let built = Rc::new(projections::build(
            frame.state,
            frame.revision,
            frame.causes,
            workspace,
            catalog,
        )?);
        self.built.insert(workspace, Rc::clone(&built));
        Some(built)
    }
}

/// Тела панелей окна.
#[derive(Default)]
pub struct Bodies {
    panels: BTreeMap<PanelId, Hosted>,
    projected: Projected,
    generation: u64,
    requests: SharedRequests,
    pages: SharedPages,
    /// Последний ввод окна — клавиатура ([`PluginView::set_keyboard`]).
    keyboard: bool,
    /// Значения настроек последнего снимка службы ([`PluginView::settings`]).
    settings: SettingsProjection,
    /// Строки редактора клавиш последнего снимка службы keymap ([`PluginView::keymap`]).
    keymap: Rc<KeymapProjection>,
}

fn raw(state: &State, panel: PanelId) -> &str {
    match state.panel_data.get(&panel) {
        Some(PanelData::Text { raw, .. }) => raw,
        Some(PanelData::Unreadable {}) | None => "null",
    }
}

/// Панели, которые стоят хотя бы в одной раскладке.
fn placed(state: &State) -> BTreeSet<PanelId> {
    state
        .layouts
        .values()
        .flat_map(Layout::panels)
        .filter(|panel| state.panels.contains_key(panel))
        .collect()
}

impl Bodies {
    /// Запросы тел: их делят отправители, которые хост даёт телам.
    pub fn requests(&self) -> SharedRequests {
        Rc::clone(&self.requests)
    }

    /// Чтения страниц тел: их делят читатели, которые хост даёт телам.
    pub fn pages(&self) -> SharedPages {
        Rc::clone(&self.pages)
    }

    /// Проекции воркспейса `workspace` по сцене `frame` для Home, у которого нет панели: тот же
    /// кэш ревизии и те же ревизии каталогов, что у тел. `None` — воркспейса нет или он удалён.
    pub fn projections_of(
        &mut self,
        frame: &Frame<'_>,
        workspace: WorkspaceId,
    ) -> Option<Rc<Projections>> {
        self.projected.of_workspace(frame, workspace)
    }

    /// Приводит контейнеры и тела к сцене `frame`. Порядок вызовов тела: построение, новые данные,
    /// новые проекции воркспейса, представление, затем переходы активности и фокуса — сначала уходящие у всех панелей, потом
    /// приходящие, последним `focus_preferred` панели, получившей ввод, если ввод ещё не в её
    /// контейнере.
    pub fn sync(&mut self, frame: &Frame<'_>, shell: &mut dyn Shell) {
        let state = frame.state;
        self.projected.refresh(frame);
        let placed = placed(state);
        let gone: Vec<PanelId> = self
            .panels
            .keys()
            .filter(|panel| !placed.contains(panel))
            .copied()
            .collect();
        for panel in gone {
            if let Some(mut hosted) = self.panels.remove(&panel) {
                hosted.close(panel, &self.requests, &self.pages);
                shell.release(panel);
            }
        }

        let views = frame.bench.map(|bench| &bench.views);
        let focus = frame.bench.and_then(|bench| bench.focus);
        for &panel in views.into_iter().flat_map(BTreeMap::keys) {
            self.panels.entry(panel).or_default();
        }

        let mut wants: BTreeMap<PanelId, Want> = BTreeMap::new();
        for (&panel, hosted) in &mut self.panels {
            let slot = views.and_then(|views| views.get(&panel));
            match slot {
                Some(_) => hosted.parked = false,
                None if !hosted.parked => {
                    hosted.parked = true;
                    shell.park(panel);
                }
                None => {}
            }
            if state.status_of(panel) != PanelStatus::Ready {
                hosted.close(panel, &self.requests, &self.pages);
                continue;
            }
            let Some(plugin) = state.panels.get(&panel).map(|record| &record.plugin) else {
                continue;
            };
            let data = raw(state, panel);
            if hosted.live.is_none() && slot.is_some() {
                let Ok(value) = serde_json::from_str::<Value>(data) else {
                    continue;
                };
                self.generation += 1;
                let generation = self.generation;
                // Тело может прислать запрос уже из фабрики.
                self.requests.borrow_mut().open(panel, generation);
                self.pages.borrow_mut().open((panel, generation));
                let projections = self.projected.of(frame, panel);
                let zones = projections::zones(state, panel);
                let built = shell.build(Build {
                    panel,
                    plugin,
                    generation,
                    data: &value,
                    projections: &projections,
                    settings: &self.settings,
                    zones: &zones,
                    keymap: &self.keymap,
                });
                match built {
                    Some(body) => {
                        hosted.built += 1;
                        hosted.live = Some(Live {
                            body,
                            generation,
                            data: data.to_owned(),
                            projections,
                            settings: self.settings,
                            zones,
                            keymap: Rc::clone(&self.keymap),
                            geometry: None,
                            presentation: None,
                            stale: true,
                            active: false,
                            focused: false,
                            input: false,
                            filter_open: false,
                            keyboard: false,
                        });
                    }
                    None => {
                        drop(self.requests.borrow_mut().close(panel));
                        drop(self.pages.borrow_mut().close((panel, generation)));
                    }
                }
            }
            let Some(live) = hosted.live.as_mut() else {
                continue;
            };
            if live.keyboard != self.keyboard {
                live.keyboard = self.keyboard;
                live.body.view_mut().set_keyboard(self.keyboard);
            }
            if live.data != data
                && let Ok(value) = serde_json::from_str::<Value>(data)
            {
                data.clone_into(&mut live.data);
                live.stale = true;
                live.body.view_mut().update(&value);
            }
            let projections = self.projected.of(frame, panel);
            if !Rc::ptr_eq(&live.projections, &projections) {
                // Событие, которое проекций не коснулось, вид не будит: меняется только ревизия.
                let changed = !live.projections.same_data(&projections);
                live.projections = projections;
                if changed {
                    live.body.view_mut().project(&live.projections);
                }
            }
            // Событие раскладки и перенос панели в другую область меняют видимость зон.
            let zones = projections::zones(state, panel);
            if live.zones != zones {
                live.zones = zones;
                live.body.view_mut().zones(&zones);
            }
            let shown = slot.is_some_and(|slot| slot.shown());
            if shown
                && let Some(geometry) = slot.and_then(|slot| slot.geometry)
                && (live.stale || live.geometry != Some(geometry))
                && let Some(model) = frame.registry.get(plugin).map(|plugin| plugin.model())
                && let Ok(presentation) = model.adapt(&geometry, data)
            {
                let changed = live.geometry != Some(geometry)
                    || live.presentation.as_ref() != Some(&presentation);
                live.geometry = Some(geometry);
                live.stale = false;
                if changed {
                    live.body.view_mut().adapt(&geometry, &presentation);
                }
                live.presentation = Some(presentation);
            }
            let focused = slot.is_some() && focus == Some(panel);
            let want = Want {
                active: frame.visible && shown,
                focused,
                input: focused && shown,
            };
            if live.active && !want.active {
                live.active = false;
                live.body.view_mut().set_active(false);
            }
            if live.focused && !want.focused {
                live.focused = false;
                live.body.view_mut().set_focused(false);
                shell.resign(panel);
            }
            if !want.input {
                live.input = false;
            }
            wants.insert(panel, want);
        }

        let mut input = None;
        for (panel, want) in wants {
            let Some(live) = self
                .panels
                .get_mut(&panel)
                .and_then(|hosted| hosted.live.as_mut())
            else {
                continue;
            };
            if want.active && !live.active {
                live.active = true;
                live.body.view_mut().set_active(true);
            }
            if want.focused && !live.focused {
                live.focused = true;
                live.body.view_mut().set_focused(true);
            }
            if want.input && !live.input {
                live.input = true;
                input = Some(panel);
            }
        }
        // Щелчок в тело уже поставил ввод в его вид: `focus_preferred` увёл бы ввод из вида, по
        // которому щёлкнули, а у поля сбросил бы каретку и начал правку заново.
        let gained = input.filter(|&panel| !shell.holds_input(panel));
        // Перестановка контейнера вместе с его родителем сбрасывает first responder окна, хотя
        // фокус панели прежний: панель, которая держала ввод и должна держать его дальше, получает
        // его обратно. Ввод, который до перестановки был вне тел панелей, не отбирается.
        let lost = frame.held.filter(|&panel| {
            self.live(panel).is_some_and(|live| live.input) && !shell.holds_input(panel)
        });
        if let Some(live) = gained
            .or(lost)
            .and_then(|panel| self.panels.get(&panel))
            .and_then(|hosted| hosted.live.as_ref())
        {
            live.body.view().focus_preferred();
        }
    }

    /// Новый снимок службы настроек: тело, получившее другой снимок (версию или значения), получает
    /// его один раз, новое тело — при построении.
    pub fn set_settings(&mut self, settings: SettingsProjection) {
        self.settings = settings;
        for live in self
            .panels
            .values_mut()
            .filter_map(|hosted| hosted.live.as_mut())
        {
            if live.settings != settings {
                live.settings = settings;
                live.body.view_mut().settings(&settings);
            }
        }
    }

    /// Новые строки редактора клавиш: тело, получившее другие строки или версию снимка, получает их
    /// один раз, новое тело — при построении. Повторная доставка того же снимка тел не трогает.
    /// `true` — хотя бы одно тело получило новые строки.
    pub fn set_keymap(&mut self, keymap: &Rc<KeymapProjection>) -> bool {
        self.keymap = Rc::clone(keymap);
        let mut woken = false;
        for live in self
            .panels
            .values_mut()
            .filter_map(|hosted| hosted.live.as_mut())
        {
            if live.keymap != *keymap {
                live.keymap = Rc::clone(keymap);
                live.body.view_mut().keymap(keymap);
                woken = true;
            }
        }
        woken
    }

    /// Тело панели `panel` как источник записи сочетания: панель и поколение построенного тела.
    /// `None` — тела нет.
    pub fn origin(&self, panel: PanelId) -> Option<SheetBody> {
        self.live(panel).map(|live| SheetBody {
            panel,
            generation: live.generation,
        })
    }

    /// Исход записи сочетания телу `body`, начавшему её ([`PluginView::keymap_saved`]). `false` —
    /// тела этого поколения нет: панель закрыта или тело построено заново, поздний исход посчитан
    /// и отброшен.
    pub fn keymap_saved(&mut self, body: SheetBody, message: &str) -> bool {
        let live = self
            .panels
            .get_mut(&body.panel)
            .and_then(|hosted| hosted.live.as_mut())
            .filter(|live| live.generation == body.generation);
        let Some(live) = live else {
            shellio_appkit::late_callback(LATE_DONE);
            return false;
        };
        live.body.view_mut().keymap_saved(message);
        true
    }

    /// Вид тела панели, если оно построено.
    pub fn view(&self, panel: PanelId) -> Option<&dyn PluginView> {
        self.live(panel).map(|live| live.body.view())
    }

    /// Намерение хоста виду активного тела панели. `None` — тела нет или оно не показано.
    pub fn intent(&mut self, panel: PanelId, intent: &ViewIntent) -> Option<Handled> {
        let live = self.panels.get_mut(&panel)?.live.as_mut()?;
        live.active.then(|| live.body.view_mut().intent(intent))
    }

    /// Контекст показа `args` построенному телу панели ([`PluginView::reopen`]). `false` — тела
    /// нет.
    pub fn reopen(&mut self, panel: PanelId, args: &Value) -> bool {
        let Some(live) = self
            .panels
            .get_mut(&panel)
            .and_then(|hosted| hosted.live.as_mut())
        else {
            return false;
        };
        live.body.view_mut().reopen(args);
        true
    }

    /// Строка фильтра хоста над телом панели открыта или закрыта. Вид узнаёт о смене один раз;
    /// тело, построенное при открытой строке, узнаёт о ней первым же вызовом.
    pub fn set_filter_open(&mut self, panel: PanelId, open: bool) {
        let live = self
            .panels
            .get_mut(&panel)
            .and_then(|hosted| hosted.live.as_mut());
        if let Some(live) = live
            && live.filter_open != open
        {
            live.filter_open = open;
            live.body.view_mut().set_filter_open(open);
        }
    }

    /// Последний ввод окна — клавиатура или мышь. Каждое построенное тело узнаёт о смене один раз,
    /// тело, построенное позже, — в [`Bodies::sync`].
    pub fn set_keyboard(&mut self, keyboard: bool) {
        self.keyboard = keyboard;
        for live in self
            .panels
            .values_mut()
            .filter_map(|hosted| hosted.live.as_mut())
        {
            if live.keyboard != keyboard {
                live.keyboard = keyboard;
                live.body.view_mut().set_keyboard(keyboard);
            }
        }
    }

    /// Исход действия `name` плагина панели `panel`, вызванного клавишей ([`view_key`]).
    pub fn key_request(
        &self,
        panel: PanelId,
        name: &str,
        args: Option<Value>,
    ) -> Result<KeyOutcome, KeyRefusal> {
        let live = self
            .live(panel)
            .filter(|live| live.active)
            .ok_or(KeyRefusal::NoBody)?;
        view_key(live.body.view(), name, args)
    }

    /// Где тело `body` — владелец sheet окна.
    pub fn holder(&self, body: SheetBody) -> Holder {
        let Some(hosted) = self.panels.get(&body.panel) else {
            return Holder::Gone;
        };
        match &hosted.live {
            Some(live) if live.generation == body.generation && hosted.parked => Holder::Parked,
            Some(live) if live.generation == body.generation => Holder::Shown,
            Some(_) | None => Holder::Gone,
        }
    }

    /// Исход sheet окна телу `body`, если оно живо. `false` — тела этого поколения нет: поздний
    /// исход посчитан местом исходов запросов и отброшен.
    pub fn sheet(&mut self, body: SheetBody, event: SheetEvent) -> bool {
        let live = self
            .panels
            .get_mut(&body.panel)
            .and_then(|hosted| hosted.live.as_mut())
            .filter(|live| live.generation == body.generation);
        let Some(live) = live else {
            shellio_appkit::late_callback(LATE_DONE);
            return false;
        };
        live.body.view_mut().sheet(event);
        true
    }

    /// Виды всех построенных тел, включая припаркованные.
    pub fn views_mut(&mut self) -> impl Iterator<Item = &mut dyn PluginView> {
        self.panels
            .values_mut()
            .filter_map(|hosted| hosted.live.as_mut())
            .map(|live| live.body.view_mut())
    }

    /// Вариант представления, который тело панели получило последним.
    pub fn variant(&self, panel: PanelId) -> Option<&'static str> {
        self.live(panel)
            .and_then(|live| live.presentation.as_ref())
            .map(|presentation| presentation.variant)
    }

    /// Тело панели активно.
    pub fn active(&self, panel: PanelId) -> bool {
        self.live(panel).is_some_and(|live| live.active)
    }

    /// Контейнер панели припаркован: её рабочая область не показана.
    pub fn parked(&self, panel: PanelId) -> bool {
        self.panels.get(&panel).is_some_and(|hosted| hosted.parked)
    }

    /// Сколько тел построено в контейнере каждой панели: по всем живым и припаркованным
    /// контейнерам.
    pub fn built(&self) -> Vec<(PanelId, u64)> {
        self.panels
            .iter()
            .map(|(&panel, hosted)| (panel, hosted.built))
            .collect()
    }

    fn live(&self, panel: PanelId) -> Option<&Live> {
        self.panels
            .get(&panel)
            .and_then(|hosted| hosted.live.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use shellio_appkit::{InspectNode, Piece, late_callbacks};
    use shellio_core::{
        Panel, ProjectId, Route, Title, TreeScope, UnixMillis, Workbench, WorkbenchId,
        layout_metrics,
    };
    use shellio_layout::{Hideable, Viewport, Zone};
    use shellio_plugin_api::{CatalogPage, Intent, PageMatch, PageOrder, PageSection, PageTotals};
    use shellio_plugin_view::ViewWork;
    use shellio_theme::{AppTheme, Appearance, Cell, Contrast};

    use super::*;
    use crate::scene::tests::{Fixture, SMALL, add_panel, fixture, id, layout_mut, registry};
    use crate::scene::{self, PartKey, Scene};

    type Log = Rc<RefCell<Vec<String>>>;

    /// Тело без AppKit: записывает вызовы хоста.
    struct FakeView {
        panel: PanelId,
        log: Log,
        /// Тест проекций пишет их в журнал, остальным тестам они не нужны.
        projecting: bool,
    }

    impl FakeView {
        fn say(&self, what: String) {
            self.log
                .borrow_mut()
                .push(format!("{} {what}", tag(self.panel)));
        }
    }

    impl PluginView for FakeView {
        fn body(&self) -> Piece<'_> {
            unimplemented!("тесты без NSApplication тело не размещают")
        }
        fn adapt(&mut self, geometry: &Geometry, presentation: &Presentation) {
            self.say(format!(
                "adapt {:?} {:?} {}",
                geometry.zone, geometry.size, presentation.variant
            ));
        }
        fn update(&mut self, state: &Value) {
            self.say(format!("update {state}"));
        }
        fn project(&mut self, projections: &Projections) {
            if self.projecting {
                self.say(projected(projections));
            }
        }
        fn settings(&mut self, settings: &SettingsProjection) {
            if self.projecting {
                self.say(format!("settings {settings:?}"));
            }
        }
        fn zones(&mut self, zones: &ZonesProjection) {
            if self.projecting {
                self.say(format!("zones {zones:?}"));
            }
        }
        fn keymap(&mut self, keymap: &KeymapProjection) {
            if self.projecting {
                self.say(keymapped(keymap));
            }
        }
        fn keymap_saved(&mut self, message: &str) {
            self.say(format!("saved {message}"));
        }
        fn set_theme(&mut self, _theme: &AppTheme) {
            self.say("theme".to_owned());
        }
        fn sheet(&mut self, event: SheetEvent) {
            self.say(format!("sheet {event:?}"));
        }
        fn set_active(&mut self, active: bool) {
            self.say(format!("active {active}"));
        }
        fn set_focused(&mut self, focused: bool) {
            self.say(format!("focused {focused}"));
        }
        fn focus_preferred(&self) {
            self.say("focus_preferred".to_owned());
        }
        fn inspect(&self, _prefix: &str) -> Vec<InspectNode> {
            Vec::new()
        }
        fn intent(&mut self, intent: &ViewIntent) -> Handled {
            self.say(format!("intent {intent:?}"));
            Handled::Yes
        }
        fn reopen(&mut self, args: &Value) {
            self.say(format!("reopen {args}"));
        }
        fn set_filter_open(&mut self, open: bool) {
            self.say(format!("filter_open {open}"));
        }
        fn set_keyboard(&mut self, keyboard: bool) {
            self.say(format!("keyboard {keyboard}"));
        }
        fn resolve_args(&self, action: &str) -> Option<Value> {
            (action == "demo-list.back").then(|| json!({}))
        }
        fn key(&self, action: &str) -> Option<KeyAnswer> {
            match action {
                "demo-list.row" => Some(KeyAnswer::Request(PanelRequest::Intent {
                    intent: Intent::ProjectRemove,
                    args: json!({ "projects": ["p"] }),
                })),
                "demo-list.field" => {
                    self.say("key field".to_owned());
                    Some(KeyAnswer::Local)
                }
                "demo-list.nothing" => Some(KeyAnswer::NotApplicable),
                _ => None,
            }
        }
        fn close_view(&mut self) {
            self.say("close".to_owned());
        }
    }

    /// Запись журнала о проекциях: ревизия, имена проектов дерева и число причин.
    fn projected(projections: &Projections) -> String {
        let titles: Vec<&str> = projections
            .projects
            .iter()
            .map(|project| project.title.as_str())
            .collect();
        format!(
            "project r{} [{}] causes {}",
            projections.revision,
            titles.join(", "),
            projections.causes.len()
        )
    }

    /// Запись журнала о строках редактора: версия снимка и число строк с привязками.
    fn keymapped(keymap: &KeymapProjection) -> String {
        let bound = keymap.rows.iter().filter(|row| !row.unbound()).count();
        format!("keymap v{} bound {bound}", keymap.version)
    }

    /// Последний байт идентификатора панели: записи журнала читаемы.
    fn tag(panel: PanelId) -> String {
        let text = panel.to_string();
        format!("p{}", &text[text.len() - 2..])
    }

    #[derive(Default)]
    struct FakeShell {
        log: Log,
        /// Плагины без фабрики.
        missing: Vec<&'static str>,
        /// Заказы тел, на которые фабрики не нашлось: панель и поколение.
        refused: Vec<(PanelId, u64)>,
        generations: Vec<(PanelId, u64)>,
        /// Панель, контейнер которой держит ввод после перестановки.
        holding: Option<PanelId>,
        /// Журнал получает проекции фабрики и вида.
        projecting: bool,
    }

    impl Shell for FakeShell {
        fn build(&mut self, order: Build<'_>) -> Option<Body> {
            if self.missing.contains(&order.plugin.as_str()) {
                self.refused.push((order.panel, order.generation));
                return None;
            }
            self.generations.push((order.panel, order.generation));
            self.log
                .borrow_mut()
                .push(format!("{} build {}", tag(order.panel), order.data));
            let view = FakeView {
                panel: order.panel,
                log: Rc::clone(&self.log),
                projecting: self.projecting,
            };
            if self.projecting {
                view.say(format!("built with {}", projected(order.projections)));
                view.say(format!("built with {:?}", order.settings));
                view.say(format!("built with {:?}", order.zones));
                view.say(format!("built with {}", keymapped(order.keymap)));
            }
            Some(Body::new(Box::new(view), ViewWork::new()))
        }
        fn resign(&mut self, panel: PanelId) {
            self.log.borrow_mut().push(format!("{} resign", tag(panel)));
        }
        fn holds_input(&self, panel: PanelId) -> bool {
            self.holding == Some(panel)
        }
        fn park(&mut self, panel: PanelId) {
            self.log.borrow_mut().push(format!("{} park", tag(panel)));
        }
        fn release(&mut self, panel: PanelId) {
            self.log
                .borrow_mut()
                .push(format!("{} release", tag(panel)));
        }
    }

    struct Host {
        fixture: Fixture,
        registry: Registry,
        bodies: Bodies,
        shell: FakeShell,
        visible: bool,
        viewport: Viewport,
        /// Панель, контейнер которой держал ввод до доставки.
        held: Option<PanelId>,
        revision: Revision,
        causes: CausesView,
    }

    const LIST: u8 = 0x20;

    impl Host {
        fn new() -> Host {
            Host {
                fixture: fixture(),
                registry: registry(),
                bodies: Bodies::default(),
                shell: FakeShell::default(),
                visible: true,
                viewport: SMALL,
                held: None,
                revision: Revision(1),
                causes: CausesView {
                    causes: Vec::new(),
                    attention: Vec::new(),
                },
            }
        }

        /// Панель «Демо: список» в правой зоне с данными `data` и фокусом на ней.
        fn open_list(&mut self, data: Value) -> PanelId {
            let panel = self.add(LIST, "demo-list", Some(data));
            let layout = layout_mut(&mut self.fixture);
            *layout = layout.open(panel, Some(Zone::Right)).unwrap();
            panel
        }

        fn add(&mut self, n: u8, plugin: &str, data: Option<Value>) -> PanelId {
            let panel = add_panel(&mut self.fixture, n);
            let record = self.fixture.state.panels.get_mut(&panel).unwrap();
            record.plugin = PluginId::new(plugin).unwrap();
            if let Some(data) = data {
                self.set_data(panel, &data);
            }
            panel
        }

        fn set_data(&mut self, panel: PanelId, data: &Value) {
            self.fixture.state.panel_data.insert(
                panel,
                PanelData::Text {
                    version: 1,
                    raw: data.to_string(),
                },
            );
        }

        fn layout(&mut self, change: impl FnOnce(&Layout<PanelId>) -> Layout<PanelId>) {
            let layout = layout_mut(&mut self.fixture);
            *layout = change(layout);
        }

        fn scene(&self) -> Scene {
            Scene::of(
                &self.fixture.state,
                &self.registry,
                self.viewport,
                layout_metrics(),
            )
        }

        /// Доставка сцены телам; ответ — вызовы этой доставки.
        fn sync(&mut self) -> Vec<String> {
            let scene = self.scene();
            self.bodies.sync(
                &Frame {
                    state: &self.fixture.state,
                    revision: self.revision,
                    causes: &self.causes,
                    registry: &self.registry,
                    bench: scene.bench.as_ref(),
                    visible: self.visible,
                    held: self.held,
                },
                &mut self.shell,
            );
            std::mem::take(&mut *self.shell.log.borrow_mut())
        }

        fn of(&mut self, panel: PanelId) -> Vec<String> {
            let prefix = format!("{} ", tag(panel));
            self.sync()
                .into_iter()
                .filter_map(|line| line.strip_prefix(&prefix).map(str::to_owned))
                .collect()
        }

        /// Вторая рабочая область того же проекта с навигатором и терминалом.
        fn second_workbench(&mut self) -> WorkbenchId {
            let workbench: WorkbenchId = id(4);
            let project: ProjectId = id(2);
            let state = &mut self.fixture.state;
            state.workbenches.insert(
                workbench,
                Workbench {
                    id: workbench,
                    project,
                    title: Title::new("second").unwrap(),
                    position: 1,
                },
            );
            let (navigator, terminal): (PanelId, PanelId) = (id(0x30), id(0x31));
            for (panel, plugin, title) in [
                (navigator, "navigator", "Навигатор"),
                (terminal, "terminal", "Терминал"),
            ] {
                state.panels.insert(
                    panel,
                    Panel {
                        id: panel,
                        workbench,
                        plugin: PluginId::new(plugin).unwrap(),
                        title: Title::new(title).unwrap(),
                        created_at: UnixMillis(0),
                    },
                );
            }
            state
                .layouts
                .insert(workbench, Layout::default_for(navigator, terminal));
            workbench
        }

        fn show(&mut self, workbench: WorkbenchId) {
            self.fixture.state.window.route = Route::Workbench(workbench);
        }
    }

    fn list(key: &str, details: bool) -> Value {
        json!({"key": key, "history": [], "details": details, "filter": ""})
    }

    #[test]
    fn body_is_built_once_and_gets_presentation_activity_and_focus_in_order() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        assert_eq!(
            host.of(panel),
            [
                r#"build {"details":false,"filter":"","history":[],"key":"a"}"#,
                "adapt Right Narrow drill",
                "active true",
                "focused true",
                "focus_preferred",
            ]
        );
        assert_eq!(host.bodies.variant(panel), Some("drill"));
        assert!(host.bodies.active(panel));
        assert_eq!(
            host.bodies.built(),
            [
                (host.fixture.navigator, 1),
                (host.fixture.terminal, 1),
                (panel, 1)
            ]
        );
    }

    #[test]
    fn repeated_delivery_of_the_same_snapshot_makes_no_calls() {
        let mut host = Host::new();
        host.open_list(list("a", false));
        assert!(!host.sync().is_empty());
        for _ in 0..3 {
            assert_eq!(host.sync(), Vec::<String>::new());
        }
    }

    #[test]
    fn two_shown_parts_are_both_active_and_focus_moves_between_them() {
        let mut host = Host::new();
        let (terminal, list_panel) = (host.fixture.terminal, host.open_list(list("a", false)));
        let first = host.sync();
        for panel in [terminal, list_panel] {
            assert!(first.contains(&format!("{} active true", tag(panel))));
            assert!(host.bodies.active(panel));
        }
        assert!(!first.contains(&format!("{} focused true", tag(terminal))));

        host.layout(|layout| layout.focus_panel(terminal).unwrap());
        assert_eq!(
            host.sync(),
            [
                format!("{} focused false", tag(list_panel)),
                format!("{} resign", tag(list_panel)),
                format!("{} focused true", tag(terminal)),
                format!("{} focus_preferred", tag(terminal)),
            ],
            "сначала уходит фокус прежней панели, активность не меняется"
        );

        host.layout(|layout| layout.focus_panel(list_panel).unwrap());
        assert_eq!(
            host.sync(),
            [
                format!("{} focused false", tag(terminal)),
                format!("{} resign", tag(terminal)),
                format!("{} focused true", tag(list_panel)),
                format!("{} focus_preferred", tag(list_panel)),
            ]
        );
        assert_eq!(host.sync(), Vec::<String>::new());
    }

    /// Вызовы активности тела панели за доставку.
    fn activity(lines: &[String]) -> Vec<&str> {
        lines
            .iter()
            .map(String::as_str)
            .filter(|line| line.starts_with("active"))
            .collect()
    }

    #[test]
    fn every_way_out_of_sight_gives_one_inactive_and_one_active_call() {
        // Скрытие зоны.
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        host.sync();
        host.layout(|layout| layout.set_visible(Hideable::Right, false).unwrap());
        assert_eq!(activity(&host.of(panel)), ["active false"], "зона скрыта");
        assert_eq!(host.of(panel), Vec::<String>::new());
        host.layout(|layout| layout.set_visible(Hideable::Right, true).unwrap());
        assert_eq!(activity(&host.of(panel)), ["active true"], "зона показана");

        // Чужой zoom.
        let terminal = host.fixture.terminal;
        host.layout(|layout| layout.zoom(terminal).unwrap());
        assert_eq!(activity(&host.of(panel)), ["active false"], "чужой zoom");
        assert_eq!(host.of(panel), Vec::<String>::new());
        host.layout(Layout::unzoom);
        assert_eq!(activity(&host.of(panel)), ["active true"], "zoom снят");

        // Смена вкладки: вторая панель в той же части.
        let other = host.add(0x21, "terminal", None);
        host.layout(|layout| layout.open(other, Some(Zone::Right)).unwrap());
        assert_eq!(activity(&host.of(panel)), ["active false"], "вкладка ушла");
        host.layout(|layout| layout.select(panel).unwrap());
        assert_eq!(
            activity(&host.of(panel)),
            ["active true"],
            "вкладка выбрана"
        );

        // Скрытие и показ окна.
        host.visible = false;
        assert_eq!(host.of(panel), ["active false"], "окно скрыто");
        assert_eq!(host.of(panel), Vec::<String>::new());
        host.visible = true;
        assert_eq!(host.of(panel), ["active true"], "окно показано");
    }

    /// Владелец sheet — тело своего поколения: исход sheet доходит до живого тела, в том числе
    /// припаркованного, а пересобранное или закрытое тело его не получает.
    #[test]
    fn sheet_belongs_to_the_body_of_its_generation() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        host.sync();
        let (_, generation) = *host.shell.generations.last().unwrap();
        let owner = SheetBody { panel, generation };
        assert_eq!(host.bodies.holder(owner), Holder::Shown);
        let heard = |host: &Host| std::mem::take(&mut *host.shell.log.borrow_mut());
        assert!(host.bodies.sheet(owner, SheetEvent::Action(1)));
        assert_eq!(heard(&host), [format!("{} sheet Action(1)", tag(panel))]);

        // Уход окна к другой рабочей области паркует контейнер: тело живо и получает исход.
        let second = host.second_workbench();
        let first = host.fixture.workbench;
        host.show(second);
        host.sync();
        assert_eq!(host.bodies.holder(owner), Holder::Parked);
        assert!(host.bodies.sheet(owner, SheetEvent::Dismissed));
        assert_eq!(heard(&host), [format!("{} sheet Dismissed", tag(panel))]);
        host.show(first);
        host.sync();
        assert_eq!(host.bodies.holder(owner), Holder::Shown);

        // Тело закрыто уходом из `ready` и построено заново: прежнее поколение исхода не получает.
        let late = late_callbacks();
        host.fixture
            .state
            .panel_status
            .insert(panel, PanelStatus::StateNewer);
        host.sync();
        assert_eq!(host.bodies.holder(owner), Holder::Gone);
        host.fixture
            .state
            .panel_status
            .insert(panel, PanelStatus::Ready);
        host.sync();
        let (_, reborn) = *host.shell.generations.last().unwrap();
        assert_ne!(reborn, generation);
        assert_eq!(host.bodies.holder(owner), Holder::Gone);
        heard(&host);
        assert!(!host.bodies.sheet(owner, SheetEvent::Action(0)));
        assert!(heard(&host).is_empty(), "новое тело чужой исход не слышит");
        let counted = |calls: &[shellio_appkit::LateCallbacks]| {
            calls
                .iter()
                .find(|call| call.site == LATE_DONE)
                .map_or(0, |call| call.count)
        };
        // Счётчик общий для процесса: параллельные тесты могут добавить свои поздние вызовы.
        assert!(counted(&late_callbacks()) > counted(&late));
        let owner = SheetBody {
            panel,
            generation: reborn,
        };
        assert_eq!(host.bodies.holder(owner), Holder::Shown);

        // Панель ушла из раскладки: тела нет.
        host.layout(|layout| layout.close(panel).unwrap());
        host.sync();
        assert_eq!(host.bodies.holder(owner), Holder::Gone);
        assert_eq!(
            host.bodies.holder(SheetBody {
                panel: id(0x7e),
                generation: 1,
            }),
            Holder::Gone
        );
    }

    #[test]
    fn list_actions_map_to_list_moves_in_order() {
        assert_eq!(ListAction::ALL.map(list_move), ListMove::ALL);
    }

    #[test]
    fn intent_reaches_only_an_active_body() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        host.sync();
        let down = ViewIntent::List(list_move(ListAction::Down));
        assert_eq!(host.bodies.intent(panel, &down), Some(Handled::Yes));
        assert_eq!(host.of(panel), ["intent List(Down)"]);

        // Под заглушкой «Развернуть» тело неактивно: намерение до него не доходит.
        let wide = host.viewport;
        host.viewport = Viewport {
            height: 190,
            ..wide
        };
        assert_eq!(host.of(panel), ["active false"]);
        assert_eq!(host.bodies.intent(panel, &down), None);
        assert_eq!(host.of(panel), Vec::<String>::new());

        let missing = id(250);
        assert_eq!(host.bodies.intent(missing, &down), None);
    }

    /// Контекст показа доходит до построенного тела; панели без тела его некому отдать.
    #[test]
    fn reopen_reaches_a_built_body() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        let context = json!({"section": "all", "query": "pay"});
        assert!(
            !host.bodies.reopen(panel, &context),
            "тело ещё не построено"
        );
        host.sync();
        host.of(panel);
        assert!(host.bodies.reopen(panel, &context));
        assert_eq!(
            host.of(panel),
            [r#"reopen {"query":"pay","section":"all"}"#]
        );
        assert!(!host.bodies.reopen(id(250), &context));
    }

    #[test]
    fn keyboard_input_reaches_each_body_once_and_a_rebuilt_body_learns_it_again() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        host.sync();
        // Мышь — исходное состояние тела: вызова нет.
        host.bodies.set_keyboard(false);
        assert_eq!(host.of(panel), Vec::<String>::new());
        host.bodies.set_keyboard(true);
        host.bodies.set_keyboard(true);
        assert_eq!(host.of(panel), ["keyboard true"]);
        host.bodies.set_keyboard(false);
        assert_eq!(host.of(panel), ["keyboard false"]);

        // Признак стоит, а тело построено заново: новое тело узнаёт его при доставке сцены.
        host.bodies.set_keyboard(true);
        host.fixture
            .state
            .panel_status
            .insert(panel, PanelStatus::StateNewer);
        assert_eq!(host.of(panel), ["keyboard true", "close"]);
        host.fixture
            .state
            .panel_status
            .insert(panel, PanelStatus::Ready);
        let rebuilt = host.of(panel);
        assert_eq!(
            rebuilt
                .iter()
                .filter(|line| line.starts_with("keyboard"))
                .collect::<Vec<_>>(),
            ["keyboard true"]
        );
        // Повторная доставка сцены признак не повторяет.
        assert_eq!(host.of(panel), Vec::<String>::new());
    }

    #[test]
    fn filter_row_state_reaches_the_view_once_and_a_rebuilt_body_learns_it_again() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        host.sync();
        // Закрытая строка — исходное состояние тела: вызова нет.
        host.bodies.set_filter_open(panel, false);
        assert_eq!(host.of(panel), Vec::<String>::new());
        host.bodies.set_filter_open(panel, true);
        host.bodies.set_filter_open(panel, true);
        assert_eq!(host.of(panel), ["filter_open true"]);
        host.bodies.set_filter_open(panel, false);
        assert_eq!(host.of(panel), ["filter_open false"]);

        // Строка осталась открытой, а тело построено заново: новое тело о ней ещё не знает.
        host.bodies.set_filter_open(panel, true);
        host.fixture
            .state
            .panel_status
            .insert(panel, PanelStatus::StateNewer);
        assert_eq!(host.of(panel), ["filter_open true", "close"]);
        host.bodies.set_filter_open(panel, true);
        host.fixture
            .state
            .panel_status
            .insert(panel, PanelStatus::Ready);
        host.sync();
        host.bodies.set_filter_open(panel, true);
        assert_eq!(
            host.of(panel).last().map(String::as_str),
            Some("filter_open true")
        );

        // Панели без тела вызов не достаётся.
        host.bodies.set_filter_open(id(250), true);
    }

    #[test]
    fn key_action_without_args_asks_the_view_and_is_refused_when_it_gives_none() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        host.sync();
        let request = |name: &str, args| {
            KeyOutcome::Request(PanelRequest::Command {
                name: name.to_owned(),
                args,
            })
        };
        assert_eq!(
            host.bodies.key_request(panel, "demo-list.back", None),
            Ok(request("demo-list.back", json!({})))
        );
        // Пример `args` манифеста не подставляется: вид аргументов не дал — действия нет.
        let refused = host.bodies.key_request(panel, "demo-list.select", None);
        assert_eq!(refused, Err(KeyRefusal::NoArgs));
        assert_eq!(
            KeyRefusal::NoArgs.text("demo-list.select"),
            "«demo-list.select» не выполнено: панель не дала аргументы"
        );
        // `args` привязки идут как есть, вид о них не спрашивают.
        assert_eq!(
            host.bodies
                .key_request(panel, "demo-list.select", Some(json!({ "key": "b" }))),
            Ok(request("demo-list.select", json!({ "key": "b" })))
        );
        assert_eq!(
            host.bodies.key_request(id(250), "demo-list.back", None),
            Err(KeyRefusal::NoBody)
        );
    }

    /// Действие вида из `panel.command` идёт тем же путём, что клавиша без `args`: отказ без тела
    /// оставляет прежний отказ ядра, остальные отказы становятся отказом модели плагина.
    #[test]
    fn view_command_refusals_and_replies_keep_the_panel_command_shape() {
        let view = CoreError::plugin_refusal(
            None,
            VIEW_ACTION,
            "действие исполняет вид панели",
            "name",
            &serde_json::Map::new(),
        );
        assert!(is_view_action(&view));
        let data = CoreError::plugin_refusal(
            None,
            "row_foreign",
            "строка не из раздела",
            "row",
            &serde_json::Map::new(),
        );
        assert!(!is_view_action(&data));
        assert!(!is_view_action(&CoreError::not_found(
            shellio_core::Entity::Panel,
            id::<PanelId>(250)
        )));

        assert_eq!(command_refusal(KeyRefusal::NoBody, "settings.unbind"), None);
        let refused = command_refusal(KeyRefusal::NotApplicable, "settings.unbind").unwrap();
        assert_eq!(
            (refused.field.as_str(), refused.reason.as_str()),
            ("name", "not_applicable")
        );
        assert_eq!(
            refused.message,
            "«settings.unbind» не выполнено: к строке под курсором не относится"
        );
        let refused = command_refusal(KeyRefusal::NoArgs, "settings.record").unwrap();
        assert_eq!(refused.reason, "no_args");

        let exit = Refusal::new(
            "",
            "keymap_exit_chord",
            "Аккорд выхода нельзя оставить без клавиши.",
        );
        let error = plugin_error(&exit);
        assert_eq!(error.detail_str("reason"), Some("keymap_exit_chord"));
        assert_eq!(
            error.message(),
            "Аккорд выхода нельзя оставить без клавиши."
        );
        assert_eq!(refusal(&Failure::Core(error.clone())), exit);
        assert_eq!(failure_error(&Failure::Core(error.clone())), error);
        assert_eq!(
            failure_error(&Failure::NoReply).detail_str("reason"),
            Some("no_reply")
        );

        let panel = id(7);
        assert_eq!(
            view_reply(panel, Revision(12)),
            Reply {
                revision: Revision(12),
                value: ReplyValue::Command(CommandValue::Panel { panel }),
            }
        );
    }

    #[test]
    fn key_action_of_the_row_under_the_cursor_is_answered_by_the_view() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        host.sync();
        // Ответ вида заменяет `panel.command`: запрос идёт хосту как есть.
        assert_eq!(
            host.bodies.key_request(panel, "demo-list.row", None),
            Ok(KeyOutcome::Request(PanelRequest::Intent {
                intent: Intent::ProjectRemove,
                args: json!({ "projects": ["p"] }),
            }))
        );
        assert_eq!(
            host.bodies.key_request(panel, "demo-list.field", None),
            Ok(KeyOutcome::Local)
        );
        assert_eq!(host.of(panel), ["key field"]);
        let refused = host.bodies.key_request(panel, "demo-list.nothing", None);
        assert_eq!(refused, Err(KeyRefusal::NotApplicable));
        assert_eq!(
            KeyRefusal::NotApplicable.text("demo-list.nothing"),
            "«demo-list.nothing» не выполнено: к строке под курсором не относится"
        );
        // `args` привязки идут данным панели: вид о строке не спрашивают.
        assert_eq!(
            host.bodies
                .key_request(panel, "demo-list.row", Some(json!({}))),
            Ok(KeyOutcome::Request(PanelRequest::Command {
                name: "demo-list.row".to_owned(),
                args: json!({}),
            }))
        );
        assert_eq!(host.of(panel), Vec::<String>::new());
    }

    #[test]
    fn intent_goes_to_the_focused_panel_whose_plugin_declares_it() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        let scene = host.scene();
        let down = ViewIntent::List(list_move(ListAction::Down));
        let filter = ViewIntent::Filter {
            text: "та".to_owned(),
        };
        for intent in [&down, &filter] {
            assert_eq!(
                scene::intent_target(&scene, &host.registry, intent),
                Some(panel),
                "{intent:?}"
            );
        }
    }

    #[test]
    fn min_size_stub_deactivates_the_body_once_and_keeps_it() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        host.sync();
        let part = PartKey {
            zone: Zone::Right,
            index: 0,
        };
        // Окно ниже `min_size` демо-списка по высоте: 160 точек тела.
        let wide = host.viewport;
        host.viewport = Viewport {
            height: 190,
            ..wide
        };
        let scene = host.scene();
        let bench = scene.bench.as_ref().unwrap();
        assert!(bench.views[&panel].stub, "тело меньше min_size");
        assert_eq!(bench.views[&panel].host, scene::Host::Part(part));
        assert_eq!(
            host.of(panel),
            ["active false"],
            "под заглушкой тело неактивно"
        );
        assert_eq!(host.of(panel), Vec::<String>::new());

        host.viewport = wide;
        assert_eq!(
            host.of(panel),
            ["active true", "focus_preferred"],
            "та же геометрия: тело не строится и представление не повторяется"
        );
        assert_eq!(host.bodies.built().last(), Some(&(panel, 1)));
    }

    /// Навигатор переезжает из колонки в правую зону, центр и нижнюю зону: тело то же, вариант
    /// представления меняется по зоне (дерево, обзор, крошки), а ниже `min_size` тело неактивно
    /// под заглушкой и возвращается без пересборки.
    #[test]
    fn navigator_moved_across_zones_keeps_its_body_and_follows_the_zone() {
        let mut host = Host::new();
        let navigator = host.fixture.navigator;
        host.sync();
        assert_eq!(
            host.bodies.variant(navigator),
            Some(plugin_navigator::model::SIDE)
        );
        for (zone, variant) in [
            (Zone::Right, plugin_navigator::model::SIDE),
            (Zone::Center, plugin_navigator::model::FULL),
            (Zone::Bottom, plugin_navigator::model::BAR),
        ] {
            host.layout(|layout| layout.move_to_zone(navigator, zone, true).unwrap());
            let calls = host.of(navigator);
            assert!(
                calls
                    .iter()
                    .any(|call| call.starts_with(&format!("adapt {zone:?} "))
                        && call.ends_with(variant)),
                "{zone:?}: {calls:?}"
            );
            assert!(
                !calls.iter().any(|call| call.starts_with("build")),
                "{calls:?}"
            );
            assert_eq!(host.bodies.variant(navigator), Some(variant));
        }
        // Низкое окно: тело нижней зоны меньше `min_size` навигатора, на его месте заглушка.
        let wide = host.viewport;
        host.viewport = Viewport {
            height: 160,
            ..wide
        };
        let scene = host.scene();
        assert!(scene.bench.as_ref().unwrap().views[&navigator].stub);
        assert!(host.of(navigator).contains(&"active false".to_owned()));
        host.viewport = wide;
        assert!(host.of(navigator).contains(&"active true".to_owned()));
        assert_eq!(
            host.bodies
                .built()
                .into_iter()
                .find(|(panel, _)| *panel == navigator),
            Some((navigator, 1))
        );
    }

    #[test]
    fn update_comes_only_with_new_data_and_changes_the_presentation_in_place() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        host.sync();

        // Другая панель меняется, ревизия растёт: списку ничего не приходит.
        let terminal = host.fixture.terminal;
        host.set_data(terminal, &Value::Null);
        assert_eq!(host.of(panel), Vec::<String>::new());

        // Новый выбор: проекция есть, представление прежнее.
        host.set_data(panel, &list("c", false));
        assert_eq!(
            host.of(panel),
            [r#"update {"details":false,"filter":"","history":[],"key":"c"}"#]
        );

        // Детали раскрыты при той же геометрии: тот же вариант, другие регионы.
        host.set_data(panel, &list("c", true));
        assert_eq!(
            host.of(panel),
            [
                r#"update {"details":true,"filter":"","history":[],"key":"c"}"#,
                "adapt Right Narrow drill",
            ]
        );
        assert_eq!(host.of(panel), Vec::<String>::new());
    }

    #[test]
    fn data_changed_out_of_sight_reach_the_presentation_when_shown_again() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        host.sync();
        host.layout(|layout| layout.set_visible(Hideable::Right, false).unwrap());
        host.sync();
        host.set_data(panel, &list("a", true));
        assert_eq!(
            host.of(panel),
            [r#"update {"details":true,"filter":"","history":[],"key":"a"}"#]
        );
        host.layout(|layout| layout.set_visible(Hideable::Right, true).unwrap());
        assert_eq!(
            host.of(panel),
            ["adapt Right Narrow drill", "active true"],
            "фокус скрытие зоны увело к другой панели, показ его не возвращает"
        );
    }

    #[test]
    fn leaving_ready_closes_the_body_once_and_ready_again_builds_a_new_one() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        host.sync();
        let first = host.shell.generations.last().copied().unwrap();

        host.fixture
            .state
            .panel_status
            .insert(panel, PanelStatus::StateNewer);
        assert_eq!(host.of(panel), ["close"], "закрытие без прочих вызовов");
        assert_eq!(
            host.of(panel),
            Vec::<String>::new(),
            "заглушка статуса: тела нет"
        );
        assert_eq!(host.bodies.variant(panel), None);
        assert!(host.bodies.view(panel).is_none());

        host.fixture
            .state
            .panel_status
            .insert(panel, PanelStatus::Ready);
        let again = host.of(panel);
        assert_eq!(
            again.first().map(String::as_str),
            Some(r#"build {"details":false,"filter":"","history":[],"key":"a"}"#)
        );
        assert_eq!(again.last().map(String::as_str), Some("focus_preferred"));
        let second = host.shell.generations.last().copied().unwrap();
        assert_eq!(first.0, second.0);
        assert!(second.1 > first.1, "у нового тела новое поколение");
        assert_eq!(host.bodies.built().last(), Some(&(panel, 2)));
    }

    #[test]
    fn panel_that_is_not_ready_gets_no_body() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        host.fixture
            .state
            .panel_status
            .insert(panel, PanelStatus::StateCorrupt);
        assert_eq!(host.of(panel), Vec::<String>::new());
        assert_eq!(host.bodies.built().last(), Some(&(panel, 0)));
    }

    #[test]
    fn window_leaving_the_workbench_parks_containers_and_keeps_bodies() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        let second = host.second_workbench();
        host.sync();
        assert_eq!(
            host.bodies.built().len(),
            3,
            "тела строятся только для показанной рабочей области"
        );

        host.show(second);
        assert_eq!(
            host.of(panel),
            ["park", "active false", "focused false", "resign"]
        );
        assert!(host.bodies.parked(panel));
        assert_eq!(host.of(panel), Vec::<String>::new(), "парковка один раз");
        assert_eq!(host.bodies.built().len(), 5);

        // Данные припаркованной панели меняются в фоне: тело их получает.
        host.set_data(panel, &list("d", false));
        assert_eq!(
            host.of(panel),
            [r#"update {"details":false,"filter":"","history":[],"key":"d"}"#]
        );

        let first = host.fixture.workbench;
        host.show(first);
        assert_eq!(
            host.of(panel),
            ["active true", "focused true", "focus_preferred"],
            "то же тело встаёт на место"
        );
        assert!(!host.bodies.parked(panel));
        assert_eq!(host.bodies.built()[2], (panel, 1));
    }

    #[test]
    fn panel_closed_while_parked_is_released_once() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        let second = host.second_workbench();
        host.sync();
        host.show(second);
        host.sync();

        let first = host.fixture.workbench;
        let layout = host.fixture.state.layouts.get_mut(&first).unwrap();
        *layout = layout.close(panel).unwrap();
        host.fixture.state.panels.remove(&panel);
        assert_eq!(host.of(panel), ["close", "release"]);
        assert_eq!(host.of(panel), Vec::<String>::new());
        assert!(host.bodies.built().iter().all(|(known, _)| *known != panel));

        host.show(first);
        assert_eq!(
            host.of(panel),
            Vec::<String>::new(),
            "контейнера больше нет"
        );
    }

    #[test]
    fn panel_moved_to_the_shown_workbench_keeps_its_body() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        let second = host.second_workbench();
        host.sync();

        // Переезд в фоновую рабочую область: контейнер паркуется, тело живо.
        let first = host.fixture.workbench;
        let layouts = &mut host.fixture.state.layouts;
        let left = layouts[&first].close(panel).unwrap();
        let arrived = layouts[&second].open(panel, Some(Zone::Center)).unwrap();
        layouts.insert(first, left);
        layouts.insert(second, arrived);
        host.fixture.state.panels.get_mut(&panel).unwrap().workbench = second;
        assert_eq!(
            host.of(panel),
            ["park", "active false", "focused false", "resign"]
        );

        host.show(second);
        assert_eq!(
            host.of(panel),
            [
                "adapt Center Regular split",
                "active true",
                "focused true",
                "focus_preferred"
            ],
            "тело прежнее: только новое представление"
        );
        assert_eq!(
            host.bodies
                .built()
                .into_iter()
                .find(|(known, _)| *known == panel),
            Some((panel, 1))
        );
    }

    /// Переезд панели из рабочей области `from` в центр `to`, как его пишет `panel.open` у
    /// `PerApp`: обе раскладки и запись панели меняются одним снимком.
    fn rehome(host: &mut Host, panel: PanelId, from: WorkbenchId, to: WorkbenchId) {
        let layouts = &mut host.fixture.state.layouts;
        let left = layouts[&from].close(panel).unwrap();
        let arrived = layouts[&to].open(panel, Some(Zone::Center)).unwrap();
        layouts.insert(from, left);
        layouts.insert(to, arrived);
        host.fixture.state.panels.get_mut(&panel).unwrap().workbench = to;
    }

    fn built_of(host: &Host, panel: PanelId) -> Option<u64> {
        host.bodies
            .built()
            .into_iter()
            .find(|(known, _)| *known == panel)
            .map(|(_, built)| built)
    }

    #[test]
    fn parked_panel_moved_into_the_shown_workbench_arrives_with_its_body() {
        let mut host = Host::new();
        let panel = host.add(0x21, "demo-native", Some(json!({"value": "a", "edits": 1})));
        host.layout(|layout| layout.open(panel, Some(Zone::Center)).unwrap());
        let first = host.fixture.workbench;
        let second = host.second_workbench();
        assert_eq!(
            host.of(panel),
            [
                r#"build {"edits":1,"value":"a"}"#,
                "adapt Center Regular center",
                "active true",
                "focused true",
                "focus_preferred"
            ]
        );

        // Окно ушло во вторую рабочую область: контейнер поля припаркован в первой.
        host.show(second);
        assert_eq!(
            host.of(panel),
            ["park", "active false", "focused false", "resign"]
        );
        assert!(host.bodies.parked(panel));

        // Панель позвали в показанную рабочую область: контейнер встаёт в неё с тем же телом.
        rehome(&mut host, panel, first, second);
        assert_eq!(
            host.of(panel),
            ["active true", "focused true", "focus_preferred"],
            "тело прежнее: ни построения, ни закрытия"
        );
        assert!(!host.bodies.parked(panel));
        assert_eq!(built_of(&host, panel), Some(1));

        // Обратно в первую, пока окно во второй: снова парковка, тело живо и получает данные.
        rehome(&mut host, panel, second, first);
        assert_eq!(
            host.of(panel),
            ["park", "active false", "focused false", "resign"]
        );
        host.set_data(panel, &json!({"value": "b", "edits": 2}));
        assert_eq!(host.of(panel), [r#"update {"edits":2,"value":"b"}"#]);
        assert_eq!(built_of(&host, panel), Some(1));
    }

    #[test]
    fn panel_that_lost_the_input_while_its_container_moved_gets_it_back() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        host.sync();

        // Перенос в левую плитку перестраивает корневой сплит: окно сбросило first responder.
        host.held = Some(panel);
        host.layout(|layout| layout.move_to_zone(panel, Zone::Left, false).unwrap());
        assert_eq!(
            host.of(panel),
            ["adapt Left Narrow drill", "focus_preferred"],
            "фокус панели прежний, ввод возвращён в тело"
        );

        // Контейнер ввод удержал: тело не трогается.
        host.shell.holding = Some(panel);
        host.layout(|layout| layout.move_to_zone(panel, Zone::Right, false).unwrap());
        assert_eq!(host.of(panel), ["adapt Right Narrow drill"]);

        // Ввод до перестановки был вне тел панелей: тело его не отбирает.
        host.held = None;
        host.shell.holding = None;
        host.layout(|layout| layout.move_to_zone(panel, Zone::Left, false).unwrap());
        assert_eq!(host.of(panel), ["adapt Left Narrow drill"]);

        // Панель держала ввод, но фокус ушёл другой панели: ввод ей не возвращается.
        host.held = Some(panel);
        let terminal = host.fixture.terminal;
        host.layout(|layout| layout.focus_panel(terminal).unwrap());
        let calls = host.of(panel);
        assert_eq!(calls, ["focused false", "resign"]);
    }

    #[test]
    fn panel_focused_by_a_press_into_its_body_keeps_the_input_where_it_is() {
        let mut host = Host::new();
        let (terminal, panel) = (host.fixture.terminal, host.open_list(list("a", false)));
        host.sync();
        host.layout(|layout| layout.focus_panel(terminal).unwrap());
        host.sync();

        // Щелчок в вид тела: ввод уже в контейнере, когда приходит фокус панели.
        host.shell.holding = Some(panel);
        host.layout(|layout| layout.focus_panel(panel).unwrap());
        assert_eq!(host.of(panel), ["focused true"]);

        // Фокус с клавиатуры: ввод вне контейнера, тело ставит его само.
        host.shell.holding = None;
        host.layout(|layout| layout.focus_panel(terminal).unwrap());
        host.sync();
        host.layout(|layout| layout.focus_panel(panel).unwrap());
        assert_eq!(host.of(panel), ["focused true", "focus_preferred"]);
    }

    #[test]
    fn plugin_without_a_factory_is_asked_again_and_counts_nothing() {
        let mut host = Host::new();
        host.shell.missing = vec!["demo-list"];
        let panel = host.open_list(list("a", false));
        for asked in 1..=2 {
            assert_eq!(host.of(panel), Vec::<String>::new());
            let orders: Vec<u64> = host
                .shell
                .refused
                .iter()
                .filter(|(known, _)| *known == panel)
                .map(|(_, generation)| *generation)
                .collect();
            assert_eq!(orders.len(), asked, "фабрику спрашивает каждая доставка");
            // Тело не состоялось: запрос с его поколением некому отдавать.
            let requests = host.bodies.requests();
            for generation in orders {
                let done: Done = Box::new(|_| {});
                let begun = requests.borrow_mut().begin(panel, generation, done);
                assert!(begun.is_err(), "поколение {generation}");
            }
        }
        assert_eq!(host.bodies.built().last(), Some(&(panel, 0)));
    }

    #[test]
    fn theme_reaches_every_built_body_including_the_parked_one() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        let second = host.second_workbench();
        host.sync();
        host.show(second);
        host.sync();
        assert!(host.bodies.parked(panel));

        let theme = AppTheme::for_cell(Cell {
            appearance: Appearance::Dark,
            contrast: Contrast::Normal,
        });
        for view in host.bodies.views_mut() {
            view.set_theme(&theme);
        }
        let mut themed = std::mem::take(&mut *host.shell.log.borrow_mut());
        themed.sort();
        let mut expected: Vec<String> = host
            .bodies
            .built()
            .into_iter()
            .map(|(panel, _)| format!("{} theme", tag(panel)))
            .collect();
        expected.sort();
        assert_eq!(expected.len(), 5, "тела обеих рабочих областей");
        assert_eq!(themed, expected);
    }

    fn late(site: &str) -> u64 {
        late_callbacks()
            .iter()
            .find(|late| late.site == site)
            .map_or(0, |late| late.count)
    }

    #[test]
    fn outcome_reaches_only_the_last_request_of_a_living_body() {
        let requests = RefCell::new(Requests::<&'static str>::default());
        let panel: PanelId = id(0x40);
        requests.borrow_mut().open(panel, 1);
        let first = begin_request(&requests, panel, 1, "first").unwrap();
        let second = begin_request(&requests, panel, 1, "second").unwrap();
        assert_ne!(first, second);
        assert_eq!(
            requests.borrow_mut().settle(first),
            Settled::Superseded,
            "исход более старого запроса отброшен"
        );
        assert_eq!(settle_request(&requests, second), Some("second"));
        assert_eq!(
            settle_request(&requests, second),
            None,
            "исход отдаётся один раз"
        );
    }

    #[test]
    fn stale_callbacks_are_ignored_and_counted() {
        let requests = RefCell::new(Requests::<&'static str>::default());
        let panel: PanelId = id(0x41);
        let (requests_before, done_before) = (late(LATE_REQUEST), late(LATE_DONE));

        // Запрос тела, которого ещё нет.
        assert_eq!(begin_request(&requests, panel, 1, "early"), None);
        assert!(late(LATE_REQUEST) > requests_before);

        // Исход пришёл после закрытия тела.
        requests.borrow_mut().open(panel, 1);
        let ticket = begin_request(&requests, panel, 1, "closed").unwrap();
        assert_eq!(requests.borrow_mut().close(panel), Some("closed"));
        assert_eq!(requests.borrow_mut().settle(ticket), Settled::Stale);
        assert_eq!(settle_request(&requests, ticket), None);
        assert!(late(LATE_DONE) > done_before);

        // Новое тело той же панели: исход и запрос прежнего поколения ему не достаются.
        requests.borrow_mut().open(panel, 2);
        assert_eq!(requests.borrow_mut().settle(ticket), Settled::Stale);
        assert_eq!(begin_request(&requests, panel, 1, "old sink"), None);
        let fresh = begin_request(&requests, panel, 2, "fresh").unwrap();
        assert_eq!(settle_request(&requests, fresh), Some("fresh"));
    }

    #[test]
    fn closing_a_body_drops_its_pending_outcome() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        host.sync();
        let (owner, generation) = host.shell.generations.last().copied().unwrap();
        assert_eq!(owner, panel);
        let requests = host.bodies.requests();
        let called = Rc::new(RefCell::new(Vec::new()));
        let done: Done = {
            let called = Rc::clone(&called);
            Box::new(move |outcome| called.borrow_mut().push(outcome.is_ok()))
        };
        let ticket = begin_request(&requests, panel, generation, done).unwrap();

        host.fixture
            .state
            .panel_status
            .insert(panel, PanelStatus::MigrateFailed);
        host.sync();
        assert!(settle_request(&requests, ticket).is_none());
        assert!(
            called.borrow().is_empty(),
            "закрытое тело исхода не получает"
        );
    }

    fn page_request(offset: u32) -> PageRequest {
        PageRequest {
            section: PageSection::All,
            order: PageOrder::Name,
            query: None,
            matching: PageMatch::Substring,
            offset,
            limit: PAGE_LIMIT,
        }
    }

    #[test]
    fn every_page_read_of_a_living_body_gets_its_own_answer() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        host.sync();
        let owner = host.shell.generations.last().copied().unwrap();
        assert_eq!(owner.0, panel);
        let pages = host.bodies.pages();
        let sent = Rc::new(RefCell::new(Vec::new()));
        let reader = page_reader(owner, Rc::clone(&pages), {
            let sent = Rc::clone(&sent);
            move |ticket, request| sent.borrow_mut().push((ticket, request))
        });
        let answers = Rc::new(RefCell::new(Vec::new()));
        let done = |answers: &Rc<RefCell<Vec<u32>>>| -> PageDone {
            let answers = Rc::clone(answers);
            Box::new(move |outcome| {
                answers
                    .borrow_mut()
                    .push(outcome.map_or(u32::MAX, |page| page.request.offset));
            })
        };

        // Два чтения в пути: исход получает каждое, а не только последнее, в порядке ответов.
        reader.read(page_request(0), done(&answers));
        reader.clone().read(page_request(100), done(&answers));
        assert!(answers.borrow().is_empty(), "чтение не ждёт ответа");
        let flying = sent.borrow_mut().drain(..).collect::<Vec<_>>();
        assert_eq!(flying.len(), 2);
        for (ticket, request) in flying.into_iter().rev() {
            let answer = settle_page(&pages, ticket).unwrap();
            answer(Ok(CatalogPage {
                revision: 1,
                workspace: String::new(),
                request,
                rows: Vec::new(),
                totals: PageTotals::default(),
            }));
            assert!(pages.borrow_mut().settle(ticket).is_none(), "исход один");
        }
        assert_eq!(*answers.borrow(), [100, 0]);

        // Тело закрыто с чтением в пути: ответ ему не достаётся, поздний вызов посчитан.
        reader.read(page_request(0), done(&answers));
        let (ticket, _) = sent.borrow_mut().pop().unwrap();
        host.fixture
            .state
            .panel_status
            .insert(panel, PanelStatus::MigrateFailed);
        host.sync();
        let done_before = late(LATE_DONE);
        assert!(settle_page(&pages, ticket).is_none());
        assert!(late(LATE_DONE) > done_before);

        // Читатель закрытого тела ничего не шлёт, новое тело той же панели его чтений не получает.
        let requests_before = late(LATE_REQUEST);
        reader.read(page_request(0), done(&answers));
        assert!(sent.borrow().is_empty());
        assert!(late(LATE_REQUEST) > requests_before);
        host.fixture.state.panel_status.remove(&panel);
        host.sync();
        let reborn = host.shell.generations.last().copied().unwrap();
        assert_ne!(reborn, owner);
        reader.read(page_request(0), done(&answers));
        assert!(sent.borrow().is_empty());
        assert_eq!(*answers.borrow(), [100, 0]);
    }

    #[test]
    fn page_read_is_bound_to_the_workspace_of_its_panel() {
        let fixture = fixture();
        let project = fixture.state.workbenches[&fixture.workbench].project;
        let workspace = fixture.state.projects[&project].workspace;
        let request = page_request(100);
        assert_eq!(
            page_route(Some(&fixture.state), fixture.terminal, &request),
            Ok(projections::page_query(workspace, &request))
        );
        let reason = |state: Option<&State>, panel, request: &PageRequest| {
            page_route(state, panel, request).map_err(|refusal| refusal.reason)
        };
        // Без зеркала и без записи панели воркспейс за вид никто не выбирает.
        let no_source = Err("no_source".to_owned());
        assert_eq!(reason(None, fixture.terminal, &request), no_source);
        assert_eq!(reason(Some(&fixture.state), id(0x7e), &request), no_source);
        for limit in [0, PAGE_LIMIT + 1] {
            let wide = PageRequest {
                limit,
                ..request.clone()
            };
            assert_eq!(
                reason(Some(&fixture.state), fixture.terminal, &wide),
                Err("invalid_args".to_owned())
            );
        }
    }

    #[test]
    fn requests_of_a_body_become_commands_of_its_panel() {
        let panel: PanelId = id(0x42);
        assert_eq!(
            request_command(
                None,
                panel,
                PanelRequest::Command {
                    name: "demo-list.select".into(),
                    args: json!({"key": "c"}),
                }
            ),
            Ok(Routed::interface(Command::PanelCommand {
                panel,
                name: "demo-list.select".into(),
                args: Some(json!({"key": "c"})),
            }))
        );
        assert_eq!(
            request_command(
                None,
                panel,
                PanelRequest::Open {
                    plugin: "demo-native".into(),
                    args: None,
                }
            ),
            Ok(Routed::interface(Command::PanelOpen {
                plugin: "demo-native".into(),
                workbench: None,
                zone: None,
                args: None,
            }))
        );
    }

    #[test]
    fn intent_of_a_body_is_bound_to_the_workspace_of_its_panel() {
        let fixture = fixture();
        let project = fixture.state.workbenches[&fixture.workbench].project;
        let workspace = fixture.state.projects[&project].workspace;
        let request = PanelRequest::Intent {
            intent: Intent::ProjectOpen,
            args: json!({"project": project.to_string()}),
        };
        assert_eq!(
            request_command(Some(&fixture.state), fixture.terminal, request.clone()),
            Ok(Routed::Core {
                command: Command::ProjectOpen { project },
                scope: TreeScope::Workspace(workspace),
            })
        );
        let refused = request_command(None, fixture.terminal, request).unwrap_err();
        assert_eq!(refused.reason, "no_source");
    }

    #[test]
    fn panel_opened_by_a_body_goes_to_the_workbench_of_its_panel() {
        let fixture = fixture();
        let open = || PanelRequest::Open {
            plugin: "demo-native".into(),
            args: None,
        };
        let workbench_of = |routed| match routed {
            Ok(Routed::Core {
                command: Command::PanelOpen { workbench, .. },
                scope: TreeScope::All,
            }) => workbench,
            other => panic!("ожидалась panel.open, получено {other:?}"),
        };
        let state = Some(&fixture.state);
        assert_eq!(
            workbench_of(request_command(state, fixture.terminal, open())),
            Some(fixture.workbench)
        );
        // Панели в зеркале нет или зеркала ещё нет: рабочую область выбирает ядро.
        assert_eq!(workbench_of(request_command(state, id(0x43), open())), None);
        assert_eq!(
            workbench_of(request_command(None, fixture.terminal, open())),
            None
        );
    }

    #[test]
    fn refusals_of_the_core_keep_their_reason_for_the_body() {
        let refused = refusal(&Failure::Core(CoreError::invalid_argument(
            "value",
            "value_too_long",
            "значение длиннее 256 символов",
        )));
        assert_eq!(
            (
                refused.field.as_str(),
                refused.reason.as_str(),
                refused.message.as_str()
            ),
            ("value", "value_too_long", "значение длиннее 256 символов")
        );
        let busy = refusal(&Failure::Core(CoreError::busy()));
        assert_eq!((busy.field.as_str(), busy.reason.as_str()), ("", "busy"));
        assert_eq!(refusal(&Failure::NoReply).reason, "no_reply");
        assert_eq!(refusal(&Failure::NoCore).reason, "no_core");
    }

    /// Ход массового действия каталога через хост: состав `preview` из ответа ядра доходит до
    /// `bulk::Flow`, подтверждение уходит тем же маршрутом намерения, а настоящие отказы ядра
    /// `set_changed` и `move_blocked` сохраняют причину и снова просят `preview`.
    #[test]
    fn bulk_flow_of_the_catalog_runs_through_the_host() {
        use plugin_projects::bulk::{Action, Flow, Stage};
        use shellio_core::{
            Cause, CauseKind, CommandValue, MemberState, Reply, ReplyValue, Revision, SetMember,
        };
        use shellio_plugin_view::Answer;

        let fixture = fixture();
        let state = Some(&fixture.state);
        let (a, b): (ProjectId, ProjectId) = (id(0x61), id(0x62));
        let (mut flow, ask) =
            Flow::start(Action::Remove, vec![a.to_string(), b.to_string()]).expect("набор не пуст");
        let route = |ask: plugin_projects::bulk::Ask| match request_command(
            state,
            fixture.terminal,
            PanelRequest::from(ask),
        ) {
            Ok(Routed::Core { command, .. }) => command,
            other => panic!("намерение ушло не ядру: {other:?}"),
        };
        assert!(matches!(
            route(ask),
            Command::ProjectRemove { projects, preview: true } if projects == [a, b]
        ));

        let reply = Reply {
            revision: Revision(7),
            value: ReplyValue::Command(CommandValue::Composition {
                ready: vec![a],
                refused: vec![SetMember {
                    project: b,
                    state: MemberState::Unchanged,
                }],
            }),
        };
        let Answer::Composition(composition) = projections::answer(&reply) else {
            panic!("ответ `preview` без состава");
        };
        flow.composition(composition).expect("состав «Убрать»");
        assert!(matches!(flow.stage(), Stage::Sheet(_)));
        let confirm = flow.confirm().expect("один проект проходит");
        assert!(matches!(
            route(confirm),
            Command::ProjectRemove { projects, preview: false } if projects == [a]
        ));

        let changed = refusal(&Failure::Core(CoreError::set_changed(
            "project.remove",
            &[SetMember {
                project: a,
                state: MemberState::Missing,
            }],
        )));
        assert_eq!(changed.reason, "set_changed");
        let again = flow.refused(&changed.reason).expect("новый состав");
        assert!(matches!(
            route(again),
            Command::ProjectRemove { projects, preview: true } if projects == [a, b]
        ));

        let cause = Cause {
            id: "c1".to_owned(),
            kind: CauseKind::Assignment,
            project: a,
            title: "поручение".to_owned(),
            related: Vec::new(),
        };
        let blocked = refusal(&Failure::Core(CoreError::move_blocked(&[cause])));
        assert_eq!(blocked.reason, "move_blocked");
        assert_eq!(
            refusal(&Failure::Core(CoreError::busy())).reason,
            "busy",
            "другой отказ — своей причиной"
        );
    }

    /// Sheet каталога через хост: состав `preview` из ответа ядра открывает sheet, его кнопка
    /// действия подтверждает тем же маршрутом намерения, отказ `set_changed` снова даёт sheet
    /// нового состава, «Отменить» бросает действие.
    #[test]
    fn catalog_sheet_runs_its_flow_through_the_host() {
        use plugin_projects::browse::Browse;
        use plugin_projects::screen::{Acted, Screen};
        use plugin_projects::sheet::{CANCEL, CONFIRM};
        use shellio_core::{CommandValue, MemberState, Reply, ReplyValue, SetMember};
        use shellio_plugin_api::{CatalogLine, CatalogPage, PageTotals};

        let fixture = fixture();
        let state = Some(&fixture.state);
        let (a, b): (ProjectId, ProjectId) = (id(0x61), id(0x62));
        let line = |project: ProjectId, title: &str| CatalogLine {
            id: project.to_string(),
            title: title.to_owned(),
            roots: Vec::new(),
            listed: true,
            position: Some(1),
            removed: false,
            last_opened_at: None,
            workbenches: 0,
        };
        let (mut screen, first) = Screen::new(Browse::default(), 1);
        let page = CatalogPage {
            revision: 1,
            workspace: "w".to_owned(),
            request: first,
            rows: vec![line(a, "alpha"), line(b, "beta")],
            totals: PageTotals {
                listed: 2,
                registered: 2,
                removed: 0,
                found: 2,
            },
        };
        assert_eq!(screen.accept(&page, 10), None);
        let route = |acted: Acted| {
            let Acted::Bulk(ask) = acted else {
                panic!("ожидался шаг массового действия, получено {acted:?}");
            };
            match request_command(state, fixture.terminal, PanelRequest::from(ask)) {
                Ok(Routed::Core { command, .. }) => command,
                other => panic!("намерение ушло не ядру: {other:?}"),
            }
        };
        let preview = |ready: Vec<ProjectId>| Reply {
            revision: Revision(7),
            value: ReplyValue::Command(CommandValue::Composition {
                ready,
                refused: Vec::new(),
            }),
        };

        for project in [a, b] {
            assert_eq!(screen.check_row(&project.to_string()), Acted::Local);
        }
        let start = screen.act("projects.remove").expect("действие каталога");
        assert!(matches!(
            route(start),
            Command::ProjectRemove { projects, preview: true } if projects == [a, b]
        ));
        assert_eq!(
            screen.answer(Ok(projections::answer(&preview(vec![a, b])))),
            Acted::Local
        );
        let sheet = screen.sheet().expect("sheet состава");
        assert_eq!(sheet.title, "Убрать из каталога: 2 проекта");
        assert!(sheet.buttons[CONFIRM].enabled);

        let confirm = screen.sheet_event(SheetEvent::Action(CONFIRM));
        assert!(matches!(
            route(confirm),
            Command::ProjectRemove { projects, preview: false } if projects == [a, b]
        ));
        assert_eq!(screen.sheet(), None, "подтверждение ждёт исхода без sheet");
        let changed = refusal(&Failure::Core(CoreError::set_changed(
            "project.remove",
            &[SetMember {
                project: b,
                state: MemberState::Missing,
            }],
        )));
        let again = screen.answer(Err(changed));
        assert!(matches!(
            route(again),
            Command::ProjectRemove { projects, preview: true } if projects == [a, b]
        ));
        assert_eq!(
            screen.answer(Ok(projections::answer(&preview(vec![a])))),
            Acted::Local
        );
        assert!(screen.sheet().is_some(), "новый состав — снова sheet");

        assert_eq!(screen.sheet_event(SheetEvent::Action(CANCEL)), Acted::Local);
        assert_eq!(screen.flow(), None);
    }

    /// Зеркало ядра ведут события; тело получает проекции воркспейса своей панели при построении
    /// и новые — с событием, которое их изменило.
    #[test]
    fn projections_reach_bodies_with_the_events_of_the_core() {
        use std::sync::Arc;

        use shellio_core::{
            AttentionCount, Cause, CauseKind, Change, Delivery, Event, Mirror, MirrorStep, Snapshot,
        };

        let mut host = Host::new();
        host.shell.projecting = true;
        let list = host.open_list(json!({}));
        let project: ProjectId = id(2);
        let title = host.fixture.state.projects[&project]
            .title
            .as_str()
            .to_owned();
        let mut mirror = Mirror::from_snapshot(Snapshot {
            revision: Revision(1),
            state: Arc::new(host.fixture.state.clone()),
        });
        let built = host.of(list);
        assert_eq!(
            built[1],
            format!("built with project r1 [{title}] causes 0")
        );

        let mut deliver = |host: &mut Host, revision: u64, changes: Vec<Change>| {
            let step = mirror.apply(Delivery::Event(Event {
                revision: Revision(revision),
                changes,
                origin: None,
            }));
            assert_eq!(step, MirrorStep::Applied);
            host.fixture.state = mirror.state().clone();
            host.revision = mirror.revision();
            host.of(list)
        };

        // Событие ядра меняет дерево: вид получает проекции новой ревизии.
        let renamed = Change::ProjectRenamed {
            project,
            title: Title::new("переименован").unwrap(),
        };
        assert_eq!(
            deliver(&mut host, 2, vec![renamed]),
            ["project r2 [переименован] causes 0"]
        );
        // Событие, которое проекций не коснулось, вид не будит.
        assert!(deliver(&mut host, 3, Vec::new()).is_empty());
        // Причины в состояние не входят: их несёт новый ответ `query.causes` на той же ревизии.
        host.causes = CausesView {
            causes: vec![Cause {
                id: "a1".into(),
                kind: CauseKind::AgentWaiting,
                project,
                title: "Агент ждёт ответа".into(),
                related: Vec::new(),
            }],
            attention: vec![AttentionCount {
                workspace: id(1),
                count: 1,
            }],
        };
        assert_eq!(host.of(list), ["project r3 [переименован] causes 1"]);
        assert!(host.of(list).is_empty());
    }

    /// Значения настроек приходят телу при построении и с каждым снимком службы, который их
    /// изменил; видимость зон — при построении и с событием раскладки её рабочей области.
    #[test]
    fn settings_and_zones_reach_bodies_with_the_snapshot_and_the_layout() {
        use shellio_plugin_api::ThemeView;

        let mut host = Host::new();
        host.shell.projecting = true;
        let dark = SettingsProjection {
            version: 2,
            theme: ThemeView::Dark,
            cross_attention: false,
        };
        host.bodies.set_settings(dark);
        let list = host.open_list(json!({}));
        let built = host.of(list);
        // Пустая нижняя зона не показана: её переключение — отказ пустой зоны, как у кнопки.
        let shown = ZonesProjection {
            left: true,
            right: true,
            bottom: false,
        };
        assert_eq!(built[2], format!("built with {dark:?}"));
        assert_eq!(built[3], format!("built with {shown:?}"));

        // Новый снимок с другими значениями — один вызов; тот же снимок тело не будит.
        let attention = SettingsProjection {
            version: 3,
            cross_attention: true,
            ..dark
        };
        host.bodies.set_settings(attention);
        host.bodies.set_settings(attention);
        let panels = [host.fixture.navigator, host.fixture.terminal, list];
        assert_eq!(
            std::mem::take(&mut *host.shell.log.borrow_mut()),
            panels.map(|panel| format!("{} settings {attention:?}", tag(panel)))
        );
        assert!(host.of(list).is_empty());

        // Событие раскладки: левая зона скрыта — видимость зон приходит один раз.
        host.layout(|layout| layout.set_visible(Hideable::Navigator, false).unwrap());
        let hidden = ZonesProjection {
            left: false,
            ..shown
        };
        assert_eq!(host.of(list), [format!("zones {hidden:?}")]);
        assert!(host.of(list).is_empty());
        // Событие, которое зон не коснулось, вид не будит.
        host.revision = Revision(2);
        assert!(host.of(list).is_empty());
    }

    /// Строки редактора клавиш приходят телу при построении и с каждым снимком службы keymap, который
    /// их изменил; повторная доставка того же снимка (служба и действие окна) тела не будит.
    #[test]
    fn keymap_rows_reach_bodies_with_the_snapshot_once() {
        use shellio_plugin_api::{
            EditorRowView, KeySourceView, SlotKeyView, SlotKeysView, SlotView,
        };

        let row = |keys: Vec<SlotKeyView>| EditorRowView {
            action: "layout.zoom".to_owned(),
            args: None,
            title: "Развернуть панель".to_owned(),
            group: Some("Панели".to_owned()),
            icon: "expand".to_owned(),
            slots: vec![SlotKeysView {
                slot: SlotView::Navigation,
                keys,
            }],
        };
        let mut host = Host::new();
        host.shell.projecting = true;
        let first = Rc::new(KeymapProjection {
            version: 1,
            rows: vec![row(vec![SlotKeyView {
                sequence: "Ctrl-w z".to_owned(),
                source: KeySourceView::Default,
            }])],
        });
        host.bodies.set_keymap(&first);
        let list = host.open_list(json!({}));
        let built = host.of(list);
        assert_eq!(built[4], "built with keymap v1 bound 1");

        // Снятие привязки: новая версия без клавиш — один вызов у каждого тела.
        let second = Rc::new(KeymapProjection {
            version: 2,
            rows: vec![row(Vec::new())],
        });
        assert!(host.bodies.set_keymap(&second));
        // Тот же снимок ещё раз, отдельным `Rc`: доставка службы после ответа действия окна.
        assert!(
            !host
                .bodies
                .set_keymap(&Rc::new(KeymapProjection::clone(&second)))
        );
        let panels = [host.fixture.navigator, host.fixture.terminal, list];
        assert_eq!(
            std::mem::take(&mut *host.shell.log.borrow_mut()),
            panels.map(|panel| format!("{} keymap v2 bound 0", tag(panel)))
        );
        assert!(host.of(list).is_empty());

        // Тело, построенное заново, получает последний снимок при построении.
        host.fixture
            .state
            .panel_status
            .insert(list, PanelStatus::StateNewer);
        host.sync();
        host.fixture
            .state
            .panel_status
            .insert(list, PanelStatus::Ready);
        let reborn = host.of(list);
        assert!(
            reborn
                .iter()
                .any(|line| line == "built with keymap v2 bound 0"),
            "{reborn:?}"
        );
    }

    /// Исход записи сочетания доходит только до тела того поколения, которое начало запись.
    #[test]
    fn keymap_outcome_reaches_only_the_body_of_its_generation() {
        let mut host = Host::new();
        let panel = host.open_list(list("a", false));
        host.sync();
        let (_, generation) = *host.shell.generations.last().unwrap();
        let origin = host.bodies.origin(panel).unwrap();
        assert_eq!(origin, SheetBody { panel, generation });
        assert_eq!(host.bodies.origin(id(0x7e)), None);
        let heard = |host: &Host| std::mem::take(&mut *host.shell.log.borrow_mut());
        heard(&host);
        let message = "Команда «Развернуть панель»: Cmd-y. Привязка уже действует.";
        assert!(host.bodies.keymap_saved(origin, message));
        assert_eq!(heard(&host), [format!("{} saved {message}", tag(panel))]);

        // Тело построено заново: исход прежнего поколения отброшен, новое тело его не слышит.
        host.fixture
            .state
            .panel_status
            .insert(panel, PanelStatus::StateNewer);
        host.sync();
        host.fixture
            .state
            .panel_status
            .insert(panel, PanelStatus::Ready);
        host.sync();
        heard(&host);
        assert_ne!(host.bodies.origin(panel), Some(origin));
        assert!(!host.bodies.keymap_saved(origin, message));
        assert!(heard(&host).is_empty());

        // Панель закрыта: исхода некому отдать.
        let reborn = host.bodies.origin(panel).unwrap();
        host.layout(|layout| layout.close(panel).unwrap());
        host.sync();
        assert!(!host.bodies.keymap_saved(reborn, message));
    }

    /// Home без панели получает проекции своего воркспейса из того же кэша, что тела: с ревизией
    /// каталога, а у удалённого воркспейса — ничего.
    #[test]
    fn home_projections_share_the_cache_of_the_bodies() {
        fn home(host: &mut Host, workspace: WorkspaceId) -> Option<Rc<Projections>> {
            host.bodies.projections_of(
                &Frame {
                    state: &host.fixture.state,
                    revision: host.revision,
                    causes: &host.causes,
                    registry: &host.registry,
                    bench: None,
                    visible: host.visible,
                    held: None,
                },
                workspace,
            )
        }

        let mut host = Host::new();
        host.shell.projecting = true;
        let list = host.open_list(json!({}));
        host.of(list);
        let workspace = intents::source_of(Some(&host.fixture.state), list).unwrap();
        let held = home(&mut host, workspace).unwrap();
        // Тело и Home одного воркспейса читают одну проекцию одной ревизии.
        assert!(Rc::ptr_eq(&held, &home(&mut host, workspace).unwrap()));
        assert_eq!(held.revision, 1);
        assert_eq!(held.catalog, 1);

        // Новая ревизия без изменения каталога: проекция новая, ревизия каталога прежняя.
        host.revision = Revision(2);
        let next = home(&mut host, workspace).unwrap();
        assert!(!Rc::ptr_eq(&held, &next));
        assert_eq!((next.revision, next.catalog), (2, 1));

        // Удалённый и неизвестный воркспейс проекций Home не дают.
        assert!(home(&mut host, id(0x7d)).is_none());
        host.fixture
            .state
            .workspaces
            .get_mut(&workspace)
            .unwrap()
            .deleted_at = Some(shellio_core::UnixMillis(1));
        host.revision = Revision(3);
        assert!(home(&mut host, workspace).is_none());
    }
}
