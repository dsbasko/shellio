//! Формы воркспейса (`S.wsNew` и `S.wsEdit` прототипа, `prototype/js/core/projects.js`): «Новый
//! воркспейс» и «Воркспейс» — изменить имя, порядок и номер, удалить. Модель без интерфейса:
//! состав формы строится из зеркала и причин, действие проверяется по ним в момент нажатия.
//!
//! Имя проверяется правилом ядра: пустое или занятое неудалённым воркспейсом без учёта регистра
//! кнопку отключает. Удаление держат препятствия `workspace.delete`: последний воркспейс, живые
//! проекты и незавершённая работа убранных.

use std::num::NonZeroU32;

use shellio_core::{Cause, Command, State, Title, WorkspaceId};

use crate::notifications::projects_word;

/// Ключ сверки sheet формы.
pub const CK: &str = "sheet";
/// Значок шапки обеих форм.
pub const ICON: &str = "folder";
/// Подпись поля имени (`.form-l`).
pub const NAME_LABEL: &str = "Название";
/// Подпись строки порядка (`.form-l`).
pub const ORDER_LABEL: &str = "Порядок и номер";

/// Какая форма открыта.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// «Новый воркспейс».
    New,
    /// «Воркспейс»: изменить этот воркспейс.
    Edit(WorkspaceId),
}

/// Вид кнопки подвала (`K.btn` прототипа).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plain,
    Primary,
    Danger,
}

/// Кнопка подвала.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub title: &'static str,
    pub kind: Kind,
    pub enabled: bool,
    /// Клавиша записью keymap.
    pub key: Option<&'static str>,
}

/// Строка порядка формы «Воркспейс»: номер `Cmd-<n>` и доступность «Выше» и «Ниже».
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    /// Место воркспейса среди неудалённых, с единицы.
    pub number: usize,
    pub up: bool,
    pub down: bool,
}

impl Order {
    /// Клавиша номера записью keymap (`K.kbd(\`Cmd-${i + 1}\`)`).
    #[must_use]
    pub fn key(&self) -> String {
        format!("Cmd-{}", self.number)
    }
}

/// Состав формы.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub title: &'static str,
    pub sub: Option<&'static str>,
    pub width: f64,
    /// Плейсхолдер поля имени.
    pub placeholder: &'static str,
    /// Строка порядка; есть только у формы «Воркспейс».
    pub order: Option<Order>,
    /// Примечание под полями (`.add-note`); есть только у формы «Воркспейс».
    pub note: Option<String>,
    pub actions: Vec<Action>,
}

/// Номер действия «Отменить» в обеих формах.
const CANCEL: usize = 0;

/// Состав формы `form` с именем `name` в поле. `None` — воркспейса формы «Воркспейс» больше нет.
#[must_use]
pub fn view(state: &State, causes: &[Cause], form: Form, name: &str) -> Option<View> {
    let cancel = Action {
        title: "Отменить",
        kind: Kind::Plain,
        enabled: true,
        key: Some("Esc"),
    };
    match form {
        Form::New => Some(View {
            title: "Новый воркспейс",
            sub: Some("Проекты, сессии и уведомления воркспейсов не пересекаются."),
            width: 420.0,
            placeholder: "Клиенты",
            order: None,
            note: None,
            actions: vec![
                cancel,
                Action {
                    title: "Создать",
                    kind: Kind::Primary,
                    enabled: free_name(state, name, None).is_some(),
                    key: Some("Enter"),
                },
            ],
        }),
        Form::Edit(workspace) => {
            let order = order(state, workspace)?;
            let blocker = blocker(state, causes, workspace);
            Some(View {
                title: "Воркспейс",
                sub: None,
                width: 440.0,
                placeholder: "",
                order: Some(order),
                note: Some(match &blocker {
                    Some(blocker) => blocker.text(),
                    None => "Убранные проекты удалятся вместе с воркспейсом и вернутся только \
                             вместе с ним."
                        .to_owned(),
                }),
                actions: vec![
                    cancel,
                    Action {
                        title: "Удалить",
                        kind: Kind::Danger,
                        enabled: blocker.is_none(),
                        key: None,
                    },
                    Action {
                        title: "Сохранить",
                        kind: Kind::Primary,
                        enabled: free_name(state, name, Some(workspace)).is_some(),
                        key: Some("Enter"),
                    },
                ],
            })
        }
    }
}

