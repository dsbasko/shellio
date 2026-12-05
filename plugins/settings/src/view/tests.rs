use serde_json::json;
use shellio_appkit::{ButtonKind, ItemControl, OverviewLines};
use shellio_layout::Zone;
use shellio_plugin_api::{
    EditorRowView, Intent, KeySourceView, KeymapProjection, PanelModel, SETTING_CROSS_ATTENTION,
    SETTING_THEME, SettingsProjection, SlotKeyView, SlotKeysView, SlotView, ThemeView,
    ZonesProjection,
};
use shellio_plugin_view::check_intents;

use super::*;
use crate::model::{
    COLUMNS_FROM, CONTENT_REGION, RECORD, RowId, RowKey, SECTIONS_COLUMN, SECTIONS_COLUMN_WIDE,
    SECTIONS_REGION, Target, UNBIND,
};

const LINES: OverviewLines = OverviewLines {
    body: 18.0,
    caption: 14.0,
    row: 26.0,
};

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
        keymap: KeymapProjection::default(),
    }
}

fn screen(model: Model, state: State) -> Screen {
    Screen::new(model, state, facts())
}

fn cursor(name: &str, args: Value) -> Out {
    Out::Cursor(PanelRequest::Command {
        name: name.to_owned(),
        args,
    })
}

fn intent(intent: Intent, args: Value) -> Out {
    Out::Ask(PanelRequest::Intent { intent, args })
}

fn content(section: SectionId, row: RowId) -> State {
    State {
        row: Some(RowKey::Fixed(row)),
        ..State::content(section)
    }
}

fn row(id: RowId) -> Option<RowKey> {
    Some(RowKey::Fixed(id))
}

fn list(step: ListMove) -> ViewIntent {
    ViewIntent::List(step)
}

fn filter(text: &str) -> ViewIntent {
    ViewIntent::Filter {
        text: text.to_owned(),
    }
}

fn geometry(zone: Zone, width: f64, height: f64) -> Geometry {
    Geometry::of(zone, width, height)
}

fn face_at(screen: &Screen, geometry: &Geometry) -> Face {
    screen.face(model::layout(geometry), geometry.size == SizeClass::Narrow)
}

fn frames_at(screen: &Screen, geometry: &Geometry) -> (Face, Frames) {
    let face = face_at(screen, geometry);
    let heights = Heights::of(LINES, &face);
    let placed = frames(&face, heights, geometry.width, geometry.height);
    (face, placed)
}

/// Кадр, который занимает колонка: строка контекста и место под ней.
fn column(bar: Option<Frame>, under: [Option<Frame>; 2]) -> Option<Frame> {
    let bar = bar?;
    let bottom = under
        .iter()
        .flatten()
        .map(|frame| frame.y + frame.height)
        .fold(bar.y + bar.height, f64::max);
    Some(Frame::new(bar.x, bar.y, bar.width, bottom - bar.y))
}

#[test]
fn side_zone_goes_deep_from_the_list_to_the_content() {
    let at = geometry(Zone::Left, 300.0, 600.0);
    let list = screen(Model::SHIPPED, State::list(SectionId::General));
    let (face, placed) = frames_at(&list, &at);
    assert!(face.layout.columns.is_none());
    assert_eq!(
        placed.sections_bar,
        Some(Frame::new(0.0, 0.0, 300.0, CONTEXT_HEIGHT))
    );
    assert_eq!(
        placed.sections,
        Some(Frame::new(
            0.0,
            CONTEXT_HEIGHT,
            300.0,
            600.0 - CONTEXT_HEIGHT
        ))
    );
    assert_eq!(placed.content_bar, None);
    assert_eq!(placed.content, None);
    assert_eq!(placed.divider, None);

    let deep = screen(Model::SHIPPED, content(SectionId::General, RowId::ZoneLeft));
    let (face, placed) = frames_at(&deep, &at);
    assert_eq!(placed.sections_bar, None);
    assert_eq!(placed.sections, None);
    assert_eq!(
        placed.content_bar,
        Some(Frame::new(0.0, 0.0, 300.0, CONTEXT_HEIGHT))
    );
    assert_eq!(
        placed.content,
        Some(Frame::new(
            0.0,
            CONTEXT_HEIGHT,
            300.0,
            600.0 - CONTEXT_HEIGHT
        ))
    );
    // Узкая плитка: «К разделам» — плоская малая кнопка строки раздела.
    let bar = face.content_bar();
    // Подписи строк контекста — обычного веса, как `<span>` в `K.ctx` прототипа.
    for title in [&face.sections_bar().left, &bar.left] {
        assert!(
            matches!(title.as_slice(), [ContextItem::Text { strong: false, .. }]),
            "{title:?}"
        );
    }
    let [ContextItem::Named { key, button }] = bar.right.as_slice() else {
        panic!("справа одна кнопка «К разделам»: {:?}", bar.right);
    };
    assert_eq!(key, "back");
    assert_eq!(button.title, TO_SECTIONS);
    assert_eq!(button.kind, ButtonKind::Flat);
    assert_eq!(button.id, BACK_BUTTON);
}

#[test]
fn back_button_follows_the_narrow_class_of_the_prototype() {
    let deep = screen(Model::SHIPPED, content(SectionId::General, RowId::ZoneLeft));
    // Правая зона класса `Regular` и центр уже 620 точек — вглубь, кнопки нет: прототип рисует её
    // только при `geo.size === 'Narrow'`, назад ведёт `h`.
    for at in [
        geometry(Zone::Right, 520.0, 600.0),
        geometry(Zone::Center, 558.0, 600.0),
    ] {
        let (face, placed) = frames_at(&deep, &at);
        assert!(face.layout.columns.is_none(), "{at:?}");
        assert!(placed.content.is_some(), "{at:?}");
        assert!(face.content_bar().right.is_empty(), "{at:?}");
    }
    let list = screen(Model::SHIPPED, State::list(SectionId::General));
    assert!(
        face_at(&list, &geometry(Zone::Left, 300.0, 600.0))
            .sections_bar()
            .right
            .is_empty()
    );
}

