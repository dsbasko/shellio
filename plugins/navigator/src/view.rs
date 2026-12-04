//! Фабрика вида. Тело панели — дерево навигатора ([`tree_factory`]), собранное над [`Screen`]. В
//! центре тело — обзор открытого проекта ([`ProjectOverview`]), в нижней зоне — строка крошек с
//! кнопками областей ([`CrumbBar`]); деревья там получают пустые кадры и пустые состояния.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use serde_json::Value;
use shellio_appkit::{
    CrumbBar, CrumbBarIntent, FilterGround, FocusLayer, Frame, InspectNode, OverviewIntent, Piece,
    ProjectOverview, Surface, SurfaceFill, SurfaceRadius, SurfaceSpec, TreeKeys, TreeList,
    TreeListIntent, TreeListState, TreeLook, TreeNode, TreeRowInput, TreeStyle, tree_row_height,
};
use shellio_layout::{Geometry, Zone};
use shellio_plugin_api::{CatalogPage, PageRequest, Presentation, Projections, Refusal};
use shellio_plugin_view::{
    Handled, KeyAnswer, PageReader, PanelSink, PluginView, ViewCtx, ViewFactory, ViewIntent,
};
use shellio_theme::AppTheme;

use crate::ask::{Ask, rename_refused, row_action};
use crate::face::{FILTER_GAP, bottom_height};
use crate::fetch::{Answer, Reader, TallyReader};
use crate::lists::Lists;
use crate::model::MANIFEST;
use crate::screen::{Acted, Screen};
use crate::zones::{ACTION_RESTORE, Pane};

/// Фабрика тела панели на главном потоке.
#[must_use]
pub fn factory() -> Box<dyn ViewFactory> {
    tree_factory()
}

/// Фабрика тела с деревом навигатора. Состояния списков по воркспейсам одни на фабрику и
/// переживают тело панели.
#[must_use]
pub fn tree_factory() -> Box<dyn ViewFactory> {
    Box::new(TreeFactory {
        lists: Rc::default(),
    })
}

struct TreeFactory {
    lists: Rc<RefCell<Lists>>,
}

impl ViewFactory for TreeFactory {
    fn plugin(&self) -> &'static str {
        MANIFEST.id
    }

    fn build(&self, ctx: ViewCtx<'_>, _state: &Value) -> Box<dyn PluginView> {
        Box::new(TreeView::new(&ctx, Rc::clone(&self.lists)))
    }
}

/// Число строк проекта, видимых в теле высотой `height`: шаг `list.page_down` и `list.page_up`.
fn page(height: f64, row: f64) -> usize {
    if row <= 0.0 || height <= 0.0 {
        return 1;
    }
    // Высота тела — тысячи точек, не больше.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rows = (height / row).floor() as usize;
    rows.max(1)
}

/// Высота содержимого дерева, которое продолжает список: сумма высот показанных строк стиля
/// `Nav`. Высоту текста без выбора даёт измерение вида, здесь такая строка считается без текста:
/// в нижней части колонки таких строк нет.
fn content_height(state: &TreeListState) -> f64 {
    fn rows(nodes: &[TreeNode], state: &TreeListState) -> f64 {
        let input = TreeRowInput {
            style: TreeStyle::Nav,
            ..TreeRowInput::default()
        };
        nodes
            .iter()
            .map(|node| {
                let own = tree_row_height(&node.look, &input, &[]);
                if state.expanded.contains(&node.id) {
                    own + rows(&node.children, state)
                } else {
                    own
                }
            })
            .sum()
    }
    rows(&state.roots, state)
}

/// Высоты верхней и нижней частей тела высотой `body`. `bottom` — высота содержимого нижней
/// части, `None` — нижней части нет: она занимает не больше своей доли, остаток — верхней.
fn parts(body: f64, bottom: Option<f64>) -> (f64, f64) {
    let body = body.max(0.0);
    let bottom = bottom.map_or(0.0, |content| bottom_height(body, content));
    (body - bottom, bottom)
}

