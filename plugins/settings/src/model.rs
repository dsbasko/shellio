//! Модель «Настроек» без UI: разделы, строки разделов из проекций, курсор, фильтр, данные панели и
//! представление по геометрии. Значения настроек и видимость зон в данные панели не входят: строки
//! собираются из проекций хоста при каждом показе.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shellio_layout::{Geometry, MinSize, Rect, SizeClass, Zone};
use shellio_plugin_api::{
    Cardinality, CommandSpec, Intent, Manifest, PanelModel, Presentation, Projections, Reach,
    Refusal, Region, RouteView, SETTING_CROSS_ATTENTION, SETTING_THEME, SettingsProjection,
    SizeVariants, ThemeView, VariantTable, Via, ZoneSet, ZonesProjection,
};
use shellio_theme::METRICS;

/// Открыть раздел: курсор переходит в его содержимое.
pub const SECTION: &str = "settings.section";
/// К списку разделов.
pub const BACK: &str = "settings.back";
/// Записать курсор панели: раздел, область и строку. Его шлёт вид после движения списка.
pub const CURSOR: &str = "settings.cursor";

pub const MANIFEST: Manifest = Manifest {
    id: "settings",
    title: "Настройки",
    icon: "gear",
    placements: ZoneSet::ALL,
    default_zone: Zone::Center,
    cardinality: Cardinality::PerApp,
    min_size: MinSize {
        width: 300.0,
        height: 200.0,
    },
    commands: &[
        CommandSpec {
            name: SECTION,
            args: r#"{"id":"general"}"#,
            title: "",
        },
        CommandSpec {
            name: BACK,
            args: "{}",
            title: "",
        },
        CommandSpec {
            name: CURSOR,
            args: r#"{"section":"general","area":"content","row":"zone-left"}"#,
            title: "",
        },
    ],
    keymap: &[],
    list_keys: true,
    filter: true,
    input: false,
    state_version: 1,
    builtin: true,
};

/// Список разделов и содержимое вглубь.
pub const DRILL: &str = "drill";
/// Центр и низ: разделы колонкой и содержимое рядом от [`COLUMNS_FROM`] точек, высокие строки.
pub const COLUMNS: &str = "columns";
/// Центр и низ в классе `ShortBar`: как [`COLUMNS`], строки обычной высоты.
pub const BAR: &str = "bar";

/// Регион списка разделов.
pub const SECTIONS_REGION: &str = "sections";
/// Регион содержимого раздела.
pub const CONTENT_REGION: &str = "content";

const fn everywhere(variant: &'static str) -> SizeVariants {
    SizeVariants {
        narrow: variant,
        regular: variant,
        wide: variant,
        short_bar: variant,
    }
}

const WIDE_ZONE: SizeVariants = SizeVariants {
    narrow: DRILL,
    regular: COLUMNS,
    wide: COLUMNS,
    short_bar: BAR,
};

/// Вариант зависит от зоны и класса размера. Колонки зависят ещё и от ширины ([`layout`]): порог
/// 620 точек лежит внутри класса `Regular`, вариант от него не меняется.
pub const VARIANTS: VariantTable = VariantTable {
    left: everywhere(DRILL),
    right: everywhere(DRILL),
    center: WIDE_ZONE,
    bottom: WIDE_ZONE,
};

/// Ширина тела центра и низа, с которой разделы и содержимое стоят рядом (прототип:
/// `geo.width >= 620`).
pub const COLUMNS_FROM: f64 = 620.0;
/// Колонка разделов рядом с содержимым.
pub const SECTIONS_COLUMN: f64 = 180.0;
/// Колонка разделов в классе `Wide`.
pub const SECTIONS_COLUMN_WIDE: f64 = 210.0;
/// Линия между колонками.
pub const DIVIDER: f64 = METRICS.line;

/// Раскладка тела по геометрии части зоны.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// Ширина колонки разделов рядом с содержимым. `None` — разделы и содержимое вглубь.
    pub columns: Option<f64>,
    /// Высокие строки прототипа (`tall`), в классе `ShortBar` — обычные.
    pub tall: bool,
}

