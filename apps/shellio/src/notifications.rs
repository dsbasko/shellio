//! Поток уведомлений по воркспейсам (ADR-0024, «Уточнено в P1.7 (планирование): навигатор»,
//! «Поток уведомлений»; ADR-0043). UI-free: окно отдаёт сюда события ядра, время на экране и
//! выбор действия, а получает показанное уведомление, счётчик `+N` и команду действия.
//!
//! Уведомление попадает в поток воркспейса своего события. Строка статуса показывает последнее
//! уведомление с действием, иначе последнее. Уведомление без действия уходит по времени с
//! появления; уведомление с действием — только по времени, проведённому в слоте, поэтому в другом
//! воркспейсе и под сообщением его действие не истекает.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use shellio_control::{
    NotificationOutcome, NotificationRunView, NotificationTone, NotificationView, NotificationsView,
};
use shellio_core::{
    Change, Command, Event, ListSlot, Origin, Project, ProjectId, Revision, State, TreeScope,
    WorkspaceId,
};
use shellio_plugin_api::Refusal;

/// Время уведомления без действия с появления, мс (`prototype/js/core/overlays.js`, `S.notify`).
pub const PLAIN_TTL_MS: u64 = 3_800;
/// Время уведомления с действием в слоте строки статуса, мс.
pub const ACTION_TTL_MS: u64 = 8_000;

/// Номер уведомления окна. Номера не повторяются за жизнь окна.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NotificationId(pub u64);

/// Тон уведомления: обычный, успех или ожидание реакции.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Info,
    Ok,
    Wait,
}

impl Tone {
    pub const fn name(self) -> &'static str {
        match self {
            Tone::Info => "info",
            Tone::Ok => "ok",
            Tone::Wait => "wait",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        [Tone::Info, Tone::Ok, Tone::Wait]
            .into_iter()
            .find(|tone| tone.name() == name)
    }

    const fn wire(self) -> NotificationTone {
        match self {
            Tone::Info => NotificationTone::Info,
            Tone::Ok => NotificationTone::Ok,
            Tone::Wait => NotificationTone::Wait,
        }
    }
}

/// Действие уведомления. Список закрыт: действие строит только хост по событию ядра.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// «Вернуть проект»: убранный проект воркспейса уведомления.
    Restore { project: ProjectId },
    /// «Показать» и «Отменить» скрытия: явный показ с прежними местами.
    Unhide { slots: Vec<ListSlot> },
    /// «Отменить» массового показа: явное скрытие.
    Unshow { projects: Vec<ProjectId> },
    /// «Убрать из каталога»: проект воркспейса уведомления, чьей папки нет (`folder_missing`).
    Remove { project: ProjectId },
    /// «Перейти» к проекту, перенесённому из CLI в воркспейс `workspace`.
    Go {
        project: ProjectId,
        workspace: WorkspaceId,
    },
}

impl Action {
    /// Проекты, за которыми уведомление идёт при переносе и которых лишается при «Забыть».
    fn targets(&self) -> Vec<ProjectId> {
        match self {
            Action::Restore { project } | Action::Remove { project } => vec![*project],
            Action::Unhide { slots } => slots.iter().map(|slot| slot.project).collect(),
            Action::Unshow { projects } => projects.clone(),
            Action::Go { .. } => Vec::new(),
        }
    }

    /// Проекты, без которых действие теряет цель.
    fn needs(&self) -> Vec<ProjectId> {
        match self {
            Action::Go { project, .. } => vec![*project],
            Action::Restore { .. }
            | Action::Remove { .. }
            | Action::Unhide { .. }
            | Action::Unshow { .. } => self.targets(),
        }
    }

    /// Действие без проектов `gone`. `None` — целей не осталось.
    fn without(&self, gone: &BTreeSet<ProjectId>) -> Option<Self> {
        let action = match self {
            Action::Restore { project }
            | Action::Remove { project }
            | Action::Go { project, .. } => {
                return (!gone.contains(project)).then(|| self.clone());
            }
            Action::Unhide { slots } => Action::Unhide {
                slots: slots
                    .iter()
                    .copied()
                    .filter(|slot| !gone.contains(&slot.project))
                    .collect(),
            },
            Action::Unshow { projects } => Action::Unshow {
                projects: projects
                    .iter()
                    .copied()
                    .filter(|project| !gone.contains(project))
                    .collect(),
            },
        };
        (!action.targets().is_empty()).then_some(action)
    }

    /// Часть действия только с проектами `kept`.
    fn only(&self, kept: &BTreeSet<ProjectId>) -> Option<Self> {
        let gone: BTreeSet<ProjectId> = self
            .targets()
            .into_iter()
            .filter(|project| !kept.contains(project))
            .collect();
        self.without(&gone)
    }
}

/// Массовое действие: заголовок пересчитывается по числу проектов, когда набор делится.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bulk {
    Hidden,
    Shown,
}

impl Bulk {
    fn title(self, count: usize) -> String {
        let verb = match self {
            Bulk::Hidden => "Скрыто из списка",
            Bulk::Shown => "Показано в списке",
        };
        format!("{verb}: {}", projects_word(count))
    }
}

/// Уведомление потока.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub id: NotificationId,
    pub workspace: WorkspaceId,
    pub tone: Tone,
    pub title: String,
    pub text: String,
    pub action: Option<(String, Action)>,
    bulk: Option<Bulk>,
    /// С появления, мс.
    age: u64,
    /// В слоте строки статуса, мс.
    on_screen: u64,
}

impl Notification {
    /// Подпись действия.
    pub fn action_label(&self) -> Option<&str> {
        self.action.as_ref().map(|(label, _)| label.as_str())
    }

    fn retitle(&mut self) {
        if let (Some(bulk), Some((_, action))) = (self.bulk, &self.action) {
            self.title = bulk.title(action.targets().len());
        }
    }
}

/// Строка списка «Уведомления» (`toast.list` прототипа): заголовок, текст и подпись действия.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListRow {
    pub id: NotificationId,
    pub title: String,
    pub text: Option<String>,
    pub action: Option<String>,
}

impl NotificationId {
    /// Id строки списка в чтениях и в имени узла `ui.inspect`: номер уведомления.
    pub fn row_id(self) -> String {
        self.0.to_string()
    }

    /// Номер уведомления по id строки списка.
    pub fn of_row(row: &str) -> Option<Self> {
        row.parse().ok().map(Self)
    }
}

/// Уведомление до номера и воркспейса.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub tone: Tone,
    pub title: String,
    pub text: String,
    pub action: Option<(String, Action)>,
    pub bulk: Option<Bulk>,
}

impl Draft {
    pub fn new(tone: Tone, title: impl Into<String>) -> Self {
        Self {
            tone,
            title: title.into(),
            text: String::new(),
            action: None,
            bulk: None,
        }
    }

    fn text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    fn act(mut self, label: &str, action: Action) -> Self {
        self.action = Some((label.to_owned(), action));
        self
    }

    fn bulk(mut self, bulk: Bulk) -> Self {
        self.bulk = Some(bulk);
        self
    }
}

/// Команда действия: исполняется в области `scope` тем же обработчиком, что клавиша и CLI.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub command: Command,
    pub scope: TreeScope,
    /// Отмена, отклик которой поток не показывает: исход команды окно отдаёт в [`Notifications::settle`].
    pub echo: Option<EchoToken>,
}

/// Ожидаемый отклик отмены.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct EchoToken(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListEdit {
    Show,
    Hide,
    /// Регистрация вне списка поиском формы: проекты до ответа неизвестны, отклик узнаётся по
    /// воркспейсу.
    Register,
    /// Возврат «Вернуть и открыть»: проект сразу открывается, уведомления нет.
    Restore,
}

/// Отмена ждёт своё событие: её показ или скрытие не дают нового уведомления, как в прототипе.
#[derive(Clone, Debug)]
struct Echo {
    token: EchoToken,
    edit: ListEdit,
    workspace: WorkspaceId,
    projects: BTreeSet<ProjectId>,
    /// Ревизия ответа на команду: событие не новее неё ещё может прийти.
    until: Option<Revision>,
}

/// Поток уведомлений окна по воркспейсам.
#[derive(Clone, Debug, Default)]
pub struct Notifications {
    /// В порядке появления.
    items: Vec<Notification>,
    next: u64,
    echoes: Vec<Echo>,
    /// Часы потока стоят: служебный `ui.notifications.hold` на время съёмки сверки.
    held: bool,
}

