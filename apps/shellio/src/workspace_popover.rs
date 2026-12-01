//! Поповер воркспейса (правило плана «Поповер воркспейса», `S.wsPopover` прототипа,
//! `prototype/js/core/projects.js`): строки воркспейсов по `(position, id)` с отметкой активного,
//! числом проектов и номером `⌘<n>`, затем действия воркспейса. Модель без интерфейса: строки
//! строятся из зеркала, выбор строки проверяется по зеркалу в момент нажатия.
//!
//! Поповер привязан к воркспейсу, в котором открыт: строка поповера, открытого в другом
//! воркспейсе, ничего не меняет (действие из устаревшего поповера).

use shellio_core::{State, WorkspaceId};

use crate::notifications::projects_word;

/// Ключ сверки поповера воркспейса.
pub const CK: &str = "chrome.workspace.popover";
/// Заголовок поповера (`title` прототипа).
pub const TITLE: &str = "Воркспейсы";
/// Ширина поповера (`width: 300` прототипа).
pub const WIDTH: f64 = 300.0;
/// Сколько воркспейсов получают номер `⌘<n>`: `Cmd-1`…`Cmd-9`.
const NUMBERED: usize = 9;

/// Префикс id строки воркспейса.
const WORKSPACE_ROW: &str = "ws.";
/// Id строк действий в порядке прототипа.
const SWITCHER_ROW: &str = "sw";
const NEW_ROW: &str = "new";
const EDIT_ROW: &str = "edit";
const MANAGE_ROW: &str = "cat";

/// Строка поповера.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub title: String,
    pub sub: Option<String>,
    pub trail: Option<String>,
    /// Строка активного воркспейса: отметка слева.
    pub current: bool,
    /// Строку ведёт курсор и нажимает щелчок.
    pub action: bool,
}

/// Строки поповера, открытого в воркспейсе `opened`. Пусто — воркспейса `opened` нет.
///
/// «Проект и рабочая область…» ждёт переключателя (`workbench.switcher`, этап 11): до него строка
/// видна без действия.
#[must_use]
pub fn lines(state: &State, opened: WorkspaceId) -> Vec<Line> {
    let workspaces = state.workspaces_in_order();
    let Some(current) = workspaces.iter().find(|workspace| workspace.id == opened) else {
        return Vec::new();
    };
    let edit = format!("Изменить «{}»…", current.title.as_str());
    let mut lines: Vec<Line> = workspaces
        .iter()
        .enumerate()
        .map(|(at, workspace)| Line {
            id: format!("{WORKSPACE_ROW}{}", workspace.id),
            title: workspace.title.as_str().to_owned(),
            sub: Some(projects_word(live_projects(state, workspace.id))),
            trail: (at < NUMBERED).then(|| format!("⌘{}", at + 1)),
            current: workspace.id == opened,
            action: true,
        })
        .collect();
    for (id, title, key, action) in [
        (SWITCHER_ROW, "Проект и рабочая область…", "s", false),
        (NEW_ROW, "Новый воркспейс", "n", true),
        (EDIT_ROW, edit.as_str(), "e", true),
        (MANAGE_ROW, "Управление проектами…", "c", true),
    ] {
        lines.push(Line {
            id: id.to_owned(),
            title: title.to_owned(),
            sub: None,
            trail: Some(key.to_owned()),
            current: false,
            action,
        });
    }
    lines
}

/// Проекты воркспейса без убранных: число строки воркспейса (`projWord` прототипа).
fn live_projects(state: &State, workspace: WorkspaceId) -> usize {
    state
        .projects
        .values()
        .filter(|project| project.workspace == workspace && !project.is_removed())
        .count()
}

/// Что делает выбранная строка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Сделать воркспейс активным: `window.focus_workspace`.
    Focus(WorkspaceId),
    /// Строка уже активного воркспейса: поповер закрывается без команды.
    Current,
    /// «Управление проектами…»: действие `projects.manage`.
    Manage,
    /// «Новый воркспейс»: форма создания.
    New,
    /// «Изменить «X»…»: форма воркспейса `X`, в котором открыт поповер.
    Edit(WorkspaceId),
}

/// Почему строка ничего не делает.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Активный воркспейс сменился с открытия поповера.
    Stale,
    /// Воркспейса строки больше нет.
    Gone,
    /// Строка без действия или чужой id.
    NoAction,
}

impl Refused {
    /// Сообщение строки статуса.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Stale => "Поповер устарел: воркспейс уже сменился",
            Self::Gone => "Воркспейса уже нет",
            Self::NoAction => "Действие пока недоступно",
        }
    }
}

/// Строка `row` поповера, открытого в воркспейсе `opened`, по зеркалу `state` в момент нажатия.
pub fn pick(state: &State, opened: WorkspaceId, row: &str) -> Result<Pick, Refused> {
    if state.window.active_workspace != Some(opened) {
        return Err(Refused::Stale);
    }
    if let Some(id) = row.strip_prefix(WORKSPACE_ROW) {
        let workspace: WorkspaceId = id.parse().map_err(|_| Refused::NoAction)?;
        let live = state
            .workspaces
            .get(&workspace)
            .is_some_and(|workspace| !workspace.is_deleted());
        return match (live, workspace == opened) {
            (false, _) => Err(Refused::Gone),
            (true, true) => Ok(Pick::Current),
            (true, false) => Ok(Pick::Focus(workspace)),
        };
    }
    match row {
        MANAGE_ROW => Ok(Pick::Manage),
        NEW_ROW => Ok(Pick::New),
        EDIT_ROW => Ok(Pick::Edit(opened)),
        _ => Err(Refused::NoAction),
    }
}

