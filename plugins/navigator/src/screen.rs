//! Экран навигатора без AppKit: состояние списка своего воркспейса, проекции и выдача фильтра
//! дают строки и состояние `TreeList`, а намерения хоста, клавиши строки и нажатия дерева —
//! намерения для `PanelSink`. Вид только показывает дерево и шлёт ответы.

use shellio_appkit::TreeListIntent;
use shellio_appkit::TreeListState;
use shellio_appkit::{CrumbBarState, OverviewState};
use shellio_plugin_api::{Intent, Projections};
use shellio_plugin_view::{ListMove, ViewIntent};

use crate::ask::{
    Ask, Rename, RowAction, RowKeyAction, catalog, empty_name, key_ask, new_workbench, pick,
    rename, restore_current, row_ask,
};
use crate::face::{Face, cut, face};
use crate::lists::Lists;
use crate::moves::list_move;
use crate::outline::{
    ACTION_ADD, ACTION_CATALOG, ACTION_CLEAR, ACTION_QUICK, Extras, QUERY_ID, SESSIONS_LABEL,
    node_id, node_key, outline_with,
};
use crate::tree::{Hits, ListState, Mark, Row, RowKey, Tally};
use crate::zones::{ACTION_NEW, ACTION_RESTORE, Pane, Sight, bar, overview, panorama, strip};

/// Выдача фильтра, которой экрану не хватает: запрос и ревизия каталога, не старее которой она
/// должна быть.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub query: String,
    pub catalog: u64,
}

/// Число убранных проектов, которого экрану не хватает: воркспейс и ревизия каталога, не старее
/// которой оно должно быть.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TallyWanted {
    pub workspace: String,
    pub catalog: u64,
}

/// Поле переименования: проект и его нынешнее имя.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameField {
    pub project: String,
    pub title: String,
}

/// Что сделало действие строки под курсором ([`Screen::act`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Acted {
    /// Намерение для хоста.
    Ask(Ask),
    /// Открыто поле имени: команды нет.
    Field,
}

/// Экран навигатора одного тела. Состояние списка живёт в [`Lists`] по воркспейсу: его делят
/// тела всех областей воркспейса, поэтому каждый вызов сначала сверяет экран с ним.
#[derive(Clone, Debug)]
pub struct Screen {
    projections: Projections,
    hits: Option<Hits>,
    /// Число убранных проектов воркспейса для ссылки пустого состояния.
    tally: Option<Tally>,
    /// Строки модели: на них действуют клавиши и нажатия.
    rows: Vec<Row>,
    /// Показанные строки. Пока выдача фильтра не пришла, это последние годные строки: список
    /// не гаснет на каждой букве запроса, а действовать на устаревшую строку нельзя.
    shown: Vec<Row>,
    /// Дерево верхней части: показанные строки до заголовка «Сессии».
    tree: TreeListState,
    /// Дерево нижней части: заголовок «Сессии» и строки за ним. Без области маршрута пусто.
    bottom: TreeListState,
    /// Проект, имя которого сейчас правится.
    renaming: Option<String>,
    /// Строка фильтра хоста открыта над этим телом: запрос показывает она, плашки запроса нет.
    typing: bool,
    /// Вид тела по зоне.
    pane: Pane,
    /// Обзор или крошки вида зоны. `None` — тело показывает дерево.
    sight: Option<Sight>,
    /// Курсор обзора и крошек. Он свой у тела: состояние списка воркспейса — это дерево.
    aside: ListState,
    /// Пустая нижняя часть тела без дерева.
    empty: TreeListState,
}

impl Screen {
    #[must_use]
    pub fn new(lists: &mut Lists, projections: Projections) -> Self {
        let mut screen = Self {
            projections,
            hits: None,
            tally: None,
            rows: Vec::new(),
            shown: Vec::new(),
            tree: TreeListState::default(),
            bottom: TreeListState::default(),
            renaming: None,
            typing: false,
            pane: Pane::Tree,
            sight: None,
            aside: ListState::default(),
            empty: TreeListState::default(),
        };
        screen.refresh(lists);
        screen
    }

    /// Вид тела по зоне: его выбирает представление модели.
    pub fn set_pane(&mut self, lists: &mut Lists, pane: Pane) {
        if self.pane != pane {
            self.pane = pane;
            self.refresh(lists);
        }
    }

    /// Показанный вид тела: центр без открытого проекта показывает дерево.
    #[must_use]
    pub fn pane(&self) -> Pane {
        if self.sight.is_some() {
            self.pane
        } else {
            Pane::Tree
        }
    }

    /// Новые проекции воркспейса тела.
    pub fn project(&mut self, lists: &mut Lists, projections: Projections) {
        self.projections = projections;
        self.refresh(lists);
    }

    /// Выдача фильтра. Ответы приходят в порядке ядра, а не вызовов: ответ на прежний запрос
    /// годную выдачу не заменяет, ответ старее уже принятого на тот же запрос не читается.
    pub fn set_hits(&mut self, lists: &mut Lists, hits: Hits) {
        let query = lists.of(&self.projections).query().to_owned();
        let catalog = self.projections.catalog;
        let keep = self.hits.as_ref().is_some_and(|held| {
            (held.answers(&query, catalog) && !hits.answers(&query, catalog))
                || (held.query == hits.query && held.revision > hits.revision)
        });
        if !keep {
            self.hits = Some(hits);
        }
        self.refresh(lists);
    }

    /// Число убранных проектов воркспейса. Число другого воркспейса и число старее принятого не
    /// читаются. Пока свежее не пришло, ссылка показывает прежнее число этого воркспейса.
    pub fn set_tally(&mut self, lists: &mut Lists, tally: Tally) {
        let workspace = self.projections.workspace.as_str();
        let keep = tally.workspace != workspace
            || self
                .tally
                .as_ref()
                .is_some_and(|held| held.workspace == workspace && held.revision > tally.revision);
        if !keep {
            self.tally = Some(tally);
        }
        self.refresh(lists);
    }

    /// Сверяет экран с состоянием списка воркспейса: его могло изменить тело другой области.
    pub fn refresh(&mut self, lists: &mut Lists) {
        let state = lists.of(&self.projections);
        self.rows = state.rows(&self.projections, self.hits.as_ref());
        let known = self
            .tally
            .as_ref()
            .filter(|tally| tally.workspace == self.projections.workspace)
            .map_or(0, |tally| tally.removed);
        for row in &mut self.rows {
            if let Row::Empty { removed, .. } = row {
                *removed = known;
            }
        }
        state.resolve(&self.rows);
        let waiting = wanted(state.query(), &self.projections, self.hits.as_ref()).is_some();
        if !waiting {
            self.shown.clone_from(&self.rows);
        }
        // Поле имени закрывается вместе со своей строкой.
        // Строка открытого проекта обзора есть и тогда, когда дерево его не показывает.
        let header = |project: &String| {
            self.pane == Pane::Overview
                && self.projections.removed_current.is_none()
                && self
                    .projections
                    .current()
                    .is_some_and(|current| current.id == *project)
        };
        let gone = self.renaming.as_ref().is_some_and(|project| {
            !header(project) && !self.rows.iter().any(|row| renamable(row) == Some(project))
        });
        if gone {
            self.renaming = None;
        }
        // Каждая часть сверяется со своим прошлым состоянием: при тех же строках её корни
        // переиспользуются, и дерево части не перезагружается.
        let (top, bottom) = self.shown.split_at(cut(&self.shown));
        // Оставленный фильтр — плашка со сбросом над строками верхней части (`.nav-filter`).
        let query = state.query();
        let extras = Extras {
            query: (!self.typing && !query.is_empty()).then_some(query),
            projections: Some(&self.projections),
            renaming: self.renaming.as_deref(),
        };
        self.tree = outline_with(top, state.cursor(), Some(&self.tree), extras);
        let extras = Extras {
            query: None,
            renaming: None,
            ..extras
        };
        self.bottom = TreeListState {
            label: SESSIONS_LABEL.to_owned(),
            ..outline_with(bottom, state.cursor(), Some(&self.bottom), extras)
        };
        self.sight = self.sight();
    }

    /// Обзор или крошки по виду зоны и курсор на них. Курсор сначала встаёт на область маршрута.
    fn sight(&mut self) -> Option<Sight> {
        let previous = self.sight.as_ref().map(|sight| &sight.state);
        let mut sight = match self.pane {
            Pane::Tree => None,
            Pane::Overview => overview(&self.projections, None, self.renaming.as_deref(), previous),
            Pane::Strip => Some(strip(&self.projections, None, previous)),
        }?;
        self.aside.sync(&self.projections);
        self.aside.resolve(&sight.rows);
        sight.state.selected = self
            .aside
            .cursor()
            .and_then(|key| sight.row(key))
            .map(node_id);
        Some(sight)
    }

    /// Состояние дерева верхней части: показанные строки до заголовка «Сессии». Обзор и крошки
    /// показывают свои компоненты: дерево тогда пусто, и его строки не видит обход доступности.
    #[must_use]
    pub fn tree(&self) -> &TreeListState {
        if self.sight.is_some() {
            &self.empty
        } else {
            &self.tree
        }
    }

    /// Обзор или крошки как состояние дерева: строки с ключом и курсор тела. `None` — тело
    /// показывает дерево.
    #[must_use]
    pub fn aside(&self) -> Option<&TreeListState> {
        self.sight.as_ref().map(|sight| &sight.state)
    }

