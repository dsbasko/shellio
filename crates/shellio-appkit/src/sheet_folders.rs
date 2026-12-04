//! Форма папок в теле sheet — разметка `S.projAdd` прототипа (`prototype/js/core/projects.js`):
//! вкладки-сегменты `K.seg` в `margin: 2px 0 10px`, подпись `.form-l`, поле `.field` (у папок —
//! `textarea` в три строки) с кнопкой справа (`display: flex; gap: 8px`), примечание `.add-note`
//! и список `.add-list` из строк `.row.quiet` с моноширинным путём, подписью и малыми кнопками
//! справа (`.row-r`), у находки поиска — галочка `.scan-show` справа от строки. Чистая часть —
//! состав, раскладка [`sheet_folders_layout`] и разбор нажатий [`folders_intent`], вид —
//! [`SheetFoldersView`] в содержимом тела sheet.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityCheckBoxRole, NSControl, NSFont, NSFontWeightMedium,
    NSFontWeightRegular, NSTextAlignment, NSTextField, NSView,
};
use objc2_foundation::{NSNumber, NSRect, NSString};
use shellio_theme::AppTheme;

use crate::app::App;
use crate::button::{
    BUTTON_HEIGHT, ButtonKind, ButtonPress, ButtonSize, PushButton, SMALL_BUTTON_HEIGHT,
    button_paint, button_width,
};
use crate::check_box::{CHECK_SIDE, CheckBox, CheckState};
use crate::chrome_bar::Frame;
use crate::components::text_area::{TextArea, text_area_height};
use crate::components::text_field::{TextField, TextFieldIntent, TextFieldState, preferred_height};
use crate::context_bar::segments_layout;
use crate::crumb_bar::{centered, place_small, single, small_width};
use crate::font;
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::own::{Callback, Detach, bind_target};
use crate::panel_stub::{layered, lined_text};
use crate::piece::place;
use crate::pointer;
use crate::popover_rows::{ROW_MARGIN, ROW_PAD_Y};
use crate::sheet_form::{SheetFormButton, SheetFormIntent};
use crate::style;

/// Вкладки: `<div style="margin:2px 0 10px">`. Верхнее поле схлопывается за край содержимого
/// тела sheet, и содержимое начинается ниже на него.
pub const FOLDERS_LEAD: f64 = 2.0;
const TABS_BOTTOM: f64 = 10.0;
/// Подпись поля (`.form-l { margin: 10px 0 4px }`): верхнее поле после вкладок схлопывается с их
/// нижним.
const LABEL_TOP: f64 = 10.0;
const LABEL_BOTTOM: f64 = 4.0;
/// Поле и кнопка справа (`gap: 8px`).
const FIELD_GAP: f64 = 8.0;
/// Многострочное поле — строчный `textarea`: его строчная коробка ниже поля на нижнюю часть
/// строки тела (паспорт `root-taken`: поле 68, кнопка выбора папок на 8 ниже коробки 72).
const AREA_DESCENT: f64 = 4.0;
/// Примечание и кнопка выбора папок под полем (`.add-note { margin-top: 8px }`).
const NOTE_TOP: f64 = 8.0;
/// Список строк (`.add-list { margin-top: 10px }`).
const LIST_TOP: f64 = 10.0;
/// Поля строки по краям (`.row { padding: 2px 8px }`).
const ROW_PAD_X: f64 = 8.0;
/// Промежуток строки и галочки справа (`.scan-row { gap: 8px }`), кнопок в `.row-r` (`gap: 6px`).
const SHOW_GAP: f64 = 8.0;
const TRAIL_GAP: f64 = 6.0;
/// Промежуток текста строки и её кнопок справа (`.row { gap: 8px }`).
const ROW_GAP: f64 = 8.0;
/// Промежуток галочки `.check` и её подписи (`.scan-show { gap: 6px }`).
const CHECK_GAP: f64 = 6.0;
/// Поле подписи сегмента (`.seg-i { padding: 0 9px }`) и линия между сегментами.
const SEGMENT_PAD: f64 = 9.0;
const SEGMENT_BORDER: f64 = 1.0;

/// Вкладка-сегмент. Недоступная не переключается и объясняет себя подсказкой и AX-help.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetTab {
    pub title: String,
    pub on: bool,
    pub enabled: bool,
    pub help: Option<String>,
}

/// Поле формы с подписью и, может быть, обычной кнопкой справа («Найти»).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetFolderField {
    pub label: String,
    /// Значение у владельца. Поле его не перебивает, пока оно совпадает с введённым.
    pub value: String,
    pub placeholder: String,
    /// Строк поля: больше одной — многострочное поле, где `Enter` переводит строку.
    pub lines: usize,
    pub button: Option<SheetFormButton>,
}

/// Галочка справа от строки с подписью (`.scan-show`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetShow {
    pub label: String,
    pub on: bool,
}

/// Строка списка: путь моноширинным, подпись под ним, малые кнопки справа или галочка.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetFolderRow {
    /// Id строки в намерениях и в имени узла `ui.inspect`.
    pub id: String,
    pub title: String,
    pub sub: Option<String>,
    pub buttons: Vec<SheetFormButton>,
    pub show: Option<SheetShow>,
}

/// Форма папок: вкладки, поле, кнопка выбора папок, примечание и строки. Пустые части не
/// занимают места.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetFolders {
    pub tabs: Vec<SheetTab>,
    pub field: Option<SheetFolderField>,
    /// Малая кнопка под полем: системный выбор папок.
    pub choose: Option<SheetFormButton>,
    pub note: Option<String>,
    pub rows: Vec<SheetFolderRow>,
}

impl SheetFolders {
    /// Верхнее поле первой части, которое схлопывается за край содержимого тела.
    #[must_use]
    pub fn lead(&self) -> f64 {
        match (self.tabs.is_empty(), self.field.is_some()) {
            (false, _) => FOLDERS_LEAD,
            (true, true) => LABEL_TOP,
            (true, false) => 0.0,
        }
    }
}

/// Измеренная строка: высота набора и ширины её кнопок и галочки с подписью.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetFolderRowSpec {
    /// Высота названия с подписью.
    pub text: f64,
    /// Ширины малых кнопок слева направо.
    pub buttons: Vec<f64>,
    /// Ширина подписи галочки справа.
    pub show: Option<f64>,
}

/// Измеренные части формы.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetFoldersSpec {
    /// Ширины подписей вкладок; пусто — вкладок нет.
    pub tabs: Vec<f64>,
    pub label_line: f64,
    /// Высота поля; `None` — поля нет.
    pub field: Option<f64>,
    /// Поле многострочное: под ним строчная коробка `textarea`.
    pub field_area: bool,
    /// Ширина кнопки справа от поля.
    pub field_button: Option<f64>,
    /// Ширина кнопки выбора папок.
    pub choose: Option<f64>,
    pub note: Option<f64>,
    /// Наименьшая высота строки (`--row`).
    pub row: f64,
    pub rows: Vec<SheetFolderRowSpec>,
}

