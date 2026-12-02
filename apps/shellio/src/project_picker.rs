//! Выбор «Проекты в списке» (правило плана «Выбор "Проекты в списке"», `S.projPick` прототипа,
//! `prototype/js/core/projects.js`). Модель без интерфейса: открытие берёт снимок порядка
//! `catalog.snapshot_open`, каждая выдача — `query.catalog {snapshot, query, limit: 100}` в
//! области воркспейса выбора. Порядок и ранжирование запроса считает ядро; модель держит
//! последнюю выдачу и строит строки, галочки которых берутся из зеркала, поэтому переключение
//! галочки порядок строк не меняет. Выбор строки проверяется по зеркалу в момент нажатия.
//!
//! Выбор привязан к воркспейсу, в котором открыт: строка выбора, открытого в другом воркспейсе,
//! ничего не меняет.

use shellio_core::{
    CATALOG_LIMIT, CatalogMatch, CatalogOrder, CatalogRequest, CatalogSection, CatalogView,
    Project, ProjectId, Query, SnapshotId, State, TreeScope, WorkspaceId,
};

use shellio_plugin_api::{CatalogContext, PageSection};

use crate::catalog_form::Tab;

/// Ключ сверки выбора.
pub const CK: &str = "chrome.picker";
/// Заголовок поповера (`title` прототипа).
pub const TITLE: &str = "Проекты в списке";
/// Ширина поповера (`width: 380` прототипа).
pub const WIDTH: f64 = 380.0;
/// Предел строк выдачи (`PICK_LIMIT` прототипа).
pub const LIMIT: u32 = CATALOG_LIMIT;

/// Префикс id строки проекта.
const PROJECT_ROW: &str = "pr.";
/// Строка пустой выдачи.
const EMPTY_ROW: &str = "none";
/// Строка «Показано 100 из N»: переход в каталог.
const MORE_ROW: &str = "more";
/// Строки подвала в порядке прототипа: id, название, подпись.
const ADD_ROWS: [(&str, &str, Option<&str>); 3] = [
    ("add.folders", "Добавить папку…", None),
    (
        "add.clone",
        "Клонировать…",
        Some("Клонирование по URL пока не поддерживается"),
    ),
    ("add.scan", "Найти в папке…", None),
];

/// Строка выбора.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub title: String,
    /// Первый корень проекта; у недоступной строки — почему она недоступна.
    pub sub: Option<String>,
    /// Галочка строки проекта: проект в списке. У прочих строк места галочки нет.
    pub checked: Option<bool>,
    /// Над строкой разделитель.
    pub separated: bool,
    /// Строку ведёт курсор и нажимает щелчок.
    pub action: bool,
}

/// Итоги выдачи: сколько строк показано и сколько проектов совпало.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Totals {
    pub shown: u32,
    pub found: u32,
}

/// Строка выдачи ядра.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    id: ProjectId,
    root: Option<String>,
}

/// Последняя принятая выдача.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Page {
    rows: Vec<Row>,
    found: u32,
}

/// Открытый выбор: воркспейс, снимок порядка, запрос и последняя выдача.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picker {
    workspace: WorkspaceId,
    snapshot: Option<SnapshotId>,
    query: String,
    /// Номер последней выданной выдачи: ответ на прежнюю не принимается.
    read: u64,
    page: Option<Page>,
    /// Курсор строк проектов — по id проекта (`st.cur` прототипа): новая выдача его не сдвигает,
    /// пока строка в ней есть.
    cursor: Option<ProjectId>,
}

impl Picker {
    /// Выбор воркспейса `workspace` с запросом `query`; выдача ещё не запрошена.
    #[must_use]
    pub fn new(workspace: WorkspaceId, query: Option<String>) -> Self {
        Self {
            workspace,
            snapshot: None,
            query: query.unwrap_or_default(),
            read: 0,
            page: None,
            cursor: None,
        }
    }

    #[must_use]
    pub const fn workspace(&self) -> WorkspaceId {
        self.workspace
    }