    /// Обзор открытого проекта центра со строкой под курсором тела и полем имени. `None` — тело
    /// показывает не обзор.
    #[must_use]
    pub fn overview(&self) -> Option<OverviewState> {
        let sight = self
            .sight
            .as_ref()
            .filter(|_| self.pane == Pane::Overview)?;
        let renaming = self.renaming.as_ref().is_some_and(|project| {
            self.projections
                .current()
                .is_some_and(|current| current.id == *project)
        });
        panorama(&self.projections, sight.state.selected.as_deref(), renaming)
    }

    /// Состояние дерева нижней части: заголовок «Сессии» и строки за ним. Без корней нижней
    /// части нет.
    #[must_use]
    pub fn bottom(&self) -> &TreeListState {
        if self.sight.is_some() {
            &self.empty
        } else {
            &self.bottom
        }
    }

    /// Строка крошек нижней зоны с кнопкой под курсором тела. `None` — тело показывает не крошки.
    #[must_use]
    pub fn bar(&self) -> Option<CrumbBarState> {
        let sight = self.sight.as_ref().filter(|_| self.pane == Pane::Strip)?;
        Some(bar(&self.projections, sight.state.selected.as_deref()))
    }

    /// Нажатие кнопки строки крошек: кнопка области открывает её и ставит на неё курсор,
    /// «Вернуть» возвращает убранный проект маршрута, «Выбрать проекты» открывает выбор проектов.
    /// У «+» новой области поверхности ещё нет.
    pub fn bar_press(&mut self, lists: &mut Lists, id: &str) -> Option<Ask> {
        if id == ACTION_ADD {
            return self.sent(lists, Some(pick()));
        }
        if id == ACTION_NEW {
            return self.sent(lists, Some(new_workbench()));
        }
        if id == ACTION_RESTORE {
            self.refresh(lists);
            let ask = restore_current(&self.projections);
            return self.sent(lists, ask);
        }
        match node_key(id) {
            Some(RowKey::Workbench(_)) => {
                self.press(lists, &TreeListIntent::Activate { id: id.to_owned() })
            }
            Some(_) | None => None,
        }
    }

    /// Показанные строки.
    #[must_use]
    pub fn shown(&self) -> &[Row] {
        &self.shown
    }

    /// Выдача, которую вид должен прочитать. `None` — фильтра нет или выдача годна.
    #[must_use]
    pub fn wanted(&self, lists: &mut Lists) -> Option<Wanted> {
        let state = lists.of(&self.projections);
        wanted(state.query(), &self.projections, self.hits.as_ref())
    }

    /// Число убранных, которое вид должен прочитать. Читается только для строки пустого
    /// воркспейса: ссылка на убранные есть только у неё. `None` — строки нет или число годно.
    #[must_use]
    pub fn tally_wanted(&self) -> Option<TallyWanted> {
        let empty = self.rows.iter().any(|row| {
            matches!(
                row,
                Row::Empty {
                    registered: false,
                    ..
                }
            )
        });
        let workspace = self.projections.workspace.as_str();
        let catalog = self.projections.catalog;
        let fresh = self
            .tally
            .as_ref()
            .is_some_and(|tally| tally.answers(workspace, catalog));
        (empty && !fresh).then(|| TallyWanted {
            workspace: workspace.to_owned(),
            catalog,
        })
    }

    /// Намерение панели от хоста: движение списка или текст фильтра. Экран принимает каждое,
    /// ответ — намерение для хоста, если оно есть. `page` — число строк, видимых в теле.
    pub fn intent(&mut self, lists: &mut Lists, intent: &ViewIntent, page: usize) -> Option<Ask> {
        match intent {
            ViewIntent::List(step) => match self.sight.as_ref().map(|sight| sight.rows.clone()) {
                Some(rows) => {
                    let ask = list_move(&mut self.aside, &rows, &self.projections, *step, page);
                    self.sent(lists, ask)
                }
                None => self.step(lists, *step, page),
            },
            ViewIntent::Filter { .. } if !self.filterable() => None,
            ViewIntent::Filter { text } => {
                lists.of(&self.projections).set_filter(text);
                self.refresh(lists);
                None
            }
        }
    }

    /// Строка фильтра хоста над этим телом открылась или закрылась. Пока она открыта, запрос
    /// показывает она; оставленный фильтр показывает плашка со сбросом.
    pub fn set_typing(&mut self, lists: &mut Lists, typing: bool) {
        self.typing = typing;
        self.refresh(lists);
    }

    /// Строка фильтра хоста над этим телом открыта.
    #[must_use]
    pub fn typing(&self) -> bool {
        self.typing
    }

    /// Текст фильтра списка воркспейса: его делят тела всех областей воркспейса.
    #[must_use]
    pub fn query(&self, lists: &mut Lists) -> String {
        lists.of(&self.projections).query().to_owned()
    }

    /// Клавиша строки под курсором.
    pub fn key(&mut self, lists: &mut Lists, key: RowKeyAction) -> Option<Ask> {
        self.refresh(lists);
        let ask = match self.pane() {
            Pane::Tree => {
                let state = lists.of(&self.projections);
                key_ask(state, &self.rows, &self.projections, key)
            }
            Pane::Overview => self.header_ask(key),
            // Внизу строки проекта нет: действует только возврат убранного проекта маршрута, к
            // остальному ведёт `zoom` — в центре строка проекта есть.
            Pane::Strip => match key {
                RowKeyAction::Restore => restore_current(&self.projections),
                RowKeyAction::Open
                | RowKeyAction::ToggleListed
                | RowKeyAction::Remove
                | RowKeyAction::Move
                | RowKeyAction::OrderUp
                | RowKeyAction::OrderDown => None,
            },
        };
        self.sent(lists, ask)
    }

    /// Клавиша строки в обзоре относится к открытому проекту, где бы ни стоял курсор: строка
    /// проекта в обзоре одна. Фильтр списка обзор не показывает: оставленный в другой области, он
    /// `J` и `K` не отключает — место считается по всему списку проекций.
    fn header_ask(&self, key: RowKeyAction) -> Option<Ask> {
        let header = self.sight.as_ref()?.header()?;
        row_ask(header, &self.projections, key)
    }

    /// Вид показывает список, на который действует фильтр: дерево. Обзору и крошкам фильтровать
    /// нечего («Клавиша действует на видимое»).
    #[must_use]
    pub fn filterable(&self) -> bool {
        self.pane() == Pane::Tree
    }

    /// Действие строки под курсором, вызванное клавишей. `None` — к строке оно не относится.
    /// Поле имени команду не шлёт: её шлёт ввод в поле.
    pub fn act(&mut self, lists: &mut Lists, action: RowAction) -> Option<Acted> {
        match action {
            RowAction::Key(key) => self.key(lists, key).map(Acted::Ask),
            RowAction::Rename => self.rename_begin(lists).map(|_| Acted::Field),
            RowAction::Pick => self.sent(lists, Some(pick())).map(Acted::Ask),
        }
    }

    /// Нажатие в дереве: щелчок ставит курсор, треугольник раскрывает и сворачивает проект,
    /// двойной щелчок открывает строку, быстрая кнопка строки исполняет её клавишу. Кнопки без
    /// команды ядра («Действия», кнопки заголовков и текстов) экран не исполняет: их поверхности
    /// открывает вид.
    pub fn press(&mut self, lists: &mut Lists, intent: &TreeListIntent) -> Option<Ask> {
        self.refresh(lists);
        let (id, key) = match intent {
            TreeListIntent::Select { id } => (id, None),
            TreeListIntent::Toggle { id, expand } => {
                if let Some(RowKey::Project(project)) = node_key(id) {
                    let state = lists.of(&self.projections);
                    if state.is_expanded(&project) != *expand && self.row(id).is_some() {
                        state.toggle(&project);
                    }
                }
                self.refresh(lists);
                return None;
            }
            TreeListIntent::Activate { id } => (id, Some(RowKeyAction::Open)),
            TreeListIntent::Action { id, action } if action == ACTION_QUICK => {
                let quick = self.row(id).and_then(|row| match face(row) {
                    Face::Tree { quick, .. } => quick.map(|quick| quick.key),
                    Face::Section { .. } | Face::Note { .. } => None,
                });
                (id, Some(quick?))
            }
            TreeListIntent::Action { id, action } if id == QUERY_ID && action == ACTION_CLEAR => {
                // Плашка запроса снимает фильтр списка воркспейса; курсор сбрасывает новый запрос.
                lists.of(&self.projections).set_filter("");
                self.refresh(lists);
                return None;
            }
            // «Вернуть» у крошек убранного проекта маршрута.
            TreeListIntent::Action { action, .. } if action == ACTION_RESTORE => {
                let ask = restore_current(&self.projections);
                return self.sent(lists, ask);
            }
            // `+` раздела «Проекты» и «Добавить проект» пустого списка — выбор проектов,
            // ссылки на каталог — каталог проектов.
            TreeListIntent::Action { action, .. } if action == ACTION_ADD => {
                return self.sent(lists, Some(pick()));
            }
            TreeListIntent::Action { action, .. } if action == ACTION_CATALOG => {
                let query = self.query(lists);
                return self.sent(lists, Some(catalog(&query)));
            }
            TreeListIntent::Action { .. } => return None,
            // Поле имени: `Enter` шлёт новое имя, пустое имя оставляет поле открытым.
            TreeListIntent::Commit { text, .. } => {
                let outcome = self.rename_commit(lists, text);
                return self.renamed(lists, outcome);
            }
            TreeListIntent::Cancel { .. } => {
                self.rename_cancel();
                self.refresh(lists);
                return None;
            }
            // Потеря ввода — как `Enter`, но поле закрывается и с пустым именем
            // (`prototype/js/core/projects.js:216`).
            TreeListIntent::Leave { text, .. } => {
                let outcome = self.rename_commit(lists, text);
                self.rename_cancel();
                return self.renamed(lists, outcome);
            }
        };
        let key_of_row = self.row(id).and_then(Row::key)?;
        let aside = self.sight.is_some();
        if aside {
            self.aside.set_cursor(key_of_row);
        } else {
            lists.of(&self.projections).set_cursor(key_of_row);
        }
        self.refresh(lists);
        let key = key?;
        let ask = self
            .row(id)
            .and_then(|row| row_ask(row, &self.projections, key))
            .map(|mut ask| {
                // Фильтр снимает только открытие проекта из выдачи дерева.
                let filtered = !aside && !lists.of(&self.projections).query().is_empty();
                ask.clear_filter = ask.intent == Intent::ProjectOpen && filtered;
                ask
            });
        self.sent(lists, ask)
    }

