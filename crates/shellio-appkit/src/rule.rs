//! Линия между частями тела — `.div-v` прототипа (`K.cols`, `app.css:221`): полоса цвета `line`.
//! Толщину задаёт кадр владельца.

use objc2::MainThreadOnly;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use objc2_foundation::NSRect;
use shellio_theme::AppTheme;

use crate::app::App;
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::panel_stub::layered;

/// Линия на главном потоке. Владелец держит одну и ставит её кадром.
pub struct Rule {
    view: Retained<NSView>,
}

impl Rule {
    #[must_use]
    pub fn new(app: &App, theme: &AppTheme) -> Rule {
        let view = NSView::initWithFrame(NSView::alloc(app.mtm()), NSRect::ZERO);
        layered(&view);
        let rule = Rule { view };
        rule.set_theme(theme);
        rule
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        if let Some(fill) = self.view.layer() {
            without_actions(|| layer::set_fill(&fill, theme.colors.line));
        }
    }

    /// Прячет или показывает линию без неявных анимаций.
    pub fn set_hidden(&self, hidden: bool) {
        if self.view.isHidden() != hidden {
            without_actions(|| self.view.setHidden(hidden));
        }
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        &self.view
    }

    /// Узел `ui.inspect` `<id>` с заливкой линии; с ключом `ck` — его ключ сверки.
    #[must_use]
    pub fn inspect_keyed(&self, id: &str, parent: Option<&str>, ck: Option<&str>) -> InspectNode {
        let node = inspect::node(id, "Divider", parent, &self.view, None, None);
        match ck {
            Some(ck) => node.with_ck(ck.to_owned()),
            None => node,
        }
    }
}
