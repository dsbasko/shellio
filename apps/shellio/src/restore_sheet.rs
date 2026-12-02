//! «Вернуть и открыть» (`S.projRestorePrompt` прототипа, `prototype/js/core/projects.js`):
//! открытие убранного проекта или его рабочей области сначала предлагает вернуть проект (ADR-0025,
//! «Уточнено в P1.7 (планирование): навигатор», «Формы каталога»). Модель без интерфейса: состав
//! sheet, проверка по зеркалу в момент нажатия и две команды по порядку — тихий возврат, затем
//! открытие.

use shellio_core::{Command, ProjectId, State, TreeScope, WorkbenchId, WorkspaceId};

use crate::notifications::{Notifications, Run};

/// Ключ сверки sheet.
pub const CK: &str = "sheet";
/// Значок шапки.
pub const ICON: &str = "folder";
/// Ширина sheet (`width: 440`).
pub const WIDTH: f64 = 440.0;
/// Подзаголовок без сессий (сессии — P2.1).
pub const SUB: &str = "Чтобы открыть его, верните проект.";
/// Номер кнопки «Отменить».
pub const CANCEL: usize = 0;
/// Номер кнопки «Вернуть и открыть».
pub const CONFIRM: usize = 1;

/// Что открывается после возврата.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// Проект: его последняя рабочая область (`project.open`).
    Project,
    /// Названная рабочая область проекта (`workbench.open`).
    Workbench(WorkbenchId),
}

/// Кнопка подвала.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub title: &'static str,
    pub primary: bool,
    pub key: &'static str,
}

/// Что показывает sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub title: String,
    pub sub: &'static str,
    pub buttons: [Button; 2],
}

/// Шаг после нажатия «Вернуть и открыть».
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Вернуть молча, затем открыть ([`RestorePrompt::open`]).
    Restore(Run),
    /// Проект уже вернули: только открыть.
    Open(Command, TreeScope),
}

/// Отказ: проекта или его воркспейса больше нет.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gone;

impl Gone {
    /// Сообщение строки статуса.
    #[must_use]
    pub const fn message(self) -> &'static str {
        "Проекта больше нет"
    }
}

/// Открытый sheet «Вернуть и открыть».
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestorePrompt {
    project: ProjectId,
    workspace: WorkspaceId,
    then: Then,
}

impl RestorePrompt {
    /// Sheet для убранного проекта `project` живого воркспейса. `None` — проект не убран: его
    /// открывают сразу; проекта или воркспейса нет — открывать нечего.
    #[must_use]
    pub fn start(state: &State, project: ProjectId, then: Then) -> Option<Self> {
        let record = state.projects.get(&project)?;
        state.live_workspace(record.workspace)?;
        record.is_removed().then_some(Self {
            project,
            workspace: record.workspace,
            then,
        })
    }

    /// Sheet для открытия `command` из интерфейса: `project.open` убранного проекта или
    /// `workbench.open` рабочей области убранного проекта (`openProject` и `openWb` прототипа).
    /// `None` — команда открывает сразу или ничего не открывает.
    #[must_use]
    pub fn wanted(state: &State, command: &Command) -> Option<Self> {
        match command {
            Command::ProjectOpen { project } => Self::start(state, *project, Then::Project),
            Command::WorkbenchOpen { workbench } => {
                let project = state.workbenches.get(workbench)?.project;
                Self::start(state, project, Then::Workbench(*workbench))
            }
            _ => None,
        }
    }

    #[must_use]
    pub const fn project(&self) -> ProjectId {
        self.project
    }

    #[must_use]
    pub const fn then(&self) -> Then {
        self.then
    }

    /// Состав sheet по зеркалу. `None` — проекта больше нет.
    #[must_use]
    pub fn face(&self, state: &State) -> Option<Face> {
        let record = state.projects.get(&self.project)?;
        Some(Face {
            title: format!("Проект «{}» убран из каталога", record.title.as_str()),
            sub: SUB,
            buttons: [
                Button {
                    title: "Отменить",
                    primary: false,
                    key: "Esc",
                },
                Button {
                    title: "Вернуть и открыть",
                    primary: true,
                    key: "Enter",
                },
            ],
        })
    }

    /// «Вернуть и открыть», проверенное по зеркалу в момент нажатия. Возврат идёт в воркспейсе
    /// проекта без уведомления.
    pub fn confirm(&self, state: &State, notifications: &mut Notifications) -> Result<Step, Gone> {
        let record = state.projects.get(&self.project).ok_or(Gone)?;
        if record.workspace != self.workspace || state.live_workspace(self.workspace).is_none() {
            return Err(Gone);
        }
        if !record.is_removed() {
            let (command, scope) = self.open();
            return Ok(Step::Open(command, scope));
        }
        Ok(Step::Restore(
            notifications.quiet_restore(self.workspace, self.project),
        ))
    }