impl Notifications {
    /// Уведомление в поток воркспейса `workspace`.
    pub fn post(&mut self, workspace: WorkspaceId, draft: Draft) -> NotificationId {
        self.next += 1;
        let id = NotificationId(self.next);
        let mut item = Notification {
            id,
            workspace,
            tone: draft.tone,
            title: draft.title,
            text: draft.text,
            action: draft.action,
            bulk: draft.bulk,
            age: 0,
            on_screen: 0,
        };
        item.retitle();
        self.items.push(item);
        id
    }

    /// Действующие уведомления воркспейса в порядке появления.
    pub fn list(&self, workspace: WorkspaceId) -> impl Iterator<Item = &Notification> {
        self.items
            .iter()
            .filter(move |item| item.workspace == workspace)
    }

    /// Уведомление слота: последнее с действием, иначе последнее. Новое без действия уведомление с
    /// действием не вытесняет.
    pub fn shown(&self, workspace: WorkspaceId) -> Option<&Notification> {
        let list: Vec<&Notification> = self.list(workspace).collect();
        list.iter()
            .rev()
            .find(|item| item.action.is_some())
            .or_else(|| list.last())
            .copied()
    }

    /// Число `+N`: действующие уведомления воркспейса, кроме показанного.
    pub fn more(&self, workspace: WorkspaceId) -> usize {
        self.list(workspace).count().saturating_sub(1)
    }

