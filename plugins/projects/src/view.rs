//! Фабрика вида каталога. Тело собрано из безопасных компонентов `shellio-appkit`: список строк
//! (таблица центра, список сбоку и внизу), список деталей и пустое состояние. Что показывать,
//! решает [`crate::face`] по зоне и ширине тела; вид только раскладывает части. Строки читаются
//! страницами `query.catalog` через читатель хоста, действия уходят хосту намерениями.
//!
//! Вид за фабрикой: плагин ещё не зарегистрирован, вид по прототипу строит видимый срез.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use shellio_appkit::{
    BarButton, ButtonKind, ContextBar, ContextBarIntent, ContextBarState, ContextItem, EmptyAction,
    EmptyCard, EmptyState, FocusLayer, Frame, InspectNode, ListIntent, ListState, Piece, Row,
    Segment, Surface, SurfaceFill, SurfaceRadius, SurfaceSpec, VirtualList,
};
use shellio_layout::Geometry;
use shellio_plugin_api::{
    CatalogPage, PageRequest, PageSection, Presentation, Projections, Refusal,
};
use shellio_plugin_view::{
    Handled, KeyAnswer, PageReader, PanelSink, PluginView, SheetEvent, ViewCtx, ViewFactory,
    ViewIntent,
};
use shellio_theme::AppTheme;

use crate::browse::{Area, Browse, Check, Empty};
use crate::bulk::Ask;
use crate::face::{
    Blank, Body, BulkButton, BulkKind, Column, Detail, Face, Head, Line, Pane, blank_card,
    section_title,
};
use crate::model::MANIFEST;
use crate::screen::{Acted, Screen};

/// Высота строки верха над списком и пустым состоянием.
pub const HEAD: f64 = 34.0;
/// Высота строки списка: шаг `list.page_down` и `list.page_up`.
pub const ROW: f64 = 28.0;

/// Id строки верха в списке и в деталях.
const HEAD_ROW: &str = "head";
/// Id строки заголовков колонок таблицы.
const COLUMNS_ROW: &str = "columns";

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

/// Число строк, видимых в теле высотой `height`.
fn page(height: f64) -> usize {
    if height <= HEAD {
        return 1;
    }
    // Высота тела — тысячи точек, не больше.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rows = ((height - HEAD) / ROW).floor() as usize;
    rows.max(1)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

/// Текст строки верха.
#[must_use]
pub fn head_text(head: &Head) -> String {
    match head {
        Head::Sections {
            current,
            counts,
            sort,
        } => {
            let sections = crate::browse::SECTIONS
                .iter()
                .map(|section| {
                    let title = section_title(*section);
                    let count = counts.map(|counts| format!(" {}", counts.of(*section)));
                    let mark = if section == current { "●" } else { "○" };
                    format!("{mark} {title}{}", count.unwrap_or_default())
                })
                .collect::<Vec<_>>()
                .join("  ");
            format!("{sections}   {sort}   Найти в папке   + Добавить")
        }
        Head::Compact { section, count } => {
            let count = count.map(|count| format!(" {count}")).unwrap_or_default();
            format!("{}{count}   +", section_title(*section))
        }
        Head::Back { title } => format!("‹ {title}"),
        Head::Bulk { selected, buttons } => {
            let buttons = buttons
                .iter()
                .map(|button| button.title().0)
                .collect::<Vec<_>>()
                .join("   ");
            format!("Выбрано: {selected}   Снять выбор   {buttons}")
        }
    }
}

/// Id сегмента раздела.
fn section_id(section: PageSection) -> &'static str {
    match section {
        PageSection::All => "section.all",
        PageSection::Listed => "section.listed",
        PageSection::Removed => "section.removed",
    }
}

fn bar_button(
    id: &str,
    title: &str,
    kind: ButtonKind,
    key: Option<&str>,
    tip: &str,
) -> ContextItem {
    ContextItem::Button(BarButton {
        id: id.to_owned(),
        title: title.to_owned(),
        icon: None,
        kind,
        keys: key.iter().map(|key| (*key).to_owned()).collect(),
        tip: tip.to_owned(),
    })
}

