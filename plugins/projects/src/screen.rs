//! Состояние тела без UI: просмотр каталога, представление зоны и начатое массовое действие.
//! Клавиши действий манифеста и намерения хоста становятся чтением страницы, намерением для хоста
//! или изменением только вида.

use serde_json::json;
use shellio_appkit::SheetContent;
use shellio_plugin_api::{
    AddTab, CatalogContext, CatalogPage, Intent, PageRequest, PageSection, Refusal,
};
use shellio_plugin_view::{Answer, ListMove, SheetEvent, ViewIntent};

use crate::browse::{Browse, Catalog, Empty, Step};
use crate::bulk::{Action, Ask, Flow, Stage};
use crate::face::{BulkButton, BulkKind, Face, ListButton, Pane, ProjectAction, face};
use crate::sheet;

/// Исход действия или намерения.
#[derive(Clone, Debug, PartialEq)]
pub enum Acted {
    /// Прочитать страницу каталога: выборка изменилась.
    Read(PageRequest),
    /// Намерение для хоста.
    Ask(Ask),
    /// Шаг массового действия для хоста: `preview` или подтверждение. Его исход вид отдаёт
    /// [`Screen::answer`], поэтому он идёт через `PanelSink`, а не ответом клавиши.
    Bulk(Ask),
    /// Изменился только вид.
    Local,
    /// К строке под курсором или к представлению действие не относится.
    NotApplicable,
}

impl Acted {
    /// Чтение, если выборка изменилась, иначе изменился только вид.
    #[must_use]
    pub fn read(request: Option<PageRequest>) -> Self {
        request.map_or(Self::Local, Self::Read)
    }

    fn ask(ask: Option<Ask>) -> Self {
        ask.map_or(Self::NotApplicable, Self::Ask)
    }
}

/// Тело каталога одного воркспейса.
#[derive(Clone, Debug)]
pub struct Screen {
    catalog: Catalog,
    pane: Pane,
    flow: Option<Flow>,
    /// Ревизия каталога последних проекций.
    revision: u64,
}

impl Screen {
    /// Тело с сохранённым просмотром воркспейса и первое чтение.
    #[must_use]
    pub fn new(browse: Browse, revision: u64) -> (Self, PageRequest) {
        let (catalog, first) = Catalog::new(browse);
        let screen = Self {
            catalog,
            pane: Pane::Table,
            flow: None,
            revision,
        };
        (screen, first)
    }

    #[must_use]
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    #[must_use]
    pub fn pane(&self) -> Pane {
        self.pane
    }

    /// Начатое массовое действие: ждёт состав `preview`, показывает sheet или ждёт исхода.
    #[must_use]
    pub fn flow(&self) -> Option<&Flow> {
        self.flow.as_ref()
    }

    /// Перенос панели в другую зону: выборка и курсор те же.
    pub fn set_pane(&mut self, pane: Pane) {
        self.pane = pane;
    }

    /// Что показывает тело шириной `width`.
    #[must_use]
    pub fn face(&self, width: f64, now: i64) -> Face {
        face(&self.catalog, self.pane, width, now)
    }

    /// Новая ревизия каталога проекций: устаревшие строки перечитываются.
    pub fn project(&mut self, revision: u64) -> Option<PageRequest> {
        self.revision = self.revision.max(revision);
        self.catalog.refresh(self.revision)
    }

    /// Страница каталога. `page` — число строк, видимых в теле: показанные строки догружаются,
    /// когда курсор подходит к концу прочитанного.
    pub fn accept(&mut self, page: &CatalogPage, rows: usize) -> Option<PageRequest> {
        match self.catalog.accept(page) {
            Step::Wait => None,
            Step::Read(request) => Some(request),
            // Перечитывание, начатое при новой ревизии, по окончании сверяется с ней снова.
            Step::Shown => self
                .catalog
                .refresh(self.revision)
                .or_else(|| self.more(rows)),
        }
    }

    /// Догрузка следующей страницы, если курсор с видимыми строками подошёл к концу прочитанного.
    pub fn more(&mut self, rows: usize) -> Option<PageRequest> {
        let place = self
            .catalog
            .cursor_row()
            .and_then(|cursor| {
                self.catalog
                    .rows()
                    .iter()
                    .position(|line| line.id == cursor.id)
            })
            .unwrap_or(0);
        self.catalog.more(place + rows.max(1))
    }

    /// Намерение хоста. Детали вглубь (`l`) — только сбоку: в центре и внизу их нет.
    pub fn intent(&mut self, intent: &ViewIntent, rows: usize) -> Acted {
        match intent {
            ViewIntent::Filter { text } => Acted::read(self.catalog.set_filter(text)),
            ViewIntent::List(ListMove::Expand) if self.pane != Pane::Side => Acted::Local,
            ViewIntent::List(step) => {
                if let Some(ask) = self.catalog.list_move(*step, rows) {
                    return Acted::Ask(ask);
                }
                Acted::read(self.more(rows))
            }
        }
    }

    /// Щелчок строки `id`: курсор на ней, щелчок строки под курсором открывает проект (прототип
    /// `row`).
    pub fn press_row(&mut self, id: &str) -> Acted {
        let under = self.catalog.cursor_row().is_some_and(|line| line.id == id);
        if under {
            return Acted::Ask(open(id));
        }
        if self.catalog.set_cursor(id) {
            Acted::Local
        } else {
            Acted::NotApplicable
        }
    }

