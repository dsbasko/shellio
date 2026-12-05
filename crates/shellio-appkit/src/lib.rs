//! Безопасный слой shellio над AppKit (ADR-0006, ADR-0020).
//!
//! Продуктовый `unsafe` вокруг Objective-C живёт здесь, типы objc2 наружу не выходят. P1.2 даёт
//! `NSApplication` без окна приложения: [`App::run`] крутит цикл главного потока с политикой
//! `.accessory` (без Dock, но с правом стать активным), [`App::become_regular`] переводит владельца
//! в `.regular`, [`App::activate`] просит ему передний план. Второй запуск показывает служебное
//! окно за пределами всех экранов ([`App::show_service_window`]), просит передний план себе
//! ([`App::request_activation`]), узнаёт об активности событием [`Delegate::did_become_active`] и
//! передаёт её владельцу по PID ([`App::hand_off_activation_to`]) с фактами [`Transfer`]. Без
//! собственной активности он просит LaunchServices открыть бандл владельца
//! ([`App::reopen_bundle_of`], ответ [`Reopened`]). [`App::finish_terminate`] отпускает приложение
//! после порядка завершения. Другие потоки попадают на главный только через [`MainThread`] и не
//! ждут его.
//!
//! P1.3 добавляет безопасный слой для видов: владельца вида со слабыми обратными вызовами и
//! отвязкой в `Drop`, подписку на уведомления значением, изменения слоёв без неявных анимаций,
//! счётчики экземпляров ([`instance_counts`], [`late_callbacks`]), подложку [`Surface`], наблюдатель
//! ячейки темы [`CellObserver`] и монитор цикла главного потока [`LoopMonitor`]. Окно владельца
//! [`MainWindow`] с заголовком [`ChromeBar`] создаётся после выбора роли, главное меню
//! [`MainMenu`] вызывает один обработчик действий, повторное открытие приложения приходит
//! делегату ([`Delegate::reopen`]). Компоненты ADR-0002 [`TextField`], [`Menu`] (с кнопкой
//! [`MenuButton`]), [`TabStrip`], [`VirtualList`] и [`TreeList`] разделены на чистую часть и вид; главное меню построено на
//! [`Menu`]. Смена состояния компонента отдаёт [`Transition`] для журнала анимаций.
//! Компоненты размещаются в окне и в подложке через [`Piece`], галерея получает маркер поколения
//! [`GenerationMarker`] и слабое наблюдение за видами освобождённого дерева [`ViewWatch`].
//!
//! P1.4 добавляет компоненты раскладки: сплит [`SplitView`] на обычных `NSSplitViewItem` с
//! контейнером [`Pane`], плитку части [`Plate`], контейнер панели [`PanelView`], заглушку
//! «Развернуть» [`ExpandStub`] и сообщение области зон [`EmptyNote`].
//!
//! P1.5 отделяет от контейнера панели его тело: нейтральная карточка [`NeutralCard`] — отдельный
//! компонент, контейнер [`PanelView`] держит любое тело ([`PanelView::set_body`]).

#![deny(clippy::undocumented_unsafe_blocks)]

mod app;
mod banner;
mod button;
mod calibration;
mod caption;
mod check_box;
mod chip;
mod chrome_bar;
mod command_line;
mod command_palette;
mod components;
mod context_bar;
mod count_badge;
mod counters;
mod crumb_bar;
mod display_ticks;
mod empty_state;
mod fact_sheet;
mod folder_panel;
mod font;
mod hint_overlay;
mod icon;
mod icon_button;
mod inspect;
mod item_list;
mod key_badge;
mod key_monitor;
mod key_sink;
mod layer;
mod main_menu;
mod marker;
mod notify;
mod overview;
mod own;
mod panel_stub;
mod picker_body;
mod picker_view;
mod piece;
mod plate;
mod pointer;
mod popover;
mod popover_rows;
mod popover_view;
mod press;
mod radio;
mod rule;
mod runloop;
mod sheet;
mod sheet_folders;
mod sheet_form;
mod sheet_record;
mod sheet_rows;
mod sheet_view;
mod split_view;
mod status_line;
mod style;
mod surface;
mod switcher_body;
mod switcher_view;
mod table_model;
mod table_view;
mod theme_cell;
mod toggle;
mod which_key;
mod window;

