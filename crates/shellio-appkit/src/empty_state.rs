//! Пустое состояние — `.empty` прототипа (`K.empty`): значок, заголовок, пояснение и кнопки
//! действий с плашками клавиш по центру места. Чистая часть — раскладка [`empty_layout`], вид —
//! [`EmptyState`]. Недоступное действие видно бледным, не нажимается и несёт объяснение в
//! подсказке и `accessibilityHelp`. [`EmptyPlate`] — плитка без строки вкладок с пустым состоянием
//! на месте тела: пустая часть зоны прототипа (`.group.panel` с `.zone-empty`).

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityGroupRole, NSAutoresizingMaskOptions, NSColor, NSControl,
    NSFont, NSFontWeightRegular, NSFontWeightSemibold, NSImageView, NSLineBreakMode, NSResponder,
    NSTextAlignment, NSTextField, NSView,
};
use objc2_foundation::{NSAlignmentOptions, NSObject, NSPoint, NSRect, NSSize, NSString};
use shellio_theme::{AppTheme, KeyMode};

use crate::app::App;
use crate::button::{
    BUTTON_BORDER, BUTTON_HEIGHT, BUTTON_PAD, ButtonKind, ButtonPress, PushButton, button_paint,
    button_width,
};
use crate::chrome_bar::Frame;
use crate::components::tab_strip::model::NO_KEY;
use crate::counters::{Live, counter};
use crate::icon;
use crate::inspect::{self, InspectNode};
use crate::key_badge::KeyMark;
use crate::layer::{self, without_actions};
use crate::own::{Callback, ComponentId, View};
use crate::panel_stub::{broken_text, label, layered};
use crate::piece::ns_rect;
use crate::plate::plate_spec;
use crate::runloop;
use crate::status_line::key_badges;
use crate::style;
use crate::surface::Surface;

counter!(EMPTY_OWNER, Owner, "EmptyState");
counter!(EMPTY_VIEW, Class, "ShellioEmptyState");

/// Поле блока (`.empty { padding: 16px }`).
const PAD: f64 = 16.0;
/// Промежуток частей блока (`.empty { gap: 4px }`).
const GAP: f64 = 4.0;
/// Сторона значка (`K.empty`) и его нижнее поле (`.empty-i { margin-bottom: 6px }`).
const ICON: f64 = 22.0;
const ICON_MARGIN: f64 = 6.0;
/// Наибольшая ширина пояснения (`.empty-s { max-width: 320px }`).
const HINT_WIDTH: f64 = 320.0;
/// Верхнее поле ряда кнопок и промежуток кнопок (`.empty-a { margin-top: 10px; gap: 6px }`).
const ACTIONS_MARGIN: f64 = 10.0;
const ACTIONS_GAP: f64 = 6.0;
/// Промежуток соседних плашек клавиш (`kbd + kbd { margin-left: 3px }`).
const KEYS_GAP: f64 = 3.0;

/// Действие пустого состояния.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptyAction {
    /// Подпись кнопки, она же AX-имя.
    pub title: String,
    /// Аккорды клавиши действия в записи keymap; пусто — клавиши нет.
    pub keys: Vec<String>,
    /// Объяснение, почему действие недоступно; `None` — кнопка нажимается.
    pub unavailable: Option<String>,
    /// Главная кнопка `.btn.primary`: заливка `--nav-chip`, клавиша набором без плашки.
    pub primary: bool,
}

impl EmptyAction {
    /// Вариант кнопки действия.
    pub fn kind(&self) -> ButtonKind {
        if self.primary {
            ButtonKind::Primary
        } else {
            ButtonKind::Plain
        }
    }

    /// Подсказка кнопки: объяснение недоступного действия, иначе подпись и клавиша.
    pub fn tooltip(&self) -> String {
        match &self.unavailable {
            Some(reason) => reason.clone(),
            None => format!("{}  {}", self.title, self.help()),
        }
    }

    /// `accessibilityHelp` кнопки: объяснение недоступного действия, иначе клавиша.
    pub fn help(&self) -> String {
        match &self.unavailable {
            Some(reason) => reason.clone(),
            None if self.keys.is_empty() => NO_KEY.to_owned(),
            None => self.keys.join(" "),
        }
    }
}

/// Что показывает пустое состояние.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptyCard {
    /// Имя значка набора прототипа; `None` — значка нет (`K.empty` без `icon`).
    pub icon: Option<&'static str>,
    pub title: String,
    /// Пояснение под заголовком; пустое — строки нет.
    pub hint: String,
    pub actions: Vec<EmptyAction>,
}

/// Кадры пустого состояния в точках места с началом сверху слева; `None` — части нет.
#[derive(Debug, Clone, PartialEq)]
pub struct EmptyFrames {
    /// Блок с полями: по центру места.
    pub block: Frame,
    /// Значок; `None` — карточка без значка.
    pub icon: Option<Frame>,
    pub title: Frame,
    pub hint: Option<Frame>,
    /// Кнопки по порядку действий.
    pub actions: Vec<Frame>,
}