    /// Уведомлений нет ни в одном воркспейсе: часам потока нечего вести.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn get(&self, id: NotificationId) -> Option<&Notification> {
        self.items.iter().find(|item| item.id == id)
    }

    /// Чтение `ui.notifications`: поток воркспейса `workspace` в порядке появления, показанное и
    /// `+N`. Без воркспейса поток пуст.
    pub fn view(&self, pid: u32, workspace: Option<WorkspaceId>) -> NotificationsView {
        let Some(workspace) = workspace else {
            return NotificationsView {
                pid,
                workspace: None,
                items: Vec::new(),
                shown: None,
                more: 0,
            };
        };
        NotificationsView {
            pid,
            workspace: Some(workspace),
            items: self
                .list(workspace)
                .map(|item| NotificationView {
                    id: item.id.0,
                    tone: item.tone.wire(),
                    title: item.title.clone(),
                    text: item.text.clone(),
                    action: item.action_label().map(str::to_owned),
                })
                .collect(),
            shown: self.shown(workspace).map(|item| item.id.0),
            more: u64::try_from(self.more(workspace)).unwrap_or(u64::MAX),
        }
    }

    /// Строки списка «Уведомления» воркспейса: новые сверху, как `toast.list` прототипа.
    pub fn rows(&self, workspace: WorkspaceId) -> Vec<ListRow> {
        let mut rows: Vec<ListRow> = self
            .list(workspace)
            .map(|item| ListRow {
                id: item.id,
                title: item.title.clone(),
                text: (!item.text.is_empty()).then(|| item.text.clone()),
                action: item.action_label().map(str::to_owned),
            })
            .collect();
        rows.reverse();
        rows
    }

    /// Прошло `elapsed` мс, слот строки статуса показывал уведомление `on_screen`. Уведомление без
    /// действия уходит по времени с появления, с действием — по времени в слоте.
    /// Пока часы стоят (`hold(true)`), время не идёт и уведомления не уходят.
    pub fn advance(&mut self, on_screen: Option<NotificationId>, elapsed: u64) {
        if self.held {
            return;
        }
        for item in &mut self.items {
            item.age = item.age.saturating_add(elapsed);
            if Some(item.id) == on_screen {
                item.on_screen = item.on_screen.saturating_add(elapsed);
            }
        }
        self.items.retain(|item| match item.action {
            Some(_) => item.on_screen < ACTION_TTL_MS,
            None => item.age < PLAIN_TTL_MS,
        });
    }

    /// Остановить (`true`) или снова пустить часы потока. Остановленные часы держат уведомления
    /// живыми, пока сверка снимает ячейки (ADR-0037, «Рецепт и постусловия»).
    pub fn hold(&mut self, held: bool) {
        self.held = held;
    }

    /// Убрать уведомление. `false` — его уже нет.
    pub fn dismiss(&mut self, id: NotificationId) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.id != id);
        self.items.len() != before
    }

    /// Исполнить действие уведомления `id` по зеркалу `state`: уведомление уходит, команда
    /// строится только по живой цели в воркспейсе уведомления. `Ok(None)` — цели уже в нужном
    /// состоянии, команды нет; `Err` — сообщение строки статуса.
    pub fn run(&mut self, id: NotificationId, state: &State) -> Result<Option<Run>, Refusal> {
        let Some(index) = self.items.iter().position(|item| item.id == id) else {
            return Err(stale("Уведомления уже нет"));
        };
        let item = self.items.remove(index);
        let Some((_, action)) = item.action else {
            return Err(Refusal::new(
                "id",
                "no_action",
                "У уведомления нет действия",
            ));
        };
        let workspace = item.workspace;
        let own = |project: ProjectId| {
            state
                .live_project(project)
                .filter(|record| record.workspace == workspace)
        };
        match action {
            Action::Restore { project } => {
                let alive = state.live_workspace(workspace).is_some()
                    && state
                        .projects
                        .get(&project)
                        .is_some_and(|record| record.workspace == workspace && record.is_removed());
                if !alive {
                    return Err(stale("Проект уже не убран из каталога"));
                }
                Ok(Some(Run {
                    command: Command::ProjectRestore {
                        projects: vec![project],
                        preview: false,
                    },
                    scope: TreeScope::Workspace(workspace),
                    echo: None,
                }))
            }
            Action::Unhide { slots } => {
                let alive: Vec<&Project> =
                    slots.iter().filter_map(|slot| own(slot.project)).collect();
                if alive.is_empty() {
                    return Err(stale(GONE));
                }
                let projects: Vec<ProjectId> = alive
                    .iter()
                    .filter(|record| record.list_position.is_none())
                    .map(|record| record.id)
                    .collect();
                // Проекты уже в нужном состоянии: отмене нечего менять, сообщения нет, как в прототипе.
                if projects.is_empty() {
                    return Ok(None);
                }
                let echo = self.expect(ListEdit::Show, workspace, &projects);
                Ok(Some(Run {
                    command: Command::ProjectShow {
                        projects,
                        restore: Some(slots),
                    },
                    scope: TreeScope::Workspace(workspace),
                    echo: Some(echo),
                }))
            }
            Action::Unshow { projects } => {
                let alive: Vec<&Project> = projects
                    .iter()
                    .filter_map(|&project| own(project))
                    .collect();
                if alive.is_empty() {
                    return Err(stale(GONE));
                }
                let projects: Vec<ProjectId> = alive
                    .iter()
                    .filter(|record| record.list_position.is_some())
                    .map(|record| record.id)
                    .collect();
                if projects.is_empty() {
                    return Ok(None);
                }
                let echo = self.expect(ListEdit::Hide, workspace, &projects);
                Ok(Some(Run {
                    command: Command::ProjectHide { projects },
                    scope: TreeScope::Workspace(workspace),
                    echo: Some(echo),
                }))
            }
            Action::Remove { project } => {
                if own(project).is_none() {
                    return Err(stale("Проект уже убран из каталога"));
                }
                Ok(Some(Run {
                    command: Command::ProjectRemove {
                        projects: vec![project],
                        preview: false,
                    },
                    scope: TreeScope::Workspace(workspace),
                    echo: None,
                }))
            }
            Action::Go {
                project,
                workspace: target,
            } => {
                let alive = state
                    .live_project(project)
                    .is_some_and(|record| record.workspace == target);
                if !alive {
                    return Err(stale("Проект уже не в этом воркспейсе"));
                }
                Ok(Some(Run {
                    command: Command::ProjectOpen { project },
                    scope: TreeScope::All,
                    echo: None,
                }))
            }
        }
    }

    /// Исход `folder_missing` открытия проекта (`projects.js:168` прототипа): уведомление в
    /// воркспейсе проекта с путём его первого корня и действием «Убрать из каталога». `None` —
    /// проекта уже нет.
    pub fn folder_missing(&mut self, state: &State, project: ProjectId) -> Option<NotificationId> {
        let record = state.live_project(project)?;
        let root = state
            .roots
            .values()
            .filter(|root| root.project == project)
            .min_by_key(|root| root.id)?;
        let draft = Draft::new(
            Tone::Wait,
            format!("Папка не найдена: {}", root.path.display()),
        )
        .text("Наличие папки проверяется при открытии.")
        .act("Убрать из каталога", Action::Remove { project });
        Some(self.post(record.workspace, draft))
    }

    /// Несколько папок добавлены формой каталога без открытия (`projects.js:529` прототипа):
    /// уведомление с числом в воркспейсе формы.
    pub fn added(&mut self, workspace: WorkspaceId, count: usize) -> NotificationId {
        let title = format!("Добавлено {}", projects_word(count));
        self.post(workspace, Draft::new(Tone::Ok, title))
    }

    /// Скрытие проектов галочкой выбора «Проекты в списке»: его отклик уведомления не даёт, как
    /// `projHide(id, {silent: true})` прототипа. Исход команды окно отдаёт в [`Self::settle`].
    pub fn quiet_hide(&mut self, workspace: WorkspaceId, projects: Vec<ProjectId>) -> Run {
        let echo = self.expect(ListEdit::Hide, workspace, &projects);
        Run {
            command: Command::ProjectHide { projects },
            scope: TreeScope::Workspace(workspace),
            echo: Some(echo),
        }
    }

    /// Возврат убранного проекта при открытии (`projRestore(id, {silent: true})` прототипа):
    /// уведомления нет, проект сразу открывается. Исход команды окно отдаёт в [`Self::settle`].
    pub fn quiet_restore(&mut self, workspace: WorkspaceId, project: ProjectId) -> Run {
        let echo = self.expect(ListEdit::Restore, workspace, &[project]);
        Run {
            command: Command::ProjectRestore {
                projects: vec![project],
                preview: false,
            },
            scope: TreeScope::Workspace(workspace),
            echo: Some(echo),
        }
    }

    /// Поиск в папке формы окна: его регистрация уведомления не даёт, итоги показывает форма.
    /// Исход команды окно отдаёт в [`Self::settle`].
    pub fn quiet_scan(&mut self, workspace: WorkspaceId) -> EchoToken {
        self.expect(ListEdit::Register, workspace, &[])
    }

    fn expect(
        &mut self,
        edit: ListEdit,
        workspace: WorkspaceId,
        projects: &[ProjectId],
    ) -> EchoToken {
        self.next += 1;
        let token = EchoToken(self.next);
        self.echoes.push(Echo {
            token,
            edit,
            workspace,
            projects: projects.iter().copied().collect(),
            until: None,
        });
        token
    }

    /// Исход команды отмены `token`: ревизия ответа или `None` — отказ, команда ничего не
    /// записала. `seen` — ревизия зеркала. Отклик, который уже не придёт, больше не ждётся.
    pub fn settle(&mut self, token: EchoToken, reply: Option<Revision>, seen: Revision) {
        match reply {
            Some(revision) if revision > seen => {
                for echo in &mut self.echoes {
                    if echo.token == token {
                        echo.until = Some(revision);
                    }
                }
            }
            Some(_) | None => self.echoes.retain(|echo| echo.token != token),
        }
    }

    /// Событие ядра, применённое к зеркалу: `state` — зеркало после него. Уведомления набора
    /// идут за перенесёнными проектами и теряют забытые, затем событие даёт свои уведомления —
    /// по одному в каждом воркспейсе своего набора.
    pub fn observe(&mut self, event: &Event, state: &State) {
        let Some(origin) = event.origin else {
            self.expire_echoes(event.revision);
            return;
        };
        let mut moved: BTreeMap<(WorkspaceId, WorkspaceId), Vec<ProjectId>> = BTreeMap::new();
        let mut forgotten: BTreeMap<WorkspaceId, Vec<ProjectId>> = BTreeMap::new();
        let mut hidden: BTreeMap<WorkspaceId, Vec<ListSlot>> = BTreeMap::new();
        let mut shown: BTreeMap<WorkspaceId, Vec<ProjectId>> = BTreeMap::new();
        let mut removed: BTreeMap<WorkspaceId, Vec<ProjectId>> = BTreeMap::new();
        let mut restored: BTreeMap<WorkspaceId, Vec<ProjectId>> = BTreeMap::new();
        let mut registered: BTreeMap<WorkspaceId, usize> = BTreeMap::new();
        for change in &event.changes {
            match change {
                // Регистрация вне списка — поиск в папке; у поиска формы отклик ждётся (`quiet_scan`).
                Change::ProjectInserted { project, .. }
                    if origin == Origin::Socket && project.list_position.is_none() =>
                {
                    *registered.entry(project.workspace).or_default() += 1;
                }
                Change::ProjectPositionSet {
                    project,
                    workspace,
                    from,
                    to,
                } => match (from, to) {
                    (Some(position), None) => {
                        hidden.entry(*workspace).or_default().push(ListSlot {
                            project: *project,
                            workspace: *workspace,
                            position: *position,
                        })
                    }
                    (None, Some(_)) => shown.entry(*workspace).or_default().push(*project),
                    // Уплотнение и порядок списка уведомлений не дают.
                    (Some(_), Some(_)) | (None, None) => {}
                },
                Change::ProjectRemoved {
                    project, workspace, ..
                } => removed.entry(*workspace).or_default().push(*project),
                Change::ProjectRestored { project, workspace } => {
                    restored.entry(*workspace).or_default().push(*project);
                }
                Change::ProjectForgotten { project, workspace } => {
                    forgotten.entry(*workspace).or_default().push(*project);
                }
                Change::ProjectMoved {
                    project, from, to, ..
                } => moved.entry((*from, *to)).or_default().push(*project),
                Change::WorkspaceInserted { .. }
                | Change::CausesChanged {}
                | Change::WorkspaceRenamed { .. }
                | Change::WorkspacePositionSet { .. }
                | Change::WorkspaceDeleted { .. }
                | Change::WorkspaceRestored { .. }
                | Change::WorkspaceLastWorkbenchSet { .. }
                | Change::ProjectInserted { .. }
                | Change::ProjectRenamed { .. }
                | Change::ProjectOpened { .. }
                | Change::ProjectLastWorkbenchSet { .. }
                | Change::WorkbenchInserted { .. }
                | Change::WorkbenchRenamed { .. }
                | Change::WindowSet { .. }
                | Change::PanelAdd { .. }
                | Change::PanelRemove { .. }
                | Change::PanelRehome { .. }
                | Change::PanelData { .. }
                | Change::PanelOpenedFrom { .. }
                | Change::PanelStatus { .. }
                | Change::LayoutSet { .. } => {}
            }
        }

        for (&(from, to), projects) in &moved {
            self.follow(from, to, projects);
        }
        let gone: BTreeSet<ProjectId> = forgotten.values().flatten().copied().collect();
        if !gone.is_empty() {
            self.drop_projects(&gone);
        }

        let title = |project: ProjectId| {
            state
                .projects
                .get(&project)
                .map_or_else(String::new, |record| record.title.to_string())
        };
        for (workspace, slots) in hidden {
            let projects: Vec<ProjectId> = slots.iter().map(|slot| slot.project).collect();
            if self.echoed(ListEdit::Hide, workspace, &projects) {
                continue;
            }
            let draft = match slots.as_slice() {
                [slot] => Draft::new(
                    Tone::Info,
                    format!("Проект «{}» скрыт из списка", title(slot.project)),
                )
                .act("Показать", Action::Unhide { slots }),
                _ => Draft::new(Tone::Ok, "")
                    .act("Отменить", Action::Unhide { slots })
                    .bulk(Bulk::Hidden),
            };
            self.post(workspace, draft);
        }
        for (workspace, projects) in shown {
            if self.echoed(ListEdit::Show, workspace, &projects) {
                continue;
            }
            // Показ одного проекта — галочка выбора или папка: уведомления нет, как в прототипе.
            if projects.len() > 1 {
                let draft = Draft::new(Tone::Ok, "")
                    .act("Отменить", Action::Unshow { projects })
                    .bulk(Bulk::Shown);
                self.post(workspace, draft);
            }
        }
        for (workspace, projects) in removed {
            let draft = match projects.as_slice() {
                [project] => Draft::new(
                    Tone::Info,
                    format!("Проект «{}» убран из каталога", title(*project)),
                )
                .text("Папки на диске не затронуты.")
                .act("Вернуть проект", Action::Restore { project: *project }),
                _ => Draft::new(
                    Tone::Ok,
                    format!("Убрать из каталога: {}", projects_word(projects.len())),
                ),
            };
            self.post(workspace, draft);
        }
        for (workspace, projects) in restored {
            if self.echoed(ListEdit::Restore, workspace, &projects) {
                continue;
            }
            let title = match projects.as_slice() {
                [project] => format!("Проект «{}» возвращён", title(*project)),
                _ => format!("Вернуть: {}", projects_word(projects.len())),
            };
            self.post(workspace, Draft::new(Tone::Ok, title));
        }
        for (workspace, count) in registered {
            if self.echoed(ListEdit::Register, workspace, &[]) {
                continue;
            }
            let draft = Draft::new(Tone::Ok, format!("Добавлено {}", projects_word(count)))
                .text("Опроса и наблюдения за ними нет, пока они не открыты.");
            self.post(workspace, draft);
        }
        for (workspace, projects) in forgotten {
            let title = match projects.len() {
                1 => "Проект забыт".to_owned(),
                count => format!("Забыто {}", projects_word(count)),
            };
            self.post(workspace, Draft::new(Tone::Ok, title));
        }
        for ((from, to), projects) in moved {
            let Some(&first) = projects.first() else {
                continue;
            };
            let name = match projects.len() {
                1 => format!("Проект «{}»", title(first)),
                count => projects_word(count),
            };
            let target = state
                .workspaces
                .get(&to)
                .map_or_else(String::new, |workspace| workspace.title.to_string());
            let headline = format!("{name} перенесён в «{target}»");
            match origin {
                // Перенос из CLI окно не переключает: уведомление в исходном воркспейсе ведёт к
                // проекту.
                Origin::Socket => {
                    let draft = Draft::new(Tone::Info, headline)
                        .text("Команда из shellioctl не переключает воркспейс.")
                        .act(
                            "Перейти",
                            Action::Go {
                                project: first,
                                workspace: to,
                            },
                        );
                    self.post(from, draft);
                }
                Origin::Interface => {
                    let followed = state.window.active_workspace == Some(to);
                    self.post(
                        if followed { to } else { from },
                        Draft::new(Tone::Ok, headline),
                    );
                }
            }
        }
        self.expire_echoes(event.revision);
    }

    /// Уведомление `notification.post` вида панели воркспейса `workspace`: поля `title`, `text`
    /// и `tone`. Действия у такого уведомления нет: действие строит только хост.
    pub fn post_args(
        &mut self,
        workspace: WorkspaceId,
        args: &Value,
    ) -> Result<NotificationId, Refusal> {
        let draft = parse_post(args)?;
        Ok(self.post(workspace, draft))
    }

    /// Уведомления проектов `projects` из `from` уходят в `to`; массовое делится вместе с набором.
    fn follow(&mut self, from: WorkspaceId, to: WorkspaceId, projects: &[ProjectId]) {
        let set: BTreeSet<ProjectId> = projects.iter().copied().collect();
        let mut parts = Vec::new();
        for item in &mut self.items {
            if item.workspace != from {
                continue;
            }
            let Some((label, action)) = &item.action else {
                continue;
            };
            let targets = action.targets();
            let carried: BTreeSet<ProjectId> = targets
                .iter()
                .copied()
                .filter(|p| set.contains(p))
                .collect();
            if carried.is_empty() {
                continue;
            }
            if carried.len() == targets.len() {
                item.workspace = to;
                item.on_screen = 0;
                continue;
            }
            let (Some(stay), Some(go)) = (action.without(&carried), action.only(&carried)) else {
                continue;
            };
            let part = Draft {
                tone: item.tone,
                title: item.title.clone(),
                text: item.text.clone(),
                action: Some((label.clone(), go)),
                bulk: item.bulk,
            };
            item.action = Some((label.clone(), stay));
            item.retitle();
            parts.push(part);
        }
        for part in parts {
            self.post(to, part);
        }
    }

    /// Забытые проекты: уведомление без целей уходит, массовое пересчитывается.
    fn drop_projects(&mut self, gone: &BTreeSet<ProjectId>) {
        self.items.retain_mut(|item| {
            let Some((label, action)) = &item.action else {
                return true;
            };
            if !action.needs().iter().any(|project| gone.contains(project)) {
                return true;
            }
            match action.without(gone) {
                Some(rest) => {
                    item.action = Some((label.clone(), rest));
                    item.retitle();
                    true
                }
                None => false,
            }
        });
    }

    /// Показ или скрытие `projects` — отклик ожидаемой отмены: отклик не уведомляет.
    fn echoed(&mut self, edit: ListEdit, workspace: WorkspaceId, projects: &[ProjectId]) -> bool {
        let found = self.echoes.iter().position(|echo| {
            echo.edit == edit
                && echo.workspace == workspace
                && projects
                    .iter()
                    .all(|project| echo.projects.contains(project))
        });
        found.map(|index| self.echoes.remove(index)).is_some()
    }

    fn expire_echoes(&mut self, revision: Revision) {
        self.echoes
            .retain(|echo| echo.until.is_none_or(|until| until > revision));
    }
}

