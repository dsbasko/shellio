//! Формы каталога (`S.projAdd` прототипа, `prototype/js/core/projects.js`): «Добавить проект» с
//! вкладками «Папки», «Клонировать» и «Найти в папке», итоги поиска в папке с галочками «Показать
//! слева» и предложение для занятого корня. Модель без интерфейса: состав формы строится из
//! зеркала, действие проверяется по нему в момент нажатия, ответ ядра даёт следующий шаг.
//!
//! Решает ядро: папку разрешает и сверяет с корнями каталога `project.add` вне главного потока.
//! Строка папки до добавления — сверка введённого пути с путями корней зеркала, как `classify`
//! прототипа; занятый корень, о котором форма не знала, приходит отказом `root_taken`, и форма
//! показывает предложение по владельцу из зеркала. «Перенести сюда» открывает sheet переноса
//! ([`crate::move_sheet`]) с целью — воркспейсом формы.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use shellio_core::{AddFormTab, Command};
use shellio_core::{
    CommandValue, CoreError, ErrorCode, FolderRefusal, FolderResult, ProjectId, ProjectOpenOutcome,
    State, Title, TreeScope, WorkspaceId,
};

use crate::notifications::projects_word;
use crate::workspace_form::{Action, Kind};

/// Ключ сверки sheet форм.
pub const CK: &str = "sheet";
/// Значок шапки форм.
pub const ICON: &str = "folder";
/// Ширина формы добавления (`width: 600`).
pub const WIDTH: f64 = 600.0;
/// Объяснение недоступного клонирования: подсказка и AX-help (решение владельца, P3.1).
pub const CLONE_HELP: &str = "Клонирование по URL пока не поддерживается";
/// Папка поиска по умолчанию (`root: '~/src'`).
pub const SCAN_ROOT: &str = "~/src";
/// Плейсхолдер поля папок.
pub const PATHS_PLACEHOLDER: &str = "~/src/my-project";

/// Вкладка формы добавления.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Folders,
    Clone,
    Scan,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Folders, Tab::Clone, Tab::Scan];

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Tab::Folders => "Папки",
            Tab::Clone => "Клонировать",
            Tab::Scan => "Найти в папке",
        }
    }

    /// Вкладка открывается: клонирования в P1.7 нет (`capabilities_absent: ["clone"]`).
    #[must_use]
    pub const fn enabled(self) -> bool {
        !matches!(self, Tab::Clone)
    }
}

/// Вкладка действия `project.add_form` из CLI или клавиши окна.
impl From<AddFormTab> for Tab {
    fn from(tab: AddFormTab) -> Self {
        match tab {
            AddFormTab::Folders => Tab::Folders,
            AddFormTab::Scan => Tab::Scan,
        }
    }
}

/// Вкладка намерения `project.add_form` плагина.
impl From<shellio_plugin_api::AddTab> for Tab {
    fn from(tab: shellio_plugin_api::AddTab) -> Self {
        match tab {
            shellio_plugin_api::AddTab::Folders => Tab::Folders,
            shellio_plugin_api::AddTab::Scan => Tab::Scan,
        }
    }
}

/// Сегмент вкладки.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabView {
    pub tab: Tab,
    pub on: bool,
    pub enabled: bool,
    /// Подсказка и AX-help недоступной вкладки.
    pub help: Option<&'static str>,
}

/// Чем занят путь папки (`classify` прототипа).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Свободный путь: станет проектом с этим именем.
    New { title: String },
    /// Проект этого воркспейса, в списке или вне его.
    Here { project: ProjectId, listed: bool },
    /// Убранный проект этого воркспейса: добавление вернёт его.
    Back { project: ProjectId },
    /// Живой проект другого воркспейса.
    Away {
        project: ProjectId,
        workspace: WorkspaceId,
        title: String,
    },
    /// Убранный проект другого воркспейса.
    AwayRemoved {
        project: ProjectId,
        workspace: WorkspaceId,
        title: String,
    },
    /// Проект удалённого воркспейса.
    AwayDeleted {
        project: ProjectId,
        workspace: WorkspaceId,
        title: String,
    },
}

impl Status {
    /// Подпись строки (`.row-s`).
    #[must_use]
    pub fn sub(&self) -> String {
        match self {
            Status::New { title } => format!("Будет добавлен как «{title}»"),
            Status::Here { listed, .. } => format!(
                "Уже есть в этом воркспейсе, {}",
                if *listed {
                    "в списке"
                } else {
                    "вне списка"
                }
            ),
            Status::Back { .. } => "Был убран из каталога. Вернётся прежний проект".to_owned(),
            Status::Away { title, .. } => format!("Занят: воркспейс «{title}»"),
            Status::AwayRemoved { title, .. } => format!("Убран из каталога в «{title}»"),
            Status::AwayDeleted { title, .. } => {
                format!("Принадлежит удалённому воркспейсу «{title}»")
            }
        }
    }

    /// Путь добавляется кнопкой формы: свободный или убранный своего воркспейса.
    #[must_use]
    pub const fn addable(&self) -> bool {
        matches!(self, Status::New { .. } | Status::Back { .. })
    }

    /// Предложения строки слева направо.
    #[must_use]
    pub fn offers(&self) -> Vec<Offer> {
        match *self {
            Status::New { .. } | Status::Back { .. } => Vec::new(),
            Status::Here { project, .. } => vec![Offer::Open(project)],
            Status::Away { project, .. } => {
                vec![Offer::OpenThere(project), Offer::MoveHere(project)]
            }
            Status::AwayRemoved { project, .. } => {
                vec![Offer::RestoreThere(project), Offer::MoveHere(project)]
            }
            Status::AwayDeleted { workspace, .. } => vec![Offer::RestoreWorkspace(workspace)],
        }
    }
}

/// Предложение строки занятого пути.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    /// «Открыть»: проект этого воркспейса.
    Open(ProjectId),
    /// «Открыть там»: проект другого воркспейса, окно уходит за ним.
    OpenThere(ProjectId),
    /// «Вернуть там»: убранный проект другого воркспейса возвращается в своём воркспейсе.
    RestoreThere(ProjectId),
    /// «Вернуть воркспейс»: удалённый воркспейс владельца.
    RestoreWorkspace(WorkspaceId),
    /// «Перенести сюда»: проект другого воркспейса, живой или убранный, переносится в воркспейс
    /// формы через sheet переноса (`moveIt` прототипа).
    MoveHere(ProjectId),
}

/// Что исполняет предложение.
#[derive(Clone, Debug, PartialEq)]
pub enum OfferRun {
    /// Команда ядра в области.
    Core(Command, TreeScope),
    /// Sheet переноса `project` в воркспейс формы `target`.
    Move {
        project: ProjectId,
        target: WorkspaceId,
    },
}

impl Offer {
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Offer::Open(_) => "Открыть",
            Offer::OpenThere(_) => "Открыть там",
            Offer::RestoreThere(_) => "Вернуть там",
            Offer::RestoreWorkspace(_) => "Вернуть воркспейс",
            Offer::MoveHere(_) => "Перенести сюда",
        }
    }

    /// Что исполняет предложение формы воркспейса `workspace`. Команду окно подаёт после
    /// закрытия формы: признак sheet снят и переход в другой воркспейс не держит.
    #[must_use]
    pub fn run(self, workspace: WorkspaceId) -> OfferRun {
        let command = match self {
            Offer::Open(project) | Offer::OpenThere(project) => Command::ProjectOpen { project },
            Offer::RestoreThere(project) => Command::ProjectRestore {
                projects: vec![project],
                preview: false,
            },
            Offer::RestoreWorkspace(workspace) => Command::WorkspaceRestore { workspace },
            Offer::MoveHere(project) => {
                return OfferRun::Move {
                    project,
                    target: workspace,
                };
            }
        };
        OfferRun::Core(command, TreeScope::All)
    }

    /// Форма закрывается до команды: кроме возврата воркспейса, который строку только обновляет
    /// (`backWs` прототипа).
    #[must_use]
    pub const fn closes(self) -> bool {
        !matches!(self, Offer::RestoreWorkspace(_))
    }
}

/// Строка пути: путь, его состояние и предложения.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathRow {
    pub path: PathBuf,
    pub status: Status,
}

/// Состояние пути `path` для воркспейса `workspace` по зеркалу: сверка с путями корней каталога.
#[must_use]
pub fn classify(state: &State, workspace: WorkspaceId, path: &Path) -> Status {
    let owner = state
        .roots
        .values()
        .filter(|root| root.path == path)
        .find_map(|root| state.projects.get(&root.project));
    match owner {
        None => Status::New {
            title: title_for(state, workspace, path),
        },
        Some(owner) => owner_status(state, workspace, owner.id).unwrap_or(Status::New {
            title: title_for(state, workspace, path),
        }),
    }
}

/// Состояние занятого корня по владельцу `project`. `None` — проекта больше нет.
#[must_use]
pub fn owner_status(state: &State, workspace: WorkspaceId, project: ProjectId) -> Option<Status> {
    let owner = state.projects.get(&project)?;
    if owner.workspace == workspace {
        return Some(match owner.is_removed() {
            true => Status::Back { project },
            false => Status::Here {
                project,
                listed: owner.list_position.is_some(),
            },
        });
    }
    let record = state.workspaces.get(&owner.workspace)?;
    let (workspace, title) = (record.id, record.title.as_str().to_owned());
    Some(if record.is_deleted() {
        Status::AwayDeleted {
            project,
            workspace,
            title,
        }
    } else if owner.is_removed() {
        Status::AwayRemoved {
            project,
            workspace,
            title,
        }
    } else {
        Status::Away {
            project,
            workspace,
            title,
        }
    })
}

