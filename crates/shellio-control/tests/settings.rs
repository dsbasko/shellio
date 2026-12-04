//! Запрос `settings` сервера управления (ADR-0007, «Уточнено в P1.8 (планирование): настройки»):
//! чтение, изменение, перечитывание и подписка через настоящий Unix-сокет над поддельной службой
//! настроек.
//!
//! Ядро — на хранилище в памяти, окна нет. Синхронизация — кадры ответа и каналы службы.

use std::error::Error;
use std::future::{Future, pending, ready};
use std::os::unix::net::UnixListener as StdListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};
use shellio_control::test_support::ManualClock;
use shellio_control::{
    Activation, Address, Client, ClientError, ControlErrorCode, Exit, Launch, LaunchHandler,
    LaunchReceipt, LineReader, OkValue, PROTOCOL, RESPONSE_LINE_LIMIT, RequestBody, RequestId,
    Response, SHUTDOWN_GRACE, Server, ServerConfig, SettingSource, SettingView, SettingsHandler,
    SettingsRefusal, SettingsRequest, SettingsView, TokioClock, WithoutKeymap, WithoutUi,
};
use shellio_core::test_support::{
    FakeRootResolver, ManualClock as CoreClock, MemoryPersist, SequentialIds, registry,
};
use shellio_core::{Core, UnixMillis};
use tempfile::TempDir;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};

type TestResult<T = ()> = Result<T, Box<dyn Error + Send + Sync>>;

struct Launcher;

impl LaunchHandler for Launcher {
    fn launch(&self, _launch: Launch) -> impl Future<Output = LaunchReceipt> + Send {
        ready(LaunchReceipt {
            opened: Vec::new(),
            activation: Activation::NoUi,
            refused: Vec::new(),
        })
    }
}

fn view(version: u64, theme: &str) -> SettingsView {
    SettingsView {
        version,
        values: vec![SettingView {
            key: "appearance.theme".to_owned(),
            value: json!(theme),
            source: SettingSource::File,
        }],
        diagnostics: Vec::new(),
    }
}

/// Ключи поддельной службы, которые дают отказы и зависание.
const UNREADABLE: &str = "fake.unreadable";
const WRITE_FAILED: &str = "fake.write_failed";
const HANG: &str = "fake.hang";

/// Поддельная служба: `appearance.theme` публикует следующую версию со значением, особые ключи дают
/// отказы, остальные — `invalid_argument`.
#[derive(Clone)]
struct FakeSettings {
    snapshots: watch::Sender<Arc<SettingsView>>,
    reloads: Arc<AtomicU64>,
    hung: mpsc::UnboundedSender<()>,
}

impl FakeSettings {
    fn new() -> (Self, mpsc::UnboundedReceiver<()>) {
        let (hung, entered) = mpsc::unbounded_channel();
        let fake = Self {
            snapshots: watch::Sender::new(Arc::new(view(1, "system"))),
            reloads: Arc::default(),
            hung,
        };
        (fake, entered)
    }

    fn publish(&self, version: u64, theme: &str) {
        self.snapshots.send_replace(Arc::new(view(version, theme)));
    }

    fn version(&self) -> u64 {
        self.snapshots.borrow().version
    }
}

impl SettingsHandler for FakeSettings {
    type Snapshot = SettingsView;

    fn view(snapshot: &SettingsView) -> SettingsView {
        snapshot.clone()
    }

    fn watch(&self) -> watch::Receiver<Arc<SettingsView>> {
        self.snapshots.subscribe()
    }

    fn reload(&self) -> impl Future<Output = Arc<SettingsView>> + Send {
        self.reloads.fetch_add(1, Ordering::SeqCst);
        ready(Arc::clone(&self.snapshots.borrow()))
    }

