//! Просмотр каталога воркспейса без UI: раздел, сортировка, фильтр, страницы `query.catalog`,
//! курсор и множественный выбор (план `navigator-panel`, «Каталог `projects`»). Раздел, порядок и
//! ранжирование запроса применяет ядро ко всей выборке: здесь строки только читаются страницами и
//! хранятся в порядке ответа.
//!
//! Чтение — автомат над страницами, как выдача фильтра навигатора: перечитывание идёт с нуля в
//! отдельный буфер и подменяет показанные строки целиком, когда набран прежний объём и найден
//! каждый выбранный проект или выборка кончилась. Догрузка в конец приклеивает страницу, а
//! показанные строки держат наименьшую ревизию своих страниц: изменение каталога после неё ловит
//! `refresh`. Страница принимается, только если её запрос совпадает с ожидаемым.

use std::collections::BTreeSet;

use serde_json::json;
use shellio_plugin_api::{
    CatalogLine, CatalogPage, Intent, PAGE_LIMIT, PageMatch, PageOrder, PageRequest, PageSection,
    PageTotals,
};

use shellio_plugin_view::ListMove;

use crate::bulk::Ask;

/// Разделы в порядке прототипа и клавиши `t`.
pub const SECTIONS: [PageSection; 3] =
    [PageSection::All, PageSection::Listed, PageSection::Removed];

/// Запас строк до конца прочитанного, с которого вид догружает следующую страницу.
pub const MORE_MARGIN: usize = PAGE_LIMIT as usize / 2;

/// Сортировка разделов «Все» и «Убранные». Сортировка по сессиям — P2.1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sort {
    #[default]
    Name,
    Opened,
}

impl Sort {
    pub const ALL: [Self; 2] = [Self::Name, Self::Opened];

    const fn order(self) -> PageOrder {
        match self {
            Self::Name => PageOrder::Name,
            Self::Opened => PageOrder::Opened,
        }
    }
}

/// Сортировка раздела «В списке»: она хранится отдельно от остальных разделов.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ListedSort {
    #[default]
    Position,
    Name,
    Opened,
}

impl ListedSort {
    pub const ALL: [Self; 3] = [Self::Position, Self::Name, Self::Opened];

    const fn order(self) -> PageOrder {
        match self {
            Self::Position => PageOrder::List,
            Self::Name => PageOrder::Name,
            Self::Opened => PageOrder::Opened,
        }
    }
}

fn next<T: Copy + PartialEq>(all: &[T], current: T) -> T {
    let at = all.iter().position(|item| *item == current).unwrap_or(0);
    all[(at + 1) % all.len()]
}

/// Что хранится по воркспейсу в UI-состоянии и переходит из Home в первую панель воркспейса.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Browse {
    pub section: PageSection,
    pub sort: Sort,
    pub listed_sort: ListedSort,
    /// Текст фильтра как его ввели.
    pub filter: String,
}

impl Default for Browse {
    /// Первое открытие: «Все» по имени, «В списке» по позиции, без фильтра.
    fn default() -> Self {
        Self {
            section: PageSection::All,
            sort: Sort::default(),
            listed_sort: ListedSort::default(),
            filter: String::new(),
        }
    }
}

impl Browse {
    /// Порядок выборки текущего раздела.
    #[must_use]
    pub fn order(&self) -> PageOrder {
        match self.section {
            PageSection::Listed => self.listed_sort.order(),
            PageSection::All | PageSection::Removed => self.sort.order(),
        }
    }

    /// Запрос поиска: фильтр без пробелов по краям, пустой — запроса нет.
    #[must_use]
    pub fn query(&self) -> Option<String> {
        let query = self.filter.trim();
        (!query.is_empty()).then(|| query.to_owned())
    }

    /// Страница выборки со смещения `offset`. Отбор — по баллу проекта, как фильтр прототипа.
    #[must_use]
    pub fn request(&self, offset: u32) -> PageRequest {
        PageRequest {
            section: self.section,
            order: self.order(),
            query: self.query(),
            matching: PageMatch::Score,
            offset,
            limit: PAGE_LIMIT,
        }
    }
}

/// Часть бокового вида: список или детали строки под курсором (`l`/`h`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Area {
    #[default]
    List,
    Detail,
}

/// Общий флажок выбора.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Check {
    Off,
    /// Выбрана часть выборки.
    Mixed,
    On,
}

/// Пустое состояние тела.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Empty {
    /// В воркспейсе нет ни одного проекта, убранные тоже нет.
    NoProjects,
    /// Выборка раздела пуста; `filtered` — её сузил фильтр.
    NoRows { filtered: bool },
}

/// Счётчики разделов.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Counts {
    pub all: u32,
    pub listed: u32,
    pub removed: u32,
}

impl Counts {
    #[must_use]
    pub const fn of(self, section: PageSection) -> u32 {
        match section {
            PageSection::All => self.all,
            PageSection::Listed => self.listed,
            PageSection::Removed => self.removed,
        }
    }
}

/// Что делать после страницы.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Страница не из ожидаемого чтения: делать нечего.
    Wait,
    /// Прочитать следующую страницу.
    Read(PageRequest),
    /// Показанные строки изменились.
    Shown,
}

/// Показанная выборка: строки с начала выборки подряд.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    rows: Vec<CatalogLine>,
    totals: PageTotals,
    revision: u64,
}