    /// Открывает поле имени проекта под курсором. Убранный проект не переименовывается.
    pub fn rename_begin(&mut self, lists: &mut Lists) -> Option<RenameField> {
        self.refresh(lists);
        let row = match self.pane() {
            Pane::Tree => lists.of(&self.projections).project_at(&self.rows)?,
            // В обзоре имя правится у строки открытого проекта, внизу поля имени нет.
            Pane::Overview => self.sight.as_ref()?.header()?,
            Pane::Strip => return None,
        };
        let project = renamable(row)?.clone();
        let Row::Project { title, .. } = row else {
            return None;
        };
        let field = RenameField {
            project,
            title: title.clone(),
        };
        self.renaming = Some(field.project.clone());
        // Строка проекта показывает поле имени.
        self.refresh(lists);
        Some(field)
    }

    /// Проект, имя которого правится.
    #[must_use]
    pub fn renaming(&self) -> Option<&str> {
        self.renaming.as_deref()
    }

    /// Ввод поля имени. Пустое имя оставляет поле открытым, остальное его закрывает.
    pub fn rename_commit(&mut self, lists: &mut Lists, text: &str) -> Rename {
        self.refresh(lists);
        let Some(project) = self.renaming.clone() else {
            return Rename::Unchanged;
        };
        let outcome = self
            .rows
            .iter()
            .chain(self.sight.iter().flat_map(|sight| &sight.rows))
            .find(|row| renamable(row) == Some(&project))
            .map_or(Rename::Unchanged, |row| rename(row, text));
        if outcome != Rename::Empty {
            self.renaming = None;
        }
        outcome
    }

    pub fn rename_cancel(&mut self) {
        self.renaming = None;
    }

    /// Исход поля имени: дерево сверяется с тем, открыто ли поле, новое имя уходит хосту, пустое
    /// даёт уведомление.
    fn renamed(&mut self, lists: &mut Lists, outcome: Rename) -> Option<Ask> {
        self.refresh(lists);
        match outcome {
            Rename::Ask(ask) => Some(ask),
            Rename::Empty => Some(empty_name()),
            Rename::Unchanged => None,
        }
    }

    fn step(&mut self, lists: &mut Lists, step: ListMove, page: usize) -> Option<Ask> {
        self.refresh(lists);
        let state = lists.of(&self.projections);
        let ask = list_move(state, &self.rows, &self.projections, step, page);
        self.sent(lists, ask)
    }

    /// Строка модели по id узла дерева.
    fn row(&self, id: &str) -> Option<&Row> {
        let key = node_key(id)?;
        match &self.sight {
            Some(sight) => sight.row(&key),
            None => self
                .rows
                .iter()
                .find(|row| row.key().as_ref() == Some(&key)),
        }
    }

    /// Намерение уходит хосту. Открытие проекта из выдачи фильтра снимает фильтр до открытия,
    /// курсор остаётся на открытом проекте: у проекта вне списка строка появится с новым
    /// маршрутом, до неё список ждёт этот проект.
    fn sent(&mut self, lists: &mut Lists, ask: Option<Ask>) -> Option<Ask> {
        if ask.as_ref().is_some_and(|ask| ask.clear_filter) {
            let state = lists.of(&self.projections);
            let cursor = state.cursor().cloned();
            state.set_filter("");
            let state = lists.of(&self.projections);
            if let Some(cursor) = cursor {
                state.set_cursor(cursor);
            }
        }
        let opened = ask
            .as_ref()
            .filter(|ask| ask.intent == Intent::ProjectOpen)
            .and_then(|ask| ask.args.get("project"))
            .and_then(|project| project.as_str());
        if let Some(project) = opened {
            lists.of(&self.projections).expect(project);
        }
        self.refresh(lists);
        ask
    }
}

/// Id проекта строки, имя которого можно править.
fn renamable(row: &Row) -> Option<&String> {
    match row {
        Row::Project { id, mark, .. } if *mark != Some(Mark::Removed) => Some(id),
        Row::Project { .. }
        | Row::Workbench { .. }
        | Row::Section(_)
        | Row::Empty { .. }
        | Row::NoHits
        | Row::Cap { .. } => None,
    }
}

