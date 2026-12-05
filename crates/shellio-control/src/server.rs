//! Сервер управляющего сокета над `CoreHandle`: протокол v2 (ADR-0007).
//!
//! Задача на соединение обслуживает запросы по одному, `hello` первым. Подписка делает
//! соединение потоковым до закрытия, медленный подписчик не держит актор и другие
//! соединения: отставший получает `reset` с новым снимком.
//!
//! [`Server::shutdown`] выполняет шаги 1–4 порядка завершения владельца (ADR-0006): закрыть
//! допуск и слушатель, отменить бездействующие соединения и подписки, довести допущенные
//! запросы до ответа, остановить ядро. Шаг 5 — удаление сокета и снятие блокировки — делает
//! держатель [`crate::Ownership`].
//!
//! Запрос `ui` уходит порту [`UiHandler`] владельца со сроком [`UI_TIMEOUT`]: обработчик отмечает
//! начало работы на главном потоке через [`UiGate`], и по сроку сервер отличает работу, которая не
//! начиналась и уже не начнётся (`ui_timeout`), от начатой (`outcome_unknown` у изменяющего
//! запроса).
//!
//! Отказ ядра на `panel.command` сервер предлагает тому же порту ([`UiHandler::view_command`]):
//! действие, которое исполняет вид панели, отвечает вид. Иначе клиент получает отказ ядра.
//!
//! Запрос `keymap` отвечает порт [`KeymapHandler`] службы keymap владельца: без ядра и без главного
//! потока. Подписка keymap — свой поток полных таблиц: первая сразу, дальше последняя на каждое
//! изменение.
//!
//! Запрос `settings` отвечает порт [`SettingsHandler`] службы настроек владельца тем же образом.
//! Изменение и перечитывание ждут порт до срока [`SETTINGS_TIMEOUT`]: по сроку — `unavailable`.

use std::future::{Future, pending, ready};
use std::io;
use std::os::unix::net::UnixListener as StdUnixListener;
use std::panic::resume_unwind;
use std::sync::Arc;
use std::time::Duration;

use shellio_core::{
    Cancel, CauseProvider, Command, CoreError, CoreHandle, PanelId, Reply, SnapshotOwner, TreeScope,
};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{UnixListener, UnixStream};
use tokio::runtime::Handle;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;
use tokio::task::{JoinError, JoinHandle, JoinSet};

use crate::clock::{Clock, Expired, RETRY_INTERVAL};
use crate::codec::{LineError, LineReader, REQUEST_LINE_LIMIT, encode_line};
use crate::error::{ControlError, ControlErrorCode};
use crate::instance::admit_peer;
use crate::keymap::{
    KEYMAP_TIMEOUT, KeymapEdit, KeymapHandler, KeymapRequest, KeymapView, WithoutKeymap,
};
use crate::settings::{
    SETTINGS_TIMEOUT, SettingsHandler, SettingsRefusal, SettingsRequest, SettingsView,
    WithoutSettings,
};
use crate::ui::{UI_TIMEOUT, UiGate, UiRefusal, UiReply, UiRequest};
use crate::wire::{
    CatalogRequest, CausesRequest, Hello, HelloReply, Launch, LaunchReceipt, OkValue, OwnerState,
    PROTOCOL, Rejected, Request, RequestBody, RequestId, Response,
};

/// Срок шагов отмены и отправки при завершении владельца.
pub const SHUTDOWN_GRACE: Duration = Duration::from_secs(1);

/// Срок действия вида панели из `panel.command`: главный поток и, у снятия привязки, запись
/// `keymap.toml` с применением снимка.
pub const VIEW_COMMAND_TIMEOUT: Duration = UI_TIMEOUT.saturating_add(KEYMAP_TIMEOUT);

/// Порт приёма запуска: аргументы повторного запуска передаются обработчику владельца,
/// ответ — квитанция.
pub trait LaunchHandler: Send + Sync + 'static {
    /// Обработать аргументы запуска и вернуть квитанцию.
    fn launch(&self, launch: Launch) -> impl Future<Output = LaunchReceipt> + Send;
}

/// Порт UI владельца: запрос `ui` выполняется на главном потоке.
///
/// Обработчик вызывает [`UiGate::begin`] непосредственно перед работой и не выполняет её, если
/// получил `false`. Future, который сервер отбросил по сроку, ответа не ждёт.
pub trait UiHandler: Send + Sync + 'static {
    /// Выполнить запрос и вернуть ответ или отказ.
    fn ui(
        &self,
        request: UiRequest,
        gate: UiGate,
    ) -> impl Future<Output = Result<UiReply, UiRefusal>> + Send;

    /// Отказанная ядром команда `panel.command` действия `name` панели `panel`: действие, которое
    /// исполняет вид панели, порт отдаёт виду тем же обработчиком, что клавиша, и отвечает после
    /// его исхода. Отказ, который не относится к виду, и вид, которого нет, возвращают `refused`
    /// без изменений. [`UiGate`] — как у [`Self::ui`].
    fn view_command(
        &self,
        panel: PanelId,
        name: String,
        refused: CoreError,
        gate: UiGate,
    ) -> impl Future<Output = Result<Reply, CoreError>> + Send {
        let _ = (panel, name, gate);
        ready(Err(refused))
    }
}