/// Высоты верхней и нижней частей тела высотой `body` в плитке (`.nav-col` вне колонки, без
/// `.side`): обе части — `.scroll` с `flex: 1 1 0` и делят тело поровну. Без нижней части верхняя
/// занимает всё тело.
fn plate_parts(body: f64, bottom: bool) -> (f64, f64) {
    let body = body.max(0.0);
    if bottom {
        (body / 2.0, body / 2.0)
    } else {
        (body, 0.0)
    }
}

/// Место под строку фильтра хоста и высота строк верхней части высотой `top`. Открытая строка
/// лежит над началом верхней части: строки начинаются ниже неё (`.nav-gap`). Часть ниже места
/// отдаёт под него всю высоту.
fn gapped(top: f64, typing: bool) -> (f64, f64) {
    let gap = if typing { FILTER_GAP.min(top) } else { 0.0 };
    (gap, top - gap)
}

/// Основание тела в зоне: левая зона — колонка навигатора, остальные — плитка панели
/// (`.panel.flat` колонки и `--surface` плитки, равный цвету панели).
fn ground(zone: Zone) -> FilterGround {
    match zone {
        Zone::Left => FilterGround::Column,
        Zone::Right | Zone::Center | Zone::Bottom => FilterGround::Plate,
    }
}

/// Подложка тела в зоне: колонка навигатора плоская и красится фоном окна (`.panel.flat` без
/// заливки над `--chrome`), плитка остальных зон — цветом панели.
fn root_spec(zone: Zone) -> SurfaceSpec {
    SurfaceSpec {
        fill: match ground(zone) {
            FilterGround::Column => SurfaceFill::Chrome,
            FilterGround::Plate => SurfaceFill::Panel,
        },
        line: false,
        radius: SurfaceRadius::None,
        layer: FocusLayer::Plain,
    }
}

/// Показан ли курсор клавиатуры: панель с фокусом, последний ввод окна — клавиатура, и ввод не
/// держит строка фильтра (`focused && St.kbNav` и `.tree.kb` прототипа).
fn cursor_shown(focused: bool, keyboard: bool, typing: bool) -> bool {
    focused && keyboard && !typing
}

/// Поставленные кадры тела: ширина, место под строку фильтра, высоты частей и показаны ли строка
/// крошек и обзор.
type Placed = (f64, f64, f64, f64, bool, bool);

/// Нажатие и ввод поля имени обзора как намерения дерева: те же пути экрана. `head` — id строки
/// названия: нажатие «Вернуть» и поле имени относятся к ней.
fn tree_intent(intent: OverviewIntent, head: &str) -> TreeListIntent {
    let id = head.to_owned();
    match intent {
        OverviewIntent::Press { id: pressed } if pressed == ACTION_RESTORE => {
            TreeListIntent::Action {
                id,
                action: ACTION_RESTORE.to_owned(),
            }
        }
        OverviewIntent::Press { id } => TreeListIntent::Activate { id },
        OverviewIntent::Commit { text } => TreeListIntent::Commit { id, text },
        OverviewIntent::Cancel => TreeListIntent::Cancel { id },
        OverviewIntent::Leave { text } => TreeListIntent::Leave { id, text },
    }
}

/// Часть тела, которую делят вид и обработчик нажатий дерева.
struct Shared {
    lists: Rc<RefCell<Lists>>,
    screen: RefCell<Screen>,
    root: Surface,
    /// Верхняя часть: проекты и их области.
    tree: TreeList,
    /// Нижняя часть: «Сессии». В колонке прижата к низу тела, в плитке — нижняя половина тела.
    bottom: TreeList,
    /// Строка крошек нижней зоны: на её месте деревья получают пустые кадры.
    bar: CrumbBar,
    /// Обзор открытого проекта в центре: на его месте деревья получают пустые кадры.
    overview: ProjectOverview,
    /// Ширина и высота тела.
    size: Cell<(f64, f64)>,
    /// Поставленные кадры: ширина, место под строку фильтра, высоты частей и показана ли строка
    /// крошек.
    placed: Cell<Option<Placed>>,
    sink: PanelSink,
    pages: PageReader,
    /// Чтение выдачи фильтра страницами каталога.
    reader: RefCell<Reader>,
    /// Чтение числа убранных проектов для ссылки пустого воркспейса.
    tally: RefCell<TallyReader>,
    /// Эта же часть для исходов чтений.
    me: Weak<Shared>,
}