/// Перечитывание с нуля в буфер.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Reading {
    expected: PageRequest,
    rows: Vec<CatalogLine>,
    /// Наименьшая ревизия прочитанных страниц.
    revision: Option<u64>,
    /// Сколько строк набрать, если выборка не кончится раньше.
    extent: usize,
    /// После подмены выбрать всю выборку.
    select_all: bool,
}

fn count(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

/// Каталог одного воркспейса: состояние просмотра и прочитанные строки.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    browse: Browse,
    shown: Option<Shown>,
    reading: Option<Reading>,
    /// Ожидаемая догрузка в конец показанных строк.
    appending: Option<PageRequest>,
    /// Выбранные проекты. Каждый — среди показанных строк.
    selected: BTreeSet<String>,
    cursor: Option<String>,
    area: Area,
}

impl Catalog {
    /// Каталог с сохранённым просмотром воркспейса и первое чтение.
    #[must_use]
    pub fn new(browse: Browse) -> (Self, PageRequest) {
        let mut catalog = Self {
            browse,
            shown: None,
            reading: None,
            appending: None,
            selected: BTreeSet::new(),
            cursor: None,
            area: Area::List,
        };
        let first = catalog.reload(PAGE_LIMIT as usize, false);
        (catalog, first)
    }

    #[must_use]
    pub fn browse(&self) -> &Browse {
        &self.browse
    }

    #[must_use]
    pub fn area(&self) -> Area {
        self.area
    }

    /// Показанные строки; до первого ответа их нет.
    #[must_use]
    pub fn rows(&self) -> &[CatalogLine] {
        self.shown
            .as_ref()
            .map_or(&[], |shown| shown.rows.as_slice())
    }

    /// Выборка прочитана хотя бы раз.
    #[must_use]
    pub fn is_loaded(&self) -> bool {
        self.shown.is_some()
    }

    /// Размер выборки раздела и фильтра; до первого ответа неизвестен.
    #[must_use]
    pub fn found(&self) -> Option<u32> {
        self.shown.as_ref().map(|shown| shown.totals.found)
    }

    /// Счётчики разделов; до первого ответа неизвестны.
    #[must_use]
    pub fn counts(&self) -> Option<Counts> {
        self.shown.as_ref().map(|shown| Counts {
            all: shown.totals.registered,
            listed: shown.totals.listed,
            removed: shown.totals.removed,
        })
    }

    /// Пустое состояние тела. До первого ответа его нет: «не прочитано» — не «пусто».
    #[must_use]
    pub fn empty(&self) -> Option<Empty> {
        let shown = self.shown.as_ref()?;
        if shown.totals.registered == 0 && shown.totals.removed == 0 {
            Some(Empty::NoProjects)
        } else if shown.totals.found == 0 {
            Some(Empty::NoRows {
                filtered: self.browse.query().is_some(),
            })
        } else {
            None
        }
    }

    /// Ревизия показанных строк.
    #[must_use]
    pub fn revision(&self) -> Option<u64> {
        self.shown.as_ref().map(|shown| shown.revision)
    }

    /// Начинает перечитывание с нуля: прежнее чтение и догрузка забыты.
    fn reload(&mut self, extent: usize, select_all: bool) -> PageRequest {
        let expected = self.browse.request(0);
        self.appending = None;
        self.reading = Some(Reading {
            expected: expected.clone(),
            rows: Vec::new(),
            revision: None,
            extent: extent.max(PAGE_LIMIT as usize),
            select_all,
        });
        expected
    }

    /// Каталог воркспейса изменился до ревизии `catalog`: показанные строки перечитываются в
    /// прежнем объёме. Пока идёт перечитывание, нового не начинается: по его окончании вид зовёт
    /// `refresh` снова, и страницы старее изменения дают ещё одно.
    pub fn refresh(&mut self, catalog: u64) -> Option<PageRequest> {
        if self.reading.is_some() {
            return None;
        }
        let shown = self.shown.as_ref()?;
        if shown.revision >= catalog {
            return None;
        }
        let extent = shown.rows.len();
        Some(self.reload(extent, false))
    }

    /// Страница каталога.
    pub fn accept(&mut self, page: &CatalogPage) -> Step {
        if let Some(reading) = &mut self.reading {
            if page.request != reading.expected {
                return Step::Wait;
            }
            reading.rows.extend(page.rows.iter().cloned());
            reading.revision = Some(
                reading
                    .revision
                    .map_or(page.revision, |held| held.min(page.revision)),
            );
            let read = reading.rows.len();
            let ended = page.rows.is_empty() || count(read) >= page.totals.found;
            let wanted = if reading.select_all {
                false
            } else {
                read >= reading.extent
                    && self
                        .selected
                        .iter()
                        .all(|id| reading.rows.iter().any(|line| &line.id == id))
            };
            if !ended && !wanted {
                reading.expected = self.browse.request(count(read));
                return Step::Read(reading.expected.clone());
            }
            if let Some(reading) = self.reading.take() {
                self.swap(reading, page.totals);
            }
            return Step::Shown;
        }
        if self.appending.as_ref() != Some(&page.request) {
            return Step::Wait;
        }
        self.appending = None;
        let Some(shown) = &mut self.shown else {
            return Step::Wait;
        };
        // Ревизия ядра растёт и от событий вне каталога: страница новее показанных строк
        // приклеивается, а показанные строки держат наименьшую ревизию. Если каталог менялся,
        // `refresh` с ревизией каталога перечитает весь объём.
        shown.rows.extend(page.rows.iter().cloned());
        shown.totals = page.totals;
        shown.revision = shown.revision.min(page.revision);
        Step::Shown
    }