/// Имя нового проекта по папке — правило ядра (`free_title`, `default_project_title`): последняя
/// часть пути, при занятом живым проектом воркспейса имени — с суффиксом `-2`, `-3`… У
/// `nameFor` прототипа ещё снятие `.git`, оно нужно только адресу клонирования.
#[must_use]
pub fn title_for(state: &State, workspace: WorkspaceId, path: &Path) -> String {
    let base = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("project");
    let taken = |name: &str| {
        let Ok(title) = Title::new(name) else {
            return false;
        };
        state.projects.values().any(|project| {
            project.workspace == workspace
                && !project.is_removed()
                && project.title.same_name(&title)
        })
    };
    if !taken(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|name| !taken(name))
        .unwrap_or_else(|| base.to_owned())
}

/// Папки поля «по одной на строку» (`parsePaths` прототипа): без пробелов по краям и
/// завершающих `/`, без пустых и повторов. `~` в начале — домашний каталог `home`.
#[must_use]
pub fn parse_paths(text: &str, home: Option<&Path>) -> Vec<PathBuf> {
    let mut seen = BTreeSet::new();
    text.lines()
        .map(|line| expand(line.trim(), home))
        .filter(|path| !path.as_os_str().is_empty())
        .filter(|path| seen.insert(path.clone()))
        .collect()
}

/// Путь поля: без завершающих `/` (кроме корня), `~` и `~/…` — от домашнего каталога.
#[must_use]
pub fn expand(raw: &str, home: Option<&Path>) -> PathBuf {
    let trimmed = raw.trim_end_matches('/');
    let raw = if trimmed.is_empty() && raw.starts_with('/') {
        "/"
    } else {
        trimmed
    };
    match (raw.strip_prefix('~'), home) {
        (Some(""), Some(home)) => home.to_path_buf(),
        (Some(rest), Some(home)) if rest.starts_with('/') => home.join(&rest[1..]),
        _ => PathBuf::from(raw),
    }
}

/// Поле папок после выбора в `NSOpenPanel`: выбранные пути дописываются к введённым строкам без
/// повторов.
#[must_use]
pub fn with_chosen(text: &str, chosen: &[PathBuf]) -> String {
    let mut lines: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    for path in chosen {
        let line = path.display().to_string();
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    lines.join("\n")
}

/// Форма добавления: воркспейс открытия, вкладка, поля и идущий поиск.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Add {
    pub workspace: WorkspaceId,
    pub tab: Tab,
    /// Поле «Папки, по одной на строку».
    pub paths: String,
    /// Поле папки поиска.
    pub root: String,
    /// `project.scan` подан и ещё не ответил.
    pub scanning: bool,
    /// `project.add` подан и ещё не ответил: главное действие недоступно.
    pub adding: bool,
}

impl Add {
    /// Форма на вкладке `tab` (`S.projAdd(tab)`). Недоступная вкладка открывает «Папки».
    #[must_use]
    pub fn new(workspace: WorkspaceId, tab: Tab) -> Self {
        Self {
            workspace,
            tab: if tab.enabled() { tab } else { Tab::Folders },
            paths: String::new(),
            root: SCAN_ROOT.to_owned(),
            scanning: false,
            adding: false,
        }
    }
}

/// Кнопка рядом с полем папки поиска: «Найти» или «Отменить поиск».
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Find {
    pub title: &'static str,
    pub enabled: bool,
}

/// Состав формы добавления.
#[derive(Clone, Debug, PartialEq)]
pub struct AddView {
    pub title: String,
    pub width: f64,
    pub tabs: Vec<TabView>,
    /// Подпись поля (`.form-l`).
    pub label: &'static str,
    pub placeholder: &'static str,
    /// Подпись главного действия: `Добавить N проектов` по числу добавляемых путей.
    pub primary: String,
    /// Строки путей вкладки «Папки».
    pub rows: Vec<PathRow>,
    /// Кнопка поиска вкладки «Найти в папке».
    pub find: Option<Find>,
    /// «Выбрать папки…» вкладки «Папки»: системный выбор каталогов.
    pub choose: bool,
    pub actions: Vec<Action>,
}

/// Номер действия «Отменить» во всех формах.
pub const CANCEL: usize = 0;
/// Номер главного действия во всех формах.
pub const PRIMARY: usize = 1;

fn cancel() -> Action {
    Action {
        title: "Отменить",
        kind: Kind::Plain,
        enabled: true,
        key: Some("Esc"),
    }
}

/// Состав формы `form`. `None` — воркспейса формы больше нет.
#[must_use]
pub fn add_view(state: &State, form: &Add, home: Option<&Path>) -> Option<AddView> {
    let workspace = state.live_workspace(form.workspace)?;
    let tabs = Tab::ALL
        .iter()
        .map(|&tab| TabView {
            tab,
            on: tab == form.tab,
            enabled: tab.enabled(),
            help: (!tab.enabled()).then_some(CLONE_HELP),
        })
        .collect();
    let rows = match form.tab {
        Tab::Folders => parse_paths(&form.paths, home)
            .into_iter()
            .map(|path| PathRow {
                status: classify(state, form.workspace, &path),
                path,
            })
            .collect(),
        Tab::Clone | Tab::Scan => Vec::new(),
    };
    let addable = rows.iter().filter(|row| row.status.addable()).count();
    let (label, placeholder) = match form.tab {
        Tab::Folders => ("Папки, по одной на строку", PATHS_PLACEHOLDER),
        Tab::Clone => ("Адрес репозитория", "git@gitlab.com:team/project.git"),
        Tab::Scan => ("Папка", ""),
    };
    let find = (form.tab == Tab::Scan).then(|| match form.scanning {
        true => Find {
            title: "Отменить поиск",
            enabled: true,
        },
        false => Find {
            title: "Найти",
            enabled: !form.root.trim().is_empty(),
        },
    });
    let primary = Action {
        title: match form.tab {
            Tab::Clone => "Клонировать",
            Tab::Folders | Tab::Scan => "Добавить",
        },
        kind: Kind::Primary,
        enabled: form.tab == Tab::Folders && addable > 0 && !form.adding,
        // Клавиши у главного действия формы добавления прототип не рисует: в поле папок `Enter`
        // переводит строку, действие идёт по `Cmd-Enter`.
        key: None,
    };
    Some(AddView {
        title: format!("Добавить проект в «{}»", workspace.title.as_str()),
        width: WIDTH,
        tabs,
        label,
        placeholder,
        primary: match form.tab {
            Tab::Folders => add_title(addable),
            Tab::Clone | Tab::Scan => primary.title.to_owned(),
        },
        rows,
        find,
        choose: form.tab == Tab::Folders,
        actions: vec![cancel(), primary],
    })
}

/// Подпись главного действия вкладки «Папки» по числу добавляемых путей (`Добавить N проектов`).
#[must_use]
pub fn add_title(addable: usize) -> String {
    match addable {
        0 | 1 => "Добавить".to_owned(),
        n => format!("Добавить {}", projects_word(n)),
    }
}

/// Почему действие формы ничего не делает.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Воркспейса формы больше нет.
    Gone,
    /// Кнопка недоступна в момент нажатия.
    Disabled,
    /// Состояние пути сменилось: предложения больше нет.
    Changed,
}

impl Refused {
    /// Сообщение строки статуса.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Gone => "Воркспейса уже нет",
            Self::Disabled => "Действие недоступно",
            Self::Changed => "Папка уже в другом состоянии",
        }
    }
}

/// Что делает нажатое действие формы.
#[derive(Clone, Debug, PartialEq)]
pub enum Run {
    /// Форма закрывается без команды; идущий поиск отменяется.
    Cancel,
    /// Команда ядра в области `scope`; ответ разбирает [`add_reply`] или [`scan_reply`].
    Command { command: Command, scope: TreeScope },
    /// «Отменить поиск»: поданный `project.scan` отменяется, форма остаётся.
    CancelScan,
}

/// Действие номер `index` формы добавления, проверенное по зеркалу в момент нажатия. Команда
/// идёт в области всех воркспейсов: отказ `root_taken` несёт признаки владельца.
pub fn add_run(
    state: &State,
    form: &Add,
    home: Option<&Path>,
    index: usize,
) -> Result<Run, Refused> {
    let view = add_view(state, form, home).ok_or(Refused::Gone)?;
    if index == CANCEL {
        return Ok(Run::Cancel);
    }
    let action = view.actions.get(index).ok_or(Refused::Disabled)?;
    if !action.enabled {
        return Err(Refused::Disabled);
    }
    let roots: Vec<PathBuf> = view
        .rows
        .into_iter()
        .filter(|row| row.status.addable())
        .map(|row| row.path)
        .collect();
    Ok(Run::Command {
        command: Command::ProjectAdd {
            workspace: form.workspace,
            roots,
            title: None,
        },
        scope: TreeScope::All,
    })
}

/// «Найти» или «Отменить поиск» вкладки «Найти в папке».
pub fn find_run(state: &State, form: &Add, home: Option<&Path>) -> Result<Run, Refused> {
    let view = add_view(state, form, home).ok_or(Refused::Gone)?;
    let find = view.find.ok_or(Refused::Disabled)?;
    if !find.enabled {
        return Err(Refused::Disabled);
    }
    if form.scanning {
        return Ok(Run::CancelScan);
    }
    Ok(Run::Command {
        command: Command::ProjectScan {
            workspace: form.workspace,
            path: expand(form.root.trim(), home),
        },
        scope: TreeScope::All,
    })
}

/// Предложение `offer` строки пути `path`, проверенное по зеркалу в момент нажатия: состояние
/// пути у воркспейса `workspace` всё ещё его предлагает.
pub fn offer_run(
    state: &State,
    workspace: WorkspaceId,
    row: &PathRow,
    offer: Offer,
) -> Result<OfferRun, Refused> {
    state.live_workspace(workspace).ok_or(Refused::Gone)?;
    let project = match row.status {
        Status::New { .. } => return Err(Refused::Changed),
        Status::Here { project, .. }
        | Status::Back { project }
        | Status::Away { project, .. }
        | Status::AwayRemoved { project, .. }
        | Status::AwayDeleted { project, .. } => project,
    };
    let now = owner_status(state, workspace, project).ok_or(Refused::Changed)?;
    if !now.offers().contains(&offer) {
        return Err(Refused::Changed);
    }
    // Возврат — в воркспейсе владельца, как действие «Вернуть проект» уведомления.
    Ok(match (offer.run(workspace), now) {
        (OfferRun::Core(command, _), Status::AwayRemoved { workspace, .. }) => {
            OfferRun::Core(command, TreeScope::Workspace(workspace))
        }
        (run, _) => run,
    })
}