/// Раскладка по правилу «Представления»: сбоку, в классе `Narrow` и уже 620 точек — вглубь, в центре
/// и внизу от 620 точек — колонки.
#[must_use]
pub fn layout(geometry: &Geometry) -> Layout {
    let beside = match geometry.zone {
        Zone::Left => false,
        Zone::Right => false,
        Zone::Center | Zone::Bottom => {
            geometry.size != SizeClass::Narrow && geometry.width >= COLUMNS_FROM
        }
    };
    let column = match geometry.size {
        SizeClass::Wide => SECTIONS_COLUMN_WIDE,
        SizeClass::Narrow | SizeClass::Regular | SizeClass::ShortBar => SECTIONS_COLUMN,
    };
    Layout {
        columns: beside.then_some(column),
        tall: geometry.size != SizeClass::ShortBar,
    }
}

fn variant(geometry: &Geometry) -> &'static str {
    match geometry.zone {
        Zone::Left => DRILL,
        Zone::Right => DRILL,
        Zone::Center => WIDE_ZONE.get(geometry.size),
        Zone::Bottom => WIDE_ZONE.get(geometry.size),
    }
}

fn region(name: &'static str, x: f64, width: f64, height: f64) -> Region {
    Region {
        name,
        frame: Rect {
            x,
            y: 0.0,
            width,
            height,
        },
    }
}

/// Раздел панели. Порядок — порядок прототипа.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SectionId {
    General,
    Appearance,
}

impl SectionId {
    pub const ALL: [Self; 2] = [Self::General, Self::Appearance];

    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Appearance => "appearance",
        }
    }

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::General => "Общие",
            Self::Appearance => "Оформление",
        }
    }

    #[must_use]
    pub const fn icon(self) -> &'static str {
        match self {
            Self::General => "sliders",
            Self::Appearance => "sun",
        }
    }

    /// Строки раздела в порядке показа: строки, которых в обстановке нет, тоже здесь.
    #[must_use]
    pub const fn rows(self) -> &'static [RowId] {
        match self {
            Self::General => &[
                RowId::Workbench,
                RowId::ZoneLeft,
                RowId::ZoneRight,
                RowId::ZoneBottom,
                RowId::Cross,
            ],
            Self::Appearance => &[RowId::System, RowId::Light, RowId::Dark],
        }
    }

    /// Первая строка раздела: курсор нового раздела.
    #[must_use]
    pub const fn first(self) -> RowId {
        self.rows()[0]
    }
}

/// Строка раздела.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RowId {
    Workbench,
    ZoneLeft,
    ZoneRight,
    ZoneBottom,
    Cross,
    System,
    Light,
    Dark,
}

impl RowId {
    /// Раздел строки.
    #[must_use]
    pub const fn section(self) -> SectionId {
        match self {
            Self::Workbench | Self::ZoneLeft | Self::ZoneRight | Self::ZoneBottom | Self::Cross => {
                SectionId::General
            }
            Self::System | Self::Light | Self::Dark => SectionId::Appearance,
        }
    }

    /// Id строки прототипа: ключ строки тела.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Workbench => "workbench",
            Self::ZoneLeft => "zone-left",
            Self::ZoneRight => "zone-right",
            Self::ZoneBottom => "zone-bottom",
            Self::Cross => "cross",
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

/// Область под курсором: список разделов или содержимое раздела.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Area {
    #[default]
    List,
    Content,
}

/// Данные панели: раздел, область и строка под курсором.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawState")]
pub struct State {
    pub section: SectionId,
    pub area: Area,
    /// Строка содержимого под курсором. Всегда строка раздела `section`.
    pub row: RowId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawState {
    section: SectionId,
    area: Area,
    row: RowId,
}

impl TryFrom<RawState> for State {
    type Error = String;

    fn try_from(raw: RawState) -> Result<Self, Self::Error> {
        if raw.row.section() != raw.section {
            return Err(format!(
                "строка «{}» не из раздела «{}»",
                raw.row.id(),
                raw.section.id()
            ));
        }
        Ok(Self {
            section: raw.section,
            area: raw.area,
            row: raw.row,
        })
    }
}

impl State {
    /// Список разделов, курсор на разделе `section`.
    #[must_use]
    pub const fn list(section: SectionId) -> Self {
        Self {
            section,
            area: Area::List,
            row: section.first(),
        }
    }