impl Shared {
    /// Деревья получают строки экрана. Отказа нет: состояния собирает `outline`, его годность
    /// закреплена тестами переходника.
    fn show(&self) {
        let (top, bottom, bar, overview) = {
            let screen = self.screen.borrow();
            (
                screen.tree().clone(),
                screen.bottom().clone(),
                screen.bar(),
                screen.overview(),
            )
        };
        let _ = self.tree.set_state(top);
        let _ = self.bottom.set_state(bottom);
        self.bar.set_hidden(bar.is_none());
        if let Some(bar) = bar {
            self.bar.set_state(bar);
        }
        self.overview.set_hidden(overview.is_none());
        if let Some(overview) = overview {
            self.overview.set_state(overview);
        }
        self.layout();
        self.fetch();
    }

    /// Экран ждёт выдачу фильтра: её страницы читаются у каталога. Пока она не пришла, показаны
    /// последние годные строки. Число убранных для ссылки пустого воркспейса читается так же.
    fn fetch(&self) {
        let wanted = self.screen.borrow().wanted(&mut self.lists.borrow_mut());
        let started = self.reader.borrow_mut().want(wanted);
        if let Some((generation, first)) = started {
            for request in first {
                self.read(generation, request);
            }
        }
        let wanted = self.screen.borrow().tally_wanted();
        let started = self.tally.borrow_mut().want(wanted);
        if let Some((generation, request)) = started {
            let me = self.me.clone();
            self.pages.read(
                request,
                Box::new(move |outcome| {
                    if let Some(shared) = me.upgrade() {
                        shared.tallied(generation, outcome);
                    }
                }),
            );
        }
    }

    /// Исход чтения числа убранных. Отказ бросает чтение: ссылка остаётся прежней, следующая
    /// сверка экрана читает заново.
    fn tallied(&self, generation: u64, outcome: Result<CatalogPage, Refusal>) {
        let tally = self
            .tally
            .borrow_mut()
            .answer(generation, outcome.as_ref().ok());
        if let Some(tally) = tally {
            self.screen
                .borrow_mut()
                .set_tally(&mut self.lists.borrow_mut(), tally);
            self.show();
        }
    }

    fn read(&self, generation: u64, request: PageRequest) {
        let me = self.me.clone();
        self.pages.read(
            request,
            Box::new(move |outcome| {
                if let Some(shared) = me.upgrade() {
                    shared.answer(generation, outcome);
                }
            }),
        );
    }

    /// Исход чтения страницы. Отказ бросает чтение: строки остаются прежними, следующая сверка
    /// экрана читает заново.
    fn answer(&self, generation: u64, outcome: Result<CatalogPage, Refusal>) {
        let answer = self
            .reader
            .borrow_mut()
            .answer(generation, outcome.as_ref().ok());
        match answer {
            Answer::Idle => {}
            Answer::Read(request) => self.read(generation, request),
            Answer::Hits(hits) => {
                self.screen
                    .borrow_mut()
                    .set_hits(&mut self.lists.borrow_mut(), hits);
                self.show();
            }
        }
    }

    /// Место под строку фильтра хоста и высоты строк верхней части и нижней части тела по
    /// показанным строкам: в колонке — по [`parts`], в плитке — по [`plate_parts`].
    fn parts(&self) -> (f64, f64, f64) {
        let screen = self.screen.borrow();
        let bottom = screen.bottom();
        let content = (!bottom.roots.is_empty()).then(|| content_height(bottom));
        let body = self.size.get().1;
        let (top, bottom) = match self.tree.ground() {
            FilterGround::Column => parts(body, content),
            FilterGround::Plate => plate_parts(body, content.is_some()),
        };
        let (gap, top) = gapped(top, screen.typing());
        (gap, top, bottom)
    }