/// Владелец без UI: каждый запрос `ui` получает `no_ui`.
#[derive(Clone, Copy, Debug, Default)]
pub struct WithoutUi;

impl UiHandler for WithoutUi {
    fn ui(
        &self,
        _request: UiRequest,
        _gate: UiGate,
    ) -> impl Future<Output = Result<UiReply, UiRefusal>> + Send {
        ready(Err(UiRefusal::NoUi))
    }
}

/// Сведения сервера для ответа `hello` и срок завершения.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerConfig {
    /// Версия сервера в ответе `hello`.
    pub server: String,
    /// PID владельца в ответе `hello`.
    pub pid: u32,
    /// Срок шагов отмены и отправки при завершении.
    pub grace: Duration,
    /// Каталог состояния владельца задан явно: служебные запросы `causes` принимаются только при
    /// нём.
    pub explicit: bool,
}

impl ServerConfig {
    /// Сведения с версией `server`, PID текущего процесса, сроком [`SHUTDOWN_GRACE`] и неявным
    /// каталогом состояния.
    pub fn new(server: impl Into<String>) -> Self {
        Self {
            server: server.into(),
            pid: std::process::id(),
            grace: SHUTDOWN_GRACE,
            explicit: false,
        }
    }
}

/// Сервер управляющего сокета.
///
/// Брошенный без [`Self::shutdown`] сервер закрывает допуск и слушатель и отменяет
/// соединения, но ядро не останавливает.
pub struct Server<
    C: Clock,
    L: LaunchHandler,
    U: UiHandler = WithoutUi,
    K: KeymapHandler = WithoutKeymap,
    S: SettingsHandler = WithoutSettings,
> {
    shared: Arc<Shared<C, L, U, K, S>>,
    accept: Option<JoinHandle<()>>,
}

impl<C: Clock, L: LaunchHandler, U: UiHandler, K: KeymapHandler, S: SettingsHandler> std::fmt::Debug
    for Server<C, L, U, K, S>
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server")
            .field("config", &self.shared.config)
            .field("leaving", &self.shared.is_leaving())
            .finish_non_exhaustive()
    }
}

/// Состояние допуска: `None` — владелец готов, `Some` — уходит, со сроком шагов завершения.
type Leaving<D> = watch::Sender<Option<D>>;

struct Shared<C: Clock, L, U, K, S> {
    core: CoreHandle,
    launcher: L,
    ui: U,
    keymap: K,
    settings: S,
    clock: C,
    config: ServerConfig,
    leaving: Leaving<C::Deadline>,
    hooks: hooks::ServerHooks,
}

impl<C: Clock, L, U, K, S> Shared<C, L, U, K, S> {
    fn is_leaving(&self) -> bool {
        self.leaving.borrow().is_some()
    }

    fn owner_state(&self) -> OwnerState {
        if self.is_leaving() {
            OwnerState::Leaving
        } else {
            OwnerState::Ready
        }
    }

    /// Завершается, когда истекает срок шагов завершения. До перехода в `leaving` не
    /// завершается.
    async fn cut(&self) {
        let mut leaving = self.leaving.subscribe();
        let deadline = wait_leaving(&mut leaving).await;
        let _ = self.clock.within(deadline, pending::<()>()).await;
    }
}

/// Дождаться перехода в `leaving` и вернуть срок шагов завершения.
async fn wait_leaving<D: Copy>(leaving: &mut watch::Receiver<Option<D>>) -> D {
    let deadline = leaving
        .wait_for(Option::is_some)
        .await
        .ok()
        .and_then(|state| *state);
    match deadline {
        Some(deadline) => deadline,
        // Отправитель живёт в `Shared`, пока живы задачи сервера.
        None => pending().await,
    }
}

impl<C: Clock, L: LaunchHandler, U: UiHandler> Server<C, L, U> {
    /// [`Server::start_with_keymap`] без службы keymap: запрос `keymap` отвечает пустой таблицей.
    pub fn start(
        runtime: &Handle,
        listener: StdUnixListener,
        core: CoreHandle,
        launcher: L,
        ui: U,
        clock: C,
        config: ServerConfig,
    ) -> io::Result<Self> {
        Self::start_with_keymap(
            runtime,
            listener,
            core,
            launcher,
            ui,
            WithoutKeymap::default(),
            clock,
            config,
        )
    }
}

impl<C: Clock, L: LaunchHandler, U: UiHandler, K: KeymapHandler> Server<C, L, U, K> {
    /// [`Server::start_with_services`] без службы настроек: запрос `settings` отвечает пустым
    /// снимком, изменение — `unavailable`.
    #[allow(clippy::too_many_arguments)]
    pub fn start_with_keymap(
        runtime: &Handle,
        listener: StdUnixListener,
        core: CoreHandle,
        launcher: L,
        ui: U,
        keymap: K,
        clock: C,
        config: ServerConfig,
    ) -> io::Result<Self> {
        Self::start_with_services(
            runtime,
            listener,
            core,
            launcher,
            ui,
            keymap,
            WithoutSettings::default(),
            clock,
            config,
        )
    }
}

