//! Актор состояния: единственный владелец `State`, команды выполняются строго по одной.

use std::sync::Arc;

use shellio_layout::Viewport;
use shellio_plugin_api::Registry;
use tokio::sync::{broadcast, mpsc, oneshot, watch};

use crate::catalog::{SnapshotId, SnapshotOwner, Snapshots};
use crate::causes::{Cause, CauseProvider, Causes};
use crate::change::Change;
use crate::clock::Clock;
use crate::command::{CommandScope, CommandValue, PreparedCommand};
use crate::error::CoreError;
use crate::events::{EVENT_BUFFER, EventLog, EventsSince, Snapshot};
use crate::handle::StartError;
use crate::handler::{Ctx, Outcome, handle, shifts_reach, startup};
use crate::ids::IdGen;
use crate::model::{Revision, State};
use crate::persist::{Persist, StorageThread};
use crate::plugin_host::{fingerprint, load_panels};
use crate::query::{Query, StorageInfo, Volatile, read_volatile};
use crate::sheet::{Entry, Sheet, SheetMarker};
use crate::tree::TreeScope;
use crate::wire::{Event, Origin, Reply};

/// Ёмкость очереди запросов ядра.
pub const QUEUE_CAPACITY: usize = 256;

/// Ёмкость канала событий подписчика. Отставший больше неё получает `Lagged`.
pub const SUBSCRIBER_CAPACITY: usize = 256;

pub(crate) type ReplySender = oneshot::Sender<Result<Reply, CoreError>>;

/// Запрос в очереди актора.
pub(crate) enum Request {
    Command {
        scope: CommandScope,
        command: PreparedCommand,
        entry: Entry,
        reply: ReplySender,
    },
    Query {
        query: Query,
        reply: ReplySender,
    },
    Subscribe {
        reply: oneshot::Sender<(Snapshot, broadcast::Receiver<Event>)>,
    },
    EventsSince {
        cursor: Revision,
        reply: oneshot::Sender<Result<EventsSince, CoreError>>,
    },
    /// Открыть снимок порядка выбора.
    SnapshotOpen {
        owner: SnapshotOwner,
        scope: TreeScope,
        workspace: crate::ids::WorkspaceId,
        reply: ReplySender,
    },
    /// Закрыть снимок владельца.
    SnapshotClose {
        owner: SnapshotOwner,
        snapshot: SnapshotId,
        reply: ReplySender,
    },
    /// Закрыть все снимки владельца.
    SnapshotRelease {
        owner: SnapshotOwner,
        reply: oneshot::Sender<()>,
    },
    /// Заменить набор причин поставщика.
    CausesSet {
        provider: CauseProvider,
        causes: Vec<Cause>,
        reply: ReplySender,
    },
    /// Снять причину поставщика.
    CausesClear {
        provider: CauseProvider,
        id: String,
        reply: ReplySender,
    },
    /// Открыть sheet окна с замком на `projects`: прежний sheet заменяется.
    SheetOpen {
        marker: SheetMarker,
        projects: Vec<crate::ids::ProjectId>,
    },
    /// Закрыть sheet с маркером `marker`. Другой или закрытый sheet не трогается.
    SheetClose {
        marker: SheetMarker,
    },
    /// Корень `project.open` до подготовки: проверка области и живости проекта, затем первый
    /// корень по `(path, id)`. `None` — у проекта нет корня.
    OpenRoot {
        scope: CommandScope,
        project: crate::ids::ProjectId,
        reply: oneshot::Sender<Result<Option<std::path::PathBuf>, CoreError>>,
    },
    /// Принятое до него доводится до ответа, затем очередь закрывается.
    Shutdown,
}

pub(crate) struct Actor {
    state: Arc<State>,
    revision: Revision,
    storage_info: StorageInfo,
    log: EventLog,
    events: broadcast::Sender<Event>,
    storage: StorageThread,
    clock: Box<dyn Clock>,
    ids: Box<dyn IdGen>,
    registry: Arc<Registry>,
    /// Размер окна от главного потока: читается на каждом запросе, ревизию не меняет.
    viewport: watch::Receiver<Option<Viewport>>,
    /// Причины поставщиков: не хранятся, их изменение даёт дельту `causes_changed`.
    causes: Causes,
    /// Снимки порядка выбора: не хранятся и ревизии не дают.
    snapshots: Snapshots,
    /// Открытый sheet окна и его замок: не хранится и ревизии не даёт.
    sheet: Option<Sheet>,
}