    /// Верхняя часть занимает тело до нижней, нижняя стоит у нижнего края; под открытой строкой
    /// фильтра хоста верхняя часть начинается ниже неё. Без нижней части её дерево получает
    /// пустой кадр. Деревья ставятся заново только с новыми кадрами: постановка переставляет вид
    /// в иерархии, а смена строк кадры обычно не меняет.
    fn layout(&self) {
        let (width, height) = self.size.get();
        let (gap, top, bottom) = self.parts();
        let strip = !self.bar.is_hidden();
        let center = !self.overview.is_hidden();
        let placed = (width, gap, top, bottom, strip, center);
        if self.placed.replace(Some(placed)) == Some(placed) {
            return;
        }
        let none = Frame::new(0.0, 0.0, 0.0, 0.0);
        let whole = Frame::new(0.0, 0.0, width, height);
        if strip || center {
            self.root.place(&self.tree, none);
            self.root.place(&self.bottom, none);
            self.root.place(&self.bar, if strip { whole } else { none });
            self.root
                .place(&self.overview, if center { whole } else { none });
        } else {
            self.root.place(&self.bar, none);
            self.root.place(&self.overview, none);
            self.root
                .place(&self.tree, Frame::new(0.0, gap, width, top));
            self.root
                .place(&self.bottom, Frame::new(0.0, gap + top, width, bottom));
        }
    }

    /// Намерение уходит хосту. Исход экран узнаёт из новых проекций, отказ ядра на имя проекта —
    /// уведомлением.
    fn send(&self, ask: Option<Ask>) {
        self.show();
        let Some(ask) = ask else {
            return;
        };
        let sink = self.sink.clone();
        let asked = ask.clone();
        let done = move |outcome: Result<shellio_plugin_view::Answer, Refusal>| {
            if let Err(refusal) = outcome
                && let Some(note) = rename_refused(&asked, &refusal)
            {
                sink.send(note.request(), Box::new(|_| {}));
            }
        };
        self.sink.send(ask.request(), Box::new(done));
    }

    fn press(&self, intent: &TreeListIntent) {
        let ask = self
            .screen
            .borrow_mut()
            .press(&mut self.lists.borrow_mut(), intent);
        self.send(ask);
    }

    fn press_overview(&self, intent: OverviewIntent) {
        let Some(head) = self.screen.borrow().overview().map(|state| state.head) else {
            return;
        };
        self.press(&tree_intent(intent, &head));
    }

    fn press_bar(&self, intent: &CrumbBarIntent) {
        let CrumbBarIntent::Press { id } = intent;
        let ask = self
            .screen
            .borrow_mut()
            .bar_press(&mut self.lists.borrow_mut(), id);
        self.send(ask);
    }
}

struct TreeView {
    shared: Rc<Shared>,
    /// Панель с фокусом, последний ввод окна и открытая строка фильтра: курсор показан у панели
    /// с фокусом после клавиши, пока ввод не держит строка фильтра.
    focused: bool,
    keyboard: bool,
    typing: bool,
}

