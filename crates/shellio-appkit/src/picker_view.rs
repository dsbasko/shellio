//! Вид тела поповера выбора по раскладке [`crate::picker_body_layout`]: поле запроса
//! [`TextField`], строки проектов [`PopoverRows`] в своей видимой области и подвал — линия, строка
//! «Показано 100 из N» с плоской малой кнопкой и ряд малых кнопок. Виды строятся один раз, состав
//! меняет [`PickerBody::set_state`]: поле не пересоздаётся и каретку не теряет.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{NSAccessibility, NSControl, NSFont, NSFontWeightRegular, NSTextField, NSView};
use objc2_foundation::NSString;
use shellio_theme::AppTheme;

use crate::app::App;
use crate::button::{ButtonKind, ButtonPress, ButtonSize, PushButton, button_paint};
use crate::chrome_bar::Frame;
use crate::components::text_field::{TextField, TextFieldIntent, TextFieldState, preferred_height};
use crate::crumb_bar::{place_small, small_width};
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::own::{Callback, Detach, bind_target};
use crate::picker_body::{PickerBodySpec, picker_body_layout, picker_empty_layout};
use crate::popover_rows::{
    PopoverRow, PopoverRows, PopoverRowsIntent, PopoverRowsState, reveal, typeset,
};
use crate::popover_view::{PopoverBox, input_view};
use crate::sheet::focus_cycle;
use crate::style;

/// Малая кнопка подвала.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickerButton {
    pub id: String,
    pub title: String,
    pub enabled: bool,
    /// Почему кнопка недоступна: подсказка под указателем и `accessibilityHelp`.
    pub help: Option<String>,
}

/// Что показывает тело выбора.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PickerBodyState {
    pub query: String,
    pub placeholder: String,
    /// Строки проектов; пусто — текст пустой выдачи `empty`.
    pub rows: Vec<PopoverRow>,
    /// Курсор — номер строки проекта.
    pub cursor: Option<usize>,
    pub empty: String,
    /// Строка «Показано 100 из N»: подпись и кнопка; `None` — выдача в пределе.
    pub more: Option<(String, PickerButton)>,
    pub add: Vec<PickerButton>,
}

/// Намерение тела выбора.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerBodyIntent {
    /// Текст поля изменён: новый запрос.
    Query(String),
    /// Щелчок по строке проекта номер `at`.
    Row(usize),
    /// Кнопка подвала с этим id.
    Button(String),
}

/// Тело выбора на главном потоке.
pub struct PickerBody {
    host: Retained<PopoverBox>,
    targets: RefCell<Detach>,
    field: TextField,
    clip: Retained<PopoverBox>,
    rows: PopoverRows,
    empty: Retained<NSTextField>,
    line: Retained<PopoverBox>,
    more_label: Retained<NSTextField>,
    /// Кнопка строки «Показано 100 из N» и кнопки ряда добавления с их id.
    buttons: RefCell<Vec<(String, Retained<PushButton>)>>,
    state: RefCell<PickerBodyState>,
    theme: Cell<AppTheme>,
    /// Прокрутка списка и её предел: их же меняет колёсико над списком.
    scroll: Rc<Cell<f64>>,
    range: Rc<Cell<f64>>,
    window_height: Cell<f64>,
    on_intent: Rc<Box<dyn Fn(PickerBodyIntent)>>,
}