#[test]
fn center_puts_the_section_column_beside_the_content_from_620_points() {
    let state = State::list(SectionId::General);
    let regular = geometry(Zone::Center, COLUMNS_FROM, 600.0);
    let (face, placed) = frames_at(&screen(Model::SHIPPED, state.clone()), &regular);
    assert_eq!(face.layout.columns, Some(SECTIONS_COLUMN));
    assert!(face.layout.tall);
    assert_eq!(
        placed.sections_bar,
        Some(Frame::new(0.0, 0.0, SECTIONS_COLUMN, CONTEXT_HEIGHT))
    );
    assert_eq!(
        placed.divider,
        Some(Frame::new(SECTIONS_COLUMN, 0.0, DIVIDER, 600.0))
    );
    let right = SECTIONS_COLUMN + DIVIDER;
    assert_eq!(
        placed.content_bar,
        Some(Frame::new(right, 0.0, COLUMNS_FROM - right, CONTEXT_HEIGHT))
    );
    assert_eq!(
        placed.content,
        Some(Frame::new(
            right,
            CONTEXT_HEIGHT,
            COLUMNS_FROM - right,
            600.0 - CONTEXT_HEIGHT
        ))
    );
    // Курсор в списке: строки содержимого видны без курсора строки.
    assert_eq!(face.content_state().selected, None);
    assert_eq!(face.sections_state().selected.as_deref(), Some("general"));

    let wide = geometry(Zone::Center, 1200.0, 700.0);
    let (face, placed) = frames_at(&screen(Model::SHIPPED, state.clone()), &wide);
    assert_eq!(face.layout.columns, Some(SECTIONS_COLUMN_WIDE));
    assert_eq!(
        placed.divider.map(|frame| frame.x),
        Some(SECTIONS_COLUMN_WIDE)
    );
}

#[test]
fn bottom_bar_keeps_the_columns_with_plain_rows() {
    let state = content(SectionId::General, RowId::Cross);
    let at = geometry(Zone::Bottom, 900.0, 200.0);
    assert_eq!(at.size, SizeClass::ShortBar);
    let (face, placed) = frames_at(&screen(Model::SHIPPED, state.clone()), &at);
    assert_eq!(face.layout.columns, Some(SECTIONS_COLUMN));
    assert!(!face.layout.tall);
    assert!(placed.sections.is_some() && placed.content.is_some());
    let rows = face.content_state();
    assert!(!rows.height.tall);
    assert!(rows.height.sub);
    assert_eq!(rows.selected.as_deref(), Some("cross"));
    // В центре те же строки высокие.
    let center = face_at(
        &screen(Model::SHIPPED, state.clone()),
        &geometry(Zone::Center, 900.0, 600.0),
    );
    assert!(center.content_state().height.tall);
    assert!(!center.sections_state().height.tall);
    assert!(!center.sections_state().height.sub);
}

#[test]
fn frames_take_the_regions_of_the_model_presentation() {
    let states = [
        State::list(SectionId::General),
        content(SectionId::General, RowId::ZoneRight),
        content(SectionId::Appearance, RowId::Dark),
    ];
    let geometries = [
        geometry(Zone::Left, 300.0, 600.0),
        geometry(Zone::Right, 520.0, 600.0),
        geometry(Zone::Center, 558.0, 600.0),
        geometry(Zone::Center, 900.0, 600.0),
        geometry(Zone::Center, 1200.0, 700.0),
        geometry(Zone::Bottom, 900.0, 200.0),
        geometry(Zone::Bottom, 400.0, 300.0),
    ];
    for state in states {
        for at in geometries {
            let (_, placed) = frames_at(&screen(Model::SHIPPED, state.clone()), &at);
            let presentation = Model::SHIPPED.adapt(&at, &state);
            let region = |name| {
                presentation
                    .regions
                    .iter()
                    .find(|region| region.name == name)
                    .map(|region| {
                        let frame = region.frame;
                        Frame::new(frame.x, frame.y, frame.width, frame.height)
                    })
            };
            let sections = column(
                placed.sections_bar,
                [placed.sections, placed.sections_empty],
            );
            let content = column(placed.content_bar, [placed.content, placed.content_empty])
                .map(|frame| Frame::new(frame.x, frame.y, frame.width, at.height));
            assert_eq!(sections, region(SECTIONS_REGION), "{state:?} {at:?}");
            assert_eq!(content, region(CONTENT_REGION), "{state:?} {at:?}");
        }
    }
}