    /// Содержимое раздела `section`, курсор на его первой строке.
    #[must_use]
    pub const fn content(section: SectionId) -> Self {
        Self {
            section,
            area: Area::Content,
            row: section.first(),
        }
    }

    /// Открыть раздел `section`: курсор в содержимом. Строка того же раздела остаётся.
    #[must_use]
    pub fn open(self, section: SectionId) -> Self {
        if section == self.section {
            Self {
                area: Area::Content,
                ..self
            }
        } else {
            Self::content(section)
        }
    }

    /// К списку разделов: раздел и строка остаются.
    #[must_use]
    pub const fn back(self) -> Self {
        Self {
            area: Area::List,
            ..self
        }
    }

    /// `args` действия [`CURSOR`], которое записывает этот курсор.
    #[must_use]
    pub fn cursor_args(&self) -> Value {
        json!({
            "section": self.section.id(),
            "area": match self.area {
                Area::List => "list",
                Area::Content => "content",
            },
            "row": self.row.id(),
        })
    }
}

/// Контекст `open` и `reopen`: раздел, который показать.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Args {
    pub section: Option<SectionId>,
}

#[derive(Deserialize)]
#[serde(tag = "name", content = "args", deny_unknown_fields)]
pub enum Command {
    #[serde(rename = "settings.section")]
    Section { id: SectionId },
    #[serde(rename = "settings.back")]
    Back {},
    #[serde(rename = "settings.cursor")]
    Cursor {
        section: SectionId,
        area: Area,
        row: RowId,
    },
}

/// Причина отказа: раздела нет среди показанных.
pub const SECTION_UNKNOWN: &str = "section_unknown";
/// Причина отказа: строка не из названного раздела.
pub const ROW_FOREIGN: &str = "row_not_in_section";

/// Контрол в правой части строки.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Control {
    Toggle(bool),
    Radio(bool),
}

/// Что делает строка на `l`, `Enter` и нажатие контрола: намерение закрытого списка с `args`.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub intent: Intent,
    pub args: Value,
}

/// Строка содержимого раздела.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: RowId,
    pub title: &'static str,
    pub sub: Option<String>,
    pub icon: Option<&'static str>,
    pub control: Option<Control>,
    pub ask: Ask,
}

/// Обстановка, из которой собираются строки: проекции хоста.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub settings: SettingsProjection,
    pub zones: ZonesProjection,
    /// Подпись строки «Рабочая область»: «<проект> / <область>». `None` — области нет, строки нет.
    pub workbench: Option<String>,
}

/// Подпись «<проект> / <область>» открытой рабочей области окна.
#[must_use]
pub fn workbench_label(projections: &Projections) -> Option<String> {
    let RouteView::Workbench { workbench, .. } = projections.route.as_ref()? else {
        return None;
    };
    let project = projections.current()?;
    let area = project
        .workbenches
        .iter()
        .find(|node| node.id == *workbench)?;
    Some(format!("{} / {}", project.title, area.title))
}

/// Подпись строки зоны.
pub const SHOWN: &str = "Показана";
pub const HIDDEN: &str = "Скрыта";
/// Подпись строки «Показывать внимание других воркспейсов» (прототип).
pub const CROSS_SUB: &str =
    "Число у переключателя: агент ждёт ответа или упал запуск. Названия только в его списке";
/// Строка-пояснение под строками раздела «Оформление».
pub const APPEARANCE_NOTE: &str = "Контраст и движение берутся из настроек системы.";
/// Заголовок строки контекста над списком разделов.
pub const SECTIONS_TITLE: &str = "Разделы";
/// Пустая выдача фильтра в списке разделов (прототип).
pub const NO_SECTION: &str = "Раздел не найден";
/// Пустая выдача фильтра в содержимом раздела.
pub const NO_ROWS: &str = "Ничего не найдено";
/// Кнопка пустой выдачи.
pub const CLEAR_FILTER: &str = "Сбросить фильтр";
/// Кнопка строки контекста в представлении вглубь.
pub const TO_SECTIONS: &str = "К разделам";