    /// Снимок порядка, принятый с первой выдачей.
    #[must_use]
    pub const fn snapshot(&self) -> Option<SnapshotId> {
        self.snapshot
    }

    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Первая выдача принята: выбор можно показывать.
    #[must_use]
    pub const fn has_page(&self) -> bool {
        self.page.is_some()
    }

    /// Номер последней выданной выдачи.
    #[must_use]
    pub const fn last_read(&self) -> u64 {
        self.read
    }

    /// Новая выдача: её номер. Ответ на прежнюю после этого не принимается.
    pub fn issue(&mut self) -> u64 {
        self.read += 1;
        self.read
    }

    /// Новый запрос: номер выдачи с ним.
    pub fn set_query(&mut self, query: String) -> u64 {
        self.query = query;
        self.issue()
    }

    /// Чтение выдачи со снимком `snapshot` по текущему запросу.
    #[must_use]
    pub fn read(&self, snapshot: SnapshotId) -> Query {
        let request = catalog_request(self.workspace, snapshot, &self.query);
        Query::Catalog {
            scope: TreeScope::Workspace(self.workspace),
            workspace: request.workspace,
            section: request.section,
            order: request.order,
            search: request.query,
            matching: request.matching,
            snapshot: request.snapshot,
            offset: request.offset,
            limit: request.limit,
        }
    }

    /// Ответ ядра на выдачу номер `read` со снимком `snapshot`. `false` — выдача устарела или
    /// ответ о другом воркспейсе: он не принят.
    pub fn accept(&mut self, read: u64, snapshot: SnapshotId, view: &CatalogView) -> bool {
        if read != self.read || view.workspace != self.workspace {
            return false;
        }
        self.snapshot = Some(snapshot);
        // Курсор держится на своём проекте, пока он в выдаче, иначе встаёт на первую строку
        // (`onBind` прототипа); с первой выдачей — тоже на первую.
        if !view.rows.iter().any(|row| Some(row.id) == self.cursor) {
            self.cursor = view.rows.first().map(|row| row.id);
        }
        self.page = Some(Page {
            rows: view
                .rows
                .iter()
                .map(|row| Row {
                    id: row.id,
                    root: row
                        .roots
                        .first()
                        .map(|path| path.to_string_lossy().into_owned()),
                })
                .collect(),
            found: view.totals.found,
        });
        true
    }

    /// Итоги последней выдачи; `None` — выдачи ещё нет.
    #[must_use]
    pub fn totals(&self) -> Option<Totals> {
        let page = self.page.as_ref()?;
        Some(Totals {
            shown: u32::try_from(page.rows.len()).unwrap_or(u32::MAX),
            found: page.found,
        })
    }