impl<C: Clock, L: LaunchHandler, U: UiHandler, K: KeymapHandler, S: SettingsHandler>
    Server<C, L, U, K, S>
{
    /// Запустить сервер на `runtime` над слушателем `listener`, например из
    /// [`crate::Ownership::publish`]. Слушатель переводится в неблокирующий режим. Запросы
    /// `launch` идут обработчику `launcher`, запросы `ui` — порту `ui`, запросы `keymap` — порту
    /// `keymap`, запросы `settings` — порту `settings`.
    #[allow(clippy::too_many_arguments)]
    pub fn start_with_services(
        runtime: &Handle,
        listener: StdUnixListener,
        core: CoreHandle,
        launcher: L,
        ui: U,
        keymap: K,
        settings: S,
        clock: C,
        config: ServerConfig,
    ) -> io::Result<Self> {
        listener.set_nonblocking(true)?;
        let listener = {
            let _entered = runtime.enter();
            UnixListener::from_std(listener)?
        };
        let shared = Arc::new(Shared {
            core,
            launcher,
            ui,
            keymap,
            settings,
            clock,
            config,
            leaving: watch::Sender::new(None),
            hooks: hooks::ServerHooks::new(),
        });
        let accept = runtime.spawn(accept(Arc::clone(&shared), listener));
        Ok(Self {
            shared,
            accept: Some(accept),
        })
    }

    /// Завершить сервер, шаги 1–4 порядка завершения владельца.
    ///
    /// Переход в `leaving` и срок шагов отмены и отправки ([`ServerConfig::grace`]) задаются
    /// при вызове, даже пока future не опрошен: допуск новых операций закрыт, `hello`
    /// отвечает `leaving`, остальные запросы — `owner_leaving`. Future закрывает слушатель,
    /// дожидается конца всех соединений (допущенные запросы доводятся до ответа ядра, ответ
    /// и кадр `owner_leaving` подписке пишутся в пределах срока) и затем останавливает ядро.
    pub fn shutdown(mut self) -> impl Future<Output = ()> + Send + 'static {
        self.leave();
        let accept = self.accept.take();
        let shared = Arc::clone(&self.shared);
        async move {
            if let Some(accept) = accept {
                rethrow(accept.await);
            }
            shared.core.shutdown().await;
        }
    }

    fn leave(&self) {
        let deadline = self.shared.clock.deadline(self.shared.config.grace);
        self.shared.leaving.send_if_modified(|state| {
            if state.is_some() {
                return false;
            }
            *state = Some(deadline);
            true
        });
    }

    /// Крючки тестов.
    #[cfg(feature = "test-support")]
    pub fn hooks(&self) -> &hooks::ServerHooks {
        &self.shared.hooks
    }
}

impl<C: Clock, L: LaunchHandler, U: UiHandler, K: KeymapHandler, S: SettingsHandler> Drop
    for Server<C, L, U, K, S>
{
    fn drop(&mut self) {
        if self.accept.is_some() {
            self.leave();
        }
    }
}

/// Паника задачи сервера — нарушенный инвариант: она пробрасывается.
fn rethrow(joined: Result<(), JoinError>) {
    if let Err(error) = joined
        && error.is_panic()
    {
        resume_unwind(error.into_panic());
    }
}

/// Цикл приёма до `leaving`, затем ожидание конца всех соединений.
async fn accept<C: Clock, L: LaunchHandler, U: UiHandler, K: KeymapHandler, S: SettingsHandler>(
    shared: Arc<Shared<C, L, U, K, S>>,
    listener: UnixListener,
) {
    let mut leaving = shared.leaving.subscribe();
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            biased;
            _ = wait_leaving(&mut leaving) => break,
            Some(joined) = connections.join_next() => rethrow(joined),
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => {
                    // Чужой собеседник закрывается без ответа.
                    if let Some(stream) = admit_peer(stream) {
                        connections.spawn(Connection::new(Arc::clone(&shared), stream).serve());
                    }
                }
                // Нехватка дескрипторов не проходит сама: пауза перед следующей попыткой.
                Err(_) => {
                    let pause = shared.clock.deadline(RETRY_INTERVAL);
                    tokio::select! {
                        _ = wait_leaving(&mut leaving) => {}
                        _ = shared.clock.wait_retry(pause) => {}
                    }
                }
            },
        }
    }
    drop(listener);
    while let Some(joined) = connections.join_next().await {
        rethrow(joined);
    }
}

/// Соединение закончено: клиент ушёл, запись не удалась или сервер его закрыл.
struct Hangup;

/// Прочитанная строка запроса.
enum Incoming {
    Frame(Result<Request, Rejected>),
    TooLong(usize),
    End,
}

impl Incoming {
    fn read(line: Result<Option<&[u8]>, LineError>) -> Self {
        match line {
            Ok(Some(line)) => Self::Frame(Request::parse(line)),
            Err(LineError::TooLong { limit }) => Self::TooLong(limit),
            Ok(None) | Err(LineError::Truncated { .. } | LineError::Io(_)) => Self::End,
        }
    }
}