impl Actor {
    /// Загрузить состояние на потоке хранения и выполнить внутренние команды запуска.
    pub(crate) fn start(
        persist: Box<dyn Persist>,
        clock: Box<dyn Clock>,
        ids: Box<dyn IdGen>,
        registry: Arc<Registry>,
        viewport: watch::Receiver<Option<Viewport>>,
    ) -> Result<Self, StartError> {
        let (storage, loaded) = StorageThread::spawn(persist)?;
        let (events, _) = broadcast::channel(SUBSCRIBER_CAPACITY);
        let mut state = loaded.state;
        // Статус — производное значение: что бы ни отдало хранилище, запуск считает его заново.
        state.panel_status.clear();
        let mut actor = Self {
            state: Arc::new(state),
            revision: loaded.revision,
            storage_info: loaded.storage,
            log: EventLog::new(EVENT_BUFFER),
            events,
            storage,
            clock,
            ids,
            registry,
            viewport,
            causes: Causes::default(),
            snapshots: Snapshots::default(),
            sheet: None,
        };
        match actor.startup(loaded.fingerprint.as_deref()) {
            Ok(()) => Ok(actor),
            Err(error) => {
                actor.storage.stop_blocking();
                Err(StartError::Startup(error))
            }
        }
    }

    /// Запись запуска: окно, недостающие раскладки, `init` и `migrate` данных панелей и новый
    /// отпечаток реестра `stored` — одной транзакцией. Статусы загруженных панелей ставятся в
    /// состояние без дельт, до первого снимка; дельтой идёт только статус, который сменила починка
    /// маршрута.
    ///
    /// Загрузка с находками описывает базу, которую правили в обход ядра, а другой отпечаток —
    /// реестр, по которому прежний владелец считал статусы иначе: курсор прошлого запуска на
    /// ревизии загрузки устарел. Тогда запуск записывает одну запись, пусть и без дельт, и не
    /// кладёт её в буфер: курсоры этого запуска больше ревизии загрузки, а все прежние получают
    /// снимок. Без находок, без смены отпечатка и без дельт записи нет.
    fn startup(&mut self, stored: Option<&str>) -> Result<(), CoreError> {
        let mut ctx = Ctx::new(&*self.clock, &mut *self.ids, &self.registry);
        let mut changes = startup(&self.state, &mut ctx)?
            .map(|outcome| outcome.changes)
            .unwrap_or_default();
        // Статусы судятся по состоянию после дельт запуска: уход маршрута из области убранного
        // проекта меняет доступные панели, а с ними канонический экземпляр.
        let mut repaired = (*self.state).clone();
        repaired.apply_all(&changes);
        let panels = load_panels(&repaired, &self.registry);
        // Прежний владелец судил статусы до починки: смена статуса от неё идёт дельтой, иначе
        // курсор прошлого запуска получит запись запуска без неё.
        if changes.iter().any(shifts_reach) {
            let before = load_panels(&self.state, &self.registry);
            changes.extend(panels.shifted(&before, self.state.panels.keys()));
        }
        changes.extend(panels.changes);
        Arc::make_mut(&mut self.state).panel_status = panels.statuses;

        let fingerprint = fingerprint(&self.registry);
        let registry_changed = stored != Some(fingerprint.as_str());
        let stale_cursors = registry_changed || !self.state.diagnostics.is_empty();
        if changes.is_empty() && !stale_cursors {
            return Ok(());
        }
        self.storage.commit_blocking(
            self.revision,
            changes.clone(),
            registry_changed.then_some(fingerprint),
        )?;
        if stale_cursors {
            Arc::make_mut(&mut self.state).apply_all(&changes);
            self.revision = self.revision.next();
        } else {
            self.publish(changes, None);
        }
        Ok(())
    }

    /// Цикл актора до `Shutdown` или до ухода всех `CoreHandle`.
    ///
    /// `Shutdown` закрывает очередь: новые запросы получают отказ, а уже стоящие в ней
    /// доводятся до ответа, после чего `recv` даёт `None`.
    pub(crate) async fn run(
        mut self,
        mut inbox: mpsc::Receiver<Request>,
        stopped: watch::Sender<bool>,
    ) {
        while let Some(request) = inbox.recv().await {
            match request {
                Request::Shutdown => inbox.close(),
                request => self.serve(request).await,
            }
        }
        let Self {
            storage, events, ..
        } = self;
        drop(events);
        storage.stop().await;
        stopped.send_replace(true);
    }

