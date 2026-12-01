//! Адаптация каталога к зоне без UI (план `navigator-panel`, правило «Каталог `projects`»;
//! прототип `prototype/js/plugins/projects.js`): что тело показывает при варианте модели, ширине
//! тела и состоянии просмотра. Центр — таблица (от ширины тела 720 — колонки «Папка», «Области»,
//! «Открыт»), боковые зоны — список и детали вглубь (`l`/`h`), нижняя — список и детали рядом.
//! Одна модель и одна выборка, разные представления.

use shellio_plugin_api::{CatalogLine, PageSection};

use crate::browse::{Area, Catalog, Check, Counts, Empty, ListedSort, Sort};
use crate::bulk::Action;
use crate::model::{BAR, SIDE, TABLE, wide_table};

/// Представление тела по варианту модели.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pane {
    /// Боковая зона: список и детали вглубь.
    Side,
    /// Центр: таблица.
    Table,
    /// Нижняя зона: список и детали рядом.
    Bar,
}

impl Pane {
    /// Вариант модели. Неизвестный вариант — центр: модель других не даёт.
    #[must_use]
    pub fn of(variant: &str) -> Self {
        match variant {
            SIDE => Self::Side,
            BAR => Self::Bar,
            _ => Self::Table,
        }
    }

    /// Вариант модели этого представления.
    #[must_use]
    pub const fn variant(self) -> &'static str {
        match self {
            Self::Side => SIDE,
            Self::Table => TABLE,
            Self::Bar => BAR,
        }
    }
}

/// Подпись раздела (прототип `TABS`).
#[must_use]
pub const fn section_title(section: PageSection) -> &'static str {
    match section {
        PageSection::All => "Все",
        PageSection::Listed => "В списке",
        PageSection::Removed => "Убранные",
    }
}

/// Подпись сортировки (прототип `SORTS`). Сортировка по сессиям — P2.1.
#[must_use]
pub const fn sort_title(section: PageSection, sort: Sort, listed: ListedSort) -> &'static str {
    match section {
        PageSection::Listed => match listed {
            ListedSort::Position => "Как в списке",
            ListedSort::Name => "По имени",
            ListedSort::Opened => "По открытию",
        },
        PageSection::All | PageSection::Removed => match sort {
            Sort::Name => "По имени",
            Sort::Opened => "По открытию",
        },
    }
}

/// Кнопка панели массовых действий.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum BulkButton {
    /// Показ в списке без sheet.
    Show,
    /// Скрытие из списка без sheet.
    Hide,
    /// Действие с составом `preview` в sheet. Перенос называет цель в своём sheet (этап 10).
    Sheet(BulkKind),
}

/// Действие с sheet без цели: цель переноса выбирает sheet переноса.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BulkKind {
    Remove,
    Restore,
    Forget,
    Move,
}

impl BulkKind {
    /// Массовое действие `bulk` с целью переноса `workspace`.
    #[must_use]
    pub fn action(self, workspace: &str) -> Action {
        match self {
            Self::Remove => Action::Remove,
            Self::Restore => Action::Restore,
            Self::Forget => Action::Forget,
            Self::Move => Action::Move {
                workspace: workspace.to_owned(),
            },
        }
    }
}

impl BulkButton {
    /// Подпись и клавиша кнопки (прототип `bulkBar`).
    #[must_use]
    pub const fn title(&self) -> (&'static str, Option<&'static str>) {
        match self {
            Self::Show => ("Показать", None),
            Self::Hide => ("Скрыть", None),
            Self::Sheet(BulkKind::Move) => ("Перенести", Some("m")),
            Self::Sheet(BulkKind::Remove) => ("Убрать из каталога", Some("D")),
            Self::Sheet(BulkKind::Restore) => ("Вернуть", Some("u")),
            Self::Sheet(BulkKind::Forget) => ("Забыть", Some("F")),
        }
    }
}