    /// Подменяет показанные строки дочитанным буфером: выбор теряет проекты вне новой выборки,
    /// курсор без своей строки встаёт на прежнее место.
    fn swap(&mut self, reading: Reading, totals: PageTotals) {
        let place = self
            .cursor
            .as_ref()
            .and_then(|id| self.rows().iter().position(|line| &line.id == id));
        let rows = reading.rows;
        self.selected
            .retain(|id| rows.iter().any(|line| &line.id == id));
        if reading.select_all {
            self.selected = rows.iter().map(|line| line.id.clone()).collect();
        }
        if let Some(id) = &self.cursor
            && !rows.iter().any(|line| &line.id == id)
        {
            self.cursor = place
                .and_then(|place| rows.get(place.min(rows.len().saturating_sub(1))))
                .map(|line| line.id.clone());
        }
        if rows.is_empty() {
            self.area = Area::List;
        }
        self.shown = Some(Shown {
            rows,
            totals,
            revision: reading.revision.unwrap_or_default(),
        });
    }

    /// Догрузка, когда вид показал строки до `visible_end`: следующая страница, если до конца
    /// прочитанного не больше [`MORE_MARGIN`] строк, выборка не кончилась и другого чтения нет.
    pub fn more(&mut self, visible_end: usize) -> Option<PageRequest> {
        if self.reading.is_some() || self.appending.is_some() {
            return None;
        }
        let shown = self.shown.as_ref()?;
        let read = shown.rows.len();
        if count(read) >= shown.totals.found || visible_end + MORE_MARGIN < read {
            return None;
        }
        let request = self.browse.request(count(read));
        self.appending = Some(request.clone());
        Some(request)
    }

    fn rebrowse(&mut self, browse: Browse) -> Option<PageRequest> {
        if browse == self.browse {
            return None;
        }
        let section = browse.section != self.browse.section;
        let reread = section
            || browse.order() != self.browse.order()
            || browse.query() != self.browse.query();
        self.browse = browse;
        if section {
            self.selected.clear();
            self.cursor = None;
            self.area = Area::List;
        }
        reread.then(|| self.reload(PAGE_LIMIT as usize, false))
    }

    /// Раздел. Смена раздела снимает выбор и курсор и возвращает список.
    pub fn set_section(&mut self, section: PageSection) -> Option<PageRequest> {
        let browse = Browse {
            section,
            ..self.browse.clone()
        };
        self.rebrowse(browse)
    }

    /// Показ с контекстом `projects.manage`: раздел и текст фильтра, выбор снимается
    /// (`c.state.sel = {}` прототипа), детали сбоку уступают списку выборки.
    pub fn reopen(&mut self, section: PageSection, filter: &str) -> Option<PageRequest> {
        self.clear_selection();
        self.area = Area::List;
        let browse = Browse {
            section,
            filter: filter.to_owned(),
            ..self.browse.clone()
        };
        self.rebrowse(browse)
    }

    /// Следующий раздел (`t`).
    pub fn next_section(&mut self) -> Option<PageRequest> {
        self.set_section(next(&SECTIONS, self.browse.section))
    }

    /// Следующая сортировка текущего раздела (`s`). Выборка та же: выбор остаётся.
    pub fn next_sort(&mut self) -> Option<PageRequest> {
        let mut browse = self.browse.clone();
        match browse.section {
            PageSection::Listed => browse.listed_sort = next(&ListedSort::ALL, browse.listed_sort),
            PageSection::All | PageSection::Removed => browse.sort = next(&Sort::ALL, browse.sort),
        }
        self.rebrowse(browse)
    }

    /// Текст строки фильтра хоста. Выбор теряет проекты вне новой выборки.
    pub fn set_filter(&mut self, text: &str) -> Option<PageRequest> {
        let browse = Browse {
            filter: text.to_owned(),
            ..self.browse.clone()
        };
        self.rebrowse(browse)
    }

    /// Строка под курсором: строка проекта курсора, иначе первая.
    #[must_use]
    pub fn cursor_row(&self) -> Option<&CatalogLine> {
        let rows = self.rows();
        self.cursor
            .as_ref()
            .and_then(|id| rows.iter().find(|line| &line.id == id))
            .or_else(|| rows.first())
    }

    fn cursor_place(&self) -> Option<usize> {
        let id = &self.cursor_row()?.id;
        self.rows().iter().position(|line| &line.id == id)
    }

    /// Курсор на проект `id` из показанных строк.
    pub fn set_cursor(&mut self, id: &str) -> bool {
        let known = self.rows().iter().any(|line| line.id == id);
        if known {
            self.cursor = Some(id.to_owned());
        }
        known
    }

    /// Курсор на `delta` строк, в пределах прочитанного.
    pub fn step(&mut self, delta: isize) {
        let Some(place) = self.cursor_place() else {
            return;
        };
        let last = self.rows().len() - 1;
        let to = place.saturating_add_signed(delta).min(last);
        self.cursor = Some(self.rows()[to].id.clone());
    }

    pub fn top(&mut self) {
        if let Some(first) = self.rows().first() {
            self.cursor = Some(first.id.clone());
        }
    }

    /// Курсор на последнюю прочитанную строку.
    pub fn bottom(&mut self) {
        if let Some(last) = self.rows().last() {
            self.cursor = Some(last.id.clone());
        }
    }