/// Следующий шаг после ответа ядра.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    /// Одна явно добавленная папка открывается (`project.open`).
    Open(ProjectId),
    /// Несколько добавлены без открытия: уведомление с числом.
    Added { count: usize, restored: usize },
    /// Занятые пути: форма предложений по владельцам.
    Taken(Taken),
    /// Итоги поиска в папке.
    Scanned(Results),
    /// Папки проекта нет (`folder_missing`): уведомление с «Убрать из каталога».
    Missing(ProjectId),
    /// Проект открыт: формы нет.
    Opened,
    /// Отказ: сообщение строки статуса.
    Refused(String),
}

/// Форма предложений для занятых корней.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    pub workspace: WorkspaceId,
    /// Занятые пути и владельцы по ответу ядра.
    pub paths: Vec<(PathBuf, ProjectId)>,
    /// Пути, отказанные другим кодом, и причина.
    pub failed: Vec<(PathBuf, String)>,
    /// Добавленные той же командой.
    pub added: usize,
}

/// Владелец корня из отказа `root_taken`.
#[must_use]
pub fn taken_owner(error: &CoreError) -> Option<ProjectId> {
    if error.code() != ErrorCode::RootTaken {
        return None;
    }
    error.detail_str("project")?.parse().ok()
}

/// Ответ `project.add` формы добавления по папкам `roots` воркспейса `workspace`.
#[must_use]
pub fn add_reply(
    workspace: WorkspaceId,
    roots: &[PathBuf],
    reply: Result<&CommandValue, &CoreError>,
) -> Next {
    match reply {
        Ok(CommandValue::Project { project, .. }) => Next::Open(*project),
        Ok(CommandValue::Added { added }) => {
            let (mut taken, mut failed) = (Vec::new(), Vec::new());
            let (mut count, mut restored) = (0, 0);
            for result in added {
                match result {
                    FolderResult::Added(folder) => {
                        count += 1;
                        restored += usize::from(folder.restored);
                    }
                    FolderResult::Refused(FolderRefusal { path, error }) => {
                        match taken_owner(error) {
                            Some(owner) => taken.push((path.clone(), owner)),
                            None => failed.push((path.clone(), error.message().to_owned())),
                        }
                    }
                }
            }
            // Отказ любой папки показывается строкой формы: иначе он пропал бы за числом.
            if taken.is_empty() && failed.is_empty() {
                return Next::Added { count, restored };
            }
            Next::Taken(Taken {
                workspace,
                paths: taken,
                failed,
                added: count,
            })
        }
        Ok(_) => Next::Refused("Ядро ответило не так, как ожидалось".to_owned()),
        Err(error) => match (taken_owner(error), roots) {
            (Some(owner), [path]) => Next::Taken(Taken {
                workspace,
                paths: vec![(path.clone(), owner)],
                failed: Vec::new(),
                added: 0,
            }),
            _ => Next::Refused(error.message().to_owned()),
        },
    }
}

/// Ответ `project.open` или `folder.open` папки `path` в области всех воркспейсов: убранный
/// проект другого воркспейса (`choice_required`) и проект удалённого воркспейса
/// (`workspace_deleted`) дают ту же форму предложений, что занятый корень добавления;
/// `folder_missing` — уведомление.
#[must_use]
pub fn open_reply(
    workspace: WorkspaceId,
    path: &Path,
    reply: Result<&CommandValue, &CoreError>,
) -> Next {
    match reply {
        Ok(CommandValue::ProjectOpened {
            project, outcome, ..
        }) => match outcome {
            ProjectOpenOutcome::ChoiceRequired | ProjectOpenOutcome::WorkspaceDeleted => {
                Next::Taken(Taken {
                    workspace,
                    paths: vec![(path.to_path_buf(), *project)],
                    failed: Vec::new(),
                    added: 0,
                })
            }
            ProjectOpenOutcome::FolderMissing => Next::Missing(*project),
            ProjectOpenOutcome::Opened
            | ProjectOpenOutcome::NewWorkbench
            | ProjectOpenOutcome::Created
            | ProjectOpenOutcome::Found
            | ProjectOpenOutcome::Restored
            | ProjectOpenOutcome::OtherWorkspace => Next::Opened,
        },
        Ok(_) => Next::Refused("Ядро ответило не так, как ожидалось".to_owned()),
        Err(error) => Next::Refused(error.message().to_owned()),
    }
}

/// Ответы `folder.open` группы папок воркспейса `workspace` без пути вперёд: занятые пути всех
/// папок — одна форма предложений, иначе вторая форма потерялась бы за первой; проекты без папки —
/// по уведомлению на каждый.
#[must_use]
pub fn open_replies(
    workspace: WorkspaceId,
    folders: &[(PathBuf, CommandValue)],
) -> (Option<Taken>, Vec<ProjectId>) {
    let mut paths = Vec::new();
    let mut missing = Vec::new();
    for (path, value) in folders {
        match open_reply(workspace, path, Ok(value)) {
            Next::Taken(taken) => paths.extend(taken.paths),
            Next::Missing(project) => missing.push(project),
            _ => {}
        }
    }
    let taken = (!paths.is_empty()).then(|| Taken {
        workspace,
        paths,
        failed: Vec::new(),
        added: 0,
    });
    (taken, missing)
}

/// Состав формы предложений: строки занятых путей по зеркалу. `None` — воркспейса формы нет.
#[must_use]
pub fn taken_view(state: &State, taken: &Taken) -> Option<TakenView> {
    let workspace = state.live_workspace(taken.workspace)?;
    let rows = taken
        .paths
        .iter()
        .filter_map(|(path, owner)| {
            Some(PathRow {
                path: path.clone(),
                status: owner_status(state, taken.workspace, *owner)?,
            })
        })
        .collect();
    Some(TakenView {
        title: format!("Добавить проект в «{}»", workspace.title.as_str()),
        width: WIDTH,
        rows,
        failed: taken.failed.clone(),
        note: (taken.added > 0).then(|| format!("Добавлено: {}.", projects_word(taken.added))),
        actions: vec![Action {
            title: "Закрыть",
            kind: Kind::Plain,
            enabled: true,
            key: Some("Esc"),
        }],
    })
}

/// Состав формы предложений.
#[derive(Clone, Debug, PartialEq)]
pub struct TakenView {
    pub title: String,
    pub width: f64,
    pub rows: Vec<PathRow>,
    pub failed: Vec<(PathBuf, String)>,
    pub note: Option<String>,
    pub actions: Vec<Action>,
}

/// Итоги поиска в папке: находки уже зарегистрированы вне списка (`project.scan`), галочки
/// «Показать слева» показывают отмеченные. Итоги стоят на вкладке «Найти в папке» формы
/// добавления, как у прототипа: форма поиска остаётся над строками.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Results {
    pub workspace: WorkspaceId,
    /// Форма добавления, которую итоги заменили: введённая папка поиска и поле папок.
    pub form: Add,
    pub root: PathBuf,
    /// Новые находки по порядку ответа.
    pub found: Vec<(PathBuf, ProjectId)>,
    /// Занятые корни и владельцы.
    pub taken: Vec<(PathBuf, ProjectId)>,
    /// Пути без доступа и причина.
    pub failed: Vec<(PathBuf, String)>,
    pub truncated: bool,
    /// Отмеченные «Показать слева».
    pub show: BTreeSet<ProjectId>,
}

/// Ответ `project.scan` папки `root` воркспейса `workspace`.
#[must_use]
pub fn scan_reply(
    workspace: WorkspaceId,
    root: &Path,
    reply: Result<&CommandValue, &CoreError>,
) -> Next {
    match reply {
        Ok(CommandValue::Scanned {
            registered,
            taken,
            failed,
            truncated,
        }) => Next::Scanned(Results {
            workspace,
            form: Add {
                root: root.display().to_string(),
                ..Add::new(workspace, Tab::Scan)
            },
            root: root.to_path_buf(),
            found: registered
                .iter()
                .map(|folder| (folder.path.clone(), folder.project))
                .collect(),
            taken: taken
                .iter()
                .filter_map(|refusal| Some((refusal.path.clone(), taken_owner(&refusal.error)?)))
                .collect(),
            failed: failed
                .iter()
                .map(|refusal| (refusal.path.clone(), refusal.error.message().to_owned()))
                .collect(),
            truncated: *truncated,
            show: BTreeSet::new(),
        }),
        Ok(_) => Next::Refused("Ядро ответило не так, как ожидалось".to_owned()),
        Err(error) => Next::Refused(error.message().to_owned()),
    }
}

/// Строка находки: проект вне списка и галочка «Показать слева».
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundRow {
    pub path: PathBuf,
    pub project: ProjectId,
    pub title: String,
    /// Проект уже в списке: галочки нет.
    pub listed: bool,
    pub show: bool,
}

/// Состав итогов поиска.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultsView {
    pub title: String,
    pub width: f64,
    /// `Найдено: N репозиториев`, с пометкой предела.
    pub note: String,
    pub found: Vec<FoundRow>,
    pub taken: Vec<PathRow>,
    pub failed: Vec<(PathBuf, String)>,
    /// Подпись главного действия: «Готово» или `Показать N проектов`.
    pub primary: String,
    pub actions: Vec<Action>,
}

/// Число находок по-русски (`repoWord` прототипа).
#[must_use]
pub fn repos_word(count: usize) -> String {
    let (tens, ones) = (count % 100, count % 10);
    let word = if (11..=14).contains(&tens) {
        "репозиториев"
    } else {
        match ones {
            1 => "репозиторий",
            2..=4 => "репозитория",
            _ => "репозиториев",
        }
    };
    format!("{count} {word}")
}

