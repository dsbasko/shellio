//! Владелец профиля и второй запуск (ADR-0006).
//!
//! Главный поток только создаёт runtime и крутит цикл UI. Всё остальное делает задача
//! runtime: профиль, выбор роли, хранилище и ядро, публикация сокета после готовности ядра и
//! UI, сервер управления, пересылка аргументов второго запуска и порядок завершения. Файловый
//! ввод-вывод идёт через `spawn_blocking`, не на главном потоке и не на рабочих потоках.
//!
//! Ни один выход не выполняет деструкторов: владелец выходит внутри UI после
//! [`Ui::finish_terminate`], второй запуск и отказ старта — через [`Ui::exit`]. Поэтому
//! сервер, ядро и блокировка закрываются явно, до вызова порта.
//!
//! Зеркало состояния UI (ADR-0020) ведёт задача владельца: подписка на ядро, снимок и события
//! уходят порту [`MirrorSink`], разрыв ревизий даёт новый снимок.
//!
//! Запросы `ui` управляющего API сервер передаёт порту [`Ui::ui_request`] через [`UiPort`].

use std::fmt::Display;
use std::future::{Future, pending};
use std::io::{self, Write};
use std::panic::resume_unwind;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use shellio_control::{
    Activation, ClientError, Clock, ControlErrorCode, Exit, Expired, InstanceError, KeymapEdit,
    KeymapEdited, KeymapHandler, KeymapRefusal, Launch, LaunchHandler, LaunchReceipt, OkValue,
    OwnerState, Ownership, RefusedArg, RequestBody, Response, Server, ServerConfig, Session,
    SettingsHandler, SettingsRefusal, SettingsView, TokioClock, UiGate, UiHandler, UiRefusal,
    UiReply, UiRequest, socket_path,
};
use shellio_core::{
    CauseProvider, Core, CoreError, CoreHandle, Delivery, Event, FsRootResolver, MirrorStep,
    PanelId, Reply, SystemClock, SystemIds,
};
use shellio_settings::Settings;
use shellio_store::{Database, Profile, ProfileError, SqlitePersist};
use tokio::runtime::{Builder, Handle, Runtime};
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::sync::watch;
use tokio::task::{JoinHandle, spawn_blocking};

use crate::bodies;
use crate::causes_fixture;
use crate::keymap_service::{
    self, Actions, KeymapChange, KeymapEditError, KeymapPort, KeymapService, KeymapSnapshot,
    Written,
};
use crate::launch::{self, Outgoing, Run, WindowMode};
use crate::plugins;
use crate::settings_service::{self, Change, SettingsError, SettingsPort, SettingsService};

/// Срок второго запуска: подключение, `hello` и отправка `launch`.
pub const SECOND_LAUNCH_TIMEOUT: Duration = Duration::from_secs(10);

/// Срок передачи активации от получения `hello`, но не позже [`SECOND_LAUNCH_TIMEOUT`].
pub const HANDOFF_TIMEOUT: Duration = Duration::from_secs(1);

/// Версия сервера в ответе `hello`.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Имя второго запуска в `hello`.
const CLIENT: &str = concat!("shellio ", env!("CARGO_PKG_VERSION"));

/// Получатель зеркала состояния на главном потоке.
pub trait MirrorSink: Send + Sync + 'static {
    /// Применить доставку к зеркалу и вернуть исход. `None` — главный поток её не выполнил: UI
    /// уже нет.
    fn deliver(&self, delivery: Delivery) -> impl Future<Output = Option<MirrorStep>> + Send;
}

/// Порт UI владельца. Методы зовутся из задач runtime и не ждут главного потока синхронно.
pub trait Ui: MirrorSink {
    /// Готовность главного потока (`applicationDidFinishLaunching`). Готовность, наступившая
    /// до вызова, не теряется.
    fn ready(&self) -> impl Future<Output = ()> + Send;

    /// Роль выбрана: владелец переводит приложение в `.regular` и создаёт окно в режиме
    /// `window`. Возвращает `windowNumber` окна, `None` — окна нет.
    fn become_owner(&self, window: WindowMode) -> impl Future<Output = Option<i64>> + Send;

    /// Ядро загружено, сокет ещё не опубликован: главный поток получает ручку ядра и передаёт ему
    /// первый размер окна внутренним входом (ADR-0009, «Размер окна»). Возвращается после вызова.
    fn attach_core(&self, core: CoreHandle) -> impl Future<Output = ()> + Send;

    /// Действующая таблица keymap для главного потока: первый снимок — до публикации сокета,
    /// дальше каждый новый снимок службы целиком. Возвращается после вызова.
    fn keymap(&self, snapshot: Arc<KeymapSnapshot>) -> impl Future<Output = ()> + Send;

    /// Порт службы keymap для главного потока: действие `keymap.reload` с клавиши перечитывает
    /// файл через него. Возвращается после вызова.
    fn keymap_port(&self, port: KeymapPort) -> impl Future<Output = ()> + Send;

    /// Действующие настройки для главного потока: первый снимок — до публикации сокета, дальше
    /// каждый новый снимок службы настроек целиком. Возвращается после вызова.
    fn settings(&self, snapshot: Arc<Settings>) -> impl Future<Output = ()> + Send;

    /// Служба настроек для главного потока: `settings.set`, `settings.reload` и `ui.appearance.*`
    /// меню, кнопки, клавиши и CLI идут через неё и заканчиваются после применения снимка.
    /// Возвращается после вызова.
    fn settings_control(&self, control: SettingsControl) -> impl Future<Output = ()> + Send;

    /// Выполняет активацию на главном потоке и возвращается после вызова.
    fn activate(&self) -> impl Future<Output = Activation> + Send;

    /// Папки запуска, которые открытие не довело до рабочей области, после активации: окно
    /// показывает форму предложений или уведомление. Возвращается после вызова.
    fn unresolved_folders(&self, folders: launch::Unresolved) -> impl Future<Output = ()> + Send;

    /// Запрос `ui` управляющего API на главном потоке. Работа начинается только после
    /// [`UiGate::begin`] с ответом `true`; срок накладывает сервер.
    fn ui_request(
        &self,
        request: UiRequest,
        gate: UiGate,
    ) -> impl Future<Output = Result<UiReply, UiRefusal>> + Send;

    /// Действие `name` вида панели `panel` из `panel.command`, которое ядро отказало как действие
    /// вида ([`UiHandler::view_command`]): исполняет вид на главном потоке, ответ — после исхода.
    /// Работа начинается только после [`UiGate::begin`] с ответом `true`. UI без окна возвращает
    /// `refused`.
    fn view_command(
        &self,
        panel: PanelId,
        name: String,
        refused: CoreError,
        gate: UiGate,
    ) -> impl Future<Output = Result<Reply, CoreError>> + Send {
        let _ = (panel, name, gate);
        std::future::ready(Err(refused))
    }

    /// Второй запуск перед отправкой `launch`: передать активацию владельцу `pid`, чтобы его
    /// [`Ui::activate`] получил передний план, и вернуть факты передачи. Срок накладывает
    /// [`claim`]: future, не завершившийся в срок, отбрасывается.
    fn hand_off_activation(&self, pid: u32) -> impl Future<Output = Handoff> + Send;

    /// Запрос завершения от UI (`applicationShouldTerminate`). UI без такого запроса не
    /// завершает future никогда.
    fn terminate_requested(&self) -> impl Future<Output = ()> + Send;

    /// Порядок завершения выполнен: UI отпускает приложение, процесс выходит с кодом 0.
    fn finish_terminate(&self);

    /// Второй запуск или отказ старта: процесс выходит с кодом `code` после сброса вывода.
    fn exit(&self, code: u8);
}

/// Факты передачи активации вторым запуском.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handoff {
    /// Второй запуск был активен перед передачей.
    pub self_active: bool,
    /// Приложение владельца найдено по PID.
    pub owner_found: bool,
    /// Ответ запроса активации владельца, `None` — запрос не делался.
    pub activated: Option<bool>,
    /// Ответ LaunchServices на открытие бандла владельца.
    pub reopen: Reopen,
}

/// Ответ LaunchServices на открытие бандла владельца вторым запуском.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reopen {
    /// Запрос не делался: нет UI, приложения владельца или его бандла.
    NotRequested,
    /// LaunchServices открыл экземпляр с этим PID: владельца или другой.
    Opened(u32),
    /// LaunchServices ответил ошибкой с этим кодом; `None` — ни экземпляра, ни ошибки.
    Failed(Option<i64>),
}

/// Исход передачи активации.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandoffOutcome {
    /// Порт вернул факты в срок.
    Done(Handoff),
    /// Срок передачи истёк: `launch` отправляется без неё, если не истёк и срок второго
    /// запуска.
    Expired,
}

/// Строка исхода передачи владельцу `pid` для stderr второго запуска.
pub fn handoff_line(pid: u32, outcome: HandoffOutcome) -> String {
    let prefix = format!("shellio: передача активации pid {pid}");
    match outcome {
        HandoffOutcome::Expired => format!("{prefix}: срок передачи истёк"),
        HandoffOutcome::Done(handoff) => {
            let yes_no = |fact: bool| if fact { "да" } else { "нет" };
            let activated = match handoff.activated {
                Some(true) => "принята",
                Some(false) => "отклонена",
                None => "не запрашивалась",
            };
            let reopen = reopen_text(pid, handoff.reopen);
            format!(
                "{prefix}: второй запуск активен — {}, приложение владельца найдено — {}, \
                 активация владельца — {activated}, LaunchServices — {reopen}",
                yes_no(handoff.self_active),
                yes_no(handoff.owner_found),
            )
        }
    }
}

