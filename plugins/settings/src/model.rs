//! Модель «Настроек» без UI: разделы, строки разделов из проекций, курсор, фильтр, данные панели и
//! представление по геометрии. Значения настроек, видимость зон и привязки клавиш в данные панели не
//! входят: строки собираются из проекций хоста при каждом показе.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shellio_layout::{Geometry, MinSize, Rect, SizeClass, Zone};
use shellio_plugin_api::{
    Cardinality, CommandSpec, EditorRowView, Intent, KeyDefault, KeymapProjection, Manifest,
    PanelModel, Presentation, Projections, Reach, Refusal, Region, RouteView,
    SETTING_CROSS_ATTENTION, SETTING_THEME, SettingsProjection, SizeVariants, ThemeView,
    VariantTable, Via, ZoneSet, ZonesProjection,
};
use shellio_theme::METRICS;

/// Открыть раздел: курсор переходит в его содержимое.
pub const SECTION: &str = "settings.section";
/// К списку разделов.
pub const BACK: &str = "settings.back";
/// Записать курсор панели: раздел, область, строку и запрос поля «Найти команду». Его шлёт вид
/// после движения списка и ввода в поле.
pub const CURSOR: &str = "settings.cursor";
/// «Записать сочетание» команды под курсором раздела «Клавиши».
pub const RECORD: &str = "settings.record";
/// «Убрать привязку команды» под курсором раздела «Клавиши».
pub const UNBIND: &str = "settings.unbind";
/// Ввод в поле «Найти команду» раздела «Клавиши»: у панели нет получателя режима `Input`, и `i`
/// раздела ставит ввод в поле этим действием.
pub const FIND: &str = "settings.find";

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
        CommandSpec {
            name: RECORD,
            args: "{}",
            title: "",
        },
        CommandSpec {
            name: UNBIND,
            args: "{}",
            title: "",
        },
        CommandSpec {
            name: FIND,
            args: "{}",
            title: "",
        },
    ],
    keymap: &[
        KeyDefault {
            action: RECORD,
            key: "r",
        },
        KeyDefault {
            action: UNBIND,
            key: "x",
        },
        KeyDefault {
            action: FIND,
            key: "i",
        },
    ],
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
    Keys,
}

impl SectionId {
    pub const ALL: [Self; 3] = [Self::General, Self::Appearance, Self::Keys];

    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Appearance => "appearance",
            Self::Keys => "keys",
        }
    }

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::General => "Общие",
            Self::Appearance => "Оформление",
            Self::Keys => "Клавиши",
        }
    }

    #[must_use]
    pub const fn icon(self) -> &'static str {
        match self {
            Self::General => "sliders",
            Self::Appearance => "sun",
            Self::Keys => "keys",
        }
    }

    /// Постоянные строки раздела в порядке показа: строки, которых в обстановке нет, тоже здесь.
    /// Строки раздела «Клавиши» — цели проекции клавиш, постоянных у него нет.
    #[must_use]
    pub const fn rows(self) -> &'static [RowId] {
        match self {
            Self::General => &[
                RowId::Workbench,
                RowId::ZoneLeft,
                RowId::ZoneRight,
                RowId::ZoneBottom,
                RowId::Cross,
                RowId::Keys,
            ],
            Self::Appearance => &[RowId::System, RowId::Light, RowId::Dark],
            Self::Keys => &[],
        }
    }

    /// Первая постоянная строка раздела: курсор нового раздела. У раздела «Клавиши» её нет —
    /// курсор без строки стоит на первой показанной цели.
    #[must_use]
    pub const fn first(self) -> Option<RowId> {
        match self.rows() {
            [first, ..] => Some(*first),
            [] => None,
        }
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
    /// «Клавиши навигации» раздела «Общие»: открывает раздел «Клавиши».
    Keys,
    System,
    Light,
    Dark,
}

