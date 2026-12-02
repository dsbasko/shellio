//! Форма новой рабочей области (`S.newWorkbench` прототипа, `prototype/js/core/commands.js`):
//! поле имени в проекте с фокусом, `Enter` — `workbench.create` и затем `workbench.open` новой
//! области с раскладкой по умолчанию. Модель без интерфейса: состав строится из зеркала, действие
//! проверяется по нему в момент нажатия. Worktree и шаблоны — P3.1: форма показывает их
//! недоступными с объяснением.

use shellio_core::{Command, ProjectId, Route, State, Title};

use crate::workspace_form::{Action, Kind};

/// Ключ сверки sheet формы.
pub const CK: &str = "sheet";
/// Значок шапки.
pub const ICON: &str = "grid";
/// Подпись поля имени (`.form-l`).
pub const NAME_LABEL: &str = "Название";
/// Плейсхолдер поля имени.
pub const PLACEHOLDER: &str = "sso-refresh";
/// Заголовок формы.
pub const TITLE: &str = "Новая рабочая область";
/// Ширина формы.
pub const WIDTH: f64 = 480.0;
/// Подпись выбора шаблона.
pub const START_LABEL: &str = "Начать с";
/// Шаблоны: id выбора, название и подпись. Выбран первый: `workbench.create` даёт раскладку по
/// умолчанию с терминалом, остальных шаблонов до P3.1 нет.
pub const TEMPLATES: [(&str, &str, &str); 3] = [
    (
        "template.terminal",
        "Терминал",
        "Один терминал в каталоге проекта. Остальные панели откроются по мере работы",
    ),
    (
        "template.agent",
        "Агент",
        "Агент в центре и панель изменений справа",
    ),
    ("template.review", "Ревью", "Список MR и PR проекта"),
];
/// Объяснение недоступного выбора шаблона (`workbench_templates` сцены прототипа).
pub const TEMPLATES_LATER: &str = "Шаблоны рабочей области появятся позже";
/// Id выбора worktree.
pub const WORKTREE: &str = "worktree";
/// Название и подпись выключенного переключателя worktree: область работает в каталоге проекта.
pub const WORKTREE_TITLE: &str = "Новый worktree";
pub const WORKTREE_SUB: &str = "Работа в каталоге проекта";
/// Объяснение недоступного переключателя worktree (`worktree` сцены прототипа).
pub const WORKTREE_LATER: &str = "Рабочая область в новом worktree появится позже";
/// Сообщение строки статуса, когда проект не открыт.
pub const NO_PROJECT: &str = "Откройте проект, чтобы создать рабочую область";

/// Номер действия «Отменить».
const CANCEL: usize = 0;

/// Состав формы.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub sub: String,
    pub actions: Vec<Action>,
}

/// Проект с фокусом: проект открытой рабочей области активного воркспейса. На Home и в
/// убранном проекте его нет.
#[must_use]
pub fn project_in_focus(state: &State) -> Option<ProjectId> {
    let active = state.live_workspace(state.window.active_workspace?)?.id;
    let Route::Workbench(id) = state.window.route else {
        return None;
    };
    let project = state.live_project(state.live_workbench(id)?.project)?;
    (project.workspace == active).then_some(project.id)
}

/// Состав формы проекта `project` с именем `name` в поле. `None` — проекта больше нет.
#[must_use]
pub fn view(state: &State, project: ProjectId, name: &str) -> Option<View> {
    let project = state.live_project(project)?;
    Some(View {
        sub: format!(
            "В проекте {}. Панели откроются сразу, настройки агента берутся из профиля проекта.",
            project.title.as_str()
        ),
        actions: vec![
            Action {
                title: "Отменить",
                kind: Kind::Plain,
                enabled: true,
                key: Some("Esc"),
            },
            Action {
                title: "Создать",
                kind: Kind::Primary,
                enabled: Title::new(name).is_ok(),
                key: Some("Enter"),
            },
        ],
    })
}

/// Что делает нажатое действие формы.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Run {
    /// «Отменить»: форма закрывается без команды.
    Cancel,
    /// `workbench.create`; форма закрывается до неё, за ответом идёт `workbench.open`.
    Create(Command),
}

/// Почему действие ничего не делает.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Проекта формы больше нет.
    Gone,
    /// Кнопка недоступна в момент нажатия.
    Disabled,
    /// Имя занято областью того же проекта: форма остаётся открытой.
    Taken(String),
}

impl Refused {
    /// Сообщение строки статуса.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::Gone => "Проекта уже нет".to_owned(),
            Self::Disabled => "Действие недоступно".to_owned(),
            Self::Taken(title) => format!("Рабочая область «{title}» уже есть"),
        }
    }
}

