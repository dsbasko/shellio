//! Части строки стиля `Nav` в `ui.inspect` и ключи сверки списка тела (ADR-0037).
//!
//! Чистая часть: какие части строка показывает по своей раскладке, как называются их узлы и какие
//! ключи получают строки, заголовки разделов и их части. Вид строит узлы по этому списку.

use super::model::{TreeLook, TreeRowKind};
use super::row_layout::{self, TreeRowPlan};

/// Часть строки, у которой есть узел. Скрытой части в списке нет.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TreePart {
    /// Значок треугольника раскрытия.
    Chevron { icon: &'static str },
    /// Значок перед названием.
    Icon { name: String },
    /// Название строки или заголовка раздела.
    Title,
    /// Подпись заголовка раздела.
    Detail,
    /// Отметка у правого края строки: текст или группа отметок внимания.
    Mark,
    /// Текст плашки запроса.
    Label,
    /// Поле имени строки: узел поля строит дерево, а не ячейка.
    Input,
    /// Знак сброса плашки запроса: имя значка.
    Clear { icon: String },
    /// Кнопка: номер в `TreeLook::actions`, id действия и имя значка.
    Action {
        index: usize,
        id: String,
        icon: String,
    },
}

impl TreePart {
    pub(super) fn class(&self) -> &'static str {
        match self {
            TreePart::Chevron { .. } => "TreeChevron",
            TreePart::Icon { .. } => "TreeIcon",
            TreePart::Title => "TreeTitle",
            TreePart::Detail => "TreeDetail",
            TreePart::Mark => "TreeMark",
            TreePart::Label => "TreeLabel",
            TreePart::Input => "TextField",
            TreePart::Clear { .. } => "TreeClear",
            TreePart::Action { .. } => "TreeAction",
        }
    }

    /// Остаток имени узла части после имени узла строки. Кнопку называет id её действия.
    pub(super) fn id_suffix(&self) -> String {
        match self {
            TreePart::Action { id, .. } => format!(".action.{id}"),
            _ => self.key_suffix(),
        }
    }

    /// Остаток ключа части после ключа строки. Кнопки считаются по порядку в оформлении строки с
    /// единицы: номер не зависит от того, какие из них сейчас показаны.
    pub(super) fn key_suffix(&self) -> String {
        match self {
            TreePart::Chevron { .. } => ".chevron".to_owned(),
            TreePart::Icon { .. } => ".icon".to_owned(),
            TreePart::Title => ".title".to_owned(),
            TreePart::Detail => ".detail".to_owned(),
            TreePart::Mark => ".mark".to_owned(),
            TreePart::Label => ".label".to_owned(),
            TreePart::Input => ".input".to_owned(),
            TreePart::Clear { .. } => ".clear".to_owned(),
            TreePart::Action { index, .. } => format!(".action.{}", index + 1),
        }
    }
}

/// Заливка полосы строки стиля `Nav`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BandFill {
    /// Запись маршрута: `.tree.sel` прототипа.
    Selection,
    /// Строка под указателем: `.tree:hover`.
    Hover,
}

/// Заливка полосы строки вида `kind`. `.tree.sel` точнее `.tree:hover`: запись маршрута под
/// указателем красится заливкой выделения. Плашка запроса под указателем красится, как строка
/// (`.nav-filter:hover`), заголовок раздела и текст под указателем не красятся.
pub(super) fn band_fill(kind: TreeRowKind, current: bool, hover: bool) -> Option<BandFill> {
    match (kind, current, hover) {
        (TreeRowKind::Query, _, true) => Some(BandFill::Hover),
        (TreeRowKind::Query, _, false) => None,
        (_, true, _) => Some(BandFill::Selection),
        (TreeRowKind::Item, false, true) => Some(BandFill::Hover),
        _ => None,
    }
}

/// Остаток имени и ключа узла значка кнопки после имени и ключа кнопки.
pub(super) const ACTION_ICON: &str = ".icon";

