//! Сцена на общих входных данных (ADR-0037, «Сцена на общих входных данных») и ожидаемый состав.
//!
//! Сцена задаёт входы состояния: записи мира (воркспейсы, проекты, рабочие области, причины,
//! маршрут), отсутствующие возможности версии, каталог плагинов в порядке регистрации, вкладки каждой части и
//! активную панель, фокус, доступность пунктов с причинами и выбор оформления. Прототип загружает
//! её вместо стартового мира, продукт создаёт ту же сцену штатным CLI. Состав — семантические узлы
//! состояния, которые сверяются до сопоставления элементов по ключам.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{Error, Zone};

/// Кардинальность плагина: имена продукта (`shellio_plugin_api::manifest::Cardinality`), чтобы
/// сценарий сверки создавал сцену штатным CLI из того же файла.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cardinality {
    Multi,
    PerWorkbench,
    PerProject,
    PerWorkspace,
    PerApp,
}

/// Наименьший размер тела в точках.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

/// Запись каталога плагинов.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plugin {
    pub id: String,
    pub title: String,
    /// Имя значка набора `P`.
    pub icon: String,
    pub cardinality: Cardinality,
    pub placements: Vec<Zone>,
    pub default_zone: Zone,
    pub min_size: Size,
    /// Возможности поставленного плагина.
    #[serde(default, skip_serializing_if = "Capabilities::is_none")]
    pub capabilities: Capabilities,
    /// Строки провайдера поиска плагина в новой группе «Демо» палитры, в порядке провайдера:
    /// прототип строит из них тихую группу после известных (ADR-0008, «Провайдер поиска»).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub search: Vec<SearchRow>,
}

/// Строка провайдера поиска: местный id строки (`<плагин>:<id>` в выдаче продукта) и название.
/// Подпись и значок строки — название и значок плагина.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchRow {
    pub id: String,
    pub title: String,
}

/// Возможности плагина в поставленном продукте: от них зависит режим клавиатуры. Без поля плагин
/// ввода не принимает, списка и фильтра не объявляет.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capabilities {
    /// У панели есть получатель ввода.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub input: bool,
    /// Панель обрабатывает движения списка (`list_keys` манифеста).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub list_keys: bool,
    /// Панель принимает фильтр (`filter` манифеста).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub filter: bool,
}

impl Capabilities {
    fn is_none(&self) -> bool {
        *self == Self::default()
    }
}

/// Вкладка части.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneTab {
    pub plugin: String,
    #[serde(default)]
    pub active: bool,
}

/// Часть зоны со своими вкладками.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenePart {
    pub tabs: Vec<SceneTab>,
}

/// Видимая зона.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneZone {
    pub zone: Zone,
    pub parts: Vec<ScenePart>,
}

/// Место фокуса: зона и номер части с единицы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartRef {
    pub zone: Zone,
    pub part: usize,
}

/// Доступность пункта (меню, выбора) с причиной недоступности.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Availability {
    pub item: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Выбор оформления.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    Light,
    Dark,
    System,
}

/// Режим клавиатуры на плашке строки статуса.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StatusMode {
    #[default]
    Nav,
    Input,
}

/// Сводки строки статуса: их задаёт сцена, а не демо-мир прототипа. Чего сцена не назвала, того
/// в строке нет.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneStatus {
    /// Плашка режима клавиатуры.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<StatusMode>,
    /// Сообщение слота строки статуса.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Сводка правой части строки: нагрузка приложения целиком, готовый текст. Других сводок
    /// справа у сцены нет: чего сцена не назвала, того правая часть не показывает.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<String>,
}

impl SceneStatus {
    /// Контролы строки статуса по порядку на экране: ключи сверки. Плашка режима есть всегда:
    /// её рисует общая левая часть строки, а не список сцены.
    pub fn controls(&self) -> Vec<String> {
        let load = self.load.as_ref().map(|_| "status.load");
        std::iter::once("status.mode")
            .chain(load)
            .map(str::to_owned)
            .collect()
    }
}