/// Строка stderr второго запуска перед запросом к LaunchServices: запрос не отменяется, а
/// истёкший срок передачи иначе скрыл бы, что он был.
pub fn reopen_start_line(pid: u32) -> String {
    format!(
        "shellio: передача активации pid {pid}: своей активности нет, открытие владельца через \
         LaunchServices"
    )
}

/// Строка ответа LaunchServices для stderr второго запуска, когда за ним следует ожидание
/// собственной активности: истёкший срок передачи иначе скрыл бы этот факт.
pub fn reopen_line(pid: u32, reopen: Reopen) -> String {
    format!(
        "shellio: передача активации pid {pid}: LaunchServices — {}",
        reopen_text(pid, reopen)
    )
}

fn reopen_text(pid: u32, reopen: Reopen) -> String {
    match reopen {
        Reopen::NotRequested => "не запрашивался".to_owned(),
        Reopen::Opened(opened) if opened == pid => "открыл владельца".to_owned(),
        Reopen::Opened(opened) => format!("открыл pid {opened}, не владельца"),
        Reopen::Failed(Some(code)) => format!("ошибка {code}"),
        Reopen::Failed(None) => "без экземпляра и ошибки".to_owned(),
    }
}

/// Передача активации вторым запуском в [`claim`]: вызов порта и запись исхода.
pub trait ActivationHandoff: Sync {
    /// Передать активацию владельцу `pid`. Срок накладывает [`claim`].
    fn hand_off(&self, pid: u32) -> impl Future<Output = Handoff> + Send;

    /// Исход передачи владельцу `pid`. Вызывается до отправки `launch`.
    fn outcome(&self, pid: u32, outcome: HandoffOutcome);
}

/// Передача портом [`Ui`]: исход печатается строкой в stderr.
struct UiHandoff<'a, U>(&'a U);

impl<U: Ui> ActivationHandoff for UiHandoff<'_, U> {
    fn hand_off(&self, pid: u32) -> impl Future<Output = Handoff> + Send {
        self.0.hand_off_activation(pid)
    }

    fn outcome(&self, pid: u32, outcome: HandoffOutcome) {
        say_err(handoff_line(pid, outcome));
    }
}

/// Строка в stdout. Закрытый вывод не роняет процесс.
pub fn say(line: impl Display) {
    let _ = writeln!(io::stdout().lock(), "{line}");
}

/// Строка в stderr. Закрытый вывод не роняет процесс.
pub fn say_err(line: impl Display) {
    let _ = writeln!(io::stderr().lock(), "{line}");
}

/// Сбросить stdout и stderr: перед выходом без деструкторов.
pub fn flush_output() {
    let _ = io::stdout().lock().flush();
    let _ = io::stderr().lock().flush();
}

/// Выйти с кодом `code` после сброса вывода.
pub fn exit_process(code: u8) -> ! {
    flush_output();
    std::process::exit(i32::from(code))
}

/// Создать runtime и запустить на нём задачу процесса с разобранными аргументами `run`
/// ([`launch::mode`]). Отказ галерее на профиле по умолчанию ([`launch::gallery_refusal`])
/// вызывающий проверяет до этого вызова. Runtime должен жить до выхода процесса. Главный поток
/// после вызова крутит цикл UI или ждёт [`Ui::exit`] и [`Ui::finish_terminate`].
pub fn start<U: Ui>(
    ui: Arc<U>,
    run: Run,
    profile: Result<Profile, ProfileError>,
) -> io::Result<Runtime> {
    let runtime = Builder::new_multi_thread()
        .enable_all()
        .thread_name("shellio-owner")
        .build()?;
    let main = runtime.spawn(process(Arc::clone(&ui), run, profile));
    runtime.spawn(async move {
        match main.await {
            Ok(Finish::Terminate) => ui.finish_terminate(),
            Ok(Finish::Exit(exit)) => ui.exit(exit.code()),
            Err(error) => {
                say_err(format_args!("shellio: задача процесса упала: {error}"));
                ui.exit(Exit::Failure.code());
            }
        }
    });
    Ok(runtime)
}

/// Чем кончилась задача процесса.
enum Finish {
    /// Владелец выполнил порядок завершения.
    Terminate,
    /// Второй запуск или отказ старта.
    Exit(Exit),
}

/// Отказ старта: сообщение и код 1.
fn fail(reason: impl Display) -> Finish {
    say_err(format_args!("shellio: запуск не удался: {reason}"));
    Finish::Exit(Exit::Failure)
}

/// Синхронная работа на потоке `spawn_blocking`. Паника пробрасывается.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match spawn_blocking(work).await {
        Ok(value) => value,
        Err(error) => match error.try_into_panic() {
            Ok(panic) => resume_unwind(panic),
            // Отмена бывает только при остановке runtime, а он живёт до выхода процесса.
            Err(_) => pending().await,
        },
    }
}

async fn process<U: Ui>(ui: Arc<U>, run: Run, profile: Result<Profile, ProfileError>) -> Finish {
    let profile = match profile {
        Ok(profile) => profile,
        Err(error) => return fail(format_args!("профиль не вычислен: {error}")),
    };
    let state = profile.clone();
    let args = run.args.clone();
    let prepared = blocking(move || {
        state
            .ensure_state_dir()
            .map_err(|error| error.to_string())?;
        launch::outgoing_from(args, std::env::current_dir())
    })
    .await;
    let outgoing = match prepared {
        Ok(outgoing) => outgoing,
        Err(reason) => return fail(reason),
    };
    let forwarded = run.forwarded(&outgoing.launch);
    match claim(
        &profile,
        TokioClock,
        SECOND_LAUNCH_TIMEOUT,
        &forwarded,
        &UiHandoff(&*ui),
    )
    .await
    {
        Ok(Claim::Owner(ownership)) => serve(ui, profile, ownership, outgoing, run.window).await,
        Ok(Claim::Second(second)) => Finish::Exit(second.report(&outgoing.local)),
        Err(error) => fail(error),
    }
}

/// Исход выбора роли.
#[derive(Debug)]
pub enum Claim {
    /// Блокировка взята: процесс — владелец.
    Owner(Ownership),
    /// Второй запуск закончен.
    Second(Second),
}

/// Исход второго запуска.
#[derive(Debug)]
pub enum Second {
    /// Владелец принял аргументы и ответил квитанцией. Код 0.
    Delivered {
        /// PID владельца из `hello`.
        pid: u32,
        /// Квитанция владельца.
        receipt: LaunchReceipt,
    },
    /// Владелец ответил определённым отказом: код по кадру.
    Refused(Response),
    /// После полной отправки `launch` исход неизвестен. Код 74.
    Unknown(ClientError),
    /// Неповторяемый отказ без ответа владельца. Код 1.
    Failed(String),
    /// Срок истёк до отправки `launch`: владелец запускается или перезапускается. Код 75.
    /// Внутри — причина последней попытки.
    Expired(String),
}

impl Second {
    /// Код выхода второго запуска.
    pub fn exit(&self) -> Exit {
        match self {
            Self::Delivered { .. } => Exit::Success,
            Self::Refused(frame) => Exit::of_response(frame),
            Self::Unknown(_) => Exit::OutcomeUnknown,
            Self::Failed(_) => Exit::Failure,
            Self::Expired(_) => Exit::Retry,
        }
    }

    /// Напечатать исход: квитанцию с локальными отказами `local` в stdout, отказ в stderr.
    fn report(&self, local: &[RefusedArg]) -> Exit {
        match self {
            Self::Delivered { pid, receipt } => say(launch::receipt_text(*pid, receipt, local)),
            Self::Refused(frame) => say_err(format_args!(
                "shellio: владелец отказал: {}",
                describe(frame)
            )),
            Self::Unknown(error) => say_err(format_args!(
                "shellio: исход неизвестен, повтор не делается: {error}"
            )),
            Self::Failed(reason) => say_err(format_args!("shellio: {reason}")),
            Self::Expired(last) => say_err(format_args!(
                "shellio: владелец запускается или перезапускается: {last}"
            )),
        }
        self.exit()
    }
}

fn describe(frame: &Response) -> String {
    match frame {
        Response::Error { error, .. } => error.to_string(),
        Response::CoreError { error, .. } => error.to_string(),
        Response::Ok { .. }
        | Response::Snapshot { .. }
        | Response::Event { .. }
        | Response::Reset { .. }
        | Response::Keymap { .. }
        | Response::Settings { .. } => serde_json::to_string(frame).unwrap_or_default(),
    }
}

/// Выбрать роль до срока `timeout`: взять блокировку профиля или передать `launch` владельцу.
///
/// Блокировка занята — подключение к сокету. Сокета нет, его никто не слушает, владелец
/// уходит или отказ пришёл до полной отправки `launch` — ждать попытки по `clock` и снова
/// пробовать блокировку: освободилась — процесс становится владельцем. Каталог состояния уже
/// создан. `handoff` получает PID готового владельца из `hello` и передаёт ему активацию до
/// отправки `launch` под сроком [`HANDOFF_TIMEOUT`] внутри `timeout`. Срок передачи истёк —
/// `launch` всё равно отправляется.
pub async fn claim<C, H>(
    profile: &Profile,
    clock: C,
    timeout: Duration,
    launch: &Launch,
    handoff: &H,
) -> Result<Claim, InstanceError>
where
    C: Clock + Clone,
    H: ActivationHandoff,
{
    let deadline = clock.deadline(timeout);
    let socket = socket_path(profile);
    loop {
        let candidate = profile.clone();
        if let Some(ownership) = blocking(move || Ownership::try_acquire(&candidate)).await? {
            return Ok(Claim::Owner(ownership));
        }
        let reason = match forward(&clock, deadline, &socket, launch, handoff).await {
            Attempt::Done(second) => return Ok(Claim::Second(second)),
            Attempt::Retry(reason) => reason,
        };
        if clock.wait_retry(deadline).await.is_err() {
            return Ok(Claim::Second(Second::Expired(reason)));
        }
    }
}