#[test]
fn appearance_puts_the_note_and_the_preview_under_its_rows() {
    let state = content(SectionId::Appearance, RowId::Light);
    let at = geometry(Zone::Center, 900.0, 600.0);
    let (face, placed) = frames_at(&screen(Model::SHIPPED, state.clone()), &at);
    assert!(face.extras());
    let heights = Heights::of(LINES, &face);
    let list = placed.content.unwrap();
    assert_eq!(list.y, CONTEXT_HEIGHT);
    assert_eq!(list.height, 3.0 * heights.content_row);
    let note = placed.note.unwrap();
    assert_eq!(note.y, list.y + list.height);
    assert_eq!(note.height, 2.0 * 12.0 + LINES.caption);
    let title = placed.preview_title.unwrap();
    assert_eq!(title.y, note.y + note.height + SECTION_MARGIN);
    assert_eq!(title.height, 30.0);
    let chips = placed.chips.unwrap();
    assert_eq!(chips.y, title.y + title.height);
    assert_eq!(chips.height, 2.0 * PREVIEW_PAD + CHIP_HEIGHT);
    let row = placed.preview_row.unwrap();
    assert_eq!(row.y, chips.y + chips.height);
    assert_eq!(row.height, heights.preview_row);
    assert_eq!(row.x, note.x);
    // Радио-кнопки без подписей: строки без места под подпись.
    let rows = face.content_state();
    assert!(!rows.height.sub);
    assert_eq!(
        rows.rows.iter().map(|row| row.control).collect::<Vec<_>>(),
        [
            Some(ItemControl::Radio(false)),
            Some(ItemControl::Radio(true)),
            Some(ItemControl::Radio(false)),
        ]
    );
    // Строка предпросмотра всегда под курсором.
    let preview = preview_state();
    assert_eq!(preview.selected.as_deref(), Some(PREVIEW_ID));
    assert_eq!(preview.rows[0].title, PREVIEW_ROW);
    // «Общие» пояснения и предпросмотра не дают.
    let general = screen(Model::SHIPPED, content(SectionId::General, RowId::Cross));
    let (_, placed) = frames_at(&general, &at);
    assert_eq!(placed.note, None);
    assert_eq!(placed.chips, None);
    assert_eq!(placed.preview_row, None);
}

#[test]
fn low_appearance_keeps_its_rows_and_hides_what_does_not_fit() {
    let state = content(SectionId::Appearance, RowId::Dark);
    for (at, rows_fit) in [
        (geometry(Zone::Bottom, 936.0, 200.0), true),
        (geometry(Zone::Bottom, 936.0, 90.0), false),
    ] {
        let (face, placed) = frames_at(&screen(Model::SHIPPED, state.clone()), &at);
        let heights = Heights::of(LINES, &face);
        let list = placed.content.unwrap();
        assert_eq!(list.y, CONTEXT_HEIGHT, "{at:?}");
        let rows = if rows_fit {
            3.0 * heights.content_row
        } else {
            at.height - CONTEXT_HEIGHT
        };
        assert_eq!(list.height, rows, "{at:?}");
        let parts = [
            placed.note,
            placed.preview_title,
            placed.chips,
            placed.preview_row,
        ];
        for frame in parts.iter().flatten() {
            assert!(frame.y >= list.y + list.height, "{at:?} {frame:?}");
            assert!(frame.y + frame.height <= at.height, "{at:?} {frame:?}");
        }
        let block = [placed.preview_title, placed.chips, placed.preview_row];
        assert!(
            block.iter().all(Option::is_some) || block.iter().all(Option::is_none),
            "{at:?} {block:?}"
        );
        if block[0].is_some() {
            assert!(placed.note.is_some(), "{at:?}");
        }
    }
    let (_, low) = frames_at(
        &screen(Model::SHIPPED, state.clone()),
        &geometry(Zone::Bottom, 936.0, 200.0),
    );
    assert!(low.note.is_some());
    assert_eq!(low.preview_row, None);
    let (_, tiny) = frames_at(
        &screen(Model::SHIPPED, state.clone()),
        &geometry(Zone::Bottom, 936.0, 90.0),
    );
    assert_eq!((tiny.note, tiny.chips), (None, None));
}

#[test]
fn chips_stand_in_the_pad_one_after_another() {
    let band = Frame::new(181.0, 200.0, 400.0, 44.0);
    assert_eq!(
        chip_frames(band, &[60.0, 70.0, 50.0]),
        [
            Frame::new(193.0, 212.0, 60.0, CHIP_HEIGHT),
            Frame::new(193.0 + 60.0 + CHIP_GAP, 212.0, 70.0, CHIP_HEIGHT),
            Frame::new(193.0 + 130.0 + 2.0 * CHIP_GAP, 212.0, 50.0, CHIP_HEIGHT),
        ]
    );
}

#[test]
fn empty_results_show_their_card_with_the_plain_clear_button() {
    let state = State::list(SectionId::General);
    let mut filtered = screen(Model::SHIPPED, state.clone());
    filtered.intent(&filter("щщщ"), 4);
    let at = geometry(Zone::Center, 900.0, 600.0);
    let (face, placed) = frames_at(&filtered, &at);
    assert!(face.sections.is_empty() && face.rows.is_empty());
    assert_eq!(placed.sections, None);
    // Пустая выдача — место высотой блока от верха под строкой контекста, как `.empty` в
    // прокрутке (паспорт `settings-filter-empty`: 755×90 на `y` строки контекста + 34).
    let block = Heights::of(LINES, &face).empty;
    assert_eq!(block, 90.0);
    assert_eq!(
        placed.sections_empty,
        Some(Frame::new(0.0, CONTEXT_HEIGHT, SECTIONS_COLUMN, block))
    );
    let content = placed.content_empty.unwrap();
    assert_eq!((content.y, content.height), (CONTEXT_HEIGHT, block));
    assert_eq!(placed.content, None);
    let (_, low) = frames_at(&filtered, &geometry(Zone::Bottom, 900.0, 100.0));
    assert_eq!(low.content_empty.unwrap().height, 100.0 - CONTEXT_HEIGHT);
    for (card, title) in [
        (sections_empty_card(), NO_SECTION),
        (content_empty_card(), NO_ROWS),
    ] {
        assert_eq!(card.icon, None);
        assert_eq!(card.title, title);
        assert_eq!(card.hint, "");
        let [action] = card.actions.as_slice() else {
            panic!("одно действие: {:?}", card.actions);
        };
        assert_eq!(action.title, CLEAR_FILTER);
        assert_eq!(action.kind(), ButtonKind::Plain);
        assert!(action.keys.is_empty() && action.unavailable.is_none());
    }
    filtered.clear_filter();
    assert_eq!(filtered.filter, "");
    assert_eq!(face_at(&filtered, &at).sections, SectionId::ALL);
}