/// Наибольшая ширина набора пояснения в месте шириной `width`.
pub fn empty_hint_limit(width: f64) -> f64 {
    (width - 2.0 * PAD).clamp(0.0, HINT_WIDTH)
}

/// Ширина кнопки действия варианта `kind` с набором подписи `title` и клавишами шириной `keys`.
pub fn empty_action_width(kind: ButtonKind, title: f64, keys: &[f64]) -> f64 {
    let gaps = KEYS_GAP * keys.len().saturating_sub(1) as f64;
    let keys = (!keys.is_empty()).then(|| keys.iter().sum::<f64>() + gaps);
    button_width(kind, title, keys)
}

/// Высота блока с полями: значок, если он есть, заголовок высотой строки `line`, пояснение высотой
/// `hint` и `rows` рядов кнопок. Место такой высоты ставит блок от своего верха, как `.empty` в
/// прокрутке прототипа.
pub fn empty_block_height(icon: bool, line: f64, hint: Option<f64>, rows: usize) -> f64 {
    let icon_height = if icon { ICON + ICON_MARGIN + GAP } else { 0.0 };
    let rows_height = match rows {
        0 => 0.0,
        count => {
            ACTIONS_MARGIN + GAP + BUTTON_HEIGHT * count as f64 + ACTIONS_GAP * (count - 1) as f64
        }
    };
    2.0 * PAD + icon_height + line + hint.map_or(0.0, |height| GAP + height) + rows_height
}

/// Раскладка пустого состояния в месте `width`×`height`: блок по ширине самой широкой части с
/// полями стоит по центру места, части — друг под другом по центру блока. `icon` — есть ли значок,
/// `title` — ширина набора заголовка, `line` — высота его строки, `hint` — ширина и высота набора
/// пояснения не шире [`empty_hint_limit`], `actions` — ширины кнопок. Кнопки, которым нет места в
/// ряду, переходят в следующий ряд.
pub fn empty_layout(
    width: f64,
    height: f64,
    icon: bool,
    title: f64,
    line: f64,
    hint: Option<(f64, f64)>,
    actions: &[f64],
) -> EmptyFrames {
    let room = (width - 2.0 * PAD).max(0.0);
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut row_width = 0.0;
    for (index, action) in actions.iter().enumerate() {
        match rows.last_mut() {
            Some(row) if row_width + ACTIONS_GAP + action <= room => {
                row.push(index);
                row_width += ACTIONS_GAP + action;
            }
            _ => {
                rows.push(vec![index]);
                row_width = *action;
            }
        }
    }
    let span = |row: &[usize]| {
        row.iter().map(|index| actions[*index]).sum::<f64>()
            + ACTIONS_GAP * row.len().saturating_sub(1) as f64
    };
    let title = title.min(room);
    let content = rows
        .iter()
        .map(|row| span(row))
        .chain([
            if icon { ICON } else { 0.0 },
            title,
            hint.map_or(0.0, |(width, _)| width),
        ])
        .fold(0.0, f64::max);
    let block_height = empty_block_height(icon, line, hint.map(|(_, height)| height), rows.len());
    let block = Frame::new(
        (width - content - 2.0 * PAD) / 2.0,
        (height - block_height) / 2.0,
        content + 2.0 * PAD,
        block_height,
    );
    let centered = |part: f64| block.x + (block.width - part) / 2.0;
    let icon = icon.then(|| Frame::new(centered(ICON), block.y + PAD, ICON, ICON));
    let title = Frame::new(
        centered(title),
        icon.map_or(block.y + PAD, |icon| icon.y + ICON + ICON_MARGIN + GAP),
        title,
        line,
    );
    let mut bottom = title.y + line;
    let hint = hint.map(|(width, height)| {
        let frame = Frame::new(centered(width), bottom + GAP, width, height);
        bottom = frame.y + height;
        frame
    });
    let mut frames = vec![Frame::new(0.0, 0.0, 0.0, 0.0); actions.len()];
    let mut top = bottom + GAP + ACTIONS_MARGIN;
    for row in &rows {
        let mut x = centered(span(row));
        for index in row {
            frames[*index] = Frame::new(x, top, actions[*index], BUTTON_HEIGHT);
            x += actions[*index] + ACTIONS_GAP;
        }
        top += BUTTON_HEIGHT + ACTIONS_GAP;
    }
    EmptyFrames {
        block,
        icon,
        title,
        hint,
        actions: frames,
    }
}

struct EmptyModel {
    id: ComponentId,
    theme: Cell<AppTheme>,
    card: RefCell<EmptyCard>,
    on_action: Box<dyn Fn(usize)>,
}

/// Узел пустого состояния с ключом сверки `.empty` прототипа.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EmptyKeyed {
    /// Блок по центру места: `.empty` по размеру своего содержимого.
    #[default]
    Block,
    /// Место целиком: `.empty { flex: 1 }` растянут на колонку тела, блок — его содержимое.
    Place,
}

/// Ключ `base` переходит с блока `<id>.block` на место `<id>`.
fn key_place(nodes: &mut [InspectNode], id: &str, base: &str) {
    let block = format!("{id}.block");
    for node in nodes {
        if node.id == id {
            node.ck = Some(base.to_owned());
        } else if node.id == block {
            node.ck = None;
        }
    }
}

