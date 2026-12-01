//! Sheet окна владельца на главном потоке: один вид [`Sheet`] на всё время окна. Слой sheet ведёт
//! маршрутизатор клавиш (`key_router`): окно открывает и закрывает их вместе. Чей sheet открыт,
//! решает, что делает его действие.
//!
//! Sheet тела панели закрывает любое его действие и любой другой путь; исход закрытия тело
//! получает методом вида ([`Notice`]), а не исходом запроса.

use shellio::bodies::SheetBody;
use shellio_appkit::{App, ButtonKind, InspectNode, MainWindow, Sheet, SheetAction, SheetContent};
use shellio_control::{SheetActionView, SheetOwnerView, SheetStateView};
use shellio_plugin_view::SheetEvent;
use shellio_theme::AppTheme;

/// Чей открытый sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetOwner {
    /// Пробный sheet галереи `gallery.sheet`: любое действие закрывает его.
    Gallery,
    /// Sheet тела панели своего поколения: любое действие закрывает его и уходит телу.
    Panel(SheetBody),
}

impl SheetOwner {
    fn view(self) -> SheetOwnerView {
        match self {
            Self::Gallery => SheetOwnerView::Gallery,
            Self::Panel(_) => SheetOwnerView::Panel,
        }
    }

    fn panel(self) -> Option<SheetBody> {
        match self {
            Self::Gallery => None,
            Self::Panel(body) => Some(body),
        }
    }
}

/// Почему sheet закрывается.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    /// Нажато действие номер `n`.
    Action(usize),
    /// Закрыт без действия: `Esc`, закрытие или пересоздание окна, сброс галереи, уход тела из
    /// показанной рабочей области.
    Dismiss,
    /// Тела-владельца больше нет: сообщать некому.
    Gone,
}

/// Исход sheet для тела-владельца.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notice {
    pub body: SheetBody,
    pub event: SheetEvent,
}

/// Владелец открытого sheet без вида: кто и какой исход получает при закрытии и замене.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Owners {
    open: Option<SheetOwner>,
}

impl Owners {
    /// Sheet владельца `owner` открыт вместо прежнего. Замена sheet другого тела — закрытие без
    /// действия для него; тот же владелец показывает новый состав, и его действие не бросается.
    pub fn open(&mut self, owner: SheetOwner) -> Option<Notice> {
        let previous = self.open.replace(owner)?;
        let body = previous.panel().filter(|_| previous != owner)?;
        Some(Notice {
            body,
            event: SheetEvent::Dismissed,
        })
    }

    /// Sheet закрыт по причине `closing`. Исход получает только тело-владелец, которое ещё живо.
    pub fn close(&mut self, closing: Closing) -> Option<Notice> {
        let body = self.open.take()?.panel()?;
        let event = match closing {
            Closing::Action(index) => SheetEvent::Action(index),
            Closing::Dismiss => SheetEvent::Dismissed,
            Closing::Gone => return None,
        };
        Some(Notice { body, event })
    }

    pub fn owner(&self) -> Option<SheetOwner> {
        self.open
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
    owners: Owners,
    content: Option<SheetContent>,
}

impl SheetUi {
    /// `on_action` получает номер нажатой кнопки на главном потоке изнутри AppKit и не должен
    /// синхронно трогать sheet.
    pub fn new(app: &App, theme: &AppTheme, on_action: impl Fn(usize) + 'static) -> SheetUi {
        SheetUi {
            view: Sheet::new(app, theme, on_action),
            owners: Owners::default(),
            content: None,
        }
    }

    /// Показывает sheet `open` в окне `window` вместо открытого. Возвращает действия подвала для
    /// слоя маршрутизатора и исход для тела, чей sheet заменён.
    pub fn open(
        &mut self,
        window: &MainWindow,
        open: SheetOpen,
    ) -> (Vec<SheetAction>, Option<Notice>) {
        self.view.set_content(open.content.clone());
        self.view.show(window);
        let notice = self.owners.open(open.owner);
        self.content = Some(open.content);
        (self.view.actions(), notice)
    }

