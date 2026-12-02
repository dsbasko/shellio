//! Строки тела sheet — `.sec` и `.row.quiet` прототипа в `.sheet-b` (`K.sec`, `K.row`): заголовок
//! раздела с числом справа и строка со значком, названием, подписью под ним и текстом справа.
//! Строки не нажимаются и курсора не держат. Чистая часть — раскладка [`sheet_rows_layout`], вид
//! — [`SheetRows`] в содержимом тела sheet.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityStaticTextRole, NSFont, NSFontWeightRegular,
    NSFontWeightSemibold, NSImageView, NSTextField, NSView,
};
use objc2_foundation::{NSRect, NSString};
use shellio_theme::AppTheme;

use crate::chrome_bar::Frame;
use crate::crumb_bar::{centered, single};
use crate::icon;
use crate::inspect::{self, InspectNode};
use crate::layer::{self, without_actions};
use crate::overview::{
    GLYPH, OverviewLines, ROW_GAP, ROW_ICON, SECTION_HEIGHT, SECTION_KERN, SECTION_MARGIN,
    SECTION_PAD, overview_row_slots,
};
use crate::panel_stub::layered;
use crate::piece::ns_rect;
use crate::popover_rows::{ROW_MARGIN, ROW_PAD_Y, put_in, typeset};
use crate::sheet_folders::SheetFolders;
use crate::sheet_form::SheetForm;
use crate::style;

/// Строка `.row.quiet` тела sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetRow {
    /// Id строки в имени узла `ui.inspect`.
    pub id: String,
    /// Значок набора прототипа (`.row-g`, 15 в месте 16) цветом `text-2`.
    pub icon: Option<String>,
    pub title: String,
    /// Подпись под названием (`.row-s`).
    pub sub: Option<String>,
    /// Текст справа (`.row-r`). Пустой текст держит место справа с зазором, узла не даёт.
    pub trail: Option<String>,
}

/// Часть тела sheet сверху вниз.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SheetPart {
    /// Заголовок `.sec`, набранный прописными, с числом справа (`.sec-r`).
    Section {
        title: String,
        count: Option<String>,
    },
    Row(SheetRow),
}

/// Тело sheet: место под компонент владельца ([`crate::Sheet::set_body`]) высотой содержимого,
/// строки самого sheet, высоту которых даёт их раскладка, форма самого sheet или форма папок.
#[derive(Debug, Clone, PartialEq)]
pub enum SheetBodyContent {
    Blank(f64),
    Parts(Vec<SheetPart>),
    Form(SheetForm),
    Folders(SheetFolders),
}

impl SheetBodyContent {
    /// Высота содержимого тела без полей при межстрочных интервалах `lines`. У форм набор
    /// примечания и ширины кнопок меряет вид sheet: здесь их высоты нет.
    #[must_use]
    pub fn height(&self, lines: OverviewLines) -> Option<f64> {
        match self {
            Self::Blank(height) => Some(*height),
            Self::Parts(parts) => Some(sheet_rows_layout(0.0, parts, lines).1),
            Self::Form(_) | Self::Folders(_) => None,
        }
    }
}

/// Кадры частей шириной `width` в точках с началом сверху слева и высота всех частей. Заголовок —
/// во всю ширину ниже отступа `margin-top: 4px`, строка — без полей по краям (`margin: 0 4px`),
/// высотой не меньше `--row`; строка с подписью выше на строку подписи.
#[must_use]
pub fn sheet_rows_layout(
    width: f64,
    parts: &[SheetPart],
    lines: OverviewLines,
) -> (Vec<Frame>, f64) {
    let width = width.max(0.0);
    let mut y = 0.0;
    let frames = parts
        .iter()
        .map(|part| match part {
            SheetPart::Section { .. } => {
                let frame = Frame::new(0.0, y + SECTION_MARGIN, width, SECTION_HEIGHT);
                y += SECTION_MARGIN + SECTION_HEIGHT;
                frame
            }
            SheetPart::Row(row) => {
                let text = lines.body
                    + if row.sub.is_some() {
                        lines.caption
                    } else {
                        0.0
                    };
                let height = (2.0 * ROW_PAD_Y + text).max(lines.row);
                let frame = Frame::new(ROW_MARGIN, y, (width - 2.0 * ROW_MARGIN).max(0.0), height);
                y += height;
                frame
            }
        })
        .collect();
    (frames, y)
}

