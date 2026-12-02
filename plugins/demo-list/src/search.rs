//! Провайдер поиска «Демо: список» (ADR-0008, «Уточнено в P1.7 (планирование): навигатор»,
//! «Провайдер поиска»): строки списка в новой группе «Демо». Выбор строки открывает панель
//! плагина на этой строке.

use serde_json::json;
use shellio_plugin_api::{
    GroupSpec, SearchAction, SearchCtx, SearchGroup, SearchItem, SearchProvider,
};

use crate::model::{ITEMS, MANIFEST};

/// Новая группа демо-плагина.
pub const GROUP: GroupSpec = GroupSpec {
    id: "demo",
    title: "Демо",
};

/// Провайдер строк списка: данные фиксированы и от проекций не зависят.
#[derive(Clone, Copy, Debug, Default)]
pub struct DemoSearch;

impl SearchProvider for DemoSearch {
    fn groups(&self) -> &'static [GroupSpec] {
        &[GROUP]
    }

    fn snapshot(&self, _ctx: &SearchCtx<'_>) -> Vec<SearchItem> {
        ITEMS
            .iter()
            .map(|item| SearchItem {
                group: SearchGroup::New(GROUP.id),
                id: item.key.to_owned(),
                title: item.title.to_owned(),
                detail: MANIFEST.title.to_owned(),
                icon: MANIFEST.icon.to_owned(),
                action: SearchAction::OpenPanel {
                    plugin: MANIFEST.id.to_owned(),
                    args: Some(json!({ "key": item.key })),
                },
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use shellio_plugin_api::{Projections, Registry};

    use super::*;
    use crate::model::Model;

    #[test]
    fn rows_open_the_list_on_their_key_in_the_demo_group() {
        let registry = Registry::build(vec![crate::entry()]).unwrap();
        assert_eq!(registry.search_groups(), [GROUP]);
        let projections = Projections::default();
        let results = registry.search(&SearchCtx::new(&projections));
        assert!(results.rejected.is_empty());
        assert_eq!(results.sections.len(), 1);
        let demo = results.section("demo").unwrap();
        assert_eq!(demo.title, "Демо");
        assert_eq!(demo.rows.len(), ITEMS.len());
        let row = results.row("demo-list:c").unwrap();
        assert_eq!(row.title, "Гамма");
        assert_eq!(row.detail, "Демо: список");
        assert_eq!(row.icon, "list");
        let SearchAction::OpenPanel { plugin, args } = &row.action else {
            panic!("строка демо открывает панель: {:?}", row.action);
        };
        assert_eq!(plugin, "demo-list");
        // Контекст строки принимает модель плагина: панель открывается на этой строке.
        let model = shellio_plugin_api::DynModel::new(Model);
        let state = model.init(args.clone()).unwrap();
        assert!(state.contains(r#""key":"c""#), "{state}");
    }
}