impl PickerBody {
    /// `on_intent` получает намерения на главном потоке изнутри AppKit и не должен синхронно
    /// трогать тело.
    pub fn new(
        app: &App,
        theme: &AppTheme,
        on_intent: impl Fn(PickerBodyIntent) + 'static,
    ) -> Self {
        let mtm = app.mtm();
        let on_intent: Rc<Box<dyn Fn(PickerBodyIntent)>> = Rc::new(Box::new(on_intent));
        let host = PopoverBox::new(mtm, false);
        let changed = Callback::new(&on_intent, "PickerBody.field");
        // `Enter`, `Esc` и стрелки поля разбирает слой поповера маршрутизатора: здесь только ввод.
        let field = TextField::new(app, theme, TextFieldState::default(), "", move |intent| {
            if let TextFieldIntent::Changed(value) = intent {
                changed.call(|on_intent| on_intent(PickerBodyIntent::Query(value)));
            }
        });
        host.addSubview(field.ns_view());
        let clip = PopoverBox::new(mtm, false);
        host.addSubview(&clip);
        let pressed = Callback::new(&on_intent, "PickerBody.row");
        let rows = PopoverRows::new(app, theme, move |intent| match intent {
            PopoverRowsIntent::Activate(at) => {
                pressed.call(|on_intent| on_intent(PickerBodyIntent::Row(at)));
            }
        });
        clip.addSubview(rows.ns_view());
        let scroll = Rc::new(Cell::new(0.0_f64));
        let range = Rc::new(Cell::new(0.0_f64));
        let list = rows.ns_view().retain();
        let (wheel_scroll, wheel_range) = (Rc::clone(&scroll), Rc::clone(&range));
        clip.set_wheel(move |delta| {
            let offset = (wheel_scroll.get() + delta).clamp(0.0, wheel_range.get().max(0.0));
            wheel_scroll.set(offset);
            let mut frame = list.frame();
            frame.origin.y = -offset;
            without_actions(|| list.setFrame(frame));
        });
        let empty = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        clip.addSubview(&empty);
        let line = PopoverBox::new(mtm, false);
        host.addSubview(&line);
        let more_label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        host.addSubview(&more_label);
        let body = PickerBody {
            host,
            targets: RefCell::new(Detach::default()),
            field,
            clip,
            rows,
            empty,
            line,
            more_label,
            buttons: RefCell::new(Vec::new()),
            state: RefCell::new(PickerBodyState::default()),
            theme: Cell::new(*theme),
            scroll,
            range,
            window_height: Cell::new(0.0),
            on_intent,
        };
        body.apply_theme();
        body
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        &self.host
    }

    pub fn state(&self) -> PickerBodyState {
        self.state.borrow().clone()
    }

    /// Новый состав. Значение поля меняется, только если оно другое: эхо введённого не трогает
    /// каретку. Набор кнопок другого состава строится заново.
    pub fn set_state(&self, state: PickerBodyState) {
        if *self.state.borrow() == state {
            return;
        }
        let mtm = MainThreadMarker::from(&*self.host);
        self.field.set_label(&state.placeholder);
        self.field.set_state(TextFieldState {
            value: state.query.clone(),
            placeholder: state.placeholder.clone(),
            editable: true,
        });
        self.rows.set_state(PopoverRowsState {
            rows: state.rows.clone(),
            cursor: state.cursor,
        });
        self.empty.setStringValue(&NSString::from_str(&state.empty));
        self.empty.setHidden(!state.rows.is_empty());
        self.rows.ns_view().setHidden(state.rows.is_empty());
        self.more_label.setHidden(state.more.is_none());
        if let Some((label, _)) = &state.more {
            self.more_label.setStringValue(&NSString::from_str(label));
        }
        let specs: Vec<&PickerButton> = state
            .more
            .iter()
            .map(|(_, button)| button)
            .chain(&state.add)
            .collect();
        let same_set = {
            let buttons = self.buttons.borrow();
            buttons.len() == specs.len()
                && buttons
                    .iter()
                    .zip(&specs)
                    .all(|((id, _), spec)| *id == spec.id)
        };
        if !same_set {
            self.rebuild_buttons(mtm, &specs);
        }
        for ((_, button), spec) in self.buttons.borrow().iter().zip(&specs) {
            button
                .label()
                .setStringValue(&NSString::from_str(&spec.title));
            button.setAccessibilityLabel(Some(&NSString::from_str(&spec.title)));
            button.setEnabled(spec.enabled);
            match &spec.help {
                Some(help) => button.set_hint(help, help),
                None => {
                    button.setToolTip(None);
                    button.setAccessibilityHelp(None);
                }
            }
        }
        *self.state.borrow_mut() = state;
        self.apply_theme();
    }