#[test]
fn list_moves_write_the_cursor_and_open_and_back_name_their_actions() {
    let mut s = screen(KEYS_HIDDEN, State::list(SectionId::General));
    assert_eq!(
        s.intent(&list(ListMove::Down), 4),
        [cursor(
            CURSOR,
            json!({"section": "appearance", "area": "list", "row": "system"})
        )]
    );
    assert_eq!(s.shown.cursor(), State::list(SectionId::Appearance));
    // Движение от показанного курсора, а не от данных панели.
    assert_eq!(s.intent(&list(ListMove::Down), 4), []);
    assert_eq!(
        s.intent(&list(ListMove::Top), 4),
        [cursor(
            CURSOR,
            json!({"section": "general", "area": "list", "row": "workbench"})
        )]
    );
    assert_eq!(
        s.intent(&list(ListMove::Expand), 4),
        [cursor(SECTION, json!({"id": "general"}))]
    );
    assert_eq!(s.shown.cursor(), State::content(SectionId::General));
    assert_eq!(
        s.intent(&list(ListMove::PageDown), 2),
        [cursor(
            CURSOR,
            json!({"section": "general", "area": "content", "row": "zone-right"})
        )]
    );
    assert_eq!(
        s.intent(&list(ListMove::Bottom), 4),
        [cursor(
            CURSOR,
            json!({"section": "general", "area": "content", "row": "cross"})
        )]
    );
    assert_eq!(
        s.intent(&list(ListMove::Collapse), 4),
        [cursor(BACK, json!({}))]
    );
    assert_eq!(s.shown.cursor().area, Area::List);
    // В списке `h` идти некуда.
    assert_eq!(s.intent(&list(ListMove::Collapse), 4), []);
    assert_eq!(
        s.intent(&list(ListMove::Activate), 4),
        [cursor(SECTION, json!({"id": "general"}))]
    );
}

#[test]
fn enter_on_a_row_sends_its_intent_through_the_host() {
    let mut s = screen(Model::SHIPPED, content(SectionId::General, RowId::ZoneLeft));
    assert_eq!(
        s.intent(&list(ListMove::Activate), 4),
        [intent(Intent::LayoutToggleNavigator, json!({}))]
    );
    s.intent(&list(ListMove::Up), 4);
    assert_eq!(
        s.intent(&list(ListMove::Expand), 4),
        [intent(Intent::WorkbenchSwitcher, json!({}))]
    );
    s.intent(&list(ListMove::Bottom), 4);
    s.intent(&list(ListMove::Up), 4);
    assert_eq!(
        s.intent(&list(ListMove::Activate), 4),
        [intent(
            Intent::SettingsSet,
            SettingsProjection::set_args(SETTING_CROSS_ATTENTION, json!(true))
        )]
    );
    let mut appearance = screen(Model::SHIPPED, content(SectionId::Appearance, RowId::Dark));
    assert_eq!(
        appearance.intent(&list(ListMove::Activate), 4),
        [intent(
            Intent::SettingsSet,
            SettingsProjection::set_args(SETTING_THEME, json!("dark"))
        )]
    );
    // Значение строки меняет снимок, а не вид: переключатель прежний до новой проекции.
    let face = face_at(&s, &geometry(Zone::Center, 900.0, 600.0));
    assert_eq!(
        face.content_state()
            .rows
            .iter()
            .rev()
            .nth(1)
            .and_then(|row| row.control),
        Some(ItemControl::Toggle(false))
    );
}

#[test]
fn control_press_changes_its_own_row_without_moving_the_cursor() {
    let state = content(SectionId::General, RowId::ZoneLeft);
    let mut s = screen(Model::SHIPPED, state.clone());
    assert_eq!(
        s.toggle_row("cross"),
        [intent(
            Intent::SettingsSet,
            SettingsProjection::set_args(SETTING_CROSS_ATTENTION, json!(true))
        )]
    );
    assert_eq!(s.shown.cursor(), state);
    // У строки «Рабочая область» контрола нет, неизвестной строки нет.
    assert_eq!(s.toggle_row("workbench"), []);
    assert_eq!(s.toggle_row("nope"), []);
}

#[test]
fn row_click_moves_the_cursor_to_the_row_and_changes_it() {
    let mut s = screen(Model::SHIPPED, State::list(SectionId::General));
    assert_eq!(
        s.press_row("zone-bottom"),
        [
            cursor(
                CURSOR,
                json!({"section": "general", "area": "content", "row": "zone-bottom"})
            ),
            intent(Intent::LayoutToggleBottom, json!({})),
        ]
    );
    assert_eq!(
        s.press_row("zone-bottom"),
        [intent(Intent::LayoutToggleBottom, json!({}))]
    );
    assert_eq!(
        s.press_section("appearance"),
        [cursor(SECTION, json!({"id": "appearance"}))]
    );
    // Скрытый признаком модели раздел не открывается.
    let mut hidden = screen(
        Model {
            appearance: false,
            keys: false,
        },
        State::list(SectionId::General),
    );
    assert_eq!(hidden.press_section("appearance"), []);
}

#[test]
fn filter_narrows_the_area_and_opening_or_going_back_clears_it() {
    let mut s = screen(Model::SHIPPED, State::list(SectionId::General));
    // Фильтр без раздела курсора переводит курсор на первый показанный.
    assert_eq!(
        s.intent(&filter("оформ"), 4),
        [cursor(
            CURSOR,
            json!({"section": "appearance", "area": "list", "row": "system"})
        )]
    );
    assert_eq!(s.intent(&filter("оформ"), 4), []);
    assert_eq!(
        s.intent(&list(ListMove::Expand), 4),
        [cursor(SECTION, json!({"id": "appearance"}))]
    );
    assert_eq!(s.filter, "");
    s.intent(&filter("тёмн"), 4);
    let face = face_at(&s, &geometry(Zone::Left, 300.0, 600.0));
    assert_eq!(
        face.rows
            .iter()
            .map(|row| row.id.clone())
            .collect::<Vec<_>>(),
        [RowKey::Fixed(RowId::Dark)]
    );
    assert_eq!(s.shown.cursor().row, row(RowId::Dark));
    s.intent(&list(ListMove::Collapse), 4);
    assert_eq!(s.filter, "");
}

