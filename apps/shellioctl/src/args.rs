//! Разбор аргументов `shellioctl` вручную по таблице ADR-0007.
//!
//! Флаги и операнды идут в любом порядке, `--` кончает флаги. Область задаётся явно: внешний
//! вызов без контекста сессии её не наследует.

use std::ffi::OsString;
use std::fmt;
use std::io;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use serde_json::Value;
use shellio_control::{
    CLI_TIMEOUT, CellContrast, CellMotion, Contrast, GalleryCommand, GalleryFocus, GalleryStrip,
    KeymapBind, KeymapEdit, KeymapRecord, KeymapReplace, KeymapRequest, KeymapUnbind, Lightness,
    Motion, PaletteCategory, SettingsRequest, TreeMutation, UiRequest,
};
use shellio_core::{
    AddFormTab, AppearanceChoice, Command, HistoryStep, ListAction, ModeAction, OverlayKind,
    PanelId, ProjectId, Revision, SplitAxis, ToggleTarget, TreeScope, UiCommand, WorkbenchId,
    WorkspaceId,
};
use shellio_core::{CATALOG_LIMIT, CatalogMatch, CatalogOrder, CatalogSection, Query};
use shellio_layout::{Dimension, Direction, Edge, Hideable, Zone};

/// Справка.
pub const USAGE: &str = "\
Использование: shellioctl [--json] [--timeout <мс>] [--socket <путь>] <вызов>

Вызовы:
  version
  status
  tree (--workspace <id> | --all)
  workspace new <имя> --all
  workspace rename [--target <id>] <имя> (--workspace <id> | --all)
  workspace focus [--target <id>] (--workspace <id> | --all)
  workspace order <id> --to <место> --all
  workspace delete <id> (--workspace <id> | --all)
  workspace restore <id> --all
  project add <путь>… [--title <имя>] [--target <id>] (--workspace <id> | --all)
  project scan <путь> [--target <id>] (--workspace <id> | --all)
  project open <id> (--workspace <id> | --all)
  folder open <путь> (--workspace <id> | --all)
  project show <id>… (--workspace <id> | --all)
  project hide <id>… (--workspace <id> | --all)
  project order <id> --to <место> (--workspace <id> | --all)
  project rename <id> <имя> (--workspace <id> | --all)
  project remove <id>… [--preview] (--workspace <id> | --all)
  project restore <id>… [--preview] (--workspace <id> | --all)
  project forget <id>… [--preview] (--workspace <id> | --all)
  project move <id>… --to <воркспейс> [--preview] --all
  project list [--section <all|listed|removed>] [--order <name|opened|list|picker>] [--query <текст>] [--match <substring|score>] [--offset <n>] [--limit <n>] [--target <id>] (--workspace <id> | --all)
  causes (--workspace <id> | --all)
  causes set <файл>
  causes clear <id>
  workbench new --target <проект> <имя> (--workspace <id> | --all)
  workbench rename --target <id> <имя> (--workspace <id> | --all)
  workbench open --target <id> (--workspace <id> | --all)
  layout get [--workbench <id>] (--workspace <id> | --all)
  layout split <панель> [--open <плагин>] [--axis <row|stack>] (--workspace <id> | --all)
  layout resize --zone <зона> [--part-of <панель>] [--workbench <id>] <размер> (--workspace <id> | --all)
  layout resize --by <±точки> (--width | --height) [--panel <панель> | --workbench <id>] (--workspace <id> | --all)
  layout equal --zone <зона> [--workbench <id>] (--workspace <id> | --all)
  layout zoom <панель> (--workspace <id> | --all)
  layout zoom --off [--workbench <id>] (--workspace <id> | --all)
  layout only [--workbench <id>] (--workspace <id> | --all)
  layout <show|hide> <navigator|plate|right|bottom> [--workbench <id>] (--workspace <id> | --all)
  layout toggle <side|navigator|bottom|plate|right>
  panel focus <панель> (--workspace <id> | --all)
  panel focus --dir <h|j|k|l> [--workbench <id>] (--workspace <id> | --all)
  panel select <панель> (--workspace <id> | --all)
  panel tab <prev|next|номер> --workbench <id> (--workspace <id> | --all)
  panel move <панель> --zone <зона> (--workspace <id> | --all)
  panel move-part <панель> --to <панель> [--edge <before|after>] (--workspace <id> | --all)
  panel close <панель> (--workspace <id> | --all)
  panel open <плагин> [--workbench <id>] [--zone <зона>] [--args <json>] (--workspace <id> | --all)
  panel command <панель> <действие> [--args <json>] (--workspace <id> | --all)
  panel get <панель> (--workspace <id> | --all)
  plugin list
  keymap list [--follow]
  keymap reload
  keymap bind <действие> <последовательность> [--args <json>] [--replace [--base <отпечаток>]]
  keymap unbind <действие> [--args <json>]
  config list [--follow]
  config get <параметр>
  config set <параметр> <значение>
  config reload
  events --since <курсор> --all
  events --follow --all
  ui window
  ui window size <ширина> <высота>
  ui latency reset [--ticks]
  ui move-lock <set|clear> <id>…
  ui drop --path <путь>
  ui inspect
  ui stats
  ui receipts [--after <номер>]
  ui cell [--contrast <normal|high|system>] [--motion <full|reduce|system>]
  ui appearance <light|dark|system|cycle>
  ui list <down|up|top|bottom|page-down|page-up|collapse|expand|activate>
  ui filter [<текст>]
  ui mode <navigation|input|toggle|get>
  ui history <back|forward|get>
  ui overlay
  ui palette open [--query <текст>] [--category <all|группа>]
  ui palette close
  ui hints <open|close>
  ui cmdline <open|close>
  ui cmdline run <текст>
  ui notifications <list|open>
  ui notifications run <id>
  ui notifications hold <on|off>
  ui projects manage [--section <all|listed|removed>] [--query <текст>]
  ui projects add [--tab <folders|scan>]
  ui workspace popover
  ui picker open [--query <текст>]
  ui switcher open
  ui workbench new
  ui keymap record <действие> [--args <json>]
  window close
  app quit
  gallery cell <light|dark|auto> <normal|increased|auto>
  gallery motion <normal|reduced>
  gallery focus <field|window|tabs|list|tree|input>
  gallery menu open
  gallery rebuild
  gallery window recreate
  gallery place <экран>
  gallery reset
  gallery tabs select <side|center|half|wide> <номер вкладки>
  gallery list replace <зерно>
  gallery list scroll <номер строки>
  gallery list ticks <on|off>
  gallery tree mutate <insert|reorder|collapse_parent_of_selected>
  gallery calibration
  gallery sheet
  gallery popover
  gallery input <journal|reset>

У команд с целью-воркспейсом --target по умолчанию равен --workspace, с --all он обязателен.
project add с несколькими папками добавляет каждую отдельно и печатает исход каждой; --title — только
для одной папки, занятое имя по умолчанию получает суффикс -2, -3… project scan ищет репозитории в
папке на глубину 3 и регистрирует новые вне списка, ничего не открывая. project open открывает
последнюю рабочую область проекта, иначе первую, иначе создаёт первую с именем ветки.
project show ставит проекты в конец списка воркспейса, project hide убирает их из списка и
печатает прежние позиции; проекты одного вызова принадлежат одному воркспейсу. Место у
project order и workspace order считается с единицы среди участников списка без убранных
и среди неудалённых воркспейсов.
project remove убирает проекты из каталога, ничего не останавливая, project restore возвращает их с
прежней видимостью, project forget стирает убранные проекты без незавершённой работы; --preview
печатает состав без изменений. Набор, изменившийся с показа, получает отказ set_changed.
workspace delete удаляет воркспейс без зарегистрированных проектов, workspace restore возвращает
его вместе с его убранными проектами.
project move переносит проекты одного воркспейса в воркспейс --to: бывшие в списке встают в конец
его списка, убранные возвращаются; окно остаётся в исходном воркспейсе. --preview печатает состав,
препятствия и занятые имена без изменений; препятствие даёт отказ move_blocked.
project list — страница каталога воркспейса: раздел all (без убранных), listed или removed, порядок
name, opened, list (как навигатор) или picker (как выбор проектов), --query ищет подстроку в имени и
пути корня, с --match score — ещё и имя, где знаки запроса идут по порядку с пропусками; по умолчанию раздел all, порядок list у listed и name у остальных, --limit 100 (не
больше 100). causes — причины проектов области и число причин внимания по воркспейсам. causes set и
causes clear — служебные входы тестов у владельца с явным SHELLIO_STATE_DIR: set заменяет набор
фикстуры файлом {\"causes\": [...]}, clear снимает причину по id.
Зона — left, right, center или bottom. Размер у layout resize — точки зоны, с --part-of — доля
части в тысячных. Команда с панелью берёт её рабочую область, без панели — --workbench, иначе
открытую в окне.
layout split с --axis делит только зону с этой осью: row — части рядом, stack — одна над другой.
layout resize --by меняет размер места панели на число точек со знаком: без --panel — панели с
фокусом. layout toggle показывает или скрывает цель в окне владельца; side — правая зона или
плитка левой, как у третьей кнопки заголовка. panel tab выбирает вкладку части панели с фокусом:
prev и next идут по кругу, номер считается с единицы.
panel open открывает панель плагина по правилу его кардинальности: новую или уже существующую.
Действие у panel command — полное имя из манифеста плагина, <плагин>.<имя>. --args — объект JSON.
keymap list — действующая таблица клавиш с диагностикой последнего разбора keymap.toml, с --follow
— поток полных таблиц на каждое изменение. keymap reload применяет keymap.toml сейчас и печатает
таблицу после применения. keymap bind записывает в keymap.toml привязку цели редактора — действия
с --args — к последовательности в записи keymap list, keymap unbind снимает привязки цели во всех
контекстах; оба печатают применённый набор эффектов с отпечатком. Без --replace конфликт —
отказ keymap_conflict с набором и отпечатком, файл не меняется; --replace снимает всё, что
конфликтует сейчас, --replace --base <отпечаток> — только если набор по файлу на момент записи
тот же, иначе отказ с новым набором. Окна вызовы keymap не требуют.
config list — действующие настройки settings.toml с источником каждого значения и диагностикой
последнего разбора, с --follow — поток полных снимков на каждое изменение. config get печатает
значение одного параметра, config set записывает его в settings.toml и печатает применённые
настройки, config reload применяет settings.toml сейчас. Значение — значение TOML параметра:
system, light или dark у appearance.theme, true или false у workspaces.cross_attention. Неизвестный
параметр и значение не того вида — отказ invalid_argument. Окна вызовы не требуют.
ui receipts — служебное чтение тестов: квитанции действий, исполненных в окне клавишей, пунктом
меню или кнопкой, с номером больше --after.
ui cell — служебный вход тестов: контраст и движение окна владельца с явным SHELLIO_STATE_DIR;
system снимает переопределение оси, пропущенная ось не меняется.
ui window size — служебный вход тестов: размер окна того же владельца в целых точках, не меньше
наименьшего размера окна; итог читает ui window.
ui latency reset — служебный вход тестов: новая серия измерителя задержки палитры обычного окна
у владельца с явным SHELLIO_STATE_DIR, с --ticks — с тактами CADisplayLink окна; ряды читает
ui stats --json.
ui move-lock — служебный вход тестов у владельца с явным SHELLIO_STATE_DIR: set открывает sheet
окна с замком на проекты вместо прежнего, clear снимает проекты с замка, sheet без проектов
закрывается. Под замком project move получает move_sheet_open, при открытом sheet смена
воркспейса — sheet_open; sheet читает ui window.
ui drop — служебный вход тестов у владельца с явным SHELLIO_STATE_DIR: путь проходит тот же
обработчик, что папка, перетащенная в окно; исход читает ui receipts (источник drop).
ui notifications hold — служебный вход тестов у владельца с явным SHELLIO_STATE_DIR: on
останавливает часы потока уведомлений, и уведомления не уходят, off снова их пускает; поток
читает ui notifications list.
folder open открывает папку проектом: с --workspace — в этом воркспейсе, с --all — в активном.
--json печатает кадры ответа построчно, --timeout задаёт срок вызова (по умолчанию 5000 мс).
Вызовы gallery — служебные входы тестов, только у владельца в режиме --gallery; auto у gallery cell
оставляет ось без переопределения галереи.
Адрес: --socket, иначе SHELLIO_SOCKET, иначе сокет профиля (SHELLIO_STATE_DIR или HOME).
Коды выхода: 0 — успех, 1 — отказ, 2 — ошибка использования, 69 — shellio не запущен,
74 — исход неизвестен, 75 — повторить позже.
";

/// Разобранный вызов.
#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    /// `--help`.
    Help,
    /// Вызов владельца.
    Run(Invocation),
}

/// Вызов владельца с общими флагами.
#[derive(Debug, PartialEq, Eq)]
pub struct Invocation {
    pub json: bool,
    pub timeout: Duration,
    pub socket: Option<PathBuf>,
    pub action: Action,
}

/// Запрос вызова.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Version,
    Status,
    Tree(TreeScope),
    Command {
        command: Command,
        scope: TreeScope,
    },
    /// Чтение `query.layout`.
    Layout {
        scope: TreeScope,
        workbench: Option<WorkbenchId>,
    },
    /// Чтение `query.panel`.
    Panel {
        scope: TreeScope,
        panel: PanelId,
    },
    /// Чтение `query.plugins`.
    Plugins,
    EventsSince(Revision),
    Follow,
    /// Запрос к UI владельца.
    Ui(UiRequest),
    /// Запрос к службе keymap владельца; `keymap.subscribe` — поток до закрытия.
    Keymap(KeymapRequest),
    /// Запрос к службе настроек владельца; `settings.subscribe` — поток до закрытия.
    Settings(SettingsRequest),
    /// `config get`: `query.settings` и значение одного параметра из ответа.
    SettingsGet(String),
    /// Чтение ядра без своего вызова-обёртки: `query.catalog`, `query.causes`.
    Read(Query),
    /// `causes.set`: файл причин читает и проверяет сам вызов.
    CausesSet(PathBuf),
    /// `causes.clear`.
    CausesClear(String),
}

/// Ошибка использования.
#[derive(Debug, PartialEq, Eq)]
pub struct Usage(pub String);

impl fmt::Display for Usage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn usage(message: impl Into<String>) -> Usage {
    Usage(message.into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flag {
    Json,
    Timeout,
    Socket,
    Workspace,
    All,
    Target,
    Title,
    Since,
    Follow,
    Workbench,
    Open,
    Zone,
    PartOf,
    Off,
    Dir,
    To,
    Edge,
    Args,
    After,
    Contrast,
    Motion,
    Axis,
    By,
    Width,
    Height,
    Panel,
    Query,
    Category,
    Ticks,
    Section,
    Order,
    Match,
    Offset,
    Limit,
    Preview,
    Path,
    Tab,
    Replace,
    Base,
    Help,
}

impl Flag {
    const ALL: [Self; 40] = [
        Self::Json,
        Self::Timeout,
        Self::Socket,
        Self::Workspace,
        Self::All,
        Self::Target,
        Self::Title,
        Self::Since,
        Self::Follow,
        Self::Workbench,
        Self::Open,
        Self::Zone,
        Self::PartOf,
        Self::Off,
        Self::Dir,
        Self::To,
        Self::Edge,
        Self::Args,
        Self::After,
        Self::Contrast,
        Self::Motion,
        Self::Axis,
        Self::By,
        Self::Width,
        Self::Height,
        Self::Panel,
        Self::Query,
        Self::Category,
        Self::Ticks,
        Self::Section,
        Self::Order,
        Self::Match,
        Self::Offset,
        Self::Limit,
        Self::Preview,
        Self::Path,
        Self::Tab,
        Self::Replace,
        Self::Base,
        Self::Help,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::Json => "--json",
            Self::Timeout => "--timeout",
            Self::Socket => "--socket",
            Self::Workspace => "--workspace",
            Self::All => "--all",
            Self::Target => "--target",
            Self::Title => "--title",
            Self::Since => "--since",
            Self::Follow => "--follow",
            Self::Workbench => "--workbench",
            Self::Open => "--open",
            Self::Zone => "--zone",
            Self::PartOf => "--part-of",
            Self::Off => "--off",
            Self::Dir => "--dir",
            Self::To => "--to",
            Self::Edge => "--edge",
            Self::Args => "--args",
            Self::After => "--after",
            Self::Contrast => "--contrast",
            Self::Motion => "--motion",
            Self::Axis => "--axis",
            Self::By => "--by",
            Self::Width => "--width",
            Self::Height => "--height",
            Self::Panel => "--panel",
            Self::Query => "--query",
            Self::Category => "--category",
            Self::Ticks => "--ticks",
            Self::Section => "--section",
            Self::Order => "--order",
            Self::Match => "--match",
            Self::Offset => "--offset",
            Self::Limit => "--limit",
            Self::Preview => "--preview",
            Self::Path => "--path",
            Self::Tab => "--tab",
            Self::Replace => "--replace",
            Self::Base => "--base",
            Self::Help => "--help",
        }
    }

    const fn takes_value(self) -> bool {
        match self {
            Self::Timeout
            | Self::Socket
            | Self::Workspace
            | Self::Target
            | Self::Title
            | Self::Since
            | Self::Workbench
            | Self::Open
            | Self::Zone
            | Self::PartOf
            | Self::Dir
            | Self::To
            | Self::Edge
            | Self::Args
            | Self::After
            | Self::Contrast
            | Self::Motion
            | Self::Axis
            | Self::By
            | Self::Panel
            | Self::Query
            | Self::Category
            | Self::Section
            | Self::Order
            | Self::Match
            | Self::Offset
            | Self::Limit
            | Self::Path
            | Self::Tab
            | Self::Base => true,
            Self::Json
            | Self::All
            | Self::Follow
            | Self::Off
            | Self::Width
            | Self::Height
            | Self::Ticks
            | Self::Preview
            | Self::Replace
            | Self::Help => false,
        }
    }

    /// Флаг допустим у любого вызова.
    const fn is_common(self) -> bool {
        match self {
            Self::Json | Self::Timeout | Self::Socket | Self::Help => true,
            Self::Workspace
            | Self::All
            | Self::Target
            | Self::Title
            | Self::Since
            | Self::Follow
            | Self::Workbench
            | Self::Open
            | Self::Zone
            | Self::PartOf
            | Self::Off
            | Self::Dir
            | Self::To
            | Self::Edge
            | Self::Args
            | Self::After
            | Self::Contrast
            | Self::Motion
            | Self::Axis
            | Self::By
            | Self::Width
            | Self::Height
            | Self::Panel
            | Self::Query
            | Self::Category
            | Self::Ticks
            | Self::Section
            | Self::Order
            | Self::Match
            | Self::Offset
            | Self::Limit
            | Self::Preview
            | Self::Path
            | Self::Tab
            | Self::Replace
            | Self::Base => false,
        }
    }

    fn by_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|flag| &flag.name()[2..] == name)
    }
}