    fn rebuild_buttons(&self, mtm: MainThreadMarker, specs: &[&PickerButton]) {
        let mut buttons = self.buttons.borrow_mut();
        for (_, button) in buttons.drain(..) {
            button.removeFromSuperview();
        }
        let mut targets = self.targets.borrow_mut();
        targets.run();
        for spec in specs {
            let button = PushButton::new(mtm, &spec.title);
            self.host.addSubview(&button);
            let callback = Callback::new(&self.on_intent, "PickerBody.button");
            let id = spec.id.clone();
            let control: &NSControl = &button;
            bind_target(
                &mut targets,
                mtm,
                control,
                Box::new(move || {
                    let id = id.clone();
                    callback.call(|on_intent| on_intent(PickerBodyIntent::Button(id)));
                }),
            );
            buttons.push((spec.id.clone(), button));
        }
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        self.theme.set(*theme);
        self.field.set_theme(theme);
        self.rows.set_theme(theme);
        self.apply_theme();
    }

    /// Отдаёт ввод полю запроса (`data-autofocus` прототипа).
    pub fn focus_field(&self) -> bool {
        self.field.focus()
    }

    /// Выделяет текст поля: после переключения галочки следующий ввод заменяет запрос.
    pub fn select_query(&self) {
        self.field.select_all();
    }

    /// Высота тела шириной `width` в окне высотой `window_height` без нижнего поля `.pop-b`.
    pub fn height(&self, width: f64, window_height: f64) -> f64 {
        self.window_height.set(window_height);
        picker_body_layout(width, window_height, &self.spec(width)).height
    }

    fn list_height(&self, width: f64) -> f64 {
        if self.state.borrow().rows.is_empty() {
            let line = self.theme.get().metrics.line_height.small;
            picker_empty_layout(width, line).1
        } else {
            self.rows.content_height()
        }
    }

    fn spec(&self, width: f64) -> PickerBodySpec {
        let theme = self.theme.get();
        let state = self.state.borrow();
        let buttons = self.buttons.borrow();
        let width_of = |kind: ButtonKind, button: &PushButton| {
            small_width(kind, button.title_size().width, &[])
        };
        let mut widths = buttons.iter().map(|(_, button)| button);
        let more = state.more.as_ref().and_then(|_| {
            let button = widths.next()?;
            Some((
                theme.metrics.line_height.small,
                width_of(ButtonKind::Flat, button),
            ))
        });
        let add = widths
            .map(|button| width_of(ButtonKind::Plain, button))
            .collect();
        drop(state);
        PickerBodySpec {
            field: preferred_height(&theme),
            list: self.list_height(width),
            more,
            add,
        }
    }

    /// Ставит части во всю ширину хоста; прокрутка списка остаётся в его пределах.
    pub fn place(&self) {
        let width = self.host.frame().size.width;
        let frames = picker_body_layout(width, self.window_height.get(), &self.spec(width));
        let content = self.list_height(width);
        let max = (content - frames.list.height).max(0.0);
        self.range.set(max);
        let scroll = self.scroll.get().clamp(0.0, max);
        self.scroll.set(scroll);
        without_actions(|| {
            self.field.ns_view().setFrame(frames.field.rect());
            self.clip.setFrame(frames.list.rect());
            self.rows
                .ns_view()
                .setFrame(Frame::new(0.0, -scroll, width, content).rect());
            let line = self.theme.get().metrics.line_height.small;
            let (empty, _) = picker_empty_layout(width, line);
            self.empty
                .setFrame(style::label_field_rect(&self.clip, empty));
            self.line.setFrame(frames.line.rect());
            if let Some(label) = frames.more_label {
                // Подпись — строчный элемент: ширина набора, не шире места.
                let width = typeset(&self.more_label).min(label.width);
                let label = Frame::new(label.x, label.y, width, label.height);
                self.more_label
                    .setFrame(style::label_field_rect(&self.host, label));
            }
            let has_more = self.state.borrow().more.is_some();
            let mut frames_iter = frames.more_button.into_iter().chain(frames.add);
            for (at, (_, button)) in self.buttons.borrow().iter().enumerate() {
                let Some(frame) = frames_iter.next() else {
                    break;
                };
                let kind = if has_more && at == 0 {
                    ButtonKind::Flat
                } else {
                    ButtonKind::Plain
                };
                button.setFrame(frame.rect());
                place_small(button, kind, button.title_size(), &[]);
            }
        });
    }