/// Состав итогов по зеркалу: забытые и перенесённые находки строк не получают. `None` —
/// воркспейса формы нет.
#[must_use]
pub fn results_view(state: &State, results: &Results) -> Option<ResultsView> {
    let workspace = state.live_workspace(results.workspace)?;
    let found: Vec<FoundRow> = results
        .found
        .iter()
        .filter_map(|(path, project)| {
            let record = state
                .live_project(*project)
                .filter(|record| record.workspace == results.workspace)?;
            let listed = record.list_position.is_some();
            Some(FoundRow {
                path: path.clone(),
                project: *project,
                title: record.title.as_str().to_owned(),
                listed,
                show: !listed && results.show.contains(project),
            })
        })
        .collect();
    let taken = results
        .taken
        .iter()
        .filter_map(|(path, owner)| {
            Some(PathRow {
                path: path.clone(),
                status: owner_status(state, results.workspace, *owner)?,
            })
        })
        .collect();
    let total = results.found.len() + results.taken.len();
    let mut note = format!("Найдено: {}", repos_word(total));
    if results.truncated {
        note.push_str(". Показаны первые находки: уточните папку");
    }
    let shown = found.iter().filter(|row| row.show).count();
    let primary = Action {
        title: if shown == 0 {
            "Готово"
        } else {
            "Показать"
        },
        kind: Kind::Primary,
        enabled: true,
        key: None,
    };
    Some(ResultsView {
        title: format!("Добавить проект в «{}»", workspace.title.as_str()),
        width: WIDTH,
        note,
        found,
        taken,
        failed: results.failed.clone(),
        primary: results_title(shown),
        actions: vec![cancel(), primary],
    })
}

/// Подпись главного действия итогов: «Готово» или `Показать N проектов`.
#[must_use]
pub fn results_title(shown: usize) -> String {
    match shown {
        0 => "Готово".to_owned(),
        n => format!("Показать {}", projects_word(n)),
    }
}

/// Галочка «Показать слева» находки `project`: переключается, если находка ещё вне списка.
pub fn toggle_show(state: &State, results: &mut Results, project: ProjectId) -> bool {
    let free = state.live_project(project).is_some_and(|record| {
        record.workspace == results.workspace && record.list_position.is_none()
    }) && results.found.iter().any(|(_, found)| *found == project);
    if !free {
        return false;
    }
    if !results.show.remove(&project) {
        results.show.insert(project);
    }
    true
}

/// Главное действие итогов: показ отмеченных находок, которые ещё вне списка
/// (`project.show`). `Ok(None)` — показывать нечего, форма просто закрывается.
pub fn results_run(
    state: &State,
    results: &Results,
    index: usize,
) -> Result<Option<(Command, TreeScope)>, Refused> {
    let view = results_view(state, results).ok_or(Refused::Gone)?;
    if index == CANCEL {
        return Ok(None);
    }
    if index != PRIMARY {
        return Err(Refused::Disabled);
    }
    let projects: Vec<ProjectId> = view
        .found
        .iter()
        .filter(|row| row.show)
        .map(|row| row.project)
        .collect();
    if projects.is_empty() {
        return Ok(None);
    }
    Ok(Some((
        Command::ProjectShow {
            projects,
            restore: None,
        },
        TreeScope::Workspace(results.workspace),
    )))
}

/// Этап открытой формы каталога: окно держит его в ячейке с номером поколения.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Add(Add),
    Taken(Taken),
    Results(Results),
}

impl Stage {
    /// Воркспейс формы.
    #[must_use]
    pub const fn workspace(&self) -> WorkspaceId {
        match self {
            Stage::Add(form) => form.workspace,
            Stage::Taken(taken) => taken.workspace,
            Stage::Results(results) => results.workspace,
        }
    }

    /// Идущий поиск в папке: его отменяет закрытие формы.
    #[must_use]
    pub const fn scanning(&self) -> bool {
        matches!(self, Stage::Add(form) if form.scanning)
    }
}

/// Поле формы: подпись, значение, строки и кнопка справа.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub label: &'static str,
    pub value: String,
    pub placeholder: &'static str,
    /// Больше одной — многострочное поле (`textarea` в три строки).
    pub lines: usize,
    pub button: Option<Find>,
}

/// Строка формы: путь, подпись, предложения или галочка «Показать слева».
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Id строки в намерениях: [`PATH_ROW`], [`FOUND_ROW`] или [`FAILED_ROW`] с путём или проектом.
    pub id: String,
    pub title: String,
    pub sub: Option<String>,
    pub buttons: Vec<&'static str>,
    /// Галочка «Показать слева»: `Some` — есть, значение — отмечена.
    pub show: Option<bool>,
}

/// Кнопка подвала: подпись и доступность. Подпись главного действия — полная (`view.primary`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub title: String,
    pub kind: Kind,
    pub enabled: bool,
    pub key: Option<&'static str>,
}

/// Состав формы любого этапа без интерфейса.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub title: String,
    pub width: f64,
    pub tabs: Vec<TabView>,
    pub field: Option<Field>,
    /// «Выбрать папки…» под полем.
    pub choose: bool,
    pub note: Option<String>,
    pub rows: Vec<Row>,
    pub buttons: Vec<Button>,
}

/// Подпись кнопки системного выбора папок.
pub const CHOOSE: &str = "Выбрать папки…";
/// Подпись галочки находки.
pub const SHOW: &str = "Показать слева";
/// Префикс id строки пути с предложениями.
pub const PATH_ROW: &str = "path:";
/// Префикс id строки находки.
pub const FOUND_ROW: &str = "found:";
/// Префикс id строки пути, отказанного другим кодом.
pub const FAILED_ROW: &str = "failed:";

fn path_row(row: &PathRow) -> Row {
    Row {
        id: format!("{PATH_ROW}{}", row.path.display()),
        title: row.path.display().to_string(),
        sub: Some(row.status.sub()),
        buttons: row
            .status
            .offers()
            .iter()
            .map(|offer| offer.title())
            .collect(),
        show: None,
    }
}

fn failed_row((path, reason): &(PathBuf, String)) -> Row {
    Row {
        id: format!("{FAILED_ROW}{}", path.display()),
        title: path.display().to_string(),
        sub: Some(reason.clone()),
        buttons: Vec::new(),
        show: None,
    }
}

fn buttons(actions: &[Action], primary: &str) -> Vec<Button> {
    actions
        .iter()
        .enumerate()
        .map(|(index, action)| Button {
            title: if index == PRIMARY {
                primary.to_owned()
            } else {
                action.title.to_owned()
            },
            kind: action.kind,
            enabled: action.enabled,
            key: action.key,
        })
        .collect()
}

/// Поле вкладки формы `form` по её составу `view`.
fn add_field(form: &Add, view: &AddView) -> Field {
    Field {
        label: view.label,
        value: match form.tab {
            Tab::Folders => form.paths.clone(),
            Tab::Clone => String::new(),
            Tab::Scan => form.root.clone(),
        },
        placeholder: view.placeholder,
        lines: if form.tab == Tab::Folders { 3 } else { 1 },
        button: view.find.clone(),
    }
}

/// Состав формы этапа `stage` по зеркалу. `None` — воркспейса формы больше нет.
#[must_use]
pub fn view(state: &State, stage: &Stage, home: Option<&Path>) -> Option<View> {
    match stage {
        Stage::Add(form) => {
            let view = add_view(state, form, home)?;
            let field = add_field(form, &view);
            Some(View {
                buttons: buttons(&view.actions, &view.primary),
                title: view.title,
                width: view.width,
                tabs: view.tabs,
                field: Some(field),
                choose: view.choose,
                note: None,
                rows: view.rows.iter().map(path_row).collect(),
            })
        }
        Stage::Taken(taken) => {
            let view = taken_view(state, taken)?;
            let mut rows: Vec<Row> = view.rows.iter().map(path_row).collect();
            rows.extend(view.failed.iter().map(failed_row));
            Some(View {
                buttons: buttons(&view.actions, ""),
                title: view.title,
                width: view.width,
                tabs: Vec::new(),
                field: None,
                choose: false,
                note: view.note,
                rows,
            })
        }
        Stage::Results(results) => {
            let view = results_view(state, results)?;
            let search = add_view(state, &results.form, home)?;
            let mut rows: Vec<Row> = view
                .found
                .iter()
                .map(|found| Row {
                    id: format!("{FOUND_ROW}{}", found.project),
                    title: found.path.display().to_string(),
                    sub: Some(format!("Добавлен как «{}»", found.title)),
                    buttons: Vec::new(),
                    show: (!found.listed).then_some(found.show),
                })
                .collect();
            rows.extend(view.taken.iter().map(path_row));
            rows.extend(view.failed.iter().map(failed_row));
            Some(View {
                buttons: buttons(&view.actions, &view.primary),
                title: view.title,
                width: view.width,
                field: Some(add_field(&results.form, &search)),
                tabs: search.tabs,
                choose: false,
                note: Some(view.note),
                rows,
            })
        }
    }
}

/// Текст поля формы изменён: папки или папка поиска по вкладке. Итоги поиска остаются под
/// изменённой папкой до следующего «Найти». `false` — у этапа поля нет.
pub fn set_text(stage: &mut Stage, text: String) -> bool {
    let form = match stage {
        Stage::Add(form) => form,
        Stage::Results(results) => &mut results.form,
        Stage::Taken(_) => return false,
    };
    match form.tab {
        Tab::Folders => form.paths = text,
        Tab::Scan => form.root = text,
        Tab::Clone => return false,
    }
    true
}

/// Вкладка номер `index`: недоступная, текущая и вкладка во время поиска не переключаются.
/// Другая вкладка итогов поиска возвращает форму добавления с прежними полями, итоги уходят.
pub fn set_tab(stage: &mut Stage, index: usize) -> bool {
    let Some(&tab) = Tab::ALL.get(index) else {
        return false;
    };
    let form = match stage {
        Stage::Add(form) => form,
        Stage::Results(results) => &results.form,
        Stage::Taken(_) => return false,
    };
    if !tab.enabled() || tab == form.tab || form.scanning {
        return false;
    }
    let form = Add {
        tab,
        ..form.clone()
    };
    *stage = Stage::Add(form);
    true
}