impl RowId {
    /// Раздел строки.
    #[must_use]
    pub const fn section(self) -> SectionId {
        match self {
            Self::Workbench
            | Self::ZoneLeft
            | Self::ZoneRight
            | Self::ZoneBottom
            | Self::Cross
            | Self::Keys => SectionId::General,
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
            Self::Keys => "keys",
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

/// Цель строки раздела «Клавиши»: действие вместе с `args`, как строка проекции клавиш.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Value>,
}

impl Target {
    #[must_use]
    pub fn of(row: &EditorRowView) -> Self {
        Self {
            action: row.action.clone(),
            args: row.args.clone(),
        }
    }

    /// Строка проекции с этой целью.
    #[must_use]
    pub fn is(&self, row: &EditorRowView) -> bool {
        row.action == self.action && row.args == self.args
    }

    /// `args` намерений `keymap.record` и `keymap.unbind`: `{action, args?}`.
    #[must_use]
    pub fn body(&self) -> Value {
        match &self.args {
            Some(args) => json!({ "action": self.action, "args": args }),
            None => json!({ "action": self.action }),
        }
    }

    /// Id строки списка: имя действия, с `args` — через пробел их JSON.
    #[must_use]
    pub fn id(&self) -> String {
        match &self.args {
            Some(args) => format!("{} {args}", self.action),
            None => self.action.clone(),
        }
    }
}

/// Строка под курсором: постоянная строка раздела или цель раздела «Клавиши». В данных панели
/// постоянная строка — её id строкой, цель — объект `{action, args?}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RowKey {
    Fixed(RowId),
    Target(Target),
}

impl RowKey {
    /// Id строки списка.
    #[must_use]
    pub fn id(&self) -> String {
        match self {
            Self::Fixed(row) => row.id().to_owned(),
            Self::Target(target) => target.id(),
        }
    }
}

/// Строка курсора принадлежит разделу: постоянная — своему, цель и пустой курсор — разделу
/// «Клавиши».
fn row_in(section: SectionId, row: Option<&RowKey>) -> Result<(), String> {
    match (section, row) {
        (_, Some(RowKey::Fixed(row))) if row.section() == section => Ok(()),
        (_, Some(RowKey::Fixed(row))) => Err(format!(
            "строка «{}» не из раздела «{}»",
            row.id(),
            section.id()
        )),
        (SectionId::Keys, Some(RowKey::Target(_)) | None) => Ok(()),
        (SectionId::General | SectionId::Appearance, Some(RowKey::Target(_))) => Err(format!(
            "цель строки клавиш не из раздела «{}»",
            section.id()
        )),
        (SectionId::General | SectionId::Appearance, None) => {
            Err(format!("у раздела «{}» не названа строка", section.id()))
        }
    }
}

/// Данные панели: раздел, область и строка под курсором, запрос поля «Найти команду».
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawState")]
pub struct State {
    pub section: SectionId,
    pub area: Area,
    /// Строка содержимого под курсором — строка раздела `section`. `None` — только в разделе
    /// «Клавиши»: курсор на первой показанной строке.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<RowKey>,
    /// Запрос поля «Найти команду» раздела «Клавиши». Переход между разделами его не снимает.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub query: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawState {
    section: SectionId,
    area: Area,
    #[serde(default)]
    row: Option<RowKey>,
    #[serde(default)]
    query: String,
}

impl TryFrom<RawState> for State {
    type Error = String;

    fn try_from(raw: RawState) -> Result<Self, Self::Error> {
        row_in(raw.section, raw.row.as_ref())?;
        Ok(Self {
            section: raw.section,
            area: raw.area,
            row: raw.row,
            query: raw.query,
        })
    }
}

impl State {
    /// Список разделов, курсор на разделе `section`.
    #[must_use]
    pub fn list(section: SectionId) -> Self {
        Self {
            section,
            area: Area::List,
            row: section.first().map(RowKey::Fixed),
            query: String::new(),
        }
    }

    /// Содержимое раздела `section`, курсор на его первой строке.
    #[must_use]
    pub fn content(section: SectionId) -> Self {
        Self {
            area: Area::Content,
            ..Self::list(section)
        }
    }

    /// Открыть раздел `section`: курсор в содержимом. Строка того же раздела и запрос поля
    /// остаются.
    #[must_use]
    pub fn open(&self, section: SectionId) -> Self {
        if section == self.section {
            Self {
                area: Area::Content,
                ..self.clone()
            }
        } else {
            Self {
                query: self.query.clone(),
                ..Self::content(section)
            }
        }
    }

    /// К списку разделов: раздел, строка и запрос остаются.
    #[must_use]
    pub fn back(&self) -> Self {
        Self {
            area: Area::List,
            ..self.clone()
        }
    }

