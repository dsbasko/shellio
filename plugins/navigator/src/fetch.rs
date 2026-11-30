//! Источник выдачи фильтра: страницы каталога воркспейса с запросом собираются в [`Hits`].
//! Раздела «вне списка» у каталога нет, поэтому читаются два раздела: участники списка и все
//! зарегистрированные; проекты вне списка — строки второго без участников, а их число — разность
//! размеров выборок. Отбирает и ранжирует ядро по баллу проекта ([`PageMatch::Score`]): фильтр
//! несёт и нечёткие совпадения имени. Оба раздела читаются одним правилом, иначе разность
//! размеров выборок не число проектов вне списка. Порядок строк здесь только сохраняется.

use shellio_plugin_api::{CatalogPage, PAGE_LIMIT, PageMatch, PageOrder, PageRequest, PageSection};

use crate::screen::{TallyWanted, Wanted};
use crate::tree::{FILTER_LIMIT, Hits, Tally};

fn request(query: &str, section: PageSection, offset: u32) -> PageRequest {
    PageRequest {
        section,
        order: PageOrder::List,
        query: Some(query.to_owned()),
        matching: PageMatch::Score,
        offset,
        limit: PAGE_LIMIT,
    }
}

fn count(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

/// Что делать после страницы.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Страница не из этого чтения или раздел ещё ждёт другую: делать нечего.
    Wait,
    /// Прочитать следующую страницу раздела.
    Read(PageRequest),
    /// Оба раздела прочитаны.
    Done(Hits),
}

/// Чтение выдачи одного запроса на одной ревизии каталога.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetch {
    wanted: Wanted,
    listed: Vec<String>,
    /// Размер выборки участников списка. `Some` — раздел дочитан.
    listed_found: Option<u32>,
    outside: Vec<String>,
    /// Прочитано строк раздела «Все».
    all_read: u32,
    /// Размер выборки раздела «Все». `Some` — раздел дочитан или предел строк вне списка набран.
    all_found: Option<u32>,
    /// Наименьшая ревизия прочитанных страниц: выдача из страниц разных ревизий не новее старшей
    /// из них, и каталог, менявшийся между ними, её не примет.
    revision: Option<u64>,
}

impl Fetch {
    /// Начало чтения: первые страницы обоих разделов.
    #[must_use]
    pub fn start(wanted: Wanted) -> (Self, [PageRequest; 2]) {
        let first = [
            request(&wanted.query, PageSection::Listed, 0),
            request(&wanted.query, PageSection::All, 0),
        ];
        let fetch = Self {
            wanted,
            listed: Vec::new(),
            listed_found: None,
            outside: Vec::new(),
            all_read: 0,
            all_found: None,
            revision: None,
        };
        (fetch, first)
    }

    #[must_use]
    pub fn wanted(&self) -> &Wanted {
        &self.wanted
    }

    /// Страница каталога. Участники списка читаются до конца выборки, раздел «Все» — пока не
    /// набрано [`FILTER_LIMIT`] проектов вне списка или выборка не кончилась.
    pub fn page(&mut self, page: &CatalogPage) -> Step {
        if page.request.query.as_deref() != Some(self.wanted.query.as_str()) {
            return Step::Wait;
        }
        let next = match page.request.section {
            PageSection::Listed => {
                if self.listed_found.is_some() || page.request.offset != count(self.listed.len()) {
                    return Step::Wait;
                }
                self.listed
                    .extend(page.rows.iter().map(|line| line.id.clone()));
                if page.rows.is_empty() || count(self.listed.len()) >= page.totals.found {
                    self.listed_found = Some(page.totals.found);
                    None
                } else {
                    Some(request(
                        &self.wanted.query,
                        PageSection::Listed,
                        count(self.listed.len()),
                    ))
                }
            }
            PageSection::All => {
                if self.all_found.is_some() || page.request.offset != self.all_read {
                    return Step::Wait;
                }
                let room = FILTER_LIMIT.saturating_sub(self.outside.len());
                self.outside.extend(
                    page.rows
                        .iter()
                        .filter(|line| !line.listed)
                        .take(room)
                        .map(|line| line.id.clone()),
                );
                self.all_read = self.all_read.saturating_add(count(page.rows.len()));
                if page.rows.is_empty()
                    || self.all_read >= page.totals.found
                    || self.outside.len() >= FILTER_LIMIT
                {
                    self.all_found = Some(page.totals.found);
                    None
                } else {
                    Some(request(&self.wanted.query, PageSection::All, self.all_read))
                }
            }
            PageSection::Removed => return Step::Wait,
        };
        self.revision = Some(
            self.revision
                .map_or(page.revision, |held| held.min(page.revision)),
        );
        if let Some(next) = next {
            return Step::Read(next);
        }
        match (self.listed_found, self.all_found, self.revision) {
            (Some(listed), Some(all), Some(revision)) => Step::Done(Hits {
                query: self.wanted.query.clone(),
                revision,
                listed: self.listed.clone(),
                outside: self.outside.clone(),
                outside_total: all.saturating_sub(listed),
            }),
            _ => Step::Wait,
        }
    }
}