fn wanted(query: &str, projections: &Projections, hits: Option<&Hits>) -> Option<Wanted> {
    if query.is_empty() || hits.is_some_and(|hits| hits.answers(query, projections.catalog)) {
        return None;
    }
    Some(Wanted {
        query: query.to_owned(),
        catalog: projections.catalog,
    })
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use serde_json::json;
    use shellio_appkit::check_tree_list;
    use shellio_plugin_api::{ProjectNode, RouteView, WorkbenchNode};

    use super::*;
    use crate::outline::{ACTION_MORE, LABEL, node_id};

    fn project(id: &str, position: Option<u32>, workbenches: &[&str]) -> ProjectNode {
        ProjectNode {
            id: id.to_owned(),
            title: id.to_uppercase(),
            list_position: position,
            last_opened_at: None,
            roots: Vec::new(),
            workbenches: workbenches
                .iter()
                .map(|w| WorkbenchNode {
                    id: (*w).to_owned(),
                    title: format!("ветка {w}"),
                })
                .collect(),
        }
    }

    /// Список `a`, `b`, `c`, проект `z` вне списка, открыта область `b1` проекта `b`.
    fn world() -> Projections {
        Projections {
            workspace: "w".into(),
            catalog: 5,
            route: Some(RouteView::Workbench {
                project: "b".into(),
                workbench: "b1".into(),
            }),
            projects: vec![
                project("a", Some(0), &["a1"]),
                project("b", Some(1), &["b1", "b2"]),
                project("c", Some(2), &[]),
                project("z", None, &[]),
            ],
            ..Projections::default()
        }
    }

    fn hits(query: &str, revision: u64, listed: &[&str], outside: &[&str]) -> Hits {
        Hits {
            query: query.to_owned(),
            revision,
            listed: listed.iter().map(|id| (*id).to_owned()).collect(),
            outside: outside.iter().map(|id| (*id).to_owned()).collect(),
            outside_total: u32::try_from(outside.len()).unwrap(),
        }
    }

    fn filter(text: &str) -> ViewIntent {
        ViewIntent::Filter {
            text: text.to_owned(),
        }
    }

    fn tally(workspace: &str, removed: u32, revision: u64) -> Tally {
        Tally {
            workspace: workspace.to_owned(),
            removed,
            revision,
        }
    }

    /// Подписи действий строки пустого состояния.
    fn note_titles(screen: &Screen) -> Vec<String> {
        screen
            .tree()
            .roots
            .iter()
            .filter(|node| node.id == "n:empty")
            .flat_map(|node| node.look.actions.iter())
            .filter_map(|action| action.title.clone())
            .collect()
    }

    #[test]
    fn empty_workspace_asks_for_its_removed_projects_and_links_them() {
        let empty = |workspace: &str, catalog: u64| Projections {
            workspace: workspace.into(),
            catalog,
            ..Projections::default()
        };
        let wanted = |workspace: &str, catalog: u64| {
            Some(TallyWanted {
                workspace: workspace.to_owned(),
                catalog,
            })
        };
        let mut lists = Lists::default();
        let mut screen = Screen::new(&mut lists, empty("w", 5));
        assert_eq!(ids(&screen), ["s:projects", "n:empty"]);
        assert_eq!(note_titles(&screen), ["Добавить проект"]);
        assert_eq!(screen.tally_wanted(), wanted("w", 5));

        // Число другого воркспейса не читается.
        screen.set_tally(&mut lists, tally("other", 9, 7));
        assert_eq!(note_titles(&screen), ["Добавить проект"]);
        assert_eq!(screen.tally_wanted(), wanted("w", 5));

        screen.set_tally(&mut lists, tally("w", 2, 5));
        assert_eq!(
            note_titles(&screen),
            ["Добавить проект", "Убранные в каталоге · 2"]
        );
        assert_eq!(screen.tally_wanted(), None);
        assert_eq!(check_tree_list(screen.tree()), Ok(()));
        // Ответ старее принятого число не меняет.
        screen.set_tally(&mut lists, tally("w", 7, 4));
        assert_eq!(
            note_titles(&screen),
            ["Добавить проект", "Убранные в каталоге · 2"]
        );

        // Каталог сменился: прежнее число показано, пока не пришло свежее.
        screen.project(&mut lists, empty("w", 6));
        assert_eq!(
            note_titles(&screen),
            ["Добавить проект", "Убранные в каталоге · 2"]
        );
        assert_eq!(screen.tally_wanted(), wanted("w", 6));
        // Движение списка и клавиша строки на строке без записи экран не ломают.
        assert_eq!(
            screen.intent(&mut lists, &ViewIntent::List(ListMove::Down), 3),
            None
        );
        assert_eq!(screen.key(&mut lists, RowKeyAction::Open), None);
        screen.set_tally(&mut lists, tally("w", 0, 6));
        assert_eq!(note_titles(&screen), ["Добавить проект"]);
        assert_eq!(screen.tally_wanted(), None);

        // Тело перешло в другой воркспейс: число прежнего в нём не показано.
        screen.set_tally(&mut lists, tally("w", 4, 7));
        screen.project(&mut lists, empty("v", 7));
        assert_eq!(note_titles(&screen), ["Добавить проект"]);
        assert_eq!(screen.tally_wanted(), wanted("v", 7));
    }

    #[test]
    fn removed_projects_are_read_only_for_the_empty_workspace() {
        let mut lists = Lists::default();
        // Открытая область: убранные не читаются.
        let screen = Screen::new(&mut lists, world());
        assert_eq!(screen.tally_wanted(), None);

        // Проекты есть, список пуст: «Выбрать проекты» без ссылки и без чтения.
        let unlisted = Projections {
            workspace: "u".into(),
            catalog: 5,
            projects: vec![project("z", None, &[])],
            ..Projections::default()
        };
        let mut screen = Screen::new(&mut lists, unlisted.clone());
        assert_eq!(note_titles(&screen), ["Выбрать проекты"]);
        assert_eq!(screen.tally_wanted(), None);
        screen.set_tally(&mut lists, tally("u", 3, 5));
        assert_eq!(note_titles(&screen), ["Выбрать проекты"]);

        // Под фильтром строки пустого воркспейса нет, и число не читается.
        let mut screen = Screen::new(
            &mut lists,
            Projections {
                projects: Vec::new(),
                ..unlisted
            },
        );
        assert!(screen.tally_wanted().is_some());
        screen.intent(&mut lists, &filter("a"), 3);
        assert_eq!(screen.tally_wanted(), None);
    }

    fn ids(screen: &Screen) -> Vec<String> {
        screen.shown().iter().map(node_id).collect()
    }

    fn select(id: &str) -> TreeListIntent {
        TreeListIntent::Select { id: id.to_owned() }
    }

    #[test]
    fn every_host_intent_is_taken_and_moves_the_selection_of_the_tree() {
        let mut lists = Lists::default();
        let mut screen = Screen::new(&mut lists, world());
        assert_eq!(screen.tree().selected.as_deref(), Some("w:b1"));
        assert_eq!(
            ids(&screen),
            [
                "s:projects",
                "p:a",
                "p:b",
                "w:b1",
                "w:b2",
                "p:c",
                "s:sessions"
            ]
        );
        for step in ListMove::ALL {
            // Ни одно движение не ломает экран, в том числе на краях.
            screen.intent(&mut lists, &ViewIntent::List(step), 3);
        }
        screen.intent(&mut lists, &ViewIntent::List(ListMove::Top), 3);
        assert_eq!(screen.tree().selected.as_deref(), Some("p:a"));
        let open = screen.intent(&mut lists, &ViewIntent::List(ListMove::Activate), 3);
        assert_eq!(
            open.map(|ask| (ask.intent, ask.args)),
            Some((Intent::ProjectOpen, json!({"project": "a"})))
        );
        // Раскрытие меняет строки и дерево без команды.
        assert_eq!(
            screen.intent(&mut lists, &ViewIntent::List(ListMove::Expand), 3),
            None
        );
        assert!(ids(&screen).contains(&"w:a1".to_owned()));
        assert!(screen.tree().expanded.contains("p:a"));
    }

    #[test]
    fn sessions_are_the_bottom_tree_and_the_rest_is_the_top_one() {
        let mut lists = Lists::default();
        let mut screen = Screen::new(&mut lists, world());
        let tree_ids = |state: &TreeListState| -> Vec<String> {
            state.rows().into_iter().map(|row| row.id).collect()
        };
        let bottom = tree_ids(screen.bottom());
        assert_eq!(bottom, ["s:sessions"]);
        assert_eq!([tree_ids(screen.tree()), bottom].concat(), ids(&screen));
        assert_eq!(screen.tree().label, LABEL);
        assert_eq!(screen.bottom().label, SESSIONS_LABEL);
        assert_eq!(check_tree_list(screen.tree()), Ok(()));
        assert_eq!(check_tree_list(screen.bottom()), Ok(()));
        // Курсор стоит в верхней части: выбора у нижнего дерева нет.
        assert_eq!(screen.bottom().selected, None);

        // Движение курсора и раскрытие нижнюю часть не перестраивают: её корни прежние.
        let roots = Rc::clone(&screen.bottom().roots);
        screen.intent(&mut lists, &ViewIntent::List(ListMove::Up), 10);
        screen.intent(&mut lists, &ViewIntent::List(ListMove::Collapse), 10);
        assert!(Rc::ptr_eq(&roots, &screen.bottom().roots));

        // Без области маршрута нижней части нет, верхняя несёт все строки.
        let mut home = world();
        home.route = None;
        screen.project(&mut lists, home);
        assert!(screen.bottom().roots.is_empty());
        assert_eq!(check_tree_list(screen.bottom()), Ok(()));
        assert_eq!(tree_ids(screen.tree()), ids(&screen));
        assert!(!ids(&screen).is_empty());
    }

    #[test]
    fn screen_without_rows_takes_every_intent() {
        let mut lists = Lists::default();
        let empty = Projections {
            workspace: "w".into(),
            ..Projections::default()
        };
        let mut screen = Screen::new(&mut lists, empty);
        for step in ListMove::ALL {
            assert_eq!(
                screen.intent(&mut lists, &ViewIntent::List(step), 0),
                None,
                "{step:?}"
            );
        }
        assert_eq!(screen.intent(&mut lists, &filter("а"), 0), None);
        assert_eq!(screen.intent(&mut lists, &filter(""), 0), None);
        for key in RowKeyAction::ALL {
            assert_eq!(screen.key(&mut lists, key), None, "{key:?}");
        }
        assert_eq!(screen.rename_begin(&mut lists), None);
        assert_eq!(screen.tree().selected, None);
    }

    #[test]
    fn filter_keeps_the_last_rows_until_a_fresh_answer_and_acts_on_none_of_them() {
        let mut lists = Lists::default();
        let mut screen = Screen::new(&mut lists, world());
        let plain = ids(&screen);

        screen.intent(&mut lists, &filter("b"), 3);
        assert_eq!(
            screen.wanted(&mut lists),
            Some(Wanted {
                query: "b".into(),
                catalog: 5
            })
        );
        assert_eq!(ids(&screen), plain, "список не гаснет до выдачи");
        // Показанные строки устарели: курсора на них нет, клавиши и нажатия не действуют.
        assert_eq!(screen.tree().selected, None);
        assert_eq!(screen.key(&mut lists, RowKeyAction::ToggleListed), None);
        assert_eq!(
            screen.press(&mut lists, &TreeListIntent::Activate { id: "p:a".into() }),
            None
        );

        // Ответ на другой запрос и ответ старее каталога не читаются.
        screen.set_hits(&mut lists, hits("bb", 9, &["a"], &[]));
        screen.set_hits(&mut lists, hits("b", 4, &["a"], &[]));
        assert_eq!(ids(&screen), plain);
        assert!(screen.wanted(&mut lists).is_some());

        screen.set_hits(&mut lists, hits("b", 5, &["b"], &["z"]));
        assert_eq!(screen.wanted(&mut lists), None);
        assert_eq!(ids(&screen), ["p:b", "s:outside", "p:z", "s:sessions"]);
        assert_eq!(screen.tree().selected.as_deref(), Some("p:b"));
        // Опоздавший ответ на прежний запрос годную выдачу не заменяет.
        screen.set_hits(&mut lists, hits("bb", 9, &["a"], &[]));
        assert_eq!(screen.wanted(&mut lists), None);
        assert_eq!(ids(&screen), ["p:b", "s:outside", "p:z", "s:sessions"]);

        // Правка каталога: выдача устарела, строки остаются до новой, более старый ответ отброшен.
        let mut newer = world();
        newer.catalog = 7;
        screen.project(&mut lists, newer);
        assert_eq!(
            screen.wanted(&mut lists),
            Some(Wanted {
                query: "b".into(),
                catalog: 7
            })
        );
        assert_eq!(ids(&screen).len(), 4);
        screen.set_hits(&mut lists, hits("b", 8, &["b"], &[]));
        screen.set_hits(&mut lists, hits("b", 7, &["b"], &["z"]));
        assert_eq!(ids(&screen), ["p:b", "s:sessions"]);
    }

    #[test]
    fn opening_a_project_of_the_filter_clears_it_and_keeps_the_cursor() {
        let mut lists = Lists::default();
        let mut screen = Screen::new(&mut lists, world());
        screen.intent(&mut lists, &filter("z"), 3);
        screen.set_hits(&mut lists, hits("z", 5, &[], &["z"]));
        assert_eq!(screen.tree().selected.as_deref(), Some("p:z"));

        // `x` в «Не в списке» фильтр не снимает.
        let show = screen.key(&mut lists, RowKeyAction::ToggleListed).unwrap();
        assert_eq!(show.intent, Intent::ProjectShow);
        assert!(!show.clear_filter);
        assert!(screen.wanted(&mut lists).is_none());
        assert_eq!(ids(&screen).len(), 3);

        // Открытие проекта вне списка: фильтр снят, строки без фильтра его ещё не несут.
        let open = screen
            .intent(&mut lists, &ViewIntent::List(ListMove::Activate), 3)
            .unwrap();
        assert_eq!(open.intent, Intent::ProjectOpen);
        assert!(open.clear_filter);
        assert_eq!(lists.of(&world()).query(), "");
        assert!(!ids(&screen).contains(&"p:z".to_owned()));
        assert!(ids(&screen).contains(&"p:a".to_owned()));

        // Открытие участника списка: курсор остаётся на нём.
        screen.intent(&mut lists, &filter("c"), 3);
        screen.set_hits(&mut lists, hits("c", 5, &["c"], &[]));
        let open = screen
            .press(&mut lists, &TreeListIntent::Activate { id: "p:c".into() })
            .unwrap();
        assert!(open.clear_filter);
        assert_eq!(screen.wanted(&mut lists), None);
        assert_eq!(screen.tree().selected.as_deref(), Some("p:c"));
        assert_eq!(ids(&screen).len(), 7);
    }

    /// Мир после открытия проекта `z` вне списка: маршрут на его области `z1`.
    fn world_at_z() -> Projections {
        let mut world = world();
        world.route = Some(RouteView::Workbench {
            project: "z".into(),
            workbench: "z1".into(),
        });
        world.projects[3] = project("z", None, &["z1"]);
        world
    }

    /// Экран, на котором проект `z` открыт клавишей из выдачи фильтра: маршрут ещё прежний.
    fn asked_to_open_z(lists: &mut Lists) -> Screen {
        let mut screen = Screen::new(lists, world());
        screen.intent(lists, &filter("z"), 3);
        screen.set_hits(lists, hits("z", 5, &[], &["z"]));
        let open = screen
            .intent(lists, &ViewIntent::List(ListMove::Activate), 3)
            .unwrap();
        assert_eq!(open.intent, Intent::ProjectOpen);
        assert_eq!(screen.tree().selected.as_deref(), Some("p:a"));
        screen
    }

    #[test]
    fn opened_project_outside_the_list_takes_the_cursor_when_its_row_comes() {
        // То же тело получает новый маршрут.
        let mut lists = Lists::default();
        let mut screen = asked_to_open_z(&mut lists);
        screen.project(&mut lists, world_at_z());
        assert_eq!(screen.tree().selected.as_deref(), Some("p:z"));
        assert_eq!(ids(&screen).last().map(String::as_str), Some("s:sessions"));

        // Тело области открытого проекта строится заново над тем же состоянием списка.
        let mut lists = Lists::default();
        asked_to_open_z(&mut lists);
        let body = Screen::new(&mut lists, world_at_z());
        assert_eq!(body.tree().selected.as_deref(), Some("p:z"));

        // Двойной щелчок по совпадению вне списка.
        let mut lists = Lists::default();
        let mut screen = Screen::new(&mut lists, world());
        screen.intent(&mut lists, &filter("z"), 3);
        screen.set_hits(&mut lists, hits("z", 5, &[], &["z"]));
        let open = screen
            .press(&mut lists, &TreeListIntent::Activate { id: "p:z".into() })
            .unwrap();
        assert!(open.clear_filter);
        screen.project(&mut lists, world_at_z());
        assert_eq!(screen.tree().selected.as_deref(), Some("p:z"));

        // Курсор, поставленный после открытия, новому маршруту не уступает.
        screen.intent(&mut lists, &ViewIntent::List(ListMove::Up), 3);
        let moved = screen.tree().selected.clone();
        assert_ne!(moved.as_deref(), Some("p:z"));
        screen.project(&mut lists, world_at_z());
        assert_eq!(screen.tree().selected, moved);
    }

    #[test]
    fn awaited_project_is_dropped_by_a_move_a_query_and_another_route() {
        // Движение курсора до прихода маршрута.
        let mut lists = Lists::default();
        let mut screen = asked_to_open_z(&mut lists);
        screen.intent(&mut lists, &ViewIntent::List(ListMove::Down), 3);
        assert_eq!(screen.tree().selected.as_deref(), Some("p:b"));
        screen.project(&mut lists, world_at_z());
        assert_eq!(screen.tree().selected.as_deref(), Some("p:b"));

        // Щелчок по другой строке.
        let mut lists = Lists::default();
        let mut screen = asked_to_open_z(&mut lists);
        screen.press(&mut lists, &select("p:c"));
        screen.project(&mut lists, world_at_z());
        assert_eq!(screen.tree().selected.as_deref(), Some("p:c"));

        // Новый запрос фильтра.
        let mut lists = Lists::default();
        let mut screen = asked_to_open_z(&mut lists);
        screen.intent(&mut lists, &filter("c"), 3);
        screen.intent(&mut lists, &filter(""), 3);
        screen.project(&mut lists, world_at_z());
        assert_ne!(screen.tree().selected.as_deref(), Some("p:z"));

        // Маршрут пришёл к другому проекту: открытие не состоялось, позже проект курсор не берёт.
        let mut lists = Lists::default();
        let mut screen = asked_to_open_z(&mut lists);
        let mut elsewhere = world();
        elsewhere.route = Some(RouteView::Workbench {
            project: "a".into(),
            workbench: "a1".into(),
        });
        screen.project(&mut lists, elsewhere);
        assert_eq!(screen.tree().selected.as_deref(), Some("p:a"));
        screen.project(&mut lists, world_at_z());
        assert_eq!(screen.tree().selected.as_deref(), Some("p:a"));
    }

    #[test]
    fn presses_of_the_tree_follow_the_keys_of_the_row() {
        let mut lists = Lists::default();
        let mut screen = Screen::new(&mut lists, world());

        assert_eq!(screen.press(&mut lists, &select("p:c")), None);
        assert_eq!(screen.tree().selected.as_deref(), Some("p:c"));
        // Заголовок, текст и узел, которого нет, курсор не получают.
        assert_eq!(screen.press(&mut lists, &select("s:projects")), None);
        assert_eq!(screen.press(&mut lists, &select("p:нет")), None);
        assert_eq!(screen.tree().selected.as_deref(), Some("p:c"));

        let toggle = |id: &str, expand| TreeListIntent::Toggle {
            id: id.to_owned(),
            expand,
        };
        assert_eq!(screen.press(&mut lists, &toggle("p:a", true)), None);
        assert!(screen.tree().expanded.contains("p:a"));
        // Повтор того же раскрытия состояние не переворачивает.
        screen.press(&mut lists, &toggle("p:a", true));
        assert!(screen.tree().expanded.contains("p:a"));
        screen.press(&mut lists, &toggle("p:a", false));
        assert!(!screen.tree().expanded.contains("p:a"));

        let open = screen
            .press(&mut lists, &TreeListIntent::Activate { id: "w:b2".into() })
            .unwrap();
        assert_eq!(
            (open.intent, open.args),
            (Intent::WorkbenchOpen, json!({"workbench": "b2"}))
        );
        assert_eq!(screen.tree().selected.as_deref(), Some("w:b2"));

        let action = |id: &str, action: &str| TreeListIntent::Action {
            id: id.to_owned(),
            action: action.to_owned(),
        };
        let quick = screen
            .press(&mut lists, &action("p:a", ACTION_QUICK))
            .unwrap();
        assert_eq!(
            (quick.intent, quick.args),
            (Intent::ProjectHide, json!({"projects": ["a"]}))
        );
        assert_eq!(screen.tree().selected.as_deref(), Some("p:a"));
        // «Действия» команды ядра не несут, курсор от них не уходит.
        assert_eq!(screen.press(&mut lists, &action("p:c", ACTION_MORE)), None);
        assert_eq!(screen.tree().selected.as_deref(), Some("p:a"));
        // `+` раздела «Проекты» — выбор проектов, ссылка на каталог — каталог; курсор на месте.
        let ask = |ask: Option<Ask>| ask.map(|ask| (ask.intent, ask.args));
        assert_eq!(
            ask(screen.press(&mut lists, &action("s:projects", ACTION_ADD))),
            Some((Intent::ProjectPicker, json!({})))
        );
        // Без фильтра ссылка ведёт в раздел «Убранные», с фильтром — в «Все» с его запросом.
        assert_eq!(
            ask(screen.press(&mut lists, &action("n:empty", ACTION_CATALOG))),
            Some((
                Intent::ProjectsManage,
                json!({"section": "removed", "query": ""})
            ))
        );
        assert_eq!(screen.tree().selected.as_deref(), Some("p:a"));
        screen.intent(&mut lists, &filter(" pay "), 3);
        assert_eq!(
            ask(screen.press(&mut lists, &action("n:cap", ACTION_CATALOG))),
            Some((
                Intent::ProjectsManage,
                json!({"section": "all", "query": "pay"})
            ))
        );
    }

    /// `a` открывает выбор проектов в любой зоне, где бы ни стоял курсор, и в пустом списке.
    #[test]
    fn pick_key_asks_for_the_picker_everywhere_and_in_an_empty_list() {
        for projections in [world(), Projections::default()] {
            let mut lists = Lists::default();
            let mut screen = Screen::new(&mut lists, projections);
            for pane in [Pane::Tree, Pane::Overview, Pane::Strip] {
                screen.set_pane(&mut lists, pane);
                match screen.act(&mut lists, RowAction::Pick) {
                    Some(Acted::Ask(ask)) => {
                        assert_eq!((ask.intent, ask.args), (Intent::ProjectPicker, json!({})));
                    }
                    other => panic!("{pane:?}: {other:?}"),
                }
            }
        }
    }

    #[test]
    fn key_actions_act_on_the_row_under_the_cursor() {
        let mut lists = Lists::default();
        let mut screen = Screen::new(&mut lists, world());
        screen.press(&mut lists, &select("p:c"));
        let asked = |screen: &mut Screen, lists: &mut Lists, key| match screen
            .act(lists, RowAction::Key(key))
        {
            Some(Acted::Ask(ask)) => Some((ask.intent, ask.args)),
            Some(Acted::Field) => panic!("клавиша команды поле не открывает"),
            None => None,
        };
        assert_eq!(
            asked(&mut screen, &mut lists, RowKeyAction::ToggleListed),
            Some((Intent::ProjectHide, json!({"projects": ["c"]})))
        );
        assert_eq!(
            asked(&mut screen, &mut lists, RowKeyAction::OrderUp),
            Some((Intent::ProjectOrder, json!({"project": "c", "to": 2})))
        );
        // Последний участник ниже не идёт, проект в списке не возвращают: действие к строке
        // не относится.
        assert_eq!(
            asked(&mut screen, &mut lists, RowKeyAction::OrderDown),
            None
        );
        assert_eq!(asked(&mut screen, &mut lists, RowKeyAction::Restore), None);
        assert_eq!(
            asked(&mut screen, &mut lists, RowKeyAction::Remove),
            Some((Intent::ProjectRemove, json!({"projects": ["c"]})))
        );

        // Поле имени открывается на строке проекта и команды не шлёт.
        assert_eq!(
            screen.act(&mut lists, RowAction::Rename),
            Some(Acted::Field)
        );
        assert_eq!(screen.renaming(), Some("c"));
        assert_eq!(edit_rows(screen.tree()), ["p:c"]);
        screen.rename_cancel();

        // На строке области действий строки проекта нет.
        screen.press(&mut lists, &select("w:b2"));
        assert_eq!(screen.act(&mut lists, RowAction::Rename), None);
        assert_eq!(asked(&mut screen, &mut lists, RowKeyAction::Remove), None);
    }

    /// Намерение клавиши строки: имя и поля.
    fn ask_of(
        screen: &mut Screen,
        lists: &mut Lists,
        key: RowKeyAction,
    ) -> Option<(Intent, serde_json::Value)> {
        match screen.act(lists, RowAction::Key(key)) {
            Some(Acted::Ask(ask)) => Some((ask.intent, ask.args)),
            Some(Acted::Field) => panic!("клавиша команды поле не открывает"),
            None => None,
        }
    }

    /// Узлы дерева по порядку показа вместе с детьми.
    fn node_ids(state: &TreeListState) -> Vec<String> {
        fn walk(nodes: &[shellio_appkit::TreeNode], out: &mut Vec<String>) {
            for node in nodes {
                out.push(node.id.clone());
                walk(&node.children, out);
            }
        }
        let mut out = Vec::new();
        walk(&state.roots, &mut out);
        out
    }

    /// Экран с видом зоны.
    /// Показанные строки тела: обзор и крошки или дерево.
    fn shown(screen: &Screen) -> &TreeListState {
        screen.aside().unwrap_or(screen.tree())
    }

    fn paned(lists: &mut Lists, projections: Projections, pane: Pane) -> Screen {
        let mut screen = Screen::new(lists, projections);
        screen.set_pane(lists, pane);
        screen
    }

    /// Контракт намерений вида (ADR-0008, «Уточнено в P1.6 (планирование)»): в каждой зоне экран
    /// с видом этой зоны принимает каждое намерение объявленных признаков манифеста с исходом в
    /// своём состоянии, а каждое действие строки манифеста исполнимо в виде, через который
    /// представление называет его достижимым: прямо — в виде зоны, через `zoom` — в виде центра.
    /// Вид отдаёт намерения хоста и действия строки экрану как есть и отвечает `Handled::Yes`;
    /// фильтр в обзоре и крошках он отклоняет — там его отклонение и проверяется.
    #[test]
    fn screen_accepts_every_declared_intent_in_every_zone() {
        use std::collections::BTreeSet;

        use shellio_layout::{Geometry, Zone};
        use shellio_plugin_api::{PanelModel, Via};
        use shellio_plugin_view::{Handled, check_intents};

        use crate::ask::ROW_KEYS;
        use crate::model::{BAR, FULL, MANIFEST, Model, SIDE};

        let intents = ViewIntent::declared(MANIFEST.list_keys, MANIFEST.filter);
        assert_eq!(
            intents.len(),
            ListMove::ALL.len() + 2,
            "плагин объявил оба признака"
        );
        // Боковая, широкая и низкая панель в каждой зоне.
        let mut cases = Vec::new();
        for zone in Zone::ALL {
            for (width, height) in [(300.0, 400.0), (900.0, 500.0), (900.0, 200.0)] {
                cases.push((format!("{zone:?} {width}×{height}"), (zone, width, height)));
            }
        }
        let mut variants = BTreeSet::new();
        let mut moved = 0;
        let refusals = check_intents(cases.clone(), &intents, |&(zone, width, height), intent| {
            let presentation = Model.adapt(&Geometry::of(zone, width, height), &());
            variants.insert(presentation.variant);
            let [region] = presentation.regions.as_slice() else {
                return Handled::No;
            };
            let page = if region.frame.height < 300.0 { 3 } else { 10 };
            let mut lists = Lists::default();
            let mut screen = paned(&mut lists, world(), Pane::of(presentation.variant));
            // Обзору и крошкам фильтровать нечего: экран текст не берёт, вид отвечает
            // `Handled::No`. Сбоку фильтр берётся всегда.
            if matches!(intent, ViewIntent::Filter { .. }) && !screen.filterable() {
                screen.intent(&mut lists, &filter("a"), page);
                let declined = presentation.variant != SIDE && screen.query(&mut lists).is_empty();
                return if declined { Handled::Yes } else { Handled::No };
            }
            let before = shown(&screen).selected.clone();
            screen.intent(&mut lists, intent, page);
            let taken = match intent {
                ViewIntent::List(_) => {
                    if shown(&screen).selected != before {
                        moved += 1;
                    }
                    shown(&screen).selected.is_some() && check_tree_list(shown(&screen)).is_ok()
                }
                ViewIntent::Filter { text } => screen.query(&mut lists) == *text,
            };
            if taken { Handled::Yes } else { Handled::No }
        });
        assert_eq!(refusals, []);
        assert_eq!(
            variants.into_iter().collect::<Vec<_>>(),
            [BAR, FULL, SIDE],
            "намерения проверены в каждом представлении"
        );
        assert!(moved > 0, "движения списка меняют курсор");

        // Действия строки: каждое имя манифеста исполнимо на строке живого проекта или на строке
        // «Убран» того вида, через который представление зоны называет его достижимым.
        let mut gone = world();
        let removed = gone.projects.remove(1);
        gone.removed_current = Some(removed);
        for (_, (zone, width, height)) in cases {
            let presentation = Model.adapt(&Geometry::of(zone, width, height), &());
            for (key, name, action) in ROW_KEYS {
                let Some(reach) = presentation.reach.iter().find(|reach| reach.action == name)
                else {
                    panic!("{zone:?}: «{name}» не названо достижимым");
                };
                // `zoom` показывает панель в геометрии центра.
                let pane = match reach.via {
                    Via::Direct => Pane::of(presentation.variant),
                    Via::Zoom => Pane::of(
                        Model
                            .adapt(&Geometry::of(Zone::Center, width, height), &())
                            .variant,
                    ),
                    Via::Drill => panic!("{zone:?}: «{name}» вглубь, а вглубь вида нет"),
                };
                let acted = [world(), gone.clone()].into_iter().any(|projections| {
                    let mut lists = Lists::default();
                    let rows = node_ids(shown(&paned(&mut lists, projections.clone(), pane)));
                    rows.iter().any(|id| {
                        let mut lists = Lists::default();
                        let mut screen = paned(&mut lists, projections.clone(), pane);
                        screen.press(&mut lists, &select(id));
                        screen.act(&mut lists, action).is_some()
                    })
                });
                assert!(
                    acted,
                    "{zone:?}: «{name}» ({key}) не исполнимо ни на одной строке"
                );
            }
        }
    }

    #[test]
    fn center_shows_the_overview_and_its_keys_act_on_the_open_project() {
        let mut lists = Lists::default();
        let mut screen = paned(&mut lists, world(), Pane::Overview);
        assert_eq!(screen.pane(), Pane::Overview);
        assert_eq!(shown(&screen).label, crate::zones::OVERVIEW_LABEL);
        assert!(screen.bottom().roots.is_empty(), "в центре «Сессий» нет");
        // Курсор начинает с области маршрута и ходит по проекту и его областям.
        assert_eq!(shown(&screen).selected.as_deref(), Some("w:b1"));
        screen.intent(&mut lists, &ViewIntent::List(ListMove::Down), 10);
        assert_eq!(shown(&screen).selected.as_deref(), Some("w:b2"));
        assert_eq!(screen.overview().unwrap().selected.as_deref(), Some("w:b2"));
        screen.intent(&mut lists, &ViewIntent::List(ListMove::Top), 10);
        assert_eq!(shown(&screen).selected.as_deref(), Some("p:b"));
        assert_eq!(screen.overview().unwrap().selected.as_deref(), Some("p:b"));
        let ask = screen.intent(&mut lists, &ViewIntent::List(ListMove::Bottom), 10);
        assert_eq!(ask, None);
        let ask = screen.intent(&mut lists, &ViewIntent::List(ListMove::Activate), 10);
        assert_eq!(
            ask.map(|ask| (ask.intent, ask.args)),
            Some((Intent::WorkbenchOpen, json!({"workbench": "b2"})))
        );
        // Курсор дерева воркспейса обзор не трогает.
        assert_eq!(
            lists.of(&world()).cursor(),
            Some(&RowKey::Workbench("b1".into()))
        );

        // Клавиши строки относятся к открытому проекту, где бы ни стоял курсор.
        assert_eq!(
            ask_of(&mut screen, &mut lists, RowKeyAction::ToggleListed),
            Some((Intent::ProjectHide, json!({"projects": ["b"]})))
        );
        assert_eq!(
            ask_of(&mut screen, &mut lists, RowKeyAction::OrderUp),
            Some((Intent::ProjectOrder, json!({"project": "b", "to": 1})))
        );
        assert_eq!(ask_of(&mut screen, &mut lists, RowKeyAction::Restore), None);
        // Фильтр обзору не адресован: текст списка не меняется. Фильтр, оставленный в колонке,
        // `J` и `K` обзора не отключает.
        assert!(!screen.filterable());
        screen.intent(&mut lists, &filter("a"), 10);
        assert_eq!(screen.query(&mut lists), "");
        lists.of(&world()).set_filter("a");
        assert_eq!(
            ask_of(&mut screen, &mut lists, RowKeyAction::OrderUp),
            Some((Intent::ProjectOrder, json!({"project": "b", "to": 1})))
        );
        lists.of(&world()).set_filter("");

        // Поле имени — у строки проекта обзора.
        assert_eq!(
            screen.act(&mut lists, RowAction::Rename),
            Some(Acted::Field)
        );
        assert_eq!(edit_rows(shown(&screen)), ["p:b"]);
        let overview = screen.overview().unwrap();
        assert_eq!(overview.edit.as_deref(), Some(crate::outline::RENAME_LABEL));
        assert_eq!(overview.head, "p:b");
        let commit = TreeListIntent::Commit {
            id: "p:b".into(),
            text: "новое".into(),
        };
        assert_eq!(
            screen
                .press(&mut lists, &commit)
                .map(|ask| (ask.intent, ask.args)),
            Some((
                Intent::ProjectRename,
                json!({"project": "b", "title": "новое"})
            ))
        );
        assert!(edit_rows(shown(&screen)).is_empty());
        assert_eq!(screen.overview().unwrap().edit, None);

        // Без открытого проекта центр показывает дерево.
        let mut home = world();
        home.route = Some(RouteView::Home);
        let screen = paned(&mut lists, home, Pane::Overview);
        assert_eq!(screen.pane(), Pane::Tree);
        assert_eq!(shown(&screen).label, crate::outline::LABEL);
    }

    #[test]
    fn bottom_shows_the_crumbs_and_only_restore_acts_there() {
        let mut lists = Lists::default();
        let mut screen = paned(&mut lists, world(), Pane::Strip);
        assert_eq!(screen.pane(), Pane::Strip);
        assert_eq!(
            node_ids(shown(&screen)),
            [crate::zones::CRUMBS_ID, "w:b1", "w:b2"]
        );
        assert_eq!(shown(&screen).selected.as_deref(), Some("w:b1"));
        screen.intent(&mut lists, &ViewIntent::List(ListMove::Down), 3);
        let ask = screen.press(&mut lists, &TreeListIntent::Activate { id: "w:b2".into() });
        assert_eq!(
            ask.map(|ask| (ask.intent, ask.args)),
            Some((Intent::WorkbenchOpen, json!({"workbench": "b2"})))
        );
        for key in RowKeyAction::ALL {
            assert_eq!(ask_of(&mut screen, &mut lists, key), None, "{key:?}");
        }
        assert_eq!(screen.act(&mut lists, RowAction::Rename), None);

        // Убранный проект маршрута возвращают клавиша `u` и кнопка «Вернуть» у крошек.
        let mut gone = world();
        let removed = gone.projects.remove(1);
        gone.removed_current = Some(removed);
        let mut screen = paned(&mut lists, gone, Pane::Strip);
        let restore = Some((Intent::ProjectRestore, json!({"projects": ["b"]})));
        assert_eq!(
            ask_of(&mut screen, &mut lists, RowKeyAction::Restore),
            restore
        );
        let pressed = screen.press(
            &mut lists,
            &TreeListIntent::Action {
                id: crate::zones::CRUMBS_ID.into(),
                action: crate::zones::ACTION_RESTORE.into(),
            },
        );
        assert_eq!(pressed.map(|ask| (ask.intent, ask.args)), restore);
    }

    #[test]
    fn bar_follows_the_cursor_and_its_buttons_act_like_the_rows() {
        let mut lists = Lists::default();
        let mut screen = paned(&mut lists, world(), Pane::Strip);
        let state = screen.bar().unwrap();
        assert_eq!(
            state.selected.as_deref(),
            Some("w:b1"),
            "курсор на области маршрута"
        );
        screen.intent(&mut lists, &ViewIntent::List(ListMove::Down), 3);
        assert_eq!(screen.bar().unwrap().selected.as_deref(), Some("w:b2"));
        // `Enter` открывает область под курсором.
        let ask = screen.intent(&mut lists, &ViewIntent::List(ListMove::Activate), 3);
        assert_eq!(
            ask.map(|ask| (ask.intent, ask.args)),
            Some((Intent::WorkbenchOpen, json!({"workbench": "b2"})))
        );
        // Нажатие кнопки области ставит на неё курсор и открывает её.
        let ask = screen.bar_press(&mut lists, "w:b1");
        assert_eq!(
            ask.map(|ask| (ask.intent, ask.args)),
            Some((Intent::WorkbenchOpen, json!({"workbench": "b1"})))
        );
        assert_eq!(screen.bar().unwrap().selected.as_deref(), Some("w:b1"));
        // «+» — форма новой рабочей области.
        assert_eq!(
            screen
                .bar_press(&mut lists, crate::zones::ACTION_NEW)
                .map(|ask| (ask.intent, ask.args)),
            Some((Intent::WorkbenchNew, json!({})))
        );
        // «Выбрать проекты» — выбор проектов.
        assert_eq!(
            screen
                .bar_press(&mut lists, crate::outline::ACTION_ADD)
                .map(|ask| (ask.intent, ask.args)),
            Some((Intent::ProjectPicker, json!({})))
        );
        assert_eq!(screen.bar_press(&mut lists, "p:b"), None);

        // «Вернуть» убранного проекта маршрута.
        let mut gone = world();
        let removed = gone.projects.remove(1);
        gone.removed_current = Some(removed);
        let mut screen = paned(&mut lists, gone, Pane::Strip);
        assert_eq!(
            screen
                .bar_press(&mut lists, crate::zones::ACTION_RESTORE)
                .map(|ask| (ask.intent, ask.args)),
            Some((Intent::ProjectRestore, json!({"projects": ["b"]})))
        );

        // Вне нижней зоны строки крошек нет.
        screen.set_pane(&mut lists, Pane::Tree);
        assert_eq!(screen.bar(), None);
        screen.set_pane(&mut lists, Pane::Overview);
        assert_eq!(screen.bar(), None);
    }

    #[test]
    fn moving_the_panel_switches_the_pane_and_back() {
        let mut lists = Lists::default();
        let mut screen = Screen::new(&mut lists, world());
        let tree = screen.tree().clone();
        screen.set_pane(&mut lists, Pane::Overview);
        assert_ne!(shown(&screen), &tree);
        // Обзор показывает свой компонент: дерево пусто, его строки обход доступности не видит.
        assert!(screen.tree().roots.is_empty());
        assert!(screen.overview().is_some());
        screen.set_pane(&mut lists, Pane::Strip);
        assert_eq!(shown(&screen).label, crate::zones::STRIP_LABEL);
        assert!(screen.tree().roots.is_empty());
        assert_eq!(screen.overview(), None);
        screen.set_pane(&mut lists, Pane::Tree);
        assert_eq!(screen.tree(), &tree);
        assert_eq!(screen.aside(), None);
        assert_eq!(screen.overview(), None);
        assert!(
            !screen.bottom().roots.is_empty(),
            "сбоку «Сессии» снова внизу"
        );
    }

    fn edit_rows(state: &TreeListState) -> Vec<&str> {
        state
            .roots
            .iter()
            .filter(|node| node.look.edit.is_some())
            .map(|node| node.id.as_str())
            .collect()
    }

    #[test]
    fn name_field_of_the_tree_commits_cancels_and_leaves() {
        let mut lists = Lists::default();
        let mut screen = Screen::new(&mut lists, world());
        screen.press(&mut lists, &select("p:c"));
        let commit = |text: &str| TreeListIntent::Commit {
            id: "p:c".into(),
            text: text.into(),
        };
        let leave = |text: &str| TreeListIntent::Leave {
            id: "p:c".into(),
            text: text.into(),
        };
        let cancel = TreeListIntent::Cancel { id: "p:c".into() };
        // Без открытого поля намерения поля ничего не шлют.
        assert_eq!(screen.press(&mut lists, &commit("x")), None);
        assert_eq!(screen.press(&mut lists, &leave("x")), None);

        // Поле — строка проекта под курсором: дерево годно, курсор остаётся на ней.
        assert!(screen.rename_begin(&mut lists).is_some());
        assert_eq!(edit_rows(screen.tree()), ["p:c"]);
        assert_eq!(screen.tree().selected.as_deref(), Some("p:c"));
        check_tree_list(screen.tree()).unwrap();
        assert!(edit_rows(screen.bottom()).is_empty());
        // `Enter` с пустым именем оставляет поле открытым и даёт уведомление.
        assert_eq!(screen.press(&mut lists, &commit("  ")), Some(empty_name()));
        assert_eq!(edit_rows(screen.tree()), ["p:c"]);
        // `Enter` с именем шлёт его и закрывает поле; потеря ввода вслед за ним ничего не шлёт.
        let ask = screen.press(&mut lists, &commit(" Новое ")).unwrap();
        assert_eq!(
            (ask.intent, ask.args),
            (
                Intent::ProjectRename,
                json!({"project": "c", "title": "Новое"})
            )
        );
        assert!(edit_rows(screen.tree()).is_empty());
        assert_eq!(screen.press(&mut lists, &leave("Новое")), None);

        // `Escape` закрывает поле без команды, потеря ввода вслед за ним ничего не шлёт.
        assert!(screen.rename_begin(&mut lists).is_some());
        assert_eq!(screen.press(&mut lists, &cancel), None);
        assert!(edit_rows(screen.tree()).is_empty());
        assert_eq!(screen.press(&mut lists, &leave("черновик")), None);

        // Потеря ввода — как `Enter`, но пустое имя поле закрывает.
        assert!(screen.rename_begin(&mut lists).is_some());
        let ask = screen.press(&mut lists, &leave("другое")).unwrap();
        assert_eq!(ask.args, json!({"project": "c", "title": "другое"}));
        assert!(edit_rows(screen.tree()).is_empty());
        assert!(screen.rename_begin(&mut lists).is_some());
        assert_eq!(screen.press(&mut lists, &leave(" ")), Some(empty_name()));
        assert_eq!(screen.renaming(), None);
        assert!(edit_rows(screen.tree()).is_empty());
        // Прежнее имя команды не шлёт.
        assert!(screen.rename_begin(&mut lists).is_some());
        assert_eq!(screen.press(&mut lists, &commit("C")), None);
        assert_eq!(screen.renaming(), None);
    }

    #[test]
    fn rename_field_stays_open_on_an_empty_title_and_closes_with_its_row() {
        let mut lists = Lists::default();
        let mut screen = Screen::new(&mut lists, world());
        // Курсор на области: поля нет.
        assert_eq!(screen.rename_begin(&mut lists), None);
        screen.press(&mut lists, &select("p:c"));
        assert_eq!(
            screen.rename_begin(&mut lists),
            Some(RenameField {
                project: "c".into(),
                title: "C".into()
            })
        );
        assert_eq!(screen.rename_commit(&mut lists, "  "), Rename::Empty);
        assert_eq!(screen.renaming(), Some("c"));
        // Курсор ушёл, поле правит свой проект.
        screen.press(&mut lists, &select("p:a"));
        let Rename::Ask(ask) = screen.rename_commit(&mut lists, " Новое ") else {
            panic!("ожидалось переименование");
        };
        assert_eq!(
            (ask.intent, ask.args),
            (
                Intent::ProjectRename,
                json!({"project": "c", "title": "Новое"})
            )
        );
        assert_eq!(screen.renaming(), None);
        assert_eq!(screen.rename_commit(&mut lists, "ещё"), Rename::Unchanged);

        // Проект исчез из строк, пока поле открыто: поле закрывается без команды.
        screen.press(&mut lists, &select("p:c"));
        assert!(screen.rename_begin(&mut lists).is_some());
        let mut without = world();
        without.projects.retain(|project| project.id != "c");
        screen.project(&mut lists, without);
        assert_eq!(screen.renaming(), None);
        assert_eq!(screen.rename_commit(&mut lists, "имя"), Rename::Unchanged);

        screen.press(&mut lists, &select("p:a"));
        assert!(screen.rename_begin(&mut lists).is_some());
        screen.rename_cancel();
        assert_eq!(screen.renaming(), None);
    }

    #[test]
    fn bodies_of_one_workspace_share_the_cursor_and_the_expansion() {
        let mut lists = Lists::default();
        let mut first = Screen::new(&mut lists, world());
        let mut second = Screen::new(&mut lists, world());
        first.press(&mut lists, &select("p:c"));
        first.intent(&mut lists, &ViewIntent::List(ListMove::Up), 3);
        assert_eq!(first.tree().selected.as_deref(), Some("w:b2"));
        // Второе тело видит правку после сверки.
        assert_eq!(second.tree().selected.as_deref(), Some("w:b1"));
        second.refresh(&mut lists);
        assert_eq!(second.tree().selected.as_deref(), Some("w:b2"));
    }

    fn waiting(project: &str) -> shellio_plugin_api::CauseView {
        shellio_plugin_api::CauseView {
            id: format!("cause-{project}"),
            kind: shellio_plugin_api::CauseKindView::AgentWaiting,
            project: project.to_owned(),
            title: String::new(),
            related: Vec::new(),
        }
    }

    fn root_ids(state: &TreeListState) -> Vec<&str> {
        state.roots.iter().map(|node| node.id.as_str()).collect()
    }

    #[test]
    fn left_filter_is_a_chip_above_the_rows_and_its_press_clears_the_filter() {
        use shellio_appkit::TreeRowKind;

        let mut lists = Lists::default();
        let mut screen = Screen::new(&mut lists, world());
        assert!(!root_ids(screen.tree()).contains(&QUERY_ID), "фильтра нет");

        screen.intent(&mut lists, &filter(" b "), 3);
        screen.set_hits(&mut lists, hits("b", 5, &["b"], &["z"]));
        // Плашка — первая строка верхнего дерева с запросом без краевых пробелов; в строки
        // модели и в нижнее дерево она не входит.
        assert_eq!(
            root_ids(screen.tree()),
            [QUERY_ID, "p:b", "s:outside", "p:z"]
        );
        let chip = &screen.tree().roots[0];
        assert_eq!(chip.text, "b");
        assert_eq!(chip.look.kind, TreeRowKind::Query);
        assert_eq!(chip.look.actions[0].id, ACTION_CLEAR);
        assert_eq!(chip.look.actions[0].icon.as_deref(), Some("close"));
        assert_eq!(chip.look.actions[0].tip, "Сбросить фильтр");
        assert_eq!(root_ids(screen.bottom()), ["s:sessions"]);
        assert_eq!(ids(&screen), ["p:b", "s:outside", "p:z", "s:sessions"]);
        check_tree_list(screen.tree()).unwrap();
        // Курсор плашку пропускает.
        assert_eq!(screen.tree().selected.as_deref(), Some("p:b"));
        screen.intent(&mut lists, &ViewIntent::List(ListMove::Top), 3);
        assert_eq!(screen.tree().selected.as_deref(), Some("p:b"));

        // Пока открыта строка фильтра хоста, запрос показывает она.
        screen.set_typing(&mut lists, true);
        assert!(screen.typing());
        assert_eq!(root_ids(screen.tree()), ["p:b", "s:outside", "p:z"]);
        screen.set_typing(&mut lists, false);
        assert!(!screen.typing());
        assert_eq!(root_ids(screen.tree())[0], QUERY_ID);
        // Строка фильтра хоста открывается с текстом фильтра воркспейса.
        assert_eq!(screen.query(&mut lists), "b");

        // Тело другой области воркспейса показывает ту же плашку: фильтр живёт по воркспейсу.
        let other = Screen::new(&mut lists, world());
        assert_eq!(root_ids(other.tree())[0], QUERY_ID);

        // Чужая кнопка с тем же действием фильтр не снимает.
        let stray = TreeListIntent::Action {
            id: "p:b".into(),
            action: ACTION_CLEAR.into(),
        };
        assert_eq!(screen.press(&mut lists, &stray), None);
        assert_eq!(root_ids(screen.tree())[0], QUERY_ID);

        // Нажатие плашки снимает фильтр воркспейса без команды ядра: строки прежние, выдача
        // больше не нужна.
        let clear = TreeListIntent::Action {
            id: QUERY_ID.into(),
            action: ACTION_CLEAR.into(),
        };
        assert_eq!(screen.press(&mut lists, &clear), None);
        assert_eq!(screen.wanted(&mut lists), None);
        // Закрытая строка фильтра хоста откроется пустой, и в теле другой области тоже.
        assert_eq!(screen.query(&mut lists), "");
        assert_eq!(other.query(&mut lists), "");
        assert_eq!(
            ids(&screen),
            [
                "s:projects",
                "p:a",
                "p:b",
                "w:b1",
                "w:b2",
                "p:c",
                "s:sessions"
            ]
        );
        assert_eq!(root_ids(screen.tree())[0], "s:projects");
    }

    #[test]
    fn attention_causes_mark_the_rows_of_collapsed_projects() {
        use shellio_appkit::TreeFlag;

        let mut lists = Lists::default();
        let mut world = world();
        world.causes = vec![waiting("a"), waiting("b")];
        let mut screen = Screen::new(&mut lists, world.clone());
        let flags = |screen: &Screen, id: &str| {
            screen
                .tree()
                .roots
                .iter()
                .find(|node| node.id == id)
                .map(|node| node.look.flags.clone())
        };
        // `a` свёрнут — отметка есть; `b` раскрыт маршрутом и показывает области — отметки нет.
        assert_eq!(flags(&screen, "p:a"), Some(vec![TreeFlag::Waiting]));
        assert_eq!(flags(&screen, "p:b"), Some(Vec::new()));
        assert_eq!(flags(&screen, "p:c"), Some(Vec::new()));
        // Свёрнутый `b` отметку получает, причина ушла — отметка ушла.
        let toggle = TreeListIntent::Toggle {
            id: "p:b".into(),
            expand: false,
        };
        screen.press(&mut lists, &toggle);
        assert_eq!(flags(&screen, "p:b"), Some(vec![TreeFlag::Waiting]));
        world.causes.clear();
        screen.project(&mut lists, world);
        assert_eq!(flags(&screen, "p:a"), Some(Vec::new()));
        assert_eq!(flags(&screen, "p:b"), Some(Vec::new()));
    }
}
