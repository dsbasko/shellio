//! Рецепт состояния (ADR-0037, «Рецепт и постусловия»): сцена, окно, ось движения, шаги над
//! сценой и постусловия. Тему и контраст задаёт ячейка состояния; рецепт может закрепить одну из
//! осей, и тогда ячейки состояния обязаны с ней совпадать.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::keys::check_key;
use crate::passport::{Cell, Contrast, Theme};
use crate::scene::{Composition, Scene};
use crate::{Error, Zone};

/// Окно рецепта. По умолчанию 1180×720 при DPR 2.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeWindow {
    pub width: u32,
    pub height: u32,
    pub dpr: u32,
}

impl Default for RecipeWindow {
    fn default() -> Self {
        Self {
            width: 1180,
            height: 720,
            dpr: 2,
        }
    }
}

/// Ось движения.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    #[default]
    Full,
    Reduce,
}

/// Алфавит меток `f` (прототип `overlays.js`, `S.hintsOpen`).
const HINT_ALPHABET: &str = "asdfjklgh";

/// Модификаторы аккорда записи keymap.
pub const CHORD_MODIFIERS: [&str; 4] = ["Cmd", "Ctrl", "Alt", "Shift"];
/// Именованные клавиши аккорда: оба интерпретатора рецепта знают ровно их (`NAMED` прототипа,
/// `%CODE` сценария сверки).
pub const CHORD_NAMED: [&str; 10] = [
    "Space",
    "Enter",
    "Esc",
    "Tab",
    "Backspace",
    "Delete",
    "Up",
    "Down",
    "Left",
    "Right",
];
/// Знаки аккорда по физической клавише раскладки US (`SIGNS` прототипа, `%CODE` и `%SHIFTED`
/// сценария сверки).
pub const CHORD_SIGNS: &str = ";:/?,<.>[{]}\\|-_=+'\"`~";

/// Аккорд записи keymap разобран так же, как его разбирают интерпретаторы рецепта: модификаторы
/// через дефис, затем именованная клавиша, латинская буква, цифра или знак.
pub fn chord_ok(name: &str) -> bool {
    let mut rest = name;
    while let Some((head, tail)) = rest.split_once('-')
        && CHORD_MODIFIERS.contains(&head)
        && !tail.is_empty()
    {
        rest = tail;
    }
    let mut chars = rest.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => c.is_ascii_alphanumeric() || CHORD_SIGNS.contains(c),
        _ => CHORD_NAMED.contains(&rest),
    }
}

/// Последовательность аккордов через один пробел, каждый разобран.
pub fn chords_ok(keys: &str) -> bool {
    !keys.is_empty() && keys.split(' ').all(chord_ok)
}

/// Шаг над сценой.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    /// Деление части: в новой части открывается плагин.
    Split {
        zone: Zone,
        part: usize,
        plugin: String,
    },
    /// Деление, которое получает отказ `split_no_room`.
    SplitRefused {
        zone: Zone,
        part: usize,
        plugin: String,
    },
    Zoom {
        zone: Zone,
        part: usize,
    },
    HideZone {
        zone: Zone,
    },
    ShowZone {
        zone: Zone,
    },
    /// Открыть меню «…» части.
    OpenMenu {
        zone: Zone,
        part: usize,
    },
    /// Открыть выбор «Открыть в новой части».
    OpenPicker {
        zone: Zone,
        part: usize,
    },
    /// Фокус на активную вкладку части.
    Focus {
        zone: Zone,
        part: usize,
    },
    /// Перенос вкладки плагина в зону `to`: в её последнюю активную часть или, с `new_part`, в
    /// новую часть. Место перенос не проверяет (ADR-0009), поэтому им возникает заглушка.
    Move {
        zone: Zone,
        part: usize,
        plugin: String,
        to: Zone,
        #[serde(default)]
        new_part: bool,
    },
    /// Закрыть вкладку плагина.
    CloseTab {
        zone: Zone,
        part: usize,
        plugin: String,
    },
    /// Клавиши в записи keymap: аккорды последовательности через пробел («Ctrl-w v»). Нажатие
    /// идёт в окно с фокусом на панели сцены.
    Key {
        keys: String,
    },
    /// Клавиши открытой поверхности: аккорды через пробел, как у `Key`. В отличие от `Key` шаг
    /// исполняется в каждой ячейке после её осей, по порядку с `PressControl` и `SetField`, и
    /// нажатия идут тому, у кого ввод, в том числе открытому наложению и захвату клавиш.
    /// Свидетель нажатия в продукте — изменение `ui.overlay`, а не квитанция.
    SurfaceKey {
        keys: String,
    },
    /// Правка `keymap.toml` профиля: продукт получает текст файла, прототип — те же привязки под
    /// своими именами команд (`commands`: команда прототипа и её клавиши; пустой список снимает
    /// клавиши команды). Разбора TOML у прототипа нет, поэтому сообщение строки статуса о
    /// неверной строке файла называет `message`: прототип его показывает, продукт строит своё.
    Keymap {
        text: String,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        commands: BTreeMap<String, Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    /// Фокус в поле активной панели части: первым ответчиком становится поле.
    FocusField {
        zone: Zone,
        part: usize,
    },
    /// Текст строки фильтра панели с фокусом.
    Filter {
        text: String,
    },
    /// Текст запроса открытой палитры.
    Query {
        text: String,
    },
    /// Метки `f`: клавиша входа, затем набор `typed` знаками алфавита меток. Метки после набора
    /// открыты.
    Hints {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        typed: String,
    },
    /// Нажать контрол по ключу сверки. Нажатие открывает поверхность и повторяется в каждой
    /// ячейке после её осей.
    PressControl {
        ck: String,
    },
    /// Ввести текст в поле по ключу сверки.
    SetField {
        ck: String,
        text: String,
    },
    /// Перенос проекта в другой воркспейс из CLI. Проект и воркспейс названы стабильными именами
    /// записей сцены, не id.
    MoveProjectCli {
        project: String,
        to: String,
    },
    /// Возврат убранного проекта воркспейса маршрута в каталог из CLI. Проект назван стабильным
    /// именем записи сцены. Уведомление «Проект «X» возвращён» без действия попадает в поток
    /// воркспейса маршрута.
    RestoreProjectCli {
        project: String,
    },
    /// Регистрация проектов подготовленного каталога: имя фикстуры мира сцены.
    RegisterProjects {
        fixture: String,
    },
    /// Поставить (`on`) или снять причину сцены по её стабильному имени.
    SetCause {
        cause: String,
        on: bool,
    },
    /// Включить (`on`) или выключить показ внимания других воркспейсов: параметр
    /// `workspaces.cross_attention` через `shellioctl config set`, настройка прототипа
    /// `crossAttention`.
    CrossAttention {
        on: bool,
    },
}