/// Кадры строки.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetFolderRowFrames {
    pub row: Frame,
    /// Малые кнопки в строке слева направо.
    pub buttons: Vec<Frame>,
    /// Галочка и её подпись справа от строки.
    pub show: Option<(Frame, Frame)>,
}

/// Кадры частей формы в содержимом тела, начало сверху слева.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetFoldersLayout {
    /// Рамка вкладок и кадры сегментов в ней.
    pub tabs: Option<(Frame, Vec<Frame>)>,
    pub label: Option<Frame>,
    pub field: Option<Frame>,
    pub field_button: Option<Frame>,
    pub choose: Option<Frame>,
    pub note: Option<Frame>,
    pub rows: Vec<SheetFolderRowFrames>,
    pub height: f64,
}

/// Раскладка формы шириной `width`. Верхнее поле первой части — [`SheetFolders::lead`] вне формы.
#[must_use]
pub fn sheet_folders_layout(width: f64, spec: &SheetFoldersSpec) -> SheetFoldersLayout {
    let width = width.max(0.0);
    let mut y = 0.0;
    let tabs = (!spec.tabs.is_empty()).then(|| {
        let texts: Vec<(f64, Option<f64>)> = spec.tabs.iter().map(|&w| (w, None)).collect();
        let (items, size) = segments_layout(&texts);
        let frame = Frame::new(0.0, y, size.width, size.height);
        y += size.height + TABS_BOTTOM;
        (frame, items.into_iter().map(|(frame, ..)| frame).collect())
    });
    let (label, field, field_button) = match spec.field {
        Some(height) => {
            // Верхнее поле подписи схлопнуто с нижним полем вкладок или за край содержимого.
            let label = Frame::new(0.0, y, width, spec.label_line);
            y += spec.label_line + LABEL_BOTTOM;
            let (field, button) = match spec.field_button {
                // Строка `display: flex` без `align-items`: у кнопки своя высота, и она стоит у
                // верха строки, а не по её середине.
                Some(button) => {
                    let field = Frame::new(0.0, y, (width - FIELD_GAP - button).max(0.0), height);
                    let button = Frame::new(width - button, y, button, BUTTON_HEIGHT);
                    y += height.max(BUTTON_HEIGHT);
                    (field, Some(button))
                }
                None => {
                    let field = Frame::new(0.0, y, width, height);
                    y += height;
                    if spec.field_area {
                        y += AREA_DESCENT;
                    }
                    (field, None)
                }
            };
            (Some(label), Some(field), button)
        }
        None => (None, None, None),
    };
    let choose = spec.choose.map(|choose| {
        y += NOTE_TOP;
        let frame = Frame::new(0.0, y, choose, SMALL_BUTTON_HEIGHT);
        y += SMALL_BUTTON_HEIGHT;
        frame
    });
    let note = spec.note.map(|note| {
        y += NOTE_TOP;
        let frame = Frame::new(0.0, y, width, note);
        y += note;
        frame
    });
    if !spec.rows.is_empty() && (tabs.is_some() || field.is_some() || note.is_some()) {
        y += LIST_TOP;
    }
    let rows = spec
        .rows
        .iter()
        .map(|row| {
            let height = (2.0 * ROW_PAD_Y + row.text).max(spec.row);
            let show_width = row.show.map(|label| CHECK_SIDE + CHECK_GAP + label);
            let row_width =
                (width - 2.0 * ROW_MARGIN - show_width.map_or(0.0, |show| SHOW_GAP + show))
                    .max(0.0);
            let frame = Frame::new(ROW_MARGIN, y, row_width, height);
            let mut right = frame.x + frame.width - ROW_PAD_X;
            let mut buttons: Vec<Frame> = row
                .buttons
                .iter()
                .rev()
                .map(|&button| {
                    right -= button;
                    let frame = Frame::new(
                        right,
                        y + (height - SMALL_BUTTON_HEIGHT) / 2.0,
                        button,
                        SMALL_BUTTON_HEIGHT,
                    );
                    right -= TRAIL_GAP;
                    frame
                })
                .collect();
            buttons.reverse();
            // `.scan-show` — строка подписи по середине строки (`.scan-row { align-items: center }`).
            let show = row.show.zip(show_width).map(|(label, show)| {
                let x = width - show;
                let check = Frame::new(x, y + (height - CHECK_SIDE) / 2.0, CHECK_SIDE, CHECK_SIDE);
                let line = spec.label_line.max(CHECK_SIDE);
                let text = Frame::new(
                    x + CHECK_SIDE + CHECK_GAP,
                    y + (height - line) / 2.0,
                    label,
                    line,
                );
                (check, text)
            });
            y += height;
            SheetFolderRowFrames {
                row: frame,
                buttons,
                show,
            }
        })
        .collect();
    SheetFoldersLayout {
        tabs,
        label,
        field,
        field_button,
        choose,
        note,
        rows,
        height: y,
    }
}

/// Кадры названия и подписи строки внутри кадров строки `frames`: от поля строки слева до её
/// кнопок через 8 (`.row { gap: 8px }`) или до поля справа, набор по середине высоты строки.
/// `sub` — высота строки подписи, если она есть.
#[must_use]
pub fn folder_row_text(
    frames: &SheetFolderRowFrames,
    title: f64,
    sub: Option<f64>,
) -> (Frame, Option<Frame>) {
    let row = frames.row;
    let x = row.x + ROW_PAD_X;
    let right = frames
        .buttons
        .first()
        .map_or(row.x + row.width - ROW_PAD_X, |button| button.x - ROW_GAP);
    let width = (right - x).max(0.0);
    let top = row.y + (row.height - title - sub.unwrap_or(0.0)) / 2.0;
    (
        Frame::new(x, top, width, title),
        sub.map(|sub| Frame::new(x, top + title, width, sub)),
    )
}

/// Нажимаемая часть формы папок: место в составе, а не id — его даёт [`folders_intent`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderControl {
    Tab(usize),
    FieldButton,
    Choose,
    /// Малая кнопка `button` строки `row` по порядку состава.
    RowButton {
        row: usize,
        button: usize,
    },
    /// Галочка строки `row`.
    Show(usize),
}

