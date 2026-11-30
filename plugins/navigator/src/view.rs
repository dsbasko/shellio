//! Фабрики вида. Тело панели — нейтральная карточка ([`factory`]). Вид с деревом
//! ([`tree_factory`]) собран над [`Screen`] и до своего включения в теле панели не стоит.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use serde_json::Value;
use shellio_appkit::{
    FocusLayer, Frame, InspectNode, Piece, Surface, SurfaceFill, SurfaceRadius, SurfaceSpec,
    TreeList, TreeListIntent, TreeLook, TreeRowInput, TreeStyle, tree_row_height,
};
use shellio_layout::Geometry;
use shellio_plugin_api::{Presentation, Projections};
use shellio_plugin_view::{
    Handled, NeutralFactory, PanelSink, PluginView, ViewCtx, ViewFactory, ViewIntent,
};
use shellio_theme::AppTheme;

use crate::ask::Ask;
use crate::lists::Lists;
use crate::model::MANIFEST;
use crate::screen::Screen;

/// Фабрика тела панели на главном потоке.
#[must_use]
pub fn factory() -> Box<dyn ViewFactory> {
    Box::new(NeutralFactory::new(MANIFEST.id, MANIFEST.title))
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

/// Часть тела, которую делят вид и обработчик нажатий дерева.
struct Shared {
    lists: Rc<RefCell<Lists>>,
    screen: RefCell<Screen>,
    tree: TreeList,
    sink: PanelSink,
}

impl Shared {
    /// Дерево получает строки экрана. Отказа нет: состояние собирает `outline`, его годность
    /// закреплена тестами переходника.
    fn show(&self) {
        let state = self.screen.borrow().tree().clone();
        let _ = self.tree.set_state(state);
    }

    /// Намерение уходит хосту. Исход экран узнаёт из новых проекций.
    fn send(&self, ask: Option<Ask>) {
        self.show();
        if let Some(ask) = ask {
            self.sink.send(ask.request(), Box::new(|_| {}));
        }
    }

    fn press(&self, intent: &TreeListIntent) {
        let ask = self
            .screen
            .borrow_mut()
            .press(&mut self.lists.borrow_mut(), intent);
        self.send(ask);
    }
}

struct TreeView {
    root: Surface,
    shared: Rc<Shared>,
    height: f64,
}

impl TreeView {
    fn new(ctx: &ViewCtx<'_>, lists: Rc<RefCell<Lists>>) -> TreeView {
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
        let screen = Screen::new(&mut lists.borrow_mut(), ctx.projections.clone());
        let app = *ctx.app;
        let shared = Rc::new_cyclic(|weak: &Weak<Shared>| {
            let pressed = weak.clone();
            // Дерево зовёт обработчик изнутри AppKit и менять себя синхронно не даёт: нажатие
            // исполняется следующим блоком цикла главного потока.
            let on_intent = move |intent: TreeListIntent| {
                let pressed = pressed.clone();
                app.perform_in_loop(move |_| {
                    if let Some(shared) = pressed.upgrade() {
                        shared.press(&intent);
                    }
                });
            };
            let tree = match TreeList::with_style(
                ctx.app,
                ctx.theme,
                TreeStyle::Nav,
                screen.tree().clone(),
                on_intent,
            ) {
                Ok(tree) => tree,
                // Состояние собирает `outline`: его годность закреплена тестами переходника.
                Err(error) => unreachable!("дерево «{}» не построено: {error}", MANIFEST.id),
            };
            Shared {
                lists,
                screen: RefCell::new(screen),
                tree,
                sink: ctx.sink.clone(),
            }
        });
        root.place(&shared.tree, Frame::new(0.0, 0.0, 0.0, 0.0));
        TreeView {
            root,
            shared,
            height: 0.0,
        }
    }

    fn page(&self) -> usize {
        let input = TreeRowInput {
            style: TreeStyle::Nav,
            ..TreeRowInput::default()
        };
        page(
            self.height,
            tree_row_height(&TreeLook::default(), &input, &[]),
        )
    }
}

impl PluginView for TreeView {
    fn body(&self) -> Piece<'_> {
        Piece::from(&self.root)
    }

    fn adapt(&mut self, geometry: &Geometry, _presentation: &Presentation) {
        self.height = geometry.height;
        self.root.place(
            &self.shared.tree,
            Frame::new(0.0, 0.0, geometry.width, geometry.height),
        );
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
        self.root.set_theme(theme);
        let _ = self.shared.tree.set_theme(theme);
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
        self.shared.tree.set_keyboard(focused);
    }

    /// Клавиши строк ведёт хост намерениями `list.*`: дерево first responder не получает, иначе
    /// его собственные стрелки пошли бы мимо состояния списка.
    fn focus_preferred(&self) {}

    fn inspect(&self, prefix: &str) -> Vec<InspectNode> {
        let parent = prefix.strip_suffix('.').unwrap_or(prefix);
        let body = format!("{prefix}body");
        let mut nodes = self.root.inspect(&body, Some(parent));
        nodes.extend(
            self.shared
                .tree
                .inspect(&format!("{prefix}tree"), Some(&body)),
        );
        nodes
    }

    fn intent(&mut self, intent: &ViewIntent) -> Handled {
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

    fn close_view(&mut self) {}
}

#[cfg(test)]
mod tests {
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
    fn both_factories_name_the_navigator() {
        assert_eq!(factory().plugin(), MANIFEST.id);
        assert_eq!(tree_factory().plugin(), MANIFEST.id);
    }
}