/// Исход одной попытки передачи.
enum Attempt {
    Done(Second),
    /// `launch` не исполнен: повторить с блокировки.
    Retry(String),
}

fn after_error(error: ClientError) -> Attempt {
    match Exit::of_error(&error) {
        Exit::Retry => Attempt::Retry(error.to_string()),
        Exit::OutcomeUnknown => Attempt::Done(Second::Unknown(error)),
        Exit::Success | Exit::Failure | Exit::Usage | Exit::NotRunning => {
            Attempt::Done(Second::Failed(error.to_string()))
        }
    }
}

async fn forward<C, H>(
    clock: &C,
    deadline: C::Deadline,
    socket: &Path,
    launch: &Launch,
    handoff: &H,
) -> Attempt
where
    C: Clock + Clone,
    H: ActivationHandoff,
{
    let mut session = match Session::connect(clock.clone(), deadline, socket).await {
        Ok(session) => session,
        Err(error) => return Attempt::Retry(error.to_string()),
    };
    let pid = match session.hello(CLIENT).await {
        Ok(Response::Ok {
            value: OkValue::Hello(hello),
            ..
        }) => match hello.owner {
            OwnerState::Ready => hello.pid,
            OwnerState::Leaving => return Attempt::Retry("владелец уходит".to_owned()),
        },
        Ok(frame) => return Attempt::Done(Second::Refused(frame)),
        Err(error) => return after_error(error),
    };
    // Срок передачи выдаётся до вызова порта, а внешний `within` не даёт ему пережить срок
    // второго запуска: тот истёк — `launch` получит отказ до отправки и повтор по сроку.
    let cutoff = clock.deadline(HANDOFF_TIMEOUT);
    let outcome = match clock
        .within(deadline, clock.within(cutoff, handoff.hand_off(pid)))
        .await
    {
        Ok(Ok(facts)) => HandoffOutcome::Done(facts),
        Ok(Err(Expired)) | Err(Expired) => HandoffOutcome::Expired,
    };
    handoff.outcome(pid, outcome);
    match session.request(RequestBody::Launch(launch.clone())).await {
        Ok(Response::Ok {
            value: OkValue::Launch(receipt),
            ..
        }) => Attempt::Done(Second::Delivered { pid, receipt }),
        // Отказ `owner_leaving` даётся до допуска: `launch` не исполнен.
        Ok(Response::Error { error, .. }) if error.code() == ControlErrorCode::OwnerLeaving => {
            Attempt::Retry(error.to_string())
        }
        Ok(frame) => Attempt::Done(Second::Refused(frame)),
        Err(error) => after_error(error),
    }
}

/// Обработчик запуска владельца: и пересланные аргументы, и собственные. Папки открываются
/// действием `folder.open` до активации: окно выходит вперёд уже на последней открытой папке.
/// Неразрешённые папки окно разбирает после активации, квитанция от них не меняется.
struct Launcher<U> {
    ui: Arc<U>,
    core: CoreHandle,
}

impl<U> Clone for Launcher<U> {
    fn clone(&self) -> Self {
        Self {
            ui: Arc::clone(&self.ui),
            core: self.core.clone(),
        }
    }
}

impl<U: Ui> LaunchHandler for Launcher<U> {
    fn launch(&self, launch: Launch) -> impl Future<Output = LaunchReceipt> + Send {
        let ui = Arc::clone(&self.ui);
        let core = self.core.clone();
        async move {
            let args = launch::classify(&launch);
            let paths = args
                .iter()
                .filter_map(|arg| match arg {
                    launch::Arg::Folder(path) => Some(path.clone()),
                    launch::Arg::Refused(_) => None,
                })
                .collect();
            let replies = launch::open_folder_replies(&core, paths).await;
            let unresolved = launch::unresolved(&replies);
            let folders = launch::folder_outcomes(replies.replies);
            let activation = ui.activate().await;
            // Форма и уведомление — после показа окна: скрытое окно sheet не открывает.
            if let Some(unresolved) = unresolved {
                ui.unresolved_folders(unresolved).await;
            }
            let receipt = launch::receipt(activation, args, folders);
            // Строка пишется до квитанции: второй запуск выходит позже неё.
            say(launch::handled_line(&launch, &receipt));
            receipt
        }
    }
}

/// Порт `ui` сервера над портом [`Ui`] владельца.
struct UiPort<U> {
    ui: Arc<U>,
    /// Каталог состояния владельца задан явно.
    explicit: bool,
}

impl<U: Ui> UiHandler for UiPort<U> {
    fn ui(
        &self,
        request: UiRequest,
        gate: UiGate,
    ) -> impl Future<Output = Result<UiReply, UiRefusal>> + Send {
        let admitted = admit_ui(&request, self.explicit);
        let work = admitted.is_ok().then(|| self.ui.ui_request(request, gate));
        async move {
            admitted?;
            match work {
                Some(work) => work.await,
                None => Err(UiRefusal::NoUi),
            }
        }
    }

    /// Главный поток получает только действие вида: другой отказ ядра — данных панели, панели,
    /// аргументов — клиент получает как есть.
    fn view_command(
        &self,
        panel: PanelId,
        name: String,
        refused: CoreError,
        gate: UiGate,
    ) -> impl Future<Output = Result<Reply, CoreError>> + Send {
        let work = bodies::is_view_action(&refused)
            .then(|| self.ui.view_command(panel, name, refused.clone(), gate));
        async move {
            match work {
                Some(work) => work.await,
                None => Err(refused),
            }
        }
    }
}

/// Допуск запроса `ui` до главного потока: `ui.cell`, `ui.window.size`, `ui.latency`,
/// `ui.move_lock`, `ui.drop` и `ui.notifications.hold` принимает только владелец с явным каталогом
/// состояния (ADR-0007, «Уточнено в
/// `prototype-conformance`» и «Уточнено в P1.7 (планирование)»).
/// Отказ приходит до изменения.
pub const fn admit_ui(request: &UiRequest, explicit: bool) -> Result<(), UiRefusal> {
    match request {
        UiRequest::Cell { .. }
        | UiRequest::WindowSize { .. }
        | UiRequest::Latency { .. }
        | UiRequest::MoveLock { .. }
        | UiRequest::Drop { .. }
        | UiRequest::NotificationsHold { .. }
            if !explicit =>
        {
            Err(UiRefusal::IsolatedProfileOnly)
        }
        UiRequest::Cell { .. }
        | UiRequest::WindowSize { .. }
        | UiRequest::Latency { .. }
        | UiRequest::MoveLock { .. }
        | UiRequest::Drop { .. }
        | UiRequest::NotificationsHold { .. }
        | UiRequest::Window
        | UiRequest::Inspect
        | UiRequest::Stats
        | UiRequest::Receipts { .. }
        | UiRequest::Mode
        | UiRequest::History
        | UiRequest::InputJournal
        | UiRequest::Command(_)
        | UiRequest::Filter { .. }
        | UiRequest::Picker { .. }
        | UiRequest::AddForm { .. }
        | UiRequest::Manage { .. }
        | UiRequest::Gallery(_)
        | UiRequest::Overlay
        | UiRequest::PaletteOpen { .. }
        | UiRequest::OverlayClose(_)
        | UiRequest::CmdlineRun { .. }
        | UiRequest::Notifications
        | UiRequest::NotificationRun { .. }
        | UiRequest::KeymapRecord(_) => Ok(()),
    }
}

/// Сигналы завершения владельца.
struct Signals {
    term: Signal,
    int: Signal,
}

impl Signals {
    /// Обработчики ставятся до публикации сокета: сигнал, пришедший раньше, иначе убил бы
    /// процесс и оставил сокет.
    fn install() -> io::Result<Self> {
        Ok(Self {
            term: signal(SignalKind::terminate())?,
            int: signal(SignalKind::interrupt())?,
        })
    }

    /// Дождаться `SIGTERM`, `SIGINT` или запроса UI и назвать причину.
    async fn wait(mut self, ui: &impl Ui) -> &'static str {
        tokio::select! {
            _ = self.term.recv() => "SIGTERM",
            _ = self.int.recv() => "SIGINT",
            () = ui.terminate_requested() => "запрос UI",
        }
    }
}

async fn load_core(profile: Profile) -> Result<CoreHandle, String> {
    let runtime = Handle::current();
    blocking(move || {
        // Реестр собирается до открытия базы: с неверным списком плагинов база не трогается.
        let registry = plugins::shared_registry().map_err(|error| error.to_string())?;
        // Плагин без фабрики вида остался бы пустой панелью: это ошибка запуска, а не окна.
        plugins::factories(&registry).map_err(|error| error.to_string())?;
        let db = Database::open(&profile, &SystemClock)
            .map_err(|error| format!("хранилище не открыто: {error}"))?;
        Core::start(
            &runtime,
            Box::new(SqlitePersist::new(db)),
            Box::new(SystemClock),
            Box::new(SystemIds),
            Arc::new(FsRootResolver),
            registry,
        )
        .map_err(|error| format!("ядро не запущено: {error}"))
    })
    .await
}