/// Ответ читателя на страницу или отказ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Idle,
    /// Следующая страница того же чтения.
    Read(PageRequest),
    /// Готовая выдача для экрана.
    Hits(Hits),
}

/// Читатель выдачи одного тела. Чтения помечены поколением: два чтения одного запроса на разных
/// ревизиях каталога шлют одинаковые страницы, и опоздавший ответ брошенного чтения новое не
/// дополняет.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reader {
    generation: u64,
    fetch: Option<Fetch>,
}

impl Reader {
    /// Сверка с тем, чего ждёт экран. Новое ожидание бросает прежнее чтение и начинает своё:
    /// ответ — его поколение и первые страницы. То же ожидание чтений не даёт, в том числе когда
    /// его чтение кончилось выдачей, которую экран не принял. Без ожидания чтение бросается.
    pub fn want(&mut self, wanted: Option<Wanted>) -> Option<(u64, [PageRequest; 2])> {
        let Some(wanted) = wanted else {
            self.fetch = None;
            return None;
        };
        if self.fetch.as_ref().map(Fetch::wanted) == Some(&wanted) {
            return None;
        }
        let (fetch, first) = Fetch::start(wanted);
        self.fetch = Some(fetch);
        self.generation = self.generation.wrapping_add(1);
        Some((self.generation, first))
    }

    /// Исход чтения поколения `generation`: страница или отказ (`None`). Отказ бросает чтение:
    /// следующая сверка с тем же ожиданием начнёт его заново.
    pub fn answer(&mut self, generation: u64, page: Option<&CatalogPage>) -> Answer {
        if generation != self.generation {
            return Answer::Idle;
        }
        let Some(page) = page else {
            self.fetch = None;
            return Answer::Idle;
        };
        match self.fetch.as_mut().map(|fetch| fetch.page(page)) {
            Some(Step::Read(request)) => Answer::Read(request),
            Some(Step::Done(hits)) => Answer::Hits(hits),
            Some(Step::Wait) | None => Answer::Idle,
        }
    }
}

/// Страница, по итогам которой читается число убранных: итоги каталога от раздела, запроса и
/// размера страницы не зависят, поэтому берётся одна строка раздела «Убранные».
fn tally_request() -> PageRequest {
    PageRequest {
        section: PageSection::Removed,
        order: PageOrder::Name,
        query: None,
        matching: PageMatch::Substring,
        offset: 0,
        limit: 1,
    }
}

/// Читатель числа убранных проектов одного тела: одна страница на ожидание. Чтения помечены
/// поколением, как у [`Reader`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TallyReader {
    generation: u64,
    asked: Option<TallyWanted>,
}

impl TallyReader {
    /// Сверка с тем, чего ждёт экран. Новое ожидание — его поколение и страница. То же ожидание
    /// второй раз не читается, в том числе когда экран его число не принял. Без ожидания чтение
    /// бросается.
    pub fn want(&mut self, wanted: Option<TallyWanted>) -> Option<(u64, PageRequest)> {
        if self.asked == wanted {
            return None;
        }
        self.asked = wanted;
        self.asked.as_ref()?;
        self.generation = self.generation.wrapping_add(1);
        Some((self.generation, tally_request()))
    }

    /// Исход чтения поколения `generation`: страница или отказ (`None`). Отказ бросает чтение:
    /// следующая сверка с тем же ожиданием начнёт его заново.
    pub fn answer(&mut self, generation: u64, page: Option<&CatalogPage>) -> Option<Tally> {
        if generation != self.generation {
            return None;
        }
        let Some(page) = page else {
            self.asked = None;
            return None;
        };
        self.asked.as_ref()?;
        (page.request == tally_request()).then(|| Tally {
            workspace: page.workspace.clone(),
            removed: page.totals.removed,
            revision: page.revision,
        })
    }
}

#[cfg(test)]
mod tests {
    use shellio_plugin_api::{CatalogLine, PageTotals, ProjectNode, Projections};
    use shellio_plugin_view::ViewIntent;

    use super::*;
    use crate::lists::Lists;
    use crate::outline::node_id;
    use crate::screen::Screen;