/// Кнопки панели массовых действий раздела: у убранных — «Вернуть» и «Забыть», в остальных —
/// «Показать», «Скрыть», «Перенести» и «Убрать из каталога».
#[must_use]
pub fn bulk_buttons(section: PageSection) -> Vec<BulkButton> {
    match section {
        PageSection::Removed => vec![
            BulkButton::Sheet(BulkKind::Restore),
            BulkButton::Sheet(BulkKind::Forget),
        ],
        PageSection::All | PageSection::Listed => vec![
            BulkButton::Show,
            BulkButton::Hide,
            BulkButton::Sheet(BulkKind::Move),
            BulkButton::Sheet(BulkKind::Remove),
        ],
    }
}

/// Верх тела.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Head {
    /// Центр: сегменты разделов со счётчиками, сортировка, «Найти в папке» и «Добавить».
    Sections {
        current: PageSection,
        counts: Option<Counts>,
        sort: &'static str,
    },
    /// Список сбоку и внизу: одна кнопка текущего раздела со счётчиком (`t`) и «+».
    Compact {
        section: PageSection,
        count: Option<u32>,
    },
    /// Детали вглубь сбоку: «К списку» и крошка с названием проекта.
    Back { title: String },
    /// Выбраны строки: «Выбрано: N», «Снять выбор» и действия раздела.
    Bulk {
        selected: usize,
        buttons: Vec<BulkButton>,
    },
}

/// Колонка таблицы центра (прототип `table`, `cols`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Column {
    /// Флажок строки, в заголовке — общий флажок.
    Check,
    Project,
    Folder,
    Workbenches,
    /// Число сессий: источников до P2.1 нет, ячейки пусты.
    Sessions,
    Opened,
    /// «+»/«−» списка и «…».
    Actions,
}

impl Column {
    /// Заголовок колонки.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Check | Self::Actions => "",
            Self::Project => "Проект",
            Self::Folder => "Папка",
            Self::Workbenches => "Области",
            Self::Sessions => "Сессии",
            Self::Opened => "Открыт",
        }
    }
}

/// Колонки таблицы тела шириной `width`.
#[must_use]
pub fn columns(width: f64) -> Vec<Column> {
    if wide_table(width) {
        vec![
            Column::Check,
            Column::Project,
            Column::Folder,
            Column::Workbenches,
            Column::Sessions,
            Column::Opened,
            Column::Actions,
        ]
    } else {
        vec![
            Column::Check,
            Column::Project,
            Column::Sessions,
            Column::Actions,
        ]
    }
}

/// Отметка строки после названия: «Убран» или «В списке».
#[must_use]
pub fn mark(line: &CatalogLine) -> Option<&'static str> {
    if line.removed {
        Some("Убран")
    } else if line.listed {
        Some("В списке")
    } else {
        None
    }
}

/// Кнопка списка в строке: «−» скрывает участника, «+» показывает проект вне списка; у убранного
/// её нет.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ListButton {
    Show,
    Hide,
}

#[must_use]
pub fn list_button(line: &CatalogLine) -> Option<ListButton> {
    if line.removed {
        None
    } else if line.listed {
        Some(ListButton::Hide)
    } else {
        Some(ListButton::Show)
    }
}

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// Подпись «Открыт» по крупным единицам от `now` (миллисекунды эпохи Unix): смещение подготовки
/// сцены в пределах единицы подпись не меняет.
#[must_use]
pub fn opened(now: i64, at: Option<i64>) -> String {
    let Some(at) = at else {
        return "не открывался".to_owned();
    };
    let ago = now.saturating_sub(at).max(0);
    if ago < MINUTE {
        "только что".to_owned()
    } else if ago < HOUR {
        format!("{} мин назад", ago / MINUTE)
    } else if ago < DAY {
        format!("{} ч назад", ago / HOUR)
    } else {
        format!("{} дн назад", ago / DAY)
    }
}

/// Строка списка или таблицы.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub title: String,
    pub mark: Option<&'static str>,
    /// Первый корень: подпись строки списка и ячейка «Папка».
    pub folder: String,
    pub workbenches: u32,
    pub opened: String,
    pub list: Option<ListButton>,
    /// Строка под курсором.
    pub cursor: bool,
    pub checked: bool,
    /// Убранный проект показан бледным.
    pub dim: bool,
}

/// Пара «название — значение» деталей (`K.kv`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailFact {
    pub key: &'static str,
    pub value: String,
    /// Значение моноширинным (`.mono`): папка.
    pub mono: bool,
}