/// Возможности версии, которые сцена может назвать отсутствующими.
pub const CAPABILITIES: &[&str] = &[
    "clone",
    "worktree",
    "workbench_templates",
    "plugin.agent",
    "plugin.nvim",
];

/// Источники мира сцены (`sources`): элемент без источника в мире сцены показывается только при
/// своём слове. `branches` — у рабочих областей есть ветки, `accounts` — у воркспейсов есть
/// аккаунты, `cause_cancel` — у причин есть поставщик отмены.
pub const SOURCES: &[&str] = &["branches", "accounts", "cause_cancel"];

/// Проект мира сцены. Имя — стабильное имя записи: рецепты ссылаются на него, а не на id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneProject {
    pub name: String,
    /// Проект показан в списке навигатора.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub listed: bool,
    /// Проект убран из каталога.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
    /// Время открытия: секунд назад от времени подготовки сцены. Без поля проект не открывался.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened_ago_s: Option<u64>,
    /// Имена рабочих областей по порядку.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workbenches: Vec<String>,
}

/// Воркспейс мира сцены.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneWorkspace {
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<SceneProject>,
}

/// Причина мира сцены: фикстура источников будущих фаз. Шаг `set_cause` ставит и снимает её по
/// имени.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneCause {
    pub name: String,
    pub project: String,
    /// Вид причины под именем `query.causes`.
    pub kind: String,
    /// Текст причины; без него текстом служит имя.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Связанные проекты по стабильным именам: другой конец поручения.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<String>,
    /// Причина стоит с начала сцены: подготовка пишет её в фикстуру профиля до повторного
    /// запуска владельца.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on: bool,
}

/// Подготовленный каталог шага `register_projects` и поиска в папке: `count` папок с `.git`
/// под именами `<prefix>-001`… в каталоге `<каталог сцены>/<name>`, где каталог сцены —
/// родитель `roots`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneFixture {
    pub name: String,
    pub prefix: String,
    pub count: usize,
}

impl SceneFixture {
    /// Имена проектов фикстуры по порядку.
    pub fn projects(&self) -> impl Iterator<Item = String> + '_ {
        (1..=self.count).map(|n| format!("{}-{n:03}", self.prefix))
    }
}

/// Маршрут сцены: активный воркспейс и открытая рабочая область проекта. Без проекта — Home.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneRoute {
    pub workspace: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workbench: Option<String>,
}

/// Мир сцены. Сцена без записей проектов оставляет проект и рабочую область подготовке: вид
/// таких сцен их не показывает.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct World {
    pub workspaces: Vec<SceneWorkspace>,
    pub route: SceneRoute,
    /// Каталог корней проектов: корень проекта — `<roots>/<имя>`. Паспорт и продукт показывают
    /// один путь.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roots: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub causes: Vec<SceneCause>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixtures: Vec<SceneFixture>,
}

fn named(name: &str) -> bool {
    !name.is_empty() && name.trim() == name
}

impl World {
    pub fn workspace(&self, name: &str) -> Option<&SceneWorkspace> {
        self.workspaces.iter().find(|w| w.name == name)
    }

    /// Проект по стабильному имени и его воркспейс.
    pub fn project(&self, name: &str) -> Option<(&SceneWorkspace, &SceneProject)> {
        self.workspaces
            .iter()
            .find_map(|w| w.projects.iter().find(|p| p.name == name).map(|p| (w, p)))
    }

    pub fn cause(&self, name: &str) -> Option<&SceneCause> {
        self.causes.iter().find(|c| c.name == name)
    }

    pub fn fixture(&self, name: &str) -> Option<&SceneFixture> {
        self.fixtures.iter().find(|f| f.name == name)
    }