    /// Прокручивает список так, чтобы строка под курсором была видна, ближайшим сдвигом.
    pub fn reveal_cursor(&self) {
        let Some(row) = self.rows.cursor_frame() else {
            return;
        };
        let visible = self.clip.frame().size.height;
        self.scroll.set(reveal(self.scroll.get(), visible, row));
        self.place();
    }

    /// Сдвиг прокрутки списка.
    pub fn scroll_offset(&self) -> f64 {
        self.scroll.get()
    }

    /// Контролы круга `Tab`: поле, затем доступные кнопки подвала.
    fn ring(&self) -> Vec<Retained<NSView>> {
        let mut items = vec![self.field.ns_view().retain()];
        for (_, button) in self.buttons.borrow().iter() {
            if button.isEnabled() && !button.isHidden() {
                let view: &NSView = button;
                items.push(view.retain());
            }
        }
        items
    }

    /// Переводит фокус на следующий (`forward`) или предыдущий контрол по кругу. `false` —
    /// окна нет или фокус не сдвинулся.
    pub fn focus_step(&self, forward: bool) -> bool {
        let Some(window) = self.host.window() else {
            return false;
        };
        let items = self.ring();
        let current = window.firstResponder().as_deref().and_then(input_view);
        let at =
            current.and_then(|current| items.iter().position(|item| current.isDescendantOf(item)));
        let Some(next) = focus_cycle(items.len(), at, forward) else {
            return false;
        };
        if next == 0 {
            return self.field.focus();
        }
        window.makeFirstResponder(Some(&items[next]))
    }

    /// Нажимает доступную кнопку под фокусом. `false` — фокус не на ней.
    pub fn press(&self) -> bool {
        let Some(responder) = self
            .host
            .window()
            .and_then(|window| window.firstResponder())
        else {
            return false;
        };
        let buttons = self.buttons.borrow();
        let Some((_, button)) = buttons.iter().find(|(_, button)| {
            let view: &NSView = button;
            responder
                .downcast_ref::<NSView>()
                .is_some_and(|focused| std::ptr::eq(focused, view))
        }) else {
            return false;
        };
        if !button.isEnabled() {
            return false;
        }
        let button = button.clone();
        drop(buttons);
        // SAFETY: `performClick:` с пустым отправителем на главном потоке; цель кнопки держит тело.
        unsafe { button.performClick(None) };
        true
    }

    fn apply_theme(&self) {
        let theme = self.theme.get();
        let colors = &theme.colors;
        without_actions(|| {
            if let Some(line) = self.line.layer() {
                layer::set_fill(&line, colors.line);
            }
            if let Some(clip) = self.clip.layer() {
                clip.setMasksToBounds(true);
            }
        });
        // SAFETY: вес шрифта — неизменяемая константа AppKit.
        let regular = unsafe { NSFontWeightRegular };
        let small = NSFont::systemFontOfSize_weight(theme.metrics.font.small, regular);
        for label in [&self.more_label, &self.empty] {
            label.setFont(Some(&small));
            label.setTextColor(Some(&layer::ns_color(colors.text_2)));
        }
        let has_more = self.state.borrow().more.is_some();
        for (at, (_, button)) in self.buttons.borrow().iter().enumerate() {
            let kind = if has_more && at == 0 {
                ButtonKind::Flat
            } else {
                ButtonKind::Plain
            };
            let paint = button_paint(
                kind,
                ButtonPress::Rest,
                button.isEnabled(),
                colors.surface,
                colors,
            );
            button.apply_sized(&paint, &theme, ButtonSize::Small);
            button.track_pointer_sized(kind, ButtonSize::Small, colors.surface, &theme);
        }
    }