/// Поставщик фикстуры причин до публикации сокета: первый `query.causes` уже видит файл профиля.
/// Неверный файл и непринятый набор — строка диагностики, запуск идёт дальше.
async fn load_causes(core: &CoreHandle, profile: &Profile) {
    let (state_dir, explicit) = (profile.state_dir().to_owned(), profile.is_explicit());
    let loaded = blocking(move || causes_fixture::load(&state_dir, explicit)).await;
    if let Some(diagnostic) = loaded.diagnostic {
        say_err(diagnostic);
    }
    if loaded.causes.is_empty() {
        return;
    }
    if let Err(error) = core.set_causes(CauseProvider::Fixture, loaded.causes).await {
        say_err(format_args!(
            "shellio: фикстура причин не принята ядром: {error}"
        ));
    }
}

/// Шаг 5 порядка завершения и отказа старта: свой сокет удаляется, блокировка отпускается
/// последней.
async fn release(ownership: Ownership) {
    if let Err(error) = blocking(move || ownership.release()).await {
        say_err(format_args!(
            "shellio: блокировка отпущена с ошибкой: {error}"
        ));
    }
}

/// Отказ старта после загрузки ядра: ядро останавливается, блокировка отпускается.
async fn abort(core: CoreHandle, ownership: Ownership, reason: String) -> Finish {
    core.shutdown().await;
    release(ownership).await;
    fail(reason)
}

async fn serve<U: Ui>(
    ui: Arc<U>,
    profile: Profile,
    ownership: Ownership,
    outgoing: Outgoing,
    mode: WindowMode,
) -> Finish {
    let signals = match Signals::install() {
        Ok(signals) => signals,
        Err(error) => {
            release(ownership).await;
            return fail(format_args!("обработчики сигналов не поставлены: {error}"));
        }
    };
    let explicit = profile.is_explicit();
    let window = ui.become_owner(mode).await;
    // Разбор незавершённого обновления встанет здесь, до открытия `state.db` (P5.2).
    let core = match load_core(profile.clone()).await {
        Ok(core) => core,
        Err(reason) => {
            release(ownership).await;
            return fail(reason);
        }
    };
    ui.ready().await;
    ui.attach_core(core.clone()).await;
    load_causes(&core, &profile).await;

    // Служба keymap отдаёт первичный снимок до публикации сокета: первый `query.keymap` уже видит
    // таблицу по файлу профиля.
    let keymap = match start_keymap(&profile).await {
        Ok(keymap) => keymap,
        Err(reason) => return abort(core, ownership, reason).await,
    };
    ui.keymap_port(keymap.port()).await;
    // Главный поток получает ту же таблицу до публикации сокета и до строки готовности; запись
    // `keymap.toml` отвечает после того, как он применил снимок.
    let (keymap_control, _keymap_feed) = {
        let ui = Arc::clone(&ui);
        KeymapControl::feed(keymap.port(), move |snapshot| {
            let ui = Arc::clone(&ui);
            async move { ui.keymap(snapshot).await }
        })
        .await
    };
    // Служба настроек — тем же путём: первый снимок до публикации сокета и до первого показа окна.
    let settings = match start_settings(&profile).await {
        Ok(settings) => settings,
        Err(reason) => return abort(core, ownership, reason).await,
    };
    let (settings_control, _settings_feed) = {
        let ui = Arc::clone(&ui);
        SettingsControl::feed(settings.port(), move |snapshot| {
            let ui = Arc::clone(&ui);
            async move { ui.settings(snapshot).await }
        })
        .await
    };
    ui.settings_control(settings_control.clone()).await;

    let (ownership, published) = blocking(move || {
        let mut ownership = ownership;
        let published = ownership.publish();
        (ownership, published)
    })
    .await;
    let listener = match published {
        Ok(listener) => listener,
        Err(error) => return abort(core, ownership, error.to_string()).await,
    };
    let launcher = Launcher {
        ui: Arc::clone(&ui),
        core: core.clone(),
    };
    let server = match Server::start_with_services(
        &Handle::current(),
        listener,
        core.clone(),
        launcher.clone(),
        UiPort {
            ui: Arc::clone(&ui),
            explicit,
        },
        keymap_control,
        settings_control,
        TokioClock,
        ServerConfig {
            explicit,
            ..ServerConfig::new(VERSION)
        },
    ) {
        Ok(server) => server,
        Err(error) => {
            let reason = format!("сервер управления не запущен: {error}");
            return abort(core, ownership, reason).await;
        }
    };
    // Первый снимок зеркала встаёт в очередь главного потока раньше активации собственного
    // запуска: первая отрисовка окна key уже содержит его.
    let _mirror = start_mirror(Arc::clone(&ui), core.clone()).await;
    say(ready_line(
        std::process::id(),
        &socket_path(&profile),
        mode,
        window,
    ));

    for refused in &outgoing.local {
        say(launch::refusal_line(refused));
    }
    launcher.launch(outgoing.launch).await;

    let cause = signals.wait(&*ui).await;
    say(format_args!("shellio: завершение: {cause}"));
    server.shutdown().await;
    drop(keymap);
    drop(settings);
    release(ownership).await;
    Finish::Terminate
}

/// Служба keymap профиля: действия берутся из реестра плагинов процесса, наблюдение включено.
async fn start_keymap(profile: &Profile) -> Result<KeymapService, String> {
    let registry = plugins::shared_registry().map_err(|error| error.to_string())?;
    KeymapService::start(
        &Handle::current(),
        profile.config_dir().to_owned(),
        Actions::of(registry),
        true,
    )
    .await
    .map_err(|reason| format!("служба keymap не запущена: {reason}"))
}

/// Служба настроек профиля, наблюдение включено.
async fn start_settings(profile: &Profile) -> Result<SettingsService, String> {
    SettingsService::start(&Handle::current(), profile.config_dir().to_owned(), true)
        .await
        .map_err(|reason| format!("служба настроек не запущена: {reason}"))
}

/// Снимки службы, которые главный поток уже применил. Применённый снимок отмечает единственный путь
/// доставки — задача [`Applied::feed`], поэтому более новый снимок не перекрывается старым.
#[derive(Clone, Debug)]
struct Applied<T>(watch::Receiver<Arc<T>>);

impl<T: Send + Sync + 'static> Applied<T> {
    /// Доставлять снимки `table` главному потоку через `deliver` (как [`feed_snapshots`]) и
    /// отмечать применённые: первый снимок доставлен до возврата. Задача доставки заканчивается
    /// вместе со службой.
    async fn feed<F, Fut>(table: watch::Receiver<Arc<T>>, deliver: F) -> (Self, JoinHandle<()>)
    where
        F: Fn(Arc<T>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send,
    {
        let (mark, applied) = watch::channel(Arc::clone(&table.borrow()));
        let mark = Arc::new(mark);
        let deliver = Arc::new(deliver);
        let feed = feed_snapshots(table, move |snapshot: Arc<T>| {
            let deliver = Arc::clone(&deliver);
            let mark = Arc::clone(&mark);
            async move {
                deliver(Arc::clone(&snapshot)).await;
                mark.send_replace(snapshot);
            }
        })
        .await;
        (Self(applied), feed)
    }

    /// Действующий снимок службы `current` после того, как главный поток его применил. Задача
    /// доставки ушла — применять больше некому: действует снимок службы.
    async fn wait(&self, current: impl Fn() -> Arc<T>) -> Arc<T> {
        let mut applied = self.0.clone();
        match applied.wait_for(|seen| Arc::ptr_eq(seen, &current())).await {
            Ok(seen) => Arc::clone(&seen),
            Err(_) => current(),
        }
    }
}

/// Порт службы настроек для сервера управления (правило «Ответ после применения»): изменение и
/// перечитывание отвечают, когда главный поток применил действующий снимок.
#[derive(Clone, Debug)]
pub struct SettingsControl {
    port: SettingsPort,
    applied: Applied<Settings>,
}

impl SettingsControl {
    /// Доставлять снимки службы порта `port` главному потоку через `deliver` (как
    /// [`feed_snapshots`]) и отмечать применённые: первый снимок доставлен до возврата. Задача
    /// доставки заканчивается вместе со службой.
    pub async fn feed<F, Fut>(port: SettingsPort, deliver: F) -> (Self, JoinHandle<()>)
    where
        F: Fn(Arc<Settings>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send,
    {
        let (applied, feed) = Applied::feed(port.subscribe(), deliver).await;
        (Self { port, applied }, feed)
    }

    /// Записать изменение и вернуть снимок после того, как главный поток его применил. Отказ
    /// оставляет настройки прежними и отвечает сразу.
    pub async fn change(&self, change: Change) -> Result<Arc<Settings>, SettingsError> {
        self.port.change(change).await?;
        Ok(self.applied().await)
    }

    /// Перечитать `settings.toml` и вернуть снимок после того, как главный поток его применил.
    pub async fn reload_applied(&self) -> Arc<Settings> {
        self.port.reload().await;
        self.applied().await
    }

    /// Действующий снимок после того, как главный поток его применил.
    pub async fn applied(&self) -> Arc<Settings> {
        self.applied.wait(|| self.port.current()).await
    }
}

impl SettingsHandler for SettingsControl {
    type Snapshot = Settings;

    fn view(snapshot: &Settings) -> SettingsView {
        settings_service::view_of(snapshot)
    }

    fn watch(&self) -> watch::Receiver<Arc<Settings>> {
        self.port.subscribe()
    }

    async fn reload(&self) -> Arc<Settings> {
        self.reload_applied().await
    }