    /// Правила мира: имена воркспейсов, проектов и причин названы и не повторяются, убранный
    /// проект не стоит в списке, маршрут и причины ссылаются на существующие записи, корни
    /// проектов — абсолютный каталог.
    fn check(&self) -> Result<(), String> {
        if self.workspaces.is_empty() {
            return Err("в мире нет воркспейса".to_owned());
        }
        let mut workspaces = BTreeSet::new();
        let mut projects = BTreeSet::new();
        for workspace in &self.workspaces {
            if !named(&workspace.name) || !workspaces.insert(workspace.name.as_str()) {
                return Err(format!(
                    "воркспейс «{}» не назван или повторяется",
                    workspace.name
                ));
            }
            for project in &workspace.projects {
                if !named(&project.name)
                    || project.name.contains('/')
                    || !projects.insert(project.name.as_str())
                {
                    return Err(format!(
                        "проект «{}» не назван именем каталога или повторяется",
                        project.name
                    ));
                }
                if project.removed && project.listed {
                    return Err(format!("проект «{}» убран и стоит в списке", project.name));
                }
                let mut workbenches = BTreeSet::new();
                for workbench in &project.workbenches {
                    if !named(workbench) || !workbenches.insert(workbench.as_str()) {
                        return Err(format!(
                            "проект «{}»: область «{workbench}» не названа или повторяется",
                            project.name
                        ));
                    }
                }
            }
        }
        if let Some(roots) = &self.roots
            && (!roots.starts_with('/') || roots.ends_with('/'))
        {
            return Err(format!("каталог корней «{roots}» не абсолютный путь"));
        }
        if !projects.is_empty() && self.roots.is_none() {
            return Err("у мира с проектами нет каталога корней".to_owned());
        }
        let route = &self.route;
        let workspace = self
            .workspace(&route.workspace)
            .ok_or_else(|| format!("маршрут: воркспейса «{}» нет", route.workspace))?;
        match (&route.project, &route.workbench) {
            (None, None) => {}
            (Some(project), Some(workbench)) => {
                let found = workspace
                    .projects
                    .iter()
                    .find(|p| &p.name == project)
                    .ok_or_else(|| format!("маршрут: проекта «{project}» в воркспейсе нет"))?;
                if !found.workbenches.contains(workbench) {
                    return Err(format!("маршрут: области «{workbench}» у проекта нет"));
                }
            }
            _ => return Err("маршрут называет проект и область вместе".to_owned()),
        }
        let mut causes = BTreeSet::new();
        for cause in &self.causes {
            if !named(&cause.name) || !named(&cause.kind) || !causes.insert(cause.name.as_str()) {
                return Err(format!(
                    "причина «{}» не названа или повторяется",
                    cause.name
                ));
            }
            if !projects.contains(cause.project.as_str()) {
                return Err(format!(
                    "причина «{}»: проекта «{}» нет",
                    cause.name, cause.project
                ));
            }
            if cause.title.as_deref().is_some_and(|title| !named(title)) {
                return Err(format!("причина «{}»: пустой текст", cause.name));
            }
            let mut related = BTreeSet::new();
            for other in &cause.related {
                if other == &cause.project
                    || !projects.contains(other.as_str())
                    || !related.insert(other.as_str())
                {
                    return Err(format!(
                        "причина «{}»: связанного проекта «{other}» нет, он повторяется или совпадает с её проектом",
                        cause.name
                    ));
                }
            }
        }
        let mut fixtures = BTreeSet::new();
        for fixture in &self.fixtures {
            let plain = |name: &str| named(name) && !name.contains('/') && !name.starts_with('.');
            if !plain(&fixture.name) || !plain(&fixture.prefix) || !fixtures.insert(&fixture.name) {
                return Err(format!(
                    "фикстура «{}» не названа именем каталога или повторяется",
                    fixture.name
                ));
            }
            if fixture.count == 0 || fixture.count > 999 {
                return Err(format!(
                    "фикстура «{}»: число папок вне 1…999",
                    fixture.name
                ));
            }
            if self.roots.is_none() {
                return Err(format!(
                    "фикстура «{}»: у мира нет каталога корней",
                    fixture.name
                ));
            }
            if let Some(taken) = fixture.projects().find(|p| projects.contains(p.as_str())) {
                return Err(format!(
                    "фикстура «{}»: проект «{taken}» уже есть в мире",
                    fixture.name
                ));
            }
        }
        Ok(())
    }
}