#[test]
fn data_from_the_host_does_not_pull_back_a_cursor_still_on_its_way() {
    let start = State::list(SectionId::General);
    let mut s = screen(Model::SHIPPED, State::content(SectionId::General));
    s.intent(&list(ListMove::Down), 4);
    s.intent(&list(ListMove::Down), 4);
    let shown = s.shown.cursor();
    assert_eq!(shown.row, row(RowId::ZoneRight));
    // Данные первой записи пришли: показанный курсор — вторая запись.
    let first = content(SectionId::General, RowId::ZoneLeft);
    assert!(s.shown.update(first));
    assert_eq!(s.shown.cursor(), shown);
    // Данные второй — курсор данных.
    assert!(s.shown.update(shown.clone()));
    assert_eq!(s.shown.cursor(), shown);
    assert!(!s.shown.update(shown));
    // Чужие данные после принятой записи снимают свои записи.
    s.intent(&list(ListMove::Down), 4);
    s.shown.done(true);
    assert!(s.shown.update(start.clone()));
    assert_eq!(s.shown.cursor(), start);
    // Отказ возвращает курсор данных.
    s.intent(&list(ListMove::Down), 4);
    s.shown.done(false);
    assert_eq!(s.shown.cursor(), start);
}

#[test]
fn facts_that_drop_the_cursor_row_move_the_cursor() {
    let mut s = screen(Model::SHIPPED, State::content(SectionId::General));
    assert_eq!(s.shown.cursor().row, row(RowId::Workbench));
    s.facts.workbench = None;
    assert_eq!(
        s.refacts(),
        [cursor(
            CURSOR,
            json!({"section": "general", "area": "content", "row": "zone-left"})
        )]
    );
    assert_eq!(s.refacts(), []);
}

#[test]
fn every_declared_intent_is_handled_in_every_zone_and_area() {
    let intents = ViewIntent::declared(MANIFEST.list_keys, MANIFEST.filter);
    assert_eq!(intents.len(), 11);
    let cases = Zone::ALL.into_iter().flat_map(|zone| {
        [Area::List, Area::Content].map(move |area| (format!("{zone:?} {area:?}"), (zone, area)))
    });
    let refusals = check_intents(cases, &intents, |&(zone, area), intent| {
        let state = State {
            area,
            ..State::list(SectionId::General)
        };
        let mut s = screen(Model::SHIPPED, state.clone());
        let at = geometry(zone, 600.0, 400.0);
        let _ = face_at(&s, &at);
        let _ = s.intent(intent, page(at.height, 26.0));
        handled(intent)
    });
    assert_eq!(refusals, []);
}

#[test]
fn keys_resolve_the_cursor_section_and_back() {
    let s = screen(Model::SHIPPED, content(SectionId::Appearance, RowId::Light));
    assert_eq!(s.resolve(BACK), Some(json!({})));
    assert_eq!(s.resolve(SECTION), Some(json!({"id": "appearance"})));
    assert_eq!(
        s.resolve(CURSOR),
        Some(json!({"section": "appearance", "area": "content", "row": "light"}))
    );
    assert_eq!(s.resolve("settings.other"), None);
}

#[test]
fn list_moves_map_to_model_steps_and_page_counts_whole_rows() {
    assert_eq!(step_of(ListMove::Down, 3), Some(Move::Down));
    assert_eq!(step_of(ListMove::Up, 3), Some(Move::Up));
    assert_eq!(step_of(ListMove::Top, 3), Some(Move::Top));
    assert_eq!(step_of(ListMove::Bottom, 3), Some(Move::Bottom));
    assert_eq!(step_of(ListMove::PageDown, 3), Some(Move::PageDown(3)));
    assert_eq!(step_of(ListMove::PageUp, 3), Some(Move::PageUp(3)));
    for step in [ListMove::Collapse, ListMove::Expand, ListMove::Activate] {
        assert_eq!(step_of(step, 3), None);
    }
    assert_eq!(page(CONTEXT_HEIGHT + 260.0, 26.0), 10);
    assert_eq!(page(CONTEXT_HEIGHT + 270.0, 26.0), 10);
    assert_eq!(page(20.0, 26.0), 1);
    assert_eq!(page(500.0, 0.0), 1);
}

#[test]
fn rows_of_the_body_count_through_both_columns() {
    let base = "zone.center.part.1.body";
    assert_eq!(
        shift_row_key(&format!("{base}.row.2.toggle.knob"), base, 2).as_deref(),
        Some("zone.center.part.1.body.row.4.toggle.knob")
    );
    assert_eq!(
        shift_row_key(&format!("{base}.row.1"), base, 3).as_deref(),
        Some("zone.center.part.1.body.row.4")
    );
    assert_eq!(shift_row_key(&format!("{base}.toolbar"), base, 2), None);
    assert_eq!(shift_row_key("other.row.1", base, 2), None);
    assert_eq!(shift_row_key(&format!("{base}.row.x"), base, 2), None);
}

