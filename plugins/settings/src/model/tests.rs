use std::collections::HashSet;

use serde_json::json;
use shellio_layout::LayoutMetrics;
use shellio_layout::contract::{Fixture, Outcome, fixtures};
use shellio_plugin_api::{DynModel, Entry, ProjectNode, Registry, Step, WorkbenchNode, contract};

use super::*;

/// Метрики раскладки для фикстур: плагин от ядра не зависит.
const LAYOUT: LayoutMetrics = LayoutMetrics {
    titlebar: 40,
    tabbar: 34,
    gap: 6,
    line: 1,
    status_bar: 26,
    drop_edge: 24,
    side_pad: 8,
};

/// Модель со скрытым «Оформлением»: признак раздела до его видимой задачи.
const HIDDEN: Model = Model { appearance: false };

fn shipped() -> DynModel {
    DynModel::new(Model::SHIPPED)
}

fn hidden() -> DynModel {
    DynModel::new(HIDDEN)
}

fn full() -> DynModel {
    DynModel::new(Model::FULL)
}

fn text(state: State) -> String {
    serde_json::to_string(&state).unwrap()
}

fn changed(step: Step) -> State {
    match step {
        Step::Changed(text) => serde_json::from_str(&text).unwrap(),
        Step::Unchanged => panic!("состояние не изменилось"),
    }
}

fn facts() -> Facts {
    Facts {
        settings: SettingsProjection {
            version: 3,
            theme: ThemeView::Light,
            cross_attention: false,
        },
        zones: ZonesProjection {
            left: true,
            right: false,
            bottom: true,
        },
        workbench: Some("shellio / main".to_owned()),
    }
}

fn ids(rows: &[Row]) -> Vec<RowId> {
    rows.iter().map(|row| row.id).collect()
}

#[test]
fn manifest_is_one_per_app_in_the_center_with_host_lists_and_filter() {
    assert_eq!(
        (MANIFEST.id, MANIFEST.title, MANIFEST.icon),
        ("settings", "Настройки", "gear")
    );
    assert_eq!(MANIFEST.cardinality, Cardinality::PerApp);
    assert_eq!(MANIFEST.default_zone, Zone::Center);
    assert_eq!(MANIFEST.placements, ZoneSet::ALL);
    assert_eq!(
        (MANIFEST.min_size.width, MANIFEST.min_size.height),
        (300.0, 200.0)
    );
    assert_eq!(
        (MANIFEST.list_keys, MANIFEST.filter, MANIFEST.input),
        (true, true, false)
    );
    assert_eq!(MANIFEST.state_version, 1);
    const { assert!(MANIFEST.builtin) };
    let names: Vec<&str> = MANIFEST.commands.iter().map(|spec| spec.name).collect();
    assert_eq!(names, [SECTION, BACK, CURSOR]);
    // Названий нет: в палитру и which-key действия не входят, клавиши — движения списка хоста.
    assert!(MANIFEST.commands.iter().all(|spec| spec.title.is_empty()));
    assert!(MANIFEST.keymap.is_empty());
}

#[test]
fn manifest_registers_and_every_example_parses() {
    Registry::build(vec![Entry::new(Model::SHIPPED, VARIANTS)]).unwrap();
    shipped().check_examples().unwrap();
    full().check_examples().unwrap();
}

#[test]
fn new_panel_starts_in_the_section_list_on_general() {
    let model = shipped();
    let initial = model.init(None).unwrap();
    assert_eq!(
        initial,
        r#"{"section":"general","area":"list","row":"workbench"}"#
    );
    model.check(&initial).unwrap();
    assert_eq!(model.init(Some(json!({}))).unwrap(), initial);
    let opened = full().init(Some(json!({"section": "appearance"}))).unwrap();
    assert_eq!(opened, text(State::content(SectionId::Appearance)));
    for args in [
        json!({"section": "keys"}),
        json!({"section": 1}),
        json!({"id": "general"}),
    ] {
        let refusal = model.init(Some(args.clone())).unwrap_err();
        assert_eq!(refusal.reason, Refusal::ARGS_INVALID, "{args}");
    }
}

