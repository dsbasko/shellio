//! Фабрика вида каталога. Тело собрано из безопасных компонентов `shellio-appkit`: строка действий
//! и таблица центра, список строк сбоку и внизу, детали, линия колонок низа и пустое состояние. Что показывать,
//! решает [`crate::face`] по зоне и ширине тела; вид только раскладывает части. Строки читаются
//! страницами `query.catalog` через читатель хоста, действия уходят хосту намерениями.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use shellio_appkit::{
    BarButton, ButtonKind, CheckState, ContextBar, ContextBarIntent, ContextBarState, ContextItem,
    DataTable, EmptyAction, EmptyCard, EmptyKeyed, EmptyState, Fact, FactSheet, FactSheetIntent,
    FactSheetState, FocusLayer, Frame, InspectNode, ItemIntent, ItemList, ItemListState, ItemRow,
    ListIntent, Piece, RowHeight, Rule, Segment, Surface, SurfaceFill, SurfaceRadius, SurfaceSpec,
    TABLE_HEAD_HEIGHT, TABLE_ROW_HEIGHT, TableAction, TableCell, TableColumn, TableHead,
    TableIntent, TableRow, TableState,
};
use shellio_layout::Geometry;
use shellio_plugin_api::{
    AddTab, CatalogContext, CatalogPage, PageRequest, PageSection, Presentation, Projections,
    Refusal,
};
use shellio_plugin_view::{
    Handled, KeyAnswer, PageReader, PanelSink, PluginView, SheetEvent, ViewCtx, ViewFactory,
    ViewIntent,
};
use shellio_theme::AppTheme;

use crate::browse::{Area, Browse, Check, Empty};
use crate::bulk::Ask;
use crate::face::{
    Blank, Body, BulkButton, BulkKind, Column, Detail, Face, Head, Line, ListButton, Pane,
    ProjectAction, blank_card, section_title,
};
use crate::model::MANIFEST;
use crate::screen::{Acted, Screen};

/// Высота строки верха над списком и пустым состоянием.
pub const HEAD: f64 = 34.0;
/// Линия между колонками нижней зоны (`.div-v { width: 1px }`).
pub const DIVIDER: f64 = 1.0;

/// Фабрика тела панели на главном потоке. Просмотр каталога по воркспейсам один на фабрику и
/// переживает тело панели (правило «Положение списков при возврате»).
#[must_use]
pub fn factory() -> Box<dyn ViewFactory> {
    Box::new(Factory {
        store: Rc::default(),
    })
}

/// Просмотр каталога по воркспейсам: раздел, сортировки и фильтр.
#[derive(Clone, Debug, Default)]
pub struct Store {
    by_workspace: HashMap<String, Browse>,
}

impl Store {
    /// Просмотр воркспейса; первое открытие — по умолчанию.
    #[must_use]
    pub fn get(&self, workspace: &str) -> Browse {
        self.by_workspace
            .get(workspace)
            .cloned()
            .unwrap_or_default()
    }

    pub fn put(&mut self, workspace: &str, browse: &Browse) {
        if self.by_workspace.get(workspace) != Some(browse) {
            self.by_workspace
                .insert(workspace.to_owned(), browse.clone());
        }
    }
}

struct Factory {
    store: Rc<RefCell<Store>>,
}

impl ViewFactory for Factory {
    fn plugin(&self) -> &'static str {
        MANIFEST.id
    }

    fn build(&self, ctx: ViewCtx<'_>, _state: &Value) -> Box<dyn PluginView> {
        Box::new(CatalogView::new(&ctx, Rc::clone(&self.store)))
    }
}

/// Число строк высотой `row`, видимых в теле высотой `height` под верхом высотой `top`: шаг
/// `list.page_down` и `list.page_up`.
fn page(height: f64, top: f64, row: f64) -> usize {
    if height <= top || row <= 0.0 {
        return 1;
    }
    // Высота тела — тысячи точек, не больше.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rows = ((height - top) / row).floor() as usize;
    rows.max(1)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

/// Id сегмента раздела.
fn section_id(section: PageSection) -> &'static str {
    match section {
        PageSection::All => "section.all",
        PageSection::Listed => "section.listed",
        PageSection::Removed => "section.removed",
    }
}

fn bar_button(id: &str, title: &str, kind: ButtonKind, key: Option<&str>, tip: &str) -> BarButton {
    BarButton {
        id: id.to_owned(),
        title: title.to_owned(),
        icon: None,
        kind,
        keys: key.iter().map(|key| (*key).to_owned()).collect(),
        tip: tip.to_owned(),
    }
}

/// Вкладка формы каталога кнопки строки действий `id`: «Добавить» центра и «+» сбоку и внизу —
/// «Папки», «Найти в папке» — своя вкладка (`do: 'add'` и `do: 'addScan'` прототипа).
fn add_tab(id: &str) -> Option<AddTab> {
    match id {
        "add" => Some(AddTab::Folders),
        "scan" => Some(AddTab::Scan),
        _ => None,
    }
}

/// Ключ сверки строки действий от ключа тела (`root`) и основа ключей её частей (`base`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarKey {
    pub root: &'static str,
    pub base: &'static str,
}

impl BarKey {
    const fn same(key: &'static str) -> Self {
        Self {
            root: key,
            base: key,
        }
    }
}

/// Строка действий (`.ctx` прототипа) и её ключи сверки от ключа тела. Центр: сегменты разделов,
/// сортировка, «Найти в папке» и «Добавить» — `toolbar`. Сбоку и внизу: кнопка текущего раздела
/// `toolbar.section` (`t`) и «+» — `toolbar`; в деталях вглубь «К списку» и крошка с названием —
/// `detail.toolbar` с частями `detail.back` и `detail.crumbs`. При выборе в любой зоне — «Выбрано:
/// N», «Снять выбор» и действия раздела — `bulk`.
#[must_use]
pub fn bar_state(face: &Face) -> (ContextBarState, BarKey) {
    match &face.head {
        Head::Sections {
            current,
            counts,
            sort,
        } => {
            let items = crate::browse::SECTIONS
                .iter()
                .map(|section| Segment {
                    id: section_id(*section).to_owned(),
                    label: section_title(*section).to_owned(),
                    count: counts.map(|counts| counts.of(*section).to_string()),
                    on: section == current,
                })
                .collect();
            let state = ContextBarState {
                label: "Разделы каталога".to_owned(),
                left: vec![ContextItem::Segments {
                    key: "sections".to_owned(),
                    items,
                }],
                right: vec![
                    ContextItem::Button(bar_button(
                        "sort",
                        sort,
                        ButtonKind::Plain,
                        Some("s"),
                        "Изменить сортировку",
                    )),
                    ContextItem::Button(bar_button(
                        "scan",
                        "Найти в папке",
                        ButtonKind::Plain,
                        None,
                        "",
                    )),
                    ContextItem::Button(BarButton {
                        icon: Some("plus".to_owned()),
                        ..bar_button("add", "Добавить", ButtonKind::Primary, Some("a"), "")
                    }),
                ],
            };
            (state, BarKey::same("toolbar"))
        }
        Head::Compact { section, count } => {
            let title = match count {
                Some(count) => format!("{} {count}", section_title(*section)),
                None => section_title(*section).to_owned(),
            };
            let state = ContextBarState {
                label: "Раздел каталога".to_owned(),
                left: vec![ContextItem::Named {
                    key: "section".to_owned(),
                    button: bar_button(
                        "next_section",
                        &title,
                        ButtonKind::Plain,
                        Some("t"),
                        "Следующий раздел",
                    ),
                }],
                right: vec![ContextItem::Button(BarButton {
                    icon: Some("plus".to_owned()),
                    ..bar_button("add", "", ButtonKind::Flat, None, "Добавить проект")
                })],
            };
            (state, BarKey::same("toolbar"))
        }
        Head::Back { title } => {
            let state = ContextBarState {
                label: "Детали проекта".to_owned(),
                left: vec![
                    ContextItem::Named {
                        key: "back".to_owned(),
                        button: BarButton {
                            icon: Some("chevL".to_owned()),
                            ..bar_button("back", "", ButtonKind::Flat, None, "К списку")
                        },
                    },
                    ContextItem::Crumbs {
                        key: "crumbs".to_owned(),
                        items: vec![title.clone()],
                    },
                ],
                right: Vec::new(),
            };
            (
                state,
                BarKey {
                    root: "detail.toolbar",
                    base: "detail",
                },
            )
        }
        Head::Bulk { selected, buttons } => {
            let right = buttons
                .iter()
                .enumerate()
                .map(|(index, button)| {
                    let (title, key) = button.title();
                    let kind = match button {
                        BulkButton::Sheet(BulkKind::Forget) => ButtonKind::Danger,
                        BulkButton::Show
                        | BulkButton::Hide
                        | BulkButton::Sheet(
                            BulkKind::Remove | BulkKind::Restore | BulkKind::Move,
                        ) => ButtonKind::Plain,
                    };
                    ContextItem::Button(bar_button(
                        &format!("bulk.{}", index + 1),
                        title,
                        kind,
                        key,
                        "",
                    ))
                })
                .collect();
            let state = ContextBarState {
                label: "Выбранные проекты".to_owned(),
                left: vec![
                    ContextItem::Text {
                        key: "count".to_owned(),
                        text: format!("Выбрано: {selected}"),
                        strong: true,
                    },
                    ContextItem::Button(bar_button(
                        "clear",
                        "Снять выбор",
                        ButtonKind::Flat,
                        None,
                        "",
                    )),
                ],
                right,
            };
            (state, BarKey::same("bulk"))
        }
    }
}