#[test]
fn rows_carry_the_icon_title_sub_and_control_of_the_model() {
    let s = screen(Model::SHIPPED, State::content(SectionId::General));
    let face = face_at(&s, &geometry(Zone::Center, 900.0, 600.0));
    let rows = face.content_state();
    assert_eq!(rows.label, "Общие");
    let workbench = &rows.rows[0];
    assert_eq!(workbench.id, "workbench");
    assert_eq!(workbench.icon.as_deref(), Some("grid"));
    assert_eq!(workbench.sub.as_deref(), Some("shellio / main"));
    assert_eq!(workbench.control, None);
    let left = &rows.rows[1];
    assert_eq!(left.title, "Левая зона");
    assert_eq!(left.control, Some(ItemControl::Toggle(true)));
    assert!(
        rows.rows
            .iter()
            .all(|row| row.check.is_none() && row.actions.is_empty())
    );
    let sections = face.sections_state();
    assert_eq!(sections.label, SECTIONS_TITLE);
    assert_eq!(
        sections
            .rows
            .iter()
            .map(|row| (row.id.as_str(), row.icon.as_deref()))
            .collect::<Vec<_>>(),
        [
            ("general", Some("sliders")),
            ("appearance", Some("sun")),
            ("keys", Some("keys"))
        ]
    );
    // Поставка показывает оба раздела, модель со скрытым «Оформлением» — только «Общие».
    let at = geometry(Zone::Left, 300.0, 600.0);
    let shipped = face_at(
        &screen(Model::SHIPPED, State::list(SectionId::General)),
        &at,
    );
    assert_eq!(shipped.sections, SectionId::ALL);
    let hidden = face_at(
        &screen(
            Model {
                appearance: false,
                keys: false,
            },
            State::list(SectionId::General),
        ),
        &at,
    );
    assert_eq!(hidden.sections, [SectionId::General]);
    assert_eq!(face.sections_bar().label, SECTIONS_TITLE);
    assert_eq!(face.content_bar().label, "Общие");
}

#[test]
fn row_intent_waits_for_the_cursor_outcome() {
    let mut s = screen(Model::SHIPPED, State::list(SectionId::General));
    let data = s.shown.cursor();
    let mut outbox = Outbox::default();
    let outs = s.press_row("zone-bottom");
    let posted: Vec<Out> = outs
        .into_iter()
        .filter_map(|out| outbox.post(out))
        .collect();
    assert_eq!(
        posted,
        [cursor(
            CURSOR,
            json!({"section": "general", "area": "content", "row": "zone-bottom"})
        )],
        "намерение строки не вытесняет исход записи курсора"
    );

    // Отказ записи курсора доходит до тела: курсор возвращается к данным, намерение уходит.
    s.shown.done(false);
    assert_eq!(s.shown.cursor(), data);
    let Out::Ask(held) = intent(Intent::LayoutToggleBottom, json!({})) else {
        unreachable!("намерение строки")
    };
    assert_eq!(outbox.settle(), [held]);

    // Без записи курсора в пути намерение уходит сразу.
    let ask = intent(Intent::LayoutToggleBottom, json!({}));
    assert_eq!(outbox.post(ask.clone()), Some(ask));
    assert!(outbox.settle().is_empty());
}

#[test]
fn factory_names_the_plugin() {
    assert_eq!(factory().plugin(), "settings");
}

/// Модель с открытым разделом «Клавиши».
/// Модель со скрытым разделом «Клавиши».
const KEYS_HIDDEN: Model = Model {
    appearance: true,
    keys: false,
};

const KEYS: Model = Model {
    appearance: true,
    keys: true,
};

fn editor_row(
    action: &str,
    title: &str,
    group: Option<&str>,
    navigation: &[&str],
) -> EditorRowView {
    EditorRowView {
        action: action.to_owned(),
        args: None,
        title: title.to_owned(),
        group: group.map(str::to_owned),
        icon: String::new(),
        slots: vec![SlotKeysView {
            slot: SlotView::Navigation,
            keys: navigation
                .iter()
                .map(|sequence| SlotKeyView {
                    sequence: (*sequence).to_owned(),
                    source: KeySourceView::Default,
                })
                .collect(),
        }],
    }
}

/// Строки редактора: цель с двумя клавишами и цель без клавиш.
fn keymap(version: u64) -> KeymapProjection {
    KeymapProjection {
        version,
        rows: vec![
            editor_row(
                "palette.open",
                "Палитра команд",
                None,
                &["Space Space", "Ctrl-p"],
            ),
            editor_row("layout.zoom", "Развернуть панель", Some("Раскладка"), &[]),
        ],
    }
}

fn keys_screen(state: State) -> Screen {
    Screen::new(
        KEYS,
        state,
        Facts {
            keymap: keymap(7),
            ..facts()
        },
    )
}

/// Высоты с полем и баннером, которые вид меряет сам.
fn measured(face: &Face) -> Heights {
    Heights {
        field: 32.0,
        banner: 50.0,
        ..Heights::of(LINES, face)
    }
}

fn target(action: &str) -> Option<RowKey> {
    Some(RowKey::Target(Target {
        action: action.to_owned(),
        args: None,
    }))
}

