//! Переключатель «Проект и рабочая область» (`S.switcher` прототипа,
//! `prototype/js/core/projects.js`). Модель без интерфейса: строка «Сейчас» описывает открытое
//! место, колонка проектов — недавние проекты воркспейса или совпадения запроса, колонка областей —
//! рабочие области выбранного проекта. Выбор проверяется по зеркалу в момент нажатия.

use shellio_core::{
    Command, Project, ProjectId, Route, State, Workbench, WorkbenchId, WorkspaceId,
    project_query_score,
};

/// Ключ сверки поповера.
pub const CK: &str = "chrome.switcher";
/// Заголовок шапки.
pub const TITLE: &str = "Проект и рабочая область";
/// Ширина плашки.
pub const WIDTH: f64 = 520.0;
/// Предел строк колонки проектов.
pub const LIMIT: usize = 100;
/// Подсказка поля запроса.
pub const PLACEHOLDER: &str = "Найти проект";
/// Заголовки колонок: проекты без запроса и с запросом, рабочие области.
pub const RECENT: &str = "Недавние проекты";
pub const PROJECTS: &str = "Проекты";
pub const WORKBENCHES: &str = "Рабочая область";
/// Пустые колонки.
pub const NOTHING_FOUND: &str = "Ничего не найдено";
pub const FIRST_WORKBENCH: &str = "Первая область создастся при открытии";

/// Колонка курсора: `Left` и `Right` прототипа.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Projects,
    Workbenches,
}

/// Строка «Сейчас»: открытая рабочая область и её проект.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Now {
    pub project: ProjectId,
    pub workbench: WorkbenchId,
    pub project_title: String,
    pub workbench_title: String,
    /// Проект убран: рядом «Убран» и «Вернуть».
    pub removed: bool,
}

/// Строка колонки.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line<Id> {
    pub id: Id,
    pub title: String,
    pub sub: Option<String>,
    /// Строка выбрана в своей колонке.
    pub on: bool,
}

/// Почему выбор ничего не делает.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Активный воркспейс сменился с открытия переключателя.
    Stale,
    /// Выбранного больше нет.
    Gone,
    /// Проект не выбран.
    Empty,
}

impl Refused {
    /// Сообщение строки статуса.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Stale => "Воркспейс уже другой",
            Self::Gone => "Проекта или рабочей области уже нет",
            Self::Empty => "Проект не выбран",
        }
    }
}

/// Открытый переключатель.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switcher {
    workspace: WorkspaceId,
    query: String,
    project: Option<ProjectId>,
    workbench: Option<WorkbenchId>,
    column: Column,
}

/// Открытая рабочая область активного воркспейса.
fn here(state: &State, workspace: WorkspaceId) -> Option<&Workbench> {
    let Route::Workbench(id) = state.window.route else {
        return None;
    };
    let workbench = state.reachable_workbench(id)?;
    (state.workbench_workspace(id) == Some(workspace)).then_some(workbench)
}