    /// `Enter` в списке на строке `id`.
    pub fn activate_row(&mut self, id: &str) -> Acted {
        if self.catalog.set_cursor(id) {
            Acted::Ask(open(id))
        } else {
            Acted::NotApplicable
        }
    }

    /// Флажок строки `id`.
    pub fn check_row(&mut self, id: &str) -> Acted {
        self.catalog.toggle(Some(id));
        Acted::Local
    }

    /// «+»/«−» списка в строке `id`: курсор на ней, показ или скрытие сразу.
    pub fn list_row(&mut self, id: &str, button: ListButton) -> Acted {
        self.catalog.set_cursor(id);
        let intent = match button {
            ListButton::Show => Intent::ProjectShow,
            ListButton::Hide => Intent::ProjectHide,
        };
        Acted::Ask(Ask {
            intent,
            args: json!({ "projects": [id] }),
        })
    }

    /// Кнопка действия в деталях проекта `id`: обработчик тот же, что у клавиши действия, но цель —
    /// только этот проект, а не выбор (`applyOne` прототипа). Переименование — поле в строке, как
    /// у его клавиши; перенос — sheet переноса окна.
    pub fn project_action(&mut self, id: &str, action: ProjectAction) -> Acted {
        let bulk = match action {
            ProjectAction::Open => return self.activate_row(id),
            ProjectAction::List(button) => return self.list_row(id, button),
            ProjectAction::Rename => return Acted::NotApplicable,
            ProjectAction::Move => {
                if !self.catalog.set_cursor(id) {
                    return Acted::NotApplicable;
                }
                return self.move_sheet(vec![id.to_owned()]);
            }
            ProjectAction::Remove => Action::Remove,
            ProjectAction::Restore => Action::Restore,
            ProjectAction::Forget => Action::Forget,
        };
        if !bulk.offered_in(self.catalog.browse().section) || !self.catalog.set_cursor(id) {
            return Acted::NotApplicable;
        }
        self.start(bulk, vec![id.to_owned()])
    }

    /// Щелчок сегмента раздела.
    pub fn set_section(&mut self, section: PageSection) -> Acted {
        Acted::read(self.catalog.set_section(section))
    }

    /// Показ с контекстом `projects.manage` (`S.open('projects')` прототипа с `tab`, `sel` и
    /// `filter`).
    pub fn reopen(&mut self, context: &CatalogContext) -> Acted {
        Acted::read(self.catalog.reopen(context.section, &context.query))
    }

    /// Форма добавления каталога на вкладке `tab`: её открывает окно (`S.projAdd` прототипа).
    /// «Добавить», «+», «Добавить папку» и `a` — «Папки», «Найти в папке» — своя вкладка.
    pub fn add_form(&self, tab: AddTab) -> Acted {
        Acted::Ask(Ask {
            intent: Intent::ProjectAddForm,
            args: tab.args(),
        })
    }

    /// Действие номер `index` пустого состояния `empty` (порядок [`crate::face::blank_card`]):
    /// «Сбросить фильтр» снимает фильтр, «Добавить папку» и «Найти в папке» открывают форму своей
    /// вкладки; недоступное «Клонировать» ничего не делает.
    pub fn blank_action(&mut self, empty: Empty, index: usize, rows: usize) -> Acted {
        match (empty, index) {
            (Empty::NoRows { filtered: true }, 0) => self.intent(
                &ViewIntent::Filter {
                    text: String::new(),
                },
                rows,
            ),
            (Empty::NoProjects, 0) => self.add_form(AddTab::Folders),
            (Empty::NoProjects, 2) => self.add_form(AddTab::Scan),
            _ => Acted::NotApplicable,
        }
    }

    /// «Снять выбор».
    pub fn clear_selection(&mut self) -> Acted {
        self.catalog.clear_selection();
        Acted::Local
    }

    /// Кнопка панели массовых действий. Цель переноса выбирает sheet переноса окна.
    pub fn bulk(&mut self, button: &BulkButton) -> Acted {
        let section = self.catalog.browse().section;
        let projects = self.catalog.selected();
        match button {
            BulkButton::Show | BulkButton::Hide => {
                let show = *button == BulkButton::Show;
                let projects: Vec<&str> = self
                    .catalog
                    .rows()
                    .iter()
                    .filter(|line| projects.contains(&line.id) && !line.removed)
                    .filter(|line| line.listed != show)
                    .map(|line| line.id.as_str())
                    .collect();
                if projects.is_empty() {
                    return Acted::NotApplicable;
                }
                let intent = if show {
                    Intent::ProjectShow
                } else {
                    Intent::ProjectHide
                };
                Acted::Ask(Ask {
                    intent,
                    args: json!({ "projects": projects }),
                })
            }
            BulkButton::Sheet(BulkKind::Move) => {
                if matches!(section, PageSection::Removed) {
                    return Acted::NotApplicable;
                }
                self.move_sheet(projects)
            }
            BulkButton::Sheet(kind) => {
                let action = kind.action("");
                if !action.offered_in(section) {
                    return Acted::NotApplicable;
                }
                self.start(action, projects)
            }
        }
    }