    /// Новый запрос поля «Найти команду»: в разделе «Клавиши» курсор встаёт на первую строку
    /// выдачи (прототип: `onBind` поля `keyFilter`).
    #[must_use]
    pub fn find(&self, query: &str) -> Self {
        let row = match self.section {
            SectionId::Keys => None,
            SectionId::General | SectionId::Appearance => self.row.clone(),
        };
        Self {
            row,
            query: query.to_owned(),
            ..self.clone()
        }
    }

    /// Цель под курсором раздела «Клавиши».
    #[must_use]
    pub fn target(&self) -> Option<&Target> {
        match &self.row {
            Some(RowKey::Target(target)) => Some(target),
            Some(RowKey::Fixed(_)) | None => None,
        }
    }

    /// `args` действия [`CURSOR`], которое записывает этот курсор.
    #[must_use]
    pub fn cursor_args(&self) -> Value {
        let mut args = json!({
            "section": self.section.id(),
            "area": match self.area {
                Area::List => "list",
                Area::Content => "content",
            },
        });
        if let Some(row) = &self.row {
            args["row"] = json!(row);
        }
        if !self.query.is_empty() {
            args["query"] = json!(self.query);
        }
        args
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
        #[serde(default)]
        row: Option<RowKey>,
        #[serde(default)]
        query: String,
    },
    #[serde(rename = "settings.record")]
    Record {},
    #[serde(rename = "settings.unbind")]
    Unbind {},
    #[serde(rename = "settings.find")]
    Find {},
}

/// Причина отказа: раздела нет среди показанных.
pub const SECTION_UNKNOWN: &str = "section_unknown";
/// Причина отказа: строка не из названного раздела.
pub const ROW_FOREIGN: &str = "row_not_in_section";
/// Причина отказа: действие исполняет вид панели — цель под курсором знает только он.
pub const VIEW_ACTION: &str = "view_action";

/// Контрол в правой части строки.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Control {
    Toggle(bool),
    Radio(bool),
}

/// Намерение закрытого списка с `args`.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub intent: Intent,
    pub args: Value,
}

/// Что делает строка на `l`, `Enter` и нажатие контрола.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Намерение уходит хосту.
    Ask(Ask),
    /// Курсор переходит в раздел.
    Open(SectionId),
}

/// Строка содержимого раздела.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: RowKey,
    pub title: String,
    pub sub: Option<String>,
    pub icon: Option<String>,
    pub control: Option<Control>,
    /// Плашки клавиш справа: последовательности всех слотов по порядку, каждая — аккордами.
    /// Пустой список — «Не назначено», `None` — у строки клавиш нет.
    pub keys: Option<Vec<Vec<String>>>,
    pub act: Act,
}

/// Обстановка, из которой собираются строки: проекции хоста.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub settings: SettingsProjection,
    pub zones: ZonesProjection,
    /// Подпись строки «Рабочая область»: «<проект> / <область>». `None` — области нет, строки нет.
    pub workbench: Option<String>,
    /// Строки раздела «Клавиши»: цели таблицы хоста с привязками из снимка службы keymap.
    pub keymap: KeymapProjection,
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
/// Строка «Клавиши навигации» раздела «Общие» (прототип).
pub const KEYS_ROW_TITLE: &str = "Клавиши навигации";
pub const KEYS_ROW_SUB: &str = "Настроить команды и последовательности";
/// Поле над строками раздела «Клавиши» и его подсказка (прототип).
pub const QUERY_LABEL: &str = "Найти команду";
pub const QUERY_PLACEHOLDER: &str = "Название, команда или клавиши";
/// Правая часть строки цели без привязок.
pub const UNBOUND: &str = "Не назначено";
/// Значок строки цели, у которой в таблице хоста значка нет (прототип: `c.icon || 'keys'`).
pub const KEY_ICON: &str = "keys";
/// Заголовок и кнопка баннера сообщения раздела «Клавиши».
pub const NOTICE_TITLE: &str = "Сохранено";
pub const NOTICE_DISMISS: &str = "Закрыть";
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

fn fixed(
    id: RowId,
    title: &str,
    sub: Option<String>,
    icon: Option<&str>,
    control: Option<Control>,
    act: Act,
) -> Row {
    Row {
        id: RowKey::Fixed(id),
        title: title.to_owned(),
        sub,
        icon: icon.map(str::to_owned),
        control,
        keys: None,
        act,
    }
}

