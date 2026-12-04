//! Форма в теле sheet — разметка форм воркспейса и рабочей области прототипа (`S.wsNew`,
//! `S.wsEdit`, `S.newWorkbench`): подпись `.form-l`, поле `.field`, подпись и выборы `.opt` под
//! полем, строка порядка с клавишей `kbd` и малыми кнопками `.btn.small`, примечание `.add-note`. Чистая часть — раскладка [`sheet_form_layout`], вид — [`SheetFormView`]
//! в содержимом тела sheet.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSControl, NSFont, NSFontWeightMedium, NSFontWeightRegular, NSTextAlignment,
    NSTextField, NSView,
};
use objc2_foundation::NSString;
use shellio_theme::AppTheme;

use crate::app::App;
use crate::button::{
    ButtonKind, ButtonPress, ButtonSize, PushButton, SMALL_BUTTON_HEIGHT, button_paint,
};
use crate::chrome_bar::Frame;
use crate::components::text_field::{TextField, TextFieldIntent, TextFieldState, preferred_height};
use crate::crumb_bar::{place_small, small_width};
use crate::inspect::{self, InspectNode};
use crate::key_badge::{KEY_SIZE, KeyBadge};
use crate::layer;
use crate::own::{Callback, Detach, bind_target};
use crate::panel_stub::lined_text;
use crate::piece::place;
use crate::sheet_rows::SheetPart;
use crate::status_line::key_badges;
use crate::style;

/// Подпись поля (`.form-l { margin: 10px 0 4px }`).
const LABEL_TOP: f64 = 10.0;
const LABEL_BOTTOM: f64 = 4.0;
/// Промежуток клавиши и кнопок строки порядка (`gap: 6px`).
const ROW_GAP: f64 = 6.0;
/// Примечание под полями (`.add-note { margin-top: 8px }`).
const NOTE_TOP: f64 = 8.0;
/// Верхнее поле первой подписи: оно схлопывается за край содержимого тела sheet, и содержимое
/// начинается ниже на него.
pub(crate) const FORM_LEAD: f64 = LABEL_TOP;

/// Малая кнопка строки порядка.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetFormButton {
    pub title: String,
    pub enabled: bool,
}

/// Строка порядка: подпись, клавиша номера записью keymap и кнопки «Выше» и «Ниже».
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetFormOrder {
    pub label: String,
    pub key: String,
    pub up: SheetFormButton,
    pub down: SheetFormButton,
}

/// Подпись и выборы под полем. Выборы рисуют и нажимают строки тела sheet
/// ([`crate::SheetPart`]) в месте, которое им отводит раскладка формы.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetFormChoices {
    pub label: String,
    pub parts: Vec<SheetPart>,
}

/// Форма тела sheet: поле с подписью, выборы, строка порядка и примечание.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetForm {
    pub label: String,
    /// Значение поля у владельца. Поле его не перебивает, пока оно совпадает с введённым.
    pub value: String,
    pub placeholder: String,
    pub choices: Option<SheetFormChoices>,
    pub order: Option<SheetFormOrder>,
    pub note: Option<String>,
}

/// Намерение формы тела sheet: формы воркспейса и формы папок.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SheetFormIntent {
    /// Текст поля изменён: новое значение.
    Changed(String),
    /// «Выше».
    Up,
    /// «Ниже».
    Down,
    /// Вкладка формы папок по номеру.
    Tab(usize),
    /// Кнопка справа от поля формы папок.
    FieldButton,
    /// Кнопка выбора папок.
    Choose,
    /// Малая кнопка `button` (номер слева направо) строки с id `row`.
    RowButton { row: String, button: usize },
    /// Галочка строки с id `row`.
    Show { row: String },
}

/// Измеренные части формы.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetFormSpec {
    /// Высота строки подписи.
    pub label_line: f64,
    /// Высота поля.
    pub field: f64,
    /// Высота выборов; `None` — выборов нет.
    pub choices: Option<f64>,
    /// Ширины клавиши, «Выше» и «Ниже»; `None` — строки порядка нет.
    pub order: Option<[f64; 3]>,
    /// Высота набора примечания; `None` — примечания нет.
    pub note: Option<f64>,
}

