//! Вид тела переключателя «Проект и рабочая область» по раскладке
//! [`crate::switcher_body_layout`]: строка «Сейчас» с малой плоской кнопкой «Вернуть», поле запроса
//! [`TextField`] и две колонки — заголовок раздела и строки [`PopoverRows`] в своей видимой области
//! с прокруткой. Выбранная строка колонки — курсор её строк: заливка `--sel` у обеих колонок, как
//! `.row.on` и `.row.quiet.on` прототипа. Виды строятся один раз, состав меняет
//! [`SwitcherBody::set_state`]: поле не пересоздаётся и каретку не теряет.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{
    NSAccessibility, NSControl, NSFont, NSFontWeightMedium, NSFontWeightRegular,
    NSFontWeightSemibold, NSLineBreakMode, NSTextField, NSView,
};
use objc2_foundation::NSString;
use shellio_theme::AppTheme;

use crate::app::App;
use crate::button::{ButtonKind, ButtonPress, ButtonSize, PushButton, button_paint};
use crate::chrome_bar::Frame;
use crate::components::text_field::{TextField, TextFieldIntent, TextFieldState, preferred_height};
use crate::crumb_bar::{place_small, small_width};
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::overview::SECTION_KERN;
use crate::own::{Callback, Detach, bind_target};
use crate::picker_body::picker_empty_layout;
use crate::picker_view::in_view;
use crate::popover_rows::{
    PopoverRow, PopoverRows, PopoverRowsIntent, PopoverRowsState, reveal, typeset,
};
use crate::popover_view::{PopoverBox, input_view};
use crate::sheet::focus_cycle;
use crate::style;
use crate::switcher_body::{
    SwitcherBodySpec, SwitcherColumn, SwitcherNowSpec, switcher_body_layout,
};

/// Открытое место строки «Сейчас».
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SwitcherNowState {
    pub project: String,
    pub area: String,
    /// Проект убран: «· Убран» и «Вернуть».
    pub removed: bool,
}

/// Колонка тела.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SwitcherColumnState {
    /// Заголовок раздела.
    pub title: String,
    pub rows: Vec<PopoverRow>,
    /// Выбранная строка колонки.
    pub selected: Option<usize>,
    /// Текст пустой колонки.
    pub empty: String,
}

/// Что показывает тело переключателя.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SwitcherBodyState {
    /// `None` — «Проект не открыт».
    pub now: Option<SwitcherNowState>,
    pub query: String,
    pub placeholder: String,
    /// Проекты, рабочие области.
    pub columns: [SwitcherColumnState; 2],
}

/// Намерение тела переключателя.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitcherBodyIntent {
    /// Текст поля изменён: новый запрос.
    Query(String),
    /// Щелчок по строке номер `at` колонки.
    Row(SwitcherColumn, usize),
    /// «Вернуть» строки «Сейчас».
    Restore,
}

const CLOSED: &str = "Проект не открыт";
const NOW: &str = "Сейчас:";
const DOT: &str = "·";
const REMOVED: &str = "· Убран";
const RESTORE: &str = "Вернуть";

/// Колонка на главном потоке.
struct ColumnViews {
    title: Retained<NSTextField>,
    clip: Retained<PopoverBox>,
    rows: PopoverRows,
    empty: Retained<NSTextField>,
    scroll: Rc<Cell<f64>>,
    range: Rc<Cell<f64>>,
}

/// Тело переключателя на главном потоке.
pub struct SwitcherBody {
    host: Retained<PopoverBox>,
    targets: RefCell<Detach>,
    closed: Retained<NSTextField>,
    label: Retained<NSTextField>,
    project: Retained<NSTextField>,
    dot: Retained<NSTextField>,
    area: Retained<NSTextField>,
    removed: Retained<NSTextField>,
    restore: Retained<PushButton>,
    field: TextField,
    columns: [ColumnViews; 2],
    divider: Retained<PopoverBox>,
    state: RefCell<SwitcherBodyState>,
    theme: Cell<AppTheme>,
    /// Обработчик намерений: колбэки поля, строк и «Вернуть» держат его слабо.
    _on_intent: Rc<Box<dyn Fn(SwitcherBodyIntent)>>,
}

fn label(mtm: MainThreadMarker, host: &NSView, text: &str) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    host.addSubview(&field);
    field
}