fn zone_row(id: RowId, title: &str, shown: bool, intent: Intent) -> Row {
    fixed(
        id,
        title,
        Some(if shown { SHOWN } else { HIDDEN }.to_owned()),
        None,
        Some(Control::Toggle(shown)),
        Act::Ask(Ask {
            intent,
            args: json!({}),
        }),
    )
}

fn theme_row(id: RowId, title: &str, icon: &str, theme: ThemeView, now: ThemeView) -> Row {
    fixed(
        id,
        title,
        None,
        Some(icon),
        Some(Control::Radio(theme == now)),
        Act::Ask(Ask {
            intent: Intent::SettingsSet,
            args: SettingsProjection::set_args(SETTING_THEME, json!(theme.as_str())),
        }),
    )
}

/// Строка цели раздела «Клавиши»: значок, название, подпись — группа или имя действия, справа
/// плашки клавиш всех слотов или «Не назначено» (прототип: строки `case 'keys'`). `l` и `Enter` —
/// «Записать сочетание».
fn key_row(view: &EditorRowView) -> Row {
    let target = Target::of(view);
    let icon = if view.icon.is_empty() {
        KEY_ICON.to_owned()
    } else {
        view.icon.clone()
    };
    Row {
        title: view.title.clone(),
        sub: Some(view.group.clone().unwrap_or_else(|| view.action.clone())),
        icon: Some(icon),
        control: None,
        keys: Some(view.sequences()),
        act: Act::Ask(Ask {
            intent: Intent::KeymapRecord,
            args: target.body(),
        }),
        id: RowKey::Target(target),
    }
}

/// Текст отбора строки цели: название, имя действия, группа и клавиши (прототип: `commandList`).
fn key_text(view: &EditorRowView) -> String {
    let keys = view
        .slots
        .iter()
        .flat_map(|slot| slot.keys.iter().map(|key| key.sequence.as_str()))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "{} {} {} {keys}",
        view.title,
        view.action,
        view.group.as_deref().unwrap_or_default()
    )
}

/// Строка цели проходит и фильтр панели, и запрос поля «Найти команду».
#[must_use]
pub fn key_matches(view: &EditorRowView, filter: &str, query: &str) -> bool {
    let text = key_text(view);
    matches(&text, filter) && matches(&text, query)
}

/// Строки раздела в обстановке `facts` без фильтра и запроса, строки за признаками модели тоже.
#[must_use]
pub fn rows(section: SectionId, facts: &Facts) -> Vec<Row> {
    let zones = facts.zones;
    let settings = facts.settings;
    match section {
        SectionId::General => {
            let workbench = facts.workbench.as_ref().map(|label| {
                fixed(
                    RowId::Workbench,
                    "Рабочая область",
                    Some(label.clone()),
                    Some("grid"),
                    None,
                    Act::Ask(Ask {
                        intent: Intent::WorkbenchSwitcher,
                        args: json!({}),
                    }),
                )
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
                    fixed(
                        RowId::Cross,
                        "Показывать внимание других воркспейсов",
                        Some(CROSS_SUB.to_owned()),
                        None,
                        Some(Control::Toggle(settings.cross_attention)),
                        Act::Ask(Ask {
                            intent: Intent::SettingsSet,
                            args: SettingsProjection::set_args(
                                SETTING_CROSS_ATTENTION,
                                json!(!settings.cross_attention),
                            ),
                        }),
                    ),
                    fixed(
                        RowId::Keys,
                        KEYS_ROW_TITLE,
                        Some(KEYS_ROW_SUB.to_owned()),
                        Some(KEY_ICON),
                        None,
                        Act::Open(SectionId::Keys),
                    ),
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
        SectionId::Keys => facts.keymap.rows.iter().map(key_row).collect(),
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
        None => row.title.clone(),
    };
    matches(&text, filter)
}

/// Сообщение раздела «Клавиши» после снятия привязки.
#[must_use]
pub fn unbound_notice(title: &str) -> String {
    format!("Привязка команды «{title}» снята.")
}

/// Сообщение раздела «Клавиши» — баннер «Сохранено» (правило «Сообщение раздела»). Живёт в виде,
/// а не в данных панели: исход записи приходит телу своего поколения. Уходит кнопкой «Закрыть», со
/// следующим изменением таблицы клавиш и при уходе из раздела.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notice {
    text: Option<String>,
}

impl Notice {
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// Исход записи или снятия: снимок, который его дал, приходит раньше сообщения.
    pub fn show(&mut self, text: impl Into<String>) {
        self.text = Some(text.into());
    }

    /// «Закрыть».
    pub fn dismiss(&mut self) {
        self.text = None;
    }

    /// Новые строки клавиш. Повтор той же проекции сообщение не снимает.
    pub fn keymap(&mut self, before: &KeymapProjection, after: &KeymapProjection) {
        if before != after {
            self.text = None;
        }
    }

    /// Новый курсор панели: уход из раздела «Клавиши» снимает сообщение.
    pub fn cursor(&mut self, state: &State) {
        if state.section != SectionId::Keys {
            self.text = None;
        }
    }
}

/// Действие раздела «Клавиши», которое исполняет вид: оно действует только на видимое содержимое
/// раздела.
#[must_use]
pub fn keys_action(action: &str) -> bool {
    KeyCommand::of(action).is_some() || action == FIND
}

/// Действие раздела «Клавиши» над строкой под курсором.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyCommand {
    /// [`RECORD`].
    Record,
    /// [`UNBIND`].
    Unbind,
}

impl KeyCommand {
    /// Действие манифеста по имени.
    #[must_use]
    pub fn of(action: &str) -> Option<Self> {
        match action {
            RECORD => Some(Self::Record),
            UNBIND => Some(Self::Unbind),
            _ => None,
        }
    }
}

/// Намерение действия раздела «Клавиши» и название цели для сообщения.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyAsk {
    pub ask: Ask,
    pub title: String,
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
/// открыть его — отказ `section_unknown`. Строка, которая открывает скрытый раздел, тоже скрыта.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    /// Раздел «Оформление» показан.
    pub appearance: bool,
    /// Раздел «Клавиши» и строка «Клавиши навигации» раздела «Общие» показаны.
    pub keys: bool,
}