/// Сцена.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    /// Записи мира сцены: воркспейсы, проекты, рабочие области, причины и маршрут.
    pub world: World,
    pub catalog: Vec<Plugin>,
    pub zones: Vec<SceneZone>,
    pub focus: PartRef,
    #[serde(default)]
    pub availability: Vec<Availability>,
    pub appearance: Appearance,
    /// Режим клавиатуры сцены: его цвет берут тон фокуса и линия под активной вкладкой
    /// (ADR-0027). Продукт до P1.6 знает только навигацию.
    #[serde(default)]
    pub mode: StatusMode,
    /// Сводки строки статуса.
    #[serde(default)]
    pub status: SceneStatus,
    /// Действия, которых в мире сцены нет, под именами команд прототипа (`palette`): подсказки
    /// строки статуса их не называют.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands_absent: Vec<String>,
    /// Возможности, которых в версии мира сцены нет (`CAPABILITIES`): контрол виден недоступным
    /// с объяснением, действие не вызывается. Мир будущих версий признак не задаёт.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities_absent: Vec<String>,
    /// Источники мира сцены (`SOURCES`). Без поля мир сцены источников не имеет.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
}

impl Scene {
    pub fn parse(place: &str, text: &str) -> Result<Self, Error> {
        let scene: Scene =
            serde_json::from_str(text).map_err(|e| Error::new(place, e.to_string()))?;
        scene.check().map_err(|reason| Error::new(place, reason))?;
        Ok(scene)
    }

    /// Название активного воркспейса сцены: подпись кнопки воркспейса в заголовке.
    pub fn workspace(&self) -> &str {
        &self.world.route.workspace
    }

    /// Внутренние правила сцены: мир и возможности по своим правилам, каталог без повторов, размещения допустимы, вкладки ссылаются на
    /// каталог и стоят в разрешённой зоне, в каждой части ровно одна активная вкладка, фокус
    /// указывает на существующую часть.
    pub fn check(&self) -> Result<(), String> {
        self.world.check()?;
        let mut capabilities = BTreeSet::new();
        for capability in &self.capabilities_absent {
            if !CAPABILITIES.contains(&capability.as_str())
                || !capabilities.insert(capability.as_str())
            {
                return Err(format!(
                    "capabilities_absent: возможность «{capability}» неизвестна или повторяется"
                ));
            }
        }
        let mut sources = BTreeSet::new();
        for source in &self.sources {
            if !SOURCES.contains(&source.as_str()) || !sources.insert(source.as_str()) {
                return Err(format!(
                    "sources: источник «{source}» неизвестен или повторяется"
                ));
            }
        }
        let mut ids = BTreeSet::new();
        for plugin in &self.catalog {
            if !ids.insert(plugin.id.as_str()) {
                return Err(format!("плагин «{}» повторяется в каталоге", plugin.id));
            }
            if plugin.placements.is_empty() || !plugin.placements.contains(&plugin.default_zone) {
                return Err(format!(
                    "плагин «{}»: зона по умолчанию вне размещений",
                    plugin.id
                ));
            }
            if plugin.min_size.width == 0 || plugin.min_size.height == 0 {
                return Err(format!("плагин «{}»: пустой min_size", plugin.id));
            }
            let mut rows = BTreeSet::new();
            for row in &plugin.search {
                if row.id.trim().is_empty() || row.title.trim().is_empty() {
                    return Err(format!(
                        "плагин «{}»: строка поиска без id или названия",
                        plugin.id
                    ));
                }
                if !rows.insert(row.id.as_str()) {
                    return Err(format!(
                        "плагин «{}»: строка поиска «{}» повторяется",
                        plugin.id, row.id
                    ));
                }
            }
        }
        let mut absent = BTreeSet::new();
        for command in &self.commands_absent {
            if command.trim().is_empty() || !absent.insert(command.as_str()) {
                return Err(format!(
                    "commands_absent: команда «{command}» пуста или повторяется"
                ));
            }
        }
        let mut zones = BTreeSet::new();
        for zone in &self.zones {
            if !zones.insert(zone.zone) {
                return Err(format!("зона {} повторяется", zone.zone));
            }
            if zone.parts.is_empty() {
                return Err(format!("видимая зона {} без частей", zone.zone));
            }
            for (i, part) in zone.parts.iter().enumerate() {
                let place = format!("зона {}, часть {}", zone.zone, i + 1);
                if !part.tabs.is_empty() && part.tabs.iter().filter(|t| t.active).count() != 1 {
                    return Err(format!("{place}: ровно одна активная вкладка"));
                }
                for tab in &part.tabs {
                    let plugin = self
                        .catalog
                        .iter()
                        .find(|p| p.id == tab.plugin)
                        .ok_or_else(|| {
                            format!("{place}: плагина «{}» нет в каталоге", tab.plugin)
                        })?;
                    if !plugin.placements.contains(&zone.zone) {
                        return Err(format!(
                            "{place}: плагин «{}» не размещается в зоне",
                            tab.plugin
                        ));
                    }
                }
            }
        }
        let focused = self
            .zones
            .iter()
            .find(|z| z.zone == self.focus.zone)
            .is_some_and(|z| (1..=z.parts.len()).contains(&self.focus.part));
        if !focused {
            return Err("фокус указывает на несуществующую часть".to_owned());
        }
        Ok(())
    }