/// Флаги и операнды командной строки.
#[derive(Default)]
struct Given {
    flags: Vec<(Flag, Option<String>)>,
    operands: Vec<String>,
}

impl Given {
    fn scan(args: Vec<String>) -> Result<Self, Usage> {
        let mut given = Self::default();
        let mut args = args.into_iter();
        let mut flags_done = false;
        while let Some(arg) = args.next() {
            if flags_done || arg == "-" || !arg.starts_with('-') {
                given.operands.push(arg);
                continue;
            }
            if arg == "--" {
                flags_done = true;
                continue;
            }
            if arg == "-h" {
                given.add(Flag::Help, None)?;
                continue;
            }
            let Some(body) = arg.strip_prefix("--") else {
                return Err(usage(format!("неизвестный флаг {arg}")));
            };
            let (name, inline) = match body.split_once('=') {
                Some((name, value)) => (name, Some(value.to_owned())),
                None => (body, None),
            };
            let flag =
                Flag::by_name(name).ok_or_else(|| usage(format!("неизвестный флаг --{name}")))?;
            let value = match (flag.takes_value(), inline) {
                (true, Some(value)) => Some(value),
                (true, None) => Some(
                    args.next()
                        .ok_or_else(|| usage(format!("флагу {} нужно значение", flag.name())))?,
                ),
                (false, Some(_)) => {
                    return Err(usage(format!("флаг {} не принимает значения", flag.name())));
                }
                (false, None) => None,
            };
            given.add(flag, value)?;
        }
        Ok(given)
    }

    fn add(&mut self, flag: Flag, value: Option<String>) -> Result<(), Usage> {
        if self.has(flag) {
            return Err(usage(format!("флаг {} указан дважды", flag.name())));
        }
        self.flags.push((flag, value));
        Ok(())
    }

    fn has(&self, flag: Flag) -> bool {
        self.flags.iter().any(|(given, _)| *given == flag)
    }

    fn value(&self, flag: Flag) -> Option<&str> {
        self.flags
            .iter()
            .find(|(given, _)| *given == flag)
            .and_then(|(_, value)| value.as_deref())
    }

    /// Флаги вызова `call` — общие и `allowed`.
    fn only(&self, call: &str, allowed: &[Flag]) -> Result<(), Usage> {
        match self
            .flags
            .iter()
            .find(|(flag, _)| !flag.is_common() && !allowed.contains(flag))
        {
            Some((flag, _)) => Err(usage(format!("флаг {} не применим к {call}", flag.name()))),
            None => Ok(()),
        }
    }

    /// Область `--workspace <id>` или `--all`.
    fn scope(&self, call: &str) -> Result<TreeScope, Usage> {
        match (self.value(Flag::Workspace), self.has(Flag::All)) {
            (Some(_), true) => Err(usage(format!(
                "{call}: --workspace и --all взаимоисключающие"
            ))),
            (Some(id), false) => Ok(TreeScope::Workspace(parse_id(Flag::Workspace, id)?)),
            (None, true) => Ok(TreeScope::All),
            (None, false) => Err(usage(format!(
                "{call}: нужна область --workspace <id> или --all"
            ))),
        }
    }

    /// Только область всех воркспейсов.
    fn all_only(&self, call: &str) -> Result<TreeScope, Usage> {
        if self.has(Flag::All) {
            Ok(TreeScope::All)
        } else {
            Err(usage(format!("{call}: нужна область --all")))
        }
    }

    /// Цель-воркспейс: `--target`, иначе воркспейс области.
    fn workspace_target(&self, call: &str, scope: TreeScope) -> Result<WorkspaceId, Usage> {
        match (self.value(Flag::Target), scope) {
            (Some(id), _) => parse_id(Flag::Target, id),
            (None, TreeScope::Workspace(id)) => Ok(id),
            (None, TreeScope::All) => Err(usage(format!("{call}: с --all нужен --target <id>"))),
        }
    }

    /// Обязательная цель `--target`.
    fn target<T: FromStr>(&self, call: &str) -> Result<T, Usage> {
        let id = self
            .value(Flag::Target)
            .ok_or_else(|| usage(format!("{call}: нужен --target <id>")))?;
        parse_id(Flag::Target, id)
    }

    /// Обязательное место `--to` с единицы.
    fn place(&self, call: &str) -> Result<NonZeroU32, Usage> {
        let value = self
            .value(Flag::To)
            .ok_or_else(|| usage(format!("{call}: нужен --to <место>")))?;
        value.parse().map_err(|_| {
            usage(format!(
                "--to: ожидается номер места с единицы, получено «{value}»"
            ))
        })
    }

    /// Необязательная рабочая область `--workbench`.
    fn workbench(&self) -> Result<Option<WorkbenchId>, Usage> {
        self.value(Flag::Workbench)
            .map(|id| parse_id(Flag::Workbench, id))
            .transpose()
    }

    /// Обязательная зона `--zone`.
    fn zone(&self, call: &str) -> Result<Zone, Usage> {
        self.optional_zone()?
            .ok_or_else(|| usage(format!("{call}: нужна --zone <зона>")))
    }

    /// Необязательная зона `--zone`.
    fn optional_zone(&self) -> Result<Option<Zone>, Usage> {
        self.value(Flag::Zone)
            .map(|value| {
                name_of(
                    Flag::Zone.name(),
                    value,
                    &[
                        ("left", Zone::Left),
                        ("right", Zone::Right),
                        ("center", Zone::Center),
                        ("bottom", Zone::Bottom),
                    ],
                )
            })
            .transpose()
    }

    /// Необязательные `--args`: объект JSON. Содержимое объекта судит модель плагина.
    fn args(&self) -> Result<Option<Value>, Usage> {
        let Some(text) = self.value(Flag::Args) else {
            return Ok(None);
        };
        match serde_json::from_str::<Value>(text) {
            Ok(args @ Value::Object(_)) => Ok(Some(args)),
            Ok(_) => Err(usage(format!(
                "--args: ожидается объект JSON, получено «{text}»"
            ))),
            Err(error) => Err(usage(format!(
                "--args: ожидается объект JSON, «{text}» не разобран: {error}"
            ))),
        }
    }
}

/// Значение из таблицы имён.
fn name_of<T: Copy>(what: &str, value: &str, names: &[(&str, T)]) -> Result<T, Usage> {
    names
        .iter()
        .find(|(name, _)| *name == value)
        .map(|(_, item)| *item)
        .ok_or_else(|| {
            let expected: Vec<&str> = names.iter().map(|(name, _)| *name).collect();
            usage(format!(
                "{what}: ожидается {}, получено «{value}»",
                expected.join(", ")
            ))
        })
}

/// Панель-операнд вызова `call`.
fn panel_id(call: &str, value: &str) -> Result<PanelId, Usage> {
    value
        .parse()
        .map_err(|_| usage(format!("{call}: неверный идентификатор панели «{value}»")))
}

/// Не больше одного операнда вызова `call`.
fn optional_operand<'a>(call: &str, operands: &'a [String]) -> Result<Option<&'a str>, Usage> {
    match operands {
        [] => Ok(None),
        [operand] => Ok(Some(operand)),
        _ => Err(usage(format!(
            "{call}: ожидается не больше одного операнда, получено: {}",
            operands.len()
        ))),
    }
}

/// Идентификатор-операнд `what` вызова `call`.
fn operand_id<T: FromStr>(call: &str, what: &str, value: &str) -> Result<T, Usage> {
    value
        .parse()
        .map_err(|_| usage(format!("{call}: неверный идентификатор {what} «{value}»")))
}

/// Один или несколько проектов-операндов вызова `call`.
fn project_ids(call: &str, operands: &[String]) -> Result<Vec<ProjectId>, Usage> {
    if operands.is_empty() {
        return Err(usage(format!("{call}: нужен хотя бы один проект")));
    }
    operands
        .iter()
        .map(|value| operand_id(call, "проекта", value))
        .collect()
}

fn parse_id<T: FromStr>(flag: Flag, value: &str) -> Result<T, Usage> {
    value
        .parse()
        .map_err(|_| usage(format!("{}: неверный идентификатор «{value}»", flag.name())))
}

/// Путь-операнд вызова `call`, сделанный абсолютным без канонизации: канонизирует ядро.
fn absolute_path(
    call: &str,
    path: &str,
    absolute: &dyn Fn(&Path) -> io::Result<PathBuf>,
) -> Result<PathBuf, Usage> {
    absolute(Path::new(path)).map_err(|error| {
        usage(format!(
            "{call}: путь «{path}» не сделан абсолютным: {error}"
        ))
    })
}

/// Ровно `N` операндов вызова `call`.
/// Значение `config set`: `true` и `false` — логическое значение TOML, остальное — строка. Подходит
/// ли значение параметру, решает владелец.
fn setting_value(text: &str) -> Value {
    match text {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => Value::String(text.to_owned()),
    }
}

fn operands<const N: usize>(call: &str, operands: &[String]) -> Result<[String; N], Usage> {
    <[String; N]>::try_from(operands.to_vec()).map_err(|_| {
        usage(format!(
            "{call}: ожидается операндов: {N}, получено: {}",
            operands.len()
        ))
    })
}