/// Пустое состояние на главном потоке. Хост держит одно на место и переиспользует его;
/// освобождение убирает его из иерархии.
pub struct EmptyState {
    view: View<EmptyView, EmptyModel>,
}

impl EmptyState {
    /// Пустое состояние; `on_action` получает номер нажатого действия с нуля на главном потоке
    /// изнутри AppKit и не должен синхронно менять вид. Недоступное действие его не вызывает.
    pub fn new(
        app: &App,
        theme: &AppTheme,
        card: EmptyCard,
        on_action: impl Fn(usize) + 'static,
    ) -> EmptyState {
        let mtm = app.mtm();
        let titles: Vec<String> = card
            .actions
            .iter()
            .map(|action| action.title.clone())
            .collect();
        let model = EmptyModel {
            id: ComponentId::next(),
            theme: Cell::new(*theme),
            card: RefCell::new(card),
            on_action: Box::new(on_action),
        };
        let mut view = View::new(&EMPTY_OWNER, model, "EmptyState.view", |owner| {
            EmptyView::new(mtm, owner, &titles)
        });
        let buttons = view.view().ivars().buttons.clone();
        for (index, button) in buttons.iter().enumerate() {
            let control: &NSControl = button;
            view.bind_action(control, "EmptyState.action", move |model| {
                (model.on_action)(index);
            });
        }
        let state = EmptyState { view };
        state.show_card();
        state
    }

    pub fn id(&self) -> ComponentId {
        self.view.rust().id
    }

    pub fn card(&self) -> EmptyCard {
        self.view.rust().card.borrow().clone()
    }

    /// Меняет тексты, клавиши и доступность действий. Число действий задаёт создание: карточка с
    /// другим числом не принимается, ответ — `false`.
    pub fn set_card(&self, card: EmptyCard) -> bool {
        let model = self.view.rust();
        if card.actions.len() != model.card.borrow().actions.len() {
            return false;
        }
        if *model.card.borrow() != card {
            model.card.replace(card);
            self.show_card();
        }
        true
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        let model = self.view.rust();
        if model.theme.get() != *theme {
            model.theme.set(*theme);
            self.apply_theme();
        }
    }