/// Имя колонки в узлах и ключах сверки таблицы (`ck` колонок `K.table` каталога).
#[must_use]
pub fn column_key(column: Column) -> &'static str {
    match column {
        Column::Check => "check",
        Column::Project => "title",
        Column::Folder => "folder",
        Column::Workbenches => "workbenches",
        Column::Sessions => "sessions",
        Column::Opened => "opened",
        Column::Actions => "actions",
    }
}

fn check_state(check: Check) -> CheckState {
    match check {
        Check::Off => CheckState::Off,
        Check::Mixed => CheckState::Mixed,
        Check::On => CheckState::On,
    }
}

/// Колонки таблицы центра по прототипу: флажок 34 с общим флажком, «Проект» и «Папка» делят
/// остаток, «Области» 78 и «Сессии» 68 вправо, «Открыт» 116, кнопки строки 76 без подписи.
#[must_use]
pub fn table_columns(columns: &[Column], check: Check) -> Vec<TableColumn> {
    columns
        .iter()
        .map(|column| {
            let (head, width, numeric) = match column {
                Column::Check => (TableHead::Check(check_state(check)), Some(34.0), false),
                Column::Project | Column::Folder => {
                    (TableHead::Label(column.title().to_owned()), None, false)
                }
                Column::Workbenches => (
                    TableHead::Label(column.title().to_owned()),
                    Some(78.0),
                    true,
                ),
                Column::Sessions => (
                    TableHead::Label(column.title().to_owned()),
                    Some(68.0),
                    true,
                ),
                Column::Opened => (
                    TableHead::Label(column.title().to_owned()),
                    Some(116.0),
                    false,
                ),
                Column::Actions => (TableHead::Blank, Some(76.0), false),
            };
            TableColumn {
                key: column_key(*column).to_owned(),
                head,
                width,
                numeric,
            }
        })
        .collect()
}

/// Кнопки строки (`rowActions` прототипа): показать или скрыть в списке (у убранного её нет),
/// затем «Действия».
#[must_use]
pub fn row_actions(line: &Line) -> Vec<TableAction> {
    let list = line.list.map(|button| match button {
        ListButton::Show => TableAction {
            id: "show".to_owned(),
            icon: "plus".to_owned(),
            tip: "Показать в списке (x)".to_owned(),
        },
        ListButton::Hide => TableAction {
            id: "hide".to_owned(),
            icon: "minus".to_owned(),
            tip: "Скрыть из списка (x)".to_owned(),
        },
    });
    list.into_iter()
        .chain([TableAction {
            id: "more".to_owned(),
            icon: "more".to_owned(),
            tip: "Действия".to_owned(),
        }])
        .collect()
}

/// Строка таблицы центра по колонкам: флажок, название с отметкой, папка моноширинным, число
/// областей, пустые «Сессии» (источников до P2.1 нет), «Открыт» и кнопки строки.
#[must_use]
pub fn table_row(line: &Line, columns: &[Column]) -> TableRow {
    let text = |text: String, mono: bool| TableCell::Text { text, mono };
    TableRow {
        id: line.id.clone(),
        cells: columns
            .iter()
            .map(|column| match column {
                Column::Check => TableCell::Check(line.checked),
                Column::Project => TableCell::Title {
                    label: line.title.clone(),
                    mark: line.mark.map(str::to_owned),
                },
                Column::Folder => text(line.folder.clone(), true),
                Column::Workbenches => text(line.workbenches.to_string(), false),
                Column::Sessions => TableCell::Blank,
                Column::Opened => text(line.opened.clone(), false),
                Column::Actions => TableCell::Actions(row_actions(line)),
            })
            .collect(),
        on: line.cursor,
        dim: line.dim,
    }
}

/// Строка списка сбоку и внизу по `K.row` каталога: флажок, значок папки, название без отметки
/// (отметку показывает только таблица), папка подписью, справа кнопки строки; числа сессий до P2.1
/// нет.
#[must_use]
pub fn list_item(line: &Line) -> ItemRow {
    ItemRow {
        id: line.id.clone(),
        check: Some(line.checked),
        icon: Some("folder".to_owned()),
        title: line.title.clone(),
        sub: Some(line.folder.clone()),
        count: None,
        actions: row_actions(line),
        dim: line.dim,
        control: None,
        keys: None,
    }
}

/// Строки проектов списка сбоку и внизу; верх — строка действий. Таблицу центра показывает свой
/// вид.
#[must_use]
pub fn list_items(face: &Face) -> Vec<ItemRow> {
    match &face.body {
        Body::List(lines) | Body::Split { rows: lines, .. } => {
            lines.iter().map(list_item).collect()
        }
        Body::Table { .. } | Body::Loading | Body::Empty(_) | Body::Detail(_) => Vec::new(),
    }
}

/// Таблица центра: колонки ширины тела с общим флажком и строки проектов, курсор — строка под
/// ним. `None` — тело не таблица.
#[must_use]
pub fn table_state(face: &Face) -> Option<TableState> {
    let Body::Table {
        columns,
        check,
        rows,
    } = &face.body
    else {
        return None;
    };
    Some(TableState {
        label: MANIFEST.title.to_owned(),
        columns: table_columns(columns, *check),
        rows: rows.iter().map(|line| table_row(line, columns)).collect(),
        selected: rows
            .iter()
            .find(|line| line.cursor)
            .map(|line| line.id.clone()),
    })
}

/// Детали на экране: сбоку вглубь или внизу рядом со списком.
fn shown_detail(face: &Face) -> Option<&Detail> {
    match &face.body {
        Body::Detail(detail)
        | Body::Split {
            detail: Some(detail),
            ..
        } => Some(detail),
        _ => None,
    }
}

/// Кнопка действия проекта (`K.btn` в `.cat-actions`): «Открыть» и «Вернуть проект» — главные,
/// «Забыть проект…» — опасная, клавиша — плашкой.
#[must_use]
pub fn action_button(action: ProjectAction) -> BarButton {
    let (title, key) = action.title();
    let kind = match action {
        ProjectAction::Open | ProjectAction::Restore => ButtonKind::Primary,
        ProjectAction::Forget => ButtonKind::Danger,
        ProjectAction::Rename
        | ProjectAction::List(_)
        | ProjectAction::Move
        | ProjectAction::Remove => ButtonKind::Plain,
    };
    bar_button(action.id(), title, kind, Some(key), "")
}