/// Намерение нажатия `control` в составе `folders`. Недоступная или текущая вкладка, недоступная
/// кнопка и часть, которой в составе нет, намерения не дают.
#[must_use]
pub fn folders_intent(folders: &SheetFolders, control: FolderControl) -> Option<SheetFormIntent> {
    let enabled = |button: &SheetFormButton| button.enabled;
    match control {
        FolderControl::Tab(at) => folders
            .tabs
            .get(at)
            .filter(|tab| tab.enabled && !tab.on)
            .map(|_| SheetFormIntent::Tab(at)),
        FolderControl::FieldButton => folders
            .field
            .as_ref()?
            .button
            .as_ref()
            .filter(|button| enabled(button))
            .map(|_| SheetFormIntent::FieldButton),
        FolderControl::Choose => folders
            .choose
            .as_ref()
            .filter(|button| enabled(button))
            .map(|_| SheetFormIntent::Choose),
        FolderControl::RowButton { row, button } => {
            let row = folders.rows.get(row)?;
            row.buttons.get(button).filter(|button| enabled(button))?;
            Some(SheetFormIntent::RowButton {
                row: row.id.clone(),
                button,
            })
        }
        FolderControl::Show(row) => {
            let row = folders.rows.get(row)?;
            row.show.as_ref()?;
            Some(SheetFormIntent::Show {
                row: row.id.clone(),
            })
        }
    }
}

/// Ключи сверки формы папок под узлом `parent` по порядку частей: `<parent>.folders.tabs` с
/// сегментами `.tabs.<n>` и `.label`, `.label`, `.field` с кнопкой `.field.button` и `.label`,
/// `.choose` и `.label`, `.note`, строки `.row.<n>` с `.label`, `.sub`, кнопками `.button.<k>` и
/// `.label`, галочкой `.show` с `.check` и `.label`. Строки нумеруются по порядку, как `bodyKeys`.
#[must_use]
pub fn folders_keys(parent: &str, folders: &SheetFolders) -> Vec<String> {
    let base = format!("{parent}.folders");
    let mut keys = Vec::new();
    if !folders.tabs.is_empty() {
        keys.push(format!("{base}.tabs"));
        for n in 1..=folders.tabs.len() {
            keys.push(format!("{base}.tabs.{n}"));
            keys.push(format!("{base}.tabs.{n}.label"));
        }
    }
    if let Some(field) = &folders.field {
        keys.push(format!("{base}.label"));
        keys.push(format!("{base}.field"));
        if field.button.is_some() {
            keys.push(format!("{base}.field.button"));
            keys.push(format!("{base}.field.button.label"));
        }
    }
    if folders.choose.is_some() {
        keys.push(format!("{base}.choose"));
        keys.push(format!("{base}.choose.label"));
    }
    if folders.note.is_some() {
        keys.push(format!("{base}.note"));
    }
    for (index, row) in folders.rows.iter().enumerate() {
        let key = format!("{base}.row.{}", index + 1);
        keys.push(key.clone());
        keys.push(format!("{key}.label"));
        if row.sub.is_some() {
            keys.push(format!("{key}.sub"));
        }
        for k in 1..=row.buttons.len() {
            keys.push(format!("{key}.button.{k}"));
            keys.push(format!("{key}.button.{k}.label"));
        }
        if row.show.is_some() {
            keys.push(format!("{key}.show"));
            keys.push(format!("{key}.show.check"));
            keys.push(format!("{key}.show.label"));
        }
    }
    keys
}

/// Виды строки: подложка под кадр строки (`.row.quiet` без заливки), название, подпись, малые
/// кнопки из запаса строки и галочка с подписью — кнопка, внутри которой флажок.
struct RowViews {
    fill: Retained<NSView>,
    title: Retained<NSTextField>,
    sub: Retained<NSTextField>,
    buttons: Vec<Retained<PushButton>>,
    show: Retained<PushButton>,
    check: CheckBox,
}

/// Состав и получатель намерений: их читают цели контролов в момент нажатия.
struct Press {
    folders: RefCell<Option<SheetFolders>>,
    on_intent: Callback<Box<dyn Fn(SheetFormIntent)>>,
}

impl Press {
    fn press(&self, control: FolderControl) {
        let intent = self
            .folders
            .borrow()
            .as_ref()
            .and_then(|folders| folders_intent(folders, control));
        if let Some(intent) = intent {
            self.on_intent.call(|on_intent| on_intent(intent));
        }
    }
}

/// Форма папок на главном потоке в своём виде-хосте с перевёрнутой осью. Поля, кнопки и вкладки
/// строятся один раз, строки и их кнопки берутся из запаса: состав меняет
/// [`SheetFoldersView::set_folders`], каретка и фокус при этом остаются на месте.
pub(crate) struct SheetFoldersView {
    host: Retained<NSView>,
    press: Rc<Press>,
    targets: RefCell<Detach>,
    tabs_group: Retained<NSView>,
    tabs: RefCell<Vec<Retained<PushButton>>>,
    separators: RefCell<Vec<Retained<NSView>>>,
    label: Retained<NSTextField>,
    line: TextField,
    area: TextArea,
    field_button: Retained<PushButton>,
    choose: Retained<PushButton>,
    note: Retained<NSTextField>,
    rows: RefCell<Vec<RowViews>>,
    theme: Cell<AppTheme>,
}

impl SheetFoldersView {
    /// `on_intent` получает намерения формы на главном потоке изнутри AppKit и не должен синхронно
    /// трогать sheet.
    pub(crate) fn new(
        app: &App,
        host: Retained<NSView>,
        theme: &AppTheme,
        on_intent: &Rc<Box<dyn Fn(SheetFormIntent)>>,
    ) -> Self {
        let mtm = app.mtm();
        let press = Rc::new(Press {
            folders: RefCell::new(None),
            on_intent: Callback::new(on_intent, "SheetFolders.press"),
        });
        let tabs_group = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        layered(&tabs_group);
        tabs_group.setClipsToBounds(true);
        host.addSubview(&tabs_group);
        let label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        host.addSubview(&label);
        let changed = Callback::new(on_intent, "SheetFolders.field");
        // `Enter` и `Esc` поля разбирает слой sheet маршрутизатора: здесь остаётся только ввод.
        let line = TextField::new(app, theme, TextFieldState::default(), "", move |intent| {
            if let TextFieldIntent::Changed(value) = intent {
                changed.call(|on_intent| on_intent(SheetFormIntent::Changed(value)));
            }
        });
        place(&host, line.ns_view(), Frame::new(0.0, 0.0, 0.0, 0.0), None);
        let typed = Callback::new(on_intent, "SheetFolders.area");
        let area = TextArea::new(mtm, theme, "", move |value| {
            typed.call(|on_intent| on_intent(SheetFormIntent::Changed(value)));
        });
        host.addSubview(area.view());
        let note = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
        host.addSubview(&note);
        let view = SheetFoldersView {
            host,
            press,
            targets: RefCell::new(Detach::default()),
            tabs_group,
            tabs: RefCell::new(Vec::new()),
            separators: RefCell::new(Vec::new()),
            label,
            line,
            area,
            field_button: PushButton::new(mtm, ""),
            choose: PushButton::new(mtm, ""),
            note,
            rows: RefCell::new(Vec::new()),
            theme: Cell::new(*theme),
        };
        for (button, control) in [
            (&view.field_button, FolderControl::FieldButton),
            (&view.choose, FolderControl::Choose),
        ] {
            view.host.addSubview(button);
            view.bind(button, control);
        }
        view
    }