    /// Sheet переноса набора `projects` (`S.projMove` прототипа): намерение `project.move` без цели
    /// окно ведёт в свой sheet переноса — цель, состав и препятствия показывает он, а не каталог.
    fn move_sheet(&self, projects: Vec<String>) -> Acted {
        if projects.is_empty() {
            return Acted::NotApplicable;
        }
        Acted::Ask(Ask {
            intent: Intent::ProjectMove,
            args: json!({ "projects": projects }),
        })
    }

    /// Начало массового действия над набором: `preview`, после которого sheet показывает состав.
    fn start(&mut self, action: Action, projects: Vec<String>) -> Acted {
        match Flow::start(action, projects) {
            Some((flow, ask)) => {
                self.flow = Some(flow);
                Acted::Bulk(ask)
            }
            None => Acted::NotApplicable,
        }
    }

    /// Массовое действие с клавиши: цель — выбор, без выбора — строка под курсором.
    fn start_targets(&mut self, action: Action) -> Acted {
        if !action.offered_in(self.catalog.browse().section) {
            return Acted::NotApplicable;
        }
        let targets = self.catalog.targets();
        self.start(action, targets)
    }

    /// Массовое действие закончено или брошено.
    pub fn drop_flow(&mut self) {
        self.flow = None;
    }

    /// Шаг массового действия ждёт исхода от хоста: `preview` или подтверждение.
    #[must_use]
    pub fn awaits(&self) -> bool {
        self.flow
            .as_ref()
            .is_some_and(|flow| matches!(flow.stage(), Stage::Preview | Stage::Confirm))
    }

    /// Исход шага массового действия. Состав `preview` переводит его к sheet; исход
    /// подтверждения заканчивает действие, а отказ `set_changed` или `move_blocked` снова просит
    /// `preview` того же набора. Отказ `preview`, ответ без состава и любой другой отказ
    /// действие бросают.
    pub fn answer(&mut self, outcome: Result<Answer, Refusal>) -> Acted {
        let Some(flow) = self.flow.as_mut() else {
            return Acted::NotApplicable;
        };
        let next = match (flow.stage(), outcome) {
            (Stage::Preview, Ok(Answer::Composition(composition))) => {
                if flow.composition(composition).is_ok() {
                    return Acted::Local;
                }
                None
            }
            (Stage::Confirm, Err(refusal)) => flow.refused(&refusal.reason),
            // Состав уже показан: исход прежнего шага его не меняет.
            (Stage::Sheet(_), _) => return Acted::NotApplicable,
            (Stage::Preview | Stage::Confirm, _) => None,
        };
        match next {
            Some(ask) => Acted::Bulk(ask),
            None => {
                self.flow = None;
                Acted::Local
            }
        }
    }

    /// Подтверждение показанного состава: команда с проектами, которые проходят. Подтверждать
    /// нечего — действие брошено.
    pub fn confirm(&mut self) -> Acted {
        let Some(flow) = self.flow.as_mut() else {
            return Acted::NotApplicable;
        };
        match flow.confirm() {
            Some(ask) => Acted::Bulk(ask),
            None => {
                self.flow = None;
                Acted::NotApplicable
            }
        }
    }

    /// Sheet показанного состава: массовое действие ждёт подтверждения. Название проекта берётся из
    /// прочитанных строк, без строки — id.
    #[must_use]
    pub fn sheet(&self) -> Option<SheetContent> {
        let flow = self.flow.as_ref()?;
        let Stage::Sheet(composition) = flow.stage() else {
            return None;
        };
        let rows = self.catalog.rows();
        sheet::content(flow.action(), flow.projects(), composition, |id| {
            rows.iter()
                .find(|line| line.id == id)
                .map_or_else(|| id.to_owned(), |line| line.title.clone())
        })
    }

    /// Исход sheet окна. Кнопка действия подтверждает показанный состав; «Отменить» и закрытие
    /// без действия бросают действие. Исход sheet, которого уже не показывали, ничего не меняет.
    pub fn sheet_event(&mut self, event: SheetEvent) -> Acted {
        if !matches!(self.flow.as_ref().map(Flow::stage), Some(Stage::Sheet(_))) {
            return Acted::NotApplicable;
        }
        match event {
            SheetEvent::Action(sheet::CONFIRM) => self.confirm(),
            SheetEvent::Action(_) | SheetEvent::Dismissed => {
                self.flow = None;
                Acted::Local
            }
        }
    }

    /// Действие манифеста `name`, вызванное клавишей. `None` — действие не каталога.
    ///
    /// «Добавить» просит у окна форму каталога на «Папках», «Перенести» — sheet переноса окна для
    /// выбора или строки под курсором. «Переименовать» — поле в строке видимого среза: до него
    /// действие ни к чему не относится.
    pub fn act(&mut self, name: &str) -> Option<Acted> {
        let acted = match name {
            "projects.next_section" => Acted::read(self.catalog.next_section()),
            "projects.sort" => Acted::read(self.catalog.next_sort()),
            "projects.select" => {
                self.catalog.toggle(None);
                Acted::Local
            }
            "projects.select_all" => Acted::read(self.catalog.select_all()),
            "projects.add" => self.add_form(AddTab::Folders),
            "projects.rename" => Acted::NotApplicable,
            "projects.move" => {
                if matches!(self.catalog.browse().section, PageSection::Removed) {
                    Acted::NotApplicable
                } else {
                    self.move_sheet(self.catalog.targets())
                }
            }
            "projects.toggle_list" => Acted::ask(self.catalog.toggle_list()),
            "projects.list_up" => Acted::ask(self.catalog.order(-1)),
            "projects.list_down" => Acted::ask(self.catalog.order(1)),
            "projects.remove" => self.start_targets(Action::Remove),
            "projects.restore" => self.start_targets(Action::Restore),
            "projects.forget" => self.start_targets(Action::Forget),
            _ => return None,
        };
        Some(acted)
    }
}