/// «Найти» или «Отменить поиск» поля этапа `stage`: кнопка есть у вкладки «Найти в папке» формы
/// добавления и у её итогов.
pub fn field_run(state: &State, stage: &Stage, home: Option<&Path>) -> Result<Run, Refused> {
    match stage {
        Stage::Add(form) => find_run(state, form, home),
        Stage::Results(results) => find_run(state, &results.form, home),
        Stage::Taken(_) => Err(Refused::Disabled),
    }
}

/// Поиск подан: форма поиска ждёт ответа. Повторный поиск из итогов возвращает вкладку «Найти в
/// папке» без прежних находок (`startScan` прототипа), отменённый оставляет её пустой. `false` —
/// у этапа нет вкладки поиска.
pub fn start_scan(stage: &mut Stage) -> bool {
    let form = match stage {
        Stage::Add(form) if form.tab == Tab::Scan => form.clone(),
        Stage::Results(results) => results.form.clone(),
        Stage::Add(_) | Stage::Taken(_) => return false,
    };
    *stage = Stage::Add(Add {
        scanning: true,
        ..form
    });
    true
}

/// Предложение номер `button` строки `row` этапа `stage`, проверенное по зеркалу в момент
/// нажатия: что оно исполняет и закрывает ли оно форму.
pub fn row_offer(
    state: &State,
    stage: &Stage,
    home: Option<&Path>,
    row: &str,
    button: usize,
) -> Result<(Offer, OfferRun), Refused> {
    let workspace = stage.workspace();
    let rows: Vec<PathRow> = match stage {
        Stage::Add(form) => add_view(state, form, home).ok_or(Refused::Gone)?.rows,
        Stage::Taken(taken) => taken_view(state, taken).ok_or(Refused::Gone)?.rows,
        Stage::Results(results) => results_view(state, results).ok_or(Refused::Gone)?.taken,
    };
    let path = row.strip_prefix(PATH_ROW).ok_or(Refused::Changed)?;
    let row = rows
        .iter()
        .find(|candidate| candidate.path == Path::new(path))
        .ok_or(Refused::Changed)?;
    let offer = *row.status.offers().get(button).ok_or(Refused::Changed)?;
    Ok((offer, offer_run(state, workspace, row, offer)?))
}

/// Галочка «Показать слева» строки `row` итогов. `false` — галочки у строки нет.
pub fn toggle_row(state: &State, stage: &mut Stage, row: &str) -> bool {
    let Stage::Results(results) = stage else {
        return false;
    };
    let Some(project) = row
        .strip_prefix(FOUND_ROW)
        .and_then(|id| id.parse::<ProjectId>().ok())
    else {
        return false;
    };
    toggle_show(state, results, project)
}

/// Этап после ответа `project.scan`: итоги вместо формы добавления. Сообщение отказа — `Err`;
/// отказ отменённого поиска молчит (`None`).
pub fn after_scan(stage: &mut Stage, next: Next, cancelled: bool) -> Result<(), Option<String>> {
    if let Stage::Add(form) = stage {
        form.scanning = false;
    }
    match next {
        Next::Scanned(mut results) if !cancelled => {
            if let Stage::Add(form) = stage {
                results.form = form.clone();
            }
            *stage = Stage::Results(results);
            Ok(())
        }
        Next::Refused(message) if !cancelled => Err(Some(message)),
        _ => Err(None),
    }
}

#[cfg(test)]
mod tests {
    use shellio_core::{
        FolderAdded, Project, ProjectRoot, ProjectRootId, RootKey, RootKind, UnixMillis, Workspace,
    };

    use super::*;

    fn ws(n: u32) -> WorkspaceId {
        format!("00000000-0000-0000-0000-{n:012}").parse().unwrap()
    }

    fn pr(n: u32) -> ProjectId {
        format!("00000000-0000-0000-0001-{n:012}").parse().unwrap()
    }

    fn rt(n: u32) -> ProjectRootId {
        format!("00000000-0000-0000-0002-{n:012}").parse().unwrap()
    }

    fn workspace(n: u32, title: &str, deleted: bool) -> Workspace {
        Workspace {
            id: ws(n),
            title: Title::new(title).unwrap(),
            position: n,
            last_workbench: None,
            deleted_at: deleted.then_some(UnixMillis(5)),
        }
    }

    /// «Работа» (1): `api` в списке, `web` вне списка, убранный `old`. «Личное» (2): живой `blog`,
    /// убранный `notes`. Удалённый «Архив» (3): `legacy`.
    fn world() -> State {
        let mut state = State::default();
        for workspace in [
            workspace(1, "Работа", false),
            workspace(2, "Личное", false),
            workspace(3, "Архив", true),
        ] {
            state.workspaces.insert(workspace.id, workspace);
        }
        for (n, space, title, listed, removed) in [
            (1, 1, "api", true, false),
            (2, 1, "web", false, false),
            (3, 1, "old", false, true),
            (4, 2, "blog", true, false),
            (5, 2, "notes", false, true),
            (6, 3, "legacy", false, false),
        ] {
            state.projects.insert(
                pr(n),
                Project {
                    id: pr(n),
                    workspace: ws(space),
                    title: Title::new(title).unwrap(),
                    list_position: listed.then_some(n),
                    removed_at: removed.then_some(UnixMillis(1)),
                    last_opened_at: None,
                    last_workbench: None,
                },
            );
            let path = PathBuf::from(format!("/src/{title}"));
            state.roots.insert(
                rt(n),
                ProjectRoot {
                    id: rt(n),
                    project: pr(n),
                    key: RootKey::new(format!("{}/.git", path.display())),
                    path,
                    kind: RootKind::Git,
                },
            );
        }
        state.window.active_workspace = Some(ws(1));
        state
    }

    fn statuses(view: &AddView) -> Vec<(String, String, Vec<&'static str>)> {
        view.rows
            .iter()
            .map(|row| {
                (
                    row.path.display().to_string(),
                    row.status.sub(),
                    row.status
                        .offers()
                        .iter()
                        .map(|offer| offer.title())
                        .collect(),
                )
            })
            .collect()
    }

    fn taken_error(project: ProjectId, workspace: WorkspaceId) -> CoreError {
        CoreError::root_taken(&RootKey::new("/src/x/.git"), project, workspace)
    }

    #[test]
    fn folders_tab_classifies_each_path_against_the_catalog_roots() {
        let state = world();
        let mut form = Add::new(ws(1), Tab::Folders);
        form.paths =
            "/src/new/\n/src/api\n/src/web\n/src/old\n/src/blog\n/src/notes\n/src/legacy\n\n/src/new"
                .to_owned();
        let view = add_view(&state, &form, None).unwrap();
        assert_eq!(view.title, "Добавить проект в «Работа»");
        assert_eq!(view.width, 600.0);
        assert!(view.choose);
        assert_eq!(view.find, None);
        assert_eq!(
            statuses(&view),
            [
                ("/src/new", "Будет добавлен как «new»", vec![]),
                (
                    "/src/api",
                    "Уже есть в этом воркспейсе, в списке",
                    vec!["Открыть"]
                ),
                (
                    "/src/web",
                    "Уже есть в этом воркспейсе, вне списка",
                    vec!["Открыть"]
                ),
                (
                    "/src/old",
                    "Был убран из каталога. Вернётся прежний проект",
                    vec![]
                ),
                (
                    "/src/blog",
                    "Занят: воркспейс «Личное»",
                    vec!["Открыть там", "Перенести сюда"]
                ),
                (
                    "/src/notes",
                    "Убран из каталога в «Личное»",
                    vec!["Вернуть там", "Перенести сюда"]
                ),
                (
                    "/src/legacy",
                    "Принадлежит удалённому воркспейсу «Архив»",
                    vec!["Вернуть воркспейс"]
                ),
            ]
            .map(|(path, sub, offers)| (path.to_owned(), sub.to_owned(), offers))
        );
        // Добавляются свободный и убранный своего воркспейса, одной командой в области всех.
        assert_eq!(
            add_run(&state, &form, None, PRIMARY),
            Ok(Run::Command {
                command: Command::ProjectAdd {
                    workspace: ws(1),
                    roots: vec!["/src/new".into(), "/src/old".into()],
                    title: None,
                },
                scope: TreeScope::All,
            })
        );
        assert_eq!(view.primary, "Добавить 2 проекта");
        assert_eq!(add_title(2), "Добавить 2 проекта");
        assert_eq!(add_title(1), "Добавить");
    }

    #[test]
    fn add_is_disabled_without_an_addable_path_and_cancel_always_closes() {
        let state = world();
        let mut form = Add::new(ws(1), Tab::Folders);
        let view = add_view(&state, &form, None).unwrap();
        assert_eq!(view.label, "Папки, по одной на строку");
        assert_eq!(view.placeholder, "~/src/my-project");
        assert!(!view.actions[PRIMARY].enabled, "пустое поле");
        form.paths = "/src/api\n/src/blog".to_owned();
        assert_eq!(
            add_run(&state, &form, None, PRIMARY),
            Err(Refused::Disabled),
            "только занятые пути"
        );
        assert_eq!(add_run(&state, &form, None, CANCEL), Ok(Run::Cancel));
        assert_eq!(add_run(&state, &form, None, 9), Err(Refused::Disabled));
        let gone = Add::new(ws(3), Tab::Folders);
        assert_eq!(add_view(&state, &gone, None), None);
        assert_eq!(add_run(&state, &gone, None, CANCEL), Err(Refused::Gone));
    }