pub use app::{App, Delegate, MainThread, Reopened, RunError, Transfer};
pub use banner::{
    Banner, BannerFrames, BannerIntent, BannerState, BannerTone, banner_layout, banner_text_room,
};
pub use button::{
    BUTTON_HEIGHT, ButtonKind, ButtonPaint, ButtonPress, ButtonSize, SMALL_BUTTON_HEIGHT,
    button_label, button_paint, button_width, sized_button_width,
};
pub use calibration::{
    CalibrationFigure, CalibrationIcon, CalibrationOp, CalibrationShape, CalibrationSheet,
    CalibrationSpec, CalibrationText,
};
pub use caption::{Caption, CaptionKind, NOTE_PAD, caption_height};
pub use check_box::{
    CHECK_SIDE, CheckBox, CheckGlyph, CheckPaint, CheckState, check_glyph_frames, check_paint,
};
pub use chip::{CHIP_HEIGHT, Chip, ChipPaint, ChipTone, chip_paint};
pub use chrome_bar::{
    ChromeBar, ChromeIntent, ChromeLayout, ChromeState, Frame, NO_WORKSPACE, ZoneButton, shorten,
    zone_button, zone_pressed,
};
pub use command_line::{
    CMDLINE_PLACEHOLDER, CommandLine, CommandLineLayout, layout as command_line_layout,
};
pub use command_palette::layout::{
    GroupFrames as PaletteGroupFrames, HintFrames as PaletteHintFrames,
    HintSpec as PaletteHintSpec, ListContent as PaletteListContent, PaletteLayout, PaletteSpec,
    RowParts as PaletteRowParts, layout as palette_layout, row_parts as palette_row_parts,
};
pub use command_palette::rows::{
    CommandPaletteState, PLACEHOLDER as PALETTE_PLACEHOLDER, PaletteGroupSpec, PaletteRowSpec,
};
pub use command_palette::{CommandPalette, PaletteIntent, shadow_margin as palette_shadow_margin};
pub use components::menu::{
    ItemChange, Menu, MenuButton, MenuEntry, MenuError, MenuIntent, MenuItem, MenuKey, MenuOp,
    MenuState, check_ids as check_menu_ids, diff as menu_diff,
};
pub use components::tab_strip::layout::{
    Regime, StripLayout, TabParts, layout as tab_strip_layout, regime as tab_strip_regime,
    tab_parts,
};
pub use components::tab_strip::model::{
    ButtonKeys, DRAG_THRESHOLD, DragState, NO_KEY, PAYLOAD_ITEM, Presentation, SplitAxis,
    StripButton, StripKey, StripOp, Tab, TabChange, TabDrag, TabError, TabIntent, TabOp, TabPoint,
    TabStatus, TabStripState, ZoneSide, diff as tab_strip_diff, diff_tabs, key_intent,
    menu_entries as tab_menu_entries,
};
pub use components::tab_strip::{ButtonFacts, TabFacts, TabStrip, TabStripFacts};
pub use components::text_field::{
    FILTER_PLACEHOLDER, FieldFocus, FieldMetrics, FilterGround, TextField, TextFieldIntent,
    TextFieldKind, TextFieldOp, TextFieldState, filter_size, preferred_height as text_field_height,
};
pub use components::tree_list::model::{
    TreeFlag, TreeListError, TreeListIntent, TreeListKey, TreeListState, TreeLook, TreeNode,
    TreeOp, TreeRow, TreeRowAction, TreeRowKind, action_intent as tree_list_action_intent,
    check as check_tree_list, click_intent as tree_list_click_intent,
    collapse as tree_list_collapse, diff as tree_list_diff, expand as tree_list_expand,
    key_intent as tree_list_key_intent, set_expanded as tree_list_set_expanded,
};
pub use components::tree_list::row_layout::{
    Size as TreeSize, TreeRowInput, TreeRowPaint, TreeRowPlan, TreeSlot, TreeStyle, TreeTitled,
    row_height as tree_row_height, row_plan as tree_row_plan,
};
pub use components::tree_list::{TreeKeys, TreeList, TreeListFacts, TreeRowFacts};
pub use components::virtual_list::model::{
    KeyPress, ListError, ListIntent, ListKey, ListOp, ListState, PressLog, Row, RowDiff, RowKind,
    RowOffsets, check as check_list, diff as list_diff, diff_rows, key_intent as list_key_intent,
    reveal as list_reveal, scroll_to as list_scroll_to, visible_rows,
};
pub use components::virtual_list::{ListRowFacts, VirtualList, VirtualListFacts};
pub use context_bar::{
    BUTTON_ICON, BUTTON_ICON_GAP, CONTEXT_HEIGHT, ContextBar, ContextBarIntent, ContextBarState,
    ContextFrames, ContextItem, Segment, context_bar_layout, segments_layout,
};
pub use counters::{
    CountKind, InstanceCount, LateCallbacks, instance_counts, late_callback, late_callbacks,
    late_callbacks_total,
};
pub use crumb_bar::{
    BarButton, BarFrames, BarItem, BarSize, CrumbBar, CrumbBarIntent, CrumbBarState,
    crumb_bar_layout, crumbs_width,
};
pub use display_ticks::DisplayTicks;
pub use empty_state::{
    EmptyAction, EmptyCard, EmptyFrames, EmptyKeyed, EmptyPlate, EmptyState, empty_action_width,
    empty_block_height, empty_hint_limit, empty_layout,
};
pub use fact_sheet::{
    FACT_PAD, Fact, FactSheet, FactSheetFrames, FactSheetIntent, FactSheetState, fact_sheet_layout,
};
pub use folder_panel::FolderPanel;
pub use hint_overlay::{HintItem, HintOverlay, HintOverlayState};
pub use inspect::{
    InspectNode, Inspection, MaterialFact, NodeState, OwnedWindowFacts, ScreenFacts, Transition,
    TransitionPath, ViewFacts, WindowFacts, ck, into_parent,
};
pub use item_list::{
    ItemControl, ItemIntent, ItemKeys, ItemList, ItemListState, ItemRow, ItemSlots, RowHeight,
    UNBOUND_TEXT, control_intent, item_list_row_height, item_list_state, item_row_height,
    item_row_revision, item_row_slots,
};
pub use key_monitor::{
    KeyFocus, KeyMods, KeyMonitor, KeyResponder, KeyStroke, MonitorEvent, Verdict,
};
pub use key_sink::{KeySink, KeySinkEvent};
pub use main_menu::{MENU_ACTIONS, MainMenu, MenuAction, MenuKeys, PanelRow, ZoneMenu};
pub use marker::{GenerationMarker, MARKER_CELL, MARKER_CELLS, marker_bit};
pub use overview::{
    HeadSizes, OverviewColumn, OverviewFrames, OverviewGlyph, OverviewIntent, OverviewLines,
    OverviewPart, OverviewRow, OverviewState, OverviewTone, PartSize, ProjectOverview, RowSlots,
    overview_layout, overview_row_slots,
};
pub use own::ComponentId;
pub use panel_stub::{
    EXPAND_TITLE, EmptyNote, ExpandStub, NeutralCard, PanelCard, PanelView, StubCard, StubFrames,
    StubIntent, stub_layout,
};
pub use picker_body::{
    PickerBodyLayout, PickerBodySpec, picker_body_layout, picker_empty_layout, picker_list_limit,
};
pub use picker_view::{PickerBody, PickerBodyIntent, PickerBodyState, PickerButton};
pub use piece::{Piece, ViewWatch};
pub use plate::{Plate, plate_spec};
pub use popover::{
    Anchor as PopoverAnchor, POPOVER_WIDTH, PopoverFocus, PopoverIntent, PopoverKey, PopoverLayout,
    PopoverSpec, key_intent as popover_key_intent, layout as popover_layout,
    list_key_intent as popover_list_key_intent,
};
pub use popover_rows::{
    PopoverLead, PopoverRow, PopoverRows, PopoverRowsIntent, PopoverRowsLayout, PopoverRowsState,
    popover_rows_layout, reveal as popover_reveal,
};
pub use popover_view::{Popover, PopoverContent, PopoverHint, PopoverMeterGroup};
pub use press::Pressable;
pub use radio::{RADIO_SIDE, Radio, radio_line};
pub use rule::Rule;
pub use runloop::{
    DrawMark, ITERATION_BUDGET_MS, IterationStats, LoopMonitor, LoopStats, MonitorError, now,
};
pub use sheet::{
    SHEET_WIDTH, SheetAction, SheetFocus, SheetIntent, SheetKey, SheetLayout, SheetSpec,
    focus_cycle as sheet_focus_cycle, key_intent as sheet_key_intent, layout as sheet_layout,
};
pub use sheet_folders::{
    FOLDERS_LEAD, FolderControl, SheetFolderField, SheetFolderRow, SheetFolderRowFrames,
    SheetFolderRowSpec, SheetFolders, SheetFoldersLayout, SheetFoldersSpec, SheetShow, SheetTab,
    folder_row_text, folders_intent, folders_keys, sheet_folders_layout,
};
pub use sheet_form::{
    SheetForm, SheetFormButton, SheetFormChoices, SheetFormIntent, SheetFormLayout, SheetFormOrder,
    SheetFormSpec, sheet_form_layout,
};
pub use sheet_record::{
    RECORD_ROW, SheetRecord, SheetRecordLayout, SheetRecordSpec, sheet_record_keys,
    sheet_record_layout,
};
pub use sheet_rows::{
    OptionControl, RowControl, SheetBodyContent, SheetLines, SheetOption, SheetPart, SheetRow,
    option_text_room, rows_intent, sheet_option_slots, sheet_rows_keys, sheet_rows_layout,
    sheet_rows_lead,
};
pub use sheet_view::{Sheet, SheetButton, SheetContent};
pub use split_view::{
    GripColors, Insets, Pane, SplitDirection, SplitDrag, SplitSlot, SplitSpec, SplitView, drag_end,
    grip_line,
};
pub use status_line::{
    StatusLine, StatusSlot, StatusToast, ToastFrames, ToastTone, ToastWidths, chip_badges,
    key_badges, key_line, prefix_cks, prefix_ids, toast_frames, toast_tone_color,
};
pub use style::{
    FontFacts, IconFacts, Padding, Rgba, ShadowFacts, Side, Style, css_weight, seen_fill,
};
pub use surface::{
    DROP_LINE_WIDTH, DropPaint, FocusLayer, LINE_WIDTH, Surface, SurfaceFill, SurfacePaint,
    SurfaceRadius, SurfaceSpec,
};
pub use switcher_body::{
    SwitcherBodyLayout, SwitcherBodySpec, SwitcherColumn, SwitcherColumnLayout, SwitcherIntent,
    SwitcherNowLayout, SwitcherNowSpec, switcher_body_layout, switcher_key_intent,
};
pub use switcher_view::{
    SwitcherBody, SwitcherBodyIntent, SwitcherBodyState, SwitcherColumnState, SwitcherNowState,
};
pub use table_model::{
    CellPart, ColumnSpan, TABLE_ACTION, TABLE_ACTION_ICON, TABLE_CELL_PAD, TABLE_HEAD_HEIGHT,
    TABLE_LINE, TABLE_ROW_HEIGHT, TableAction, TableCell, TableColumn, TableHead, TableKeys,
    TableRow, cell_parts, head_parts, table_action_frames, table_columns_layout, table_middle,
    table_row_text,
};
pub use table_view::{DataTable, TableIntent, TableState, table_list_state, table_row_revision};
pub use theme_cell::{CellObserver, SystemInputs, ThemeSelection};
pub use toggle::{
    TOGGLE_KNOB, TOGGLE_SIZE, Toggle, TogglePaint, toggle_animates, toggle_knob_frame, toggle_paint,
};
pub use which_key::{WhichKey, WhichKeyItem, WhichKeyState};
pub use window::{DEFAULT_TITLE, MainWindow, Startup, WINDOW_HEIGHT, WINDOW_WIDTH};