fn open(id: &str) -> Ask {
    Ask {
        intent: Intent::ProjectOpen,
        args: json!({ "project": id }),
    }
}

#[cfg(test)]
mod tests {
    use shellio_plugin_api::{CatalogLine, PageSection, PageTotals};

    use super::*;
    use crate::bulk::Composition;
    use crate::face::Body;
    use crate::model::ACTION_KEYS;

    fn line(id: &str, listed: bool, removed: bool) -> CatalogLine {
        CatalogLine {
            id: id.to_owned(),
            title: id.to_owned(),
            roots: Vec::new(),
            listed: listed && !removed,
            position: listed.then_some(1),
            removed,
            last_opened_at: None,
            workbenches: 0,
        }
    }

    fn page(
        request: PageRequest,
        rows: Vec<CatalogLine>,
        found: u32,
        revision: u64,
    ) -> CatalogPage {
        CatalogPage {
            revision,
            workspace: "w".to_owned(),
            request,
            rows,
            totals: PageTotals {
                listed: 1,
                registered: found,
                removed: 1,
                found,
            },
        }
    }

    fn screen(section: PageSection) -> Screen {
        let browse = Browse {
            section,
            ..Browse::default()
        };
        let (mut screen, first) = Screen::new(browse, 1);
        let rows = match section {
            PageSection::Removed => vec![line("r", false, true)],
            PageSection::All | PageSection::Listed => {
                vec![line("a", true, false), line("b", false, false)]
            }
        };
        let found = u32::try_from(rows.len()).unwrap();
        assert_eq!(screen.accept(&page(first, rows, found, 1), 10), None);
        screen
    }

    #[test]
    fn every_action_of_the_manifest_is_answered() {
        for (_, name) in ACTION_KEYS {
            let mut screen = screen(PageSection::All);
            assert!(screen.act(name).is_some(), "{name}");
        }
        assert_eq!(screen(PageSection::All).act("navigator.open"), None);
    }

    /// Контекст `projects.manage`: раздел и фильтр с новым чтением, выбор снят; тот же контекст
    /// второй раз ничего не перечитывает, но снова снимает выбор.
    #[test]
    fn reopen_sets_the_section_and_the_filter_and_drops_the_selection() {
        let mut screen = screen(PageSection::Listed);
        screen.check_row("a");
        assert!(screen.catalog().is_selected("a"));
        let context = CatalogContext {
            section: PageSection::All,
            query: "pay".to_owned(),
        };
        let Acted::Read(request) = screen.reopen(&context) else {
            panic!("контекст меняет выборку");
        };
        assert_eq!(request.section, PageSection::All);
        assert_eq!(request.query.as_deref(), Some("pay"));
        assert_eq!(screen.catalog().browse().filter, "pay");
        assert!(!screen.catalog().is_selected("a"));
        assert_eq!(screen.reopen(&context), Acted::Local);
        let removed = CatalogContext {
            section: PageSection::Removed,
            query: String::new(),
        };
        let Acted::Read(request) = screen.reopen(&removed) else {
            panic!("раздел «Убранные» без фильтра");
        };
        assert_eq!(
            (request.section, request.query),
            (PageSection::Removed, None)
        );
        assert_eq!(screen.catalog().browse().filter, "");
    }

    #[test]
    fn section_and_sort_keys_reread_the_sample() {
        let mut screen = screen(PageSection::All);
        let Some(Acted::Read(request)) = screen.act("projects.next_section") else {
            panic!();
        };
        assert_eq!(request.section, PageSection::Listed);
        assert!(matches!(screen.act("projects.sort"), Some(Acted::Read(_))));
        assert_eq!(screen.act("projects.select"), Some(Acted::Local));
    }

    #[test]
    fn toggle_order_and_move_go_to_the_host_and_rename_is_not_yet_applicable() {
        let mut screen = screen(PageSection::All);
        screen.catalog.step(1);
        let Some(Acted::Ask(ask)) = screen.act("projects.toggle_list") else {
            panic!();
        };
        assert_eq!(ask.intent, Intent::ProjectShow);
        assert_eq!(ask.args, json!({"projects": ["b"]}));
        // Порядок — только в «В списке» по позиции.
        assert_eq!(screen.act("projects.list_up"), Some(Acted::NotApplicable));
        assert_eq!(screen.act("projects.rename"), Some(Acted::NotApplicable));
        // Перенос без цели: цель выбирает sheet переноса окна.
        assert_eq!(
            screen.act("projects.move"),
            Some(Acted::Ask(Ask {
                intent: Intent::ProjectMove,
                args: json!({"projects": ["b"]}),
            }))
        );
        let mut removed = self::screen(PageSection::Removed);
        assert_eq!(removed.act("projects.move"), Some(Acted::NotApplicable));
    }