    /// Прячет sheet по причине `closing`; ввод, который ещё у него, возвращается прежнему
    /// ответчику. Возвращает исход для тела-владельца.
    pub fn close(&mut self, closing: Closing) -> Option<Notice> {
        if !self.is_open() {
            return None;
        }
        self.content = None;
        self.view.hide();
        self.owners.close(closing)
    }

    pub fn owner(&self) -> Option<SheetOwner> {
        self.owners.owner()
    }

    pub fn is_open(&self) -> bool {
        self.owners.owner().is_some()
    }

    /// Переводит фокус по кругу контролов sheet.
    pub fn focus_step(&self, forward: bool) -> bool {
        self.is_open() && self.view.focus_step(forward)
    }

    /// Нажимает контрол sheet под фокусом.
    pub fn press(&self) -> bool {
        self.is_open() && self.view.press()
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        self.view.set_theme(theme);
    }

    /// Узлы `ui.inspect`; пусто, пока sheet закрыт.
    pub fn inspect(&self) -> Vec<InspectNode> {
        if !self.is_open() {
            return Vec::new();
        }
        self.view.inspect()
    }

    /// Состав для `ui.overlay`.
    pub fn view_state(&self) -> Option<SheetStateView> {
        let owner = self.owners.owner()?;
        let content = self.content.as_ref()?;
        Some(SheetStateView {
            owner: owner.view(),
            panel: owner.panel().map(|body| body.panel),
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

#[cfg(test)]
mod tests {
    use shellio_core::PanelId;

    use super::*;

    fn body(n: u8, generation: u64) -> SheetBody {
        let panel: PanelId = serde_json::from_value(serde_json::json!(format!(
            "00000000-0000-0000-0000-0000000000{n:02x}"
        )))
        .unwrap();
        SheetBody { panel, generation }
    }

    fn notice(body: SheetBody, event: SheetEvent) -> Option<Notice> {
        Some(Notice { body, event })
    }

    #[test]
    fn closing_of_a_panel_sheet_reaches_its_body_once() {
        let owner = body(1, 7);
        for (closing, event) in [
            (Closing::Action(1), Some(SheetEvent::Action(1))),
            (Closing::Dismiss, Some(SheetEvent::Dismissed)),
            (Closing::Gone, None),
        ] {
            let mut owners = Owners::default();
            assert_eq!(owners.open(SheetOwner::Panel(owner)), None);
            assert_eq!(owners.owner(), Some(SheetOwner::Panel(owner)));
            assert_eq!(
                owners.close(closing),
                event.and_then(|event| notice(owner, event)),
                "{closing:?}"
            );
            assert_eq!(owners.owner(), None);
            assert_eq!(
                owners.close(Closing::Dismiss),
                None,
                "закрытый sheet молчит"
            );
        }
    }

    #[test]
    fn replacement_dismisses_another_owner_and_keeps_the_same_one() {
        let (first, second) = (body(1, 7), body(2, 8));
        let mut owners = Owners::default();
        owners.open(SheetOwner::Panel(first));
        assert_eq!(
            owners.open(SheetOwner::Panel(first)),
            None,
            "новый состав того же тела — не закрытие"
        );
        assert_eq!(
            owners.open(SheetOwner::Panel(second)),
            notice(first, SheetEvent::Dismissed)
        );
        // Пересобранное тело той же панели — другой владелец.
        let reborn = body(2, 9);
        assert_eq!(
            owners.open(SheetOwner::Panel(reborn)),
            notice(second, SheetEvent::Dismissed)
        );
        assert_eq!(
            owners.open(SheetOwner::Gallery),
            notice(reborn, SheetEvent::Dismissed)
        );
        assert_eq!(owners.open(SheetOwner::Panel(first)), None);
    }

    #[test]
    fn gallery_sheet_has_nobody_to_tell() {
        let mut owners = Owners::default();
        owners.open(SheetOwner::Gallery);
        assert_eq!(owners.close(Closing::Action(0)), None);
        assert_eq!(SheetOwner::Gallery.view(), SheetOwnerView::Gallery);
        assert_eq!(SheetOwner::Gallery.panel(), None);
        let owner = body(3, 1);
        assert_eq!(SheetOwner::Panel(owner).view(), SheetOwnerView::Panel);
        assert_eq!(SheetOwner::Panel(owner).panel(), Some(owner));
    }
}