/// Тело деталей: пары `K.kv` по порядку и кнопки действий проекта. Сбоку «К списку» и название —
/// строка действий, внизу заголовка у деталей нет (`detail(p, pr, false)` прототипа). Раздела
/// «Сессии» до P2.1 нет: прототип не рисует его без сессий.
#[must_use]
pub fn detail_state(face: &Face) -> FactSheetState {
    let Some(detail) = shown_detail(face) else {
        return FactSheetState::default();
    };
    FactSheetState {
        label: format!("Детали проекта {}", detail.title),
        facts: detail
            .facts
            .iter()
            .map(|fact| Fact {
                key: fact.key.to_owned(),
                value: fact.value.clone(),
                mono: fact.mono,
            })
            .collect(),
        actions: detail.actions.iter().copied().map(action_button).collect(),
    }
}

/// Карточка пустого состояния.
fn empty_card(blank: &Blank) -> EmptyCard {
    EmptyCard {
        icon: Some(blank.icon),
        title: blank.title.to_owned(),
        hint: blank.hint.to_owned(),
        actions: blank
            .actions
            .iter()
            .map(|action| EmptyAction {
                title: action.title.to_owned(),
                keys: action.key.iter().map(|key| (*key).to_owned()).collect(),
                unavailable: action.unavailable.map(str::to_owned),
                primary: action.primary,
            })
            .collect(),
    }
}

/// Кадры частей тела шириной `width` и высотой `height`: строка действий, таблица, список,
/// детали, пустое состояние и линия колонок. `None` — часть скрыта.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frames {
    /// Строка действий: верх тела, внизу — верх левой колонки.
    pub bar: Option<Frame>,
    /// Таблица центра с закреплённой строкой заголовков.
    pub table: Option<Frame>,
    pub list: Option<Frame>,
    pub detail: Option<Frame>,
    pub empty: Option<Frame>,
    /// Линия между колонками нижней зоны (`<тело>.divider.1`).
    pub divider: Option<Frame>,
}

/// Раскладка тела: строка действий сверху, под ней таблица, список, детали вглубь или пустое
/// состояние. Внизу (`K.cols`) левая колонка — половина ширины со строкой действий и списком или
/// пустым состоянием под ней, линия 1 и правая колонка деталей во всю высоту.
#[must_use]
pub fn frames(body: &Body, pane: Pane, width: f64, height: f64) -> Frames {
    let width = width.max(0.0);
    let height = height.max(0.0);
    let column = match pane {
        Pane::Bar => width / 2.0,
        Pane::Side | Pane::Table => width,
    };
    let head = HEAD.min(height);
    let under = Some(Frame::new(0.0, head, column, height - head));
    let none = Frames {
        bar: Some(Frame::new(0.0, 0.0, column, head)),
        table: None,
        list: None,
        detail: None,
        empty: None,
        divider: (pane == Pane::Bar).then(|| Frame::new(column, 0.0, DIVIDER, height)),
    };
    match body {
        Body::Loading => none,
        Body::Empty(_) => Frames {
            empty: under,
            ..none
        },
        Body::Table { .. } => Frames {
            table: under,
            ..none
        },
        Body::List(_) => Frames {
            list: under,
            ..none
        },
        Body::Detail(_) => Frames {
            detail: under,
            ..none
        },
        Body::Split { detail, .. } => {
            let right = column + DIVIDER;
            Frames {
                list: under,
                detail: detail
                    .is_some()
                    .then(|| Frame::new(right, 0.0, (width - right).max(0.0), height)),
                ..none
            }
        }
    }
}

/// Часть тела, которую делят вид и обработчики компонентов.
struct Shared {
    store: Rc<RefCell<Store>>,
    workspace: RefCell<String>,
    screen: RefCell<Screen>,
    root: Surface,
    bar: ContextBar,
    /// Ключи сверки показанной строки действий от ключа тела.
    bar_key: Cell<BarKey>,
    table: DataTable,
    list: ItemList,
    detail: FactSheet,
    /// Линия колонок нижней зоны.
    divider: Rule,
    /// Пустое состояние на каждый вид: число действий карточки задаёт создание `EmptyState`.
    empties: Vec<(Empty, EmptyState)>,
    size: Cell<(f64, f64)>,
    placed: Cell<Option<Frames>>,
    /// Пустое состояние на экране: его действие относится к нему.
    blank: Cell<Option<Empty>>,
    sink: PanelSink,
    pages: PageReader,
    me: Weak<Shared>,
}

impl Shared {
    fn rows(&self) -> usize {
        let height = self.size.get().1;
        match self.screen.borrow().pane() {
            Pane::Table => page(height, HEAD + TABLE_HEAD_HEIGHT, TABLE_ROW_HEIGHT),
            Pane::Side | Pane::Bar => page(height, HEAD, self.list.row_height()),
        }
    }

    /// Части получают состояние экрана; просмотр запоминается по воркспейсу.
    fn show(&self) {
        let (width, height) = self.size.get();
        let face = self.screen.borrow().face(width, now());
        let cursor = self
            .screen
            .borrow()
            .catalog()
            .cursor_row()
            .map(|line| line.id.clone());
        self.list.set_state(&ItemListState {
            label: MANIFEST.title.to_owned(),
            rows: list_items(&face),
            selected: cursor,
            height: RowHeight::default(),
        });
        self.detail.set_state(detail_state(&face));
        if let Some(table) = table_state(&face) {
            self.table.set_state(&table);
        }
        let (bar, key) = bar_state(&face);
        self.bar.set_state(bar);
        self.bar_key.set(key);
        let blank = match face.body {
            Body::Empty(empty) => Some(empty),
            _ => None,
        };
        self.blank.set(blank);
        self.layout(frames(&face.body, face.pane, width, height));
        let browse = self.screen.borrow().catalog().browse().clone();
        self.store
            .borrow_mut()
            .put(&self.workspace.borrow(), &browse);
    }

    fn layout(&self, placed: Frames) {
        let blank = self.blank.get();
        for (kind, empty) in &self.empties {
            empty.set_hidden(placed.empty.is_none() || blank != Some(*kind));
        }
        if self.placed.replace(Some(placed)) == Some(placed) {
            return;
        }
        let none = Frame::new(0.0, 0.0, 0.0, 0.0);
        self.bar.set_hidden(placed.bar.is_none());
        self.root.place(&self.bar, placed.bar.unwrap_or(none));
        self.table.set_hidden(placed.table.is_none());
        self.root.place(&self.table, placed.table.unwrap_or(none));
        self.list.set_hidden(placed.list.is_none());
        self.detail.set_hidden(placed.detail.is_none());
        self.root.place(&self.list, placed.list.unwrap_or(none));
        self.root.place(&self.detail, placed.detail.unwrap_or(none));
        self.divider.set_hidden(placed.divider.is_none());
        self.root
            .place(&self.divider, placed.divider.unwrap_or(none));
        for (_, empty) in &self.empties {
            self.root.place(empty, placed.empty.unwrap_or(none));
        }
    }

    fn read(&self, request: PageRequest) {
        let me = self.me.clone();
        self.pages.read(
            request,
            Box::new(move |outcome| {
                if let Some(shared) = me.upgrade() {
                    shared.answer(outcome);
                }
            }),
        );
    }

    /// Исход чтения страницы. Отказ бросает чтение: строки остаются прежними, следующая ревизия
    /// каталога читает заново.
    fn answer(&self, outcome: Result<CatalogPage, Refusal>) {
        let Ok(page) = outcome else {
            return;
        };
        let rows = self.rows();
        let next = self.screen.borrow_mut().accept(&page, rows);
        if let Some(next) = next {
            self.read(next);
        }
        self.show();
    }

    /// Намерение уходит хосту, исход показывают новые проекции. Хост держит исход только
    /// последнего запроса тела: ждущий шаг массового действия после него исхода не получит и
    /// бросается.
    fn ask(&self, ask: Ask) {
        let mut screen = self.screen.borrow_mut();
        if screen.awaits() {
            screen.drop_flow();
        }
        drop(screen);
        self.sink.send(ask.into(), Box::new(|_| {}));
    }

    /// Шаг массового действия уходит хосту; исход ведёт действие дальше, состав `preview`
    /// открывает sheet окна.
    fn step(&self, ask: Ask) {
        let me = self.me.clone();
        self.sink.send(
            ask.into(),
            Box::new(move |outcome| {
                if let Some(shared) = me.upgrade() {
                    let next = shared.screen.borrow_mut().answer(outcome);
                    shared.run(next);
                    shared.offer_sheet();
                }
            }),
        );
    }