/// Межстрочные интервалы темы для строк.
pub(crate) fn lines(theme: &AppTheme) -> OverviewLines {
    OverviewLines {
        body: theme.metrics.line_height.body,
        caption: theme.metrics.line_height.caption,
        row: theme.metrics.row,
    }
}

struct SectionViews {
    title: Retained<NSTextField>,
    count: Retained<NSTextField>,
}

/// Виды строки: подложка без переворота оси, значок и тексты в ней.
struct RowViews {
    fill: Retained<NSView>,
    icon: Retained<NSImageView>,
    title: Retained<NSTextField>,
    sub: Retained<NSTextField>,
    trail: Retained<NSTextField>,
}

/// Вид части по порядку состава: место в запасе своего вида.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Section(usize),
    Row(usize),
}

/// Строки тела sheet в виде-хосте с перевёрнутой осью. Виды берутся из запаса, лишние прячутся.
pub(crate) struct SheetRows {
    host: Retained<NSView>,
    theme: Cell<AppTheme>,
    parts: RefCell<Vec<SheetPart>>,
    sections: RefCell<Vec<SectionViews>>,
    rows: RefCell<Vec<RowViews>>,
    slots: RefCell<Vec<Slot>>,
}

impl SheetRows {
    pub(crate) fn new(host: Retained<NSView>, theme: &AppTheme) -> Self {
        SheetRows {
            host,
            theme: Cell::new(*theme),
            parts: RefCell::new(Vec::new()),
            sections: RefCell::new(Vec::new()),
            rows: RefCell::new(Vec::new()),
            slots: RefCell::new(Vec::new()),
        }
    }

    /// Новый состав: виды частей получают тексты, место им даёт [`SheetRows::place`].
    pub(crate) fn set_parts(&self, parts: &[SheetPart]) {
        if *self.parts.borrow() == parts {
            return;
        }
        let mtm = self.host.mtm();
        let mut sections = self.sections.borrow_mut();
        let mut rows = self.rows.borrow_mut();
        let mut slots = Vec::with_capacity(parts.len());
        let (mut section_at, mut row_at) = (0, 0);
        for part in parts {
            match part {
                SheetPart::Section { title, count } => {
                    if sections.len() <= section_at {
                        sections.push(self.section_views(mtm));
                    }
                    let views = &sections[section_at];
                    views.title.setHidden(false);
                    views
                        .title
                        .setStringValue(&NSString::from_str(&title.to_uppercase()));
                    views
                        .title
                        .setAccessibilityLabel(Some(&NSString::from_str(title)));
                    views.count.setHidden(count.is_none());
                    views
                        .count
                        .setStringValue(&NSString::from_str(count.as_deref().unwrap_or("")));
                    slots.push(Slot::Section(section_at));
                    section_at += 1;
                }
                SheetPart::Row(row) => {
                    if rows.len() <= row_at {
                        rows.push(self.row_views(mtm));
                    }
                    let views = &rows[row_at];
                    views.fill.setHidden(false);
                    views
                        .fill
                        .setAccessibilityLabel(Some(&NSString::from_str(&row.title)));
                    views.icon.setHidden(row.icon.is_none());
                    views.title.setStringValue(&NSString::from_str(&row.title));
                    views.sub.setHidden(row.sub.is_none());
                    views
                        .sub
                        .setStringValue(&NSString::from_str(row.sub.as_deref().unwrap_or("")));
                    views.trail.setHidden(row.trail.is_none());
                    views
                        .trail
                        .setStringValue(&NSString::from_str(row.trail.as_deref().unwrap_or("")));
                    slots.push(Slot::Row(row_at));
                    row_at += 1;
                }
            }
        }
        for views in sections.iter().skip(section_at) {
            views.title.setHidden(true);
            views.count.setHidden(true);
        }
        for views in rows.iter().skip(row_at) {
            views.fill.setHidden(true);
        }
        drop((sections, rows));
        *self.parts.borrow_mut() = parts.to_vec();
        *self.slots.borrow_mut() = slots;
        self.apply_theme();
    }