impl Model {
    /// Модель поставки. Раздел «Клавиши» скрыт, пока его не откроет видимая задача плана.
    pub const SHIPPED: Self = Self {
        appearance: true,
        keys: false,
    };

    /// Раздел показан в списке.
    #[must_use]
    pub const fn shows(&self, section: SectionId) -> bool {
        match section {
            SectionId::General => true,
            SectionId::Appearance => self.appearance,
            SectionId::Keys => self.keys,
        }
    }

    fn shows_row(&self, row: &Row) -> bool {
        match row.act {
            Act::Open(section) => self.shows(section),
            Act::Ask(_) => true,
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

    /// Строки содержимого раздела курсора, суженные фильтром. Строки раздела «Клавиши» сужают
    /// вместе фильтр и запрос поля по названию, имени действия, группе и клавишам.
    #[must_use]
    pub fn rows(&self, state: &State, facts: &Facts, filter: &str) -> Vec<Row> {
        match state.section {
            SectionId::Keys => facts
                .keymap
                .rows
                .iter()
                .filter(|view| key_matches(view, filter, &state.query))
                .map(key_row)
                .collect(),
            SectionId::General | SectionId::Appearance => rows(state.section, facts)
                .into_iter()
                .filter(|row| self.shows_row(row) && row_matches(row, filter))
                .collect(),
        }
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

    /// Позиция строки курсора среди показанных строк: курсор без строки — первая из них.
    #[must_use]
    pub fn row_at(state: &State, rows: &[Row]) -> Option<usize> {
        match &state.row {
            Some(key) => rows.iter().position(|row| row.id == *key),
            None => (!rows.is_empty()).then_some(0),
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
            Area::Content => Self::row_at(state, &self.rows(state, facts, filter)),
        }
    }

    /// Строка содержимого под курсором: строка курсора или первая показанная.
    #[must_use]
    pub fn current(&self, state: &State, facts: &Facts, filter: &str) -> Option<Row> {
        let rows = self.rows(state, facts, filter);
        let at = Self::row_at(state, &rows).unwrap_or_default();
        rows.into_iter().nth(at)
    }

    /// Курсор после движения списка. В списке курсор — раздел, в содержимом — строка.
    #[must_use]
    pub fn step(&self, state: &State, facts: &Facts, filter: &str, step: Move) -> State {
        let at = self.cursor(state, facts, filter);
        match state.area {
            Area::List => {
                let sections = self.sections(state, filter);
                match moved(at, sections.len(), step).map(|index| sections[index]) {
                    Some(section) if section != state.section => State {
                        query: state.query.clone(),
                        ..State::list(section)
                    },
                    Some(_) | None => state.clone(),
                }
            }
            Area::Content => {
                let rows = self.rows(state, facts, filter);
                match moved(at, rows.len(), step).map(|index| rows[index].id.clone()) {
                    Some(row) => State {
                        row: Some(row),
                        ..state.clone()
                    },
                    None => state.clone(),
                }
            }
        }
    }

    /// Курсор после смены фильтра или обстановки: если раздел или строка под ним выдачу не прошли,
    /// курсор встаёт на первый показанный. Пустая выдача курсор не трогает.
    #[must_use]
    pub fn refilter(&self, state: &State, facts: &Facts, filter: &str) -> State {
        if self.cursor(state, facts, filter).is_some() {
            return state.clone();
        }
        match state.area {
            Area::List => match self.sections(state, filter).first() {
                Some(&section) => State {
                    query: state.query.clone(),
                    ..State::list(section)
                },
                None => state.clone(),
            },
            Area::Content => match self.rows(state, facts, filter).into_iter().next() {
                Some(row) => State {
                    row: Some(row.id),
                    ..state.clone()
                },
                None => state.clone(),
            },
        }
    }

    /// `l` и `Enter`: в списке — открыть раздел под курсором, в содержимом — действие строки.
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
            Area::Content => match self.current(state, facts, filter) {
                Some(row) => match row.act {
                    Act::Ask(ask) => Activation::Ask(ask),
                    Act::Open(section) => Activation::Cursor(state.open(section)),
                },
                None => Activation::Nothing,
            },
        }
    }

    /// Действие раздела «Клавиши» ([`RECORD`], [`UNBIND`]) над строкой под курсором. Оно действует
    /// только на видимое содержимое этого раздела: в другом разделе, в списке разделов вглубь и
    /// без строк — `None`.
    #[must_use]
    pub fn key_ask(
        &self,
        state: &State,
        facts: &Facts,
        filter: &str,
        layout: &Layout,
        command: KeyCommand,
    ) -> Option<KeyAsk> {
        if !self.keys_visible(state, layout) {
            return None;
        }
        let row = self.current(state, facts, filter)?;
        let RowKey::Target(target) = &row.id else {
            return None;
        };
        let intent = match command {
            KeyCommand::Record => Intent::KeymapRecord,
            KeyCommand::Unbind => Intent::KeymapUnbind,
        };
        Some(KeyAsk {
            ask: Ask {
                intent,
                args: target.body(),
            },
            title: row.title,
        })
    }

    /// Содержимое раздела «Клавиши» показано: раздел есть, курсор в нём, и содержимое видно —
    /// колонками или вглубь из содержимого (прототип: `inSection`).
    #[must_use]
    pub fn keys_visible(&self, state: &State, layout: &Layout) -> bool {
        let visible = layout.columns.is_some() || state.area == Area::Content;
        self.shows(SectionId::Keys) && state.section == SectionId::Keys && visible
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
            None => Ok(state.clone()),
        }
    }

