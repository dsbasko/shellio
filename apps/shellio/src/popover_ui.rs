//! Поповер окна владельца на главном потоке: один вид [`Popover`] со строками [`PopoverRows`] на
//! всё время окна. Слой поповера ведёт маршрутизатор клавиш (`key_router`): окно открывает и
//! закрывает их вместе, а вид следует за курсором слоя. Чей поповер открыт, решает, что делает
//! строка.

use shellio_appkit::{
    App, InspectNode, MainWindow, Piece, Popover, PopoverAnchor, PopoverContent, PopoverLead,
    PopoverRow, PopoverRows, PopoverRowsIntent, PopoverRowsState,
};
use shellio_control::{PopoverOwnerView, PopoverRowView, PopoverStateView};
use shellio_core::WorkspaceId;
use shellio_theme::AppTheme;

/// Чей открытый поповер.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopoverOwner {
    /// Пробный поповер галереи `gallery.popover`.
    Gallery,
    /// Список уведомлений `notifications.open`: строка с действием исполняет `notification.run`.
    Notifications,
    /// Поповер воркспейса `workspace.popover`, открытый в этом воркспейсе: строка поповера,
    /// открытого в другом воркспейсе, ничего не меняет.
    Workspace(WorkspaceId),
    /// Выбор «Проекты в списке» `project.picker`: строка переключает галочку и поповер не
    /// закрывает. Воркспейс выбора и его выдачу держит окно.
    Picker,
}

impl PopoverOwner {
    fn view(self) -> PopoverOwnerView {
        match self {
            Self::Gallery => PopoverOwnerView::Gallery,
            Self::Notifications => PopoverOwnerView::Notifications,
            Self::Workspace(_) => PopoverOwnerView::Workspace,
            Self::Picker => PopoverOwnerView::Picker,
        }
    }
}

/// Что открывается: владелец, состав плашки, строки, свои клавиши и источник.
pub struct PopoverOpen {
    pub owner: PopoverOwner,
    pub content: PopoverContent,
    pub rows: Vec<PopoverRow>,
    /// Свои клавиши поповера (`onKey` прототипа): аккорд и id строки, которую он нажимает.
    pub keys: Vec<(String, String)>,
    pub anchor: Option<PopoverAnchor>,
}

/// Поповер окна.
pub struct PopoverUi {
    // Порядок полей — порядок освобождения: строки уходят из плашки раньше неё.
    rows: PopoverRows,
    view: Popover,
    open: Option<Opened>,
}

/// Открытый поповер: владелец, состав плашки, свои клавиши и источник открытия.
struct Opened {
    owner: PopoverOwner,
    content: PopoverContent,
    keys: Vec<(String, String)>,
    anchor: Option<PopoverAnchor>,
}

impl PopoverUi {
    /// `on_row` получает щелчки строк на главном потоке изнутри AppKit и не должен синхронно
    /// трогать поповер.
    pub fn new(
        app: &App,
        theme: &AppTheme,
        on_row: impl Fn(PopoverRowsIntent) + 'static,
    ) -> PopoverUi {
        let rows = PopoverRows::new(app, theme, on_row);
        let view = Popover::new(app, theme);
        view.set_body(Piece::from(&rows));
        PopoverUi {
            rows,
            view,
            open: None,
        }
    }

    /// Показывает поповер `open` в окне `window` вместо открытого. Возвращает число строк с
    /// действием: столько строк ведёт курсор слоя.
    pub fn open(&mut self, window: &MainWindow, open: PopoverOpen) -> usize {
        let PopoverOpen {
            owner,
            mut content,
            rows,
            keys,
            anchor,
        } = open;
        self.rows.set_state(PopoverRowsState { rows, cursor: None });
        content.body = self.rows.content_height();
        self.view.set_content(content.clone());
        self.view.show(window, anchor);
        self.open = Some(Opened {
            owner,
            content,
            keys,
            anchor,
        });
        self.rows.state().actions()
    }

    /// Новые строки открытого поповера на прежнем месте: тело меряется заново, курсор за краем
    /// снимается. Возвращает число строк с действием; `None` — поповер закрыт или строки прежние.
    pub fn set_rows(&mut self, window: &MainWindow, rows: Vec<PopoverRow>) -> Option<usize> {
        let opened = self.open.as_mut()?;
        let mut state = self.rows.state();
        if state.rows == rows {
            return None;
        }
        let actions = rows.iter().filter(|row| row.action).count();
        state.cursor = state.cursor.filter(|at| *at < actions);
        state.rows = rows;
        self.rows.set_state(state);
        opened.content.body = self.rows.content_height();
        self.view.set_content(opened.content.clone());
        self.view.show(window, opened.anchor);
        Some(actions)
    }