/// Кадры частей формы в содержимом тела, начало сверху слева.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetFormLayout {
    pub label: Frame,
    pub field: Frame,
    /// Подпись выборов и их место.
    pub choices: Option<(Frame, Frame)>,
    pub order_label: Option<Frame>,
    /// Клавиша, «Выше» и «Ниже».
    pub order: Option<[Frame; 3]>,
    pub note: Option<Frame>,
    pub height: f64,
}

/// Раскладка формы шириной `width`: подпись, поле во всю ширину, подпись и выборы, подпись и строка порядка
/// (`display: flex; align-items: center; gap: 6px`), примечание. Верхнее поле первой подписи —
/// [`FORM_LEAD`] вне формы.
#[must_use]
pub fn sheet_form_layout(width: f64, spec: &SheetFormSpec) -> SheetFormLayout {
    let width = width.max(0.0);
    let mut y = 0.0;
    let label = Frame::new(0.0, y, width, spec.label_line);
    y += spec.label_line + LABEL_BOTTOM;
    let field = Frame::new(0.0, y, width, spec.field);
    y += spec.field;
    let choices = spec.choices.map(|height| {
        y += LABEL_TOP;
        let label = Frame::new(0.0, y, width, spec.label_line);
        y += spec.label_line + LABEL_BOTTOM;
        let place = Frame::new(0.0, y, width, height);
        y += height;
        (label, place)
    });
    let (order_label, order) = match spec.order {
        Some([key, up, down]) => {
            y += LABEL_TOP;
            let order_label = Frame::new(0.0, y, width, spec.label_line);
            y += spec.label_line + LABEL_BOTTOM;
            let row = SMALL_BUTTON_HEIGHT.max(KEY_SIZE);
            let key_frame = Frame::new(0.0, y + (row - KEY_SIZE) / 2.0, key, KEY_SIZE);
            let button_y = y + (row - SMALL_BUTTON_HEIGHT) / 2.0;
            let up_frame = Frame::new(key + ROW_GAP, button_y, up, SMALL_BUTTON_HEIGHT);
            let down_frame = Frame::new(
                up_frame.x + up + ROW_GAP,
                button_y,
                down,
                SMALL_BUTTON_HEIGHT,
            );
            y += row;
            (Some(order_label), Some([key_frame, up_frame, down_frame]))
        }
        None => (None, None),
    };
    let note = spec.note.map(|note| {
        y += NOTE_TOP;
        let frame = Frame::new(0.0, y, width, note);
        y += note;
        frame
    });
    SheetFormLayout {
        label,
        field,
        choices,
        order_label,
        order,
        note,
        height: y,
    }
}

/// Форма на главном потоке в своём виде-хосте с перевёрнутой осью. Виды строятся один раз,
/// состав меняет [`SheetFormView::set_form`]: поле не пересоздаётся и каретку не теряет.
pub(crate) struct SheetFormView {
    host: Retained<NSView>,
    targets: RefCell<Detach>,
    field: TextField,
    label: Retained<NSTextField>,
    choices_label: Retained<NSTextField>,
    order_label: Retained<NSTextField>,
    key: RefCell<Option<KeyBadge>>,
    up: Retained<PushButton>,
    down: Retained<PushButton>,
    note: Retained<NSTextField>,
    form: RefCell<Option<SheetForm>>,
    theme: Cell<AppTheme>,
}

impl SheetFormView {
    /// `on_intent` получает намерения формы на главном потоке изнутри AppKit и не должен синхронно
    /// трогать sheet.
    pub(crate) fn new(
        app: &App,
        host: Retained<NSView>,
        theme: &AppTheme,
        on_intent: &Rc<Box<dyn Fn(SheetFormIntent)>>,
    ) -> Self {
        let mtm = app.mtm();
        let changed = Callback::new(on_intent, "SheetForm.field");
        // `Enter` и `Esc` поля разбирает слой sheet маршрутизатора: здесь остаётся только ввод.
        let field = TextField::new(app, theme, TextFieldState::default(), "", move |intent| {
            if let TextFieldIntent::Changed(value) = intent {
                changed.call(|on_intent| on_intent(SheetFormIntent::Changed(value)));
            }
        });
        place(&host, field.ns_view(), Frame::new(0.0, 0.0, 0.0, 0.0), None);
        let label = text(mtm, &host);
        let choices_label = text(mtm, &host);
        let order_label = text(mtm, &host);
        let note = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
        host.addSubview(&note);
        let mut targets = Detach::default();
        let mut button = |intent: SheetFormIntent| {
            let button = PushButton::new(mtm, "");
            host.addSubview(&button);
            let callback = Callback::new(on_intent, "SheetForm.order");
            let control: &NSControl = &button;
            bind_target(
                &mut targets,
                mtm,
                control,
                Box::new(move || {
                    let intent = intent.clone();
                    callback.call(|on_intent| on_intent(intent));
                }),
            );
            button
        };
        let up = button(SheetFormIntent::Up);
        let down = button(SheetFormIntent::Down);
        SheetFormView {
            host,
            targets: RefCell::new(targets),
            field,
            label,
            choices_label,
            order_label,
            key: RefCell::new(None),
            up,
            down,
            note,
            form: RefCell::new(None),
            theme: Cell::new(*theme),
        }
    }