/// Строка действий центра (`.ctx` прототипа) и имя её ключа сверки от ключа тела: сегменты
/// разделов, сортировка, «Найти в папке» и «Добавить» — `toolbar`; при выборе «Выбрано: N»,
/// «Снять выбор» и действия раздела — `bulk`. Сбоку и внизу строки нет: верх там — строка списка.
#[must_use]
pub fn bar_state(face: &Face) -> Option<(ContextBarState, &'static str)> {
    if face.pane != Pane::Table {
        return None;
    }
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
                    bar_button(
                        "sort",
                        sort,
                        ButtonKind::Plain,
                        Some("s"),
                        "Изменить сортировку",
                    ),
                    bar_button("scan", "Найти в папке", ButtonKind::Plain, None, ""),
                    bar_button("add", "Добавить", ButtonKind::Primary, Some("a"), ""),
                ],
            };
            Some((state, "toolbar"))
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
                    bar_button(&format!("bulk.{}", index + 1), title, kind, key, "")
                })
                .collect();
            let state = ContextBarState {
                label: "Выбранные проекты".to_owned(),
                left: vec![
                    ContextItem::Text {
                        key: "count".to_owned(),
                        text: format!("Выбрано: {selected}"),
                    },
                    bar_button("clear", "Снять выбор", ButtonKind::Flat, None, ""),
                ],
                right,
            };
            Some((state, "bulk"))
        }
        Head::Compact { .. } | Head::Back { .. } => None,
    }
}

fn check_mark(check: Check) -> &'static str {
    match check {
        Check::Off => "☐",
        Check::Mixed => "⊟",
        Check::On => "☑",
    }
}

fn row_check(checked: bool) -> &'static str {
    check_mark(if checked { Check::On } else { Check::Off })
}

/// Название строки с отметкой «Убран» или «В списке».
fn titled(line: &Line) -> String {
    match line.mark {
        Some(mark) => format!("{} · {mark}", line.title),
        None => line.title.clone(),
    }
}

/// Текст строки таблицы по колонкам.
#[must_use]
pub fn table_text(line: &Line, columns: &[Column]) -> String {
    columns
        .iter()
        .filter_map(|column| match column {
            Column::Check => Some(row_check(line.checked).to_owned()),
            Column::Project => Some(titled(line)),
            Column::Folder => Some(line.folder.clone()),
            Column::Workbenches => Some(line.workbenches.to_string()),
            Column::Opened => Some(line.opened.clone()),
            Column::Sessions | Column::Actions => None,
        })
        .collect::<Vec<_>>()
        .join("  ·  ")
}

/// Текст строки списка: флажок, название и папка.
#[must_use]
pub fn list_text(line: &Line) -> String {
    if line.folder.is_empty() {
        format!("{} {}", row_check(line.checked), titled(line))
    } else {
        format!(
            "{} {}  —  {}",
            row_check(line.checked),
            titled(line),
            line.folder
        )
    }
}

/// Строки списка: верх, заголовки колонок таблицы и строки проектов.
#[must_use]
pub fn list_rows(face: &Face) -> Vec<Row> {
    let mut rows = Vec::new();
    if !matches!(face.body, Body::Detail(_)) && bar_state(face).is_none() {
        rows.push(Row::header(HEAD_ROW, &head_text(&face.head)));
    }
    match &face.body {
        Body::Table {
            columns,
            check,
            rows: lines,
        } => {
            let titles = columns
                .iter()
                .filter_map(|column| match column {
                    Column::Check => Some(check_mark(*check)),
                    Column::Sessions | Column::Actions => None,
                    other => Some(other.title()),
                })
                .collect::<Vec<_>>()
                .join("  ·  ");
            rows.push(Row::header(COLUMNS_ROW, &titles));
            rows.extend(
                lines
                    .iter()
                    .map(|line| Row::new(&line.id, &table_text(line, columns))),
            );
        }
        Body::List(lines) | Body::Split { rows: lines, .. } => {
            rows.extend(
                lines
                    .iter()
                    .map(|line| Row::new(&line.id, &list_text(line))),
            );
        }
        Body::Loading | Body::Empty(_) | Body::Detail(_) => {}
    }
    rows
}