    async fn set(
        &self,
        key: String,
        value: serde_json::Value,
    ) -> Result<Arc<Settings>, SettingsRefusal> {
        let (key, value) =
            settings_service::parse_set(&key, &value).map_err(|error| error.refusal())?;
        self.change(Change::Set(key, value))
            .await
            .map_err(SettingsError::refusal)
    }
}

/// Порт службы keymap для сервера управления (ADR-0007, «Уточнено в P1.8 (планирование):
/// редактор клавиш», «Ответ после применения»): `keymap.bind` и `keymap.unbind` отвечают, когда
/// главный поток применил действующую таблицу — маршрутизатор, меню и открытый раздел видят новую
/// клавишу. Чтение и перечитывание идут в службу как есть.
#[derive(Clone, Debug)]
pub struct KeymapControl {
    port: KeymapPort,
    applied: Applied<KeymapSnapshot>,
}

impl KeymapControl {
    /// Доставлять таблицы службы порта `port` главному потоку через `deliver` (как
    /// [`feed_snapshots`]) и отмечать применённые: первая таблица доставлена до возврата.
    pub async fn feed<F, Fut>(port: KeymapPort, deliver: F) -> (Self, JoinHandle<()>)
    where
        F: Fn(Arc<KeymapSnapshot>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send,
    {
        let (applied, feed) = Applied::feed(port.subscribe(), deliver).await;
        (Self { port, applied }, feed)
    }

    /// Записать изменение и вернуть набор эффектов с таблицей после того, как главный поток её
    /// применил. Отказ оставляет таблицу и файл прежними и отвечает сразу.
    pub async fn change(&self, change: KeymapChange) -> Result<Written, KeymapEditError> {
        let written = self.port.edit(change).await?;
        let snapshot = self.applied.wait(|| self.port.current()).await;
        Ok(Written {
            effects: written.effects,
            snapshot,
        })
    }
}

impl KeymapHandler for KeymapControl {
    type Snapshot = KeymapSnapshot;

    fn watch(&self) -> watch::Receiver<Arc<KeymapSnapshot>> {
        self.port.subscribe()
    }

    fn reload(&self) -> impl Future<Output = Arc<KeymapSnapshot>> + Send {
        self.port.apply_file()
    }

    async fn edit(&self, edit: KeymapEdit) -> Result<KeymapEdited, KeymapRefusal> {
        let written = self
            .change(KeymapChange::of(edit))
            .await
            .map_err(|error| error.refusal())?;
        Ok(KeymapEdited {
            effects: keymap_service::effects_view(&written.effects),
            keymap: written.snapshot.view.clone(),
        })
    }
}

/// Передавать снимки службы (таблицы keymap, настроек) получателю `deliver`: действующий снимок
/// доставляется до возврата, каждый следующий — задачей. Отставший получатель видит последний
/// снимок целиком, промежуточные поколения не гарантируются. Задача заканчивается вместе со
/// службой.
pub async fn feed_snapshots<T, F, Fut>(
    mut table: watch::Receiver<Arc<T>>,
    deliver: F,
) -> JoinHandle<()>
where
    T: Send + Sync + 'static,
    F: Fn(Arc<T>) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send,
{
    let first = Arc::clone(&table.borrow_and_update());
    deliver(first).await;
    tokio::spawn(async move {
        while table.changed().await.is_ok() {
            let next = Arc::clone(&table.borrow_and_update());
            deliver(next).await;
        }
    })
}

/// Строка готовности владельца: PID, сокет, режим окна и `windowNumber`. Сценарии берут PID из
/// начала строки, поэтому новые поля только дописываются в конец.
pub fn ready_line(pid: u32, socket: &Path, mode: WindowMode, window: Option<i64>) -> String {
    let window = window.map_or_else(|| "нет".to_owned(), |number| number.to_string());
    format!(
        "shellio: владелец готов, pid {pid}, сокет {}, режим {}, окно {window}",
        socket.display(),
        mode.as_str()
    )
}

/// Запустить зеркало UI: первый снимок ядра доставляется до возврата, события и новые снимки —
/// задачей. Задача заканчивается, когда ядро закрыто или UI больше не выполняет доставок.
pub async fn start_mirror<S: MirrorSink>(sink: Arc<S>, core: CoreHandle) -> JoinHandle<()> {
    let first = deliver_snapshot(&*sink, &core).await;
    tokio::spawn(async move {
        let Some(mut events) = first else {
            return;
        };
        while forward_events(&*sink, &mut events).await {
            match deliver_snapshot(&*sink, &core).await {
                Some(next) => events = next,
                None => return,
            }
        }
    })
}

/// Новая подписка и её снимок зеркалу. `None` — ядро закрыто или UI нет.
async fn deliver_snapshot<S: MirrorSink>(
    sink: &S,
    core: &CoreHandle,
) -> Option<broadcast::Receiver<Event>> {
    let (snapshot, events) = core.subscribe().await.ok()?;
    // Снимок свежей подписки не старее зеркала: исход только подтверждает доставку.
    let _applied: MirrorStep = sink.deliver(Delivery::Snapshot(snapshot)).await?;
    Some(events)
}

/// События подписки зеркалу до разрыва. `true` — зеркалу нужен новый снимок, `false` — ядро
/// закрыто или UI нет.
async fn forward_events<S: MirrorSink>(sink: &S, events: &mut broadcast::Receiver<Event>) -> bool {
    loop {
        let delivery = match events.recv().await {
            Ok(event) => Delivery::Event(event),
            Err(RecvError::Lagged(_)) => Delivery::Reset,
            Err(RecvError::Closed) => return false,
        };
        match sink.deliver(delivery).await {
            None => return false,
            Some(MirrorStep::NeedSnapshot) => return true,
            Some(MirrorStep::Applied | MirrorStep::Ignored) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use shellio_core::test_support::{
        FakeRootResolver, ManualClock as CoreClock, MemoryPersist, SequentialIds, registry,
    };
    use shellio_core::{
        AddFormTab, CatalogSection, Command, CommandValue, Mirror, ProjectOpenOutcome, ReplyValue,
        Revision, Snapshot, UnixMillis, workspace_name,
    };

    use super::*;

    fn keymap_snapshot() -> Arc<KeymapSnapshot> {
        let keymap = shellio_keymap::Keymap::defaults(&[]).unwrap();
        Arc::new(KeymapSnapshot::of(keymap))
    }

    /// Главный поток получает действующую таблицу до возврата, дальше — каждый новый снимок, а
    /// со службой передача заканчивается.
    #[tokio::test]
    async fn keymap_feed_delivers_the_current_table_first_and_then_every_new_one() {
        let first = keymap_snapshot();
        let (publish, table) = watch::channel(Arc::clone(&first));
        let (seen, mut versions) = tokio::sync::mpsc::unbounded_channel();
        let feed = feed_snapshots(table, move |snapshot: Arc<KeymapSnapshot>| {
            let seen = seen.clone();
            async move {
                let _ = seen.send(snapshot);
            }
        })
        .await;
        // Первый снимок уже доставлен: ожидания нет.
        assert!(Arc::ptr_eq(&versions.try_recv().unwrap(), &first));

        let second = keymap_snapshot();
        publish.send(Arc::clone(&second)).unwrap();
        assert!(Arc::ptr_eq(&versions.recv().await.unwrap(), &second));

        drop(publish);
        feed.await.unwrap();
        assert!(versions.recv().await.is_none());
    }

    /// Правило «Ответ после применения» редактора клавиш: `keymap.bind` и `keymap.unbind` сервера
    /// отвечают только после того, как доставка главному потоку применила действующую таблицу, и
    /// отвечают ей; отказ отвечает сразу кодом службы.
    #[tokio::test]
    async fn keymap_edits_answer_after_the_main_thread_applied_the_table() {
        use shellio_control::{KeymapBind, KeymapReplace, KeymapUnbind};

        let dir = tempfile::tempdir().unwrap();
        let registry = plugins::shared_registry().unwrap();
        let service = KeymapService::start(
            &Handle::current(),
            dir.path().join("config"),
            Actions::of(registry),
            false,
        )
        .await
        .unwrap();
        let applied: Arc<std::sync::Mutex<Vec<Arc<KeymapSnapshot>>>> = Arc::default();
        let gate = Arc::new(tokio::sync::Semaphore::new(1));
        let (entered, mut deliveries) = tokio::sync::mpsc::unbounded_channel();
        let (control, _feed) = {
            let (applied, gate) = (Arc::clone(&applied), Arc::clone(&gate));
            KeymapControl::feed(service.port(), move |snapshot| {
                let (applied, gate, entered) =
                    (Arc::clone(&applied), Arc::clone(&gate), entered.clone());
                async move {
                    let _ = entered.send(());
                    gate.acquire().await.unwrap().forget();
                    applied.lock().unwrap().push(snapshot);
                }
            })
            .await
        };
        deliveries.recv().await.unwrap();

        let bind = KeymapEdit::Bind(KeymapBind {
            action: "layout.zoom".to_owned(),
            args: None,
            sequence: "Cmd-Alt-z".to_owned(),
            replace: KeymapReplace::No,
        });
        let task = tokio::spawn({
            let control = control.clone();
            async move { control.edit(bind).await }
        });
        // Доставка новой таблицы начата и задержана: ответа ещё нет.
        deliveries.recv().await.unwrap();
        assert!(!task.is_finished());
        gate.add_permits(1);
        let answer = task.await.unwrap().unwrap();
        let last = Arc::clone(applied.lock().unwrap().last().unwrap());
        assert_eq!(answer.keymap, last.view);
        assert!(answer.keymap.bindings.iter().any(|row| {
            row.context == "global" && row.sequence == "Cmd-Alt-z" && row.action == "layout.zoom"
        }));
        let write = answer.effects.write.unwrap();
        assert_eq!(
            (write.context.as_str(), write.sequence.as_str()),
            ("global", "Cmd-Alt-z")
        );

        // Отказ проверок отвечает сразу, таблица прежняя.
        let refused = control
            .edit(KeymapEdit::Unbind(KeymapUnbind {
                action: "mode.navigation".to_owned(),
                args: None,
            }))
            .await;
        assert!(
            matches!(refused, Err(KeymapRefusal::ExitChord(_))),
            "{refused:?}"
        );
        let missing = control
            .edit(KeymapEdit::Unbind(KeymapUnbind {
                action: "nobody.act".to_owned(),
                args: None,
            }))
            .await;
        assert!(
            matches!(missing, Err(KeymapRefusal::InvalidArgument(_))),
            "{missing:?}"
        );
        assert!(Arc::ptr_eq(&service.port().current(), &last));
    }

    /// Правило «Ответ после применения»: `settings.set` и `settings.reload` сервера отвечают только
    /// после того, как доставка главному потоку применила действующий снимок, и отвечают им.
    #[tokio::test]
    async fn settings_answer_after_the_main_thread_applied_the_snapshot() {
        use shellio_settings::Theme;

        let dir = tempfile::tempdir().unwrap();
        let service = SettingsService::start(&Handle::current(), dir.path().join("config"), false)
            .await
            .unwrap();
        let applied: Arc<std::sync::Mutex<Vec<Arc<Settings>>>> = Arc::default();
        let gate = Arc::new(tokio::sync::Semaphore::new(1));
        let (entered, mut deliveries) = tokio::sync::mpsc::unbounded_channel();
        let (control, _feed) = {
            let (applied, gate) = (Arc::clone(&applied), Arc::clone(&gate));
            SettingsControl::feed(service.port(), move |snapshot| {
                let (applied, gate, entered) =
                    (Arc::clone(&applied), Arc::clone(&gate), entered.clone());
                async move {
                    let _ = entered.send(());
                    gate.acquire().await.unwrap().forget();
                    applied.lock().unwrap().push(snapshot);
                }
            })
            .await
        };
        deliveries.recv().await.unwrap();

        let task = tokio::spawn({
            let control = control.clone();
            async move {
                control
                    .set("appearance.theme".to_owned(), serde_json::json!("dark"))
                    .await
            }
        });
        // Доставка нового снимка начата и задержана: ответа ещё нет.
        deliveries.recv().await.unwrap();
        assert!(!task.is_finished());
        gate.add_permits(1);
        let answer = task.await.unwrap().unwrap();
        assert_eq!(answer.theme(), Theme::Dark);
        assert!(Arc::ptr_eq(
            applied.lock().unwrap().last().unwrap(),
            &answer
        ));

        // Действующее значение и перечитывание без правки отвечают тем же применённым снимком.
        let same = control
            .set("appearance.theme".to_owned(), serde_json::json!("dark"))
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&same, &answer));
        assert!(Arc::ptr_eq(&control.reload().await, &answer));

        for (key, value) in [
            ("nobody.knows", serde_json::json!(true)),
            ("appearance.theme", serde_json::json!("sepia")),
            ("appearance.theme", serde_json::json!(true)),
            ("workspaces.cross_attention", serde_json::json!("true")),
        ] {
            let refused = control.set(key.to_owned(), value.clone()).await;
            assert!(
                matches!(refused, Err(SettingsRefusal::InvalidArgument(_))),
                "{key} {value}: {refused:?}"
            );
        }
        let view = SettingsControl::view(&*control.reload().await);
        let theme = view.get("appearance.theme").unwrap();
        assert_eq!(theme.value, serde_json::json!("dark"));
        assert_eq!(theme.source, shellio_control::SettingSource::File);
        assert_eq!(
            view.get("workspaces.cross_attention").unwrap().source,
            shellio_control::SettingSource::Default
        );
    }

    /// Служба настроек с файлом `text` (если есть) и доставкой главному потоку, которую держит
    /// семафор `gate`: каждая доставка сообщает о начале в `entered` и пишет снимок в `applied`.
    async fn gated_control(
        dir: &std::path::Path,
        text: Option<&str>,
    ) -> (
        SettingsService,
        SettingsControl,
        Arc<std::sync::Mutex<Vec<Arc<Settings>>>>,
        Arc<tokio::sync::Semaphore>,
        tokio::sync::mpsc::UnboundedReceiver<()>,
    ) {
        let config = dir.join("config");
        if let Some(text) = text {
            std::fs::create_dir_all(&config).unwrap();
            std::fs::write(config.join(shellio_settings::FILE_NAME), text).unwrap();
        }
        let service = SettingsService::start(&Handle::current(), config, false)
            .await
            .unwrap();
        let applied: Arc<std::sync::Mutex<Vec<Arc<Settings>>>> = Arc::default();
        let gate = Arc::new(tokio::sync::Semaphore::new(1));
        let (entered, deliveries) = tokio::sync::mpsc::unbounded_channel();
        let (control, _feed) = {
            let (applied, gate) = (Arc::clone(&applied), Arc::clone(&gate));
            SettingsControl::feed(service.port(), move |snapshot| {
                let (applied, gate, entered) =
                    (Arc::clone(&applied), Arc::clone(&gate), entered.clone());
                async move {
                    let _ = entered.send(());
                    gate.acquire().await.unwrap().forget();
                    applied.lock().unwrap().push(snapshot);
                }
            })
            .await
        };
        (service, control, applied, gate, deliveries)
    }

    fn file_of(dir: &std::path::Path) -> std::path::PathBuf {
        dir.join("config").join(shellio_settings::FILE_NAME)
    }

    /// Выбор оформления из окна (`ui.appearance.set` и `ui.appearance.cycle`) — одна запись
    /// файла и ответ после того, как главный поток применил снимок; выбор действующего значения
    /// файл не трогает и отвечает применённым снимком.
    #[tokio::test]
    async fn appearance_change_writes_once_and_answers_after_application() {
        use std::os::unix::fs::MetadataExt;

        use shellio_settings::{Key, Theme, Value};

        let dir = tempfile::tempdir().unwrap();
        let text = "# своё\n[appearance]\ntheme = \"light\"\n";
        let (_service, control, applied, gate, mut deliveries) =
            gated_control(dir.path(), Some(text)).await;
        // Старт с сохранённым выбором: первый снимок доставлен до возврата.
        deliveries.recv().await.unwrap();
        assert_eq!(applied.lock().unwrap()[0].theme(), Theme::Light);
        let file = file_of(dir.path());
        let inode = |file: &std::path::Path| std::fs::metadata(file).unwrap().ino();

        let mut seen = inode(&file);
        for (change, theme) in [
            (Change::CycleTheme, Theme::Dark),
            (
                Change::Set(Key::AppearanceTheme, Value::Theme(Theme::System)),
                Theme::System,
            ),
            (Change::CycleTheme, Theme::Light),
        ] {
            let task = tokio::spawn({
                let control = control.clone();
                async move { control.change(change).await }
            });
            // Доставка начата и задержана: ответа ещё нет, файл уже записан один раз.
            deliveries.recv().await.unwrap();
            assert!(!task.is_finished(), "{change:?}");
            gate.add_permits(1);
            let answer = task.await.unwrap().unwrap();
            assert_eq!(answer.theme(), theme);
            assert!(Arc::ptr_eq(
                applied.lock().unwrap().last().unwrap(),
                &answer
            ));
            let written = std::fs::read_to_string(&file).unwrap();
            assert_eq!(
                written,
                format!("# своё\n[appearance]\ntheme = \"{}\"\n", theme.as_str())
            );
            assert_ne!(inode(&file), seen, "{change:?}: файл не переписан");
            seen = inode(&file);
        }

        let before = applied.lock().unwrap().len();
        let same = control
            .change(Change::Set(
                Key::AppearanceTheme,
                Value::Theme(Theme::Light),
            ))
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&same, applied.lock().unwrap().last().unwrap()));
        assert_eq!(
            inode(&file),
            seen,
            "выбор действующего значения переписал файл"
        );
        assert_eq!(applied.lock().unwrap().len(), before);
        assert!(deliveries.try_recv().is_err());
    }