    // Отправка ответа не проверяется: брошенная квитанция команду не отменяет.
    async fn serve(&mut self, request: Request) {
        match request {
            Request::Command {
                scope,
                command,
                entry,
                reply,
            } => {
                let result = self.command(scope, command, entry).await;
                let _ = reply.send(result);
            }
            Request::Query { query, reply } => {
                let viewport = *self.viewport.borrow();
                let volatile = Volatile {
                    causes: &self.causes,
                    snapshots: &self.snapshots,
                };
                let _ = reply.send(read_volatile(
                    &self.state,
                    &self.registry,
                    self.revision,
                    &self.storage_info,
                    viewport,
                    volatile,
                    &query,
                ));
            }
            Request::Subscribe { reply } => {
                let _ = reply.send((self.snapshot(), self.events.subscribe()));
            }
            Request::OpenRoot {
                scope,
                project,
                reply,
            } => {
                let _ = reply.send(open_root(&self.state, scope, project));
            }
            Request::EventsSince { cursor, reply } => {
                let _ = reply.send(self.events_since(cursor));
            }
            Request::SnapshotOpen {
                owner,
                scope,
                workspace,
                reply,
            } => {
                let opened = self
                    .snapshots
                    .open(&self.state, owner, scope, workspace)
                    .map(|snapshot| self.reply(CommandValue::Snapshot { snapshot }));
                let _ = reply.send(opened);
            }
            Request::SnapshotClose {
                owner,
                snapshot,
                reply,
            } => {
                let closed = self
                    .snapshots
                    .close(owner, snapshot)
                    .map(|()| self.reply(CommandValue::None));
                let _ = reply.send(closed);
            }
            Request::SnapshotRelease { owner, reply } => {
                self.snapshots.release(owner);
                let _ = reply.send(());
            }
            Request::CausesSet {
                provider,
                causes,
                reply,
            } => {
                let next = self.causes.replaced(provider, causes);
                let result = self.recount(next).await;
                let _ = reply.send(result);
            }
            Request::CausesClear {
                provider,
                id,
                reply,
            } => {
                let next = self.causes.without(provider, &id).map(Some);
                let result = self.recount(next).await;
                let _ = reply.send(result);
            }
            Request::SheetOpen { marker, projects } => {
                self.sheet = Some(Sheet {
                    marker,
                    projects: projects.into_iter().collect(),
                });
            }
            Request::SheetClose { marker } => {
                if self
                    .sheet
                    .as_ref()
                    .is_some_and(|sheet| sheet.marker == marker)
                {
                    self.sheet = None;
                }
            }
            Request::Shutdown => {}
        }
    }

    async fn command(
        &mut self,
        scope: CommandScope,
        command: PreparedCommand,
        entry: Entry,
    ) -> Result<Reply, CoreError> {
        scope.check(&self.state)?;
        let viewport = *self.viewport.borrow();
        let mut ctx = Ctx::new(&*self.clock, &mut *self.ids, &self.registry)
            .with_viewport(viewport)
            .with_scope(scope.scope())
            .with_causes(&self.causes)
            .with_entry(entry)
            .with_sheet(self.sheet.as_ref());
        let Outcome { value, changes } = handle(&self.state, command, &mut ctx)?;
        if !changes.is_empty() {
            self.storage.commit(self.revision, changes.clone()).await?;
            self.publish(changes, Some(entry.origin));
        }
        Ok(Reply {
            revision: self.revision,
            value: value.into(),
        })
    }

    fn reply(&self, value: CommandValue) -> Reply {
        Reply {
            revision: self.revision,
            value: value.into(),
        }
    }

    /// Принять новый набор причин: запись дельты `causes_changed`, затем сам набор. Без изменений
    /// записи и события нет.
    async fn recount(
        &mut self,
        next: Result<Option<Causes>, CoreError>,
    ) -> Result<Reply, CoreError> {
        if let Some(next) = next? {
            let changes = vec![Change::CausesChanged {}];
            self.storage.commit(self.revision, changes.clone()).await?;
            self.causes = next;
            self.publish(changes, None);
        }
        Ok(self.reply(CommandValue::None))
    }

    /// Применить записанные дельты: состояние, ревизия, буфер и подписчики. `origin` —
    /// происхождение команды, у записи без команды его нет.
    fn publish(&mut self, changes: Vec<Change>, origin: Option<Origin>) {
        Arc::make_mut(&mut self.state).apply_all(&changes);
        self.revision = self.revision.next();
        let event = Event {
            revision: self.revision,
            changes,
            origin,
        };
        // Подписчиков может не быть: событие остаётся в буфере.
        let _ = self.events.send(event.clone());
        self.log.push(event);
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            revision: self.revision,
            state: Arc::clone(&self.state),
        }
    }

    fn events_since(&self, cursor: Revision) -> Result<EventsSince, CoreError> {
        if cursor > self.revision {
            return Err(CoreError::invalid_argument(
                "cursor",
                "cursor_ahead",
                format!(
                    "курсор {} больше текущей ревизии {}",
                    cursor.0, self.revision.0
                ),
            ));
        }
        Ok(match self.log.since(cursor, self.revision) {
            Some(events) => EventsSince::Events(events),
            None => EventsSince::Reset(self.snapshot()),
        })
    }
}

/// Корень `project.open` на снимке актора: цель вне области или скрытый проект — `not_found` до
/// любого обращения к файловой системе.
fn open_root(
    state: &State,
    scope: CommandScope,
    project: crate::ids::ProjectId,
) -> Result<Option<std::path::PathBuf>, CoreError> {
    scope.check(state)?;
    if state.live_project(project).is_none() {
        return Err(CoreError::not_found(crate::error::Entity::Project, project));
    }
    Ok(state
        .roots
        .values()
        .filter(|root| root.project == project)
        .min_by(|a, b| (&a.path, a.id).cmp(&(&b.path, b.id)))
        .map(|root| root.path.clone()))
}