/// Части строки стиля `Nav` с оформлением `look`, поставленные раскладкой `plan`, слева направо.
/// `expanded` — раскрыт ли узел. Текст без выбора частей не даёт: его несёт сама строка.
pub(super) fn row_parts(look: &TreeLook, plan: &TreeRowPlan, expanded: bool) -> Vec<TreePart> {
    let mut parts = Vec::new();
    match look.kind {
        TreeRowKind::Note => return parts,
        TreeRowKind::Query => {
            if plan.icon.is_some() {
                parts.push(TreePart::Icon {
                    name: row_layout::QUERY_ICON_NAME.to_owned(),
                });
            }
            parts.push(TreePart::Label);
            // Знак сброса — значок первого действия плашки.
            if let (Some(_), Some(icon)) = (
                plan.actions.first(),
                look.actions.first().and_then(|action| action.icon.as_ref()),
            ) {
                parts.push(TreePart::Clear { icon: icon.clone() });
            }
            return parts;
        }
        TreeRowKind::Item if look.edit.is_some() => {
            if let (Some(name), Some(_)) = (&look.icon, plan.icon) {
                parts.push(TreePart::Icon { name: name.clone() });
            }
            parts.push(TreePart::Input);
            return parts;
        }
        TreeRowKind::Item => {
            if plan.chevron.is_some() {
                parts.push(TreePart::Chevron {
                    icon: row_layout::chevron_icon(expanded),
                });
            }
            if let (Some(name), Some(_)) = (&look.icon, plan.icon) {
                parts.push(TreePart::Icon { name: name.clone() });
            }
            parts.push(TreePart::Title);
            if plan.trail.is_some() {
                parts.push(TreePart::Mark);
            }
        }
        TreeRowKind::Section => {
            parts.push(TreePart::Title);
            if plan.sub.is_some() {
                parts.push(TreePart::Detail);
            }
        }
    }
    for (index, _) in &plan.actions {
        // Кнопка без значка в строке скрыта.
        if let Some(action) = look.actions.get(*index)
            && let Some(icon) = &action.icon
        {
            parts.push(TreePart::Action {
                index: *index,
                id: action.id.clone(),
                icon: icon.clone(),
            });
        }
    }
    parts
}

/// Счёт ключей сверки списка тела панели: строки и заголовки разделов считаются по порядку списка
/// сверху вниз с единицы, каждые своим счётом. Один счёт идёт через все деревья тела: дерево,
/// которое продолжает список, продолжает и номера. Номер даёт место в списке, а не на экране:
/// прокрутка ключи не меняет.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeKeys {
    base: String,
    sections: usize,
    rows: usize,
}

impl TreeKeys {
    /// Счёт с ключом тела `base` (`zone.{zone}.part.{n}.body`).
    pub fn new(base: impl Into<String>) -> TreeKeys {
        TreeKeys {
            base: base.into(),
            sections: 0,
            rows: 0,
        }
    }

    /// Ключ оставленного запроса фильтра над списком.
    pub fn query(&self) -> String {
        format!("{}.query", self.base)
    }

    /// Ключ следующей строки вида `kind`. Текст без выбора ключа и номера не получает, плашка
    /// запроса получает ключ запроса и в счёт строк не входит.
    pub(super) fn take(&mut self, kind: TreeRowKind) -> Option<String> {
        match kind {
            TreeRowKind::Item => {
                self.rows += 1;
                Some(format!("{}.row.{}", self.base, self.rows))
            }
            TreeRowKind::Section => {
                self.sections += 1;
                Some(format!("{}.section.{}", self.base, self.sections))
            }
            TreeRowKind::Note => None,
            TreeRowKind::Query => Some(self.query()),
        }
    }

    /// Ключ следующей строки с оформлением `look`: текст пустого списка получает ключ `.empty`
    /// без номера, остальные — как [`TreeKeys::take`] по виду строки.
    pub(super) fn take_row(&mut self, look: &TreeLook) -> Option<String> {
        if look.kind == TreeRowKind::Note && look.empty {
            return Some(format!("{}.empty", self.base));
        }
        self.take(look.kind)
    }
}

/// Остаток ключа текста пустого списка после ключа строки.
pub(super) const EMPTY_HINT: &str = ".hint";

#[cfg(test)]
mod tests {
    use super::super::model::TreeRowAction;
    use super::super::row_layout::{Size, TreeRowInput, TreeStyle, row_plan};
    use super::*;

    fn action(id: &str, icon: Option<&str>, pinned: bool) -> TreeRowAction {
        TreeRowAction {
            id: id.to_owned(),
            icon: icon.map(str::to_owned),
            title: None,
            tip: id.to_owned(),
            pinned,
            ..TreeRowAction::default()
        }
    }

    fn input(expandable: bool, hover: bool) -> TreeRowInput {
        TreeRowInput {
            style: TreeStyle::Nav,
            expandable,
            width: 222.0,
            hover,
            text: Size::new(40.0, 16.0),
            sub: Size::new(30.0, 14.0),
            trail: Size::new(50.0, 14.0),
            ..TreeRowInput::default()
        }
    }

