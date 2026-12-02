//! Поповер окна владельца на главном потоке: один вид [`Popover`] со строками [`PopoverRows`] на
//! всё время окна. Слой поповера ведёт маршрутизатор клавиш (`key_router`): окно открывает и
//! закрывает их вместе, а вид следует за курсором слоя. Чей поповер открыт, решает, что делает
//! строка. Выбор проектов показывает вместо строк своё тело [`PickerBody`]: поле запроса, список
//! в своей прокрутке и подвал кнопками. Переключатель — своё тело [`SwitcherBody`]: строка
//! «Сейчас», поле запроса и две колонки.

use shellio_appkit::{
    App, InspectNode, MainWindow, PickerBody, PickerBodyIntent, PickerBodyState, Piece, Popover,
    PopoverAnchor, PopoverContent, PopoverLead, PopoverMeterGroup, PopoverRow, PopoverRows,
    PopoverRowsIntent, PopoverRowsState, SwitcherBody, SwitcherBodyIntent, SwitcherBodyState,
    SwitcherColumn,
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
    /// Переключатель «Проект и рабочая область» `workbench.switcher`, открытый в этом
    /// воркспейсе. Модель переключателя держит окно.
    Switcher(WorkspaceId),
}

impl PopoverOwner {
    fn view(self) -> PopoverOwnerView {
        match self {
            Self::Gallery => PopoverOwnerView::Gallery,
            Self::Notifications => PopoverOwnerView::Notifications,
            Self::Workspace(_) => PopoverOwnerView::Workspace,
            Self::Picker => PopoverOwnerView::Picker,
            Self::Switcher(_) => PopoverOwnerView::Switcher,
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

/// Выбор проектов, который открывается: состав плашки, тело, строки чтений и источник.
pub struct PickerOpen {
    pub content: PopoverContent,
    pub body: PickerBodyState,
    /// Строки выбора для `ui.overlay`, вместе со строками подвала.
    pub lines: Vec<PopoverRow>,
    pub anchor: Option<PopoverAnchor>,
}

/// Переключатель, который открывается: состав плашки, тело, строки чтений и источник.
pub struct SwitcherOpen {
    pub workspace: WorkspaceId,
    pub content: PopoverContent,
    pub body: SwitcherBodyState,
    /// Строки переключателя для `ui.overlay`.
    pub lines: Vec<PopoverRow>,
    pub anchor: Option<PopoverAnchor>,
}

/// Подсказка шапки переключателя (`head` `S.switcher` прототипа): три группы через `&nbsp;`.
fn switcher_meter() -> Vec<PopoverMeterGroup> {
    let group = |keys: &[&str], text: &str| PopoverMeterGroup {
        keys: keys.iter().map(|key| (*key).to_owned()).collect(),
        text: text.to_owned(),
    };
    vec![
        group(&["Up", "Down"], " строка \u{a0} "),
        group(&["Left", "Right"], " колонка \u{a0} "),
        group(&["Enter"], " открыть"),
    ]
}

/// Линия плашки: тело выбора шире плашки на две линии меньше.
const BORDER: f64 = 1.0;

/// Высота тела выбора `picker` в плашке состава `content` окна `window`.
fn picker_height(picker: &PickerBody, window: &MainWindow, content: &PopoverContent) -> f64 {
    let width = content.width.unwrap_or(shellio_appkit::POPOVER_WIDTH) - 2.0 * BORDER;
    picker.height(width, window.content_size().1)
}

/// Высота тела переключателя `switcher` в плашке состава `content`.
fn switcher_height(switcher: &SwitcherBody, content: &PopoverContent) -> f64 {
    let width = content.width.unwrap_or(shellio_appkit::POPOVER_WIDTH) - 2.0 * BORDER;
    switcher.height(width)
}

/// Поповер окна.
pub struct PopoverUi {
    // Порядок полей — порядок освобождения: строки и тела уходят из плашки раньше неё.
    rows: PopoverRows,
    picker: PickerBody,
    switcher: SwitcherBody,
    view: Popover,
    open: Option<Opened>,
}

/// Открытый поповер: владелец, состав плашки, свои клавиши и источник открытия. У выбора
/// проектов — строки чтений.
struct Opened {
    owner: PopoverOwner,
    content: PopoverContent,
    keys: Vec<(String, String)>,
    anchor: Option<PopoverAnchor>,
    lines: Option<Vec<PopoverRow>>,
    /// Строки чтений открытого переключателя.
    switcher: Option<Vec<PopoverRow>>,
}

impl PopoverUi {
    /// `on_row` получает щелчки строк на главном потоке изнутри AppKit и не должен синхронно
    /// трогать поповер.
    /// `on_picker` и `on_switcher` — так же намерения тел выбора проектов и переключателя.
    pub fn new(
        app: &App,
        theme: &AppTheme,
        on_row: impl Fn(PopoverRowsIntent) + 'static,
        on_picker: impl Fn(PickerBodyIntent) + 'static,
        on_switcher: impl Fn(SwitcherBodyIntent) + 'static,
    ) -> PopoverUi {
        let rows = PopoverRows::new(app, theme, on_row);
        let picker = PickerBody::new(app, theme, on_picker);
        let switcher = SwitcherBody::new(app, theme, on_switcher);
        let view = Popover::new(app, theme);
        view.set_body(Piece::from(&rows));
        PopoverUi {
            rows,
            picker,
            switcher,
            view,
            open: None,
        }
    }

    /// Показывает переключатель `open` вместо открытого поповера; ввод окна получает поле
    /// запроса.
    pub fn open_switcher(&mut self, window: &MainWindow, open: SwitcherOpen) {
        let SwitcherOpen {
            workspace,
            mut content,
            body,
            lines,
            anchor,
        } = open;
        self.view.set_meter(&switcher_meter());
        self.view.set_body(Piece::from(&self.switcher));
        self.switcher.set_state(body);
        content.body = switcher_height(&self.switcher, &content);
        self.view.set_content(content.clone());
        self.view.show(window, anchor);
        self.switcher.place();
        self.switcher.reveal(SwitcherColumn::Projects);
        self.switcher.reveal(SwitcherColumn::Workbenches);
        self.switcher.focus_field();
        self.open = Some(Opened {
            owner: PopoverOwner::Switcher(workspace),
            content,
            keys: Vec::new(),
            anchor,
            lines: None,
            switcher: Some(lines),
        });
    }

    /// Новый состав открытого переключателя на прежнем месте; выбранные строки снова на виду.
    /// `false` — переключатель не открыт.
    pub fn set_switcher(
        &mut self,
        window: &MainWindow,
        body: SwitcherBodyState,
        lines: Vec<PopoverRow>,
    ) -> bool {
        let Some(opened) = self
            .open
            .as_mut()
            .filter(|opened| opened.switcher.is_some())
        else {
            return false;
        };
        opened.switcher = Some(lines);
        if self.switcher.state() == body {
            return true;
        }
        self.switcher.set_state(body);
        let mut content = opened.content.clone();
        content.body = switcher_height(&self.switcher, &content);
        opened.content = content.clone();
        self.view.set_content(content);
        self.view.show(window, opened.anchor);
        self.switcher.place();
        self.switcher.reveal(SwitcherColumn::Projects);
        self.switcher.reveal(SwitcherColumn::Workbenches);
        true
    }

    /// Состав тела открытого переключателя.
    pub fn switcher_state(&self) -> Option<SwitcherBodyState> {
        self.switcher_shown().then(|| self.switcher.state())
    }

    fn switcher_shown(&self) -> bool {
        self.open
            .as_ref()
            .is_some_and(|opened| opened.switcher.is_some())
    }

    /// Обход фокуса тела переключателя: поле и «Вернуть». `false` — переключатель не открыт или
    /// фокус не сдвинулся.
    pub fn switcher_focus_step(&self, forward: bool) -> bool {
        self.switcher_shown() && self.switcher.focus_step(forward)
    }

    /// Нажимает «Вернуть» переключателя под фокусом.
    pub fn switcher_press(&self) -> bool {
        self.switcher_shown() && self.switcher.press()
    }

    /// Показывает выбор проектов `open` вместо открытого поповера; ввод окна получает поле
    /// запроса. Возвращает число строк проектов: столько строк ведёт курсор слоя.
    pub fn open_picker(&mut self, window: &MainWindow, open: PickerOpen) -> usize {
        let PickerOpen {
            mut content,
            body,
            lines,
            anchor,
        } = open;
        let rows = body.rows.len();
        self.view.set_meter(&[]);
        self.view.set_body(Piece::from(&self.picker));
        self.picker.set_state(body);
        content.body = picker_height(&self.picker, window, &content);
        self.view.set_content(content.clone());
        self.view.show(window, anchor);
        self.picker.place();
        self.picker.reveal_cursor();
        self.picker.focus_field();
        self.open = Some(Opened {
            owner: PopoverOwner::Picker,
            content,
            keys: Vec::new(),
            anchor,
            lines: Some(lines),
            switcher: None,
        });
        rows
    }

    /// Новый состав открытого выбора на прежнем месте. `None` — выбор не открыт.
    pub fn set_picker(
        &mut self,
        window: &MainWindow,
        body: PickerBodyState,
        lines: Vec<PopoverRow>,
    ) -> Option<usize> {
        let opened = self.open.as_mut()?;
        opened.lines.as_ref()?;
        let rows = body.rows.len();
        // Новая выдача или новый курсор: строка под курсором снова на виду (`reveal` прототипа).
        let shown = self.picker.state();
        let moved = shown.cursor != body.cursor || shown.rows != body.rows;
        opened.lines = Some(lines);
        if self.picker.state() == body {
            return Some(rows);
        }
        self.picker.set_state(body);
        let mut content = opened.content.clone();
        content.body = picker_height(&self.picker, window, &content);
        opened.content = content.clone();
        self.view.set_content(content);
        self.view.show(window, opened.anchor);
        self.picker.place();
        if moved {
            self.picker.reveal_cursor();
        }
        Some(rows)
    }

    /// Выделяет запрос выбора и отдаёт ввод полю: следующий ввод заменяет запрос (`flip`
    /// прототипа).
    pub fn select_picker_query(&self) {
        if self.owner() == Some(PopoverOwner::Picker) {
            self.picker.focus_field();
            self.picker.select_query();
        }
    }

    /// Обход фокуса тела выбора по кругу. `false` — выбор не открыт или фокус не сдвинулся.
    pub fn picker_focus_step(&self, forward: bool) -> bool {
        self.owner() == Some(PopoverOwner::Picker) && self.picker.focus_step(forward)
    }

    /// Нажимает кнопку тела выбора под фокусом.
    pub fn picker_press(&self) -> bool {
        self.owner() == Some(PopoverOwner::Picker) && self.picker.press()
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
        self.view.set_meter(&[]);
        self.view.set_body(Piece::from(&self.rows));
        self.rows.set_state(PopoverRowsState { rows, cursor: None });
        content.body = self.rows.content_height();
        self.view.set_content(content.clone());
        self.view.show(window, anchor);
        self.open = Some(Opened {
            owner,
            content,
            keys,
            anchor,
            lines: None,
            switcher: None,
        });
        self.rows.state().actions()
    }

    /// Новые строки открытого поповера на прежнем месте: тело меряется заново, курсор за краем
    /// снимается. Возвращает число строк с действием; `None` — поповер закрыт или строки прежние.
    pub fn set_rows(&mut self, window: &MainWindow, rows: Vec<PopoverRow>) -> Option<usize> {
        let opened = self
            .open
            .as_mut()
            .filter(|opened| opened.lines.is_none() && opened.switcher.is_none())?;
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
        // Курсор выбора проектов и переключателя держит модель: тело получает его составом.
        if matches!(
            self.owner(),
            Some(PopoverOwner::Picker | PopoverOwner::Switcher(_))
        ) {
            return;
        }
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
        self.picker.set_theme(theme);
        self.switcher.set_theme(theme);
    }

    /// Узлы `ui.inspect`: плашка с ключом сверки, тело и строки `<ck>.rows.row.<id>` с ключами
    /// сверки `<ck>.row.<n>`. Пусто, пока поповер закрыт.
    pub fn inspect(&self) -> Vec<InspectNode> {
        let Some(Opened {
            content,
            lines,
            switcher,
            ..
        }) = self.open.as_ref()
        else {
            return Vec::new();
        };
        let mut nodes = self.view.inspect();
        let body = format!("{}.body", content.ck);
        if switcher.is_some() {
            nodes.extend(self.switcher.inspect(
                &body,
                &format!("{}.rows", content.ck),
                &content.ck,
            ));
            return nodes;
        }
        if lines.is_some() {
            nodes.extend(
                self.picker
                    .inspect(&body, &format!("{}.rows", content.ck), &content.ck),
            );
            return nodes;
        }
        nodes.extend(self.rows.inspect(
            &format!("{}.rows", content.ck),
            Some(&body),
            Some(&content.ck),
        ));
        nodes
    }

    /// Состав для `ui.overlay` с курсором слоя `cursor` (номер среди строк с действием).
    pub fn view_state(&self, cursor: Option<usize>) -> Option<PopoverStateView> {
        let Opened {
            owner,
            content,
            lines,
            switcher,
            ..
        } = self.open.as_ref()?;
        let mut state = self.rows.state();
        if let Some(lines) = lines.as_ref().or(switcher.as_ref()) {
            // Курсор выбора проектов читается из его модели: его ставит окно.
            state = PopoverRowsState {
                rows: lines.clone(),
                cursor: None,
            };
        }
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
                    count: row.count,
                    action: row.action,
                    current: matches!(
                        row.lead,
                        Some(PopoverLead::Check(true) | PopoverLead::Box(true))
                    ),
                    key: row.key,
                })
                .collect(),
            focused: self.view.holds_focus(),
            picker: None,
            switcher: None,
        })
    }
}