fn zone_row(id: RowId, title: &'static str, shown: bool, intent: Intent) -> Row {
    Row {
        id,
        title,
        sub: Some(if shown { SHOWN } else { HIDDEN }.to_owned()),
        icon: None,
        control: Some(Control::Toggle(shown)),
        ask: Ask {
            intent,
            args: json!({}),
        },
    }
}

fn theme_row(
    id: RowId,
    title: &'static str,
    icon: &'static str,
    theme: ThemeView,
    now: ThemeView,
) -> Row {
    Row {
        id,
        title,
        sub: None,
        icon: Some(icon),
        control: Some(Control::Radio(theme == now)),
        ask: Ask {
            intent: Intent::SettingsSet,
            args: SettingsProjection::set_args(SETTING_THEME, json!(theme.as_str())),
        },
    }
}

/// Строки раздела в обстановке `facts` без фильтра.
#[must_use]
pub fn rows(section: SectionId, facts: &Facts) -> Vec<Row> {
    let zones = facts.zones;
    let settings = facts.settings;
    match section {
        SectionId::General => {
            let workbench = facts.workbench.as_ref().map(|label| Row {
                id: RowId::Workbench,
                title: "Рабочая область",
                sub: Some(label.clone()),
                icon: Some("grid"),
                control: None,
                ask: Ask {
                    intent: Intent::WorkbenchSwitcher,
                    args: json!({}),
                },
            });
            workbench
                .into_iter()
                .chain([
                    zone_row(
                        RowId::ZoneLeft,
                        "Левая зона",
                        zones.left,
                        Intent::LayoutToggleNavigator,
                    ),
                    zone_row(
                        RowId::ZoneRight,
                        "Правая зона",
                        zones.right,
                        Intent::LayoutToggleRight,
                    ),
                    zone_row(
                        RowId::ZoneBottom,
                        "Нижняя зона",
                        zones.bottom,
                        Intent::LayoutToggleBottom,
                    ),
                    Row {
                        id: RowId::Cross,
                        title: "Показывать внимание других воркспейсов",
                        sub: Some(CROSS_SUB.to_owned()),
                        icon: None,
                        control: Some(Control::Toggle(settings.cross_attention)),
                        ask: Ask {
                            intent: Intent::SettingsSet,
                            args: SettingsProjection::set_args(
                                SETTING_CROSS_ATTENTION,
                                json!(!settings.cross_attention),
                            ),
                        },
                    },
                ])
                .collect()
        }
        SectionId::Appearance => {
            let now = settings.theme;
            vec![
                theme_row(
                    RowId::System,
                    "Системная тема",
                    "appearanceSystem",
                    ThemeView::System,
                    now,
                ),
                theme_row(RowId::Light, "Светлая тема", "sun", ThemeView::Light, now),
                theme_row(RowId::Dark, "Тёмная тема", "moon", ThemeView::Dark, now),
            ]
        }
    }
}

/// Совпадение текста с запросом фильтра без учёта регистра (прототип: `S.match`): подстрока или
/// буквы запроса по порядку. Пустой запрос совпадает со всем.
#[must_use]
pub fn matches(text: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let text = text.to_lowercase();
    let query = query.to_lowercase();
    if text.contains(&query) {
        return true;
    }
    let mut rest = text.chars();
    query.chars().all(|wanted| rest.any(|seen| seen == wanted))
}

fn row_matches(row: &Row, filter: &str) -> bool {
    let text = match &row.sub {
        Some(sub) => format!("{} {sub}", row.title),
        None => row.title.to_owned(),
    };
    matches(&text, filter)
}

/// Движение курсора списка. Страница — число строк, которые видно.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Down,
    Up,
    Top,
    Bottom,
    PageDown(usize),
    PageUp(usize),
}

/// Позиция после движения `step` от `at` в списке из `len` строк. `None` у `at` — курсора в списке
/// нет: вниз и вверх ставят его на первую строку.
fn moved(at: Option<usize>, len: usize, step: Move) -> Option<usize> {
    let last = len.checked_sub(1)?;
    let index = match (at, step) {
        (_, Move::Top) => 0,
        (_, Move::Bottom) => last,
        (None, _) => 0,
        (Some(at), Move::Down) => at.saturating_add(1),
        (Some(at), Move::Up) => at.saturating_sub(1),
        (Some(at), Move::PageDown(page)) => at.saturating_add(page.max(1)),
        (Some(at), Move::PageUp(page)) => at.saturating_sub(page.max(1)),
    };
    Some(index.min(last))
}