    /// Цель контрола: нажатие разбирает [`folders_intent`] по составу в момент нажатия.
    fn bind(&self, control: &NSControl, at: FolderControl) {
        let press = Rc::downgrade(&self.press);
        bind_target(
            &mut self.targets.borrow_mut(),
            MainThreadMarker::from(&*self.host),
            control,
            Box::new(move || {
                if let Some(press) = press.upgrade() {
                    press.press(at);
                }
            }),
        );
    }

    fn row_views(&self, at: usize) -> RowViews {
        let mtm = MainThreadMarker::from(&*self.host);
        let fill = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        self.host.addSubview(&fill);
        let title = single(mtm);
        let sub = single(mtm);
        self.host.addSubview(&title);
        self.host.addSubview(&sub);
        let show = PushButton::new(mtm, "");
        // SAFETY: роль доступности — неизменяемая константа AppKit.
        show.setAccessibilityRole(Some(unsafe { NSAccessibilityCheckBoxRole }));
        let check = CheckBox::new(mtm, "");
        // Флажок внутри кнопки: элемент доступности и фокус — сама кнопка.
        check.view().setAccessibilityElement(false);
        show.addSubview(check.view());
        self.host.addSubview(&show);
        self.bind(&show, FolderControl::Show(at));
        let press = Rc::downgrade(&self.press);
        check.on_press(move || {
            if let Some(press) = press.upgrade() {
                press.press(FolderControl::Show(at));
            }
        });
        RowViews {
            fill,
            title,
            sub,
            buttons: Vec::new(),
            show,
            check,
        }
    }

    /// Новый состав. Значения полей меняются, только если они другие: эхо введённого не трогает
    /// каретку.
    pub(crate) fn set_folders(&self, folders: &SheetFolders) {
        if self.press.folders.borrow().as_ref() == Some(folders) {
            return;
        }
        let mtm = MainThreadMarker::from(&*self.host);
        self.tabs_group.setHidden(folders.tabs.is_empty());
        {
            let mut tabs = self.tabs.borrow_mut();
            let mut separators = self.separators.borrow_mut();
            while tabs.len() < folders.tabs.len() {
                let at = tabs.len();
                let button = PushButton::new(mtm, "");
                self.tabs_group.addSubview(&button);
                self.bind(&button, FolderControl::Tab(at));
                if at > 0 {
                    let line = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
                    layered(&line);
                    self.tabs_group.addSubview(&line);
                    separators.push(line);
                }
                tabs.push(button);
            }
            for (at, button) in tabs.iter().enumerate() {
                let tab = folders.tabs.get(at);
                button.setHidden(tab.is_none());
                if let Some(line) = at.checked_sub(1).and_then(|at| separators.get(at)) {
                    line.setHidden(tab.is_none());
                }
                let Some(tab) = tab else {
                    continue;
                };
                let title = NSString::from_str(&tab.title);
                button.label().setStringValue(&title);
                button.setAccessibilityLabel(Some(&title));
                button.setEnabled(tab.enabled);
                let help = tab.help.as_deref().unwrap_or_default();
                button.set_hint(help, help);
            }
        }
        let field = folders.field.as_ref();
        let multiline = field.is_some_and(|field| field.lines > 1);
        self.label.setHidden(field.is_none());
        self.line.set_hidden(field.is_none() || multiline);
        self.area.view().setHidden(!multiline);
        if let Some(field) = field {
            if multiline {
                self.area.set_label(&field.label);
                self.area.set_placeholder(&field.placeholder);
                self.area.set_value(&field.value);
            } else {
                self.line.set_label(&field.label);
                self.line.set_state(TextFieldState {
                    value: field.value.clone(),
                    placeholder: field.placeholder.clone(),
                    editable: true,
                });
            }
        }
        let field_button = field.and_then(|field| field.button.as_ref());
        for (button, spec) in [
            (&self.field_button, field_button),
            (&self.choose, folders.choose.as_ref()),
        ] {
            button.setHidden(spec.is_none());
            if let Some(spec) = spec {
                let title = NSString::from_str(&spec.title);
                button.label().setStringValue(&title);
                button.setAccessibilityLabel(Some(&title));
                button.setEnabled(spec.enabled);
            }
        }
        self.note.setHidden(folders.note.is_none());
        {
            let mut rows = self.rows.borrow_mut();
            while rows.len() < folders.rows.len() {
                let views = self.row_views(rows.len());
                rows.push(views);
            }
            for (at, views) in rows.iter_mut().enumerate() {
                let row = folders.rows.get(at);
                views.fill.setHidden(row.is_none());
                views.title.setHidden(row.is_none());
                views.sub.setHidden(row.is_none_or(|row| row.sub.is_none()));
                views
                    .show
                    .setHidden(row.is_none_or(|row| row.show.is_none()));
                let specs = row.map_or(&[][..], |row| row.buttons.as_slice());
                while views.buttons.len() < specs.len() {
                    let button = PushButton::new(mtm, "");
                    self.host.addSubview(&button);
                    self.bind(
                        &button,
                        FolderControl::RowButton {
                            row: at,
                            button: views.buttons.len(),
                        },
                    );
                    views.buttons.push(button);
                }
                for (index, button) in views.buttons.iter().enumerate() {
                    let spec = specs.get(index);
                    button.setHidden(spec.is_none());
                    if let Some(spec) = spec {
                        let title = NSString::from_str(&spec.title);
                        button.label().setStringValue(&title);
                        button.setAccessibilityLabel(Some(&title));
                        button.setEnabled(spec.enabled);
                    }
                }
                let Some(row) = row else {
                    continue;
                };
                views
                    .fill
                    .setAccessibilityLabel(Some(&NSString::from_str(&row.title)));
                if let Some(show) = &row.show {
                    let label = NSString::from_str(&show.label);
                    views.show.label().setStringValue(&label);
                    views.show.setAccessibilityLabel(Some(&label));
                    let value = NSNumber::new_i32(i32::from(show.on));
                    // SAFETY: значение AX флажка — `NSNumber`, как у `NSButton` с типом
                    // переключателя.
                    unsafe { views.show.setAccessibilityValue(Some(&value)) };
                }
            }
        }
        *self.press.folders.borrow_mut() = Some(folders.clone());
        self.apply_theme();
    }

    pub(crate) fn set_theme(&self, theme: &AppTheme) {
        self.theme.set(*theme);
        self.line.set_theme(theme);
        self.area.set_theme(theme);
        self.apply_theme();
    }

    /// Отдаёт ввод полю формы (`data-autofocus` прототипа). `false` — поля нет.
    pub(crate) fn focus(&self) -> bool {
        let folders = self.press.folders.borrow();
        match folders.as_ref().and_then(|folders| folders.field.as_ref()) {
            Some(field) if field.lines > 1 => self.area.focus(),
            Some(_) => self.line.focus(),
            None => false,
        }
    }