#[test]
fn appearance_is_hidden_until_the_model_shows_it() {
    assert_eq!(HIDDEN.all_sections(), [SectionId::General]);
    assert_eq!(Model::SHIPPED.all_sections(), SectionId::ALL);
    assert_eq!(Model::FULL.all_sections(), SectionId::ALL);
    let refusal = hidden()
        .init(Some(json!({"section": "appearance"})))
        .unwrap_err();
    assert_eq!(
        (refusal.field.as_str(), refusal.reason.as_str()),
        ("section", SECTION_UNKNOWN)
    );
    let current = text(State::list(SectionId::General));
    for (name, args) in [
        (SECTION, json!({"id": "appearance"})),
        (
            CURSOR,
            json!({"section": "appearance", "area": "content", "row": "dark"}),
        ),
    ] {
        let refusal = hidden().command(&current, name, Some(args)).unwrap_err();
        assert_eq!(refusal.reason, SECTION_UNKNOWN, "{name}");
    }
    let refusal = hidden()
        .reopen(&current, Some(json!({"section": "appearance"})))
        .unwrap_err();
    assert_eq!(refusal.reason, SECTION_UNKNOWN);
}

#[test]
fn reopen_with_a_section_opens_it_and_without_changes_nothing() {
    let model = full();
    let current = text(State::list(SectionId::General));
    assert_eq!(model.reopen(&current, None).unwrap(), Step::Unchanged);
    assert_eq!(
        model.reopen(&current, Some(json!({}))).unwrap(),
        Step::Unchanged
    );
    let next = changed(
        model
            .reopen(&current, Some(json!({"section": "appearance"})))
            .unwrap(),
    );
    assert_eq!(next, State::content(SectionId::Appearance));
    // Тот же раздел в содержимом: строка под курсором остаётся.
    let deep = State {
        section: SectionId::Appearance,
        area: Area::Content,
        row: RowId::Dark,
    };
    assert_eq!(
        model
            .reopen(&text(deep), Some(json!({"section": "appearance"})))
            .unwrap(),
        Step::Unchanged
    );
    let listed = State {
        area: Area::List,
        ..deep
    };
    assert_eq!(
        changed(
            model
                .reopen(&text(listed), Some(json!({"section": "appearance"})))
                .unwrap()
        ),
        deep
    );
}

#[test]
fn section_back_and_cursor_commands_move_the_cursor() {
    let model = full();
    let start = text(State::list(SectionId::General));
    let opened = changed(
        model
            .command(&start, SECTION, Some(json!({"id": "appearance"})))
            .unwrap(),
    );
    assert_eq!(opened, State::content(SectionId::Appearance));
    let back = changed(model.command(&text(opened), BACK, None).unwrap());
    assert_eq!(
        back,
        State::list(SectionId::Appearance).with_row(RowId::System)
    );
    assert_eq!(
        model.command(&text(back), BACK, None).unwrap(),
        Step::Unchanged
    );
    let cursor = changed(
        model
            .command(
                &start,
                CURSOR,
                Some(json!({"section": "general", "area": "content", "row": "cross"})),
            )
            .unwrap(),
    );
    assert_eq!(
        cursor,
        State {
            section: SectionId::General,
            area: Area::Content,
            row: RowId::Cross,
        }
    );
    assert_eq!(
        model
            .command(&text(cursor), CURSOR, Some(cursor.cursor_args()))
            .unwrap(),
        Step::Unchanged
    );
    let refusal = model
        .command(
            &start,
            CURSOR,
            Some(json!({"section": "general", "area": "list", "row": "dark"})),
        )
        .unwrap_err();
    assert_eq!(
        (refusal.field.as_str(), refusal.reason.as_str()),
        ("row", ROW_FOREIGN)
    );
}

impl State {
    fn with_row(self, row: RowId) -> Self {
        Self { row, ..self }
    }
}