impl TreeView {
    fn new(ctx: &ViewCtx<'_>, lists: Rc<RefCell<Lists>>) -> TreeView {
        let root = Surface::new(ctx.app, ctx.theme, root_spec(Zone::Center));
        let screen = Screen::new(&mut lists.borrow_mut(), ctx.projections.clone());
        let app = *ctx.app;
        let shared = Rc::new_cyclic(|weak: &Weak<Shared>| {
            // Дерево зовёт обработчик изнутри AppKit и менять себя синхронно не даёт: нажатие
            // исполняется следующим блоком цикла главного потока.
            let on_intent = || {
                let pressed = weak.clone();
                move |intent: TreeListIntent| {
                    let pressed = pressed.clone();
                    app.perform_in_loop(move |_| {
                        if let Some(shared) = pressed.upgrade() {
                            shared.press(&intent);
                        }
                    });
                }
            };
            let tree = TreeList::with_style(
                ctx.app,
                ctx.theme,
                TreeStyle::Nav,
                screen.tree().clone(),
                on_intent(),
            );
            let bottom = TreeList::continued(
                ctx.app,
                ctx.theme,
                TreeStyle::Nav,
                screen.bottom().clone(),
                on_intent(),
            );
            let pressed = weak.clone();
            let bar = CrumbBar::new(
                ctx.app,
                ctx.theme,
                screen.bar().unwrap_or_default(),
                move |intent: CrumbBarIntent| {
                    let pressed = pressed.clone();
                    app.perform_in_loop(move |_| {
                        if let Some(shared) = pressed.upgrade() {
                            shared.press_bar(&intent);
                        }
                    });
                },
            );
            bar.set_hidden(true);
            let pressed = weak.clone();
            let overview = ProjectOverview::new(
                ctx.app,
                ctx.theme,
                screen.overview().unwrap_or_default(),
                move |intent: OverviewIntent| {
                    let pressed = pressed.clone();
                    app.perform_in_loop(move |_| {
                        if let Some(shared) = pressed.upgrade() {
                            shared.press_overview(intent);
                        }
                    });
                },
            );
            overview.set_hidden(true);
            let (tree, bottom) = match (tree, bottom) {
                (Ok(tree), Ok(bottom)) => (tree, bottom),
                // Состояния собирает `outline`: его годность закреплена тестами переходника.
                (Err(error), _) | (_, Err(error)) => {
                    unreachable!("дерево «{}» не построено: {error}", MANIFEST.id)
                }
            };
            Shared {
                lists,
                screen: RefCell::new(screen),
                root,
                tree,
                bottom,
                bar,
                overview,
                size: Cell::new((0.0, 0.0)),
                placed: Cell::new(None),
                sink: ctx.sink.clone(),
                pages: ctx.pages.clone(),
                reader: RefCell::default(),
                tally: RefCell::default(),
                me: weak.clone(),
            }
        });
        shared.layout();
        TreeView {
            shared,
            focused: false,
            keyboard: false,
            typing: false,
        }
    }

    /// Курсор клавиатуры обоих деревьев: при вводе в строку фильтра его нет, как у `.tree.kb`
    /// прототипа.
    fn show_cursor(&self) {
        let keyboard = cursor_shown(self.focused, self.keyboard, self.typing);
        self.shared.tree.set_keyboard(keyboard);
        self.shared.bottom.set_keyboard(keyboard);
        self.shared.bar.set_keyboard(keyboard);
        self.shared.overview.set_keyboard(keyboard);
    }

    /// Шаг страницы считается по верхней части: курсор ходит по её строкам.
    fn page(&self) -> usize {
        let input = TreeRowInput {
            style: TreeStyle::Nav,
            ..TreeRowInput::default()
        };
        page(
            self.shared.parts().1,
            tree_row_height(&TreeLook::default(), &input, &[]),
        )
    }
}