    fn apply_theme(&self) {
        let theme = self.theme.get();
        let colors = &theme.colors;
        let held = self.press.folders.borrow();
        let Some(folders) = held.as_ref() else {
            return;
        };
        // SAFETY: веса шрифта — неизменяемые константы AppKit.
        let (medium, regular) = unsafe { (NSFontWeightMedium, NSFontWeightRegular) };
        let small = NSFont::systemFontOfSize_weight(theme.metrics.font.small, regular);
        let small_on = NSFont::systemFontOfSize_weight(theme.metrics.font.small, medium);
        let caption = NSFont::systemFontOfSize_weight(theme.metrics.font.caption, regular);
        let mono = font::mono(theme.metrics.font.small);
        let set = |field: &NSTextField, text: &str, font: &NSFont, color| {
            let color = layer::ns_color(color);
            field.setFont(Some(font));
            field.setTextColor(Some(&color));
            field.setAttributedStringValue(&style::typeset_text(text, font, &color, 0.0));
        };
        without_actions(|| {
            if let Some(fill) = self.tabs_group.layer() {
                layer::set_fill(&fill, colors.chrome);
                layer::set_line(&fill, Some((colors.line, theme.metrics.line)));
                layer::set_radius(&fill, theme.metrics.radius.control);
            }
            for line in self.separators.borrow().iter() {
                if let Some(fill) = line.layer() {
                    layer::set_fill(&fill, colors.line);
                }
            }
        });
        for (button, tab) in self.tabs.borrow().iter().zip(&folders.tabs) {
            // `.seg-i.on`: фон `chrome-hi`, подпись `text` весом 500; иначе `text-3`.
            let (font, color) = if tab.on {
                (&small_on, colors.text)
            } else {
                (&small, colors.text_3)
            };
            set(button.label(), &tab.title, font, color);
            if let Some(fill) = button.layer() {
                without_actions(|| layer::set_radius(&fill, 0.0));
            }
            // `.seg-i:hover`: под указателем фон `chrome-hi` и подпись `text`.
            button.track_tones(pointer::seg_i(colors, tab.on));
        }
        // `.form-l`: `t-sm` весом 500 цветом `text-2` строкой тела.
        let label_ink = layer::ns_color(colors.text_2);
        self.label.setFont(Some(&small_on));
        self.label.setTextColor(Some(&label_ink));
        self.label.setAttributedStringValue(&lined_text(
            folders
                .field
                .as_ref()
                .map_or("", |field| field.label.as_str()),
            &small_on,
            &label_ink,
            theme.metrics.line_height.body,
            NSTextAlignment::Natural,
        ));
        // `.add-note`: `t-sm` цветом `text-2` строками `lh-sm`.
        self.note.setFont(Some(&small));
        self.note.setTextColor(Some(&label_ink));
        self.note.setAttributedStringValue(&lined_text(
            folders.note.as_deref().unwrap_or_default(),
            &small,
            &label_ink,
            theme.metrics.line_height.small,
            NSTextAlignment::Natural,
        ));
        let paint = |button: &PushButton, size: ButtonSize| {
            let paint = button_paint(
                ButtonKind::Plain,
                ButtonPress::Rest,
                button.isEnabled(),
                colors.surface,
                colors,
            );
            button.apply_sized(&paint, &theme, size);
            button.track_pointer_sized(ButtonKind::Plain, size, colors.surface, &theme);
        };
        paint(&self.field_button, ButtonSize::Regular);
        paint(&self.choose, ButtonSize::Small);
        for (views, row) in self.rows.borrow().iter().zip(&folders.rows) {
            // `.row-t.mono` — моноширинный `t-sm` цветом `text`, `.row-s` — `t-cap` цветом `text-3`.
            set(&views.title, &row.title, &mono, colors.text);
            set(
                &views.sub,
                row.sub.as_deref().unwrap_or_default(),
                &caption,
                colors.text_3,
            );
            for button in views.buttons.iter().take(row.buttons.len()) {
                paint(button, ButtonSize::Small);
            }
            if let Some(show) = &row.show {
                // `.scan-show`: `t-sm` цветом `text-2` без подложки кнопки.
                set(views.show.label(), &show.label, &small, colors.text_2);
                if let Some(fill) = views.show.layer() {
                    without_actions(|| {
                        fill.setBackgroundColor(None);
                        layer::set_line(&fill, None);
                    });
                }
                let state = if show.on {
                    CheckState::On
                } else {
                    CheckState::Off
                };
                views.check.set_state(state, colors);
            }
        }
        drop(held);
        self.place();
    }

    fn spec(&self, width: f64) -> SheetFoldersSpec {
        let theme = self.theme.get();
        let folders = self.press.folders.borrow();
        let empty = SheetFolders {
            tabs: Vec::new(),
            field: None,
            choose: None,
            note: None,
            rows: Vec::new(),
        };
        let folders = folders.as_ref().unwrap_or(&empty);
        let small =
            |button: &PushButton| small_width(ButtonKind::Plain, button.title_size().width, &[]);
        let rows = self.rows.borrow();
        SheetFoldersSpec {
            tabs: self
                .tabs
                .borrow()
                .iter()
                .take(folders.tabs.len())
                .map(|button| typeset(button.label()))
                .collect(),
            label_line: theme.metrics.line_height.body,
            field: folders.field.as_ref().map(|field| {
                if field.lines > 1 {
                    text_area_height(&theme, field.lines)
                } else {
                    preferred_height(&theme)
                }
            }),
            field_area: folders.field.as_ref().is_some_and(|field| field.lines > 1),
            field_button: folders
                .field
                .as_ref()
                .and_then(|field| field.button.as_ref())
                .map(|_| {
                    button_width(
                        ButtonKind::Plain,
                        self.field_button.title_size().width,
                        None,
                    )
                }),
            choose: folders.choose.as_ref().map(|_| small(&self.choose)),
            note: folders
                .note
                .as_ref()
                .map(|_| style::wrapped_height(&self.note, width + 2.0 * style::LABEL_INSET)),
            row: theme.metrics.row,
            rows: folders
                .rows
                .iter()
                .zip(rows.iter())
                .map(|(row, views)| SheetFolderRowSpec {
                    text: theme.metrics.line_height.body
                        + row
                            .sub
                            .as_ref()
                            .map_or(0.0, |_| theme.metrics.line_height.caption),
                    buttons: views
                        .buttons
                        .iter()
                        .take(row.buttons.len())
                        .map(|button| small(button))
                        .collect(),
                    show: row.show.as_ref().map(|_| typeset(views.show.label())),
                })
                .collect(),
        }
    }

    /// Высота формы шириной `width`.
    pub(crate) fn height(&self, width: f64) -> f64 {
        sheet_folders_layout(width, &self.spec(width)).height
    }