    /// Прячет или показывает пустое состояние без неявных анимаций.
    pub fn set_hidden(&self, hidden: bool) {
        let view = self.view.view();
        if view.isHidden() != hidden {
            without_actions(|| view.setHidden(hidden));
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.view.view().isHidden()
    }

    pub(crate) fn ns_view(&self) -> &NSView {
        self.view.view()
    }

    /// Узлы `ui.inspect`, как [`EmptyState::inspect_keyed`] без ключей сверки.
    pub fn inspect(&self, id: &str, parent: Option<&str>) -> Vec<InspectNode> {
        self.inspect_keyed(id, parent, None)
    }

    /// Узлы `ui.inspect`, как [`EmptyState::inspect_keyed`], но ключ `<ck>` получает узел, который
    /// называет `at`: блок или место целиком. Части блока ключи получают одинаково.
    pub fn inspect_keyed_at(
        &self,
        id: &str,
        parent: Option<&str>,
        ck: Option<&str>,
        at: EmptyKeyed,
    ) -> Vec<InspectNode> {
        let mut nodes = self.inspect_keyed(id, parent, ck);
        if at == EmptyKeyed::Place
            && let Some(base) = ck
        {
            key_place(&mut nodes, id, base);
        }
        nodes
    }

    /// Узлы `ui.inspect`: место `<id>`, блок `<id>.block` по центру места и его части — `.icon`,
    /// `.title`, `.hint` и кнопки `.action.<n>` с подписью `.label` и плашками `.key.<k>`, номера с
    /// единицы. С ключом `ck` блок и его части получают ключи сверки (ADR-0037), как `K.empty` и
    /// `K.btn` прототипа: блок `<ck>`, `<ck>.icon`, `<ck>.title`, `<ck>.hint`, `<ck>.action.<n>` с
    /// `.label` и `.key` (одна плашка). Место ключа не получает.
    pub fn inspect_keyed(
        &self,
        id: &str,
        parent: Option<&str>,
        ck: Option<&str>,
    ) -> Vec<InspectNode> {
        let keyed = |node: InspectNode, key: &str| match ck {
            Some(base) if key.is_empty() => node.with_ck(base),
            Some(base) => node.with_ck(format!("{base}.{key}")),
            None => node,
        };
        let view = self.view.view();
        let parts = view.ivars();
        let card = self.view.rust().card.borrow();
        let tint = parts
            .icon
            .contentTintColor()
            .and_then(|color| style::rgba(&color));
        let root = inspect::node(id, "EmptyState", parent, view, None, None);
        let block = format!("{id}.block");
        // У блока вида нет: его кадр — кадр раскладки в точках окна.
        let mut frame = inspect::rect_node(
            &block,
            "EmptyBlock",
            id,
            inspect::object_id(view),
            inspect::frame_of(view.convertRect_toView(ns_rect(parts.block.get()), None)),
        );
        frame.facts.visible &= root.facts.visible;
        let mut nodes = vec![root, keyed(frame, "")];
        if let Some(name) = card.icon {
            nodes.push(keyed(
                inspect::node(
                    &format!("{block}.icon"),
                    "Icon",
                    Some(&block),
                    &parts.icon,
                    None,
                    None,
                )
                .with_icon(name, ICON, tint),
                "icon",
            ));
        }
        nodes.push(keyed(
            inspect::typeset_node(
                &format!("{block}.title"),
                "EmptyTitle",
                &block,
                &parts.title,
            ),
            "title",
        ));
        if !parts.hint.isHidden() {
            nodes.push(keyed(
                inspect::typeset_node(&format!("{block}.hint"), "EmptyHint", &block, &parts.hint),
                "hint",
            ));
        }
        let keys = parts.keys.borrow();
        for (index, button) in parts.buttons.iter().enumerate() {
            let n = index + 1;
            let action = format!("{block}.action.{n}");
            nodes.push(keyed(
                inspect::node(
                    &action,
                    "EmptyAction",
                    Some(&block),
                    button,
                    Some(button.isEnabled()),
                    None,
                ),
                &format!("action.{n}"),
            ));
            nodes.push(keyed(
                inspect::typeset_node(&format!("{action}.label"), "Label", &action, button.label()),
                &format!("action.{n}.label"),
            ));
            let badges = keys.get(index).map_or(&[][..], Vec::as_slice);
            for (place, key) in badges.iter().enumerate() {
                let node = key.node(&format!("{action}.key.{}", place + 1), &action);
                nodes.push(if badges.len() == 1 {
                    keyed(node, &format!("action.{n}.key"))
                } else {
                    node
                });
            }
        }
        nodes
    }

    /// Тексты, клавиши и доступность по карточке: плашки клавиш собираются заново.
    fn show_card(&self) {
        let view = self.view.view();
        let parts = view.ivars();
        let mtm = view.mtm();
        let card = self.view.rust().card.borrow();
        view.setAccessibilityLabel(Some(&NSString::from_str(&card.title)));
        let mut keys = parts.keys.borrow_mut();
        for badge in keys.iter().flatten() {
            badge.view().removeFromSuperview();
        }
        keys.clear();
        for (button, action) in parts.buttons.iter().zip(&card.actions) {
            let title = NSString::from_str(&action.title);
            button.label().setStringValue(&title);
            button.setAccessibilityLabel(Some(&title));
            button.setEnabled(action.unavailable.is_none());
            button.set_hint(&action.tooltip(), &action.help());
            let badges: Vec<KeyMark> = key_badges(&action.keys)
                .iter()
                .map(|text| KeyMark::new(mtm, text, action.kind()))
                .collect();
            for badge in &badges {
                button.addSubview(badge.view());
            }
            keys.push(badges);
        }
        drop(keys);
        drop(card);
        self.apply_theme();
    }

    /// Шрифты, цвета и набор по теме; затем части встают на место.
    fn apply_theme(&self) {
        let view = self.view.view();
        let model = self.view.rust();
        let theme = model.theme.get();
        let card = model.card.borrow();
        let parts = view.ivars();
        let description = NSString::from_str(&card.title);
        parts.icon.setImage(
            card.icon
                .and_then(|name| icon::image(name, ICON, &description))
                .as_deref(),
        );
        parts.icon.setHidden(card.icon.is_none());
        parts
            .icon
            .setContentTintColor(Some(&layer::ns_color(theme.colors.text_3)));
        // SAFETY: веса шрифта — неизменяемые константы AppKit.
        let (regular, semibold) = unsafe { (NSFontWeightRegular, NSFontWeightSemibold) };
        // Шрифт и цвет поля читает `ui.inspect`, набор несёт их в атрибутах.
        let set = |field: &NSTextField, text: &str, font: &NSFont, color, line: f64, lines| {
            let color = layer::ns_color(color);
            field.setFont(Some(font));
            field.setTextColor(Some(&color));
            set_lines(field, text, font, &color, line, lines);
        };
        // Заголовок `.empty b` — всегда одна строка.
        set(
            &parts.title,
            &card.title,
            &NSFont::systemFontOfSize_weight(theme.metrics.font.body, semibold),
            theme.colors.text,
            theme.metrics.line_height.body,
            Lines::One,
        );
        // Число строк пояснения решает раскладка по ширине места.
        set(
            &parts.hint,
            &card.hint,
            &NSFont::systemFontOfSize_weight(theme.metrics.font.small, regular),
            theme.colors.text_2,
            theme.metrics.line_height.small,
            Lines::Many,
        );
        parts.hint_lines.set(Lines::Many);
        parts.hint.setHidden(card.hint.is_empty());
        let keys = parts.keys.borrow();
        for (index, (button, action)) in parts.buttons.iter().zip(&card.actions).enumerate() {
            // Кнопка берёт фон своей поверхности (`.btn` прототипа): пустое состояние стоит в
            // плитке, её фон — фон панели.
            let paint = button_paint(
                action.kind(),
                ButtonPress::Rest,
                action.unavailable.is_none(),
                theme.colors.panel,
                &theme.colors,
            );
            button.apply(&paint, &theme);
            button.track_pointer(action.kind(), theme.colors.panel, &theme);
            for badge in keys.get(index).into_iter().flatten() {
                badge.apply_theme(
                    &theme.colors,
                    paint.text,
                    theme.metrics.font.tab,
                    theme.metrics.line_height.body,
                );
            }
        }
        drop(keys);
        drop(card);
        view.place();
        view.setNeedsDisplay(true);
    }
}

/// Сколько строк у набора поля блока.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lines {
    One,
    Many,
}