    fn project() -> TreeLook {
        TreeLook {
            icon: Some("folder".to_owned()),
            trail: Some("Вне списка".to_owned()),
            actions: vec![
                action("quick", Some("minus"), false),
                action("more", Some("more"), false),
            ],
            ..TreeLook::default()
        }
    }

    fn suffixes(parts: &[TreePart]) -> Vec<(&'static str, String, String)> {
        parts
            .iter()
            .map(|part| (part.class(), part.id_suffix(), part.key_suffix()))
            .collect()
    }

    fn part(class: &'static str, id: &str, key: &str) -> (&'static str, String, String) {
        (class, id.to_owned(), key.to_owned())
    }

    #[test]
    fn project_row_at_rest_shows_chevron_icon_title_and_mark() {
        let look = project();
        let plan = row_plan(&look, &input(true, false), &[]);
        let parts = row_parts(&look, &plan, false);
        assert_eq!(
            suffixes(&parts),
            [
                part("TreeChevron", ".chevron", ".chevron"),
                part("TreeIcon", ".icon", ".icon"),
                part("TreeTitle", ".title", ".title"),
                part("TreeMark", ".mark", ".mark"),
            ]
        );
        assert_eq!(parts[0], TreePart::Chevron { icon: "chevR" });
        assert_eq!(
            parts[1],
            TreePart::Icon {
                name: "folder".to_owned()
            }
        );
        // Значок треугольника — по раскрытию узла.
        assert_eq!(
            row_parts(&look, &plan, true)[0],
            TreePart::Chevron { icon: "chevD" }
        );
    }

    #[test]
    fn hovered_row_adds_its_buttons_named_by_action_and_keyed_by_place() {
        let look = project();
        let plan = row_plan(&look, &input(true, true), &[]);
        let parts = row_parts(&look, &plan, true);
        assert_eq!(
            suffixes(&parts)[4..],
            [
                part("TreeAction", ".action.quick", ".action.1"),
                part("TreeAction", ".action.more", ".action.2"),
            ]
        );
        assert_eq!(
            parts[5],
            TreePart::Action {
                index: 1,
                id: "more".to_owned(),
                icon: "more".to_owned(),
            }
        );
    }

    #[test]
    fn button_number_is_its_place_in_the_look_not_among_the_shown() {
        // Закреплена только вторая кнопка: в покое показана она одна и остаётся второй.
        let look = TreeLook {
            actions: vec![
                action("quick", Some("minus"), false),
                action("more", Some("more"), true),
            ],
            ..TreeLook::default()
        };
        let plan = row_plan(&look, &input(false, false), &[]);
        assert_eq!(
            suffixes(&row_parts(&look, &plan, false)),
            [
                part("TreeTitle", ".title", ".title"),
                part("TreeAction", ".action.more", ".action.2"),
            ]
        );
        // Кнопка без значка в строке скрыта и узла не даёт, счёт остальных не сдвигает.
        let look = TreeLook {
            actions: vec![
                action("text", None, true),
                action("more", Some("more"), true),
            ],
            ..TreeLook::default()
        };
        let plan = row_plan(&look, &input(false, false), &[]);
        assert_eq!(
            suffixes(&row_parts(&look, &plan, false)),
            [
                part("TreeTitle", ".title", ".title"),
                part("TreeAction", ".action.more", ".action.2"),
            ]
        );
    }

    #[test]
    fn leaf_without_additions_is_its_title_alone() {
        let look = TreeLook::default();
        let plan = row_plan(&look, &input(false, true), &[]);
        assert_eq!(
            suffixes(&row_parts(&look, &plan, false)),
            [part("TreeTitle", ".title", ".title")]
        );
    }

    #[test]
    fn section_shows_title_detail_and_pinned_buttons() {
        let look = TreeLook {
            kind: TreeRowKind::Section,
            sub: Some("4 из 45".to_owned()),
            // Значок, отметка и треугольник у заголовка не рисуются, даже если заданы.
            icon: Some("folder".to_owned()),
            trail: Some("метка".to_owned()),
            chevron: true,
            actions: vec![action("add", Some("plus"), true)],
            ..TreeLook::default()
        };
        let plan = row_plan(&look, &input(true, false), &[]);
        assert_eq!(
            suffixes(&row_parts(&look, &plan, false)),
            [
                part("TreeTitle", ".title", ".title"),
                part("TreeDetail", ".detail", ".detail"),
                part("TreeAction", ".action.add", ".action.1"),
            ]
        );
        let bare = TreeLook {
            kind: TreeRowKind::Section,
            ..TreeLook::default()
        };
        let plan = row_plan(&bare, &input(false, false), &[]);
        assert_eq!(
            suffixes(&row_parts(&bare, &plan, false)),
            [part("TreeTitle", ".title", ".title")]
        );
    }