    /// Отказ записи оставляет оформление и файл прежними, ответ приходит сразу с причиной для
    /// строки статуса.
    #[tokio::test]
    async fn refused_appearance_change_keeps_the_choice() {
        use shellio_settings::Theme;

        let dir = tempfile::tempdir().unwrap();
        let text = "[appearance]\ntheme = \"dark\"\n[[[\n";
        let (_service, control, applied, _gate, mut deliveries) =
            gated_control(dir.path(), Some(text)).await;
        deliveries.recv().await.unwrap();
        let first = Arc::clone(&applied.lock().unwrap()[0]);
        assert_eq!(first.theme(), Theme::System, "нечитаемый файл на старте");
        assert!(!first.diagnostics().is_empty());

        let refused = control.change(Change::CycleTheme).await.unwrap_err();
        assert_eq!(refused.code(), "settings_unreadable");
        assert!(
            refused.message().starts_with("settings.toml не записан: "),
            "{}",
            refused.message()
        );
        assert_eq!(std::fs::read_to_string(file_of(dir.path())).unwrap(), text);
        assert!(Arc::ptr_eq(&control.applied().await, &first));
        assert_eq!(applied.lock().unwrap().len(), 1);
        assert!(deliveries.try_recv().is_err());
    }

    /// `ui.cell`, `ui.window.size`, `ui.latency` и `ui.move_lock` принимает только владелец с
    /// явным каталогом состояния; остальные запросы `ui` от профиля не зависят.
    #[test]
    fn cell_is_admitted_only_on_an_explicit_profile() {
        use shellio_control::{CellContrast, CellMotion, GalleryCommand};
        use shellio_core::UiCommand;

        let isolated = Profile::isolated("/tmp/shellio-state");
        assert!(isolated.is_explicit());
        let cells = [
            UiRequest::Cell {
                contrast: Some(CellContrast::Increased),
                motion: None,
            },
            UiRequest::Cell {
                contrast: Some(CellContrast::System),
                motion: Some(CellMotion::System),
            },
            UiRequest::Cell {
                contrast: None,
                motion: None,
            },
            UiRequest::WindowSize {
                width: 1600,
                height: 720,
            },
            UiRequest::Latency { ticks: false },
            UiRequest::MoveLock {
                projects: Vec::new(),
                on: true,
            },
            UiRequest::Drop {
                path: "/tmp/repo".into(),
            },
            UiRequest::NotificationsHold { on: true },
        ];
        for cell in cells {
            assert_eq!(admit_ui(&cell, isolated.is_explicit()), Ok(()));
            assert_eq!(
                admit_ui(&cell, false),
                Err(UiRefusal::IsolatedProfileOnly),
                "{cell:?}"
            );
        }
        for other in [
            UiRequest::Window,
            UiRequest::Inspect,
            UiRequest::Stats,
            UiRequest::Receipts { after: None },
            UiRequest::Command(UiCommand::WindowClose),
            UiRequest::Command(UiCommand::PanelFilter),
            UiRequest::Command(UiCommand::NotificationsOpen),
            UiRequest::Command(UiCommand::ProjectsManage),
            UiRequest::Command(UiCommand::WorkspacePopover),
            UiRequest::Command(UiCommand::ProjectPicker),
            UiRequest::Picker {
                query: "api".into(),
            },
            UiRequest::Command(UiCommand::WorkbenchSwitcher),
            UiRequest::Command(UiCommand::WorkbenchNew),
            UiRequest::Command(UiCommand::ProjectAddForm),
            UiRequest::AddForm {
                tab: AddFormTab::Scan,
            },
            UiRequest::Manage {
                section: CatalogSection::All,
                query: "api".into(),
            },
            UiRequest::Notifications,
            UiRequest::NotificationRun { id: 1 },
            UiRequest::Filter {
                text: "вид".into()
            },
            UiRequest::KeymapRecord(shellio_control::KeymapRecord {
                action: "palette.open".into(),
                args: None,
            }),
            UiRequest::Gallery(GalleryCommand::Reset),
        ] {
            for explicit in [false, true] {
                assert_eq!(admit_ui(&other, explicit), Ok(()), "{other:?}");
            }
        }
    }