/// Отказ разбора, который говорит о виде запроса: до `hello` он отвечается
/// `hello_required`.
const fn names_request_kind(code: ControlErrorCode) -> bool {
    match code {
        ControlErrorCode::ScopeRequired | ControlErrorCode::ScopeUnsupported => true,
        ControlErrorCode::HelloRequired
        | ControlErrorCode::ProtocolMismatch
        | ControlErrorCode::MalformedRequest
        | ControlErrorCode::RequestTooLarge
        | ControlErrorCode::OwnerLeaving
        | ControlErrorCode::NotRunning
        | ControlErrorCode::OwnerStarting
        | ControlErrorCode::Unavailable
        | ControlErrorCode::OutcomeUnknown
        | ControlErrorCode::NoUi
        | ControlErrorCode::UiTimeout
        | ControlErrorCode::GalleryOnly
        | ControlErrorCode::IsolatedProfileOnly
        | ControlErrorCode::SettingsUnreadable
        | ControlErrorCode::SettingsWriteFailed
        | ControlErrorCode::InvalidArgument
        | ControlErrorCode::KeymapConflict
        | ControlErrorCode::KeymapForeignBinding
        | ControlErrorCode::KeymapReserved
        | ControlErrorCode::KeymapPanelOverlap
        | ControlErrorCode::KeymapTooLong
        | ControlErrorCode::KeymapExitChord
        | ControlErrorCode::KeymapUnreadable
        | ControlErrorCode::KeymapWriteFailed
        | ControlErrorCode::KeymapEditFailed => false,
    }
}

/// Представление таблицы из снимка службы keymap.
fn table<S: AsRef<KeymapView>>(snapshot: &Arc<S>) -> KeymapView {
    S::as_ref(snapshot).clone()
}

/// Отказ службы настроек как ошибка транспорта.
fn settings_error(refusal: SettingsRefusal) -> ControlError {
    match refusal {
        SettingsRefusal::Unreadable(reason) => ControlError::settings_unreadable(reason),
        SettingsRefusal::WriteFailed(reason) => ControlError::settings_write_failed(reason),
        SettingsRefusal::InvalidArgument(reason) => ControlError::invalid_argument(reason),
        SettingsRefusal::Unavailable(reason) => ControlError::unavailable(reason),
    }
}

/// Отказ обработчика `ui` как ошибка транспорта.
fn ui_error(refusal: UiRefusal) -> ControlError {
    match refusal {
        UiRefusal::NoUi => ControlError::no_ui(),
        UiRefusal::GalleryOnly => ControlError::gallery_only(),
        UiRefusal::IsolatedProfileOnly => ControlError::isolated_profile_only(),
        UiRefusal::CoreBusy => ControlError::ui_timeout(UI_TIMEOUT),
        UiRefusal::Settings(refusal) => settings_error(refusal),
    }
}

fn transport_error(id: Option<RequestId>, error: ControlError) -> Response {
    Response::Error { id, error }
}

struct Connection<C: Clock, L, U, K, S> {
    shared: Arc<Shared<C, L, U, K, S>>,
    reader: LineReader<BufReader<OwnedReadHalf>>,
    writer: OwnedWriteHalf,
    leaving: watch::Receiver<Option<C::Deadline>>,
    greeted: bool,
    /// Владелец снимков порядка выбора этого соединения.
    owner: SnapshotOwner,
    /// Соединение открывало снимки: в конце их надо освободить.
    snapshots: bool,
}