    /// Новый состав. Значение поля меняется, только если оно другое: эхо введённого не трогает
    /// каретку.
    pub(crate) fn set_form(&self, form: &SheetForm) {
        if self.form.borrow().as_ref() == Some(form) {
            return;
        }
        let mtm = MainThreadMarker::from(&*self.host);
        self.field.set_label(&form.label);
        self.field.set_state(TextFieldState {
            value: form.value.clone(),
            placeholder: form.placeholder.clone(),
            editable: true,
        });
        self.choices_label.setHidden(form.choices.is_none());
        let order = form.order.as_ref();
        self.order_label.setHidden(order.is_none());
        self.up.setHidden(order.is_none());
        self.down.setHidden(order.is_none());
        self.note.setHidden(form.note.is_none());
        let key_text = order.map(|order| key_badges(std::slice::from_ref(&order.key)));
        let mut key = self.key.borrow_mut();
        let same_key = key.as_ref().map(KeyBadge::text)
            == key_text.as_ref().and_then(|texts| texts.first().cloned());
        if !same_key {
            if let Some(old) = key.take() {
                old.view().removeFromSuperview();
            }
            *key = key_text
                .as_ref()
                .and_then(|texts| texts.first())
                .map(|text| {
                    let badge = KeyBadge::new(mtm, text);
                    self.host.addSubview(badge.view());
                    badge
                });
        }
        if let Some(order) = order {
            for (button, spec) in [(&self.up, &order.up), (&self.down, &order.down)] {
                button
                    .label()
                    .setStringValue(&NSString::from_str(&spec.title));
                button.setAccessibilityLabel(Some(&NSString::from_str(&spec.title)));
                button.setEnabled(spec.enabled);
            }
        }
        drop(key);
        *self.form.borrow_mut() = Some(form.clone());
        self.apply_theme();
    }

    pub(crate) fn set_theme(&self, theme: &AppTheme) {
        self.theme.set(*theme);
        self.field.set_theme(theme);
        self.apply_theme();
    }

    /// Отдаёт ввод полю (`data-autofocus` прототипа).
    pub(crate) fn focus(&self) -> bool {
        self.field.focus()
    }

    fn spec(&self, width: f64, choices: f64) -> SheetFormSpec {
        let theme = self.theme.get();
        let form = self.form.borrow();
        let order = form.as_ref().and_then(|form| form.order.as_ref()).map(|_| {
            let key = self.key.borrow().as_ref().map_or(0.0, KeyBadge::width);
            let button = |button: &PushButton| {
                small_width(ButtonKind::Plain, button.title_size().width, &[])
            };
            [key, button(&self.up), button(&self.down)]
        });
        let note = form
            .as_ref()
            .and_then(|form| form.note.as_ref())
            .map(|_| style::wrapped_height(&self.note, width + 2.0 * style::LABEL_INSET));
        SheetFormSpec {
            label_line: theme.metrics.line_height.body,
            field: preferred_height(&theme),
            choices: form
                .as_ref()
                .and_then(|form| form.choices.as_ref())
                .map(|_| choices),
            order,
            note,
        }
    }

    /// Выборы под полем.
    pub(crate) fn choices(&self) -> Option<Vec<SheetPart>> {
        self.form
            .borrow()
            .as_ref()
            .and_then(|form| form.choices.as_ref())
            .map(|choices| choices.parts.clone())
    }