    fn add_form_ask(tab: &str) -> Acted {
        Acted::Ask(Ask {
            intent: Intent::ProjectAddForm,
            args: json!({ "tab": tab }),
        })
    }

    /// `a` просит у окна форму на «Папках» в любом разделе, при выборе и в деталях вглубь.
    #[test]
    fn add_key_asks_the_window_for_the_folders_form() {
        for section in [PageSection::All, PageSection::Listed, PageSection::Removed] {
            let mut screen = screen(section);
            assert_eq!(
                screen.act("projects.add"),
                Some(add_form_ask("folders")),
                "{section:?}"
            );
        }
        let mut screen = screen(PageSection::All);
        screen.set_pane(Pane::Side);
        screen.catalog.toggle(Some("a"));
        screen.intent(&ViewIntent::List(ListMove::Expand), 5);
        assert_eq!(screen.act("projects.add"), Some(add_form_ask("folders")));
        assert_eq!(screen.add_form(AddTab::Scan), add_form_ask("scan"));
    }

    /// Действия пустого состояния по порядку карточки: «Добавить папку» — «Папки», недоступное
    /// «Клонировать» — ничего, «Найти в папке» — своя вкладка, «Сбросить фильтр» снимает фильтр.
    #[test]
    fn blank_actions_follow_the_order_of_the_card() {
        let mut screen = screen(PageSection::All);
        let titles: Vec<&str> = crate::face::blank_card(Empty::NoProjects)
            .actions
            .iter()
            .map(|action| action.title)
            .collect();
        assert_eq!(titles, ["Добавить папку", "Клонировать", "Найти в папке"]);
        assert_eq!(
            screen.blank_action(Empty::NoProjects, 0, 5),
            add_form_ask("folders")
        );
        assert_eq!(
            screen.blank_action(Empty::NoProjects, 1, 5),
            Acted::NotApplicable
        );
        assert_eq!(
            screen.blank_action(Empty::NoProjects, 2, 5),
            add_form_ask("scan")
        );
        assert_eq!(
            screen.blank_action(Empty::NoProjects, 3, 5),
            Acted::NotApplicable
        );
        assert_eq!(
            screen.blank_action(Empty::NoRows { filtered: false }, 0, 5),
            Acted::NotApplicable
        );
        screen.intent(&ViewIntent::Filter { text: "zz".into() }, 5);
        assert!(matches!(
            screen.blank_action(Empty::NoRows { filtered: true }, 0, 5),
            Acted::Read(_)
        ));
        assert_eq!(screen.catalog().browse().filter, "");
    }

    #[test]
    fn bulk_keys_start_a_preview_of_their_section_only() {
        let mut all = screen(PageSection::All);
        all.catalog.toggle(Some("a"));
        all.catalog.toggle(Some("b"));
        let Some(Acted::Bulk(ask)) = all.act("projects.remove") else {
            panic!();
        };
        assert_eq!(ask.intent, Intent::ProjectRemove);
        assert_eq!(ask.args, json!({"projects": ["a", "b"], "preview": true}));
        assert_eq!(all.flow().map(Flow::stage), Some(&Stage::Preview));
        // «Вернуть» и «Забыть» — только у убранных.
        assert_eq!(all.act("projects.restore"), Some(Acted::NotApplicable));
        assert_eq!(all.act("projects.forget"), Some(Acted::NotApplicable));

        let mut removed = screen(PageSection::Removed);
        assert_eq!(removed.act("projects.remove"), Some(Acted::NotApplicable));
        let Some(Acted::Bulk(ask)) = removed.act("projects.forget") else {
            panic!();
        };
        assert_eq!(ask.args, json!({"projects": ["r"], "preview": true}));
        removed.drop_flow();
        assert_eq!(removed.flow(), None);
    }

    /// Кнопки деталей действуют только на свой проект, даже при выборе: «Убрать» просит состав
    /// одного проекта и ставит на него курсор; «Открыть» и показ — как у строки; формы — позже.
    #[test]
    fn detail_buttons_act_on_their_project_and_not_on_the_selection() {
        let mut all = screen(PageSection::All);
        all.catalog.toggle(Some("a"));
        all.catalog.toggle(Some("b"));
        let Acted::Bulk(ask) = all.project_action("b", ProjectAction::Remove) else {
            panic!();
        };
        assert_eq!(ask.args, json!({"projects": ["b"], "preview": true}));
        assert_eq!(
            all.catalog.cursor_row().map(|line| line.id.as_str()),
            Some("b")
        );
        all.drop_flow();
        let Acted::Ask(open) = all.project_action("a", ProjectAction::Open) else {
            panic!();
        };
        assert_eq!(open.intent, Intent::ProjectOpen);
        assert_eq!(open.args, json!({"project": "a"}));
        let Acted::Ask(show) = all.project_action("b", ProjectAction::List(ListButton::Show))
        else {
            panic!();
        };
        assert_eq!(show.args, json!({"projects": ["b"]}));
        for action in [ProjectAction::Rename, ProjectAction::Restore] {
            assert_eq!(all.project_action("a", action), Acted::NotApplicable);
        }
        assert_eq!(
            all.project_action("a", ProjectAction::Move),
            Acted::Ask(Ask {
                intent: Intent::ProjectMove,
                args: json!({"projects": ["a"]}),
            })
        );
        assert_eq!(
            all.catalog.cursor_row().map(|line| line.id.as_str()),
            Some("a")
        );
        assert_eq!(
            all.project_action("missing", ProjectAction::Remove),
            Acted::NotApplicable
        );

        let mut removed = screen(PageSection::Removed);
        let Acted::Bulk(ask) = removed.project_action("r", ProjectAction::Forget) else {
            panic!();
        };
        assert_eq!(ask.intent, Intent::ProjectForget);
    }