    fn wanted(query: &str, catalog: u64) -> Wanted {
        Wanted {
            query: query.to_owned(),
            catalog,
        }
    }

    fn line(id: &str, listed: bool) -> CatalogLine {
        CatalogLine {
            id: id.to_owned(),
            title: id.to_uppercase(),
            roots: Vec::new(),
            listed,
            position: None,
            removed: false,
            last_opened_at: None,
            workbenches: 0,
        }
    }

    fn page(
        request: &PageRequest,
        revision: u64,
        rows: Vec<CatalogLine>,
        found: u32,
    ) -> CatalogPage {
        CatalogPage {
            revision,
            workspace: "w".to_owned(),
            request: request.clone(),
            rows,
            totals: PageTotals {
                found,
                ..PageTotals::default()
            },
        }
    }

    fn outside_lines(from: usize, to: usize) -> Vec<CatalogLine> {
        (from..to).map(|n| line(&format!("o{n}"), false)).collect()
    }

    #[test]
    fn two_sections_make_the_hits_in_the_order_of_the_core() {
        let (mut fetch, [listed, all]) = Fetch::start(wanted("pay", 5));
        assert_eq!(listed.section, PageSection::Listed);
        assert_eq!(all.section, PageSection::All);
        assert_eq!(listed.query.as_deref(), Some("pay"));
        assert_eq!((listed.offset, listed.limit), (0, PAGE_LIMIT));
        // Оба раздела отбирает одно правило — балл: нечёткие совпадения входят в выдачу.
        assert_eq!(
            (listed.matching, all.matching),
            (PageMatch::Score, PageMatch::Score)
        );

        // Раздел «Все» пришёл первым: участников списка ещё нет.
        let rows = vec![line("z", false), line("a", true), line("y", false)];
        assert_eq!(fetch.page(&page(&all, 7, rows, 3)), Step::Wait);
        let done = fetch.page(&page(&listed, 6, vec![line("a", true)], 1));
        assert_eq!(
            done,
            Step::Done(Hits {
                query: "pay".to_owned(),
                // Наименьшая ревизия страниц.
                revision: 6,
                listed: vec!["a".to_owned()],
                outside: vec!["z".to_owned(), "y".to_owned()],
                outside_total: 2,
            })
        );
    }

    #[test]
    fn all_section_is_read_by_pages_until_the_cap_of_outside_rows() {
        let (mut fetch, [listed, all]) = Fetch::start(wanted("o", 1));
        // 4 участника списка и 150 проектов вне списка: первая страница несёт 4 и 96.
        let members: Vec<CatalogLine> = (0..4).map(|n| line(&format!("m{n}"), true)).collect();
        assert_eq!(
            fetch.page(&page(&listed, 1, members.clone(), 4)),
            Step::Wait
        );
        let mut first = members;
        first.extend(outside_lines(0, 96));
        let Step::Read(second) = fetch.page(&page(&all, 1, first, 154)) else {
            panic!("нужна вторая страница");
        };
        assert_eq!((second.section, second.offset), (PageSection::All, 100));
        let Step::Done(hits) = fetch.page(&page(&second, 1, outside_lines(96, 150), 154)) else {
            panic!("выдача готова");
        };
        assert_eq!(hits.listed.len(), 4);
        assert_eq!(hits.outside.len(), FILTER_LIMIT);
        assert_eq!(hits.outside.last().map(String::as_str), Some("o99"));
        assert_eq!(hits.outside_total, 150);
    }

    #[test]
    fn listed_section_is_read_to_its_end_and_foreign_pages_are_skipped() {
        let (mut fetch, [listed, all]) = Fetch::start(wanted("m", 1));
        let members = |from: usize, to: usize| -> Vec<CatalogLine> {
            (from..to).map(|n| line(&format!("m{n}"), true)).collect()
        };
        let Step::Read(second) = fetch.page(&page(&listed, 1, members(0, 100), 120)) else {
            panic!("нужна вторая страница участников");
        };
        assert_eq!((second.section, second.offset), (PageSection::Listed, 100));
        // Повтор уже принятой страницы, страница другого запроса и раздел убранных не читаются.
        assert_eq!(
            fetch.page(&page(&listed, 1, members(0, 100), 120)),
            Step::Wait
        );
        let other = PageRequest {
            query: Some("x".to_owned()),
            ..all.clone()
        };
        assert_eq!(fetch.page(&page(&other, 1, members(0, 1), 1)), Step::Wait);
        let removed = PageRequest {
            section: PageSection::Removed,
            ..all.clone()
        };
        assert_eq!(fetch.page(&page(&removed, 1, Vec::new(), 0)), Step::Wait);

        assert_eq!(
            fetch.page(&page(&second, 1, members(100, 120), 120)),
            Step::Wait
        );
        // Пустая страница раздела кончает его и при большем размере выборки.
        let Step::Done(hits) = fetch.page(&page(&all, 1, Vec::new(), 120)) else {
            panic!("выдача готова");
        };
        assert_eq!(hits.listed.len(), 120);
        assert_eq!((hits.outside.len(), hits.outside_total), (0, 0));
    }