    /// Высота формы шириной `width` с выборами высотой `choices`.
    pub(crate) fn height(&self, width: f64, choices: f64) -> f64 {
        sheet_form_layout(width, &self.spec(width, choices)).height
    }

    /// Ставит части формы во всю ширину хоста с выборами высотой `choices`; место выборов в
    /// хосте.
    pub(crate) fn place(&self, choices: f64) -> Option<Frame> {
        let width = self.host.frame().size.width;
        let frames = sheet_form_layout(width, &self.spec(width, choices));
        self.label
            .setFrame(style::label_field_rect(&self.host, frames.label));
        self.field.ns_view().setFrame(frames.field.rect());
        if let Some((label, _)) = frames.choices {
            self.choices_label
                .setFrame(style::label_field_rect(&self.host, label));
        }
        if let Some(frame) = frames.order_label {
            self.order_label
                .setFrame(style::label_field_rect(&self.host, frame));
        }
        if let Some([key, up, down]) = frames.order {
            if let Some(badge) = self.key.borrow().as_ref() {
                badge.place(key.x, key.y);
            }
            for (button, frame) in [(&self.up, up), (&self.down, down)] {
                button.setFrame(frame.rect());
                place_small(button, ButtonKind::Plain, button.title_size(), &[]);
            }
        }
        if let Some(note) = frames.note {
            self.note
                .setFrame(style::label_field_rect(&self.host, note));
        }
        frames.choices.map(|(_, place)| place)
    }

    fn apply_theme(&self) {
        let theme = self.theme.get();
        let colors = &theme.colors;
        let form = self.form.borrow();
        let Some(form) = form.as_ref() else {
            return;
        };
        // SAFETY: веса шрифта — неизменяемые константы AppKit.
        let (medium, regular) = unsafe { (NSFontWeightMedium, NSFontWeightRegular) };
        let label_font = NSFont::systemFontOfSize_weight(theme.metrics.font.small, medium);
        let ink = layer::ns_color(colors.text_2);
        let order_label = form.order.as_ref().map(|order| order.label.as_str());
        let choices_label = form.choices.as_ref().map(|choices| choices.label.as_str());
        for (field, value) in [
            (&self.label, Some(form.label.as_str())),
            (&self.choices_label, choices_label),
            (&self.order_label, order_label),
        ] {
            field.setFont(Some(&label_font));
            field.setTextColor(Some(&ink));
            field.setAttributedStringValue(&lined_text(
                value.unwrap_or_default(),
                &label_font,
                &ink,
                theme.metrics.line_height.body,
                NSTextAlignment::Natural,
            ));
        }
        let small = NSFont::systemFontOfSize_weight(theme.metrics.font.small, regular);
        self.note.setFont(Some(&small));
        self.note.setTextColor(Some(&ink));
        self.note.setAttributedStringValue(&lined_text(
            form.note.as_deref().unwrap_or_default(),
            &small,
            &ink,
            theme.metrics.line_height.small,
            NSTextAlignment::Natural,
        ));
        if let Some(badge) = self.key.borrow().as_ref() {
            badge.apply_theme(colors);
        }
        for button in [&self.up, &self.down] {
            let paint = button_paint(
                ButtonKind::Plain,
                ButtonPress::Rest,
                button.isEnabled(),
                colors.surface,
                colors,
            );
            button.apply_sized(&paint, &theme, ButtonSize::Small);
            button.track_pointer_sized(
                ButtonKind::Plain,
                ButtonSize::Small,
                colors.surface,
                &theme,
            );
        }
    }