    /// Открытие после возврата: в области всех воркспейсов, как открытие из интерфейса.
    #[must_use]
    pub fn open(&self) -> (Command, TreeScope) {
        let command = match self.then {
            Then::Project => Command::ProjectOpen {
                project: self.project,
            },
            Then::Workbench(workbench) => Command::WorkbenchOpen { workbench },
        };
        (command, TreeScope::All)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;
    use shellio_core::{Project, Title, UnixMillis, Workbench, Workspace};

    use super::*;

    fn ws(n: u8) -> WorkspaceId {
        serde_json::from_value(json!(format!("00000000-0000-0000-0000-0000000000a{n}"))).unwrap()
    }

    fn pr(n: u8) -> ProjectId {
        serde_json::from_value(json!(format!("00000000-0000-0000-0000-0000000000b{n}"))).unwrap()
    }

    fn wb(n: u8) -> WorkbenchId {
        serde_json::from_value(json!(format!("00000000-0000-0000-0000-0000000000c{n}"))).unwrap()
    }

    /// «Работа» с убранным `orbit` и живым `atlas`.
    fn state() -> State {
        let project = |n, title: &str, removed_at| Project {
            id: pr(n),
            workspace: ws(1),
            title: Title::new(title).unwrap(),
            list_position: None,
            removed_at,
            last_opened_at: None,
            last_workbench: None,
        };
        State {
            workspaces: BTreeMap::from([(
                ws(1),
                Workspace {
                    id: ws(1),
                    title: Title::new("Работа").unwrap(),
                    position: 0,
                    last_workbench: None,
                    deleted_at: None,
                },
            )]),
            projects: BTreeMap::from([
                (pr(1), project(1, "orbit", Some(UnixMillis(3)))),
                (pr(2), project(2, "atlas", None)),
            ]),
            ..State::default()
        }
    }

    #[test]
    fn only_a_removed_project_of_a_live_workspace_asks_first() {
        let mut state = state();
        assert!(RestorePrompt::start(&state, pr(2), Then::Project).is_none());
        assert!(RestorePrompt::start(&state, pr(9), Then::Project).is_none());
        let prompt = RestorePrompt::start(&state, pr(1), Then::Project).unwrap();
        assert_eq!(prompt.project(), pr(1));
        state.workspaces.get_mut(&ws(1)).unwrap().deleted_at = Some(UnixMillis(5));
        assert!(
            RestorePrompt::start(&state, pr(1), Then::Project).is_none(),
            "проект удалённого воркспейса возвращает воркспейс, а не sheet"
        );
    }

    #[test]
    fn opening_a_removed_project_or_its_workbench_asks_first() {
        let mut state = state();
        state.workbenches.insert(
            wb(1),
            Workbench {
                id: wb(1),
                project: pr(1),
                title: Title::new("main").unwrap(),
                position: 0,
            },
        );
        state.workbenches.insert(
            wb(2),
            Workbench {
                id: wb(2),
                project: pr(2),
                title: Title::new("main").unwrap(),
                position: 0,
            },
        );
        let wanted =
            |command| RestorePrompt::wanted(&state, &command).map(|p| (p.project(), p.then()));
        assert_eq!(
            wanted(Command::ProjectOpen { project: pr(1) }),
            Some((pr(1), Then::Project))
        );
        assert_eq!(
            wanted(Command::WorkbenchOpen { workbench: wb(1) }),
            Some((pr(1), Then::Workbench(wb(1))))
        );
        assert_eq!(wanted(Command::ProjectOpen { project: pr(2) }), None);
        assert_eq!(wanted(Command::WorkbenchOpen { workbench: wb(2) }), None);
        assert_eq!(wanted(Command::WorkbenchOpen { workbench: wb(9) }), None);
        assert_eq!(
            wanted(Command::ProjectRestore {
                projects: vec![pr(1)],
                preview: false
            }),
            None
        );
    }

    #[test]
    fn face_follows_proj_restore_prompt() {
        let state = state();
        let face = RestorePrompt::start(&state, pr(1), Then::Project)
            .unwrap()
            .face(&state)
            .unwrap();
        assert_eq!(face.title, "Проект «orbit» убран из каталога");
        assert_eq!(face.sub, SUB);
        assert_eq!(
            face.buttons
                .iter()
                .map(|button| (button.title, button.primary, button.key))
                .collect::<Vec<_>>(),
            [
                ("Отменить", false, "Esc"),
                ("Вернуть и открыть", true, "Enter")
            ]
        );
    }

    #[test]
    fn confirm_restores_quietly_then_opens() {
        let mut state = state();
        let mut notifications = Notifications::default();
        let prompt = RestorePrompt::start(&state, pr(1), Then::Workbench(wb(1))).unwrap();
        let Ok(Step::Restore(run)) = prompt.confirm(&state, &mut notifications) else {
            panic!("ожидался возврат");
        };
        assert_eq!(
            run.command,
            Command::ProjectRestore {
                projects: vec![pr(1)],
                preview: false
            }
        );
        assert_eq!(run.scope, TreeScope::Workspace(ws(1)));
        assert!(run.echo.is_some(), "возврат без уведомления");
        assert_eq!(
            prompt.open(),
            (Command::WorkbenchOpen { workbench: wb(1) }, TreeScope::All)
        );

        // Проект вернули до нажатия: остаётся открыть.
        let project = RestorePrompt::start(&state, pr(1), Then::Project).unwrap();
        state.projects.get_mut(&pr(1)).unwrap().removed_at = None;
        assert_eq!(
            project.confirm(&state, &mut notifications),
            Ok(Step::Open(
                Command::ProjectOpen { project: pr(1) },
                TreeScope::All
            ))
        );
        state.projects.remove(&pr(1));
        assert_eq!(project.confirm(&state, &mut notifications), Err(Gone));
    }
}