impl PluginView for TreeView {
    fn body(&self) -> Piece<'_> {
        Piece::from(&self.shared.root)
    }

    /// Зона выбирает вид тела: дерево, обзор проекта или крошки. Перенос панели тело не
    /// пересобирает, поэтому вид меняется здесь.
    fn adapt(&mut self, geometry: &Geometry, presentation: &Presentation) {
        self.shared.size.set((geometry.width, geometry.height));
        let ground = ground(geometry.zone);
        self.shared.root.set_spec(root_spec(geometry.zone));
        self.shared.tree.set_ground(ground);
        self.shared.bottom.set_ground(ground);
        self.shared.screen.borrow_mut().set_pane(
            &mut self.shared.lists.borrow_mut(),
            Pane::of(presentation.variant),
        );
        self.shared.show();
    }

    fn update(&mut self, _state: &Value) {}

    fn project(&mut self, projections: &Projections) {
        self.shared
            .screen
            .borrow_mut()
            .project(&mut self.shared.lists.borrow_mut(), projections.clone());
        self.shared.show();
    }

    fn set_theme(&mut self, theme: &AppTheme) {
        self.shared.root.set_theme(theme);
        let _ = self.shared.tree.set_theme(theme);
        let _ = self.shared.bottom.set_theme(theme);
        self.shared.bar.set_theme(theme);
        self.shared.overview.set_theme(theme);
    }

    fn set_active(&mut self, active: bool) {
        if active {
            // Состояние списка воркспейса могло изменить тело другой области.
            self.shared
                .screen
                .borrow_mut()
                .refresh(&mut self.shared.lists.borrow_mut());
            self.shared.show();
        }
    }

    fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
        self.show_cursor();
    }

    fn set_keyboard(&mut self, keyboard: bool) {
        self.keyboard = keyboard;
        self.show_cursor();
    }

    /// Клавиши строк ведёт хост намерениями `list.*`: дерево first responder не получает, иначе
    /// его собственные стрелки пошли бы мимо состояния списка.
    fn focus_preferred(&self) {}

    fn inspect(&self, prefix: &str) -> Vec<InspectNode> {
        self.inspect_keyed(prefix, None)
    }

    /// Один счёт ключей идёт через оба дерева: «Сессии» продолжают номера строк и разделов
    /// верхней части. В нижней зоне тело — строка крошек `<панель>.strip`, в центре — обзор
    /// `<панель>.overview`; их части получают ключи от ключа тела.
    fn inspect_keyed(&self, prefix: &str, ck: Option<&str>) -> Vec<InspectNode> {
        let parent = prefix.strip_suffix('.').unwrap_or(prefix);
        let body = format!("{prefix}body");
        if !self.shared.bar.is_hidden() {
            let mut nodes = self.shared.root.inspect(&body, Some(parent));
            nodes.extend(
                self.shared
                    .bar
                    .inspect_keyed(&format!("{prefix}strip"), Some(&body), ck),
            );
            return nodes;
        }
        if !self.shared.overview.is_hidden() {
            let mut nodes = self.shared.root.inspect(&body, Some(parent));
            nodes.extend(self.shared.overview.inspect_keyed(
                &format!("{prefix}overview"),
                Some(&body),
                ck,
            ));
            return nodes;
        }
        let mut keys = ck.map(TreeKeys::new);
        let mut rows = |tree: &TreeList, id: String| match keys.as_mut() {
            Some(keys) => tree.inspect_keyed(&id, Some(&body), keys),
            None => tree.inspect(&id, Some(&body)),
        };
        let mut nodes = self.shared.root.inspect(&body, Some(parent));
        nodes.extend(rows(&self.shared.tree, format!("{prefix}tree")));
        if !self.shared.screen.borrow().bottom().roots.is_empty() {
            nodes.extend(rows(&self.shared.bottom, format!("{prefix}sessions")));
        }
        nodes
    }

    fn intent(&mut self, intent: &ViewIntent) -> Handled {
        if matches!(intent, ViewIntent::Filter { .. }) && !self.filterable() {
            return Handled::No;
        }
        let page = self.page();
        let ask = self.shared.screen.borrow_mut().intent(
            &mut self.shared.lists.borrow_mut(),
            intent,
            page,
        );
        self.shared.send(ask);
        match intent {
            ViewIntent::List(_) | ViewIntent::Filter { .. } => Handled::Yes,
        }
    }

    /// Открытая строка фильтра хоста показывает запрос сама: плашки запроса нет, строки верхней
    /// части начинаются ниже строки.
    fn set_filter_open(&mut self, open: bool) {
        self.shared
            .screen
            .borrow_mut()
            .set_typing(&mut self.shared.lists.borrow_mut(), open);
        self.typing = open;
        self.show_cursor();
        self.shared.show();
    }

    /// Фильтр действует на дерево: обзору и крошкам фильтровать нечего.
    fn filterable(&self) -> bool {
        self.shared.screen.borrow().filterable()
    }

    /// Фильтр списка воркспейса снимает плашка запроса и меняет тело другой области: строка
    /// фильтра хоста открывается с его текстом.
    fn filter_text(&self) -> Option<String> {
        let screen = self.shared.screen.borrow();
        Some(screen.query(&mut self.shared.lists.borrow_mut()))
    }

    /// Действие строки под курсором: намерение уходит хосту ответом, а не через `PanelSink`, —
    /// квитанцию клавиши хост пишет под именем действия.
    fn key(&self, action: &str) -> Option<KeyAnswer> {
        let action = row_action(action)?;
        let acted = self
            .shared
            .screen
            .borrow_mut()
            .act(&mut self.shared.lists.borrow_mut(), action);
        self.shared.show();
        Some(match acted {
            Some(Acted::Ask(ask)) => KeyAnswer::Request(ask.request()),
            Some(Acted::Field) => KeyAnswer::Local,
            None => KeyAnswer::NotApplicable,
        })
    }

    fn close_view(&mut self) {}
}