    #[test]
    fn clone_tab_is_shown_unavailable_and_never_opens() {
        let state = world();
        let form = Add::new(ws(1), Tab::Clone);
        assert_eq!(
            form.tab,
            Tab::Folders,
            "недоступная вкладка открывает «Папки»"
        );
        let view = add_view(&state, &form, None).unwrap();
        let tabs: Vec<_> = view
            .tabs
            .iter()
            .map(|tab| (tab.tab.title(), tab.on, tab.enabled, tab.help))
            .collect();
        assert_eq!(
            tabs,
            [
                ("Папки", true, true, None),
                ("Клонировать", false, false, Some(CLONE_HELP)),
                ("Найти в папке", false, true, None),
            ]
        );
        // Даже форма, поставленная на вкладку клонирования, ничего не подаёт.
        let forced = Add {
            tab: Tab::Clone,
            ..form
        };
        let view = add_view(&state, &forced, None).unwrap();
        assert!(!view.actions[PRIMARY].enabled);
        assert_eq!(view.actions[PRIMARY].title, "Клонировать");
        assert_eq!(
            add_run(&state, &forced, None, PRIMARY),
            Err(Refused::Disabled)
        );
    }

    #[test]
    fn scan_tab_finds_in_the_expanded_root_and_cancels_a_running_scan() {
        let state = world();
        let home = Path::new("/Users/me");
        let mut form = Add::new(ws(1), Tab::Scan);
        let view = add_view(&state, &form, Some(home)).unwrap();
        assert_eq!(view.label, "Папка");
        assert!(!view.choose);
        assert!(
            !view.actions[PRIMARY].enabled,
            "поиск сам регистрирует находки"
        );
        assert_eq!(
            view.find,
            Some(Find {
                title: "Найти",
                enabled: true
            })
        );
        assert_eq!(
            find_run(&state, &form, Some(home)),
            Ok(Run::Command {
                command: Command::ProjectScan {
                    workspace: ws(1),
                    path: "/Users/me/src".into(),
                },
                scope: TreeScope::All,
            })
        );
        form.scanning = true;
        assert_eq!(
            add_view(&state, &form, Some(home)).unwrap().find,
            Some(Find {
                title: "Отменить поиск",
                enabled: true
            })
        );
        assert_eq!(find_run(&state, &form, Some(home)), Ok(Run::CancelScan));
        form.scanning = false;
        form.root = "  ".to_owned();
        assert_eq!(find_run(&state, &form, Some(home)), Err(Refused::Disabled));
        let folders = Add::new(ws(1), Tab::Folders);
        assert_eq!(find_run(&state, &folders, None), Err(Refused::Disabled));
    }

    #[test]
    fn paths_are_trimmed_deduplicated_and_expanded() {
        let home = Path::new("/Users/me");
        assert_eq!(
            parse_paths(" ~/src/a/ \n~\n/abs//\n\n~/src/a\n/\nrel", Some(home)),
            [
                PathBuf::from("/Users/me/src/a"),
                PathBuf::from("/Users/me"),
                PathBuf::from("/abs"),
                PathBuf::from("/"),
                PathBuf::from("rel"),
            ]
        );
        assert_eq!(expand("~/x", None), PathBuf::from("~/x"), "без домашнего");
        assert_eq!(
            with_chosen("/a\n\n/b", &["/b".into(), "/c".into()]),
            "/a\n/b\n/c"
        );
    }

    #[test]
    fn new_titles_follow_the_prototype_name_rule() {
        let state = world();
        assert_eq!(title_for(&state, ws(1), Path::new("/x/api")), "api-2");
        assert_eq!(title_for(&state, ws(1), Path::new("/x/API")), "API-2");
        // Убранный имени не держит, чужой воркспейс тоже.
        assert_eq!(title_for(&state, ws(1), Path::new("/x/old")), "old");
        assert_eq!(title_for(&state, ws(1), Path::new("/x/blog")), "blog");
        assert_eq!(
            title_for(&state, ws(1), Path::new("/x/tool.git")),
            "tool.git",
            "как в ядре"
        );
        assert_eq!(title_for(&state, ws(1), Path::new("/")), "project");
    }

    #[test]
    fn one_added_folder_opens_and_several_are_only_counted() {
        let one = CommandValue::Project {
            project: pr(9),
            root: rt(9),
            restored: false,
        };
        assert_eq!(
            add_reply(ws(1), &["/src/new".into()], Ok(&one)),
            Next::Open(pr(9))
        );
        let folder = |n: u32, restored: bool| {
            FolderResult::Added(FolderAdded {
                path: format!("/src/{n}").into(),
                project: pr(n),
                root: rt(n),
                restored,
            })
        };
        let many = CommandValue::Added {
            added: vec![folder(7, false), folder(3, true)],
        };
        assert_eq!(
            add_reply(ws(1), &[], Ok(&many)),
            Next::Added {
                count: 2,
                restored: 1
            }
        );
        // Занятый путь среди нескольких — предложение с числом добавленных.
        let mixed = CommandValue::Added {
            added: vec![
                folder(7, false),
                FolderResult::Refused(FolderRefusal {
                    path: "/src/blog".into(),
                    error: taken_error(pr(4), ws(2)),
                }),
            ],
        };
        assert_eq!(
            add_reply(ws(1), &[], Ok(&mixed)),
            Next::Taken(Taken {
                workspace: ws(1),
                paths: vec![("/src/blog".into(), pr(4))],
                failed: Vec::new(),
                added: 1,
            })
        );
        let missing = CoreError::not_found(shellio_core::Entity::Workspace, ws(1));
        let none = CommandValue::Added {
            added: vec![FolderResult::Refused(FolderRefusal {
                path: "/nope".into(),
                error: missing.clone(),
            })],
        };
        // Отказ другого кода — строка формы с причиной, а не только сообщение.
        assert_eq!(
            add_reply(ws(1), &[], Ok(&none)),
            Next::Taken(Taken {
                workspace: ws(1),
                paths: Vec::new(),
                failed: vec![("/nope".into(), missing.message().to_owned())],
                added: 0,
            })
        );
        let partly = CommandValue::Added {
            added: vec![
                folder(7, false),
                FolderResult::Refused(FolderRefusal {
                    path: "/nope".into(),
                    error: missing.clone(),
                }),
            ],
        };
        let Next::Taken(taken) = add_reply(ws(1), &[], Ok(&partly)) else {
            panic!("форма с отказом");
        };
        let view = taken_view(&world(), &taken).unwrap();
        assert_eq!(view.note.as_deref(), Some("Добавлено: 1 проект."));
        assert_eq!(
            view.failed,
            [("/nope".into(), missing.message().to_owned())]
        );
    }

    #[test]
    fn a_taken_single_root_becomes_an_offer_by_the_owner_in_the_mirror() {
        let state = world();
        let error = taken_error(pr(5), ws(2));
        let next = add_reply(ws(1), &["/elsewhere/notes".into()], Err(&error));
        let Next::Taken(taken) = next else {
            panic!("{next:?}");
        };
        let view = taken_view(&state, &taken).unwrap();
        assert_eq!(view.note, None);
        assert_eq!(view.actions.len(), 1);
        let row = &view.rows[0];
        assert_eq!(row.status.sub(), "Убран из каталога в «Личное»");
        assert_eq!(
            row.status.offers(),
            [Offer::RestoreThere(pr(5)), Offer::MoveHere(pr(5))]
        );
        assert_eq!(
            offer_run(&state, ws(1), row, Offer::RestoreThere(pr(5))),
            Ok(OfferRun::Core(
                Command::ProjectRestore {
                    projects: vec![pr(5)],
                    preview: false
                },
                TreeScope::Workspace(ws(2))
            ))
        );
        assert_eq!(
            offer_run(&state, ws(1), row, Offer::MoveHere(pr(5))),
            Ok(OfferRun::Move {
                project: pr(5),
                target: ws(1)
            }),
            "убранный там переносится сюда"
        );
        // Владелец вернулся до нажатия: предложение «Вернуть там» устарело.
        let mut later = state.clone();
        later.projects.get_mut(&pr(5)).unwrap().removed_at = None;
        assert_eq!(
            offer_run(&later, ws(1), row, Offer::RestoreThere(pr(5))),
            Err(Refused::Changed)
        );
        assert_eq!(
            owner_status(&later, ws(1), pr(5)).unwrap().offers(),
            [Offer::OpenThere(pr(5)), Offer::MoveHere(pr(5))]
        );
        // Отказ другого кода предложения не даёт.
        let other = CoreError::not_found(shellio_core::Entity::Workspace, ws(1));
        assert_eq!(
            add_reply(ws(1), &["/x".into()], Err(&other)),
            Next::Refused(other.message().to_owned())
        );
    }

    #[test]
    fn offers_open_there_and_restore_a_deleted_workspace() {
        let state = world();
        let away = PathRow {
            path: "/src/blog".into(),
            status: owner_status(&state, ws(1), pr(4)).unwrap(),
        };
        assert_eq!(
            offer_run(&state, ws(1), &away, Offer::OpenThere(pr(4))),
            Ok(OfferRun::Core(
                Command::ProjectOpen { project: pr(4) },
                TreeScope::All
            ))
        );
        assert!(Offer::OpenThere(pr(4)).closes());
        assert_eq!(
            offer_run(&state, ws(1), &away, Offer::MoveHere(pr(4))),
            Ok(OfferRun::Move {
                project: pr(4),
                target: ws(1)
            })
        );
        assert!(Offer::MoveHere(pr(4)).closes());
        assert_eq!(
            offer_run(&state, ws(1), &away, Offer::RestoreThere(pr(4))),
            Err(Refused::Changed),
            "живому не предлагается возврат"
        );
        let deleted = PathRow {
            path: "/src/legacy".into(),
            status: owner_status(&state, ws(1), pr(6)).unwrap(),
        };
        assert_eq!(
            offer_run(&state, ws(1), &deleted, Offer::RestoreWorkspace(ws(3))),
            Ok(OfferRun::Core(
                Command::WorkspaceRestore { workspace: ws(3) },
                TreeScope::All
            ))
        );
        assert_eq!(
            offer_run(&state, ws(1), &deleted, Offer::MoveHere(pr(6))),
            Err(Refused::Changed),
            "проект удалённого воркспейса не переносится"
        );
        assert!(!Offer::RestoreWorkspace(ws(3)).closes());
        let mut gone = state.clone();
        gone.projects.remove(&pr(6));
        assert_eq!(
            offer_run(&gone, ws(1), &deleted, Offer::RestoreWorkspace(ws(3))),
            Err(Refused::Changed)
        );
        let here = PathRow {
            path: "/src/web".into(),
            status: classify(&state, ws(1), Path::new("/src/web")),
        };
        assert_eq!(
            offer_run(&state, ws(1), &here, Offer::Open(pr(2))),
            Ok(OfferRun::Core(
                Command::ProjectOpen { project: pr(2) },
                TreeScope::All
            ))
        );
        assert_eq!(
            offer_run(&state, ws(3), &here, Offer::Open(pr(2))),
            Err(Refused::Gone)
        );
    }