    /// Состав сцены без шагов рецепта: тела частей с вкладками — `ready`, без вкладок — `empty`.
    pub fn composition(&self) -> Composition {
        let zones = self
            .zones
            .iter()
            .map(|zone| {
                let parts = zone
                    .parts
                    .iter()
                    .map(|part| PartComposition {
                        tabs: part.tabs.iter().map(|t| t.plugin.clone()).collect(),
                        active: part.tabs.iter().position(|t| t.active).map(|i| i + 1),
                        body: if part.tabs.is_empty() {
                            BodyMode::Empty
                        } else {
                            BodyMode::Ready
                        },
                        tools: if part.tabs.is_empty() || is_column(zone.zone, part) {
                            Vec::new()
                        } else {
                            PART_TOOLS.iter().map(|t| (*t).to_owned()).collect()
                        },
                    })
                    .collect();
                (zone.zone, parts)
            })
            .collect();
        Composition {
            zones,
            focus: Some(self.focus),
            menu: None,
            titlebar: TITLEBAR_CONTROLS.iter().map(|c| (*c).to_owned()).collect(),
            statusline: self.status.controls(),
        }
    }
}

/// Контролы заголовка по порядку на экране: ключи сверки. Третья кнопка зон — кнопка правой
/// стороны окна, что бы она ни переключала.
pub const TITLEBAR_CONTROLS: &[&str] = &[
    "chrome.window.close",
    "chrome.window.minimize",
    "chrome.window.zoom",
    "chrome.workspace",
    "chrome.search",
    "chrome.zones.left",
    "chrome.zones.bottom",
    "chrome.zones.right",
    "chrome.appearance",
];

/// Колонка навигатора: левая часть с единственной вкладкой навигатора. Она не делится
/// (ADR-0031) и рисуется без строки вкладок.
fn is_column(zone: Zone, part: &ScenePart) -> bool {
    zone == Zone::Left && part.tabs.len() == 1 && part.tabs[0].plugin == COLUMN_PLUGIN
}

/// Плагин колонки навигатора.
pub const COLUMN_PLUGIN: &str = "navigator";