impl<C: Clock, L: LaunchHandler, U: UiHandler, K: KeymapHandler, S: SettingsHandler>
    Connection<C, L, U, K, S>
{
    fn new(shared: Arc<Shared<C, L, U, K, S>>, stream: UnixStream) -> Self {
        let (reader, writer) = stream.into_split();
        let leaving = shared.leaving.subscribe();
        let owner = shared.core.snapshot_owner();
        Self {
            shared,
            reader: LineReader::new(BufReader::new(reader), REQUEST_LINE_LIMIT),
            writer,
            leaving,
            greeted: false,
            owner,
            snapshots: false,
        }
    }

    /// Снимки порядка соединения освобождаются до закрытия сокета: клиент, увидевший конец
    /// соединения, уже видит их закрытыми.
    async fn serve(mut self) {
        let _ = self.run().await;
        if self.snapshots {
            // Ядро могло уже остановиться: тогда снимков нет.
            let _ = self.shared.core.snapshot_release(self.owner).await;
        }
    }

    /// Запросы по одному. Отмена — только в ожидании строки: прочитанная строка всегда
    /// получает ответ, пусть и `owner_leaving`.
    async fn run(&mut self) -> Result<(), Hangup> {
        loop {
            let incoming = tokio::select! {
                biased;
                line = self.reader.next_line() => Incoming::read(line),
                _ = wait_leaving(&mut self.leaving) => return Err(Hangup),
            };
            match incoming {
                Incoming::Frame(parsed) => {
                    self.answer(parsed).await?;
                    // Клиент, который шлёт строки без перерыва, не держит завершение.
                    if self.shared.is_leaving() {
                        return Err(Hangup);
                    }
                }
                Incoming::TooLong(limit) => {
                    self.send(&transport_error(
                        None,
                        ControlError::request_too_large(limit),
                    ))
                    .await?;
                    return Err(Hangup);
                }
                Incoming::End => return Err(Hangup),
            }
        }
    }

    async fn answer(&mut self, parsed: Result<Request, Rejected>) -> Result<(), Hangup> {
        let Request { id, body } = match parsed {
            Ok(request) => request,
            Err(Rejected { id, error }) => {
                let error = if !self.greeted && names_request_kind(error.code()) {
                    ControlError::hello_required()
                } else {
                    error
                };
                return self.send(&transport_error(id, error)).await;
            }
        };
        if !self.greeted && !matches!(body, RequestBody::Hello(_)) {
            return self
                .send(&transport_error(Some(id), ControlError::hello_required()))
                .await;
        }
        self.shared.hooks.before_admission().await;
        match body {
            RequestBody::Hello(hello) => self.hello(id, hello).await,
            // Допуск закрыт. Проверка не атомарна с переходом, но и не должна быть: допущенный
            // запрос доводится до ответа, а ядро останавливается только после конца всех
            // соединений.
            _ if self.shared.is_leaving() => {
                self.send(&transport_error(Some(id), ControlError::owner_leaving()))
                    .await
            }
            RequestBody::Command { command, scope } => {
                let view = match &command {
                    Command::PanelCommand { panel, name, .. } => Some((*panel, name.clone())),
                    _ => None,
                };
                let result = match (self.command(scope, command).await, view) {
                    (Err(refused), Some((panel, name))) => {
                        match self.view_command(panel, name, refused).await {
                            Ok(result) => result,
                            Err(error) => {
                                self.shared.hooks.before_reply().await;
                                return self.send(&transport_error(Some(id), error)).await;
                            }
                        }
                    }
                    (result, _) => result,
                };
                self.reply(id, result.map(OkValue::Reply)).await
            }
            RequestBody::Query(query) => {
                let result = self.shared.core.query(query).await;
                self.reply(id, result.map(OkValue::Reply)).await
            }
            RequestBody::EventsSince { cursor } => {
                let result = self.shared.core.events_since(cursor).await;
                self.reply(id, result.map(OkValue::EventsSince)).await
            }
            RequestBody::Launch(launch) => {
                let receipt = self.shared.launcher.launch(launch).await;
                self.reply(id, Ok(OkValue::Launch(receipt))).await
            }
            RequestBody::Ui(request) => {
                let result = self.ui(request).await;
                self.shared.hooks.before_reply().await;
                let response = match result {
                    Ok(reply) => Response::Ok {
                        id,
                        value: OkValue::Ui(reply),
                    },
                    Err(error) => transport_error(Some(id), error),
                };
                self.send(&response).await
            }
            RequestBody::Subscribe => self.stream(id).await,
            RequestBody::Keymap(KeymapRequest::Query) => {
                let view = table(&self.shared.keymap.watch().borrow());
                self.keymap_reply(id, view).await
            }
            RequestBody::Keymap(KeymapRequest::Reload) => {
                let applied = self.shared.keymap.reload().await;
                self.keymap_reply(id, table(&applied)).await
            }
            RequestBody::Keymap(KeymapRequest::Subscribe) => self.keymap_stream(id).await,
            RequestBody::Keymap(KeymapRequest::Edit(edit)) => {
                let result = self.keymap_edit(edit).await;
                self.shared.hooks.before_reply().await;
                let response = match result {
                    Ok(value) => Response::Ok { id, value },
                    Err(error) => transport_error(Some(id), error),
                };
                self.send(&response).await
            }
            RequestBody::Settings(SettingsRequest::Query) => {
                let view = S::view(&self.shared.settings.watch().borrow());
                self.settings_reply(id, Ok(view)).await
            }
            RequestBody::Settings(SettingsRequest::Reload) => {
                let settings = &self.shared.settings;
                let applied = self
                    .settings_within(async { Ok(settings.reload().await) })
                    .await;
                self.settings_reply(id, applied).await
            }
            RequestBody::Settings(SettingsRequest::Set { key, value }) => {
                let settings = &self.shared.settings;
                let applied = self.settings_within(settings.set(key, value)).await;
                self.settings_reply(id, applied).await
            }
            RequestBody::Settings(SettingsRequest::Subscribe) => self.settings_stream(id).await,
            RequestBody::Catalog(request) => {
                let result = match request {
                    CatalogRequest::SnapshotOpen { scope, workspace } => {
                        self.snapshots = true;
                        self.shared
                            .core
                            .snapshot_open(self.owner, scope, workspace)
                            .await
                    }
                    CatalogRequest::SnapshotClose { snapshot } => {
                        self.shared.core.snapshot_close(self.owner, snapshot).await
                    }
                };
                self.reply(id, result.map(OkValue::Reply)).await
            }
            RequestBody::Causes(_) if !self.shared.config.explicit => {
                self.shared.hooks.before_reply().await;
                self.send(&transport_error(
                    Some(id),
                    ControlError::isolated_profile_only(),
                ))
                .await
            }
            RequestBody::Causes(request) => {
                let core = &self.shared.core;
                let result = match request {
                    CausesRequest::Set { causes } => {
                        core.set_causes(CauseProvider::Fixture, causes).await
                    }
                    CausesRequest::Clear { id } => {
                        core.clear_cause(CauseProvider::Fixture, id).await
                    }
                };
                self.reply(id, result.map(OkValue::Reply)).await
            }
        }
    }

    /// Команда ядра. Пока она готовится, конец соединения ставит флаг отмены: `project.scan`
    /// не регистрирует находки для ушедшего клиента. Ответ всё равно доводится до записи.
    async fn command(&mut self, scope: TreeScope, command: Command) -> Result<Reply, CoreError> {
        let cancel = Cancel::new();
        let request = self
            .shared
            .core
            .request_cancellable(scope, command, cancel.clone());
        tokio::pin!(request);
        tokio::select! {
            biased;
            result = &mut request => return result,
            () = self.reader.hangup() => cancel.cancel(),
        }
        request.await
    }

    async fn keymap_reply(&mut self, id: RequestId, view: KeymapView) -> Result<(), Hangup> {
        self.shared.hooks.before_reply().await;
        self.send(&Response::Ok {
            id,
            value: OkValue::Keymap(view),
        })
        .await
    }

    /// Запись порта keymap до срока [`KEYMAP_TIMEOUT`]. Запись могла пройти после срока, поэтому
    /// отказ по сроку — `outcome_unknown`, а не повторяемый `unavailable`.
    async fn keymap_edit(&self, edit: KeymapEdit) -> Result<OkValue, ControlError> {
        let deadline = self.shared.clock.deadline(KEYMAP_TIMEOUT);
        match self
            .shared
            .clock
            .within(deadline, self.shared.keymap.edit(edit))
            .await
        {
            Ok(Ok(edited)) => Ok(OkValue::KeymapEdit(Box::new(edited))),
            Ok(Err(refusal)) => Err(ControlError::from(refusal)),
            Err(Expired) => Err(ControlError::outcome_unknown(format_args!(
                "служба keymap не ответила за {} мс",
                KEYMAP_TIMEOUT.as_millis()
            ))),
        }
    }

    /// Ответ порта настроек до срока [`SETTINGS_TIMEOUT`]: по сроку — `unavailable`.
    async fn settings_within<F>(&self, answer: F) -> Result<SettingsView, ControlError>
    where
        F: Future<Output = Result<Arc<S::Snapshot>, SettingsRefusal>> + Send,
    {
        let deadline = self.shared.clock.deadline(SETTINGS_TIMEOUT);
        match self.shared.clock.within(deadline, answer).await {
            Ok(Ok(applied)) => Ok(S::view(&applied)),
            Ok(Err(refusal)) => Err(settings_error(refusal)),
            Err(Expired) => Err(ControlError::unavailable(format_args!(
                "служба настроек не ответила за {} мс",
                SETTINGS_TIMEOUT.as_millis()
            ))),
        }
    }

    async fn settings_reply(
        &mut self,
        id: RequestId,
        result: Result<SettingsView, ControlError>,
    ) -> Result<(), Hangup> {
        self.shared.hooks.before_reply().await;
        let response = match result {
            Ok(view) => Response::Ok {
                id,
                value: OkValue::Settings(view),
            },
            Err(error) => transport_error(Some(id), error),
        };
        self.send(&response).await
    }

    /// Поток подписки настроек до закрытия: как поток keymap, кадр — полный снимок.
    async fn settings_stream(&mut self, id: RequestId) -> Result<(), Hangup> {
        let mut snapshots = self.shared.settings.watch();
        loop {
            let settings = S::view(&snapshots.borrow_and_update());
            self.send(&Response::Settings { id, settings }).await?;
            loop {
                tokio::select! {
                    biased;
                    _ = wait_leaving(&mut self.leaving) => {
                        self.send(&transport_error(Some(id), ControlError::owner_leaving()))
                            .await?;
                        return Err(Hangup);
                    }
                    input = self.reader.next_line() => match input {
                        Ok(Some(_)) => {}
                        Ok(None) | Err(_) => return Err(Hangup),
                    },
                    changed = snapshots.changed() => match changed {
                        Ok(()) => break,
                        Err(_) => return Err(Hangup),
                    },
                }
            }
        }
    }

    /// Поток подписки keymap до закрытия. Получатель заводится раньше первого кадра, поэтому
    /// изменение между ними не теряется. Отставший подписчик получает последнюю таблицу:
    /// промежуточные поколения не гарантируются. Ввод клиента в потоке не отвечается.
    async fn keymap_stream(&mut self, id: RequestId) -> Result<(), Hangup> {
        let mut tables = self.shared.keymap.watch();
        loop {
            let keymap = table(&tables.borrow_and_update());
            self.send(&Response::Keymap { id, keymap }).await?;
            loop {
                tokio::select! {
                    biased;
                    _ = wait_leaving(&mut self.leaving) => {
                        self.send(&transport_error(Some(id), ControlError::owner_leaving()))
                            .await?;
                        return Err(Hangup);
                    }
                    input = self.reader.next_line() => match input {
                        Ok(Some(_)) => {}
                        Ok(None) | Err(_) => return Err(Hangup),
                    },
                    changed = tables.changed() => match changed {
                        Ok(()) => break,
                        // Служба ушла раньше сервера: поток кончается вместе с соединением.
                        Err(_) => return Err(Hangup),
                    },
                }
            }
        }
    }

    /// Запрос `ui` порту владельца под сроком [`UI_TIMEOUT`]. По сроку работа, которая не
    /// начиналась, отменяется (`ui_timeout`, повторяемый). Начатый изменяющий запрос срок не
    /// прерывает, а ответ — `outcome_unknown` без повтора. Начатое чтение по сроку тоже даёт
    /// `ui_timeout`: у него нет последствий.
    async fn ui(&self, request: UiRequest) -> Result<UiReply, ControlError> {
        let gate = UiGate::new();
        let deadline = self.shared.clock.deadline(UI_TIMEOUT);
        let (name, mutation) = (request.name(), request.is_mutation());
        let handled = self
            .shared
            .clock
            .within(deadline, self.shared.ui.ui(request, gate.clone()))
            .await;
        match handled {
            Ok(Ok(reply)) => Ok(reply),
            Ok(Err(refusal)) => Err(ui_error(refusal)),
            Err(Expired) if !gate.cancel() && mutation => {
                Err(ControlError::outcome_unknown(format_args!(
                    "{} начат на главном потоке и не закончен за {} мс",
                    name,
                    UI_TIMEOUT.as_millis()
                )))
            }
            Err(Expired) => Err(ControlError::ui_timeout(UI_TIMEOUT)),
        }
    }

    /// Отказ ядра на `panel.command` порту UI под сроком [`VIEW_COMMAND_TIMEOUT`]: действие вида
    /// панели исполняет вид. Работа, которая не начиналась, по сроку отменяется (`ui_timeout`),
    /// начатая — `outcome_unknown`: снятие привязки могло записать файл.
    async fn view_command(
        &self,
        panel: PanelId,
        name: String,
        refused: CoreError,
    ) -> Result<Result<Reply, CoreError>, ControlError> {
        let gate = UiGate::new();
        let deadline = self.shared.clock.deadline(VIEW_COMMAND_TIMEOUT);
        let label = name.clone();
        let handled = self
            .shared
            .clock
            .within(
                deadline,
                self.shared
                    .ui
                    .view_command(panel, name, refused, gate.clone()),
            )
            .await;
        match handled {
            Ok(result) => Ok(result),
            Err(Expired) if !gate.cancel() => Err(ControlError::outcome_unknown(format_args!(
                "действие вида «{label}» начато на главном потоке и не закончено за {} мс",
                VIEW_COMMAND_TIMEOUT.as_millis()
            ))),
            Err(Expired) => Err(ControlError::ui_timeout(VIEW_COMMAND_TIMEOUT)),
        }
    }

    /// Неверная версия оставляет соединение без приветствия.
    async fn hello(&mut self, id: RequestId, hello: Hello) -> Result<(), Hangup> {
        if hello.protocol != PROTOCOL {
            return self
                .send(&transport_error(
                    Some(id),
                    ControlError::protocol_mismatch(hello.protocol),
                ))
                .await;
        }
        self.greeted = true;
        let reply = HelloReply {
            protocol: PROTOCOL,
            server: self.shared.config.server.clone(),
            pid: self.shared.config.pid,
            owner: self.shared.owner_state(),
        };
        self.send(&Response::Ok {
            id,
            value: OkValue::Hello(reply),
        })
        .await
    }

    async fn reply(
        &mut self,
        id: RequestId,
        result: Result<OkValue, CoreError>,
    ) -> Result<(), Hangup> {
        self.shared.hooks.before_reply().await;
        let response = match result {
            Ok(value) => Response::Ok { id, value },
            Err(error) => Response::CoreError { id, error },
        };
        self.send(&response).await
    }

    /// Поток подписки до закрытия: снимок, события, `reset` при отставании. Ввод клиента
    /// в потоке не отвечается, конец ввода закрывает соединение.
    async fn stream(&mut self, id: RequestId) -> Result<(), Hangup> {
        let (snapshot, mut events) = match self.shared.core.subscribe().await {
            Ok(subscribed) => subscribed,
            Err(error) => return self.send(&Response::CoreError { id, error }).await,
        };
        self.send(&Response::Snapshot { id, snapshot }).await?;
        let mut pause = self.shared.hooks.pause();
        loop {
            let received = tokio::select! {
                biased;
                _ = wait_leaving(&mut self.leaving) => {
                    self.send(&transport_error(Some(id), ControlError::owner_leaving()))
                        .await?;
                    return Err(Hangup);
                }
                input = self.reader.next_line() => match input {
                    Ok(Some(_)) => continue,
                    Ok(None) | Err(_) => return Err(Hangup),
                },
                received = pause.recv(&mut events) => received,
            };
            match received {
                Ok(event) => self.send(&Response::Event { id, event }).await?,
                Err(RecvError::Lagged(_)) => {
                    let (snapshot, fresh) = match self.shared.core.subscribe().await {
                        Ok(subscribed) => subscribed,
                        Err(error) => {
                            self.send(&Response::CoreError { id, error }).await?;
                            return Err(Hangup);
                        }
                    };
                    events = fresh;
                    self.send(&Response::Reset { id, snapshot }).await?;
                }
                Err(RecvError::Closed) => return Err(Hangup),
            }
        }
    }

    /// Записать кадр. После перехода в `leaving` запись ограничена сроком завершения:
    /// по сроку соединение закрывается, оборванный кадр не дописывается.
    async fn send(&mut self, response: &Response) -> Result<(), Hangup> {
        let line = encode_line(response).map_err(|_| Hangup)?;
        tokio::select! {
            biased;
            written = self.writer.write_all(&line) => written.map_err(|_| Hangup),
            () = self.shared.cut() => Err(Hangup),
        }
    }
}