    fn refusal(reason: &str) -> Refusal {
        Refusal::new("", reason, "отказ")
    }

    #[test]
    fn preview_composition_leads_to_the_sheet_and_confirmation_ends_the_action() {
        let mut screen = screen(PageSection::All);
        screen.catalog.toggle(Some("a"));
        screen.catalog.toggle(Some("b"));
        assert_eq!(
            screen.answer(Ok(Answer::Done)),
            Acted::NotApplicable,
            "действия нет"
        );
        assert!(matches!(
            screen.act("projects.remove"),
            Some(Acted::Bulk(_))
        ));
        assert!(screen.awaits());
        assert_eq!(screen.confirm(), Acted::NotApplicable, "состава ещё нет");
        assert_eq!(
            screen.flow(),
            None,
            "подтверждение без состава бросает действие"
        );

        assert!(matches!(
            screen.act("projects.remove"),
            Some(Acted::Bulk(_))
        ));
        let shown = Composition::Set {
            ready: vec!["a".to_owned()],
            refused: vec![crate::bulk::Refused {
                project: "b".to_owned(),
                state: crate::bulk::MemberState::Unchanged,
            }],
        };
        assert_eq!(
            screen.answer(Ok(Answer::Composition(shown.clone()))),
            Acted::Local
        );
        assert!(!screen.awaits());
        assert_eq!(screen.flow().map(Flow::stage), Some(&Stage::Sheet(shown)));
        assert_eq!(
            screen.answer(Err(refusal("busy"))),
            Acted::NotApplicable,
            "показанный состав исход прежнего шага не трогает"
        );
        assert_eq!(
            screen.confirm(),
            Acted::Bulk(Ask {
                intent: Intent::ProjectRemove,
                args: json!({"projects": ["a"]}),
            })
        );
        assert!(screen.awaits());
        assert_eq!(screen.answer(Ok(Answer::Done)), Acted::Local);
        assert_eq!(screen.flow(), None);
    }

    /// Показанный состав — sheet с текстами прототипа; кнопка действия подтверждает, «Отменить» и
    /// закрытие без действия бросают действие, поздний исход sheet ничего не меняет.
    #[test]
    fn sheet_shows_the_composition_and_its_outcome_moves_the_action() {
        let forget = |screen: &mut Screen| {
            assert!(matches!(
                screen.act("projects.forget"),
                Some(Acted::Bulk(_))
            ));
            assert_eq!(screen.sheet(), None, "состава ещё нет");
            let shown = Composition::Forget {
                free: vec!["r".to_owned()],
                blocked: Vec::new(),
                refused: Vec::new(),
            };
            assert_eq!(screen.answer(Ok(Answer::Composition(shown))), Acted::Local);
        };

        let mut screen = screen(PageSection::Removed);
        assert_eq!(
            screen.sheet_event(SheetEvent::Action(sheet::CONFIRM)),
            Acted::NotApplicable,
            "действия нет"
        );
        forget(&mut screen);
        let content = screen.sheet().expect("sheet состава");
        assert_eq!(
            content.title, "Забыть проект «r»?",
            "название из строки каталога"
        );
        assert_eq!(
            screen.sheet_event(SheetEvent::Action(sheet::CONFIRM)),
            Acted::Bulk(Ask {
                intent: Intent::ProjectForget,
                args: json!({"projects": ["r"]}),
            })
        );
        assert!(screen.awaits());
        assert_eq!(screen.sheet(), None, "подтверждение ждёт исхода без sheet");
        assert_eq!(
            screen.sheet_event(SheetEvent::Dismissed),
            Acted::NotApplicable,
            "поздний исход sheet ждущий шаг не бросает"
        );
        assert!(screen.awaits());

        for event in [SheetEvent::Action(sheet::CANCEL), SheetEvent::Dismissed] {
            let mut screen = super::tests::screen(PageSection::Removed);
            forget(&mut screen);
            assert_eq!(screen.sheet_event(event), Acted::Local, "{event:?}");
            assert_eq!(screen.flow(), None, "{event:?}");
            assert_eq!(screen.sheet(), None);
        }
    }