    /// Sheet показанного состава уходит хосту. Хост его не принял — действие брошено: исхода
    /// sheet не будет.
    fn offer_sheet(&self) {
        let Some(content) = self.screen.borrow().sheet() else {
            return;
        };
        if !self.sink.open_sheet(content) {
            self.screen.borrow_mut().drop_flow();
        }
    }

    fn run(&self, acted: Acted) {
        match acted {
            Acted::Read(request) => self.read(request),
            Acted::Ask(ask) => self.ask(ask),
            Acted::Bulk(ask) => self.step(ask),
            Acted::Local | Acted::NotApplicable => {}
        }
        self.show();
    }

    fn list_intent(&self, intent: &ListIntent) {
        let acted = match intent {
            ListIntent::Select { id } => self.screen.borrow_mut().press_row(id),
            ListIntent::Activate { id } => self.screen.borrow_mut().activate_row(id),
            ListIntent::Cancel => self.screen.borrow_mut().intent(
                &ViewIntent::List(shellio_plugin_view::ListMove::Collapse),
                1,
            ),
        };
        self.run(acted);
    }

    /// Намерение таблицы центра: строка — как строка списка, флажок строки — её отметка, общий
    /// флажок — `V`, «+» и «−» — показ и скрытие в списке. «Действия» обработчика пока не имеют.
    fn table_intent(&self, intent: TableIntent) {
        let acted = match intent {
            TableIntent::Select { id } => return self.list_intent(&ListIntent::Select { id }),
            TableIntent::Activate { id } => return self.list_intent(&ListIntent::Activate { id }),
            TableIntent::Cancel => return self.list_intent(&ListIntent::Cancel),
            TableIntent::Check { id } => self.screen.borrow_mut().check_row(&id),
            TableIntent::CheckAll => self
                .screen
                .borrow_mut()
                .act("projects.select_all")
                .unwrap_or(Acted::NotApplicable),
            TableIntent::Action { row, action } => self.row_action(&row, &action),
        };
        self.run(acted);
    }

    /// Кнопка строки таблицы или списка: «+» и «−» — показ и скрытие в списке; «Действия»
    /// обработчика пока не имеют.
    fn row_action(&self, row: &str, action: &str) -> Acted {
        match action {
            "show" => self.screen.borrow_mut().list_row(row, ListButton::Show),
            "hide" => self.screen.borrow_mut().list_row(row, ListButton::Hide),
            _ => Acted::NotApplicable,
        }
    }

    /// Кнопка действия в деталях: действие показанного проекта тем же обработчиком, что клавиша.
    fn detail_press(&self, id: &str) {
        let (width, _) = self.size.get();
        let face = self.screen.borrow().face(width, now());
        let pressed = shown_detail(&face).and_then(|detail| {
            detail
                .actions
                .iter()
                .find(|action| action.id() == id)
                .map(|action| (detail.id.clone(), *action))
        });
        let acted = match pressed {
            Some((project, action)) => self.screen.borrow_mut().project_action(&project, action),
            None => Acted::NotApplicable,
        };
        self.run(acted);
    }

    /// Намерение списка сбоку и внизу: строка — как строка таблицы, флажок строки — её отметка,
    /// кнопки строки — как в таблице.
    fn item_intent(&self, intent: ItemIntent) {
        let acted = match intent {
            ItemIntent::Select { id } => return self.list_intent(&ListIntent::Select { id }),
            ItemIntent::Activate { id } => return self.list_intent(&ListIntent::Activate { id }),
            ItemIntent::Cancel => return self.list_intent(&ListIntent::Cancel),
            ItemIntent::Check { id } => self.screen.borrow_mut().check_row(&id),
            ItemIntent::Action { row, action } => self.row_action(&row, &action),
            // Строки каталога без переключателя и радио-кнопки: намерения контрола у них нет.
            ItemIntent::Toggle { .. } => return,
        };
        self.run(acted);
    }

    /// Нажатие в строке действий: сегмент или кнопка раздела, сортировка, «Снять выбор», действия
    /// выбора и «К списку»; «Добавить» и «+» — форма каталога на «Папках», «Найти в папке» — на
    /// своей вкладке.
    fn bar_press(&self, id: &str) {
        let section = crate::browse::SECTIONS
            .iter()
            .find(|section| section_id(**section) == id);
        let acted = if let Some(section) = section {
            self.screen.borrow_mut().set_section(*section)
        } else if let Some(place) = id.strip_prefix("bulk.") {
            let (width, _) = self.size.get();
            let face = self.screen.borrow().face(width, now());
            let button = match (&face.head, place.parse::<usize>()) {
                (Head::Bulk { buttons, .. }, Ok(n)) => {
                    n.checked_sub(1).and_then(|at| buttons.get(at)).cloned()
                }
                _ => None,
            };
            match button {
                Some(button) => self.screen.borrow_mut().bulk(&button),
                None => Acted::NotApplicable,
            }
        } else {
            match id {
                "sort" => self
                    .screen
                    .borrow_mut()
                    .act("projects.sort")
                    .unwrap_or(Acted::NotApplicable),
                "clear" => self.screen.borrow_mut().clear_selection(),
                "next_section" => self
                    .screen
                    .borrow_mut()
                    .act("projects.next_section")
                    .unwrap_or(Acted::NotApplicable),
                "back" => self.screen.borrow_mut().intent(
                    &ViewIntent::List(shellio_plugin_view::ListMove::Collapse),
                    1,
                ),
                _ => match add_tab(id) {
                    Some(tab) => self.screen.borrow().add_form(tab),
                    None => Acted::NotApplicable,
                },
            }
        };
        self.run(acted);
    }

    /// Действие показанного пустого состояния: «Сбросить фильтр» снимает фильтр, «Добавить папку»
    /// и «Найти в папке» — форма каталога своей вкладки.
    fn empty_action(&self, kind: Empty, index: usize) {
        if self.blank.get() != Some(kind) {
            return;
        }
        let rows = self.rows();
        let acted = self.screen.borrow_mut().blank_action(kind, index, rows);
        self.run(acted);
    }

    /// Воркспейс панели сменился: просмотр прежнего запоминается, новый начинает со своего.
    fn rehome(&self, projections: &Projections) {
        let browse = self.store.borrow().get(&projections.workspace);
        let (screen, first) = Screen::new(browse, projections.catalog);
        let pane = self.screen.borrow().pane();
        *self.screen.borrow_mut() = screen;
        self.screen.borrow_mut().set_pane(pane);
        self.workspace.replace(projections.workspace.clone());
        self.read(first);
    }
}

struct CatalogView {
    shared: Rc<Shared>,
}