    fn apply(&self, state: &State, command: Command) -> Result<State, Refusal> {
        match command {
            Command::Section { id } => Ok(state.open(self.shown(id)?)),
            Command::Back {} => Ok(state.back()),
            Command::Cursor {
                section,
                area,
                row,
                query,
            } => {
                let section = self.shown(section)?;
                row_in(section, row.as_ref())
                    .map_err(|message| Refusal::new("row", ROW_FOREIGN, message))?;
                Ok(State {
                    section,
                    area,
                    row,
                    query,
                })
            }
            Command::Record {} | Command::Unbind {} | Command::Find {} => Err(Refusal::new(
                "name",
                VIEW_ACTION,
                "действие исполняет вид панели: цель под курсором знает только он",
            )),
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
    /// Раздел открывается из списка, назад — из содержимого. Действия строки раздела «Клавиши»
    /// вглубь из списка разделов достижимы через раскрытие раздела.
    fn adapt(&self, geometry: &Geometry, state: &State) -> Presentation {
        let Geometry { width, height, .. } = *geometry;
        let columns = layout(geometry).columns;
        let regions = match columns {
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
        let content = columns.is_some() || state.area == Area::Content;
        Presentation {
            variant: variant(geometry),
            regions,
            reach: MANIFEST
                .commands
                .iter()
                .map(|spec| Reach {
                    action: spec.name,
                    via: if keys_action(spec.name) && !content {
                        Via::Drill
                    } else {
                        Via::Direct
                    },
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests;