/// Действие проекта в деталях (прототип `S.projActions`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProjectAction {
    Open,
    Rename,
    /// Показать в списке или скрыть: подпись — по кнопке списка строки.
    List(ListButton),
    Move,
    Remove,
    Restore,
    Forget,
}

impl ProjectAction {
    /// Id кнопки: им же нажатие возвращается в вид.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Rename => "rename",
            Self::List(_) => "list",
            Self::Move => "move",
            Self::Remove => "remove",
            Self::Restore => "restore",
            Self::Forget => "forget",
        }
    }

    /// Подпись и клавиша кнопки.
    #[must_use]
    pub const fn title(self) -> (&'static str, &'static str) {
        match self {
            Self::Open => ("Открыть", "Enter"),
            Self::Rename => ("Переименовать", "r"),
            Self::List(ListButton::Show) => ("Показать в списке", "x"),
            Self::List(ListButton::Hide) => ("Скрыть из списка", "x"),
            Self::Move => ("Перенести в воркспейс…", "m"),
            Self::Remove => ("Убрать из каталога", "D"),
            Self::Restore => ("Вернуть проект", "u"),
            Self::Forget => ("Забыть проект…", "F"),
        }
    }
}

/// Действия проекта строки по порядку прототипа: у убранного — «Вернуть проект» и «Забыть
/// проект…», у остальных — открыть, переименовать, показ в списке, перенос и «Убрать из каталога».
#[must_use]
pub fn project_actions(line: &CatalogLine) -> Vec<ProjectAction> {
    match list_button(line) {
        None => vec![ProjectAction::Restore, ProjectAction::Forget],
        Some(button) => vec![
            ProjectAction::Open,
            ProjectAction::Rename,
            ProjectAction::List(button),
            ProjectAction::Move,
            ProjectAction::Remove,
        ],
    }
}

/// Детали проекта (прототип `detail`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    pub id: String,
    pub title: String,
    /// Пары по порядку прототипа.
    pub facts: Vec<DetailFact>,
    pub actions: Vec<ProjectAction>,
}

/// Тело под верхом.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    /// Выборка ещё не прочитана: «не прочитано» — не «пусто».
    Loading,
    Empty(Empty),
    Table {
        columns: Vec<Column>,
        check: Check,
        rows: Vec<Line>,
    },
    List(Vec<Line>),
    Detail(Detail),
    /// Внизу: список слева, детали строки под курсором справа.
    Split {
        rows: Vec<Line>,
        detail: Option<Detail>,
    },
}

/// Что показывает тело.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub pane: Pane,
    pub head: Head,
    pub body: Body,
}

fn status(line: &CatalogLine) -> &'static str {
    if line.removed {
        "Убран из каталога"
    } else if line.listed {
        "В списке слева"
    } else {
        "Вне списка"
    }
}

/// Детали строки каталога. Репозиториев как записей в P1.7 нет: их число — число корней проекта;
/// сессий проекта до P2.1 нет — их число 0, как в мире сцены без сессий.
#[must_use]
pub fn detail(line: &CatalogLine) -> Detail {
    let roots: Vec<String> = line
        .roots
        .iter()
        .map(|root| root.display().to_string())
        .collect();
    let fact = |key, value: String, mono| DetailFact { key, value, mono };
    Detail {
        id: line.id.clone(),
        title: line.title.clone(),
        facts: vec![
            fact("Статус", status(line).to_owned(), false),
            fact("Папка", roots.join(", "), true),
            fact("Репозитории", roots.len().to_string(), false),
            fact("Рабочие области", line.workbenches.to_string(), false),
            fact("Сессии", "0".to_owned(), false),
        ],
        actions: project_actions(line),
    }
}

fn lines(catalog: &Catalog, now: i64) -> Vec<Line> {
    let cursor = catalog.cursor_row().map(|line| line.id.as_str());
    catalog
        .rows()
        .iter()
        .map(|line| Line {
            id: line.id.clone(),
            title: line.title.clone(),
            mark: mark(line),
            folder: line
                .roots
                .first()
                .map(|root| root.display().to_string())
                .unwrap_or_default(),
            workbenches: line.workbenches,
            opened: opened(now, line.last_opened_at),
            list: list_button(line),
            cursor: cursor == Some(line.id.as_str()),
            checked: catalog.is_selected(&line.id),
            dim: line.removed,
        })
        .collect()
}