impl SwitcherBody {
    /// `on_intent` получает намерения на главном потоке изнутри AppKit и не должен синхронно
    /// трогать тело.
    pub fn new(
        app: &App,
        theme: &AppTheme,
        on_intent: impl Fn(SwitcherBodyIntent) + 'static,
    ) -> Self {
        let mtm = app.mtm();
        let on_intent: Rc<Box<dyn Fn(SwitcherBodyIntent)>> = Rc::new(Box::new(on_intent));
        let host = PopoverBox::new(mtm, false);
        let closed = label(mtm, &host, CLOSED);
        let now = label(mtm, &host, NOW);
        let project = label(mtm, &host, "");
        let dot = label(mtm, &host, DOT);
        let area = label(mtm, &host, "");
        let removed = label(mtm, &host, REMOVED);
        let restore = PushButton::new(mtm, RESTORE);
        host.addSubview(&restore);
        let mut targets = Detach::default();
        let pressed = Callback::new(&on_intent, "SwitcherBody.restore");
        let control: &NSControl = &restore;
        bind_target(
            &mut targets,
            mtm,
            control,
            Box::new(move || {
                pressed.call(|on_intent| on_intent(SwitcherBodyIntent::Restore));
            }),
        );
        let changed = Callback::new(&on_intent, "SwitcherBody.field");
        // `Enter`, `Esc` и стрелки поля разбирает слой поповера маршрутизатора: здесь только ввод.
        let field = TextField::new(app, theme, TextFieldState::default(), "", move |intent| {
            if let TextFieldIntent::Changed(value) = intent {
                changed.call(|on_intent| on_intent(SwitcherBodyIntent::Query(value)));
            }
        });
        host.addSubview(field.ns_view());
        let column = |which: SwitcherColumn| {
            let title = label(mtm, &host, "");
            let clip = PopoverBox::new(mtm, false);
            host.addSubview(&clip);
            let pressed = Callback::new(&on_intent, "SwitcherBody.row");
            let rows = PopoverRows::new(app, theme, move |intent| match intent {
                PopoverRowsIntent::Activate(at) => {
                    pressed.call(|on_intent| on_intent(SwitcherBodyIntent::Row(which, at)));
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
            let empty = label(mtm, &clip, "");
            ColumnViews {
                title,
                clip,
                rows,
                empty,
                scroll,
                range,
            }
        };
        let columns = [
            column(SwitcherColumn::Projects),
            column(SwitcherColumn::Workbenches),
        ];
        let divider = PopoverBox::new(mtm, false);
        host.addSubview(&divider);
        let body = SwitcherBody {
            host,
            targets: RefCell::new(targets),
            closed,
            label: now,
            project,
            dot,
            area,
            removed,
            restore,
            field,
            columns,
            divider,
            state: RefCell::new(SwitcherBodyState::default()),
            theme: Cell::new(*theme),
            _on_intent: on_intent,
        };
        body.show_now();
        body.apply_theme();
        body
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        &self.host
    }

    pub fn state(&self) -> SwitcherBodyState {
        self.state.borrow().clone()
    }

    /// Новый состав. Значение поля меняется, только если оно другое: эхо введённого не трогает
    /// каретку.
    pub fn set_state(&self, state: SwitcherBodyState) {
        if *self.state.borrow() == state {
            return;
        }
        self.field.set_label(&state.placeholder);
        self.field.set_state(TextFieldState {
            value: state.query.clone(),
            placeholder: state.placeholder.clone(),
            editable: true,
        });
        for (views, column) in self.columns.iter().zip(&state.columns) {
            views
                .title
                .setStringValue(&NSString::from_str(&column.title.to_uppercase()));
            views
                .title
                .setAccessibilityLabel(Some(&NSString::from_str(&column.title)));
            views.rows.set_state(PopoverRowsState {
                rows: column.rows.clone(),
                cursor: column.selected,
            });
            views
                .empty
                .setStringValue(&NSString::from_str(&column.empty));
            views.empty.setHidden(!column.rows.is_empty());
            views.rows.ns_view().setHidden(column.rows.is_empty());
        }
        if let Some(now) = &state.now {
            self.project
                .setStringValue(&NSString::from_str(&now.project));
            self.area.setStringValue(&NSString::from_str(&now.area));
            let whole = NSString::from_str(&format!("{} · {}", now.project, now.area));
            self.project.setToolTip(Some(&whole));
            self.area.setToolTip(Some(&whole));
        }
        *self.state.borrow_mut() = state;
        self.show_now();
        self.apply_theme();
    }

    /// Части строки «Сейчас» по составу: закрытое место — одна подпись.
    fn show_now(&self) {
        let state = self.state.borrow();
        let open = state.now.is_some();
        let removed = state.now.as_ref().is_some_and(|now| now.removed);
        self.closed.setHidden(open);
        for part in [&self.label, &self.project, &self.dot, &self.area] {
            part.setHidden(!open);
        }
        self.removed.setHidden(!removed);
        self.restore.setHidden(!removed);
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        self.theme.set(*theme);
        self.field.set_theme(theme);
        for column in &self.columns {
            column.rows.set_theme(theme);
        }
        self.apply_theme();
    }

    /// Отдаёт ввод полю запроса (`data-autofocus` прототипа).
    pub fn focus_field(&self) -> bool {
        self.field.focus()
    }

    fn list_height(&self, at: usize, width: f64) -> f64 {
        let column = &self.columns[at];
        if self.state.borrow().columns[at].rows.is_empty() {
            let line = self.theme.get().metrics.line_height.small;
            picker_empty_layout(width, line).1
        } else {
            column.rows.content_height()
        }
    }

    fn spec(&self, width: f64) -> SwitcherBodySpec {
        let theme = self.theme.get();
        let state = self.state.borrow();
        let now = match &state.now {
            None => SwitcherNowSpec::Closed {
                width: typeset(&self.closed),
            },
            Some(now) => SwitcherNowSpec::Open {
                label: typeset(&self.label),
                project: typeset(&self.project),
                dot: typeset(&self.dot),
                area: typeset(&self.area),
                removed: now.removed.then(|| {
                    (
                        typeset(&self.removed),
                        small_width(ButtonKind::Flat, self.restore.title_size().width, &[]),
                    )
                }),
            },
        };
        drop(state);
        let first = switcher_body_layout(
            width,
            &SwitcherBodySpec {
                line: theme.metrics.line_height.small,
                row: theme.metrics.line_height.body,
                now: now.clone(),
                field: 0.0,
                caption: 0.0,
                lists: [0.0, 0.0],
            },
        );
        let widths = first.columns.map(|column| column.column.width);
        SwitcherBodySpec {
            line: theme.metrics.line_height.small,
            row: theme.metrics.line_height.body,
            now,
            field: preferred_height(&theme),
            caption: theme.metrics.line_height.caption,
            lists: [
                self.list_height(0, widths[0]),
                self.list_height(1, widths[1]),
            ],
        }
    }

    /// Высота тела шириной `width` без нижнего поля `.pop-b`.
    pub fn height(&self, width: f64) -> f64 {
        switcher_body_layout(width, &self.spec(width)).height
    }

    /// Ставит части во всю ширину хоста; прокрутка списков остаётся в их пределах.
    pub fn place(&self) {
        let width = self.host.frame().size.width;
        let spec = self.spec(width);
        let frames = switcher_body_layout(width, &spec);
        let line = self.theme.get().metrics.line_height.small;
        without_actions(|| {
            let place_label = |field: &NSTextField, frame: Option<Frame>| {
                if let Some(frame) = frame {
                    field.setFrame(style::label_field_rect(&self.host, frame));
                }
            };
            place_label(&self.closed, Some(frames.now.label));
            place_label(&self.label, Some(frames.now.label));
            place_label(&self.project, frames.now.project);
            place_label(&self.dot, frames.now.dot);
            place_label(&self.area, frames.now.area);
            place_label(&self.removed, frames.now.removed);
            if let Some(frame) = frames.now.restore {
                self.restore.setFrame(frame.rect());
                place_small(
                    &self.restore,
                    ButtonKind::Flat,
                    self.restore.title_size(),
                    &[],
                );
            }
            self.field.ns_view().setFrame(frames.field.rect());
            for (at, (views, layout)) in self.columns.iter().zip(&frames.columns).enumerate() {
                // Заголовок шириной набора, как `.sec-t` прототипа и заголовки разделов обзора.
                let title = Frame {
                    width: typeset(&views.title).min(layout.title.width),
                    ..layout.title
                };
                views
                    .title
                    .setFrame(style::label_field_rect(&self.host, title));
                views.clip.setFrame(layout.list.rect());
                let content = spec.lists[at];
                let max = (content - layout.list.height).max(0.0);
                views.range.set(max);
                let scroll = views.scroll.get().clamp(0.0, max);
                views.scroll.set(scroll);
                views
                    .rows
                    .ns_view()
                    .setFrame(Frame::new(0.0, -scroll, layout.list.width, content).rect());
                let (empty, _) = picker_empty_layout(layout.list.width, line);
                views
                    .empty
                    .setFrame(style::label_field_rect(&views.clip, empty));
            }
            self.divider.setFrame(frames.divider.rect());
        });
    }

    /// Прокручивает колонку `column` так, чтобы её выбранная строка была видна, ближайшим сдвигом.
    pub fn reveal(&self, column: SwitcherColumn) {
        let views = &self.columns[column_at(column)];
        let Some(row) = views.rows.cursor_frame() else {
            return;
        };
        let visible = views.clip.frame().size.height;
        views.scroll.set(reveal(views.scroll.get(), visible, row));
        self.place();
    }

    /// Сдвиг прокрутки колонки.
    pub fn scroll_offset(&self, column: SwitcherColumn) -> f64 {
        self.columns[column_at(column)].scroll.get()
    }

    /// Контролы круга `Tab`: поле и «Вернуть», когда она видна.
    fn ring(&self) -> Vec<Retained<NSView>> {
        let mut items = vec![self.field.ns_view().retain()];
        if !self.restore.isHidden() && self.restore.isEnabled() {
            let view: &NSView = &self.restore;
            items.push(view.retain());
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

    /// Нажимает «Вернуть» под фокусом. `false` — фокус не на ней.
    pub fn press(&self) -> bool {
        let Some(responder) = self
            .host
            .window()
            .and_then(|window| window.firstResponder())
        else {
            return false;
        };
        let view: &NSView = &self.restore;
        let focused = responder
            .downcast_ref::<NSView>()
            .is_some_and(|focused| std::ptr::eq(focused, view));
        if !focused || self.restore.isHidden() {
            return false;
        }
        // SAFETY: `performClick:` с пустым отправителем на главном потоке; цель кнопки держит тело.
        unsafe { self.restore.performClick(None) };
        true
    }

    fn apply_theme(&self) {
        let theme = self.theme.get();
        let colors = &theme.colors;
        let sizes = &theme.metrics.font;
        without_actions(|| {
            if let Some(line) = self.divider.layer() {
                layer::set_fill(&line, colors.line);
            }
            for column in &self.columns {
                if let Some(clip) = column.clip.layer() {
                    clip.setMasksToBounds(true);
                }
            }
        });
        // SAFETY: веса шрифта — неизменяемые константы AppKit.
        let (regular, medium, semibold) = unsafe {
            (
                NSFontWeightRegular,
                NSFontWeightMedium,
                NSFontWeightSemibold,
            )
        };
        let small = NSFont::systemFontOfSize_weight(sizes.small, regular);
        let strong = NSFont::systemFontOfSize_weight(sizes.small, medium);
        let caption = NSFont::systemFontOfSize_weight(sizes.caption, semibold);
        let set = |field: &NSTextField, font: &NSFont, color, kern: f64| {
            let color = layer::ns_color(color);
            field.setFont(Some(font));
            field.setTextColor(Some(&color));
            let text = field.stringValue().to_string();
            field.setAttributedStringValue(&style::typeset_text(&text, font, &color, kern));
        };
        for part in [
            &self.closed,
            &self.label,
            &self.dot,
            &self.area,
            &self.removed,
        ] {
            set(part, &small, colors.text_2, 0.0);
        }
        set(&self.project, &strong, colors.text, 0.0);
        for column in &self.columns {
            set(
                &column.title,
                &caption,
                colors.text_3,
                SECTION_KERN * sizes.caption,
            );
            set(&column.empty, &small, colors.text_2, 0.0);
        }
        let paint = button_paint(
            ButtonKind::Flat,
            ButtonPress::Rest,
            self.restore.isEnabled(),
            colors.surface,
            colors,
        );
        self.restore.apply_sized(&paint, &theme, ButtonSize::Small);
        self.restore.track_pointer_sized(
            ButtonKind::Flat,
            ButtonSize::Small,
            colors.surface,
            &theme,
        );
    }

    /// Узлы тела для `ui.inspect` внутри тела поповера `parent`: строка «Сейчас»
    /// `<parent>.content.now.*`, поле `<parent>.content.field`, колонки
    /// `<parent>.content.<projects|workbenches>` с заголовком `.title`, списком `.list` и его
    /// строками `<rows>.<projects|workbenches>`, линия `<parent>.content.divider`. Ключи сверки —
    /// от `ck`: `now.<часть>`, `field`, `<колонка>.title|list|list.empty|row.<n>`, `divider.1`;
    /// строка за видимой областью колонки ключа не несёт.
    pub fn inspect(&self, parent: &str, rows: &str, ck: &str) -> Vec<InspectNode> {
        let content = format!("{parent}.content");
        let mut nodes = vec![inspect::node(
            &content,
            "SwitcherBody",
            Some(parent),
            &self.host,
            None,
            None,
        )];
        let state = self.state.borrow();
        let now = format!("{content}.now");
        let now_ck = format!("{ck}.now");
        let mut labels: Vec<(&str, &str, &NSTextField)> = Vec::new();
        match &state.now {
            None => labels.push(("closed", "closed", &self.closed)),
            Some(now) => {
                labels.extend([
                    ("label", "label", &*self.label),
                    ("project", "project", &*self.project),
                    ("dot", "dot", &*self.dot),
                    ("area", "workbench", &*self.area),
                ]);
                if now.removed {
                    labels.push(("removed", "removed", &self.removed));
                }
            }
        }
        for (name, key, field) in labels {
            nodes.push(
                inspect::typeset_node(&format!("{now}.{name}"), "Label", &content, field)
                    .with_ck(format!("{now_ck}.{key}")),
            );
        }
        if state.now.as_ref().is_some_and(|now| now.removed) {
            let id = format!("{now}.restore");
            let key = format!("{now_ck}.restore");
            let mut node = inspect::node(
                &id,
                "Button",
                Some(&content),
                &self.restore,
                Some(self.restore.isEnabled()),
                None,
            );
            node.facts.label = Some(RESTORE.to_owned());
            nodes.push(node.with_ck(key.clone()));
            nodes.push(
                inspect::typeset_node(&format!("{id}.label"), "Label", &id, self.restore.label())
                    .with_ck(format!("{key}.label")),
            );
        }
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
        for (name, views, column) in [
            ("projects", &self.columns[0], &state.columns[0]),
            ("workbenches", &self.columns[1], &state.columns[1]),
        ] {
            let base = format!("{content}.{name}");
            let column_ck = format!("{ck}.{name}");
            nodes.push(
                inspect::typeset_node(&format!("{base}.title"), "Label", &content, &views.title)
                    .with_ck(format!("{column_ck}.title")),
            );
            let list = format!("{base}.list");
            let clip = inspect::node(
                &list,
                "SwitcherList",
                Some(&content),
                &views.clip,
                None,
                None,
            )
            .with_ck(format!("{column_ck}.list"));
            let seen = clip.facts.frame;
            nodes.push(clip);
            if column.rows.is_empty() {
                nodes.push(
                    inspect::typeset_node(&format!("{list}.empty"), "Label", &list, &views.empty)
                        .with_ck(format!("{column_ck}.list.empty")),
                );
            } else {
                nodes.extend(
                    views
                        .rows
                        .inspect(&format!("{rows}.{name}"), Some(&list), Some(&column_ck))
                        .into_iter()
                        .map(|mut node| {
                            if !in_view(node.facts.frame, seen) {
                                node.ck = None;
                            }
                            node
                        }),
                );
            }
        }
        let divider = format!("{content}.divider");
        nodes.push(
            inspect::node(
                &divider,
                "Divider",
                Some(&content),
                &self.divider,
                None,
                None,
            )
            .with_ck(format!("{ck}.divider.1")),
        );
        nodes
    }
}

const fn column_at(column: SwitcherColumn) -> usize {
    match column {
        SwitcherColumn::Projects => 0,
        SwitcherColumn::Workbenches => 1,
    }
}

impl Drop for SwitcherBody {
    fn drop(&mut self) {
        self.targets.borrow_mut().run();
        self.host.removeFromSuperview();
    }
}