/// Крючки тестов сервера. Продуктовая сборка получает пустые заглушки без состояния.
#[cfg(feature = "test-support")]
pub(crate) mod hooks {
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use shellio_core::Event;
    use tokio::sync::broadcast::{self, error::RecvError};
    use tokio::sync::{oneshot, watch};

    /// Крючки сервера: барьер перед допуском, задержка ответа после квитанции ядра и пауза
    /// чтения событий подписками.
    #[derive(Debug)]
    pub struct ServerHooks {
        admission: Mutex<Option<Gate>>,
        reply: Mutex<Option<Gate>>,
        paused: watch::Sender<bool>,
    }

    impl Default for ServerHooks {
        fn default() -> Self {
            Self {
                admission: Mutex::default(),
                reply: Mutex::default(),
                paused: watch::Sender::new(false),
            }
        }
    }

    #[derive(Debug)]
    struct Gate {
        entered: oneshot::Sender<()>,
        release: oneshot::Receiver<()>,
    }

    impl Gate {
        fn arm(slot: &Mutex<Option<Self>>) -> Hold {
            let (entered_tx, entered_rx) = oneshot::channel();
            let (release_tx, release_rx) = oneshot::channel();
            *lock(slot) = Some(Self {
                entered: entered_tx,
                release: release_rx,
            });
            Hold {
                entered: Some(entered_rx),
                release: release_tx,
            }
        }