/// Действие номер `index` формы проекта `project` с именем `name`, проверенное по зеркалу в
/// момент нажатия.
pub fn run(state: &State, project: ProjectId, name: &str, index: usize) -> Result<Run, Refused> {
    let view = view(state, project, name).ok_or(Refused::Gone)?;
    if index == CANCEL {
        return Ok(Run::Cancel);
    }
    let action = view.actions.get(index).ok_or(Refused::Disabled)?;
    let Ok(title) = Title::new(name) else {
        return Err(Refused::Disabled);
    };
    if !action.enabled {
        return Err(Refused::Disabled);
    }
    if let Some(taken) = state
        .workbenches
        .values()
        .find(|workbench| workbench.project == project && workbench.title.same_name(&title))
    {
        return Err(Refused::Taken(taken.title.as_str().to_owned()));
    }
    Ok(Run::Create(Command::WorkbenchCreate {
        project,
        title: title.as_str().to_owned(),
    }))
}

#[cfg(test)]
mod tests {
    use shellio_core::{Project, UnixMillis, Workbench, WorkbenchId, Workspace, WorkspaceId};

    use super::*;

    fn ws(n: u32) -> WorkspaceId {
        format!("00000000-0000-0000-0000-{n:012}").parse().unwrap()
    }

    fn pr(n: u32) -> ProjectId {
        format!("00000000-0000-0000-0001-{n:012}").parse().unwrap()
    }

    fn wb(n: u32) -> WorkbenchId {
        format!("00000000-0000-0000-0002-{n:012}").parse().unwrap()
    }

    /// «Работа» с проектами `orbit` (области `main`, `feature-sso`) и убранным `old` (область
    /// `legacy`); окно в `orbit` / `main`.
    fn world() -> State {
        let mut state = State::default();
        let workspace = Workspace {
            id: ws(1),
            title: Title::new("Работа").unwrap(),
            position: 0,
            last_workbench: None,
            deleted_at: None,
        };
        state.workspaces.insert(workspace.id, workspace);
        for (n, title, removed) in [(1, "orbit", false), (2, "old", true)] {
            let project = Project {
                id: pr(n),
                workspace: ws(1),
                title: Title::new(title).unwrap(),
                list_position: None,
                removed_at: removed.then_some(UnixMillis(1)),
                last_opened_at: None,
                last_workbench: None,
            };
            state.projects.insert(project.id, project);
        }
        for (n, project, title) in [(1, 1, "main"), (2, 1, "feature-sso"), (3, 2, "legacy")] {
            let workbench = Workbench {
                id: wb(n),
                project: pr(project),
                title: Title::new(title).unwrap(),
                position: n,
            };
            state.workbenches.insert(workbench.id, workbench);
        }
        state.window.active_workspace = Some(ws(1));
        state.window.route = Route::Workbench(wb(1));
        state
    }

    #[test]
    fn project_in_focus_is_the_live_project_of_the_open_workbench() {
        let mut state = world();
        assert_eq!(project_in_focus(&state), Some(pr(1)));
        state.window.route = Route::WorkspaceHome;
        assert_eq!(project_in_focus(&state), None, "Home");
        state.window.route = Route::Workbench(wb(3));
        assert_eq!(project_in_focus(&state), None, "убранный проект");
        state.window.route = Route::Workbench(wb(1));
        state.window.active_workspace = None;
        assert_eq!(project_in_focus(&state), None, "без воркспейса");
    }

    #[test]
    fn create_needs_a_name_and_names_the_project() {
        let state = world();
        let empty = view(&state, pr(1), "  ").unwrap();
        assert_eq!(
            empty.sub,
            "В проекте orbit. Панели откроются сразу, настройки агента берутся из профиля проекта."
        );
        let titles: Vec<_> = empty
            .actions
            .iter()
            .map(|action| (action.title, action.enabled, action.key))
            .collect();
        assert_eq!(
            titles,
            [
                ("Отменить", true, Some("Esc")),
                ("Создать", false, Some("Enter"))
            ]
        );
        assert!(view(&state, pr(1), "review").unwrap().actions[1].enabled);
        assert_eq!(run(&state, pr(1), "", 1), Err(Refused::Disabled));
        assert_eq!(run(&state, pr(1), "", 0), Ok(Run::Cancel));
        assert_eq!(view(&state, pr(2), "x"), None, "убранный проект");
        assert_eq!(run(&state, pr(2), "x", 1), Err(Refused::Gone));
    }

    #[test]
    fn create_runs_workbench_create_and_refuses_a_taken_name() {
        let state = world();
        assert_eq!(
            run(&state, pr(1), "  review ", 1),
            Ok(Run::Create(Command::WorkbenchCreate {
                project: pr(1),
                title: "review".into(),
            }))
        );
        let taken = run(&state, pr(1), "Feature-SSO", 1).unwrap_err();
        assert_eq!(taken, Refused::Taken("feature-sso".into()));
        assert_eq!(taken.message(), "Рабочая область «feature-sso» уже есть");
        // Имя области другого проекта не занято.
        assert!(matches!(
            run(&state, pr(1), "legacy", 1),
            Ok(Run::Create(_))
        ));
    }
}