    fn set(
        &self,
        key: String,
        value: Value,
    ) -> impl Future<Output = Result<Arc<SettingsView>, SettingsRefusal>> + Send {
        let fake = self.clone();
        async move {
            match key.as_str() {
                "appearance.theme" => match value.as_str() {
                    Some(theme @ ("system" | "light" | "dark")) => {
                        let current = fake.snapshots.borrow().get(&key).map(|s| s.value.clone());
                        if current.as_ref() != Some(&value) {
                            fake.publish(fake.version() + 1, theme);
                        }
                        Ok(Arc::clone(&fake.snapshots.borrow()))
                    }
                    _ => Err(SettingsRefusal::InvalidArgument(format!(
                        "значение {value} не подходит параметру appearance.theme"
                    ))),
                },
                UNREADABLE => Err(SettingsRefusal::Unreadable(
                    "файл не прочитан: строка 2: нет значения".to_owned(),
                )),
                WRITE_FAILED => Err(SettingsRefusal::WriteFailed(
                    "ссылка ведёт в никуда".to_owned(),
                )),
                HANG => {
                    let _ = fake.hung.send(());
                    pending().await
                }
                _ => Err(SettingsRefusal::InvalidArgument(format!(
                    "неизвестный параметр «{key}»"
                ))),
            }
        }
    }
}

struct Fixture {
    server: Option<Server<ManualClock, Launcher, WithoutUi, WithoutKeymap, FakeSettings>>,
    memory: MemoryPersist,
    settings: FakeSettings,
    hung: mpsc::UnboundedReceiver<()>,
    clock: ManualClock,
    socket: PathBuf,
    _dir: TempDir,
}

impl Fixture {
    async fn start() -> TestResult<Self> {
        let dir = tempfile::Builder::new()
            .prefix("shellio-")
            .tempdir_in("/tmp")?;
        let socket = dir.path().join("s.sock");
        let listener = StdListener::bind(&socket)?;
        let memory = MemoryPersist::new();
        let core = Core::start(
            &Handle::current(),
            Box::new(memory.clone()),
            Box::new(CoreClock::new(UnixMillis(1_795_000_000_000))),
            Box::new(SequentialIds::new()),
            Arc::new(FakeRootResolver::new()),
            registry(),
        )?;
        let (settings, hung) = FakeSettings::new();
        let clock = ManualClock::new();
        let server = Server::start_with_services(
            &Handle::current(),
            listener,
            core,
            Launcher,
            WithoutUi,
            WithoutKeymap::default(),
            settings.clone(),
            clock.clone(),
            ServerConfig {
                server: "test 0.1.0".to_owned(),
                pid: 4242,
                grace: SHUTDOWN_GRACE,
                explicit: false,
            },
        )?;
        Ok(Self {
            server: Some(server),
            memory,
            settings,
            hung,
            clock,
            socket,
            _dir: dir,
        })
    }

    async fn connect(&self) -> TestResult<Peer> {
        let (reader, writer) = UnixStream::connect(&self.socket).await?.into_split();
        Ok(Peer {
            reader: LineReader::new(BufReader::new(reader), RESPONSE_LINE_LIMIT),
            writer,
        })
    }

    async fn greeted(&self) -> TestResult<Peer> {
        let mut peer = self.connect().await?;
        let hello = json!({"id": 1, "hello": {"protocol": PROTOCOL, "client": "test"}});
        let response = peer.call(&hello).await?;
        assert!(matches!(response, Response::Ok { .. }), "{response:?}");
        Ok(peer)
    }

    fn client(&self) -> Client<TokioClock> {
        Client::new(
            Address::Socket(self.socket.clone()),
            TokioClock,
            "settings-test",
            std::time::Duration::from_secs(10),
        )
    }
}

struct Peer {
    reader: LineReader<BufReader<OwnedReadHalf>>,
    writer: OwnedWriteHalf,
}

impl Peer {
    async fn send(&mut self, frame: &Value) -> TestResult {
        self.writer.write_all(frame.to_string().as_bytes()).await?;
        self.writer.write_all(b"\n").await?;
        Ok(())
    }

    async fn recv(&mut self) -> TestResult<Response> {
        let line = self.reader.next_line().await?.ok_or("соединение закрыто")?;
        Ok(Response::parse(line)?)
    }

    async fn call(&mut self, frame: &Value) -> TestResult<Response> {
        self.send(frame).await?;
        self.recv().await
    }

    /// Кадр подписки `id`: полный снимок.
    async fn frame(&mut self, id: u64) -> TestResult<SettingsView> {
        match self.recv().await? {
            Response::Settings { id: got, settings } if got == RequestId(id) => Ok(settings),
            other => Err(format!("ожидался кадр настроек {id}, получено {other:?}").into()),
        }
    }
}

fn settings(id: u64, name: &str) -> Value {
    json!({"id": id, "settings": {name: {}}})
}

fn set(id: u64, key: &str, value: Value) -> Value {
    json!({"id": id, "settings": {"settings.set": {"key": key, "value": value}}})
}

