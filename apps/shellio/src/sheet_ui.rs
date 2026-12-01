//! Sheet окна владельца на главном потоке: один вид [`Sheet`] на всё время окна. Слой sheet ведёт
//! маршрутизатор клавиш (`key_router`): окно открывает и закрывает их вместе. Чей sheet открыт,
//! решает, что делает его действие.

use shellio_appkit::{App, ButtonKind, InspectNode, MainWindow, Sheet, SheetAction, SheetContent};
use shellio_control::{SheetActionView, SheetOwnerView, SheetStateView};
use shellio_theme::AppTheme;

/// Чей открытый sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetOwner {
    /// Пробный sheet галереи `gallery.sheet`: любое действие закрывает его.
    Gallery,
}

impl SheetOwner {
    fn view(self) -> SheetOwnerView {
        match self {
            Self::Gallery => SheetOwnerView::Gallery,
        }
    }
}

/// Что открывается: владелец и состав.
pub struct SheetOpen {
    pub owner: SheetOwner,
    pub content: SheetContent,
}

/// Sheet окна.
pub struct SheetUi {
    view: Sheet,
    open: Option<SheetOwner>,
    content: Option<SheetContent>,
}

impl SheetUi {
    /// `on_action` получает номер нажатой кнопки на главном потоке изнутри AppKit и не должен
    /// синхронно трогать sheet.
    pub fn new(app: &App, theme: &AppTheme, on_action: impl Fn(usize) + 'static) -> SheetUi {
        SheetUi {
            view: Sheet::new(app, theme, on_action),
            open: None,
            content: None,
        }
    }

    /// Показывает sheet `open` в окне `window` вместо открытого. Возвращает действия подвала для
    /// слоя маршрутизатора.
    pub fn open(&mut self, window: &MainWindow, open: SheetOpen) -> Vec<SheetAction> {
        self.view.set_content(open.content.clone());
        self.view.show(window);
        self.open = Some(open.owner);
        self.content = Some(open.content);
        self.view.actions()
    }

    /// Прячет sheet; ввод, который ещё у него, возвращается прежнему ответчику. `None` — sheet не
    /// был открыт.
    pub fn close(&mut self) -> Option<SheetOwner> {
        let owner = self.open.take()?;
        self.content = None;
        self.view.hide();
        Some(owner)
    }

    pub fn owner(&self) -> Option<SheetOwner> {
        self.open
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Переводит фокус по кругу контролов sheet.
    pub fn focus_step(&self, forward: bool) -> bool {
        self.open.is_some() && self.view.focus_step(forward)
    }

    /// Нажимает контрол sheet под фокусом.
    pub fn press(&self) -> bool {
        self.open.is_some() && self.view.press()
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        self.view.set_theme(theme);
    }

    /// Узлы `ui.inspect`; пусто, пока sheet закрыт.
    pub fn inspect(&self) -> Vec<InspectNode> {
        if self.open.is_none() {
            return Vec::new();
        }
        self.view.inspect()
    }

    /// Состав для `ui.overlay`.
    pub fn view_state(&self) -> Option<SheetStateView> {
        let owner = self.open?;
        let content = self.content.as_ref()?;
        Some(SheetStateView {
            owner: owner.view(),
            ck: content.ck.clone(),
            title: content.title.clone(),
            actions: content
                .buttons
                .iter()
                .map(|button| SheetActionView {
                    title: button.title.clone(),
                    kind: kind_name(button.kind).to_owned(),
                    enabled: button.enabled,
                    key: button.key.clone(),
                })
                .collect(),
            focus_action: self.view.focused_action(),
            focused: self.view.holds_focus(),
        })
    }
}

/// Имя вида кнопки на проводе: классы `K.btn` прототипа.
fn kind_name(kind: ButtonKind) -> &'static str {
    match kind {
        ButtonKind::Plain => "plain",
        ButtonKind::Primary => "primary",
        ButtonKind::Danger => "danger",
        ButtonKind::Flat => "flat",
    }
}