/// Строки пояснения естественной ширины `natural` при наибольшей ширине `limit`. Пояснение в одну
/// строку набирается без переноса: поле по пикселям экрана бывает уже набора на доли точки, и
/// перенос по словам увёл бы последнее слово во вторую строку за высотой поля.
fn hint_lines(natural: f64, limit: f64) -> Lines {
    if natural <= limit {
        Lines::One
    } else {
        Lines::Many
    }
}

/// Набор `text` по центру строками высотой `line`: одна строка обрезается по краю поля, а не
/// переносится, несколько — переносятся по словам.
fn set_lines(
    field: &NSTextField,
    text: &str,
    font: &NSFont,
    color: &NSColor,
    line: f64,
    lines: Lines,
) {
    let breaking = match lines {
        Lines::One => NSLineBreakMode::ByClipping,
        Lines::Many => NSLineBreakMode::ByWordWrapping,
    };
    field.setAttributedStringValue(&broken_text(
        text,
        font,
        color,
        line,
        NSTextAlignment::Center,
        breaking,
    ));
}

/// Плитка пустой части зоны на главном потоке: подложка плитки без фокуса и пустое состояние на
/// месте тела внутри её линии. Строки вкладок у неё нет. Освобождение убирает её из иерархии.
pub struct EmptyPlate {
    // Порядок полей — порядок освобождения: сначала пустое состояние внутри подложки.
    state: EmptyState,
    surface: Surface,
}

impl EmptyPlate {
    /// Плитка с пустым состоянием `card`; `on_action` — как у [`EmptyState::new`].
    pub fn new(
        app: &App,
        theme: &AppTheme,
        card: EmptyCard,
        on_action: impl Fn(usize) + 'static,
    ) -> EmptyPlate {
        // Фокуса у пустой части нет: подложка несёт вуаль, цвет режима ей не нужен.
        let surface = Surface::new(app, theme, plate_spec(false, KeyMode::Navigation));
        let state = EmptyState::new(app, theme, card, on_action);
        surface.place(&state, Frame::new(0.0, 0.0, 0.0, 0.0));
        state.ns_view().setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        EmptyPlate { state, surface }
    }

    /// Подложка плитки для размещения в иерархии; после размещения — [`EmptyPlate::fit`].
    pub fn surface(&self) -> &Surface {
        &self.surface
    }

    pub fn card(&self) -> EmptyCard {
        self.state.card()
    }

    /// Как [`EmptyState::set_card`].
    pub fn set_card(&self, card: EmptyCard) -> bool {
        self.state.set_card(card)
    }

    pub fn set_theme(&self, theme: &AppTheme) {
        self.surface.set_theme(theme);
        self.state.set_theme(theme);
    }

    /// Прячет или показывает плитку без неявных анимаций.
    pub fn set_hidden(&self, hidden: bool) {
        let view = self.surface.ns_view();
        if view.isHidden() != hidden {
            without_actions(|| view.setHidden(hidden));
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.surface.ns_view().isHidden()
    }

    /// Ставит тело внутрь линии плитки по её текущему размеру; дальше тело идёт за плиткой само.
    pub fn fit(&self) {
        let size = self.surface.ns_view().bounds().size;
        let line = self.surface.paint().line_width;
        let rect = ns_rect(Frame::new(
            line,
            line,
            (size.width - 2.0 * line).max(0.0),
            (size.height - 2.0 * line).max(0.0),
        ));
        let body = self.state.ns_view();
        if body.frame() != rect {
            body.setFrame(rect);
        }
    }

    /// Узлы `ui.inspect`: плитка `<id>` и её тело `<id>.body` с узлами [`EmptyState::inspect`].
    pub fn inspect(&self, id: &str, parent: Option<&str>) -> Vec<InspectNode> {
        let mut nodes = vec![inspect::node(
            id,
            "Plate",
            parent,
            self.surface.ns_view(),
            None,
            None,
        )];
        nodes.extend(self.state.inspect(&format!("{id}.body"), Some(id)));
        nodes
    }
}

struct EmptyIvars {
    _live: Live,
    owner: Callback<EmptyModel>,
    icon: Retained<NSImageView>,
    title: Retained<NSTextField>,
    hint: Retained<NSTextField>,
    /// Набор пояснения: в одну строку или с переносом.
    hint_lines: Cell<Lines>,
    buttons: Vec<Retained<PushButton>>,
    /// Плашки клавиш кнопок по порядку действий.
    keys: RefCell<Vec<Vec<KeyMark>>>,
    /// Кадр блока последней раскладки в точках места.
    block: Cell<Frame>,
}

define_class!(
    // SAFETY: NSView не требует от подкласса ничего сверх переопределённых ниже методов, `Drop` у
    // класса нет.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ShellioEmptyState"]
    #[ivars = EmptyIvars]
    struct EmptyView;

    impl EmptyView {
        // SAFETY: селектор и результат — как у `isFlipped` NSView.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        // SAFETY: селектор и результат — как у `wantsUpdateLayer` NSView.
        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            true
        }

        // SAFETY: селектор и результат — как у `updateLayer` NSView.
        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            let Some(theme) = self.ivars().owner.call(|model| {
                runloop::mark_draw(model.id);
                model.theme.get()
            }) else {
                return;
            };
            if let Some(layer) = self.layer() {
                without_actions(|| layer::set_fill(&layer, theme.colors.panel));
            }
        }