/// Контролы строки вкладок части с вкладками без шагов рецепта, по порядку: сегменты `{tool}`.
pub const PART_TOOLS: &[&str] = &["split", "zoom", "menu"];

/// Режим тела части.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyMode {
    Ready,
    /// Заглушка «Развернуть» ниже `min_size`.
    Stub,
    /// Заглушка статуса панели.
    StatusStub,
    Empty,
}

/// Состав части: типы плагинов вкладок по порядку, номер активной вкладки, режим тела и
/// контролы строки вкладок по порядку (сегменты `{tool}` ключа).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartComposition {
    pub tabs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<usize>,
    pub body: BodyMode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
}

/// Пункт открытого меню или выбора.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MenuItem {
    pub title: String,
    pub enabled: bool,
}

/// Ожидаемый состав состояния.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Composition {
    /// Видимые зоны и их части по порядку на экране.
    pub zones: BTreeMap<Zone, Vec<PartComposition>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<PartRef>,
    /// Пункты открытого меню или выбора по порядку.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub menu: Option<Vec<MenuItem>>,
    /// Видимые контролы заголовка по порядку: ключи сверки.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub titlebar: Vec<String>,
    /// Видимые контролы строки статуса по порядку: ключи сверки.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub statusline: Vec<String>,
}

impl Composition {
    /// Расхождения наблюдаемого состава с ожидаемым, по одному на узел.
    pub fn diff(&self, observed: &Composition) -> Vec<String> {
        let mut out = Vec::new();
        for zone in Zone::ALL {
            match (self.zones.get(&zone), observed.zones.get(&zone)) {
                (None, None) => {}
                (Some(_), None) => out.push(format!("зона {zone}: ожидается видимой, скрыта")),
                (None, Some(_)) => out.push(format!("зона {zone}: ожидается скрытой, видима")),
                (Some(want), Some(got)) => {
                    if want.len() != got.len() {
                        out.push(format!(
                            "зона {zone}: частей ожидается {}, наблюдается {}",
                            want.len(),
                            got.len()
                        ));
                        continue;
                    }
                    for (i, (w, g)) in want.iter().zip(got).enumerate() {
                        let place = format!("зона {zone}, часть {}", i + 1);
                        if w.tabs != g.tabs {
                            out.push(format!(
                                "{place}: вкладки ожидаются {:?}, наблюдаются {:?}",
                                w.tabs, g.tabs
                            ));
                        }
                        if w.active != g.active {
                            out.push(format!(
                                "{place}: активная вкладка ожидается {:?}, наблюдается {:?}",
                                w.active, g.active
                            ));
                        }
                        if w.body != g.body {
                            out.push(format!(
                                "{place}: тело ожидается {:?}, наблюдается {:?}",
                                w.body, g.body
                            ));
                        }
                        if w.tools != g.tools {
                            out.push(format!(
                                "{place}: контролы строки вкладок ожидаются {:?}, наблюдаются {:?}",
                                w.tools, g.tools
                            ));
                        }
                    }
                }
            }
        }
        if self.focus.is_some() && self.focus != observed.focus {
            out.push(format!(
                "фокус ожидается {:?}, наблюдается {:?}",
                self.focus, observed.focus
            ));
        }
        if self.menu != observed.menu {
            out.push(format!(
                "меню ожидается {:?}, наблюдается {:?}",
                self.menu, observed.menu
            ));
        }
        if self.titlebar != observed.titlebar {
            out.push(format!(
                "контролы заголовка ожидаются {:?}, наблюдаются {:?}",
                self.titlebar, observed.titlebar
            ));
        }
        if self.statusline != observed.statusline {
            out.push(format!(
                "контролы строки статуса ожидаются {:?}, наблюдаются {:?}",
                self.statusline, observed.statusline
            ));
        }
        out
    }

    /// Число частей каждой видимой зоны.
    pub fn parts(&self) -> BTreeMap<Zone, usize> {
        self.zones.iter().map(|(z, p)| (*z, p.len())).collect()
    }
}