    fn scanned() -> CommandValue {
        let error = CoreError::not_found(shellio_core::Entity::Workspace, ws(9));
        CommandValue::Scanned {
            registered: vec![
                FolderAdded {
                    path: "/src/web".into(),
                    project: pr(2),
                    root: rt(2),
                    restored: false,
                },
                FolderAdded {
                    path: "/src/api".into(),
                    project: pr(1),
                    root: rt(1),
                    restored: false,
                },
            ],
            taken: vec![FolderRefusal {
                path: "/src/blog".into(),
                error: taken_error(pr(4), ws(2)),
            }],
            failed: vec![FolderRefusal {
                path: "/src/locked".into(),
                error,
            }],
            truncated: false,
        }
    }

    #[test]
    fn scan_results_show_the_checked_finds_with_project_show() {
        let state = world();
        let Next::Scanned(mut results) = scan_reply(ws(1), Path::new("/src"), Ok(&scanned()))
        else {
            panic!("итоги");
        };
        let view = results_view(&state, &results).unwrap();
        assert_eq!(view.note, "Найдено: 3 репозитория");
        assert_eq!(view.failed.len(), 1);
        assert_eq!(
            view.found
                .iter()
                .map(|row| (row.title.as_str(), row.listed, row.show))
                .collect::<Vec<_>>(),
            [("web", false, false), ("api", true, false)]
        );
        assert_eq!(
            view.taken[0].status.offers(),
            [Offer::OpenThere(pr(4)), Offer::MoveHere(pr(4))]
        );
        assert_eq!(view.primary, "Готово");
        assert_eq!(results_run(&state, &results, PRIMARY), Ok(None));
        // Галочка — только у находки вне списка.
        assert!(!toggle_show(&state, &mut results, pr(1)), "уже в списке");
        assert!(!toggle_show(&state, &mut results, pr(4)), "не находка");
        assert!(toggle_show(&state, &mut results, pr(2)));
        let view = results_view(&state, &results).unwrap();
        assert!(view.found[0].show);
        assert_eq!(view.primary, "Показать 1 проект");
        assert_eq!(results_title(1), "Показать 1 проект");
        assert_eq!(
            results_run(&state, &results, PRIMARY),
            Ok(Some((
                Command::ProjectShow {
                    projects: vec![pr(2)],
                    restore: None
                },
                TreeScope::Workspace(ws(1))
            )))
        );
        assert_eq!(results_run(&state, &results, CANCEL), Ok(None));
        // Находка, показанная до нажатия другим путём, повторно не показывается.
        let mut later = state.clone();
        later.projects.get_mut(&pr(2)).unwrap().list_position = Some(9);
        assert_eq!(results_run(&later, &results, PRIMARY), Ok(None));
        assert!(toggle_show(&state, &mut results, pr(2)), "снять галочку");
        assert!(results.show.is_empty());
        assert_eq!(repos_word(1), "1 репозиторий");
        assert_eq!(repos_word(12), "12 репозиториев");
    }

    #[test]
    fn a_cancelled_or_refused_scan_is_a_status_message() {
        let cancelled = CoreError::scan_cancelled();
        assert_eq!(
            scan_reply(ws(1), Path::new("/src"), Err(&cancelled)),
            Next::Refused(cancelled.message().to_owned())
        );
        let Next::Scanned(results) = scan_reply(
            ws(1),
            Path::new("/src"),
            Ok(&CommandValue::Scanned {
                registered: Vec::new(),
                taken: Vec::new(),
                failed: Vec::new(),
                truncated: true,
            }),
        ) else {
            panic!("итоги");
        };
        let view = results_view(&world(), &results).unwrap();
        assert_eq!(
            view.note,
            "Найдено: 0 репозиториев. Показаны первые находки: уточните папку"
        );
        let mut gone = world();
        gone.workspaces.get_mut(&ws(1)).unwrap().deleted_at = Some(UnixMillis(9));
        assert_eq!(results_view(&gone, &results), None);
        assert_eq!(results_run(&gone, &results, PRIMARY), Err(Refused::Gone));
    }

    #[test]
    fn open_outcomes_without_a_route_become_the_offer_or_a_notification() {
        let state = world();
        let opened = |outcome| CommandValue::ProjectOpened {
            project: pr(5),
            workbench: None,
            outcome,
        };
        let path = Path::new("/src/notes");
        let Next::Taken(taken) =
            open_reply(ws(1), path, Ok(&opened(ProjectOpenOutcome::ChoiceRequired)))
        else {
            panic!("предложение");
        };
        let view = taken_view(&state, &taken).unwrap();
        assert_eq!(
            view.rows[0].status.offers(),
            [Offer::RestoreThere(pr(5)), Offer::MoveHere(pr(5))]
        );
        assert!(matches!(
            open_reply(
                ws(1),
                path,
                Ok(&opened(ProjectOpenOutcome::WorkspaceDeleted))
            ),
            Next::Taken(_)
        ));
        assert_eq!(
            open_reply(ws(1), path, Ok(&opened(ProjectOpenOutcome::FolderMissing))),
            Next::Missing(pr(5))
        );
        assert_eq!(
            open_reply(ws(1), path, Ok(&opened(ProjectOpenOutcome::OtherWorkspace))),
            Next::Opened
        );
    }

    #[test]
    fn a_group_of_folders_gives_one_offer_and_a_notification_per_missing_folder() {
        let opened = |project, outcome| CommandValue::ProjectOpened {
            project,
            workbench: None,
            outcome,
        };
        let folders = [
            (
                PathBuf::from("/src/notes"),
                opened(pr(5), ProjectOpenOutcome::ChoiceRequired),
            ),
            (
                PathBuf::from("/src/gone"),
                opened(pr(6), ProjectOpenOutcome::FolderMissing),
            ),
            (
                PathBuf::from("/src/old"),
                opened(pr(7), ProjectOpenOutcome::WorkspaceDeleted),
            ),
            (
                PathBuf::from("/src/open"),
                opened(pr(8), ProjectOpenOutcome::Opened),
            ),
        ];
        let (taken, missing) = open_replies(ws(1), &folders);
        assert_eq!(
            taken,
            Some(Taken {
                workspace: ws(1),
                paths: vec![
                    (PathBuf::from("/src/notes"), pr(5)),
                    (PathBuf::from("/src/old"), pr(7)),
                ],
                failed: Vec::new(),
                added: 0,
            })
        );
        assert_eq!(missing, [pr(6)]);
        assert_eq!(open_replies(ws(1), &folders[3..]), (None, Vec::new()));
    }

    #[test]
    fn the_add_stage_view_carries_the_field_rows_and_the_full_primary_title() {
        let state = world();
        let mut stage = Stage::Add(Add::new(ws(1), Tab::Folders));
        assert!(set_text(
            &mut stage,
            "/src/new\n/src/other\n/src/blog".to_owned()
        ));
        let view = view(&state, &stage, None).unwrap();
        let field = view.field.as_ref().unwrap();
        assert_eq!((field.label, field.lines), ("Папки, по одной на строку", 3));
        assert_eq!(field.value, "/src/new\n/src/other\n/src/blog");
        assert!(view.choose);
        assert_eq!(view.note, None);
        assert_eq!(
            view.buttons
                .iter()
                .map(|button| (button.title.as_str(), button.enabled, button.key))
                .collect::<Vec<_>>(),
            [
                ("Отменить", true, Some("Esc")),
                ("Добавить 2 проекта", true, None)
            ]
        );
        let blog = &view.rows[2];
        assert_eq!(blog.id, "path:/src/blog");
        assert_eq!(blog.buttons, ["Открыть там", "Перенести сюда"]);
        assert_eq!(blog.show, None);
        // Поданное добавление держит главное действие до ответа.
        let Stage::Add(mut form) = stage.clone() else {
            unreachable!()
        };
        form.adding = true;
        let busy = super::view(&state, &Stage::Add(form), None).unwrap();
        assert!(!busy.buttons[PRIMARY].enabled);
        assert_eq!(
            row_offer(&state, &stage, None, "path:/src/blog", 0),
            Ok((
                Offer::OpenThere(pr(4)),
                OfferRun::Core(Command::ProjectOpen { project: pr(4) }, TreeScope::All)
            ))
        );
        assert_eq!(
            row_offer(&state, &stage, None, "path:/src/blog", 1),
            Ok((
                Offer::MoveHere(pr(4)),
                OfferRun::Move {
                    project: pr(4),
                    target: ws(1)
                }
            )),
            "второе предложение — «Перенести сюда»"
        );
        assert_eq!(
            row_offer(&state, &stage, None, "path:/src/blog", 2),
            Err(Refused::Changed),
            "третьего предложения нет"
        );
        assert_eq!(
            row_offer(&state, &stage, None, "path:/src/gone", 0),
            Err(Refused::Changed)
        );
    }

