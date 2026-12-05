//! Окно владельца на главном потоке: окно с заголовком, главное меню, зеркало состояния, монитор
//! цикла, единый обработчик [`UiCommand`], галерея в режиме `--gallery` и ответы на запросы `ui`
//! управляющего API.
//!
//! Поколение отрисовки и всё, что живёт до выхода процесса (меню, монитор, выбор оформления),
//! лежит рядом с окном, а не в нём: `gallery.window.recreate` заменяет окно и дерево галереи, а
//! поколение продолжает расти.
//!
//! В обычном режиме содержимое окна — раскладка открытой рабочей области ([`LayoutUi`]): её
//! получают доставки зеркала и изменения размера окна. Размер содержимого уходит ядру внутренним
//! входом [`CoreHandle::set_viewport`]: первый — до публикации сокета, дальше — с объединением до
//! конца оборота цикла и без повторов.
//!
//! Состояние живёт только на главном потоке. Функции модуля вызываются из замыканий
//! [`MainThread::exec`]. Обратные вызовы AppKit (меню, кнопки заголовка, смена ячейки) не трогают
//! состояние синхронно: они ставят работу в очередь главного потока, поэтому повторного входа в
//! состояние изнутри вызова AppKit нет.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use shellio::attention;
use shellio::bodies::{
    self, Failure, Holder, KeyOutcome, KeyRefusal, PageTicket, SheetBody, Ticket,
};
use shellio::catalog_form::{self, Next, Stage};
use shellio::causes_cache::{self, CausesCache};
use shellio::empty_workbench;
use shellio::gallery::{self, Changed, Effect, Generation, Intent};
use shellio::hint_targets::{HintTarget, hint_targets, retarget};
use shellio::history::{History, Jump};
use shellio::home::{self, HomeRequest, HomeSheet, HomeTicket, KeyTarget, Manage};
use shellio::input_sink::{self, InputSink, KeyKind, KeyRecord};
use shellio::intents::{self, HostIntent, Routed};
use shellio::key_actions::{self, KeyAction, SettingsAction};
use shellio::key_record::{self, ConflictAction, RecordAction, RecordButton, Recorder, Surface};
use shellio::key_router::{
    Action, Capture, Decision, Focus, KeyRouter, Modal, OverlaySource, PanelFocus, Responder,
};
use shellio::keymap_service::{KeymapChange, KeymapEditError, KeymapPort, KeymapSnapshot};
use shellio::launch::{self, WindowMode};
use shellio::move_sheet::{self, MoveLock, MoveSheet};
use shellio::notifications::{self, NotificationId, Notifications, Tone};
use shellio::owner;
use shellio::palette_latency::{self, Change, PaletteLatency, Sample, Shown};
use shellio::palette_source::{self, Facts};
use shellio::plugins;
use shellio::project_picker::{self, Picker};
use shellio::projections;
use shellio::receipts::{Ending, Ring, Sent};
use shellio::restore_sheet::{self, RestorePrompt};
use shellio::scene::{self, SplitId, ViewportGate};
use shellio::search;
use shellio::settings_service::{Change as SettingsChange, SettingsError};
use shellio::switcher::{self, Column, Switcher};
use shellio::which_titles;
use shellio::workbench_form;
use shellio::workspace_form::{self, Form};
use shellio::workspace_popover::{self, Pick};
use shellio_appkit::{
    App, ButtonKind, ChromeIntent, ChromeState, CommandLine, CommandPalette, CommandPaletteState,
    CountKind, DisplayTicks, FieldFocus, FolderPanel, Frame, HintItem, HintOverlay,
    HintOverlayState, InspectNode, KeyMonitor, KeyResponder, KeySinkEvent, KeyStroke, LoopMonitor,
    MENU_ACTIONS, MainMenu, MainThread, MainWindow, MenuAction, MenuEntry, MenuKey, MenuKeys,
    MenuState, MonitorEvent, NodeState, OptionControl, PaletteGroupSpec, PaletteIntent,
    PaletteRowSpec, PanelRow, PickerBodyIntent, PickerBodyState, PopoverAnchor, PopoverContent,
    PopoverIntent, PopoverLead, PopoverRow, PopoverRowsIntent, Regime, SheetBodyContent,
    SheetButton, SheetContent, SheetForm, SheetFormButton, SheetFormChoices, SheetFormIntent,
    SheetFormOrder, SheetIntent, SheetOption, SheetPart, SplitAxis, SplitDrag, Startup, StatusLine,
    StatusToast, SwitcherBodyIntent, SwitcherBodyState, SwitcherColumn as BodyColumn,
    SwitcherColumnState, SwitcherIntent, SwitcherNowState, TabStatus, TabStripFacts,
    TextFieldIntent, TextFieldState, ThemeSelection, ToastTone, Transition, TransitionPath,
    TreeListFacts, Verdict, VirtualListFacts, WhichKey as ShellioWhichKey, WhichKeyItem,
    WhichKeyState, ZoneButton, ZoneSide, chip_badges, instance_counts, key_line, late_callbacks,
};
use shellio_control::{
    Accepted, AnimationPath, AnimationRecord, Axis, AxisSource, BodiesBuiltView, CellContrast,
    CellMotion, CellView, ChromeView, CmdlineOutcome, CmdlineRunView, CmdlineStateView,
    ColorSpaceView, ComponentState, ComponentView, ExitChordState, GalleryCommand, GalleryView,
    HintLabelView, HintsStateView, HistoryPoint, HistoryView, HomeReceiver, InputEventKind,
    InputEventView, InputJournalView, InspectView, InstanceKind, InstanceView, LateCallbackView,
    ListRowView, MaterialView, MenuItemView, MenuView, ModeReceiver, ModeView, OverlaySourceView,
    OverlayView, OverlayViewKind, OwnedWindowRole, OwnedWindowView, PaletteCategory, PaletteChange,
    PaletteGroupView, PaletteLatencyView, PaletteRowView, PaletteSampleView, PaletteStateView,
    PanelMode, PickerView, PopoverOwnerView, ReceiptSource, Rect, RunLoopView, ScreenView,
    SheetView, Size, StartupView, StatsView, StripButtonView, SwitcherColumnView, SwitcherView,
    TabAxis, TabItemView, TabRegime, TabStatusView, TabStripView, TabZone, TextFieldView,
    TreeListView, TreeRowView, UiRefusal, UiReply, UiRequest, VirtualListView, WhichItemView,
    WhichKeyView, WindowView,
};
use shellio_core::{
    AddFormTab, AppearanceChoice, Cancel as ScanCancel, CatalogView, Command, CommandValue,
    CoreError, CoreHandle, Delivery, HistoryStep, ListAction, Mirror, MirrorStep, ModeAction,
    OverlayKind, PanelId, PluginId, ProjectId, ProjectOpenOutcome, Query, Reply, ReplyValue,
    Revision, SheetMarker, SnapshotId, SnapshotOwner, State, ToggleTarget, TreeScope, UiCommand,
    WorkbenchId, WorkspaceId, open_workbench,
};
use shellio_keymap::{
    Cancel, Category, Chord, Context, Diagnostic, HintLabels, HintStep, KeyCode, Keymap, Mode,
    Mods, Palette, PaletteRow, WhichKey, which_key, which_key_delay,
};
use shellio_plugin_api::{
    AddTab, CatalogContext, CatalogPage, KeymapProjection, PageRequest, Refusal,
};
use shellio_plugin_view::{Answer, Handled, PanelRequest, SheetEvent, ViewIntent};
use shellio_settings::{Key as SettingKey, Settings, Theme as SettingTheme, Value as SettingValue};
use shellio_theme::AppearanceChoice as ThemeChoice;
use shellio_theme::{Appearance, Contrast, KeyMode, Motion, Overrides, Source};

use crate::catalog_ui;
use crate::gallery_ui::{self, GalleryUi, InputHooks};
use crate::layout_ui::{BodyLinks, LayoutUi, PanelAction, StripKeys};
use crate::popover_ui::{PickerOpen, PopoverOpen, PopoverOwner, PopoverUi, SwitcherOpen};
use crate::sheet_ui::{Closing, Notice, SheetOpen, SheetOwner, SheetUi, Teller, keymap_content};

thread_local! {
    /// Окно владельца; создаётся один раз после выбора роли и живёт до выхода процесса.
    /// `ManuallyDrop` не даёт слоту деструктора потока: `exit()` выполняет деструкторы главного
    /// потока, а выходы владельца деструкторов не выполняют (`owner.rs`), окно и монитор цикла
    /// при выходе не освобождаются.
    static WINDOW: RefCell<Option<ManuallyDrop<OwnerWindow>>> = const { RefCell::new(None) };
    /// Зеркало состояния ядра; ведёт его задача владельца доставками.
    static MIRROR: RefCell<Option<Mirror>> = const { RefCell::new(None) };
    /// Ручка ядра: размер окна и команды раскладки из интерфейса. Ставится до публикации сокета.
    static CORE: RefCell<Option<CoreLink>> = const { RefCell::new(None) };
    /// Причины окна: последний ответ `query.causes`.
    static CAUSES: RefCell<CausesCache> = RefCell::new(CausesCache::default());
    /// Поток уведомлений окна по воркспейсам.
    static NOTIFICATIONS: RefCell<Notifications> = RefCell::new(Notifications::default());
    /// Часы потока уведомлений: время прошлого шага, пока они идут.
    static CLOCK: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Маршрутизатор клавиш: режимы панелей, набранный префикс и автомат аккорда выхода. Ячейка
    /// своя, а не поле окна: решение о клавише принимается и тогда, когда окно уже занято.
    static ROUTER: RefCell<KeyRouter<ModeReceiver, Pressed>> = RefCell::new(KeyRouter::default());
    /// Действующая таблица keymap: целый снимок службы, заменяется одной доставкой. Ячейка своя по
    /// той же причине, что у маршрутизатора.
    static KEYMAP: RefCell<Option<Arc<KeymapSnapshot>>> = const { RefCell::new(None) };
    /// Сообщение ошибки keymap, показанное последним снимком: исправный снимок убирает его.
    static KEYMAP_NOTE: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Порт службы keymap и runtime его задач: действие `keymap.reload` с клавиши.
    static KEYMAP_PORT: RefCell<Option<(KeymapPort, tokio::runtime::Handle)>> =
        const { RefCell::new(None) };
    /// Строки редактора клавиш по действующей таблице: тела получают их при построении и с каждым
    /// новым снимком службы.
    static KEYMAP_ROWS: RefCell<Rc<KeymapProjection>> = RefCell::new(Rc::default());
    /// Действующие настройки: целый снимок службы настроек, заменяется одной доставкой.
    static SETTINGS: RefCell<Option<Arc<Settings>>> = const { RefCell::new(None) };
    /// Сообщение ошибки `settings.toml`, показанное последним снимком: исправный снимок убирает его.
    static SETTINGS_NOTE: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Показанный отказ записи настроек из интерфейса: его убирает следующий снимок службы или
    /// действие пользователя, но не перерисовка раскладки.
    static SETTINGS_REFUSAL: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Служба настроек и runtime её задач: `settings.*` и `ui.appearance.*` окна.
    static SETTINGS_CONTROL: RefCell<Option<(owner::SettingsControl, tokio::runtime::Handle)>> =
        const { RefCell::new(None) };
    /// Номер последнего показанного сообщения строки статуса. Ячейка своя: обработчик монитора
    /// читает его, не заимствуя окно.
    static STATUS_SERIAL: Cell<u64> = const { Cell::new(0) };
    /// Последний ввод окна — клавиатура (`St.kbNav` прототипа): ставит нажатие клавиши, снимает
    /// щелчок мыши. Ячейка своя: обработчик монитора окно не заимствует.
    static KEYBOARD: Cell<bool> = const { Cell::new(false) };
    /// Панель с фокусом видимого окна для решения о клавише. Пишет её отрисовка раскладки:
    /// обработчик монитора работает внутри AppKit и окно не заимствует.
    static KEY_PANEL: RefCell<Option<PanelFocus<ModeReceiver>>> = const { RefCell::new(None) };
    /// Квитанция клавиши действия плагина или ответ `panel.command`, пока вид отвечает на них:
    /// запрос, который вид при этом отправил сам ([`KeyOutcome::Sent`]), пишет квитанцию и отвечает
    /// по своему исходу.
    static KEY_RECEIPT: RefCell<Option<Keyed>> = const { RefCell::new(None) };
    /// Активный воркспейс и открытая рабочая область последней отрисовки раскладки: по их смене
    /// сбрасываются последовательность и поповеры и возвращается режим панели с фокусом.
    static SHOWN: Cell<(Option<WorkspaceId>, Option<WorkbenchId>)> = const { Cell::new((None, None)) };
    /// История переходов воркспейсов (ADR-0010): точки по доставкам зеркала, в базу не пишется.
    static HISTORY: RefCell<History> = RefCell::new(History::default());
    /// Приёмник ввода галереи: поколение и журнал принятых событий.
    static INPUT_SINK: RefCell<InputSink> = const { RefCell::new(InputSink::new()) };
    /// Монитор клавиш живёт до выхода процесса, как окно.
    static KEY_MONITOR: RefCell<Option<ManuallyDrop<KeyMonitor>>> = const { RefCell::new(None) };
    /// Состав открытого наложения; открыто ли оно, решает маршрутизатор.
    static OVERLAY: RefCell<OverlayState> = RefCell::new(OverlayState::default());
    /// Подсказка which-key набранного префикса. Ячейка своя: подсказка не модальна и в состав
    /// наложения маршрутизатора не входит.
    static WHICH: RefCell<WhichState> = RefCell::new(WhichState::default());
    /// Серия измерителя задержки палитры: ячейка своя, такты `CADisplayLink` пишут в неё вне
    /// заимствования окна.
    static LATENCY: RefCell<LatencySeries> = RefCell::new(LatencySeries::default());
    /// Выбор «Проекты в списке» (`project.picker`): открытый или ждущий первой выдачи.
    static PICKER: RefCell<Option<PickerSlot>> = const { RefCell::new(None) };
    /// Форма каталога окна (`SheetOwner::Catalog`): поколение, этап и отмена идущего поиска.
    static CATALOG: RefCell<Option<CatalogSlot>> = const { RefCell::new(None) };
    /// Номер последней открытой формы каталога.
    static CATALOG_GENERATION: Cell<u64> = const { Cell::new(0) };
    /// Sheet переноса окна (`SheetOwner::Move`): поколение, модель и замок в акторе.
    static MOVE: RefCell<Option<MoveSlot>> = const { RefCell::new(None) };
    /// Номер последнего открытого sheet переноса.
    static MOVE_GENERATION: Cell<u64> = const { Cell::new(0) };
    /// Системный выбор папок на экране: события ввода идут ему, а не маршрутизатору.
    static FOLDER_PANEL: Cell<bool> = const { Cell::new(false) };
    /// Модель открытого переключателя «Проект и рабочая область» (`PopoverOwner::Switcher`).
    static SWITCHER: RefCell<Option<Switcher>> = const { RefCell::new(None) };
    /// Оконная модель записи сочетания (`SheetOwner::Keymap`): сеанс не `Copy`, поэтому живёт
    /// здесь, а владелец sheet несёт только открытый sheet.
    static RECORDER: RefCell<Recorder> = RefCell::new(Recorder::new());
    /// Кому вернуть фокус и режим после записи: снят при открытии записи и переживает sheet
    /// конфликта и «Записать другое», когда ввод держит уже sheet.
    static RECORD_SOURCE: RefCell<Option<OverlaySource<ModeReceiver>>> = const { RefCell::new(None) };
}

/// Открытая форма каталога: этап не `Copy`, поэтому живёт здесь, а владелец sheet несёт только
/// номер поколения. Поздний ответ сверяет номер.
struct CatalogSlot {
    generation: u64,
    stage: Stage,
    /// Отмена поданного `project.scan`.
    scan: Option<ScanCancel>,
}

/// Открытый sheet переноса: модель и замок не `Copy`, поэтому живут здесь, а владелец sheet несёт
/// только номер поколения. Поздний ответ сверяет номер.
struct MoveSlot {
    generation: u64,
    sheet: MoveSheet,
    lock: MoveLock,
}

/// Серия измерителя задержки палитры обычного окна. Строки пишутся только после `ui.latency`:
/// палитра других сценариев ряды не заводит.
#[derive(Default)]
struct LatencySeries {
    armed: bool,
    meter: PaletteLatency,
    /// Такты окна владельца в серии с тактами; снятие снимает display link.
    link: Option<DisplayTicks>,
}

/// Подсказка which-key: префикс, по которому стоит задержка появления, и показанный состав.
#[derive(Debug, Default)]
struct WhichState {
    prefix: Vec<Chord>,
    /// Поколение префикса: отложенный показ сверяет его и уходит, если префикс сменился.
    generation: u64,
    shown: Option<WhichKey>,
}

/// Состав открытого наложения до его вида: запрос и категория палитры, набранная часть меток,
/// текст командной строки. Строки палитры и цели меток строят задачи их видов.
#[derive(Debug, Default)]
struct OverlayState {
    kind: Option<OverlayKind>,
    palette: Option<Palette>,
    /// Выдача провайдеров, по которой построена палитра: строка провайдера перед исполнением
    /// сверяется с ней и со свежей выдачей.
    search: Option<shellio_plugin_api::SearchResults>,
    /// Панель-источник палитры в момент открытия: строки её действий выполняются для неё, даже
    /// если маршрутизатор уже снял закрытую панель из источника.
    panel: Option<PanelId>,
    /// Метки и их цели, собранные при открытии: номер метки — номер цели.
    hints: Option<(HintLabels, Vec<HintTarget>)>,
    text: String,
}

impl OverlayState {
    fn fresh(kind: OverlayKind) -> Self {
        Self {
            kind: Some(kind),
            ..Self::default()
        }
    }
}

/// Исходное нажатие, которое автомат аккорда выхода хранит для повтора. `in_filter` — в момент
/// нажатия ввод держала строка фильтра панели получателя: второй аккорд вернёт ввод в неё.
struct Pressed {
    stroke: KeyStroke,
    in_filter: bool,
}

/// Ядро для главного потока: вход размера окна и команды без ожидания, исход — задачей runtime.
struct CoreLink {
    core: CoreHandle,
    runtime: tokio::runtime::Handle,
    /// Квитанции действий главного потока: пишутся при завершении действия или квитанции ядра,
    /// читаются `ui.receipts`.
    receipts: RefCell<Ring>,
    /// Служебный sheet `ui.move_lock`, замок которого стоит в ядре; читается `ui.window`.
    sheet: RefCell<Option<LockSheet>>,
}

/// Служебный sheet окна: маркер его замка в ядре и проекты под замком.
struct LockSheet {
    marker: SheetMarker,
    projects: Vec<ProjectId>,
}

/// `ui.move_lock`: поставить служебный sheet с замком на `projects` вместо прежнего (`on`) или
/// снять проекты с замка; sheet без проектов закрывается. Запрос замка встаёт в очередь ядра до
/// ответа, поэтому команда, поданная после ответа, уже видит замок. Очередь занята — `ui_timeout`
/// без изменений.
fn move_lock(projects: Vec<ProjectId>, on: bool) -> Result<(), UiRefusal> {
    CORE.with(|slot| {
        let slot = slot.borrow();
        let link = slot.as_ref().ok_or(UiRefusal::NoUi)?;
        let mut sheet = link.sheet.borrow_mut();
        let next = if on {
            let mut set = projects;
            let mut seen = std::collections::BTreeSet::new();
            set.retain(|project| seen.insert(*project));
            Some(set)
        } else {
            match sheet.as_ref() {
                None => return Ok(()),
                Some(open) => Some(
                    open.projects
                        .iter()
                        .copied()
                        .filter(|project| !projects.contains(project))
                        .collect::<Vec<_>>(),
                )
                .filter(|rest| !rest.is_empty()),
            }
        };
        match next {
            Some(set) => {
                let marker = link
                    .core
                    .try_sheet_open(set.clone())
                    .map_err(|_| UiRefusal::CoreBusy)?;
                *sheet = Some(LockSheet {
                    marker,
                    projects: set,
                });
            }
            None => {
                if let Some(open) = sheet.as_ref() {
                    link.core
                        .try_sheet_close(open.marker)
                        .map_err(|_| UiRefusal::CoreBusy)?;
                }
                *sheet = None;
            }
        }
        Ok(())
    })
}

/// Открытый служебный sheet для `ui.window`.
fn sheet_view() -> Option<SheetView> {
    CORE.with(|slot| {
        let slot = slot.borrow();
        let sheet = slot.as_ref()?.sheet.borrow();
        sheet.as_ref().map(|sheet| SheetView {
            projects: sheet.projects.clone(),
        })
    })
}

/// Завершение действия главного потока для кольца квитанций; действие без записи (`None`) в него
/// не пишется. Вызывается из очереди главного потока, вне заимствований слота ядра на запись.
fn note_receipt(sent: Option<Sent>, ending: Ending<'_>) {
    if let Some(sent) = sent {
        record_receipt(sent, ending);
    }
}

fn record_receipt(sent: Sent, ending: Ending<'_>) {
    CORE.with(|slot| {
        if let Some(link) = slot.borrow().as_ref() {
            link.receipts.borrow_mut().record(sent, ending);
        }
    });
}

impl CoreLink {
    /// Подать команду в области `scope` без ожидания: область всех воркспейсов у команд интерфейса,
    /// воркспейс-источник у намерения вида. Отказ разбирает [`on_refused`] на главном потоке.
    /// `tag` — запись кольца квитанций о действии, которое подало команду.
    fn send_in(&self, scope: TreeScope, command: Command, tag: Option<Sent>) {
        let sent = command.clone();
        match self.core.try_request_in(scope, command) {
            Ok(receipt) => {
                self.runtime.spawn(async move {
                    match receipt.await {
                        // Размер без изменений события не даёт: если зеркало уже на ревизии ответа,
                        // раскладка ставится заново, иначе её поставит доставка. Так вид, сдвинутый
                        // перетаскиванием разделителя, возвращается к модели.
                        Ok(Ok(reply)) if matches!(sent, Command::LayoutResize { .. }) => {
                            defer(move |app| {
                                let caught_up = MIRROR.with(|mirror| {
                                    mirror
                                        .borrow()
                                        .as_ref()
                                        .is_some_and(|mirror| mirror.revision() >= reply.revision)
                                });
                                if caught_up {
                                    refresh_layout(app);
                                }
                            });
                        }
                        Ok(Ok(reply)) if opens(&sent) => defer(move |_| {
                            note_receipt(tag, Ending::Reply(&reply));
                            open_outcome(&sent, &reply);
                        }),
                        Ok(Ok(reply)) if tag.is_some() => {
                            defer(move |_| note_receipt(tag, Ending::Reply(&reply)));
                        }
                        Ok(Ok(_)) => {}
                        Ok(Err(error)) => defer(move |app| {
                            if !on_refused(app, &sent, &error) {
                                note_receipt(tag, Ending::Refused(&error));
                            }
                        }),
                        Err(_) => defer(move |app| {
                            note_receipt(tag, Ending::NoReply);
                            owner::say_err(format_args!(
                                "shellio: {} отклонена: ядро не ответило",
                                sent.name()
                            ));
                            with_window(|owner| owner.show_status(Some("Ядро не ответило")));
                            refresh_layout(app);
                        }),
                    }
                });
            }
            // Ранний отказ (`busy`) — тоже завершение квитанции.
            Err(error) => defer(move |app| {
                if !on_refused(app, &sent, &error) {
                    note_receipt(tag, Ending::Refused(&error));
                }
            }),
        }
    }

    /// Подать команду тела панели в области `scope` без ожидания. `done` получает исход в задаче
    /// runtime, а ранний отказ — сразу: строка статуса его не показывает, причину показывает само
    /// тело.
    fn request(
        &self,
        scope: TreeScope,
        command: Command,
        done: impl FnOnce(Result<Reply, Failure>) + Send + 'static,
    ) {
        match self.core.try_request_in(scope, command) {
            Ok(receipt) => {
                self.runtime.spawn(async move {
                    done(match receipt.await {
                        Ok(Ok(reply)) => Ok(reply),
                        Ok(Err(error)) => Err(Failure::Core(error)),
                        Err(_) => Err(Failure::NoReply),
                    });
                });
            }
            Err(error) => done(Err(Failure::Core(error))),
        }
    }
}

/// Тело, которому окно отвечает на запрос: тело панели или тело вида Home.
trait Asker: Copy + Send + 'static {
    /// Исход запроса `name` с готовым отказом: его получает тело, если оно живо и запрос у него
    /// последний.
    fn deliver(self, name: &'static str, outcome: Result<Answer, Refusal>);
    /// Тело как источник записи сочетания: исход записи получает тело этого поколения. `None` —
    /// исход записи телу не возвращается.
    fn origin(self) -> Option<SheetBody>;
}

impl Asker for Ticket {
    fn deliver(self, name: &'static str, outcome: Result<Answer, Refusal>) {
        deliver_request(self, name, outcome);
    }

    fn origin(self) -> Option<SheetBody> {
        Some(SheetBody {
            panel: self.owner,
            generation: self.generation,
        })
    }
}

impl Asker for HomeRequest {
    fn deliver(self, name: &'static str, outcome: Result<Answer, Refusal>) {
        deliver_home_request(self, name, outcome);
    }

    // Вид Home строк редактора клавиш не показывает.
    fn origin(self) -> Option<SheetBody> {
        None
    }
}

/// Состояние зеркала для разбора запроса или чтения тела. Вызывается изнутри AppKit и вызовов
/// тела: занятое зеркало читается как отсутствующее.
fn with_mirror_state<R>(read: impl FnOnce(Option<&State>) -> R) -> R {
    MIRROR.with(|mirror| {
        let mirror = mirror.try_borrow().ok();
        let state = mirror
            .as_ref()
            .and_then(|mirror| mirror.as_ref())
            .map(|mirror| mirror.state());
        read(state)
    })
}

/// Запрос тела панели: команда своей панели, открытие панели плагина в её рабочей области или
/// намерение в области, которую выбрал хост. Вызывается изнутри AppKit, поэтому окно владельца не
/// трогает: команда уходит ядру сразу, исход возвращается в очередь главного потока по номеру
/// запроса.
fn send_request(ticket: Ticket, request: PanelRequest) {
    let intent = matches!(request, PanelRequest::Intent { .. });
    // Запрос, отправленный видом в ответ на клавишу, пишет квитанцию клавиши.
    let keyed = KEY_RECEIPT.with(|slot| slot.borrow_mut().take());
    let routed = with_mirror_state(|state| bodies::request_command(state, ticket.owner, request));
    dispatch(ticket, routed, intent, keyed);
}

/// Запрос тела вида Home воркспейса `workspace`: намерение тем же путём, что у тела панели, с
/// воркспейсом Home ([`home::request`]). Оконный обработчик действий каталога Home.
fn send_home_request(ticket: HomeRequest, workspace: WorkspaceId, request: PanelRequest) {
    let intent = matches!(request, PanelRequest::Intent { .. });
    let keyed = KEY_RECEIPT.with(|slot| slot.borrow_mut().take());
    let routed = with_mirror_state(|state| home::request(state, workspace, request));
    dispatch(ticket, routed, intent, keyed);
}

/// Исполнение разобранного запроса тела `ticket`: команда ядру в выбранной области, оконное
/// намерение окну, отказ — сразу. Исход возвращается в очередь главного потока.
fn dispatch<T: Asker>(
    ticket: T,
    routed: Result<Routed, Refusal>,
    intent: bool,
    keyed: Option<Keyed>,
) {
    let (command, scope) = match routed {
        Ok(Routed::Core { command, scope }) => (command, scope),
        // Оконное намерение исполняет окно: команда ядру не подаётся.
        Ok(Routed::Host {
            intent,
            source,
            args,
        }) => {
            let origin = ticket.origin();
            return defer(move |app| {
                run_host_then(app, intent, source, &args, origin, move |outcome| {
                    note_keyed(keyed, outcome.as_ref().err());
                    ticket.deliver(intent.name(), outcome.map(|()| Answer::Done));
                });
            });
        }
        Err(refusal) => {
            return defer(move |_| {
                note_keyed(keyed, Some(&refusal));
                ticket.deliver("намерение", Err(refusal));
            });
        }
    };
    let name = command.name();
    let opened = opens(&command).then(|| command.clone());
    // Строку статуса отказ ядра получает у клавиши, а не у `panel.command`: тот получает отказ.
    let keyed_tag = keyed.as_ref().is_some_and(|keyed| keyed.reply.is_none());
    // Запрос вида плагина — нажатие в теле панели или клавиша, на которую вид ответил запросом.
    let (sent, reply) = match keyed {
        Some(Keyed { receipt, reply }) => (receipt, reply),
        None => (
            Sent::requested(&command, intent, ReceiptSource::Button),
            None,
        ),
    };
    let finish = move |outcome: Result<Reply, Failure>| {
        if let Some(reply) = reply {
            reply.core(&outcome);
        }
        defer(move |_| {
            if let Some(sent) = sent {
                match &outcome {
                    Ok(reply) => record_receipt(sent, Ending::Reply(reply)),
                    Err(Failure::Core(error)) => record_receipt(sent, Ending::Refused(error)),
                    Err(Failure::NoReply) => record_receipt(sent, Ending::NoReply),
                    // Команда ядру не подавалась: квитанции нет.
                    Err(Failure::NoCore) => {}
                }
            }
            // Отказ ядра на клавишу виден в строке статуса, как у запроса, которым ответил вид.
            if keyed_tag && let Err(Failure::Core(error)) = &outcome {
                with_window(|owner| owner.show_status(Some(error.message())));
            }
            if let (Some(sent), Ok(reply)) = (&opened, &outcome) {
                open_outcome(sent, reply);
            }
            let outcome = outcome
                .as_ref()
                .map(projections::answer)
                .map_err(bodies::refusal);
            ticket.deliver(name, outcome);
        });
    };
    // Исход уходит ровно один раз: ядру вместе с командой или сразу, если ядра нет.
    let mut finish = Some(finish);
    CORE.with(|slot| {
        if let Ok(link) = slot.try_borrow()
            && let Some(link) = link.as_ref()
            && let Some(finish) = finish.take()
        {
            link.request(scope, command, finish);
        }
    });
    if let Some(finish) = finish {
        finish(Err(Failure::NoCore));
    }
}

/// Квитанция клавиши или ответ `panel.command`, на которые вид ответил запросом, отказанным до
/// ядра или исполненным окном. `None` — запрос пришёл не с клавиши и не из `panel.command`.
fn note_keyed(keyed: Option<Keyed>, refusal: Option<&Refusal>) {
    let Some(Keyed { receipt, reply }) = keyed else {
        return;
    };
    match (refusal, reply) {
        (None, Some(reply)) => reply.done(),
        (None, None) => note_receipt(receipt, Ending::Done),
        (Some(refusal), Some(reply)) => reply.refused(refusal),
        (Some(refusal), None) => {
            with_window(|owner| owner.show_status(Some(&refusal.message)));
            note_receipt(receipt, Ending::NotApplicable);
        }
    }
}

/// Квитанция клавиши действия плагина или ответ `panel.command`, которые ждут исхода вида.
struct Keyed {
    /// Квитанция клавиши; `None` — клавиша без квитанции или `panel.command`.
    receipt: Option<Sent>,
    /// Ответ `panel.command` управляющего API; `None` — клавиша.
    reply: Option<ViewReply>,
}

impl Keyed {
    const fn key(receipt: Option<Sent>) -> Self {
        Self {
            receipt,
            reply: None,
        }
    }
}

/// Ответ `panel.command`, действие которого исполнил вид панели: сервер получает его после исхода
/// (правило «Ответ после применения»). Брошенный ответ сервер читает как отказ ядра.
struct ViewReply {
    panel: PanelId,
    answer: tokio::sync::oneshot::Sender<Result<Reply, CoreError>>,
}

impl ViewReply {
    /// Действие исполнено без команды ядра. Зовётся на главном потоке: ревизия — зеркала.
    fn done(self) {
        let revision = MIRROR.with(|mirror| {
            mirror
                .try_borrow()
                .ok()
                .and_then(|mirror| mirror.as_ref().map(Mirror::revision))
        });
        let reply = bodies::view_reply(self.panel, revision.unwrap_or(Revision::ZERO));
        let _ = self.answer.send(Ok(reply));
    }

    fn refused(self, refusal: &Refusal) {
        let _ = self.answer.send(Err(bodies::plugin_error(refusal)));
    }

    /// Исход команды ядра, которой ответил вид.
    fn core(self, outcome: &Result<Reply, Failure>) {
        let answer = match outcome {
            Ok(reply) => Ok(reply.clone()),
            Err(failure) => Err(bodies::failure_error(failure)),
        };
        let _ = self.answer.send(answer);
    }

    fn fail(self, error: CoreError) {
        let _ = self.answer.send(Err(error));
    }
}

/// Оконное намерение панели воркспейса `source` с полями `args`: исход получает `finish` в очереди
/// главного потока. Изменение настроек и снятие привязки отвечают после того, как главный поток
/// применил снимок службы (правило «Ответ после применения»), отказ записи показывает строка
/// статуса. `origin` — тело, которому запись сочетания вернёт исход. Квитанцию пишет вызывающий.
fn run_host_then(
    app: &App,
    intent: HostIntent,
    source: WorkspaceId,
    args: &serde_json::Value,
    origin: Option<SheetBody>,
    finish: impl FnOnce(Result<(), Refusal>) + Send + 'static,
) {
    let invalid = |message: String| Refusal::new("args", "invalid_args", message);
    match intent {
        // Привязки одни на приложение: воркспейс-источник их не ограничивает.
        HostIntent::KeymapUnbind => {
            let edit = match key_actions::keymap_edit(key_actions::KEYMAP_UNBIND, Some(args)) {
                Ok(edit) => edit,
                Err(message) => return finish(Err(invalid(message))),
            };
            let available = KEYMAP_PORT.with(|slot| slot.borrow().is_some());
            if !available {
                return finish(Err(keymap_unavailable()));
            }
            edit_keymap(KeymapChange::of(edit), move |outcome| {
                finish(outcome.map_err(|error| Refusal::new("", error.code(), error.message())));
            });
            return;
        }
        HostIntent::KeymapRecord => {
            let record = match key_actions::keymap_record(Some(args)) {
                Ok(record) => record,
                Err(message) => return finish(Err(invalid(message))),
            };
            return finish(if on_keymap_record(app, &record, origin) {
                Ok(())
            } else {
                Err(intents::unavailable(intent))
            });
        }
        _ => {}
    }
    let HostIntent::Settings(action) = intent else {
        return finish(run_host(app, intent, source, args));
    };
    // Значение настроек одно на приложение: воркспейс-источник его не ограничивает.
    let available = SETTINGS_CONTROL.with(|slot| slot.borrow().is_some());
    if !available {
        return finish(Err(Refusal::new(
            "",
            "unavailable",
            "Служба настроек недоступна",
        )));
    }
    submit_settings(settings_job(action), move |outcome| {
        finish(
            outcome.map_err(|error| Refusal::new("", error.code(), show_settings_refusal(&error))),
        );
    });
}

/// Отказ записи настроек из интерфейса в строке статуса; возвращает показанное сообщение. Его
/// убирает следующий снимок службы ([`OwnerWindow::forget_settings_refusal`]) или действие
/// пользователя.
fn show_settings_refusal(error: &SettingsError) -> String {
    let message = error.message();
    with_window(|owner| owner.show_status(Some(&message)));
    SETTINGS_REFUSAL.with(|slot| slot.replace(Some(message.clone())));
    message
}

/// Оконное намерение панели воркспейса `source` с полями `args`. Квитанцию пишет вызывающий.
fn run_host(
    app: &App,
    intent: HostIntent,
    source: WorkspaceId,
    args: &serde_json::Value,
) -> Result<(), Refusal> {
    match intent {
        HostIntent::Notify => {
            NOTIFICATIONS.with(|stream| stream.borrow_mut().post_args(source, args))?;
            // Строка статуса показывает новое уведомление на следующем обороте.
            defer(|_| {
                with_window(OwnerWindow::bump);
            });
            Ok(())
        }
        // `+` и `a` навигатора: тот же обработчик, что клавиша и CLI. Повтор при открытом выборе
        // закрывает его, как в прототипе.
        HostIntent::ProjectPicker => {
            let active =
                with_mirror_state(|state| state.and_then(|state| state.window.active_workspace));
            if active != Some(source) {
                return Err(Refusal::new(
                    "",
                    "stale",
                    "Воркспейс уже сменился: действие не выполнено",
                ));
            }
            on_project_picker(None, None);
            Ok(())
        }
        // «+» нижней зоны навигатора: тот же обработчик, что клавиша и CLI.
        HostIntent::WorkbenchNew => {
            let active =
                with_mirror_state(|state| state.and_then(|state| state.window.active_workspace));
            if active != Some(source) {
                return Err(Refusal::new(
                    "",
                    "stale",
                    "Воркспейс уже сменился: действие не выполнено",
                ));
            }
            on_workbench_new(None);
            Ok(())
        }
        // «Добавить», «Добавить папку», «Найти в папке» и `a` каталога: тот же обработчик, что
        // строки добавления выбора, клавиша и CLI.
        HostIntent::ProjectAddForm => {
            let tab = AddTab::from_args(args)
                .map_err(|error| Refusal::new("args", "invalid_args", error.to_string()))?;
            let active =
                with_mirror_state(|state| state.and_then(|state| state.window.active_workspace));
            if active != Some(source) {
                return Err(Refusal::new(
                    "",
                    "stale",
                    "Воркспейс уже сменился: действие не выполнено",
                ));
            }
            if open_add_form(source, tab.into()) {
                Ok(())
            } else {
                Err(Refusal::new(
                    "",
                    "unavailable",
                    "Форма добавления сейчас не открывается",
                ))
            }
        }
        // `m` навигатора: перенос без цели открывает sheet переноса окна.
        HostIntent::MoveSheet => {
            let projects: Vec<ProjectId> = args
                .get("projects")
                .cloned()
                .map(serde_json::from_value)
                .transpose()
                .map_err(|error| Refusal::new("args", "invalid_args", error.to_string()))?
                .unwrap_or_default();
            let own = with_mirror_state(|state| {
                state.is_some_and(|state| {
                    state.window.active_workspace == Some(source)
                        && projects.iter().all(|project| {
                            state
                                .projects
                                .get(project)
                                .is_some_and(|record| record.workspace == source)
                        })
                })
            });
            if !own {
                return Err(Refusal::new(
                    "",
                    "stale",
                    "Воркспейс уже сменился: действие не выполнено",
                ));
            }
            open_move_sheet(&projects, None)
        }
        // `Enter` на «Убран» навигатора и открытие области убранного проекта: сначала вернуть.
        HostIntent::Restore(prompt) => {
            let own = with_mirror_state(|state| {
                state.is_some_and(|state| {
                    state.window.active_workspace == Some(source)
                        && state
                            .projects
                            .get(&prompt.project())
                            .is_some_and(|record| record.workspace == source)
                })
            });
            if !own {
                return Err(Refusal::new(
                    "",
                    "stale",
                    "Воркспейс уже сменился: действие не выполнено",
                ));
            }
            open_restore_sheet(prompt)
        }
        // Строки раздела «Общие» панели «Настройки»: тот же обработчик, что клавиша, меню и CLI.
        // Переключение зоны действует на рабочую область панели, только пока окно её показывает.
        HostIntent::Ui { command, workbench } => {
            let active =
                with_mirror_state(|state| state.and_then(|state| state.window.active_workspace));
            let shown = with_window(|owner| {
                owner
                    .layout
                    .as_ref()
                    .and_then(LayoutUi::scene)
                    .and_then(|scene| scene.bench.as_ref())
                    .map(|bench| bench.workbench)
            })
            .flatten();
            let toggle = matches!(command, UiCommand::LayoutToggle(_));
            if active != Some(source) || (toggle && (workbench.is_none() || shown != workbench)) {
                return Err(Refusal::new(
                    "",
                    "stale",
                    "Рабочая область панели уже не показана: действие не выполнено",
                ));
            }
            handle(app, command, None);
            Ok(())
        }
        // Изменение настроек и привязок отвечает после применения снимка, запись сочетания знает
        // тело-источник: их исполняет `run_host_then`.
        HostIntent::Settings(_) | HostIntent::KeymapRecord | HostIntent::KeymapUnbind => {
            Err(intents::unavailable(intent))
        }
        HostIntent::ProjectsManage => {
            let context = CatalogContext::from_args(args)
                .map_err(|error| Refusal::new("args", "invalid_args", error.to_string()))?;
            match projects_manage(Some(source))? {
                Manage::Open(command) => {
                    hold_context(app, &command, context.as_ref());
                    send_ui(app, command, None);
                    Ok(())
                }
                Manage::FocusCatalog(_) => {
                    if focus_home_catalog(app, context.as_ref()) {
                        Ok(())
                    } else {
                        Err(intents::unavailable(intent))
                    }
                }
            }
        }
    }
}

/// Решение «Управления проектами…» по зеркалу: скрытое окно и окно без ядра ничего не делают.
fn projects_manage(source: Option<WorkspaceId>) -> Result<Manage, Refusal> {
    let visible = with_window(|owner| owner.window.is_visible() && owner.gallery.is_none());
    if visible != Some(true) {
        return Err(Refusal::new("", "no_window", "Окно скрыто"));
    }
    MIRROR.with(|mirror| match mirror.borrow().as_ref() {
        Some(mirror) => home::manage(mirror.state(), source),
        None => Err(bodies::refusal(&Failure::NoCore)),
    })
}

/// Действие `projects.manage`: в открытой рабочей области — `panel.open {plugin: "projects"}` тем
/// же путём, что клавиша открытия панели; на Home — фокус тела каталога. Контекст `context` —
/// раздел и запрос, с которыми каталог показывается (`S.open('projects')` прототипа с `tab` и
/// `filter`); без него каталог показывается с прежним просмотром.
fn on_projects_manage(app: &App, source: Option<ReceiptSource>, context: Option<&CatalogContext>) {
    let name = UiCommand::ProjectsManage.keymap_name();
    match projects_manage(None) {
        Ok(Manage::Open(command)) => {
            hold_context(app, &command, context);
            let sent = source.map(|source| Sent::command(name, &command, source));
            send_ui(app, command, sent);
        }
        Ok(Manage::FocusCatalog(_)) if focus_home_catalog(app, context) => note_receipt(
            source.map(|source| Sent::action(name, source)),
            Ending::Done,
        ),
        Ok(Manage::FocusCatalog(_)) | Err(_) => note_receipt(
            source.map(|source| Sent::action(name, source)),
            Ending::NotApplicable,
        ),
    }
}

/// Контекст `context` ждёт тело каталога, которое покажет открытие `command`: уже построенное
/// получает его на ближайшем обороте, новое — когда построится.
fn hold_context(app: &App, command: &Command, context: Option<&CatalogContext>) {
    let Command::PanelOpen {
        plugin,
        workbench: Some(workbench),
        ..
    } = command
    else {
        return;
    };
    let (Some(context), Ok(plugin)) = (context, PluginId::new(plugin)) else {
        return;
    };
    let workspace = with_mirror_state(|state| state?.workbench_workspace(*workbench));
    let Some(workspace) = workspace else {
        return;
    };
    with_window(|owner| {
        if let Some(layout) = owner.layout.as_mut() {
            layout.reopen(plugin, workspace, context.args());
            owner.render_layout(app);
        }
    });
}

/// Фокус тела каталога Home окна, с контекстом `context` — и его раздел и запрос. `false` — окно
/// не на Home или тела каталога нет. Получатель клавиш следует за фокусом той же раскладкой.
fn focus_home_catalog(app: &App, context: Option<&CatalogContext>) -> bool {
    with_window(|owner| {
        let focused = owner.layout.as_mut().is_some_and(|layout| {
            let focused = layout.focus_home_catalog();
            if focused && let Some(context) = context {
                layout.reopen_home_catalog(&context.args());
            }
            focused
        });
        if focused {
            owner.render_layout(app);
        }
        focused
    })
    .unwrap_or(false)
}

/// Фокус части Home после щелчка в её тело или по вкладке: вне вызова AppKit, который его дал.
/// Получатель клавиш следует за фокусом той же раскладкой.
fn focus_home_part(app: &App, part: shellio::home::HomePart) {
    with_window(|owner| {
        if owner
            .layout
            .as_mut()
            .is_some_and(|layout| layout.focus_home_part(part))
        {
            owner.render_layout(app);
        }
    });
}

/// Читатель страницы, которому окно отдаёт её исход: тело панели или вид Home.
trait PageAsker: Copy + Send + 'static {
    /// Исход чтения: его получает владелец, если он ещё жив.
    fn deliver(self, outcome: Result<CatalogPage, Refusal>);
}

impl PageAsker for PageTicket {
    fn deliver(self, outcome: Result<CatalogPage, Refusal>) {
        if let Err(refusal) = &outcome {
            owner::say_err(format_args!(
                "shellio: query.catalog панели {} отклонено: {refusal}",
                self.owner.0
            ));
        }
        let done = with_window(|owner| {
            owner
                .layout
                .as_ref()
                .and_then(|layout| layout.take_page(self))
        })
        .flatten();
        // Вне окна владельца: тело вправе ответить на страницу новым чтением.
        if let Some(done) = done {
            done(outcome);
        }
    }
}

impl PageAsker for HomeTicket {
    fn deliver(self, outcome: Result<CatalogPage, Refusal>) {
        if let Err(refusal) = &outcome {
            owner::say_err(format_args!(
                "shellio: query.catalog Home воркспейса {} отклонено: {refusal}",
                self.owner.0
            ));
        }
        let done = with_window(|owner| {
            owner
                .layout
                .as_ref()
                .and_then(|layout| layout.take_home_page(self))
        })
        .flatten();
        if let Some(done) = done {
            done(outcome);
        }
    }
}

/// Чтение страницы каталога телом панели: `query.catalog` воркспейса панели вне главного потока.
/// Вызывается изнутри AppKit и изнутри вызовов тела, поэтому исход никогда не отдаётся отсюда:
/// и страница, и отказ до ядра возвращаются в очередь главного потока по номеру чтения.
fn send_page(ticket: PageTicket, request: PageRequest) {
    let (panel, _) = ticket.owner;
    let routed = with_mirror_state(|state| bodies::page_route(state, panel, &request));
    read_page(ticket, routed, request);
}

/// Чтение страницы каталога видом Home: `query.catalog` воркспейса Home, тем же путём, что у тела.
fn send_home_page(ticket: HomeTicket, request: PageRequest) {
    let routed = with_mirror_state(|state| home::page_route(state, ticket.owner, &request));
    read_page(ticket, routed, request);
}

/// Исполнение разобранного чтения `ticket` вне главного потока; исход — в очередь главного потока.
fn read_page<T: PageAsker>(ticket: T, routed: Result<Query, Refusal>, request: PageRequest) {
    let query = match routed {
        Ok(query) => query,
        Err(refusal) => return defer(move |_| ticket.deliver(Err(refusal))),
    };
    let link = CORE.with(|slot| {
        slot.try_borrow().ok().and_then(|link| {
            link.as_ref()
                .map(|link| (link.core.clone(), link.runtime.clone()))
        })
    });
    let Some((core, runtime)) = link else {
        let refusal = bodies::refusal(&Failure::NoCore);
        return defer(move |_| ticket.deliver(Err(refusal)));
    };
    runtime.spawn(async move {
        let outcome = match core.query(query).await {
            Ok(Reply {
                revision,
                value: ReplyValue::Catalog(view),
            }) => Ok(projections::page(revision, request, &view)),
            Ok(_) => Err(bodies::refusal(&Failure::NoReply)),
            Err(error) => Err(bodies::refusal(&Failure::Core(error))),
        };
        defer(move |_| ticket.deliver(outcome));
    });
}

/// Исход запроса тела `ticket` с готовым отказом: отказ ядра или отказ хоста до ядра.
fn deliver_request(ticket: Ticket, name: &'static str, outcome: Result<Answer, Refusal>) {
    if let Err(refusal) = &outcome {
        owner::say_err(format_args!(
            "shellio: {name} панели {} отклонена: {refusal}",
            ticket.owner
        ));
    }
    let done = with_window(|owner| {
        owner
            .layout
            .as_ref()
            .and_then(|layout| layout.take_done(ticket))
    })
    .flatten();
    // Вне окна владельца: тело вправе ответить на исход новым запросом.
    if let Some(done) = done {
        done(outcome);
    }
}

/// Исход запроса тела Home `ticket` с готовым отказом: его получает тело, если вид Home жив и
/// запрос у тела последний.
fn deliver_home_request(ticket: HomeRequest, name: &'static str, outcome: Result<Answer, Refusal>) {
    if let Err(refusal) = &outcome {
        owner::say_err(format_args!(
            "shellio: {name} Home ({:?}) отклонена: {refusal}",
            ticket.owner
        ));
    }
    let done = with_window(|owner| {
        owner
            .layout
            .as_ref()
            .and_then(|layout| layout.take_home_done(ticket))
    })
    .flatten();
    if let Some(done) = done {
        done(outcome);
    }
}

/// Отказ ядра на команду интерфейса. `split_needs_panel` деления без `open` открывает выбор
/// «Открыть в новой части» у кнопки (ADR-0009); остальные отказы пишут причину в строку статуса и
/// показывают раскладку модели заново: событий после отказа не будет, а вид мог остаться там, куда
/// его увёл пользователь. Ответ `true` — отказ открыл выбор: действие ещё не исполнено, его
/// исполнит пункт выбора, поэтому записи в кольце квитанций у такого нажатия нет.
fn on_refused(app: &App, sent: &Command, error: &CoreError) -> bool {
    owner::say_err(format_args!("shellio: {} отклонена: {error}", sent.name()));
    // Панель не открылась: её контекст показа не достаётся телу, построенному позже.
    if let Command::PanelOpen { plugin, .. } = sent {
        with_window(|owner| {
            if let Some(layout) = owner.layout.as_mut() {
                layout.drop_reopen(plugin);
            }
        });
    }
    if let Some(panel) = scene::picker_target(sent, error)
        && with_window(|owner| owner.open_picker(panel)) == Some(true)
    {
        return true;
    }
    let text = wrong_axis(sent, error).unwrap_or_else(|| {
        MIRROR.with(|mirror| {
            let mirror = mirror.borrow();
            let state = mirror.as_ref().map(Mirror::state);
            scene::refusal_text(sent, error, |panel| {
                state
                    .and_then(|state| state.panels.get(&panel))
                    .map(|panel| panel.title.to_string())
            })
        })
    });
    with_window(|owner| owner.show_status(Some(&text)));
    refresh_layout(app);
    false
}

/// Сообщение отказа `split_wrong_axis`: зона панели по раскладке окна и действующая клавиша
/// деления её оси из таблицы keymap. `None` — отказ другой или зона не найдена.
fn wrong_axis(sent: &Command, error: &CoreError) -> Option<String> {
    if error.detail_str("reason") != Some("split_wrong_axis") {
        return None;
    }
    let Command::LayoutSplit { panel, .. } = sent else {
        return None;
    };
    let zone = with_window(|owner| {
        let bench = owner.layout.as_ref()?.scene()?.bench.as_ref()?;
        match bench.layout.locate(*panel)? {
            shellio_layout::Location::Part { zone, .. } => Some(zone),
            shellio_layout::Location::Navigator => None,
        }
    })
    .flatten()?;
    let axis = error.detail_str("axis")?;
    let key = KEYMAP.with(|slot| {
        let snapshot = slot.borrow().clone()?;
        snapshot
            .keymap
            .key_for(
                &[Context::Navigation, Context::Global],
                "layout.split",
                Some(&serde_json::json!({ "axis": axis })),
            )
            .map(ToString::to_string)
    });
    Some(scene::wrong_axis_text(zone, key.as_deref()))
}

/// Сколько последних записей держит журнал анимаций `ui.stats`.
const ANIMATION_LOG: usize = 256;

struct OwnerWindow {
    mode: WindowMode,
    menu: MainMenu,
    monitor: Option<LoopMonitor>,
    choice: AppearanceChoice,
    /// Контраст и движение `ui.cell`; `None` — ось без переопределения.
    cell_contrast: Option<Contrast>,
    cell_motion: Option<Motion>,
    /// Поколение отрисовки: растёт с каждой видимой сменой состояния окна.
    generation: Generation,
    /// Поколение первой проекции снимка зеркала: старт процесса считается до отрисовки с ним.
    first_snapshot: Option<u64>,
    /// Старт процесса, однажды наблюдённый.
    startup: Option<Startup>,
    /// Последние проекции зеркала: новое окно получает их сразу.
    projection: Option<Projection>,
    /// Выбор ячейки, который уже получили компоненты галереи.
    applied: ThemeSelection,
    /// Пересоздаваемая часть: окно и дерево галереи.
    window: MainWindow,
    gallery: Option<GalleryUi>,
    /// Раскладка обычного режима; в галерее её нет.
    layout: Option<LayoutUi>,
    /// Строка статуса обычного режима.
    status: Option<StatusLine>,
    /// Окно палитры обычного режима: один вид на всё время окна, показ по состоянию наложения.
    palette: Option<CommandPalette>,
    /// Подсказка which-key обычного режима: один вид, показ по ячейке `WHICH`.
    which: Option<ShellioWhichKey>,
    /// Слой меток `f` обычного режима: один вид, показ по составу открытого наложения.
    hint_layer: Option<HintOverlay>,
    /// Командная строка `:` обычного режима: один вид, показ по открытому наложению.
    cmdline: Option<CommandLine>,
    /// Поповер окна в обоих режимах: один вид, показ по слою поповера маршрутизатора.
    popover: PopoverUi,
    /// Sheet окна в обоих режимах: один вид, показ по слою sheet маршрутизатора.
    sheet: SheetUi,
    /// Маркер признака открытого sheet в акторе у sheet тела панели (ADR-0025, «Замок sheet и
    /// признак открытого sheet»): пока он стоит, смена воркспейса получает отказ `sheet_open`.
    sheet_marker: Option<SheetMarker>,
    /// Плагины пунктов меню «Открыть панель» по порядку пунктов.
    open_rows: Vec<&'static str>,
    /// Размер окна для ядра.
    viewport: ViewportGate,
    /// Смены компонентов, ещё не записанные в журнал: запись получает поколение публикации.
    pending: Vec<(&'static str, Transition)>,
    /// Журнал анимаций `ui.stats`.
    animations: VecDeque<AnimationRecord>,
}

impl OwnerWindow {
    fn bump(&mut self) {
        // Поповер, снятый открытием наложения, возвращает ввод раньше, чем строка `:` его берёт.
        self.sync_popover_view();
        self.sync_sheet_view();
        self.sync_notifications();
        self.sync_workspace_popover();
        self.sync_switcher();
        self.sync_project_picker();
        self.sync_workspace_form();
        self.sync_workbench_form();
        self.sync_catalog_form();
        self.sync_move_sheet();
        // `Esc` захвата и sheet конфликта снимает слой сам: сеанс закрывается здесь же, иначе
        // ждущая запись вернулась бы в закрытый sheet.
        self.sync_keymap_record();
        self.sync_which_view();
        self.sync_hint_view();
        self.sync_cmdline_view();
        self.generation.bump();
        self.publish();
    }

    /// Открывает поповер окна вместо открытого: вид получает ввод окна, слой маршрутизатора — его
    /// строки с действием.
    fn open_popover(&mut self, open: PopoverOpen) {
        let rows = self.popover.open(&self.window, open);
        let keys = self.popover.keys();
        with_router(|router| {
            router.open_popover(rows);
            router.set_popover_keys(keys);
        });
    }

    /// Закрывает поповер окна: слой маршрутизатора снят, вид спрятан, ввод, который ещё у
    /// поповера, возвращён прежнему ответчику. `true` — поповер был открыт.
    fn close_popover(&mut self) -> bool {
        let layer = with_router(|router| router.close_popover())
            .flatten()
            .is_some();
        let closed = self.popover.close();
        if closed == Some(PopoverOwner::Picker) {
            drop_picker();
        }
        closed.is_some() || layer
    }

    /// Открывает sheet окна вместо открытого: вид получает ввод окна, слой маршрутизатора — его
    /// действия. Открытие снимает поповер; модальное наложение закрывает вызывающий до открытия.
    /// Тело, чей sheet заменён другим владельцем, получает закрытие без действия.
    fn open_sheet(&mut self, open: SheetOpen) {
        self.close_popover();
        // Sheet переноса ставит свой замок на набор: признак без набора заменил бы его в акторе.
        let marks = !matches!(open.owner, SheetOwner::Gallery | SheetOwner::Move(_));
        if matches!(open.owner, SheetOwner::Move(_)) {
            unmark_sheet(self.sheet_marker.take());
        }
        let (actions, replaced) = self.sheet.open(&self.window, open);
        with_router(|router| router.open_sheet(actions));
        // Пробный sheet галереи признака не ставит: воркспейсов в галерее нет.
        if marks && self.sheet_marker.is_none() {
            self.sheet_marker = mark_sheet();
        }
        tell_sheet(replaced);
    }

    /// Закрывает sheet окна без действия: слой маршрутизатора снят, вид спрятан, ввод, который ещё
    /// у sheet, возвращён прежнему ответчику, тело-владелец узнаёт о закрытии.
    fn close_sheet(&mut self) {
        self.finish_sheet(Closing::Dismiss);
    }

    /// Закрывает sheet окна по причине `closing`; исход получает тело-владелец.
    fn finish_sheet(&mut self, closing: Closing) {
        with_router(|router| router.close_sheet());
        tell_sheet(self.sheet.close(closing));
        unmark_sheet(self.sheet_marker.take());
    }

    /// Вид sheet следует за слоем маршрутизатора: слой, снятый клавишей, прячет вид.
    fn sync_sheet_view(&mut self) {
        let layer = with_router(|router| router.sheet().is_some()).unwrap_or(false);
        if !layer && self.sheet.is_open() {
            tell_sheet(self.sheet.close(Closing::Dismiss));
            unmark_sheet(self.sheet_marker.take());
        }
    }

    /// Sheet тела живёт, пока тело в показанной рабочей области или на показанном Home: закрытое,
    /// пересобранное или ушедшее тело закрывает его молча, припаркованное — с исходом «закрыт».
    /// Уход окна с Home закрывает вид Home, и его sheet закрывается молча.
    fn sync_sheet_owner(&mut self) {
        self.sync_workspace_form();
        self.sync_catalog_form();
        self.sync_move_sheet();
        self.sync_keymap_record();
        let layout = self.layout.as_ref();
        let holder = match self.sheet.owner() {
            Some(SheetOwner::Panel(body)) => {
                layout.map_or(Holder::Gone, |layout| layout.sheet_holder(body))
            }
            Some(SheetOwner::Home(body)) => {
                layout.map_or(Holder::Gone, |layout| layout.home_sheet_holder(body))
            }
            Some(
                SheetOwner::Gallery
                | SheetOwner::Workspace(_)
                | SheetOwner::Catalog(_)
                | SheetOwner::Move(_)
                | SheetOwner::Restore(_)
                | SheetOwner::Workbench(_)
                | SheetOwner::Keymap(_),
            )
            | None => {
                return;
            }
        };
        match holder {
            Holder::Shown => {}
            Holder::Parked => self.finish_sheet(Closing::Dismiss),
            Holder::Gone => self.finish_sheet(Closing::Gone),
        }
    }

    /// Вид поповера следует за слоем маршрутизатора: снятый слой прячет вид, курсор слоя
    /// ставится строкам. Поповер, который потерял ввод окна, закрывается (правило «Поповер
    /// воркспейса»: немодальный, закрывается при потере фокуса).
    fn sync_popover_view(&mut self) {
        let layer = with_router(|router| router.popover().copied()).flatten();
        match layer {
            Some(layer) if self.popover.is_open() && self.popover.holds_focus() => {
                self.popover.set_cursor(&self.window, layer.cursor);
            }
            Some(_) => {
                self.close_popover();
            }
            None if self.popover.is_open() => {
                self.popover.close();
            }
            None => {}
        }
    }

    /// Уведомление слота строки статуса и строки открытого списка «Уведомления» следуют за потоком
    /// активного воркспейса, пустой список закрывается. Пока в потоке есть уведомления, идут его
    /// часы. `true` — что-то изменилось.
    fn sync_notifications(&mut self) -> bool {
        let Some(status) = &self.status else {
            return false;
        };
        let workspace = MIRROR.with(|mirror| {
            mirror
                .try_borrow()
                .ok()?
                .as_ref()?
                .state()
                .window
                .active_workspace
        });
        let Some((toast, rows, any)) = NOTIFICATIONS.with(|stream| {
            let stream = stream.try_borrow().ok()?;
            let rows = workspace
                .map(|workspace| stream.rows(workspace))
                .unwrap_or_default();
            Some((status_toast(&stream, workspace), rows, !stream.is_empty()))
        }) else {
            return false;
        };
        let mut changed = status.set_toast(toast.as_ref());
        if self.popover.owner() == Some(PopoverOwner::Notifications) {
            if rows.is_empty() {
                changed |= self.close_popover();
            } else if let Some(actions) =
                self.popover.set_rows(&self.window, notification_rows(rows))
            {
                with_router(|router| router.set_popover_rows(actions));
                changed = true;
            }
        }
        if any {
            arm_clock();
        }
        changed
    }

    /// Поповер воркспейса следует за зеркалом: смена активного воркспейса или его удаление
    /// закрывает поповер (его строки относятся к прежнему воркспейсу), иначе строки обновляются на
    /// месте — имена, числа проектов и номера.
    fn sync_workspace_popover(&mut self) {
        let Some(PopoverOwner::Workspace(opened)) = self.popover.owner() else {
            return;
        };
        let lines = MIRROR.with(|mirror| {
            let mirror = mirror.try_borrow().ok()?;
            let state = mirror.as_ref()?.state();
            Some(if state.window.active_workspace == Some(opened) {
                workspace_popover::lines(state, opened, &attention_marks(state)?)
            } else {
                Vec::new()
            })
        });
        match lines {
            None => {}
            Some(lines) if lines.is_empty() => {
                self.close_popover();
            }
            Some(lines) => {
                if self.popover.set_keys(workspace_keys(&lines)) {
                    let keys = self.popover.keys();
                    with_router(|router| router.set_popover_keys(keys));
                }
                if let Some(actions) = self.popover.set_rows(&self.window, workspace_rows(lines)) {
                    with_router(|router| router.set_popover_rows(actions));
                }
            }
        }
    }

    /// Переключатель следует за зеркалом: смена активного воркспейса закрывает его, иначе выбор
    /// приводится к новому составу и строки обновляются на месте.
    fn sync_switcher(&mut self) {
        let Some(PopoverOwner::Switcher(opened)) = self.popover.owner() else {
            SWITCHER.with(|slot| slot.borrow_mut().take());
            return;
        };
        let rows = MIRROR.with(|mirror| {
            let mirror = mirror.try_borrow().ok()?;
            let state = mirror.as_ref()?.state();
            if state.window.active_workspace != Some(opened) {
                return Some(None);
            }
            SWITCHER.with(|slot| {
                let mut slot = slot.try_borrow_mut().ok()?;
                let switcher = slot.as_mut()?;
                switcher.refresh(state);
                Some(Some((
                    switcher_body(state, switcher),
                    switcher_rows(state, switcher),
                )))
            })
        });
        match rows {
            None => {}
            Some(None) => {
                self.close_popover();
                SWITCHER.with(|slot| slot.borrow_mut().take());
            }
            Some(Some((body, rows))) => {
                self.popover.set_switcher(&self.window, body, rows);
            }
        }
    }

    /// Форма новой рабочей области следует за зеркалом и введённым именем: доступность кнопок и
    /// подпись проекта. Проекта формы больше нет — форма закрывается без действия.
    fn sync_workbench_form(&mut self) {
        let Some(SheetOwner::Workbench(project)) = self.sheet.owner() else {
            return;
        };
        let name = self.sheet.form_name().to_owned();
        let view = MIRROR.with(|mirror| {
            let mirror = mirror.try_borrow().ok()?;
            Some(workbench_form::view(
                mirror.as_ref()?.state(),
                project,
                &name,
            ))
        });
        match view {
            None => {}
            Some(None) => self.finish_sheet(Closing::Dismiss),
            Some(Some(view)) => {
                if let Some(actions) = self
                    .sheet
                    .update(&self.window, workbench_content(&view, &name))
                {
                    with_router(|router| router.set_sheet_actions(actions));
                }
            }
        }
    }

    /// Форма воркспейса следует за зеркалом, причинами и введённым именем: доступность кнопок,
    /// номер и примечание. Воркспейса формы «Воркспейс» больше нет — форма закрывается без
    /// действия.
    fn sync_workspace_form(&mut self) {
        let Some(SheetOwner::Workspace(form)) = self.sheet.owner() else {
            return;
        };
        let name = self.sheet.form_name().to_owned();
        let Some(view) = form_view(form, &name) else {
            return;
        };
        match view {
            None => self.finish_sheet(Closing::Dismiss),
            Some(view) => {
                if let Some(actions) = self.sheet.update(&self.window, form_content(&view, &name)) {
                    with_router(|router| router.set_sheet_actions(actions));
                }
            }
        }
    }

    /// Sheet переноса следует за sheet окна и зеркалом. Ячейка, чей sheet уже не открыт любым
    /// путём (`Esc`, действие, замена, закрытие окна), освобождается и снимает замок; воркспейса
    /// источника больше нет — sheet закрывается без действия; иначе состав обновляется на месте.
    fn sync_move_sheet(&mut self) {
        let open = match self.sheet.owner() {
            Some(SheetOwner::Move(generation)) => Some(generation),
            _ => None,
        };
        let stale = MOVE.with(|slot| {
            let mut slot = slot.try_borrow_mut().ok()?;
            let generation = slot.as_ref()?.generation;
            (open != Some(generation)).then(|| slot.take()).flatten()
        });
        if let Some(stale) = stale {
            release_move(stale);
        }
        let Some(generation) = open else {
            return;
        };
        let face = with_mirror_state(|state| {
            let state = state?;
            MOVE.with(|slot| {
                let slot = slot.try_borrow().ok()?;
                let slot = slot.as_ref().filter(|slot| slot.generation == generation)?;
                Some(slot.sheet.face(state))
            })
        });
        match face {
            // Зеркало или ячейка заняты: состав обновит следующий оборот.
            None => {}
            Some(None) => {
                self.finish_sheet(Closing::Dismiss);
                if let Some(slot) = MOVE.with(|slot| slot.borrow_mut().take()) {
                    release_move(slot);
                }
            }
            Some(Some(face)) => {
                let content = catalog_ui::move_content(&face);
                if let Some(actions) = self.sheet.update(&self.window, content) {
                    with_router(|router| router.set_sheet_actions(actions));
                }
            }
        }
    }

    /// Сеанс записи следует за sheet окна и панелью-источником. Сеанс, чей sheet уже не открыт
    /// любым путём (`Esc`, замена другим sheet, закрытие окна), закрывается без изменения; панель,
    /// начавшая запись, ушла из вида или закрыта — sheet закрывается без изменения. Начатая запись
    /// живёт по своим правилам: её исход придёт поздним.
    fn sync_keymap_record(&mut self) {
        let open = matches!(self.sheet.owner(), Some(SheetOwner::Keymap(_)));
        let layout = self.layout.as_ref();
        let gone = RECORDER.with(|slot| {
            let mut recorder = slot.try_borrow_mut().ok()?;
            recorder.surface()?;
            if !open {
                recorder.dismiss();
                return Some(false);
            }
            let origin = recorder.origin()?;
            let shown = layout.is_some_and(|layout| layout.sheet_holder(origin) == Holder::Shown);
            (!shown).then(|| !recorder.panel_gone(origin.panel).is_empty())
        });
        match gone {
            Some(true) => self.finish_sheet(Closing::Dismiss),
            Some(false) => {}
            None => {
                let idle = RECORDER.with(|slot| {
                    slot.try_borrow()
                        .is_ok_and(|recorder| recorder.surface().is_none())
                });
                // Sheet без сеанса не остаётся: клавиши некому было бы отдать.
                if open && idle {
                    self.finish_sheet(Closing::Dismiss);
                }
            }
        }
        if !matches!(self.sheet.owner(), Some(SheetOwner::Keymap(_))) {
            RECORD_SOURCE.with(|slot| {
                if let Ok(mut slot) = slot.try_borrow_mut() {
                    slot.take();
                }
            });
        }
    }

    /// Форма каталога следует за sheet и зеркалом. Ячейка формы, чей sheet уже не открыт любым
    /// путём (`Esc`, действие, замена, закрытие окна), освобождается и отменяет идущий поиск;
    /// воркспейса формы больше нет — форма закрывается без действия; иначе состав обновляется на
    /// месте: строки путей, доступность кнопок, галочки.
    fn sync_catalog_form(&mut self) {
        let open = match self.sheet.owner() {
            Some(SheetOwner::Catalog(generation)) => Some(generation),
            _ => None,
        };
        let stale = CATALOG.with(|slot| {
            let mut slot = slot.try_borrow_mut().ok()?;
            let generation = slot.as_ref()?.generation;
            (open != Some(generation)).then(|| slot.take()).flatten()
        });
        if let Some(stale) = stale {
            forget_catalog(stale);
        }
        if open.is_none() {
            return;
        }
        match catalog_view() {
            // Зеркало или ячейка заняты: состав обновит следующий оборот.
            None => {}
            Some(None) => {
                self.finish_sheet(Closing::Dismiss);
                if let Some(slot) = CATALOG.with(|slot| slot.borrow_mut().take()) {
                    forget_catalog(slot);
                }
            }
            Some(Some(view)) => {
                if let Some(actions) = self.sheet.update(&self.window, catalog_ui::content(&view)) {
                    with_router(|router| router.set_sheet_actions(actions));
                }
            }
        }
    }

    /// Выбор «Проекты в списке» следует за поповером и зеркалом. Поповер выбора, закрытый любым
    /// путём, освобождает выбор и его снимок порядка; смена активного воркспейса закрывает выбор;
    /// иначе галочки строк обновляются по зеркалу на месте, порядок строк — прежней выдачи.
    fn sync_project_picker(&mut self) {
        let opened = self.popover.owner() == Some(PopoverOwner::Picker);
        let shown = PICKER.with(|slot| {
            let slot = slot.try_borrow().ok()?;
            let slot = slot.as_ref()?;
            Some(slot.picker.has_page())
        });
        match shown {
            // Выдача ещё не пришла: поповера ещё нет.
            Some(false) => {}
            Some(true) if !opened => drop_picker(),
            None if opened => {
                self.close_popover();
            }
            None => {}
            Some(true) => match picker_lines() {
                None => {}
                Some(None) => {
                    self.close_popover();
                }
                Some(Some(lines)) => {
                    let body = picker_body(&lines);
                    let cursor = body.cursor;
                    let rows = project_picker::rows(&lines);
                    if let Some(count) = self.popover.set_picker(&self.window, body, rows) {
                        with_router(|router| router.set_popover_list(count, cursor));
                    }
                }
            },
        }
    }

    /// Вид which-key следует за ячейкой `WHICH`: состав, показ и место над строкой статуса. Под
    /// модальным наложением подсказки нет, как в чтении `ui.overlay`.
    fn sync_which_view(&self) {
        let Some(view) = &self.which else {
            return;
        };
        let modal = with_router(|router| router.modal().is_some()).unwrap_or(false);
        let shown = WHICH
            .with(|which| which.borrow().shown.clone())
            .filter(|_| !modal);
        match shown {
            Some(shown) => {
                view.set_state(WhichKeyState {
                    prefix: shown.prefix,
                    title: shown.title.unwrap_or_default(),
                    items: shown
                        .items
                        .into_iter()
                        .map(|item| WhichKeyItem {
                            key: item.key,
                            label: item.label,
                            group: item.group,
                        })
                        .collect(),
                });
                view.show(&self.window);
            }
            None if view.is_shown() => view.hide(),
            None => {}
        }
    }

    /// Слой меток следует за составом открытого наложения: метки, совпавшие с набранной частью,
    /// у кадров своих целей. Без открытых меток слой скрыт.
    fn sync_hint_view(&self) {
        let Some(view) = &self.hint_layer else {
            return;
        };
        let modal = with_router(|router| router.modal().map(|modal| modal.kind)).flatten();
        let state = OVERLAY.with(|state| {
            let state = state.borrow();
            if modal != Some(OverlayKind::Hints) || state.kind != Some(OverlayKind::Hints) {
                return None;
            }
            let (labels, targets) = state.hints.as_ref()?;
            Some(HintOverlayState {
                typed: labels.typed().to_owned(),
                items: labels
                    .visible()
                    .filter_map(|(index, text)| {
                        let target = targets.get(index)?;
                        Some(HintItem {
                            number: index + 1,
                            label: text.to_owned(),
                            target: Frame::new(
                                target.frame.x,
                                target.frame.y,
                                target.frame.width,
                                target.frame.height,
                            ),
                        })
                    })
                    .collect(),
            })
        });
        match state {
            Some(state) => {
                view.set_state(state);
                view.show(&self.window);
            }
            None if view.is_shown() => view.hide(),
            None => {}
        }
    }

    /// Командная строка следует за открытым наложением: открытая строка показана с фокусом в
    /// поле и текстом состава, закрытая скрыта, ввод из её поля отдан окну.
    fn sync_cmdline_view(&self) {
        let Some(view) = &self.cmdline else {
            return;
        };
        let modal = with_router(|router| router.modal().map(|modal| modal.kind)).flatten();
        let open = modal == Some(OverlayKind::Cmdline)
            && OVERLAY.with(|state| state.borrow().kind == Some(OverlayKind::Cmdline));
        if open {
            // Текст состава ставится полю только при показе: дальше источник текста — само поле,
            // а его `Changed` отложен, и эхо на каждом `bump` стёрло бы быстрый набор.
            if !view.is_shown() {
                view.set_text(&OVERLAY.with(|state| state.borrow().text.clone()));
            }
            if !view.show(&self.window) {
                owner::say_err("shellio: поле командной строки не получило фокус");
            }
        } else if view.is_shown() {
            view.hide();
        }
    }

    /// Текущее поколение получают монитор цикла и маркер галереи, смены компонентов уходят в
    /// журнал анимаций с этим поколением.
    fn publish(&mut self) {
        let generation = self.generation.get();
        for (component, transition) in self.pending.drain(..) {
            if self.animations.len() == ANIMATION_LOG {
                self.animations.pop_front();
            }
            self.animations.push_back(AnimationRecord {
                generation,
                component: component.to_owned(),
                path: match transition.path {
                    TransitionPath::Animated => AnimationPath::Animated,
                    TransitionPath::Instant => AnimationPath::Instant,
                },
                added: transition.added,
            });
        }
        if let Some(monitor) = &self.monitor {
            monitor.set_generation(generation);
        }
        if let Some(gallery) = &self.gallery {
            gallery.set_generation(generation);
        }
    }

    /// Компоненты галереи получают действующую ячейку. `false` — она уже применена: отложенный
    /// отклик окна на смену, которую команда применила сама, поколения не прибавляет.
    fn sync_theme(&mut self) -> bool {
        let selection = self.window.selection();
        if selection == self.applied {
            return false;
        }
        self.applied = selection;
        if let Some(gallery) = &self.gallery {
            let transitions = gallery.set_theme(&selection.theme(), selection.motion);
            self.pending.extend(transitions);
        }
        if let Some(layout) = self.layout.as_mut() {
            layout.set_theme(&selection.theme(), selection.motion);
        }
        if let Some(status) = &self.status {
            status.set_theme(&selection.theme());
        }
        if let Some(palette) = &self.palette {
            palette.set_theme(&selection.theme());
        }
        if let Some(which) = &self.which {
            which.set_theme(&selection.theme());
        }
        if let Some(hints) = &self.hint_layer {
            hints.set_theme(&selection.theme());
        }
        if let Some(cmdline) = &self.cmdline {
            cmdline.set_theme(&selection.theme());
        }
        self.popover.set_theme(&selection.theme());
        self.sheet.set_theme(&selection.theme());
        true
    }

    /// Сообщение строки статуса; `None` убирает его.
    fn show_status(&self, message: Option<&str>) {
        if let Some(status) = &self.status {
            if message.is_some() {
                mark_status();
            }
            status.set_message(message);
        }
    }

    /// Сообщение ошибки `keymap.toml` по диагностике действующего снимка: первая запись замещает
    /// подсказки, исправный снимок убирает только своё прежнее сообщение. `fresh` — пришёл новый
    /// снимок: его сообщение показывается заново; иначе — только то, что ещё не показано (снимок
    /// пришёл раньше строки статуса). `true` — строка изменилась.
    fn show_keymap_note(&self, fresh: bool) -> bool {
        let note = KEYMAP.with(|slot| {
            let snapshot = slot.borrow().clone()?;
            snapshot
                .keymap
                .diagnostics()
                .first()
                .map(Diagnostic::message)
        });
        self.show_file_note(&KEYMAP_NOTE, note, fresh)
    }

    /// Сообщение ошибки `settings.toml` по диагностике действующего снимка настроек: то же правило,
    /// что у [`Self::show_keymap_note`] (правило плана «Сообщения строки статуса»).
    fn show_settings_note(&self, fresh: bool) -> bool {
        let note = SETTINGS.with(|slot| {
            let snapshot = slot.borrow().clone()?;
            snapshot
                .diagnostics()
                .first()
                .map(shellio_settings::Diagnostic::message)
        });
        self.show_file_note(&SETTINGS_NOTE, note, fresh)
    }

    /// Новый снимок настроек убирает показанный отказ записи, если строка статуса всё ещё его
    /// показывает. `true` — строка изменилась.
    fn forget_settings_refusal(&self) -> bool {
        let Some(refusal) = SETTINGS_REFUSAL.with(RefCell::take) else {
            return false;
        };
        match &self.status {
            Some(status) if status.message() == refusal => {
                status.set_message(None);
                true
            }
            Some(_) | None => false,
        }
    }

    /// Сообщение файла конфигурации `note` в строке статуса; `last` — ячейка сообщения этого файла,
    /// показанного прошлым снимком. Исправный снимок убирает только своё прежнее сообщение.
    fn show_file_note(
        &self,
        last: &'static std::thread::LocalKey<RefCell<Option<String>>>,
        note: Option<String>,
        fresh: bool,
    ) -> bool {
        let Some(status) = &self.status else {
            return false;
        };
        let shown = status.message();
        let previous = last.with(|slot| slot.replace(note.clone()));
        match note {
            Some(note) if note != shown && (fresh || previous.as_ref() != Some(&note)) => {
                mark_status();
                status.set_message(Some(&note));
                true
            }
            None if previous.is_some_and(|previous| previous == shown) => {
                status.set_message(None);
                true
            }
            Some(_) | None => false,
        }
    }

    /// Плашка режима и набранный префикс строки статуса по маршрутизатору (ADR-0043), which-key по
    /// тому же префиксу. `true` — строка или which-key изменились; занятый маршрутизатор их не
    /// трогает.
    fn show_status_left(&self) -> bool {
        let Some(status) = &self.status else {
            return false;
        };
        let Some(snapshot) = KEYMAP.with(|slot| slot.borrow().clone()) else {
            return false;
        };
        let panel = KEY_PANEL.with(|slot| slot.borrow().clone());
        let Some((mode, pending)) = with_router(|router| {
            let mode = panel
                .as_ref()
                .map_or(Mode::Navigation, |panel| router.mode(&panel.receiver));
            (mode, router.pending().to_vec())
        }) else {
            return false;
        };
        // which-key есть у окна с раскладкой: галерея её не показывает.
        let which = self.layout.is_some() && sync_which_key(&snapshot.keymap, &pending);
        let mode = match mode {
            Mode::Navigation => KeyMode::Navigation,
            Mode::Input => KeyMode::Input,
        };
        status.set_left(mode, &status_prefix(&pending)) || which
    }

    /// Выбор «Открыть в новой части» для панели `panel` по состоянию зеркала; `false` — выбора
    /// нет.
    fn open_picker(&self, panel: shellio_core::PanelId) -> bool {
        let Some(layout) = self.layout.as_ref() else {
            return false;
        };
        MIRROR.with(|mirror| {
            mirror
                .borrow()
                .as_ref()
                .is_some_and(|mirror| layout.open_picker(mirror.state(), panel))
        })
    }

    /// Размер содержимого окна в целых точках.
    fn content_viewport(&self) -> shellio_layout::Viewport {
        let (width, height) = self.window.content_size();
        scene::viewport_of(width, height)
    }

    /// Раскладка по зеркалу и текущему размеру окна, строка статуса под ней, кнопки зон заголовка
    /// и пункты меню «Вид» по сцене.
    fn render_layout(&mut self, app: &App) {
        let viewport = self.content_viewport();
        // Снимки keymap и настроек могли прийти раньше окна или застать его занятым: клавиши
        // кнопок, выбор оформления и сообщения диагностики берутся из них при раскладке.
        self.show_keymap_note(false);
        self.apply_settings();
        self.show_settings_note(false);
        let Some(layout) = self.layout.as_mut() else {
            return;
        };
        // Строки редактора догоняют доставку, которую окно пропустило, как снимок настроек выше.
        let _ = layout.set_keymap_rows(&KEYMAP_ROWS.with(|slot| Rc::clone(&slot.borrow())));
        layout.set_button_keys(strip_keys());
        layout.set_empty_card(empty_card());
        // Доставка признака клавиатуры могла пропустить занятое окно.
        layout.set_keyboard(KEYBOARD.with(Cell::get));
        let visible = self.window.is_visible();
        let mut switched = false;
        let open = MIRROR.with(|mirror| {
            let mirror = mirror.borrow();
            let state = mirror.as_ref().map(Mirror::state);
            let world = mirror
                .as_ref()
                .map(|mirror| (mirror.state(), mirror.revision()));
            CAUSES.with(|causes| {
                layout.render(app, world, causes.borrow().view(), viewport, visible);
            });
            let shown = (
                state.and_then(|state| state.window.active_workspace),
                state.and_then(open_workbench),
            );
            let before = SHOWN.with(|slot| slot.replace(shown));
            // Смена воркспейса из любого входа (клавиша, CLI, запуск, перетаскивание) сбрасывает
            // начатую последовательность и немодальные поповеры (ADR-0010, «Уточнено в P1.7
            // (планирование)», «Режим при смене воркспейса»).
            if before.0 != shown.0 {
                with_router(|router| router.cancel(Cancel::Focus));
                layout.close_popovers();
                switched = true;
            }
            if before.1 != shown.1 && visible {
                restore_input(layout);
            }
            let focus = visible.then(|| layout.key_focus()).flatten();
            let typing = layout.typing_receiver();
            sync_keys(
                focus,
                typing,
                |panel| state.is_none_or(|state| state.panels.contains_key(&panel)),
                |home| layout.home_alive(home),
                shown_in(state),
            );
            if let Some((panels, homes)) = input_receivers() {
                layout.set_input_panels(panels);
                layout.set_home_inputs(&homes);
            }
            state.is_some_and(|state| open_workbench(state).is_some())
        });
        self.menu.set_open_enabled(open);
        if switched {
            self.close_popover();
        }
        self.sync_sheet_owner();
        self.show_status_left();
        self.show_attention();
        let Some(layout) = self.layout.as_ref() else {
            return;
        };
        let Some(scene) = layout.scene() else {
            return;
        };
        if let Some(status) = &self.status {
            let top = scene.area.y + scene.area.height;
            let height = f64::from(viewport.height) - top;
            self.window.place(
                status,
                Frame::new(0.0, top, f64::from(viewport.width), height.max(0.0)),
            );
        }
        let zones = scene.zone_buttons().map(|buttons| {
            (
                buttons.side == shellio_layout::Hideable::Plate,
                [buttons.navigator, buttons.bottom, buttons.side_shown],
            )
        });
        self.window.chrome().set_zones(zones);
        self.menu.set_zones(zones);
    }

    /// Число внимания других воркспейсов на кнопке воркспейса: из причин окна и зеркала при
    /// включённой настройке, без зеркала числа нет. Занятое зеркало или кэш причин число не
    /// меняют.
    fn show_attention(&self) {
        let total = MIRROR.with(|mirror| {
            let mirror = mirror.try_borrow().ok()?;
            match mirror.as_ref() {
                Some(mirror) => {
                    attention_marks(mirror.state()).map(|marks| attention::total(&marks))
                }
                None => Some(0),
            }
        });
        if let Some(total) = total {
            self.window.chrome().set_attention(total);
        }
    }

    /// Переопределения окна: выбор оформления и оси галереи.
    fn overrides(&self) -> Overrides {
        let mut overrides = Overrides {
            choice: theme_choice(self.choice),
            cell_contrast: self.cell_contrast,
            cell_motion: self.cell_motion,
            ..Overrides::default()
        };
        if let Some(gallery) = &self.gallery {
            let state = gallery.model().state();
            overrides.gallery_appearance = state.appearance;
            overrides.gallery_contrast = state.contrast;
            overrides.gallery_motion = state.motion;
        }
        overrides
    }

    /// Выбор оформления и проекция значений настроек телам панелей из действующего снимка
    /// настроек: единственный путь смены выбора. `true` — выбор сменился.
    fn apply_settings(&mut self) -> bool {
        let Some(snapshot) = SETTINGS.with(|slot| slot.borrow().clone()) else {
            return false;
        };
        if let Some(layout) = self.layout.as_mut() {
            layout.set_settings(projections::settings(&snapshot));
        }
        let choice = choice_of_theme(snapshot.theme());
        if choice == self.choice {
            return false;
        }
        self.set_choice(choice);
        true
    }

    fn set_choice(&mut self, choice: AppearanceChoice) {
        self.choice = choice;
        let theme = theme_choice(choice);
        self.window.set_overrides(self.overrides());
        self.window.chrome().set_choice(theme);
        self.menu.set_appearance(theme);
        self.sync_theme();
        self.bump();
    }

    /// `ui.cell`: названная ось получает переопределение или теряет его, пропущенная не меняется.
    /// Поколение растёт на каждом запросе: сценарий ждёт его по `ui.window`.
    fn set_cell(&mut self, contrast: Option<CellContrast>, motion: Option<CellMotion>) -> UiReply {
        if let Some(contrast) = contrast {
            self.cell_contrast = contrast.value().map(|value| match value {
                shellio_control::Contrast::Normal => Contrast::Normal,
                shellio_control::Contrast::Increased => Contrast::Increased,
            });
        }
        if let Some(motion) = motion {
            self.cell_motion = motion.value().map(|value| match value {
                shellio_control::Motion::Normal => Motion::Normal,
                shellio_control::Motion::Reduced => Motion::Reduced,
            });
        }
        self.window.set_overrides(self.overrides());
        self.sync_theme();
        self.bump();
        let (lightness, contrast, motion) = self.axes();
        UiReply::Cell(CellView {
            pid: std::process::id(),
            lightness,
            contrast,
            motion,
            generation: self.generation.get(),
        })
    }

    /// `ui.window.size`: окно получает размер в точках, раскладка встаёт по нему до ответа.
    /// Поколение растёт на каждом запросе: сценарий ждёт его по `ui.window`.
    fn set_window_size(
        &mut self,
        app: &App,
        command: &'static str,
        width: u32,
        height: u32,
    ) -> UiReply {
        self.window.set_size(f64::from(width), f64::from(height));
        self.render_layout(app);
        self.bump();
        UiReply::Accepted(Accepted {
            command: command.to_owned(),
            pid: std::process::id(),
            generation: self.generation.get(),
        })
    }

    /// Оси окна с источниками.
    fn axes(
        &self,
    ) -> (
        Axis<shellio_control::Lightness>,
        Axis<shellio_control::Contrast>,
        Axis<shellio_control::Motion>,
    ) {
        let selection = self.window.selection();
        let cell = selection.cell;
        (
            Axis {
                value: match cell.cell.appearance {
                    Appearance::Light => shellio_control::Lightness::Light,
                    Appearance::Dark => shellio_control::Lightness::Dark,
                },
                source: source(cell.appearance_source),
            },
            Axis {
                value: match cell.cell.contrast {
                    Contrast::Normal => shellio_control::Contrast::Normal,
                    Contrast::Increased => shellio_control::Contrast::Increased,
                },
                source: source(cell.contrast_source),
            },
            Axis {
                value: match selection.motion {
                    Motion::Normal => shellio_control::Motion::Normal,
                    Motion::Reduced => shellio_control::Motion::Reduced,
                },
                source: source(selection.motion_source),
            },
        )
    }

    /// Проекции зеркала: имя воркспейса в заголовке и системный заголовок окна.
    fn project(&mut self, projection: Projection) {
        self.show_projection(&projection);
        self.projection = Some(projection);
        self.bump();
        self.first_snapshot.get_or_insert(self.generation.get());
    }

    fn show_projection(&self, projection: &Projection) {
        self.window.set_title(projection.title.as_deref());
        self.window
            .chrome()
            .set_workspace(projection.workspace.as_deref());
    }

    /// Служебная команда галереи. Эффект исполняется в этом же обороте главного потока, поэтому
    /// маркер поколения из ответа появляется в том же проходе отображения, что и состояние.
    fn gallery_command(
        &mut self,
        app: &App,
        command: GalleryCommand,
    ) -> Result<UiReply, UiRefusal> {
        gallery::admit(self.mode)?;
        let Some(gallery) = self.gallery.as_mut() else {
            return Err(UiRefusal::NoUi);
        };
        let effect = gallery.model_mut().apply(command, &mut self.generation);
        let generation = self.generation.get();
        match effect {
            Effect::Theme => self.window.set_overrides(self.overrides()),
            Effect::Focus(focus) => gallery.focus(&self.window, focus),
            Effect::OpenMenu => gallery.open_menu(),
            Effect::Rebuild => {
                gallery.rebuild(app, &self.window, generation);
                self.close_popover();
                self.close_sheet();
            }
            Effect::RecreateWindow => self.recreate_window(app),
            Effect::Place(screen) => {
                let moved = usize::try_from(screen)
                    .is_ok_and(|screen| self.window.move_to_screen(app, screen));
                if !moved {
                    owner::say_err(format_args!(
                        "shellio: экрана {screen} нет, окно галереи осталось на месте"
                    ));
                }
            }
            Effect::Reset => {
                // Сброс со страницы «Калибровка» возвращает сцену компонентов новым деревом.
                if gallery.built_page() != Some(gallery.model().state().page) {
                    gallery.rebuild(app, &self.window, generation);
                }
                self.close_popover();
                self.close_sheet();
                self.window.set_overrides(self.overrides());
                let motion = self.window.selection().motion;
                if let Some(gallery) = &self.gallery {
                    let transitions = gallery.reset_view(&self.window, motion);
                    self.pending.extend(transitions);
                }
            }
            Effect::Tabs(strip) => {
                let transition = gallery.show_tabs(strip);
                self.pending.extend(transition);
            }
            Effect::List => gallery.show_list(),
            Effect::ListScroll(row) => gallery.scroll_list(row),
            Effect::ListTicks => gallery.apply_list_ticks(),
            Effect::Tree => gallery.show_tree(),
            Effect::Page => {}
            Effect::InputReset => INPUT_SINK.with(|sink| sink.borrow_mut().reset()),
            Effect::Sheet => self.open_sheet(gallery_ui::sheet_open()),
            Effect::Popover => self.open_popover(gallery_ui::popover_open()),
        }
        self.sync_theme();
        self.publish();
        Ok(UiReply::Accepted(Accepted {
            command: command.name().to_owned(),
            pid: std::process::id(),
            generation: self.generation.get(),
        }))
    }

    /// Закрывает и отпускает окно вместе с деревом галереи и строит новые. Видимость, ячейка,
    /// движение и проекции зеркала переходят в новое окно.
    fn recreate_window(&mut self, app: &App) {
        let visible = self.window.is_visible();
        self.close_popover();
        self.close_sheet();
        if let Some(gallery) = self.gallery.as_mut() {
            gallery.retire_with_window(&self.window);
        }
        let old = std::mem::replace(&mut self.window, new_window(app));
        drop(old);
        self.window.set_overrides(self.overrides());
        self.window.chrome().set_choice(theme_choice(self.choice));
        if let Some(projection) = &self.projection {
            self.show_projection(projection);
        }
        let generation = self.generation.get();
        if let Some(gallery) = self.gallery.as_mut() {
            gallery.build(app, &self.window, generation);
        }
        // Новое дерево строится уже в ячейке нового окна.
        self.applied = self.window.selection();
        if visible {
            self.window.show();
        }
    }

    /// Чтение `gallery.input.journal`: журнал нынешнего приёмника и его режим по маршрутизатору.
    fn input_journal(&self) -> Result<UiReply, UiRefusal> {
        gallery::admit(self.mode)?;
        let (receiver, events) = INPUT_SINK.with(|sink| {
            let sink = sink.borrow();
            let events = sink.journal().map(input_event).collect();
            (ModeReceiver::GalleryInput(sink.generation()), events)
        });
        let mode = with_router(|router| router.mode(&receiver)).unwrap_or(Mode::Navigation);
        Ok(UiReply::InputJournal(InputJournalView {
            pid: std::process::id(),
            receiver,
            mode: wire_panel_mode(mode),
            events,
        }))
    }

    fn gallery_intent(&mut self, intent: &Intent) {
        if let Some(gallery) = self.gallery.as_mut() {
            match gallery.model_mut().intent(intent, &mut self.generation) {
                Some(Changed::Tabs(strip)) => {
                    let transition = gallery.show_tabs(strip);
                    self.pending.extend(transition);
                }
                Some(Changed::List) => gallery.show_list(),
                Some(Changed::Tree) => gallery.show_tree(),
                None => {}
            }
            self.publish();
        }
    }

    fn gallery_view(&self) -> Option<GalleryView> {
        let gallery = self.gallery.as_ref()?;
        let model = gallery.model();
        let state = model.state();
        Some(GalleryView {
            tree: gallery.tree_number().unwrap_or(model.tree()),
            window: model.window(),
            appearance: state.appearance.map(|value| match value {
                Appearance::Light => shellio_control::Lightness::Light,
                Appearance::Dark => shellio_control::Lightness::Dark,
            }),
            contrast: state.contrast.map(|value| match value {
                Contrast::Normal => shellio_control::Contrast::Normal,
                Contrast::Increased => shellio_control::Contrast::Increased,
            }),
            motion: state.motion.map(|value| match value {
                Motion::Normal => shellio_control::Motion::Normal,
                Motion::Reduced => shellio_control::Motion::Reduced,
            }),
            focus: state.focus,
            screen: state.screen,
            intents: state.intents.iter().cloned().collect(),
        })
    }

    fn window_view(&self, app: &App, mirror_revision: Option<u64>) -> WindowView {
        let facts = self.window.facts(app);
        let (lightness, contrast, motion) = self.axes();
        let screen = facts.screen;
        let main = OwnedWindowView {
            role: OwnedWindowRole::Main,
            window_number: facts.number,
            frame: rect(facts.frame),
            backing_scale_factor: facts.backing_scale_factor,
            visible: facts.visible,
            key: facts.key,
            screen: screen.and_then(|index| u32::try_from(index).ok()),
        };
        let palette = self.palette.as_ref().map(|palette| {
            let palette = palette.window_facts();
            OwnedWindowView {
                role: OwnedWindowRole::Palette,
                window_number: palette.number,
                frame: rect(palette.frame),
                backing_scale_factor: palette.backing_scale_factor,
                visible: palette.visible,
                key: palette.key,
                screen: palette.screen.and_then(|index| u32::try_from(index).ok()),
            }
        });
        WindowView {
            pid: std::process::id(),
            mode: wire_mode(self.mode),
            window_number: facts.number,
            frame: rect(facts.frame),
            backing_scale_factor: facts.backing_scale_factor,
            visible: facts.visible,
            key: facts.key,
            color_space: ColorSpaceView {
                name: facts.color_space,
                srgb: facts.color_space_srgb,
            },
            title: facts.title,
            appearance_choice: self.choice,
            lightness,
            contrast,
            motion,
            screen: screen.and_then(|index| u32::try_from(index).ok()),
            maximum_frames_per_second: screen
                .and_then(|index| facts.screens.get(index))
                .map(|screen| screen.maximum_frames_per_second),
            screens: facts
                .screens
                .into_iter()
                .enumerate()
                .map(|(index, screen)| ScreenView {
                    index: u32::try_from(index).unwrap_or(u32::MAX),
                    name: screen.name,
                    frame: rect(screen.frame),
                    backing_scale_factor: screen.backing_scale_factor,
                    maximum_frames_per_second: screen.maximum_frames_per_second,
                })
                .collect(),
            mirror_revision,
            generation: self.generation.get(),
            windows: std::iter::once(main).chain(palette).collect(),
            sheet: sheet_view(),
            cross_attention: cross_attention(),
        }
    }

    fn inspect_view(&self) -> InspectView {
        let inspection = self.window.inspect();
        let (width, height) = inspection.content;
        let gallery_nodes = self.gallery.as_ref().map(GalleryUi::inspect);
        let layout_nodes = self.layout.as_ref().map(LayoutUi::inspect);
        let status_nodes = self
            .status
            .as_ref()
            .map(|status| status.inspect(STATUS_ID, None))
            .map(|nodes| nodes.into_iter().map(status_keyed).collect::<Vec<_>>());
        let palette_nodes = self
            .palette
            .as_ref()
            .filter(|palette| palette.is_open())
            .map(|palette| palette.inspect(&self.window));
        let which_nodes = self.which.as_ref().map(ShellioWhichKey::inspect);
        let hint_nodes = self.hint_layer.as_ref().map(HintOverlay::inspect);
        let cmdline_nodes = self.cmdline.as_ref().map(CommandLine::inspect);
        let popover_nodes = self.popover.inspect();
        let sheet_nodes = self.sheet.inspect();
        InspectView {
            window_number: self.window.number(),
            content: Size { width, height },
            generation: self.generation.get(),
            components: inspection
                .nodes
                .into_iter()
                .chain(gallery_nodes.into_iter().flatten())
                .chain(status_nodes.into_iter().flatten())
                .chain(palette_nodes.into_iter().flatten())
                .chain(which_nodes.into_iter().flatten())
                .chain(hint_nodes.into_iter().flatten())
                .chain(cmdline_nodes.into_iter().flatten())
                .chain(popover_nodes)
                .chain(sheet_nodes)
                .map(component)
                .chain(layout_nodes.into_iter().flatten())
                .collect(),
            materials: inspection
                .materials
                .into_iter()
                .map(|material| MaterialView {
                    class: material.class,
                    visible: material.visible,
                    own: material.own,
                })
                .collect(),
            gallery: self.gallery_view(),
        }
    }

    fn stats_view(&mut self) -> StatsView {
        if self.startup.is_none()
            && let (Some(monitor), Some(generation)) = (&self.monitor, self.first_snapshot)
        {
            self.startup = self.window.startup(monitor, generation);
        }
        StatsView {
            pid: std::process::id(),
            generation: self.generation.get(),
            instances: instance_counts()
                .into_iter()
                .map(|count| InstanceView {
                    kind: match count.kind {
                        CountKind::Class => InstanceKind::Class,
                        CountKind::Owner => InstanceKind::Owner,
                    },
                    name: count.name.to_owned(),
                    created: count.created,
                    released: count.released,
                    live: count.live(),
                })
                .collect(),
            late_callbacks: late_callbacks()
                .into_iter()
                .map(|late| LateCallbackView {
                    site: late.site.to_owned(),
                    count: late.count,
                })
                .collect(),
            run_loop: self.monitor.as_ref().map(|monitor| {
                let stats = monitor.stats();
                let loops = stats.iterations;
                RunLoopView {
                    iterations: loops.iterations,
                    wakeups: loops.wakeups,
                    unpaired: loops.unpaired,
                    display_passes: loops.display_passes,
                    over_budget: loops.over_budget,
                    max_ms: loops.max_ms,
                    p95_ms: loops.p95_ms,
                    window: u64::try_from(loops.window).unwrap_or(u64::MAX),
                    draws: stats.draws,
                }
            }),
            startup: self.startup.map(|startup| StartupView {
                first_draw_ms: startup.first_draw_ms,
                key_ms: startup.key_ms,
                key_draw_ms: startup.key_draw_ms,
            }),
            animations: self.animations.iter().cloned().collect(),
            row_views: self
                .gallery
                .as_ref()
                .map(GalleryUi::row_views)
                .unwrap_or_default(),
            gallery_trees: self
                .gallery
                .as_ref()
                .map(GalleryUi::retired_trees)
                .unwrap_or_default(),
            bodies_built: self
                .layout
                .as_ref()
                .map(LayoutUi::bodies_built)
                .unwrap_or_default()
                .into_iter()
                .map(|(panel, built)| BodiesBuiltView { panel, built })
                .collect(),
            key_latency: self
                .gallery
                .as_ref()
                .and_then(|gallery| gallery.key_latency(self.monitor.as_ref())),
            palette_latency: palette_latency_view(self.monitor.as_ref()),
        }
    }

    /// `ui.latency`: новая серия измерителя палитры; такты окна идут, только если `ticks`.
    fn reset_latency(&self, ticks: bool) {
        let link = ticks.then(|| {
            DisplayTicks::start(&self.window, |at| {
                LATENCY.with(|series| {
                    if let Ok(mut series) = series.try_borrow_mut() {
                        series.meter.tick(at);
                    }
                });
            })
        });
        LATENCY.with(|series| {
            let mut series = series.borrow_mut();
            // Прежний display link снимается до новой серии.
            series.link = None;
            series.meter.reset(ticks);
            series.armed = true;
            series.link = link;
        });
    }

    fn accepted(&self, command: UiCommand) -> UiReply {
        self.accepted_named(command.name())
    }

    fn accepted_named(&self, command: &str) -> UiReply {
        UiReply::Accepted(Accepted {
            command: command.to_owned(),
            pid: std::process::id(),
            generation: self.generation.get(),
        })
    }
}

fn rect(frame: Frame) -> Rect {
    Rect {
        x: frame.x,
        y: frame.y,
        width: frame.width,
        height: frame.height,
    }
}

fn wire_mode(mode: WindowMode) -> shellio_control::WindowMode {
    match mode {
        WindowMode::Normal => shellio_control::WindowMode::Normal,
        WindowMode::Gallery => shellio_control::WindowMode::Gallery,
    }
}

fn source(source: Source) -> AxisSource {
    match source {
        Source::System => AxisSource::System,
        Source::Choice => AxisSource::UiAppearance,
        Source::Gallery => AxisSource::Gallery,
        Source::Override => AxisSource::Override,
    }
}

fn chrome_view(state: ChromeState) -> ChromeView {
    ChromeView {
        workspace_text: state.workspace_text().to_owned(),
        workspace: state.workspace,
        appearance_choice: core_choice(state.choice),
        workspace_menu: state.workspace_menu,
        zones: state.zones,
        attention: state.attention,
    }
}

fn text_field_view(state: TextFieldState, editing: bool) -> TextFieldView {
    TextFieldView {
        value: state.value,
        placeholder: state.placeholder,
        editable: state.editable,
        editing,
    }
}

fn menu_items(entries: Vec<MenuEntry>) -> Vec<MenuItemView> {
    entries
        .into_iter()
        .map(|entry| match entry {
            MenuEntry::Item(item) => MenuItemView {
                id: item.id,
                separator: false,
                title: item.title,
                key: item.key.as_ref().map(shellio_appkit::MenuKey::chord),
                enabled: item.enabled,
                checked: item.checked,
                submenu: item.submenu.map(menu_items),
            },
            MenuEntry::Separator { id } => MenuItemView {
                id,
                separator: true,
                title: String::new(),
                key: None,
                enabled: false,
                checked: false,
                submenu: None,
            },
        })
        .collect()
}

fn menu_view(state: MenuState) -> MenuView {
    MenuView {
        open: state.open,
        highlighted: state.highlighted,
        items: menu_items(state.entries),
    }
}

fn component_state(state: NodeState) -> ComponentState {
    match state {
        NodeState::Chrome(state) => ComponentState::Chrome(chrome_view(state)),
        NodeState::TextField { state, editing } => {
            ComponentState::TextField(text_field_view(state, editing))
        }
        NodeState::Menu(state) => ComponentState::Menu(menu_view(state)),
        NodeState::TabStrip(facts) => ComponentState::TabStrip(Box::new(tab_strip_view(*facts))),
        NodeState::VirtualList(facts) => {
            ComponentState::VirtualList(Box::new(virtual_list_view(*facts)))
        }
        NodeState::TreeList(facts) => ComponentState::TreeList(Box::new(tree_list_view(*facts))),
    }
}

fn tree_list_view(facts: TreeListFacts) -> TreeListView {
    let wide = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
    TreeListView {
        label: facts.label,
        count: wide(facts.count),
        nodes: wide(facts.nodes),
        selected: facts.selected,
        expanded: facts.expanded,
        offset: facts.offset,
        max_offset: facts.max_offset,
        keyboard_focus: facts.keyboard_focus,
        row_views_created: facts.row_views_created,
        cell_views_created: facts.cell_views_created,
        visible: facts
            .visible
            .into_iter()
            .map(|row| TreeRowView {
                index: wide(row.index),
                id: row.id,
                text: row.text,
                level: wide(row.level),
                expandable: row.expandable,
                expanded: row.expanded,
            })
            .collect(),
    }
}

fn virtual_list_view(facts: VirtualListFacts) -> VirtualListView {
    let wide = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
    VirtualListView {
        label: facts.label,
        count: wide(facts.count),
        selected: facts.selected,
        offset: facts.offset,
        max_offset: facts.max_offset,
        keyboard_focus: facts.keyboard_focus,
        row_views_created: facts.row_views_created,
        cell_views_created: facts.cell_views_created,
        visible: facts
            .visible
            .into_iter()
            .map(|row| ListRowView {
                index: wide(row.index),
                id: row.id,
                text: row.text,
            })
            .collect(),
    }
}

fn tab_strip_view(facts: TabStripFacts) -> TabStripView {
    let state = facts.state;
    let presentation = state.presentation;
    let tabs = state
        .tabs
        .iter()
        .map(|tab| {
            let seen = facts.tabs.iter().find(|seen| seen.id == tab.id);
            TabItemView {
                id: tab.id.clone(),
                title: tab.title.clone(),
                kind: tab.kind.clone(),
                status: match tab.status {
                    TabStatus::None => TabStatusView::None,
                    TabStatus::Running => TabStatusView::Running,
                    TabStatus::Waiting => TabStatusView::Waiting,
                    TabStatus::Error => TabStatusView::Error,
                    TabStatus::Done => TabStatusView::Done,
                    TabStatus::Idle => TabStatusView::Idle,
                    TabStatus::Exited => TabStatusView::Exited,
                },
                icon: seen
                    .is_some_and(|seen| seen.icon_shown)
                    .then(|| tab.icon.clone()),
                close_visible: seen.is_some_and(|seen| seen.close_visible),
                fully_visible: seen.is_some_and(|seen| seen.fully_visible),
            }
        })
        .collect();
    TabStripView {
        label: state.label.clone(),
        zone: match presentation.zone {
            ZoneSide::Side => TabZone::Side,
            ZoneSide::Center => TabZone::Center,
            ZoneSide::Bottom => TabZone::Bottom,
        },
        axis: match presentation.axis() {
            SplitAxis::Columns => TabAxis::Columns,
            SplitAxis::Rows => TabAxis::Rows,
        },
        navigator: presentation.navigator,
        zoomed: presentation.zoomed,
        focused: state.focused,
        keyboard_focus: facts.keyboard_focus,
        regime: facts.regime.map(|regime| match regime {
            Regime::Visible => TabRegime::Visible,
            Regime::InMenu => TabRegime::InMenu,
            Regime::Scroll => TabRegime::Scroll,
        }),
        selected: state.selected.clone(),
        payload: state.payload.clone(),
        payload_visible: facts.payload_visible,
        offset: facts.offset,
        max_offset: facts.max_offset,
        tabs,
        buttons: facts
            .buttons
            .into_iter()
            .map(|button| StripButtonView {
                id: button.button.id().to_owned(),
                label: button.button.label().to_owned(),
                symbol: button.symbol.to_owned(),
                hint: button.hint,
                help: button.help,
            })
            .collect(),
    }
}

/// Имя узла строки статуса окна в `ui.inspect`.
const STATUS_ID: &str = "status";
/// Имя узла слота сообщения строки статуса.
const STATUS_MESSAGE_ID: &str = "status.message";

/// Ключ сверки узла строки статуса окна: строка — корень поверхности, слот сообщения входит в
/// сверку только с показанным текстом.
fn status_keyed(node: InspectNode) -> InspectNode {
    if node.id == STATUS_ID {
        return node.with_root_ck(shellio_appkit::ck::STATUS);
    }
    // Плашка режима и значки набранного префикса приходят со своими ключами.
    if node.ck.is_some() || node.id != STATUS_MESSAGE_ID {
        return node;
    }
    let shown = node.facts.visible
        && node
            .facts
            .label
            .as_deref()
            .is_some_and(|text| !text.is_empty());
    if shown {
        node.with_ck(shellio_appkit::ck::STATUS_MESSAGE)
    } else {
        node
    }
}

fn wire_rgba(color: shellio_appkit::Rgba) -> shellio_control::Rgba {
    shellio_control::Rgba {
        r: color.r,
        g: color.g,
        b: color.b,
        a: color.a,
    }
}

/// Свойства вида в кадре `ui.inspect`: поля названы как у элемента паспорта.
fn style_view(style: shellio_appkit::Style) -> shellio_control::StyleView {
    shellio_control::StyleView {
        font: style.font.map(|font| shellio_control::FontView {
            family: font.family,
            face: font.face,
            weight: font.weight,
            size: font.size,
            file: font.file,
        }),
        line_height: style.line_height,
        letter_spacing: style.letter_spacing,
        color: style.color.map(wire_rgba),
        fill: style.fill.map(wire_rgba),
        line_color: style.line_color.map(wire_rgba),
        line_width: style.line_width,
        line_sides: style
            .line_sides
            .into_iter()
            .map(|side| match side {
                shellio_appkit::Side::Top => shellio_control::LineSide::Top,
                shellio_appkit::Side::Right => shellio_control::LineSide::Right,
                shellio_appkit::Side::Bottom => shellio_control::LineSide::Bottom,
                shellio_appkit::Side::Left => shellio_control::LineSide::Left,
            })
            .collect(),
        radius: style.radius,
        padding: style.padding.map(|padding| shellio_control::InsetsView {
            top: padding.top,
            right: padding.right,
            bottom: padding.bottom,
            left: padding.left,
        }),
        shadow: style
            .shadow
            .into_iter()
            .map(|shadow| shellio_control::ShadowView {
                color: wire_rgba(shadow.color),
                x: shadow.x,
                y: shadow.y,
                blur: shadow.blur,
                spread: shadow.spread,
                inset: shadow.inset,
            })
            .collect(),
        icon: style.icon.map(|icon| shellio_control::IconView {
            name: icon.name,
            size: icon.size,
        }),
    }
}

pub(crate) fn component(node: InspectNode) -> ComponentView {
    let facts = node.facts;
    ComponentView {
        id: node.id,
        class: node.class.to_owned(),
        object: node.object,
        parent: node.parent,
        ck: node.ck,
        frame: rect(facts.frame),
        visible: facts.visible,
        first_responder: facts.first_responder,
        enabled: facts.enabled,
        role: facts.role,
        label: facts.label,
        help: facts.help,
        selected: facts.selected,
        expanded: facts.expanded,
        animation_keys: facts.animation_keys,
        style: node.style.map(style_view),
        truncated: node.truncated,
        state: node.state.map(component_state),
    }
}

/// Проекции зеркала для окна.
#[derive(Clone)]
struct Projection {
    workspace: Option<String>,
    title: Option<String>,
}

impl Projection {
    fn of(mirror: &Mirror) -> Projection {
        Projection {
            workspace: mirror.workspace_name().map(|name| name.as_str().to_owned()),
            title: mirror.window_title(),
        }
    }
}

/// Работа с окном владельца, если оно есть. Повторный вход не паникует: работа пропускается со
/// строкой в stderr.
fn with_window<R>(work: impl FnOnce(&mut OwnerWindow) -> R) -> Option<R> {
    WINDOW.with(|slot| match slot.try_borrow_mut() {
        Ok(mut window) => window.as_deref_mut().map(work),
        Err(_) => {
            owner::say_err("shellio: окно владельца занято, повторный вход пропущен");
            None
        }
    })
}

/// Отложить работу на следующий оборот очереди главного потока.
fn defer(work: impl FnOnce(&App) + Send + 'static) {
    MainThread::new().exec(work);
}

/// Создаёт окно владельца в режиме `mode`, не показывая его, ставит главное меню и монитор
/// цикла. Повторный вызов ничего не создаёт. Возвращает `windowNumber`.
pub fn create(app: &App, mode: WindowMode) -> i64 {
    if let Some(number) = with_window(|owner| owner.window.number()) {
        return number;
    }
    let window = new_window(app);
    // Без верного списка плагинов владелец не запустится и скажет причину сам: меню до его отказа
    // хватает пустого списка.
    let rows = plugins::shared_registry()
        .map(|registry| scene::open_rows(&registry))
        .unwrap_or_default();
    let menu = MainMenu::install(
        app,
        rows.iter()
            .map(|row| PanelRow {
                id: row.plugin.to_owned(),
                title: row.title.to_owned(),
                settings: row.plugin == plugins::SETTINGS_PLUGIN,
            })
            .collect(),
        |action| {
            defer(move |app| match command_of(action) {
                Some(command) => handle(app, command, Some(ReceiptSource::Menu)),
                None => match action {
                    MenuAction::OpenPanel(row) => on_open_panel(app, row),
                    MenuAction::Quit
                    | MenuAction::CloseWindow
                    | MenuAction::Appearance(_)
                    | MenuAction::Zone(_) => {}
                },
            });
        },
    );
    // Снимок keymap мог прийти раньше окна: эквиваленты пунктов берутся из него сразу.
    let open_rows: Vec<&'static str> = rows.iter().map(|row| row.plugin).collect();
    menu.set_keys(menu_keys(&open_rows));
    let monitor = match LoopMonitor::install(app) {
        Ok(monitor) => Some(monitor),
        Err(error) => {
            owner::say_err(format_args!("shellio: монитор цикла не поставлен: {error}"));
            None
        }
    };
    let number = window.number();
    let gallery = match mode {
        WindowMode::Gallery => Some(GalleryUi::new(
            app,
            &window,
            0,
            |intent| {
                defer(move |_| {
                    with_window(|owner| owner.gallery_intent(&intent));
                });
            },
            InputHooks {
                generation: Box::new(sink_generation),
                event: std::rc::Rc::new(on_sink_event),
                retired: Box::new(on_sink_retired),
            },
        )),
        WindowMode::Normal => None,
    };
    let layout = match mode {
        WindowMode::Normal => Some(LayoutUi::new(
            app,
            &window,
            |split, drag| defer(move |app| on_drag(app, split, drag)),
            |action| defer(move |app| on_panel(app, action)),
            BodyLinks {
                request: Rc::new(send_request),
                page: Rc::new(send_page),
                home_request: Rc::new(send_home_request),
                home_page: Rc::new(send_home_page),
                home_focus: Rc::new(|part| defer(move |app| focus_home_part(app, part))),
                home_sheet: Rc::new(|body, content| {
                    defer(move |_| open_home_sheet(body, content));
                }),
                sheet: Rc::new(|body, content| defer(move |_| open_body_sheet(body, content))),
                home_filter: Rc::new(|view, part, intent| {
                    defer(move |_| on_home_filter_row(view, part, intent));
                }),
            },
            |panel, intent| defer(move |_| on_filter_row(panel, intent)),
        )),
        WindowMode::Gallery => None,
    };
    let status = match mode {
        WindowMode::Normal => {
            let status = StatusLine::with_mode(app, &window.selection().theme());
            // Плашка режима — кнопка `mode.toggle`: тот же обработчик, что у клавиши и CLI.
            status.on_mode(|| {
                defer(|app| {
                    handle(
                        app,
                        UiCommand::Mode(ModeAction::Toggle),
                        Some(ReceiptSource::Button),
                    );
                });
            });
            // Кнопка действия уведомления — тот же `notification.run`, что строка списка и CLI.
            status.on_toast_action(|id| {
                defer(move |_| {
                    notification_run(NotificationId(id), Some(ReceiptSource::Button));
                });
            });
            // Счётчик `+N` — действие `notifications.open`, как клавиша и CLI.
            status.on_toast_more(|| {
                defer(|app| {
                    handle(
                        app,
                        UiCommand::NotificationsOpen,
                        Some(ReceiptSource::Button),
                    );
                });
            });
            Some(status)
        }
        WindowMode::Gallery => None,
    };
    let palette = match mode {
        WindowMode::Normal => Some(CommandPalette::new(
            app,
            &window.selection().theme(),
            |intent| defer(move |app| on_palette_intent(app, intent)),
        )),
        WindowMode::Gallery => None,
    };
    let which = match mode {
        WindowMode::Normal => Some(ShellioWhichKey::new(app, &window.selection().theme())),
        WindowMode::Gallery => None,
    };
    let hint_layer = match mode {
        WindowMode::Normal => Some(HintOverlay::new(app, &window.selection().theme())),
        WindowMode::Gallery => None,
    };
    let cmdline = match mode {
        WindowMode::Normal => Some(CommandLine::new(
            app,
            &window.selection().theme(),
            |intent| defer(move |app| on_cmdline_intent(app, intent)),
        )),
        WindowMode::Gallery => None,
    };
    let popover = PopoverUi::new(
        app,
        &window.selection().theme(),
        |intent| {
            defer(move |_| on_popover_row(intent));
        },
        |intent| {
            defer(move |app| on_picker_body(app, intent));
        },
        |intent| {
            defer(move |app| on_switcher_body(app, intent));
        },
    );
    let sheet = SheetUi::new(
        app,
        &window.selection().theme(),
        |index| defer(move |app| run_sheet_action(app, index)),
        |intent| defer(move |app| on_form_intent(app, intent)),
    );
    let projection = MIRROR.with(|mirror| mirror.borrow().as_ref().map(Projection::of));
    let applied = window.selection();
    WINDOW.with(|slot| {
        *slot.borrow_mut() = Some(ManuallyDrop::new(OwnerWindow {
            mode,
            menu,
            monitor,
            choice: AppearanceChoice::System,
            cell_contrast: None,
            cell_motion: None,
            generation: Generation::default(),
            first_snapshot: None,
            startup: None,
            projection: None,
            applied,
            window,
            gallery,
            layout,
            status,
            palette,
            which,
            hint_layer,
            cmdline,
            popover,
            sheet,
            sheet_marker: None,
            open_rows,
            viewport: ViewportGate::default(),
            pending: Vec::new(),
            animations: VecDeque::new(),
        }));
    });
    if let Some(projection) = projection {
        with_window(|owner| owner.project(projection));
    }
    with_window(|owner| owner.render_layout(app));
    install_keys(app);
    number
}

/// Ставит монитор клавиш и наблюдателя ввода в полях. Оба вызываются изнутри AppKit: наблюдатель
/// только ставит согласование фокуса и режимов в очередь главного потока.
fn install_keys(app: &App) {
    app.on_field_focus(|focus| {
        defer(move |app| {
            if focus == FieldFocus::Began {
                focus_typing(app);
            }
            follow_field();
        });
    });
    match KeyMonitor::install(app, on_key_event) {
        Some(monitor) => {
            KEY_MONITOR.with(|slot| *slot.borrow_mut() = Some(ManuallyDrop::new(monitor)));
        }
        None => owner::say_err("shellio: монитор клавиш не поставлен"),
    }
}

/// Маршрутизатор без повторного входа: занятый пропускает работу, событие идёт AppKit.
fn with_router<T>(work: impl FnOnce(&mut KeyRouter<ModeReceiver, Pressed>) -> T) -> Option<T> {
    ROUTER.with(|router| {
        router
            .try_borrow_mut()
            .ok()
            .map(|mut router| work(&mut router))
    })
}

/// Маршрутизатор после отрисовки раскладки: панель с фокусом для решения о клавише, закрытые
/// панели и ушедшие виды Home, смена получателя с фокусом и режим вслед за полем.
fn sync_keys(
    focus: Option<PanelFocus<ModeReceiver>>,
    typing: Option<ModeReceiver>,
    alive: impl Fn(PanelId) -> bool,
    home_alive: impl Fn(HomeReceiver) -> bool,
    shown: impl Fn(&ModeReceiver) -> bool,
) {
    let moved = KEY_PANEL.with(|slot| {
        let mut slot = slot.borrow_mut();
        let moved =
            slot.as_ref().map(|focus| focus.receiver) != focus.as_ref().map(|focus| focus.receiver);
        *slot = focus;
        moved
    });
    with_router(|router| {
        router.retain(|receiver| match receiver {
            ModeReceiver::Panel(panel) => alive(*panel),
            ModeReceiver::GalleryInput(generation) => *generation == sink_generation(),
            ModeReceiver::Home(home) => home_alive(*home),
        });
        if moved {
            router.cancel(Cancel::Focus);
        }
        router.follow_field_in(typing.as_ref(), shown);
    });
}

/// Получатель стоит в показанной рабочей области `state`: только его режим следует за полем, режим
/// панели другой области хранится до её возвращения. Без зеркала показанным считается любой.
fn shown_in(state: Option<&State>) -> impl Fn(&ModeReceiver) -> bool + '_ {
    let open = state.and_then(open_workbench);
    move |receiver| match receiver {
        ModeReceiver::Panel(panel) => state
            .and_then(|state| state.panels.get(panel))
            .is_none_or(|panel| Some(panel.workbench) == open),
        // Часть Home ушедшего вида снята из маршрутизатора раньше: живая показана.
        ModeReceiver::GalleryInput(_) | ModeReceiver::Home(_) => true,
    }
}

/// Рабочая область снова показана: панель с фокусом, оставленная в `Input`, получает ввод в своё
/// поле до согласования режимов с окном. Поле, которое ввод не взяло, вернёт режим к факту окна.
fn restore_input(layout: &LayoutUi) {
    let Some(focus) = layout.key_focus() else {
        return;
    };
    let ModeReceiver::Panel(panel) = focus.receiver else {
        return;
    };
    if !focus.input || layout.typing() == Some(panel) {
        return;
    }
    if with_router(|router| router.mode(&focus.receiver)) == Some(Mode::Input) {
        layout.set_input(panel, true);
    }
}

/// Режим вслед за полем (ADR-0010): панель, чьё поле держит ввод, в `Input`, остальные в
/// `Navigation`. Занятое окно и галерея режимов не трогают.
fn follow_field() {
    let typing = with_window(|owner| owner.layout.as_ref().map(LayoutUi::typing_receiver));
    if let Some(Some(receiver)) = typing {
        MIRROR.with(|mirror| {
            let mirror = mirror.borrow();
            let shown = shown_in(mirror.as_ref().map(Mirror::state));
            with_router(|router| router.follow_field_in(receiver.as_ref(), shown));
        });
    }
    show_modes();
}

/// Ввод встал в поле панели без фокуса — обходом `Tab`, доступностью или щелчком в строку фильтра:
/// фокус раскладки переходит к этой панели той же командой, что щелчок в её тело.
fn focus_typing(app: &App) {
    let moved = with_window(|owner| owner.layout.as_ref()?.home_typing_moved()).flatten();
    if let Some(part) = moved {
        focus_home_part(app, part);
        return;
    }
    let command = with_window(|owner| {
        let layout = owner.layout.as_ref()?;
        scene::focus_command(layout.scene()?, layout.typing()?)
    })
    .flatten();
    if let Some(command) = command {
        send_ui(app, command, None);
    }
}

/// Поле с вводом обычного окна для решения о клавише: панель-владелец поля и признак строки
/// фильтра. Владелец берётся из окна, а не из записи отрисовки: фокус раскладки следует за полем
/// командой ядра и может ещё не прийти.
fn field_owner() -> Option<(PanelFocus<ModeReceiver>, bool)> {
    with_window(|owner| {
        if owner.gallery.is_some() {
            return None;
        }
        let layout = owner.layout.as_ref()?;
        let focus = layout.key_focus()?;
        let in_filter = layout.in_filter(&focus.receiver);
        Some((focus, in_filter))
    })
    .flatten()
}

/// Панели и части Home в режиме `Input` по маршрутизатору. `None` — маршрутизатор занят.
fn input_receivers() -> Option<(BTreeSet<PanelId>, Vec<HomeReceiver>)> {
    with_router(|router| {
        let mut panels = BTreeSet::new();
        let mut homes = Vec::new();
        for receiver in router.inputs() {
            match receiver {
                ModeReceiver::Panel(panel) => {
                    panels.insert(*panel);
                }
                ModeReceiver::Home(home) => homes.push(*home),
                ModeReceiver::GalleryInput(_) => {}
            }
        }
        (panels, homes)
    })
}

/// Тон плитки с фокусом и линия под активной вкладкой по режиму панели (ADR-0024). Вызывается
/// после каждой смены режима: клавишей режим меняет само решение маршрутизатора, и согласование
/// с полем после него расхождения уже не видит.
fn show_modes() {
    let Some((panels, homes)) = input_receivers() else {
        return;
    };
    with_window(|owner| {
        let changed = owner.layout.as_mut().is_some_and(|layout| {
            let panels = layout.set_input_panels(panels);
            layout.set_home_inputs(&homes) || panels
        });
        let left = owner.show_status_left();
        if changed || left {
            owner.bump();
        }
    });
}

/// Приложение перестало быть активным: ожидание второго аккорда выхода и набранный префикс сняты.
pub fn resigned() {
    with_router(|router| router.cancel(Cancel::Resigned));
    // Поповер немодален и закрывается при потере фокуса.
    defer(|_| {
        with_window(|owner| {
            if owner.close_popover() {
                owner.bump();
            }
        });
    });
    // Префикс снят: строка статуса и which-key следуют за ним.
    defer(|_| show_modes());
}

/// Событие монитора клавиш. Вызывается изнутри AppKit до доставки события: решение принимает
/// маршрутизатор по своей ячейке, действие исполняется следующим оборотом очереди главного потока.
fn on_key_event(app: &App, event: MonitorEvent) -> Verdict {
    // Системный выбор папок держит ввод сам: `Esc`, `Enter` и буквы идут ему, а не sheet под ним.
    if FOLDER_PANEL.with(Cell::get) {
        return Verdict::Pass;
    }
    let decision = match event {
        MonitorEvent::KeyDown(stroke) => return on_key_down(app, stroke),
        MonitorEvent::KeyUp { key_code } => with_router(|router| router.key_up(KeyCode(key_code))),
        MonitorEvent::FlagsChanged => with_router(|router| router.flags_changed()),
        MonitorEvent::MouseDown { window, location } => {
            note_input(false);
            // Щелчок вне окна открытой палитры закрывает её и до слоя под ней не доходит.
            if palette_outside(window) {
                defer(|_| close_overlay(OverlayKind::Palette));
                return Verdict::Swallow;
            }
            // Щелчок при открытых метках закрывает их (правило «Отмена») и до слоя под ними не
            // доходит: метки — не поверхность, которую можно щёлкнуть.
            if hints_open() {
                defer(|_| close_overlay(OverlayKind::Hints));
                return Verdict::Swallow;
            }
            // Щелчок мимо плашки открытой командной строки закрывает её так же: слой на всё окно
            // пропускает события виду под ним, и без этого щелчок ушёл бы туда при открытой строке.
            if cmdline_outside(window, location) {
                defer(|_| close_overlay(OverlayKind::Cmdline));
                return Verdict::Swallow;
            }
            // Щелчок мимо плашки поповера закрывает его и доходит до цели, как в прототипе: ввод
            // уводит сам щелчок, поэтому закрытие его не возвращает.
            if popover_outside(window, location) {
                defer(|_| {
                    with_window(|owner| {
                        if owner.close_popover() {
                            owner.bump();
                        }
                    });
                });
            }
            with_router(|router| router.cancel(Cancel::MouseDown));
            let seen = status_serial();
            defer(move |_| {
                forget_status(seen);
                show_modes();
            });
            None
        }
        MonitorEvent::ScrollWheel => {
            // Метки стоят над целями, собранными при открытии: прокрутка под ними сдвинула бы
            // строки, и метка нажала бы не ту, над которой видна.
            if hints_open() {
                return Verdict::Swallow;
            }
            let had_prefix = with_router(|router| {
                let had = !router.pending().is_empty();
                router.cancel(Cancel::ScrollWheel);
                had
            });
            // Прокрутка идёт десятками событий в секунду: строку статуса и which-key трогает только
            // снятый ею префикс.
            if had_prefix == Some(true) {
                defer(|_| show_modes());
            }
            None
        }
    };
    match decision {
        Some(
            Decision::Swallow
            | Decision::Overlay { .. }
            | Decision::Close(_)
            | Decision::Popover(_)
            | Decision::Sheet(_)
            | Decision::Switcher(_)
            | Decision::Capture(_),
        ) => Verdict::Swallow,
        Some(Decision::Pass | Decision::Run(_) | Decision::Replay { .. }) | None => Verdict::Pass,
    }
}

/// Метки открыты.
fn hints_open() -> bool {
    with_router(|router| router.modal().map(|modal| modal.kind))
        .flatten()
        .is_some_and(|kind| kind == OverlayKind::Hints)
}

/// Командная строка открыта, а щелчок в окне `window` в точке `location` лёг мимо её плашки.
fn cmdline_outside(window: i64, location: (f64, f64)) -> bool {
    let open = with_router(|router| router.modal().map(|modal| modal.kind))
        .flatten()
        .is_some_and(|kind| kind == OverlayKind::Cmdline);
    open && with_window(|owner| {
        let on_plate = owner
            .cmdline
            .as_ref()
            .is_some_and(|view| view.on_plate(location));
        click_off_plate(owner.window.number(), window, on_plate)
    })
    .unwrap_or(true)
}

/// Щелчок при открытой командной строке или поповере закрывает их, если лёг не на плашку окна
/// владельца.
fn click_off_plate(owner: i64, window: i64, on_plate: bool) -> bool {
    !(window == owner && on_plate)
}

/// Поповер окна открыт, а щелчок в окне `window` в точке `location` лёг мимо его плашки. Щелчок
/// по кнопке воркспейса при его поповере закрывает поповер действием самой кнопки
/// (`S.wsPopover` прототипа): закрытие на нажатии открыло бы его снова на отпускании.
fn popover_outside(window: i64, location: (f64, f64)) -> bool {
    let open = with_router(|router| router.popover().is_some()).unwrap_or(false);
    open && with_window(|owner| {
        let own_button = matches!(owner.popover.owner(), Some(PopoverOwner::Workspace(_)))
            && window == owner.window.number()
            && owner.window.chrome().on_workspace(location);
        owner.popover.is_open()
            && !own_button
            && click_off_plate(
                owner.window.number(),
                window,
                owner.popover.on_plate(location),
            )
    })
    .unwrap_or(false)
}

/// Палитра открыта, а окно `window` — не её окно.
fn palette_outside(window: i64) -> bool {
    let open = OVERLAY.with(|state| state.borrow().kind == Some(OverlayKind::Palette));
    open && with_window(|owner| {
        owner
            .palette
            .as_ref()
            .is_some_and(|palette| palette.is_open() && palette.number() != window)
    }) == Some(true)
}

/// Строка статуса показала сообщение.
fn mark_status() {
    STATUS_SERIAL.with(|serial| serial.set(serial.get() + 1));
}

fn status_serial() -> u64 {
    STATUS_SERIAL.with(Cell::get)
}

/// Событие пользователя снимает только то сообщение, которое было на экране в его момент:
/// сообщение, показанное самим событием до отложенного снятия, остаётся.
fn outlived(seen: u64, now: u64) -> bool {
    seen == now
}

/// Следующее действие пользователя в окне — любая клавиша или нажатие указателя — убирает
/// сообщение строки статуса, которое было показано до него (`seen` — номер сообщения в момент
/// события). Команды CLI его не трогают.
fn forget_status(seen: u64) {
    if !outlived(seen, status_serial()) {
        return;
    }
    with_window(|owner| {
        if owner
            .status
            .as_ref()
            .is_some_and(|status| !status.message().is_empty())
        {
            owner.show_status(None);
            owner.bump();
        }
    });
}

/// Кто держит ввод сейчас для решения маршрутизатора и признак строки фильтра.
fn current_focus(app: &App) -> (Focus<ModeReceiver>, bool) {
    let facts = app.key_focus();
    // Поле ключевого окна палитры и поле командной строки — поле наложения, а не поле панели.
    let overlay_field = facts.responder == KeyResponder::Field
        && with_window(|owner| {
            owner.palette.as_ref().is_some_and(CommandPalette::is_key)
                || owner.cmdline.as_ref().is_some_and(CommandLine::is_editing)
        }) == Some(true);
    let typing = match facts.responder {
        KeyResponder::Field if overlay_field => None,
        KeyResponder::Field => field_owner(),
        KeyResponder::None
        | KeyResponder::Other
        | KeyResponder::TabStrip
        | KeyResponder::Button
        | KeyResponder::TextArea => None,
    };
    let (panel, in_filter) = match typing {
        Some((panel, in_filter)) => (Some(panel), in_filter),
        None => (KEY_PANEL.with(|slot| slot.borrow().clone()), false),
    };
    let focus = Focus {
        responder: match facts.responder {
            KeyResponder::None => Responder::None,
            KeyResponder::Other => Responder::Body,
            KeyResponder::Field if overlay_field => Responder::OverlayField,
            KeyResponder::Field => Responder::Field,
            KeyResponder::TabStrip => Responder::TabStrip,
            KeyResponder::Button => Responder::Button,
            KeyResponder::TextArea => Responder::TextArea,
        },
        composing: facts.composing,
        panel,
        in_filter,
    };
    (focus, in_filter)
}

/// Последний ввод окна сменился: тела панелей узнают об этом до действия самого события.
fn note_input(keyboard: bool) {
    if KEYBOARD.with(|slot| slot.replace(keyboard)) == keyboard {
        return;
    }
    defer(|_| {
        let keyboard = KEYBOARD.with(Cell::get);
        with_window(|owner| {
            if let Some(layout) = owner.layout.as_mut() {
                layout.set_keyboard(keyboard);
            }
        });
    });
}

fn on_key_down(app: &App, stroke: KeyStroke) -> Verdict {
    note_input(true);
    let seen = status_serial();
    let Some(snapshot) = KEYMAP.with(|slot| slot.borrow().clone()) else {
        defer(move |_| forget_status(seen));
        return Verdict::Pass;
    };
    let (focus, in_filter) = current_focus(app);
    let mods = stroke.mods();
    let chord = Chord::new(
        KeyCode(stroke.key_code()),
        Mods {
            cmd: mods.cmd,
            ctrl: mods.ctrl,
            alt: mods.alt,
            shift: mods.shift,
        },
    );
    let repeat = stroke.repeat();
    let event = stroke.timestamp();
    let pressed = Pressed { stroke, in_filter };
    let decision =
        with_router(|router| router.key_down(&snapshot.keymap, &focus, chord, repeat, pressed));
    match decision {
        // Пропущенная клавиша идёт получателю штатно, сообщение она снимает, как любая другая.
        Some(Decision::Pass) | None => {
            defer(move |_| forget_status(seen));
            Verdict::Pass
        }
        // Поглощённая клавиша меняет набранный префикс: строка статуса показывает его.
        Some(Decision::Swallow) => {
            defer(move |_| {
                forget_status(seen);
                show_modes();
            });
            Verdict::Swallow
        }
        Some(Decision::Run(action)) => {
            defer_measured(event, move |app| {
                forget_status(seen);
                run_key(app, action);
                show_modes();
            });
            Verdict::Swallow
        }
        Some(Decision::Overlay { kind, chord }) => {
            defer_measured(event, move |app| on_overlay_key(app, kind, chord));
            Verdict::Swallow
        }
        Some(Decision::Close(modal)) => {
            defer_measured(event, move |_| {
                forget_status(seen);
                restore_source(modal);
            });
            Verdict::Swallow
        }
        Some(Decision::Popover(intent)) => {
            defer_measured(event, move |_| {
                forget_status(seen);
                on_popover_key(intent);
            });
            Verdict::Swallow
        }
        Some(Decision::Sheet(intent)) => {
            defer_measured(event, move |app| {
                forget_status(seen);
                on_sheet_key(app, intent);
            });
            Verdict::Swallow
        }
        Some(Decision::Switcher(intent)) => {
            defer_measured(event, move |app| {
                forget_status(seen);
                on_switcher_key(app, intent);
            });
            Verdict::Swallow
        }
        // Клавиша сеанса записи идёт оконной модели записи, действий она не исполняет.
        Some(Decision::Capture(Capture::Key(key))) => {
            defer_measured(event, move |_| {
                forget_status(seen);
                let effects = with_record_editor(|recorder, editor| recorder.press(key, editor));
                apply_record(effects.unwrap_or_default());
            });
            Verdict::Swallow
        }
        // `Esc` снял захват и sheet под ним: вид sheet прячется, источник получает ввод.
        Some(Decision::Capture(Capture::Close(source))) => {
            defer_measured(event, move |_| {
                forget_status(seen);
                with_window(|owner| owner.bump());
                return_input(source);
            });
            Verdict::Swallow
        }
        // Получатель снова держит ввод там, где держал его до первого аккорда, пара идёт ему
        // напрямую, мимо очереди событий.
        Some(Decision::Replay { receiver, event }) => {
            match receiver {
                ModeReceiver::Panel(panel) => {
                    with_window(|owner| {
                        if let Some(layout) = owner.layout.as_ref() {
                            layout.resume_input(panel, event.in_filter);
                        }
                    });
                    if app.key_focus().responder == KeyResponder::Field {
                        event.stroke.replay(app);
                    }
                }
                // Пара идёт виду приёмника, пока он первый ответчик: запись панели с фокусом
                // держит получателя только на это время.
                ModeReceiver::GalleryInput(generation) => {
                    let focused = KEY_PANEL.with(|slot| {
                        slot.borrow()
                            .as_ref()
                            .is_some_and(|focus| focus.receiver == receiver)
                    });
                    if focused && generation == sink_generation() {
                        event.stroke.replay(app);
                    }
                }
                ModeReceiver::Home(home) => {
                    with_window(|owner| {
                        if let Some(layout) = owner.layout.as_ref() {
                            layout.resume_home_input(home, event.in_filter);
                        }
                    });
                    if app.key_focus().responder == KeyResponder::Field {
                        event.stroke.replay(app);
                    }
                }
            }
            defer(move |_| {
                forget_status(seen);
                follow_field();
            });
            Verdict::Swallow
        }
    }
}

/// Отложенный обработчик решения клавиши `event` (`NSEvent.timestamp`) с замером палитры: в
/// серии `ui.latency` смена состояния палитры пишет строку измерителя (правило «Бюджет палитры»).
fn defer_measured(event: f64, work: impl FnOnce(&App) + Send + 'static) {
    defer(move |app| {
        let armed = LATENCY.with(|series| series.borrow().armed);
        if !armed {
            return work(app);
        }
        let entry = shellio_appkit::now();
        let before = palette_on_screen();
        work(app);
        let after = palette_on_screen();
        if before == after {
            return;
        }
        let applied = shellio_appkit::now();
        let change = if after { Change::Open } else { Change::Close };
        let facts = with_window(|owner| {
            let palette = owner.palette.as_ref();
            let shown = Shown {
                palette_visible: palette.is_some_and(CommandPalette::is_open),
                palette_key: palette.is_some_and(CommandPalette::is_key),
                owner_key: owner.window.is_key(),
            };
            (owner.generation.get(), shown)
        });
        if let Some((generation, shown)) = facts {
            LATENCY.with(|series| {
                series.borrow_mut().meter.record(Sample {
                    change,
                    event,
                    entry,
                    applied,
                    generation,
                    shown,
                });
            });
        }
    });
}

/// Окно палитры на экране.
fn palette_on_screen() -> bool {
    with_window(|owner| owner.palette.as_ref().is_some_and(CommandPalette::is_open)) == Some(true)
}

/// Ряды серии измерителя палитры с первым проходом отображения после применения; `None` — серии
/// не было или она пуста.
fn palette_latency_view(monitor: Option<&LoopMonitor>) -> Option<PaletteLatencyView> {
    LATENCY.with(|series| {
        let series = series.borrow();
        if !series.armed || series.meter.is_empty() {
            return None;
        }
        let rows = series
            .meter
            .rows(|since| monitor.and_then(|monitor| monitor.first_pass(since)));
        Some(PaletteLatencyView {
            ticking: series.meter.ticking(),
            samples: rows
                .iter()
                .map(|row| {
                    let sample = &row.sample;
                    PaletteSampleView {
                        change: match sample.change {
                            Change::Open => PaletteChange::Open,
                            Change::Close => PaletteChange::Close,
                        },
                        event: sample.event,
                        entry: sample.entry,
                        applied: sample.applied,
                        drawn: row.drawn,
                        generation: sample.generation,
                        palette_visible: sample.shown.palette_visible,
                        palette_key: sample.shown.palette_key,
                        owner_key: sample.shown.owner_key,
                        valid: palette_latency::valid(row),
                    }
                })
                .collect(),
            ticks: series.meter.ticks(),
        })
    })
}

/// Действие привязки, исполненное клавишей: тот же обработчик, что у меню, кнопки и CLI, и ровно
/// одна запись кольца квитанций с источником `key`.
fn run_key(app: &App, action: Action) {
    run_action(app, action, Some(ReceiptSource::Key));
}

/// Действие keymap по имени: клавиша, палитра и строка `:`. `source` — источник записи кольца
/// квитанций; без него, как у CLI, записи нет.
fn run_action(app: &App, action: Action, source: Option<ReceiptSource>) {
    run_action_with(
        app,
        action,
        source,
        source == Some(ReceiptSource::Key),
        None,
    );
}

/// [`run_action`] с явным признаком решения маршрутизатора: `routed` — режим `mode.*` уже сменило
/// решение о клавише. Строка палитры выполняется клавишей `Enter`, но режим меняет обработчик.
/// `panel` — панель-источник наложения: действие плагина идёт ей, а не панели с фокусом, и её
/// исчезновение — сообщение в строке статуса без выполнения.
fn run_action_with(
    app: &App,
    action: Action,
    source: Option<ReceiptSource>,
    routed: bool,
    panel: Option<PanelId>,
) {
    let name = action.name.as_str();
    let not_applicable = || {
        note_receipt(
            source.map(|source| Sent::action(name, source)),
            Ending::NotApplicable,
        )
    };
    let refused = |text: &str| {
        with_window(|owner| owner.show_status(Some(text)));
        not_applicable();
    };
    let Ok(registry) = plugins::shared_registry() else {
        return not_applicable();
    };
    let path = match key_actions::recognize(&registry, name, action.args.as_ref()) {
        Some(Ok(path)) => path,
        Some(Err(reason)) => return refused(&format!("«{name}» не выполнено: {reason}")),
        None => return refused(&format!("«{name}» не выполнено: такого действия нет")),
    };
    match path {
        KeyAction::Ui(UiCommand::Mode(mode)) if routed => {
            on_mode_key(mode);
        }
        KeyAction::Ui(command) => handle(app, command, source),
        KeyAction::Filter(text) => on_filter(app, Some(&text), source),
        KeyAction::Layout(layout) => {
            let command = with_window(|owner| {
                if !owner.window.is_visible() {
                    return None;
                }
                let scene = owner.layout.as_ref().and_then(LayoutUi::scene)?;
                key_actions::command(scene, layout)
            })
            .flatten();
            match command {
                Some(command) => {
                    let sent = source.map(|source| Sent::command(name, &command, source));
                    send_ui(app, command, sent);
                }
                None => not_applicable(),
            }
        }
        KeyAction::Open { plugin, args } => {
            let visible = with_window(|owner| owner.window.is_visible()) == Some(true);
            let command = MIRROR.with(|mirror| {
                let mirror = mirror.borrow();
                Some(scene::key_open_command(
                    mirror.as_ref()?.state(),
                    &plugin,
                    args,
                ))
            });
            match command.filter(|_| visible) {
                Some(command) => {
                    let sent = source.map(|source| Sent::command(name, &command, source));
                    send_ui(app, command, sent);
                }
                None => not_applicable(),
            }
        }
        KeyAction::Plugin {
            name: plugin_action,
            args,
        } => {
            let tag = source.map(|source| Sent::action(name, source));
            KEY_RECEIPT.with(|slot| *slot.borrow_mut() = Some(Keyed::key(tag)));
            let request = with_window(|owner| {
                if !owner.window.is_visible() {
                    return None;
                }
                let layout = owner.layout.as_ref()?;
                Some(match panel {
                    Some(panel) => layout
                        .key_request_for(panel, &plugin_action, args)
                        .map(|request| (KeyTarget::Panel(panel), request)),
                    None => layout.key_request(&plugin_action, args),
                })
            })
            .flatten();
            // Квитанция, которую не забрал запрос вида: её пишет исход клавиши ниже.
            let unsent = KEY_RECEIPT.with(|slot| slot.borrow_mut().take());
            let unsent = unsent.map(|keyed| keyed.receipt);
            match request {
                Some(Ok((_, KeyOutcome::Local))) => note_receipt(
                    source.map(|source| Sent::action(name, source)),
                    Ending::Done,
                ),
                // Квитанцию пишет исход запроса, который вид отправил сам; тело, которого уже нет,
                // запрос не отправило.
                Some(Ok((_, KeyOutcome::Sent))) => {
                    if let Some(tag) = unsent {
                        note_receipt(tag, Ending::NotApplicable);
                    }
                }
                Some(Ok((target, KeyOutcome::Request(request)))) => {
                    let origin = match target {
                        KeyTarget::Panel(panel) => with_window(|owner| {
                            owner
                                .layout
                                .as_ref()
                                .and_then(|layout| layout.body_origin(panel))
                        })
                        .flatten(),
                        KeyTarget::Home(_) => None,
                    };
                    let routed = MIRROR.with(|mirror| {
                        let mirror = mirror.borrow();
                        let state = mirror.as_ref().map(Mirror::state);
                        home::key_route(state, target, request)
                    });
                    match routed {
                        Ok(Routed::Core { command, scope }) => send_ui_in(
                            app,
                            scope,
                            command,
                            source.map(|source| Sent::action(name, source)),
                        ),
                        Ok(Routed::Host {
                            intent,
                            source: workspace,
                            args,
                        }) => {
                            let tag = source.map(|source| Sent::action(name, source));
                            run_host_then(app, intent, workspace, &args, origin, move |outcome| {
                                let ending = match outcome {
                                    Ok(()) => Ending::Done,
                                    Err(refusal) => {
                                        with_window(|owner| {
                                            owner.show_status(Some(&refusal.message));
                                        });
                                        Ending::NotApplicable
                                    }
                                };
                                note_receipt(tag, ending);
                            });
                        }
                        Err(refusal) => refused(&refusal.message),
                    }
                }
                // Клавиша к строке под курсором не относится: сообщения нет, как у клавиши без
                // привязки.
                Some(Err(KeyRefusal::NotApplicable)) => not_applicable(),
                Some(Err(refusal)) => refused(&refusal.text(name)),
                None => not_applicable(),
            }
        }
        KeyAction::Reload => {
            let tag = source.map(|source| Sent::action(RELOAD, source));
            if !reload_keymap(move || note_receipt(tag, Ending::Done)) {
                not_applicable();
            }
        }
        KeyAction::Settings(action) => {
            let tag = source.map(|source| Sent::action(name, source));
            if !change_settings(action, tag) {
                not_applicable();
            }
        }
        KeyAction::Keymap(edit) => {
            let tag = source.map(|source| Sent::action(name, source));
            if !edit_keymap(KeymapChange::of(edit), move |outcome| {
                let ending = match outcome {
                    Ok(()) => Ending::Done,
                    Err(_) => Ending::NotApplicable,
                };
                note_receipt(tag, ending);
            }) {
                not_applicable();
            }
        }
        KeyAction::Record(record) => {
            let tag = source.map(|source| Sent::action(name, source));
            if on_keymap_record(app, &record, None) {
                note_receipt(tag, Ending::Done);
            } else {
                not_applicable();
            }
        }
        KeyAction::Catalog(Some(command)) => {
            let sent = source.map(|source| Sent::command(name, &command, source));
            send_ui(app, command, sent);
        }
        KeyAction::Catalog(None) => refused(&format!(
            "«{name}» не выполнено: нужны аргументы — поля команды"
        )),
        KeyAction::WorkspaceIndex(index) => {
            let workspace = MIRROR.with(|mirror| {
                let mirror = mirror.borrow();
                key_actions::workspace_at(mirror.as_ref()?.state(), index)
            });
            match workspace {
                Some(workspace) => {
                    let command = Command::WindowFocusWorkspace { workspace };
                    let sent = source.map(|source| Sent::command(name, &command, source));
                    send_ui(app, command, sent);
                }
                None => refused(&format!("Воркспейса {index} нет")),
            }
        }
    }
}

/// Запись сочетания цели `record` (`keymap.record`): клавиша, CLI и панель зовут этот обработчик.
/// Открывает sheet «Записать сочетание» со слоем захвата вместо открытого sheet; прежний сеанс
/// закрывается без изменения. `origin` — тело панели, которому вернётся сообщение «Сохранено»
/// ([`keymap_saved`]); у клавиши вне панели и CLI его нет. `false` — цели нет в общей таблице,
/// службы keymap нет, окно скрыто, показана галерея или открыто модальное наложение.
fn on_keymap_record(
    app: &App,
    record: &shellio_control::KeymapRecord,
    origin: Option<SheetBody>,
) -> bool {
    let Ok(registry) = plugins::shared_registry() else {
        return false;
    };
    let Some(titled) = shellio::targets::find(&registry, &record.action, record.args.as_ref())
    else {
        return false;
    };
    let available = KEYMAP_PORT.with(|slot| slot.borrow().is_some());
    let modal = with_router(|router| router.modal().is_some()).unwrap_or(true);
    let shown = with_window(|owner| owner.window.is_visible() && owner.gallery.is_none());
    if !available || modal || shown != Some(true) {
        return false;
    }
    app.discard_composition();
    // Источник берётся до открытия: sheet заберёт ввод окна.
    let (focus, _) = current_focus(app);
    let Some(source) = with_router(|router| router.source_of(&focus)) else {
        return false;
    };
    RECORD_SOURCE.with(|slot| *slot.borrow_mut() = Some(source));
    let target = shellio_keymap::Target::new(record.action.clone(), record.args.clone());
    let effects = RECORDER.with(|slot| slot.borrow_mut().open(origin, target, titled.title));
    apply_record(effects);
    true
}

/// Переход модели записи с редактором по действующей таблице: проверки записи считаются по ней.
/// `None` — таблицы ещё нет или модель занята.
fn with_record_editor<R>(
    work: impl FnOnce(&mut Recorder, &shellio_keymap::Editor<'_>) -> R,
) -> Option<R> {
    let snapshot = KEYMAP.with(|slot| slot.borrow().clone())?;
    let registry = plugins::shared_registry().ok()?;
    let editable = |action: &str, args: Option<&serde_json::Value>| {
        shellio::targets::find(&registry, action, args).is_some()
    };
    let editor = shellio_keymap::Editor::new(&snapshot.keymap, &editable).ok()?;
    RECORDER.with(|slot| {
        let mut recorder = slot.try_borrow_mut().ok()?;
        Some(work(&mut recorder, &editor))
    })
}

/// Переход модели записи без проверок записи.
fn with_recorder<R>(work: impl FnOnce(&mut Recorder) -> R) -> Option<R> {
    RECORDER.with(|slot| Some(work(&mut *slot.try_borrow_mut().ok()?)))
}

/// Состав открытого sheet записи по модели: название цели в общей таблице.
fn record_sheet() -> Option<(Surface, SheetContent)> {
    let registry = plugins::shared_registry().ok()?;
    let title_of = |action: &str, args: Option<&serde_json::Value>| {
        shellio::targets::find(&registry, action, args).map(|titled| titled.title)
    };
    RECORDER.with(|slot| {
        let recorder = slot.try_borrow().ok()?;
        let surface = recorder.surface()?;
        let (_, view) = recorder.view()?;
        Some((surface, keymap_content(surface, &view, title_of)))
    })
}

/// Эффекты перехода модели записи по порядку (`shellio::key_record::Effect`). Зовётся вне
/// заимствования окна и модели.
fn apply_record(effects: Vec<key_record::Effect>) {
    for effect in effects {
        match effect {
            key_record::Effect::Show(surface) => {
                let Some((shown, content)) = record_sheet() else {
                    continue;
                };
                debug_assert_eq!(shown, surface);
                let source = RECORD_SOURCE.with(|slot| slot.borrow().clone());
                with_window(|owner| {
                    // Sheet конфликта открывается вместо sheet записи: его захват снят открытием.
                    owner.open_sheet(SheetOpen {
                        owner: SheetOwner::Keymap(surface),
                        content,
                    });
                    if surface == Surface::Record
                        && let Some(source) = source
                    {
                        with_router(|router| router.open_capture_from(source));
                    }
                    owner.bump();
                });
            }
            key_record::Effect::Redraw => {
                let Some((_, content)) = record_sheet() else {
                    continue;
                };
                with_window(|owner| {
                    if let Some(actions) = owner.sheet.update(&owner.window, content) {
                        with_router(|router| router.set_sheet_actions(actions));
                    }
                    owner.bump();
                });
            }
            key_record::Effect::Close => {
                let source = RECORD_SOURCE.with(|slot| slot.borrow_mut().take());
                with_window(|owner| {
                    with_router(|router| router.close_capture());
                    if matches!(owner.sheet.owner(), Some(SheetOwner::Keymap(_))) {
                        owner.finish_sheet(Closing::Dismiss);
                    }
                    owner.bump();
                });
                if let Some(source) = source {
                    return_input(source);
                }
            }
            key_record::Effect::Submit(ticket, change) => {
                if !submit_record(ticket.clone(), change) {
                    let effects = with_recorder(|recorder| {
                        recorder.resolve(&ticket, Err(KeymapEditError::Unavailable), |_| false)
                    });
                    apply_record(effects.unwrap_or_default());
                }
            }
            key_record::Effect::Saved { origin, message } => {
                keymap_saved(origin, &message);
            }
        }
    }
}

/// Отдать запись сеанса службе keymap, не дожидаясь её на главном потоке: тот же порт, что у
/// `keymap.bind`. Исход возвращается модели в очереди главного потока после того, как действует
/// таблица не старше записи и тела получили её строки: сообщение «Сохранено» приходит после
/// снимка, который иначе снял бы его. Отказ показывает sheet, а не строка статуса. `false` —
/// порта службы нет.
fn submit_record(ticket: key_record::Ticket, change: KeymapChange) -> bool {
    let Some((port, runtime)) = KEYMAP_PORT.with(|slot| slot.borrow().clone()) else {
        return false;
    };
    runtime.spawn(async move {
        let outcome = port.edit(change).await;
        defer(move |_| {
            set_keymap(port.current());
            let live = |origin: SheetBody| {
                with_window(|owner| {
                    owner
                        .layout
                        .as_ref()
                        .is_some_and(|layout| layout.sheet_holder(origin) != Holder::Gone)
                })
                .unwrap_or(false)
            };
            let effects = with_recorder(|recorder| recorder.resolve(&ticket, outcome, live));
            apply_record(effects.unwrap_or_default());
        });
    });
    true
}

/// Сообщение «Сохранено» телу `origin`, начавшему запись: тело другого поколения его не получает.
/// `false` — тела этого поколения нет.
fn keymap_saved(origin: SheetBody, message: &str) -> bool {
    with_window(|owner| {
        owner
            .layout
            .as_mut()
            .is_some_and(|layout| layout.keymap_saved(origin, message))
    })
    .unwrap_or(false)
}

/// Отказ действия keymap без порта службы.
fn keymap_unavailable() -> Refusal {
    Refusal::new("", "unavailable", "Служба keymap недоступна")
}

/// Имя действия перечитывания `keymap.toml` в keymap и в кольце квитанций.
const RELOAD: &str = "keymap.reload";

/// Перечитать `keymap.toml` через службу, не дожидаясь её на главном потоке. `done` вызывается в
/// очереди главного потока после того, как действует таблица не старше результата чтения: её
/// главный поток берёт из порта сам, поэтому доставка службы, пришедшая раньше, не откатывается.
/// `false` — порта службы нет, файл не перечитывался.
fn reload_keymap(done: impl FnOnce() + Send + 'static) -> bool {
    let Some((port, runtime)) = KEYMAP_PORT.with(|slot| slot.borrow().clone()) else {
        return false;
    };
    let table = port.clone();
    port.apply_then(&runtime, move |_| {
        defer(move |_| {
            set_keymap(table.current());
            done();
        });
    });
    true
}

/// Записать изменение привязок через службу keymap, не дожидаясь её на главном потоке: тот же порт,
/// что у запросов `keymap.bind` и `keymap.unbind`. `done` вызывается в очереди главного потока
/// после того, как действует таблица не старше записи и тела получили её строки редактора; отказ
/// показывает строка статуса. `false` — порта службы нет, запись не отдана.
fn edit_keymap(
    change: KeymapChange,
    done: impl FnOnce(Result<(), KeymapEditError>) + Send + 'static,
) -> bool {
    let Some((port, runtime)) = KEYMAP_PORT.with(|slot| slot.borrow().clone()) else {
        return false;
    };
    runtime.spawn(async move {
        let outcome = port.edit(change).await;
        defer(move |_| {
            set_keymap(port.current());
            if let Err(error) = &outcome {
                let message = error.message();
                with_window(|owner| owner.show_status(Some(&message)));
            }
            done(outcome.map(drop));
        });
    });
    true
}

/// Задание службе настроек из окна.
enum SettingsJob {
    Change(SettingsChange),
    Reload,
}

/// Отдать задание службе настроек, не дожидаясь её на главном потоке: та же служба, что у
/// `settings.set` и `settings.reload` CLI. `done` вызывается в очереди главного потока после того,
/// как главный поток применил действующий снимок (правило «Ответ после применения»). `false` —
/// службы нет, задание не отдано.
fn submit_settings(
    job: SettingsJob,
    done: impl FnOnce(Result<(), SettingsError>) + Send + 'static,
) -> bool {
    let Some((control, runtime)) = SETTINGS_CONTROL.with(|slot| slot.borrow().clone()) else {
        return false;
    };
    runtime.spawn(async move {
        let outcome = match job {
            SettingsJob::Change(change) => control.change(change).await.map(drop),
            SettingsJob::Reload => {
                control.reload_applied().await;
                Ok(())
            }
        };
        defer(move |_| {
            // Доставка снимка могла застать окно занятым: выбор берётся из ячейки ещё раз.
            with_window(OwnerWindow::apply_settings);
            done(outcome);
        });
    });
    true
}

/// Квитанция действия настроек из интерфейса. Отказ записи показывает строка статуса, действие не
/// подействовало.
fn settings_ending(outcome: &Result<(), SettingsError>) -> Ending<'static> {
    match outcome {
        Ok(()) => Ending::Done,
        Err(error) => {
            show_settings_refusal(error);
            Ending::NotApplicable
        }
    }
}

/// Задание службе настроек по действию keymap `settings.*`.
const fn settings_job(action: SettingsAction) -> SettingsJob {
    match action {
        SettingsAction::Set(key, value) => SettingsJob::Change(SettingsChange::Set(key, value)),
        SettingsAction::Reload => SettingsJob::Reload,
    }
}

/// Изменить или перечитать настройки клавишей. `false` — службы нет, действие не выполнялось.
fn change_settings(action: SettingsAction, tag: Option<Sent>) -> bool {
    submit_settings(settings_job(action), move |outcome| {
        note_receipt(tag, settings_ending(&outcome));
    })
}

/// Изменение настроек действия оформления; `None` — действие не про оформление.
pub fn appearance_change(command: UiCommand) -> Option<SettingsChange> {
    match command {
        UiCommand::AppearanceSet(choice) => Some(SettingsChange::Set(
            SettingKey::AppearanceTheme,
            SettingValue::Theme(theme_of_choice(choice)),
        )),
        UiCommand::AppearanceCycle => Some(SettingsChange::CycleTheme),
        UiCommand::WindowClose
        | UiCommand::AppQuit
        | UiCommand::LayoutToggle(_)
        | UiCommand::List(_)
        | UiCommand::PanelFilter
        | UiCommand::Mode(_)
        | UiCommand::History(_)
        | UiCommand::OverlayOpen(_)
        | UiCommand::NotificationsOpen
        | UiCommand::ProjectsManage
        | UiCommand::WorkspacePopover
        | UiCommand::ProjectPicker
        | UiCommand::ProjectAddForm
        | UiCommand::WorkbenchSwitcher
        | UiCommand::WorkbenchNew => None,
    }
}

/// `ui.appearance.*` меню, кнопки заголовка и клавиши: изменение уходит службе настроек, окно
/// меняется только её снимком, квитанция — после его применения.
fn on_appearance(command: UiCommand, source: Option<ReceiptSource>) {
    let tag = source.map(|source| Sent::action(command.keymap_name(), source));
    let submitted = appearance_change(command).is_some_and(|change| {
        let tag = tag.clone();
        submit_settings(SettingsJob::Change(change), move |outcome| {
            note_receipt(tag, settings_ending(&outcome));
        })
    });
    if !submitted {
        note_receipt(tag, Ending::NotApplicable);
    }
}

/// Действие `name` вида панели `panel` из `panel.command` управляющего API, которое ядро отказало
/// как действие вида: тот же обработчик, что у клавиши ([`bodies::view_key`] без `args`), цель —
/// строка под курсором тела. Ответ приходит в канал после исхода, у снятия привязки — после
/// применения снимка. Без показанного тела — `refused`: прежний отказ ядра. Квитанции нет: её
/// пишут клавиша, меню, кнопка и перетаскивание, а не CLI.
pub fn request_view_command(
    app: &App,
    panel: PanelId,
    name: &str,
    refused: CoreError,
) -> tokio::sync::oneshot::Receiver<Result<Reply, CoreError>> {
    let (answer, receiver) = tokio::sync::oneshot::channel();
    let reply = ViewReply { panel, answer };
    KEY_RECEIPT.with(|slot| {
        *slot.borrow_mut() = Some(Keyed {
            receipt: None,
            reply: Some(reply),
        });
    });
    let outcome = with_window(|owner| {
        if !owner.window.is_visible() {
            return None;
        }
        Some(owner.layout.as_ref()?.key_request_for(panel, name, None))
    })
    .flatten();
    // Ответ, который не забрал запрос вида: его даёт исход ниже. Запрос, который вид отправил
    // сам, отвечает своим исходом.
    let unsent = KEY_RECEIPT.with(|slot| slot.borrow_mut().take());
    let Some(reply) = unsent.and_then(|keyed| keyed.reply) else {
        return receiver;
    };
    match outcome {
        Some(Ok(KeyOutcome::Local)) => reply.done(),
        Some(Ok(KeyOutcome::Request(request))) => {
            let origin = with_window(|owner| {
                owner
                    .layout
                    .as_ref()
                    .and_then(|layout| layout.body_origin(panel))
            })
            .flatten();
            let routed = MIRROR.with(|mirror| {
                let mirror = mirror.borrow();
                let state = mirror.as_ref().map(Mirror::state);
                home::key_route(state, KeyTarget::Panel(panel), request)
            });
            match routed {
                Ok(Routed::Core { command, scope }) => {
                    let mut finish = Some(move |outcome: Result<Reply, Failure>| {
                        reply.core(&outcome);
                    });
                    CORE.with(|slot| {
                        if let Ok(link) = slot.try_borrow()
                            && let Some(link) = link.as_ref()
                            && let Some(finish) = finish.take()
                        {
                            link.request(scope, command, finish);
                        }
                    });
                    if let Some(finish) = finish {
                        finish(Err(Failure::NoCore));
                    }
                }
                Ok(Routed::Host {
                    intent,
                    source,
                    args,
                }) => run_host_then(
                    app,
                    intent,
                    source,
                    &args,
                    origin,
                    move |outcome| match outcome {
                        Ok(()) => reply.done(),
                        Err(refusal) => reply.refused(&refusal),
                    },
                ),
                Err(refusal) => reply.refused(&refusal),
            }
        }
        Some(Err(refusal)) => match bodies::command_refusal(refusal, name) {
            Some(refusal) => reply.refused(&refusal),
            None => reply.fail(refused),
        },
        // Вид ответил, что запрос отправил сам, но тела уже нет; окно скрыто или раскладки нет.
        Some(Ok(KeyOutcome::Sent)) | None => reply.fail(refused),
    }
    receiver
}

/// Ответ `ui.appearance.*` управляющего API: изменение уходит службе настроек, квитанция
/// `accepted` приходит в канал после того, как главный поток применил снимок (правило «Ответ
/// после применения»). Отказ записи получает вызывающий, оформление прежнее. Без окна — `no_ui`
/// до изменения.
pub fn request_appearance(
    command: UiCommand,
) -> Result<tokio::sync::oneshot::Receiver<Result<UiReply, UiRefusal>>, UiRefusal> {
    with_window(|_| ()).ok_or(UiRefusal::NoUi)?;
    let change = appearance_change(command).ok_or(UiRefusal::NoUi)?;
    let (reply, answer) = tokio::sync::oneshot::channel();
    let submitted = submit_settings(SettingsJob::Change(change), move |outcome| {
        let answer = match outcome {
            Ok(()) => with_window(|owner| owner.accepted(command)).ok_or(UiRefusal::NoUi),
            Err(error) => Err(UiRefusal::Settings(error.refusal())),
        };
        let _ = reply.send(answer);
    });
    if submitted {
        Ok(answer)
    } else {
        Err(UiRefusal::NoUi)
    }
}

/// Новое окно владельца: смена ячейки и намерения заголовка уходят в очередь главного потока.
fn new_window(app: &App) -> MainWindow {
    let window = MainWindow::new(
        app,
        |_: ThemeSelection| defer(|_| on_theme()),
        |intent| defer(move |app| on_intent(app, intent)),
        || defer(on_resize),
        || defer(refresh_layout),
    );
    window.accept_file_drops(|paths| {
        defer(move |_| {
            on_drop(paths);
        });
    });
    window
}

/// Перетаскивание путей в главное окно и служебный `ui.drop`: один обработчик (ADR-0025,
/// «Уточнено в P1.7 (планирование)», «Открытие папки»). Пути идут в `folder.open` по одной вне
/// главного потока с воркспейсом, активным на приёме; путь не к папке получает сообщение
/// «Перетащите папку». Каждая папка оставляет квитанцию с источником `drop`. `false` — ядра нет.
fn on_drop(paths: Vec<std::path::PathBuf>) -> bool {
    let link = CORE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|link| (link.core.clone(), link.runtime.clone()))
    });
    let Some((core, runtime)) = link else {
        return false;
    };
    let paths = paths
        .into_iter()
        .map(|path| path.display().to_string())
        .collect();
    runtime.spawn(async move {
        let replies = launch::open_folder_replies(&core, paths).await.replies;
        defer(move |_| {
            let mut file = false;
            for (_, reply) in &replies {
                let sent = Sent::action("folder.open", ReceiptSource::Drop);
                match reply {
                    Ok(reply) => record_receipt(sent, Ending::Reply(reply)),
                    Err(error) => {
                        file |= error.detail_str("reason") == Some("not_a_directory");
                        record_receipt(sent, Ending::Refused(error));
                    }
                }
            }
            if file {
                with_window(|owner| owner.show_status(Some(DROP_FOLDER)));
            }
        });
    });
    true
}

/// Сообщение строки статуса о перетащенном файле.
const DROP_FOLDER: &str = "Перетащите папку";

/// Показывает окно владельца (`makeKeyAndOrderFront`). `false` — окна нет: процесс не владелец.
/// Тела панелей показанного окна снова активны.
pub fn show(app: &App) -> bool {
    with_window(|owner| {
        owner.window.show();
        owner.render_layout(app);
    })
    .is_some()
}

/// Приложение открыли снова: окно показывается, владелец просит передний план. Без окна ничего не
/// делается.
pub fn reopen(app: &App) {
    if show(app) {
        app.activate();
    }
}

/// Применить доставку к зеркалу. Применённая доставка обновляет проекции окна и раскладку.
pub fn deliver(app: &App, delivery: Delivery) -> MirrorStep {
    let reread = causes_cache::rereads(&delivery);
    let event = match &delivery {
        Delivery::Event(event) => Some(event.clone()),
        Delivery::Reset | Delivery::Snapshot(_) => None,
    };
    let (step, projection) = MIRROR.with(|slot| {
        let mut mirror = slot.borrow_mut();
        let step = Mirror::deliver_to(&mut mirror, delivery);
        let projection = match step {
            MirrorStep::Applied => mirror.as_ref().map(Projection::of),
            MirrorStep::Ignored | MirrorStep::NeedSnapshot => None,
        };
        // Уведомления даёт только применённое событие: повтор старой ревизии их бы удвоил.
        if let (MirrorStep::Applied, Some(event), Some(mirror)) = (step, &event, mirror.as_ref()) {
            NOTIFICATIONS.with(|stream| stream.borrow_mut().observe(event, mirror.state()));
        }
        (step, projection)
    });
    if let Some(projection) = projection {
        // До отрисовки: она согласует режимы с полем и сбросила бы режим оставленной панели.
        observe_history();
        with_window(|owner| {
            owner.project(projection);
            owner.render_layout(app);
        });
        if reread {
            read_causes();
        }
    }
    step
}

/// Настройка «Показывать внимание других воркспейсов» действующего снимка настроек. До первого
/// снимка — выключена: активный воркспейс тихий.
fn cross_attention() -> bool {
    SETTINGS.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|settings| settings.cross_attention())
    })
}

/// Разбор внимания других воркспейсов по причинам окна и параметру `workspaces.cross_attention`.
/// `None` — кэш причин занят.
fn attention_marks(state: &State) -> Option<BTreeMap<WorkspaceId, u32>> {
    let shown = cross_attention();
    CAUSES.with(|causes| {
        let causes = causes.try_borrow().ok()?;
        Some(attention::by_workspace(state, causes.view(), shown))
    })
}

/// Читает `query.causes` области всех воркспейсов вне главного потока. Ответ новее кэша окна
/// показывает раскладку заново: проекции тел получают причины. Без ядра ничего не делается: первое
/// чтение начинает [`attach_core`].
fn read_causes() {
    let link = CORE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|link| (link.core.clone(), link.runtime.clone()))
    });
    let Some((core, runtime)) = link else {
        return;
    };
    runtime.spawn(async move {
        let query = Query::Causes {
            scope: TreeScope::All,
        };
        match core.query(query).await {
            Ok(Reply {
                revision,
                value: ReplyValue::Causes(view),
            }) => defer(move |app| {
                let changed = CAUSES.with(|causes| causes.borrow_mut().accept(revision, view));
                if changed {
                    // Число кнопки и разбор поповера следуют за причинами.
                    with_window(|owner| {
                        owner.render_layout(app);
                        owner.bump();
                    });
                    refresh_move();
                }
            }),
            Ok(_) => {}
            Err(error) => owner::say_err(format_args!("shellio: query.causes отклонено: {error}")),
        }
    });
}

/// Ядро загружено, сокет ещё не опубликован: главный поток получает ручку ядра, обычное окно
/// передаёт первый размер содержимого. Галерея раскладку не показывает и размера не передаёт:
/// деление и размер отвечают `no_ui`.
pub fn attach_core(_app: &App, core: CoreHandle, runtime: tokio::runtime::Handle) {
    let first = with_window(|owner| {
        let current = owner.content_viewport();
        owner
            .layout
            .is_some()
            .then(|| owner.viewport.flush(current))
            .flatten()
    })
    .flatten();
    if let Some(viewport) = first {
        core.set_viewport(Some(viewport));
    }
    CORE.with(|slot| {
        *slot.borrow_mut() = Some(CoreLink {
            core,
            runtime,
            receipts: RefCell::new(Ring::default()),
            sheet: RefCell::new(None),
        });
    });
    read_causes();
}

/// Порт службы keymap: ставится до первого снимка таблицы.
pub fn attach_keymap(port: KeymapPort, runtime: tokio::runtime::Handle) {
    KEYMAP_PORT.with(|slot| *slot.borrow_mut() = Some((port, runtime)));
}

/// Новая таблица keymap от службы: первый снимок приходит до публикации сокета.
pub fn set_keymap(snapshot: Arc<KeymapSnapshot>) {
    let rows = plugins::shared_registry()
        .ok()
        .map(|registry| Rc::new(projections::keymap(&registry, &snapshot)));
    KEYMAP.with(|slot| *slot.borrow_mut() = Some(snapshot));
    if let Some(rows) = rows {
        KEYMAP_ROWS.with(|slot| *slot.borrow_mut() = rows);
    }
    show_modes();
    with_window(|owner| {
        // Строки редактора тела получают до ответа действия, которое вызвало снимок.
        let rows = KEYMAP_ROWS.with(|slot| Rc::clone(&slot.borrow()));
        let woken = owner
            .layout
            .as_mut()
            .is_some_and(|layout| layout.set_keymap_rows(&rows));
        // Меню окну не принадлежит: его клавиши поколения окна не меняют.
        owner.menu.set_keys(menu_keys(&owner.open_rows));
        let keys = strip_keys();
        let card = empty_card();
        let buttons = owner.layout.as_mut().is_some_and(|layout| {
            let keys = layout.set_button_keys(keys);
            layout.set_empty_card(card) || keys
        });
        if owner.show_keymap_note(true) || buttons || woken {
            owner.bump();
        }
    });
}

/// Служба настроек для действий окна: ставится до публикации сокета.
pub fn attach_settings(control: owner::SettingsControl, runtime: tokio::runtime::Handle) {
    SETTINGS_CONTROL.with(|slot| *slot.borrow_mut() = Some((control, runtime)));
}

/// Новый снимок настроек от службы: первый приходит до публикации сокета и до первого показа окна.
/// Окно применяет выбор оформления, внимание других воркспейсов и сообщение диагностики файла.
pub fn set_settings(snapshot: Arc<Settings>) {
    let was = cross_attention();
    SETTINGS.with(|slot| *slot.borrow_mut() = Some(snapshot));
    let attention = cross_attention() != was;
    with_window(|owner| {
        let chosen = owner.apply_settings();
        if attention {
            owner.show_attention();
            owner.sync_workspace_popover();
        }
        let forgot = owner.forget_settings_refusal();
        if (owner.show_settings_note(true) || forgot || attention) && !chosen {
            owner.bump();
        }
    });
}

/// Эквиваленты пунктов главного меню из действующей таблицы: постоянные пункты и пункты «Открыть
/// панель» плагинов `open_rows`. Без снимка клавиш у пунктов нет.
fn menu_keys(open_rows: &[&str]) -> MenuKeys {
    KEYMAP.with(|slot| {
        let Some(snapshot) = slot.borrow().clone() else {
            return MenuKeys::new();
        };
        let actions = key_actions::menu_actions(&MENU_ACTIONS, open_rows);
        let names: Vec<&str> = actions.iter().map(String::as_str).collect();
        key_actions::menu_chords(&snapshot.keymap, &names)
            .into_iter()
            .map(|(action, chord)| {
                let key = MenuKey {
                    key: chord.key,
                    command: chord.mods.cmd,
                    shift: chord.mods.shift,
                    option: chord.mods.alt,
                    control: chord.mods.ctrl,
                };
                (action, key)
            })
            .collect()
    })
}

/// Клавиши кнопок строки вкладок из действующей таблицы: деление по обеим осям и разворот.
fn strip_keys() -> StripKeys {
    KEYMAP.with(|slot| {
        let Some(snapshot) = slot.borrow().clone() else {
            return StripKeys::default();
        };
        let keys = key_actions::button_keys(&snapshot.keymap);
        StripKeys {
            row: keys.row,
            stack: keys.stack,
            zoom: keys.zoom,
        }
    })
}

/// Карточка пустой рабочей области по действующей таблице.
fn empty_card() -> shellio_appkit::EmptyCard {
    KEYMAP.with(|slot| {
        let snapshot = slot.borrow().clone();
        empty_workbench::card(snapshot.as_ref().map(|snapshot| &snapshot.keymap))
    })
}

/// Размер содержимого окна изменился: раскладка встаёт по нему сразу, ядро получает его в конце
/// оборота цикла.
fn on_resize(app: &App) {
    let schedule = with_window(|owner| {
        owner.render_layout(app);
        if let Some(palette) = owner.palette.as_ref() {
            palette.follow(&owner.window);
        }
        owner.layout.is_some() && owner.viewport.request()
    });
    if schedule == Some(true) {
        defer(|_| flush_viewport());
    }
}

fn flush_viewport() {
    // Без ядра размер не отмечается отправленным: отправка остаётся запланированной, текущий размер
    // передаст `attach_core`.
    if CORE.with(|slot| slot.borrow().is_none()) {
        return;
    }
    let next = with_window(|owner| {
        let current = owner.content_viewport();
        owner.viewport.flush(current)
    })
    .flatten();
    if let Some(viewport) = next {
        CORE.with(|slot| {
            if let Some(link) = slot.borrow().as_ref() {
                link.core.set_viewport(Some(viewport));
            }
        });
    }
}

/// Раскладка модели заново: после отказа команды из интерфейса и после того, как окно спрятала
/// его кнопка закрытия.
fn refresh_layout(app: &App) {
    with_window(|owner| owner.render_layout(app));
}

/// Команда раскладки из интерфейса: сообщение строки статуса убирается, отказ ядра показывается в
/// ней. Без ядра раскладка возвращается к модели. `tag` — запись кольца квитанций о действии.
fn send_ui(app: &App, command: Command, tag: Option<Sent>) {
    send_ui_in(app, TreeScope::All, command, tag);
}

/// [`send_ui`] в области `scope`.
fn send_ui_in(app: &App, scope: TreeScope, command: Command, tag: Option<Sent>) {
    with_window(|owner| owner.show_status(None));
    let sent = CORE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|link| link.send_in(scope, command, tag))
            .is_some()
    });
    if !sent {
        refresh_layout(app);
    }
}

/// Имя записи пункта меню панели до его команды ядра.
const MENU_ITEM: &str = "";

/// Имя и источник записи кольца квитанций о действии в раскладке. `None` — действие указателя,
/// а не кнопки или пункта меню: щелчок в тело панели и перетаскивание.
fn panel_action_tag(action: &PanelAction) -> Option<(&'static str, ReceiptSource)> {
    match action {
        PanelAction::Select(_) => Some(("panel.select", ReceiptSource::Button)),
        PanelAction::Close(_) => Some(("panel.close", ReceiptSource::Button)),
        PanelAction::Split(_) => Some(("layout.split", ReceiptSource::Button)),
        PanelAction::Zoom(_) | PanelAction::Expand(_) => {
            Some(("layout.zoom", ReceiptSource::Button))
        }
        // Пункт меню «…» и выбора «Открыть в новой части» называется именем своей команды ядра.
        PanelAction::Menu(..) | PanelAction::Open { .. } => Some((MENU_ITEM, ReceiptSource::Menu)),
        PanelAction::Focus(_)
        | PanelAction::StubPress(_)
        | PanelAction::Empty(_)
        | PanelAction::Drag { .. }
        | PanelAction::Drop { .. } => None,
    }
}

/// Кнопка пустой рабочей области: доступная исполняет своё действие keymap общим обработчиком с
/// источником `button`, недоступная действия не несёт.
fn on_empty(app: &App, index: usize) {
    let Some(empty_workbench::Handled::Action(name)) =
        empty_workbench::Choice::at(index).map(empty_workbench::Choice::handle)
    else {
        return;
    };
    let action = Action {
        name: name.to_owned(),
        args: None,
    };
    run_action(app, action, Some(ReceiptSource::Button));
}

/// Действие в раскладке: щелчок по вкладке или в тело панели (`panel.select`, `panel.focus`, если
/// он что-то меняет), кнопка закрытия вкладки, кнопки «Разделить» и «Развернуть панель» /
/// «Вернуть раскладку», пункты меню «…», пункт выбора «Открыть в новой части», кнопка и тело
/// заглушки «Развернуть», отпускание перетаскиваемой вкладки. Каждое — одна команда ядра; движение
/// перетаскивания только подсвечивает цель.
fn on_panel(app: &App, action: PanelAction) {
    if let PanelAction::Empty(index) = action {
        return on_empty(app, index);
    }
    let tag = panel_action_tag(&action);
    let command = with_window(|owner| {
        owner.show_status(None);
        let layout = owner.layout.as_ref()?;
        let scene = layout.scene()?;
        match action {
            PanelAction::Select(panel) => scene::select_command(scene, panel),
            PanelAction::Close(panel) => scene::close_command(scene, panel),
            PanelAction::Focus(panel) => scene::focus_command(scene, panel),
            PanelAction::Split(plate) => scene::split_command(scene, plate),
            PanelAction::Zoom(plate) => scene::zoom_command(scene, plate),
            PanelAction::Menu(plate, item) => scene::menu_command(scene, plate, item),
            PanelAction::Open { panel, plugin } => Some(scene::open_command(panel, plugin)),
            PanelAction::Expand(host) => scene::expand_command(scene, host),
            PanelAction::StubPress(host) => scene::stub_focus_command(scene, host),
            PanelAction::Empty(_) => None,
            PanelAction::Drag { panel, point } => {
                layout.drag_over(panel, point);
                None
            }
            PanelAction::Drop { panel, point } => layout.drop_at(panel, point),
        }
    })
    .flatten();
    match (command, tag) {
        (Some(command), Some((action, source))) => {
            let action = if action == MENU_ITEM {
                command.name()
            } else {
                action
            };
            let sent = Sent::command(action, &command, source);
            send_ui(app, command, Some(sent));
        }
        (Some(command), None) => send_ui(app, command, None),
        // Пункт меню без команды — разделитель или недоступный пункт: действия не было.
        (None, Some((action, source))) if action != MENU_ITEM => {
            record_receipt(Sent::action(action, source), Ending::NotApplicable);
        }
        (None, _) => {}
    }
}

/// Цель действия `layout.toggle.*` кнопки зон заголовка и пункта меню «Вид».
const fn zone_target(button: ZoneButton) -> ToggleTarget {
    match button {
        ZoneButton::Navigator => ToggleTarget::Navigator,
        ZoneButton::Bottom => ToggleTarget::Bottom,
        ZoneButton::Side => ToggleTarget::Side,
    }
}

/// Действие `layout.toggle.*`: одна команда `layout.visibility`.
fn on_toggle(app: &App, target: ToggleTarget, source: Option<ReceiptSource>) {
    let tag =
        source.map(|source| Sent::action(UiCommand::LayoutToggle(target).keymap_name(), source));
    // Клавиша пункта меню «Вид» срабатывает и без окна: скрытое окно её не получает.
    let command = with_window(|owner| {
        if !owner.window.is_visible() {
            return None;
        }
        let scene = owner.layout.as_ref().and_then(LayoutUi::scene)?;
        scene::toggle_target_command(scene, target)
    })
    .flatten();
    match command {
        Some(command) => send_ui(app, command, tag),
        None => note_receipt(tag, Ending::NotApplicable),
    }
}

/// Действие `list.*`: намерение виду панели с фокусом. Скрытое окно его не получает; панель без
/// признака `list_keys` и вид, который намерение не принял, — действовать не на что.
fn on_list(action: ListAction, source: Option<ReceiptSource>) {
    let tag = source.map(|source| Sent::action(action.keymap_name(), source));
    let handled = with_window(|owner| {
        if !owner.window.is_visible() {
            return None;
        }
        let intent = ViewIntent::List(bodies::list_move(action));
        owner.layout.as_mut()?.intent(&intent)
    })
    .flatten();
    let ending = match handled {
        Some(Handled::Yes) => Ending::Done,
        Some(Handled::No) | None => Ending::NotApplicable,
    };
    note_receipt(tag, ending);
}

/// Действие `panel.filter` для панели с фокусом: открывает строку фильтра хоста над её телом и
/// ставит в неё ввод. С текстом — ещё и намерение её виду: текст фильтра, пустой снимает фильтр.
/// Скрытое окно, панель без признака `filter` и вид, который намерение не принял, — действовать
/// не на что.
fn on_filter(app: &App, text: Option<&str>, source: Option<ReceiptSource>) {
    let tag = source.map(|source| Sent::action(UiCommand::PanelFilter.keymap_name(), source));
    let handled = with_window(|owner| {
        if !owner.window.is_visible() {
            return None;
        }
        owner.layout.as_mut()?.open_filter(app, text)
    })
    .flatten();
    let ending = match handled {
        Some(Handled::Yes) => Ending::Done,
        Some(Handled::No) | None => Ending::NotApplicable,
    };
    note_receipt(tag, ending);
}

/// Получатель с фокусом видимого окна для действий `mode.*` и признак того, что он принимает
/// ввод: панель с фокусом или часть Home с фокусом, в галерее — приёмник ввода, пока он первый
/// ответчик.
/// Внешнее `None` — окна нет.
fn mode_target() -> Option<Option<(ModeReceiver, bool)>> {
    with_window(|owner| {
        if !owner.window.is_visible() {
            return None;
        }
        if owner.gallery.is_some() {
            return KEY_PANEL.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .map(|focus| (focus.receiver, focus.input))
            });
        }
        let focus = owner.layout.as_ref()?.key_focus()?;
        Some((focus.receiver, focus.input))
    })
}

/// Действие `mode.*` меню, кнопки и CLI для панели с фокусом: целевой режим считается здесь, а
/// ставит его [`apply_mode`]. Скрытое окно, отсутствие панели и `mode.input` или `mode.toggle` у
/// панели без получателя ввода — действовать не на что.
fn on_mode(action: ModeAction, source: Option<ReceiptSource>) {
    let tag = source.map(|source| Sent::action(action.keymap_name(), source));
    let applied = mode_target().flatten().and_then(|(receiver, input)| {
        let mode =
            with_router(|router| router.target_mode(&receiver, input, action.keymap_name()))??;
        set_receiver_mode(receiver, mode);
        Some(())
    });
    let ending = match applied {
        Some(()) => Ending::Done,
        None => Ending::NotApplicable,
    };
    note_receipt(tag, ending);
}

/// Действие `mode.*` с клавиши. Режим уже сменило решение маршрутизатора: здесь он только
/// применяется к первому ответчику, а запись кольца пишется с источником `key`.
fn on_mode_key(action: ModeAction) {
    let applied = mode_target().flatten().and_then(|(receiver, input)| {
        let mode = match action {
            ModeAction::Navigation => Mode::Navigation,
            ModeAction::Input => input.then_some(Mode::Input)?,
            ModeAction::Toggle => {
                input.then_some(())?;
                with_router(|router| router.mode(&receiver))?
            }
        };
        set_receiver_mode(receiver, mode);
        Some(())
    });
    let ending = match applied {
        Some(()) => Ending::Done,
        None => Ending::NotApplicable,
    };
    record_receipt(
        Sent::action(action.keymap_name(), ReceiptSource::Key),
        ending,
    );
}

/// Поставить режим получателя: запись маршрутизатора и первый ответчик. У панели `Input` ставит
/// ввод в её поле, `Navigation` отдаёт ввод окну; режим, за которым поле не последовало,
/// возвращается к факту окна. Приёмник галереи держит ввод сам: первый ответчик не меняется.
fn set_receiver_mode(receiver: ModeReceiver, mode: Mode) {
    with_router(|router| router.set_mode(receiver, mode));
    match receiver {
        ModeReceiver::Panel(panel) => {
            with_window(|owner| {
                if let Some(layout) = owner.layout.as_ref() {
                    layout.set_input(panel, mode == Mode::Input);
                }
            });
            follow_field();
        }
        ModeReceiver::Home(home) => {
            with_window(|owner| {
                if let Some(layout) = owner.layout.as_ref() {
                    layout.set_home_input(home, mode == Mode::Input);
                }
            });
            follow_field();
        }
        ModeReceiver::GalleryInput(_) => show_modes(),
    }
}

/// Чтение `ui.mode`. `None` — окна нет.
fn mode_view() -> Option<ModeView> {
    let target = mode_target()?;
    with_router(|router| {
        let receiver = target.map(|(receiver, _)| receiver);
        let mode = receiver.map_or(Mode::Navigation, |receiver| router.mode(&receiver));
        let exit_receiver = router.exit_armed().copied();
        ModeView {
            pid: std::process::id(),
            panel: receiver.and_then(|receiver| match receiver {
                ModeReceiver::Panel(panel) => Some(panel),
                ModeReceiver::GalleryInput(_) | ModeReceiver::Home(_) => None,
            }),
            mode: match mode {
                Mode::Navigation => PanelMode::Navigation,
                Mode::Input => PanelMode::Input,
            },
            receiver: receiver.filter(|_| target.is_some_and(|(_, input)| input)),
            exit: if exit_receiver.is_some() {
                ExitChordState::Armed
            } else {
                ExitChordState::Idle
            },
            exit_receiver,
        }
    })
}

/// Поколение нынешнего приёмника ввода галереи.
fn sink_generation() -> u64 {
    INPUT_SINK.with(|sink| sink.borrow().generation())
}

/// Событие вида приёмника поколения `generation`. Вызывается изнутри AppKit, в том числе при
/// занятом окне: трогает только ячейки маршрутизатора, панели с фокусом и журнала, строка статуса
/// обновляется из очереди главного потока.
fn on_sink_event(generation: u64, event: KeySinkEvent) {
    let receiver = ModeReceiver::GalleryInput(generation);
    match event {
        // Приёмник с фокусом — получатель в `Input`; без фокуса получателя в окне галереи нет.
        KeySinkEvent::Focus(focused) => {
            if generation != sink_generation() {
                return;
            }
            KEY_PANEL.with(|slot| {
                *slot.borrow_mut() = focused.then(|| PanelFocus {
                    receiver,
                    plugin: input_sink::PLUGIN.to_owned(),
                    input: true,
                });
            });
            let mode = if focused {
                Mode::Input
            } else {
                Mode::Navigation
            };
            with_router(|router| {
                router.cancel(Cancel::Focus);
                router.set_mode(receiver, mode);
            });
            defer(|_| show_modes());
        }
        // Режим берётся у маршрутизатора в момент события: клавиша, дошедшая в `Navigation`,
        // принятой не считается.
        KeySinkEvent::Key {
            down,
            key_code,
            mods,
            repeat,
        } => {
            let Some(mode) = with_router(|router| router.mode(&receiver)) else {
                return;
            };
            let record = KeyRecord {
                kind: if down { KeyKind::Down } else { KeyKind::Up },
                key_code,
                mods: Mods {
                    cmd: mods.cmd,
                    ctrl: mods.ctrl,
                    alt: mods.alt,
                    shift: mods.shift,
                },
                repeat,
            };
            INPUT_SINK.with(|sink| sink.borrow_mut().accept(generation, mode, record));
        }
    }
}

/// Дерево галереи с приёмником снято: получатель закрыт вместе с ожиданием второго аккорда,
/// следующий вид получает новое поколение с пустым журналом.
fn on_sink_retired() {
    let closed = ModeReceiver::GalleryInput(sink_generation());
    KEY_PANEL.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.as_ref().is_some_and(|focus| focus.receiver == closed) {
            *slot = None;
        }
    });
    with_router(|router| router.closed(&closed));
    INPUT_SINK.with(|sink| sink.borrow_mut().rebuilt());
}

fn input_event(record: &KeyRecord) -> InputEventView {
    InputEventView {
        kind: match record.kind {
            KeyKind::Down => InputEventKind::Down,
            KeyKind::Up => InputEventKind::Up,
        },
        key_code: record.key_code,
        cmd: record.mods.cmd,
        ctrl: record.mods.ctrl,
        alt: record.mods.alt,
        shift: record.mods.shift,
        repeat: record.repeat,
    }
}

fn wire_panel_mode(mode: Mode) -> PanelMode {
    match mode {
        Mode::Navigation => PanelMode::Navigation,
        Mode::Input => PanelMode::Input,
    }
}

/// Режим панели по маршрутизатору; занятый маршрутизатор — `Navigation`.
fn panel_mode(panel: PanelId) -> Mode {
    with_router(|router| router.mode(&ModeReceiver::Panel(panel))).unwrap_or(Mode::Navigation)
}

/// Точки истории по состоянию зеркала после применённой доставки.
fn observe_history() {
    MIRROR.with(|mirror| {
        if let Some(mirror) = mirror.borrow().as_ref() {
            HISTORY.with(|history| history.borrow_mut().observe(mirror.state(), panel_mode));
        }
    });
}

/// Действие `history.*`: шаг по истории активного воркспейса штатными командами ядра. Цель в
/// открытой рабочей области — одна `panel.focus`, в другой — `panel.focus`, затем `workbench.open`:
/// фокус открытой области между ними не меняется. Скрытое окно, галерея, отсутствие ядра и
/// история без цели — действовать не на что. Курсор встаёт на цель до ответа ядра, отказ его
/// возвращает.
fn on_history(step: HistoryStep, source: Option<ReceiptSource>) {
    let tag = source.map(|source| Sent::action(step.keymap_name(), source));
    let shown =
        with_window(|owner| owner.window.is_visible() && owner.layout.is_some()) == Some(true);
    let linked = CORE.with(|slot| slot.borrow().is_some());
    let jump = (shown && linked)
        .then(|| {
            MIRROR.with(|mirror| {
                let mirror = mirror.borrow();
                let state = mirror.as_ref()?.state();
                let jump =
                    HISTORY.with(|history| history.borrow_mut().jump(state, step, panel_mode))?;
                Some((jump, open_workbench(state)))
            })
        })
        .flatten();
    let Some((jump, open)) = jump else {
        return note_receipt(tag, Ending::NotApplicable);
    };
    with_window(|owner| owner.show_status(None));
    let focus = Command::PanelFocus {
        panel: Some(jump.point.panel),
        workbench: None,
        direction: None,
    };
    let next = (open != Some(jump.point.workbench)).then_some(Command::WorkbenchOpen {
        workbench: jump.point.workbench,
    });
    let sent = focus.clone();
    request_jump(focus, move |app, outcome| match (outcome, next) {
        (Ok(_), Some(next)) => {
            let sent = next.clone();
            request_jump(next, move |app, outcome| {
                finish_jump(app, &jump, tag, &sent, outcome);
            });
        }
        (outcome, _) => finish_jump(app, &jump, tag, &sent, outcome),
    });
}

/// Команда шага истории: исход приходит в очередь главного потока.
fn request_jump(
    command: Command,
    done: impl FnOnce(&App, Result<Reply, Failure>) + Send + 'static,
) {
    CORE.with(|slot| match slot.borrow().as_ref() {
        Some(link) => link.request(TreeScope::All, command, move |outcome| {
            defer(move |app| done(app, outcome));
        }),
        None => defer(move |app| done(app, Err(Failure::NoCore))),
    });
}

/// Конец шага истории: одна запись кольца квитанций. Отказ возвращает курсор и показывает причину
/// в строке статуса.
fn finish_jump(
    app: &App,
    jump: &Jump,
    tag: Option<Sent>,
    sent: &Command,
    outcome: Result<Reply, Failure>,
) {
    let failure = match outcome {
        Ok(reply) => return note_receipt(tag, Ending::Reply(&reply)),
        Err(failure) => failure,
    };
    HISTORY.with(|history| history.borrow_mut().undo(jump));
    match failure {
        Failure::Core(error) => {
            on_refused(app, sent, &error);
            note_receipt(tag, Ending::Refused(&error));
        }
        Failure::NoReply | Failure::NoCore => {
            note_receipt(tag, Ending::NoReply);
            owner::say_err(format_args!(
                "shellio: {} отклонена: ядро не ответило",
                sent.name()
            ));
            with_window(|owner| owner.show_status(Some("Ядро не ответило")));
            refresh_layout(app);
        }
    }
}

/// Чтение `ui.history`: точки активного воркспейса и курсор. `None` — окна нет.
fn history_view() -> Option<HistoryView> {
    with_window(|_| ())?;
    Some(MIRROR.with(|mirror| {
        let mirror = mirror.borrow();
        let state = mirror.as_ref().map(Mirror::state);
        HISTORY.with(|history| {
            let history = history.borrow();
            let list = state
                .and_then(|state| history.of_active(state))
                .map(|(_, list)| list);
            HistoryView {
                pid: std::process::id(),
                workspace: state.and_then(|state| state.window.active_workspace),
                points: list
                    .map(|list| {
                        list.points()
                            .iter()
                            .map(|point| HistoryPoint {
                                workbench: point.workbench,
                                panel: point.panel,
                                mode: wire_panel_mode(point.mode),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                cursor: list.and_then(|list| list.cursor()),
            }
        })
    }))
}

/// Намерение строки фильтра панели `panel`: ввод, `Enter` или `Esc`. Закрытая строка прерывает
/// ввод без события поля (`abortEditing` конец ввода не объявляет), поэтому режим панели
/// согласуется здесь: без поля с вводом она возвращается в `Navigation`.
fn on_filter_row(panel: PanelId, intent: TextFieldIntent) {
    let closed = with_window(|owner| {
        owner
            .layout
            .as_mut()
            .is_some_and(|layout| layout.filter_intent(panel, intent))
    });
    if closed == Some(true) {
        follow_field();
    }
}

/// Намерение строки фильтра части `part` вида Home поколения `view`: как у строки панели
/// ([`on_filter_row`]), закрытая строка согласует режим части.
fn on_home_filter_row(view: u64, part: shellio::home::HomePart, intent: TextFieldIntent) {
    let closed = with_window(|owner| {
        owner
            .layout
            .as_mut()
            .is_some_and(|layout| layout.home_filter_intent(view, part, intent))
    });
    if closed == Some(true) {
        follow_field();
    }
}

/// Пункт `row` меню «Вид → Открыть панель»: одна команда `panel.open` в рабочую область, открытую
/// в момент нажатия. Экземпляр ищет актор, завершение команды пишется в кольцо квитанций. Без
/// открытой рабочей области пункт недоступен, и нажатие ничего не делает. Скрытое окно пункт не
/// получает, как пункты зон: панель не открывается там, где её не видно.
fn on_open_panel(app: &App, row: usize) {
    let plugin = with_window(|owner| {
        if !owner.window.is_visible() {
            return None;
        }
        owner.open_rows.get(row).copied()
    })
    .flatten();
    let Some(plugin) = plugin else {
        return;
    };
    let command = MIRROR.with(|mirror| {
        let mirror = mirror.borrow();
        scene::open_panel_command(mirror.as_ref()?.state(), plugin)
    });
    if let Some(command) = command {
        let sent = Sent::opened(&command, ReceiptSource::Menu);
        send_ui(app, command, sent);
    }
}

/// Конец перетаскивания разделителя: одна команда `layout.resize`. Разделитель, который размер не
/// меняет, возвращается на место модели.
fn on_drag(app: &App, split: SplitId, drag: SplitDrag) {
    let command = with_window(|owner| {
        owner.show_status(None);
        let command = owner
            .layout
            .as_ref()
            .and_then(LayoutUi::scene)
            .and_then(|scene| scene::resize_command(scene, split, drag.divider, drag.position));
        if command.is_none() {
            owner.render_layout(app);
        }
        command
    })
    .flatten();
    if let Some(command) = command {
        send_ui(app, command, None);
    }
}

/// Запрос `ui` управляющего API. Без окна — `no_ui`. Действие выполняет [`handle`]; `app.quit`
/// отвечает квитанцией до `terminate:`, который [`App::terminate`] ставит таймером цикла.
pub fn request(app: &App, request: UiRequest) -> Result<UiReply, UiRefusal> {
    let name = request.name();
    if let UiRequest::Gallery(command) = request {
        return with_window(|owner| owner.gallery_command(app, command))
            .unwrap_or(Err(UiRefusal::NoUi));
    }
    let reply = match request {
        UiRequest::Window => {
            let revision = MIRROR.with(|mirror| mirror.borrow().as_ref().map(|m| m.revision().0));
            with_window(|owner| UiReply::Window(Box::new(owner.window_view(app, revision))))
        }
        UiRequest::Inspect => with_window(|owner| UiReply::Inspect(Box::new(owner.inspect_view()))),
        UiRequest::Stats => {
            let reply = with_window(|owner| UiReply::Stats(Box::new(owner.stats_view())));
            // Отложенные освобождения AppKit ждут в пуле `run` очередного события: следующее чтение
            // считает живые объекты уже после слива, и утечку не путает с ожиданием ввода.
            app.drain_event_pool();
            reply
        }
        UiRequest::Receipts { after } => with_window(|_| ()).map(|()| {
            UiReply::Receipts(CORE.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .map(|link| link.receipts.borrow().view(after))
                    .unwrap_or_default()
            }))
        }),
        UiRequest::Mode => mode_view().map(UiReply::Mode),
        UiRequest::History => history_view().map(UiReply::History),
        UiRequest::InputJournal => {
            return with_window(|owner| owner.input_journal()).unwrap_or(Err(UiRefusal::NoUi));
        }
        UiRequest::Command(command) => {
            let owner = with_window(|_| ());
            owner.and_then(|()| {
                handle(app, command, None);
                with_window(|owner| owner.accepted(command))
            })
        }
        UiRequest::KeymapRecord(record) => {
            let owner = with_window(|_| ());
            owner.and_then(|()| {
                on_keymap_record(app, &record, None);
                with_window(|owner| owner.accepted_named(shellio_control::KEYMAP_RECORD))
            })
        }
        UiRequest::Filter { text } => {
            let owner = with_window(|_| ());
            owner.and_then(|()| {
                on_filter(app, Some(&text), None);
                with_window(|owner| owner.accepted(UiCommand::PanelFilter))
            })
        }
        UiRequest::Picker { query } => {
            let owner = with_window(|_| ());
            owner.and_then(|()| {
                on_project_picker(Some(query), None);
                with_window(|owner| owner.accepted(UiCommand::ProjectPicker))
            })
        }
        UiRequest::AddForm { tab } => {
            let owner = with_window(|_| ());
            owner.and_then(|()| {
                on_add_form(tab, None);
                with_window(|owner| owner.accepted(UiCommand::ProjectAddForm))
            })
        }
        UiRequest::Manage { section, query } => {
            let owner = with_window(|_| ());
            owner.and_then(|()| {
                let context = CatalogContext {
                    section: projections::page_section(section),
                    query,
                };
                on_projects_manage(app, None, Some(&context));
                with_window(|owner| owner.accepted(UiCommand::ProjectsManage))
            })
        }
        UiRequest::Cell { contrast, motion } => {
            with_window(|owner| owner.set_cell(contrast, motion))
        }
        UiRequest::WindowSize { width, height } => {
            with_window(|owner| owner.set_window_size(app, name, width, height))
        }
        UiRequest::Latency { ticks } => with_window(|owner| {
            owner.reset_latency(ticks);
            owner.accepted_named(name)
        }),
        UiRequest::Overlay => overlay_view().map(|view| UiReply::Overlay(Box::new(view))),
        UiRequest::Notifications => with_window(|_| ()).map(|()| {
            UiReply::Notifications(
                NOTIFICATIONS
                    .with(|stream| stream.borrow().view(std::process::id(), active_workspace())),
            )
        }),
        UiRequest::NotificationRun { id } => with_window(|_| ())
            .map(|()| UiReply::Notification(notification_run(NotificationId(id), None))),
        UiRequest::PaletteOpen { query, category } => with_window(|_| ()).and_then(|()| {
            let command = UiCommand::OverlayOpen(OverlayKind::Palette);
            handle(app, command, None);
            OVERLAY.with(|state| {
                let mut state = state.borrow_mut();
                if state.kind == Some(OverlayKind::Palette)
                    && let Some(palette) = state.palette.as_mut()
                {
                    if let Some(query) = &query {
                        palette.set_query(query);
                    }
                    if let Some(category) = category {
                        palette.set_category(model_category(category));
                    }
                    let typed = !palette.query().is_empty();
                    with_router(|router| router.set_typed(typed));
                }
            });
            show_palette();
            with_window(|owner| {
                if let (Some(view), Some(text)) = (owner.palette.as_ref(), query.as_deref()) {
                    view.set_query(text);
                }
                owner.bump();
                owner.accepted(command)
            })
        }),
        UiRequest::OverlayClose(kind) => with_window(|_| ()).and_then(|()| {
            close_overlay(kind);
            with_window(|owner| owner.accepted_named(name))
        }),
        UiRequest::CmdlineRun { text } => with_window(|_| ())
            .and_then(|()| cmdline_run(app, text))
            .map(|run| UiReply::Cmdline(Box::new(run))),
        UiRequest::MoveLock { projects, on } => {
            with_window(|_| ()).ok_or(UiRefusal::NoUi)?;
            move_lock(projects, on)?;
            with_window(|owner| owner.accepted_named(name))
        }
        UiRequest::NotificationsHold { on } => with_window(|owner| {
            NOTIFICATIONS.with(|stream| stream.borrow_mut().hold(on));
            owner.accepted_named(name)
        }),
        UiRequest::Drop { path } => {
            let delivered = with_window(|owner| owner.window.drop_path(&path));
            match delivered {
                Some(true) => with_window(|owner| owner.accepted_named(name)),
                _ => None,
            }
        }
        UiRequest::Gallery(_) => None,
    };
    reply.ok_or(UiRefusal::NoUi)
}

/// Единый обработчик действий интерфейса: меню, кнопка заголовка и CLI. `source` — источник для
/// кольца квитанций: клавиша, меню или кнопка; вызов CLI записи не оставляет.
pub fn handle(app: &App, command: UiCommand, source: Option<ReceiptSource>) {
    let done = || {
        note_receipt(
            source.map(|source| Sent::action(command.keymap_name(), source)),
            Ending::Done,
        )
    };
    match command {
        // Тела панелей скрытого окна неактивны.
        UiCommand::WindowClose => {
            // Скрытое окно наложения не держит: модальный слой закрывается с возвратом источника.
            let open = with_router(|router| router.modal().map(|modal| modal.kind)).flatten();
            if let Some(kind) = open {
                close_overlay(kind);
            }
            with_window(|owner| {
                owner.close_popover();
                owner.close_sheet();
                owner.window.hide();
                owner.render_layout(app);
            });
            done();
        }
        // Вне состояния окна: `terminate:` спрашивает делегата приложения на следующем обороте цикла.
        UiCommand::AppQuit => {
            done();
            app.terminate();
        }
        UiCommand::AppearanceSet(_) | UiCommand::AppearanceCycle => on_appearance(command, source),
        UiCommand::LayoutToggle(target) => on_toggle(app, target, source),
        UiCommand::List(action) => on_list(action, source),
        UiCommand::PanelFilter => on_filter(app, None, source),
        UiCommand::Mode(action) => on_mode(action, source),
        UiCommand::History(step) => on_history(step, source),
        UiCommand::OverlayOpen(kind) => on_overlay_open(app, kind, source),
        UiCommand::NotificationsOpen => on_notifications_open(source),
        UiCommand::ProjectsManage => on_projects_manage(app, source, None),
        UiCommand::WorkspacePopover => on_workspace_popover(source),
        UiCommand::ProjectPicker => on_project_picker(None, source),
        UiCommand::ProjectAddForm => on_add_form(AddFormTab::Folders, source),
        UiCommand::WorkbenchSwitcher => on_workbench_switcher(source),
        UiCommand::WorkbenchNew => on_workbench_new(source),
    }
}

/// Тело переключателя по модели: строка «Сейчас», запрос и две колонки — проекты со значком
/// папки и числом репозиториев, рабочие области выбранного проекта со значком сетки. Выбранная
/// строка колонки — её курсор.
fn switcher_body(state: &State, switcher: &Switcher) -> SwitcherBodyState {
    fn column<Id: std::fmt::Display>(
        title: &str,
        prefix: &str,
        icon: &str,
        lines: Vec<switcher::Line<Id>>,
        empty: &str,
    ) -> SwitcherColumnState {
        let selected = lines.iter().position(|line| line.on);
        SwitcherColumnState {
            title: title.to_owned(),
            rows: lines
                .into_iter()
                .map(|line| PopoverRow {
                    id: format!("{prefix}{}", line.id),
                    title: line.title,
                    sub: line.sub,
                    trail: None,
                    count: 0,
                    action: true,
                    lead: Some(PopoverLead::Icon(icon.to_owned())),
                    key: None,
                    separated: false,
                })
                .collect(),
            selected,
            empty: empty.to_owned(),
        }
    }
    let projects_title = if switcher.query().trim().is_empty() {
        switcher::RECENT
    } else {
        switcher::PROJECTS
    };
    SwitcherBodyState {
        now: switcher.now(state).map(|now| SwitcherNowState {
            project: now.project_title,
            area: now.workbench_title,
            removed: now.removed,
        }),
        query: switcher.query().to_owned(),
        placeholder: switcher::PLACEHOLDER.to_owned(),
        columns: [
            column(
                projects_title,
                SWITCHER_PROJECT,
                "folder",
                switcher.project_lines(state),
                switcher::NOTHING_FOUND,
            ),
            column(
                switcher::WORKBENCHES,
                SWITCHER_WORKBENCH,
                "grid",
                switcher.workbench_lines(state),
                switcher::FIRST_WORKBENCH,
            ),
        ],
    }
}

/// Строки переключателя для `ui.overlay`: «Сейчас» (без действия) и «Вернуть» у убранного
/// текущего, затем проекты колонки и рабочие области выбранного проекта. Вид показывает их телом
/// [`switcher_body`].
fn switcher_rows(state: &State, switcher: &Switcher) -> Vec<PopoverRow> {
    let row = |id: String, title: String, sub: Option<String>, on: bool| PopoverRow {
        id,
        title,
        sub,
        trail: None,
        count: 0,
        action: true,
        lead: Some(PopoverLead::Check(on)),
        key: None,
        separated: false,
    };
    let now = switcher.now(state);
    let mut rows = vec![PopoverRow {
        id: SWITCHER_NOW.to_owned(),
        title: match &now {
            Some(now) => format!(
                "Сейчас: {} · {}{}",
                now.project_title,
                now.workbench_title,
                if now.removed { " · Убран" } else { "" }
            ),
            None => "Проект не открыт".to_owned(),
        },
        sub: None,
        trail: None,
        count: 0,
        action: false,
        lead: None,
        key: None,
        separated: false,
    }];
    if now.as_ref().is_some_and(|now| now.removed) {
        rows.push(row(
            SWITCHER_RESTORE.to_owned(),
            "Вернуть".to_owned(),
            None,
            false,
        ));
    }
    let projects = switcher.project_lines(state);
    let first = rows.len();
    rows.extend(projects.into_iter().map(|line| {
        row(
            format!("{SWITCHER_PROJECT}{}", line.id),
            line.title,
            line.sub,
            line.on,
        )
    }));
    if let Some(row) = rows.get_mut(first) {
        row.separated = true;
    }
    let first = rows.len();
    rows.extend(switcher.workbench_lines(state).into_iter().map(|line| {
        row(
            format!("{SWITCHER_WORKBENCH}{}", line.id),
            line.title,
            line.sub,
            line.on,
        )
    }));
    if let Some(row) = rows.get_mut(first) {
        row.separated = true;
    }
    rows
}

/// Id строк переключателя.
const SWITCHER_NOW: &str = "now";
const SWITCHER_RESTORE: &str = "restore";
const SWITCHER_PROJECT: &str = "p:";
const SWITCHER_WORKBENCH: &str = "w:";

/// Действие `workbench.switcher` (`S.switcher` прототипа): переключатель «Проект и рабочая
/// область» у кнопки воркспейса. Повтор при открытом переключателе закрывает его. Скрытое окно,
/// галерея, открытое модальное наложение и окно без воркспейса — показывать нечего.
fn on_workbench_switcher(source: Option<ReceiptSource>) {
    let tag = source.map(|source| Sent::action(UiCommand::WorkbenchSwitcher.keymap_name(), source));
    let open =
        with_window(|owner| matches!(owner.popover.owner(), Some(PopoverOwner::Switcher(_))));
    if open == Some(true) {
        with_window(|owner| {
            owner.close_popover();
            owner.bump();
        });
        return note_receipt(tag, Ending::Done);
    }
    let modal = with_router(|router| router.modal().is_some()).unwrap_or(false);
    let shown = with_window(|owner| owner.window.is_visible() && owner.gallery.is_none());
    let opened = with_mirror_state(|state| {
        let state = state?;
        let switcher = Switcher::open(state)?;
        let body = switcher_body(state, &switcher);
        let rows = switcher_rows(state, &switcher);
        Some((switcher, body, rows))
    });
    let Some((switcher, body, lines)) = opened else {
        return note_receipt(tag, Ending::NotApplicable);
    };
    if modal || shown != Some(true) {
        return note_receipt(tag, Ending::NotApplicable);
    }
    let workspace = switcher.workspace();
    with_window(|owner| {
        let open = SwitcherOpen {
            workspace,
            content: PopoverContent {
                ck: switcher::CK.to_owned(),
                title: Some(switcher::TITLE.to_owned()),
                width: Some(switcher::WIDTH),
                body: 0.0,
                hint: None,
            },
            body,
            lines,
            anchor: owner.window.chrome().workspace_anchor(),
        };
        owner.popover.open_switcher(&owner.window, open);
        with_router(|router| router.open_switcher());
        SWITCHER.with(|slot| *slot.borrow_mut() = Some(switcher));
        owner.bump();
    });
    note_receipt(tag, Ending::Done);
}

/// Клавиша открытого переключателя (`onKey` прототипа): `Esc` слой уже снял, колонка и шаг
/// меняют выбор модели, `Enter` открывает выбранное тем же путём, что щелчок; `Tab` ведёт фокус
/// по полю и «Вернуть», `Enter` и `Space` на «Вернуть» нажимают её.
fn on_switcher_key(app: &App, intent: SwitcherIntent) {
    let opened = with_window(|owner| match owner.popover.owner() {
        Some(PopoverOwner::Switcher(opened)) => Some(opened),
        _ => None,
    })
    .flatten();
    match intent {
        SwitcherIntent::Cancel => {
            with_window(|owner| owner.bump());
        }
        SwitcherIntent::FocusNext | SwitcherIntent::FocusPrevious => {
            with_window(|owner| {
                if owner
                    .popover
                    .switcher_focus_step(intent == SwitcherIntent::FocusNext)
                {
                    owner.bump();
                }
            });
        }
        SwitcherIntent::Press => {
            with_window(|owner| owner.popover.switcher_press());
        }
        SwitcherIntent::Column(column) => {
            let column = match column {
                BodyColumn::Projects => Column::Projects,
                BodyColumn::Workbenches => Column::Workbenches,
            };
            change_switcher(|state, switcher| switcher.set_column(state, column));
        }
        SwitcherIntent::Step(down) => {
            change_switcher(|state, switcher| switcher.step(state, if down { 1 } else { -1 }));
        }
        SwitcherIntent::Open => {
            if let Some(opened) = opened {
                go_switcher(app, opened);
            }
        }
        SwitcherIntent::Field | SwitcherIntent::Pass | SwitcherIntent::Swallow => {}
    }
}

/// Меняет модель открытого переключателя по зеркалу; вид следует за ней.
fn change_switcher(change: impl FnOnce(&State, &mut Switcher)) {
    with_mirror_state(|state| {
        let state = state?;
        SWITCHER.with(|slot| {
            let mut slot = slot.try_borrow_mut().ok()?;
            change(state, slot.as_mut()?);
            Some(())
        })
    });
    with_window(|owner| owner.bump());
}

/// `Enter` переключателя (`go` прототипа): выбранная область — `workbench.open`, проект без
/// областей — `project.open`; отказ — сообщение строки статуса без команды.
fn go_switcher(app: &App, opened: WorkspaceId) {
    let picked = with_mirror_state(|state| {
        let state = state?;
        if state.window.active_workspace != Some(opened) {
            return Some(Err(switcher::Refused::Stale));
        }
        SWITCHER.with(|slot| Some(slot.try_borrow().ok()?.as_ref()?.go(state)))
    });
    finish_switcher(
        app,
        picked.map(|picked| picked.map(Some)),
        ReceiptSource::Key,
    );
}

/// Намерение тела переключателя: ввод — новый запрос модели, щелчок по строке и «Вернуть» — тем
/// же путём, что строки `ui.overlay`.
fn on_switcher_body(app: &App, intent: SwitcherBodyIntent) {
    let opened = with_window(|owner| match owner.popover.owner() {
        Some(PopoverOwner::Switcher(opened)) => Some(opened),
        _ => None,
    })
    .flatten();
    let Some(opened) = opened else {
        return;
    };
    match intent {
        SwitcherBodyIntent::Query(query) => {
            change_switcher(|state, switcher| switcher.set_query(state, query));
        }
        SwitcherBodyIntent::Row(column, at) => {
            let row = with_window(|owner| {
                let body = owner.popover.switcher_state()?;
                let column = match column {
                    BodyColumn::Projects => 0,
                    BodyColumn::Workbenches => 1,
                };
                body.columns[column].rows.get(at).map(|row| row.id.clone())
            })
            .flatten();
            if let Some(row) = row {
                run_switcher_row(app, opened, &row, ReceiptSource::Button);
            }
        }
        SwitcherBodyIntent::Restore => {
            run_switcher_row(app, opened, SWITCHER_RESTORE, ReceiptSource::Button);
        }
    }
}

/// Строка `row` переключателя, открытого в `opened`. Проект выбирается и показывает свои области,
/// переключатель остаётся открытым; область открывается `workbench.open`, «Вернуть» —
/// `project.restore` убранного текущего. Отказ — сообщение строки статуса без команды.
fn run_switcher_row(app: &App, opened: WorkspaceId, row: &str, source: ReceiptSource) {
    let picked = with_mirror_state(|state| {
        let state = state?;
        if state.window.active_workspace != Some(opened) {
            return Some(Err(switcher::Refused::Stale));
        }
        SWITCHER.with(|slot| {
            let mut slot = slot.try_borrow_mut().ok()?;
            let switcher = slot.as_mut()?;
            if let Some(id) = row.strip_prefix(SWITCHER_PROJECT) {
                let project = id.parse().ok()?;
                switcher.select_project(state, project);
                return Some(Ok(None));
            }
            if let Some(id) = row.strip_prefix(SWITCHER_WORKBENCH) {
                let workbench = id.parse().ok()?;
                return Some(switcher.open_workbench(state, workbench).map(Some));
            }
            match row {
                SWITCHER_RESTORE => Some(switcher.restore(state).map(Some)),
                _ => None,
            }
        })
    });
    finish_switcher(app, picked, source);
}

/// Исход выбора переключателя: выбор проекта оставляет его открытым, команда закрывает его и
/// уходит ядру, отказ закрывает его с сообщением строки статуса.
fn finish_switcher(
    app: &App,
    picked: Option<Result<Option<Command>, switcher::Refused>>,
    source: ReceiptSource,
) {
    let name = UiCommand::WorkbenchSwitcher.keymap_name();
    match picked {
        Some(Ok(None)) => {
            with_window(|owner| owner.bump());
            note_receipt(Some(Sent::action(name, source)), Ending::Done);
        }
        Some(Ok(Some(command))) => {
            with_window(|owner| {
                owner.close_popover();
                owner.bump();
            });
            let sent = Sent::command(name, &command, source);
            send_ui(app, command, Some(sent));
        }
        Some(Err(refused)) => {
            with_window(|owner| {
                owner.close_popover();
                owner.show_status(Some(refused.message()));
                owner.bump();
            });
            note_receipt(Some(Sent::action(name, source)), Ending::NotApplicable);
        }
        None => note_receipt(Some(Sent::action(name, source)), Ending::NotApplicable),
    }
}

/// Выборы формы новой рабочей области: шаблоны с выбранным «Терминал» и выключенный переключатель
/// worktree, все недоступны с объяснением до P3.1.
fn workbench_choices() -> SheetFormChoices {
    let option = |id: &str, title: &str, sub: &str, on, control, help: &str, spaced| {
        SheetPart::Option(SheetOption {
            id: id.to_owned(),
            title: title.to_owned(),
            sub: Some(sub.to_owned()),
            on,
            control,
            enabled: false,
            help: Some(help.to_owned()),
            spaced,
        })
    };
    let mut parts: Vec<SheetPart> = workbench_form::TEMPLATES
        .iter()
        .enumerate()
        .map(|(at, (id, title, sub))| {
            option(
                id,
                title,
                sub,
                at == 0,
                OptionControl::Radio,
                workbench_form::TEMPLATES_LATER,
                false,
            )
        })
        .collect();
    parts.push(option(
        workbench_form::WORKTREE,
        workbench_form::WORKTREE_TITLE,
        workbench_form::WORKTREE_SUB,
        false,
        OptionControl::Toggle,
        workbench_form::WORKTREE_LATER,
        true,
    ));
    SheetFormChoices {
        label: workbench_form::START_LABEL.to_owned(),
        parts,
    }
}

/// Состав sheet формы новой рабочей области с именем `name` в поле.
fn workbench_content(view: &workbench_form::View, name: &str) -> SheetContent {
    SheetContent {
        ck: workbench_form::CK.to_owned(),
        icon: Some(workbench_form::ICON.to_owned()),
        title: workbench_form::TITLE.to_owned(),
        sub: Some(view.sub.clone()),
        note: None,
        width: Some(workbench_form::WIDTH),
        body: SheetBodyContent::Form(SheetForm {
            label: workbench_form::NAME_LABEL.to_owned(),
            value: name.to_owned(),
            placeholder: workbench_form::PLACEHOLDER.to_owned(),
            choices: Some(workbench_choices()),
            order: None,
            note: None,
        }),
        buttons: form_buttons(&view.actions),
    }
}

/// Действие `workbench.new` (`S.newWorkbench` прототипа): форма новой рабочей области в проекте с
/// фокусом с полем в фокусе и признаком sheet в акторе. Без открытого проекта — сообщение строки
/// статуса. Скрытое окно, галерея и модальное наложение — открывать нечего.
fn on_workbench_new(source: Option<ReceiptSource>) {
    let tag = source.map(|source| Sent::action(UiCommand::WorkbenchNew.keymap_name(), source));
    let modal = with_router(|router| router.modal().is_some()).unwrap_or(false);
    let shown = with_window(|owner| owner.window.is_visible() && owner.gallery.is_none());
    if modal || shown != Some(true) {
        return note_receipt(tag, Ending::NotApplicable);
    }
    let opened = with_mirror_state(|state| {
        let state = state?;
        let project = workbench_form::project_in_focus(state)?;
        Some((project, workbench_form::view(state, project, "")?))
    });
    let Some((project, view)) = opened else {
        with_window(|owner| {
            owner.show_status(Some(workbench_form::NO_PROJECT));
            owner.bump();
        });
        return note_receipt(tag, Ending::NotApplicable);
    };
    with_window(|owner| {
        owner.sheet.set_form_name(String::new());
        owner.open_sheet(SheetOpen {
            owner: SheetOwner::Workbench(project),
            content: workbench_content(&view, ""),
        });
        owner.bump();
    });
    note_receipt(tag, Ending::Done);
}

/// Действие номер `index` формы новой рабочей области проекта `project` с именем `name`,
/// проверенное по зеркалу в момент нажатия. Занятое имя — сообщение, форма остаётся открытой.
/// `workbench.create` идёт после закрытия формы, за ответом — `workbench.open` новой области.
fn run_workbench_action(project: ProjectId, name: &str, index: usize) {
    let run = with_mirror_state(|state| Some(workbench_form::run(state?, project, name, index)));
    let command = match run {
        Some(Ok(workbench_form::Run::Create(command))) => command,
        Some(Ok(workbench_form::Run::Cancel)) => {
            with_window(|owner| {
                owner.close_sheet();
                owner.bump();
            });
            return;
        }
        Some(Err(refused)) => {
            with_window(|owner| {
                if refused == workbench_form::Refused::Gone {
                    owner.close_sheet();
                }
                owner.show_status(Some(&refused.message()));
                owner.bump();
            });
            return;
        }
        None => return,
    };
    with_window(|owner| {
        owner.finish_sheet(Closing::Action(index));
        owner.bump();
    });
    let tag = Some(Sent::command(
        UiCommand::WorkbenchNew.keymap_name(),
        &command,
        ReceiptSource::Button,
    ));
    let sent = command.clone();
    request_jump(command, move |app, outcome| match outcome {
        Ok(reply) => {
            note_receipt(tag, Ending::Reply(&reply));
            if let ReplyValue::Command(CommandValue::Workbench { workbench }) = reply.value {
                let open = Command::WorkbenchOpen { workbench };
                let sent = Sent::command(open.name(), &open, ReceiptSource::Button);
                send_ui(app, open, Some(sent));
            }
        }
        Err(Failure::Core(error)) => {
            if !on_refused(app, &sent, &error) {
                note_receipt(tag, Ending::Refused(&error));
            }
        }
        Err(Failure::NoReply | Failure::NoCore) => {
            note_receipt(tag, Ending::NoReply);
            with_window(|owner| owner.show_status(Some("Ядро не ответило")));
        }
    });
}

/// Действие `project.add_form` (`S.projAdd` прототипа): форма добавления каталога активного
/// воркспейса на вкладке `tab`. Окно без воркспейса и неоткрывшаяся форма — квитанция «не
/// применимо».
fn on_add_form(tab: AddFormTab, source: Option<ReceiptSource>) {
    let tag = source.map(|source| Sent::action(UiCommand::ProjectAddForm.keymap_name(), source));
    let active = with_mirror_state(|state| {
        let state = state?;
        state
            .live_workspace(state.window.active_workspace?)
            .map(|workspace| workspace.id)
    });
    let opened = active.is_some_and(|workspace| open_add_form(workspace, tab.into()));
    let ending = if opened {
        Ending::Done
    } else {
        Ending::NotApplicable
    };
    note_receipt(tag, ending);
}

/// Форма добавления каталога воркспейса `workspace` на вкладке `tab`: один обработчик строк
/// добавления выбора, пустого воркспейса выбора, кнопок и клавиши каталога и действия
/// `project.add_form`. Открытие sheet снимает поповер. Скрытое окно, галерея и открытое модальное
/// наложение — `false`.
fn open_add_form(workspace: WorkspaceId, tab: catalog_form::Tab) -> bool {
    open_catalog(Stage::Add(catalog_form::Add::new(workspace, tab)))
}

/// Действие `workspace.popover` (`S.wsPopover` прототипа): поповер у кнопки воркспейса со строками
/// активного воркспейса. Повтор при открытом поповере воркспейса закрывает его. Скрытое окно,
/// галерея, открытое модальное наложение и окно без воркспейса — показывать нечего.
fn on_workspace_popover(source: Option<ReceiptSource>) {
    let tag = source.map(|source| Sent::action(UiCommand::WorkspacePopover.keymap_name(), source));
    let open =
        with_window(|owner| matches!(owner.popover.owner(), Some(PopoverOwner::Workspace(_))));
    if open == Some(true) {
        with_window(|owner| {
            owner.close_popover();
            owner.bump();
        });
        return note_receipt(tag, Ending::Done);
    }
    let modal = with_router(|router| router.modal().is_some()).unwrap_or(false);
    let shown = with_window(|owner| owner.window.is_visible() && owner.gallery.is_none());
    let lines = MIRROR.with(|mirror| {
        let mirror = mirror.borrow();
        let state = mirror.as_ref()?.state();
        let workspace = state.window.active_workspace?;
        let marks = attention_marks(state)?;
        Some((
            workspace,
            workspace_popover::lines(state, workspace, &marks),
        ))
    });
    let Some((workspace, lines)) = lines.filter(|(_, lines)| !lines.is_empty()) else {
        return note_receipt(tag, Ending::NotApplicable);
    };
    if modal || shown != Some(true) {
        return note_receipt(tag, Ending::NotApplicable);
    }
    with_window(|owner| {
        let open = PopoverOpen {
            owner: PopoverOwner::Workspace(workspace),
            content: PopoverContent {
                ck: workspace_popover::CK.to_owned(),
                title: Some(workspace_popover::TITLE.to_owned()),
                width: Some(workspace_popover::WIDTH),
                body: 0.0,
                hint: None,
            },
            keys: workspace_keys(&lines),
            rows: workspace_rows(lines),
            anchor: owner.window.chrome().workspace_anchor(),
        };
        owner.open_popover(open);
        owner.bump();
    });
    note_receipt(tag, Ending::Done);
}

/// Выбор «Проекты в списке» окна: модель, свой владелец снимков порядка и квитанция открытия.
struct PickerSlot {
    picker: Picker,
    /// Владелец снимков этого выбора: освобождение выбора снимает только его снимки.
    owner: SnapshotOwner,
    /// Квитанция действия, открывшего выбор: пишется, когда первая выдача показана или открытие
    /// не удалось.
    tag: Option<Sent>,
}

/// Действие `project.picker` (`S.projPick` прототипа): выбор «Проекты в списке» активного
/// воркспейса. Открытие берёт снимок порядка, поповер показывается с первой выдачей. Повтор при
/// открытом выборе закрывает его, запрос `query` при открытом выборе — новая выдача на том же
/// снимке. Воркспейс без проектов сразу открывает форму добавления папок. Скрытое окно, галерея,
/// открытое модальное наложение и окно без воркспейса — показывать нечего.
fn on_project_picker(query: Option<String>, source: Option<ReceiptSource>) {
    let tag = source.map(|source| Sent::action(UiCommand::ProjectPicker.keymap_name(), source));
    let open = with_window(|owner| owner.popover.owner() == Some(PopoverOwner::Picker));
    if open == Some(true) {
        match query {
            None => {
                with_window(|owner| {
                    owner.close_popover();
                    owner.bump();
                });
            }
            Some(query) => {
                let next = PICKER.with(|slot| {
                    let mut slot = slot.borrow_mut();
                    let slot = slot.as_mut()?;
                    let read = slot.picker.set_query(query);
                    Some((read, slot.picker.snapshot()?))
                });
                if let Some((read, snapshot)) = next {
                    read_picker(read, Some(snapshot));
                }
            }
        }
        return note_receipt(tag, Ending::Done);
    }
    let modal = with_router(|router| router.modal().is_some()).unwrap_or(false);
    let shown = with_window(|owner| owner.window.is_visible() && owner.gallery.is_none());
    let active = with_mirror_state(|state| {
        let state = state?;
        let workspace = state.live_workspace(state.window.active_workspace?)?.id;
        let any = state
            .projects
            .values()
            .any(|project| project.workspace == workspace && !project.is_removed());
        Some((workspace, any))
    });
    // Воркспейс без проектов выбирать не из чего: сразу форма добавления (`projPick` прототипа).
    if let Some((workspace, false)) = active {
        let opened =
            !modal && shown == Some(true) && open_add_form(workspace, catalog_form::Tab::Folders);
        let ending = if opened {
            Ending::Done
        } else {
            Ending::NotApplicable
        };
        return note_receipt(tag, ending);
    }
    let workspace = active.map(|(workspace, _)| workspace);
    let owner = CORE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|link| link.core.snapshot_owner())
    });
    let (Some(workspace), Some(owner)) = (workspace, owner) else {
        return note_receipt(tag, Ending::NotApplicable);
    };
    if modal || shown != Some(true) {
        return note_receipt(tag, Ending::NotApplicable);
    }
    let mut picker = Picker::new(workspace, query);
    let read = picker.issue();
    let replaced = PICKER.with(|slot| slot.borrow_mut().replace(PickerSlot { picker, owner, tag }));
    if let Some(replaced) = replaced {
        forget_picker(replaced);
    }
    read_picker(read, None);
}

/// Выдача номер `read` открытого выбора вне главного потока: без снимка `snapshot` сначала
/// открывается снимок порядка, затем `query.catalog` с ним. Исход — в очередь главного потока.
fn read_picker(read: u64, snapshot: Option<SnapshotId>) {
    let Some((picker, owner)) = PICKER.with(|slot| {
        let slot = slot.borrow();
        let slot = slot.as_ref()?;
        Some((slot.picker.clone(), slot.owner))
    }) else {
        return;
    };
    let link = CORE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|link| (link.core.clone(), link.runtime.clone()))
    });
    let Some((core, runtime)) = link else {
        return defer(move |app| picker_page(app, owner, read, Err(Failure::NoCore)));
    };
    let workspace = picker.workspace();
    runtime.spawn(async move {
        let snapshot = match snapshot {
            Some(snapshot) => Ok(snapshot),
            None => match core
                .snapshot_open(owner, TreeScope::Workspace(workspace), workspace)
                .await
            {
                Ok(Reply {
                    value: ReplyValue::Command(CommandValue::Snapshot { snapshot }),
                    ..
                }) => Ok(snapshot),
                Ok(_) => Err(Failure::NoReply),
                Err(error) => Err(Failure::Core(error)),
            },
        };
        let outcome = match snapshot {
            Ok(snapshot) => match core.query(picker.read(snapshot)).await {
                Ok(Reply {
                    value: ReplyValue::Catalog(view),
                    ..
                }) => Ok((snapshot, view)),
                // Снимок открыт, но выдачи нет: снимок принадлежит выбору и освобождается с ним.
                Ok(_) => Err(Failure::NoReply),
                Err(error) => Err(Failure::Core(error)),
            },
            Err(failure) => Err(failure),
        };
        defer(move |app| picker_page(app, owner, read, outcome));
    });
}

/// Исход выдачи номер `read` выбора с владельцем снимков `owner`. Ответ освобождённому выбору
/// снимает его снимок: открытие могло прийти после освобождения. Первая выдача показывает
/// поповер и пишет квитанцию открытия, следующие меняют строки на месте; отказ первой выдачи
/// закрывает выбор.
fn picker_page(
    app: &App,
    owner: SnapshotOwner,
    read: u64,
    outcome: Result<(SnapshotId, Box<CatalogView>), Failure>,
) {
    let current = PICKER.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|slot| slot.owner == owner && slot.picker.last_read() == read)
            .map(|slot| slot.picker.has_page())
    });
    let Some(had_page) = current else {
        let gone = PICKER.with(|slot| {
            slot.borrow()
                .as_ref()
                .is_none_or(|slot| slot.owner != owner)
        });
        if gone {
            release_snapshots(owner);
        }
        return;
    };
    let (snapshot, view) = match outcome {
        Ok(page) => page,
        Err(failure) => {
            let message = match &failure {
                Failure::Core(error) => error.to_string(),
                Failure::NoReply | Failure::NoCore => "ядро не ответило".to_owned(),
            };
            owner::say_err(format_args!("shellio: project.picker отклонено: {message}"));
            if !had_page {
                with_window(|owner| owner.show_status(Some("Выбор проектов не открылся")));
                if let Some(slot) = PICKER.with(|slot| slot.borrow_mut().take()) {
                    forget_picker(slot);
                }
            }
            return;
        }
    };
    PICKER.with(|slot| {
        if let Some(slot) = slot.borrow_mut().as_mut() {
            slot.picker.accept(read, snapshot, &view);
        }
    });
    if had_page {
        return with_window(|owner| owner.bump()).unwrap_or_default();
    }
    open_picker(app);
}

/// Поповер выбора с первой выдачей. Окно, которое с открытия стало скрытым, ушло в галерею или
/// открыло модальное наложение, и сменившийся воркспейс выбор не показывают.
fn open_picker(_app: &App) {
    let modal = with_router(|router| router.modal().is_some()).unwrap_or(false);
    let shown = with_window(|owner| owner.window.is_visible() && owner.gallery.is_none());
    let lines = picker_lines().flatten();
    let (Some(lines), false, Some(true)) = (lines, modal, shown) else {
        if let Some(slot) = PICKER.with(|slot| slot.borrow_mut().take()) {
            forget_picker(slot);
        }
        return;
    };
    let tag = PICKER.with(|slot| slot.borrow_mut().as_mut().and_then(|slot| slot.tag.take()));
    let body = picker_body(&lines);
    with_window(|owner| {
        // Якорь — `+` навигатора, если он на экране, иначе кнопка воркспейса.
        let view = owner.inspect_view();
        let anchor = project_picker::add_anchor(&view.components, view.content.height)
            .map(|frame| PopoverAnchor {
                left: frame.x,
                right: frame.x + frame.width,
                top: frame.y,
                bottom: frame.y + frame.height,
            })
            .or_else(|| owner.window.chrome().workspace_anchor());
        let open = PickerOpen {
            content: PopoverContent {
                ck: project_picker::CK.to_owned(),
                title: Some(project_picker::TITLE.to_owned()),
                width: Some(project_picker::WIDTH),
                body: 0.0,
                hint: Some(project_picker::hint()),
            },
            lines: project_picker::rows(&lines),
            body,
            anchor,
        };
        let cursor = open.body.cursor;
        let rows = owner.popover.open_picker(&owner.window, open);
        with_router(|router| router.open_list_popover(rows, cursor));
        owner.bump();
    });
    note_receipt(tag, Ending::Done);
}

/// Состав тела открытого выбора по строкам `lines`: запрос и курсор — из модели.
fn picker_body(lines: &[project_picker::Line]) -> PickerBodyState {
    let parts = with_mirror_state(|state| {
        let state = state?;
        PICKER.with(|slot| {
            let slot = slot.try_borrow().ok()?;
            let picker = &slot.as_ref()?.picker;
            Some((picker.query().to_owned(), picker.cursor(state)))
        })
    });
    let (query, cursor) = parts.unwrap_or_default();
    project_picker::body(lines, &query, cursor)
}

/// Намерение тела выбора: ввод в поле — новая выдача на том же снимке, щелчок по строке проекта
/// и кнопка подвала — тем же путём, что `Enter` и строки выбора.
fn on_picker_body(app: &App, intent: PickerBodyIntent) {
    match intent {
        PickerBodyIntent::Query(query) => {
            let next = PICKER.with(|slot| {
                let mut slot = slot.borrow_mut();
                let slot = slot.as_mut()?;
                let read = slot.picker.set_query(query);
                Some((read, slot.picker.snapshot()?))
            });
            if let Some((read, snapshot)) = next {
                read_picker(read, Some(snapshot));
            }
            with_window(|owner| owner.bump());
        }
        PickerBodyIntent::Row(at) => {
            if let Some(row) = picker_row(at) {
                run_picker_row(app, &row, ReceiptSource::Button);
            }
        }
        PickerBodyIntent::Button(row) => run_picker_row(app, &row, ReceiptSource::Button),
    }
}

/// Id строки проекта номер `at` открытого выбора по зеркалу.
fn picker_row(at: usize) -> Option<String> {
    picker_lines()
        .flatten()?
        .into_iter()
        .filter(|line| line.checked.is_some())
        .nth(at)
        .map(|line| line.id)
}

/// Курсор открытого выбора на строку проекта номер `at`.
fn set_picker_cursor(at: usize) {
    with_mirror_state(|state| {
        let state = state?;
        PICKER.with(|slot| {
            let mut slot = slot.try_borrow_mut().ok()?;
            Some(slot.as_mut()?.picker.set_cursor(state, at))
        })
    });
}

/// Строки открытого выбора по зеркалу. `None` — выбора или зеркала нет; `Some(None)` — активный
/// воркспейс уже не воркспейс выбора.
fn picker_lines() -> Option<Option<Vec<project_picker::Line>>> {
    with_mirror_state(|state| {
        let state = state?;
        PICKER.with(|slot| {
            let slot = slot.try_borrow().ok()?;
            let picker = &slot.as_ref()?.picker;
            Some(
                (state.window.active_workspace == Some(picker.workspace()))
                    .then(|| picker.lines(state)),
            )
        })
    })
}

/// Выбор закрыт: его снимки освобождаются, неписаная квитанция открытия — «неприменимо».
fn drop_picker() {
    if let Some(slot) = PICKER.with(|slot| slot.borrow_mut().take()) {
        forget_picker(slot);
    }
}

fn forget_picker(slot: PickerSlot) {
    note_receipt(slot.tag, Ending::NotApplicable);
    release_snapshots(slot.owner);
}

/// Освобождает снимки порядка владельца `owner` вне главного потока.
fn release_snapshots(owner: SnapshotOwner) {
    let link = CORE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|link| (link.core.clone(), link.runtime.clone()))
    });
    if let Some((core, runtime)) = link {
        runtime.spawn(async move {
            if let Err(error) = core.snapshot_release(owner).await {
                owner::say_err(format_args!(
                    "shellio: снимок выбора проектов не освобождён: {error}"
                ));
            }
        });
    }
}

/// Строка `row` открытого выбора: галочка переключается по зеркалу в момент нажатия, поповер
/// остаётся открытым. Показ — `project.show`, скрытие — `project.hide` без уведомления, обе в
/// области воркспейса выбора; «Показано 100 из N» — каталог тем же обработчиком, что меню и CLI;
/// «Добавить папку…» и «Найти в папке…» — форма каталога на своей вкладке вместо выбора. Отказ —
/// сообщение строки статуса без команды.
fn run_picker_row(app: &App, row: &str, source: ReceiptSource) {
    let name = UiCommand::ProjectPicker.keymap_name();
    let picked = with_mirror_state(|state| {
        let state = state?;
        PICKER.with(|slot| {
            let slot = slot.borrow();
            let picker = &slot.as_ref()?.picker;
            Some((picker.workspace(), project_picker::pick(state, picker, row)))
        })
    });
    match picked {
        Some((workspace, Ok(project_picker::Pick::Show(project)))) => {
            point_picker(project);
            let run = notifications::Run {
                command: Command::ProjectShow {
                    projects: vec![project],
                    restore: None,
                },
                scope: TreeScope::Workspace(workspace),
                echo: None,
            };
            send_run(name, run, Some(source));
        }
        Some((workspace, Ok(project_picker::Pick::Hide(project)))) => {
            point_picker(project);
            let run = NOTIFICATIONS
                .with(|stream| stream.borrow_mut().quiet_hide(workspace, vec![project]));
            send_run(name, run, Some(source));
        }
        Some((workspace, Ok(project_picker::Pick::Add(tab)))) => {
            // Форма заменяет выбор: открытие sheet снимает поповер.
            let opened = open_add_form(workspace, tab);
            let ending = if opened {
                Ending::Done
            } else {
                Ending::NotApplicable
            };
            note_receipt(Some(Sent::action(name, source)), ending);
        }
        Some((_, Ok(project_picker::Pick::Catalog(context)))) => {
            with_window(|owner| {
                owner.close_popover();
                owner.bump();
            });
            on_projects_manage(app, Some(source), Some(&context));
        }
        Some((_, Err(refused))) => {
            with_window(|owner| owner.show_status(Some(refused.message())));
            note_receipt(Some(Sent::action(name, source)), Ending::NotApplicable);
        }
        None => note_receipt(Some(Sent::action(name, source)), Ending::NotApplicable),
    }
}

/// Галочку проекта `project` переключили (`flip` прототипа): курсор встаёт на его строку, ввод
/// возвращается полю запроса с выделенным текстом.
fn point_picker(project: ProjectId) {
    PICKER.with(|slot| {
        if let Some(slot) = slot.borrow_mut().as_mut() {
            slot.picker.point(project);
        }
    });
    with_window(|owner| {
        owner.popover.select_picker_query();
        owner.bump();
    });
}

/// Строки поповера воркспейса в строках поповера: у воркспейса — место отметки, у действия —
/// значок.
fn workspace_rows(lines: Vec<workspace_popover::Line>) -> Vec<PopoverRow> {
    lines
        .into_iter()
        .map(|line| PopoverRow {
            id: line.id,
            title: line.title,
            sub: line.sub,
            trail: None,
            count: line.attention,
            action: line.action,
            lead: Some(match line.icon {
                Some(icon) => PopoverLead::Icon(icon.to_owned()),
                None => PopoverLead::Check(line.current),
            }),
            key: line.key,
            separated: line.separated,
        })
        .collect()
}

/// Свои клавиши поповера воркспейса: клавиша и строка, которую она нажимает.
fn workspace_keys(lines: &[workspace_popover::Line]) -> Vec<(String, String)> {
    lines
        .iter()
        .filter_map(|line| Some((line.press.clone()?, line.id.clone())))
        .collect()
}

/// Строка `row` поповера воркспейса, открытого в `opened`: выбор проверяется по зеркалу в момент
/// нажатия, смена воркспейса идёт тем же путём, что `Cmd-<n>`, «Управление проектами…» — тем же
/// обработчиком, что меню и CLI. Отказ — сообщение строки статуса без команды.
fn run_workspace_row(app: &App, opened: WorkspaceId, row: &str, source: ReceiptSource) {
    let picked = MIRROR.with(|mirror| {
        let mirror = mirror.borrow();
        let state = mirror.as_ref().map(|mirror| mirror.state());
        state.map(|state| workspace_popover::pick(state, opened, row))
    });
    let name = UiCommand::WorkspacePopover.keymap_name();
    match picked {
        Some(Ok(Pick::Focus(workspace))) => {
            let command = Command::WindowFocusWorkspace { workspace };
            let sent = Sent::command(name, &command, source);
            send_ui(app, command, Some(sent));
        }
        Some(Ok(Pick::Current)) => note_receipt(Some(Sent::action(name, source)), Ending::Done),
        Some(Ok(Pick::Manage)) => handle(app, UiCommand::ProjectsManage, Some(source)),
        Some(Ok(Pick::Switcher)) => handle(app, UiCommand::WorkbenchSwitcher, Some(source)),
        Some(Ok(Pick::New)) => open_workspace_form(Form::New, source),
        Some(Ok(Pick::Edit(workspace))) => open_workspace_form(Form::Edit(workspace), source),
        Some(Err(refused)) => {
            with_window(|owner| owner.show_status(Some(refused.message())));
            note_receipt(Some(Sent::action(name, source)), Ending::NotApplicable);
        }
        None => note_receipt(Some(Sent::action(name, source)), Ending::NotApplicable),
    }
}

/// Активный воркспейс зеркала; `None` — ядра или воркспейса нет.
fn active_workspace() -> Option<WorkspaceId> {
    MIRROR.with(|mirror| {
        mirror
            .borrow()
            .as_ref()
            .and_then(|mirror| mirror.state().window.active_workspace)
    })
}

/// Действие `notifications.open`: поповер «Уведомления» со строками потока активного воркспейса,
/// новые сверху (`toast.list` прототипа). Строка с действием исполняет `notification.run`.
/// Скрытое окно, галерея, открытое модальное наложение и пустой поток — показывать нечего.
fn on_notifications_open(source: Option<ReceiptSource>) {
    let tag = source.map(|source| Sent::action(UiCommand::NotificationsOpen.keymap_name(), source));
    let modal = with_router(|router| router.modal().is_some()).unwrap_or(false);
    let shown = with_window(|owner| owner.window.is_visible() && owner.gallery.is_none());
    let rows = active_workspace()
        .map(|workspace| NOTIFICATIONS.with(|stream| stream.borrow().rows(workspace)))
        .unwrap_or_default();
    if modal || shown != Some(true) || rows.is_empty() {
        return note_receipt(tag, Ending::NotApplicable);
    }
    // Источник — счётчик `+N` строки статуса; без видимого счётчика поповер встаёт по центру.
    let anchor = with_window(|owner| {
        owner
            .status
            .as_ref()
            .and_then(StatusLine::toast_more_anchor)
    })
    .flatten();
    let open = PopoverOpen {
        owner: PopoverOwner::Notifications,
        content: PopoverContent {
            ck: NOTIFICATIONS_CK.to_owned(),
            title: Some("Уведомления".to_owned()),
            width: Some(NOTIFICATIONS_WIDTH),
            body: 0.0,
            hint: None,
        },
        rows: notification_rows(rows),
        keys: Vec::new(),
        anchor,
    };
    with_window(|owner| {
        owner.open_popover(open);
        owner.bump();
    });
    note_receipt(tag, Ending::Done);
}

/// Строки списка «Уведомления» в строках поповера: подпись действия — справа.
fn notification_rows(rows: Vec<notifications::ListRow>) -> Vec<PopoverRow> {
    rows.into_iter()
        .map(|row| PopoverRow {
            id: row.id.row_id(),
            title: row.title,
            sub: row.text,
            action: row.action.is_some(),
            trail: row.action,
            count: 0,
            ..PopoverRow::default()
        })
        .collect()
}

/// Уведомление слота строки статуса: показанное уведомление потока воркспейса `workspace` и число
/// остальных (`+N`). `None` — поток пуст или воркспейса нет.
fn status_toast(stream: &Notifications, workspace: Option<WorkspaceId>) -> Option<StatusToast> {
    let workspace = workspace?;
    let shown = stream.shown(workspace)?;
    Some(StatusToast {
        id: shown.id.0,
        tone: match shown.tone {
            Tone::Info => ToastTone::Info,
            Tone::Ok => ToastTone::Ok,
            Tone::Wait => ToastTone::Wait,
        },
        title: shown.title.clone(),
        text: (!shown.text.is_empty()).then(|| shown.text.clone()),
        action: shown.action_label().map(str::to_owned),
        more: stream.more(workspace),
    })
}

/// Шаг часов потока уведомлений.
const CLOCK_TICK: Duration = Duration::from_millis(500);

/// Уведомление, на которое идёт время слота: то, что слот видимого окна показывает сейчас. Под
/// префиксом, под сообщением и в скрытом окне время действия не идёт (`docs/ux.md`, «Слот
/// сообщения»).
fn slot_clock(visible: bool, in_slot: Option<u64>) -> Option<NotificationId> {
    in_slot.filter(|_| visible).map(NotificationId)
}

/// Заводит часы потока, если они стоят: шаг через [`CLOCK_TICK`].
fn arm_clock() {
    if CLOCK.with(Cell::get).is_some() {
        return;
    }
    CLOCK.with(|clock| clock.set(Some(Instant::now())));
    MainThread::new().exec_after(CLOCK_TICK, |_| clock_tick());
}

/// Шаг часов: поток получает прошедшее время и уведомление слота, строка статуса и открытый
/// список следуют за ним. Пустой поток останавливает часы.
fn clock_tick() {
    let Some(last) = CLOCK.with(Cell::take) else {
        return;
    };
    let now = Instant::now();
    let elapsed = u64::try_from(now.duration_since(last).as_millis()).unwrap_or(u64::MAX);
    let on_screen = with_window(|owner| {
        slot_clock(
            owner.window.is_visible(),
            owner.status.as_ref().and_then(StatusLine::toast_in_slot),
        )
    })
    .flatten();
    let left = NOTIFICATIONS.with(|stream| {
        let mut stream = stream.borrow_mut();
        stream.advance(on_screen, elapsed);
        !stream.is_empty()
    });
    if left {
        CLOCK.with(|clock| clock.set(Some(now)));
        MainThread::new().exec_after(CLOCK_TICK, |_| clock_tick());
    }
    with_window(|owner| {
        if owner.sync_notifications() {
            owner.bump();
        }
    });
}

/// Ключ сверки поповера «Уведомления».
const NOTIFICATIONS_CK: &str = "status.toast.list";
/// Ширина поповера «Уведомления» (`toast.list` прототипа).
const NOTIFICATIONS_WIDTH: f64 = 360.0;
/// Имя действия уведомления в кольце квитанций: имени keymap у него нет.
const NOTIFICATION_RUN: &str = "notification.run";

/// Действие уведомления `id`: поток проверяет цель по зеркалу и снимает уведомление, команда
/// уходит ядру в области уведомления тем же путём, что клавиша и CLI. Исход отмены поток получает
/// в `settle` на каждом исходе команды. Отказ без команды — сообщение строки статуса.
fn notification_run(
    id: NotificationId,
    source: Option<ReceiptSource>,
) -> shellio_control::NotificationRunView {
    let outcome = MIRROR.with(|mirror| {
        let mirror = mirror.borrow();
        let Some(mirror) = mirror.as_ref() else {
            return Err(notifications::no_core());
        };
        NOTIFICATIONS.with(|stream| stream.borrow_mut().run(id, mirror.state()))
    });
    let view = notifications::run_view(std::process::id(), id, &outcome);
    match outcome {
        Err(refusal) => {
            with_window(|owner| {
                owner.show_status(Some(&refusal.message));
                owner.bump();
            });
            note_receipt(
                source.map(|source| Sent::action(NOTIFICATION_RUN, source)),
                Ending::NotApplicable,
            );
        }
        Ok(None) => {
            with_window(|owner| owner.bump());
            note_receipt(
                source.map(|source| Sent::action(NOTIFICATION_RUN, source)),
                Ending::Done,
            );
        }
        Ok(Some(run)) => {
            with_window(|owner| {
                owner.show_status(None);
                owner.bump();
            });
            send_run(NOTIFICATION_RUN, run, source);
        }
    }
    view
}

/// Команда потока уведомлений действия `name`: исход приходит в очередь главного потока.
fn send_run(name: &'static str, run: notifications::Run, source: Option<ReceiptSource>) {
    let notifications::Run {
        command,
        scope,
        echo,
    } = run;
    let tag = source.map(|source| Sent::command(name, &command, source));
    let sent = command.clone();
    let done = move |outcome: Result<Reply, Failure>| {
        defer(move |app| finish_notification_run(app, &sent, echo, tag, outcome));
    };
    let mut done = Some(done);
    CORE.with(|slot| {
        if let Ok(link) = slot.try_borrow()
            && let Some(link) = link.as_ref()
            && let Some(done) = done.take()
        {
            link.request(scope, command, done);
        }
    });
    if let Some(done) = done {
        done(Err(Failure::NoCore));
    }
}

/// Конец действия уведомления: исход отмены — потоку, запись — кольцу квитанций, отказ — строке
/// статуса.
fn finish_notification_run(
    app: &App,
    sent: &Command,
    echo: Option<notifications::EchoToken>,
    tag: Option<Sent>,
    outcome: Result<Reply, Failure>,
) {
    if let Some(echo) = echo {
        let reply = outcome.as_ref().ok().map(|reply| reply.revision);
        let seen = MIRROR.with(|mirror| mirror.borrow().as_ref().map(Mirror::revision));
        NOTIFICATIONS.with(|stream| {
            stream
                .borrow_mut()
                .settle(echo, reply, seen.unwrap_or_default());
        });
    }
    match outcome {
        Ok(reply) => note_receipt(tag, Ending::Reply(&reply)),
        Err(Failure::Core(error)) => {
            on_refused(app, sent, &error);
            note_receipt(tag, Ending::Refused(&error));
        }
        Err(Failure::NoReply | Failure::NoCore) => {
            note_receipt(tag, Ending::NoReply);
            owner::say_err(format_args!(
                "shellio: {} отклонена: ядро не ответило",
                sent.name()
            ));
            with_window(|owner| owner.show_status(Some("Ядро не ответило")));
        }
    }
}

/// Действие `*.open`: модальный слой маршрутизатора получает наложение с источником, составление
/// IME снимается без коммита. С клавиши слой уже открыт самим решением. Скрытое окно и галерея
/// наложений не получают.
fn on_overlay_open(app: &App, kind: OverlayKind, source: Option<ReceiptSource>) {
    let tag = source.map(|source| Sent::action(kind.keymap_name(), source));
    let shown = with_window(|owner| owner.window.is_visible() && owner.gallery.is_none());
    if shown != Some(true) {
        // Слой, открытый решением клавиши, без вида не остаётся: иначе он забирал бы клавиши.
        close_overlay(kind);
        return note_receipt(tag, Ending::NotApplicable);
    }
    app.discard_composition();
    let (focus, _) = current_focus(app);
    let open = with_router(|router| {
        router.open(kind, &focus);
        router.modal().map(|modal| modal.kind)
    })
    .flatten();
    if open != Some(kind) {
        return note_receipt(tag, Ending::NotApplicable);
    }
    let fresh = OVERLAY.with(|state| state.borrow().kind != Some(kind));
    if fresh {
        let (built, panel) = match kind {
            OverlayKind::Palette => modal_source()
                .map(|(panel, mode)| (new_palette(panel, mode), panel))
                .unwrap_or_default(),
            OverlayKind::Hints | OverlayKind::Cmdline => (None, None),
        };
        let (palette, search) = built.unzip();
        OVERLAY.with(|state| {
            let mut state = state.borrow_mut();
            *state = OverlayState::fresh(kind);
            state.palette = palette;
            state.search = search;
            state.panel = panel;
        });
    }
    show_palette();
    with_window(|owner| {
        owner.show_status_left();
        owner.bump();
    });
    // Цели собираются после снятия подсказки which-key: показанная подсказка не перекрывает их.
    if fresh && kind == OverlayKind::Hints {
        let targets =
            with_window(|owner| hint_targets(&owner.inspect_view().components)).unwrap_or_default();
        OVERLAY.with(|state| {
            state.borrow_mut().hints = Some((HintLabels::new(targets.len()), targets));
        });
        // Метки появляются на уже собранных целях: слой не попадает в их отбор.
        with_window(|owner| owner.bump());
    }
    note_receipt(tag, Ending::Done);
}

/// Клавиша открытого поповера. `Esc` слой уже снял, `Down`/`Up` уже поставили курсор слоя: вид
/// следует за слоем. `Enter` исполняет строку под курсором. Нажатие контрола и обход фокуса
/// получат тела с контролами (выбор проектов, формы).
fn on_popover_key(intent: PopoverIntent) {
    let picker =
        with_window(|owner| owner.popover.owner() == Some(PopoverOwner::Picker)) == Some(true);
    match intent {
        PopoverIntent::Activate(at) if picker => {
            if let Some(row) = picker_row(at) {
                defer(move |app| run_picker_row(app, &row, ReceiptSource::Key));
            }
        }
        PopoverIntent::Activate(at) => run_popover_row(at, ReceiptSource::Key),
        PopoverIntent::Key(at) => run_popover_key(at),
        // Курсор выбора держит его модель: тело и слой получают его составом.
        PopoverIntent::Cursor(at) if picker => {
            set_picker_cursor(at);
            with_window(|owner| owner.bump());
        }
        PopoverIntent::Cancel | PopoverIntent::Cursor(_) => {
            with_window(|owner| owner.bump());
        }
        PopoverIntent::FocusNext | PopoverIntent::FocusPrevious if picker => {
            with_window(|owner| {
                if owner
                    .popover
                    .picker_focus_step(intent == PopoverIntent::FocusNext)
                {
                    owner.bump();
                }
            });
        }
        PopoverIntent::Press if picker => {
            with_window(|owner| owner.popover.picker_press());
        }
        PopoverIntent::FocusNext
        | PopoverIntent::FocusPrevious
        | PopoverIntent::Press
        | PopoverIntent::Field
        | PopoverIntent::Pass
        | PopoverIntent::Swallow => {}
    }
}

/// Щелчок строки поповера.
fn on_popover_row(intent: PopoverRowsIntent) {
    match intent {
        PopoverRowsIntent::Activate(at) => run_popover_row(at, ReceiptSource::Button),
    }
}

/// Строка с действием номер `at` открытого поповера: что она делает, решает его владелец.
fn run_popover_row(at: usize, source: ReceiptSource) {
    run_popover_pick(|popover| popover.action_row(at), source);
}

/// Своя клавиша номер `at` открытого поповера (`onKey` прототипа): нажимает свою строку, даже
/// без действия — отказ строки владелец показывает сам.
fn run_popover_key(at: usize) {
    run_popover_pick(|popover| popover.key_row(at), ReceiptSource::Key);
}

/// Строка `row` открытого поповера: что она делает, решает его владелец.
fn run_popover_pick(row: impl FnOnce(&PopoverUi) -> Option<String>, source: ReceiptSource) {
    let picked = with_window(|owner| {
        let kind = owner.popover.owner()?;
        let row = row(&owner.popover);
        // Строка закрывает поповер до своего действия, как строка уведомления прототипа; галочка
        // выбора проектов поповер оставляет открытым (`flip` прототипа).
        if !matches!(kind, PopoverOwner::Picker | PopoverOwner::Switcher(_)) {
            owner.close_popover();
            owner.bump();
        }
        Some((kind, row?))
    })
    .flatten();
    match picked {
        None | Some((PopoverOwner::Gallery, _)) => {}
        Some((PopoverOwner::Picker, row)) => {
            defer(move |app| run_picker_row(app, &row, source));
        }
        // Строка ведёт к уведомлению по своему id: поток мог измениться с открытия.
        Some((PopoverOwner::Notifications, row)) => {
            if let Some(id) = NotificationId::of_row(&row) {
                notification_run(id, Some(source));
            }
        }
        Some((PopoverOwner::Workspace(opened), row)) => {
            defer(move |app| run_workspace_row(app, opened, &row, source));
        }
        Some((PopoverOwner::Switcher(opened), row)) => {
            defer(move |app| run_switcher_row(app, opened, &row, source));
        }
    }
}

/// Клавиша открытого sheet. `Esc` слой уже снял: вид следует за ним и возвращает ввод. `Tab`
/// ведёт фокус по кругу контролов sheet, `Enter` и `Space` нажимают контрол под фокусом той же
/// целью, что щелчок, клавиша действия исполняет его.
fn on_sheet_key(app: &App, intent: SheetIntent) {
    match intent {
        SheetIntent::Run(index) => run_sheet_action(app, index),
        SheetIntent::Cancel => {
            with_window(|owner| owner.bump());
        }
        SheetIntent::FocusNext | SheetIntent::FocusPrevious => {
            with_window(|owner| {
                if owner.sheet.focus_step(intent == SheetIntent::FocusNext) {
                    owner.bump();
                }
            });
        }
        SheetIntent::Press => {
            with_window(|owner| owner.sheet.press());
        }
        SheetIntent::Field | SheetIntent::Swallow => {}
    }
}

/// Действие номер `index` открытого sheet: что оно делает, решает его владелец.
fn run_sheet_action(app: &App, index: usize) {
    enum Window {
        Workspace(Form, String),
        Catalog(u64),
        Move(u64),
        Restore(RestorePrompt),
        Workbench(ProjectId, String),
        Keymap(Surface),
    }
    let form = with_window(|owner| {
        let kind = owner.sheet.owner()?;
        match kind {
            // Любое действие пробного sheet закрывает его.
            SheetOwner::Gallery => owner.close_sheet(),
            // Действие sheet тела закрывает его и уходит телу: что делать дальше, решает вид.
            SheetOwner::Panel(_) | SheetOwner::Home(_) => {
                owner.finish_sheet(Closing::Action(index));
            }
            SheetOwner::Workspace(form) => {
                return Some(Window::Workspace(form, owner.sheet.form_name().to_owned()));
            }
            SheetOwner::Catalog(generation) => return Some(Window::Catalog(generation)),
            SheetOwner::Move(generation) => return Some(Window::Move(generation)),
            SheetOwner::Restore(prompt) => return Some(Window::Restore(prompt)),
            SheetOwner::Workbench(project) => {
                return Some(Window::Workbench(
                    project,
                    owner.sheet.form_name().to_owned(),
                ));
            }
            SheetOwner::Keymap(surface) => return Some(Window::Keymap(surface)),
        }
        owner.bump();
        None
    })
    .flatten();
    match form {
        Some(Window::Workspace(form, name)) => run_form_action(app, form, &name, index),
        Some(Window::Catalog(generation)) => run_catalog_action(app, generation, index),
        Some(Window::Move(generation)) => run_move_action(generation, index),
        Some(Window::Restore(prompt)) => run_restore_action(prompt, index),
        Some(Window::Workbench(project, name)) => run_workbench_action(project, &name, index),
        Some(Window::Keymap(surface)) => run_record_action(surface, index),
        None => {}
    }
}

/// Кнопка подвала номер `index` sheet записи или конфликта: переход модели записи.
fn run_record_action(surface: Surface, index: usize) {
    let effects = match surface {
        Surface::Record => match RecordAction::at(index) {
            Some(RecordAction::Cancel) => with_recorder(Recorder::cancel),
            Some(RecordAction::Save) => {
                with_record_editor(|recorder, editor| recorder.save(editor))
            }
            None => None,
        },
        Surface::Conflict => ConflictAction::at(index)
            .and_then(|action| with_recorder(|recorder| recorder.conflict_action(action))),
    };
    apply_record(effects.unwrap_or_default());
}

/// Малая кнопка тела sheet записи номер `button`: «Добавить Enter» или «Очистить запись».
fn run_record_button(button: usize) {
    let effects = match RecordButton::at(button) {
        Some(RecordButton::AddEnter) => {
            with_record_editor(|recorder, editor| recorder.add_enter(editor))
        }
        Some(RecordButton::Clear) => with_recorder(Recorder::clear),
        None => None,
    };
    apply_record(effects.unwrap_or_default());
}

/// Причины окна для форм воркспейса: препятствия удаления у убранных проектов.
fn form_view(form: Form, name: &str) -> Option<Option<workspace_form::View>> {
    MIRROR.with(|mirror| {
        let mirror = mirror.try_borrow().ok()?;
        let state = mirror.as_ref()?.state();
        CAUSES.with(|causes| {
            let causes = causes.try_borrow().ok()?;
            Some(workspace_form::view(
                state,
                &causes.view().causes,
                form,
                name,
            ))
        })
    })
}

/// Состав sheet формы воркспейса с именем `name` в поле.
fn form_content(view: &workspace_form::View, name: &str) -> SheetContent {
    let button = |title: &str, enabled: bool| SheetFormButton {
        title: title.to_owned(),
        enabled,
    };
    SheetContent {
        ck: workspace_form::CK.to_owned(),
        icon: Some(workspace_form::ICON.to_owned()),
        title: view.title.to_owned(),
        sub: view.sub.map(str::to_owned),
        note: None,
        width: Some(view.width),
        body: SheetBodyContent::Form(SheetForm {
            label: workspace_form::NAME_LABEL.to_owned(),
            value: name.to_owned(),
            placeholder: view.placeholder.to_owned(),
            choices: None,
            order: view.order.as_ref().map(|order| SheetFormOrder {
                label: workspace_form::ORDER_LABEL.to_owned(),
                key: order.key(),
                up: button("Выше", order.up),
                down: button("Ниже", order.down),
            }),
            note: view.note.clone(),
        }),
        buttons: form_buttons(&view.actions),
    }
}

/// Кнопки подвала формы окна.
fn form_buttons(actions: &[workspace_form::Action]) -> Vec<SheetButton> {
    actions
        .iter()
        .map(|action| SheetButton {
            title: action.title.to_owned(),
            kind: match action.kind {
                workspace_form::Kind::Plain => ButtonKind::Plain,
                workspace_form::Kind::Primary => ButtonKind::Primary,
                workspace_form::Kind::Danger => ButtonKind::Danger,
            },
            enabled: action.enabled,
            key: action.key.map(str::to_owned),
        })
        .collect()
}

/// Форма воркспейса из строки поповера (`S.wsNew`, `S.wsEdit`): открывается с полем в фокусе и
/// признаком sheet в акторе. Скрытое окно, галерея, модальное наложение и исчезнувший воркспейс —
/// открывать нечего.
fn open_workspace_form(form: Form, source: ReceiptSource) {
    let tag = Some(Sent::action(
        UiCommand::WorkspacePopover.keymap_name(),
        source,
    ));
    let modal = with_router(|router| router.modal().is_some()).unwrap_or(false);
    let shown = with_window(|owner| owner.window.is_visible() && owner.gallery.is_none());
    let name = MIRROR.with(|mirror| {
        let mirror = mirror.borrow();
        workspace_form::initial_name(mirror.as_ref()?.state(), form)
    });
    let opened = name.and_then(|name| Some((form_view(form, &name).flatten()?, name)));
    let Some((view, name)) = opened else {
        with_window(|owner| owner.show_status(Some(workspace_form::Refused::Gone.message())));
        return note_receipt(tag, Ending::NotApplicable);
    };
    if modal || shown != Some(true) {
        return note_receipt(tag, Ending::NotApplicable);
    }
    with_window(|owner| {
        owner.sheet.set_form_name(name.clone());
        owner.open_sheet(SheetOpen {
            owner: SheetOwner::Workspace(form),
            content: form_content(&view, &name),
        });
        owner.bump();
    });
    note_receipt(tag, Ending::Done);
}

/// Намерение формы окна. Форма воркспейса: ввод имени пересобирает форму, «Выше» и «Ниже» сразу
/// меняют порядок (`workspace.order`), форма остаётся открытой. Форма каталога — [`on_catalog_intent`].
fn on_form_intent(app: &App, intent: SheetFormIntent) {
    let owner = with_window(|owner| owner.sheet.owner()).flatten();
    let form = match owner {
        Some(SheetOwner::Workspace(form)) => form,
        Some(SheetOwner::Workbench(_)) => {
            if let SheetFormIntent::Changed(name) = intent {
                with_window(|owner| {
                    owner.sheet.set_form_name(name);
                    owner.bump();
                });
            }
            return;
        }
        Some(SheetOwner::Catalog(generation)) => return on_catalog_intent(app, generation, intent),
        Some(SheetOwner::Move(generation)) => return on_move_intent(generation, intent),
        Some(SheetOwner::Keymap(Surface::Record)) => {
            if let SheetFormIntent::RowButton { row, button } = intent
                && row == shellio_appkit::RECORD_ROW
            {
                run_record_button(button);
            }
            return;
        }
        Some(
            SheetOwner::Gallery
            | SheetOwner::Panel(_)
            | SheetOwner::Home(_)
            | SheetOwner::Restore(_)
            | SheetOwner::Keymap(Surface::Conflict),
        )
        | None => return,
    };
    let up = match intent {
        SheetFormIntent::Changed(name) => {
            with_window(|owner| {
                owner.sheet.set_form_name(name);
                owner.bump();
            });
            return;
        }
        SheetFormIntent::Up => true,
        SheetFormIntent::Down => false,
        SheetFormIntent::Tab(_)
        | SheetFormIntent::FieldButton
        | SheetFormIntent::Choose
        | SheetFormIntent::RowButton { .. }
        | SheetFormIntent::Show { .. } => return,
    };
    let Form::Edit(workspace) = form else {
        return;
    };
    let command = MIRROR.with(|mirror| {
        let mirror = mirror.borrow();
        workspace_form::step(mirror.as_ref()?.state(), workspace, up)
    });
    if let Some(command) = command {
        let sent = Sent::command(command.name(), &command, ReceiptSource::Button);
        send_ui(app, command, Some(sent));
    }
}

/// Действие номер `index` формы воркспейса с именем `name`, проверенное по зеркалу и причинам в
/// момент нажатия. Команда идёт после закрытия формы: признак sheet снят и смену воркспейса не
/// держит. Новый воркспейс после ответа становится активным тем же путём, что `Cmd-<n>`.
fn run_form_action(app: &App, form: Form, name: &str, index: usize) {
    let run = MIRROR.with(|mirror| {
        let mirror = mirror.borrow();
        let state = mirror.as_ref()?.state();
        CAUSES.with(|causes| {
            Some(workspace_form::run(
                state,
                &causes.borrow().view().causes,
                form,
                name,
                index,
            ))
        })
    });
    let command = match run {
        Some(Ok(workspace_form::Run::Command(command))) => command,
        Some(Ok(workspace_form::Run::Cancel)) => {
            with_window(|owner| {
                owner.close_sheet();
                owner.bump();
            });
            return;
        }
        Some(Err(refused)) => {
            with_window(|owner| {
                if refused == workspace_form::Refused::Gone {
                    owner.close_sheet();
                }
                owner.show_status(Some(refused.message()));
                owner.bump();
            });
            return;
        }
        None => return,
    };
    with_window(|owner| {
        owner.finish_sheet(Closing::Action(index));
        owner.bump();
    });
    let tag = Some(Sent::command(
        command.name(),
        &command,
        ReceiptSource::Button,
    ));
    if !matches!(command, Command::WorkspaceCreate { .. }) {
        return send_ui(app, command, tag);
    }
    let sent = command.clone();
    request_jump(command, move |app, outcome| match outcome {
        Ok(reply) => {
            note_receipt(tag, Ending::Reply(&reply));
            if let ReplyValue::Command(CommandValue::Workspace { workspace }) = reply.value {
                let focus = Command::WindowFocusWorkspace { workspace };
                let sent = Sent::command(focus.name(), &focus, ReceiptSource::Button);
                send_ui(app, focus, Some(sent));
            }
        }
        Err(Failure::Core(error)) => {
            if !on_refused(app, &sent, &error) {
                note_receipt(tag, Ending::Refused(&error));
            }
        }
        Err(Failure::NoReply | Failure::NoCore) => {
            note_receipt(tag, Ending::NoReply);
            with_window(|owner| owner.show_status(Some("Ядро не ответило")));
        }
    });
}

/// Домашний каталог для `~` полей формы каталога.
fn home_dir() -> Option<PathBuf> {
    std::env::home_dir()
}

/// Состав открытой формы каталога по зеркалу. `None` — зеркала или формы нет либо они заняты;
/// `Some(None)` — воркспейса формы больше нет.
fn catalog_view() -> Option<Option<catalog_form::View>> {
    let home = home_dir();
    with_mirror_state(|state| {
        let state = state?;
        CATALOG.with(|slot| {
            let slot = slot.try_borrow().ok()?;
            Some(catalog_form::view(
                state,
                &slot.as_ref()?.stage,
                home.as_deref(),
            ))
        })
    })
}

/// Форма каталога закрыта: идущий поиск отменяется, его поздний ответ отбросит поколение.
fn forget_catalog(slot: CatalogSlot) {
    if let Some(scan) = slot.scan {
        scan.cancel();
    }
}

/// Открывает форму каталога этапа `stage` новым поколением вместо открытого sheet: поле
/// получает ввод, признак sheet ставится в акторе. `false` — окно скрыто, в галерее, под
/// модальным наложением или воркспейса формы уже нет.
fn open_catalog(stage: Stage) -> bool {
    let modal = with_router(|router| router.modal().is_some()).unwrap_or(false);
    let shown = with_window(|owner| owner.window.is_visible() && owner.gallery.is_none());
    if modal || shown != Some(true) {
        return false;
    }
    let home = home_dir();
    let Some(view) = with_mirror_state(|state| catalog_form::view(state?, &stage, home.as_deref()))
    else {
        with_window(|owner| owner.show_status(Some(catalog_form::Refused::Gone.message())));
        return false;
    };
    let generation = CATALOG_GENERATION.with(|last| {
        last.set(last.get() + 1);
        last.get()
    });
    let replaced = CATALOG.with(|slot| {
        slot.borrow_mut().replace(CatalogSlot {
            generation,
            stage,
            scan: None,
        })
    });
    if let Some(replaced) = replaced {
        forget_catalog(replaced);
    }
    with_window(|owner| {
        owner.open_sheet(SheetOpen {
            owner: SheetOwner::Catalog(generation),
            content: catalog_ui::content(&view),
        });
        owner.bump();
    });
    true
}

/// Этап открытой формы поколения `generation` меняет `edit`. `None` — форма уже другая или
/// закрыта.
fn edit_catalog<R>(generation: u64, edit: impl FnOnce(&mut CatalogSlot) -> R) -> Option<R> {
    CATALOG.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        slot.as_mut()
            .filter(|slot| slot.generation == generation)
            .map(edit)
    })
}

/// Читает этап открытой формы поколения `generation` вместе с зеркалом.
fn read_catalog<R>(generation: u64, read: impl FnOnce(&State, &Stage) -> R) -> Option<R> {
    with_mirror_state(|state| {
        let state = state?;
        CATALOG.with(|slot| {
            let slot = slot.try_borrow().ok()?;
            let slot = slot.as_ref().filter(|slot| slot.generation == generation)?;
            Some(read(state, &slot.stage))
        })
    })
}

/// Закрывает форму каталога поколения `generation` без действия, если она ещё открыта: ячейку
/// освободит синхронизация.
fn close_catalog(generation: u64) {
    with_window(|owner| {
        if owner.sheet.owner() == Some(SheetOwner::Catalog(generation)) {
            owner.close_sheet();
        }
        owner.bump();
    });
}

/// Отказ действия формы каталога: сообщение строки статуса; воркспейса формы нет — форма
/// закрывается.
fn refuse_catalog(refused: catalog_form::Refused) {
    with_window(|owner| {
        if refused == catalog_form::Refused::Gone {
            owner.close_sheet();
        }
        owner.show_status(Some(refused.message()));
        owner.bump();
    });
}

/// Действие номер `index` формы каталога поколения `generation`, проверенное по зеркалу в момент
/// нажатия. Добавление ждёт ответа с открытой формой: занятые и отказанные папки она показывает
/// строками. Показ отмеченных находок идёт после закрытия формы.
fn run_catalog_action(app: &App, generation: u64, index: usize) {
    enum Act {
        Add(Result<catalog_form::Run, catalog_form::Refused>),
        Show(Result<Option<(Command, TreeScope)>, catalog_form::Refused>),
        Close,
    }
    let home = home_dir();
    let act = read_catalog(generation, |state, stage| match stage {
        Stage::Add(form) => Act::Add(catalog_form::add_run(state, form, home.as_deref(), index)),
        Stage::Taken(_) => Act::Close,
        Stage::Results(results) => Act::Show(catalog_form::results_run(state, results, index)),
    });
    match act {
        None | Some(Act::Close | Act::Add(Ok(catalog_form::Run::Cancel)) | Act::Show(Ok(None))) => {
            close_catalog(generation);
        }
        Some(Act::Add(Err(refused)) | Act::Show(Err(refused))) => refuse_catalog(refused),
        Some(Act::Show(Ok(Some((command, scope))))) => {
            close_catalog(generation);
            let tag = Sent::command(command.name(), &command, ReceiptSource::Button);
            send_ui_in(app, scope, command, Some(tag));
        }
        Some(Act::Add(Ok(catalog_form::Run::Command { command, scope }))) => {
            add_folders(generation, command, scope);
        }
        // «Отменить поиск» — кнопка поля, а не подвала.
        Some(Act::Add(Ok(catalog_form::Run::CancelScan))) => {}
    }
}

/// `project.add` формы поколения `generation`: главное действие недоступно до ответа, ответ
/// разбирает [`catalog_form::add_reply`].
fn add_folders(generation: u64, command: Command, scope: TreeScope) {
    let Command::ProjectAdd {
        workspace, roots, ..
    } = &command
    else {
        return;
    };
    let (workspace, roots) = (*workspace, roots.clone());
    edit_catalog(generation, |slot| {
        if let Stage::Add(form) = &mut slot.stage {
            form.adding = true;
        }
    });
    with_window(OwnerWindow::bump);
    let tag = Some(Sent::command(
        command.name(),
        &command,
        ReceiptSource::Button,
    ));
    let sent = CORE.with(|slot| {
        let slot = slot.try_borrow().ok()?;
        let link = slot.as_ref()?;
        link.request(scope, command, move |outcome| {
            defer(move |app| added(app, generation, workspace, &roots, tag, outcome));
        });
        Some(())
    });
    if sent.is_none() {
        defer(move |app| {
            added(app, generation, workspace, &[], None, Err(Failure::NoCore));
        });
    }
}

/// Ответ `project.add` формы поколения `generation`: одна папка открывается, несколько —
/// уведомление, занятые и отказанные — строки той же формы, отказ — сообщение строки статуса.
fn added(
    app: &App,
    generation: u64,
    workspace: WorkspaceId,
    roots: &[PathBuf],
    tag: Option<Sent>,
    outcome: Result<Reply, Failure>,
) {
    let current = edit_catalog(generation, |slot| {
        if let Stage::Add(form) = &mut slot.stage {
            form.adding = false;
        }
    })
    .is_some();
    let next = match &outcome {
        Ok(reply) => {
            note_receipt(tag, Ending::Reply(reply));
            match &reply.value {
                ReplyValue::Command(value) => catalog_form::add_reply(workspace, roots, Ok(value)),
                _ => Next::Refused("Ядро ответило не так, как ожидалось".to_owned()),
            }
        }
        Err(Failure::Core(error)) => {
            note_receipt(tag, Ending::Refused(error));
            catalog_form::add_reply(workspace, roots, Err(error))
        }
        Err(Failure::NoReply | Failure::NoCore) => {
            note_receipt(tag, Ending::NoReply);
            Next::Refused("Ядро не ответило".to_owned())
        }
    };
    match next {
        Next::Open(project) => {
            if current {
                close_catalog(generation);
            }
            let command = Command::ProjectOpen { project };
            let tag = Sent::command(command.name(), &command, ReceiptSource::Button);
            send_ui(app, command, Some(tag));
        }
        Next::Added { count, .. } => {
            if current {
                close_catalog(generation);
            }
            NOTIFICATIONS.with(|stream| stream.borrow_mut().added(workspace, count));
            with_window(OwnerWindow::bump);
        }
        Next::Taken(taken) => {
            let added = taken.added;
            let shown = edit_catalog(generation, |slot| slot.stage = Stage::Taken(taken)).is_some();
            if !shown && added > 0 {
                NOTIFICATIONS.with(|stream| stream.borrow_mut().added(workspace, added));
            }
            with_window(|owner| {
                owner.bump();
                owner.sheet.focus_form();
            });
        }
        Next::Refused(message) => {
            with_window(|owner| {
                owner.show_status(Some(&message));
                owner.bump();
            });
        }
        Next::Scanned(_) | Next::Missing(_) | Next::Opened => {
            with_window(OwnerWindow::bump);
        }
    }
}

/// Намерение формы каталога поколения `generation`: ввод, вкладка, «Найти» и «Отменить поиск»,
/// системный выбор папок, предложения строк и галочки «Показать слева». Предложение, которое
/// закрывает форму, подаёт команду после закрытия: признак sheet снят и переход не держит.
fn on_catalog_intent(app: &App, generation: u64, intent: SheetFormIntent) {
    let home = home_dir();
    match intent {
        SheetFormIntent::Changed(text) => {
            if edit_catalog(generation, |slot| {
                catalog_form::set_text(&mut slot.stage, text)
            }) == Some(true)
            {
                with_window(OwnerWindow::bump);
            }
        }
        SheetFormIntent::Tab(index) => {
            if edit_catalog(generation, |slot| {
                catalog_form::set_tab(&mut slot.stage, index)
            }) == Some(true)
            {
                // Поле прежней вкладки спрятано: ввод получает поле новой (`data-autofocus`).
                with_window(|owner| {
                    owner.bump();
                    owner.sheet.focus_form();
                });
            }
        }
        SheetFormIntent::FieldButton => {
            let run = read_catalog(generation, |state, stage| {
                catalog_form::field_run(state, stage, home.as_deref())
            });
            match run {
                Some(Ok(catalog_form::Run::Command { command, scope })) => {
                    scan_folder(generation, command, scope);
                }
                Some(Ok(catalog_form::Run::CancelScan)) => {
                    edit_catalog(generation, |slot| {
                        if let Some(scan) = &slot.scan {
                            scan.cancel();
                        }
                    });
                }
                Some(Ok(catalog_form::Run::Cancel)) | None => {}
                Some(Err(refused)) => refuse_catalog(refused),
            }
        }
        SheetFormIntent::Choose => choose_folders(generation),
        SheetFormIntent::RowButton { row, button } => {
            let offer = read_catalog(generation, |state, stage| {
                catalog_form::row_offer(state, stage, home.as_deref(), &row, button)
            });
            match offer {
                Some(Ok((offer, catalog_form::OfferRun::Core(command, scope)))) => {
                    if offer.closes() {
                        close_catalog(generation);
                    }
                    let tag = Sent::command(command.name(), &command, ReceiptSource::Button);
                    send_ui_in(app, scope, command, Some(tag));
                }
                // Sheet переноса заменяет форму; отказ его открыть оставляет форму с сообщением.
                Some(Ok((_, catalog_form::OfferRun::Move { project, target }))) => {
                    if let Err(refusal) = open_move_sheet(&[project], Some(target)) {
                        with_window(|owner| {
                            owner.show_status(Some(&refusal.message));
                            owner.bump();
                        });
                    }
                }
                Some(Err(refused)) => refuse_catalog(refused),
                None => {}
            }
        }
        SheetFormIntent::Show { row } => {
            let toggled = with_mirror_state(|state| {
                let state = state?;
                edit_catalog(generation, |slot| {
                    catalog_form::toggle_row(state, &mut slot.stage, &row)
                })
            });
            if toggled == Some(true) {
                with_window(OwnerWindow::bump);
            }
        }
        SheetFormIntent::Up | SheetFormIntent::Down => {}
    }
}

/// `project.scan` формы поколения `generation` вне главного потока с флагом отмены: «Отменить
/// поиск» и закрытие формы ставят его, ядро проверяет его в обходе и перед записью.
fn scan_folder(generation: u64, command: Command, scope: TreeScope) {
    let Command::ProjectScan { workspace, path } = &command else {
        return;
    };
    let (workspace, root) = (*workspace, path.clone());
    let link = CORE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|link| (link.core.clone(), link.runtime.clone()))
    });
    let Some((core, runtime)) = link else {
        return with_window(|owner| owner.show_status(Some("Ядро не ответило")))
            .unwrap_or_default();
    };
    let cancel = ScanCancel::new();
    let started = edit_catalog(generation, |slot| {
        let started = catalog_form::start_scan(&mut slot.stage);
        if started {
            slot.scan = Some(cancel.clone());
        }
        started
    });
    if started != Some(true) {
        return;
    }
    with_window(|owner| {
        owner.show_status(None);
        owner.bump();
    });
    let tag = Some(Sent::command(
        command.name(),
        &command,
        ReceiptSource::Button,
    ));
    let echo = NOTIFICATIONS.with(|stream| stream.borrow_mut().quiet_scan(workspace));
    runtime.spawn(async move {
        let outcome = core.request_cancellable(scope, command, cancel).await;
        defer(move |_| scanned(generation, workspace, &root, tag, echo, outcome));
    });
}

/// Ответ `project.scan` формы поколения `generation`: итоги вместо формы добавления; отказ —
/// сообщение строки статуса, отменённый поиск молчит. Ответ закрытой формы отбрасывается.
fn scanned(
    generation: u64,
    workspace: WorkspaceId,
    root: &std::path::Path,
    tag: Option<Sent>,
    echo: notifications::EchoToken,
    outcome: Result<Reply, CoreError>,
) {
    let reply = outcome.as_ref().ok().map(|reply| reply.revision);
    let seen = MIRROR.with(|mirror| mirror.borrow().as_ref().map(Mirror::revision));
    NOTIFICATIONS.with(|stream| {
        stream
            .borrow_mut()
            .settle(echo, reply, seen.unwrap_or_default());
    });
    match &outcome {
        Ok(reply) => note_receipt(tag, Ending::Reply(reply)),
        Err(error) => note_receipt(tag, Ending::Refused(error)),
    }
    let next = match &outcome {
        Ok(Reply {
            value: ReplyValue::Command(value),
            ..
        }) => catalog_form::scan_reply(workspace, root, Ok(value)),
        Ok(_) => Next::Refused("Ядро ответило не так, как ожидалось".to_owned()),
        Err(error) => catalog_form::scan_reply(workspace, root, Err(error)),
    };
    let after = edit_catalog(generation, |slot| {
        let cancelled = slot.scan.take().is_some_and(|scan| scan.is_cancelled());
        catalog_form::after_scan(&mut slot.stage, next, cancelled)
    });
    let Some(after) = after else {
        return;
    };
    with_window(|owner| {
        if let Err(Some(message)) = &after {
            owner.show_status(Some(message));
        }
        owner.bump();
        if after.is_ok() {
            owner.sheet.focus_form();
        }
    });
}

/// «Выбрать папки…»: системный выбор каталогов sheet окна. Пока он на экране, события ввода
/// идут ему; выбранные пути дописываются в поле формы того же поколения.
fn choose_folders(generation: u64) {
    let panel = FolderPanel {
        multiple: true,
        prompt: catalog_ui::CHOOSE_PROMPT.to_owned(),
    };
    FOLDER_PANEL.with(|open| open.set(true));
    let shown = with_window(|owner| {
        panel.show(&owner.window, move |paths| {
            FOLDER_PANEL.with(|open| open.set(false));
            defer(move |_| chose(generation, &paths));
        });
    });
    if shown.is_none() {
        FOLDER_PANEL.with(|open| open.set(false));
    }
}

/// Пути из системного выбора в поле папок формы поколения `generation`.
fn chose(generation: u64, paths: &[PathBuf]) {
    if paths.is_empty() {
        return;
    }
    let changed = edit_catalog(generation, |slot| match &mut slot.stage {
        Stage::Add(form) if form.tab == catalog_form::Tab::Folders => {
            form.paths = catalog_form::with_chosen(&form.paths, paths);
            true
        }
        _ => false,
    });
    if changed == Some(true) {
        with_window(|owner| {
            owner.bump();
            owner.sheet.focus_form();
        });
    }
}

/// Исход открытия проекта или папки без пути вперёд: убранный проект другого воркспейса
/// (`choice_required`) и проект удалённого воркспейса (`workspace_deleted`) открывают форму
/// предложений, `folder_missing` — уведомление с «Убрать из каталога». Источник открытия не
/// важен: навигатор, каталог, Home, палитра или CLI окна разбираются одинаково.
fn open_outcome(sent: &Command, reply: &Reply) {
    let ReplyValue::Command(value @ CommandValue::ProjectOpened { outcome, .. }) = &reply.value
    else {
        return;
    };
    if !matches!(
        outcome,
        ProjectOpenOutcome::ChoiceRequired
            | ProjectOpenOutcome::WorkspaceDeleted
            | ProjectOpenOutcome::FolderMissing
    ) {
        return;
    }
    let next = with_mirror_state(|state| {
        let state = state?;
        let workspace = state.window.active_workspace?;
        let path = match sent {
            Command::ProjectOpen { project } => state
                .roots
                .values()
                .filter(|root| root.project == *project)
                .min_by_key(|root| root.id)?
                .path
                .clone(),
            Command::FolderOpen { path, .. } => path.clone(),
            _ => return None,
        };
        Some(catalog_form::open_reply(workspace, &path, Ok(value)))
    });
    match next {
        Some(Next::Taken(taken)) => {
            open_catalog(Stage::Taken(taken));
        }
        Some(Next::Missing(project)) => folder_missing(project),
        _ => {}
    }
}

/// Уведомление «Папка не найдена» проекта `project` с «Убрать из каталога».
fn folder_missing(project: ProjectId) {
    let posted = with_mirror_state(|state| {
        NOTIFICATIONS.with(|stream| stream.borrow_mut().folder_missing(state?, project))
    });
    if posted.is_some() {
        with_window(OwnerWindow::bump);
    }
}

/// Папки запуска без пути вперёд, после показа окна: занятые пути группы — одна форма предложений
/// целевого воркспейса группы, папка, которой нет, — уведомление. Разбор тот же, что у
/// [`open_outcome`]; воркспейс берётся из группы, а не из зеркала: более ранняя папка группы,
/// открытая в своём воркспейсе, уже сменила активный.
pub fn unresolved_folders(folders: &launch::Unresolved) {
    let (taken, missing) = catalog_form::open_replies(folders.workspace, &folders.folders);
    for project in missing {
        folder_missing(project);
    }
    if let Some(taken) = taken {
        open_catalog(Stage::Taken(taken));
    }
}

/// Команда открывает проект или папку: её ответ разбирает [`open_outcome`].
const fn opens(command: &Command) -> bool {
    matches!(
        command,
        Command::ProjectOpen { .. } | Command::FolderOpen { .. }
    )
}

/// Sheet переноса `projects` в воркспейс `target` или в первый другой живой воркспейс: `m`
/// навигатора и «Перенести сюда» формы каталога. Открывается новым поколением вместо открытого
/// sheet, затем ставит замок на набор и спрашивает состав. Окно скрыто, в галерее или под
/// модальным наложением, набор не переносится — отказ с сообщением.
fn open_move_sheet(projects: &[ProjectId], target: Option<WorkspaceId>) -> Result<(), Refusal> {
    let modal = with_router(|router| router.modal().is_some()).unwrap_or(false);
    let shown = with_window(|owner| owner.window.is_visible() && owner.gallery.is_none());
    if modal || shown != Some(true) {
        return Err(Refusal::new(
            "",
            "unavailable",
            "Sheet переноса сейчас не открывается",
        ));
    }
    let started = with_mirror_state(|state| {
        let state = state?;
        Some(
            MoveSheet::start(state, projects, target).and_then(|(sheet, effects)| {
                match sheet.face(state) {
                    Some(face) => Ok((sheet, effects, face)),
                    None => Err(move_sheet::Refused::Gone),
                }
            }),
        )
    });
    let (sheet, effects, face) = match started {
        None => return Err(bodies::refusal(&Failure::NoCore)),
        Some(Err(refused)) => return Err(Refusal::new("", "move_refused", refused.message())),
        Some(Ok(started)) => started,
    };
    let generation = MOVE_GENERATION.with(|last| {
        last.set(last.get() + 1);
        last.get()
    });
    let replaced = MOVE.with(|slot| {
        slot.borrow_mut().replace(MoveSlot {
            generation,
            sheet,
            lock: MoveLock::default(),
        })
    });
    if let Some(replaced) = replaced {
        release_move(replaced);
    }
    with_window(|owner| {
        owner.open_sheet(SheetOpen {
            owner: SheetOwner::Move(generation),
            content: catalog_ui::move_content(&face),
        });
        owner.bump();
    });
    run_move(generation, effects);
    Ok(())
}

/// «Вернуть и открыть» (`S.projRestorePrompt` прототипа) вместо открытого sheet. Окно скрыто, в
/// галерее или под модальным наложением — отказ с сообщением.
fn open_restore_sheet(prompt: RestorePrompt) -> Result<(), Refusal> {
    let modal = with_router(|router| router.modal().is_some()).unwrap_or(false);
    let shown = with_window(|owner| owner.window.is_visible() && owner.gallery.is_none());
    if modal || shown != Some(true) {
        return Err(Refusal::new(
            "",
            "unavailable",
            "Sheet возврата сейчас не открывается",
        ));
    }
    let face = with_mirror_state(|state| state.and_then(|state| prompt.face(state)))
        .ok_or_else(|| Refusal::new("", "gone", restore_sheet::Gone.message()))?;
    with_window(|owner| {
        owner.open_sheet(SheetOpen {
            owner: SheetOwner::Restore(prompt),
            content: catalog_ui::restore_content(&face),
        });
        owner.bump();
    });
    Ok(())
}

/// Действие номер `index` «Вернуть и открыть»: sheet закрывается, «Вернуть и открыть» проверяет
/// проект по зеркалу и тихо возвращает его, затем открывает; уже возвращённый открывается сразу.
fn run_restore_action(prompt: RestorePrompt, index: usize) {
    with_window(|owner| {
        if owner.sheet.owner() == Some(SheetOwner::Restore(prompt)) {
            owner.close_sheet();
        }
        owner.bump();
    });
    if index != restore_sheet::CONFIRM {
        return;
    }
    let step = with_mirror_state(|state| {
        let state = state?;
        NOTIFICATIONS.with(|stream| Some(prompt.confirm(state, &mut stream.borrow_mut())))
    });
    let message = match step {
        None => bodies::refusal(&Failure::NoCore).message,
        Some(Err(gone)) => gone.message().to_owned(),
        Some(Ok(restore_sheet::Step::Open(command, scope))) => return send_open(scope, command),
        Some(Ok(restore_sheet::Step::Restore(run))) => return send_restore(prompt, run),
    };
    with_window(|owner| owner.show_status(Some(&message)));
}

/// Тихий возврат «Вернуть и открыть»: исход отклика — потоку уведомлений при любом исходе,
/// возвращённый проект открывается.
fn send_restore(prompt: RestorePrompt, run: notifications::Run) {
    let notifications::Run {
        command,
        scope,
        echo,
    } = run;
    let tag = Some(Sent::command(
        command.name(),
        &command,
        ReceiptSource::Button,
    ));
    let sent = command.clone();
    let done = move |outcome: Result<Reply, Failure>| {
        defer(move |app| {
            if let Some(echo) = echo {
                let reply = outcome.as_ref().ok().map(|reply| reply.revision);
                let seen = MIRROR.with(|mirror| mirror.borrow().as_ref().map(Mirror::revision));
                NOTIFICATIONS.with(|stream| {
                    stream
                        .borrow_mut()
                        .settle(echo, reply, seen.unwrap_or_default());
                });
            }
            match outcome {
                Ok(reply) => {
                    note_receipt(tag, Ending::Reply(&reply));
                    let (command, scope) = prompt.open();
                    send_open(scope, command);
                }
                Err(Failure::Core(error)) => {
                    on_refused(app, &sent, &error);
                    note_receipt(tag, Ending::Refused(&error));
                    with_window(|owner| owner.show_status(Some(error.message())));
                }
                Err(failure @ (Failure::NoReply | Failure::NoCore)) => {
                    if matches!(failure, Failure::NoReply) {
                        note_receipt(tag, Ending::NoReply);
                    }
                    with_window(|owner| {
                        owner.show_status(Some(&bodies::refusal(&failure).message));
                    });
                }
            }
        });
    };
    let mut done = Some(done);
    CORE.with(|slot| {
        if let Ok(link) = slot.try_borrow()
            && let Some(link) = link.as_ref()
            && let Some(done) = done.take()
        {
            link.request(scope, command, done);
        }
    });
    if let Some(done) = done {
        done(Err(Failure::NoCore));
    }
}

/// Открытие из интерфейса командой `command` в области `scope`: исход `project.open` разбирает
/// [`open_outcome`], отказ — строка статуса.
fn send_open(scope: TreeScope, command: Command) {
    let tag = Some(Sent::command(
        command.name(),
        &command,
        ReceiptSource::Button,
    ));
    let sent = command.clone();
    let done = move |outcome: Result<Reply, Failure>| {
        defer(move |_| match outcome {
            Ok(reply) => {
                note_receipt(tag, Ending::Reply(&reply));
                open_outcome(&sent, &reply);
            }
            Err(Failure::Core(error)) => {
                note_receipt(tag, Ending::Refused(&error));
                with_window(|owner| owner.show_status(Some(error.message())));
            }
            Err(failure @ (Failure::NoReply | Failure::NoCore)) => {
                if matches!(failure, Failure::NoReply) {
                    note_receipt(tag, Ending::NoReply);
                }
                with_window(|owner| owner.show_status(Some(&bodies::refusal(&failure).message)));
            }
        });
    };
    let mut done = Some(done);
    CORE.with(|slot| {
        if let Ok(link) = slot.try_borrow()
            && let Some(link) = link.as_ref()
            && let Some(done) = done.take()
        {
            link.request(scope, command, done);
        }
    });
    if let Some(done) = done {
        done(Err(Failure::NoCore));
    }
}

/// Ячейка sheet переноса поколения `generation` меняется `edit`. `None` — sheet уже другой или
/// закрыт.
fn edit_move<R>(generation: u64, edit: impl FnOnce(&mut MoveSlot) -> R) -> Option<R> {
    MOVE.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        slot.as_mut()
            .filter(|slot| slot.generation == generation)
            .map(edit)
    })
}

/// Снимает замок закрытого sheet переноса.
fn release_move(mut slot: MoveSlot) {
    CORE.with(|core| {
        if let Ok(core) = core.try_borrow()
            && let Some(link) = core.as_ref()
            && let Err(error) = slot.lock.release(&link.core)
        {
            owner::say_err(format_args!(
                "shellio: замок sheet переноса не снят: {error}"
            ));
        }
    });
}

/// Закрывает sheet переноса поколения `generation`, если он ещё открыт, с сообщением строки
/// статуса: замок снимет синхронизация.
fn close_move(generation: u64, message: Option<&str>) {
    with_window(|owner| {
        if owner.sheet.owner() == Some(SheetOwner::Move(generation)) {
            owner.close_sheet();
        }
        if let Some(message) = message {
            owner.show_status(Some(message));
        }
        owner.bump();
    });
}

/// Шаги sheet переноса поколения `generation` по порядку: замок на набор, команды с маркером
/// замка, закрытие, сообщение. Замок не поставлен — sheet закрывается: команды под прежним
/// замком не подаются.
fn run_move(generation: u64, effects: Vec<move_sheet::Effect>) {
    for effect in effects {
        match effect {
            move_sheet::Effect::Lock(projects) => {
                let locked = CORE.with(|core| {
                    let core = core.try_borrow().ok()?;
                    let link = core.as_ref()?;
                    edit_move(generation, |slot| slot.lock.lock(&link.core, projects))
                });
                if !matches!(locked, Some(Ok(()))) {
                    close_move(generation, Some("Ядро занято: перенос не начат"));
                    return;
                }
            }
            move_sheet::Effect::Preview(command) | move_sheet::Effect::Execute(command) => {
                send_move(generation, command);
            }
            move_sheet::Effect::Close => close_move(generation, None),
            move_sheet::Effect::Say(message) => close_move(generation, Some(&message)),
        }
    }
    with_window(OwnerWindow::bump);
}

/// Команда sheet переноса поколения `generation` с маркером его замка: вход интерфейса, ядро
/// пересчитывает препятствия и уводит окно за проектом. Ответ уходит модели на главном потоке.
fn send_move(generation: u64, command: Command) {
    let marker = MOVE.with(|slot| {
        let slot = slot.try_borrow().ok()?;
        slot.as_ref()
            .filter(|slot| slot.generation == generation)?
            .lock
            .marker()
    });
    let Some(marker) = marker else {
        return close_move(generation, Some("Замок переноса не поставлен"));
    };
    let sent = CORE.with(|core| {
        let core = core.try_borrow().ok()?;
        let link = core.as_ref()?;
        match link.core.try_request_in_sheet(marker, command) {
            Ok(receipt) => {
                link.runtime.spawn(async move {
                    let outcome = match receipt.await {
                        Ok(Ok(reply)) => Ok(reply),
                        Ok(Err(error)) => Err(Failure::Core(error)),
                        Err(_) => Err(Failure::NoReply),
                    };
                    defer(move |_| move_answered(generation, outcome));
                });
            }
            Err(error) => defer(move |_| move_answered(generation, Err(Failure::Core(error)))),
        }
        Some(())
    });
    if sent.is_none() {
        defer(move |_| move_answered(generation, Err(Failure::NoCore)));
    }
}

/// Исход команды sheet переноса поколения `generation`: модель решает, показать состав, вернуть
/// sheet с новым списком или закрыть его.
fn move_answered(generation: u64, outcome: Result<Reply, Failure>) {
    let effects = with_mirror_state(|state| {
        let state = state?;
        edit_move(generation, |slot| match &outcome {
            Ok(Reply {
                value: ReplyValue::Command(value),
                ..
            }) => slot.sheet.answered(state, Ok(value)),
            Ok(_) => vec![
                move_sheet::Effect::Close,
                move_sheet::Effect::Say("Ядро ответило не так, как ожидалось".to_owned()),
            ],
            Err(Failure::Core(error)) => slot.sheet.answered(state, Err(error)),
            Err(Failure::NoReply | Failure::NoCore) => vec![
                move_sheet::Effect::Close,
                move_sheet::Effect::Say("Ядро не ответило".to_owned()),
            ],
        })
    });
    if let Some(effects) = effects {
        run_move(generation, effects);
    }
}

/// Действие номер `index` sheet переноса: «Отменить» или «Перенести».
fn run_move_action(generation: u64, index: usize) {
    let effects = edit_move(generation, |slot| match index {
        1 => slot.sheet.confirm(),
        _ => slot.sheet.cancel(),
    });
    match effects {
        Some(effects) => run_move(generation, effects),
        None => close_move(generation, None),
    }
}

/// Нажатие строки тела sheet переноса: выбор цели или «Вместе с …».
fn on_move_intent(generation: u64, intent: SheetFormIntent) {
    let SheetFormIntent::RowButton { row, .. } = intent else {
        return;
    };
    let effects = with_mirror_state(|state| {
        let state = state?;
        edit_move(generation, |slot| slot.sheet.press(state, &row))
    });
    if let Some(effects) = effects {
        run_move(generation, effects);
    }
}

/// Причины в ядре сменились: открытый sheet переноса спрашивает состав заново.
fn refresh_move() {
    let refreshed = MOVE.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        let slot = slot.as_mut()?;
        Some((slot.generation, slot.sheet.refresh()))
    });
    if let Some((generation, effects)) = refreshed
        && !effects.is_empty()
    {
        run_move(generation, effects);
    }
}

/// Признак открытого sheet в акторе без набора проектов. Очередь ядра занята или ядра нет — sheet
/// открывается без признака.
fn mark_sheet() -> Option<SheetMarker> {
    CORE.with(|slot| {
        let slot = slot.try_borrow().ok()?;
        let link = slot.as_ref()?;
        match link.core.try_sheet_open(Vec::new()) {
            Ok(marker) => Some(marker),
            Err(error) => {
                owner::say_err(format_args!(
                    "shellio: признак открытого sheet не поставлен: {error}"
                ));
                None
            }
        }
    })
}

/// Снимает признак открытого sheet с маркером `marker`.
fn unmark_sheet(marker: Option<SheetMarker>) {
    let Some(marker) = marker else {
        return;
    };
    CORE.with(|slot| {
        if let Ok(slot) = slot.try_borrow()
            && let Some(link) = slot.as_ref()
            && let Err(error) = link.core.try_sheet_close(marker)
        {
            owner::say_err(format_args!(
                "shellio: признак открытого sheet не снят: {error}"
            ));
        }
    });
}

/// Исход sheet телу-владельцу на следующем обороте: закрытие зовут изнутри окна, а вид вправе
/// ответить на исход новым запросом или новым sheet.
fn tell_sheet(notice: Option<Notice>) {
    let Some(Notice { body, event }) = notice else {
        return;
    };
    defer(move |_| {
        with_window(|owner| {
            if let Some(layout) = owner.layout.as_mut() {
                match body {
                    Teller::Panel(body) => layout.sheet_event(body, event),
                    Teller::Home(body) => layout.home_sheet_event(body, event),
                };
            }
        });
    });
}

/// Sheet, который открывает тело панели. Открывается, только если тело того же поколения живо в
/// показанной рабочей области видимого окна; припаркованное тело или скрытое окно получают
/// закрытие без действия, исчезнувшее тело — ничего. Модальное наложение закрывается до открытия.
fn open_body_sheet(body: SheetBody, content: SheetContent) {
    let holder = with_window(|owner| {
        let holder = owner.layout.as_ref()?.sheet_holder(body);
        Some(match holder {
            Holder::Shown if !owner.window.is_visible() => Holder::Parked,
            holder => holder,
        })
    })
    .flatten();
    match holder {
        Some(Holder::Shown) => {}
        Some(Holder::Parked) => {
            return tell_sheet(Some(Notice {
                body: Teller::Panel(body),
                event: SheetEvent::Dismissed,
            }));
        }
        Some(Holder::Gone) | None => return,
    }
    let modal = with_router(|router| router.modal().map(|modal| modal.kind)).flatten();
    if let Some(kind) = modal {
        close_overlay(kind);
    }
    with_window(|owner| {
        owner.open_sheet(SheetOpen {
            owner: SheetOwner::Panel(body),
            content,
        });
        owner.bump();
    });
}

/// Sheet, который открывает тело Home. Открывается, только если вид Home того же поколения с этой
/// частью жив в видимом окне; скрытое окно даёт закрытие без действия, ушедший вид — ничего.
/// Модальное наложение закрывается до открытия.
fn open_home_sheet(body: HomeSheet, content: SheetContent) {
    let holder = with_window(|owner| {
        let holder = owner.layout.as_ref()?.home_sheet_holder(body);
        Some(match holder {
            Holder::Shown if !owner.window.is_visible() => Holder::Parked,
            holder => holder,
        })
    })
    .flatten();
    match holder {
        Some(Holder::Shown) => {}
        Some(Holder::Parked) => {
            return tell_sheet(Some(Notice {
                body: Teller::Home(body),
                event: SheetEvent::Dismissed,
            }));
        }
        Some(Holder::Gone) | None => return,
    }
    let modal = with_router(|router| router.modal().map(|modal| modal.kind)).flatten();
    if let Some(kind) = modal {
        close_overlay(kind);
    }
    with_window(|owner| {
        owner.open_sheet(SheetOpen {
            owner: SheetOwner::Home(body),
            content,
        });
        owner.bump();
    });
}

/// Служебное закрытие наложения вида `kind`: как `Esc`, источник восстанавливается. Другое
/// открытое наложение не трогается.
fn close_overlay(kind: OverlayKind) {
    let modal = with_router(|router| {
        if router.modal().is_some_and(|modal| modal.kind == kind) {
            router.close()
        } else {
            None
        }
    })
    .flatten();
    if let Some(modal) = modal {
        restore_source(modal);
    }
}

/// Наложение закрыто без действия: состав забыт, источнику возвращаются фокус и режим. Закрытая
/// с тех пор панель не трогается: маршрутизатор уже снял её из источника.
fn restore_source(modal: Modal<ModeReceiver>) {
    OVERLAY.with(|state| *state.borrow_mut() = OverlayState::default());
    show_palette();
    return_input(modal.source);
}

/// Источнику снятого слоя возвращаются режим и ввод.
fn return_input(source: OverlaySource<ModeReceiver>) {
    let input = source.mode == Mode::Input;
    let in_filter = source.in_filter;
    match source.receiver {
        Some(ModeReceiver::Panel(panel)) => with_window(|owner| {
            if let Some(layout) = owner.layout.as_ref() {
                if input {
                    layout.resume_input(panel, in_filter);
                } else {
                    layout.set_input(panel, false);
                }
            }
        }),
        Some(ModeReceiver::Home(home)) => with_window(|owner| {
            if let Some(layout) = owner.layout.as_ref() {
                if input {
                    layout.resume_home_input(home, in_filter);
                } else {
                    layout.set_home_input(home, false);
                }
            }
        }),
        Some(ModeReceiver::GalleryInput(_)) | None => None,
    };
    follow_field();
    with_window(|owner| owner.bump());
}

/// Клавиша управления открытым наложением. `Tab` и `Shift-Tab` перебирают категории палитры.
/// Однозначная метка нажимает свою цель, набор без совпадений закрывает метки без действия.
fn on_overlay_key(app: &App, kind: OverlayKind, chord: Chord) {
    let open = with_router(|router| router.modal().map(|modal| modal.kind)).flatten();
    if open != Some(kind) {
        return;
    }
    match kind {
        OverlayKind::Palette => {
            let chosen = OVERLAY.with(|state| {
                let mut state = state.borrow_mut();
                let palette = state.palette.as_mut()?;
                palette_key(palette, chord)
            });
            if let Some(row) = chosen {
                return run_palette_row(app, row, ReceiptSource::Key);
            }
            show_palette();
        }
        OverlayKind::Hints => {
            let Some(sign) = chord.sign() else {
                return;
            };
            let step = OVERLAY.with(|state| {
                let mut state = state.borrow_mut();
                let (labels, targets) = state.hints.as_mut()?;
                Some(match labels.press(sign) {
                    HintStep::Narrowed => None,
                    HintStep::Activate(index) => Some(targets.get(index).cloned()),
                    HintStep::Cancel => Some(None),
                })
            });
            match step.flatten() {
                None => {}
                Some(Some(target)) => return press_hint(app, target.id),
                // Набор без совпадений закрывает метки без действия.
                Some(None) => return close_overlay(OverlayKind::Hints),
            }
        }
        OverlayKind::Cmdline => {
            // `Enter` исполняет текст поля; остальные клавиши управления строка не принимает.
            if Chord::parse("Enter").ok() == Some(chord) {
                let text = with_window(|owner| owner.cmdline.as_ref().map(CommandLine::text))
                    .flatten()
                    .unwrap_or_else(|| OVERLAY.with(|state| state.borrow().text.clone()));
                cmdline_run(app, text);
                return;
            }
        }
    }
    with_window(|owner| owner.bump());
}

/// Намерение поля командной строки: правка — текст состава, `Enter` — исполнение, `Esc` —
/// закрытие без действия.
fn on_cmdline_intent(app: &App, intent: TextFieldIntent) {
    let open = with_router(|router| router.modal().map(|modal| modal.kind)).flatten();
    if open != Some(OverlayKind::Cmdline) {
        return;
    }
    match intent {
        TextFieldIntent::Changed(text) => {
            let typed = !text.is_empty();
            OVERLAY.with(|state| state.borrow_mut().text = text);
            with_router(|router| router.set_typed(typed));
            with_window(|owner| owner.bump());
        }
        TextFieldIntent::Submitted(text) => {
            cmdline_run(app, text);
        }
        TextFieldIntent::Cancelled => close_overlay(OverlayKind::Cmdline),
    }
}

/// Метка набрана целиком. Как строка палитры (правило «Выполнение»): метки закрываются, источник
/// восстанавливается, затем цель, найденная заново по имени узла, нажимается тем же обработчиком,
/// что щелчок, — квитанцию пишет этот обработчик. Цель, которой больше нет, не нажимается.
///
/// Поиск и нажатие идут блоком цикла главного потока, а не здесь, в блоке главной очереди:
/// `performClick:` крутит вложенный цикл, в нём срабатывает отложенное открытие меню «…», и меню
/// стояло бы внутри блока очереди — чтения и команды ждали бы его закрытия. Нажатие идёт вне
/// заимствования окна: обработчик щелчка может обратиться к окну сам.
fn press_hint(app: &App, id: String) {
    if let Some(modal) = with_router(KeyRouter::close).flatten() {
        restore_source(modal);
    }
    app.perform_in_loop(move |_| {
        let Some(found) = with_window(|owner| {
            let target = retarget(&owner.inspect_view().components, &id)?;
            Some((target.object, owner.window.pressable(target.object)))
        })
        .flatten() else {
            // Цель исчезла, скрылась, ушла за край, перекрыта или отключена: не нажимается.
            return;
        };
        match found {
            (_, Some(pressable)) => {
                if !pressable.press() {
                    owner::say_err(format_args!(
                        "shellio: цель метки {id} не нажалась: у вида нет обработчика нажатия"
                    ));
                }
            }
            (object, None) => owner::say_err(format_args!(
                "shellio: цель метки {id} не найдена среди видов окна (объект {object:#x})"
            )),
        }
    });
}

/// Намерение вида палитры. Щелчок по строке выполняет её, как в прототипе (`overlays.js:247`).
fn on_palette_intent(app: &App, intent: PaletteIntent) {
    let open = with_router(|router| router.modal().map(|modal| modal.kind)).flatten();
    if open != Some(OverlayKind::Palette) {
        return;
    }
    match intent {
        PaletteIntent::Edited(query) => {
            let typed = OVERLAY.with(|state| {
                let mut state = state.borrow_mut();
                let palette = state.palette.as_mut()?;
                palette.set_query(&query);
                Some(!palette.query().is_empty())
            });
            if let Some(typed) = typed {
                with_router(|router| router.set_typed(typed));
            }
            show_palette();
            with_window(|owner| owner.bump());
        }
        PaletteIntent::Select(id) | PaletteIntent::Activate(id) => {
            let row = OVERLAY.with(|state| {
                let state = state.borrow();
                let palette = state.palette.as_ref()?;
                palette.rows().iter().find(|row| row.id == id).cloned()
            });
            if let Some(row) = row {
                run_palette_row(app, row, ReceiptSource::Button);
            }
        }
        PaletteIntent::Dismiss => close_overlay(OverlayKind::Palette),
    }
}

/// Вид палитры по состоянию наложения: открытая палитра показывает свой состав, иначе окно
/// палитры снято и key вернулся окну владельца.
fn show_palette() {
    let state = OVERLAY.with(|state| {
        let state = state.borrow();
        // Палитра без состава (реестр или keymap недоступны) — пустая выдача, а не невидимое
        // модальное наложение.
        (state.kind == Some(OverlayKind::Palette)).then(|| {
            state
                .palette
                .as_ref()
                .map_or_else(CommandPaletteState::default, palette_spec)
        })
    });
    with_window(|owner| {
        let Some(palette) = owner.palette.as_ref() else {
            return;
        };
        match state {
            Some(state) => {
                palette.set_state(state);
                if !palette.is_open() {
                    palette.open(&owner.window);
                }
            }
            None if palette.is_open() => palette.close(&owner.window),
            None => {}
        }
    });
}

/// Состояние вида палитры из модели: подписи плашек клавиш — по правилу `K.keyChips` прототипа.
fn palette_spec(palette: &Palette) -> CommandPaletteState {
    let view = palette.view();
    CommandPaletteState {
        query: palette.query().to_owned(),
        category: palette.category_title().map(str::to_owned),
        groups: view
            .groups
            .iter()
            .map(|group| PaletteGroupSpec {
                title: group.group.title.clone(),
                rows: group
                    .rows
                    .iter()
                    .filter_map(|&index| palette.rows().get(index))
                    .map(palette_row_spec)
                    .collect(),
            })
            .collect(),
        selected: palette.selected_row().map(|row| row.id.clone()),
    }
}

fn palette_row_spec(row: &PaletteRow) -> PaletteRowSpec {
    let chords: Vec<String> = row
        .keys
        .as_deref()
        .map(|keys| keys.split(' ').map(str::to_owned).collect())
        .unwrap_or_default();
    PaletteRowSpec {
        id: row.id.clone(),
        icon: row.icon.clone(),
        title: row.title.clone(),
        detail: row.detail.clone(),
        keys: chip_badges(&chords),
    }
}

/// Чтение `ui.overlay`. `None` — окна нет.
fn overlay_view() -> Option<OverlayView> {
    let cursor = with_router(|router| router.popover().and_then(|layer| layer.cursor)).flatten();
    let keymap = RECORDER.with(|slot| slot.borrow().view().map(|(_, view)| view));
    let (mut popover, sheet) = with_window(|owner| {
        (
            owner.popover.view_state(cursor),
            owner.sheet.view_state(keymap),
        )
    })?;
    if let Some(view) = popover
        .as_mut()
        .filter(|view| view.owner == PopoverOwnerView::Picker)
    {
        view.cursor = with_mirror_state(|state| {
            let state = state?;
            PICKER.with(|slot| slot.borrow().as_ref()?.picker.cursor_line(state))
        });
        view.picker = PICKER.with(|slot| {
            let slot = slot.borrow();
            let picker = &slot.as_ref()?.picker;
            let totals = picker.totals()?;
            Some(PickerView {
                query: picker.query().to_owned(),
                shown: totals.shown,
                found: totals.found,
            })
        });
    }
    if let Some(view) = popover
        .as_mut()
        .filter(|view| view.owner == PopoverOwnerView::Switcher)
    {
        view.switcher = SWITCHER.with(|slot| {
            let slot = slot.borrow();
            let switcher = slot.as_ref()?;
            Some(SwitcherView {
                query: switcher.query().to_owned(),
                column: match switcher.column() {
                    Column::Projects => SwitcherColumnView::Projects,
                    Column::Workbenches => SwitcherColumnView::Workbenches,
                },
                project: switcher.project(),
                workbench: switcher.workbench(),
            })
        });
    }
    let modal = with_router(|router| router.modal().cloned()).flatten();
    Some(OVERLAY.with(|state| {
        let state = state.borrow();
        let kind = modal.as_ref().map(|modal| modal.kind);
        OverlayView {
            pid: std::process::id(),
            kind: kind.map(|kind| match kind {
                OverlayKind::Palette => OverlayViewKind::Palette,
                OverlayKind::Hints => OverlayViewKind::Hints,
                OverlayKind::Cmdline => OverlayViewKind::Cmdline,
            }),
            source: modal.as_ref().map(|modal| OverlaySourceView {
                panel: match modal.source.receiver {
                    Some(ModeReceiver::Panel(panel)) => Some(panel),
                    Some(ModeReceiver::GalleryInput(_) | ModeReceiver::Home(_)) | None => None,
                },
                receiver: modal.source.receiver,
                mode: wire_panel_mode(modal.source.mode),
                field: modal.source.field,
            }),
            palette: (kind == Some(OverlayKind::Palette))
                .then(|| palette_view(state.palette.as_ref())),
            hints: (kind == Some(OverlayKind::Hints)).then(|| hints_view(state.hints.as_ref())),
            cmdline: (kind == Some(OverlayKind::Cmdline)).then(|| CmdlineStateView {
                text: state.text.clone(),
            }),
            which_key: kind.is_none().then(which_view).flatten(),
            popover,
            sheet,
        }
    }))
}

/// Метки, совпавшие с набранной частью, для `ui.overlay`.
fn hints_view(hints: Option<&(HintLabels, Vec<HintTarget>)>) -> HintsStateView {
    let Some((labels, targets)) = hints else {
        return HintsStateView {
            typed: String::new(),
            labels: Vec::new(),
        };
    };
    HintsStateView {
        typed: labels.typed().to_owned(),
        labels: labels
            .visible()
            .filter_map(|(index, text)| {
                let target = targets.get(index)?;
                Some(HintLabelView {
                    text: text.to_owned(),
                    target: target.key.clone(),
                    frame: target.frame,
                })
            })
            .collect(),
    }
}

/// Состав показанной подсказки which-key для `ui.overlay`.
fn which_view() -> Option<WhichKeyView> {
    WHICH.with(|which| {
        which.borrow().shown.as_ref().map(|shown| WhichKeyView {
            prefix: shown.prefix.clone(),
            title: shown.title.clone(),
            items: shown
                .items
                .iter()
                .map(|item| WhichItemView {
                    key: item.key.clone(),
                    label: item.label.clone(),
                    group: item.group,
                })
                .collect(),
        })
    })
}

/// Набранный префикс для строки статуса: по строке на аккорд маршрутизатора, как их пишет keymap и
/// which-key («Space», «Ctrl-w»).
fn status_prefix(pending: &[Chord]) -> Vec<String> {
    pending.iter().map(Chord::to_string).collect()
}

/// Сверяет подсказку which-key с набранным префиксом `pending` (правило «which-key не
/// модальный»): пустой префикс её снимает, показанная подсказка сразу следует за новым префиксом,
/// иначе появление ждёт задержки `which_key_delay`. `true` — показанный состав изменился.
fn sync_which_key(keymap: &Keymap, pending: &[Chord]) -> bool {
    WHICH.with(|slot| {
        let mut which = slot.borrow_mut();
        if which.prefix == pending {
            return false;
        }
        which.prefix = pending.to_vec();
        which.generation += 1;
        if pending.is_empty() {
            return which.shown.take().is_some();
        }
        if which.shown.is_some() {
            let next = which_now(keymap, pending);
            let changed = which.shown != next;
            which.shown = next;
            return changed;
        }
        if let Some(delay) = which_key_delay(pending, keymap.leader()) {
            let generation = which.generation;
            MainThread::new().exec_after(delay, move |_| show_which_key(generation));
        }
        false
    })
}

/// Отложенный показ: префикс поколения `generation` всё ещё набран.
fn show_which_key(generation: u64) {
    let Some(snapshot) = KEYMAP.with(|slot| slot.borrow().clone()) else {
        return;
    };
    let Some(pending) = with_router(|router| router.pending().to_vec()) else {
        return;
    };
    let changed = WHICH.with(|slot| {
        let mut which = slot.borrow_mut();
        if which.generation != generation || which.prefix != pending || pending.is_empty() {
            return false;
        }
        which.shown = which_now(&snapshot.keymap, &pending);
        which.shown.is_some()
    });
    if changed {
        with_window(OwnerWindow::bump);
    }
}

/// Продолжения префикса в контекстах панели с фокусом, как их решит маршрутизатор.
fn which_now(keymap: &Keymap, pending: &[Chord]) -> Option<WhichKey> {
    let registry = plugins::shared_registry().ok()?;
    let panel = KEY_PANEL.with(|slot| slot.borrow().clone());
    let mode = panel.as_ref().map_or(Some(Mode::Navigation), |panel| {
        with_router(|router| router.mode(&panel.receiver))
    })?;
    let contexts = Keymap::contexts(mode, panel.as_ref().map(|panel| panel.plugin.as_str()));
    which_key(keymap, &contexts, pending, &|binding| {
        which_titles::title(binding, &registry)
    })
}

/// Панель и режим источника открытого наложения.
fn modal_source() -> Option<(Option<PanelId>, Mode)> {
    with_router(|router| {
        router.modal().map(|modal| {
            let panel = match modal.source.receiver {
                Some(ModeReceiver::Panel(panel)) => Some(panel),
                Some(ModeReceiver::GalleryInput(_) | ModeReceiver::Home(_)) | None => None,
            };
            (panel, modal.source.mode)
        })
    })
    .flatten()
}

/// Выдача провайдеров поиска по проекциям активного воркспейса и сцене палитры панели-источника
/// `panel` в режиме `mode`; `then` получает выдачу, проекции и факты сцены.
fn palette_search<R>(
    panel: Option<PanelId>,
    mode: Mode,
    then: impl FnOnce(
        shellio_plugin_api::SearchResults,
        &shellio_plugin_api::Projections,
        &Facts<'_>,
    ) -> R,
) -> Option<R> {
    let registry = plugins::shared_registry().ok()?;
    let projections = active_projections().unwrap_or_default();
    with_window(|owner| {
        let dark = matches!(
            owner.window.selection().cell.cell.appearance,
            Appearance::Dark
        );
        let layout = owner.layout.as_ref();
        let scene = layout.and_then(LayoutUi::scene);
        let resolve = |name: &str| layout?.resolve_args(panel?, name);
        let facts = Facts {
            scene,
            registry: &registry,
            panel,
            mode,
            dark,
            resolve: &resolve,
        };
        let results = search::results(&registry, &projections, &facts);
        then(results, &projections, &facts)
    })
}

/// Палитра из выдачи провайдеров поиска, сцены и действующей таблицы для панели-источника
/// `panel` в режиме `mode` вместе с выдачей, по которой она построена.
fn new_palette(
    panel: Option<PanelId>,
    mode: Mode,
) -> Option<(Palette, shellio_plugin_api::SearchResults)> {
    let (source, results) = palette_search(panel, mode, |results, projections, facts| {
        let source = search::palette_source(&results, projections, palette_source::lists(facts));
        (source, results)
    })?;
    KEYMAP.with(|slot| {
        let slot = slot.borrow();
        let keymap = &slot.as_ref()?.keymap;
        Some((Palette::new(&source, keymap, "", Category::All), results))
    })
}

fn model_category(category: PaletteCategory) -> Category {
    match category {
        PaletteCategory::All => Category::All,
        PaletteCategory::Group(id) => Category::Group(id),
    }
}

fn wire_category(category: &Category) -> PaletteCategory {
    match category {
        Category::All => PaletteCategory::All,
        Category::Group(id) => PaletteCategory::Group(id.clone()),
    }
}

/// Клавиша управления палитрой: категории, выбор и выполнение. Возвращает строку для выполнения;
/// `Enter` без строк ничего не выполняет, палитра остаётся открытой.
fn palette_key(palette: &mut Palette, chord: Chord) -> Option<PaletteRow> {
    let is = |names: &[&str]| {
        names
            .iter()
            .any(|name| Chord::parse(name).ok() == Some(chord))
    };
    if is(&["Tab"]) {
        palette.next_category();
    } else if is(&["Shift-Tab"]) {
        palette.prev_category();
    } else if is(&["Down", "Ctrl-n", "Ctrl-j"]) {
        palette.select_next();
    } else if is(&["Up", "Ctrl-p", "Ctrl-k"]) {
        palette.select_prev();
    } else if is(&["Enter"]) {
        return palette.selected_row().cloned();
    }
    None
}

/// Выполнение строки палитры по правилу «Выполнение»: палитра закрывается, источнику
/// возвращаются фокус и режим, затем действие идёт тем же обработчиком, что клавиша, с одной
/// записью кольца квитанций: `source` — клавиша `Enter` или щелчок по строке.
///
/// Строка провайдера поиска перед исполнением сверяется со свежей выдачей по фактам той же
/// панели и режима (`search::palette_run`): устаревшая называется в строке статуса без действия.
fn run_palette_row(app: &App, row: PaletteRow, source: ReceiptSource) {
    let (panel, shown) = OVERLAY.with(|state| {
        let mut state = state.borrow_mut();
        (state.panel, state.search.take())
    });
    let checked = shown.and_then(|shown| {
        let (from, mode) = modal_source()?;
        palette_search(from, mode, |fresh, _, _| {
            search::palette_run(&shown, &fresh, &row.id)
        })
    });
    if let Some(modal) = with_router(KeyRouter::close).flatten() {
        restore_source(modal);
    }
    let action = match checked {
        Some(search::PaletteRun::Stale(message)) => {
            with_window(|owner| {
                owner.show_status(Some(&message));
                owner.bump();
            });
            mark_status();
            return;
        }
        Some(search::PaletteRun::Run(name, args)) => Action { name, args },
        Some(search::PaletteRun::Own) | None => Action {
            name: row.action,
            args: row.args,
        },
    };
    run_action_with(app, action, Some(source), false, panel);
}

/// Состав палитры для `ui.overlay`.
fn palette_view(palette: Option<&Palette>) -> PaletteStateView {
    let Some(palette) = palette else {
        return PaletteStateView {
            query: String::new(),
            category: PaletteCategory::All,
            groups: Vec::new(),
            selected: None,
            matched: 0,
        };
    };
    let view = palette.view();
    PaletteStateView {
        query: palette.query().to_owned(),
        category: wire_category(palette.category()),
        groups: view
            .groups
            .iter()
            .map(|group| PaletteGroupView {
                title: group.group.title.clone(),
                rows: group
                    .rows
                    .iter()
                    .filter_map(|&index| palette.rows().get(index))
                    .map(|row| PaletteRowView {
                        id: row.id.clone(),
                        title: row.title.clone(),
                        detail: row.detail.clone(),
                        key: row.keys.clone(),
                    })
                    .collect(),
            })
            .collect(),
        selected: palette.selected_row().map(|row| row.id.clone()),
        matched: view.matched,
    }
}

/// `cmdline.run`: текст строки `:` по грамматике. По правилу «Выполнение» открытая строка
/// закрывается и источнику возвращаются фокус и режим, затем действие идёт обработчиком клавиши
/// без записи кольца. Неизвестная команда называется в строке статуса.
fn cmdline_run(app: &App, text: String) -> Option<CmdlineRunView> {
    let source = modal_source().unwrap_or_else(|| {
        let panel = KEY_PANEL.with(|slot| match slot.borrow().as_ref()?.receiver {
            ModeReceiver::Panel(panel) => Some(panel),
            ModeReceiver::GalleryInput(_) | ModeReceiver::Home(_) => None,
        });
        (panel, Mode::Navigation)
    });
    let palette = new_palette(source.0, source.1).map(|(palette, _)| palette);
    let rows = palette.as_ref().map_or(&[][..], Palette::rows);
    let resolved = shellio_keymap::resolve_cmdline(&text, rows);
    let mut view = CmdlineRunView {
        pid: std::process::id(),
        text: text.clone(),
        outcome: CmdlineOutcome::Empty,
        action: None,
        args: None,
        message: None,
    };
    close_overlay(OverlayKind::Cmdline);
    match resolved {
        shellio_keymap::Cmdline::Empty => {}
        shellio_keymap::Cmdline::Command(command) => {
            let action = cmdline_action(command);
            view.outcome = CmdlineOutcome::Run;
            view.action = Some(action.name.clone());
            view.args.clone_from(&action.args);
            run_action(app, action, None);
        }
        shellio_keymap::Cmdline::Fallback(row) => {
            let action = Action {
                name: row.action.clone(),
                args: row.args.clone(),
            };
            view.outcome = CmdlineOutcome::Run;
            view.action = Some(action.name.clone());
            view.args.clone_from(&action.args);
            run_action_with(app, action, None, false, source.0);
        }
        shellio_keymap::Cmdline::Go(target) => {
            let candidates = go_candidates();
            let message = match shellio_keymap::resolve_go(&target, &candidates) {
                shellio_keymap::Go::Open(candidate) => {
                    let (name, args) = search::go_action(candidate);
                    let action = Action {
                        name: name.to_owned(),
                        args: Some(args),
                    };
                    view.outcome = CmdlineOutcome::Run;
                    view.action = Some(action.name.clone());
                    view.args.clone_from(&action.args);
                    run_action(app, action, None);
                    None
                }
                shellio_keymap::Go::Ambiguous(found) => {
                    view.outcome = CmdlineOutcome::Ambiguous;
                    Some(shellio_keymap::go_ambiguous_message(&target, &found))
                }
                shellio_keymap::Go::Missing => {
                    view.outcome = CmdlineOutcome::Missing;
                    Some(shellio_keymap::go_missing_message(&target))
                }
            };
            if let Some(message) = message {
                with_window(|owner| {
                    owner.show_status(Some(&message));
                    owner.bump();
                });
                mark_status();
                view.message = Some(message);
            }
        }
        shellio_keymap::Cmdline::Unknown(unknown) => {
            let key = KEYMAP.with(|slot| {
                let slot = slot.borrow();
                palette_key_line(&slot.as_ref()?.keymap)
            });
            let message = shellio_keymap::unknown_message(&unknown, key.as_deref());
            with_window(|owner| {
                owner.show_status(Some(&message));
                owner.bump();
            });
            mark_status();
            view.outcome = CmdlineOutcome::Unknown;
            view.message = Some(message);
        }
    }
    Some(view)
}

/// Кандидаты `:go`: области провайдера по проекциям активного воркспейса зеркала. Без зеркала,
/// активного воркспейса или реестра кандидатов нет.
fn go_candidates() -> Vec<shellio_keymap::GoCandidate> {
    let Ok(registry) = plugins::shared_registry() else {
        return Vec::new();
    };
    active_projections().map_or_else(Vec::new, |built| search::go_candidates(&registry, &built))
}

/// Проекции активного воркспейса зеркала из кэша тел окна: на той же ревизии и тех же причинах
/// повторной сборки нет. Окно без раскладки (галерея) собирает их заново. Без зеркала или
/// активного воркспейса — `None`.
fn active_projections() -> Option<Rc<shellio_plugin_api::Projections>> {
    MIRROR.with(|mirror| {
        let mirror = mirror.try_borrow().ok()?;
        let mirror = mirror.as_ref()?;
        let state = mirror.state();
        let workspace = state.window.active_workspace?;
        let revision = mirror.revision();
        CAUSES.with(|causes| {
            let causes = causes.try_borrow().ok()?;
            let causes = causes.view();
            let cached = with_window(|owner| {
                let layout = owner.layout.as_mut()?;
                Some(layout.projections_of(state, revision, causes, workspace))
            })
            .flatten();
            cached.unwrap_or_else(|| {
                projections::build(state, revision, causes, workspace, revision).map(Rc::new)
            })
        })
    })
}

/// Клавиша палитры для сообщения о неизвестной команде по правилу `S.keyFor('palette', 'Cmd-k')`
/// прототипа: `Cmd-k`, пока она назначена палитре, иначе первая привязка; запись — строкой
/// знаков (`K.keyLine`). Без привязок — `None`.
fn palette_key_line(keymap: &Keymap) -> Option<String> {
    let sequences: Vec<String> = keymap
        .bindings()
        .iter()
        .filter(|binding| binding.action == OverlayKind::Palette.keymap_name())
        .map(|binding| binding.sequence.to_string())
        .collect();
    let chosen = sequences
        .iter()
        .find(|sequence| sequence.as_str() == "Cmd-k")
        .or_else(|| sequences.first())?;
    let chords: Vec<String> = chosen.split(' ').map(str::to_owned).collect();
    Some(key_line(&chords))
}

/// Действие keymap команды грамматики `:`.
fn cmdline_action(command: shellio_keymap::CmdlineCommand) -> Action {
    use shellio_keymap::{Axis, CmdlineCommand, Theme};
    let plain = |name: &str| Action {
        name: name.to_owned(),
        args: None,
    };
    match command {
        CmdlineCommand::Close => plain("panel.close"),
        CmdlineCommand::Zoom => plain("layout.zoom"),
        CmdlineCommand::Split(axis) => Action {
            name: "layout.split".to_owned(),
            args: Some(serde_json::json!({ "axis": match axis {
                Axis::Row => "row",
                Axis::Stack => "stack",
            } })),
        },
        CmdlineCommand::Theme(Theme::Light) => plain("ui.appearance.light"),
        CmdlineCommand::Theme(Theme::Dark) => plain("ui.appearance.dark"),
        CmdlineCommand::Theme(Theme::System) => plain("ui.appearance.system"),
    }
}

fn on_theme() {
    with_window(|owner| {
        if owner.sync_theme() {
            owner.bump();
        }
    });
}

fn on_intent(app: &App, intent: ChromeIntent) {
    match intent {
        ChromeIntent::AppearanceCycle => {
            handle(app, UiCommand::AppearanceCycle, Some(ReceiptSource::Button));
        }
        ChromeIntent::WorkspaceMenu => handle(
            app,
            UiCommand::WorkspacePopover,
            Some(ReceiptSource::Button),
        ),
        ChromeIntent::Search => handle(
            app,
            UiCommand::OverlayOpen(OverlayKind::Palette),
            Some(ReceiptSource::Button),
        ),
        ChromeIntent::Zone(button) => handle(
            app,
            UiCommand::LayoutToggle(zone_target(button)),
            Some(ReceiptSource::Button),
        ),
    }
}

/// Действие меню в команде `ui`; `None` — пункт «Открыть панель»: он идёт командой ядра.
fn command_of(action: MenuAction) -> Option<UiCommand> {
    match action {
        MenuAction::Quit => Some(UiCommand::AppQuit),
        MenuAction::CloseWindow => Some(UiCommand::WindowClose),
        MenuAction::Appearance(choice) => Some(UiCommand::AppearanceSet(core_choice(choice))),
        MenuAction::Zone(button) => Some(UiCommand::LayoutToggle(zone_target(button))),
        MenuAction::OpenPanel(_) => None,
    }
}

fn theme_choice(choice: AppearanceChoice) -> ThemeChoice {
    match choice {
        AppearanceChoice::System => ThemeChoice::System,
        AppearanceChoice::Light => ThemeChoice::Light,
        AppearanceChoice::Dark => ThemeChoice::Dark,
    }
}

/// Значение `appearance.theme` выбора оформления.
fn theme_of_choice(choice: AppearanceChoice) -> SettingTheme {
    match choice {
        AppearanceChoice::System => SettingTheme::System,
        AppearanceChoice::Light => SettingTheme::Light,
        AppearanceChoice::Dark => SettingTheme::Dark,
    }
}

/// Выбор оформления значения `appearance.theme`.
fn choice_of_theme(theme: SettingTheme) -> AppearanceChoice {
    match theme {
        SettingTheme::System => AppearanceChoice::System,
        SettingTheme::Light => AppearanceChoice::Light,
        SettingTheme::Dark => AppearanceChoice::Dark,
    }
}

fn core_choice(choice: ThemeChoice) -> AppearanceChoice {
    match choice {
        ThemeChoice::System => AppearanceChoice::System,
        ThemeChoice::Light => AppearanceChoice::Light,
        ThemeChoice::Dark => AppearanceChoice::Dark,
    }
}

#[cfg(test)]
mod tests {
    use shellio_appkit::MenuItem;

    use super::*;

    /// Сообщение о неизвестной команде называет `Cmd-k` строкой знаков, как `K.keyLine`.
    #[test]
    fn unknown_command_names_the_palette_key_as_a_line() {
        let keymap = Keymap::defaults(&[]).unwrap();
        assert_eq!(palette_key_line(&keymap).as_deref(), Some("⌘K"));
        assert_eq!(
            shellio_keymap::unknown_message("нет такой", palette_key_line(&keymap).as_deref()),
            "Неизвестная команда: нет такой. Откройте поиск ⌘K"
        );
    }

    /// Слот строки статуса показывает последнее уведомление потока активного воркспейса с числом
    /// остальных; текст без содержимого частью не становится, тон переходит в тон точки.
    #[test]
    fn status_toast_shows_the_active_stream_with_the_rest_counted() {
        let work: WorkspaceId = "00000000-0000-0000-0000-000000000001".parse().unwrap();
        let other: WorkspaceId = "00000000-0000-0000-0000-000000000002".parse().unwrap();
        let mut stream = Notifications::default();
        assert_eq!(status_toast(&stream, Some(work)), None);
        let first = stream
            .post_args(
                work,
                &serde_json::json!({ "title": "Первое", "text": "Текст" }),
            )
            .unwrap();
        stream
            .post_args(other, &serde_json::json!({ "title": "Чужое" }))
            .unwrap();
        assert_eq!(
            status_toast(&stream, Some(work)),
            Some(StatusToast {
                id: first.0,
                tone: ToastTone::Info,
                title: "Первое".to_owned(),
                text: Some("Текст".to_owned()),
                action: None,
                more: 0,
            })
        );
        let second = stream
            .post_args(
                work,
                &serde_json::json!({ "title": "Второе", "tone": "ok" }),
            )
            .unwrap();
        let toast = status_toast(&stream, Some(work)).unwrap();
        assert_eq!(
            (toast.id, toast.tone, toast.more),
            (second.0, ToastTone::Ok, 1)
        );
        assert_eq!(toast.text, None);
        assert_eq!(status_toast(&stream, None), None);
    }

    /// Время слота идёт только у уведомления, которое слот видимого окна показывает сейчас.
    #[test]
    fn slot_clock_counts_only_the_toast_on_screen() {
        assert_eq!(slot_clock(true, Some(7)), Some(NotificationId(7)));
        assert_eq!(slot_clock(false, Some(7)), None);
        assert_eq!(slot_clock(true, None), None);
    }

    /// Щелчок закрывает строку `:`, если лёг не на плашку окна владельца (правило «Отмена»).
    #[test]
    fn click_off_the_plate_closes_the_command_line_and_the_popover() {
        assert!(!click_off_plate(7, 7, true));
        assert!(click_off_plate(7, 7, false));
        assert!(click_off_plate(7, 9, true));
        assert!(click_off_plate(7, 0, false));
    }

    /// Каждая команда грамматики `:` исполняется обработчиком действия хоста, тем же, что клавиша,
    /// меню и CLI: `recognize` знает имя и принимает аргументы.
    #[test]
    fn cmdline_commands_run_through_action_handlers() {
        use shellio_keymap::{Axis, CmdlineCommand, Theme};
        let registry = shellio_plugin_api::Registry::default();
        let commands = [
            CmdlineCommand::Close,
            CmdlineCommand::Zoom,
            CmdlineCommand::Split(Axis::Row),
            CmdlineCommand::Split(Axis::Stack),
            CmdlineCommand::Theme(Theme::Light),
            CmdlineCommand::Theme(Theme::Dark),
            CmdlineCommand::Theme(Theme::System),
        ];
        let expected = [
            ("panel.close", None),
            ("layout.zoom", None),
            ("layout.split", Some(serde_json::json!({ "axis": "row" }))),
            ("layout.split", Some(serde_json::json!({ "axis": "stack" }))),
            ("ui.appearance.light", None),
            ("ui.appearance.dark", None),
            ("ui.appearance.system", None),
        ];
        for (command, (name, args)) in commands.into_iter().zip(expected) {
            let action = cmdline_action(command);
            assert_eq!(
                (action.name.as_str(), &action.args),
                (name, &args),
                "{command:?}"
            );
            assert!(
                matches!(
                    key_actions::recognize(&registry, &action.name, action.args.as_ref()),
                    Some(Ok(_))
                ),
                "{command:?} → {} {:?}",
                action.name,
                action.args
            );
        }
        for text in ["zoom", "q", "vs", "sp", "theme dark"] {
            assert!(
                matches!(
                    shellio_keymap::resolve_cmdline(text, &[]),
                    shellio_keymap::Cmdline::Command(_)
                ),
                "{text}"
            );
        }
    }
    #[test]
    fn palette_spec_follows_the_model() {
        use shellio_keymap::{
            Args, Candidate, Group, Keymap, PALETTE_COMMANDS, PALETTE_PANELS, PaletteSource,
            Section,
        };
        let candidate = |id: &str, icon: &str, title: &str, action: &str| Candidate {
            id: id.to_owned(),
            icon: icon.to_owned(),
            title: title.to_owned(),
            detail: String::new(),
            action: action.to_owned(),
            args: Args::None,
            key_action: None,
            usual: None,
            quiet: false,
        };
        let source = PaletteSource {
            sections: vec![
                Section {
                    group: Group::new(PALETTE_COMMANDS, "Команды"),
                    rows: vec![candidate(
                        "mode.toggle",
                        "cmd",
                        "Режим «Ввод»",
                        "mode.toggle",
                    )],
                },
                Section {
                    group: Group::new(PALETTE_PANELS, "Панели"),
                    rows: vec![candidate(
                        "panel.open.terminal",
                        "term",
                        "Открыть: Терминал",
                        "panel.open.terminal",
                    )],
                },
            ],
            contexts: Keymap::contexts(Mode::Navigation, None),
            ..PaletteSource::default()
        };
        let keymap = Keymap::defaults(&[]).unwrap();
        let mut palette = Palette::new(&source, &keymap, "", Category::All);
        let spec = palette_spec(&palette);
        assert_eq!(spec.category, None);
        let titles: Vec<_> = spec
            .groups
            .iter()
            .map(|group| group.title.as_str())
            .collect();
        assert_eq!(titles, ["Команды", "Панели"]);
        let mode = &spec.groups[0].rows[0];
        assert_eq!(spec.selected.as_deref(), Some("mode.toggle"));
        assert_eq!(mode.icon, "cmd");
        // Плашки клавиш — по правилу строки статуса: `Ctrl` отдельной плашкой.
        assert_eq!(mode.keys, ["Ctrl", "\\"]);
        assert_eq!(spec.groups[1].rows[0].icon, "term");

        palette.next_category();
        let spec = palette_spec(&palette);
        assert_eq!(spec.category.as_deref(), Some("Команды"));
        assert_eq!(spec.groups.len(), 1);
        palette.set_query("нет такой строки");
        let spec = palette_spec(&palette);
        assert!(spec.is_empty());
        assert_eq!(spec.selected, None);
        assert_eq!(spec.query, "нет такой строки");
    }

    #[test]
    fn component_states_reach_the_wire() {
        let field = component_state(NodeState::TextField {
            state: TextFieldState {
                value: "shellio".into(),
                placeholder: "Поиск".into(),
                editable: true,
            },
            editing: true,
        });
        assert_eq!(
            field,
            ComponentState::TextField(TextFieldView {
                value: "shellio".into(),
                placeholder: "Поиск".into(),
                editable: true,
                editing: true,
            })
        );
        let menu = component_state(NodeState::Menu(MenuState {
            open: true,
            highlighted: Some("copy".into()),
            entries: vec![
                MenuEntry::Item(MenuItem {
                    key: Some(MenuKey::command("c")),
                    checked: true,
                    submenu: Some(vec![MenuEntry::Item(MenuItem::new("inner", "Внутри"))]),
                    ..MenuItem::new("copy", "Копировать")
                }),
                MenuEntry::Separator { id: "sep".into() },
            ],
        }));
        let ComponentState::Menu(menu) = menu else {
            panic!("не меню: {menu:?}");
        };
        assert!(menu.open);
        assert_eq!(menu.highlighted.as_deref(), Some("copy"));
        assert_eq!(menu.items.len(), 2);
        let copy = &menu.items[0];
        assert_eq!(
            (
                copy.id.as_str(),
                copy.key.as_deref(),
                copy.checked,
                copy.separator
            ),
            ("copy", Some("cmd+c"), true, false)
        );
        assert_eq!(copy.submenu.as_ref().map(Vec::len), Some(1));
        assert!(menu.items[1].separator);
        assert_eq!(menu.items[1].id, "sep");
    }

    /// Строка статуса окна — корень поверхности, пустой или скрытый слот сообщения ключа не несёт.
    #[test]
    fn status_message_is_keyed_only_with_shown_text() {
        let node = |id: &str, visible: bool, label: Option<&str>| InspectNode {
            id: id.to_owned(),
            class: "StatusMessage",
            object: 1,
            parent: None,
            ck: None,
            style: None,
            truncated: None,
            under: Some(shellio_appkit::Rgba {
                r: 30,
                g: 29,
                b: 27,
                a: 1.0,
            }),
            behind: None,
            facts: shellio_appkit::ViewFacts {
                frame: Frame::new(0.0, 0.0, 1.0, 1.0),
                visible,
                first_responder: false,
                enabled: None,
                role: None,
                label: label.map(str::to_owned),
                help: None,
                selected: None,
                expanded: None,
                animation_keys: 0,
            },
            state: None,
        };
        let line = status_keyed(node("status", true, None));
        assert_eq!(line.ck.as_deref(), Some("status"));
        assert!(line.style.is_some_and(|style| style.fill.is_some()));
        let shown = status_keyed(node("status.message", true, Some("Не хватает места")));
        assert_eq!(shown.ck.as_deref(), Some("status.message"));
        assert_eq!(shown.style, None, "слот — не корень поверхности");
        for (visible, label) in [(true, None), (true, Some("")), (false, Some("текст"))] {
            assert_eq!(
                status_keyed(node("status.message", visible, label)).ck,
                None
            );
        }
        // Плашка режима приходит со своим ключом.
        let keyed = status_keyed(node("status.mode", true, Some("НАВИ")).with_ck("status.mode"));
        assert_eq!(keyed.ck.as_deref(), Some("status.mode"));
        assert_eq!(keyed.style, None, "плашка — не корень поверхности");
        // Значки префикса — узлы `status.prefix.{n}` со своими ключами, ключа сообщения они не
        // получают.
        let ids = shellio_appkit::prefix_ids(STATUS_ID, 2);
        for (id, ck) in ids.iter().zip(shellio_appkit::prefix_cks(2)) {
            assert_eq!(status_keyed(node(id, true, Some("w"))).ck, None, "{id}");
            let keyed = status_keyed(node(id, true, Some("w")).with_ck(ck.clone()));
            assert_eq!(keyed.ck, Some(ck), "{id}");
        }
        // Подпись в теле панели — тот же компонент под другим именем: ключей окна она не получает.
        for id in ["caption", "caption.message"] {
            assert_eq!(status_keyed(node(id, true, Some("текст"))).ck, None, "{id}");
        }
    }

    /// Набранный префикс уходит в строку статуса по строке на аккорд и рисуется значками по правилу
    /// `K.kbd`, узлы значков — по порядку; which-key на тех же аккордах видит тот же префикс.
    #[test]
    fn status_prefix_and_which_key_read_the_same_chords() {
        let keymap = Keymap::defaults(&[]).unwrap();
        let contexts = Keymap::contexts(Mode::Navigation, None);
        let title = |binding: &shellio_keymap::Binding| Some(binding.action.clone());
        let chords = |keys: &[&str]| -> Vec<Chord> {
            keys.iter().map(|key| Chord::parse(key).unwrap()).collect()
        };
        for (pending, typed, badges) in [
            (chords(&["Space"]), vec!["Space"], vec!["Space"]),
            (chords(&["Ctrl-w"]), vec!["Ctrl-w"], vec!["Ctrl", "w"]),
            (
                chords(&["Space", "w"]),
                vec!["Space", "w"],
                vec!["Space", "w"],
            ),
        ] {
            let prefix = status_prefix(&pending);
            assert_eq!(prefix, typed);
            let shown = shellio_appkit::key_badges(&prefix);
            assert_eq!(shown, badges, "{typed:?}");
            assert_eq!(
                shellio_appkit::prefix_ids(STATUS_ID, shown.len()).len(),
                badges.len()
            );
            let cks = shellio_appkit::prefix_cks(shown.len());
            match badges.len() {
                1 => assert_eq!(cks, ["status.prefix"], "{typed:?}"),
                n => assert_eq!(cks.len(), n, "{typed:?}"),
            }
            let which = which_key(&keymap, &contexts, &pending, &title)
                .unwrap_or_else(|| panic!("which-key пуст на {typed:?}"));
            assert_eq!(which.prefix, prefix, "{typed:?}");
        }
        assert!(status_prefix(&[]).is_empty());
        assert!(which_key(&keymap, &contexts, &[], &title).is_none());
    }

    #[test]
    fn user_event_clears_only_the_message_shown_before_it() {
        let seen = status_serial();
        assert!(outlived(seen, status_serial()));
        // Событие само показало сообщение до отложенного снятия: оно остаётся.
        mark_status();
        assert!(!outlived(seen, status_serial()));
        assert!(outlived(status_serial(), status_serial()));
    }

    /// Тело переключателя по модели: «Сейчас», колонки со значками папки и сетки, выбранные строки
    /// — курсоры колонок, id строк — те же, что у строк `ui.overlay`; запрос меняет заголовок
    /// проектов, проект без областей — пустая колонка с подсказкой.
    #[test]
    fn switcher_body_follows_the_model() {
        use shellio_core::{Project, Route, Title, UnixMillis, Workbench, Workspace};
        let id = |kind: u32, n: u32| format!("00000000-0000-0000-{kind:04}-{n:012}");
        let workspace: WorkspaceId = id(0, 1).parse().unwrap();
        let mut state = State::default();
        state.workspaces.insert(
            workspace,
            Workspace {
                id: workspace,
                title: Title::new("Работа").unwrap(),
                position: 0,
                last_workbench: None,
                deleted_at: None,
            },
        );
        for (n, title, opened) in [(1, "orbit", 30), (2, "atlas", 20)] {
            let project = Project {
                id: id(1, n).parse().unwrap(),
                workspace,
                title: Title::new(title).unwrap(),
                list_position: None,
                removed_at: None,
                last_opened_at: Some(UnixMillis(opened)),
                last_workbench: None,
            };
            state.projects.insert(project.id, project);
        }
        for (n, title) in [(1, "main"), (2, "feature-sso")] {
            let workbench = Workbench {
                id: id(2, n).parse().unwrap(),
                project: id(1, 1).parse().unwrap(),
                title: Title::new(title).unwrap(),
                position: n,
            };
            state.workbenches.insert(workbench.id, workbench);
        }
        state.window.active_workspace = Some(workspace);
        state.window.route = Route::Workbench(id(2, 2).parse().unwrap());
        let mut model = Switcher::open(&state).unwrap();
        let body = switcher_body(&state, &model);
        assert_eq!(
            body.now,
            Some(SwitcherNowState {
                project: "orbit".to_owned(),
                area: "feature-sso".to_owned(),
                removed: false,
            })
        );
        assert_eq!(body.placeholder, "Найти проект");
        let [projects, areas] = &body.columns;
        assert_eq!(projects.title, "Недавние проекты");
        assert_eq!(projects.selected, Some(0));
        assert_eq!(
            projects.rows[0].lead,
            Some(PopoverLead::Icon("folder".to_owned()))
        );
        assert_eq!(projects.rows[0].sub.as_deref(), Some("0 репозиториев"));
        assert_eq!(
            (areas.title.as_str(), areas.selected),
            ("Рабочая область", Some(1))
        );
        assert_eq!(
            areas.rows[1].lead,
            Some(PopoverLead::Icon("grid".to_owned()))
        );
        assert_eq!(areas.rows[1].sub, None);
        let lines: Vec<String> = switcher_rows(&state, &model)
            .into_iter()
            .map(|row| row.id)
            .collect();
        for row in projects.rows.iter().chain(&areas.rows) {
            assert!(lines.contains(&row.id), "{}", row.id);
        }
        model.set_query(&state, "atl".to_owned());
        let body = switcher_body(&state, &model);
        let [projects, areas] = &body.columns;
        assert_eq!(
            (projects.title.as_str(), projects.rows.len()),
            ("Проекты", 1)
        );
        assert!(areas.rows.is_empty());
        assert_eq!(areas.empty, "Первая область создастся при открытии");
    }

    #[test]
    fn menu_actions_map_to_ui_commands() {
        assert_eq!(command_of(MenuAction::Quit), Some(UiCommand::AppQuit));
        assert_eq!(
            command_of(MenuAction::CloseWindow),
            Some(UiCommand::WindowClose)
        );
        for button in ZoneButton::ALL {
            assert_eq!(
                command_of(MenuAction::Zone(button)),
                Some(UiCommand::LayoutToggle(zone_target(button)))
            );
        }
        assert_eq!(
            command_of(MenuAction::OpenPanel(0)),
            None,
            "пункт «Открыть панель» идёт командой ядра"
        );
        for choice in AppearanceChoice::ALL {
            assert_eq!(core_choice(theme_choice(choice)), choice);
            assert_eq!(
                command_of(MenuAction::Appearance(theme_choice(choice))),
                Some(UiCommand::AppearanceSet(choice))
            );
        }
    }

    /// Меню, кнопка заголовка, клавиша и CLI оформления сводятся к одному изменению службы
    /// настроек; остальные действия интерфейса настроек не трогают.
    #[test]
    fn every_appearance_entry_gives_one_settings_change() {
        for choice in AppearanceChoice::ALL {
            let theme = theme_of_choice(choice);
            assert_eq!(choice_of_theme(theme), choice);
            let set = Some(SettingsChange::Set(
                SettingKey::AppearanceTheme,
                SettingValue::Theme(theme),
            ));
            let menu = command_of(MenuAction::Appearance(theme_choice(choice))).unwrap();
            let key =
                UiCommand::from_keymap_name(&format!("ui.appearance.{}", theme.as_str())).unwrap();
            for command in [menu, key, UiCommand::AppearanceSet(choice)] {
                assert_eq!(appearance_change(command), set, "{command:?}");
            }
        }
        let cycle = UiCommand::from_keymap_name("ui.appearance.cycle").unwrap();
        assert_eq!(cycle, UiCommand::AppearanceCycle);
        assert_eq!(appearance_change(cycle), Some(SettingsChange::CycleTheme));
        for command in [
            UiCommand::WindowClose,
            UiCommand::AppQuit,
            UiCommand::PanelFilter,
            UiCommand::WorkbenchSwitcher,
        ] {
            assert_eq!(appearance_change(command), None, "{command:?}");
        }
    }

    /// Строка раздела «Оформление» панели настроек — намерение `settings.set appearance.theme` —
    /// даёт службе то же изменение, что `ui.appearance.set` того же выбора (ADR-0008).
    #[test]
    fn settings_panel_appearance_rows_give_the_ui_appearance_set_change() {
        use plugin_settings::model::{Act, Facts, SectionId, rows};
        let rows = rows(SectionId::Appearance, &Facts::default());
        assert_eq!(rows.len(), AppearanceChoice::ALL.len());
        for choice in AppearanceChoice::ALL {
            let theme = theme_of_choice(choice);
            let row = rows
                .iter()
                .find(|row| row.id.id() == theme.as_str())
                .unwrap();
            let Act::Ask(ask) = &row.act else {
                panic!("{choice:?}: строка открывает раздел");
            };
            let intent = intents::action_intent(ask.intent, &ask.args, None).unwrap();
            let HostIntent::Settings(action) = intent else {
                panic!("{choice:?}: {intent:?}");
            };
            let SettingsJob::Change(change) = settings_job(action) else {
                panic!("{choice:?}: не изменение");
            };
            assert_eq!(
                Some(change),
                appearance_change(UiCommand::AppearanceSet(choice)),
                "{choice:?}"
            );
        }
    }

    /// Число внимания других воркспейсов и разбор поповера читают `workspaces.cross_attention`
    /// действующего снимка настроек: без снимка и с выключенным параметром разбор пуст, включение
    /// даёт число, выключение его снимает.
    #[test]
    fn attention_follows_the_settings_snapshot() {
        use shellio_core::{
            Cause, CauseKind, CausesView, Project, ProjectId, Revision, Title, Workspace,
        };

        let work: WorkspaceId = "00000000-0000-0000-0000-000000000001".parse().unwrap();
        let other: WorkspaceId = "00000000-0000-0000-0000-000000000002".parse().unwrap();
        let project: ProjectId = "00000000-0000-0000-0001-000000000001".parse().unwrap();
        let mut state = State::default();
        for (position, id, title) in [(1, work, "Работа"), (2, other, "Личное")] {
            state.workspaces.insert(
                id,
                Workspace {
                    id,
                    title: Title::new(title).unwrap(),
                    position,
                    last_workbench: None,
                    deleted_at: None,
                },
            );
        }
        state.projects.insert(
            project,
            Project {
                id: project,
                workspace: other,
                title: Title::new("attn").unwrap(),
                list_position: None,
                removed_at: None,
                last_opened_at: None,
                last_workbench: None,
            },
        );
        state.window.active_workspace = Some(work);
        let causes = CausesView {
            causes: vec![Cause {
                id: "wait".to_owned(),
                kind: CauseKind::AgentWaiting,
                project,
                title: "ждёт ответа".to_owned(),
                related: Vec::new(),
            }],
            attention: Vec::new(),
        };
        CAUSES.with(|cache| cache.borrow_mut().accept(Revision(1), causes));
        let marks = |snapshot: Option<Settings>| {
            SETTINGS.with(|slot| *slot.borrow_mut() = snapshot.map(Arc::new));
            (cross_attention(), attention_marks(&state).unwrap())
        };
        assert_eq!(marks(None), (false, BTreeMap::new()), "до снимка — тихо");
        let defaults = Settings::new();
        let on = defaults.apply(Some("[workspaces]\ncross_attention = true\n"));
        let off = on.apply(Some("[workspaces]\ncross_attention = false\n"));
        assert_eq!(marks(Some(defaults)), (false, BTreeMap::new()));
        assert_eq!(marks(Some(on)), (true, BTreeMap::from([(other, 1)])));
        assert_eq!(marks(Some(off)), (false, BTreeMap::new()));
        SETTINGS.with(|slot| *slot.borrow_mut() = None);
    }

    /// Форма новой рабочей области по `S.newWorkbench` в мире P1.7: под полем «Начать с» с
    /// выбранным «Терминал», три шаблона и переключатель worktree через поле 8, все недоступны со
    /// своим объяснением и нажатием ничего не дают.
    #[test]
    fn workbench_form_shows_templates_and_worktree_unavailable() {
        let choices = workbench_choices();
        assert_eq!(choices.label, "Начать с");
        let options: Vec<&SheetOption> = choices
            .parts
            .iter()
            .filter_map(|part| match part {
                SheetPart::Option(option) => Some(option),
                _ => None,
            })
            .collect();
        assert_eq!(options.len(), choices.parts.len());
        let titles: Vec<(&str, bool, OptionControl, bool)> = options
            .iter()
            .map(|option| {
                (
                    option.title.as_str(),
                    option.on,
                    option.control,
                    option.spaced,
                )
            })
            .collect();
        assert_eq!(
            titles,
            [
                ("Терминал", true, OptionControl::Radio, false),
                ("Агент", false, OptionControl::Radio, false),
                ("Ревью", false, OptionControl::Radio, false),
                ("Новый worktree", false, OptionControl::Toggle, true),
            ]
        );
        assert!(options.iter().all(|option| !option.enabled));
        let helps: Vec<Option<&str>> = options
            .iter()
            .map(|option| option.help.as_deref())
            .collect();
        assert_eq!(
            helps,
            [
                Some(workbench_form::TEMPLATES_LATER),
                Some(workbench_form::TEMPLATES_LATER),
                Some(workbench_form::TEMPLATES_LATER),
                Some(workbench_form::WORKTREE_LATER),
            ]
        );
        assert_eq!(options[3].sub.as_deref(), Some("Работа в каталоге проекта"));
        for at in 0..options.len() {
            assert_eq!(
                shellio_appkit::rows_intent(&choices.parts, shellio_appkit::RowControl::Option(at)),
                None
            );
        }
    }
}