#[cfg(test)]
mod tests {
    use shellio_appkit::TreeRowKind;

    use super::*;

    #[test]
    fn page_counts_whole_rows_and_is_never_empty() {
        assert_eq!(page(260.0, 26.0), 10);
        assert_eq!(page(270.0, 26.0), 10);
        assert_eq!(page(20.0, 26.0), 1);
        assert_eq!(page(0.0, 26.0), 1);
        assert_eq!(page(260.0, 0.0), 1);
    }

    #[test]
    fn name_field_takes_the_column_fill_on_the_left_and_the_plate_fill_elsewhere() {
        assert_eq!(ground(Zone::Left), FilterGround::Column);
        for zone in [Zone::Right, Zone::Center, Zone::Bottom] {
            assert_eq!(ground(zone), FilterGround::Plate, "{zone:?}");
        }
    }

    #[test]
    fn body_takes_the_window_fill_in_the_column_and_the_panel_fill_elsewhere() {
        assert_eq!(root_spec(Zone::Left).fill, SurfaceFill::Chrome);
        for zone in [Zone::Right, Zone::Center, Zone::Bottom] {
            assert_eq!(root_spec(zone).fill, SurfaceFill::Panel, "{zone:?}");
        }
        for zone in [Zone::Left, Zone::Right, Zone::Center, Zone::Bottom] {
            let spec = root_spec(zone);
            assert_eq!(
                (spec.line, spec.radius, spec.layer),
                (false, SurfaceRadius::None, FocusLayer::Plain),
                "{zone:?}"
            );
        }
    }

    #[test]
    fn cursor_is_shown_only_in_the_focused_panel_after_a_key_without_typing() {
        assert!(cursor_shown(true, true, false));
        assert!(
            !cursor_shown(true, false, false),
            "после щелчка мыши курсора нет"
        );
        assert!(
            !cursor_shown(true, true, true),
            "при вводе в строку фильтра курсора нет"
        );
        assert!(!cursor_shown(false, true, false));
        assert!(!cursor_shown(false, false, false));
    }

    fn section(id: &str) -> TreeNode {
        TreeNode::leaf(id, id).with_look(TreeLook {
            kind: TreeRowKind::Section,
            ..TreeLook::default()
        })
    }

    fn item(id: &str, children: Vec<TreeNode>) -> TreeNode {
        TreeNode {
            children,
            ..TreeNode::leaf(id, id).with_look(TreeLook {
                kind: TreeRowKind::Item,
                ..TreeLook::default()
            })
        }
    }

    fn state(roots: Vec<TreeNode>, expanded: &[&str]) -> TreeListState {
        TreeListState {
            label: "Сессии".to_owned(),
            roots: Rc::from(roots),
            expanded: expanded.iter().map(|id| (*id).to_owned()).collect(),
            selected: None,
        }
    }