    #[test]
    fn reader_starts_once_per_want_and_ignores_an_abandoned_generation() {
        let mut reader = Reader::default();
        assert_eq!(reader.want(None), None);
        let Some((first, [listed, all])) = reader.want(Some(wanted("pay", 5))) else {
            panic!("чтение начато");
        };
        // То же ожидание чтений не даёт.
        assert_eq!(reader.want(Some(wanted("pay", 5))), None);

        // Каталог сменился: тот же запрос читается заново теми же страницами.
        let Some((second, [listed_again, _])) = reader.want(Some(wanted("pay", 6))) else {
            panic!("чтение начато заново");
        };
        assert_ne!(first, second);
        assert_eq!(listed, listed_again);
        // Опоздавшие ответы брошенного чтения новое не дополняют.
        let stale_listed = page(&listed, 5, vec![line("a", true)], 1);
        let stale_all = page(&all, 5, vec![line("a", true)], 1);
        assert_eq!(reader.answer(first, Some(&stale_listed)), Answer::Idle);
        assert_eq!(reader.answer(first, Some(&stale_all)), Answer::Idle);

        assert_eq!(
            reader.answer(second, Some(&page(&listed, 6, Vec::new(), 0))),
            Answer::Idle
        );
        let answer = reader.answer(second, Some(&page(&all, 6, vec![line("z", false)], 1)));
        let Answer::Hits(hits) = answer else {
            panic!("выдача готова: {answer:?}");
        };
        assert_eq!((hits.revision, hits.outside_total), (6, 1));
        // Экран выдачу принял и больше не ждёт: чтение брошено, тот же запрос начнётся заново.
        assert_eq!(reader.want(None), None);
        assert!(reader.want(Some(wanted("pay", 6))).is_some());
    }

    #[test]
    fn refusal_drops_the_read_and_the_same_want_starts_again() {
        let mut reader = Reader::default();
        let Some((first, _)) = reader.want(Some(wanted("pay", 5))) else {
            panic!("чтение начато");
        };
        assert_eq!(reader.answer(first, None), Answer::Idle);
        let Some((second, [listed, _])) = reader.want(Some(wanted("pay", 5))) else {
            panic!("чтение начато заново");
        };
        assert_ne!(first, second);
        // Вторая страница отказанного чтения, пришедшая после отказа, не читается.
        assert_eq!(
            reader.answer(first, Some(&page(&listed, 5, Vec::new(), 0))),
            Answer::Idle
        );
    }

    fn tally_wanted(workspace: &str, catalog: u64) -> TallyWanted {
        TallyWanted {
            workspace: workspace.to_owned(),
            catalog,
        }
    }

    fn tally_page(
        request: &PageRequest,
        workspace: &str,
        revision: u64,
        removed: u32,
    ) -> CatalogPage {
        CatalogPage {
            revision,
            workspace: workspace.to_owned(),
            request: request.clone(),
            rows: Vec::new(),
            totals: PageTotals {
                removed,
                ..PageTotals::default()
            },
        }
    }

    #[test]
    fn tally_is_one_page_per_want_and_an_abandoned_generation_is_ignored() {
        let mut reader = TallyReader::default();
        assert_eq!(reader.want(None), None);
        let Some((first, request)) = reader.want(Some(tally_wanted("w", 5))) else {
            panic!("чтение начато");
        };
        assert_eq!(
            (request.section, request.query.as_deref(), request.limit),
            (PageSection::Removed, None, 1)
        );
        // То же ожидание второй раз не читается.
        assert_eq!(reader.want(Some(tally_wanted("w", 5))), None);

        // Каталог сменился, затем сменился воркспейс на той же ревизии: каждое читается заново.
        let Some((second, _)) = reader.want(Some(tally_wanted("w", 6))) else {
            panic!("чтение начато заново");
        };
        let Some((third, again)) = reader.want(Some(tally_wanted("v", 6))) else {
            panic!("чтение другого воркспейса");
        };
        assert_eq!(request, again);
        assert!(first != second && second != third);
        // Опоздавшие ответы брошенных чтений числа не дают.
        assert_eq!(
            reader.answer(first, Some(&tally_page(&request, "w", 5, 9))),
            None
        );
        assert_eq!(
            reader.answer(second, Some(&tally_page(&request, "w", 6, 9))),
            None
        );
        // Страница другого запроса числом не считается.
        let (_, [listed, _]) = Fetch::start(wanted("pay", 6));
        assert_eq!(
            reader.answer(third, Some(&tally_page(&listed, "v", 6, 9))),
            None
        );

        assert_eq!(
            reader.answer(third, Some(&tally_page(&request, "v", 7, 2))),
            Some(Tally {
                workspace: "v".to_owned(),
                removed: 2,
                revision: 7,
            })
        );
        // Экран число принял и больше не ждёт; то же ожидание позже читается заново.
        assert_eq!(reader.want(None), None);
        assert!(reader.want(Some(tally_wanted("v", 6))).is_some());
    }