pub(crate) fn repos_word(count: usize) -> String {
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

impl Switcher {
    /// Переключатель активного воркспейса: выбраны проект и область открытого места.
    /// `None` — активного воркспейса нет.
    #[must_use]
    pub fn open(state: &State) -> Option<Self> {
        let workspace = state.live_workspace(state.window.active_workspace?)?.id;
        let cur = here(state, workspace);
        let mut switcher = Switcher {
            workspace,
            query: String::new(),
            project: cur.map(|workbench| workbench.project),
            workbench: cur.map(|workbench| workbench.id),
            column: Column::Projects,
        };
        switcher.fix(state);
        Some(switcher)
    }

    #[must_use]
    pub const fn workspace(&self) -> WorkspaceId {
        self.workspace
    }

    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    #[must_use]
    pub const fn column(&self) -> Column {
        self.column
    }

    #[must_use]
    pub const fn project(&self) -> Option<ProjectId> {
        self.project
    }

    #[must_use]
    pub const fn workbench(&self) -> Option<WorkbenchId> {
        self.workbench
    }

    /// Строка «Сейчас»; `None` — «Проект не открыт».
    #[must_use]
    pub fn now(&self, state: &State) -> Option<Now> {
        let workbench = here(state, self.workspace)?;
        let project = state.projects.get(&workbench.project)?;
        Some(Now {
            project: project.id,
            workbench: workbench.id,
            project_title: project.title.as_str().to_owned(),
            workbench_title: workbench.title.as_str().to_owned(),
            removed: project.is_removed(),
        })
    }

    /// Проекты колонки: без запроса — открывавшиеся и текущий по времени открытия, затем по
    /// имени; с запросом — совпадения по баллу `projScore`, при равенстве — порядок списка, затем
    /// остальные по имени. Не больше [`LIMIT`].
    #[must_use]
    pub fn projects<'a>(&self, state: &'a State) -> Vec<&'a Project> {
        let mut live: Vec<&Project> = state
            .projects
            .values()
            .filter(|project| project.workspace == self.workspace && !project.is_removed())
            .collect();
        let query = self.query.trim();
        if query.is_empty() {
            let current = here(state, self.workspace).map(|workbench| workbench.project);
            live.retain(|project| project.last_opened_at.is_some() || Some(project.id) == current);
            live.sort_by_key(|project| {
                (
                    std::cmp::Reverse(project.last_opened_at),
                    project.title.folded(),
                    project.id,
                )
            });
        } else {
            live.sort_by_key(|project| {
                (
                    project.list_position.is_none(),
                    project.list_position,
                    project.title.folded(),
                    project.id,
                )
            });
            let mut scored: Vec<(i64, &Project)> = live
                .into_iter()
                .map(|project| (project_query_score(state, project, query), project))
                .filter(|(score, _)| *score > 0)
                .collect();
            scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
            live = scored.into_iter().map(|(_, project)| project).collect();
        }
        live.truncate(LIMIT);
        live
    }

    /// Рабочие области выбранного проекта по `(position, id)`.
    #[must_use]
    pub fn workbenches<'a>(&self, state: &'a State) -> Vec<&'a Workbench> {
        self.project
            .map(|project| state.workbenches_in_order(project))
            .unwrap_or_default()
    }

    /// Строки колонки проектов: подпись — число репозиториев.
    #[must_use]
    pub fn project_lines(&self, state: &State) -> Vec<Line<ProjectId>> {
        self.projects(state)
            .into_iter()
            .map(|project| {
                let roots = state
                    .roots
                    .values()
                    .filter(|root| root.project == project.id)
                    .count();
                Line {
                    id: project.id,
                    title: project.title.as_str().to_owned(),
                    sub: Some(repos_word(roots)),
                    on: self.project == Some(project.id),
                }
            })
            .collect()
    }

    /// Строки колонки областей. Ветки до P3.1 нет: подписи нет.
    #[must_use]
    pub fn workbench_lines(&self, state: &State) -> Vec<Line<WorkbenchId>> {
        self.workbenches(state)
            .into_iter()
            .map(|workbench| Line {
                id: workbench.id,
                title: workbench.title.as_str().to_owned(),
                sub: None,
                on: self.workbench == Some(workbench.id),
            })
            .collect()
    }

    /// Выбор вне колонок переходит на их первые строки (`fix` прототипа).
    fn fix(&mut self, state: &State) {
        let projects = self.projects(state);
        if !projects
            .iter()
            .any(|project| Some(project.id) == self.project)
        {
            self.project = projects.first().map(|project| project.id);
        }
        let workbenches = self.workbenches(state);
        if !workbenches
            .iter()
            .any(|workbench| Some(workbench.id) == self.workbench)
        {
            self.workbench = workbenches.first().map(|workbench| workbench.id);
        }
        if workbenches.is_empty() {
            self.column = Column::Projects;
        }
    }

    /// Новый запрос: колонка проектов, выбор — по новой выдаче.
    pub fn set_query(&mut self, state: &State, query: String) {
        self.query = query;
        self.column = Column::Projects;
        self.fix(state);
    }

    /// Состав мог измениться с открытия: выбор приводится к нему.
    pub fn refresh(&mut self, state: &State) {
        self.fix(state);
    }

    /// Щелчок по проекту (`pr` прототипа): проект выбран, область — первая его.
    pub fn select_project(&mut self, state: &State, project: ProjectId) {
        self.project = Some(project);
        self.column = Column::Projects;
        self.workbench = None;
        self.fix(state);
    }

    /// `Left` и `Right`: колонка областей — только если у проекта они есть.
    pub fn set_column(&mut self, state: &State, column: Column) {
        self.column = match column {
            Column::Workbenches if self.workbenches(state).is_empty() => Column::Projects,
            column => column,
        };
    }

    /// `Down` (`1`) и `Up` (`-1`) в колонке курсора. Шаг по проектам выбирает первую область.
    pub fn step(&mut self, state: &State, delta: isize) {
        match self.column {
            Column::Projects => {
                let list: Vec<ProjectId> = self
                    .projects(state)
                    .into_iter()
                    .map(|project| project.id)
                    .collect();
                if let Some(next) = moved(&list, self.project, delta) {
                    self.project = Some(next);
                }
                self.workbench = None;
                self.fix(state);
            }
            Column::Workbenches => {
                let list: Vec<WorkbenchId> = self
                    .workbenches(state)
                    .into_iter()
                    .map(|workbench| workbench.id)
                    .collect();
                if let Some(next) = moved(&list, self.workbench, delta) {
                    self.workbench = Some(next);
                }
            }
        }
    }

    fn check(&self, state: &State) -> Result<(), Refused> {
        match state.window.active_workspace {
            Some(active) if active == self.workspace => Ok(()),
            _ => Err(Refused::Stale),
        }
    }

    /// `Enter` (`go` прототипа): выбранная область открывается `workbench.open`, проект без
    /// областей — `project.open`.
    pub fn go(&self, state: &State) -> Result<Command, Refused> {
        self.check(state)?;
        let project = self.project.ok_or(Refused::Empty)?;
        let project = state.live_project(project).ok_or(Refused::Gone)?;
        match self.workbench {
            Some(workbench) => {
                let open = state
                    .live_workbench(workbench)
                    .filter(|open| open.project == project.id)
                    .ok_or(Refused::Gone)?;
                Ok(Command::WorkbenchOpen { workbench: open.id })
            }
            None => Ok(Command::ProjectOpen {
                project: project.id,
            }),
        }
    }

    /// Щелчок по области (`wb` прототипа): она выбрана и открывается.
    pub fn open_workbench(
        &mut self,
        state: &State,
        workbench: WorkbenchId,
    ) -> Result<Command, Refused> {
        self.check(state)?;
        let open = state
            .live_workbench(workbench)
            .filter(|open| Some(open.project) == self.project)
            .ok_or(Refused::Gone)?;
        self.workbench = Some(open.id);
        self.go(state)
    }

    /// «Вернуть» строки «Сейчас» (`restoreHere` прототипа): `project.restore` убранного текущего.
    pub fn restore(&self, state: &State) -> Result<Command, Refused> {
        self.check(state)?;
        match self.now(state) {
            Some(now) if now.removed => Ok(Command::ProjectRestore {
                projects: vec![now.project],
                preview: false,
            }),
            _ => Err(Refused::Gone),
        }
    }
}

