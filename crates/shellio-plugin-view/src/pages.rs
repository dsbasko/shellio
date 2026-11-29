//! Читатель страниц каталога воркспейса (ADR-0008, «Уточнено в P1.7 (планирование): навигатор»,
//! «Проекции `ViewCtx`»): вид называет раздел, порядок, запрос и смещение, воркспейс подставляет
//! хост в момент вызова. Читатель к панели не привязан: ту же ручку хост даёт виду без панели.

use std::fmt;
use std::rc::Rc;

use shellio_plugin_api::{CatalogPage, PageRequest, Refusal};

/// Исход чтения на главном потоке: страница или отказ. Хост зовёт его по разу на каждое чтение
/// живого вида и никогда — изнутри [`PageReader::read`]. Ответы приходят в порядке ядра, а не
/// вызовов: страница несёт свой запрос и ревизию, вид оставляет страницу текущего запроса
/// большей ревизии ([`CatalogPage::older_than`]).
pub type PageDone = Box<dyn FnOnce(Result<CatalogPage, Refusal>)>;

/// Читатель страниц каталога. Чтение не ждёт ядра.
#[derive(Clone)]
pub struct PageReader {
    read: Rc<dyn Fn(PageRequest, PageDone)>,
}

impl PageReader {
    /// Читатель хоста: `read` получает запрос страницы и исход на главном потоке.
    pub fn new(read: impl Fn(PageRequest, PageDone) + 'static) -> Self {
        Self {
            read: Rc::new(read),
        }
    }

    pub fn read(&self, request: PageRequest, done: PageDone) {
        (self.read)(request, done);
    }
}

impl fmt::Debug for PageReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PageReader").finish_non_exhaustive()
    }
}