    /// Проекты строк выдачи по зеркалу `state` в порядке выдачи: проект, который с выдачи убран,
    /// забыт или перенесён в другой воркспейс, строки не получает.
    fn live_rows<'a>(&'a self, state: &'a State) -> impl Iterator<Item = (&'a Row, &'a Project)> {
        self.page
            .iter()
            .flat_map(|page| &page.rows)
            .filter_map(|row| {
                let project = state
                    .live_project(row.id)
                    .filter(|project| project.workspace == self.workspace)?;
                Some((row, project))
            })
    }

    /// Номер строки под курсором среди строк проектов по зеркалу `state`; `None` — курсора нет
    /// или его проект строки уже не получает.
    #[must_use]
    pub fn cursor(&self, state: &State) -> Option<usize> {
        let cursor = self.cursor?;
        self.live_rows(state).position(|(row, _)| row.id == cursor)
    }

    /// Id строки под курсором, как у строк [`Picker::lines`].
    #[must_use]
    pub fn cursor_line(&self, state: &State) -> Option<String> {
        self.cursor(state)?;
        self.cursor.map(|id| format!("{PROJECT_ROW}{id}"))
    }

    /// Курсор на строку проекта номер `at` по зеркалу `state`. `false` — такой строки нет.
    pub fn set_cursor(&mut self, state: &State, at: usize) -> bool {
        let Some(id) = self.live_rows(state).nth(at).map(|(row, _)| row.id) else {
            return false;
        };
        self.cursor = Some(id);
        true
    }

    /// Курсор на проект `project`: его галочку только что переключили (`flip` прототипа).
    pub fn point(&mut self, project: ProjectId) {
        self.cursor = Some(project);
    }

    /// Строки по последней выдаче и зеркалу `state`: проекты выдачи в её порядке с галочкой
    /// «в списке» по зеркалу (проект, который с выдачи убран, забыт или перенесён, строки не
    /// получает), «Ничего не найдено» вместо пустой выдачи, «Показано 100 из N» за пределом и
    /// строки подвала. Пусто — выдачи ещё нет.
    ///
    /// Формы подвала ждут задачи 34: до неё их строки видны без действия.
    #[must_use]
    pub fn lines(&self, state: &State) -> Vec<Line> {
        let Some(page) = self.page.as_ref() else {
            return Vec::new();
        };
        let mut lines: Vec<Line> = self
            .live_rows(state)
            .map(|(row, project)| Line {
                id: format!("{PROJECT_ROW}{}", row.id),
                title: project.title.as_str().to_owned(),
                sub: row.root.clone(),
                checked: Some(project.list_position.is_some()),
                separated: false,
                action: true,
            })
            .collect();
        if lines.is_empty() {
            lines.push(Line {
                id: EMPTY_ROW.to_owned(),
                title: "Ничего не найдено".to_owned(),
                sub: None,
                checked: None,
                separated: false,
                action: false,
            });
        }
        if page.found > LIMIT {
            lines.push(Line {
                id: MORE_ROW.to_owned(),
                title: format!("Показано {LIMIT} из {}", page.found),
                sub: None,
                checked: None,
                separated: true,
                action: true,
            });
        }
        for (at, (id, title, sub)) in ADD_ROWS.into_iter().enumerate() {
            lines.push(Line {
                id: id.to_owned(),
                title: title.to_owned(),
                sub: sub.map(str::to_owned),
                checked: None,
                separated: at == 0,
                action: add_tab(id).is_some(),
            });
        }
        lines
    }
}

/// Запрос выдачи воркспейса `workspace` со снимком `snapshot`: раздел всех, порядок выбора,
/// отбор по баллу (`projScore`), предел 100. Пустой запрос — без отбора.
#[must_use]
pub fn catalog_request(
    workspace: WorkspaceId,
    snapshot: SnapshotId,
    query: &str,
) -> CatalogRequest {
    let query = query.trim();
    CatalogRequest {
        workspace,
        section: CatalogSection::All,
        order: CatalogOrder::Picker,
        query: (!query.is_empty()).then(|| query.to_owned()),
        matching: CatalogMatch::Score,
        snapshot: Some(snapshot),
        offset: 0,
        limit: LIMIT,
    }
}

/// Что делает выбранная строка.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Галочка ставится: `project.show`.
    Show(ProjectId),
    /// Галочка снимается: `project.hide`.
    Hide(ProjectId),
    /// «Показано 100 из N»: каталог проектов `projects.manage` в разделе «Все» с запросом выбора
    /// (`catalog` прототипа).
    Catalog(CatalogContext),
    /// «Добавить папку…» и «Найти в папке…»: форма добавления на своей вкладке.
    Add(Tab),
}

/// Вкладка формы добавления строки подвала `id`; у клонирования действия нет.
fn add_tab(id: &str) -> Option<Tab> {
    match id {
        "add.folders" => Some(Tab::Folders),
        "add.scan" => Some(Tab::Scan),
        _ => None,
    }
}

/// Почему строка ничего не делает.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Активный воркспейс сменился с открытия выбора.
    Stale,
    /// Проекта строки больше нет в воркспейсе выбора.
    Gone,
    /// Строка без действия или чужой id.
    NoAction,
}

impl Refused {
    /// Сообщение строки статуса.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Stale => "Выбор устарел: воркспейс уже сменился",
            Self::Gone => "Проекта уже нет в этом воркспейсе",
            Self::NoAction => "Действие пока недоступно",
        }
    }
}