    /// Движение `list.*`: `page` — число строк, видимых в теле. `Activate` — открыть проект под
    /// курсором (`project.open`); `Expand` и `Collapse` — детали и список в боковом виде, его зона
    /// известна только виду. Движение, которому действовать не на что, ничего не меняет.
    pub fn list_move(&mut self, step: ListMove, page: usize) -> Option<Ask> {
        let page = isize::try_from(page.max(1)).unwrap_or(isize::MAX);
        match step {
            ListMove::Down => self.step(1),
            ListMove::Up => self.step(-1),
            ListMove::PageDown => self.step(page),
            ListMove::PageUp => self.step(-page),
            ListMove::Top => self.top(),
            ListMove::Bottom => self.bottom(),
            ListMove::Expand => {
                self.deeper();
            }
            ListMove::Collapse => {
                self.back();
            }
            ListMove::Activate => {
                return self.cursor_row().map(|line| Ask {
                    intent: Intent::ProjectOpen,
                    args: json!({ "project": line.id }),
                });
            }
        }
        None
    }

    /// Детали строки под курсором (`l` сбоку).
    pub fn deeper(&mut self) -> bool {
        let row = self.cursor_row().map(|line| line.id.clone());
        if let Some(id) = row {
            self.cursor = Some(id);
            self.area = Area::Detail;
        }
        self.area == Area::Detail
    }

    /// Назад к списку (`h`).
    pub fn back(&mut self) -> bool {
        let was = self.area == Area::Detail;
        self.area = Area::List;
        was
    }

    /// Отметка строки `id` или строки под курсором (`v`, флажок строки).
    pub fn toggle(&mut self, id: Option<&str>) {
        let Some(id) = id
            .map(str::to_owned)
            .or_else(|| self.cursor_row().map(|line| line.id.clone()))
        else {
            return;
        };
        if !self.rows().iter().any(|line| line.id == id) {
            return;
        }
        if !self.selected.remove(&id) {
            self.selected.insert(id);
        }
        if let Some(reading) = &mut self.reading {
            reading.select_all = false;
        }
    }

    /// Общий флажок (`V`): выбрана вся выборка — снять, иначе выбрать всю. Выборку больше
    /// прочитанного выбор дочитывает: возвращает чтение, после которого выбрана вся.
    pub fn select_all(&mut self) -> Option<PageRequest> {
        let shown = self.shown.as_ref()?;
        if self.check() == Check::On {
            self.selected.clear();
            return None;
        }
        if count(shown.rows.len()) >= shown.totals.found {
            self.selected = shown.rows.iter().map(|line| line.id.clone()).collect();
            return None;
        }
        Some(self.reload(usize::MAX, true))
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
        if let Some(reading) = &mut self.reading {
            reading.select_all = false;
        }
    }

    /// Состояние общего флажка: доля выбранных во всей выборке, а не в прочитанных строках.
    #[must_use]
    pub fn check(&self) -> Check {
        let found = self.found().unwrap_or(0);
        match self.selected.len() {
            0 => Check::Off,
            n if found > 0 && count(n) >= found => Check::On,
            _ => Check::Mixed,
        }
    }

    #[must_use]
    pub fn is_selected(&self, id: &str) -> bool {
        self.selected.contains(id)
    }

    /// Выбранные проекты в порядке строк.
    #[must_use]
    pub fn selected(&self) -> Vec<String> {
        self.rows()
            .iter()
            .filter(|line| self.selected.contains(&line.id))
            .map(|line| line.id.clone())
            .collect()
    }

    /// Цель действия: выбор, без выбора — строка под курсором.
    #[must_use]
    pub fn targets(&self) -> Vec<String> {
        let selected = self.selected();
        if !selected.is_empty() {
            return selected;
        }
        self.cursor_row()
            .map(|line| vec![line.id.clone()])
            .unwrap_or_default()
    }

    /// Строки цели действия.
    fn target_lines(&self) -> Vec<&CatalogLine> {
        let targets = self.targets();
        self.rows()
            .iter()
            .filter(|line| targets.contains(&line.id))
            .collect()
    }

    /// Показ или скрытие цели в списке (`x`), без sheet: если в цели есть проект вне списка,
    /// показываются проекты вне списка, иначе скрываются все (прототип `projListMany`). Убранные
    /// в цели не участвуют.
    #[must_use]
    pub fn toggle_list(&self) -> Option<Ask> {
        let live: Vec<&CatalogLine> = self
            .target_lines()
            .into_iter()
            .filter(|line| !line.removed)
            .collect();
        let show = live.iter().any(|line| !line.listed);
        let projects: Vec<&str> = live
            .iter()
            .filter(|line| line.listed != show)
            .map(|line| line.id.as_str())
            .collect();
        if projects.is_empty() {
            return None;
        }
        let intent = if show {
            Intent::ProjectShow
        } else {
            Intent::ProjectHide
        };
        Some(Ask {
            intent,
            args: json!({ "projects": projects }),
        })
    }

    /// Порядок в списке меняется только в разделе «В списке» по позиции и без фильтра, когда
    /// показанные строки — уже этой выборки: место считается по строке.
    #[must_use]
    pub fn can_order(&self) -> bool {
        self.reading.is_none()
            && self.browse.section == PageSection::Listed
            && self.browse.listed_sort == ListedSort::Position
            && self.browse.query().is_none()
            && self.cursor_row().is_some()
    }