/// Начальное значение поля: пусто у нового, имя воркспейса у изменения.
#[must_use]
pub fn initial_name(state: &State, form: Form) -> Option<String> {
    match form {
        Form::New => Some(String::new()),
        Form::Edit(workspace) => Some(state.live_workspace(workspace)?.title.as_str().to_owned()),
    }
}

/// Имя `raw` годится и не занято неудалённым воркспейсом, кроме `except`.
fn free_name(state: &State, raw: &str, except: Option<WorkspaceId>) -> Option<Title> {
    let title = Title::new(raw).ok()?;
    let taken = state.workspaces.values().any(|other| {
        Some(other.id) != except && !other.is_deleted() && other.title.same_name(&title)
    });
    (!taken).then_some(title)
}

/// Место воркспейса среди неудалённых и доступность сдвигов.
fn order(state: &State, workspace: WorkspaceId) -> Option<Order> {
    let list = state.workspaces_in_order();
    let at = list.iter().position(|other| other.id == workspace)?;
    Some(Order {
        number: at + 1,
        up: at > 0,
        down: at + 1 < list.len(),
    })
}

/// Почему воркспейс нельзя удалить; порядок проверок — порядок примечания прототипа.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Blocker {
    Last,
    Live(usize),
    RemovedBusy(Vec<String>),
}

impl Blocker {
    fn text(&self) -> String {
        match self {
            Self::Last => "Последний воркспейс удалить нельзя.".to_owned(),
            Self::Live(count) => {
                format!("Сначала перенесите или уберите {}.", projects_word(*count))
            }
            Self::RemovedBusy(titles) => format!(
                "У убранных проектов есть незавершённая работа: {}.",
                titles.join(", ")
            ),
        }
    }
}

fn blocker(state: &State, causes: &[Cause], workspace: WorkspaceId) -> Option<Blocker> {
    if state.workspaces_in_order().len() < 2 {
        return Some(Blocker::Last);
    }
    let mut projects: Vec<_> = state
        .projects
        .values()
        .filter(|project| project.workspace == workspace)
        .collect();
    let live = projects
        .iter()
        .filter(|project| !project.is_removed())
        .count();
    if live > 0 {
        return Some(Blocker::Live(live));
    }
    projects.sort_by_key(|project| (project.title.folded(), project.id));
    let busy: Vec<String> = projects
        .iter()
        .filter(|project| {
            causes.iter().any(|cause| {
                cause.kind.blocks_forget()
                    && (cause.project == project.id || cause.related.contains(&project.id))
            })
        })
        .map(|project| project.title.as_str().to_owned())
        .collect();
    (!busy.is_empty()).then_some(Blocker::RemovedBusy(busy))
}

/// Что делает нажатое действие формы.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Run {
    /// «Отменить»: форма закрывается без команды.
    Cancel,
    /// Команда ядра; форма закрывается до неё. У `workspace.create` за ответом идёт переход в новый
    /// воркспейс.
    Command(Command),
}

/// Почему действие ничего не делает.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Воркспейса формы больше нет.
    Gone,
    /// Кнопка недоступна в момент нажатия.
    Disabled,
}

impl Refused {
    /// Сообщение строки статуса.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Gone => "Воркспейса уже нет",
            Self::Disabled => "Действие недоступно",
        }
    }
}

/// Действие номер `index` формы `form` с именем `name`, проверенное по зеркалу и причинам в момент
/// нажатия.
pub fn run(
    state: &State,
    causes: &[Cause],
    form: Form,
    name: &str,
    index: usize,
) -> Result<Run, Refused> {
    let view = view(state, causes, form, name).ok_or(Refused::Gone)?;
    if index == CANCEL {
        return Ok(Run::Cancel);
    }
    let action = view.actions.get(index).ok_or(Refused::Disabled)?;
    if !action.enabled {
        return Err(Refused::Disabled);
    }
    let title = || name.trim().to_owned();
    Ok(Run::Command(match (form, action.kind) {
        (Form::New, _) => Command::WorkspaceCreate { title: title() },
        (Form::Edit(workspace), Kind::Danger) => Command::WorkspaceDelete { workspace },
        (Form::Edit(workspace), Kind::Primary | Kind::Plain) => Command::WorkspaceRename {
            workspace,
            title: title(),
        },
    }))
}