    #[test]
    fn note_has_no_parts() {
        let look = TreeLook {
            kind: TreeRowKind::Note,
            actions: vec![action("add", Some("plus"), true)],
            ..TreeLook::default()
        };
        let plan = row_plan(&look, &input(false, true), &[]);
        assert_eq!(row_parts(&look, &plan, false), []);
    }

    #[test]
    fn band_fill_prefers_the_route_record_and_paints_only_items_under_the_pointer() {
        use TreeRowKind::{Item, Note, Section};
        assert_eq!(band_fill(Item, true, false), Some(BandFill::Selection));
        assert_eq!(band_fill(Item, true, true), Some(BandFill::Selection));
        assert_eq!(band_fill(Item, false, true), Some(BandFill::Hover));
        assert_eq!(band_fill(Item, false, false), None);
        assert_eq!(band_fill(Section, false, true), None);
        assert_eq!(band_fill(Note, false, true), None);
        // Прежнее правило вида строки: признак записи маршрута красит строку любого вида.
        assert_eq!(band_fill(Section, true, false), Some(BandFill::Selection));
    }

    #[test]
    fn keys_count_rows_and_sections_apart_and_skip_notes() {
        let mut keys = TreeKeys::new("zone.left.part.1.body");
        let taken: Vec<Option<String>> = [
            TreeRowKind::Section,
            TreeRowKind::Item,
            TreeRowKind::Item,
            TreeRowKind::Note,
            TreeRowKind::Section,
            TreeRowKind::Item,
        ]
        .into_iter()
        .map(|kind| keys.take(kind))
        .collect();
        let key = |text: &str| Some(text.to_owned());
        assert_eq!(
            taken,
            [
                key("zone.left.part.1.body.section.1"),
                key("zone.left.part.1.body.row.1"),
                key("zone.left.part.1.body.row.2"),
                None,
                key("zone.left.part.1.body.section.2"),
                key("zone.left.part.1.body.row.3"),
            ]
        );
        assert_eq!(keys.query(), "zone.left.part.1.body.query");
    }

    #[test]
    fn continued_tree_continues_the_numbers() {
        // Верхнее дерево тела, затем нижнее: один счёт на оба.
        let mut keys = TreeKeys::new("zone.right.part.2.body");
        for kind in [TreeRowKind::Section, TreeRowKind::Item] {
            keys.take(kind);
        }
        assert_eq!(
            keys.take(TreeRowKind::Section).as_deref(),
            Some("zone.right.part.2.body.section.2")
        );
        assert_eq!(
            keys.take(TreeRowKind::Item).as_deref(),
            Some("zone.right.part.2.body.row.2")
        );
    }

    #[test]
    fn part_keys_follow_the_templates_of_the_body_list() {
        // Те же ключи шаблонами `shellio-conformance` (`keys.rs`,
        // `body_list_keys_are_sections_rows_and_the_left_query`).
        let mut keys = TreeKeys::new("zone.left.part.1.body");
        let section = keys.take(TreeRowKind::Section).unwrap();
        let row = keys.take(TreeRowKind::Item).unwrap();
        let look = project();
        let plan = row_plan(&look, &input(true, true), &[]);
        let built: Vec<String> = row_parts(&look, &plan, true)
            .iter()
            .map(|part| format!("{row}{}", part.key_suffix()))
            .collect();
        assert_eq!(
            built,
            [
                "zone.left.part.1.body.row.1.chevron",
                "zone.left.part.1.body.row.1.icon",
                "zone.left.part.1.body.row.1.title",
                "zone.left.part.1.body.row.1.mark",
                "zone.left.part.1.body.row.1.action.1",
                "zone.left.part.1.body.row.1.action.2",
            ]
        );
        assert_eq!(
            format!("{row}.action.2{ACTION_ICON}"),
            "zone.left.part.1.body.row.1.action.2.icon"
        );
        assert_eq!(
            format!("{section}{}", TreePart::Detail.key_suffix()),
            "zone.left.part.1.body.section.1.detail"
        );
    }