/// Разобрать аргументы без имени программы. Относительный путь `project add` делается
/// абсолютным через `absolute` без канонизации: канонизирует ядро.
pub fn parse(
    args: Vec<OsString>,
    absolute: &dyn Fn(&Path) -> io::Result<PathBuf>,
) -> Result<Parsed, Usage> {
    let args = args
        .into_iter()
        .enumerate()
        .map(|(index, arg)| {
            arg.into_string()
                .map_err(|_| usage(format!("аргумент {} не в UTF-8", index + 1)))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let given = Given::scan(args)?;
    if given.has(Flag::Help) {
        return Ok(Parsed::Help);
    }
    let timeout = match given.value(Flag::Timeout) {
        None => CLI_TIMEOUT,
        Some(value) => match value.parse::<u64>() {
            Ok(millis) if millis > 0 => Duration::from_millis(millis),
            Ok(_) | Err(_) => {
                return Err(usage(format!(
                    "--timeout: ожидается целое число миллисекунд больше нуля, получено «{value}»"
                )));
            }
        },
    };
    let socket = match given.value(Flag::Socket) {
        None => None,
        Some("") => return Err(usage("--socket: пустой путь")),
        Some(path) => Some(PathBuf::from(path)),
    };
    Ok(Parsed::Run(Invocation {
        json: given.has(Flag::Json),
        timeout,
        socket,
        action: action(&given, absolute)?,
    }))
}

fn action(given: &Given, absolute: &dyn Fn(&Path) -> io::Result<PathBuf>) -> Result<Action, Usage> {
    let (call, rest) = match given.operands.split_first() {
        None => return Err(usage("не указан вызов")),
        Some((group, rest))
            if matches!(
                group.as_str(),
                "workspace"
                    | "project"
                    | "folder"
                    | "workbench"
                    | "layout"
                    | "panel"
                    | "plugin"
                    | "keymap"
                    | "config"
                    | "ui"
                    | "window"
                    | "app"
                    | "gallery"
            ) =>
        {
            match rest.split_first() {
                Some((verb, rest)) => (format!("{group} {verb}"), rest),
                None => return Err(usage(format!("{group}: не указано действие"))),
            }
        }
        Some((group, rest)) if group == "causes" => match rest.split_first() {
            Some((verb, rest)) if verb == "set" || verb == "clear" => {
                (format!("causes {verb}"), rest)
            }
            _ => (group.clone(), rest),
        },
        Some((call, rest)) => (call.clone(), rest),
    };
    let call = call.as_str();
    let command = |command: Command, scope: TreeScope| Ok(Action::Command { command, scope });
    match call {
        "version" => {
            given.only(call, &[])?;
            operands::<0>(call, rest)?;
            Ok(Action::Version)
        }
        "status" => {
            given.only(call, &[])?;
            operands::<0>(call, rest)?;
            Ok(Action::Status)
        }
        "tree" => {
            given.only(call, &[Flag::Workspace, Flag::All])?;
            operands::<0>(call, rest)?;
            Ok(Action::Tree(given.scope(call)?))
        }
        "workspace new" => {
            given.only(call, &[Flag::All])?;
            let [title] = operands(call, rest)?;
            let scope = given.all_only(call)?;
            command(Command::WorkspaceCreate { title }, scope)
        }
        "workspace rename" => {
            given.only(call, &[Flag::Target, Flag::Workspace, Flag::All])?;
            let [title] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let workspace = given.workspace_target(call, scope)?;
            command(Command::WorkspaceRename { workspace, title }, scope)
        }
        "workspace focus" => {
            given.only(call, &[Flag::Target, Flag::Workspace, Flag::All])?;
            operands::<0>(call, rest)?;
            let scope = given.scope(call)?;
            let workspace = given.workspace_target(call, scope)?;
            command(Command::WindowFocusWorkspace { workspace }, scope)
        }
        "workspace order" => {
            given.only(call, &[Flag::To, Flag::All])?;
            let [workspace] = operands(call, rest)?;
            let scope = given.all_only(call)?;
            let workspace = operand_id(call, "воркспейса", &workspace)?;
            let to = given.place(call)?;
            command(Command::WorkspaceOrder { workspace, to }, scope)
        }
        "workspace delete" => {
            given.only(call, &[Flag::Workspace, Flag::All])?;
            let [workspace] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let workspace = operand_id(call, "воркспейса", &workspace)?;
            command(Command::WorkspaceDelete { workspace }, scope)
        }
        "workspace restore" => {
            given.only(call, &[Flag::All])?;
            let [workspace] = operands(call, rest)?;
            let scope = given.all_only(call)?;
            let workspace = operand_id(call, "воркспейса", &workspace)?;
            command(Command::WorkspaceRestore { workspace }, scope)
        }
        "project remove" | "project restore" | "project forget" => {
            given.only(call, &[Flag::Preview, Flag::Workspace, Flag::All])?;
            let projects = project_ids(call, rest)?;
            let scope = given.scope(call)?;
            let preview = given.has(Flag::Preview);
            let set = match call {
                "project remove" => Command::ProjectRemove { projects, preview },
                "project restore" => Command::ProjectRestore { projects, preview },
                _ => Command::ProjectForget { projects, preview },
            };
            command(set, scope)
        }
        "project move" => {
            given.only(call, &[Flag::To, Flag::Preview, Flag::All])?;
            let projects = project_ids(call, rest)?;
            let scope = given.all_only(call)?;
            let workspace = given
                .value(Flag::To)
                .ok_or_else(|| usage(format!("{call}: нужен --to <воркспейс>")))
                .and_then(|id| parse_id(Flag::To, id))?;
            let preview = given.has(Flag::Preview);
            command(
                Command::ProjectMove {
                    projects,
                    workspace,
                    preview,
                },
                scope,
            )
        }
        "project show" | "project hide" => {
            given.only(call, &[Flag::Workspace, Flag::All])?;
            let projects = project_ids(call, rest)?;
            let scope = given.scope(call)?;
            let command_of = if call == "project show" {
                |projects| Command::ProjectShow {
                    projects,
                    restore: None,
                }
            } else {
                |projects| Command::ProjectHide { projects }
            };
            command(command_of(projects), scope)
        }
        "project order" => {
            given.only(call, &[Flag::To, Flag::Workspace, Flag::All])?;
            let [project] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let project = operand_id(call, "проекта", &project)?;
            let to = given.place(call)?;
            command(Command::ProjectOrder { project, to }, scope)
        }
        "project rename" => {
            given.only(call, &[Flag::Workspace, Flag::All])?;
            let [project, title] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let project = operand_id(call, "проекта", &project)?;
            command(Command::ProjectRename { project, title }, scope)
        }
        "project list" => {
            given.only(
                call,
                &[
                    Flag::Section,
                    Flag::Order,
                    Flag::Query,
                    Flag::Match,
                    Flag::Offset,
                    Flag::Limit,
                    Flag::Target,
                    Flag::Workspace,
                    Flag::All,
                ],
            )?;
            operands::<0>(call, rest)?;
            let scope = given.scope(call)?;
            let workspace = given.workspace_target(call, scope)?;
            let section = given
                .value(Flag::Section)
                .map(|section| {
                    name_of(
                        Flag::Section.name(),
                        section,
                        &[
                            ("all", CatalogSection::All),
                            ("listed", CatalogSection::Listed),
                            ("removed", CatalogSection::Removed),
                        ],
                    )
                })
                .transpose()?
                .unwrap_or(CatalogSection::All);
            let order = given
                .value(Flag::Order)
                .map(|order| {
                    name_of(
                        Flag::Order.name(),
                        order,
                        &[
                            ("name", CatalogOrder::Name),
                            ("opened", CatalogOrder::Opened),
                            ("list", CatalogOrder::List),
                            ("picker", CatalogOrder::Picker),
                        ],
                    )
                })
                .transpose()?
                .unwrap_or(match section {
                    CatalogSection::Listed => CatalogOrder::List,
                    CatalogSection::All | CatalogSection::Removed => CatalogOrder::Name,
                });
            let matching = given
                .value(Flag::Match)
                .map(|matching| {
                    name_of(
                        Flag::Match.name(),
                        matching,
                        &[
                            ("substring", CatalogMatch::Substring),
                            ("score", CatalogMatch::Score),
                        ],
                    )
                })
                .transpose()?
                .unwrap_or_default();
            let number = |flag: Flag, default: u32| -> Result<u32, Usage> {
                given.value(flag).map_or(Ok(default), |value| {
                    value.parse().map_err(|_| {
                        usage(format!(
                            "{}: ожидается целое число без знака, получено «{value}»",
                            flag.name()
                        ))
                    })
                })
            };
            let limit = number(Flag::Limit, CATALOG_LIMIT)?;
            if limit == 0 || limit > CATALOG_LIMIT {
                return Err(usage(format!(
                    "--limit: ожидается число от 1 до {CATALOG_LIMIT}, получено {limit}"
                )));
            }
            Ok(Action::Read(Query::Catalog {
                scope,
                workspace,
                section,
                order,
                search: given.value(Flag::Query).map(str::to_owned),
                matching,
                snapshot: None,
                offset: number(Flag::Offset, 0)?,
                limit,
            }))
        }
        "causes" => {
            given.only(call, &[Flag::Workspace, Flag::All])?;
            operands::<0>(call, rest)?;
            Ok(Action::Read(Query::Causes {
                scope: given.scope(call)?,
            }))
        }
        "causes set" => {
            given.only(call, &[])?;
            let [path] = operands(call, rest)?;
            Ok(Action::CausesSet(PathBuf::from(path)))
        }
        "causes clear" => {
            given.only(call, &[])?;
            let [id] = operands(call, rest)?;
            Ok(Action::CausesClear(id))
        }
        "project add" => {
            given.only(
                call,
                &[Flag::Title, Flag::Target, Flag::Workspace, Flag::All],
            )?;
            if rest.is_empty() {
                return Err(usage(format!("{call}: нужна хотя бы одна папка")));
            }
            let scope = given.scope(call)?;
            let workspace = given.workspace_target(call, scope)?;
            let roots = rest
                .iter()
                .map(|path| absolute_path(call, path, absolute))
                .collect::<Result<_, _>>()?;
            let title = given.value(Flag::Title).map(str::to_owned);
            command(
                Command::ProjectAdd {
                    workspace,
                    roots,
                    title,
                },
                scope,
            )
        }
        "project scan" => {
            given.only(call, &[Flag::Target, Flag::Workspace, Flag::All])?;
            let [path] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let workspace = given.workspace_target(call, scope)?;
            let path = absolute_path(call, &path, absolute)?;
            command(Command::ProjectScan { workspace, path }, scope)
        }
        "project open" => {
            given.only(call, &[Flag::Workspace, Flag::All])?;
            let [project] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let project = operand_id(call, "проекта", &project)?;
            command(Command::ProjectOpen { project }, scope)
        }
        "folder open" => {
            given.only(call, &[Flag::Workspace, Flag::All])?;
            let [path] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let workspace = match scope {
                TreeScope::Workspace(workspace) => Some(workspace),
                TreeScope::All => None,
            };
            let path = absolute_path(call, &path, absolute)?;
            command(Command::FolderOpen { path, workspace }, scope)
        }
        "workbench new" => {
            given.only(call, &[Flag::Target, Flag::Workspace, Flag::All])?;
            let [title] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let project: ProjectId = given.target(call)?;
            command(Command::WorkbenchCreate { project, title }, scope)
        }
        "workbench rename" => {
            given.only(call, &[Flag::Target, Flag::Workspace, Flag::All])?;
            let [title] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let workbench: WorkbenchId = given.target(call)?;
            command(Command::WorkbenchRename { workbench, title }, scope)
        }
        "workbench open" => {
            given.only(call, &[Flag::Target, Flag::Workspace, Flag::All])?;
            operands::<0>(call, rest)?;
            let scope = given.scope(call)?;
            let workbench: WorkbenchId = given.target(call)?;
            command(Command::WorkbenchOpen { workbench }, scope)
        }
        "layout get" => {
            given.only(call, &[Flag::Workbench, Flag::Workspace, Flag::All])?;
            operands::<0>(call, rest)?;
            Ok(Action::Layout {
                scope: given.scope(call)?,
                workbench: given.workbench()?,
            })
        }
        "layout split" => {
            given.only(call, &[Flag::Open, Flag::Axis, Flag::Workspace, Flag::All])?;
            let [panel] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let panel = panel_id(call, &panel)?;
            let open = given.value(Flag::Open).map(str::to_owned);
            let axis = given
                .value(Flag::Axis)
                .map(|axis| {
                    name_of(
                        Flag::Axis.name(),
                        axis,
                        &[("row", SplitAxis::Row), ("stack", SplitAxis::Stack)],
                    )
                })
                .transpose()?;
            command(Command::LayoutSplit { panel, open, axis }, scope)
        }
        "layout resize" if given.has(Flag::By) => {
            given.only(
                call,
                &[
                    Flag::By,
                    Flag::Width,
                    Flag::Height,
                    Flag::Panel,
                    Flag::Workbench,
                    Flag::Workspace,
                    Flag::All,
                ],
            )?;
            operands::<0>(call, rest)?;
            let scope = given.scope(call)?;
            let dimension = match (given.has(Flag::Width), given.has(Flag::Height)) {
                (true, false) => Dimension::Width,
                (false, true) => Dimension::Height,
                (true, true) => {
                    return Err(usage(format!(
                        "{call}: --width и --height взаимоисключающие"
                    )));
                }
                (false, false) => {
                    return Err(usage(format!("{call}: с --by нужен --width или --height")));
                }
            };
            let by = given.value(Flag::By).unwrap_or_default();
            let delta = by.parse::<i32>().map_err(|_| {
                usage(format!(
                    "--by: ожидается целое число точек со знаком, получено «{by}»"
                ))
            })?;
            let target = given
                .value(Flag::Panel)
                .map(|panel| panel_id(call, panel))
                .transpose()?;
            let workbench = given.workbench()?;
            if target.is_some() && workbench.is_some() {
                return Err(usage(format!(
                    "{call}: --panel и --workbench взаимоисключающие"
                )));
            }
            command(
                Command::LayoutResizeBy {
                    target,
                    workbench,
                    dimension,
                    delta,
                },
                scope,
            )
        }
        "layout toggle" => {
            given.only(call, &[])?;
            let [target] = operands(call, rest)?;
            let target = ToggleTarget::parse(&target).ok_or_else(|| {
                usage(format!(
                    "{call}: ожидается side, navigator, bottom, plate или right, получено «{target}»"
                ))
            })?;
            Ok(Action::Ui(UiRequest::Command(UiCommand::LayoutToggle(
                target,
            ))))
        }
        "panel tab" => {
            given.only(call, &[Flag::Workbench, Flag::Workspace, Flag::All])?;
            let [tab] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let workbench = given
                .workbench()?
                .ok_or_else(|| usage(format!("{call}: нужен --workbench <id>")))?;
            let tab = match tab.as_str() {
                "prev" => Command::TabPrev { workbench },
                "next" => Command::TabNext { workbench },
                number => Command::TabSelect {
                    workbench,
                    index: number.parse().map_err(|_| {
                        usage(format!(
                            "{call}: ожидается prev, next или номер вкладки с единицы, получено «{number}»"
                        ))
                    })?,
                },
            };
            command(tab, scope)
        }
        "layout resize" => {
            given.only(
                call,
                &[
                    Flag::Zone,
                    Flag::PartOf,
                    Flag::Workbench,
                    Flag::Workspace,
                    Flag::All,
                ],
            )?;
            let [size] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let zone = given.zone(call)?;
            let part_of = given
                .value(Flag::PartOf)
                .map(|panel| panel_id(call, panel))
                .transpose()?;
            let size = size.parse().map_err(|_| {
                usage(format!(
                    "{call}: ожидается размер — целое без знака, получено «{size}»"
                ))
            })?;
            command(
                Command::LayoutResize {
                    workbench: given.workbench()?,
                    zone,
                    part_of,
                    size,
                },
                scope,
            )
        }
        "layout equal" => {
            given.only(
                call,
                &[Flag::Zone, Flag::Workbench, Flag::Workspace, Flag::All],
            )?;
            operands::<0>(call, rest)?;
            let scope = given.scope(call)?;
            let zone = given.zone(call)?;
            command(
                Command::LayoutEqual {
                    workbench: given.workbench()?,
                    zone,
                },
                scope,
            )
        }
        "layout zoom" => {
            given.only(
                call,
                &[Flag::Off, Flag::Workbench, Flag::Workspace, Flag::All],
            )?;
            let panel = optional_operand(call, rest)?;
            let scope = given.scope(call)?;
            let workbench = given.workbench()?;
            let zoom = match (panel, given.has(Flag::Off)) {
                (Some(_), true) => {
                    return Err(usage(format!("{call}: панель и --off взаимоисключающие")));
                }
                (Some(_), false) if workbench.is_some() => {
                    return Err(usage(format!(
                        "{call}: --workbench не применим к развороту панели"
                    )));
                }
                (Some(panel), false) => Command::LayoutZoom {
                    panel: Some(panel_id(call, panel)?),
                    workbench: None,
                    off: None,
                },
                (None, true) => Command::LayoutZoom {
                    panel: None,
                    workbench,
                    off: Some(true),
                },
                (None, false) => return Err(usage(format!("{call}: нужна панель или --off"))),
            };
            command(zoom, scope)
        }
        "layout only" => {
            given.only(call, &[Flag::Workbench, Flag::Workspace, Flag::All])?;
            operands::<0>(call, rest)?;
            let scope = given.scope(call)?;
            command(
                Command::LayoutOnly {
                    workbench: given.workbench()?,
                },
                scope,
            )
        }
        "layout show" | "layout hide" => {
            given.only(call, &[Flag::Workbench, Flag::Workspace, Flag::All])?;
            let [target] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let target = name_of(
                call,
                &target,
                &[
                    ("navigator", Hideable::Navigator),
                    ("plate", Hideable::Plate),
                    ("right", Hideable::Right),
                    ("bottom", Hideable::Bottom),
                ],
            )?;
            command(
                Command::LayoutVisibility {
                    workbench: given.workbench()?,
                    target,
                    visible: call == "layout show",
                },
                scope,
            )
        }
        "panel focus" => {
            given.only(
                call,
                &[Flag::Dir, Flag::Workbench, Flag::Workspace, Flag::All],
            )?;
            let panel = optional_operand(call, rest)?;
            let scope = given.scope(call)?;
            let workbench = given.workbench()?;
            let focus = match (panel, given.value(Flag::Dir)) {
                (Some(_), Some(_)) => {
                    return Err(usage(format!("{call}: панель и --dir взаимоисключающие")));
                }
                (Some(_), None) if workbench.is_some() => {
                    return Err(usage(format!(
                        "{call}: --workbench не применим к фокусу панели"
                    )));
                }
                (Some(panel), None) => Command::PanelFocus {
                    panel: Some(panel_id(call, panel)?),
                    workbench: None,
                    direction: None,
                },
                (None, Some(direction)) => Command::PanelFocus {
                    panel: None,
                    workbench,
                    direction: Some(name_of(
                        Flag::Dir.name(),
                        direction,
                        &[
                            ("h", Direction::Left),
                            ("j", Direction::Down),
                            ("k", Direction::Up),
                            ("l", Direction::Right),
                        ],
                    )?),
                },
                (None, None) => return Err(usage(format!("{call}: нужна панель или --dir"))),
            };
            command(focus, scope)
        }
        "panel select" | "panel close" => {
            given.only(call, &[Flag::Workspace, Flag::All])?;
            let [panel] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let panel = panel_id(call, &panel)?;
            command(
                if call == "panel select" {
                    Command::PanelSelect { panel }
                } else {
                    Command::PanelClose { panel }
                },
                scope,
            )
        }
        "panel move" => {
            given.only(call, &[Flag::Zone, Flag::Workspace, Flag::All])?;
            let [panel] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let panel = panel_id(call, &panel)?;
            let zone = given.zone(call)?;
            command(Command::PanelMove { panel, zone }, scope)
        }
        "panel move-part" => {
            given.only(call, &[Flag::To, Flag::Edge, Flag::Workspace, Flag::All])?;
            let [panel] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let panel = panel_id(call, &panel)?;
            let anchor = given
                .value(Flag::To)
                .ok_or_else(|| usage(format!("{call}: нужен --to <панель>")))?;
            let anchor = panel_id(call, anchor)?;
            let edge = given
                .value(Flag::Edge)
                .map(|edge| {
                    name_of(
                        Flag::Edge.name(),
                        edge,
                        &[("before", Edge::Before), ("after", Edge::After)],
                    )
                })
                .transpose()?;
            command(
                Command::PanelMovePart {
                    panel,
                    anchor,
                    edge,
                },
                scope,
            )
        }
        "panel open" => {
            given.only(
                call,
                &[
                    Flag::Workbench,
                    Flag::Zone,
                    Flag::Args,
                    Flag::Workspace,
                    Flag::All,
                ],
            )?;
            let [plugin] = operands(call, rest)?;
            let scope = given.scope(call)?;
            command(
                Command::PanelOpen {
                    plugin,
                    workbench: given.workbench()?,
                    zone: given.optional_zone()?,
                    args: given.args()?,
                },
                scope,
            )
        }
        "panel command" => {
            given.only(call, &[Flag::Args, Flag::Workspace, Flag::All])?;
            let [panel, name] = operands(call, rest)?;
            let scope = given.scope(call)?;
            let panel = panel_id(call, &panel)?;
            command(
                Command::PanelCommand {
                    panel,
                    name,
                    args: given.args()?,
                },
                scope,
            )
        }
        "panel get" => {
            given.only(call, &[Flag::Workspace, Flag::All])?;
            let [panel] = operands(call, rest)?;
            let scope = given.scope(call)?;
            Ok(Action::Panel {
                scope,
                panel: panel_id(call, &panel)?,
            })
        }
        "plugin list" => {
            given.only(call, &[])?;
            operands::<0>(call, rest)?;
            Ok(Action::Plugins)
        }
        "keymap list" => {
            given.only(call, &[Flag::Follow])?;
            operands::<0>(call, rest)?;
            Ok(Action::Keymap(if given.has(Flag::Follow) {
                KeymapRequest::Subscribe
            } else {
                KeymapRequest::Query
            }))
        }
        "keymap reload" => {
            given.only(call, &[])?;
            operands::<0>(call, rest)?;
            Ok(Action::Keymap(KeymapRequest::Reload))
        }
        "keymap bind" => {
            given.only(call, &[Flag::Args, Flag::Replace, Flag::Base])?;
            let [action, sequence] = operands(call, rest)?;
            let replace = match (given.has(Flag::Replace), given.value(Flag::Base)) {
                (false, None) => KeymapReplace::No,
                (true, None) => KeymapReplace::Current,
                (true, Some(base)) => KeymapReplace::Base(base.to_owned()),
                (false, Some(_)) => {
                    return Err(usage(format!("{call}: --base только вместе с --replace")));
                }
            };
            Ok(Action::Keymap(KeymapRequest::Edit(KeymapEdit::Bind(
                KeymapBind {
                    action,
                    args: given.args()?,
                    sequence,
                    replace,
                },
            ))))
        }
        "keymap unbind" => {
            given.only(call, &[Flag::Args])?;
            let [action] = operands(call, rest)?;
            Ok(Action::Keymap(KeymapRequest::Edit(KeymapEdit::Unbind(
                KeymapUnbind {
                    action,
                    args: given.args()?,
                },
            ))))
        }
        "config list" => {
            given.only(call, &[Flag::Follow])?;
            operands::<0>(call, rest)?;
            Ok(Action::Settings(if given.has(Flag::Follow) {
                SettingsRequest::Subscribe
            } else {
                SettingsRequest::Query
            }))
        }
        "config get" => {
            given.only(call, &[])?;
            let [key] = operands(call, rest)?;
            Ok(Action::SettingsGet(key))
        }
        "config set" => {
            given.only(call, &[])?;
            let [key, value] = operands(call, rest)?;
            Ok(Action::Settings(SettingsRequest::Set {
                key,
                value: setting_value(&value),
            }))
        }
        "config reload" => {
            given.only(call, &[])?;
            operands::<0>(call, rest)?;
            Ok(Action::Settings(SettingsRequest::Reload))
        }
        "events" => {
            given.only(call, &[Flag::Since, Flag::Follow, Flag::All])?;
            operands::<0>(call, rest)?;
            given.all_only(call)?;
            match (given.value(Flag::Since), given.has(Flag::Follow)) {
                (Some(_), true) => Err(usage("events: --since и --follow взаимоисключающие")),
                (Some(cursor), false) => cursor
                    .parse()
                    .map(|cursor| Action::EventsSince(Revision(cursor)))
                    .map_err(|_| usage(format!("--since: ожидается ревизия, получено «{cursor}»"))),
                (None, true) => Ok(Action::Follow),
                (None, false) => Err(usage("events: нужен --since <курсор> или --follow")),
            }
        }
        "ui window" if rest.first().is_some_and(|verb| verb == "size") => {
            given.only(call, &[])?;
            let [_, width, height] = operands("ui window size", rest)
                .map_err(|_| usage("ui window size: ожидаются ширина и высота"))?;
            let side = |name: &str, value: &str| {
                value
                    .parse::<u32>()
                    .ok()
                    .filter(|side| *side > 0)
                    .ok_or_else(|| {
                        usage(format!(
                            "ui window size: {name} — целое число точек больше нуля, получено «{value}»"
                        ))
                    })
            };
            Ok(Action::Ui(UiRequest::WindowSize {
                width: side("ширина", &width)?,
                height: side("высота", &height)?,
            }))
        }
        "ui window" | "ui inspect" | "ui stats" | "window close" | "app quit" => {
            given.only(call, &[])?;
            operands::<0>(call, rest)?;
            let request = match call {
                "ui window" => UiRequest::Window,
                "ui inspect" => UiRequest::Inspect,
                "ui stats" => UiRequest::Stats,
                "window close" => UiRequest::Command(UiCommand::WindowClose),
                _ => UiRequest::Command(UiCommand::AppQuit),
            };
            Ok(Action::Ui(request))
        }
        "ui receipts" => {
            given.only(call, &[Flag::After])?;
            operands::<0>(call, rest)?;
            let after = given
                .value(Flag::After)
                .map(|value| {
                    value.parse::<u64>().map_err(|_| {
                        usage(format!(
                            "--after: ожидается номер квитанции, получено «{value}»"
                        ))
                    })
                })
                .transpose()?;
            Ok(Action::Ui(UiRequest::Receipts { after }))
        }
        "ui cell" => {
            given.only(call, &[Flag::Contrast, Flag::Motion])?;
            operands::<0>(call, rest)?;
            let contrast = given
                .value(Flag::Contrast)
                .map(|value| {
                    name_of(
                        "--contrast",
                        value,
                        &[
                            ("normal", CellContrast::Normal),
                            ("high", CellContrast::Increased),
                            ("system", CellContrast::System),
                        ],
                    )
                })
                .transpose()?;
            let motion = given
                .value(Flag::Motion)
                .map(|value| {
                    name_of(
                        "--motion",
                        value,
                        &[
                            ("full", CellMotion::Normal),
                            ("reduce", CellMotion::Reduced),
                            ("system", CellMotion::System),
                        ],
                    )
                })
                .transpose()?;
            if contrast.is_none() && motion.is_none() {
                return Err(usage(format!("{call}: нужен --contrast или --motion")));
            }
            Ok(Action::Ui(UiRequest::Cell { contrast, motion }))
        }
        "ui list" => {
            given.only(call, &[])?;
            let [step] = operands(call, rest)?;
            let action = ListAction::parse(&step).ok_or_else(|| {
                usage(format!(
                    "{call}: ожидается down, up, top, bottom, page-down, page-up, collapse, expand \
                     или activate, получено «{step}»"
                ))
            })?;
            Ok(Action::Ui(UiRequest::Command(UiCommand::List(action))))
        }
        "ui mode" => {
            given.only(call, &[])?;
            let [value] = operands(call, rest)?;
            if value == "get" {
                return Ok(Action::Ui(UiRequest::Mode));
            }
            let action = ModeAction::parse(&value).ok_or_else(|| {
                usage(format!(
                    "{call}: ожидается navigation, input, toggle или get, получено «{value}»"
                ))
            })?;
            Ok(Action::Ui(UiRequest::Command(UiCommand::Mode(action))))
        }
        "ui history" => {
            given.only(call, &[])?;
            let [value] = operands(call, rest)?;
            if value == "get" {
                return Ok(Action::Ui(UiRequest::History));
            }
            let step = HistoryStep::parse(&value).ok_or_else(|| {
                usage(format!(
                    "{call}: ожидается back, forward или get, получено «{value}»"
                ))
            })?;
            Ok(Action::Ui(UiRequest::Command(UiCommand::History(step))))
        }
        "ui latency" => {
            given.only(call, &[Flag::Ticks])?;
            let [verb] = operands(call, rest)?;
            match verb.as_str() {
                "reset" => Ok(Action::Ui(UiRequest::Latency {
                    ticks: given.has(Flag::Ticks),
                })),
                _ => Err(usage(format!("{call}: ожидается reset, получено «{verb}»"))),
            }
        }
        "ui move-lock" => {
            given.only(call, &[])?;
            let Some((verb, ids)) = rest.split_first() else {
                return Err(usage(format!("{call}: ожидается set или clear")));
            };
            let on = match verb.as_str() {
                "set" => true,
                "clear" => false,
                _ => {
                    return Err(usage(format!(
                        "{call}: ожидается set или clear, получено «{verb}»"
                    )));
                }
            };
            let projects = project_ids(call, ids)?;
            Ok(Action::Ui(UiRequest::MoveLock { projects, on }))
        }
        "ui drop" => {
            given.only(call, &[Flag::Path])?;
            operands::<0>(call, rest)?;
            let path = given
                .value(Flag::Path)
                .ok_or_else(|| usage(format!("{call}: нужен --path <путь>")))?;
            let path = absolute_path(call, path, absolute)?;
            Ok(Action::Ui(UiRequest::Drop { path }))
        }
        "ui overlay" => {
            given.only(call, &[])?;
            operands::<0>(call, rest)?;
            Ok(Action::Ui(UiRequest::Overlay))
        }
        "ui palette" => {
            given.only(call, &[Flag::Query, Flag::Category])?;
            let [verb] = operands(call, rest)?;
            let query = given.value(Flag::Query).map(str::to_owned);
            let category = given
                .value(Flag::Category)
                .map(|value| {
                    PaletteCategory::parse(value).ok_or_else(|| {
                        usage(format!(
                            "--category: ожидается all или id группы (cmd, panel, prj…), получено «{value}»"
                        ))
                    })
                })
                .transpose()?;
            match verb.as_str() {
                "open" if query.is_none() && category.is_none() => Ok(Action::Ui(
                    UiRequest::Command(UiCommand::OverlayOpen(OverlayKind::Palette)),
                )),
                "open" => Ok(Action::Ui(UiRequest::PaletteOpen { query, category })),
                "close" if query.is_none() && category.is_none() => {
                    Ok(Action::Ui(UiRequest::OverlayClose(OverlayKind::Palette)))
                }
                "close" => Err(usage(format!(
                    "{call} close: --query и --category не применимы"
                ))),
                _ => Err(usage(format!(
                    "{call}: ожидается open или close, получено «{verb}»"
                ))),
            }
        }
        "ui hints" => {
            given.only(call, &[])?;
            let [verb] = operands(call, rest)?;
            match verb.as_str() {
                "open" => Ok(Action::Ui(UiRequest::Command(UiCommand::OverlayOpen(
                    OverlayKind::Hints,
                )))),
                "close" => Ok(Action::Ui(UiRequest::OverlayClose(OverlayKind::Hints))),
                _ => Err(usage(format!(
                    "{call}: ожидается open или close, получено «{verb}»"
                ))),
            }
        }
        "ui cmdline" => {
            given.only(call, &[])?;
            match rest {
                [verb] if verb == "open" => Ok(Action::Ui(UiRequest::Command(
                    UiCommand::OverlayOpen(OverlayKind::Cmdline),
                ))),
                [verb] if verb == "close" => {
                    Ok(Action::Ui(UiRequest::OverlayClose(OverlayKind::Cmdline)))
                }
                [verb, text] if verb == "run" => {
                    Ok(Action::Ui(UiRequest::CmdlineRun { text: text.clone() }))
                }
                [verb, ..] if verb == "run" => {
                    Err(usage(format!("{call} run: ожидается один текст строки")))
                }
                _ => Err(usage(format!(
                    "{call}: ожидается open, close или run <текст>"
                ))),
            }
        }
        "ui notifications" => {
            given.only(call, &[])?;
            match rest {
                [verb] if verb == "list" => Ok(Action::Ui(UiRequest::Notifications)),
                [verb] if verb == "open" => {
                    Ok(Action::Ui(UiRequest::Command(UiCommand::NotificationsOpen)))
                }
                [verb, id] if verb == "run" => {
                    let id = id.parse::<u64>().map_err(|_| {
                        usage(format!(
                            "{call} run: id уведомления — число из ui notifications list, получено «{id}»"
                        ))
                    })?;
                    Ok(Action::Ui(UiRequest::NotificationRun { id }))
                }
                [verb, ..] if verb == "run" => {
                    Err(usage(format!("{call} run: ожидается один id уведомления")))
                }
                [verb, state] if verb == "hold" => match state.as_str() {
                    "on" => Ok(Action::Ui(UiRequest::NotificationsHold { on: true })),
                    "off" => Ok(Action::Ui(UiRequest::NotificationsHold { on: false })),
                    _ => Err(usage(format!(
                        "{call} hold: ожидается on или off, получено «{state}»"
                    ))),
                },
                [verb, ..] if verb == "hold" => {
                    Err(usage(format!("{call} hold: ожидается on или off")))
                }
                _ => Err(usage(format!(
                    "{call}: ожидается list, open, run <id> или hold <on|off>"
                ))),
            }
        }
        "ui projects" => match rest {
            [verb] if verb == "add" => {
                given.only(call, &[Flag::Tab])?;
                let tab = given
                    .value(Flag::Tab)
                    .map(|tab| {
                        name_of(
                            Flag::Tab.name(),
                            tab,
                            &AddFormTab::ALL.map(|tab| (tab.as_str(), tab)),
                        )
                    })
                    .transpose()?;
                Ok(Action::Ui(match tab {
                    None => UiRequest::Command(UiCommand::ProjectAddForm),
                    Some(tab) => UiRequest::AddForm { tab },
                }))
            }
            [verb] if verb == "manage" => {
                given.only(call, &[Flag::Section, Flag::Query])?;
                let section = given
                    .value(Flag::Section)
                    .map(|section| {
                        name_of(
                            Flag::Section.name(),
                            section,
                            &[
                                ("all", CatalogSection::All),
                                ("listed", CatalogSection::Listed),
                                ("removed", CatalogSection::Removed),
                            ],
                        )
                    })
                    .transpose()?;
                let query = given.value(Flag::Query);
                Ok(Action::Ui(if section.is_none() && query.is_none() {
                    UiRequest::Command(UiCommand::ProjectsManage)
                } else {
                    UiRequest::Manage {
                        section: section.unwrap_or(CatalogSection::All),
                        query: query.unwrap_or_default().to_owned(),
                    }
                }))
            }
            _ => Err(usage(format!("{call}: ожидается manage или add"))),
        },
        "ui workspace" => {
            given.only(call, &[])?;
            match rest {
                [verb] if verb == "popover" => {
                    Ok(Action::Ui(UiRequest::Command(UiCommand::WorkspacePopover)))
                }
                _ => Err(usage(format!("{call}: ожидается popover"))),
            }
        }
        "ui switcher" => {
            given.only(call, &[])?;
            let [verb] = operands(call, rest)?;
            if verb != "open" {
                return Err(usage(format!("{call}: ожидается open, получено «{verb}»")));
            }
            Ok(Action::Ui(UiRequest::Command(UiCommand::WorkbenchSwitcher)))
        }
        "ui workbench" => {
            given.only(call, &[])?;
            let [verb] = operands(call, rest)?;
            if verb != "new" {
                return Err(usage(format!("{call}: ожидается new, получено «{verb}»")));
            }
            Ok(Action::Ui(UiRequest::Command(UiCommand::WorkbenchNew)))
        }
        "ui keymap" => {
            given.only(call, &[Flag::Args])?;
            let [verb, action] = operands(call, rest)?;
            if verb != "record" {
                return Err(usage(format!(
                    "{call}: ожидается record, получено «{verb}»"
                )));
            }
            Ok(Action::Ui(UiRequest::KeymapRecord(KeymapRecord {
                action,
                args: given.args()?,
            })))
        }
        "ui picker" => {
            given.only(call, &[Flag::Query])?;
            let [verb] = operands(call, rest)?;
            if verb != "open" {
                return Err(usage(format!("{call}: ожидается open, получено «{verb}»")));
            }
            Ok(Action::Ui(match given.value(Flag::Query) {
                None => UiRequest::Command(UiCommand::ProjectPicker),
                Some(query) => UiRequest::Picker {
                    query: query.to_owned(),
                },
            }))
        }
        "ui filter" => {
            given.only(call, &[])?;
            let request = match rest {
                [] => UiRequest::Command(UiCommand::PanelFilter),
                [text] => UiRequest::Filter { text: text.clone() },
                _ => return Err(usage(format!("{call}: ожидается не больше одного текста"))),
            };
            Ok(Action::Ui(request))
        }
        "ui appearance" => {
            given.only(call, &[])?;
            let [value] = operands(call, rest)?;
            if value == "cycle" {
                return Ok(Action::Ui(UiRequest::Command(UiCommand::AppearanceCycle)));
            }
            let choice = AppearanceChoice::parse(&value).ok_or_else(|| {
                usage(format!(
                    "{call}: ожидается light, dark, system или cycle, получено «{value}»"
                ))
            })?;
            Ok(Action::Ui(UiRequest::Command(UiCommand::AppearanceSet(
                choice,
            ))))
        }
        "gallery cell" => {
            given.only(call, &[])?;
            let [appearance, contrast] = operands(call, rest)?;
            let appearance = axis(
                call,
                &appearance,
                &[("light", Lightness::Light), ("dark", Lightness::Dark)],
            )?;
            let contrast = axis(
                call,
                &contrast,
                &[
                    ("normal", Contrast::Normal),
                    ("increased", Contrast::Increased),
                ],
            )?;
            Ok(gallery(GalleryCommand::Cell {
                appearance,
                contrast,
            }))
        }
        "gallery motion" => {
            given.only(call, &[])?;
            let [value] = operands(call, rest)?;
            let motion = match value.as_str() {
                "normal" => Motion::Normal,
                "reduced" => Motion::Reduced,
                _ => {
                    return Err(usage(format!(
                        "{call}: ожидается normal или reduced, получено «{value}»"
                    )));
                }
            };
            Ok(gallery(GalleryCommand::Motion(motion)))
        }
        "gallery focus" => {
            given.only(call, &[])?;
            let [value] = operands(call, rest)?;
            let focus = GalleryFocus::ALL
                .into_iter()
                .find(|focus| focus.as_str() == value)
                .ok_or_else(|| {
                    usage(format!(
                        "{call}: ожидается field, window, tabs, list или tree, получено «{value}»"
                    ))
                })?;
            Ok(gallery(GalleryCommand::Focus(focus)))
        }
        "gallery menu" | "gallery window" => {
            given.only(call, &[])?;
            let [verb] = operands(call, rest)?;
            match (call, verb.as_str()) {
                ("gallery menu", "open") => Ok(gallery(GalleryCommand::MenuOpen)),
                ("gallery window", "recreate") => Ok(gallery(GalleryCommand::WindowRecreate)),
                _ => Err(usage(format!("неизвестный вызов «{call} {verb}»"))),
            }
        }
        "gallery input" => {
            given.only(call, &[])?;
            let [verb] = operands(call, rest)?;
            match verb.as_str() {
                "journal" => Ok(Action::Ui(UiRequest::InputJournal)),
                "reset" => Ok(gallery(GalleryCommand::InputReset)),
                _ => Err(usage(format!(
                    "{call}: ожидается journal или reset, получено «{verb}»"
                ))),
            }
        }
        "gallery rebuild"
        | "gallery reset"
        | "gallery calibration"
        | "gallery sheet"
        | "gallery popover" => {
            given.only(call, &[])?;
            operands::<0>(call, rest)?;
            Ok(gallery(match call {
                "gallery rebuild" => GalleryCommand::Rebuild,
                "gallery reset" => GalleryCommand::Reset,
                "gallery sheet" => GalleryCommand::Sheet,
                "gallery popover" => GalleryCommand::Popover,
                _ => GalleryCommand::Calibration,
            }))
        }
        "gallery tabs" => {
            given.only(call, &[])?;
            let [verb, strip, tab] = operands(call, rest)?;
            if verb != "select" {
                return Err(usage(format!("неизвестный вызов «{call} {verb}»")));
            }
            let strip = GalleryStrip::ALL
                .into_iter()
                .find(|candidate| candidate.as_str() == strip)
                .ok_or_else(|| {
                    usage(format!(
                        "{call} select: ожидается side, center, half или wide, получено «{strip}»"
                    ))
                })?;
            let tab = tab.parse().map_err(|_| {
                usage(format!(
                    "{call} select: ожидается номер вкладки с нуля, получено «{tab}»"
                ))
            })?;
            Ok(gallery(GalleryCommand::TabsSelect { strip, tab }))
        }
        "gallery list" => {
            given.only(call, &[])?;
            let [verb, value] = operands(call, rest)?;
            match verb.as_str() {
                "replace" => {
                    let seed = value.parse().map_err(|_| {
                        usage(format!(
                            "{call} replace: ожидается зерно — целое без знака, получено «{value}»"
                        ))
                    })?;
                    Ok(gallery(GalleryCommand::ListReplace { seed }))
                }
                "scroll" => {
                    let row = value.parse().map_err(|_| {
                        usage(format!(
                            "{call} scroll: ожидается номер строки с нуля, получено «{value}»"
                        ))
                    })?;
                    Ok(gallery(GalleryCommand::ListScroll { row }))
                }
                "ticks" => {
                    let enabled = match value.as_str() {
                        "on" => true,
                        "off" => false,
                        _ => {
                            return Err(usage(format!(
                                "{call} ticks: ожидается on или off, получено «{value}»"
                            )));
                        }
                    };
                    Ok(gallery(GalleryCommand::ListTicks { enabled }))
                }
                _ => Err(usage(format!("неизвестный вызов «{call} {verb}»"))),
            }
        }
        "gallery tree" => {
            given.only(call, &[])?;
            let [verb, value] = operands(call, rest)?;
            if verb != "mutate" {
                return Err(usage(format!("неизвестный вызов «{call} {verb}»")));
            }
            let op = TreeMutation::ALL
                .into_iter()
                .find(|op| op.as_str() == value)
                .ok_or_else(|| {
                    usage(format!(
                        "{call} mutate: ожидается insert, reorder или collapse_parent_of_selected, получено «{value}»"
                    ))
                })?;
            Ok(gallery(GalleryCommand::TreeMutate { op }))
        }
        "gallery place" => {
            given.only(call, &[])?;
            let [value] = operands(call, rest)?;
            let screen = value.parse().map_err(|_| {
                usage(format!(
                    "{call}: ожидается номер экрана из ui window, получено «{value}»"
                ))
            })?;
            Ok(gallery(GalleryCommand::Place { screen }))
        }
        other => Err(usage(format!("неизвестный вызов «{other}»"))),
    }
}

fn gallery(command: GalleryCommand) -> Action {
    Action::Ui(UiRequest::Gallery(command))
}

/// Значение оси `gallery cell`: `auto` — без переопределения галереи.
fn axis<T: Copy>(call: &str, value: &str, names: &[(&str, T)]) -> Result<Option<T>, Usage> {
    if value == "auto" {
        return Ok(None);
    }
    names
        .iter()
        .find(|(name, _)| *name == value)
        .map(|(_, axis)| Some(*axis))
        .ok_or_else(|| {
            let expected: Vec<&str> = names.iter().map(|(name, _)| *name).collect();
            usage(format!(
                "{call}: ожидается {} или auto, получено «{value}»",
                expected.join(", ")
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: &str = "00000000-0000-0000-0000-000000000001";
    const HOME: &str = "00000000-0000-0000-0000-000000000002";
    const PROJECT: &str = "00000000-0000-0000-0000-000000000003";
    const BENCH: &str = "00000000-0000-0000-0000-000000000004";

    fn fake_absolute(path: &Path) -> io::Result<PathBuf> {
        if path.as_os_str().is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "пустой путь"));
        }
        Ok(Path::new("/cwd").join(path))
    }

    fn parse_args(args: &[&str]) -> Result<Parsed, Usage> {
        parse(args.iter().map(OsString::from).collect(), &fake_absolute)
    }

    fn run(args: &[&str]) -> Invocation {
        match parse_args(args) {
            Ok(Parsed::Run(invocation)) => invocation,
            other => panic!("{args:?}: ожидался вызов, получено {other:?}"),
        }
    }

    fn action_of(args: &[&str]) -> Action {
        run(args).action
    }

    fn refused(args: &[&str]) -> String {
        match parse_args(args) {
            Err(Usage(message)) => message,
            other => panic!("{args:?}: ожидалась ошибка использования, получено {other:?}"),
        }
    }

    fn id<T: FromStr>(value: &str) -> T
    where
        T::Err: fmt::Debug,
    {
        value.parse().unwrap()
    }

    fn workspace(value: &str) -> TreeScope {
        TreeScope::Workspace(id(value))
    }

    fn command(command: Command, scope: TreeScope) -> Action {
        Action::Command { command, scope }
    }

    #[test]
    fn every_call_form() {
        assert_eq!(action_of(&["version"]), Action::Version);
        assert_eq!(action_of(&["status"]), Action::Status);
        assert_eq!(action_of(&["tree", "--all"]), Action::Tree(TreeScope::All));
        assert_eq!(
            action_of(&["tree", "--workspace", WORK]),
            Action::Tree(workspace(WORK))
        );
        assert_eq!(
            action_of(&["workspace", "new", "Альфа", "--all"]),
            command(
                Command::WorkspaceCreate {
                    title: "Альфа".into()
                },
                TreeScope::All
            )
        );
        assert_eq!(
            action_of(&["workspace", "rename", "--target", HOME, "Бета", "--all"]),
            command(
                Command::WorkspaceRename {
                    workspace: id(HOME),
                    title: "Бета".into()
                },
                TreeScope::All
            )
        );
        assert_eq!(
            action_of(&["workspace", "focus", "--target", HOME, "--all"]),
            command(
                Command::WindowFocusWorkspace {
                    workspace: id(HOME)
                },
                TreeScope::All
            )
        );
        assert_eq!(
            action_of(&[
                "project",
                "add",
                "/src/app",
                "--title",
                "Приложение",
                "--target",
                WORK,
                "--all"
            ]),
            command(
                Command::ProjectAdd {
                    workspace: id(WORK),
                    roots: vec![PathBuf::from("/src/app")],
                    title: Some("Приложение".into()),
                },
                TreeScope::All
            )
        );
        assert_eq!(
            action_of(&[
                "workbench",
                "new",
                "--target",
                PROJECT,
                "Основная",
                "--workspace",
                WORK
            ]),
            command(
                Command::WorkbenchCreate {
                    project: id(PROJECT),
                    title: "Основная".into()
                },
                workspace(WORK)
            )
        );
        assert_eq!(
            action_of(&["workbench", "rename", "--target", BENCH, "Вторая", "--all"]),
            command(
                Command::WorkbenchRename {
                    workbench: id(BENCH),
                    title: "Вторая".into()
                },
                TreeScope::All
            )
        );
        assert_eq!(
            action_of(&["workbench", "open", "--target", BENCH, "--workspace", WORK]),
            command(
                Command::WorkbenchOpen {
                    workbench: id(BENCH)
                },
                workspace(WORK)
            )
        );
        assert_eq!(
            action_of(&["workspace", "order", HOME, "--to", "2", "--all"]),
            command(
                Command::WorkspaceOrder {
                    workspace: id(HOME),
                    to: NonZeroU32::new(2).unwrap(),
                },
                TreeScope::All
            )
        );
        assert_eq!(
            action_of(&["project", "show", PROJECT, PROJECT, "--workspace", WORK]),
            command(
                Command::ProjectShow {
                    projects: vec![id(PROJECT), id(PROJECT)],
                    restore: None,
                },
                workspace(WORK)
            )
        );
        assert_eq!(
            action_of(&["project", "hide", PROJECT, "--all"]),
            command(
                Command::ProjectHide {
                    projects: vec![id(PROJECT)],
                },
                TreeScope::All
            )
        );
        assert_eq!(
            action_of(&["project", "order", PROJECT, "--to", "1", "--all"]),
            command(
                Command::ProjectOrder {
                    project: id(PROJECT),
                    to: NonZeroU32::MIN,
                },
                TreeScope::All
            )
        );
        assert_eq!(
            action_of(&["project", "remove", PROJECT, "--workspace", WORK]),
            command(
                Command::ProjectRemove {
                    projects: vec![id(PROJECT)],
                    preview: false,
                },
                workspace(WORK)
            )
        );
        assert_eq!(
            action_of(&["project", "restore", PROJECT, "--preview", "--all"]),
            command(
                Command::ProjectRestore {
                    projects: vec![id(PROJECT)],
                    preview: true,
                },
                TreeScope::All
            )
        );
        assert_eq!(
            action_of(&["project", "forget", PROJECT, PROJECT, "--all"]),
            command(
                Command::ProjectForget {
                    projects: vec![id(PROJECT), id(PROJECT)],
                    preview: false,
                },
                TreeScope::All
            )
        );
        assert_eq!(
            action_of(&["project", "move", PROJECT, PROJECT, "--to", HOME, "--all"]),
            command(
                Command::ProjectMove {
                    projects: vec![id(PROJECT), id(PROJECT)],
                    workspace: id(HOME),
                    preview: false,
                },
                TreeScope::All
            )
        );
        assert_eq!(
            action_of(&[
                "project",
                "move",
                PROJECT,
                "--to",
                HOME,
                "--preview",
                "--all"
            ]),
            command(
                Command::ProjectMove {
                    projects: vec![id(PROJECT)],
                    workspace: id(HOME),
                    preview: true,
                },
                TreeScope::All
            )
        );
        assert_eq!(
            action_of(&["workspace", "delete", HOME, "--workspace", HOME]),
            command(
                Command::WorkspaceDelete {
                    workspace: id(HOME),
                },
                workspace(HOME)
            )
        );
        assert_eq!(
            action_of(&["workspace", "restore", HOME, "--all"]),
            command(
                Command::WorkspaceRestore {
                    workspace: id(HOME),
                },
                TreeScope::All
            )
        );
        assert_eq!(
            action_of(&["project", "rename", PROJECT, "Приложение", "--all"]),
            command(
                Command::ProjectRename {
                    project: id(PROJECT),
                    title: "Приложение".into(),
                },
                TreeScope::All
            )
        );
        assert_eq!(
            action_of(&["events", "--since", "12", "--all"]),
            Action::EventsSince(Revision(12))
        );
        assert_eq!(action_of(&["events", "--follow", "--all"]), Action::Follow);
        assert_eq!(action_of(&["ui", "window"]), Action::Ui(UiRequest::Window));
        assert_eq!(
            action_of(&["ui", "inspect"]),
            Action::Ui(UiRequest::Inspect)
        );
        assert_eq!(action_of(&["ui", "stats"]), Action::Ui(UiRequest::Stats));
        for choice in AppearanceChoice::ALL {
            assert_eq!(
                action_of(&["ui", "appearance", choice.as_str()]),
                Action::Ui(UiRequest::Command(UiCommand::AppearanceSet(choice)))
            );
        }
        assert_eq!(
            action_of(&["window", "close"]),
            Action::Ui(UiRequest::Command(UiCommand::WindowClose))
        );
        assert_eq!(
            action_of(&["app", "quit"]),
            Action::Ui(UiRequest::Command(UiCommand::AppQuit))
        );
    }

    #[test]
    fn config_calls_take_no_scope_and_pass_values_to_the_owner() {
        assert_eq!(
            action_of(&["config", "list"]),
            Action::Settings(SettingsRequest::Query)
        );
        assert_eq!(
            action_of(&["--json", "config", "list", "--follow"]),
            Action::Settings(SettingsRequest::Subscribe)
        );
        assert_eq!(
            action_of(&["config", "get", "appearance.theme"]),
            Action::SettingsGet("appearance.theme".to_owned())
        );
        assert_eq!(
            action_of(&["config", "reload"]),
            Action::Settings(SettingsRequest::Reload)
        );
        let set = |key: &str, value: Value| {
            Action::Settings(SettingsRequest::Set {
                key: key.to_owned(),
                value,
            })
        };
        assert_eq!(
            action_of(&["config", "set", "workspaces.cross_attention", "true"]),
            set("workspaces.cross_attention", Value::Bool(true))
        );
        assert_eq!(
            action_of(&["config", "set", "workspaces.cross_attention", "false"]),
            set("workspaces.cross_attention", Value::Bool(false))
        );
        assert_eq!(
            action_of(&["config", "set", "appearance.theme", "dark"]),
            set("appearance.theme", Value::String("dark".to_owned()))
        );
        // Неизвестный параметр и значение не того вида судит владелец.
        assert_eq!(
            action_of(&["config", "set", "nobody.knows", "sepia"]),
            set("nobody.knows", Value::String("sepia".to_owned()))
        );
        let flagged = run(&["--json", "config", "list", "--timeout", "50"]);
        assert!(flagged.json);
        assert_eq!(flagged.action, Action::Settings(SettingsRequest::Query));
        for (args, reason) in [
            (&["config"][..], "не указано действие"),
            (&["config", "drop"], "неизвестный вызов"),
            (&["config", "list", "extra"], "операндов"),
            (&["config", "list", "--all"], "не применим"),
            (&["config", "get"], "операндов"),
            (&["config", "get", "a.b", "c"], "операндов"),
            (&["config", "get", "a.b", "--follow"], "не применим"),
            (&["config", "set", "appearance.theme"], "операндов"),
            (&["config", "set", "a.b", "c", "d"], "операндов"),
            (
                &["config", "set", "a.b", "c", "--workspace", WORK],
                "не применим",
            ),
            (&["config", "reload", "now"], "операндов"),
            (&["config", "reload", "--follow"], "не применим"),
        ] {
            let message = refused(args);
            assert!(message.contains(reason), "{args:?}: {message}");
        }
    }

    #[test]
    fn keymap_calls_take_no_scope_and_only_follow() {
        assert_eq!(
            action_of(&["keymap", "list"]),
            Action::Keymap(KeymapRequest::Query)
        );
        assert_eq!(
            action_of(&["keymap", "list", "--follow"]),
            Action::Keymap(KeymapRequest::Subscribe)
        );
        assert_eq!(
            action_of(&["keymap", "reload"]),
            Action::Keymap(KeymapRequest::Reload)
        );
        let flagged = run(&["--json", "keymap", "list", "--timeout", "50"]);
        assert!(flagged.json);
        assert_eq!(flagged.action, Action::Keymap(KeymapRequest::Query));
        for (args, reason) in [
            (&["keymap"][..], "не указано действие"),
            (&["keymap", "get"], "неизвестный вызов"),
            (&["keymap", "list", "extra"], "операндов"),
            (&["keymap", "list", "--all"], "не применим"),
            (&["keymap", "list", "--workspace", WORK], "не применим"),
            (&["keymap", "reload", "--follow"], "не применим"),
            (&["keymap", "reload", "now"], "операндов"),
        ] {
            let message = refused(args);
            assert!(message.contains(reason), "{args:?}: {message}");
        }
    }

    #[test]
    fn keymap_bind_and_unbind_carry_target_sequence_and_replace() {
        let bind = |args: Option<Value>, sequence: &str, replace| {
            Action::Keymap(KeymapRequest::Edit(KeymapEdit::Bind(KeymapBind {
                action: "layout.split".to_owned(),
                args,
                sequence: sequence.to_owned(),
                replace,
            })))
        };
        assert_eq!(
            action_of(&["keymap", "bind", "layout.split", "Cmd-p"]),
            bind(None, "Cmd-p", KeymapReplace::No)
        );
        assert_eq!(
            action_of(&[
                "keymap",
                "bind",
                "layout.split",
                "<leader>z v",
                "--args",
                r#"{"axis":"row"}"#,
                "--replace",
            ]),
            bind(
                Some(serde_json::json!({"axis": "row"})),
                "<leader>z v",
                KeymapReplace::Current
            )
        );
        assert_eq!(
            action_of(&[
                "keymap",
                "bind",
                "layout.split",
                "Cmd-p",
                "--replace",
                "--base",
                "00ff",
            ]),
            bind(None, "Cmd-p", KeymapReplace::Base("00ff".to_owned()))
        );
        assert_eq!(
            action_of(&["keymap", "unbind", "palette.open"]),
            Action::Keymap(KeymapRequest::Edit(KeymapEdit::Unbind(KeymapUnbind {
                action: "palette.open".to_owned(),
                args: None,
            })))
        );
        for (args, reason) in [
            (&["keymap", "bind", "palette.open"][..], "операндов"),
            (&["keymap", "bind", "a", "Cmd-p", "x"], "операндов"),
            (
                &["keymap", "bind", "a", "Cmd-p", "--base", "00ff"],
                "--base только вместе с --replace",
            ),
            (
                &["keymap", "bind", "a", "Cmd-p", "--args", "[1]"],
                "объект JSON",
            ),
            (&["keymap", "bind", "a", "Cmd-p", "--all"], "не применим"),
            (&["keymap", "unbind"], "операндов"),
            (&["keymap", "unbind", "a", "--replace"], "не применим"),
            (&["keymap", "list", "--replace"], "не применим"),
        ] {
            let message = refused(args);
            assert!(message.contains(reason), "{args:?}: {message}");
        }
    }

    #[test]
    fn ui_calls_take_no_scope_and_check_operands() {
        for args in [
            &["ui", "window", "--all"][..],
            &["ui", "stats", "--workspace", WORK],
            &["window", "close", "--all"],
            &["app", "quit", "--target", WORK],
            &["ui", "appearance", "dark", "--all"],
        ] {
            let message = refused(args);
            assert!(message.contains("не применим"), "{args:?}: {message}");
        }
        let cases: [(&[&str], &str); 6] = [
            (&["ui"], "не указано действие"),
            (&["ui", "window", "extra"], "операндов"),
            (&["ui", "appearance"], "операндов"),
            (
                &["ui", "appearance", "sepia"],
                "light, dark, system или cycle",
            ),
            (
                &["ui", "appearance", "Dark"],
                "light, dark, system или cycle",
            ),
            (&["app", "restart"], "неизвестный вызов"),
        ];
        for (args, expected) in cases {
            let message = refused(args);
            assert!(message.contains(expected), "{args:?}: {message}");
        }
        let flagged = run(&["--json", "ui", "window", "--timeout", "50"]);
        assert!(flagged.json);
        assert_eq!(flagged.action, Action::Ui(UiRequest::Window));
    }

    #[test]
    fn ui_receipts_takes_only_the_after_cursor() {
        assert_eq!(
            action_of(&["ui", "receipts"]),
            Action::Ui(UiRequest::Receipts { after: None })
        );
        for (args, after) in [
            (&["ui", "receipts", "--after", "0"][..], 0),
            (&["ui", "receipts", "--after=16"], 16),
            (
                &["--after", "18446744073709551615", "ui", "receipts"],
                u64::MAX,
            ),
        ] {
            assert_eq!(
                action_of(args),
                Action::Ui(UiRequest::Receipts { after: Some(after) }),
                "{args:?}"
            );
        }
        let flagged = run(&[
            "--json",
            "ui",
            "receipts",
            "--after",
            "3",
            "--timeout",
            "50",
        ]);
        assert!(flagged.json);
        assert_eq!(
            flagged.action,
            Action::Ui(UiRequest::Receipts { after: Some(3) })
        );
        let cases: [(&[&str], &str); 11] = [
            (&["ui", "receipts", "--all"], "не применим"),
            (&["ui", "receipts", "--workspace", WORK], "не применим"),
            (&["ui", "receipts", "--workbench", WORK], "не применим"),
            (&["ui", "receipts", "--after", "x"], "номер квитанции"),
            (&["ui", "receipts", "--after", "-1"], "номер квитанции"),
            (&["ui", "receipts", "--after", "1.5"], "номер квитанции"),
            (&["ui", "receipts", "--after", ""], "номер квитанции"),
            (
                &["ui", "receipts", "--after", "18446744073709551616"],
                "номер квитанции",
            ),
            (&["ui", "receipts", "--after"], "нужно значение"),
            (
                &["ui", "receipts", "--after", "1", "--after", "2"],
                "дважды",
            ),
            (&["ui", "receipts", "3"], "операндов"),
        ];
        for (args, expected) in cases {
            let message = refused(args);
            assert!(message.contains(expected), "{args:?}: {message}");
        }
        // Курсор квитанций есть только у `ui receipts`.
        for args in [
            &["ui", "stats", "--after", "1"][..],
            &["plugin", "list", "--after", "1"],
            &["events", "--since", "1", "--after", "1", "--all"],
        ] {
            let message = refused(args);
            assert!(message.contains("не применим"), "{args:?}: {message}");
        }
    }

    #[test]
    fn ui_window_size_takes_two_whole_sides() {
        assert_eq!(
            action_of(&["ui", "window", "size", "1600", "720"]),
            Action::Ui(UiRequest::WindowSize {
                width: 1600,
                height: 720,
            })
        );
        for (args, expected) in [
            (&["ui", "window", "size"][..], "ширина и высота"),
            (&["ui", "window", "size", "1600"], "ширина и высота"),
            (
                &["ui", "window", "size", "1600", "720", "0"],
                "ширина и высота",
            ),
            (&["ui", "window", "size", "0", "720"], "ширина"),
            (&["ui", "window", "size", "1600", "x"], "высота"),
            (&["ui", "window", "size", "1600.5", "720"], "ширина"),
            (
                &["ui", "window", "size", "1600", "720", "--all"],
                "не применим",
            ),
        ] {
            let message = refused(args);
            assert!(message.contains(expected), "{args:?}: {message}");
        }
    }

    #[test]
    fn ui_cell_takes_named_axes_and_needs_one() {
        assert_eq!(
            action_of(&["ui", "cell", "--contrast", "high", "--motion", "reduce"]),
            Action::Ui(UiRequest::Cell {
                contrast: Some(CellContrast::Increased),
                motion: Some(CellMotion::Reduced),
            })
        );
        assert_eq!(
            action_of(&["ui", "cell", "--contrast=system"]),
            Action::Ui(UiRequest::Cell {
                contrast: Some(CellContrast::System),
                motion: None,
            })
        );
        assert_eq!(
            action_of(&["ui", "cell", "--motion", "full"]),
            Action::Ui(UiRequest::Cell {
                contrast: None,
                motion: Some(CellMotion::Normal),
            })
        );
        assert_eq!(
            action_of(&["ui", "cell", "--contrast", "normal", "--motion", "system"]),
            Action::Ui(UiRequest::Cell {
                contrast: Some(CellContrast::Normal),
                motion: Some(CellMotion::System),
            })
        );
        for (args, expected) in [
            (&["ui", "cell"][..], "нужен --contrast или --motion"),
            (&["ui", "cell", "--contrast", "increased"], "--contrast"),
            (&["ui", "cell", "--motion", "reduced"], "--motion"),
            (&["ui", "cell", "--contrast"], "нужно значение"),
            (&["ui", "cell", "high"], "операндов"),
            (
                &["ui", "cell", "--contrast", "high", "--all"],
                "не применим",
            ),
            (&["ui", "window", "--contrast", "high"], "не применим"),
        ] {
            let message = refused(args);
            assert!(message.contains(expected), "{args:?}: {message}");
        }
    }

    #[test]
    fn gallery_calls_map_to_gallery_commands() {
        let gallery = |command| Action::Ui(UiRequest::Gallery(command));
        assert_eq!(
            action_of(&["gallery", "cell", "light", "auto"]),
            gallery(GalleryCommand::Cell {
                appearance: Some(Lightness::Light),
                contrast: None,
            })
        );
        assert_eq!(
            action_of(&["gallery", "cell", "auto", "increased"]),
            gallery(GalleryCommand::Cell {
                appearance: None,
                contrast: Some(Contrast::Increased),
            })
        );
        assert_eq!(
            action_of(&["gallery", "cell", "dark", "normal"]),
            gallery(GalleryCommand::Cell {
                appearance: Some(Lightness::Dark),
                contrast: Some(Contrast::Normal),
            })
        );
        assert_eq!(
            action_of(&["gallery", "motion", "reduced"]),
            gallery(GalleryCommand::Motion(Motion::Reduced))
        );
        for focus in GalleryFocus::ALL {
            assert_eq!(
                action_of(&["gallery", "focus", focus.as_str()]),
                gallery(GalleryCommand::Focus(focus))
            );
        }
        assert_eq!(
            action_of(&["gallery", "menu", "open"]),
            gallery(GalleryCommand::MenuOpen)
        );
        assert_eq!(
            action_of(&["gallery", "rebuild"]),
            gallery(GalleryCommand::Rebuild)
        );
        assert_eq!(
            action_of(&["gallery", "window", "recreate"]),
            gallery(GalleryCommand::WindowRecreate)
        );
        assert_eq!(
            action_of(&["gallery", "place", "1"]),
            gallery(GalleryCommand::Place { screen: 1 })
        );
        assert_eq!(
            action_of(&["gallery", "reset"]),
            gallery(GalleryCommand::Reset)
        );
        assert_eq!(
            action_of(&["gallery", "calibration"]),
            gallery(GalleryCommand::Calibration)
        );
        assert_eq!(
            action_of(&["gallery", "sheet"]),
            gallery(GalleryCommand::Sheet)
        );
        assert_eq!(
            action_of(&["gallery", "popover"]),
            gallery(GalleryCommand::Popover)
        );
        assert_eq!(
            action_of(&["gallery", "input", "journal"]),
            Action::Ui(UiRequest::InputJournal)
        );
        assert_eq!(
            action_of(&["gallery", "input", "reset"]),
            gallery(GalleryCommand::InputReset)
        );
        for strip in GalleryStrip::ALL {
            assert_eq!(
                action_of(&["gallery", "tabs", "select", strip.as_str(), "7"]),
                gallery(GalleryCommand::TabsSelect { strip, tab: 7 })
            );
        }
        assert_eq!(
            action_of(&["gallery", "list", "replace", "3"]),
            gallery(GalleryCommand::ListReplace { seed: 3 })
        );
        assert_eq!(
            action_of(&["gallery", "list", "scroll", "9999"]),
            gallery(GalleryCommand::ListScroll { row: 9_999 })
        );
        assert_eq!(
            action_of(&["gallery", "list", "ticks", "on"]),
            gallery(GalleryCommand::ListTicks { enabled: true })
        );
        assert_eq!(
            action_of(&["gallery", "list", "ticks", "off"]),
            gallery(GalleryCommand::ListTicks { enabled: false })
        );
        for op in TreeMutation::ALL {
            assert_eq!(
                action_of(&["gallery", "tree", "mutate", op.as_str()]),
                gallery(GalleryCommand::TreeMutate { op })
            );
        }
    }

    #[test]
    fn gallery_calls_check_operands() {
        let cases: [(&[&str], &str); 22] = [
            (&["gallery"], "не указано действие"),
            (&["gallery", "cell", "light"], "операндов"),
            (
                &["gallery", "cell", "sepia", "auto"],
                "light, dark или auto",
            ),
            (
                &["gallery", "cell", "auto", "high"],
                "normal, increased или auto",
            ),
            (&["gallery", "motion", "slow"], "normal или reduced"),
            (
                &["gallery", "focus", "grid"],
                "field, window, tabs, list или tree",
            ),
            (&["gallery", "tree", "grow", "insert"], "неизвестный вызов"),
            (
                &["gallery", "tree", "mutate", "shuffle"],
                "insert, reorder или collapse_parent_of_selected",
            ),
            (&["gallery", "list", "sort", "1"], "неизвестный вызов"),
            (&["gallery", "list", "replace", "1e3"], "зерно"),
            (&["gallery", "list", "scroll", "конец"], "номер строки"),
            (&["gallery", "list", "ticks", "yes"], "on или off"),
            (
                &["gallery", "tabs", "close", "side", "1"],
                "неизвестный вызов",
            ),
            (
                &["gallery", "tabs", "select", "left", "1"],
                "side, center, half или wide",
            ),
            (
                &["gallery", "tabs", "select", "side", "первая"],
                "номер вкладки",
            ),
            (&["gallery", "menu", "close"], "неизвестный вызов"),
            (&["gallery", "window", "close"], "неизвестный вызов"),
            (&["gallery", "place", "первый"], "номер экрана"),
            (&["gallery", "reset", "now"], "операндов"),
            (&["gallery", "calibration", "text"], "операндов"),
            (&["gallery", "sheet", "open"], "операндов"),
            (&["gallery", "popover", "open"], "операндов"),
        ];
        for (args, expected) in cases {
            let message = refused(args);
            assert!(message.contains(expected), "{args:?}: {message}");
        }
        let message = refused(&["gallery", "reset", "--all"]);
        assert!(message.contains("не применим"), "{message}");
        let message = refused(&["gallery", "calibration", "--all"]);
        assert!(message.contains("не применим"), "{message}");
    }

    #[test]
    fn common_flags_anywhere_with_defaults() {
        let plain = run(&["status"]);
        assert!(!plain.json);
        assert_eq!(plain.timeout, CLI_TIMEOUT);
        assert_eq!(plain.socket, None);

        let flagged = run(&[
            "--json",
            "tree",
            "--timeout",
            "50",
            "--all",
            "--socket=/s.sock",
        ]);
        assert!(flagged.json);
        assert_eq!(flagged.timeout, Duration::from_millis(50));
        assert_eq!(flagged.socket, Some(PathBuf::from("/s.sock")));
        assert_eq!(flagged.action, Action::Tree(TreeScope::All));
    }

    #[test]
    fn help_wins_over_everything() {
        assert_eq!(parse_args(&["--help"]), Ok(Parsed::Help));
        assert_eq!(parse_args(&["tree", "-h"]), Ok(Parsed::Help));
    }

    #[test]
    fn scope_is_required_where_table_has_it() {
        for args in [
            &["tree"][..],
            &["workspace", "new", "Альфа"],
            &["workspace", "rename", "--target", HOME, "Бета"],
            &["workspace", "focus", "--target", HOME],
            &["project", "add", "/src", "--target", WORK],
            &["workbench", "new", "--target", PROJECT, "Основная"],
            &["workbench", "rename", "--target", BENCH, "Вторая"],
            &["workbench", "open", "--target", BENCH],
            &["project", "show", PROJECT],
            &["project", "hide", PROJECT],
            &["project", "order", PROJECT, "--to", "1"],
            &["project", "rename", PROJECT, "Приложение"],
            &["workspace", "order", HOME, "--to", "1"],
            &["events", "--since", "1"],
            &["events", "--follow"],
        ] {
            let message = refused(args);
            assert!(message.contains("область"), "{args:?}: {message}");
        }
        let message = refused(&["tree", "--workspace", WORK, "--all"]);
        assert!(message.contains("взаимоисключающие"), "{message}");
    }

    #[test]
    fn status_and_version_take_no_scope() {
        for args in [
            &["status", "--all"][..],
            &["status", "--workspace", WORK],
            &["version", "--all"],
            &["version", "--workspace", WORK],
        ] {
            let message = refused(args);
            assert!(message.contains("не применим"), "{args:?}: {message}");
        }
    }

    #[test]
    fn all_only_calls_refuse_workspace_scope() {
        for args in [
            &["workspace", "new", "Альфа", "--workspace", WORK][..],
            &["workspace", "order", HOME, "--to", "1", "--workspace", WORK],
            &["workspace", "restore", HOME, "--workspace", WORK],
            &[
                "project",
                "move",
                PROJECT,
                "--to",
                HOME,
                "--workspace",
                WORK,
            ],
            &["events", "--since", "1", "--workspace", WORK],
            &["events", "--follow", "--workspace", WORK],
        ] {
            let message = refused(args);
            assert!(message.contains("--workspace"), "{args:?}: {message}");
        }
    }

    #[test]
    fn project_calls_check_operands_and_place() {
        for (args, part) in [
            (&["project", "show", "--all"][..], "хотя бы один проект"),
            (
                &["project", "hide", "x", "--all"],
                "неверный идентификатор проекта",
            ),
            (&["project", "order", PROJECT, "--all"], "--to"),
            (&["project", "move", PROJECT, "--all"], "--to <воркспейс>"),
            (
                &["project", "move", PROJECT, "--to", "x", "--all"],
                "неверный идентификатор",
            ),
            (
                &["project", "move", "--to", HOME, "--all"],
                "хотя бы один проект",
            ),
            (&["project", "move", PROJECT, "--to", HOME], "--all"),
            (
                &["project", "order", PROJECT, "--to", "0", "--all"],
                "с единицы",
            ),
            (
                &["project", "order", PROJECT, "--to", "-1", "--all"],
                "--to",
            ),
            (&["project", "rename", PROJECT, "--all"], "операндов"),
            (
                &["workspace", "order", "x", "--to", "1", "--all"],
                "воркспейса",
            ),
            (
                &["project", "show", PROJECT, "--to", "1", "--all"],
                "не применим",
            ),
            (&["project", "remove", "--all"], "хотя бы один проект"),
            (
                &["project", "hide", PROJECT, "--preview", "--all"],
                "не применим",
            ),
            (&["workspace", "delete", "--all"], "операндов"),
            (&["workspace", "restore", "x", "--all"], "воркспейса"),
        ] {
            let message = refused(args);
            assert!(message.contains(part), "{args:?}: {message}");
        }
    }

    #[test]
    fn since_and_follow_are_exclusive() {
        let message = refused(&["events", "--since", "3", "--follow", "--all"]);
        assert!(message.contains("взаимоисключающие"), "{message}");
        let message = refused(&["events", "--all"]);
        assert!(message.contains("--since"), "{message}");
        let message = refused(&["events", "--since", "x", "--all"]);
        assert!(message.contains("--since"), "{message}");
    }

    #[test]
    fn workspace_target_defaults_to_scope_workspace() {
        assert_eq!(
            action_of(&["workspace", "rename", "Бета", "--workspace", WORK]),
            command(
                Command::WorkspaceRename {
                    workspace: id(WORK),
                    title: "Бета".into()
                },
                workspace(WORK)
            )
        );
        assert_eq!(
            action_of(&["workspace", "focus", "--workspace", WORK]),
            command(
                Command::WindowFocusWorkspace {
                    workspace: id(WORK)
                },
                workspace(WORK)
            )
        );
        assert_eq!(
            action_of(&["project", "add", "/src", "--workspace", WORK]),
            command(
                Command::ProjectAdd {
                    workspace: id(WORK),
                    roots: vec![PathBuf::from("/src")],
                    title: None,
                },
                workspace(WORK)
            )
        );
        assert_eq!(
            action_of(&[
                "workspace",
                "rename",
                "--target",
                HOME,
                "Бета",
                "--workspace",
                WORK
            ]),
            command(
                Command::WorkspaceRename {
                    workspace: id(HOME),
                    title: "Бета".into()
                },
                workspace(WORK)
            ),
            "явная цель отправляется как есть: область проверяет сервер"
        );
        for args in [
            &["workspace", "rename", "Бета", "--all"][..],
            &["workspace", "focus", "--all"],
            &["project", "add", "/src", "--all"],
        ] {
            let message = refused(args);
            assert!(message.contains("--target"), "{args:?}: {message}");
        }
    }

    #[test]
    fn workbench_target_is_required_even_with_workspace() {
        for args in [
            &["workbench", "new", "Основная", "--workspace", WORK][..],
            &["workbench", "rename", "Вторая", "--workspace", WORK],
            &["workbench", "open", "--workspace", WORK],
        ] {
            let message = refused(args);
            assert!(message.contains("--target"), "{args:?}: {message}");
        }
    }

    #[test]
    fn relative_project_path_becomes_absolute() {
        let add = |path: &str| match action_of(&["project", "add", path, "--target", WORK, "--all"])
        {
            Action::Command {
                command: Command::ProjectAdd { mut roots, .. },
                ..
            } if roots.len() == 1 => roots.remove(0),
            other => panic!("ожидался project.add, получено {other:?}"),
        };
        assert_eq!(add("src/app"), PathBuf::from("/cwd/src/app"));
        assert_eq!(
            add("../app"),
            PathBuf::from("/cwd/../app"),
            "без канонизации"
        );
        assert_eq!(add("/abs"), PathBuf::from("/abs"));
        let message = refused(&["project", "add", "", "--target", WORK, "--all"]);
        assert!(message.contains("абсолютным"), "{message}");
    }

    #[test]
    fn project_add_scan_and_open_parse_their_operands() {
        assert_eq!(
            action_of(&["project", "add", "a", "/b", "--workspace", WORK]),
            command(
                Command::ProjectAdd {
                    workspace: id(WORK),
                    roots: vec![PathBuf::from("/cwd/a"), PathBuf::from("/b")],
                    title: None,
                },
                workspace(WORK)
            )
        );
        assert_eq!(
            action_of(&["project", "scan", "code", "--workspace", WORK]),
            command(
                Command::ProjectScan {
                    workspace: id(WORK),
                    path: PathBuf::from("/cwd/code"),
                },
                workspace(WORK)
            )
        );
        assert_eq!(
            action_of(&["project", "open", PROJECT, "--all"]),
            command(
                Command::ProjectOpen {
                    project: id(PROJECT)
                },
                TreeScope::All
            )
        );
        for args in [
            &["project", "add", "--workspace", WORK][..],
            &["project", "scan", "--workspace", WORK],
            &["project", "scan", "a", "b", "--workspace", WORK],
            &["project", "open", "--all"],
            &["project", "open", PROJECT],
        ] {
            refused(args);
        }
    }

    #[test]
    fn folder_open_targets_scope_workspace_or_active_one_and_ui_drop_takes_path() {
        assert_eq!(
            action_of(&["folder", "open", "code", "--workspace", WORK]),
            command(
                Command::FolderOpen {
                    path: PathBuf::from("/cwd/code"),
                    workspace: Some(id(WORK)),
                },
                workspace(WORK)
            )
        );
        assert_eq!(
            action_of(&["folder", "open", "/src/a", "--all"]),
            command(
                Command::FolderOpen {
                    path: PathBuf::from("/src/a"),
                    workspace: None,
                },
                TreeScope::All
            )
        );
        assert_eq!(
            action_of(&["ui", "drop", "--path", "repo"]),
            Action::Ui(UiRequest::Drop {
                path: PathBuf::from("/cwd/repo"),
            })
        );
        for (args, part) in [
            (&["folder", "open", "/src/a"][..], "--workspace"),
            (&["folder", "open", "--all"], "операндов"),
            (&["folder", "open", "/a", "/b", "--all"], ""),
            (
                &["folder", "open", "/a", "--all", "--target", WORK],
                "не применим",
            ),
            (&["ui", "drop"], "--path"),
            (&["ui", "drop", "/a"], ""),
            (&["ui", "drop", "--path", "/a", "--all"], "не применим"),
        ] {
            let message = refused(args);
            assert!(message.contains(part), "{args:?}: {message}");
        }
    }

    #[test]
    fn operands_after_double_dash_are_not_flags() {
        assert_eq!(
            action_of(&["workspace", "new", "--all", "--", "--всё"]),
            command(
                Command::WorkspaceCreate {
                    title: "--всё".into()
                },
                TreeScope::All
            )
        );
        assert_eq!(
            action_of(&["workspace", "new", "-", "--all"]),
            command(
                Command::WorkspaceCreate { title: "-".into() },
                TreeScope::All
            )
        );
    }

    #[test]
    fn malformed_invocations_are_usage_errors() {
        let cases: [(&[&str], &str); 16] = [
            (&[], "не указан вызов"),
            (&["launch"], "неизвестный вызов"),
            (&["workspace"], "не указано действие"),
            (&["workspace", "archive", "--all"], "неизвестный вызов"),
            (&["status", "--verbose"], "неизвестный флаг"),
            (&["status", "-v"], "неизвестный флаг"),
            (&["status", "--json", "--json"], "дважды"),
            (&["status", "--json=yes"], "не принимает значения"),
            (&["tree", "--workspace"], "нужно значение"),
            (&["tree", "--workspace", "nope"], "неверный идентификатор"),
            (&["status", "extra"], "операндов"),
            (&["workspace", "new", "--all"], "операндов"),
            (&["workspace", "new", "А", "Б", "--all"], "операндов"),
            (&["status", "--timeout", "0"], "--timeout"),
            (&["status", "--timeout", "soon"], "--timeout"),
            (&["status", "--socket", ""], "--socket"),
        ];
        for (args, expected) in cases {
            let message = refused(args);
            assert!(message.contains(expected), "{args:?}: {message}");
        }
        let message = refused(&["tree", "--title", "x", "--all"]);
        assert!(message.contains("не применим"), "{message}");
    }

    #[test]
    fn non_utf8_argument_is_usage_error() {
        use std::os::unix::ffi::OsStringExt;

        let args = vec![
            OsString::from("workspace"),
            OsString::from("new"),
            OsString::from_vec(vec![0xff, 0xfe]),
            OsString::from("--all"),
        ];
        let Err(Usage(message)) = parse(args, &fake_absolute) else {
            panic!("ожидалась ошибка использования");
        };
        assert!(message.contains("UTF-8"), "{message}");
    }

    const PANEL: &str = "00000000-0000-0000-0000-000000000005";
    const ANCHOR: &str = "00000000-0000-0000-0000-000000000006";

    #[test]
    fn layout_and_panel_call_forms() {
        let all = |args: &[&str]| {
            let mut args = args.to_vec();
            args.push("--all");
            action_of(&args)
        };
        let cmd = |command: Command| Action::Command {
            command,
            scope: TreeScope::All,
        };
        let bench = Some(id::<WorkbenchId>(BENCH));
        assert_eq!(
            action_of(&["layout", "get", "--workspace", WORK]),
            Action::Layout {
                scope: workspace(WORK),
                workbench: None
            }
        );
        assert_eq!(
            all(&["layout", "get", "--workbench", BENCH]),
            Action::Layout {
                scope: TreeScope::All,
                workbench: bench
            }
        );
        assert_eq!(
            all(&["layout", "split", PANEL]),
            cmd(Command::LayoutSplit {
                panel: id(PANEL),
                open: None,
                axis: None
            })
        );
        assert_eq!(
            all(&["layout", "split", PANEL, "--open", "Bad Id"]),
            cmd(Command::LayoutSplit {
                panel: id(PANEL),
                open: Some("Bad Id".into()),
                axis: None
            }),
            "plugin id проверяет ядро"
        );
        assert_eq!(
            all(&["layout", "resize", "--zone", "right", "400"]),
            cmd(Command::LayoutResize {
                workbench: None,
                zone: Zone::Right,
                part_of: None,
                size: 400
            })
        );
        assert_eq!(
            all(&[
                "layout",
                "resize",
                "--zone",
                "center",
                "--part-of",
                PANEL,
                "--workbench",
                BENCH,
                "250"
            ]),
            cmd(Command::LayoutResize {
                workbench: bench,
                zone: Zone::Center,
                part_of: Some(id(PANEL)),
                size: 250
            })
        );
        assert_eq!(
            all(&["layout", "equal", "--zone", "bottom"]),
            cmd(Command::LayoutEqual {
                workbench: None,
                zone: Zone::Bottom
            })
        );
        assert_eq!(
            all(&["layout", "zoom", PANEL]),
            cmd(Command::LayoutZoom {
                panel: Some(id(PANEL)),
                workbench: None,
                off: None
            })
        );
        assert_eq!(
            all(&["layout", "zoom", "--off", "--workbench", BENCH]),
            cmd(Command::LayoutZoom {
                panel: None,
                workbench: bench,
                off: Some(true)
            })
        );
        assert_eq!(
            all(&["layout", "only"]),
            cmd(Command::LayoutOnly { workbench: None })
        );
        for (verb, visible) in [("show", true), ("hide", false)] {
            for (name, target) in [
                ("navigator", Hideable::Navigator),
                ("plate", Hideable::Plate),
                ("right", Hideable::Right),
                ("bottom", Hideable::Bottom),
            ] {
                assert_eq!(
                    all(&["layout", verb, name]),
                    cmd(Command::LayoutVisibility {
                        workbench: None,
                        target,
                        visible
                    })
                );
            }
        }
        assert_eq!(
            all(&["panel", "focus", PANEL]),
            cmd(Command::PanelFocus {
                panel: Some(id(PANEL)),
                workbench: None,
                direction: None
            })
        );
        for (key, direction) in [
            ("h", Direction::Left),
            ("j", Direction::Down),
            ("k", Direction::Up),
            ("l", Direction::Right),
        ] {
            assert_eq!(
                all(&["panel", "focus", "--dir", key, "--workbench", BENCH]),
                cmd(Command::PanelFocus {
                    panel: None,
                    workbench: bench,
                    direction: Some(direction)
                })
            );
        }
        assert_eq!(
            all(&["panel", "select", PANEL]),
            cmd(Command::PanelSelect { panel: id(PANEL) })
        );
        assert_eq!(
            all(&["panel", "close", PANEL]),
            cmd(Command::PanelClose { panel: id(PANEL) })
        );
        for (name, zone) in [
            ("left", Zone::Left),
            ("right", Zone::Right),
            ("center", Zone::Center),
            ("bottom", Zone::Bottom),
        ] {
            assert_eq!(
                all(&["panel", "move", PANEL, "--zone", name]),
                cmd(Command::PanelMove {
                    panel: id(PANEL),
                    zone
                })
            );
        }
        assert_eq!(
            all(&["panel", "move-part", PANEL, "--to", ANCHOR]),
            cmd(Command::PanelMovePart {
                panel: id(PANEL),
                anchor: id(ANCHOR),
                edge: None
            })
        );
        assert_eq!(
            all(&[
                "panel",
                "move-part",
                PANEL,
                "--to",
                ANCHOR,
                "--edge",
                "before"
            ]),
            cmd(Command::PanelMovePart {
                panel: id(PANEL),
                anchor: id(ANCHOR),
                edge: Some(Edge::Before)
            })
        );
        assert_eq!(
            action_of(&[
                "panel",
                "move-part",
                PANEL,
                "--to",
                ANCHOR,
                "--edge=after",
                "--workspace",
                WORK
            ]),
            command(
                Command::PanelMovePart {
                    panel: id(PANEL),
                    anchor: id(ANCHOR),
                    edge: Some(Edge::After)
                },
                workspace(WORK)
            )
        );
    }

    #[test]
    fn plugin_panel_call_forms() {
        let all = |args: &[&str]| {
            let mut args = args.to_vec();
            args.push("--all");
            action_of(&args)
        };
        let cmd = |command: Command| Action::Command {
            command,
            scope: TreeScope::All,
        };
        assert_eq!(
            all(&["panel", "open", "demo-list"]),
            cmd(Command::PanelOpen {
                plugin: "demo-list".into(),
                workbench: None,
                zone: None,
                args: None
            })
        );
        assert_eq!(
            all(&["panel", "open", "Bad Id"]),
            cmd(Command::PanelOpen {
                plugin: "Bad Id".into(),
                workbench: None,
                zone: None,
                args: None
            }),
            "plugin id проверяет ядро"
        );
        for (name, zone) in [
            ("left", Zone::Left),
            ("right", Zone::Right),
            ("center", Zone::Center),
            ("bottom", Zone::Bottom),
        ] {
            assert_eq!(
                all(&[
                    "panel",
                    "open",
                    "demo-list",
                    "--workbench",
                    BENCH,
                    "--zone",
                    name,
                    "--args",
                    r#"{"key":"c"}"#
                ]),
                cmd(Command::PanelOpen {
                    plugin: "demo-list".into(),
                    workbench: Some(id(BENCH)),
                    zone: Some(zone),
                    args: Some(serde_json::json!({"key": "c"}))
                })
            );
        }
        assert_eq!(
            action_of(&[
                "panel",
                "open",
                "demo-native",
                "--args={}",
                "--workspace",
                WORK
            ]),
            command(
                Command::PanelOpen {
                    plugin: "demo-native".into(),
                    workbench: None,
                    zone: None,
                    args: Some(serde_json::json!({}))
                },
                workspace(WORK)
            ),
            "область PerApp проверяет ядро, пустой объект отличается от отсутствия --args"
        );
        assert_eq!(
            all(&["panel", "command", PANEL, "demo-list.back"]),
            cmd(Command::PanelCommand {
                panel: id(PANEL),
                name: "demo-list.back".into(),
                args: None
            })
        );
        assert_eq!(
            action_of(&[
                "panel",
                "command",
                PANEL,
                "demo-native.set",
                "--args",
                r#"{"value":"проверка","nested":{"list":[1,null]}}"#,
                "--workspace",
                WORK
            ]),
            command(
                Command::PanelCommand {
                    panel: id(PANEL),
                    name: "demo-native.set".into(),
                    args: Some(serde_json::json!({
                        "value": "проверка",
                        "nested": {"list": [1, null]}
                    }))
                },
                workspace(WORK)
            )
        );
        assert_eq!(
            all(&["panel", "command", PANEL, "no such action"]),
            cmd(Command::PanelCommand {
                panel: id(PANEL),
                name: "no such action".into(),
                args: None
            }),
            "имя действия проверяет ядро"
        );
        assert_eq!(
            all(&["panel", "get", PANEL]),
            Action::Panel {
                scope: TreeScope::All,
                panel: id(PANEL)
            }
        );
        assert_eq!(
            action_of(&["panel", "get", PANEL, "--workspace", WORK]),
            Action::Panel {
                scope: workspace(WORK),
                panel: id(PANEL)
            }
        );
        assert_eq!(action_of(&["plugin", "list"]), Action::Plugins);
        let flagged = run(&["--json", "plugin", "list", "--timeout", "50"]);
        assert!(flagged.json);
        assert_eq!(flagged.action, Action::Plugins);
    }

    #[test]
    fn args_flag_takes_only_json_object() {
        for value in [
            "[1]",
            "null",
            "7",
            "true",
            r#""key""#,
            "{",
            "",
            "key=c",
            r#"{"key":"c"} {}"#,
        ] {
            for call in [
                &["panel", "open", "demo-list"][..],
                &["panel", "command", PANEL, "demo-list.select"],
            ] {
                let mut args = call.to_vec();
                args.extend(["--args", value, "--all"]);
                let message = refused(&args);
                assert!(
                    message.contains("--args: ожидается объект JSON"),
                    "{args:?}: {message}"
                );
            }
        }
        for args in [
            &["panel", "get", PANEL, "--args", "{}", "--all"][..],
            &["panel", "close", PANEL, "--args", "{}", "--all"],
            &["layout", "split", PANEL, "--args", "{}", "--all"],
            &["plugin", "list", "--args", "{}"],
        ] {
            let message = refused(args);
            assert!(message.contains("не применим"), "{args:?}: {message}");
        }
        let message = refused(&["panel", "open", "demo-list", "--all", "--args"]);
        assert!(message.contains("флагу --args нужно значение"), "{message}");
    }

    #[test]
    fn plugin_panel_misuse_is_usage_error() {
        let cases: &[(&[&str], &str)] = &[
            (&["plugin"], "не указано действие"),
            (&["plugin", "get", "--all"], "неизвестный вызов"),
            (&["plugin", "list", "extra"], "операндов"),
            (&["plugin", "list", "--all"], "не применим"),
            (&["plugin", "list", "--workspace", WORK], "не применим"),
            (&["panel", "open", "demo-list"], "нужна область"),
            (&["panel", "open", "--all"], "операндов"),
            (
                &["panel", "open", "demo-list", "extra", "--all"],
                "операндов",
            ),
            (
                &["panel", "open", "demo-list", "--zone", "top", "--all"],
                "center",
            ),
            (
                &["panel", "open", "demo-list", "--workbench", "nope", "--all"],
                "неверный идентификатор",
            ),
            (
                &["panel", "open", "demo-list", "--to", ANCHOR, "--all"],
                "не применим",
            ),
            (
                &["panel", "open", "demo-list", "--workspace", WORK, "--all"],
                "взаимоисключающие",
            ),
            (
                &["panel", "command", PANEL, "demo-list.back"],
                "нужна область",
            ),
            (&["panel", "command", PANEL, "--all"], "операндов"),
            (
                &[
                    "panel",
                    "command",
                    PANEL,
                    "demo-list.back",
                    "extra",
                    "--all",
                ],
                "операндов",
            ),
            (
                &["panel", "command", "nope", "demo-list.back", "--all"],
                "идентификатор панели",
            ),
            (
                &[
                    "panel",
                    "command",
                    PANEL,
                    "demo-list.back",
                    "--workbench",
                    BENCH,
                    "--all",
                ],
                "не применим",
            ),
            (
                &[
                    "panel",
                    "command",
                    PANEL,
                    "demo-list.back",
                    "--zone",
                    "left",
                    "--all",
                ],
                "не применим",
            ),
            (&["panel", "get", PANEL], "нужна область"),
            (&["panel", "get", "--all"], "операндов"),
            (&["panel", "get", "nope", "--all"], "идентификатор панели"),
            (
                &["panel", "get", PANEL, "--workbench", BENCH, "--all"],
                "не применим",
            ),
        ];
        for (args, expected) in cases {
            let message = refused(args);
            assert!(message.contains(expected), "{args:?}: {message}");
        }
    }

    #[test]
    fn axis_relative_resize_tab_toggle_and_cycle_call_forms() {
        let all = |args: &[&str]| {
            let mut args = args.to_vec();
            args.push("--all");
            action_of(&args)
        };
        let cmd = |command: Command| Action::Command {
            command,
            scope: TreeScope::All,
        };
        let bench: WorkbenchId = id(BENCH);
        for (name, axis) in [("row", SplitAxis::Row), ("stack", SplitAxis::Stack)] {
            assert_eq!(
                all(&["layout", "split", PANEL, "--axis", name]),
                cmd(Command::LayoutSplit {
                    panel: id(PANEL),
                    open: None,
                    axis: Some(axis)
                })
            );
        }
        assert_eq!(
            all(&["layout", "resize", "--by", "40", "--width"]),
            cmd(Command::LayoutResizeBy {
                target: None,
                workbench: None,
                dimension: Dimension::Width,
                delta: 40
            })
        );
        assert_eq!(
            all(&[
                "layout", "resize", "--by", "-40", "--height", "--panel", PANEL
            ]),
            cmd(Command::LayoutResizeBy {
                target: Some(id(PANEL)),
                workbench: None,
                dimension: Dimension::Height,
                delta: -40
            }),
            "отрицательный шаг — значение флага, а не флаг"
        );
        assert_eq!(
            all(&[
                "layout",
                "resize",
                "--by=+8",
                "--width",
                "--workbench",
                BENCH
            ]),
            cmd(Command::LayoutResizeBy {
                target: None,
                workbench: Some(bench),
                dimension: Dimension::Width,
                delta: 8
            })
        );
        assert_eq!(
            all(&["panel", "tab", "prev", "--workbench", BENCH]),
            cmd(Command::TabPrev { workbench: bench })
        );
        assert_eq!(
            all(&["panel", "tab", "next", "--workbench", BENCH]),
            cmd(Command::TabNext { workbench: bench })
        );
        assert_eq!(
            all(&["panel", "tab", "3", "--workbench", BENCH]),
            cmd(Command::TabSelect {
                workbench: bench,
                index: std::num::NonZeroU32::new(3).unwrap()
            })
        );
        for target in ToggleTarget::ALL {
            assert_eq!(
                action_of(&["layout", "toggle", target.as_str()]),
                Action::Ui(UiRequest::Command(UiCommand::LayoutToggle(target)))
            );
        }
        assert_eq!(
            action_of(&["ui", "appearance", "cycle"]),
            Action::Ui(UiRequest::Command(UiCommand::AppearanceCycle))
        );
        for action in ListAction::ALL {
            assert_eq!(
                action_of(&["ui", "list", action.as_str()]),
                Action::Ui(UiRequest::Command(UiCommand::List(action)))
            );
        }
        assert_eq!(
            action_of(&["ui", "mode", "get"]),
            Action::Ui(UiRequest::Mode)
        );
        assert_eq!(
            action_of(&["ui", "history", "get"]),
            Action::Ui(UiRequest::History)
        );
        for step in HistoryStep::ALL {
            assert_eq!(
                action_of(&["ui", "history", step.as_str()]),
                Action::Ui(UiRequest::Command(UiCommand::History(step)))
            );
        }
        for action in ModeAction::ALL {
            assert_eq!(
                action_of(&["ui", "mode", action.as_str()]),
                Action::Ui(UiRequest::Command(UiCommand::Mode(action)))
            );
        }
        for (args, part) in [
            (&["ui", "mode"][..], "ui mode"),
            (
                &["ui", "mode", "insert"],
                "navigation, input, toggle или get",
            ),
            (&["ui", "mode", "get", "--all"], "не применим"),
            (&["ui", "history"][..], "ui history"),
            (&["gallery", "input", "clear"], "journal или reset"),
            (&["ui", "history", "undo"], "back, forward или get"),
            (&["ui", "history", "get", "--all"], "не применим"),
        ] {
            let message = refused(args);
            assert!(message.contains(part), "{args:?}: {message}");
        }
        assert_eq!(
            action_of(&["ui", "filter"]),
            Action::Ui(UiRequest::Command(UiCommand::PanelFilter))
        );
        for text in ["вид", "", "два слова"] {
            assert_eq!(
                action_of(&["ui", "filter", text]),
                Action::Ui(UiRequest::Filter { text: text.into() })
            );
        }
        assert_eq!(
            action_of(&["ui", "filter", "--", "--all"]),
            Action::Ui(UiRequest::Filter {
                text: "--all".into()
            })
        );
        for (args, part) in [
            (&["ui", "filter", "а", "б"][..], "не больше одного текста"),
            (&["ui", "filter", "вид", "--all"], "не применим"),
        ] {
            let message = refused(args);
            assert!(message.contains(part), "{args:?}: {message}");
        }

        let cases: &[(&[&str], &str)] = &[
            (
                &["layout", "split", PANEL, "--axis", "column", "--all"],
                "--axis",
            ),
            (
                &["layout", "resize", "--by", "40", "--all"],
                "--width или --height",
            ),
            (
                &[
                    "layout", "resize", "--by", "40", "--width", "--height", "--all",
                ],
                "взаимоисключающие",
            ),
            (
                &["layout", "resize", "--by", "x", "--width", "--all"],
                "--by",
            ),
            (
                &[
                    "layout", "resize", "--by", "40", "--width", "--zone", "right", "--all",
                ],
                "не применим",
            ),
            (
                &["layout", "resize", "--by", "40", "--width", "400", "--all"],
                "операндов",
            ),
            (
                &[
                    "layout",
                    "resize",
                    "--by",
                    "40",
                    "--width",
                    "--panel",
                    PANEL,
                    "--workbench",
                    BENCH,
                    "--all",
                ],
                "взаимоисключающие",
            ),
            (
                &[
                    "layout", "resize", "--width", "--zone", "right", "400", "--all",
                ],
                "не применим",
            ),
            (&["layout", "toggle", "left"], "side, navigator"),
            (&["layout", "toggle", "side", "--all"], "не применим"),
            (&["layout", "toggle"], "операндов"),
            (&["panel", "tab", "next", "--all"], "--workbench"),
            (
                &["panel", "tab", "0", "--workbench", BENCH, "--all"],
                "номер вкладки",
            ),
            (
                &["panel", "tab", "last", "--workbench", BENCH, "--all"],
                "номер вкладки",
            ),
            (
                &["panel", "tab", "next", "--workbench", BENCH],
                "нужна область",
            ),
            (&["ui", "appearance", "cycle", "--all"], "не применим"),
        ];
        for (args, expected) in cases {
            let message = refused(args);
            assert!(message.contains(expected), "{args:?}: {message}");
        }
    }

    #[test]
    fn layout_and_panel_misuse_is_usage_error() {
        let cases: &[(&[&str], &str)] = &[
            (&["layout"], "не указано действие"),
            (&["layout", "split", PANEL], "нужна область"),
            (&["layout", "split", "--all"], "операндов"),
            (
                &["layout", "split", "nope", "--all"],
                "идентификатор панели",
            ),
            (
                &["layout", "split", PANEL, "--workbench", BENCH, "--all"],
                "не применим",
            ),
            (&["layout", "resize", "400", "--all"], "--zone"),
            (
                &["layout", "resize", "--zone", "top", "400", "--all"],
                "center",
            ),
            (
                &["layout", "resize", "--zone", "left", "--all", "--", "-4"],
                "целое без знака",
            ),
            (&["layout", "equal", "--all"], "--zone"),
            (&["layout", "zoom", "--all"], "панель или --off"),
            (
                &["layout", "zoom", PANEL, "--off", "--all"],
                "взаимоисключающие",
            ),
            (
                &["layout", "zoom", PANEL, "--workbench", BENCH, "--all"],
                "--workbench",
            ),
            (
                &["layout", "zoom", PANEL, ANCHOR, "--all"],
                "не больше одного",
            ),
            (&["layout", "off", "--all"], "неизвестный вызов"),
            (&["layout", "show", "center", "--all"], "navigator"),
            (&["layout", "hide", "--all"], "операндов"),
            (&["panel", "focus", "--all"], "панель или --dir"),
            (
                &["panel", "focus", PANEL, "--dir", "h", "--all"],
                "взаимоисключающие",
            ),
            (
                &["panel", "focus", PANEL, "--workbench", BENCH, "--all"],
                "--workbench",
            ),
            (&["panel", "focus", "--dir", "left", "--all"], "h, j, k, l"),
            (
                &["panel", "select", PANEL, "--workbench", BENCH, "--all"],
                "не применим",
            ),
            (&["panel", "move", PANEL, "--all"], "--zone"),
            (&["panel", "move-part", PANEL, "--all"], "--to"),
            (
                &[
                    "panel",
                    "move-part",
                    PANEL,
                    "--to",
                    ANCHOR,
                    "--edge",
                    "side",
                    "--all",
                ],
                "before",
            ),
            (&["panel", "close", PANEL, "--off", "--all"], "не применим"),
            (
                &["panel", "close", PANEL, "--off=1", "--all"],
                "не принимает значения",
            ),
        ];
        for (args, expected) in cases {
            let message = refused(args);
            assert!(message.contains(expected), "{args:?}: {message}");
        }
    }

    #[test]
    fn overlay_calls_parse_into_their_requests() {
        assert_eq!(
            action_of(&["ui", "overlay"]),
            Action::Ui(UiRequest::Overlay)
        );
        assert_eq!(
            action_of(&["ui", "palette", "open"]),
            Action::Ui(UiRequest::Command(UiCommand::OverlayOpen(
                OverlayKind::Palette
            )))
        );
        assert_eq!(
            action_of(&[
                "ui",
                "palette",
                "open",
                "--query",
                "тема",
                "--category",
                "cmd"
            ]),
            Action::Ui(UiRequest::PaletteOpen {
                query: Some("тема".into()),
                category: Some(PaletteCategory::commands()),
            })
        );
        assert_eq!(
            action_of(&["ui", "palette", "open", "--query", ""]),
            Action::Ui(UiRequest::PaletteOpen {
                query: Some(String::new()),
                category: None,
            })
        );
        assert_eq!(
            action_of(&["ui", "palette", "close"]),
            Action::Ui(UiRequest::OverlayClose(OverlayKind::Palette))
        );
        assert_eq!(
            action_of(&["ui", "hints", "open"]),
            Action::Ui(UiRequest::Command(UiCommand::OverlayOpen(
                OverlayKind::Hints
            )))
        );
        assert_eq!(
            action_of(&["ui", "hints", "close"]),
            Action::Ui(UiRequest::OverlayClose(OverlayKind::Hints))
        );
        assert_eq!(
            action_of(&["ui", "cmdline", "open"]),
            Action::Ui(UiRequest::Command(UiCommand::OverlayOpen(
                OverlayKind::Cmdline
            )))
        );
        assert_eq!(
            action_of(&["ui", "cmdline", "close"]),
            Action::Ui(UiRequest::OverlayClose(OverlayKind::Cmdline))
        );
        assert_eq!(
            action_of(&["ui", "cmdline", "run", "theme dark"]),
            Action::Ui(UiRequest::CmdlineRun {
                text: "theme dark".into()
            })
        );
        assert_eq!(
            action_of(&["ui", "notifications", "list"]),
            Action::Ui(UiRequest::Notifications)
        );
        assert_eq!(
            action_of(&["ui", "notifications", "open"]),
            Action::Ui(UiRequest::Command(UiCommand::NotificationsOpen))
        );
        assert_eq!(
            action_of(&["ui", "notifications", "run", "12"]),
            Action::Ui(UiRequest::NotificationRun { id: 12 })
        );
        assert_eq!(
            action_of(&["ui", "notifications", "hold", "on"]),
            Action::Ui(UiRequest::NotificationsHold { on: true })
        );
        assert_eq!(
            action_of(&["ui", "notifications", "hold", "off"]),
            Action::Ui(UiRequest::NotificationsHold { on: false })
        );
        assert_eq!(
            action_of(&["ui", "projects", "manage"]),
            Action::Ui(UiRequest::Command(UiCommand::ProjectsManage))
        );
        assert_eq!(
            action_of(&["ui", "projects", "manage", "--query", "pay"]),
            Action::Ui(UiRequest::Manage {
                section: CatalogSection::All,
                query: "pay".into(),
            })
        );
        assert_eq!(
            action_of(&["ui", "projects", "manage", "--section", "removed"]),
            Action::Ui(UiRequest::Manage {
                section: CatalogSection::Removed,
                query: String::new(),
            })
        );
        assert_eq!(
            action_of(&["ui", "workspace", "popover"]),
            Action::Ui(UiRequest::Command(UiCommand::WorkspacePopover))
        );
        assert_eq!(
            action_of(&["ui", "picker", "open"]),
            Action::Ui(UiRequest::Command(UiCommand::ProjectPicker))
        );
        assert_eq!(
            action_of(&["ui", "switcher", "open"]),
            Action::Ui(UiRequest::Command(UiCommand::WorkbenchSwitcher))
        );
        assert_eq!(
            action_of(&["ui", "workbench", "new"]),
            Action::Ui(UiRequest::Command(UiCommand::WorkbenchNew))
        );
        assert_eq!(
            action_of(&["ui", "keymap", "record", "palette.open"]),
            Action::Ui(UiRequest::KeymapRecord(KeymapRecord {
                action: "palette.open".into(),
                args: None,
            }))
        );
        assert_eq!(
            action_of(&[
                "ui",
                "keymap",
                "record",
                "layout.split",
                "--args",
                r#"{"axis":"row"}"#
            ]),
            Action::Ui(UiRequest::KeymapRecord(KeymapRecord {
                action: "layout.split".into(),
                args: Some(serde_json::json!({ "axis": "row" })),
            }))
        );
        assert_eq!(
            action_of(&["ui", "projects", "add"]),
            Action::Ui(UiRequest::Command(UiCommand::ProjectAddForm))
        );
        assert_eq!(
            action_of(&["ui", "projects", "add", "--tab", "scan"]),
            Action::Ui(UiRequest::AddForm {
                tab: AddFormTab::Scan
            })
        );
        assert_eq!(
            action_of(&["ui", "projects", "add", "--tab", "folders"]),
            Action::Ui(UiRequest::AddForm {
                tab: AddFormTab::Folders
            })
        );
        assert_eq!(
            action_of(&["ui", "picker", "open", "--query", "api"]),
            Action::Ui(UiRequest::Picker {
                query: "api".into()
            })
        );
        assert_eq!(
            action_of(&["ui", "latency", "reset"]),
            Action::Ui(UiRequest::Latency { ticks: false })
        );
        assert_eq!(
            action_of(&["ui", "latency", "reset", "--ticks"]),
            Action::Ui(UiRequest::Latency { ticks: true })
        );
        assert_eq!(
            action_of(&["ui", "move-lock", "set", PROJECT, PROJECT]),
            Action::Ui(UiRequest::MoveLock {
                projects: vec![id(PROJECT), id(PROJECT)],
                on: true,
            })
        );
        assert_eq!(
            action_of(&["ui", "move-lock", "clear", PROJECT]),
            Action::Ui(UiRequest::MoveLock {
                projects: vec![id(PROJECT)],
                on: false,
            })
        );
        for (args, part) in [
            (&["ui", "latency"][..], "ui latency"),
            (&["ui", "latency", "start"], "ожидается reset"),
            (&["ui", "move-lock"], "set или clear"),
            (&["ui", "move-lock", "open", PROJECT], "set или clear"),
            (&["ui", "move-lock", "set"], "хотя бы один проект"),
            (&["ui", "move-lock", "set", PROJECT, "--all"], "не применим"),
            (&["ui", "latency", "reset", "--query", "x"], "не применим"),
            (&["ui", "overlay", "get"], "ui overlay"),
            (&["ui", "palette"], "ui palette"),
            (&["ui", "palette", "toggle"], "open или close"),
            (
                &["ui", "palette", "open", "--category", "Файлы"],
                "all или id группы",
            ),
            (&["ui", "palette", "close", "--query", "x"], "не применимы"),
            (&["ui", "hints", "open", "--query", "x"], "не применим"),
            (&["ui", "hints", "run"], "open или close"),
            (&["ui", "cmdline"], "open, close или run"),
            (&["ui", "cmdline", "run"], "один текст"),
            (&["ui", "cmdline", "run", "a", "b"], "один текст"),
            (&["ui", "notifications"], "list, open, run <id> или hold"),
            (
                &["ui", "notifications", "close"],
                "list, open, run <id> или hold",
            ),
            (&["ui", "notifications", "hold"], "on или off"),
            (&["ui", "notifications", "hold", "yes"], "on или off"),
            (&["ui", "notifications", "hold", "on", "off"], "on или off"),
            (&["ui", "notifications", "run"], "один id"),
            (&["ui", "notifications", "run", "1", "2"], "один id"),
            (&["ui", "notifications", "run", "toast1"], "число"),
            (&["ui", "notifications", "list", "--all"], "не применим"),
            (
                &["ui", "prefs", "cross-attention", "on"],
                "неизвестный вызов",
            ),
            (&["ui", "projects"], "ожидается manage"),
            (&["ui", "projects", "open"], "ожидается manage"),
            (&["ui", "projects", "manage", "now"], "ожидается manage"),
            (&["ui", "projects", "manage", "--all"], "не применим"),
            (
                &["ui", "projects", "manage", "--tab", "scan"],
                "не применим",
            ),
            (&["ui", "projects", "add", "--query", "x"], "не применим"),
            (&["ui", "projects", "add", "--tab", "clone"], "--tab"),
            (
                &["ui", "projects", "add", "now"],
                "ожидается manage или add",
            ),
            (
                &["ui", "projects", "manage", "--section", "trash"],
                "--section",
            ),
            (&["ui", "workspace"], "ожидается popover"),
            (&["ui", "workspace", "open"], "ожидается popover"),
            (&["ui", "workspace", "popover", "now"], "ожидается popover"),
            (&["ui", "workspace", "popover", "--all"], "не применим"),
            (&["ui", "picker"], "ui picker"),
            (&["ui", "picker", "close"], "ожидается open"),
            (&["ui", "picker", "open", "now"], "ui picker"),
            (&["ui", "picker", "open", "--all"], "не применим"),
            (&["ui", "switcher"], "ui switcher"),
            (&["ui", "switcher", "close"], "ожидается open"),
            (&["ui", "switcher", "open", "--query", "x"], "не применим"),
            (&["ui", "workbench"], "ui workbench"),
            (&["ui", "workbench", "open"], "ожидается new"),
            (&["ui", "workbench", "new", "x"], "ui workbench"),
            (&["ui", "keymap"], "ui keymap"),
            (&["ui", "keymap", "record"], "ui keymap"),
            (
                &["ui", "keymap", "bind", "palette.open"],
                "ожидается record",
            ),
            (&["ui", "keymap", "record", "a", "b"], "ui keymap"),
            (&["ui", "keymap", "record", "a", "--all"], "не применим"),
            (&["ui", "keymap", "record", "a", "--args", "[1]"], "--args"),
        ] {
            let message = refused(args);
            assert!(message.contains(part), "{args:?}: {message}");
        }
    }
}