/// «Выше» (`up`) или «Ниже»: `workspace.order` на соседнее место. `None` — сдвигать некуда или
/// воркспейса нет.
#[must_use]
pub fn step(state: &State, workspace: WorkspaceId, up: bool) -> Option<Command> {
    let order = order(state, workspace)?;
    let to = match up {
        true if order.up => order.number - 1,
        false if order.down => order.number + 1,
        _ => return None,
    };
    Some(Command::WorkspaceOrder {
        workspace,
        to: NonZeroU32::new(u32::try_from(to).ok()?)?,
    })
}

#[cfg(test)]
mod tests {
    use shellio_core::{CauseKind, Project, ProjectId, UnixMillis, Workspace};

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

    fn project(n: u32, workspace: u32, title: &str, removed: bool) -> Project {
        Project {
            id: pr(n),
            workspace: ws(workspace),
            title: Title::new(title).unwrap(),
            list_position: None,
            removed_at: removed.then_some(UnixMillis(1)),
            last_opened_at: None,
            last_workbench: None,
        }
    }

    /// «Работа» (1) с живым проектом, «Личное» (2) с двумя убранными, «Песочница» (3) пуста,
    /// удалённый «Архив» (4) имени не держит.
    fn world() -> State {
        let mut state = State::default();
        for workspace in [
            workspace(1, "Работа", 0),
            workspace(2, "Личное", 1),
            workspace(3, "Песочница", 2),
            Workspace {
                deleted_at: Some(UnixMillis(5)),
                ..workspace(4, "Архив", 3)
            },
        ] {
            state.workspaces.insert(workspace.id, workspace);
        }
        for project in [
            project(1, 1, "api", false),
            project(2, 2, "notes", true),
            project(3, 2, "blog", true),
        ] {
            state.projects.insert(project.id, project);
        }
        state.window.active_workspace = Some(ws(1));
        state
    }

    fn cause(kind: CauseKind, project: u32, related: &[u32]) -> Cause {
        Cause {
            id: format!("c{project}"),
            kind,
            project: pr(project),
            title: String::new(),
            related: related.iter().map(|&n| pr(n)).collect(),
        }
    }

    fn enabled(view: &View) -> Vec<(&str, bool)> {
        view.actions
            .iter()
            .map(|action| (action.title, action.enabled))
            .collect()
    }

    #[test]
    fn new_form_enables_create_only_for_a_free_name() {
        let state = world();
        let form = |name: &str| view(&state, &[], Form::New, name).unwrap();
        let empty = form("");
        assert_eq!(empty.title, "Новый воркспейс");
        assert_eq!(empty.width, 420.0);
        assert_eq!(empty.placeholder, "Клиенты");
        assert_eq!(empty.order, None);
        assert_eq!(empty.note, None);
        assert_eq!(
            enabled(&empty),
            [("Отменить", true), ("Создать", false)],
            "пустое имя"
        );
        for taken in ["Работа", "  личное ", "ПЕСОЧНИЦА"] {
            assert!(!form(taken).actions[1].enabled, "{taken}");
        }
        for free in ["Клиенты", "Архив", " Дом "] {
            assert!(form(free).actions[1].enabled, "{free}");
        }
        assert!(!form("a\u{7}b").actions[1].enabled, "управляющий символ");
        assert_eq!(initial_name(&state, Form::New).as_deref(), Some(""));
    }

    #[test]
    fn create_sends_the_trimmed_name_and_refuses_a_taken_one() {
        let state = world();
        assert_eq!(
            run(&state, &[], Form::New, " Клиенты ", 1),
            Ok(Run::Command(Command::WorkspaceCreate {
                title: "Клиенты".to_owned()
            }))
        );
        assert_eq!(
            run(&state, &[], Form::New, "работа", 1),
            Err(Refused::Disabled)
        );
        assert_eq!(run(&state, &[], Form::New, "", 0), Ok(Run::Cancel));
        assert_eq!(run(&state, &[], Form::New, "x", 7), Err(Refused::Disabled));
    }