    /// Узлы тела для `ui.inspect` внутри тела поповера `parent`: поле `<parent>.content.field`,
    /// список `<parent>.content.list` со строками `<rows>`, подпись `<parent>.content.more` и
    /// кнопки `<parent>.content.button.<id>`. Ключи сверки — от ключа поповера `ck` (`data-ck`
    /// `S.projPick` прототипа): поле `<ck>.field`, список `<ck>.list` с текстом пустой выдачи
    /// `<ck>.list.empty` и строками `<ck>.row.<n>`, подпись предела `<ck>.count`, её кнопка
    /// `<ck>.catalog`, кнопки добавления `<ck>.action.<n>` по порядку; у кнопок — `.label`. Часть
    /// строки за границей видимой области списка ключа не несёт, как у съёмщика прототипа.
    pub fn inspect(&self, parent: &str, rows: &str, ck: &str) -> Vec<InspectNode> {
        let content = format!("{parent}.content");
        let mut nodes = vec![inspect::node(
            &content,
            "PickerBody",
            Some(parent),
            &self.host,
            None,
            None,
        )];
        let field = format!("{content}.field");
        nodes.extend(
            self.field
                .inspect(&field, Some(&content))
                .into_iter()
                .map(|node| {
                    if node.id == field {
                        node.with_ck(format!("{ck}.field"))
                    } else {
                        node
                    }
                }),
        );
        let list = format!("{content}.list");
        let clip = inspect::node(&list, "PickerList", Some(&content), &self.clip, None, None)
            .with_ck(format!("{ck}.list"));
        let seen = clip.facts.frame;
        nodes.push(clip);
        let state = self.state.borrow();
        if state.rows.is_empty() {
            nodes.push(
                inspect::typeset_node(&format!("{list}.empty"), "Label", &list, &self.empty)
                    .with_ck(format!("{ck}.list.empty")),
            );
        } else {
            nodes.extend(
                self.rows
                    .inspect(rows, Some(&list), Some(ck))
                    .into_iter()
                    .map(|mut node| {
                        if !in_view(node.facts.frame, seen) {
                            node.ck = None;
                        }
                        node
                    }),
            );
        }
        if state.more.is_some() {
            nodes.push(
                inspect::typeset_node(
                    &format!("{content}.more"),
                    "Label",
                    &content,
                    &self.more_label,
                )
                .with_ck(format!("{ck}.count")),
            );
        }
        // Первая кнопка при строке предела — «Открыть каталог», дальше — ряд добавления.
        let has_more = state.more.is_some();
        for (at, (id, button)) in self.buttons.borrow().iter().enumerate() {
            let key = match (has_more, at) {
                (true, 0) => format!("{ck}.catalog"),
                (true, at) => format!("{ck}.action.{at}"),
                (false, at) => format!("{ck}.action.{}", at + 1),
            };
            let node_id = format!("{content}.button.{id}");
            let mut node = inspect::node(
                &node_id,
                "Button",
                Some(&content),
                button,
                Some(button.isEnabled()),
                None,
            );
            node.facts.label = Some(button.label().stringValue().to_string());
            nodes.push(node.with_ck(key.clone()));
            nodes.push(
                inspect::typeset_node(
                    &format!("{node_id}.label"),
                    "Label",
                    &node_id,
                    button.label(),
                )
                .with_ck(format!("{key}.label")),
            );
        }
        nodes
    }
}

/// Узел в кадре `frame` виден в видимой области списка `seen` хотя бы частью по вертикали:
/// правило `clipped` съёмщика прототипа (`r.bottom <= c.top || r.top >= c.bottom`).
pub(crate) fn in_view(frame: Frame, seen: Frame) -> bool {
    frame.y + frame.height > seen.y && frame.y < seen.y + seen.height
}

impl Drop for PickerBody {
    fn drop(&mut self) {
        self.targets.borrow_mut().run();
        self.host.removeFromSuperview();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Часть строки вне видимой области списка — та, что касается её края или лежит за ним; строка,
    /// видная хотя бы частью, ключ сохраняет. Ось кадров не важна: правило симметрично.
    #[test]
    fn a_part_beyond_the_list_edge_is_out_of_view() {
        let seen = Frame::new(201.0, 151.25, 378.0, 331.2);
        let row = |y| Frame::new(205.0, y, 370.0, 36.0);
        assert!(in_view(row(151.25), seen));
        assert!(in_view(row(475.25), seen), "строка 10 видна частью");
        assert!(!in_view(Frame::new(235.0, 495.25, 324.0, 14.0), seen));
        assert!(!in_view(row(482.45), seen), "строка от нижнего края");
        assert!(!in_view(row(115.25), seen), "строка до верхнего края");
        assert!(in_view(row(116.0), seen));
    }
}