/// Строки деталей: сбоку — «К списку» с названием, внизу — название; затем пары.
#[must_use]
pub fn detail_rows(face: &Face) -> Vec<Row> {
    let (detail, head): (&Detail, Option<&Head>) = match &face.body {
        Body::Detail(detail) => (detail, Some(&face.head)),
        Body::Split {
            detail: Some(detail),
            ..
        } => (detail, None),
        _ => return Vec::new(),
    };
    let title = head.map_or_else(|| detail.title.clone(), head_text);
    let mut rows = vec![Row::header(HEAD_ROW, &title)];
    rows.extend(
        detail
            .facts
            .iter()
            .map(|(key, value)| Row::header(&format!("fact.{key}"), &format!("{key}: {value}"))),
    );
    rows
}

/// Карточка пустого состояния.
fn empty_card(blank: &Blank) -> EmptyCard {
    EmptyCard {
        icon: blank.icon,
        title: blank.title.to_owned(),
        hint: blank.hint.to_owned(),
        actions: blank
            .actions
            .iter()
            .map(|(title, key)| EmptyAction {
                title: (*title).to_owned(),
                keys: key.iter().map(|key| (*key).to_owned()).collect(),
                unavailable: None,
            })
            .collect(),
    }
}

/// Кадры частей тела шириной `width` и высотой `height`: список, детали и пустое состояние.
/// `None` — часть скрыта.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frames {
    /// Строка действий центра.
    pub bar: Option<Frame>,
    pub list: Option<Frame>,
    pub detail: Option<Frame>,
    pub empty: Option<Frame>,
}