/// Верх списка или таблицы: при выборе — панель массовых действий.
fn head(catalog: &Catalog, compact: bool) -> Head {
    let browse = catalog.browse();
    let selected = catalog.selected().len();
    if selected > 0 {
        return Head::Bulk {
            selected,
            buttons: bulk_buttons(browse.section),
        };
    }
    if compact {
        Head::Compact {
            section: browse.section,
            count: catalog.counts().map(|counts| counts.of(browse.section)),
        }
    } else {
        Head::Sections {
            current: browse.section,
            counts: catalog.counts(),
            sort: sort_title(browse.section, browse.sort, browse.listed_sort),
        }
    }
}

/// Тело без строк: не прочитано или пусто.
fn blank(catalog: &Catalog) -> Option<Body> {
    if !catalog.is_loaded() {
        return Some(Body::Loading);
    }
    catalog.empty().map(Body::Empty)
}

/// Что показывает тело в представлении `pane` шириной `width`; `now` — для подписи «Открыт».
#[must_use]
pub fn face(catalog: &Catalog, pane: Pane, width: f64, now: i64) -> Face {
    let (head, body) = match pane {
        Pane::Table => {
            let body = blank(catalog).unwrap_or_else(|| Body::Table {
                columns: columns(width),
                check: catalog.check(),
                rows: lines(catalog, now),
            });
            (head(catalog, false), body)
        }
        Pane::Side => {
            let open = (catalog.area() == Area::Detail)
                .then(|| catalog.cursor_row())
                .flatten();
            match open {
                Some(line) => (
                    Head::Back {
                        title: line.title.clone(),
                    },
                    Body::Detail(detail(line)),
                ),
                None => (
                    head(catalog, true),
                    blank(catalog).unwrap_or_else(|| Body::List(lines(catalog, now))),
                ),
            }
        }
        Pane::Bar => {
            let body = blank(catalog).unwrap_or_else(|| Body::Split {
                rows: lines(catalog, now),
                detail: catalog.cursor_row().map(detail),
            });
            (head(catalog, true), body)
        }
    };
    Face { pane, head, body }
}

/// Объяснение недоступного «Клонировать»: клонирования по URL в P1.7 нет (P3.1), сцена называет
/// его `capabilities_absent: ["clone"]` (`S.capLater('clone')` прототипа).
pub const CLONE_LATER: &str = "Клонирование по URL пока не поддерживается";

/// Действие пустого состояния: подпись, клавиша и объяснение недоступности.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlankAction {
    pub title: &'static str,
    pub key: Option<&'static str>,
    /// `None` — кнопка нажимается.
    pub unavailable: Option<&'static str>,
    /// Главная кнопка `.btn.primary`.
    pub primary: bool,
}

const fn act(title: &'static str, key: Option<&'static str>) -> BlankAction {
    BlankAction {
        title,
        key,
        unavailable: None,
        primary: false,
    }
}

/// Пустое состояние: значок, заголовок, пояснение и действия (прототип `emptyView`, `noRows`).
/// Пустой каталог не приглашает клонировать (решение владельца): «Клонировать» видна недоступной
/// с объяснением, текст к нему не зовёт; клонирование — P3.1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blank {
    pub icon: &'static str,
    pub title: &'static str,
    pub hint: &'static str,
    pub actions: Vec<BlankAction>,
}