    /// Ставит части формы во всю ширину хоста.
    pub(crate) fn place(&self) {
        let theme = self.theme.get();
        let width = self.host.frame().size.width;
        let frames = sheet_folders_layout(width, &self.spec(width));
        let host: &NSView = &self.host;
        let aligned = |frame: Frame| {
            host.backingAlignedRect_options(
                frame.rect(),
                objc2_foundation::NSAlignmentOptions::AlignAllEdgesNearest,
            )
        };
        without_actions(|| {
            if let Some((group, cells)) = &frames.tabs {
                self.tabs_group.setFrame(aligned(*group));
                let separators = self.separators.borrow();
                for (at, (button, cell)) in self.tabs.borrow().iter().zip(cells).enumerate() {
                    button.setFrame(cell.rect());
                    let label = Frame::new(SEGMENT_PAD, 0.0, typeset(button.label()), cell.height);
                    button.label().setFrame(style::label_field_rect(
                        button,
                        centered(button.label(), label),
                    ));
                    if let Some(line) = at.checked_sub(1).and_then(|at| separators.get(at)) {
                        line.setFrame(
                            Frame::new(
                                cell.x - SEGMENT_BORDER,
                                cell.y,
                                SEGMENT_BORDER,
                                cell.height,
                            )
                            .rect(),
                        );
                    }
                }
            }
            if let Some(label) = frames.label {
                self.label.setFrame(style::label_field_rect(host, label));
            }
            if let Some(field) = frames.field {
                self.line.ns_view().setFrame(field.rect());
                self.area.view().setFrame(field.rect());
                self.area.place();
            }
            if let Some(frame) = frames.field_button {
                self.field_button.setFrame(aligned(frame));
                self.field_button
                    .place_label(self.field_button.title_size());
            }
            if let Some(frame) = frames.choose {
                self.choose.setFrame(aligned(frame));
                place_small(
                    &self.choose,
                    ButtonKind::Plain,
                    self.choose.title_size(),
                    &[],
                );
            }
            if let Some(note) = frames.note {
                self.note.setFrame(style::label_field_rect(host, note));
            }
            let caption = theme.metrics.line_height.caption;
            let folders = self.press.folders.borrow();
            let specs = folders
                .as_ref()
                .map_or(&[][..], |folders| folders.rows.as_slice());
            for ((views, row), placed) in self.rows.borrow().iter().zip(specs).zip(&frames.rows) {
                views.fill.setFrame(placed.row.rect());
                let (title, sub) = folder_row_text(
                    placed,
                    theme.metrics.line_height.body,
                    row.sub.as_ref().map(|_| caption),
                );
                views.title.setFrame(style::label_field_rect(host, title));
                if let Some(sub) = sub {
                    views.sub.setFrame(style::label_field_rect(host, sub));
                }
                for (button, frame) in views.buttons.iter().zip(&placed.buttons) {
                    button.setFrame(aligned(*frame));
                    place_small(button, ButtonKind::Plain, button.title_size(), &[]);
                }
                if let Some((check, text)) = placed.show {
                    let whole =
                        Frame::new(check.x, text.y, text.x + text.width - check.x, text.height);
                    views.show.setFrame(aligned(whole));
                    views.check.place(0.0, (whole.height - CHECK_SIDE) / 2.0);
                    let label = Frame::new(CHECK_SIDE + CHECK_GAP, 0.0, text.width, whole.height);
                    views.show.label().setFrame(style::label_field_rect(
                        &views.show,
                        centered(views.show.label(), label),
                    ));
                }
            }
        });
    }

    /// Узлы формы для `ui.inspect` внутри содержимого тела `parent` с ключами
    /// [`folders_keys`]: id узлов строк несут id строки, ключи — номер по порядку.
    pub(crate) fn inspect(&self, parent: &str) -> Vec<InspectNode> {
        let folders = self.press.folders.borrow();
        let Some(folders) = folders.as_ref() else {
            return Vec::new();
        };
        let base = format!("{parent}.folders");
        let mut nodes = Vec::new();
        let label = |id: &str, owner: &str, field: &NSTextField| {
            inspect::typeset_node(id, "Label", owner, field).with_ck(id.to_owned())
        };
        let button_node = |id: &str, owner: &str, button: &PushButton| {
            inspect::node(
                id,
                "Button",
                Some(owner),
                button,
                Some(button.isEnabled()),
                None,
            )
            .with_ck(id.to_owned())
        };
        if !folders.tabs.is_empty() {
            let group = format!("{base}.tabs");
            nodes.push(
                inspect::node(
                    &group,
                    "Segments",
                    Some(parent),
                    &self.tabs_group,
                    None,
                    None,
                )
                .with_ck(group.clone()),
            );
            let separators = self.separators.borrow();
            for (at, (button, tab)) in self.tabs.borrow().iter().zip(&folders.tabs).enumerate() {
                let id = format!("{group}.{}", at + 1);
                let mut node = inspect::node(
                    &id,
                    "Segment",
                    Some(&group),
                    button,
                    Some(button.isEnabled()),
                    None,
                );
                node.facts.selected = Some(tab.on);
                node.facts.help = tab.help.clone();
                if let Some(line) = at.checked_sub(1).and_then(|at| separators.get(at)) {
                    node.facts.frame.x -= SEGMENT_BORDER;
                    node.facts.frame.width += SEGMENT_BORDER;
                    node = node.with_line(line, style::Side::Left);
                }
                nodes.push(node.with_ck(id.clone()));
                nodes.push(label(&format!("{id}.label"), &id, button.label()));
            }
        }
        if let Some(field) = &folders.field {
            nodes.push(label(&format!("{base}.label"), parent, &self.label));
            let id = format!("{base}.field");
            if field.lines > 1 {
                nodes.push(self.area.inspect(&id, Some(parent)).with_ck(id.clone()));
            } else {
                nodes.extend(
                    self.line
                        .inspect(&id, Some(parent))
                        .into_iter()
                        .map(|node| {
                            if node.id == id {
                                node.with_ck(id.clone())
                            } else {
                                node
                            }
                        }),
                );
            }
            if field.button.is_some() {
                let button = format!("{id}.button");
                nodes.push(button_node(&button, parent, &self.field_button));
                nodes.push(label(
                    &format!("{button}.label"),
                    &button,
                    self.field_button.label(),
                ));
            }
        }
        if folders.choose.is_some() {
            let id = format!("{base}.choose");
            nodes.push(button_node(&id, parent, &self.choose));
            nodes.push(label(&format!("{id}.label"), &id, self.choose.label()));
        }
        if folders.note.is_some() {
            let id = format!("{base}.note");
            nodes.push(
                inspect::typeset_node(&id, "SheetNote", parent, &self.note).with_ck(id.clone()),
            );
        }
        for (index, (views, row)) in self.rows.borrow().iter().zip(&folders.rows).enumerate() {
            let id = format!("{base}.row.{}", row.id);
            let ck = format!("{base}.row.{}", index + 1);
            let mut node = inspect::node(&id, "SheetRow", Some(parent), &views.fill, None, None)
                .with_ck(ck.clone());
            node.facts.label = Some(row.title.clone());
            nodes.push(node);
            nodes.push(
                inspect::typeset_node(&format!("{id}.title"), "Label", &id, &views.title)
                    .with_ck(format!("{ck}.label")),
            );
            if row.sub.is_some() {
                nodes.push(
                    inspect::typeset_node(&format!("{id}.sub"), "Label", &id, &views.sub)
                        .with_ck(format!("{ck}.sub")),
                );
            }
            for (k, button) in views.buttons.iter().take(row.buttons.len()).enumerate() {
                let button_id = format!("{id}.button.{}", k + 1);
                let button_ck = format!("{ck}.button.{}", k + 1);
                nodes.push(
                    inspect::node(
                        &button_id,
                        "Button",
                        Some(&id),
                        button,
                        Some(button.isEnabled()),
                        None,
                    )
                    .with_ck(button_ck.clone()),
                );
                nodes.push(
                    inspect::typeset_node(
                        &format!("{button_id}.label"),
                        "Label",
                        &button_id,
                        button.label(),
                    )
                    .with_ck(format!("{button_ck}.label")),
                );
            }
            if let Some(show) = &row.show {
                let show_id = format!("{id}.show");
                let show_ck = format!("{ck}.show");
                // Галочка стоит рядом со строкой, а не в ней (`.scan-row`): её предок — содержимое.
                let mut node = inspect::node(
                    &show_id,
                    "SheetShow",
                    Some(parent),
                    &views.show,
                    Some(true),
                    None,
                );
                node.facts.selected = Some(show.on);
                nodes.push(node.with_ck(show_ck.clone()));
                nodes.push(
                    views
                        .check
                        .node(&format!("{show_id}.check"), &show_id)
                        .with_ck(format!("{show_ck}.check")),
                );
                nodes.push(
                    inspect::typeset_node(
                        &format!("{show_id}.label"),
                        "Label",
                        &show_id,
                        views.show.label(),
                    )
                    .with_ck(format!("{show_ck}.label")),
                );
            }
        }
        nodes
    }
}