    #[test]
    fn changed_set_asks_a_new_preview_and_other_refusals_drop_the_action() {
        let mut screen = screen(PageSection::All);
        screen.catalog.toggle(Some("a"));
        screen.catalog.toggle(Some("b"));
        let composition = Composition::Set {
            ready: vec!["a".to_owned(), "b".to_owned()],
            refused: Vec::new(),
        };
        let confirm = |screen: &mut Screen| {
            assert!(matches!(
                screen.act("projects.remove"),
                Some(Acted::Bulk(_))
            ));
            screen.answer(Ok(Answer::Composition(composition.clone())));
            assert!(matches!(screen.confirm(), Acted::Bulk(_)));
        };
        confirm(&mut screen);
        assert_eq!(
            screen.answer(Err(refusal("set_changed"))),
            Acted::Bulk(Ask {
                intent: Intent::ProjectRemove,
                args: json!({"projects": ["a", "b"], "preview": true}),
            })
        );
        assert_eq!(screen.flow().map(Flow::stage), Some(&Stage::Preview));
        assert_eq!(screen.answer(Err(refusal("busy"))), Acted::Local);
        assert_eq!(screen.flow(), None, "отказ `preview` бросает действие");

        confirm(&mut screen);
        assert_eq!(screen.answer(Err(refusal("not_found"))), Acted::Local);
        assert_eq!(screen.flow(), None);

        // Ответ без состава и состав не того действия тоже бросают действие.
        assert!(matches!(
            screen.act("projects.remove"),
            Some(Acted::Bulk(_))
        ));
        assert_eq!(screen.answer(Ok(Answer::Done)), Acted::Local);
        assert_eq!(screen.flow(), None);
        assert!(matches!(
            screen.act("projects.remove"),
            Some(Acted::Bulk(_))
        ));
        let forget = Composition::Forget {
            free: Vec::new(),
            blocked: Vec::new(),
            refused: Vec::new(),
        };
        assert_eq!(screen.answer(Ok(Answer::Composition(forget))), Acted::Local);
        assert_eq!(screen.flow(), None);
    }

    #[test]
    fn bulk_bar_shows_and_hides_without_a_sheet_and_starts_the_rest() {
        let mut screen = screen(PageSection::All);
        screen.catalog.toggle(Some("a"));
        screen.catalog.toggle(Some("b"));
        let Acted::Ask(show) = screen.bulk(&BulkButton::Show) else {
            panic!();
        };
        assert_eq!(
            (show.intent, show.args),
            (Intent::ProjectShow, json!({"projects": ["b"]}))
        );
        let Acted::Ask(hide) = screen.bulk(&BulkButton::Hide) else {
            panic!();
        };
        assert_eq!(hide.args, json!({"projects": ["a"]}));
        assert_eq!(
            screen.bulk(&BulkButton::Sheet(BulkKind::Move)),
            Acted::Ask(Ask {
                intent: Intent::ProjectMove,
                args: json!({"projects": ["a", "b"]}),
            })
        );
        assert!(matches!(
            screen.bulk(&BulkButton::Sheet(BulkKind::Remove)),
            Acted::Bulk(Ask {
                intent: Intent::ProjectRemove,
                ..
            })
        ));
        assert_eq!(
            screen.bulk(&BulkButton::Sheet(BulkKind::Forget)),
            Acted::NotApplicable
        );
        assert_eq!(screen.clear_selection(), Acted::Local);
        assert_eq!(screen.bulk(&BulkButton::Show), Acted::NotApplicable);
    }

    /// Контракт намерений вида (ADR-0008, «Уточнено в P1.6 (планирование)»): в каждой зоне экран
    /// с представлением этой зоны принимает каждое намерение объявленных признаков манифеста с
    /// исходом в своём состоянии. Вид отдаёт намерения экрану как есть и отвечает `Handled::Yes`.
    #[test]
    fn screen_accepts_every_declared_intent_in_every_zone() {
        use std::collections::BTreeSet;

        use shellio_layout::{Geometry, Zone};
        use shellio_plugin_api::PanelModel;
        use shellio_plugin_view::{Handled, check_intents};

        use crate::model::{BAR, MANIFEST, Model, SIDE, TABLE};

        let intents = ViewIntent::declared(MANIFEST.list_keys, MANIFEST.filter);
        assert_eq!(
            intents.len(),
            ListMove::ALL.len() + 2,
            "плагин объявил оба признака"
        );
        let mut cases = Vec::new();
        for zone in Zone::ALL {
            for (width, height) in [(300.0, 400.0), (900.0, 500.0), (900.0, 200.0)] {
                cases.push((format!("{zone:?} {width}×{height}"), (zone, width, height)));
            }
        }
        let mut variants = BTreeSet::new();
        let mut moved = 0;
        let refusals = check_intents(cases, &intents, |&(zone, width, height), intent| {
            let presentation = Model.adapt(&Geometry::of(zone, width, height), &());
            variants.insert(presentation.variant);
            let mut screen = screen(PageSection::All);
            screen.set_pane(Pane::of(presentation.variant));
            let before = screen.catalog().cursor_row().map(|line| line.id.clone());
            let acted = screen.intent(intent, 10);
            let taken = match intent {
                ViewIntent::List(ListMove::Activate) => {
                    matches!(
                        acted,
                        Acted::Ask(Ask {
                            intent: Intent::ProjectOpen,
                            ..
                        })
                    )
                }
                ViewIntent::List(_) => {
                    let after = screen.catalog().cursor_row().map(|line| line.id.clone());
                    if after != before {
                        moved += 1;
                    }
                    after.is_some() && matches!(acted, Acted::Local | Acted::Read(_))
                }
                // Тот же текст выборку не меняет: исход — только вид.
                ViewIntent::Filter { text } => {
                    screen.catalog().browse().filter == *text
                        && match &acted {
                            Acted::Read(request) => request.query.as_deref() == Some(text.as_str()),
                            Acted::Local => true,
                            _ => false,
                        }
                }
            };
            if taken { Handled::Yes } else { Handled::No }
        });
        assert_eq!(refusals, []);
        assert_eq!(
            variants.into_iter().collect::<BTreeSet<_>>(),
            BTreeSet::from([BAR, SIDE, TABLE]),
            "намерения проверены в каждом представлении"
        );
        assert!(moved > 0, "движения списка меняют курсор");
    }