impl CatalogView {
    fn new(ctx: &ViewCtx<'_>, store: Rc<RefCell<Store>>) -> CatalogView {
        let root = Surface::new(
            ctx.app,
            ctx.theme,
            SurfaceSpec {
                fill: SurfaceFill::Panel,
                line: false,
                radius: SurfaceRadius::None,
                layer: FocusLayer::Plain,
            },
        );
        let workspace = ctx.projections.workspace.clone();
        let browse = store.borrow().get(&workspace);
        let (screen, first) = Screen::new(browse, ctx.projections.catalog);
        let app = *ctx.app;
        let shared = Rc::new_cyclic(|weak: &Weak<Shared>| {
            // Компоненты зовут обработчик изнутри AppKit и менять себя синхронно не дают: нажатие
            // исполняется следующим блоком цикла главного потока.
            let pressed = weak.clone();
            let detail =
                FactSheet::new(ctx.app, ctx.theme, move |FactSheetIntent::Press { id }| {
                    let pressed = pressed.clone();
                    app.perform_in_loop(move |_| {
                        if let Some(shared) = pressed.upgrade() {
                            shared.detail_press(&id);
                        }
                    });
                });
            detail.set_hidden(true);
            let divider = Rule::new(ctx.app, ctx.theme);
            divider.set_hidden(true);
            let pressed = weak.clone();
            let list = ItemList::new(ctx.app, ctx.theme, move |intent| {
                let pressed = pressed.clone();
                app.perform_in_loop(move |_| {
                    if let Some(shared) = pressed.upgrade() {
                        shared.item_intent(intent);
                    }
                });
            });
            let pressed = weak.clone();
            let table = DataTable::new(ctx.app, ctx.theme, move |intent| {
                let pressed = pressed.clone();
                app.perform_in_loop(move |_| {
                    if let Some(shared) = pressed.upgrade() {
                        shared.table_intent(intent);
                    }
                });
            });
            table.set_hidden(true);
            let pressed = weak.clone();
            let bar = ContextBar::new(
                ctx.app,
                ctx.theme,
                ContextBarState::default(),
                move |ContextBarIntent::Press { id }| {
                    let pressed = pressed.clone();
                    app.perform_in_loop(move |_| {
                        if let Some(shared) = pressed.upgrade() {
                            shared.bar_press(&id);
                        }
                    });
                },
            );
            let empties = [
                Empty::NoProjects,
                Empty::NoRows { filtered: true },
                Empty::NoRows { filtered: false },
            ]
            .into_iter()
            .map(|kind| {
                let pressed = weak.clone();
                let empty = EmptyState::new(
                    ctx.app,
                    ctx.theme,
                    empty_card(&blank_card(kind)),
                    move |index| {
                        let pressed = pressed.clone();
                        app.perform_in_loop(move |_| {
                            if let Some(shared) = pressed.upgrade() {
                                shared.empty_action(kind, index);
                            }
                        });
                    },
                );
                empty.set_hidden(true);
                (kind, empty)
            })
            .collect();
            Shared {
                store,
                workspace: RefCell::new(workspace),
                screen: RefCell::new(screen),
                root,
                bar,
                bar_key: Cell::new(BarKey::same("toolbar")),
                table,
                list,
                detail,
                divider,
                empties,
                size: Cell::new((0.0, 0.0)),
                placed: Cell::new(None),
                blank: Cell::new(None),
                sink: ctx.sink.clone(),
                pages: ctx.pages.clone(),
                me: weak.clone(),
            }
        });
        shared.read(first);
        shared.show();
        CatalogView { shared }
    }
}