    /// Сдвиг строки под курсором на `delta` мест в списке (`J`/`K`): место — порядковый номер среди
    /// живых участников списка с единицы. Курсор остаётся на проекте.
    pub fn order(&mut self, delta: i64) -> Option<Ask> {
        if !self.can_order() {
            return None;
        }
        let place = self.cursor_place()?;
        let id = self.rows()[place].id.clone();
        let found = i64::from(self.found()?);
        let from = i64::try_from(place).ok()? + 1;
        let to = (from + delta).clamp(1, found.max(1));
        if to == from {
            return None;
        }
        self.cursor = Some(id.clone());
        Some(Ask {
            intent: Intent::ProjectOrder,
            args: json!({ "project": id, "to": to }),
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn line(id: &str, position: Option<u32>, removed: bool, opened: Option<i64>) -> CatalogLine {
        CatalogLine {
            id: id.to_owned(),
            title: id.to_owned(),
            roots: Vec::new(),
            listed: position.is_some() && !removed,
            position,
            removed,
            last_opened_at: opened,
            workbenches: 0,
        }
    }

    /// Каталог воркспейса и ответ ядра на запрос страницы: раздел, порядок, подстрока имени.
    struct Core {
        projects: Vec<CatalogLine>,
        revision: u64,
    }

    impl Core {
        fn new(projects: Vec<CatalogLine>) -> Self {
            Self {
                projects,
                revision: 1,
            }
        }

        /// `n` проектов `p000`…, первые `listed` — в списке; открывались в обратном порядке имён.
        fn many(n: usize, listed: usize) -> Self {
            Self::new(
                (0..n)
                    .map(|i| {
                        let position = (i < listed).then(|| u32::try_from(i).unwrap() + 1);
                        line(&format!("p{i:03}"), position, false, Some(-(i as i64)))
                    })
                    .collect(),
            )
        }

        fn serve(&self, request: &PageRequest) -> CatalogPage {
            let in_section = |line: &&CatalogLine| match request.section {
                PageSection::All => !line.removed,
                PageSection::Listed => line.listed,
                PageSection::Removed => line.removed,
            };
            let mut rows: Vec<CatalogLine> = self
                .projects
                .iter()
                .filter(in_section)
                .filter(|line| {
                    request
                        .query
                        .as_deref()
                        .is_none_or(|query| line.title.contains(query))
                })
                .cloned()
                .collect();
            match request.order {
                PageOrder::Name | PageOrder::Picker => rows.sort_by(|a, b| a.title.cmp(&b.title)),
                PageOrder::Opened => {
                    rows.sort_by_key(|line| std::cmp::Reverse(line.last_opened_at))
                }
                PageOrder::List => {
                    rows.sort_by_key(|line| (line.position.is_none(), line.position))
                }
            }
            let found = count(rows.len());
            let totals = PageTotals {
                listed: count(self.projects.iter().filter(|line| line.listed).count()),
                registered: count(self.projects.iter().filter(|line| !line.removed).count()),
                removed: count(self.projects.iter().filter(|line| line.removed).count()),
                found,
            };
            CatalogPage {
                revision: self.revision,
                workspace: "w".to_owned(),
                request: request.clone(),
                rows: rows
                    .into_iter()
                    .skip(request.offset as usize)
                    .take(request.limit as usize)
                    .collect(),
                totals,
            }
        }

        /// Отвечает на чтение и на каждое следующее, пока каталог не скажет, что строки показаны.
        fn drive(&self, catalog: &mut Catalog, mut request: PageRequest) -> usize {
            let mut pages = 0;
            loop {
                pages += 1;
                match catalog.accept(&self.serve(&request)) {
                    Step::Read(next) => request = next,
                    Step::Shown => return pages,
                    Step::Wait => panic!("страница {request:?} не принята"),
                }
            }
        }
    }

    fn ids(catalog: &Catalog) -> Vec<&str> {
        catalog.rows().iter().map(|line| line.id.as_str()).collect()
    }

    fn opened(core: &Core) -> Catalog {
        let (mut catalog, first) = Catalog::new(Browse::default());
        core.drive(&mut catalog, first);
        catalog
    }

    #[test]
    fn first_read_is_the_first_page_and_not_read_is_not_empty() {
        let (catalog, first) = Catalog::new(Browse::default());
        assert_eq!(
            first,
            PageRequest {
                section: PageSection::All,
                order: PageOrder::Name,
                query: None,
                matching: PageMatch::Score,
                offset: 0,
                limit: PAGE_LIMIT,
            }
        );
        assert!(!catalog.is_loaded());
        assert_eq!(
            (catalog.counts(), catalog.found(), catalog.empty()),
            (None, None, None)
        );
        assert_eq!(catalog.check(), Check::Off);
        assert!(catalog.cursor_row().is_none());
    }

    #[test]
    fn sections_have_counters_and_cycle_in_the_prototype_order() {
        let mut projects = Core::many(5, 2).projects;
        projects.push(line("gone", Some(3), true, None));
        let core = Core::new(projects);
        let mut catalog = opened(&core);
        assert_eq!(
            catalog.counts(),
            Some(Counts {
                all: 5,
                listed: 2,
                removed: 1,
            })
        );
        assert_eq!(catalog.found(), Some(5));
        let mut seen = Vec::new();
        for _ in 0..3 {
            let request = catalog.next_section().unwrap();
            seen.push((request.section, request.order));
            core.drive(&mut catalog, request);
            seen.push((catalog.browse().section, catalog.browse().order()));
        }
        assert_eq!(
            seen,
            [
                (PageSection::Listed, PageOrder::List),
                (PageSection::Listed, PageOrder::List),
                (PageSection::Removed, PageOrder::Name),
                (PageSection::Removed, PageOrder::Name),
                (PageSection::All, PageOrder::Name),
                (PageSection::All, PageOrder::Name),
            ]
        );
        assert!(
            catalog.set_section(PageSection::All).is_none(),
            "тот же раздел"
        );
        catalog
            .set_section(PageSection::Removed)
            .map(|r| core.drive(&mut catalog, r));
        assert_eq!(ids(&catalog), ["gone"]);
        assert!(!catalog.rows()[0].listed, "убранный не участник списка");
    }

    #[test]
    fn listed_remembers_its_own_sort() {
        let core = Core::many(3, 3);
        let mut catalog = opened(&core);
        assert_eq!(catalog.next_sort().unwrap().order, PageOrder::Opened);
        assert_eq!(catalog.next_sort().unwrap().order, PageOrder::Name);
        assert_eq!(catalog.next_sort().unwrap().order, PageOrder::Opened);
        assert_eq!(
            catalog.set_section(PageSection::Listed).unwrap().order,
            PageOrder::List
        );
        assert_eq!(catalog.next_sort().unwrap().order, PageOrder::Name);
        assert_eq!(catalog.next_sort().unwrap().order, PageOrder::Opened);
        assert_eq!(catalog.next_sort().unwrap().order, PageOrder::List);
        // Раздел «Все» вернул свою сортировку, «В списке» — свою.
        assert_eq!(
            catalog.set_section(PageSection::Removed).unwrap().order,
            PageOrder::Opened
        );
        assert_eq!(
            catalog.set_section(PageSection::Listed).unwrap().order,
            PageOrder::List
        );
        assert_eq!(
            (catalog.browse().sort, catalog.browse().listed_sort),
            (Sort::Opened, ListedSort::Position)
        );
    }

    #[test]
    fn pages_append_near_the_end_until_the_sample_ends() {
        let core = Core::many(250, 4);
        let mut catalog = opened(&core);
        assert_eq!(catalog.rows().len(), 100);
        assert_eq!(catalog.found(), Some(250));
        assert_eq!(
            catalog.more(0),
            None,
            "до конца прочитанного больше страницы"
        );
        assert_eq!(catalog.more(49), None);
        let next = catalog.more(50).unwrap();
        assert_eq!(next.offset, 100);
        assert_eq!(catalog.more(99), None, "догрузка уже ждёт ответа");
        // Ответ на другой запрос не принимается.
        assert_eq!(
            catalog.accept(&core.serve(&catalog.browse().request(0))),
            Step::Wait
        );
        assert_eq!(catalog.accept(&core.serve(&next)), Step::Shown);
        let next = catalog.more(199).unwrap();
        assert_eq!(next.offset, 200);
        assert_eq!(catalog.accept(&core.serve(&next)), Step::Shown);
        assert_eq!(catalog.rows().len(), 250);
        assert_eq!(ids(&catalog)[249], "p249");
        assert_eq!(catalog.more(249), None, "выборка кончилась");
    }

    #[test]
    fn page_of_a_newer_core_revision_is_appended_and_a_catalog_change_rereads() {
        let mut core = Core::many(250, 0);
        let mut catalog = opened(&core);
        let next = catalog.more(90).unwrap();
        // Событие вне каталога подняло ревизию ядра: страница приклеивается.
        core.revision = 2;
        assert_eq!(catalog.accept(&core.serve(&next)), Step::Shown);
        assert_eq!((catalog.rows().len(), catalog.revision()), (200, Some(1)));
        assert_eq!(catalog.refresh(1), None, "каталог не менялся");
        // Каталог менялся на ревизии 2: показанные строки старее, весь объём перечитывается.
        let reload = catalog.refresh(2).unwrap();
        assert_eq!(reload.offset, 0);
        assert_eq!(core.drive(&mut catalog, reload), 2);
        assert_eq!((catalog.rows().len(), catalog.revision()), (200, Some(2)));
    }

    #[test]
    fn order_waits_for_the_rows_of_the_new_sample() {
        let core = Core::many(5, 3);
        let mut catalog = opened(&core);
        let read = catalog.set_section(PageSection::Listed).unwrap();
        core.drive(&mut catalog, read);
        let read = catalog.next_sort().unwrap();
        core.drive(&mut catalog, read);
        catalog.set_cursor("p002");
        // Возврат к позиции: до ответа видны строки по имени, места по ним не считаются.
        catalog.next_sort().unwrap();
        let read = catalog.next_sort().unwrap();
        assert_eq!(read.order, PageOrder::List);
        assert!(!catalog.can_order());
        assert_eq!(catalog.order(-1), None);
        core.drive(&mut catalog, read);
        assert_eq!(
            catalog.order(-1).unwrap().args,
            json!({"project": "p002", "to": 2})
        );
    }

    #[test]
    fn list_moves_step_the_cursor_and_activate_opens_the_project() {
        let core = Core::many(30, 0);
        let mut catalog = opened(&core);
        let cursor = |catalog: &Catalog| catalog.cursor_row().unwrap().id.clone();
        assert_eq!(catalog.list_move(ListMove::PageDown, 10), None);
        assert_eq!(cursor(&catalog), "p010");
        catalog.list_move(ListMove::Down, 10);
        assert_eq!(cursor(&catalog), "p011");
        catalog.list_move(ListMove::PageUp, 10);
        catalog.list_move(ListMove::Up, 10);
        assert_eq!(cursor(&catalog), "p000");
        catalog.list_move(ListMove::Bottom, 10);
        assert_eq!(cursor(&catalog), "p029");
        catalog.list_move(ListMove::Top, 0);
        assert_eq!(cursor(&catalog), "p000");
        catalog.list_move(ListMove::Expand, 10);
        assert_eq!(catalog.area(), Area::Detail);
        catalog.list_move(ListMove::Collapse, 10);
        assert_eq!(catalog.area(), Area::List);
        assert_eq!(
            catalog.list_move(ListMove::Activate, 10),
            Some(Ask {
                intent: Intent::ProjectOpen,
                args: json!({"project": "p000"}),
            })
        );
        // Без строк движению действовать не на что.
        let (mut empty, _) = Catalog::new(Browse::default());
        for step in ListMove::ALL {
            assert_eq!(empty.list_move(step, 10), None, "{step:?}");
        }
    }

    #[test]
    fn change_of_the_catalog_rereads_the_shown_extent_before_replacing_rows() {
        let mut core = Core::many(250, 0);
        let mut catalog = opened(&core);
        let next = catalog.more(90).unwrap();
        catalog.accept(&core.serve(&next));
        assert_eq!(catalog.refresh(1), None, "ревизия та же");
        core.projects.remove(0);
        core.revision = 3;
        let first = catalog.refresh(3).unwrap();
        assert_eq!(catalog.refresh(3), None, "перечитывание уже идёт");
        let Step::Read(second) = catalog.accept(&core.serve(&first)) else {
            panic!("объём — две страницы");
        };
        // До конца перечитывания видны прежние строки.
        assert_eq!((ids(&catalog)[0], catalog.rows().len()), ("p000", 200));
        assert_eq!(catalog.accept(&core.serve(&second)), Step::Shown);
        assert_eq!((ids(&catalog)[0], catalog.rows().len()), ("p001", 200));
        assert_eq!((catalog.found(), catalog.revision()), (Some(249), Some(3)));
    }

    #[test]
    fn partial_check_is_against_the_whole_sample_and_select_all_reads_it() {
        let core = Core::many(250, 0);
        let mut catalog = opened(&core);
        let loaded: Vec<String> = catalog.rows().iter().map(|line| line.id.clone()).collect();
        for id in &loaded {
            catalog.toggle(Some(id));
        }
        assert_eq!(catalog.check(), Check::Mixed, "выбраны 100 из 250");
        let read = catalog.select_all().unwrap();
        assert_eq!(read.offset, 0);
        assert_eq!(core.drive(&mut catalog, read), 3);
        assert_eq!((catalog.rows().len(), catalog.selected().len()), (250, 250));
        assert_eq!(catalog.check(), Check::On);
        assert_eq!(catalog.select_all(), None);
        assert_eq!(catalog.check(), Check::Off);
        // Выборка прочитана целиком: выбор всей обходится без чтения.
        assert_eq!(catalog.select_all(), None);
        assert_eq!(catalog.check(), Check::On);
        catalog.toggle(Some("p007"));
        assert_eq!(catalog.check(), Check::Mixed);
        catalog.clear_selection();
        assert_eq!(catalog.check(), Check::Off);
    }

    #[test]
    fn selection_survives_a_sort_and_loses_projects_outside_a_new_filter() {
        let core = Core::many(250, 0);
        let mut catalog = opened(&core);
        let next = catalog.more(90).unwrap();
        catalog.accept(&core.serve(&next));
        for id in ["p010", "p150"] {
            catalog.toggle(Some(id));
        }
        // По открытию `p150` уходит на сотую строку и дальше: перечитывание ищет его за первой
        // страницей.
        let read = catalog.next_sort().unwrap();
        assert_eq!(read.order, PageOrder::Opened);
        assert_eq!(core.drive(&mut catalog, read), 2);
        assert_eq!(ids(&catalog)[0], "p000");
        assert_eq!(catalog.selected(), ["p010", "p150"]);
        // Фильтр оставляет в выборке только `p01x`: выбор теряет `p150`.
        let read = catalog.set_filter(" p01 ").unwrap();
        assert_eq!(read.query.as_deref(), Some("p01"));
        core.drive(&mut catalog, read);
        assert_eq!(catalog.found(), Some(10));
        assert_eq!(catalog.selected(), ["p010"]);
        assert_eq!(catalog.check(), Check::Mixed);
        assert_eq!(catalog.set_filter("p01"), None, "тот же запрос");
        // Смена раздела снимает выбор.
        let read = catalog.set_section(PageSection::Listed).unwrap();
        core.drive(&mut catalog, read);
        assert_eq!(catalog.selected(), Vec::<String>::new());
    }

    #[test]
    fn cursor_follows_its_project_and_falls_back_to_its_place() {
        let mut core = Core::many(5, 0);
        let mut catalog = opened(&core);
        assert_eq!(
            catalog.cursor_row().unwrap().id,
            "p000",
            "без курсора — первая строка"
        );
        catalog.step(2);
        assert_eq!(catalog.cursor_row().unwrap().id, "p002");
        catalog.step(10);
        assert_eq!(catalog.cursor_row().unwrap().id, "p004");
        catalog.step(-10);
        assert_eq!(catalog.cursor_row().unwrap().id, "p000");
        catalog.bottom();
        catalog.step(-2);
        assert!(!catalog.set_cursor("nope"));
        // Проект курсора исчез: курсор на строке того же места.
        core.projects.retain(|line| line.id != "p002");
        core.revision = 2;
        let read = catalog.refresh(2).unwrap();
        core.drive(&mut catalog, read);
        assert_eq!(catalog.cursor_row().unwrap().id, "p003");
        // Тот же проект на новом месте остаётся под курсором.
        core.projects.retain(|line| line.id != "p000");
        core.revision = 3;
        let read = catalog.refresh(3).unwrap();
        core.drive(&mut catalog, read);
        assert_eq!(catalog.cursor_row().unwrap().id, "p003");
        catalog.top();
        assert_eq!(catalog.cursor_row().unwrap().id, "p001");
    }

    /// Контекст `projects.manage` в том же разделе возвращает детали сбоку к списку.
    #[test]
    fn reopen_brings_the_details_back_to_the_list() {
        let core = Core::many(2, 0);
        let mut catalog = opened(&core);
        assert!(catalog.deeper());
        let read = catalog.reopen(PageSection::All, "p00");
        assert_eq!(catalog.area(), Area::List);
        assert!(read.is_some(), "новый фильтр перечитывает выборку");
    }

    #[test]
    fn details_open_deeper_and_close_back_to_the_list() {
        let core = Core::many(2, 0);
        let mut catalog = opened(&core);
        assert!(catalog.deeper());
        assert_eq!(catalog.area(), Area::Detail);
        assert!(catalog.back());
        assert!(!catalog.back());
        catalog.deeper();
        // Смена раздела возвращает список.
        let read = catalog.next_section().unwrap();
        assert_eq!(catalog.area(), Area::List);
        core.drive(&mut catalog, read);
        assert!(!catalog.deeper(), "в пустом разделе деталей нет");
    }

    #[test]
    fn target_is_the_selection_or_else_the_cursor_row() {
        let core = Core::many(4, 0);
        let mut catalog = opened(&core);
        catalog.set_cursor("p002");
        assert_eq!(catalog.targets(), ["p002"]);
        catalog.toggle(Some("p003"));
        catalog.toggle(None);
        assert_eq!(catalog.targets(), ["p002", "p003"]);
        catalog.toggle(Some("p002"));
        assert_eq!(catalog.targets(), ["p003"]);
        catalog.toggle(Some("missing"));
        assert_eq!(catalog.targets(), ["p003"]);
    }

    #[test]
    fn list_toggle_shows_the_unlisted_or_hides_all_without_a_sheet() {
        let core = Core::many(4, 2);
        let mut catalog = opened(&core);
        for id in ["p001", "p002", "p003"] {
            catalog.toggle(Some(id));
        }
        assert_eq!(
            catalog.toggle_list(),
            Some(Ask {
                intent: Intent::ProjectShow,
                args: json!({"projects": ["p002", "p003"]}),
            })
        );
        catalog.clear_selection();
        for id in ["p000", "p001"] {
            catalog.toggle(Some(id));
        }
        assert_eq!(
            catalog.toggle_list(),
            Some(Ask {
                intent: Intent::ProjectHide,
                args: json!({"projects": ["p000", "p001"]}),
            })
        );
        // Убранные в показе не участвуют.
        let removed = Core::new(vec![line("gone", None, true, None)]);
        let mut catalog = opened(&removed);
        let read = catalog.set_section(PageSection::Removed).unwrap();
        removed.drive(&mut catalog, read);
        assert_eq!(catalog.toggle_list(), None);
    }

    #[test]
    fn order_moves_the_cursor_row_only_by_position_without_a_filter() {
        let core = Core::many(5, 3);
        let mut catalog = opened(&core);
        assert!(!catalog.can_order(), "раздел «Все»");
        let read = catalog.set_section(PageSection::Listed).unwrap();
        core.drive(&mut catalog, read);
        assert_eq!(ids(&catalog), ["p000", "p001", "p002"]);
        assert_eq!(catalog.order(-1), None, "первое место");
        assert_eq!(
            catalog.order(1),
            Some(Ask {
                intent: Intent::ProjectOrder,
                args: json!({"project": "p000", "to": 2}),
            })
        );
        catalog.bottom();
        assert_eq!(catalog.order(1), None, "последнее место");
        let read = catalog.next_sort().unwrap();
        core.drive(&mut catalog, read);
        assert!(!catalog.can_order(), "сортировка по имени");
        for _ in 0..2 {
            let read = catalog.next_sort().unwrap();
            core.drive(&mut catalog, read);
        }
        let read = catalog.set_filter("p00").unwrap();
        core.drive(&mut catalog, read);
        assert!(!catalog.can_order(), "фильтр");
        assert_eq!(catalog.order(1), None);
    }

    #[test]
    fn empty_states_tell_a_workspace_without_projects_from_an_empty_sample() {
        let core = Core::new(Vec::new());
        assert_eq!(opened(&core).empty(), Some(Empty::NoProjects));
        // Только убранный: «Все» пусты, но проекты в воркспейсе есть.
        let core = Core::new(vec![line("gone", None, true, None)]);
        let mut catalog = opened(&core);
        assert_eq!(catalog.empty(), Some(Empty::NoRows { filtered: false }));
        let core = Core::many(3, 0);
        catalog = opened(&core);
        assert_eq!(catalog.empty(), None);
        let read = catalog.set_filter("zzz").unwrap();
        core.drive(&mut catalog, read);
        assert_eq!(catalog.empty(), Some(Empty::NoRows { filtered: true }));
        assert_eq!(catalog.counts().unwrap().of(PageSection::All), 3);
    }
}