/// Строка `row` выбора `picker` по зеркалу `state` в момент нажатия: галочка переключается по
/// тому, в списке ли проект сейчас, а не по показанной строке.
pub fn pick(state: &State, picker: &Picker, row: &str) -> Result<Pick, Refused> {
    if state.window.active_workspace != Some(picker.workspace) {
        return Err(Refused::Stale);
    }
    if let Some(id) = row.strip_prefix(PROJECT_ROW) {
        let project: ProjectId = id.parse().map_err(|_| Refused::NoAction)?;
        let project = state
            .live_project(project)
            .filter(|project| project.workspace == picker.workspace)
            .ok_or(Refused::Gone)?;
        return Ok(if project.list_position.is_some() {
            Pick::Hide(project.id)
        } else {
            Pick::Show(project.id)
        });
    }
    if let Some(tab) = add_tab(row) {
        return Ok(Pick::Add(tab));
    }
    match row {
        MORE_ROW => Ok(Pick::Catalog(CatalogContext {
            section: PageSection::All,
            query: picker.query.trim().to_owned(),
        })),
        _ => Err(Refused::NoAction),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use shellio_core::{
        Project, ProjectRoot, RootKey, RootKind, SnapshotOwner, Snapshots, Title, UnixMillis,
        Workspace,
    };

    use super::*;

    fn ws(n: u32) -> WorkspaceId {
        format!("00000000-0000-0000-0000-{n:012}").parse().unwrap()
    }

    fn pr(n: u32) -> ProjectId {
        format!("00000000-0000-0000-0001-{n:012}").parse().unwrap()
    }

    fn workspace(n: u32) -> Workspace {
        Workspace {
            id: ws(n),
            title: Title::new(&format!("w{n}")).unwrap(),
            position: n,
            last_workbench: None,
            deleted_at: None,
        }
    }

    fn project(n: u32, title: &str) -> Project {
        Project {
            id: pr(n),
            workspace: ws(1),
            title: Title::new(title).unwrap(),
            list_position: None,
            removed_at: None,
            last_opened_at: None,
            last_workbench: None,
        }
    }

    fn root(n: u32, path: &str) -> ProjectRoot {
        ProjectRoot {
            id: format!("00000000-0000-0000-0002-{n:012}").parse().unwrap(),
            project: pr(n),
            path: PathBuf::from(path),
            kind: RootKind::Folder,
            key: RootKey::new(path),
        }
    }

    fn world(projects: impl IntoIterator<Item = Project>) -> State {
        let mut state = State::default();
        for workspace in [workspace(1), workspace(2)] {
            state.workspaces.insert(workspace.id, workspace);
        }
        for project in projects {
            state.projects.insert(project.id, project);
        }
        state.window.active_workspace = Some(ws(1));
        state
    }

    /// Ядро на месте актора: снимок открывается при открытии выбора, выдачи читают его.
    struct Core {
        snapshots: Snapshots,
        snapshot: SnapshotId,
    }

    impl Core {
        fn open(state: &State) -> Self {
            let mut snapshots = Snapshots::default();
            let snapshot = snapshots
                .open(state, SnapshotOwner(1), TreeScope::Workspace(ws(1)), ws(1))
                .unwrap();
            Self {
                snapshots,
                snapshot,
            }
        }

        /// Выдача по текущему запросу выбора, принятая им.
        fn issue(&self, state: &State, picker: &mut Picker) {
            let read = picker.issue();
            self.deliver(state, picker, read);
        }

        fn deliver(&self, state: &State, picker: &mut Picker, read: u64) {
            let request = catalog_request(picker.workspace(), self.snapshot, picker.query());
            let view = CatalogView::build(
                state,
                &self.snapshots,
                TreeScope::Workspace(ws(1)),
                &request,
            )
            .unwrap();
            assert!(picker.accept(read, self.snapshot, &view));
        }
    }

    fn titles(lines: &[Line]) -> Vec<&str> {
        lines
            .iter()
            .filter(|line| line.checked.is_some())
            .map(|line| line.title.as_str())
            .collect()
    }

    fn opened(mut project: Project, at: i64) -> Project {
        project.last_opened_at = Some(UnixMillis(at));
        project
    }

    fn listed(mut project: Project, position: u32) -> Project {
        project.list_position = Some(position);
        project
    }

    #[test]
    fn open_order_lists_members_then_opened_by_time_then_the_rest_by_name() {
        let state = world([
            project(1, "delta"),
            listed(project(2, "zulu"), 1),
            opened(project(3, "echo"), 10),
            listed(opened(project(4, "alpha"), 50), 2),
            opened(project(5, "bravo"), 30),
            project(6, "charlie"),
            Project {
                removed_at: Some(UnixMillis(1)),
                ..project(7, "aaa убран")
            },
            Project {
                workspace: ws(2),
                ..project(8, "aaa чужой")
            },
        ]);
        let core = Core::open(&state);
        let mut picker = Picker::new(ws(1), None);
        assert!(picker.lines(&state).is_empty(), "выдачи ещё нет");
        core.issue(&state, &mut picker);
        let lines = picker.lines(&state);
        assert_eq!(
            titles(&lines),
            ["zulu", "alpha", "bravo", "echo", "charlie", "delta"]
        );
        let checks: Vec<_> = lines.iter().map(|line| line.checked).collect();
        assert_eq!(
            checks[..6],
            [
                Some(true),
                Some(true),
                Some(false),
                Some(false),
                Some(false),
                Some(false)
            ]
        );
        assert_eq!(picker.totals(), Some(Totals { shown: 6, found: 6 }));
        assert_eq!(lines[0].id, format!("pr.{}", pr(2)));
        let tail: Vec<_> = lines[6..]
            .iter()
            .map(|line| (line.id.as_str(), line.separated, line.action))
            .collect();
        assert_eq!(
            tail,
            [
                ("add.folders", true, true),
                ("add.clone", false, false),
                ("add.scan", false, true),
            ]
        );
        assert_eq!(
            lines[7].sub.as_deref(),
            Some("Клонирование по URL пока не поддерживается")
        );
    }

    #[test]
    fn a_query_ranks_by_score_and_ties_keep_the_place_of_the_snapshot() {
        let mut state = world([
            project(1, "shell-old"),
            listed(project(2, "web"), 1),
            opened(project(3, "shellio"), 5),
            project(4, "notes"),
            project(5, "shell"),
            project(6, "sh-tools"),
        ]);
        state
            .roots
            .insert(root(4, "/src/shellcheck").id, root(4, "/src/shellcheck"));
        state
            .roots
            .insert(root(3, "/src/shellio").id, root(3, "/src/shellio"));
        let core = Core::open(&state);
        let mut picker = Picker::new(ws(1), Some("shell".to_owned()));
        core.issue(&state, &mut picker);
        let lines = picker.lines(&state);
        // Точное имя, затем совпадение имени с начала (место в снимке: открывавшийся раньше
        // остальных), затем путь корня; в «sh-tools» знаков запроса по порядку нет.
        assert_eq!(titles(&lines), ["shell", "shellio", "shell-old", "notes"]);
        assert_eq!(lines[1].sub.as_deref(), Some("/src/shellio"));
        assert_eq!(lines[3].sub.as_deref(), Some("/src/shellcheck"));

        let read = picker.set_query("zzz".to_owned());
        core.deliver(&state, &mut picker, read);
        let lines = picker.lines(&state);
        assert_eq!(
            (
                lines[0].id.as_str(),
                lines[0].title.as_str(),
                lines[0].action
            ),
            ("none", "Ничего не найдено", false)
        );
        assert_eq!(picker.totals(), Some(Totals { shown: 0, found: 0 }));
    }

    #[test]
    fn a_recently_opened_project_comes_before_the_first_alphabetical_hundred() {
        let mut projects: Vec<Project> =
            (1..=150).map(|n| project(n, &format!("p{n:03}"))).collect();
        projects.push(opened(project(200, "zz-recent"), 99));
        let state = world(projects);
        let core = Core::open(&state);
        let mut picker = Picker::new(ws(1), None);
        core.issue(&state, &mut picker);
        let lines = picker.lines(&state);
        let shown = titles(&lines);
        assert_eq!(shown.len(), 100, "предел 100");
        assert_eq!(shown[0], "zz-recent");
        assert_eq!(shown[1], "p001");
        assert_eq!(shown[99], "p099");
        assert_eq!(
            picker.totals(),
            Some(Totals {
                shown: 100,
                found: 151
            })
        );
        let more = &lines[100];
        assert_eq!(
            (
                more.id.as_str(),
                more.title.as_str(),
                more.separated,
                more.action
            ),
            ("more", "Показано 100 из 151", true, true)
        );
        // Переход в каталог — раздел «Все» с запросом выбора без пробелов по краям.
        let all = |query: &str| {
            Ok(Pick::Catalog(CatalogContext {
                section: PageSection::All,
                query: query.to_owned(),
            }))
        };
        assert_eq!(pick(&state, &picker, "more"), all(""));
        let asked = Picker::new(ws(1), Some("  p0 ".to_owned()));
        assert_eq!(pick(&state, &asked, "more"), all("p0"));
    }

    #[test]
    fn checks_follow_the_mirror_without_moving_rows() {
        let mut state = world([
            listed(project(1, "alpha"), 1),
            project(2, "bravo"),
            project(3, "charlie"),
        ]);
        let core = Core::open(&state);
        let mut picker = Picker::new(ws(1), None);
        core.issue(&state, &mut picker);
        let row = |n: u32| format!("pr.{}", pr(n));
        assert_eq!(pick(&state, &picker, &row(2)), Ok(Pick::Show(pr(2))));
        assert_eq!(pick(&state, &picker, &row(1)), Ok(Pick::Hide(pr(1))));

        // Показ «charlie» и скрытие «alpha»: порядок строк прежний, галочки — по зеркалу.
        let before = titles(&picker.lines(&state)).join(",");
        state.projects.get_mut(&pr(3)).unwrap().list_position = Some(1);
        state.projects.get_mut(&pr(1)).unwrap().list_position = None;
        let lines = picker.lines(&state);
        assert_eq!(titles(&lines).join(","), before);
        let checks: Vec<_> = lines[..3].iter().map(|line| line.checked).collect();
        assert_eq!(checks, [Some(false), Some(false), Some(true)]);
        assert_eq!(pick(&state, &picker, &row(3)), Ok(Pick::Hide(pr(3))));
        assert_eq!(pick(&state, &picker, &row(1)), Ok(Pick::Show(pr(1))));

        // Новая выдача на том же снимке тоже держит порядок открытия: новый проект появится
        // только при следующем открытии.
        state.projects.insert(pr(4), project(4, "aaa new"));
        core.issue(&state, &mut picker);
        assert_eq!(titles(&picker.lines(&state)).join(","), before);
    }

    #[test]
    fn a_removed_project_loses_its_row_and_a_stale_picker_refuses() {
        let mut state = world([project(1, "alpha"), project(2, "bravo")]);
        let core = Core::open(&state);
        let mut picker = Picker::new(ws(1), None);
        core.issue(&state, &mut picker);
        let row = |n: u32| format!("pr.{}", pr(n));
        state.projects.get_mut(&pr(1)).unwrap().removed_at = Some(UnixMillis(3));
        assert_eq!(titles(&picker.lines(&state)), ["bravo"]);
        assert_eq!(pick(&state, &picker, &row(1)), Err(Refused::Gone));
        state.projects.get_mut(&pr(2)).unwrap().workspace = ws(2);
        assert_eq!(pick(&state, &picker, &row(2)), Err(Refused::Gone));
        assert_eq!(titles(&picker.lines(&state)), Vec::<&str>::new());
        // Добавление открывает форму на своей вкладке, клонирование действия не несёт.
        assert_eq!(
            pick(&state, &picker, "add.folders"),
            Ok(Pick::Add(Tab::Folders))
        );
        assert_eq!(pick(&state, &picker, "add.scan"), Ok(Pick::Add(Tab::Scan)));
        for row in ["add.clone", "none", "pr.x", "other"] {
            assert_eq!(pick(&state, &picker, row), Err(Refused::NoAction), "{row}");
        }
        state.window.active_workspace = Some(ws(2));
        assert_eq!(pick(&state, &picker, "more"), Err(Refused::Stale));
    }

    /// Курсор встаёт на первую строку с первой выдачей, держится на своём проекте в новой выдаче,
    /// встаёт на первую, когда проект из выдачи выпал, и ходит только по строкам проектов.
    #[test]
    fn the_cursor_follows_its_project_by_id_and_starts_on_the_first_row() {
        let mut state = world([
            listed(project(1, "alpha"), 1),
            project(2, "bravo"),
            project(3, "charlie"),
        ]);
        let core = Core::open(&state);
        let mut picker = Picker::new(ws(1), None);
        assert_eq!(picker.cursor(&state), None, "выдачи ещё нет");
        core.issue(&state, &mut picker);
        assert_eq!(picker.cursor(&state), Some(0));
        assert_eq!(picker.cursor_line(&state), Some(format!("pr.{}", pr(1))));

        assert!(picker.set_cursor(&state, 2));
        assert_eq!(picker.cursor_line(&state), Some(format!("pr.{}", pr(3))));
        // Строк проектов три: строки подвала курсор не ведёт.
        assert!(!picker.set_cursor(&state, 3));
        assert_eq!(picker.cursor(&state), Some(2));

        // Новая выдача с проектом курсора держит его, хоть номер строки и сменился.
        let read = picker.set_query("ar".to_owned());
        core.deliver(&state, &mut picker, read);
        assert_eq!(titles(&picker.lines(&state)), ["charlie"]);
        assert_eq!(picker.cursor(&state), Some(0));
        assert_eq!(picker.cursor_line(&state), Some(format!("pr.{}", pr(3))));

        // Проект курсора выпал из выдачи: курсор на первой строке.
        let read = picker.set_query("a".to_owned());
        core.deliver(&state, &mut picker, read);
        picker.point(pr(2));
        assert_eq!(picker.cursor(&state), Some(1));
        let read = picker.set_query("alp".to_owned());
        core.deliver(&state, &mut picker, read);
        assert_eq!(picker.cursor_line(&state), Some(format!("pr.{}", pr(1))));

        // Проект курсора убран с выдачи: строки нет, курсор без места.
        state.projects.get_mut(&pr(1)).unwrap().removed_at = Some(UnixMillis(3));
        assert_eq!(picker.cursor(&state), None);
        assert_eq!(picker.cursor_line(&state), None);
        let read = picker.set_query("zzz".to_owned());
        core.deliver(&state, &mut picker, read);
        assert_eq!(picker.cursor(&state), None, "пустая выдача");
    }

    #[test]
    fn a_reply_to_an_earlier_read_is_not_accepted() {
        let state = world([project(1, "alpha"), project(2, "bravo")]);
        let core = Core::open(&state);
        let mut picker = Picker::new(ws(1), None);
        let first = picker.issue();
        let second = picker.set_query("bra".to_owned());
        let request = catalog_request(ws(1), core.snapshot, "");
        let view = CatalogView::build(
            &state,
            &core.snapshots,
            TreeScope::Workspace(ws(1)),
            &request,
        )
        .unwrap();
        assert!(
            !picker.accept(first, core.snapshot, &view),
            "прежняя выдача"
        );
        assert!(!picker.has_page());
        core.deliver(&state, &mut picker, second);
        assert_eq!(picker.snapshot(), Some(core.snapshot));
        assert_eq!(titles(&picker.lines(&state)), ["bravo"]);
        let Query::Catalog {
            scope,
            search,
            matching,
            order,
            snapshot,
            limit,
            ..
        } = picker.read(core.snapshot)
        else {
            panic!("query.catalog");
        };
        assert_eq!(scope, TreeScope::Workspace(ws(1)));
        assert_eq!(search.as_deref(), Some("bra"));
        assert_eq!(
            (matching, order, snapshot, limit),
            (
                CatalogMatch::Score,
                CatalogOrder::Picker,
                Some(core.snapshot),
                100
            )
        );
    }
}