/// Ответ `notification.run` по исходу [`Notifications::run`].
pub fn run_view(
    pid: u32,
    id: NotificationId,
    outcome: &Result<Option<Run>, Refusal>,
) -> NotificationRunView {
    let (outcome, command, refusal) = match outcome {
        Ok(Some(run)) => (
            NotificationOutcome::Run,
            Some(run.command.name().to_owned()),
            None,
        ),
        Ok(None) => (NotificationOutcome::InPlace, None, None),
        Err(refusal) => (NotificationOutcome::Refused, None, Some(refusal)),
    };
    NotificationRunView {
        pid,
        id: id.0,
        outcome,
        command,
        reason: refusal.map(|refusal| refusal.reason.clone()),
        message: refusal.map(|refusal| refusal.message.clone()),
    }
}

/// Отказ действия уведомления без ядра: цель проверить не по чему.
pub fn no_core() -> Refusal {
    Refusal::new("id", "no_core", "Ядро не подключено")
}

fn parse_post(args: &Value) -> Result<Draft, Refusal> {
    let invalid = |message: &str| Refusal::new("args", "invalid_args", message);
    let Some(fields) = args.as_object() else {
        return Err(invalid("Поля уведомления — объект"));
    };
    if let Some(name) = fields
        .keys()
        .find(|name| !matches!(name.as_str(), "title" | "text" | "tone"))
    {
        return Err(invalid(&format!("Неизвестное поле уведомления «{name}»")));
    }
    let title = fields
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .ok_or_else(|| invalid("У уведомления нет заголовка"))?;
    let text = match fields.get("text") {
        None => "",
        Some(text) => text
            .as_str()
            .ok_or_else(|| invalid("Текст уведомления — строка"))?,
    };
    let tone = match fields.get("tone") {
        None => Tone::Info,
        Some(tone) => tone
            .as_str()
            .and_then(Tone::parse)
            .ok_or_else(|| invalid("Тон уведомления — info, ok или wait"))?,
    };
    Ok(Draft::new(tone, title).text(text.trim()))
}

const GONE: &str = "Проекты убраны из каталога. Сначала верните их.";

fn stale(message: &str) -> Refusal {
    Refusal::new("id", "stale", message)
}