fn ok_view(id: u64, response: Response) -> TestResult<SettingsView> {
    match response {
        Response::Ok {
            id: got,
            value: OkValue::Settings(view),
        } if got == RequestId(id) => Ok(view),
        other => Err(format!("ожидались настройки на {id}, получено {other:?}").into()),
    }
}

fn error_code(response: Response) -> TestResult<ControlErrorCode> {
    match response {
        Response::Error { error, .. } => Ok(error.code()),
        other => Err(format!("ожидался отказ транспорта, получено {other:?}").into()),
    }
}

/// `query.settings` отвечает из снимка службы без окна и без доменной ревизии.
#[tokio::test]
async fn query_answers_from_the_service_snapshot() -> TestResult {
    let fixture = Fixture::start().await?;
    let mut peer = fixture.greeted().await?;
    let revision = fixture.memory.revision();

    let read = ok_view(2, peer.call(&settings(2, "query.settings")).await?)?;
    assert_eq!(read, view(1, "system"));
    fixture.settings.publish(5, "light");
    let read = ok_view(3, peer.call(&settings(3, "query.settings")).await?)?;
    assert_eq!(read, view(5, "light"));
    assert_eq!(
        fixture.memory.revision(),
        revision,
        "ревизия ядра не тронута"
    );
    assert_eq!(fixture.settings.reloads.load(Ordering::SeqCst), 0);
    Ok(())
}

/// `settings.set` отвечает применённым снимком, чтение сразу после ответа видит его; запись
/// действующего значения отвечает тем же снимком. `settings.reload` отвечает снимком службы.
#[tokio::test]
async fn set_and_reload_answer_with_the_applied_snapshot() -> TestResult {
    let fixture = Fixture::start().await?;
    let mut peer = fixture.greeted().await?;
    let revision = fixture.memory.revision();

    let applied = ok_view(
        2,
        peer.call(&set(2, "appearance.theme", json!("dark")))
            .await?,
    )?;
    assert_eq!(applied, view(2, "dark"));
    let read = ok_view(3, peer.call(&settings(3, "query.settings")).await?)?;
    assert_eq!(read, applied);
    let same = ok_view(
        4,
        peer.call(&set(4, "appearance.theme", json!("dark")))
            .await?,
    )?;
    assert_eq!(same, applied, "действующее значение версию не меняет");

    let reloaded = ok_view(5, peer.call(&settings(5, "settings.reload")).await?)?;
    assert_eq!(reloaded, applied);
    assert_eq!(fixture.settings.reloads.load(Ordering::SeqCst), 1);
    assert_eq!(fixture.memory.revision(), revision);
    Ok(())
}

/// Отказы службы приходят своими кодами, настройки после отказа прежние.
#[tokio::test]
async fn refusals_keep_their_codes() -> TestResult {
    let fixture = Fixture::start().await?;
    let mut peer = fixture.greeted().await?;
    let cases = [
        (
            set(2, "appearance.colour", json!("dark")),
            ControlErrorCode::InvalidArgument,
        ),
        (
            set(3, "appearance.theme", json!("sepia")),
            ControlErrorCode::InvalidArgument,
        ),
        (
            set(4, "appearance.theme", json!(true)),
            ControlErrorCode::InvalidArgument,
        ),
        (
            set(5, UNREADABLE, json!(true)),
            ControlErrorCode::SettingsUnreadable,
        ),
        (
            set(6, WRITE_FAILED, json!(true)),
            ControlErrorCode::SettingsWriteFailed,
        ),
    ];
    for (frame, code) in cases {
        let response = peer.call(&frame).await?;
        let Response::Error { error, .. } = &response else {
            return Err(format!("{frame}: ожидался отказ, получено {response:?}").into());
        };
        assert_eq!(error.code(), code, "{frame}");
        assert!(!error.retryable(), "{frame}");
        assert_eq!(Exit::of_control(code), Exit::Failure, "{frame}");
    }
    let read = ok_view(7, peer.call(&settings(7, "query.settings")).await?)?;
    assert_eq!(read, view(1, "system"));
    Ok(())
}