impl Step {
    /// Имя шага на проводе.
    pub fn op(&self) -> &'static str {
        match self {
            Step::Split { .. } => "split",
            Step::SplitRefused { .. } => "split_refused",
            Step::Zoom { .. } => "zoom",
            Step::HideZone { .. } => "hide_zone",
            Step::ShowZone { .. } => "show_zone",
            Step::OpenMenu { .. } => "open_menu",
            Step::OpenPicker { .. } => "open_picker",
            Step::Focus { .. } => "focus",
            Step::Move { .. } => "move",
            Step::CloseTab { .. } => "close_tab",
            Step::Key { .. } => "key",
            Step::SurfaceKey { .. } => "surface_key",
            Step::Keymap { .. } => "keymap",
            Step::FocusField { .. } => "focus_field",
            Step::Filter { .. } => "filter",
            Step::Query { .. } => "query",
            Step::Hints { .. } => "hints",
            Step::PressControl { .. } => "press_control",
            Step::SetField { .. } => "set_field",
            Step::MoveProjectCli { .. } => "move_project_cli",
            Step::RestoreProjectCli { .. } => "restore_project_cli",
            Step::RegisterProjects { .. } => "register_projects",
            Step::SetCause { .. } => "set_cause",
            Step::CrossAttention { .. } => "cross_attention",
        }
    }

    /// Шаг меняет мир сцены один раз до ячеек, а не повторяется в каждой ячейке после её осей.
    pub fn changes_world(&self) -> bool {
        matches!(
            self,
            Step::MoveProjectCli { .. }
                | Step::RestoreProjectCli { .. }
                | Step::RegisterProjects { .. }
                | Step::SetCause { .. }
                | Step::CrossAttention { .. }
        )
    }

    /// Имена записей шага есть в мире сцены: проект, воркспейс назначения и причина. Возвращаемый
    /// проект убран и лежит в воркспейсе маршрута: уведомление возврата идёт в поток воркспейса
    /// проекта, а прототип ставит его в поток маршрута.
    fn check_names(&self, scene: &Scene) -> Result<(), String> {
        let op = self.op();
        match self {
            Step::MoveProjectCli { project, to } => {
                let (from, _) = scene
                    .world
                    .project(project)
                    .ok_or_else(|| format!("шаг {op}: проекта «{project}» в сцене нет"))?;
                if scene.world.workspace(to).is_none() {
                    return Err(format!("шаг {op}: воркспейса «{to}» в сцене нет"));
                }
                if &from.name == to {
                    return Err(format!("шаг {op}: проект «{project}» уже в «{to}»"));
                }
                Ok(())
            }
            Step::RestoreProjectCli { project } => {
                let (workspace, record) = scene
                    .world
                    .project(project)
                    .ok_or_else(|| format!("шаг {op}: проекта «{project}» в сцене нет"))?;
                if !record.removed {
                    return Err(format!("шаг {op}: проект «{project}» не убран"));
                }
                if workspace.name != scene.workspace() {
                    return Err(format!(
                        "шаг {op}: проект «{project}» не в воркспейсе маршрута «{}»",
                        scene.workspace()
                    ));
                }
                Ok(())
            }
            Step::SetCause { cause, .. } if scene.world.cause(cause).is_none() => {
                Err(format!("шаг {op}: причины «{cause}» в сцене нет"))
            }
            Step::RegisterProjects { fixture } if scene.world.fixture(fixture).is_none() => {
                Err(format!("шаг {op}: фикстуры «{fixture}» в сцене нет"))
            }
            _ => Ok(()),
        }
    }

    /// Внутренние правила шага: клавиши и клавиши команд прототипа разобраны, сообщение шага keymap
    /// не пусто, ключ контрола есть в таблице шаблонов, имена записей сцены и фикстуры названы.
    fn check(&self) -> Result<(), String> {
        let named = |name: &str| !name.is_empty() && name.trim() == name;
        let op = self.op();
        match self {
            Step::PressControl { ck } | Step::SetField { ck, .. } => {
                check_key(ck).map_err(|reason| format!("шаг {op}: {reason}"))
            }
            Step::MoveProjectCli { project, to } if !named(project) || !named(to) => Err(format!(
                "шаг {op}: проект «{project}» или воркспейс «{to}» не назван"
            )),
            Step::RestoreProjectCli { project } if !named(project) => {
                Err(format!("шаг {op}: проект «{project}» не назван"))
            }
            Step::RegisterProjects { fixture }
                if !named(fixture) || fixture.contains('/') || fixture.starts_with('.') =>
            {
                Err(format!(
                    "шаг {op}: фикстура «{fixture}» не имя каталога без пути"
                ))
            }
            Step::SetCause { cause, .. } if !named(cause) => {
                Err(format!("шаг {op}: причина «{cause}» не названа"))
            }
            Step::Key { keys } | Step::SurfaceKey { keys } if !chords_ok(keys) => {
                Err(format!("шаг {op}: клавиши «{keys}» не разобраны"))
            }
            Step::Hints { typed } if !typed.chars().all(|c| HINT_ALPHABET.contains(c)) => Err(
                format!("шаг hints: «{typed}» вне алфавита меток {HINT_ALPHABET}"),
            ),
            Step::Keymap {
                message: Some(message),
                ..
            } if message.trim().is_empty() => Err("шаг keymap: пустое сообщение".to_owned()),
            Step::Keymap { commands, .. } => commands
                .iter()
                .flat_map(|(id, keys)| keys.iter().map(move |k| (id, k)))
                .find(|(id, k)| id.is_empty() || !chords_ok(k))
                .map_or(Ok(()), |(id, k)| {
                    Err(format!(
                        "шаг keymap: команда «{id}», клавиши «{k}» не разобраны"
                    ))
                }),
            _ => Ok(()),
        }
    }
}