/// Итог `l` и `Enter`: новый курсор или намерение строки.
#[derive(Clone, Debug, PartialEq)]
pub enum Activation {
    /// Курсор перешёл: раздел открыт.
    Cursor(State),
    /// Строка под курсором изменилась: намерение уходит хосту.
    Ask(Ask),
    /// Под курсором ничего нет.
    Nothing,
}

/// Модель панели с признаками разделов, которые поставка может скрыть. Раздел строится задачами
/// без вида раньше своей видимой задачи и до неё скрыт: скрытый раздел не попадает в список, а
/// открыть его — отказ `section_unknown`. Поставка показывает все разделы.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    /// Раздел «Оформление» показан.
    pub appearance: bool,
}

impl Model {
    /// Модель поставки: все разделы показаны.
    pub const SHIPPED: Self = Self { appearance: true };

    /// Раздел показан в списке.
    #[must_use]
    pub const fn shows(&self, section: SectionId) -> bool {
        match section {
            SectionId::General => true,
            SectionId::Appearance => self.appearance,
        }
    }

    /// Показанные разделы по порядку без фильтра.
    #[must_use]
    pub fn all_sections(&self) -> Vec<SectionId> {
        SectionId::ALL
            .into_iter()
            .filter(|&section| self.shows(section))
            .collect()
    }

    /// Разделы списка: фильтр сужает их, только когда курсор в списке (прототип: `sectionList`).
    #[must_use]
    pub fn sections(&self, state: &State, filter: &str) -> Vec<SectionId> {
        self.all_sections()
            .into_iter()
            .filter(|section| state.area == Area::Content || matches(section.title(), filter))
            .collect()
    }

    /// Строки содержимого раздела курсора, суженные фильтром.
    #[must_use]
    pub fn rows(&self, state: &State, facts: &Facts, filter: &str) -> Vec<Row> {
        rows(state.section, facts)
            .into_iter()
            .filter(|row| row_matches(row, filter))
            .collect()
    }

    /// Пустая выдача фильтра в области курсора: заголовок пустого состояния. В представлении вглубь
    /// видна одна область, в колонках — обе, и заголовок у каждой свой ([`NO_SECTION`],
    /// [`NO_ROWS`]).
    #[must_use]
    pub fn empty(
        &self,
        state: &State,
        facts: &Facts,
        filter: &str,
        area: Area,
    ) -> Option<&'static str> {
        match area {
            Area::List => self
                .sections(state, filter)
                .is_empty()
                .then_some(NO_SECTION),
            Area::Content => self
                .rows(state, facts, filter)
                .is_empty()
                .then_some(NO_ROWS),
        }
    }

    /// Позиция курсора среди показанных разделов или строк его области.
    #[must_use]
    pub fn cursor(&self, state: &State, facts: &Facts, filter: &str) -> Option<usize> {
        match state.area {
            Area::List => self
                .sections(state, filter)
                .iter()
                .position(|&section| section == state.section),
            Area::Content => self
                .rows(state, facts, filter)
                .iter()
                .position(|row| row.id == state.row),
        }
    }

    /// Курсор после движения списка. В списке курсор — раздел, в содержимом — строка.
    #[must_use]
    pub fn step(&self, state: &State, facts: &Facts, filter: &str, step: Move) -> State {
        let at = self.cursor(state, facts, filter);
        match state.area {
            Area::List => {
                let sections = self.sections(state, filter);
                match moved(at, sections.len(), step).map(|index| sections[index]) {
                    Some(section) if section != state.section => State::list(section),
                    Some(_) | None => *state,
                }
            }
            Area::Content => {
                let rows = self.rows(state, facts, filter);
                match moved(at, rows.len(), step).map(|index| rows[index].id) {
                    Some(row) => State { row, ..*state },
                    None => *state,
                }
            }
        }
    }

    /// Курсор после смены фильтра: если раздел или строка под ним выдачу не прошли, курсор встаёт на
    /// первый показанный. Пустая выдача курсор не трогает.
    #[must_use]
    pub fn refilter(&self, state: &State, facts: &Facts, filter: &str) -> State {
        if self.cursor(state, facts, filter).is_some() {
            return *state;
        }
        match state.area {
            Area::List => match self.sections(state, filter).first() {
                Some(&section) => State::list(section),
                None => *state,
            },
            Area::Content => match self.rows(state, facts, filter).first() {
                Some(row) => State {
                    row: row.id,
                    ..*state
                },
                None => *state,
            },
        }
    }

    /// `l` и `Enter`: в списке — открыть раздел под курсором, в содержимом — изменить строку.
    #[must_use]
    pub fn activate(&self, state: &State, facts: &Facts, filter: &str) -> Activation {
        match state.area {
            Area::List => {
                let sections = self.sections(state, filter);
                let section = sections
                    .iter()
                    .find(|&&section| section == state.section)
                    .or_else(|| sections.first());
                match section {
                    Some(&section) => Activation::Cursor(state.open(section)),
                    None => Activation::Nothing,
                }
            }
            Area::Content => {
                let rows = self.rows(state, facts, filter);
                match rows
                    .iter()
                    .find(|row| row.id == state.row)
                    .or_else(|| rows.first())
                {
                    Some(row) => Activation::Ask(row.ask.clone()),
                    None => Activation::Nothing,
                }
            }
        }
    }

    fn shown(&self, section: SectionId) -> Result<SectionId, Refusal> {
        if self.shows(section) {
            Ok(section)
        } else {
            Err(Refusal::new(
                "section",
                SECTION_UNKNOWN,
                format!("раздела «{}» в панели нет", section.id()),
            ))
        }
    }
}