    pub(crate) fn set_theme(&self, theme: &AppTheme) {
        self.theme.set(*theme);
        self.apply_theme();
    }

    fn section_views(&self, mtm: MainThreadMarker) -> SectionViews {
        let views = SectionViews {
            title: single(mtm),
            count: single(mtm),
        };
        self.host.addSubview(&views.title);
        self.host.addSubview(&views.count);
        views
    }

    fn row_views(&self, mtm: MainThreadMarker) -> RowViews {
        let fill = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        layered(&fill);
        fill.setAccessibilityElement(true);
        // SAFETY: роль доступности — неизменяемая константа AppKit.
        fill.setAccessibilityRole(Some(unsafe { NSAccessibilityStaticTextRole }));
        let views = RowViews {
            fill,
            icon: NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO),
            title: single(mtm),
            sub: single(mtm),
            trail: single(mtm),
        };
        views.fill.addSubview(&views.icon);
        for label in [&views.title, &views.sub, &views.trail] {
            views.fill.addSubview(label);
            label.setAccessibilityElement(false);
        }
        self.host.addSubview(&views.fill);
        views
    }

    /// Шрифты, цвета и значки по теме, затем части встают на место.
    fn apply_theme(&self) {
        let theme = self.theme.get();
        let colors = &theme.colors;
        let sizes = &theme.metrics.font;
        // SAFETY: веса шрифта — неизменяемые константы AppKit.
        let (regular, semibold) = unsafe { (NSFontWeightRegular, NSFontWeightSemibold) };
        let font = |size, weight| NSFont::systemFontOfSize_weight(size, weight);
        let set = |field: &NSTextField, font: &NSFont, color, kern: f64| {
            let color = layer::ns_color(color);
            field.setFont(Some(font));
            field.setTextColor(Some(&color));
            let text = field.stringValue().to_string();
            field.setAttributedStringValue(&style::typeset_text(&text, font, &color, kern));
        };
        let caption_bold = font(sizes.caption, semibold);
        let small = font(sizes.small, regular);
        let body = font(sizes.body, regular);
        let caption = font(sizes.caption, regular);
        for views in self.sections.borrow().iter() {
            set(
                &views.title,
                &caption_bold,
                colors.text_3,
                SECTION_KERN * sizes.caption,
            );
            set(&views.count, &small, colors.text_3, 0.0);
        }
        let parts = self.parts.borrow();
        let rows = self.rows.borrow();
        for (part, slot) in parts.iter().zip(self.slots.borrow().iter()) {
            let (SheetPart::Row(row), Slot::Row(at)) = (part, slot) else {
                continue;
            };
            let Some(views) = rows.get(*at) else {
                continue;
            };
            set(&views.title, &body, colors.text, 0.0);
            set(&views.sub, &caption, colors.text_3, 0.0);
            set(&views.trail, &small, colors.text_3, 0.0);
            let image = row.icon.as_deref().map(|name| {
                icon::colored(
                    name,
                    ROW_ICON,
                    colors.text_2,
                    colors.text_2,
                    &NSString::from_str(""),
                )
            });
            views.icon.setImage(image.as_deref());
        }
        drop((parts, rows));
        self.place();
    }

    /// Части по [`sheet_rows_layout`] на ширине хоста.
    pub(crate) fn place(&self) {
        let lines = lines(&self.theme.get());
        let width = self.host.frame().size.width;
        let parts = self.parts.borrow();
        let (frames, _) = sheet_rows_layout(width, &parts, lines);
        let sections = self.sections.borrow();
        let rows = self.rows.borrow();
        let host: &NSView = &self.host;
        without_actions(|| {
            for ((part, slot), frame) in parts.iter().zip(self.slots.borrow().iter()).zip(&frames) {
                match (part, slot) {
                    (SheetPart::Section { .. }, Slot::Section(at)) => {
                        let Some(views) = sections.get(*at) else {
                            continue;
                        };
                        let count = typeset(&views.count);
                        let right = frame.x + frame.width - SECTION_PAD;
                        let place = |field: &NSTextField, slot: Frame| {
                            field.setFrame(style::label_field_rect(host, centered(field, slot)));
                        };
                        place(
                            &views.count,
                            Frame::new(right - count, frame.y, count, frame.height),
                        );
                        let gap = if views.count.isHidden() {
                            0.0
                        } else {
                            count + ROW_GAP
                        };
                        let room = (frame.width - 2.0 * SECTION_PAD - gap).max(0.0);
                        place(
                            &views.title,
                            Frame::new(
                                frame.x + SECTION_PAD,
                                frame.y,
                                typeset(&views.title).min(room),
                                frame.height,
                            ),
                        );
                    }
                    (SheetPart::Row(row), Slot::Row(at)) => {
                        let Some(views) = rows.get(*at) else {
                            continue;
                        };
                        views.fill.setFrame(ns_rect(*frame));
                        let trail = row.trail.as_ref().map(|_| typeset(&views.trail));
                        let slots = overview_row_slots(
                            (frame.width, frame.height),
                            lines,
                            row.icon.is_some(),
                            row.sub.is_some(),
                            trail,
                        );
                        if let Some(glyph) = slots.glyph {
                            let inset = (GLYPH - ROW_ICON) / 2.0;
                            // Подложка строки без переворота оси: верх места — от её верха.
                            let top = glyph.y + inset;
                            views.icon.setFrame(ns_rect(Frame::new(
                                glyph.x + inset,
                                frame.height - top - ROW_ICON,
                                ROW_ICON,
                                ROW_ICON,
                            )));
                        }
                        put_in(&views.title, &views.fill, slots.title, frame.height);
                        if let Some(sub) = slots.sub {
                            put_in(&views.sub, &views.fill, sub, frame.height);
                        }
                        if let Some(trail) = slots.trail {
                            put_in(&views.trail, &views.fill, trail, frame.height);
                        }
                    }
                    _ => {}
                }
            }
        });
    }

    /// Узлы частей для `ui.inspect` под узлом `parent`: заголовки `<parent>.section.<n>` с
    /// `.title` (имя узла — название как есть) и `.detail`, строки `<parent>.row.<id>` с `.icon`,
    /// `.title`, `.sub` и `.trail`. Пустой текст справа узла не даёт. Ключи сверки — как у
    /// `bodyKeys` прототипа: заголовки и строки нумеруются по порядку тела, подпись строки —
    /// `<ключ строки>.label`.
    pub(crate) fn inspect(&self, parent: &str) -> Vec<InspectNode> {
        let ink = style::rgba(&layer::ns_color(self.theme.get().colors.text_2));
        let parts = self.parts.borrow();
        let sections = self.sections.borrow();
        let rows = self.rows.borrow();
        let mut nodes = Vec::new();
        let keys = part_keys(parent, &parts);
        for ((part, slot), key) in parts.iter().zip(self.slots.borrow().iter()).zip(keys) {
            match (part, slot) {
                (SheetPart::Section { title, count }, Slot::Section(at)) => {
                    let Some(views) = sections.get(*at) else {
                        continue;
                    };
                    let id = key;
                    let title_id = format!("{id}.title");
                    let mut node =
                        inspect::typeset_node(&title_id, "SectionTitle", parent, &views.title)
                            .with_ck(title_id.clone());
                    node.facts.label = Some(title.clone());
                    nodes.push(node);
                    if count.is_some() {
                        let detail = format!("{id}.detail");
                        nodes.push(
                            inspect::typeset_node(&detail, "SectionDetail", parent, &views.count)
                                .with_ck(detail.clone()),
                        );
                    }
                }
                (SheetPart::Row(row), Slot::Row(at)) => {
                    let Some(views) = rows.get(*at) else {
                        continue;
                    };
                    let id = format!("{parent}.row.{}", row.id);
                    let ck = key;
                    let mut node =
                        inspect::node(&id, "SheetRow", Some(parent), &views.fill, None, None)
                            .with_ck(ck.clone());
                    node.facts.label = Some(row.title.clone());
                    nodes.push(node);
                    if let Some(name) = row.icon.as_deref() {
                        nodes.push(
                            inspect::node(
                                &format!("{id}.icon"),
                                "Icon",
                                Some(&id),
                                &views.icon,
                                None,
                                None,
                            )
                            .with_icon(name, ROW_ICON, ink)
                            .with_ck(format!("{ck}.icon")),
                        );
                    }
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
                    if row.trail.as_deref().is_some_and(|trail| !trail.is_empty()) {
                        nodes.push(
                            inspect::typeset_node(
                                &format!("{id}.trail"),
                                "Label",
                                &id,
                                &views.trail,
                            )
                            .with_ck(format!("{ck}.trail")),
                        );
                    }
                }
                _ => {}
            }
        }
        nodes
    }
}