    #[test]
    fn edit_form_keeps_its_own_name_and_shows_the_order() {
        let state = world();
        let edit = Form::Edit(ws(2));
        assert_eq!(initial_name(&state, edit).as_deref(), Some("Личное"));
        let own = view(&state, &[], edit, "личное").unwrap();
        assert_eq!(own.title, "Воркспейс");
        assert_eq!(own.width, 440.0);
        assert_eq!(own.sub, None);
        assert_eq!(
            own.order,
            Some(Order {
                number: 2,
                up: true,
                down: true
            })
        );
        assert_eq!(own.order.as_ref().unwrap().key(), "Cmd-2");
        assert!(own.actions[2].enabled, "своё имя в другом регистре");
        assert!(!view(&state, &[], edit, "Работа").unwrap().actions[2].enabled);
        assert!(!view(&state, &[], edit, " ").unwrap().actions[2].enabled);
        assert_eq!(
            run(&state, &[], edit, " Дом ", 2),
            Ok(Run::Command(Command::WorkspaceRename {
                workspace: ws(2),
                title: "Дом".to_owned()
            }))
        );
        let first = view(&state, &[], Form::Edit(ws(1)), "Работа").unwrap();
        assert_eq!(
            first.order,
            Some(Order {
                number: 1,
                up: false,
                down: true
            })
        );
        let last = view(&state, &[], Form::Edit(ws(3)), "Песочница").unwrap();
        assert!(!last.order.unwrap().down);
    }

    #[test]
    fn delete_is_held_by_the_blockers_in_prototype_order() {
        let mut state = world();
        let note = |state: &State, causes: &[Cause], n: u32| {
            let view = view(state, causes, Form::Edit(ws(n)), "x").unwrap();
            (view.note.unwrap(), view.actions[1].enabled)
        };
        assert_eq!(
            note(&state, &[], 1),
            ("Сначала перенесите или уберите 1 проект.".to_owned(), false)
        );
        let free = (
            "Убранные проекты удалятся вместе с воркспейсом и вернутся только вместе с ним."
                .to_owned(),
            true,
        );
        assert_eq!(note(&state, &[], 2), free);
        // Внимание удаление не держит; живая сессия и поручение, где убранный — связанный, держат.
        assert_eq!(
            note(&state, &[cause(CauseKind::AgentWaiting, 2, &[])], 2),
            free
        );
        let busy = [
            cause(CauseKind::LiveSession, 2, &[]),
            cause(CauseKind::Assignment, 1, &[3]),
        ];
        assert_eq!(
            note(&state, &busy, 2),
            (
                "У убранных проектов есть незавершённая работа: blog, notes.".to_owned(),
                false
            )
        );
        assert_eq!(
            run(&state, &busy, Form::Edit(ws(2)), "Личное", 1),
            Err(Refused::Disabled)
        );
        assert_eq!(
            run(&state, &[], Form::Edit(ws(3)), "Песочница", 1),
            Ok(Run::Command(Command::WorkspaceDelete { workspace: ws(3) }))
        );
        // Последний неудалённый не удаляется, даже пустой.
        state.workspaces.retain(|id, _| *id == ws(3));
        assert_eq!(
            note(&state, &[], 3),
            ("Последний воркспейс удалить нельзя.".to_owned(), false)
        );
    }

    #[test]
    fn gone_workspace_closes_the_form_and_refuses_its_actions() {
        let state = world();
        assert_eq!(view(&state, &[], Form::Edit(ws(4)), "Архив"), None);
        assert_eq!(initial_name(&state, Form::Edit(ws(4))), None);
        assert_eq!(
            run(&state, &[], Form::Edit(ws(4)), "Архив", 0),
            Err(Refused::Gone)
        );
    }

    #[test]
    fn steps_move_to_the_neighbouring_place_among_live_workspaces() {
        let state = world();
        let to = |n: u32| NonZeroU32::new(n).unwrap();
        assert_eq!(
            step(&state, ws(2), true),
            Some(Command::WorkspaceOrder {
                workspace: ws(2),
                to: to(1)
            })
        );
        assert_eq!(
            step(&state, ws(2), false),
            Some(Command::WorkspaceOrder {
                workspace: ws(2),
                to: to(3)
            })
        );
        assert_eq!(step(&state, ws(1), true), None);
        assert_eq!(step(&state, ws(3), false), None);
        assert_eq!(step(&state, ws(4), true), None, "удалённый");
    }
}