impl PluginView for CatalogView {
    fn body(&self) -> Piece<'_> {
        Piece::from(&self.shared.root)
    }

    /// Зона выбирает представление: таблица, список с деталями вглубь или список с деталями
    /// рядом. Перенос панели тело не пересобирает, поэтому представление меняется здесь.
    fn adapt(&mut self, geometry: &Geometry, presentation: &Presentation) {
        self.shared.size.set((geometry.width, geometry.height));
        self.shared
            .screen
            .borrow_mut()
            .set_pane(Pane::of(presentation.variant));
        self.shared.show();
    }

    fn update(&mut self, _state: &Value) {}

    fn project(&mut self, projections: &Projections) {
        if *self.shared.workspace.borrow() != projections.workspace {
            self.shared.rehome(projections);
            self.shared.show();
            return;
        }
        let reread = self.shared.screen.borrow_mut().project(projections.catalog);
        self.shared.run(Acted::read(reread));
    }

    fn set_theme(&mut self, theme: &AppTheme) {
        self.shared.root.set_theme(theme);
        self.shared.bar.set_theme(theme);
        self.shared.table.set_theme(theme);
        self.shared.list.set_theme(theme);
        self.shared.detail.set_theme(theme);
        self.shared.divider.set_theme(theme);
        for (_, empty) in &self.shared.empties {
            empty.set_theme(theme);
        }
    }

    fn set_active(&mut self, active: bool) {
        if active {
            self.shared.show();
        }
    }

    fn set_focused(&mut self, _focused: bool) {}

    /// Клавиши строк ведёт хост намерениями `list.*`: список first responder не получает, иначе
    /// его собственные стрелки пошли бы мимо курсора каталога.
    fn focus_preferred(&self) {}

    fn inspect(&self, prefix: &str) -> Vec<InspectNode> {
        self.inspect_keyed(prefix, None)
    }

    /// Строка действий `<панель>.bar` получает ключи от ключа тела: `<тело>.toolbar`,
    /// `<тело>.bulk` или `<тело>.detail.toolbar` с частями от `<тело>.detail`; таблица центра
    /// `<панель>.list` — `<тело>.table`, её строки называются по `ProjectId`, как строки списка
    /// сбоку и внизу; строки списка — `<тело>.list.row.<n>` с частями `K.row`.
    fn inspect_keyed(&self, prefix: &str, ck: Option<&str>) -> Vec<InspectNode> {
        let parent = prefix.strip_suffix('.').unwrap_or(prefix);
        let body = format!("{prefix}body");
        let mut nodes = self.shared.root.inspect(&body, Some(parent));
        let Some(placed) = self.shared.placed.get() else {
            return nodes;
        };
        if placed.bar.is_some() {
            let key = self.shared.bar_key.get();
            let root = ck.map(|ck| format!("{ck}.{}", key.root));
            let base = ck.map(|ck| format!("{ck}.{}", key.base));
            nodes.extend(self.shared.bar.inspect_based(
                &format!("{prefix}bar"),
                Some(&body),
                root.as_deref(),
                base.as_deref(),
            ));
        }
        if placed.table.is_some() {
            let key = ck.map(|ck| format!("{ck}.table"));
            nodes.extend(self.shared.table.inspect_keyed(
                &format!("{prefix}list"),
                Some(&body),
                key.as_deref(),
            ));
        }
        if placed.list.is_some() {
            let key = ck.map(|ck| format!("{ck}.list"));
            nodes.extend(self.shared.list.inspect_keyed(
                &format!("{prefix}list"),
                Some(&body),
                key.as_deref(),
            ));
        }
        if placed.detail.is_some() {
            let key = ck.map(|ck| format!("{ck}.detail"));
            nodes.extend(self.shared.detail.inspect_keyed(
                &format!("{prefix}detail"),
                Some(&body),
                key.as_deref(),
            ));
        }
        if placed.divider.is_some() {
            let key = ck.map(|ck| format!("{ck}.divider.1"));
            nodes.push(self.shared.divider.inspect_keyed(
                &format!("{prefix}divider"),
                Some(&body),
                key.as_deref(),
            ));
        }
        let blank = self.shared.blank.get();
        if placed.empty.is_some()
            && let Some((_, empty)) = self
                .shared
                .empties
                .iter()
                .find(|(kind, _)| Some(*kind) == blank)
        {
            // `.empty` каталога растянут на место списка (`flex: 1`): ключ у места, а не у блока.
            let key = ck.map(|ck| format!("{ck}.empty"));
            nodes.extend(empty.inspect_keyed_at(
                &format!("{prefix}empty"),
                Some(&body),
                key.as_deref(),
                EmptyKeyed::Place,
            ));
        }
        nodes
    }

    fn intent(&mut self, intent: &ViewIntent) -> Handled {
        let rows = self.shared.rows();
        let acted = self.shared.screen.borrow_mut().intent(intent, rows);
        self.shared.run(acted);
        Handled::Yes
    }

    /// Каталог с разделом и запросом `projects.manage`; чужие `args` вид не трогают.
    fn reopen(&mut self, args: &Value) {
        let Ok(Some(context)) = CatalogContext::from_args(args) else {
            return;
        };
        let acted = self.shared.screen.borrow_mut().reopen(&context);
        self.shared.run(acted);
    }

    /// Фильтр действует на выборку: деталям вглубь фильтровать нечего.
    fn filterable(&self) -> bool {
        let screen = self.shared.screen.borrow();
        !(screen.pane() == Pane::Side && screen.catalog().area() == Area::Detail)
    }

    /// Фильтр воркспейса мог снять вид («Сбросить фильтр») или тело другой области.
    fn filter_text(&self) -> Option<String> {
        Some(
            self.shared
                .screen
                .borrow()
                .catalog()
                .browse()
                .filter
                .clone(),
        )
    }

    /// Действие строки под курсором или выбора: намерение уходит хосту ответом — квитанцию
    /// клавиши хост пишет под именем действия; шаг массового действия вид отправляет сам.
    fn key(&self, action: &str) -> Option<KeyAnswer> {
        let acted = self.shared.screen.borrow_mut().act(action)?;
        let answer = match acted {
            Acted::Read(request) => {
                self.shared.read(request);
                KeyAnswer::Local
            }
            Acted::Ask(ask) => KeyAnswer::Request(ask.into()),
            // Исход шага массового действия нужен виду: запрос идёт через `PanelSink`.
            Acted::Bulk(ask) => {
                self.shared.step(ask);
                KeyAnswer::Sent
            }
            Acted::Local => KeyAnswer::Local,
            Acted::NotApplicable => KeyAnswer::NotApplicable,
        };
        self.shared.show();
        Some(answer)
    }

    /// Исход sheet массового действия: подтверждение уходит хосту, отмена бросает действие.
    fn sheet(&mut self, event: SheetEvent) {
        let acted = self.shared.screen.borrow_mut().sheet_event(event);
        self.shared.run(acted);
    }

    fn close_view(&mut self) {}
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use shellio_layout::Zone;
    use shellio_plugin_api::{CatalogLine, PageSection, PageTotals, PanelModel};

    use super::*;
    use crate::face::{DetailFact, ListButton};
    use crate::model::Model;

    fn line(id: &str, checked: bool) -> Line {
        Line {
            id: id.to_owned(),
            title: id.to_uppercase(),
            mark: Some("В списке"),
            folder: format!("/src/{id}"),
            workbenches: 2,
            opened: "только что".to_owned(),
            list: Some(ListButton::Hide),
            cursor: false,
            checked,
            dim: false,
        }
    }

    #[test]
    fn page_counts_whole_rows_under_the_head() {
        // Список сбоку и внизу: строка `.row` с подписью — 36.
        assert_eq!(page(HEAD + 10.0 * 36.0, HEAD, 36.0), 10);
        assert_eq!(page(HEAD + 10.5 * 36.0, HEAD, 36.0), 10);
        assert_eq!(page(HEAD, HEAD, 36.0), 1);
        assert_eq!(page(0.0, HEAD, 36.0), 1);
        assert_eq!(page(HEAD + 100.0, HEAD, 0.0), 1);
        // Таблица центра: под строкой действий ещё закреплённая строка заголовков.
        let table = HEAD + TABLE_HEAD_HEIGHT;
        let row = TABLE_ROW_HEIGHT;
        assert_eq!(page(table + 10.0 * row, table, row), 10);
        assert_eq!(page(HEAD + 10.0 * row, table, row), 9);
        assert_eq!(page(table, table, row), 1);
    }

    /// Строка списка сбоку и внизу по `K.row`: флажок, значок папки, название без отметки, папка
    /// подписью, кнопки строки как в таблице; у убранного — только «Действия» и бледность.
    #[test]
    fn list_item_follows_the_row_of_the_prototype() {
        let item = list_item(&line("a", true));
        assert_eq!(item.id, "a");
        assert_eq!(item.check, Some(true));
        assert_eq!(item.icon.as_deref(), Some("folder"));
        assert_eq!(item.title, "A", "отметки у строки списка нет");
        assert_eq!(item.sub.as_deref(), Some("/src/a"));
        assert_eq!(item.count, None, "сессий до P2.1 нет");
        let icons: Vec<&str> = item.actions.iter().map(|a| a.icon.as_str()).collect();
        assert_eq!(icons, ["minus", "more"]);
        assert!(!item.dim);
        let removed = list_item(&Line {
            list: None,
            dim: true,
            ..line("b", false)
        });
        assert_eq!(removed.check, Some(false));
        assert_eq!(removed.actions.len(), 1);
        assert!(removed.dim);
    }

    #[test]
    fn store_keeps_the_browse_of_each_workspace() {
        let mut store = Store::default();
        assert_eq!(store.get("w1"), Browse::default());
        let browse = Browse {
            section: PageSection::Removed,
            filter: "pay".into(),
            ..Browse::default()
        };
        store.put("w1", &browse);
        assert_eq!(store.get("w1"), browse);
        assert_eq!(store.get("w2"), Browse::default());
    }

    /// Просмотр, который Home воркспейса оставил в общем хранилище фабрики, — начало первой панели
    /// каталога того же воркспейса: её первая страница несёт раздел, сортировку и фильтр Home.
    /// Другой воркспейс начинает со своего.
    #[test]
    fn first_panel_starts_from_the_browse_left_by_home() {
        let mut store = Store::default();
        let (mut home, first) = Screen::new(store.get("w1"), 1);
        assert_eq!(first, Browse::default().request(0));
        home.set_section(PageSection::Removed);
        home.act("projects.sort").unwrap();
        home.intent(&ViewIntent::Filter { text: "pay".into() }, 10);
        let left = home.catalog().browse().clone();
        assert_eq!(left.section, PageSection::Removed);
        assert_ne!(left.sort, Browse::default().sort);
        assert_eq!(left.filter, "pay");
        store.put("w1", &left);

        let (panel, first) = Screen::new(store.get("w1"), 2);
        assert_eq!(panel.catalog().browse(), &left);
        assert_eq!(first, left.request(0));
        assert_eq!(first.query.as_deref(), Some("pay"));
        let (_, other) = Screen::new(store.get("w2"), 2);
        assert_eq!(other, Browse::default().request(0));
    }

    /// Таблица центра — свой вид, а не строки списка: колонки ширины тела, строки по порядку
    /// выдачи, курсор — строка под ним; список сбоку строк таблицы не получает.
    #[test]
    fn center_table_follows_the_columns_of_the_width() {
        let wide = crate::face::columns(720.0);
        let face = Face {
            pane: Pane::Table,
            head: Head::Sections {
                current: PageSection::All,
                counts: None,
                sort: "По имени",
            },
            body: Body::Table {
                columns: wide.clone(),
                check: Check::Mixed,
                rows: vec![
                    line("a", true),
                    Line {
                        cursor: true,
                        ..line("b", false)
                    },
                ],
            },
        };
        // Верх центра — строка действий, таблица — свой вид: строк списка нет.
        assert!(list_items(&face).is_empty());
        let Some(table) = table_state(&face) else {
            panic!("у центра есть таблица");
        };
        let keys: Vec<&str> = table.columns.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "check",
                "title",
                "folder",
                "workbenches",
                "sessions",
                "opened",
                "actions"
            ]
        );
        assert_eq!(table.columns[0].head, TableHead::Check(CheckState::Mixed));
        let ids: Vec<&str> = table.rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(table.rows[0].cells[0], TableCell::Check(true));
        assert_eq!(table.selected.as_deref(), Some("b"));
        assert_eq!(detail_state(&face), FactSheetState::default());
        let side = Face {
            pane: Pane::Side,
            body: Body::List(vec![line("a", false)]),
            ..face
        };
        assert!(table_state(&side).is_none());
        let placed = frames(&side.body, side.pane, 300.0, 400.0);
        assert_eq!(placed.table, None);
    }

    fn detail() -> Detail {
        Detail {
            id: "a".into(),
            title: "A".into(),
            facts: vec![
                DetailFact {
                    key: "Статус",
                    value: "В списке слева".into(),
                    mono: false,
                },
                DetailFact {
                    key: "Папка",
                    value: "/src/a".into(),
                    mono: true,
                },
            ],
            actions: vec![
                ProjectAction::Open,
                ProjectAction::List(ListButton::Hide),
                ProjectAction::Remove,
            ],
        }
    }

    /// Тело деталей — пары `K.kv` и кнопки `S.projActions` с клавишами: «Открыть» главная,
    /// «Забыть проект…» опасная; папка — моноширинным.
    #[test]
    fn detail_body_carries_the_pairs_and_the_project_buttons() {
        let side = Face {
            pane: Pane::Side,
            head: Head::Back { title: "A".into() },
            body: Body::Detail(detail()),
        };
        let state = detail_state(&side);
        assert_eq!(state.label, "Детали проекта A");
        assert_eq!(
            state.facts[1],
            Fact {
                key: "Папка".into(),
                value: "/src/a".into(),
                mono: true
            }
        );
        let buttons: Vec<(&str, &str, ButtonKind, &[String])> = state
            .actions
            .iter()
            .map(|button| {
                (
                    button.id.as_str(),
                    button.title.as_str(),
                    button.kind,
                    button.keys.as_slice(),
                )
            })
            .collect();
        assert_eq!(
            buttons,
            [
                (
                    "open",
                    "Открыть",
                    ButtonKind::Primary,
                    &["Enter".to_owned()][..]
                ),
                (
                    "list",
                    "Скрыть из списка",
                    ButtonKind::Plain,
                    &["x".to_owned()][..]
                ),
                (
                    "remove",
                    "Убрать из каталога",
                    ButtonKind::Plain,
                    &["D".to_owned()][..]
                ),
            ]
        );
        assert_eq!(
            action_button(ProjectAction::Forget).kind,
            ButtonKind::Danger
        );
        assert_eq!(
            action_button(ProjectAction::Restore).kind,
            ButtonKind::Primary
        );
    }

    #[test]
    fn details_go_deep_at_the_side_and_beside_the_list_at_the_bottom() {
        let side = Face {
            pane: Pane::Side,
            head: Head::Back { title: "A".into() },
            body: Body::Detail(detail()),
        };
        assert!(list_items(&side).is_empty());
        assert_eq!(detail_state(&side).facts.len(), 2);
        let side_frames = frames(&side.body, side.pane, 300.0, 400.0);
        assert_eq!(side_frames.list, None);
        assert_eq!(side_frames.bar, Some(Frame::new(0.0, 0.0, 300.0, HEAD)));
        assert_eq!(
            side_frames.detail,
            Some(Frame::new(0.0, HEAD, 300.0, 400.0 - HEAD))
        );
        assert_eq!(side_frames.divider, None);

        let bar = Face {
            pane: Pane::Bar,
            head: Head::Compact {
                section: PageSection::All,
                count: Some(1),
            },
            body: Body::Split {
                rows: vec![line("a", false)],
                detail: Some(detail()),
            },
        };
        assert_eq!(list_items(&bar).len(), 1);
        assert_eq!(detail_state(&bar).facts[0].value, "В списке слева");
        // `K.cols`: левая колонка `flex: 0 0 50%` со строкой действий и списком, линия 1, детали.
        let bar_frames = frames(&bar.body, bar.pane, 900.0, 200.0);
        assert_eq!(bar_frames.bar, Some(Frame::new(0.0, 0.0, 450.0, HEAD)));
        assert_eq!(
            bar_frames.list,
            Some(Frame::new(0.0, HEAD, 450.0, 200.0 - HEAD))
        );
        assert_eq!(
            bar_frames.divider,
            Some(Frame::new(450.0, 0.0, DIVIDER, 200.0))
        );
        assert_eq!(
            bar_frames.detail,
            Some(Frame::new(451.0, 0.0, 449.0, 200.0))
        );
        let no_detail = frames(
            &Body::Split {
                rows: Vec::new(),
                detail: None,
            },
            Pane::Bar,
            900.0,
            200.0,
        );
        assert_eq!(no_detail.detail, None);
        let empty = frames(&Body::Empty(Empty::NoProjects), Pane::Bar, 900.0, 200.0);
        assert_eq!(
            empty.empty,
            Some(Frame::new(0.0, HEAD, 450.0, 200.0 - HEAD))
        );
    }

    #[test]
    fn empty_state_stands_under_the_head_and_loading_shows_only_the_head() {
        let empty = frames(&Body::Empty(Empty::NoProjects), Pane::Side, 500.0, 300.0);
        assert_eq!(empty.bar, Some(Frame::new(0.0, 0.0, 500.0, HEAD)));
        assert_eq!(empty.list, None);
        assert_eq!(
            empty.empty,
            Some(Frame::new(0.0, HEAD, 500.0, 300.0 - HEAD))
        );
        let loading = frames(&Body::Loading, Pane::Side, 500.0, 300.0);
        assert_eq!(loading.empty, None);
        assert_eq!(loading.list, None);
        assert_eq!(loading.bar, Some(Frame::new(0.0, 0.0, 500.0, HEAD)));
        let card = empty_card(&blank_card(Empty::NoProjects));
        assert_eq!(card.actions[0].keys, ["a"]);
        let unavailable: Vec<Option<&str>> = card
            .actions
            .iter()
            .map(|action| action.unavailable.as_deref())
            .collect();
        assert_eq!(
            unavailable,
            [None, Some(crate::face::CLONE_LATER), None],
            "«Клонировать» видна недоступной с объяснением"
        );
    }

    /// Адаптация от модели до кадров: вариант зоны выбирает представление, представление —
    /// части тела.
    #[test]
    fn every_zone_adapts_the_same_catalog_to_its_own_parts() {
        let browse = Browse::default();
        let (mut screen, first) = Screen::new(browse, 1);
        let lines: Vec<CatalogLine> = ["a", "b"]
            .iter()
            .map(|id| CatalogLine {
                id: (*id).to_owned(),
                title: (*id).to_owned(),
                roots: vec![PathBuf::from("/src")],
                listed: true,
                position: Some(1),
                removed: false,
                last_opened_at: None,
                workbenches: 1,
            })
            .collect();
        let page = CatalogPage {
            revision: 1,
            workspace: "w".into(),
            request: first,
            rows: lines,
            totals: PageTotals {
                listed: 2,
                registered: 2,
                removed: 0,
                found: 2,
            },
        };
        assert_eq!(screen.accept(&page, 10), None);
        for (zone, width, height) in [
            (Zone::Left, 300.0, 600.0),
            (Zone::Right, 300.0, 600.0),
            (Zone::Center, 800.0, 600.0),
            (Zone::Bottom, 1000.0, 200.0),
        ] {
            let geometry = Geometry::of(zone, width, height);
            let presentation = Model.adapt(&geometry, &()).variant;
            screen.set_pane(Pane::of(presentation));
            let face = screen.face(width, 0);
            let placed = frames(&face.body, face.pane, width, height);
            match zone {
                Zone::Left | Zone::Right => {
                    assert!(matches!(face.body, Body::List(_)), "{zone:?}");
                    assert_eq!(placed.bar, Some(Frame::new(0.0, 0.0, width, HEAD)));
                    assert_eq!(placed.detail, None);
                }
                Zone::Center => {
                    assert!(
                        matches!(&face.body, Body::Table { columns, .. } if columns.len() == 7)
                    );
                    assert_eq!(placed.bar, Some(Frame::new(0.0, 0.0, width, HEAD)));
                    assert_eq!(
                        placed.table,
                        Some(Frame::new(0.0, HEAD, width, height - HEAD))
                    );
                    assert_eq!(placed.list, None);
                }
                Zone::Bottom => {
                    assert!(matches!(face.body, Body::Split { .. }));
                    assert_eq!(placed.bar, Some(Frame::new(0.0, 0.0, width / 2.0, HEAD)));
                    assert!(placed.list.is_some() && placed.detail.is_some());
                }
            }
        }
    }

    /// Сбоку и внизу верх — компактная кнопка раздела `toolbar.section` с клавишей `t` и «+»
    /// кнопкой-значком (`toolbar.button.1`); детали вглубь — «К списку» значком `chevL` и крошка с
    /// названием, ключи `detail.toolbar`, `detail.back`, `detail.crumbs`.
    #[test]
    fn side_and_bottom_heads_follow_the_compact_toolbar_and_detail_head_of_the_prototype() {
        let compact = Face {
            pane: Pane::Side,
            head: Head::Compact {
                section: PageSection::Listed,
                count: Some(4),
            },
            body: Body::Loading,
        };
        let (state, key) = bar_state(&compact);
        assert_eq!(key, BarKey::same("toolbar"));
        let ContextItem::Named { key: name, button } = &state.left[0] else {
            panic!("слева — кнопка раздела со своим ключом");
        };
        assert_eq!(
            (name.as_str(), button.title.as_str(), button.keys.as_slice()),
            ("section", "В списке 4", ["t".to_owned()].as_slice())
        );
        let ContextItem::Button(add) = &state.right[0] else {
            panic!("справа — «+»");
        };
        assert!(add.title.is_empty(), "«+» — кнопка-значок");
        assert_eq!(
            (add.icon.as_deref(), add.kind, add.tip.as_str()),
            (Some("plus"), ButtonKind::Flat, "Добавить проект")
        );
        let bottom = Face {
            pane: Pane::Bar,
            ..compact.clone()
        };
        assert_eq!(bar_state(&bottom), bar_state(&compact));

        let back = Face {
            pane: Pane::Side,
            head: Head::Back {
                title: "orbit".into(),
            },
            body: Body::Detail(detail()),
        };
        let (state, key) = bar_state(&back);
        assert_eq!(
            key,
            BarKey {
                root: "detail.toolbar",
                base: "detail"
            }
        );
        let ContextItem::Named { key: name, button } = &state.left[0] else {
            panic!("слева — «К списку»");
        };
        assert_eq!(
            (name.as_str(), button.icon.as_deref(), button.tip.as_str()),
            ("back", Some("chevL"), "К списку")
        );
        assert!(button.title.is_empty());
        assert_eq!(
            state.left[1],
            ContextItem::Crumbs {
                key: "crumbs".into(),
                items: vec!["orbit".into()]
            }
        );
        assert!(state.right.is_empty());
    }

    fn button_ids(items: &[ContextItem]) -> Vec<(String, String, Vec<String>)> {
        items
            .iter()
            .filter_map(|item| match item {
                ContextItem::Button(button) | ContextItem::Named { button, .. } => {
                    Some((button.id.clone(), button.title.clone(), button.keys.clone()))
                }
                ContextItem::Segments { .. }
                | ContextItem::Text { .. }
                | ContextItem::Crumbs { .. } => None,
            })
            .collect()
    }

    /// Кнопки добавления строки действий открывают форму своей вкладки: «Найти в папке» и
    /// «Добавить» центра, «+» сбоку и внизу; прочие кнопки формы не просят.
    #[test]
    fn add_buttons_of_the_bar_ask_for_the_form_of_their_tab() {
        let sections = Face {
            pane: Pane::Table,
            head: Head::Sections {
                current: PageSection::All,
                counts: None,
                sort: "Имя",
            },
            body: Body::Loading,
        };
        let tabs: Vec<(String, Option<AddTab>)> = button_ids(&bar_state(&sections).0.right)
            .into_iter()
            .map(|(id, title, _)| (title, add_tab(&id)))
            .collect();
        assert_eq!(
            tabs,
            [
                ("Имя".to_owned(), None),
                ("Найти в папке".to_owned(), Some(AddTab::Scan)),
                ("Добавить".to_owned(), Some(AddTab::Folders)),
            ]
        );
        let compact = Face {
            pane: Pane::Side,
            head: Head::Compact {
                section: PageSection::All,
                count: None,
            },
            body: Body::Loading,
        };
        let (state, _) = bar_state(&compact);
        let ids = button_ids(&state.right);
        assert_eq!(ids.len(), 1);
        assert_eq!(add_tab(&ids[0].0), Some(AddTab::Folders), "«+» — «Папки»");
        assert_eq!(add_tab(&button_ids(&state.left)[0].0), None);
        for other in ["sort", "clear", "next_section", "back", "bulk.1"] {
            assert_eq!(add_tab(other), None, "{other}");
        }
    }

    /// Строка действий центра по прототипу: сегменты разделов со счётчиками и три кнопки верха;
    /// при выборе — «Выбрано: N», «Снять выбор» первой и действия раздела.
    #[test]
    fn center_bar_follows_the_toolbar_and_bulk_of_the_prototype() {
        let counts = crate::browse::Counts {
            all: 3,
            listed: 2,
            removed: 1,
        };
        let face = Face {
            pane: Pane::Table,
            head: Head::Sections {
                current: PageSection::Listed,
                counts: Some(counts),
                sort: "Как в списке",
            },
            body: Body::Loading,
        };
        let (state, key) = bar_state(&face);
        assert_eq!(key, BarKey::same("toolbar"));
        let ContextItem::Segments { key: group, items } = &state.left[0] else {
            panic!("слева — сегменты");
        };
        assert_eq!(group, "sections");
        let segments: Vec<(&str, Option<&str>, bool)> = items
            .iter()
            .map(|segment| (segment.label.as_str(), segment.count.as_deref(), segment.on))
            .collect();
        assert_eq!(
            segments,
            [
                ("Все", Some("3"), false),
                ("В списке", Some("2"), true),
                ("Убранные", Some("1"), false)
            ]
        );
        let right = button_ids(&state.right);
        assert_eq!(
            right,
            [
                ("sort".into(), "Как в списке".into(), vec!["s".into()]),
                ("scan".into(), "Найти в папке".into(), vec![]),
                ("add".into(), "Добавить".into(), vec!["a".into()]),
            ]
        );

        let bulk = Face {
            head: Head::Bulk {
                selected: 2,
                buttons: crate::face::bulk_buttons(PageSection::Removed),
            },
            ..face.clone()
        };
        let (state, key) = bar_state(&bulk);
        assert_eq!(key, BarKey::same("bulk"));
        assert_eq!(
            state.left[0],
            ContextItem::Text {
                key: "count".into(),
                text: "Выбрано: 2".into(),
                strong: true,
            }
        );
        assert_eq!(button_ids(&state.left)[0].1, "Снять выбор");
        let titles: Vec<String> = button_ids(&state.right).into_iter().map(|b| b.1).collect();
        assert_eq!(titles, ["Вернуть", "Забыть"]);

        let side = Face {
            pane: Pane::Side,
            ..bulk.clone()
        };
        assert_eq!(
            bar_state(&side),
            bar_state(&bulk),
            "выбор сбоку — та же строка"
        );
        let frames = frames(&Body::Empty(Empty::NoProjects), Pane::Table, 500.0, 300.0);
        assert_eq!(frames.bar, Some(Frame::new(0.0, 0.0, 500.0, HEAD)));
        assert_eq!(frames.list, None);
        assert_eq!(
            frames.empty,
            Some(Frame::new(0.0, HEAD, 500.0, 300.0 - HEAD))
        );
    }

    /// Колонки и строка таблицы центра по `K.table` каталога: ширины и выравнивание колонок,
    /// ячейки по колонкам, у убранного — только «Действия», «Сессии» пусты.
    #[test]
    fn table_columns_and_rows_follow_the_prototype_table() {
        let wide = crate::face::columns(1166.0);
        let columns = table_columns(&wide, Check::Mixed);
        let shape: Vec<(&str, Option<f64>, bool)> = columns
            .iter()
            .map(|column| (column.key.as_str(), column.width, column.numeric))
            .collect();
        assert_eq!(
            shape,
            [
                ("check", Some(34.0), false),
                ("title", None, false),
                ("folder", None, false),
                ("workbenches", Some(78.0), true),
                ("sessions", Some(68.0), true),
                ("opened", Some(116.0), false),
                ("actions", Some(76.0), false),
            ]
        );
        assert_eq!(columns[0].head, TableHead::Check(CheckState::Mixed));
        assert_eq!(columns[6].head, TableHead::Blank);
        let row = table_row(&line("a", true), &wide);
        assert_eq!(row.cells[0], TableCell::Check(true));
        assert_eq!(
            row.cells[1],
            TableCell::Title {
                label: "A".into(),
                mark: Some("В списке".into())
            }
        );
        assert_eq!(
            row.cells[2],
            TableCell::Text {
                text: "/src/a".into(),
                mono: true
            }
        );
        assert_eq!(row.cells[4], TableCell::Blank);
        let TableCell::Actions(actions) = &row.cells[6] else {
            panic!("последняя колонка — кнопки строки");
        };
        let icons: Vec<&str> = actions.iter().map(|action| action.icon.as_str()).collect();
        assert_eq!(icons, ["minus", "more"]);
        let removed = Line {
            list: None,
            dim: true,
            ..line("b", false)
        };
        let TableCell::Actions(actions) = &table_row(&removed, &wide).cells[6] else {
            panic!("последняя колонка — кнопки строки");
        };
        assert_eq!(actions.len(), 1);
        let narrow = crate::face::columns(558.0);
        let keys: Vec<String> = table_columns(&narrow, Check::Off)
            .into_iter()
            .map(|column| column.key)
            .collect();
        assert_eq!(keys, ["check", "title", "sessions", "actions"]);
    }

    #[test]
    fn factory_names_the_catalog() {
        assert_eq!(factory().plugin(), MANIFEST.id);
    }
}