    #[test]
    fn ready_line_keeps_pid_prefix_and_names_mode_and_window() {
        let socket = Path::new("/tmp/p/shellio.sock");
        assert_eq!(
            ready_line(7, socket, WindowMode::Gallery, Some(4242)),
            "shellio: владелец готов, pid 7, сокет /tmp/p/shellio.sock, режим gallery, окно 4242"
        );
        assert_eq!(
            ready_line(8, socket, WindowMode::Normal, None),
            "shellio: владелец готов, pid 8, сокет /tmp/p/shellio.sock, режим normal, окно нет"
        );
    }

    /// Зеркало без UI: применяет доставки, а событие ревизии `lose` один раз теряет, как разрыв.
    struct LossyMirror {
        mirror: Mutex<Option<Mirror>>,
        lose: Revision,
        lost: Mutex<bool>,
        snapshots: Mutex<u32>,
        revision: tokio::sync::watch::Sender<Option<Revision>>,
    }

    impl MirrorSink for LossyMirror {
        fn deliver(&self, delivery: Delivery) -> impl Future<Output = Option<MirrorStep>> + Send {
            let mut mirror = self.mirror.lock().unwrap();
            let step = match delivery {
                Delivery::Event(event)
                    if event.revision == self.lose && !*self.lost.lock().unwrap() =>
                {
                    *self.lost.lock().unwrap() = true;
                    MirrorStep::Ignored
                }
                delivery => {
                    if matches!(delivery, Delivery::Snapshot(_)) {
                        *self.snapshots.lock().unwrap() += 1;
                    }
                    Mirror::deliver_to(&mut mirror, delivery)
                }
            };
            self.revision
                .send_replace(mirror.as_ref().map(Mirror::revision));
            std::future::ready(Some(step))
        }
    }

    impl LossyMirror {
        fn revision(&self) -> Option<Revision> {
            *self.revision.borrow()
        }
    }

    async fn snapshot(core: &CoreHandle) -> Snapshot {
        core.subscribe().await.unwrap().0
    }

    /// Снимок и события держат зеркало равным ядру. Потерянное событие даёт разрыв на
    /// следующем, задача берёт новый снимок, затем закрытое ядро её завершает.
    #[tokio::test(flavor = "multi_thread")]
    async fn mirror_follows_core_and_takes_new_snapshot_after_gap() {
        let core = Core::start(
            &Handle::current(),
            Box::new(MemoryPersist::new()),
            Box::new(CoreClock::new(UnixMillis(1_700_000_000_000))),
            Box::new(SequentialIds::new()),
            Arc::new(FakeRootResolver::new()),
            registry(),
        )
        .unwrap();
        let start = snapshot(&core).await.revision;
        let sink = Arc::new(LossyMirror {
            mirror: Mutex::new(None),
            lose: start.next().next(),
            lost: Mutex::new(false),
            snapshots: Mutex::new(0),
            revision: tokio::sync::watch::Sender::new(None),
        });
        let pump = start_mirror(Arc::clone(&sink), core.clone()).await;
        assert_eq!(
            sink.revision(),
            Some(start),
            "первый снимок доставлен до возврата"
        );

        let mut last = start;
        for title in ["Один", "Два", "Три"] {
            let reply = core
                .request(Command::WorkspaceCreate {
                    title: title.to_owned(),
                })
                .await
                .unwrap();
            last = reply.revision;
        }
        let expected = snapshot(&core).await;
        assert_eq!(expected.revision, last);
        let mut revision = sink.revision.subscribe();
        revision
            .wait_for(|revision| *revision == Some(last))
            .await
            .unwrap();
        let mirror = sink.mirror.lock().unwrap().clone().unwrap();
        assert_eq!(*mirror.state(), *expected.state);
        assert_eq!(
            workspace_name(mirror.state()),
            workspace_name(&expected.state)
        );
        assert!(*sink.lost.lock().unwrap());
        assert_eq!(
            *sink.snapshots.lock().unwrap(),
            2,
            "разрыв дал второй снимок"
        );

        core.shutdown().await;
        pump.await.unwrap();
    }

    fn done(self_active: bool, owner_found: bool, activated: Option<bool>) -> HandoffOutcome {
        reopened(self_active, owner_found, activated, Reopen::NotRequested)
    }

    fn reopened(
        self_active: bool,
        owner_found: bool,
        activated: Option<bool>,
        reopen: Reopen,
    ) -> HandoffOutcome {
        HandoffOutcome::Done(Handoff {
            self_active,
            owner_found,
            activated,
            reopen,
        })
    }

    #[test]
    fn handoff_line_names_every_fact() {
        assert_eq!(
            handoff_line(7, done(true, true, Some(true))),
            "shellio: передача активации pid 7: второй запуск активен — да, приложение владельца \
             найдено — да, активация владельца — принята, LaunchServices — не запрашивался"
        );
        assert_eq!(
            handoff_line(7, done(false, true, Some(false))),
            "shellio: передача активации pid 7: второй запуск активен — нет, приложение владельца \
             найдено — да, активация владельца — отклонена, LaunchServices — не запрашивался"
        );
        assert_eq!(
            handoff_line(7, done(true, false, None)),
            "shellio: передача активации pid 7: второй запуск активен — да, приложение владельца \
             найдено — нет, активация владельца — не запрашивалась, LaunchServices — не \
             запрашивался"
        );
    }

    #[test]
    fn handoff_line_tells_whether_launch_services_opened_the_owner() {
        let line = |reopen| handoff_line(7, reopened(false, true, Some(true), reopen));
        assert!(line(Reopen::Opened(7)).ends_with("LaunchServices — открыл владельца"));
        assert!(line(Reopen::Opened(9)).ends_with("LaunchServices — открыл pid 9, не владельца"));
        assert!(line(Reopen::Failed(Some(-600))).ends_with("LaunchServices — ошибка -600"));
        assert!(line(Reopen::Failed(None)).ends_with("LaunchServices — без экземпляра и ошибки"));
        assert_eq!(
            reopen_line(7, Reopen::Opened(9)),
            "shellio: передача активации pid 7: LaunchServices — открыл pid 9, не владельца"
        );
        assert_eq!(
            reopen_start_line(7),
            "shellio: передача активации pid 7: своей активности нет, открытие владельца через \
             LaunchServices"
        );
    }

    #[test]
    fn handoff_line_reports_expired_handoff() {
        assert_eq!(
            handoff_line(42, HandoffOutcome::Expired),
            "shellio: передача активации pid 42: срок передачи истёк"
        );
    }

    /// UI, который пишет порядок вызовов запуска, неразрешённые папки и действия вида.
    #[derive(Default)]
    struct LaunchUi {
        calls: Mutex<Vec<&'static str>>,
        unresolved: Mutex<Vec<launch::Unresolved>>,
        views: Mutex<Vec<String>>,
    }

    impl MirrorSink for LaunchUi {
        fn deliver(&self, _delivery: Delivery) -> impl Future<Output = Option<MirrorStep>> + Send {
            std::future::ready(None)
        }
    }

    impl Ui for LaunchUi {
        fn ready(&self) -> impl Future<Output = ()> + Send {
            std::future::ready(())
        }

        fn become_owner(&self, _window: WindowMode) -> impl Future<Output = Option<i64>> + Send {
            std::future::ready(None)
        }

