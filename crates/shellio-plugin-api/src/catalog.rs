//! Страница каталога проектов для вида плагина (ADR-0008, «Уточнено в P1.7 (планирование):
//! навигатор», «Проекции `ViewCtx`»). В отличие от дерева и сводки хост её в вид не вталкивает:
//! вид запрашивает страницу сам с разделом, порядком, запросом и смещением, воркспейс подставляет
//! хост. Раздел, порядок и ранжирование запроса применяет ядро ко всей выборке, вид получает
//! готовые строки.
//!
//! Типы собственные: `shellio-plugin-api` от ядра не зависит, id идут строкой проводной формы.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Наибольший размер страницы: предел `query.catalog`.
pub const PAGE_LIMIT: u32 = 100;

/// Раздел каталога; проводная форма — как у `query.catalog`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageSection {
    /// Все зарегистрированные, без убранных.
    All,
    /// Участники списка.
    Listed,
    /// Убранные.
    Removed,
}

/// С чем показать каталог `projects.manage` (`S.open('projects')` прототипа с `tab` и `filter`):
/// раздел и текст фильтра, пустой снимает фильтр. Выбор строк снимается. Без контекста каталог
/// показывается с прежним просмотром.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogContext {
    #[serde(default = "all_section")]
    pub section: PageSection,
    #[serde(default)]
    pub query: String,
}

const fn all_section() -> PageSection {
    PageSection::All
}

impl CatalogContext {
    /// Контекст из `args` намерения `projects.manage`: пустой объект — контекста нет, запрос без
    /// раздела — раздел «Все». Чужое поле и не объект — ошибка разбора.
    pub fn from_args(args: &Value) -> Result<Option<Self>, serde_json::Error> {
        if args.as_object().is_some_and(serde_json::Map::is_empty) {
            return Ok(None);
        }
        Self::deserialize(args).map(Some)
    }

    /// `args` намерения `projects.manage` с этим контекстом.
    #[must_use]
    pub fn args(&self) -> Value {
        serde_json::json!({ "section": self.section, "query": self.query })
    }
}

/// Порядок каталога.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PageOrder {
    /// По имени.
    Name,
    /// По последнему открытию, затем по имени.
    Opened,
    /// Как навигатор: участники списка по позиции, затем остальные по имени.
    List,
    /// Как выбор проектов: участники списка, затем открывавшиеся, затем остальные по имени.
    Picker,
}

/// Какие проекты запрос оставляет в выборке. Ранжирует оба правила балл проекта.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PageMatch {
    /// Подстрока без учёта регистра в имени или пути корня.
    #[default]
    Substring,
    /// Балл проекта больше нуля: кроме подстроки входит имя, в котором знаки запроса идут по
    /// порядку с пропусками.
    Score,
}

/// Какую страницу каталога своего воркспейса просит вид.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PageRequest {
    pub section: PageSection,
    pub order: PageOrder,
    /// Запрос поиска: с ним ядро ранжирует выборку по совпадению.
    pub query: Option<String>,
    /// Правило отбора по запросу; без запроса не действует.
    pub matching: PageMatch,
    pub offset: u32,
    /// Размер страницы, `1..=PAGE_LIMIT`.
    pub limit: u32,
}

/// Страница каталога на ревизии ядра.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogPage {
    /// Ревизия ядра, на которой прочитана страница.
    pub revision: u64,
    /// Воркспейс страницы: его подставил хост.
    pub workspace: String,
    /// Запрос, на который отвечает страница: вид отличает по нему ответ на прежний запрос.
    pub request: PageRequest,
    pub rows: Vec<CatalogLine>,
    pub totals: PageTotals,
}

impl CatalogPage {
    /// Страница устарела: каталог воркспейса менялся после её чтения. `catalog` — ревизия каталога
    /// проекций ([`crate::Projections::catalog`]). Страница, прочитанная на этой ревизии или позже,
    /// изменение уже видела.
    #[must_use]
    pub fn is_stale(&self, catalog: u64) -> bool {
        self.revision < catalog
    }

    /// Ответ `other` на тот же запрос новее этой страницы. Чтения идут вне главного потока, и
    /// ответ раннего может прийти после ответа позднего: вид оставляет страницу большей ревизии.
    #[must_use]
    pub fn older_than(&self, other: &Self) -> bool {
        self.revision < other.revision
    }
}

/// Строка каталога.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogLine {
    pub id: String,
    pub title: String,
    /// Пути корней по порядку `query.catalog`.
    pub roots: Vec<PathBuf>,
    /// Живой участник списка.
    pub listed: bool,
    /// Позиция в списке; убранный её сохраняет.
    pub position: Option<u32>,
    pub removed: bool,
    /// Время последнего открытия в миллисекундах эпохи Unix.
    pub last_opened_at: Option<i64>,
    /// Число рабочих областей.
    pub workbenches: u32,
}

/// Итоги каталога воркспейса: счётчики разделов и размер выборки.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageTotals {
    /// Живые участники списка.
    pub listed: u32,
    /// Зарегистрированные, без убранных.
    pub registered: u32,
    pub removed: u32,
    /// Совпавшие с разделом и запросом до страницы.
    pub found: u32,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Пустые `args` — без контекста; запрос без раздела — «Все»; раздел без запроса снимает
    /// фильтр; чужое поле и неизвестный раздел — ошибка; `args` контекста читаются обратно.
    #[test]
    fn catalog_context_reads_the_args_of_projects_manage() {
        assert_eq!(CatalogContext::from_args(&json!({})).unwrap(), None);
        let all = CatalogContext::from_args(&json!({"query": "pay"})).unwrap();
        assert_eq!(
            all,
            Some(CatalogContext {
                section: PageSection::All,
                query: "pay".to_owned(),
            })
        );
        let removed = CatalogContext::from_args(&json!({"section": "removed"}))
            .unwrap()
            .unwrap();
        assert_eq!(removed.section, PageSection::Removed);
        assert_eq!(removed.query, "");
        assert!(CatalogContext::from_args(&json!({"tab": "all"})).is_err());
        assert!(CatalogContext::from_args(&json!({"section": "trash"})).is_err());
        assert!(CatalogContext::from_args(&json!("all")).is_err());
        assert_eq!(
            CatalogContext::from_args(&removed.args()).unwrap(),
            Some(removed)
        );
    }

    fn page(revision: u64) -> CatalogPage {
        CatalogPage {
            revision,
            workspace: "w".to_owned(),
            request: PageRequest {
                section: PageSection::All,
                order: PageOrder::Name,
                query: None,
                matching: PageMatch::Substring,
                offset: 0,
                limit: PAGE_LIMIT,
            },
            rows: Vec::new(),
            totals: PageTotals::default(),
        }
    }

    #[test]
    fn page_read_before_the_catalog_revision_is_stale() {
        assert!(page(4).is_stale(5));
        // Чтение на ревизии изменения или позже его уже видело.
        assert!(!page(5).is_stale(5));
        assert!(!page(7).is_stale(5));
    }

    #[test]
    fn answer_of_an_earlier_read_does_not_replace_a_later_one() {
        assert!(page(4).older_than(&page(5)));
        assert!(!page(5).older_than(&page(4)));
        assert!(!page(5).older_than(&page(5)));
    }
}