/// Сосед `current` на `delta` в `list` у края остаётся на краю; без выбора — первая строка.
fn moved<Id: Copy + PartialEq>(list: &[Id], current: Option<Id>, delta: isize) -> Option<Id> {
    if list.is_empty() {
        return None;
    }
    let at = current
        .and_then(|current| list.iter().position(|id| *id == current))
        .map_or(0, |at| at.saturating_add_signed(delta).min(list.len() - 1));
    list.get(at).copied()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use shellio_core::{
        ProjectRoot, ProjectRootId, RootKey, RootKind, Title, UnixMillis, Workspace,
    };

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

    fn root(n: u32) -> ProjectRootId {
        format!("00000000-0000-0000-0003-{n:012}").parse().unwrap()
    }

    /// «Работа»: `orbit` (в списке, открыт в 30, области `main` и `feature-sso`), `atlas` (открыт
    /// в 20, без областей), `zeta` (не открывался), убранный `old` (область `legacy`); «Личное»:
    /// `notes` (открыт в 90). Окно в `orbit` / `feature-sso`.
    fn world() -> State {
        let mut state = State::default();
        for (n, title) in [(1, "Работа"), (2, "Личное")] {
            let workspace = Workspace {
                id: ws(n),
                title: Title::new(title).unwrap(),
                position: n,
                last_workbench: None,
                deleted_at: None,
            };
            state.workspaces.insert(workspace.id, workspace);
        }
        for (n, workspace, title, listed, opened, removed) in [
            (1, 1, "orbit", Some(0), Some(30), false),
            (2, 1, "atlas", None, Some(20), false),
            (3, 1, "zeta", None, None, false),
            (4, 1, "old", None, Some(40), true),
            (5, 2, "notes", None, Some(90), false),
        ] {
            let project = Project {
                id: pr(n),
                workspace: ws(workspace),
                title: Title::new(title).unwrap(),
                list_position: listed,
                removed_at: removed.then_some(UnixMillis(1)),
                last_opened_at: opened.map(UnixMillis),
                last_workbench: None,
            };
            state.projects.insert(project.id, project);
            let root = ProjectRoot {
                id: root(n),
                project: pr(n),
                path: PathBuf::from(format!("/src/{title}")),
                kind: RootKind::Git,
                key: RootKey::new(format!("/src/{title}/.git")),
            };
            state.roots.insert(root.id, root);
        }
        for (n, project, title) in [(1, 1, "main"), (2, 1, "feature-sso"), (3, 4, "legacy")] {
            let workbench = Workbench {
                id: wb(n),
                project: pr(project),
                title: Title::new(title).unwrap(),
                position: n,
            };
            state.workbenches.insert(workbench.id, workbench);
        }
        state.window.active_workspace = Some(ws(1));
        state.window.route = Route::Workbench(wb(2));
        state
    }

    fn ids(switcher: &Switcher, state: &State) -> Vec<String> {
        switcher
            .projects(state)
            .iter()
            .map(|project| project.title.as_str().to_owned())
            .collect()
    }

    #[test]
    fn opens_on_the_current_place_with_recent_projects() {
        let state = world();
        let switcher = Switcher::open(&state).unwrap();
        assert_eq!(switcher.workspace(), ws(1));
        assert_eq!(switcher.project(), Some(pr(1)));
        assert_eq!(switcher.workbench(), Some(wb(2)));
        assert_eq!(switcher.column(), Column::Projects);
        let now = switcher.now(&state).unwrap();
        assert_eq!(
            (now.project_title.as_str(), now.workbench_title.as_str()),
            ("orbit", "feature-sso")
        );
        assert!(!now.removed);
        // Недавние: открывавшиеся по времени открытия; убранный и чужой воркспейс не входят.
        assert_eq!(ids(&switcher, &state), ["orbit", "atlas"]);
        let lines = switcher.project_lines(&state);
        assert_eq!(lines[0].sub.as_deref(), Some("1 репозиторий"));
        assert!(lines[0].on && !lines[1].on);
        let areas: Vec<_> = switcher
            .workbench_lines(&state)
            .into_iter()
            .map(|line| (line.title, line.on))
            .collect();
        assert_eq!(
            areas,
            [("main".to_owned(), false), ("feature-sso".to_owned(), true)]
        );
        assert_eq!(
            switcher.go(&state),
            Ok(Command::WorkbenchOpen { workbench: wb(2) })
        );
    }

    #[test]
    fn query_ranks_every_live_project_of_the_workspace() {
        let state = world();
        let mut switcher = Switcher::open(&state).unwrap();
        switcher.set_query(&state, "zet".into());
        assert_eq!(ids(&switcher, &state), ["zeta"]);
        assert_eq!(switcher.project(), Some(pr(3)));
        assert_eq!(switcher.workbench(), None);
        assert_eq!(
            switcher.go(&state),
            Ok(Command::ProjectOpen { project: pr(3) }),
            "проект без областей открывается project.open"
        );
        // Совпадение по пути корня, имя точнее пути.
        switcher.set_query(&state, "/src/a".into());
        assert_eq!(ids(&switcher, &state), ["atlas"]);
        switcher.set_query(&state, "notes".into());
        assert!(ids(&switcher, &state).is_empty(), "чужой воркспейс");
        assert_eq!(switcher.project(), None);
        assert_eq!(switcher.go(&state), Err(Refused::Empty));
    }

    #[test]
    fn keys_move_within_columns_and_rows_pick_and_open() {
        let state = world();
        let mut switcher = Switcher::open(&state).unwrap();
        switcher.set_column(&state, Column::Workbenches);
        assert_eq!(switcher.column(), Column::Workbenches);
        switcher.step(&state, -1);
        assert_eq!(switcher.workbench(), Some(wb(1)));
        switcher.step(&state, -1);
        assert_eq!(switcher.workbench(), Some(wb(1)), "у края остаётся");
        switcher.set_column(&state, Column::Projects);
        switcher.step(&state, 1);
        assert_eq!(switcher.project(), Some(pr(2)));
        assert_eq!(switcher.workbench(), None);
        switcher.set_column(&state, Column::Workbenches);
        assert_eq!(switcher.column(), Column::Projects, "у atlas областей нет");
        switcher.select_project(&state, pr(1));
        assert_eq!(switcher.workbench(), Some(wb(1)), "первая область проекта");
        assert_eq!(
            switcher.open_workbench(&state, wb(2)),
            Ok(Command::WorkbenchOpen { workbench: wb(2) })
        );
        assert_eq!(switcher.open_workbench(&state, wb(3)), Err(Refused::Gone));
    }

    #[test]
    fn removed_current_project_offers_restore_and_stale_choice_is_refused() {
        let mut state = world();
        state.window.route = Route::Workbench(wb(3));
        let switcher = Switcher::open(&state).unwrap();
        let now = switcher.now(&state).unwrap();
        assert!(now.removed);
        assert_eq!(now.project_title, "old");
        assert_eq!(
            switcher.restore(&state),
            Ok(Command::ProjectRestore {
                projects: vec![pr(4)],
                preview: false,
            })
        );
        // Убранный в колонки не входит: выбор — первый недавний.
        assert_eq!(switcher.project(), Some(pr(1)));
        let mut home = world();
        home.window.route = Route::WorkspaceHome;
        let open = Switcher::open(&home).unwrap();
        assert_eq!(open.now(&home), None);
        assert_eq!(open.restore(&home), Err(Refused::Gone));
        home.window.active_workspace = Some(ws(2));
        assert_eq!(open.go(&home), Err(Refused::Stale));
        assert_eq!(Refused::Stale.message(), "Воркспейс уже другой");
    }
}