    #[test]
    fn tabs_switch_only_to_an_enabled_other_tab_and_the_text_follows_the_tab() {
        let state = world();
        let mut stage = Stage::Add(Add::new(ws(1), Tab::Folders));
        assert!(!set_tab(&mut stage, 0), "текущая");
        assert!(!set_tab(&mut stage, 1), "клонирование недоступно");
        assert!(!set_tab(&mut stage, 7));
        assert!(set_tab(&mut stage, 2));
        assert!(set_text(&mut stage, "~/work".to_owned()));
        let view = view(&state, &stage, None).unwrap();
        let field = view.field.unwrap();
        assert_eq!(
            (field.label, field.lines, field.value.as_str()),
            ("Папка", 1, "~/work")
        );
        assert_eq!(field.button.map(|find| find.title), Some("Найти"));
        assert!(!view.choose);
        let Stage::Add(form) = &mut stage else {
            unreachable!()
        };
        form.scanning = true;
        assert!(stage.scanning());
        assert!(!set_tab(&mut stage, 0), "во время поиска вкладка стоит");
        let mut taken = Stage::Taken(Taken {
            workspace: ws(1),
            paths: Vec::new(),
            failed: Vec::new(),
            added: 0,
        });
        assert!(!set_text(&mut taken, "x".to_owned()));
        assert!(!set_tab(&mut taken, 2));
    }

    #[test]
    fn scan_results_replace_the_add_stage_and_a_cancelled_scan_is_silent() {
        let state = world();
        let mut form = Add::new(ws(1), Tab::Scan);
        form.scanning = true;
        let mut stage = Stage::Add(form.clone());
        let next = scan_reply(ws(1), Path::new("/src"), Ok(&scanned()));
        assert_eq!(after_scan(&mut stage, next.clone(), false), Ok(()));
        let view = view(&state, &stage, None).unwrap();
        assert_eq!(view.title, "Добавить проект в «Работа»");
        assert_eq!(
            view.buttons[PRIMARY].key, None,
            "без плашки, как у прототипа"
        );
        assert_eq!(view.note.as_deref(), Some("Найдено: 3 репозитория"));
        assert_eq!(
            view.rows
                .iter()
                .map(|row| (row.title.as_str(), row.show, row.buttons.clone()))
                .collect::<Vec<_>>(),
            [
                ("/src/web", Some(false), vec![]),
                ("/src/api", None, vec![]),
                ("/src/blog", None, vec!["Открыть там", "Перенести сюда"]),
                ("/src/locked", None, vec![]),
            ]
        );
        assert_eq!(view.rows[0].sub.as_deref(), Some("Добавлен как «web»"));
        let found = view.rows[0].id.clone();
        assert!(toggle_row(&state, &mut stage, &found));
        assert!(
            !toggle_row(&state, &mut stage, &view.rows[1].id),
            "уже в списке"
        );
        assert!(!toggle_row(&state, &mut stage, "path:/src/blog"));
        let shown = super::view(&state, &stage, None).unwrap();
        assert_eq!(shown.rows[0].show, Some(true));
        assert_eq!(shown.buttons[PRIMARY].title, "Показать 1 проект");
        assert_eq!(
            row_offer(&state, &stage, None, "path:/src/blog", 0).map(|(offer, ..)| offer),
            Ok(Offer::OpenThere(pr(4)))
        );
        // Отменённый поиск итогов не даёт и сообщения тоже.
        let mut cancelled = Stage::Add(form.clone());
        assert_eq!(after_scan(&mut cancelled, next, true), Err(None));
        assert!(!cancelled.scanning());
        let mut refused = Stage::Add(form);
        assert_eq!(
            after_scan(&mut refused, Next::Refused("нет доступа".to_owned()), false),
            Err(Some("нет доступа".to_owned()))
        );
        assert!(matches!(refused, Stage::Add(_)));
    }

    #[test]
    fn scan_results_stand_on_the_scan_tab_under_the_typed_folder() {
        let state = world();
        let home = Path::new("/Users/me");
        let mut form = Add::new(ws(1), Tab::Scan);
        form.paths = "/src/new".to_owned();
        let mut stage = Stage::Add(form);
        assert!(set_text(&mut stage, "~/work".to_owned()));
        assert!(start_scan(&mut stage));
        assert!(stage.scanning());
        let next = scan_reply(ws(1), Path::new("/Users/me/work"), Ok(&scanned()));
        assert_eq!(after_scan(&mut stage, next, false), Ok(()));
        let view = view(&state, &stage, Some(home)).unwrap();
        assert_eq!(
            view.tabs
                .iter()
                .map(|tab| (tab.tab, tab.on, tab.enabled))
                .collect::<Vec<_>>(),
            [
                (Tab::Folders, false, true),
                (Tab::Clone, false, false),
                (Tab::Scan, true, true),
            ]
        );
        assert_eq!(
            view.field,
            Some(Field {
                label: "Папка",
                value: "~/work".to_owned(),
                placeholder: "",
                lines: 1,
                button: Some(Find {
                    title: "Найти",
                    enabled: true
                }),
            }),
            "введённая папка, а не раскрытый путь"
        );
        assert!(!view.choose);
        assert_eq!(view.note.as_deref(), Some("Найдено: 3 репозитория"));
        assert_eq!(view.rows.len(), 4);
        // Правка папки итогов не сбрасывает, их сменяет только следующий поиск.
        assert!(set_text(&mut stage, "~/other".to_owned()));
        let edited = super::view(&state, &stage, Some(home)).unwrap();
        assert_eq!(edited.field.unwrap().value, "~/other");
        assert_eq!(edited.rows.len(), 4);
        assert_eq!(
            field_run(&state, &stage, Some(home)),
            Ok(Run::Command {
                command: Command::ProjectScan {
                    workspace: ws(1),
                    path: "/Users/me/other".into(),
                },
                scope: TreeScope::All,
            })
        );
        // Пустая папка «Найти» не нажимает, итоги остаются.
        let mut blank = stage.clone();
        assert!(set_text(&mut blank, " ".to_owned()));
        assert_eq!(field_run(&state, &blank, None), Err(Refused::Disabled));
        assert!(matches!(blank, Stage::Results(_)));
        let mut taken = Stage::Taken(Taken {
            workspace: ws(1),
            paths: Vec::new(),
            failed: Vec::new(),
            added: 0,
        });
        assert_eq!(field_run(&state, &taken, None), Err(Refused::Disabled));
        assert!(!start_scan(&mut taken));
        assert!(!start_scan(&mut Stage::Add(Add::new(ws(1), Tab::Folders))));
    }

    #[test]
    fn a_repeated_scan_drops_the_old_finds_and_a_tab_returns_to_the_add_form() {
        let state = world();
        let mut form = Add::new(ws(1), Tab::Scan);
        form.paths = "/src/new".to_owned();
        form.root = "/src".to_owned();
        let mut stage = Stage::Add(form.clone());
        let next = scan_reply(ws(1), Path::new("/src"), Ok(&scanned()));
        assert_eq!(after_scan(&mut stage, next.clone(), false), Ok(()));
        // Повторный поиск: та же вкладка в ожидании ответа без прежних находок.
        let mut again = stage.clone();
        assert!(start_scan(&mut again));
        assert_eq!(
            again,
            Stage::Add(Add {
                scanning: true,
                ..form.clone()
            })
        );
        let waiting = view(&state, &again, None).unwrap();
        assert!(waiting.rows.is_empty());
        assert_eq!(
            waiting.field.unwrap().button.map(|find| find.title),
            Some("Отменить поиск")
        );
        assert!(!set_tab(&mut again, 0), "во время поиска вкладка стоит");
        // Отменённый повторный поиск оставляет пустую вкладку поиска.
        assert_eq!(after_scan(&mut again, next, true), Err(None));
        assert_eq!(again, Stage::Add(form.clone()));
        // Вкладки итогов: текущая и недоступная не переключаются, другая — форма добавления.
        assert!(!set_tab(&mut stage, 2), "текущая");
        assert!(!set_tab(&mut stage, 1), "клонирование недоступно");
        assert!(!set_tab(&mut stage, 7));
        assert!(matches!(stage, Stage::Results(_)));
        assert!(set_tab(&mut stage, 0));
        assert_eq!(
            stage,
            Stage::Add(Add {
                tab: Tab::Folders,
                ..form
            })
        );
        let folders = view(&state, &stage, None).unwrap();
        assert_eq!(folders.note, None);
        assert_eq!(
            folders.field.map(|field| field.value),
            Some("/src/new".to_owned()),
            "поле папок прежнее"
        );
    }

    #[test]
    fn the_taken_stage_lists_offers_and_refused_paths_with_one_close_button() {
        let state = world();
        let stage = Stage::Taken(Taken {
            workspace: ws(1),
            paths: vec![("/src/legacy".into(), pr(6))],
            failed: vec![("/nope".into(), "Папки нет".to_owned())],
            added: 2,
        });
        let view = view(&state, &stage, None).unwrap();
        assert_eq!(view.note.as_deref(), Some("Добавлено: 2 проекта."));
        assert_eq!(view.field, None);
        assert_eq!(
            view.rows
                .iter()
                .map(|row| (row.id.as_str(), row.sub.as_deref(), row.buttons.clone()))
                .collect::<Vec<_>>(),
            [
                (
                    "path:/src/legacy",
                    Some("Принадлежит удалённому воркспейсу «Архив»"),
                    vec!["Вернуть воркспейс"]
                ),
                ("failed:/nope", Some("Папки нет"), vec![]),
            ]
        );
        assert_eq!(
            view.buttons
                .iter()
                .map(|button| button.title.as_str())
                .collect::<Vec<_>>(),
            ["Закрыть"]
        );
        let (offer, run) = row_offer(&state, &stage, None, "path:/src/legacy", 0).unwrap();
        assert!(!offer.closes());
        assert_eq!(
            run,
            OfferRun::Core(
                Command::WorkspaceRestore { workspace: ws(3) },
                TreeScope::All
            )
        );
        assert_eq!(stage.workspace(), ws(1));
    }

    /// Вкладки `project.add_form` окна и плагина — «Папки» и «Найти в папке»; клонирования нет.
    #[test]
    fn add_form_tabs_become_the_tabs_of_the_add_form() {
        assert_eq!(Tab::from(AddFormTab::Folders), Tab::Folders);
        assert_eq!(Tab::from(AddFormTab::Scan), Tab::Scan);
        assert_eq!(Tab::from(shellio_plugin_api::AddTab::Folders), Tab::Folders);
        assert_eq!(Tab::from(shellio_plugin_api::AddTab::Scan), Tab::Scan);
    }
}