#[test]
fn keys_section_puts_the_query_block_over_its_rows_and_the_banner_over_the_block() {
    let at = geometry(Zone::Center, 900.0, 600.0);
    let mut s = keys_screen(State::content(SectionId::Keys));
    let face = face_at(&s, &at);
    assert!(face.query());
    assert_eq!(face.banner_state(), None);
    let heights = measured(&face);
    assert_eq!(
        heights.query_block(),
        2.0 * QUERY_PAD + QUERY_LABEL_TOP + LINES.body + 32.0 + QUERY_LABEL_BOTTOM
    );
    let placed = frames(&face, heights, at.width, at.height);
    let x = SECTIONS_COLUMN + DIVIDER;
    let label = placed.query_label.unwrap();
    assert_eq!(
        label,
        Frame::new(
            x + QUERY_PAD,
            CONTEXT_HEIGHT + QUERY_PAD + QUERY_LABEL_TOP,
            at.width - x - 2.0 * QUERY_PAD,
            LINES.body
        )
    );
    let field = placed.query_field.unwrap();
    assert_eq!((field.x, field.y), (label.x, label.y + label.height));
    assert_eq!((field.width, field.height), (label.width, 32.0));
    let list = placed.content.unwrap();
    assert_eq!(list.y, CONTEXT_HEIGHT + heights.query_block());
    assert_eq!(list.y + list.height, at.height);
    assert_eq!(placed.banner, None);

    // Сообщение раздела ставит баннер под строкой раздела, блок поля и строки — под ним.
    s.saved("Команда «Палитра команд»: Cmd-p. Привязка уже действует.");
    let face = face_at(&s, &at);
    let banner = face.banner_state().unwrap();
    assert_eq!(
        (banner.tone, banner.title.as_str(), banner.text.as_deref()),
        (
            BannerTone::Ok,
            NOTICE_TITLE,
            Some("Команда «Палитра команд»: Cmd-p. Привязка уже действует.")
        )
    );
    assert_eq!(banner.actions[0].id, DISMISS_BUTTON);
    assert_eq!(banner.actions[0].title, NOTICE_DISMISS);
    let placed = frames(&face, heights, at.width, at.height);
    assert_eq!(
        placed.banner,
        Some(Frame::new(x, CONTEXT_HEIGHT, at.width - x, 50.0))
    );
    assert_eq!(
        placed.query_label.unwrap().y,
        CONTEXT_HEIGHT + 50.0 + QUERY_PAD + QUERY_LABEL_TOP
    );
    assert_eq!(
        placed.content.unwrap().y,
        CONTEXT_HEIGHT + 50.0 + heights.query_block()
    );

    // Пустая выдача запроса стоит под полем, а не под строкой раздела.
    let mut s = keys_screen(State::content(SectionId::Keys));
    s.find("zzzz");
    let face = face_at(&s, &at);
    assert!(face.rows.is_empty());
    let placed = frames(&face, measured(&face), at.width, at.height);
    assert_eq!(placed.content, None);
    assert_eq!(
        placed.content_empty.unwrap().y,
        CONTEXT_HEIGHT + measured(&face).query_block()
    );
    assert_eq!(
        placed.query_field.map(|field| field.width > 0.0),
        Some(true)
    );
}

#[test]
fn query_block_follows_the_visible_content_of_the_keys_section_only() {
    let side = geometry(Zone::Left, 320.0, 600.0);
    // Вглубь из списка разделов содержимого не видно: ни поля, ни баннера.
    let mut s = keys_screen(State::list(SectionId::Keys));
    s.saved("Сохранено.");
    let face = face_at(&s, &side);
    assert!(!face.query());
    assert_eq!(face.banner_state(), None);
    let placed = frames(&face, measured(&face), side.width, side.height);
    assert_eq!(
        (placed.query_label, placed.query_field, placed.banner),
        (None, None, None)
    );
    // Вглубь из содержимого — во всю ширину.
    let s = keys_screen(State::content(SectionId::Keys));
    let face = face_at(&s, &side);
    let placed = frames(&face, measured(&face), side.width, side.height);
    assert_eq!(
        placed.query_field.map(|field| (field.x, field.width)),
        Some((QUERY_PAD, side.width - 2.0 * QUERY_PAD))
    );
    // Другие разделы поля не показывают.
    let s = keys_screen(content(SectionId::General, RowId::Cross));
    let face = face_at(&s, &geometry(Zone::Center, 900.0, 600.0));
    assert!(!face.query());
    let placed = frames(&face, measured(&face), 900.0, 600.0);
    assert_eq!(placed.content.unwrap().y, CONTEXT_HEIGHT);
}

#[test]
fn key_rows_carry_their_badges_or_unbound_and_the_field_shows_the_query() {
    let mut s = keys_screen(State::content(SectionId::Keys));
    s.find("Палитра");
    let face = face_at(&s, &geometry(Zone::Center, 900.0, 600.0));
    assert_eq!(
        face.field_state(),
        TextFieldState {
            value: "Палитра".to_owned(),
            placeholder: QUERY_PLACEHOLDER.to_owned(),
            editable: true,
        }
    );
    let s = keys_screen(State::content(SectionId::Keys));
    let rows = face_at(&s, &geometry(Zone::Center, 900.0, 600.0))
        .content_state()
        .rows;
    assert_eq!(
        rows.iter()
            .map(|row| (row.id.as_str(), row.keys.clone()))
            .collect::<Vec<_>>(),
        [
            (
                "palette.open",
                Some(ItemKeys::Bound(vec![
                    vec!["Space".to_owned(), "Space".to_owned()],
                    vec!["Ctrl-p".to_owned()],
                ]))
            ),
            ("layout.zoom", Some(ItemKeys::Unbound)),
        ]
    );
    assert_eq!(rows[1].sub.as_deref(), Some("Раскладка"));
    assert_eq!(rows[0].sub.as_deref(), Some("palette.open"));
    // У строк других разделов плашек нет.
    let general = keys_screen(content(SectionId::General, RowId::Cross));
    let rows = face_at(&general, &geometry(Zone::Center, 900.0, 600.0))
        .content_state()
        .rows;
    assert!(rows.iter().all(|row| row.keys.is_none()));
}