        async fn pass(slot: &Mutex<Option<Self>>) {
            let gate = lock(slot).take();
            if let Some(gate) = gate {
                let _ = gate.entered.send(());
                // Отпускает и `release`, и брошенный `Hold`.
                let _ = gate.release.await;
            }
        }
    }

    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Остановленный крючком запрос. Брошенный `Hold` отпускает его.
    #[derive(Debug)]
    pub struct Hold {
        entered: Option<oneshot::Receiver<()>>,
        release: oneshot::Sender<()>,
    }

    impl Hold {
        /// Дождаться, пока запрос дойдёт до крючка.
        pub async fn entered(&mut self) {
            if let Some(entered) = self.entered.take() {
                let _ = entered.await;
            }
        }

        /// Отпустить запрос.
        pub fn release(self) {
            let _ = self.release.send(());
        }
    }

    impl ServerHooks {
        pub(crate) fn new() -> Self {
            Self::default()
        }

        /// Следующий разобранный запрос после проверки `hello` остановится перед допуском
        /// к обработчику, пока его не отпустят.
        pub fn barrier_next_admission(&self) -> Hold {
            Gate::arm(&self.admission)
        }

        /// Следующий ответ команды, чтения, `events_since`, `launch`, `ui`, `keymap` или `settings`
        /// остановится после квитанции ядра или порта и до записи, пока его не отпустят.
        pub fn hold_next_reply(&self) -> Hold {
            Gate::arm(&self.reply)
        }