        // SAFETY: селектор и аргумент — как у `resizeSubviewsWithOldSize:` NSView: новый размер
        // места от владельца ставит части на место без ожидания прохода раскладки.
        #[unsafe(method(resizeSubviewsWithOldSize:))]
        fn resize_subviews_with_old_size(&self, old_size: NSSize) {
            // SAFETY: `resizeSubviewsWithOldSize:` у NSView с тем же размером.
            let _: () = unsafe { msg_send![super(self), resizeSubviewsWithOldSize: old_size] };
            self.place();
        }
    }
);

impl EmptyView {
    fn new(
        mtm: MainThreadMarker,
        owner: Callback<EmptyModel>,
        titles: &[String],
    ) -> Retained<EmptyView> {
        let wrapped = || {
            let field = label(mtm);
            field.setAlignment(NSTextAlignment::Center);
            field.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
            field.setUsesSingleLineMode(false);
            field.setMaximumNumberOfLines(0);
            field
        };
        // Заголовок `.empty b` прототипа — одна строка: поле впритык к набору перенос не замеряет.
        let single = || {
            let field = label(mtm);
            field.setAlignment(NSTextAlignment::Center);
            field.setLineBreakMode(NSLineBreakMode::ByClipping);
            field.setMaximumNumberOfLines(1);
            field
        };
        let this = EmptyView::alloc(mtm).set_ivars(EmptyIvars {
            _live: EMPTY_VIEW.live(),
            owner,
            icon: NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO),
            title: single(),
            hint: wrapped(),
            hint_lines: Cell::new(Lines::Many),
            buttons: titles
                .iter()
                .map(|title| PushButton::new(mtm, title))
                .collect(),
            keys: RefCell::new(Vec::new()),
            block: Cell::new(Frame::new(0.0, 0.0, 0.0, 0.0)),
        });
        // SAFETY: назначенный инициализатор NSView, ivars уже заданы.
        let view: Retained<EmptyView> = unsafe {
            msg_send![super(this), initWithFrame: NSRect::new(NSPoint::ZERO, NSSize::new(2.0 * PAD, 2.0 * PAD))]
        };
        layered(&view);
        let parts = view.ivars();
        parts.icon.setAccessibilityElement(false);
        view.addSubview(&parts.icon);
        view.addSubview(&parts.title);
        view.addSubview(&parts.hint);
        for button in &parts.buttons {
            view.addSubview(button);
        }
        view.setAccessibilityElement(true);
        // SAFETY: роль доступности — неизменяемая константа AppKit.
        view.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
        view
    }

    /// Части по [`empty_layout`] для текущего размера.
    fn place(&self) {
        let parts = self.ivars();
        let size = self.bounds().size;
        let width_of = |field: &NSTextField| {
            field.font().map_or(0.0, |font| {
                style::typeset_width(&field.stringValue().to_string(), &font)
            })
        };
        let line = parts
            .owner
            .call(|model| model.theme.get().metrics.line_height)
            .map_or((0.0, 0.0), |line| (line.body, line.small));
        let limit = empty_hint_limit(size.width);
        let hint = (!parts.hint.isHidden()).then(|| {
            let natural = width_of(&parts.hint);
            let lines = hint_lines(natural, limit);
            if parts.hint_lines.replace(lines) != lines
                && let (Some(font), Some(color)) = (parts.hint.font(), parts.hint.textColor())
            {
                let text = parts.hint.stringValue().to_string();
                set_lines(&parts.hint, &text, &font, &color, line.1, lines);
            }
            if lines == Lines::One {
                (natural, line.1)
            } else {
                // Поле шире набора на поля ячейки: набор переносится в ширине `limit`.
                let field = limit + 2.0 * style::LABEL_INSET;
                (limit, style::wrapped_height(&parts.hint, field))
            }
        });
        let keys = parts.keys.borrow();
        let kinds: Vec<ButtonKind> = parts
            .owner
            .call(|model| {
                model
                    .card
                    .borrow()
                    .actions
                    .iter()
                    .map(EmptyAction::kind)
                    .collect()
            })
            .unwrap_or_default();
        let kind = |index: usize| kinds.get(index).copied().unwrap_or(ButtonKind::Plain);
        let titles: Vec<NSSize> = parts
            .buttons
            .iter()
            .map(|button| button.title_size())
            .collect();
        let widths: Vec<f64> = titles
            .iter()
            .enumerate()
            .map(|(index, title)| {
                let keys: Vec<f64> = keys
                    .get(index)
                    .into_iter()
                    .flatten()
                    .map(KeyMark::width)
                    .collect();
                empty_action_width(kind(index), title.width, &keys)
            })
            .collect();
        let has_icon = parts
            .owner
            .call(|model| model.card.borrow().icon.is_some())
            .unwrap_or(false);
        let frames = empty_layout(
            size.width,
            size.height,
            has_icon,
            width_of(&parts.title),
            line.0,
            hint,
            &widths,
        );
        // Значок и кнопки встают на пиксели экрана: дробный край размывает линии.
        let aligned = |frame: Frame| {
            self.backingAlignedRect_options(
                ns_rect(frame),
                NSAlignmentOptions::AlignAllEdgesNearest,
            )
        };
        parts.block.set(frames.block);
        if let Some(icon) = frames.icon {
            parts.icon.setFrame(aligned(icon));
        }
        parts
            .title
            .setFrame(style::label_field_rect(self, frames.title));
        if let Some(frame) = frames.hint {
            parts.hint.setFrame(style::label_field_rect(self, frame));
        }
        for (index, (button, frame)) in parts.buttons.iter().zip(&frames.actions).enumerate() {
            button.setFrame(aligned(*frame));
            let title = titles[index];
            // Подпись стоит от поля кнопки, плашки клавиш — за ней через промежуток `.btn`.
            let start = BUTTON_PAD + BUTTON_BORDER;
            let typeset = Frame::new(
                start,
                (BUTTON_HEIGHT - title.height) / 2.0,
                title.width,
                title.height,
            );
            button
                .label()
                .setFrame(style::label_field_rect(button, typeset));
            let badges: &[KeyMark] = keys.get(index).map_or(&[], Vec::as_slice);
            let gap = frame.width
                - 2.0 * start
                - title.width
                - badges.iter().map(KeyMark::width).sum::<f64>()
                - KEYS_GAP * badges.len().saturating_sub(1) as f64;
            let mut x = start + title.width + gap;
            for badge in badges {
                badge.place(button, x, BUTTON_HEIGHT);
                x += badge.width() + KEYS_GAP;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(title: &str, keys: &[&str], unavailable: Option<&str>) -> EmptyAction {
        EmptyAction {
            title: title.to_owned(),
            keys: keys.iter().map(|key| (*key).to_owned()).collect(),
            unavailable: unavailable.map(str::to_owned),
            primary: false,
        }
    }

    fn near(frame: Frame, x: f64, y: f64, width: f64, height: f64) -> bool {
        let close = |a: f64, b: f64| (a - b).abs() < 0.01;
        close(frame.x, x)
            && close(frame.y, y)
            && close(frame.width, width)
            && close(frame.height, height)
    }

    #[test]
    fn place_takes_the_key_from_the_block_and_parts_keep_theirs() {
        let node = |id: &str, parent: &str, ck: Option<&str>| {
            let mut node =
                inspect::rect_node(id, "EmptyBlock", parent, 1, Frame::new(0.0, 0.0, 1.0, 1.0));
            node.ck = ck.map(str::to_owned);
            node
        };
        let base = "zone.center.part.1.body.empty";
        let mut nodes = vec![
            node("p.empty", "p", None),
            node("p.empty.block", "p.empty", Some(base)),
            node(
                "p.empty.block.icon",
                "p.empty.block",
                Some(&format!("{base}.icon")),
            ),
        ];
        key_place(&mut nodes, "p.empty", base);
        let keys: Vec<Option<&str>> = nodes.iter().map(|n| n.ck.as_deref()).collect();
        assert_eq!(
            keys,
            [Some(base), None, Some("zone.center.part.1.body.empty.icon")]
        );
    }

    /// Паспорт `layout-empty-workbench`: тело 936×640 в (237, 47), блок 441,77×158 по центру,
    /// значок 22, заголовок, пояснение в две строки шириной 320 и три кнопки в ряд через 6.
    #[test]
    fn layout_follows_the_passport_of_the_empty_workbench() {
        let actions = [152.101_562_5, 126.523_437_5, 119.148_437_5];
        let frames = empty_layout(
            936.0,
            640.0,
            true,
            147.953_125,
            18.0,
            Some((320.0, 32.0)),
            &actions,
        );
        let (x, y) = (237.0, 47.0);
        assert!(near(
            frames.block,
            484.109_375 - x,
            288.0 - y,
            441.773_437_5,
            158.0
        ));
        assert!(near(
            frames.icon.unwrap(),
            693.992_188 - x,
            304.0 - y,
            22.0,
            22.0
        ));
        assert!(near(
            frames.title,
            631.019_531 - x,
            336.0 - y,
            147.953_125,
            18.0
        ));
        assert!(near(
            frames.hint.unwrap(),
            544.996_094 - x,
            358.0 - y,
            320.0,
            32.0
        ));
        assert!(near(
            frames.actions[0],
            500.109_375 - x,
            404.0 - y,
            actions[0],
            26.0
        ));
        assert!(near(
            frames.actions[1],
            658.210_938 - x,
            404.0 - y,
            actions[1],
            26.0
        ));
        assert!(near(
            frames.actions[2],
            790.734_375 - x,
            404.0 - y,
            actions[2],
            26.0
        ));
    }

    /// Без пояснения и кнопок блок держит значок и заголовок; пояснение не шире 320 и места без
    /// полей.
    #[test]
    fn block_shrinks_to_its_parts_and_the_hint_keeps_its_limit() {
        let frames = empty_layout(400.0, 200.0, true, 100.0, 18.0, None, &[]);
        assert_eq!(frames.block, Frame::new(134.0, 59.0, 132.0, 82.0));
        assert_eq!(frames.hint, None);
        assert!(frames.actions.is_empty());
        assert_eq!(empty_hint_limit(936.0), 320.0);
        assert_eq!(empty_hint_limit(200.0), 168.0);
        assert_eq!(empty_hint_limit(10.0), 0.0);
    }

    /// Паспорт `settings-filter-empty`: место высотой блока 755×90 под строкой контекста, блок
    /// без значка от верха места, заголовок через поле 16, кнопка через промежутки 4 и 10.
    #[test]
    fn block_without_an_icon_starts_with_the_title() {
        let height = empty_block_height(false, 18.0, None, 1);
        assert_eq!(height, 90.0);
        let frames = empty_layout(755.0, height, false, 120.0, 18.0, None, &[110.0]);
        assert_eq!(frames.icon, None);
        assert_eq!(frames.block.y, 0.0);
        assert_eq!(frames.block.height, 90.0);
        assert_eq!(frames.title.y, 16.0);
        assert_eq!(frames.actions[0].y, 48.0);
        assert_eq!(
            empty_block_height(true, 18.0, Some(32.0), 1),
            frames.block.height + 22.0 + 6.0 + 4.0 + 4.0 + 32.0
        );
    }

    /// Пояснение пустого каталога Home (300,8 точки) при пределе 320 набирается одной строкой без
    /// переноса, шире предела — с переносом; ровно предел — ещё одна строка.
    #[test]
    fn hint_within_its_limit_is_one_line_and_wider_wraps() {
        let limit = empty_hint_limit(936.0);
        assert_eq!(hint_lines(300.796_875, limit), Lines::One);
        assert_eq!(hint_lines(limit, limit), Lines::One);
        assert_eq!(hint_lines(limit + 0.01, limit), Lines::Many);
    }

    /// Кнопки, которым нет места в ряду, переходят в следующий ряд через тот же промежуток, ряды
    /// стоят по центру блока.
    #[test]
    fn actions_wrap_into_rows_of_the_place_width() {
        let frames = empty_layout(240.0, 300.0, true, 100.0, 18.0, None, &[100.0, 100.0, 60.0]);
        assert_eq!(frames.block.width, 238.0);
        assert_eq!(
            frames.block.height,
            2.0 * 16.0 + 22.0 + 6.0 + 4.0 + 18.0 + 14.0 + 26.0 + 6.0 + 26.0
        );
        let [first, second, third] = frames.actions[..] else {
            panic!("три кнопки");
        };
        assert_eq!((first.x, second.x), (17.0, 123.0));
        assert_eq!(first.y, second.y);
        assert_eq!(third.y, first.y + 32.0);
        assert_eq!(third.x, 90.0);
    }

    /// Ширина кнопки: подпись, поля и линии, промежуток 6 и плашки через 3.
    #[test]
    fn action_width_counts_the_key_badges() {
        assert_eq!(empty_action_width(ButtonKind::Plain, 60.0, &[]), 84.0);
        assert_eq!(
            empty_action_width(ButtonKind::Plain, 60.0, &[41.5, 17.0]),
            60.0 + 24.0 + 6.0 + 61.5
        );
        // У главной кнопки клавиша набором без плашки отступает ещё на 4 (`.btn.primary .btn-k`).
        assert_eq!(
            empty_action_width(ButtonKind::Primary, 60.0, &[7.0]),
            60.0 + 24.0 + 6.0 + 4.0 + 7.0
        );
    }

    /// Подсказка и AX-help: у доступного действия — клавиша, без неё «Клавиша не назначена», у
    /// недоступного — объяснение.
    #[test]
    fn hint_names_the_key_or_the_reason() {
        let terminal = action("Терминал", &["Space", "t"], None);
        assert_eq!(terminal.tooltip(), "Терминал  Space t");
        assert_eq!(terminal.help(), "Space t");
        assert_eq!(action("Терминал", &[], None).help(), NO_KEY);
        let agent = action("Агент", &[], Some("Агенты появятся позже"));
        assert_eq!(agent.tooltip(), "Агенты появятся позже");
        assert_eq!(agent.help(), "Агенты появятся позже");
    }
}