#[test]
fn field_input_writes_the_query_and_only_reset_clears_it() {
    let mut s = keys_screen(State::content(SectionId::Keys));
    assert_eq!(
        s.find("zoom"),
        [cursor(
            CURSOR,
            json!({"section": "keys", "area": "content", "query": "zoom"})
        )]
    );
    assert!(s.find("zoom").is_empty(), "тот же запрос не пишется");
    assert_eq!(s.shown.cursor().query, "zoom");
    // Открытие раздела и строка фильтра хоста запрос не снимают.
    s.intent(&filter("раз"), 1);
    s.clear_filter();
    assert_eq!(s.shown.cursor().query, "zoom");
    // «Сбросить фильтр» снимает и фильтр, и запрос.
    s.intent(&filter("раз"), 1);
    assert_eq!(
        s.reset_filter(),
        [cursor(
            CURSOR,
            json!({"section": "keys", "area": "content"})
        )]
    );
    assert_eq!(
        (s.filter.as_str(), s.shown.cursor().query.as_str()),
        ("", "")
    );
    assert!(s.reset_filter().is_empty());
    // Вне раздела «Клавиши» поля нет: ввод ничего не пишет.
    let mut general = keys_screen(content(SectionId::General, RowId::Cross));
    assert!(general.find("x").is_empty());
}

#[test]
fn keys_actions_act_on_the_visible_row_of_the_keys_section() {
    let wide = model::layout(&geometry(Zone::Center, 900.0, 600.0));
    let side = model::layout(&geometry(Zone::Left, 320.0, 600.0));
    let mut s = keys_screen(State::content(SectionId::Keys));
    // Курсор без строки — первая показанная строка.
    assert_eq!(
        s.key(RECORD, Some(&wide)),
        Some(Keyed::Record(PanelRequest::Intent {
            intent: Intent::KeymapRecord,
            args: json!({"action": "palette.open"}),
        }))
    );
    s.intent(&list(ListMove::Down), 1);
    assert_eq!(s.shown.cursor().row, target("layout.zoom"));
    assert_eq!(
        s.key(UNBIND, Some(&side)),
        Some(Keyed::Unbind {
            request: PanelRequest::Intent {
                intent: Intent::KeymapUnbind,
                args: json!({"action": "layout.zoom"}),
            },
            title: "Развернуть панель".to_owned(),
        })
    );
    assert_eq!(s.key(model::FIND, Some(&side)), Some(Keyed::Find));
    // Чужие действия — не дело вида, до показа тела раздел не видно.
    assert_eq!(s.key(CURSOR, Some(&wide)), None);
    assert_eq!(s.key(RECORD, None), Some(Keyed::NotApplicable));
    // Список разделов вглубь, другой раздел и пустая выдача — не к строке.
    let listed = keys_screen(State::list(SectionId::Keys));
    for action in [RECORD, UNBIND, model::FIND] {
        assert_eq!(listed.key(action, Some(&side)), Some(Keyed::NotApplicable));
        assert_eq!(
            keys_screen(content(SectionId::General, RowId::Cross)).key(action, Some(&wide)),
            Some(Keyed::NotApplicable)
        );
    }
    assert_eq!(
        listed
            .key(RECORD, Some(&wide))
            .map(|keyed| matches!(keyed, Keyed::Record(_))),
        Some(true)
    );
    s.find("zzzz");
    assert_eq!(s.key(UNBIND, Some(&wide)), Some(Keyed::NotApplicable));
    assert_eq!(s.key(model::FIND, Some(&wide)), Some(Keyed::Find));
    // Скрытый раздел ничего не исполняет.
    let hidden = Screen::new(Model::SHIPPED, State::list(SectionId::General), facts());
    assert_eq!(
        hidden.key(model::FIND, Some(&wide)),
        Some(Keyed::NotApplicable)
    );
}

#[test]
fn notice_shows_the_outcome_and_leaves_with_the_next_table_the_section_and_close() {
    let at = geometry(Zone::Center, 900.0, 600.0);
    let mut s = keys_screen(State::content(SectionId::Keys));
    s.unbound("Развернуть панель");
    assert_eq!(
        face_at(&s, &at).notice.as_deref(),
        Some("Привязка команды «Развернуть панель» снята.")
    );
    // Повтор того же снимка тело не будит и сообщение не снимает.
    assert!(!s.set_keymap(&keymap(7)));
    assert!(face_at(&s, &at).notice.is_some());
    // Другая таблица снимает.
    assert!(s.set_keymap(&keymap(8)));
    assert_eq!(face_at(&s, &at).notice, None);
    // «Закрыть».
    s.saved("Сохранено.");
    s.dismiss();
    assert_eq!(face_at(&s, &at).notice, None);
    // Уход курсора тела из раздела снимает сообщение.
    s.saved("Сохранено.");
    s.press_section("general");
    assert_eq!(face_at(&s, &at).notice, None, "вне раздела баннера нет");
    s.settle_notice();
    s.press_section("keys");
    assert_eq!(face_at(&s, &at).notice, None, "сообщение не возвращается");
    // Ввод в поле и движение курсора сообщение не снимают.
    s.saved("Сохранено.");
    s.find("p");
    s.intent(&list(ListMove::Down), 1);
    s.settle_notice();
    assert!(face_at(&s, &at).notice.is_some());
}

#[test]
fn direct_request_takes_the_place_of_the_cursor_outcome_and_holds_the_asks() {
    let mut outbox = Outbox::default();
    assert!(!outbox.direct(), "без записи курсора вытеснять нечего");
    let ask = intent(Intent::KeymapRecord, json!({"action": "palette.open"}));
    assert_eq!(
        outbox.post(ask.clone()),
        None,
        "намерение ждёт исхода снятия"
    );
    let Out::Ask(held) = ask.clone() else {
        unreachable!("намерение строки")
    };
    assert_eq!(outbox.settle(), std::slice::from_ref(&held));

    // `j`, затем `x`: снятие вытесняет исход записи курсора, намерения ждут уже его исхода.
    let write = cursor(CURSOR, json!({"section": "keys", "area": "content"}));
    assert_eq!(outbox.post(write.clone()), Some(write));
    assert!(outbox.direct());
    assert_eq!(outbox.post(ask), None);
    assert_eq!(outbox.settle(), [held]);
    assert!(!outbox.direct());
}