/// Ключи сверки частей тела под узлом `parent` по `bodyKeys` прототипа: заголовки —
/// `<parent>.section.<n>`, строки — `<parent>.row.<n>`, каждый ряд нумеруется по порядку тела.
#[must_use]
pub(crate) fn part_keys(parent: &str, parts: &[SheetPart]) -> Vec<String> {
    let (mut sections, mut rows) = (0, 0);
    parts
        .iter()
        .map(|part| match part {
            SheetPart::Section { .. } => {
                sections += 1;
                format!("{parent}.section.{sections}")
            }
            SheetPart::Row(_) => {
                rows += 1;
                format!("{parent}.row.{rows}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINES: OverviewLines = OverviewLines {
        body: 18.0,
        caption: 15.0,
        row: 26.0,
    };

    fn section(title: &str, count: Option<&str>) -> SheetPart {
        SheetPart::Section {
            title: title.to_owned(),
            count: count.map(str::to_owned),
        }
    }

    fn row(id: &str, sub: Option<&str>) -> SheetPart {
        SheetPart::Row(SheetRow {
            id: id.to_owned(),
            icon: None,
            title: id.to_owned(),
            sub: sub.map(str::to_owned),
            trail: None,
        })
    }

    /// Заголовок — 4 + 30 во всю ширину, строка — `--row` с полями 4 по краям, строка с подписью —
    /// 2 + 18 + 15 + 2.
    #[test]
    fn parts_stack_at_the_prototype_heights() {
        let parts = [
            section("Состав", Some("2")),
            row("a", None),
            row("b", Some("Поручение")),
            section("Будут забыты", None),
            row("c", None),
        ];
        let (frames, height) = sheet_rows_layout(442.0, &parts, LINES);
        assert_eq!(
            frames,
            vec![
                Frame::new(0.0, 4.0, 442.0, 30.0),
                Frame::new(4.0, 34.0, 434.0, 26.0),
                Frame::new(4.0, 60.0, 434.0, 37.0),
                Frame::new(0.0, 101.0, 442.0, 30.0),
                Frame::new(4.0, 131.0, 434.0, 26.0),
            ]
        );
        assert_eq!(height, 157.0);
    }

    /// Высота тела из строк не зависит от ширины; пустое место — высота владельца.
    #[test]
    fn body_height_comes_from_the_parts_or_the_owner() {
        let parts = vec![section("Состав", Some("1")), row("a", None)];
        assert_eq!(SheetBodyContent::Parts(parts).height(LINES), Some(60.0));
        assert_eq!(SheetBodyContent::Parts(Vec::new()).height(LINES), Some(0.0));
        assert_eq!(SheetBodyContent::Blank(900.0).height(LINES), Some(900.0));
    }

    /// Строка выше `--row`, если текст с полями выше её.
    #[test]
    fn tall_text_grows_the_row() {
        let lines = OverviewLines {
            body: 24.0,
            caption: 0.0,
            row: 26.0,
        };
        let (frames, height) = sheet_rows_layout(100.0, &[row("a", None)], lines);
        assert_eq!(frames, vec![Frame::new(4.0, 0.0, 92.0, 28.0)]);
        assert_eq!(height, 28.0);
    }

    /// Ключи — `bodyKeys` прототипа: заголовки и строки нумеруются каждый своим счётом по порядку
    /// тела, а не по id строки.
    #[test]
    fn keys_number_sections_and_rows_in_body_order() {
        let parts = [
            section("Сначала завершите работу", None),
            section("alpha", None),
            row("alpha:c1", Some("Поручение")),
            section("Будут забыты", Some("2")),
            row("beta", None),
            row("gamma", None),
        ];
        assert_eq!(
            part_keys("sheet.body.content", &parts),
            [
                "sheet.body.content.section.1",
                "sheet.body.content.section.2",
                "sheet.body.content.row.1",
                "sheet.body.content.section.3",
                "sheet.body.content.row.2",
                "sheet.body.content.row.3",
            ]
        );
    }
}