    #[test]
    fn expand_goes_into_details_only_at_the_side() {
        let expand = ViewIntent::List(ListMove::Expand);
        let mut screen = screen(PageSection::All);
        for pane in [Pane::Table, Pane::Bar] {
            screen.set_pane(pane);
            assert_eq!(screen.intent(&expand, 10), Acted::Local);
            assert!(!matches!(screen.face(800.0, 0).body, Body::Detail(_)));
        }
        screen.set_pane(Pane::Side);
        assert_eq!(screen.intent(&expand, 10), Acted::Local);
        assert!(matches!(screen.face(300.0, 0).body, Body::Detail(_)));
        assert_eq!(
            screen.intent(&ViewIntent::List(ListMove::Collapse), 10),
            Acted::Local
        );
        assert!(matches!(screen.face(300.0, 0).body, Body::List(_)));
        // Перенос панели выборку и курсор не меняет.
        screen.catalog.step(1);
        screen.set_pane(Pane::Bar);
        assert_eq!(
            screen.catalog().cursor_row().map(|l| l.id.as_str()),
            Some("b")
        );
    }

    #[test]
    fn activate_opens_and_filter_rereads() {
        let mut screen = screen(PageSection::All);
        let Acted::Ask(open) = screen.intent(&ViewIntent::List(ListMove::Activate), 10) else {
            panic!();
        };
        assert_eq!(
            (open.intent, open.args),
            (Intent::ProjectOpen, json!({"project": "a"}))
        );
        let filter = ViewIntent::Filter { text: "b".into() };
        let Acted::Read(request) = screen.intent(&filter, 10) else {
            panic!();
        };
        assert_eq!(request.query.as_deref(), Some("b"));
        // Тот же текст выборку не меняет.
        assert_eq!(screen.intent(&filter, 10), Acted::Local);
    }

    #[test]
    fn row_press_moves_the_cursor_and_a_second_press_opens() {
        let mut screen = screen(PageSection::All);
        assert_eq!(screen.press_row("b"), Acted::Local);
        assert!(matches!(
            screen.press_row("b"),
            Acted::Ask(Ask {
                intent: Intent::ProjectOpen,
                ..
            })
        ));
        assert_eq!(screen.press_row("zzz"), Acted::NotApplicable);
        assert!(matches!(screen.activate_row("a"), Acted::Ask(_)));
        assert_eq!(screen.check_row("a"), Acted::Local);
        assert!(screen.catalog().is_selected("a"));
        let Acted::Ask(hide) = screen.list_row("a", ListButton::Hide) else {
            panic!();
        };
        assert_eq!(
            (hide.intent, hide.args),
            (Intent::ProjectHide, json!({"projects": ["a"]}))
        );
    }

    #[test]
    fn newer_catalog_rereads_and_cursor_near_the_end_reads_more() {
        let browse = Browse::default();
        let (mut screen, first) = Screen::new(browse, 1);
        let rows: Vec<CatalogLine> = (0..100)
            .map(|i| line(&format!("p{i:03}"), false, false))
            .collect();
        // 250 в выборке, курсор у начала: до конца прочитанного далеко, но видимых строк 60.
        let next = screen.accept(&page(first, rows, 250, 1), 60);
        let Some(more) = next else {
            panic!("догрузка: видимые строки подошли к запасу");
        };
        assert_eq!(more.offset, 100);
        assert_eq!(screen.project(1), None, "та же ревизия");
        // Новая ревизия каталога перечитывает прочитанный объём с нуля, догрузка забыта.
        let Some(reread) = screen.project(5) else {
            panic!("каталог изменился");
        };
        assert_eq!(reread.offset, 0);
        let rows: Vec<CatalogLine> = (0..100)
            .map(|i| line(&format!("p{i:03}"), false, false))
            .collect();
        assert_eq!(screen.accept(&page(reread, rows, 250, 5), 10), None);
        assert_eq!(screen.catalog().revision(), Some(5));
        // Курсор в конце прочитанного догружает следующую страницу.
        screen.catalog.bottom();
        let Some(more) = screen.more(10) else {
            panic!("курсор у конца прочитанного");
        };
        assert_eq!(more.offset, 100);
    }

    /// Щелчок сегмента раздела читает выдачу нового раздела; тот же раздел ничего не читает.
    #[test]
    fn segment_click_switches_the_section() {
        let mut screen = screen(PageSection::All);
        assert!(matches!(
            screen.set_section(PageSection::Removed),
            Acted::Read(_)
        ));
        assert_eq!(screen.catalog().browse().section, PageSection::Removed);
    }
}