impl PanelModel for Model {
    type State = State;
    type Args = Args;
    type Command = Command;

    fn manifest(&self) -> &'static Manifest {
        &MANIFEST
    }

    fn init(&self, args: Option<Args>) -> Result<State, Refusal> {
        match args.and_then(|args| args.section) {
            Some(section) => Ok(State::content(self.shown(section)?)),
            None => Ok(State::list(SectionId::General)),
        }
    }

    fn reopen(&self, state: &State, args: Option<Args>) -> Result<State, Refusal> {
        match args.and_then(|args| args.section) {
            Some(section) => Ok(state.open(self.shown(section)?)),
            None => Ok(*state),
        }
    }

    fn apply(&self, state: &State, command: Command) -> Result<State, Refusal> {
        match command {
            Command::Section { id } => Ok(state.open(self.shown(id)?)),
            Command::Back {} => Ok(state.back()),
            Command::Cursor { section, area, row } => {
                let section = self.shown(section)?;
                if row.section() != section {
                    return Err(Refusal::new(
                        "row",
                        ROW_FOREIGN,
                        format!("строка «{}» не из раздела «{}»", row.id(), section.id()),
                    ));
                }
                Ok(State { section, area, row })
            }
        }
    }

    fn migrate(&self, from: u32, _data: Value) -> Result<State, Refusal> {
        Err(Refusal::new(
            "panel",
            "state_version_unknown",
            format!("у плагина «{}» нет данных версии {from}", MANIFEST.id),
        ))
    }

    /// Вглубь — один регион области курсора, в колонках — разделы и содержимое рядом через линию.
    /// Каждое действие прямое: раздел открывается из списка, назад — из содержимого.
    fn adapt(&self, geometry: &Geometry, state: &State) -> Presentation {
        let Geometry { width, height, .. } = *geometry;
        let regions = match layout(geometry).columns {
            Some(column) => vec![
                region(SECTIONS_REGION, 0.0, column, height),
                region(
                    CONTENT_REGION,
                    column + DIVIDER,
                    width - column - DIVIDER,
                    height,
                ),
            ],
            None => {
                let name = match state.area {
                    Area::List => SECTIONS_REGION,
                    Area::Content => CONTENT_REGION,
                };
                vec![region(name, 0.0, width, height)]
            }
        };
        Presentation {
            variant: variant(geometry),
            regions,
            reach: MANIFEST
                .commands
                .iter()
                .map(|spec| Reach {
                    action: spec.name,
                    via: Via::Direct,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests;