    #[test]
    fn query_chip_is_its_icon_label_and_clear_mark_under_the_query_key() {
        // Те же ключи шаблонами `shellio-conformance`: `body.query` с `.icon`, `.label`, `.clear`.
        let look = TreeLook {
            kind: TreeRowKind::Query,
            actions: vec![action("clear", Some("close"), true)],
            ..TreeLook::default()
        };
        let plan = row_plan(&look, &input(false, false), &[]);
        let parts = row_parts(&look, &plan, false);
        assert_eq!(
            suffixes(&parts),
            [
                part("TreeIcon", ".icon", ".icon"),
                part("TreeLabel", ".label", ".label"),
                part("TreeClear", ".clear", ".clear"),
            ]
        );
        assert_eq!(
            parts[0],
            TreePart::Icon {
                name: "filter".to_owned()
            }
        );
        // Плашка получает ключ запроса и в счёт строк и разделов не входит.
        let mut keys = TreeKeys::new("zone.left.part.1.body");
        assert_eq!(
            keys.take(TreeRowKind::Query).as_deref(),
            Some("zone.left.part.1.body.query")
        );
        assert_eq!(
            keys.take(TreeRowKind::Item).as_deref(),
            Some("zone.left.part.1.body.row.1")
        );
        assert_eq!(
            keys.take(TreeRowKind::Section).as_deref(),
            Some("zone.left.part.1.body.section.1")
        );
        // Без действия знака сброса нет.
        let bare = TreeLook {
            kind: TreeRowKind::Query,
            ..TreeLook::default()
        };
        let plan = row_plan(&bare, &input(false, false), &[]);
        assert_eq!(row_parts(&bare, &plan, false).len(), 2);
        // Под указателем плашка красится, как строка; признак записи маршрута её не красит.
        assert_eq!(
            band_fill(TreeRowKind::Query, false, true),
            Some(BandFill::Hover)
        );
        assert_eq!(band_fill(TreeRowKind::Query, true, false), None);
    }

    #[test]
    fn flags_are_the_mark_of_the_row() {
        use super::super::model::TreeFlag;
        let look = TreeLook {
            flags: vec![TreeFlag::Waiting, TreeFlag::Failed],
            ..TreeLook::default()
        };
        let plan = row_plan(&look, &input(false, false), &[]);
        assert_eq!(
            suffixes(&row_parts(&look, &plan, false)),
            [
                part("TreeTitle", ".title", ".title"),
                part("TreeMark", ".mark", ".mark"),
            ]
        );
    }

    #[test]
    fn edit_row_is_its_icon_and_the_name_field_under_the_row_key() {
        // Тот же ключ шаблоном `shellio-conformance`: `body.row.{n}.input`.
        let look = TreeLook {
            edit: Some("Имя проекта".to_owned()),
            chevron: true,
            ..project()
        };
        let plan = row_plan(&look, &input(true, true), &[]);
        assert_eq!(
            suffixes(&row_parts(&look, &plan, true)),
            [
                part("TreeIcon", ".icon", ".icon"),
                part("TextField", ".input", ".input"),
            ]
        );
        // Строка с полем остаётся строкой списка: номера строк ниже не сдвигаются.
        let mut keys = TreeKeys::new("zone.left.part.1.body");
        assert_eq!(
            keys.take(look.kind).as_deref(),
            Some("zone.left.part.1.body.row.1")
        );
    }

    #[test]
    fn empty_list_note_takes_the_empty_key_and_other_notes_none() {
        let mut keys = TreeKeys::new("zone.left.part.1.body");
        let note = |empty: bool| TreeLook {
            kind: TreeRowKind::Note,
            empty,
            ..TreeLook::default()
        };
        let item = TreeLook::default();
        assert_eq!(
            keys.take_row(&item).as_deref(),
            Some("zone.left.part.1.body.row.1")
        );
        assert_eq!(
            keys.take_row(&note(true)).as_deref(),
            Some("zone.left.part.1.body.empty")
        );
        assert_eq!(keys.take_row(&note(false)), None);
        assert_eq!(
            keys.take_row(&item).as_deref(),
            Some("zone.left.part.1.body.row.2"),
            "пустой список номеров не берёт"
        );
        // Ключи частей — шаблоны таблицы `shellio-conformance`: `body.empty.hint`,
        // `body.empty.action.{n}.label` и `.key`.
        assert_eq!(EMPTY_HINT, ".hint");
    }
}