#[cfg(test)]
mod tests {
    use shellio_core::{Project, ProjectId, Title, Workspace};

    use super::*;

    fn ws(n: u32) -> WorkspaceId {
        format!("00000000-0000-0000-0000-{n:012}").parse().unwrap()
    }

    fn pr(n: u32) -> ProjectId {
        format!("00000000-0000-0000-0001-{n:012}").parse().unwrap()
    }

    fn workspace(n: u32, title: &str, position: u32) -> Workspace {
        Workspace {
            id: ws(n),
            title: Title::new(title).unwrap(),
            position,
            last_workbench: None,
            deleted_at: None,
        }
    }

    fn project(n: u32, workspace: u32, removed: bool) -> Project {
        Project {
            id: pr(n),
            workspace: ws(workspace),
            title: Title::new(&format!("p{n}")).unwrap(),
            list_position: None,
            removed_at: removed.then_some(shellio_core::UnixMillis(1)),
            last_opened_at: None,
            last_workbench: None,
        }
    }

    /// «Личное» (2) стоит выше «Работы» (1) по позиции, «Песочница» (3) пуста, удалённый (4)
    /// строки не получает; в «Работе» два живых проекта и один убранный.
    fn world() -> State {
        let mut state = State::default();
        for workspace in [
            workspace(1, "Работа", 2),
            workspace(2, "Личное", 1),
            workspace(3, "Песочница", 3),
            Workspace {
                deleted_at: Some(shellio_core::UnixMillis(5)),
                ..workspace(4, "Старое", 0)
            },
        ] {
            state.workspaces.insert(workspace.id, workspace);
        }
        for project in [
            project(1, 1, false),
            project(2, 1, false),
            project(3, 1, true),
            project(4, 2, false),
        ] {
            state.projects.insert(project.id, project);
        }
        state.window.active_workspace = Some(ws(1));
        state
    }

    #[test]
    fn rows_list_workspaces_in_order_then_the_actions() {
        let state = world();
        let lines = lines(&state, ws(1));
        let view: Vec<_> = lines
            .iter()
            .map(|line| {
                (
                    line.title.as_str(),
                    line.sub.as_deref(),
                    line.trail.as_deref(),
                    line.current,
                    line.action,
                )
            })
            .collect();
        assert_eq!(
            view,
            [
                ("Личное", Some("1 проект"), Some("⌘1"), false, true),
                ("Работа", Some("2 проекта"), Some("⌘2"), true, true),
                ("Песочница", Some("0 проектов"), Some("⌘3"), false, true),
                ("Проект и рабочая область…", None, Some("s"), false, false),
                ("Новый воркспейс", None, Some("n"), false, true),
                ("Изменить «Работа»…", None, Some("e"), false, true),
                ("Управление проектами…", None, Some("c"), false, true),
            ]
        );
        assert_eq!(lines[1].id, format!("ws.{}", ws(1)));
        assert!(
            super::lines(&state, ws(4)).is_empty(),
            "удалённый воркспейс"
        );
    }

    #[test]
    fn only_nine_workspaces_get_a_number() {
        let mut state = State::default();
        for n in 1..=10 {
            state
                .workspaces
                .insert(ws(n), workspace(n, &format!("w{n}"), n));
        }
        let lines = lines(&state, ws(1));
        assert_eq!(lines[8].trail.as_deref(), Some("⌘9"));
        assert_eq!(lines[9].title, "w10");
        assert_eq!(lines[9].trail, None);
    }

    #[test]
    fn a_row_switches_once_and_refuses_when_the_popover_is_stale() {
        let mut state = world();
        let row = |n: u32| format!("ws.{}", ws(n));
        assert_eq!(pick(&state, ws(1), &row(2)), Ok(Pick::Focus(ws(2))));
        assert_eq!(pick(&state, ws(1), &row(1)), Ok(Pick::Current));
        assert_eq!(pick(&state, ws(1), "cat"), Ok(Pick::Manage));
        assert_eq!(pick(&state, ws(1), "new"), Ok(Pick::New));
        assert_eq!(pick(&state, ws(1), "edit"), Ok(Pick::Edit(ws(1))));
        for disabled in ["sw", "ws.x", "other"] {
            assert_eq!(
                pick(&state, ws(1), disabled),
                Err(Refused::NoAction),
                "{disabled}"
            );
        }
        assert_eq!(pick(&state, ws(1), &row(4)), Err(Refused::Gone));
        // Активный воркспейс сменился после открытия: ни одна строка его не меняет.
        state.window.active_workspace = Some(ws(2));
        for stale in [
            row(3),
            row(1),
            "cat".to_owned(),
            "new".to_owned(),
            "edit".to_owned(),
        ] {
            assert_eq!(pick(&state, ws(1), &stale), Err(Refused::Stale), "{stale}");
        }
        assert_eq!(pick(&state, ws(2), &row(3)), Ok(Pick::Focus(ws(3))));
    }
}