    #[test]
    fn tally_refusal_drops_the_read_and_the_same_want_starts_again() {
        let mut reader = TallyReader::default();
        let Some((first, request)) = reader.want(Some(tally_wanted("w", 5))) else {
            panic!("чтение начато");
        };
        assert_eq!(reader.answer(first, None), None);
        // Ответ, пришедший после отказа того же поколения, не читается.
        assert_eq!(
            reader.answer(first, Some(&tally_page(&request, "w", 5, 1))),
            None
        );
        let Some((second, _)) = reader.want(Some(tally_wanted("w", 5))) else {
            panic!("чтение начато заново");
        };
        assert_ne!(first, second);
    }

    #[test]
    fn tally_of_the_reader_gives_the_screen_its_link() {
        let projections = Projections {
            workspace: "w".into(),
            catalog: 5,
            ..Projections::default()
        };
        let mut lists = Lists::default();
        let mut screen = Screen::new(&mut lists, projections);
        let mut reader = TallyReader::default();
        let Some((generation, request)) = reader.want(screen.tally_wanted()) else {
            panic!("экран ждёт число убранных");
        };
        let Some(tally) = reader.answer(generation, Some(&tally_page(&request, "w", 5, 3))) else {
            panic!("число прочитано");
        };
        screen.set_tally(&mut lists, tally);
        let note = screen.tree().roots.iter().find(|node| node.id == "n:empty");
        let titles: Vec<Option<String>> = note
            .into_iter()
            .flat_map(|node| node.look.actions.iter())
            .map(|action| action.title.clone())
            .collect();
        assert_eq!(
            titles,
            [
                Some("Добавить проект".to_owned()),
                Some("Убранные в каталоге · 3".to_owned())
            ]
        );
        assert_eq!(reader.want(screen.tally_wanted()), None);
    }

    #[test]
    fn hits_of_the_reader_give_the_screen_its_outside_section() {
        let node = |id: &str, position: Option<u32>| ProjectNode {
            id: id.to_owned(),
            title: id.to_uppercase(),
            list_position: position,
            last_opened_at: None,
            roots: Vec::new(),
            workbenches: Vec::new(),
        };
        let projections = Projections {
            workspace: "w".into(),
            catalog: 5,
            projects: vec![node("a", Some(0)), node("b", Some(1)), node("z", None)],
            ..Projections::default()
        };
        let mut lists = Lists::default();
        let mut screen = Screen::new(&mut lists, projections);
        let mut reader = Reader::default();
        assert_eq!(reader.want(screen.wanted(&mut lists)), None);

        let filter = ViewIntent::Filter {
            text: " a ".to_owned(),
        };
        assert_eq!(screen.intent(&mut lists, &filter, 10), None);
        let Some((generation, [listed, all])) = reader.want(screen.wanted(&mut lists)) else {
            panic!("экран ждёт выдачу");
        };
        // Запрос идёт без краевых пробелов.
        assert_eq!(listed.query.as_deref(), Some("a"));
        assert_eq!(
            reader.answer(
                generation,
                Some(&page(&listed, 5, vec![line("a", true)], 1))
            ),
            Answer::Idle
        );
        let rows = vec![line("z", false), line("a", true)];
        let Answer::Hits(hits) = reader.answer(generation, Some(&page(&all, 5, rows, 2))) else {
            panic!("выдача готова");
        };
        screen.set_hits(&mut lists, hits);
        let shown: Vec<String> = screen.shown().iter().map(node_id).collect();
        assert_eq!(shown, ["p:a", "s:outside", "p:z"]);
        assert_eq!(reader.want(screen.wanted(&mut lists)), None);
    }
}