    /// Узлы формы для `ui.inspect` внутри содержимого тела `parent`.
    pub(crate) fn inspect(&self, parent: &str) -> Vec<InspectNode> {
        let form = self.form.borrow();
        let Some(form) = form.as_ref() else {
            return Vec::new();
        };
        // Ключи сверки — id узлов: содержимое тела ключует sheet (`data-ck` форм `S.wsNew`,
        // `S.wsEdit` прототипа).
        let mut nodes = Vec::new();
        let label = format!("{parent}.form.label");
        nodes.push(
            inspect::typeset_node(&label, "Label", parent, &self.label).with_ck(label.clone()),
        );
        let field = format!("{parent}.form.field");
        nodes.extend(
            self.field
                .inspect(&field, Some(parent))
                .into_iter()
                .map(|node| {
                    if node.id == field {
                        node.with_ck(field.clone())
                    } else {
                        node
                    }
                }),
        );
        if form.choices.is_some() {
            let label = format!("{parent}.form.choices.label");
            nodes.push(
                inspect::typeset_node(&label, "Label", parent, &self.choices_label)
                    .with_ck(label.clone()),
            );
        }
        if form.order.is_some() {
            let order = format!("{parent}.form.order");
            let order_label = format!("{order}.label");
            nodes.push(
                inspect::typeset_node(&order_label, "Label", parent, &self.order_label)
                    .with_ck(order_label.clone()),
            );
            if let Some(badge) = self.key.borrow().as_ref() {
                let key = format!("{order}.key");
                nodes.push(badge.node(&key, parent).with_ck(key.clone()));
            }
            for (name, button) in [("up", &self.up), ("down", &self.down)] {
                let id = format!("{order}.{name}");
                nodes.push(
                    inspect::node(
                        &id,
                        "Button",
                        Some(parent),
                        button,
                        Some(button.isEnabled()),
                        None,
                    )
                    .with_ck(id.clone()),
                );
                let label = format!("{id}.label");
                nodes.push(
                    inspect::typeset_node(&label, "Label", &id, button.label())
                        .with_ck(label.clone()),
                );
            }
        }
        if form.note.is_some() {
            let note = format!("{parent}.form.note");
            nodes.push(
                inspect::typeset_node(&note, "SheetNote", parent, &self.note).with_ck(note.clone()),
            );
        }
        nodes
    }
}

impl Drop for SheetFormView {
    fn drop(&mut self) {
        self.targets.borrow_mut().run();
    }
}

/// Подпись в одну строку внутри `host`.
fn text(mtm: MainThreadMarker, host: &NSView) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&NSString::from_str(""), mtm);
    host.addSubview(&field);
    field
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(order: bool, note: Option<f64>) -> SheetFormSpec {
        SheetFormSpec {
            label_line: 18.0,
            field: 32.0,
            choices: None,
            order: order.then_some([34.0, 50.0, 48.0]),
            note,
        }
    }

    /// «Новый воркспейс»: подпись с полем 4 снизу (верхнее схлопнуто за край), поле во всю ширину,
    /// без строки порядка.
    #[test]
    fn name_only_form_is_a_label_and_a_field() {
        let frames = sheet_form_layout(382.0, &spec(false, None));
        assert_eq!(frames.label, Frame::new(0.0, 0.0, 382.0, 18.0));
        assert_eq!(frames.field, Frame::new(0.0, 22.0, 382.0, 32.0));
        assert_eq!(frames.choices, None);
        assert_eq!(frames.order_label, None);
        assert_eq!(frames.order, None);
        assert_eq!(frames.note, None);
        assert_eq!(frames.height, 54.0);
    }

    /// «Воркспейс»: вторая подпись, строка порядка высотой малой кнопки с клавишей по середине и
    /// промежутками 6, примечание через 8.
    #[test]
    fn order_row_and_note_follow_the_field() {
        let frames = sheet_form_layout(402.0, &spec(true, Some(32.0)));
        assert_eq!(frames.order_label, Some(Frame::new(0.0, 64.0, 402.0, 18.0)));
        assert_eq!(
            frames.order,
            Some([
                Frame::new(0.0, 88.5, 34.0, 17.0),
                Frame::new(40.0, 86.0, 50.0, 22.0),
                Frame::new(96.0, 86.0, 48.0, 22.0),
            ])
        );
        assert_eq!(frames.note, Some(Frame::new(0.0, 116.0, 402.0, 32.0)));
        assert_eq!(frames.height, 148.0);
    }

    /// «Новая рабочая область»: под полем через 10 подпись выборов, через 4 — их место высотой
    /// выборов.
    #[test]
    fn choices_follow_the_field_under_their_label() {
        let spec = SheetFormSpec {
            choices: Some(224.0),
            ..spec(false, None)
        };
        let frames = sheet_form_layout(442.0, &spec);
        assert_eq!(frames.field, Frame::new(0.0, 22.0, 442.0, 32.0));
        assert_eq!(
            frames.choices,
            Some((
                Frame::new(0.0, 64.0, 442.0, 18.0),
                Frame::new(0.0, 86.0, 442.0, 224.0)
            ))
        );
        assert_eq!(frames.height, 310.0);
    }
}