/// Служба, не ответившая до срока, даёт повторяемый `unavailable`.
#[tokio::test]
async fn silent_service_is_unavailable_by_the_deadline() -> TestResult {
    let mut fixture = Fixture::start().await?;
    let mut peer = fixture.greeted().await?;
    peer.send(&set(2, HANG, json!(true))).await?;
    fixture.hung.recv().await.ok_or("служба не вызвана")?;
    fixture.clock.expire();
    let response = peer.recv().await?;
    let Response::Error { error, .. } = &response else {
        return Err(format!("ожидался отказ, получено {response:?}").into());
    };
    assert_eq!(error.code(), ControlErrorCode::Unavailable);
    assert!(error.retryable());
    Ok(())
}

/// Запрос `settings` без `hello`, с областью и с негодным телом отвергается до службы.
#[tokio::test]
async fn settings_request_needs_hello_and_takes_no_scope() -> TestResult {
    let fixture = Fixture::start().await?;
    let mut bare = fixture.connect().await?;
    let code = error_code(bare.call(&settings(1, "query.settings")).await?)?;
    assert_eq!(code, ControlErrorCode::HelloRequired);

    let mut peer = fixture.greeted().await?;
    let scoped = json!({"id": 2, "settings": {"query.settings": {}}, "scope": "all"});
    assert_eq!(
        error_code(peer.call(&scoped).await?)?,
        ControlErrorCode::MalformedRequest
    );
    for body in [
        json!({"settings.drop": {}}),
        json!({"query.settings": {"x": 1}}),
        json!({"settings.set": {"key": "appearance.theme"}}),
    ] {
        let frame = json!({"id": 3, "settings": body});
        assert_eq!(
            error_code(peer.call(&frame).await?)?,
            ControlErrorCode::MalformedRequest,
            "{frame}"
        );
    }
    assert_eq!(fixture.settings.version(), 1);
    Ok(())
}

/// Подписка начинается с полного снимка, следует за изменениями и кончается кадром
/// `owner_leaving` уходящего владельца.
#[tokio::test]
async fn subscription_starts_full_and_follows_until_leaving() -> TestResult {
    let mut fixture = Fixture::start().await?;
    let mut follower = fixture.greeted().await?;
    follower.send(&settings(2, "settings.subscribe")).await?;
    assert_eq!(follower.frame(2).await?, view(1, "system"));

    let mut writer = fixture.greeted().await?;
    let applied = ok_view(
        3,
        writer
            .call(&set(3, "appearance.theme", json!("light")))
            .await?,
    )?;
    assert_eq!(follower.frame(2).await?, applied);
    for version in 3..=5 {
        fixture.settings.publish(version, "dark");
    }
    let mut seen = applied.version;
    while seen < 5 {
        let next = follower.frame(2).await?.version;
        assert!(next > seen, "{next} после {seen}");
        seen = next;
    }

    let server = fixture.server.take().ok_or("сервер уже завершён")?;
    let shutdown = tokio::spawn(server.shutdown());
    assert_eq!(
        error_code(follower.recv().await?)?,
        ControlErrorCode::OwnerLeaving
    );
    shutdown.await?;
    Ok(())
}

/// Клиент: чтение, запись и перечитывание дают снимок, подписка настроек — поток снимков. Подписка
/// через `call` отклоняется.
#[tokio::test]
async fn client_reads_sets_reloads_and_follows() -> TestResult {
    let fixture = Fixture::start().await?;
    let client = fixture.client();

    let read = client
        .call(RequestBody::Settings(SettingsRequest::Query))
        .await?;
    assert_eq!(ok_view(2, read)?, view(1, "system"));
    let applied = client
        .call(RequestBody::Settings(SettingsRequest::Set {
            key: "appearance.theme".to_owned(),
            value: json!("light"),
        }))
        .await?;
    assert_eq!(ok_view(2, applied)?, view(2, "light"));
    let reloaded = client
        .call(RequestBody::Settings(SettingsRequest::Reload))
        .await?;
    assert_eq!(ok_view(2, reloaded)?, view(2, "light"));
    let refused = client
        .call(RequestBody::Settings(SettingsRequest::Subscribe))
        .await;
    assert!(
        matches!(refused, Err(ClientError::Failed(_))),
        "{refused:?}"
    );

    let mut snapshots = client.subscribe_settings().await?;
    let first = snapshots.next().await?;
    assert!(matches!(&first, Response::Settings { settings, .. } if *settings == view(2, "light")));
    fixture.settings.publish(3, "dark");
    let next = snapshots.next().await?;
    assert!(matches!(&next, Response::Settings { settings, .. } if *settings == view(3, "dark")));
    Ok(())
}