        fn attach_core(&self, _core: CoreHandle) -> impl Future<Output = ()> + Send {
            std::future::ready(())
        }

        fn keymap(&self, _snapshot: Arc<KeymapSnapshot>) -> impl Future<Output = ()> + Send {
            std::future::ready(())
        }

        fn keymap_port(&self, _port: KeymapPort) -> impl Future<Output = ()> + Send {
            std::future::ready(())
        }

        fn settings(&self, _snapshot: Arc<Settings>) -> impl Future<Output = ()> + Send {
            std::future::ready(())
        }

        fn settings_control(&self, _control: SettingsControl) -> impl Future<Output = ()> + Send {
            std::future::ready(())
        }

        fn activate(&self) -> impl Future<Output = Activation> + Send {
            self.calls.lock().unwrap().push("activate");
            std::future::ready(Activation::Requested)
        }

        fn unresolved_folders(
            &self,
            folders: launch::Unresolved,
        ) -> impl Future<Output = ()> + Send {
            self.calls.lock().unwrap().push("unresolved");
            self.unresolved.lock().unwrap().push(folders);
            std::future::ready(())
        }

        fn ui_request(
            &self,
            _request: UiRequest,
            _gate: UiGate,
        ) -> impl Future<Output = Result<UiReply, UiRefusal>> + Send {
            std::future::ready(Err(UiRefusal::NoUi))
        }

        fn view_command(
            &self,
            panel: PanelId,
            name: String,
            _refused: CoreError,
            gate: UiGate,
        ) -> impl Future<Output = Result<Reply, CoreError>> + Send {
            assert!(gate.begin());
            self.views.lock().unwrap().push(name);
            std::future::ready(Ok(bodies::view_reply(panel, Revision(4))))
        }

        fn hand_off_activation(&self, _pid: u32) -> impl Future<Output = Handoff> + Send {
            pending()
        }

        fn terminate_requested(&self) -> impl Future<Output = ()> + Send {
            pending()
        }

        fn finish_terminate(&self) {}

        fn exit(&self, _code: u8) {}
    }

    /// Настоящее ядро с реестром продукта: действия вида панели «Настройки» модель отказывает
    /// `view_action`, и порт отдаёт их окну; действие данных панели ядро исполняет само, окно его
    /// не видит.
    #[tokio::test]
    async fn settings_view_actions_reach_the_window_and_data_actions_stay_in_the_core() {
        let core = Core::start(
            &Handle::current(),
            Box::new(MemoryPersist::new()),
            Box::new(CoreClock::new(UnixMillis(1_795_000_000_000))),
            Box::new(SequentialIds::new()),
            Arc::new(FakeRootResolver::new()),
            plugins::shared_registry().unwrap(),
        )
        .unwrap();
        let workspace = core
            .subscribe()
            .await
            .unwrap()
            .0
            .state
            .window
            .active_workspace
            .unwrap();
        let reply = |command| {
            let core = core.clone();
            async move { core.request(command).await }
        };
        let ReplyValue::Command(CommandValue::Project { project, .. }) =
            reply(Command::ProjectAdd {
                workspace,
                roots: vec!["/src/home".into()],
                title: None,
            })
            .await
            .unwrap()
            .value
        else {
            panic!("ответ project.add");
        };
        let ReplyValue::Command(CommandValue::Workbench { workbench }) =
            reply(Command::WorkbenchCreate {
                project,
                title: "Первая".into(),
            })
            .await
            .unwrap()
            .value
        else {
            panic!("ответ workbench.create");
        };
        let ReplyValue::Command(CommandValue::Opened { panel, .. }) = reply(Command::PanelOpen {
            plugin: "settings".into(),
            workbench: Some(workbench),
            zone: None,
            args: None,
        })
        .await
        .unwrap()
        .value
        else {
            panic!("ответ panel.open");
        };

        let ui = Arc::new(LaunchUi::default());
        let port = UiPort {
            ui: Arc::clone(&ui),
            explicit: false,
        };
        let command = |name: &str, args| Command::PanelCommand {
            panel,
            name: name.to_owned(),
            args: Some(args),
        };
        for name in ["settings.unbind", "settings.record", "settings.find"] {
            let refused = reply(command(name, serde_json::json!({})))
                .await
                .unwrap_err();
            assert!(bodies::is_view_action(&refused), "{name}: {refused}");
            assert_eq!(
                port.view_command(panel, name.to_owned(), refused, UiGate::new())
                    .await,
                Ok(bodies::view_reply(panel, Revision(4))),
                "{name}"
            );
        }
        let section = reply(command(
            "settings.section",
            serde_json::json!({"id": "appearance"}),
        ))
        .await
        .unwrap();
        assert_eq!(
            section.value,
            ReplyValue::Command(CommandValue::Panel { panel })
        );
        assert_eq!(
            *ui.views.lock().unwrap(),
            ["settings.unbind", "settings.record", "settings.find"]
        );
        core.shutdown().await;
    }

    /// Отказ ядра «действие исполняет вид» порт отдаёт окну, ответ окна — клиенту. Другой отказ
    /// `panel.command` — данных панели, панели, аргументов — клиент получает как есть, окно его не
    /// видит.
    #[tokio::test]
    async fn ui_port_hands_only_view_action_refusals_to_the_window() {
        let ui = Arc::new(LaunchUi::default());
        let port = UiPort {
            ui: Arc::clone(&ui),
            explicit: false,
        };
        let panel: PanelId = "00000000-0000-0000-0000-000000000005".parse().unwrap();
        let refusal = |reason: &str, field: &str| {
            CoreError::plugin_refusal(None, reason, "отказ", field, &serde_json::Map::new())
        };
        let view = refusal(bodies::VIEW_ACTION, "name");
        assert_eq!(
            port.view_command(panel, "settings.unbind".to_owned(), view, UiGate::new())
                .await,
            Ok(bodies::view_reply(panel, Revision(4)))
        );
        let data = refusal("row_foreign", "row");
        assert_eq!(
            port.view_command(
                panel,
                "settings.cursor".to_owned(),
                data.clone(),
                UiGate::new()
            )
            .await,
            Err(data)
        );
        let missing = CoreError::not_found(shellio_core::Entity::Panel, panel);
        assert_eq!(
            port.view_command(
                panel,
                "settings.record".to_owned(),
                missing.clone(),
                UiGate::new()
            )
            .await,
            Err(missing)
        );
        assert_eq!(*ui.views.lock().unwrap(), ["settings.unbind"]);
    }

    fn workspace_of(reply: shellio_core::Reply) -> shellio_core::WorkspaceId {
        match reply.value {
            ReplyValue::Command(CommandValue::Workspace { workspace }) => workspace,
            other => panic!("ответ workspace.create: {other:?}"),
        }
    }

    /// Папка убранного проекта другого воркспейса доходит до окна после активации вместе с целевым
    /// воркспейсом группы; открытая папка до окна не доходит, а квитанция прежняя.
    #[tokio::test]
    async fn launch_hands_folders_without_a_route_to_the_window_after_activation() {
        let core = Core::start(
            &Handle::current(),
            Box::new(MemoryPersist::new()),
            Box::new(CoreClock::new(UnixMillis(1_700_000_000_000))),
            Box::new(SequentialIds::new()),
            Arc::new(FakeRootResolver::new()),
            registry(),
        )
        .unwrap();
        let request = |command| {
            let core = core.clone();
            async move { core.request(command).await.unwrap() }
        };
        let first = workspace_of(
            request(Command::WorkspaceCreate {
                title: "Первый".to_owned(),
            })
            .await,
        );
        let second = workspace_of(
            request(Command::WorkspaceCreate {
                title: "Второй".to_owned(),
            })
            .await,
        );
        let ReplyValue::Command(CommandValue::Project { project, .. }) =
            request(Command::ProjectAdd {
                workspace: first,
                roots: vec!["/src/notes".into()],
                title: None,
            })
            .await
            .value
        else {
            panic!("ответ project.add");
        };
        request(Command::ProjectRemove {
            projects: vec![project],
            preview: false,
        })
        .await;
        request(Command::WindowFocusWorkspace { workspace: second }).await;

        let ui = Arc::new(LaunchUi::default());
        let launcher = Launcher {
            ui: Arc::clone(&ui),
            core: core.clone(),
        };
        let receipt = launcher
            .launch(Launch {
                args: vec!["/src/notes".to_owned(), "/src/fresh".to_owned()],
                cwd: "/".into(),
            })
            .await;

        assert_eq!(*ui.calls.lock().unwrap(), ["activate", "unresolved"]);
        assert_eq!(
            *ui.unresolved.lock().unwrap(),
            [launch::Unresolved {
                workspace: second,
                folders: vec![(
                    "/src/notes".into(),
                    CommandValue::ProjectOpened {
                        project,
                        workbench: None,
                        outcome: ProjectOpenOutcome::ChoiceRequired,
                    },
                )],
            }]
        );
        assert_eq!(receipt.activation, Activation::Requested);
        assert!(receipt.refused.is_empty());
        let opened: Vec<_> = receipt
            .opened
            .iter()
            .map(|opened| (opened.arg.as_str(), opened.outcome))
            .collect();
        assert_eq!(
            opened,
            [
                ("/src/notes", ProjectOpenOutcome::ChoiceRequired),
                ("/src/fresh", ProjectOpenOutcome::Created),
            ]
        );

        ui.calls.lock().unwrap().clear();
        launcher
            .launch(Launch {
                args: vec!["/src/other".to_owned()],
                cwd: "/".into(),
            })
            .await;
        assert_eq!(
            *ui.calls.lock().unwrap(),
            ["activate"],
            "открытая папка окну не передаётся"
        );

        core.shutdown().await;
    }
}