/// Постусловия: ожидаемый состав и число частей каждой видимой зоны.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Postconditions {
    pub parts: BTreeMap<Zone, usize>,
    /// Ожидаемый состав после шагов. Без него — состав сцены.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composition: Option<Composition>,
}

/// Рецепт.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    /// Имя сцены в `conformance/scenes/` без расширения.
    pub scene: String,
    #[serde(default)]
    pub window: RecipeWindow,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<Theme>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contrast: Option<Contrast>,
    #[serde(default)]
    pub motion: Motion,
    #[serde(default)]
    pub steps: Vec<Step>,
    pub post: Postconditions,
}

impl Recipe {
    pub fn parse(place: &str, text: &str) -> Result<Self, Error> {
        let recipe: Recipe =
            serde_json::from_str(text).map_err(|e| Error::new(place, e.to_string()))?;
        if recipe.window.width == 0 || recipe.window.height == 0 || recipe.window.dpr == 0 {
            return Err(Error::new(place, "пустое окно рецепта"));
        }
        for step in &recipe.steps {
            step.check().map_err(|reason| Error::new(place, reason))?;
        }
        Ok(recipe)
    }

    /// Ожидаемый состав рецепта над сценой. Число частей постусловия обязано совпадать с ним.
    pub fn expected(&self, scene: &Scene) -> Result<Composition, String> {
        for step in &self.steps {
            step.check_names(scene)?;
        }
        let composition = self
            .post
            .composition
            .clone()
            .unwrap_or_else(|| scene.composition());
        if composition.parts() != self.post.parts {
            return Err(format!(
                "число частей постусловия {:?} расходится с составом {:?}",
                self.post.parts,
                composition.parts()
            ));
        }
        Ok(composition)
    }

    /// Проверка постусловий по наблюдаемому составу: пустой список — выполнены.
    pub fn check_post(&self, scene: &Scene, observed: &Composition) -> Vec<String> {
        match self.expected(scene) {
            Ok(expected) => expected.diff(observed),
            Err(reason) => vec![reason],
        }
    }

    /// Ячейка допустима для рецепта: закреплённая рецептом ось совпадает с осью ячейки.
    pub fn allows(&self, cell: Cell) -> bool {
        self.theme.is_none_or(|t| t == cell.theme)
            && self.contrast.is_none_or(|c| c == cell.contrast)
    }
}
