//! Поповер воркспейса (правило плана «Поповер воркспейса», `S.wsPopover` прототипа,
//! `prototype/js/core/projects.js`): строки воркспейсов по `(position, id)` с отметкой активного,
//! числом проектов и номером `⌘<n>`, затем за разделителем действия воркспейса со значком и
//! буквой. Клавиши поповера — номер воркспейса `1`–`9` и буквы действий (`onKey` прототипа). Модель без интерфейса: строки
//! строятся из зеркала, выбор строки проверяется по зеркалу в момент нажатия. При включённой
//! настройке внимания строка другого воркспейса несёт его число внимания — разбор числа кнопки
//! (`marks` прототипа, [`crate::attention`]).
//!
//! Поповер привязан к воркспейсу, в котором открыт: строка поповера, открытого в другом
//! воркспейсе, ничего не меняет (действие из устаревшего поповера).

use std::collections::BTreeMap;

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
    /// Плашка клавиши справа: `⌘<n>` воркспейса, буква действия.
    pub key: Option<String>,
    /// Число внимания воркспейса строки; `0` — числа нет.
    pub attention: u32,
    /// Клавиша открытого поповера, которая нажимает строку.
    pub press: Option<String>,
    /// Значок строки действия; у строки воркспейса — место отметки.
    pub icon: Option<&'static str>,
    /// Строка активного воркспейса: отметка слева.
    pub current: bool,
    /// Над строкой разделитель: первая строка действий.
    pub separated: bool,
    /// Строку ведёт курсор и нажимает щелчок.
    pub action: bool,
}

/// Строки поповера, открытого в воркспейсе `opened`, с разбором внимания `marks`. Пусто —
/// воркспейса `opened` нет.
///
/// «Проект и рабочая область…» ждёт переключателя (`workbench.switcher`, этап 11): до него строка
/// видна без действия.
#[must_use]
pub fn lines(state: &State, opened: WorkspaceId, marks: &BTreeMap<WorkspaceId, u32>) -> Vec<Line> {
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
            key: (at < NUMBERED).then(|| format!("⌘{}", at + 1)),
            attention: marks.get(&workspace.id).copied().unwrap_or(0),
            press: (at < NUMBERED).then(|| (at + 1).to_string()),
            icon: None,
            current: workspace.id == opened,
            separated: false,
            action: true,
        })
        .collect();
    for (at, (id, icon, title, key, action)) in [
        (
            SWITCHER_ROW,
            "branch",
            "Проект и рабочая область…",
            "s",
            true,
        ),
        (NEW_ROW, "plus", "Новый воркспейс", "n", true),
        (EDIT_ROW, "gear", edit.as_str(), "e", true),
        (MANAGE_ROW, "grid", "Управление проектами…", "c", true),
    ]
    .into_iter()
    .enumerate()
    {
        lines.push(Line {
            id: id.to_owned(),
            title: title.to_owned(),
            sub: None,
            key: Some(key.to_owned()),
            attention: 0,
            press: Some(key.to_owned()),
            icon: Some(icon),
            current: false,
            separated: at == 0,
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
    /// «Проект и рабочая область…»: действие `workbench.switcher`.
    Switcher,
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
        SWITCHER_ROW => Ok(Pick::Switcher),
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
        let lines = lines(&state, ws(1), &BTreeMap::new());
        let view: Vec<_> = lines
            .iter()
            .map(|line| {
                (
                    line.title.as_str(),
                    line.sub.as_deref(),
                    line.key.as_deref(),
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
                ("Проект и рабочая область…", None, Some("s"), false, true),
                ("Новый воркспейс", None, Some("n"), false, true),
                ("Изменить «Работа»…", None, Some("e"), false, true),
                ("Управление проектами…", None, Some("c"), false, true),
            ]
        );
        let marks: Vec<_> = lines
            .iter()
            .map(|line| (line.press.as_deref(), line.icon, line.separated))
            .collect();
        assert_eq!(
            marks,
            [
                (Some("1"), None, false),
                (Some("2"), None, false),
                (Some("3"), None, false),
                (Some("s"), Some("branch"), true),
                (Some("n"), Some("plus"), false),
                (Some("e"), Some("gear"), false),
                (Some("c"), Some("grid"), false),
            ]
        );
        assert_eq!(lines[1].id, format!("ws.{}", ws(1)));
        assert!(
            super::lines(&state, ws(4), &BTreeMap::new()).is_empty(),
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
        let lines = lines(&state, ws(1), &BTreeMap::new());
        assert_eq!(lines[8].key.as_deref(), Some("⌘9"));
        assert_eq!(lines[8].press.as_deref(), Some("9"));
        assert_eq!(lines[9].title, "w10");
        assert_eq!((&lines[9].key, &lines[9].press), (&None, &None));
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
        assert_eq!(pick(&state, ws(1), "sw"), Ok(Pick::Switcher));
        for disabled in ["ws.x", "other"] {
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

    #[test]
    fn rows_of_other_workspaces_carry_their_attention() {
        let state = world();
        let quiet = lines(&state, ws(1), &BTreeMap::new());
        assert!(
            quiet.iter().all(|line| line.attention == 0),
            "выключено — чисел нет"
        );
        let marks = BTreeMap::from([(ws(2), 2), (ws(3), 1)]);
        let counts: Vec<_> = lines(&state, ws(1), &marks)
            .iter()
            .map(|line| (line.title.clone(), line.attention))
            .collect();
        assert_eq!(
            counts,
            [
                ("Личное".to_owned(), 2),
                ("Работа".to_owned(), 0),
                ("Песочница".to_owned(), 1),
                ("Проект и рабочая область…".to_owned(), 0),
                ("Новый воркспейс".to_owned(), 0),
                ("Изменить «Работа»…".to_owned(), 0),
                ("Управление проектами…".to_owned(), 0),
            ]
        );
    }
}