#[must_use]
pub fn blank_card(empty: Empty) -> Blank {
    match empty {
        Empty::NoProjects => Blank {
            icon: "folder",
            title: "В этом воркспейсе пока нет проектов",
            hint: "Добавьте папку или найдите репозитории в папке.",
            actions: vec![
                BlankAction {
                    primary: true,
                    ..act("Добавить папку", Some("a"))
                },
                BlankAction {
                    unavailable: Some(CLONE_LATER),
                    ..act("Клонировать", None)
                },
                act("Найти в папке", None),
            ],
        },
        Empty::NoRows { filtered: true } => Blank {
            icon: "filter",
            title: "Проекты не найдены",
            hint: "Измените фильтр.",
            actions: vec![act("Сбросить фильтр", None)],
        },
        Empty::NoRows { filtered: false } => Blank {
            icon: "filter",
            title: "Проекты не найдены",
            hint: "В этом разделе пока ничего нет.",
            actions: Vec::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use shellio_plugin_api::{CatalogPage, PageTotals};

    use super::*;
    use crate::browse::{Browse, Step};

    fn line(id: &str, listed: bool, removed: bool) -> CatalogLine {
        CatalogLine {
            id: id.to_owned(),
            title: id.to_uppercase(),
            roots: vec![PathBuf::from(format!("/src/{id}"))],
            listed: listed && !removed,
            position: listed.then_some(1),
            removed,
            last_opened_at: Some(0),
            workbenches: 2,
        }
    }

    /// Каталог раздела `section` с прочитанными строками `rows`; счётчики — по строкам.
    fn catalog(section: PageSection, rows: Vec<CatalogLine>) -> Catalog {
        let browse = Browse {
            section,
            ..Browse::default()
        };
        let (mut catalog, first) = Catalog::new(browse);
        let count = |f: &dyn Fn(&CatalogLine) -> bool| {
            u32::try_from(rows.iter().filter(|line| f(line)).count()).unwrap()
        };
        let totals = PageTotals {
            listed: count(&|line| line.listed),
            registered: count(&|line| !line.removed),
            removed: count(&|line| line.removed),
            found: u32::try_from(rows.len()).unwrap(),
        };
        let page = CatalogPage {
            revision: 1,
            workspace: "w".to_owned(),
            request: first,
            rows,
            totals,
        };
        assert_eq!(catalog.accept(&page), Step::Shown);
        catalog
    }

    fn three() -> Catalog {
        catalog(
            PageSection::All,
            vec![
                line("a", true, false),
                line("b", false, false),
                line("c", true, false),
            ],
        )
    }

    #[test]
    fn variant_names_the_pane_and_back() {
        for pane in [Pane::Side, Pane::Table, Pane::Bar] {
            assert_eq!(Pane::of(pane.variant()), pane);
        }
        assert_eq!(Pane::of("unknown"), Pane::Table);
    }

    #[test]
    fn center_is_a_table_with_wide_columns_from_720() {
        let catalog = three();
        let narrow = face(&catalog, Pane::Table, 719.0, 0);
        let Body::Table {
            columns,
            rows,
            check,
        } = &narrow.body
        else {
            panic!("{narrow:?}");
        };
        assert_eq!(
            columns,
            &[
                Column::Check,
                Column::Project,
                Column::Sessions,
                Column::Actions
            ]
        );
        assert_eq!(rows.len(), 3);
        assert_eq!(*check, Check::Off);
        let wide = face(&catalog, Pane::Table, 720.0, 0);
        let Body::Table { columns, .. } = &wide.body else {
            panic!("{wide:?}");
        };
        let titles: Vec<&str> = columns.iter().map(|column| column.title()).collect();
        assert_eq!(
            titles,
            ["", "Проект", "Папка", "Области", "Сессии", "Открыт", ""]
        );
        assert_eq!(
            narrow.head,
            Head::Sections {
                current: PageSection::All,
                counts: Some(Counts {
                    all: 3,
                    listed: 2,
                    removed: 0
                }),
                sort: "По имени",
            }
        );
    }

    #[test]
    fn rows_carry_mark_folder_cursor_and_list_button() {
        let mut catalog = catalog(
            PageSection::All,
            vec![line("a", true, false), line("b", false, false)],
        );
        assert!(catalog.set_cursor("b"));
        let Body::Table { rows, .. } = face(&catalog, Pane::Table, 800.0, 0).body else {
            panic!();
        };
        assert_eq!(rows[0].mark, Some("В списке"));
        assert_eq!(rows[0].list, Some(ListButton::Hide));
        assert_eq!(rows[1].mark, None);
        assert_eq!(rows[1].list, Some(ListButton::Show));
        assert_eq!(rows[0].folder, "/src/a");
        assert_eq!((rows[0].cursor, rows[1].cursor), (false, true));
        assert_eq!(rows[0].workbenches, 2);
        let removed = catalog_removed();
        let Body::Table { rows, .. } = face(&removed, Pane::Table, 800.0, 0).body else {
            panic!();
        };
        assert_eq!(
            (rows[0].mark, rows[0].list, rows[0].dim),
            (Some("Убран"), None, true)
        );
    }

    fn catalog_removed() -> Catalog {
        catalog(PageSection::Removed, vec![line("r", false, true)])
    }

    #[test]
    fn selection_turns_the_head_into_the_bulk_bar_of_the_section() {
        let mut catalog = three();
        catalog.toggle(Some("a"));
        catalog.toggle(Some("c"));
        let center = face(&catalog, Pane::Table, 800.0, 0);
        assert_eq!(
            center.head,
            Head::Bulk {
                selected: 2,
                buttons: vec![
                    BulkButton::Show,
                    BulkButton::Hide,
                    BulkButton::Sheet(BulkKind::Move),
                    BulkButton::Sheet(BulkKind::Remove),
                ],
            }
        );
        let Body::Table { check, rows, .. } = &center.body else {
            panic!();
        };
        assert_eq!(*check, Check::Mixed);
        assert_eq!(
            rows.iter().map(|row| row.checked).collect::<Vec<_>>(),
            [true, false, true]
        );
        // Сбоку и внизу — та же панель массовых действий.
        for pane in [Pane::Side, Pane::Bar] {
            assert!(matches!(
                face(&catalog, pane, 300.0, 0).head,
                Head::Bulk { selected: 2, .. }
            ));
        }
        let mut removed = catalog_removed();
        removed.toggle(None);
        assert_eq!(
            face(&removed, Pane::Table, 800.0, 0).head,
            Head::Bulk {
                selected: 1,
                buttons: vec![
                    BulkButton::Sheet(BulkKind::Restore),
                    BulkButton::Sheet(BulkKind::Forget),
                ],
            }
        );
    }

    #[test]
    fn side_shows_the_list_and_goes_into_details_with_l_and_back_with_h() {
        let mut catalog = three();
        let list = face(&catalog, Pane::Side, 300.0, 0);
        assert_eq!(
            list.head,
            Head::Compact {
                section: PageSection::All,
                count: Some(3)
            }
        );
        assert!(matches!(&list.body, Body::List(rows) if rows.len() == 3));
        catalog.step(1);
        assert!(catalog.deeper());
        let deep = face(&catalog, Pane::Side, 300.0, 0);
        assert_eq!(deep.head, Head::Back { title: "B".into() });
        let Body::Detail(detail) = &deep.body else {
            panic!("{deep:?}");
        };
        assert_eq!(detail.id, "b");
        let facts: Vec<(&str, &str, bool)> = detail
            .facts
            .iter()
            .map(|fact| (fact.key, fact.value.as_str(), fact.mono))
            .collect();
        assert_eq!(
            facts,
            [
                ("Статус", "Вне списка", false),
                ("Папка", "/src/b", true),
                ("Репозитории", "1", false),
                ("Рабочие области", "2", false),
                ("Сессии", "0", false),
            ]
        );
        assert_eq!(
            detail.actions,
            [
                ProjectAction::Open,
                ProjectAction::Rename,
                ProjectAction::List(ListButton::Show),
                ProjectAction::Move,
                ProjectAction::Remove,
            ]
        );
        // Центр и низ деталей вглубь не показывают.
        assert!(matches!(
            face(&catalog, Pane::Table, 800.0, 0).body,
            Body::Table { .. }
        ));
        assert!(catalog.back());
        assert!(matches!(
            face(&catalog, Pane::Side, 300.0, 0).body,
            Body::List(_)
        ));
    }

    /// Действия проекта по `S.projActions`: подпись показа — по строке, у убранного только
    /// «Вернуть проект» и «Забыть проект…».
    #[test]
    fn project_actions_follow_the_state_of_the_line() {
        let listed = project_actions(&line("a", true, false));
        assert_eq!(listed[2], ProjectAction::List(ListButton::Hide));
        assert_eq!(listed[2].title(), ("Скрыть из списка", "x"));
        assert_eq!(listed[0].title(), ("Открыть", "Enter"));
        assert_eq!(
            listed.iter().map(|action| action.id()).collect::<Vec<_>>(),
            ["open", "rename", "list", "move", "remove"]
        );
        let removed = project_actions(&line("r", false, true));
        assert_eq!(removed, [ProjectAction::Restore, ProjectAction::Forget]);
        assert_eq!(removed[1].title(), ("Забыть проект…", "F"));
    }

    #[test]
    fn bottom_shows_the_list_and_the_details_of_the_cursor_side_by_side() {
        let mut catalog = three();
        catalog.step(2);
        let bar = face(&catalog, Pane::Bar, 900.0, 0);
        assert!(matches!(bar.head, Head::Compact { .. }));
        let Body::Split { rows, detail } = &bar.body else {
            panic!("{bar:?}");
        };
        assert_eq!(rows.len(), 3);
        assert_eq!(detail.as_ref().map(|detail| detail.id.as_str()), Some("c"));
    }

    #[test]
    fn unread_sample_is_loading_and_empty_states_follow_the_catalog() {
        let (unread, _) = Catalog::new(Browse::default());
        for pane in [Pane::Side, Pane::Table, Pane::Bar] {
            assert_eq!(
                face(&unread, pane, 800.0, 0).body,
                Body::Loading,
                "{pane:?}"
            );
        }
        let none = catalog(PageSection::All, Vec::new());
        for pane in [Pane::Side, Pane::Table, Pane::Bar] {
            assert_eq!(
                face(&none, pane, 800.0, 0).body,
                Body::Empty(Empty::NoProjects),
                "{pane:?}"
            );
        }
        let card = blank_card(Empty::NoProjects);
        assert!(
            !card.hint.contains("клон"),
            "пустой каталог не приглашает клонировать"
        );
        let titles: Vec<(&str, Option<&str>)> = card
            .actions
            .iter()
            .map(|action| (action.title, action.unavailable))
            .collect();
        assert_eq!(
            titles,
            [
                ("Добавить папку", None),
                ("Клонировать", Some(CLONE_LATER)),
                ("Найти в папке", None)
            ]
        );
        let primary: Vec<bool> = card.actions.iter().map(|action| action.primary).collect();
        assert_eq!(
            primary,
            [true, false, false],
            "главная — только «Добавить папку»"
        );
        assert_eq!(
            blank_card(Empty::NoRows { filtered: true }).actions.len(),
            1
        );
        assert!(
            blank_card(Empty::NoRows { filtered: false })
                .actions
                .is_empty()
        );
    }

    #[test]
    fn sort_and_section_titles_follow_the_prototype() {
        assert_eq!(
            sort_title(PageSection::Listed, Sort::Name, ListedSort::Position),
            "Как в списке"
        );
        assert_eq!(
            sort_title(PageSection::All, Sort::Opened, ListedSort::Position),
            "По открытию"
        );
        assert_eq!(
            sort_title(PageSection::Removed, Sort::Name, ListedSort::Opened),
            "По имени"
        );
        assert_eq!(
            [PageSection::All, PageSection::Listed, PageSection::Removed].map(section_title),
            ["Все", "В списке", "Убранные"]
        );
    }

    #[test]
    fn opened_is_told_in_coarse_units() {
        assert_eq!(opened(0, None), "не открывался");
        assert_eq!(opened(30_000, Some(0)), "только что");
        assert_eq!(opened(5 * MINUTE + 1, Some(0)), "5 мин назад");
        assert_eq!(opened(3 * HOUR + 59 * MINUTE, Some(0)), "3 ч назад");
        assert_eq!(opened(2 * DAY + HOUR, Some(0)), "2 дн назад");
        // Время в будущем не даёт отрицательной подписи.
        assert_eq!(opened(0, Some(HOUR)), "только что");
    }

    #[test]
    fn bulk_buttons_name_their_keys() {
        assert_eq!(
            BulkButton::Sheet(BulkKind::Remove).title(),
            ("Убрать из каталога", Some("D"))
        );
        assert_eq!(BulkButton::Show.title(), ("Показать", None));
        assert_eq!(
            BulkKind::Move.action("w2"),
            Action::Move {
                workspace: "w2".into()
            }
        );
    }
}