    #[test]
    fn continued_tree_keeps_the_margin_of_its_first_section() {
        // Заголовок «Сессии» первой строкой нижней части: 14 + 22 + 2, а не 26 первой строки
        // списка.
        assert_eq!(content_height(&state(vec![section("s")], &[])), 38.0);
        // Строки и дети раскрытого узла складываются, дети свёрнутого — нет.
        let rows = || vec![section("s"), item("a", vec![item("a1", Vec::new())])];
        assert_eq!(content_height(&state(rows(), &[])), 38.0 + 26.0);
        assert_eq!(content_height(&state(rows(), &["a"])), 38.0 + 52.0);
        assert_eq!(content_height(&state(Vec::new(), &[])), 0.0);
    }

    #[test]
    fn bottom_part_takes_its_content_up_to_its_share_and_the_top_takes_the_rest() {
        assert_eq!(parts(640.0, Some(38.0)), (602.0, 38.0));
        // Содержимое выше доли: нижняя часть — 40 % тела и прокручивается сама.
        assert_eq!(parts(640.0, Some(400.0)), (384.0, 256.0));
        // Нижней части нет: верхняя занимает всё тело.
        assert_eq!(parts(640.0, None), (640.0, 0.0));
        assert_eq!(parts(0.0, Some(38.0)), (0.0, 0.0));
        assert_eq!(parts(-1.0, Some(38.0)), (0.0, 0.0));
    }

    #[test]
    fn plate_parts_split_the_body_in_halves() {
        // Плитка правой зоны 606: «Сессии» с середины тела, как в паспорте `navigator-right`.
        assert_eq!(plate_parts(606.0, true), (303.0, 303.0));
        assert_eq!(plate_parts(606.0, false), (606.0, 0.0));
        assert_eq!(plate_parts(-1.0, true), (0.0, 0.0));
    }

    #[test]
    fn open_filter_row_takes_its_place_from_the_top_part() {
        assert_eq!(gapped(602.0, false), (0.0, 602.0));
        assert_eq!(gapped(602.0, true), (FILTER_GAP, 602.0 - FILTER_GAP));
        // Нижняя часть места не отдаёт: её доля считается от всего тела.
        let (top, bottom) = parts(640.0, Some(400.0));
        assert_eq!((gapped(top, true), bottom), ((32.0, 352.0), 256.0));
        // Верхняя часть ниже места отдаёт под него всю высоту.
        assert_eq!(gapped(20.0, true), (20.0, 0.0));
        assert_eq!(gapped(0.0, true), (0.0, 0.0));
    }

    #[test]
    fn overview_presses_and_name_field_go_the_ways_of_the_tree() {
        let press = |id: &str| OverviewIntent::Press { id: id.to_owned() };
        assert_eq!(
            tree_intent(press("w:a1"), "p:a"),
            TreeListIntent::Activate { id: "w:a1".into() }
        );
        assert_eq!(
            tree_intent(press(ACTION_RESTORE), "p:a"),
            TreeListIntent::Action {
                id: "p:a".into(),
                action: ACTION_RESTORE.into()
            }
        );
        assert_eq!(
            tree_intent(OverviewIntent::Commit { text: "x".into() }, "p:a"),
            TreeListIntent::Commit {
                id: "p:a".into(),
                text: "x".into()
            }
        );
        assert_eq!(
            tree_intent(OverviewIntent::Cancel, "p:a"),
            TreeListIntent::Cancel { id: "p:a".into() }
        );
        assert_eq!(
            tree_intent(OverviewIntent::Leave { text: "y".into() }, "p:a"),
            TreeListIntent::Leave {
                id: "p:a".into(),
                text: "y".into()
            }
        );
    }

    #[test]
    fn factory_names_the_navigator() {
        assert_eq!(factory().plugin(), MANIFEST.id);
    }
}