#[test]
fn unknown_actions_and_loose_args_are_refused() {
    let current = text(State::list(SectionId::General));
    let model = full();
    let refusal = model.command(&current, "settings.open", None).unwrap_err();
    assert_eq!(refusal.reason, Refusal::COMMAND_UNKNOWN);
    for (name, args) in [
        (SECTION, None),
        (SECTION, Some(json!({"id": "keys"}))),
        (BACK, Some(json!({"id": "general"}))),
        (
            CURSOR,
            Some(json!({"section": "general", "area": "side", "row": "cross"})),
        ),
        (CURSOR, Some(json!({"section": "general", "row": "cross"}))),
    ] {
        let refusal = model.command(&current, name, args.clone()).unwrap_err();
        assert_eq!(refusal.reason, Refusal::ARGS_INVALID, "{name} {args:?}");
    }
}

#[test]
fn stored_data_must_keep_the_row_in_its_section() {
    let model = full();
    for section in SectionId::ALL {
        for &row in section.rows() {
            for area in [Area::List, Area::Content] {
                model.check(&text(State { section, area, row })).unwrap();
            }
        }
    }
    let broken = [
        json!({"section": "general", "area": "list", "row": "dark"}).to_string(),
        json!({"section": "general", "area": "list"}).to_string(),
        json!({"section": "general", "area": "list", "row": "cross", "filter": ""}).to_string(),
        json!({"section": "keys", "area": "list", "row": "cross"}).to_string(),
        "null".to_owned(),
    ];
    for data in broken {
        let refusal = model.check(&data).unwrap_err();
        assert_eq!(refusal.reason, Refusal::STATE_CORRUPT, "{data}");
    }
    assert!(model.migrate(0, "null").is_err());
}

#[test]
fn every_row_belongs_to_its_section_and_ids_are_distinct() {
    let mut seen = HashSet::new();
    for section in SectionId::ALL {
        assert_eq!(section.first(), section.rows()[0]);
        for &row in section.rows() {
            assert_eq!(row.section(), section, "{row:?}");
            assert!(seen.insert(row.id()), "{row:?}");
            // Id строки совпадает с её именем в данных панели.
            assert_eq!(serde_json::to_value(row).unwrap(), json!(row.id()));
        }
        assert_eq!(serde_json::to_value(section).unwrap(), json!(section.id()));
    }
    let titles: Vec<(&str, &str)> = SectionId::ALL
        .iter()
        .map(|section| (section.title(), section.icon()))
        .collect();
    assert_eq!(titles, [("Общие", "sliders"), ("Оформление", "sun")]);
}

/// Название, подпись, значок и контрол строки.
type Shown<'a> = (&'a str, Option<&'a str>, Option<&'a str>, Option<Control>);

#[test]
fn general_rows_follow_the_prototype_and_the_projections() {
    let rows = rows(SectionId::General, &facts());
    assert_eq!(
        ids(&rows),
        [
            RowId::Workbench,
            RowId::ZoneLeft,
            RowId::ZoneRight,
            RowId::ZoneBottom,
            RowId::Cross
        ]
    );
    let shown: Vec<Shown> = rows
        .iter()
        .map(|row| (row.title, row.sub.as_deref(), row.icon, row.control))
        .collect();
    assert_eq!(
        shown,
        [
            (
                "Рабочая область",
                Some("shellio / main"),
                Some("grid"),
                None
            ),
            (
                "Левая зона",
                Some("Показана"),
                None,
                Some(Control::Toggle(true))
            ),
            (
                "Правая зона",
                Some("Скрыта"),
                None,
                Some(Control::Toggle(false))
            ),
            (
                "Нижняя зона",
                Some("Показана"),
                None,
                Some(Control::Toggle(true))
            ),
            (
                "Показывать внимание других воркспейсов",
                Some(CROSS_SUB),
                None,
                Some(Control::Toggle(false)),
            ),
        ]
    );
    let asks: Vec<(Intent, Value)> = rows
        .into_iter()
        .map(|row| (row.ask.intent, row.ask.args))
        .collect();
    assert_eq!(
        asks,
        [
            (Intent::WorkbenchSwitcher, json!({})),
            (Intent::LayoutToggleNavigator, json!({})),
            (Intent::LayoutToggleRight, json!({})),
            (Intent::LayoutToggleBottom, json!({})),
            (
                Intent::SettingsSet,
                json!({"key": "workspaces.cross_attention", "value": true}),
            ),
        ]
    );
}