        /// Подписки перестают читать события ядра. Событие, которое подписка ещё не взяла,
        /// после вызова она не возьмёт до [`Self::resume_subscriptions`].
        pub fn pause_subscriptions(&self) {
            self.paused.send_replace(true);
        }

        /// Подписки снова читают события ядра.
        pub fn resume_subscriptions(&self) {
            self.paused.send_replace(false);
        }

        pub(crate) async fn before_admission(&self) {
            Gate::pass(&self.admission).await;
        }

        pub(crate) async fn before_reply(&self) {
            Gate::pass(&self.reply).await;
        }

        pub(crate) fn pause(&self) -> Pause {
            Pause(self.paused.subscribe())
        }
    }

    /// Чтение событий подписки с паузой крючка.
    pub(crate) struct Pause(watch::Receiver<bool>);

    impl Pause {
        /// Следующее событие. Пауза проверяется раньше события: поставленная до него пауза
        /// его задерживает.
        pub(crate) async fn recv(
            &mut self,
            events: &mut broadcast::Receiver<Event>,
        ) -> Result<Event, RecvError> {
            loop {
                if self.0.wait_for(|paused| !*paused).await.is_err() {
                    return events.recv().await;
                }
                let closed = tokio::select! {
                    biased;
                    paused = self.0.wait_for(|paused| *paused) => paused.is_err(),
                    received = events.recv() => return received,
                };
                if closed {
                    return events.recv().await;
                }
            }
        }
    }
}

#[cfg(not(feature = "test-support"))]
mod hooks {
    use shellio_core::Event;
    use tokio::sync::broadcast::{self, error::RecvError};

    #[derive(Debug)]
    pub(crate) struct ServerHooks;

    impl ServerHooks {
        pub(crate) const fn new() -> Self {
            Self
        }

        pub(crate) async fn before_admission(&self) {}

        pub(crate) async fn before_reply(&self) {}

        pub(crate) fn pause(&self) -> Pause {
            Pause
        }
    }

    pub(crate) struct Pause;

    impl Pause {
        pub(crate) async fn recv(
            &mut self,
            events: &mut broadcast::Receiver<Event>,
        ) -> Result<Event, RecvError> {
            events.recv().await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Отказ записи `ui.appearance.*` вызывающий получает тем же кодом, что `settings.set`.
    #[test]
    fn ui_settings_refusal_keeps_the_settings_code() {
        for (refusal, code) in [
            (
                SettingsRefusal::Unreadable("x".to_owned()),
                ControlErrorCode::SettingsUnreadable,
            ),
            (
                SettingsRefusal::WriteFailed("x".to_owned()),
                ControlErrorCode::SettingsWriteFailed,
            ),
        ] {
            let error = ui_error(UiRefusal::Settings(refusal.clone()));
            assert_eq!(error.code(), code);
            assert_eq!(error, settings_error(refusal));
        }
        assert_eq!(ui_error(UiRefusal::NoUi).code(), ControlErrorCode::NoUi);
    }
}