/// Раскладка тела: таблица и список — всё тело; детали вглубь — всё тело; внизу список и детали
/// делят ширину пополам; пустое состояние — под строкой верха. Со строкой действий (`bar`) верх
/// — она, а таблица и пустое состояние стоят под ней.
#[must_use]
pub fn frames(body: &Body, bar: bool, width: f64, height: f64) -> Frames {
    let width = width.max(0.0);
    let height = height.max(0.0);
    let whole = Frame::new(0.0, 0.0, width, height);
    let head = HEAD.min(height);
    let under = Frame::new(0.0, head, width, height - head);
    let top = Frame::new(0.0, 0.0, width, head);
    if bar {
        let (list, empty) = match body {
            Body::Loading => (None, None),
            Body::Empty(_) => (None, Some(under)),
            Body::Table { .. } | Body::List(_) | Body::Detail(_) | Body::Split { .. } => {
                (Some(under), None)
            }
        };
        return Frames {
            bar: Some(top),
            list,
            detail: None,
            empty,
        };
    }
    match body {
        Body::Loading => Frames {
            bar: None,
            list: Some(top),
            detail: None,
            empty: None,
        },
        Body::Empty(_) => Frames {
            bar: None,
            list: Some(top),
            detail: None,
            empty: Some(under),
        },
        Body::Table { .. } | Body::List(_) => Frames {
            bar: None,
            list: Some(whole),
            detail: None,
            empty: None,
        },
        Body::Detail(_) => Frames {
            bar: None,
            list: None,
            detail: Some(whole),
            empty: None,
        },
        Body::Split { detail, .. } => {
            let half = (width / 2.0).floor();
            Frames {
                bar: None,
                list: Some(Frame::new(0.0, 0.0, half, height)),
                detail: detail
                    .is_some()
                    .then(|| Frame::new(half, 0.0, width - half, height)),
                empty: None,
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
    /// Ключ сверки показанной строки действий от ключа тела.
    bar_key: Cell<&'static str>,
    list: VirtualList,
    detail: VirtualList,
    empty: EmptyState,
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
        page(self.size.get().1)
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
        let _ = self.list.set_state(ListState {
            label: MANIFEST.title.to_owned(),
            rows: Rc::from(list_rows(&face)),
            selected: cursor,
        });
        let _ = self.detail.set_state(ListState {
            label: "Детали проекта".to_owned(),
            rows: Rc::from(detail_rows(&face)),
            selected: None,
        });
        let bar = bar_state(&face);
        if let Some((state, key)) = &bar {
            self.bar.set_state(state.clone());
            self.bar_key.set(key);
        }
        let blank = match face.body {
            Body::Empty(empty) => Some(empty),
            _ => None,
        };
        self.blank.set(blank);
        if let Some(empty) = blank {
            self.empty.set_card(empty_card(&blank_card(empty)));
        }
        self.layout(frames(&face.body, bar.is_some(), width, height));
        let browse = self.screen.borrow().catalog().browse().clone();
        self.store
            .borrow_mut()
            .put(&self.workspace.borrow(), &browse);
    }

    fn layout(&self, placed: Frames) {
        if self.placed.replace(Some(placed)) == Some(placed) {
            return;
        }
        let none = Frame::new(0.0, 0.0, 0.0, 0.0);
        self.bar.set_hidden(placed.bar.is_none());
        self.root.place(&self.bar, placed.bar.unwrap_or(none));
        self.list.set_hidden(placed.list.is_none());
        self.detail.set_hidden(placed.detail.is_none());
        self.empty.set_hidden(placed.empty.is_none());
        self.root.place(&self.list, placed.list.unwrap_or(none));
        self.root.place(&self.detail, placed.detail.unwrap_or(none));
        self.root.place(&self.empty, placed.empty.unwrap_or(none));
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
            ListIntent::Select { id } | ListIntent::Activate { id }
                if id == HEAD_ROW || id == COLUMNS_ROW =>
            {
                Acted::NotApplicable
            }
            ListIntent::Select { id } => self.screen.borrow_mut().press_row(id),
            ListIntent::Activate { id } => self.screen.borrow_mut().activate_row(id),
            ListIntent::Cancel => self.screen.borrow_mut().intent(
                &ViewIntent::List(shellio_plugin_view::ListMove::Collapse),
                1,
            ),
        };
        self.run(acted);
    }

    /// Нажатие в строке действий: сегмент раздела, сортировка, «Снять выбор» и действия выбора;
    /// «Добавить» и «Найти в папке» — формы каталога этапа 9.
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
                _ => Acted::NotApplicable,
            }
        };
        self.run(acted);
    }

    /// Действие пустого состояния: «Сбросить фильтр» снимает фильтр; добавление и поиск в папке —
    /// формы каталога этапа 9.
    fn empty_action(&self, index: usize) {
        let Some(Empty::NoRows { filtered: true }) = self.blank.get() else {
            return;
        };
        if index == 0 {
            let clear = ViewIntent::Filter {
                text: String::new(),
            };
            let rows = self.rows();
            let acted = self.screen.borrow_mut().intent(&clear, rows);
            self.run(acted);
        }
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
            let on_list = || {
                let pressed = weak.clone();
                move |intent: ListIntent| {
                    let pressed = pressed.clone();
                    app.perform_in_loop(move |_| {
                        if let Some(shared) = pressed.upgrade() {
                            shared.list_intent(&intent);
                        }
                    });
                }
            };
            let list = VirtualList::new(ctx.app, ctx.theme, ListState::default(), on_list());
            let detail = VirtualList::new(ctx.app, ctx.theme, ListState::default(), on_list());
            let (list, detail) = match (list, detail) {
                (Ok(list), Ok(detail)) => (list, detail),
                // Пустое состояние списка годно всегда.
                (Err(error), _) | (_, Err(error)) => {
                    unreachable!("список «{}» не построен: {error}", MANIFEST.id)
                }
            };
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
            let pressed = weak.clone();
            let empty = EmptyState::new(
                ctx.app,
                ctx.theme,
                empty_card(&blank_card(Empty::NoProjects)),
                move |index| {
                    let pressed = pressed.clone();
                    app.perform_in_loop(move |_| {
                        if let Some(shared) = pressed.upgrade() {
                            shared.empty_action(index);
                        }
                    });
                },
            );
            Shared {
                store,
                workspace: RefCell::new(workspace),
                screen: RefCell::new(screen),
                root,
                bar,
                bar_key: Cell::new("toolbar"),
                list,
                detail,
                empty,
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
        let _ = self.shared.list.set_theme(theme);
        let _ = self.shared.detail.set_theme(theme);
        self.shared.empty.set_theme(theme);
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

    /// Строка действий центра `<панель>.bar` получает ключи от ключа тела: `<тело>.toolbar` или
    /// `<тело>.bulk`.
    fn inspect_keyed(&self, prefix: &str, ck: Option<&str>) -> Vec<InspectNode> {
        let parent = prefix.strip_suffix('.').unwrap_or(prefix);
        let body = format!("{prefix}body");
        let mut nodes = self.shared.root.inspect(&body, Some(parent));
        let Some(placed) = self.shared.placed.get() else {
            return nodes;
        };
        if placed.bar.is_some() {
            let key = ck.map(|ck| format!("{ck}.{}", self.shared.bar_key.get()));
            nodes.extend(self.shared.bar.inspect_keyed(
                &format!("{prefix}bar"),
                Some(&body),
                key.as_deref(),
            ));
        }
        if placed.list.is_some() {
            nodes.extend(
                self.shared
                    .list
                    .inspect(&format!("{prefix}list"), Some(&body)),
            );
        }
        if placed.detail.is_some() {
            nodes.extend(
                self.shared
                    .detail
                    .inspect(&format!("{prefix}detail"), Some(&body)),
            );
        }
        if placed.empty.is_some() {
            nodes.extend(
                self.shared
                    .empty
                    .inspect(&format!("{prefix}empty"), Some(&body)),
            );
        }
        nodes
    }

    fn intent(&mut self, intent: &ViewIntent) -> Handled {
        let rows = self.shared.rows();
        let acted = self.shared.screen.borrow_mut().intent(intent, rows);
        self.shared.run(acted);
        Handled::Yes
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
    use crate::face::{BulkButton, BulkKind, ListButton};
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
        assert_eq!(page(HEAD + 10.0 * ROW), 10);
        assert_eq!(page(HEAD + 10.5 * ROW), 10);
        assert_eq!(page(HEAD), 1);
        assert_eq!(page(0.0), 1);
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

    #[test]
    fn table_rows_follow_the_columns_of_the_width() {
        let narrow = crate::face::columns(700.0);
        assert_eq!(table_text(&line("a", false), &narrow), "☐  ·  A · В списке");
        let wide = crate::face::columns(720.0);
        assert_eq!(
            table_text(&line("a", true), &wide),
            "☑  ·  A · В списке  ·  /src/a  ·  2  ·  только что"
        );
        let face = Face {
            pane: Pane::Table,
            head: Head::Sections {
                current: PageSection::All,
                counts: None,
                sort: "По имени",
            },
            body: Body::Table {
                columns: wide,
                check: Check::Mixed,
                rows: vec![line("a", true), line("b", false)],
            },
        };
        let rows = list_rows(&face);
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        // Верх центра — строка действий, не строка списка.
        assert_eq!(ids, [COLUMNS_ROW, "a", "b"]);
        assert!(!rows[0].selectable() && rows[1].selectable());
        assert_eq!(
            rows[0].text,
            "⊟  ·  Проект  ·  Папка  ·  Области  ·  Открыт"
        );
        assert!(head_text(&face.head).starts_with("● Все  ○ В списке  ○ Убранные   По имени"));
        assert!(detail_rows(&face).is_empty());
    }

    #[test]
    fn head_text_names_every_kind_of_head() {
        assert_eq!(
            head_text(&Head::Compact {
                section: PageSection::Listed,
                count: Some(4)
            }),
            "В списке 4   +"
        );
        assert_eq!(head_text(&Head::Back { title: "A".into() }), "‹ A");
        assert_eq!(
            head_text(&Head::Bulk {
                selected: 2,
                buttons: vec![
                    BulkButton::Sheet(BulkKind::Restore),
                    BulkButton::Sheet(BulkKind::Forget)
                ],
            }),
            "Выбрано: 2   Снять выбор   Вернуть   Забыть"
        );
    }

    fn detail() -> Detail {
        Detail {
            id: "a".into(),
            title: "A".into(),
            facts: vec![("Статус", "В списке слева".into())],
        }
    }

    #[test]
    fn details_go_deep_at_the_side_and_beside_the_list_at_the_bottom() {
        let side = Face {
            pane: Pane::Side,
            head: Head::Back { title: "A".into() },
            body: Body::Detail(detail()),
        };
        assert!(list_rows(&side).is_empty());
        let texts: Vec<String> = detail_rows(&side).into_iter().map(|row| row.text).collect();
        assert_eq!(texts, ["‹ A", "Статус: В списке слева"]);
        let side_frames = frames(&side.body, false, 300.0, 400.0);
        assert_eq!(side_frames.list, None);
        assert_eq!(side_frames.detail, Some(Frame::new(0.0, 0.0, 300.0, 400.0)));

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
        assert_eq!(list_rows(&bar).len(), 2);
        assert_eq!(detail_rows(&bar)[0].text, "A");
        let bar_frames = frames(&bar.body, false, 901.0, 200.0);
        assert_eq!(bar_frames.list, Some(Frame::new(0.0, 0.0, 450.0, 200.0)));
        assert_eq!(
            bar_frames.detail,
            Some(Frame::new(450.0, 0.0, 451.0, 200.0))
        );
        let no_detail = frames(
            &Body::Split {
                rows: Vec::new(),
                detail: None,
            },
            false,
            900.0,
            200.0,
        );
        assert_eq!(no_detail.detail, None);
    }

    #[test]
    fn empty_state_stands_under_the_head_and_loading_shows_only_the_head() {
        let empty = frames(&Body::Empty(Empty::NoProjects), false, 500.0, 300.0);
        assert_eq!(empty.list, Some(Frame::new(0.0, 0.0, 500.0, HEAD)));
        assert_eq!(
            empty.empty,
            Some(Frame::new(0.0, HEAD, 500.0, 300.0 - HEAD))
        );
        let loading = frames(&Body::Loading, false, 500.0, 300.0);
        assert_eq!(loading.empty, None);
        assert_eq!(loading.list, Some(Frame::new(0.0, 0.0, 500.0, HEAD)));
        let card = empty_card(&blank_card(Empty::NoProjects));
        assert_eq!(card.actions[0].keys, ["a"]);
        assert!(
            card.actions
                .iter()
                .all(|action| action.unavailable.is_none())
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
            let placed = frames(&face.body, bar_state(&face).is_some(), width, height);
            match zone {
                Zone::Left | Zone::Right => {
                    assert!(matches!(face.body, Body::List(_)), "{zone:?}");
                    assert_eq!(placed.detail, None);
                }
                Zone::Center => {
                    assert!(
                        matches!(&face.body, Body::Table { columns, .. } if columns.len() == 7)
                    );
                    assert_eq!(placed.bar, Some(Frame::new(0.0, 0.0, width, HEAD)));
                    assert_eq!(
                        placed.list,
                        Some(Frame::new(0.0, HEAD, width, height - HEAD))
                    );
                }
                Zone::Bottom => {
                    assert!(matches!(face.body, Body::Split { .. }));
                    assert!(placed.list.is_some() && placed.detail.is_some());
                }
            }
        }
    }

    fn button_ids(items: &[ContextItem]) -> Vec<(String, String, Vec<String>)> {
        items
            .iter()
            .filter_map(|item| match item {
                ContextItem::Button(button) => {
                    Some((button.id.clone(), button.title.clone(), button.keys.clone()))
                }
                ContextItem::Segments { .. } | ContextItem::Text { .. } => None,
            })
            .collect()
    }

    /// Строка действий центра по прототипу: сегменты разделов со счётчиками и три кнопки верха;
    /// при выборе — «Выбрано: N», «Снять выбор» первой и действия раздела. Сбоку и внизу её нет.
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
        let Some((state, key)) = bar_state(&face) else {
            panic!("у центра есть строка действий");
        };
        assert_eq!(key, "toolbar");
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
        let Some((state, key)) = bar_state(&bulk) else {
            panic!("у выбора есть строка действий");
        };
        assert_eq!(key, "bulk");
        assert_eq!(
            state.left[0],
            ContextItem::Text {
                key: "count".into(),
                text: "Выбрано: 2".into()
            }
        );
        assert_eq!(button_ids(&state.left)[0].1, "Снять выбор");
        let titles: Vec<String> = button_ids(&state.right).into_iter().map(|b| b.1).collect();
        assert_eq!(titles, ["Вернуть", "Забыть"]);

        let side = Face {
            pane: Pane::Side,
            ..bulk
        };
        assert!(bar_state(&side).is_none());
        let frames = frames(&Body::Empty(Empty::NoProjects), true, 500.0, 300.0);
        assert_eq!(frames.bar, Some(Frame::new(0.0, 0.0, 500.0, HEAD)));
        assert_eq!(frames.list, None);
        assert_eq!(
            frames.empty,
            Some(Frame::new(0.0, HEAD, 500.0, 300.0 - HEAD))
        );
    }

    #[test]
    fn factory_names_the_catalog() {
        assert_eq!(factory().plugin(), MANIFEST.id);
    }
}