/// «1 проект», «2 проекта», «5 проектов».
pub(crate) fn projects_word(count: usize) -> String {
    let (tens, ones) = (count % 100, count % 10);
    let word = if (11..=14).contains(&tens) {
        "проектов"
    } else {
        match ones {
            1 => "проект",
            2..=4 => "проекта",
            _ => "проектов",
        }
    };
    format!("{count} {word}")
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use shellio_core::{Project, Title, Workspace};

    use super::*;

    fn ws(n: u32) -> WorkspaceId {
        format!("00000000-0000-0000-0000-{n:012}").parse().unwrap()
    }

    fn pr(n: u32) -> ProjectId {
        format!("00000000-0000-0000-0001-{n:012}").parse().unwrap()
    }

    /// «Работа» (1) и «Личное» (2); проекты 1–4 в «Работе», 1–3 в списке.
    fn world() -> State {
        let mut state = State::default();
        for (n, title) in [(1, "Работа"), (2, "Личное")] {
            state.workspaces.insert(
                ws(n),
                Workspace {
                    id: ws(n),
                    title: Title::new(title).unwrap(),
                    position: n,
                    last_workbench: None,
                    deleted_at: None,
                },
            );
        }
        for (n, title, position) in [
            (1, "orbit", Some(0)),
            (2, "billing", Some(1)),
            (3, "atlas", Some(2)),
            (4, "docs", None),
        ] {
            state.projects.insert(
                pr(n),
                Project {
                    id: pr(n),
                    workspace: ws(1),
                    title: Title::new(title).unwrap(),
                    list_position: position,
                    removed_at: None,
                    last_opened_at: None,
                    last_workbench: None,
                },
            );
        }
        state.window.active_workspace = Some(ws(1));
        state
    }

    /// Применить дельты к зеркалу и отдать событие потоку.
    fn feed(
        stream: &mut Notifications,
        state: &mut State,
        revision: u64,
        origin: Option<Origin>,
        changes: Vec<Change>,
    ) {
        state.apply_all(&changes);
        let event = Event {
            revision: Revision(revision),
            changes,
            origin,
        };
        stream.observe(&event, state);
    }

    fn hide(n: u32, from: u32) -> Change {
        Change::ProjectPositionSet {
            project: pr(n),
            workspace: ws(1),
            from: Some(from),
            to: None,
        }
    }

    fn titles(stream: &Notifications, workspace: WorkspaceId) -> Vec<String> {
        stream
            .list(workspace)
            .map(|item| item.title.clone())
            .collect()
    }

    #[test]
    fn action_outranks_newer_plain_and_counts_the_rest() {
        let mut stream = Notifications::default();
        assert!(stream.shown(ws(1)).is_none());
        assert_eq!(stream.more(ws(1)), 0);
        let acted = stream.post(
            ws(1),
            Draft::new(Tone::Info, "убран")
                .act("Вернуть проект", Action::Restore { project: pr(1) }),
        );
        stream.post(ws(1), Draft::new(Tone::Ok, "без действия"));
        assert_eq!(stream.shown(ws(1)).map(|item| item.id), Some(acted));
        assert_eq!(stream.more(ws(1)), 1);
        // Новое с действием заменяет прежнее с действием.
        let newer = stream.post(
            ws(1),
            Draft::new(Tone::Info, "ещё").act("Вернуть проект", Action::Restore { project: pr(2) }),
        );
        assert_eq!(stream.shown(ws(1)).map(|item| item.id), Some(newer));
        assert_eq!(stream.more(ws(1)), 2);
        // Поток другого воркспейса свой.
        assert!(stream.shown(ws(2)).is_none());
        assert_eq!(stream.more(ws(2)), 0);
    }

    #[test]
    fn action_expires_only_by_time_in_the_slot() {
        let mut stream = Notifications::default();
        let acted = stream.post(
            ws(1),
            Draft::new(Tone::Info, "убран")
                .act("Вернуть проект", Action::Restore { project: pr(1) }),
        );
        let plain = stream.post(ws(1), Draft::new(Tone::Ok, "без действия"));
        // Пользователь в другом воркспейсе или слот закрыт сообщением: в слоте ничего из потока.
        stream.advance(None, 60_000);
        assert!(stream.get(acted).is_some());
        assert!(stream.get(plain).is_none());
        stream.advance(Some(acted), ACTION_TTL_MS - 1);
        assert!(stream.get(acted).is_some());
        stream.advance(Some(acted), 1);
        assert!(stream.get(acted).is_none());
    }

    #[test]
    fn plain_expires_by_time_since_it_appeared() {
        let mut stream = Notifications::default();
        let plain = stream.post(ws(1), Draft::new(Tone::Ok, "без действия"));
        stream.advance(Some(plain), PLAIN_TTL_MS - 1);
        assert!(stream.get(plain).is_some());
        stream.advance(None, 1);
        assert!(stream.get(plain).is_none());
    }

    #[test]
    fn held_clock_keeps_both_alive_until_released() {
        let mut stream = Notifications::default();
        stream.hold(true);
        let acted = stream.post(
            ws(1),
            Draft::new(Tone::Info, "перенесён").act(
                "Перейти",
                Action::Go {
                    project: pr(1),
                    workspace: ws(2),
                },
            ),
        );
        let plain = stream.post(ws(1), Draft::new(Tone::Ok, "возвращён"));
        stream.advance(Some(acted), 10 * ACTION_TTL_MS);
        stream.advance(None, 10 * PLAIN_TTL_MS);
        assert!(stream.get(acted).is_some());
        assert!(stream.get(plain).is_some());
        // Время остановки не засчитывается: пущенные часы идут с прежнего места.
        stream.hold(false);
        stream.advance(Some(acted), PLAIN_TTL_MS - 1);
        assert!(stream.get(plain).is_some());
        stream.advance(Some(acted), 1);
        assert!(stream.get(plain).is_none());
        assert!(stream.get(acted).is_some());
    }

    fn inserted(n: u32, workspace: WorkspaceId, list_position: Option<u32>) -> Change {
        Change::ProjectInserted {
            project: Project {
                id: pr(n),
                workspace,
                title: Title::new(&format!("service-{n:03}")).unwrap(),
                list_position,
                removed_at: None,
                last_opened_at: None,
                last_workbench: None,
            },
            roots: Vec::new(),
        }
    }

    /// Сцена сверки `ws-300`: поиск в папке из CLI регистрирует проекты вне списка.
    #[test]
    fn cli_registration_outside_the_list_is_counted_once_per_workspace() {
        let (mut stream, mut state) = (Notifications::default(), world());
        let found: Vec<Change> = (10..310).map(|n| inserted(n, ws(1), None)).collect();
        feed(&mut stream, &mut state, 1, Some(Origin::Socket), found);
        assert_eq!(titles(&stream, ws(1)), ["Добавлено 300 проектов"]);
        let shown = stream.shown(ws(1)).unwrap();
        assert_eq!(
            shown.text,
            "Опроса и наблюдения за ними нет, пока они не открыты."
        );
        assert_eq!(shown.tone, Tone::Ok);
        assert_eq!(shown.action_label(), None);
        // Папка, добавленная в список, уведомления не даёт.
        feed(
            &mut stream,
            &mut state,
            2,
            Some(Origin::Socket),
            vec![inserted(400, ws(1), Some(3))],
        );
        // Поиск формы идёт с входом сокета (`request_cancellable`): его отклик ждётся и тих.
        let echo = stream.quiet_scan(ws(1));
        stream.settle(echo, Some(Revision(4)), Revision(2));
        feed(
            &mut stream,
            &mut state,
            4,
            Some(Origin::Socket),
            vec![inserted(401, ws(1), None), inserted(402, ws(1), None)],
        );
        assert_eq!(titles(&stream, ws(1)), ["Добавлено 300 проектов"]);
        // Следующий поиск из CLI уведомляет снова.
        feed(
            &mut stream,
            &mut state,
            5,
            Some(Origin::Socket),
            vec![inserted(403, ws(1), None)],
        );
        assert_eq!(
            titles(&stream, ws(1)),
            ["Добавлено 300 проектов", "Добавлено 1 проект"]
        );
        assert!(titles(&stream, ws(2)).is_empty());
    }

    /// Пара сцены сверки `notification-list`: перенос из CLI и возврат убранного проекта.
    #[test]
    fn cli_move_and_restore_give_one_action_and_one_plain() {
        let (mut stream, mut state) = (Notifications::default(), world());
        state.projects.get_mut(&pr(4)).unwrap().removed_at = Some(shellio_core::UnixMillis(1));
        feed(
            &mut stream,
            &mut state,
            1,
            Some(Origin::Socket),
            vec![Change::ProjectMoved {
                project: pr(3),
                from: ws(1),
                to: ws(2),
                position: None,
            }],
        );
        feed(
            &mut stream,
            &mut state,
            2,
            Some(Origin::Socket),
            vec![Change::ProjectRestored {
                project: pr(4),
                workspace: ws(1),
            }],
        );
        assert_eq!(
            titles(&stream, ws(1)),
            [
                "Проект «atlas» перенесён в «Личное»",
                "Проект «docs» возвращён"
            ]
        );
        let shown = stream.shown(ws(1)).unwrap();
        assert_eq!(shown.action_label(), Some("Перейти"));
        assert_eq!(
            shown.text,
            "Команда из shellioctl не переключает воркспейс."
        );
        assert_eq!(stream.more(ws(1)), 1);
        let plain = stream.list(ws(1)).last().unwrap();
        assert_eq!((plain.tone, plain.action_label()), (Tone::Ok, None));
        assert!(plain.text.is_empty());
    }

    #[test]
    fn single_hide_offers_show_with_the_previous_slot() {
        let (mut stream, mut state) = (Notifications::default(), world());
        let compaction = Change::ProjectPositionSet {
            project: pr(3),
            workspace: ws(1),
            from: Some(2),
            to: Some(1),
        };
        feed(
            &mut stream,
            &mut state,
            1,
            Some(Origin::Interface),
            vec![hide(2, 1), compaction],
        );
        let item = stream.shown(ws(1)).unwrap();
        assert_eq!(item.title, "Проект «billing» скрыт из списка");
        assert_eq!(item.action_label(), Some("Показать"));
        let run = stream.run(item.id, &state).unwrap().unwrap();
        assert_eq!(
            run.command,
            Command::ProjectShow {
                projects: vec![pr(2)],
                restore: Some(vec![ListSlot {
                    project: pr(2),
                    workspace: ws(1),
                    position: 1,
                }]),
            }
        );
        assert_eq!(run.scope, TreeScope::Workspace(ws(1)));
        assert!(stream.shown(ws(1)).is_none());
    }

    #[test]
    fn single_show_and_order_and_events_without_origin_stay_quiet() {
        let (mut stream, mut state) = (Notifications::default(), world());
        let show = Change::ProjectPositionSet {
            project: pr(4),
            workspace: ws(1),
            from: None,
            to: Some(3),
        };
        feed(
            &mut stream,
            &mut state,
            1,
            Some(Origin::Interface),
            vec![show],
        );
        let order = Change::ProjectPositionSet {
            project: pr(1),
            workspace: ws(1),
            from: Some(0),
            to: Some(1),
        };
        feed(
            &mut stream,
            &mut state,
            2,
            Some(Origin::Interface),
            vec![order],
        );
        feed(&mut stream, &mut state, 3, None, vec![hide(1, 1)]);
        assert_eq!(stream.list(ws(1)).count(), 0);
    }

    #[test]
    fn bulk_hide_then_partial_move_splits_with_recounted_titles() {
        let (mut stream, mut state) = (Notifications::default(), world());
        feed(
            &mut stream,
            &mut state,
            1,
            Some(Origin::Socket),
            vec![hide(1, 0), hide(2, 1), hide(3, 2)],
        );
        assert_eq!(titles(&stream, ws(1)), ["Скрыто из списка: 3 проекта"]);
        let moved = Change::ProjectMoved {
            project: pr(2),
            from: ws(1),
            to: ws(2),
            position: None,
        };
        feed(
            &mut stream,
            &mut state,
            2,
            Some(Origin::Interface),
            vec![moved],
        );
        // Окно осталось в «Работе»: уведомление переноса — в исходном воркспейсе.
        assert_eq!(
            titles(&stream, ws(1)),
            [
                "Скрыто из списка: 2 проекта",
                "Проект «billing» перенесён в «Личное»"
            ]
        );
        assert_eq!(
            titles(&stream, ws(2)),
            ["Скрыто из списка: 1 проект"],
            "часть набора ушла за проектом"
        );
        let here = stream.shown(ws(1)).unwrap().id;
        let there = stream.shown(ws(2)).unwrap().id;
        let run = stream.run(here, &state).unwrap().unwrap();
        let Command::ProjectShow { projects, .. } = run.command else {
            panic!("{:?}", run.command);
        };
        assert_eq!(projects, [pr(1), pr(3)]);
        assert_eq!(run.scope, TreeScope::Workspace(ws(1)));
        let run = stream.run(there, &state).unwrap().unwrap();
        let Command::ProjectShow { projects, restore } = run.command else {
            panic!("{:?}", run.command);
        };
        assert_eq!(projects, [pr(2)]);
        // Прежнее место — в старом воркспейсе: ядро ставит проект в конец списка нового.
        assert_eq!(restore.unwrap()[0].workspace, ws(1));
        assert_eq!(run.scope, TreeScope::Workspace(ws(2)));
    }

    #[test]
    fn set_across_workspaces_notifies_each_workspace() {
        let (mut stream, mut state) = (Notifications::default(), world());
        state.projects.get_mut(&pr(3)).unwrap().workspace = ws(2);
        let removed = |n, w| Change::ProjectRemoved {
            project: pr(n),
            workspace: ws(w),
            at: shellio_core::UnixMillis(1),
        };
        feed(
            &mut stream,
            &mut state,
            1,
            Some(Origin::Socket),
            vec![removed(1, 1), removed(2, 1), removed(3, 2)],
        );
        assert_eq!(titles(&stream, ws(1)), ["Убрать из каталога: 2 проекта"]);
        assert_eq!(titles(&stream, ws(2)), ["Проект «atlas» убран из каталога"]);
        let item = stream.shown(ws(2)).unwrap();
        assert_eq!(item.action_label(), Some("Вернуть проект"));
        assert_eq!(item.text, "Папки на диске не затронуты.");
    }

    #[test]
    fn restore_runs_only_on_a_live_target() {
        let (mut stream, mut state) = (Notifications::default(), world());
        let removed = Change::ProjectRemoved {
            project: pr(1),
            workspace: ws(1),
            at: shellio_core::UnixMillis(1),
        };
        feed(
            &mut stream,
            &mut state,
            1,
            Some(Origin::Interface),
            vec![removed],
        );
        let id = stream.shown(ws(1)).unwrap().id;
        let run = stream.clone().run(id, &state).unwrap().unwrap();
        assert_eq!(
            run.command,
            Command::ProjectRestore {
                projects: vec![pr(1)],
                preview: false,
            }
        );
        // Проект вернули из каталога до нажатия: действие устарело, команды нет.
        let restored = Change::ProjectRestored {
            project: pr(1),
            workspace: ws(1),
        };
        feed(
            &mut stream,
            &mut state,
            2,
            Some(Origin::Interface),
            vec![restored],
        );
        assert_eq!(stream.run(id, &state).unwrap_err().reason, "stale");
        assert_eq!(titles(&stream, ws(1)), ["Проект «orbit» возвращён"]);
        assert_eq!(stream.run(id, &state).unwrap_err().reason, "stale");
    }

    #[test]
    fn several_added_folders_are_counted_in_the_workspace_of_the_form() {
        let mut stream = Notifications::default();
        let id = stream.added(ws(1), 3);
        let item = stream.get(id).unwrap();
        assert_eq!(
            (
                item.workspace,
                item.tone,
                item.title.as_str(),
                item.action_label()
            ),
            (ws(1), Tone::Ok, "Добавлено 3 проекта", None)
        );
    }

    /// Исход `folder_missing`: уведомление с путём первого корня и «Убрать из каталога», которое
    /// убирает только живой проект своего воркспейса.
    #[test]
    fn folder_missing_offers_remove_of_the_live_project() {
        let (mut stream, mut state) = (Notifications::default(), world());
        let root = |n: u32, path: &str| shellio_core::ProjectRoot {
            id: format!("00000000-0000-0000-0002-{n:012}").parse().unwrap(),
            project: pr(2),
            path: path.into(),
            kind: shellio_core::RootKind::Git,
            key: shellio_core::RootKey::new(format!("{path}/.git")),
        };
        for (n, path) in [(2, "/src/billing-2"), (1, "/src/billing")] {
            let root = root(n, path);
            state.roots.insert(root.id, root);
        }
        assert_eq!(stream.folder_missing(&state, pr(9)), None, "проекта нет");
        let id = stream.folder_missing(&state, pr(2)).unwrap();
        let item = stream.get(id).unwrap();
        assert_eq!(
            (
                item.workspace,
                item.tone,
                item.title.as_str(),
                item.text.as_str()
            ),
            (
                ws(1),
                Tone::Wait,
                "Папка не найдена: /src/billing",
                "Наличие папки проверяется при открытии."
            )
        );
        assert_eq!(item.action_label(), Some("Убрать из каталога"));
        let run = stream.clone().run(id, &state).unwrap().unwrap();
        assert_eq!(
            (run.command, run.scope),
            (
                Command::ProjectRemove {
                    projects: vec![pr(2)],
                    preview: false,
                },
                TreeScope::Workspace(ws(1))
            )
        );
        // Убран до нажатия: действие устарело.
        state.projects.get_mut(&pr(2)).unwrap().removed_at = Some(shellio_core::UnixMillis(1));
        assert_eq!(stream.run(id, &state).unwrap_err().reason, "stale");
    }

    #[test]
    fn move_from_cli_offers_go_in_the_source_and_checks_the_target() {
        let (mut stream, mut state) = (Notifications::default(), world());
        let moved = Change::ProjectMoved {
            project: pr(1),
            from: ws(1),
            to: ws(2),
            position: Some(0),
        };
        feed(
            &mut stream,
            &mut state,
            1,
            Some(Origin::Socket),
            vec![moved],
        );
        let item = stream.shown(ws(1)).unwrap();
        assert_eq!(item.title, "Проект «orbit» перенесён в «Личное»");
        assert_eq!(item.action_label(), Some("Перейти"));
        let id = item.id;
        // Пользователь побывал в другом воркспейсе: действие не истекло.
        stream.advance(None, 60_000);
        let run = stream.clone().run(id, &state).unwrap().unwrap();
        assert_eq!(run.command, Command::ProjectOpen { project: pr(1) });
        assert_eq!(run.scope, TreeScope::All);
        // Проект ушёл дальше: цель проверяется по воркспейсу.
        state.projects.get_mut(&pr(1)).unwrap().workspace = ws(1);
        assert_eq!(stream.run(id, &state).unwrap_err().reason, "stale");
    }

    #[test]
    fn move_from_interface_follows_the_window() {
        let (mut stream, mut state) = (Notifications::default(), world());
        let changes = vec![
            Change::ProjectMoved {
                project: pr(1),
                from: ws(1),
                to: ws(2),
                position: Some(0),
            },
            Change::ProjectMoved {
                project: pr(2),
                from: ws(1),
                to: ws(2),
                position: Some(1),
            },
            Change::WindowSet {
                active: ws(2),
                route: shellio_core::Route::WorkspaceHome,
            },
        ];
        feed(&mut stream, &mut state, 1, Some(Origin::Interface), changes);
        assert_eq!(titles(&stream, ws(2)), ["2 проекта перенесён в «Личное»"]);
        assert!(stream.shown(ws(2)).unwrap().action.is_none());
        assert_eq!(stream.list(ws(1)).count(), 0);
    }

    #[test]
    fn forgetting_drops_targets_and_recounts() {
        let (mut stream, mut state) = (Notifications::default(), world());
        feed(
            &mut stream,
            &mut state,
            1,
            Some(Origin::Interface),
            vec![hide(1, 0), hide(2, 1)],
        );
        let removed = |n| Change::ProjectRemoved {
            project: pr(n),
            workspace: ws(1),
            at: shellio_core::UnixMillis(1),
        };
        feed(
            &mut stream,
            &mut state,
            2,
            Some(Origin::Interface),
            vec![removed(3)],
        );
        let forgotten = |n| Change::ProjectForgotten {
            project: pr(n),
            workspace: ws(1),
        };
        state.projects.get_mut(&pr(2)).unwrap().removed_at = Some(shellio_core::UnixMillis(1));
        feed(
            &mut stream,
            &mut state,
            3,
            Some(Origin::Interface),
            vec![forgotten(2), forgotten(3)],
        );
        assert_eq!(
            titles(&stream, ws(1)),
            ["Скрыто из списка: 1 проект", "Забыто 2 проекта"]
        );
    }

    /// «Вернуть и открыть» возвращает молча, следующий возврат того же проекта — с уведомлением.
    #[test]
    fn a_restore_before_opening_is_quiet_and_the_next_restore_is_not() {
        let (mut stream, mut state) = (Notifications::default(), world());
        let run = stream.quiet_restore(ws(1), pr(1));
        assert_eq!(
            run.command,
            Command::ProjectRestore {
                projects: vec![pr(1)],
                preview: false,
            }
        );
        assert_eq!(run.scope, TreeScope::Workspace(ws(1)));
        stream.settle(run.echo.unwrap(), Some(Revision(1)), Revision(0));
        let restored = || Change::ProjectRestored {
            project: pr(1),
            workspace: ws(1),
        };
        feed(
            &mut stream,
            &mut state,
            1,
            Some(Origin::Interface),
            vec![restored()],
        );
        assert_eq!(stream.list(ws(1)).count(), 0, "возврат при открытии молчит");
        feed(
            &mut stream,
            &mut state,
            2,
            Some(Origin::Interface),
            vec![restored()],
        );
        assert_eq!(titles(&stream, ws(1)), ["Проект «orbit» возвращён"]);
    }

    #[test]
    fn a_picker_hide_is_quiet_and_the_next_hide_is_not() {
        let (mut stream, mut state) = (Notifications::default(), world());
        let run = stream.quiet_hide(ws(1), vec![pr(2)]);
        assert_eq!(
            run.command,
            Command::ProjectHide {
                projects: vec![pr(2)]
            }
        );
        assert_eq!(run.scope, TreeScope::Workspace(ws(1)));
        stream.settle(run.echo.unwrap(), Some(Revision(1)), Revision(0));
        feed(
            &mut stream,
            &mut state,
            1,
            Some(Origin::Interface),
            vec![hide(2, 1)],
        );
        assert_eq!(
            stream.list(ws(1)).count(),
            0,
            "галочка выбора уведомления не даёт"
        );
        feed(
            &mut stream,
            &mut state,
            2,
            Some(Origin::Interface),
            vec![hide(1, 0)],
        );
        assert_eq!(titles(&stream, ws(1)), ["Проект «orbit» скрыт из списка"]);
    }

    #[test]
    fn undo_echo_is_quiet_and_never_sticks() {
        let (mut stream, mut state) = (Notifications::default(), world());
        feed(
            &mut stream,
            &mut state,
            1,
            Some(Origin::Interface),
            vec![hide(1, 0), hide(2, 1)],
        );
        let id = stream.shown(ws(1)).unwrap().id;
        let run = stream.run(id, &state).unwrap().unwrap();
        let token = run.echo.unwrap();
        stream.settle(token, Some(Revision(2)), Revision(1));
        let show = |n, to| Change::ProjectPositionSet {
            project: pr(n),
            workspace: ws(1),
            from: None,
            to: Some(to),
        };
        feed(
            &mut stream,
            &mut state,
            2,
            Some(Origin::Interface),
            vec![show(1, 0), show(2, 1)],
        );
        assert_eq!(stream.list(ws(1)).count(), 0, "отмена уведомления не даёт");

        // Отклонённая отмена больше не ждётся: следующий массовый показ уведомляет.
        feed(
            &mut stream,
            &mut state,
            3,
            Some(Origin::Interface),
            vec![hide(1, 0), hide(2, 1)],
        );
        let id = stream.shown(ws(1)).unwrap().id;
        let token = stream.run(id, &state).unwrap().unwrap().echo.unwrap();
        stream.settle(token, None, Revision(3));
        feed(
            &mut stream,
            &mut state,
            4,
            Some(Origin::Interface),
            vec![show(1, 0), show(2, 1)],
        );
        assert_eq!(titles(&stream, ws(1)), ["Показано в списке: 2 проекта"]);

        // Отклик пришёл раньше ответа или отмена ничего не изменила: ожидание снято ответом.
        let id = stream.shown(ws(1)).unwrap().id;
        let token = stream.run(id, &state).unwrap().unwrap().echo.unwrap();
        stream.settle(token, Some(Revision(4)), Revision(4));
        feed(
            &mut stream,
            &mut state,
            5,
            Some(Origin::Interface),
            vec![hide(1, 0), hide(2, 1)],
        );
        assert_eq!(titles(&stream, ws(1)), ["Скрыто из списка: 2 проекта"]);
    }

    #[test]
    fn stale_bulk_undo_reports_without_a_command() {
        let (mut stream, mut state) = (Notifications::default(), world());
        feed(
            &mut stream,
            &mut state,
            1,
            Some(Origin::Interface),
            vec![hide(1, 0), hide(2, 1)],
        );
        for n in [1, 2] {
            state.projects.get_mut(&pr(n)).unwrap().removed_at = Some(shellio_core::UnixMillis(1));
        }
        let id = stream.shown(ws(1)).unwrap().id;
        let refusal = stream.run(id, &state).unwrap_err();
        assert_eq!(refusal.reason, "stale");
        assert!(stream.get(id).is_none());
    }

    #[test]
    fn undo_of_targets_already_in_place_is_a_quiet_no_op() {
        let (mut stream, mut state) = (Notifications::default(), world());
        feed(
            &mut stream,
            &mut state,
            1,
            Some(Origin::Interface),
            vec![hide(2, 1)],
        );
        // Проект снова показан галочкой выбора: одиночный показ «Показать» не снимает.
        let show = Change::ProjectPositionSet {
            project: pr(2),
            workspace: ws(1),
            from: None,
            to: Some(2),
        };
        feed(
            &mut stream,
            &mut state,
            2,
            Some(Origin::Interface),
            vec![show],
        );
        let id = stream.shown(ws(1)).unwrap().id;
        assert_eq!(stream.run(id, &state), Ok(None));
        assert!(stream.get(id).is_none());

        // Массовый показ, затем оба скрыты по одному: «Отменить» показа нечего скрывать.
        let show = |n, to| Change::ProjectPositionSet {
            project: pr(n),
            workspace: ws(1),
            from: None,
            to: Some(to),
        };
        feed(
            &mut stream,
            &mut state,
            3,
            Some(Origin::Interface),
            vec![hide(1, 0), hide(3, 1)],
        );
        feed(
            &mut stream,
            &mut state,
            4,
            Some(Origin::Socket),
            vec![show(1, 2), show(3, 3)],
        );
        let shown = stream
            .list(ws(1))
            .find(|item| item.bulk == Some(Bulk::Shown))
            .unwrap()
            .id;
        feed(
            &mut stream,
            &mut state,
            5,
            Some(Origin::Interface),
            vec![hide(1, 1)],
        );
        feed(
            &mut stream,
            &mut state,
            6,
            Some(Origin::Interface),
            vec![hide(3, 1)],
        );
        assert_eq!(stream.run(shown, &state), Ok(None));
        assert!(stream.echoes.is_empty(), "ожидания отклика нет");
    }

    #[test]
    fn post_from_a_view_takes_title_text_and_tone_only() {
        let mut stream = Notifications::default();
        let id = stream
            .post_args(
                ws(1),
                &json!({"title": " Готово ", "text": "Всё", "tone": "ok"}),
            )
            .unwrap();
        let item = stream.get(id).unwrap();
        assert_eq!(
            (item.title.as_str(), item.text.as_str(), item.tone),
            ("Готово", "Всё", Tone::Ok)
        );
        assert!(item.action.is_none());
        assert_eq!(
            stream
                .post_args(ws(1), &json!({"title": "x"}))
                .map(|id| stream.get(id).unwrap().tone),
            Ok(Tone::Info)
        );
        for bad in [
            json!({}),
            json!({"title": "  "}),
            json!({"title": "x", "tone": "loud"}),
            json!({"title": "x", "text": 1}),
            json!({"title": "x", "action": "project.forget"}),
            json!("x"),
        ] {
            assert_eq!(
                stream.post_args(ws(1), &bad).unwrap_err().reason,
                "invalid_args",
                "{bad}"
            );
        }
    }

    #[test]
    fn projects_word_follows_russian_plural() {
        for (count, text) in [
            (1, "1 проект"),
            (2, "2 проекта"),
            (5, "5 проектов"),
            (11, "11 проектов"),
            (21, "21 проект"),
            (104, "104 проекта"),
        ] {
            assert_eq!(projects_word(count), text);
        }
    }

    #[test]
    fn view_reads_the_workspace_stream_in_order_with_slot_and_more() {
        let mut stream = Notifications::default();
        assert_eq!(
            stream.view(7, None),
            NotificationsView {
                pid: 7,
                workspace: None,
                items: Vec::new(),
                shown: None,
                more: 0,
            }
        );
        let acted = stream.post(
            ws(1),
            Draft::new(Tone::Info, "Проект «web» убран из каталога")
                .text("Папки на диске не затронуты.")
                .act("Вернуть проект", Action::Restore { project: pr(1) }),
        );
        let plain = stream.post(ws(1), Draft::new(Tone::Ok, "Проект забыт"));
        stream.post(ws(2), Draft::new(Tone::Wait, "чужой"));
        let view = stream.view(7, Some(ws(1)));
        assert_eq!(view.workspace, Some(ws(1)));
        assert_eq!(
            view.items,
            vec![
                NotificationView {
                    id: acted.0,
                    tone: NotificationTone::Info,
                    title: "Проект «web» убран из каталога".into(),
                    text: "Папки на диске не затронуты.".into(),
                    action: Some("Вернуть проект".into()),
                },
                NotificationView {
                    id: plain.0,
                    tone: NotificationTone::Ok,
                    title: "Проект забыт".into(),
                    text: String::new(),
                    action: None,
                },
            ]
        );
        assert_eq!(view.shown, Some(acted.0));
        assert_eq!(view.more, 1);
        assert_eq!(
            stream.view(7, Some(ws(2))).items[0].tone,
            NotificationTone::Wait
        );
    }

    #[test]
    fn list_rows_are_newest_first_and_resolve_by_row_id() {
        let mut stream = Notifications::default();
        let acted = stream.post(
            ws(1),
            Draft::new(Tone::Info, "убран")
                .act("Вернуть проект", Action::Restore { project: pr(1) }),
        );
        let plain = stream.post(
            ws(1),
            Draft::new(Tone::Ok, "забыт").text("Папки на диске не затронуты."),
        );
        let rows = stream.rows(ws(1));
        assert_eq!(
            rows,
            vec![
                ListRow {
                    id: plain,
                    title: "забыт".into(),
                    text: Some("Папки на диске не затронуты.".into()),
                    action: None,
                },
                ListRow {
                    id: acted,
                    title: "убран".into(),
                    text: None,
                    action: Some("Вернуть проект".into()),
                },
            ]
        );
        assert!(stream.rows(ws(2)).is_empty());
        for row in &rows {
            assert_eq!(NotificationId::of_row(&row.id.row_id()), Some(row.id));
        }
        assert_eq!(NotificationId::of_row("toast1"), None);
    }

    #[test]
    fn run_view_names_the_command_or_the_refusal() {
        let (mut stream, mut state) = (Notifications::default(), world());
        feed(
            &mut stream,
            &mut state,
            1,
            Some(Origin::Interface),
            vec![hide(2, 1)],
        );
        let id = stream.shown(ws(1)).unwrap().id;
        let outcome = stream.run(id, &state);
        let view = run_view(7, id, &outcome);
        assert_eq!(view.outcome, NotificationOutcome::Run);
        assert_eq!(view.command.as_deref(), Some("project.show"));
        assert_eq!((view.reason, view.message), (None, None));

        // Уведомления уже нет: отказ с причиной и сообщением, команды нет.
        let outcome = stream.run(id, &state);
        let view = run_view(7, id, &outcome);
        assert_eq!(view.outcome, NotificationOutcome::Refused);
        assert_eq!(view.command, None);
        assert_eq!(view.reason.as_deref(), Some("stale"));
        assert_eq!(view.message.as_deref(), Some("Уведомления уже нет"));

        // Цели уже на месте: команды нет, отказа нет.
        let plain = stream.post(
            ws(1),
            Draft::new(Tone::Info, "скрыт").act(
                "Показать",
                Action::Unhide {
                    slots: vec![ListSlot {
                        project: pr(1),
                        workspace: ws(1),
                        position: 0,
                    }],
                },
            ),
        );
        let outcome = stream.run(plain, &state);
        assert_eq!(outcome, Ok(None));
        assert_eq!(
            run_view(7, plain, &outcome).outcome,
            NotificationOutcome::InPlace
        );
        assert_eq!(
            run_view(7, plain, &Err(no_core())).reason.as_deref(),
            Some("no_core")
        );
    }

    /// Сигнал другого воркспейса — не уведомление (ADR-0025, «Сигналы между воркспейсами»):
    /// пересчёт причин ни в активном, ни в другом воркспейсе ничего не пишет.
    #[test]
    fn a_cause_in_another_workspace_leaves_the_stream_quiet() {
        let mut stream = Notifications::default();
        let mut state = world();
        for origin in [Some(Origin::Socket), None] {
            feed(
                &mut stream,
                &mut state,
                1,
                origin,
                vec![Change::CausesChanged {}],
            );
        }
        assert!(stream.is_empty());
        assert!(stream.rows(ws(1)).is_empty());
        assert!(stream.rows(ws(2)).is_empty());
    }
}