    /// Прячет поповер; ввод, который ещё у него, возвращается прежнему ответчику. `None` —
    /// поповер не был открыт.
    pub fn close(&mut self) -> Option<PopoverOwner> {
        let opened = self.open.take()?;
        self.view.hide();
        Some(opened.owner)
    }

    /// Аккорды своих клавиш открытого поповера по порядку: номер в этом списке приходит в
    /// намерении клавиши.
    pub fn keys(&self) -> Vec<String> {
        self.open.as_ref().map_or_else(Vec::new, |opened| {
            opened.keys.iter().map(|(chord, _)| chord.clone()).collect()
        })
    }

    /// Новые свои клавиши открытого поповера. `false` — поповер закрыт или клавиши прежние.
    pub fn set_keys(&mut self, keys: Vec<(String, String)>) -> bool {
        match self.open.as_mut() {
            Some(opened) if opened.keys != keys => {
                opened.keys = keys;
                true
            }
            _ => false,
        }
    }

    /// Id строки, которую нажимает своя клавиша номер `at`.
    pub fn key_row(&self, at: usize) -> Option<String> {
        let opened = self.open.as_ref()?;
        opened.keys.get(at).map(|(_, row)| row.clone())
    }

    pub fn owner(&self) -> Option<PopoverOwner> {
        self.open.as_ref().map(|opened| opened.owner)
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Id строки с действием номер `at` открытого поповера.
    pub fn action_row(&self, at: usize) -> Option<String> {
        self.open.as_ref()?;
        self.rows.state().action_row(at).map(|row| row.id.clone())
    }

    /// Ввод окна у поповера.
    pub fn holds_focus(&self) -> bool {
        self.view.holds_focus()
    }

    /// Лежит ли точка окна `location` (начало внизу слева) на плашке открытого поповера.
    pub fn on_plate(&self, location: (f64, f64)) -> bool {
        self.open.is_some() && self.view.on_plate(location)
    }

    /// Курсор строк; тело прокручивается так, чтобы строка под курсором была видна.
    pub fn set_cursor(&self, window: &MainWindow, cursor: Option<usize>) {
        let mut state = self.rows.state();
        if state.cursor == cursor {
            return;
        }
        state.cursor = cursor;
        self.rows.set_state(state);
        if let Some(frame) = self.rows.cursor_frame() {
            self.view.reveal(window, frame);
        }
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        self.view.set_theme(theme);
        self.rows.set_theme(theme);
    }

    /// Узлы `ui.inspect`: плашка с ключом сверки, тело и строки `<ck>.rows.row.<id>` с ключами
    /// сверки `<ck>.row.<n>`. Пусто, пока поповер закрыт.
    pub fn inspect(&self) -> Vec<InspectNode> {
        let Some(Opened { content, .. }) = self.open.as_ref() else {
            return Vec::new();
        };
        let mut nodes = self.view.inspect();
        let body = format!("{}.body", content.ck);
        nodes.extend(self.rows.inspect(
            &format!("{}.rows", content.ck),
            Some(&body),
            Some(&content.ck),
        ));
        nodes
    }

    /// Состав для `ui.overlay` с курсором слоя `cursor` (номер среди строк с действием).
    pub fn view_state(&self, cursor: Option<usize>) -> Option<PopoverStateView> {
        let Opened { owner, content, .. } = self.open.as_ref()?;
        let state = self.rows.state();
        Some(PopoverStateView {
            owner: owner.view(),
            ck: content.ck.clone(),
            title: content.title.clone(),
            cursor: cursor
                .and_then(|at| state.action_row(at))
                .map(|row| row.id.clone()),
            rows: state
                .rows
                .into_iter()
                .map(|row| PopoverRowView {
                    id: row.id,
                    title: row.title,
                    sub: row.sub,
                    trail: row.trail,
                    action: row.action,
                    current: row.lead == Some(PopoverLead::Check(true)),
                    key: row.key,
                })
                .collect(),
            focused: self.view.holds_focus(),
            picker: None,
        })
    }
}