#[test]
fn cross_attention_row_asks_for_the_opposite_value() {
    let mut on = facts();
    on.settings.cross_attention = true;
    let rows = rows(SectionId::General, &on);
    let cross = rows.iter().find(|row| row.id == RowId::Cross).unwrap();
    assert_eq!(cross.control, Some(Control::Toggle(true)));
    assert_eq!(
        cross.ask.args,
        json!({"key": "workspaces.cross_attention", "value": false})
    );
}

#[test]
fn general_has_no_workbench_row_without_a_workbench() {
    let mut away = facts();
    away.workbench = None;
    assert_eq!(
        ids(&rows(SectionId::General, &away)),
        [
            RowId::ZoneLeft,
            RowId::ZoneRight,
            RowId::ZoneBottom,
            RowId::Cross
        ]
    );
}

#[test]
fn appearance_rows_mark_the_chosen_theme() {
    for (theme, marked) in [
        (ThemeView::System, RowId::System),
        (ThemeView::Light, RowId::Light),
        (ThemeView::Dark, RowId::Dark),
    ] {
        let mut now = facts();
        now.settings.theme = theme;
        let rows = rows(SectionId::Appearance, &now);
        let shown: Vec<(&str, Option<&str>, bool)> = rows
            .iter()
            .map(|row| {
                (
                    row.title,
                    row.icon,
                    row.control == Some(Control::Radio(true)),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                (
                    "Системная тема",
                    Some("appearanceSystem"),
                    marked == RowId::System
                ),
                ("Светлая тема", Some("sun"), marked == RowId::Light),
                ("Тёмная тема", Some("moon"), marked == RowId::Dark),
            ]
        );
        for row in &rows {
            assert_eq!(row.sub, None);
            assert_eq!(row.ask.intent, Intent::SettingsSet);
        }
        let values: Vec<Value> = rows.into_iter().map(|row| row.ask.args).collect();
        assert_eq!(
            values,
            ["system", "light", "dark"]
                .map(|value| json!({"key": "appearance.theme", "value": value}))
        );
    }
}

#[test]
fn workbench_label_names_the_project_and_workbench_of_the_route() {
    let project = ProjectNode {
        id: "p".to_owned(),
        title: "shellio".to_owned(),
        list_position: Some(0),
        last_opened_at: None,
        roots: Vec::new(),
        workbenches: vec![
            WorkbenchNode {
                id: "w1".to_owned(),
                title: "main".to_owned(),
            },
            WorkbenchNode {
                id: "w2".to_owned(),
                title: "review".to_owned(),
            },
        ],
    };
    let mut projections = Projections {
        projects: vec![project],
        route: Some(RouteView::Workbench {
            project: "p".to_owned(),
            workbench: "w2".to_owned(),
        }),
        ..Projections::default()
    };
    assert_eq!(
        workbench_label(&projections).as_deref(),
        Some("shellio / review")
    );
    for route in [None, Some(RouteView::Home)] {
        projections.route = route;
        assert_eq!(workbench_label(&projections), None);
    }
    projections.route = Some(RouteView::Workbench {
        project: "p".to_owned(),
        workbench: "gone".to_owned(),
    });
    assert_eq!(workbench_label(&projections), None);
}

#[test]
fn filter_matches_substrings_and_letters_in_order_ignoring_case() {
    assert!(matches("Левая зона", ""));
    assert!(matches("Левая зона", "ЗОН"));
    assert!(matches("Левая зона", "лз"));
    assert!(matches("Оформление", "офрм"));
    assert!(!matches("Левая зона", "зл"));
    assert!(!matches("Общие", "оформ"));
}

#[test]
fn filter_narrows_sections_only_in_the_list_and_rows_always() {
    let model = Model::FULL;
    let facts = facts();
    let list = State::list(SectionId::General);
    assert_eq!(model.sections(&list, "оф"), [SectionId::Appearance]);
    assert_eq!(model.sections(&list, ""), SectionId::ALL);
    let content = State::content(SectionId::General);
    assert_eq!(model.sections(&content, "оф"), SectionId::ALL);
    assert_eq!(
        ids(&model.rows(&content, &facts, "зона")),
        [
            RowId::ZoneLeft,
            RowId::ZoneRight,
            RowId::ZoneBottom,
            RowId::Cross
        ],
        "буквы запроса по порядку есть и в строке внимания"
    );
    // Подпись тоже участвует в выдаче.
    assert_eq!(
        ids(&model.rows(&content, &facts, "скрыта")),
        [RowId::ZoneRight]
    );
    assert_eq!(
        ids(&model.rows(&content, &facts, "shellio /")),
        [RowId::Workbench]
    );
}

#[test]
fn empty_result_names_its_area() {
    let model = Model::FULL;
    let facts = facts();
    let list = State::list(SectionId::General);
    assert_eq!(model.empty(&list, &facts, "", Area::List), None);
    assert_eq!(
        model.empty(&list, &facts, "яяя", Area::List),
        Some(NO_SECTION)
    );
    let content = State::content(SectionId::General);
    assert_eq!(
        model.empty(&content, &facts, "яяя", Area::Content),
        Some(NO_ROWS)
    );
    assert_eq!(model.empty(&content, &facts, "яяя", Area::List), None);
    assert_eq!(model.empty(&content, &facts, "", Area::Content), None);
    assert_eq!(
        (NO_SECTION, NO_ROWS, CLEAR_FILTER),
        ("Раздел не найден", "Ничего не найдено", "Сбросить фильтр")
    );
}

#[test]
fn list_moves_walk_the_sections_and_reset_the_row() {
    let model = Model::FULL;
    let facts = facts();
    let at_general = State::list(SectionId::General).with_row(RowId::Cross);
    let down = model.step(&at_general, &facts, "", Move::Down);
    assert_eq!(down, State::list(SectionId::Appearance));
    assert_eq!(
        model.step(&down, &facts, "", Move::Down),
        down,
        "последний раздел"
    );
    assert_eq!(
        model.step(&down, &facts, "", Move::Up),
        State::list(SectionId::General)
    );
    assert_eq!(
        model.step(&down, &facts, "", Move::Top),
        State::list(SectionId::General)
    );
    assert_eq!(model.step(&at_general, &facts, "", Move::Bottom), down);
    assert_eq!(
        model.step(&at_general, &facts, "", Move::PageDown(10)),
        down
    );
    assert_eq!(
        model.step(&down, &facts, "", Move::PageUp(0)),
        State::list(SectionId::General)
    );
    // Раздел курсора не прошёл фильтр: вниз ставит курсор на первый показанный.
    assert_eq!(model.step(&at_general, &facts, "оф", Move::Down), down);
    // Без «Оформления» один раздел: движения курсор не меняют.
    assert_eq!(HIDDEN.step(&at_general, &facts, "", Move::Down), at_general);
    assert_eq!(
        model.step(&at_general, &facts, "яяя", Move::Down),
        at_general
    );
}

#[test]
fn content_moves_walk_the_visible_rows() {
    let model = Model::FULL;
    let facts = facts();
    let start = State::content(SectionId::General);
    let mut state = start;
    let mut walked = vec![state.row];
    for _ in 0..6 {
        state = model.step(&state, &facts, "", Move::Down);
        walked.push(state.row);
    }
    assert_eq!(
        walked,
        [
            RowId::Workbench,
            RowId::ZoneLeft,
            RowId::ZoneRight,
            RowId::ZoneBottom,
            RowId::Cross,
            RowId::Cross,
            RowId::Cross,
        ]
    );
    assert_eq!(
        model.step(&state, &facts, "", Move::Top).row,
        RowId::Workbench
    );
    assert_eq!(
        model.step(&start, &facts, "", Move::Bottom).row,
        RowId::Cross
    );
    assert_eq!(
        model.step(&state, &facts, "", Move::PageUp(2)).row,
        RowId::ZoneRight
    );
    // С фильтром курсор ходит только по выдаче.
    let left = start.with_row(RowId::ZoneLeft);
    assert_eq!(
        model.step(&left, &facts, "зона", Move::Down).row,
        RowId::ZoneRight
    );
    assert_eq!(
        model.step(&left, &facts, "зона", Move::Up).row,
        RowId::ZoneLeft
    );
}

#[test]
fn refilter_moves_the_cursor_onto_the_result() {
    let model = Model::FULL;
    let facts = facts();
    let list = State::list(SectionId::General);
    assert_eq!(model.refilter(&list, &facts, "общ"), list);
    assert_eq!(
        model.refilter(&list, &facts, "оф"),
        State::list(SectionId::Appearance)
    );
    assert_eq!(
        model.refilter(&list, &facts, "яяя"),
        list,
        "пустая выдача курсор не трогает"
    );
    let cross = State::content(SectionId::General).with_row(RowId::Cross);
    assert_eq!(model.refilter(&cross, &facts, "внимание"), cross);
    assert_eq!(
        model.refilter(&cross, &facts, "левая зона").row,
        RowId::ZoneLeft
    );
    assert_eq!(model.refilter(&cross, &facts, "яяя"), cross);
    assert_eq!(model.cursor(&cross, &facts, "левая зона"), None);
    assert_eq!(model.cursor(&cross, &facts, ""), Some(4));
}

#[test]
fn activation_opens_the_section_or_asks_for_the_row() {
    let model = Model::FULL;
    let facts = facts();
    let list = State::list(SectionId::Appearance);
    assert_eq!(
        model.activate(&list, &facts, ""),
        Activation::Cursor(State::content(SectionId::Appearance))
    );
    // Раздел курсора скрыт фильтром: открывается первый показанный.
    assert_eq!(
        model.activate(&list, &facts, "общ"),
        Activation::Cursor(State::content(SectionId::General))
    );
    assert_eq!(model.activate(&list, &facts, "яяя"), Activation::Nothing);
    let right = State::content(SectionId::General).with_row(RowId::ZoneRight);
    assert_eq!(
        model.activate(&right, &facts, ""),
        Activation::Ask(Ask {
            intent: Intent::LayoutToggleRight,
            args: json!({}),
        })
    );
    let dark = State::content(SectionId::Appearance).with_row(RowId::Dark);
    assert_eq!(
        model.activate(&dark, &facts, ""),
        Activation::Ask(Ask {
            intent: Intent::SettingsSet,
            args: json!({"key": "appearance.theme", "value": "dark"}),
        })
    );
    assert_eq!(model.activate(&dark, &facts, "яяя"), Activation::Nothing);
}

#[test]
fn cursor_args_are_the_cursor_command() {
    let state = State {
        section: SectionId::General,
        area: Area::Content,
        row: RowId::ZoneBottom,
    };
    assert_eq!(
        state.cursor_args(),
        json!({"section": "general", "area": "content", "row": "zone-bottom"})
    );
    let from = text(State::list(SectionId::General));
    assert_eq!(
        changed(
            full()
                .command(&from, CURSOR, Some(state.cursor_args()))
                .unwrap()
        ),
        state
    );
}

#[test]
fn layout_puts_columns_from_620_points_in_the_center_and_the_bottom() {
    let of = |zone, width, height| layout(&Geometry::of(zone, width, height));
    for zone in [Zone::Center, Zone::Bottom] {
        assert_eq!(of(zone, 619.0, 400.0).columns, None, "{zone:?}");
        assert_eq!(
            of(zone, 620.0, 400.0).columns,
            Some(SECTIONS_COLUMN),
            "{zone:?}"
        );
        assert_eq!(of(zone, 1099.0, 400.0).columns, Some(180.0), "{zone:?}");
        assert_eq!(
            of(zone, 1100.0, 400.0).columns,
            Some(SECTIONS_COLUMN_WIDE),
            "{zone:?}"
        );
        assert_eq!(of(zone, 1200.0, 400.0).columns, Some(210.0), "{zone:?}");
        // `ShortBar` шириной от 620: колонка 180 и строки обычной высоты.
        assert_eq!(
            of(zone, 1200.0, 200.0),
            Layout {
                columns: Some(180.0),
                tall: false,
            }
        );
        // `min_size` — класс `ShortBar` уже 620 точек: вглубь.
        assert_eq!(of(zone, 300.0, 200.0).columns, None);
        assert_eq!(of(zone, 470.0, 400.0).columns, None, "Narrow");
    }
    for zone in [Zone::Left, Zone::Right] {
        for (width, height) in [
            (300.0, 400.0),
            (700.0, 400.0),
            (1200.0, 600.0),
            (700.0, 200.0),
        ] {
            assert_eq!(of(zone, width, height).columns, None, "{zone:?} {width}");
        }
    }
    for zone in Zone::ALL {
        assert!(of(zone, 700.0, 400.0).tall, "{zone:?}");
        assert!(!of(zone, 700.0, 239.0).tall, "{zone:?}");
    }
}

#[test]
fn regions_show_one_area_deep_and_both_in_columns() {
    let model = full();
    let frames = |zone, width, height, state: State| -> Vec<(&'static str, Rect)> {
        model
            .adapt(&Geometry::of(zone, width, height), &text(state))
            .unwrap()
            .regions
            .into_iter()
            .map(|region| (region.name, region.frame))
            .collect()
    };
    let rect = |x, width| Rect {
        x,
        y: 0.0,
        width,
        height: 400.0,
    };
    let list = State::list(SectionId::General);
    let content = State::content(SectionId::General);
    assert_eq!(
        frames(Zone::Right, 320.0, 400.0, list),
        [(SECTIONS_REGION, rect(0.0, 320.0))]
    );
    assert_eq!(
        frames(Zone::Right, 320.0, 400.0, content),
        [(CONTENT_REGION, rect(0.0, 320.0))]
    );
    assert_eq!(
        frames(Zone::Center, 600.0, 400.0, content),
        [(CONTENT_REGION, rect(0.0, 600.0))]
    );
    for state in [list, content] {
        assert_eq!(
            frames(Zone::Center, 800.0, 400.0, state),
            [
                (SECTIONS_REGION, rect(0.0, 180.0)),
                (CONTENT_REGION, rect(181.0, 619.0))
            ]
        );
        assert_eq!(
            frames(Zone::Bottom, 1200.0, 400.0, state),
            [
                (SECTIONS_REGION, rect(0.0, 210.0)),
                (CONTENT_REGION, rect(211.0, 989.0))
            ]
        );
    }
}

/// Тело каждого класса размера не ниже `min_size`.
const SIZES: [(SizeClass, f64, f64); 4] = [
    (SizeClass::Narrow, 300.0, 400.0),
    (SizeClass::Regular, 700.0, 400.0),
    (SizeClass::Wide, 1200.0, 400.0),
    (SizeClass::ShortBar, 700.0, 200.0),
];

/// Таблица плана: варианты зоны в порядке [`SIZES`].
const TABLE: [(Zone, [&str; 4]); 4] = [
    (Zone::Left, [DRILL, DRILL, DRILL, DRILL]),
    (Zone::Right, [DRILL, DRILL, DRILL, DRILL]),
    (Zone::Center, [DRILL, COLUMNS, COLUMNS, BAR]),
    (Zone::Bottom, [DRILL, COLUMNS, COLUMNS, BAR]),
];

#[test]
fn every_zone_and_size_class_gets_the_variant_of_the_table() {
    let model = full();
    for state in [
        State::list(SectionId::General),
        State::content(SectionId::Appearance),
    ] {
        for (zone, variants) in TABLE {
            for ((size, width, height), expected) in SIZES.into_iter().zip(variants) {
                let geometry = Geometry::of(zone, width, height);
                assert_eq!(geometry.size, size, "{zone:?}");
                let presentation = model.adapt(&geometry, &text(state)).unwrap();
                assert_eq!(presentation.variant, expected, "{zone:?} {size:?}");
                assert_eq!(VARIANTS.get(zone, size), expected, "{zone:?} {size:?}");
                assert_eq!(
                    contract::judge(&presentation, &geometry, &MANIFEST, expected),
                    Ok(()),
                    "{zone:?} {size:?}"
                );
                let reach: Vec<(&str, Via)> = presentation
                    .reach
                    .iter()
                    .map(|reach| (reach.action, reach.via))
                    .collect();
                assert_eq!(
                    reach,
                    [
                        (SECTION, Via::Direct),
                        (BACK, Via::Direct),
                        (CURSOR, Via::Direct)
                    ]
                );
            }
        }
    }
}

#[test]
fn layout_fixtures_and_all_sixteen_pairs_pass_the_contract() {
    let mut all = fixtures(&LAYOUT);
    let from_layout = all.len();
    for zone in Zone::ALL {
        for (_, width, height) in SIZES {
            all.push(Fixture {
                name: "pair",
                geometry: Geometry::of(zone, width, height),
            });
        }
    }
    for model in [hidden(), shipped()] {
        for state in [
            State::list(SectionId::General),
            State::content(SectionId::General).with_row(RowId::Cross),
        ] {
            let report = contract::check(&model, &text(state), &all, &VARIANTS);
            assert!(report.passed(), "{state:?}\n{report}");
            for entry in &report.entries {
                let fits = MANIFEST
                    .min_size
                    .admits(entry.geometry.width, entry.geometry.height);
                let expected = if fits {
                    Outcome::Adapted
                } else {
                    Outcome::Stub
                };
                assert_eq!(entry.outcome, expected, "{}", entry.fixture);
            }
            let adapted: HashSet<(Zone, SizeClass)> = report
                .entries
                .iter()
                .filter(|entry| entry.outcome == Outcome::Adapted)
                .map(|entry| (entry.geometry.zone, entry.geometry.size))
                .collect();
            assert_eq!(adapted.len(), 16, "{adapted:?}");
            for zone in Zone::ALL {
                let reached = report.entries[..from_layout]
                    .iter()
                    .any(|entry| entry.geometry.zone == zone && entry.outcome == Outcome::Adapted);
                assert!(reached, "{zone:?}");
            }
        }
    }
}

#[test]
fn body_at_min_size_is_adapted_and_a_point_less_is_the_stub() {
    let MinSize { width, height } = MANIFEST.min_size;
    let model = shipped();
    let data = model.init(None).unwrap();
    for zone in Zone::ALL {
        let cases = [
            Fixture {
                name: "min-size",
                geometry: Geometry::of(zone, width, height),
            },
            Fixture {
                name: "narrower",
                geometry: Geometry::of(zone, width - 1.0, height),
            },
            Fixture {
                name: "shorter",
                geometry: Geometry::of(zone, width, height - 1.0),
            },
        ];
        let report = contract::check(&model, &data, &cases, &VARIANTS);
        let outcomes: Vec<&Outcome> = report.entries.iter().map(|entry| &entry.outcome).collect();
        assert_eq!(
            outcomes,
            [&Outcome::Adapted, &Outcome::Stub, &Outcome::Stub],
            "{zone:?}\n{report}"
        );
        // Ровно `min_size` — `ShortBar` уже 620 точек: вглубь, строки обычной высоты.
        let geometry = cases[0].geometry;
        assert_eq!(
            layout(&geometry),
            Layout {
                columns: None,
                tall: false,
            }
        );
    }
}