impl Drop for SheetFoldersView {
    fn drop(&mut self) {
        self.targets.borrow_mut().run();
    }
}

/// Ширина набора поля со всеми его атрибутами.
fn typeset(field: &NSTextField) -> f64 {
    if field.stringValue().length() == 0 {
        0.0
    } else {
        objc2_app_kit::NSAttributedStringNSStringDrawing::size(&*field.attributedStringValue())
            .width
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> SheetFoldersSpec {
        SheetFoldersSpec {
            tabs: vec![36.0, 80.0, 90.0],
            label_line: 18.0,
            field: Some(68.0),
            field_area: true,
            field_button: None,
            choose: None,
            note: None,
            row: 30.0,
            rows: Vec::new(),
        }
    }

    fn folders(tabs: bool, field: bool) -> SheetFolders {
        SheetFolders {
            tabs: if tabs {
                vec![SheetTab {
                    title: "Папки".to_owned(),
                    on: true,
                    enabled: true,
                    help: None,
                }]
            } else {
                Vec::new()
            },
            field: field.then(|| SheetFolderField {
                label: "Папки, по одной на строку".to_owned(),
                value: String::new(),
                placeholder: "~/src/my-project".to_owned(),
                lines: 3,
                button: None,
            }),
            choose: None,
            note: None,
            rows: Vec::new(),
        }
    }

    /// Верхнее поле первой части уходит за край содержимого: у вкладок 2, у подписи 10.
    #[test]
    fn lead_is_the_margin_of_the_first_part() {
        assert_eq!(folders(true, true).lead(), 2.0);
        assert_eq!(folders(false, true).lead(), 10.0);
        assert_eq!(folders(false, false).lead(), 0.0);
    }

    /// «Папки»: сегменты высотой 22 в рамке 1, ниже на 10 подпись (её поле схлопнуто), поле во
    /// всю ширину через 4, под многострочным полем — строчная коробка 4.
    #[test]
    fn tabs_label_and_field_stack_by_the_css_of_the_prototype() {
        let frames = sheet_folders_layout(552.0, &spec());
        let (group, items) = frames.tabs.expect("вкладки");
        assert_eq!(group.y, 0.0);
        assert_eq!(group.height, 24.0);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0], Frame::new(1.0, 1.0, 54.0, 22.0));
        assert_eq!(frames.label, Some(Frame::new(0.0, 34.0, 552.0, 18.0)));
        assert_eq!(frames.field, Some(Frame::new(0.0, 56.0, 552.0, 68.0)));
        assert_eq!(frames.field_button, None);
        assert_eq!(frames.height, 128.0);
    }

    /// «Найти в папке»: кнопка обычной высоты справа от поля через 8, обе у верха строки.
    #[test]
    fn find_button_sits_right_of_the_field() {
        let mut spec = spec();
        spec.field = Some(32.0);
        spec.field_area = false;
        spec.field_button = Some(60.0);
        spec.note = Some(18.0);
        let frames = sheet_folders_layout(552.0, &spec);
        assert_eq!(frames.field, Some(Frame::new(0.0, 56.0, 484.0, 32.0)));
        assert_eq!(
            frames.field_button,
            Some(Frame::new(492.0, 56.0, 60.0, 26.0))
        );
        assert_eq!(frames.note, Some(Frame::new(0.0, 96.0, 552.0, 18.0)));
        assert_eq!(frames.height, 114.0);
    }

    /// Выбор папок — малая кнопка через 8 под строчной коробкой поля; список — через 10, строки без
    /// полей по краям на 4, малые кнопки у правого края через 6, по середине строки.
    #[test]
    fn rows_carry_small_buttons_at_the_right_edge() {
        let mut spec = spec();
        spec.choose = Some(110.0);
        spec.rows = vec![
            SheetFolderRowSpec {
                text: 32.0,
                buttons: vec![80.0, 110.0],
                show: None,
            },
            SheetFolderRowSpec {
                text: 18.0,
                buttons: Vec::new(),
                show: None,
            },
        ];
        let frames = sheet_folders_layout(552.0, &spec);
        assert_eq!(frames.choose, Some(Frame::new(0.0, 136.0, 110.0, 22.0)));
        let first = &frames.rows[0];
        assert_eq!(first.row, Frame::new(4.0, 168.0, 544.0, 36.0));
        assert_eq!(
            first.buttons,
            vec![
                Frame::new(344.0, 175.0, 80.0, 22.0),
                Frame::new(430.0, 175.0, 110.0, 22.0),
            ]
        );
        assert_eq!(frames.rows[1].row, Frame::new(4.0, 204.0, 544.0, 30.0));
        assert_eq!(frames.height, 234.0);
    }

    /// Итоги поиска без вкладок и поля: список с самого верха, галочка «Показать слева» справа
    /// от строки через 8, её подпись через 6; подпись — строка 18 по середине строки.
    #[test]
    fn show_check_follows_the_row() {
        let spec = SheetFoldersSpec {
            tabs: Vec::new(),
            label_line: 18.0,
            field: None,
            field_area: false,
            field_button: None,
            choose: None,
            note: None,
            row: 30.0,
            rows: vec![SheetFolderRowSpec {
                text: 32.0,
                buttons: Vec::new(),
                show: Some(100.0),
            }],
        };
        let frames = sheet_folders_layout(552.0, &spec);
        let row = &frames.rows[0];
        assert_eq!(row.row, Frame::new(4.0, 0.0, 416.0, 36.0));
        assert_eq!(
            row.show,
            Some((
                Frame::new(432.0, 11.0, 14.0, 14.0),
                Frame::new(452.0, 9.0, 100.0, 18.0),
            ))
        );
        assert_eq!(frames.height, 36.0);
    }

    fn button(title: &str, enabled: bool) -> SheetFormButton {
        SheetFormButton {
            title: title.to_owned(),
            enabled,
        }
    }

    /// Форма «Найти в папке» с итогами: три вкладки (вторая недоступна), поле с «Найти», выбор
    /// папок недоступен, строка находки с галочкой и строка занятого корня с двумя кнопками.
    fn scan_form() -> SheetFolders {
        let tab = |title: &str, on, enabled| SheetTab {
            title: title.to_owned(),
            on,
            enabled,
            help: (!enabled).then(|| "Клонирование по URL пока не поддерживается".to_owned()),
        };
        SheetFolders {
            tabs: vec![
                tab("Папки", false, true),
                tab("Клонировать", false, false),
                tab("Найти в папке", true, true),
            ],
            field: Some(SheetFolderField {
                label: "Папка".to_owned(),
                value: "~/src".to_owned(),
                placeholder: String::new(),
                lines: 1,
                button: Some(button("Найти", true)),
            }),
            choose: Some(button("Выбрать папки…", false)),
            note: Some("Найдено: 2 репозитория".to_owned()),
            rows: vec![
                SheetFolderRow {
                    id: "/src/a".to_owned(),
                    title: "/src/a".to_owned(),
                    sub: Some("Будет добавлен как «a»".to_owned()),
                    buttons: Vec::new(),
                    show: Some(SheetShow {
                        label: "Показать слева".to_owned(),
                        on: false,
                    }),
                },
                SheetFolderRow {
                    id: "/src/b".to_owned(),
                    title: "/src/b".to_owned(),
                    sub: None,
                    buttons: vec![button("Открыть там", true), button("Перенести сюда", false)],
                    show: None,
                },
            ],
        }
    }

    /// Нажатие разбирается по составу: текущая и недоступная вкладки, недоступные кнопки и части,
    /// которых нет, намерения не дают; строки называются своим id.
    #[test]
    fn presses_resolve_to_intents_by_the_current_form() {
        let form = scan_form();
        let intent = |control| folders_intent(&form, control);
        assert_eq!(intent(FolderControl::Tab(0)), Some(SheetFormIntent::Tab(0)));
        assert_eq!(intent(FolderControl::Tab(1)), None, "недоступная");
        assert_eq!(intent(FolderControl::Tab(2)), None, "текущая");
        assert_eq!(intent(FolderControl::Tab(3)), None);
        assert_eq!(
            intent(FolderControl::FieldButton),
            Some(SheetFormIntent::FieldButton)
        );
        assert_eq!(intent(FolderControl::Choose), None, "недоступная");
        assert_eq!(
            intent(FolderControl::RowButton { row: 1, button: 0 }),
            Some(SheetFormIntent::RowButton {
                row: "/src/b".to_owned(),
                button: 0,
            })
        );
        assert_eq!(intent(FolderControl::RowButton { row: 1, button: 1 }), None);
        assert_eq!(intent(FolderControl::RowButton { row: 0, button: 0 }), None);
        assert_eq!(
            intent(FolderControl::Show(0)),
            Some(SheetFormIntent::Show {
                row: "/src/a".to_owned()
            })
        );
        assert_eq!(intent(FolderControl::Show(1)), None, "строка без галочки");
        assert_eq!(intent(FolderControl::Show(2)), None);
        let mut bare = form.clone();
        bare.field = None;
        bare.choose = Some(button("Выбрать папки…", true));
        assert_eq!(folders_intent(&bare, FolderControl::FieldButton), None);
        assert_eq!(
            folders_intent(&bare, FolderControl::Choose),
            Some(SheetFormIntent::Choose)
        );
    }

    /// Название и подпись — от поля строки 8 до кнопок через 8 (`.row { gap: 8px }`), набор по
    /// середине высоты; строка без кнопок — до поля справа, без подписи — одна строка.
    #[test]
    fn row_text_runs_up_to_the_buttons() {
        let frames = SheetFolderRowFrames {
            row: Frame::new(4.0, 164.0, 544.0, 37.0),
            buttons: vec![
                Frame::new(344.0, 171.5, 80.0, 22.0),
                Frame::new(430.0, 171.5, 110.0, 22.0),
            ],
            show: None,
        };
        let (title, sub) = folder_row_text(&frames, 18.0, Some(15.0));
        assert_eq!(title, Frame::new(12.0, 166.0, 324.0, 18.0));
        assert_eq!(sub, Some(Frame::new(12.0, 184.0, 324.0, 15.0)));
        let bare = SheetFolderRowFrames {
            row: Frame::new(4.0, 0.0, 416.0, 30.0),
            buttons: Vec::new(),
            show: None,
        };
        let (title, sub) = folder_row_text(&bare, 18.0, None);
        assert_eq!(title, Frame::new(12.0, 6.0, 400.0, 18.0));
        assert_eq!(sub, None);
    }

    /// Ключи сверки идут по порядку частей; строки нумеруются по порядку, а не по id.
    #[test]
    fn keys_follow_the_parts_and_number_the_rows() {
        let keys = folders_keys("projects.add.body.content", &scan_form());
        let base = "projects.add.body.content.folders";
        let expected: Vec<String> = [
            "tabs",
            "tabs.1",
            "tabs.1.label",
            "tabs.2",
            "tabs.2.label",
            "tabs.3",
            "tabs.3.label",
            "label",
            "field",
            "field.button",
            "field.button.label",
            "choose",
            "choose.label",
            "note",
            "row.1",
            "row.1.label",
            "row.1.sub",
            "row.1.show",
            "row.1.show.check",
            "row.1.show.label",
            "row.2",
            "row.2.label",
            "row.2.button.1",
            "row.2.button.1.label",
            "row.2.button.2",
            "row.2.button.2.label",
        ]
        .iter()
        .map(|key| format!("{base}.{key}"))
        .collect();
        assert_eq!(keys, expected);
    }
}
