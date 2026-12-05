//! Контракт вида плагина на главном потоке (ADR-0008, «Уточнено в P1.5 (планирование)»): фабрика
//! [`ViewFactory`] строит тело [`PluginView`] из безопасных компонентов `shellio-appkit`. Тело
//! получает неизменяемую проекцию данных панели, проекции её воркспейса, значения настроек,
//! видимость зон своей рабочей области и строки редактора клавиш, шлёт запросы хосту через [`PanelSink`] и привязывает свою
//! работу к токенам [`ViewWork`]. Хост держит тело в [`Body`]: закрытие отменяет работу вида и
//! зовёт `close_view` ровно один раз. От ядра и от `shellio-control` crate не зависит.

#![forbid(unsafe_code)]

mod body;
mod intent;
mod neutral;
mod pages;
mod sink;
mod work;

use serde_json::Value;
use shellio_appkit::{App, InspectNode, Piece};
use shellio_layout::Geometry;
use shellio_plugin_api::{
    KeymapProjection, Presentation, Projections, SettingsProjection, ZonesProjection,
};
use shellio_theme::{AppTheme, Motion};

pub use body::{Body, Seed};
pub use intent::{Handled, IntentRefusal, ListMove, ViewIntent, check_intents};
pub use neutral::{NeutralFactory, neutral_card};
pub use pages::{PageDone, PageReader};
pub use sink::{Answer, Done, KeyAnswer, PanelRequest, PanelSink, SheetEvent};
pub use work::{ViewWork, WorkToken};

/// Фабрика вида плагина. Живёт на главном потоке в таблице фабрик хоста.
pub trait ViewFactory: 'static {
    /// Plugin id манифеста.
    fn plugin(&self) -> &'static str;
    /// Строит тело панели по её данным. Хост зовёт один раз на панель в статусе `ready`.
    fn build(&self, ctx: ViewCtx<'_>, state: &Value) -> Box<dyn PluginView>;
}

/// Тело панели плагина. Живёт на главном потоке.
pub trait PluginView {
    /// Корневой компонент тела: хост ставит его в контейнер панели.
    fn body(&self) -> Piece<'_>;
    /// Геометрия части зоны и представление, которое модель посчитала для неё.
    fn adapt(&mut self, geometry: &Geometry, presentation: &Presentation);
    /// Новая проекция данных панели.
    fn update(&mut self, state: &Value);
    /// Новые проекции воркспейса панели: дерево, маршрут, сводка воркспейсов и причины. Хост зовёт
    /// метод, когда их содержимое изменилось с событием ядра. Вид без проекций метод не определяет.
    fn project(&mut self, _projections: &Projections) {}
    /// Новая проекция значений настроек: хост зовёт метод по каждому новому снимку службы настроек
    /// (новая версия, даже с прежними значениями). Вид без настроек метод не определяет.
    fn settings(&mut self, _settings: &SettingsProjection) {}
    /// Новая видимость зон рабочей области панели: по событию раскладки и после переноса панели в
    /// другую область. Вид без строк зон метод не определяет.
    fn zones(&mut self, _zones: &ZonesProjection) {}
    /// Новые строки редактора клавиш: хост зовёт метод по снимку службы keymap, когда строки или
    /// версия снимка изменились. Вид без строк редактора метод не определяет.
    fn keymap(&mut self, _keymap: &KeymapProjection) {}
    /// Исход записи сочетания, начатой намерением `keymap.record` этого тела: сообщение «Сохранено»
    /// раздела. Хост отдаёт его только телу того поколения, которое начало запись, отдельно от
    /// исхода запроса: следующий запрос тела его не вытесняет. Вид без записи метод не определяет.
    fn keymap_saved(&mut self, _message: &str) {}
    fn set_theme(&mut self, theme: &AppTheme);
    /// Новое движение интерфейса (Reduce Motion): переходы компонентов тела идут по нему. Вид без
    /// переходов метод не определяет.
    fn set_motion(&mut self, _motion: Motion) {}
    fn set_active(&mut self, active: bool);
    fn set_focused(&mut self, focused: bool);
    /// Последний ввод окна — клавиатура: нажатие клавиши ставит признак, щелчок мыши снимает.
    /// Список рисует линию курсора строки только при нём. Тело узнаёт о смене один раз, новое
    /// тело — при построении, если признак стоит. Вид без курсора строки метод не определяет.
    fn set_keyboard(&mut self, _keyboard: bool) {}
    /// Переводит ввод в нужный компонент тела.
    fn focus_preferred(&self);
    /// Узлы тела для `ui.inspect`: id начинаются с `prefix`, кадры уже в точках окна.
    fn inspect(&self, prefix: &str) -> Vec<InspectNode>;
    /// То же с ключами сверки (ADR-0037): `ck` — ключ тела панели (`<часть>.body`), от него вид
    /// строит ключи своих узлов. Без ключа тело в состав сверки не входит. Вид без собственных
    /// ключей метод не определяет.
    fn inspect_keyed(&self, prefix: &str, _ck: Option<&str>) -> Vec<InspectNode> {
        self.inspect(prefix)
    }
    /// Намерение панели от хоста. Вид плагина без признаков `list_keys` и `filter` намерений не
    /// получает и метод не определяет.
    fn intent(&mut self, _intent: &ViewIntent) -> Handled {
        Handled::No
    }
    /// Действие хоста показало это тело заново с контекстом `args` (каталог — `projects.manage`
    /// с разделом и запросом, [`shellio_plugin_api::CatalogContext`]). Вид берёт из контекста своё
    /// и отвечает на него, как на собственный ввод. Вид без контекста показа метод не определяет.
    fn reopen(&mut self, _args: &Value) {}
    /// Строка фильтра хоста над телом открылась или закрылась: пока она открыта, текст фильтра
    /// показывает она. Вид плагина без признака `filter` метод не определяет.
    fn set_filter_open(&mut self, _open: bool) {}
    /// Вид сейчас показывает то, на что действует фильтр. `false` — фильтровать в этом виде нечего:
    /// хост строку фильтра не открывает и текст фильтра виду не отдаёт («Клавиша действует на
    /// видимое»). Вид плагина без признака `filter` метод не определяет.
    fn filterable(&self) -> bool {
        true
    }
    /// Текст фильтра вида для строки фильтра хоста, которая открывается без своего текста: вид
    /// мог сменить фильтр сам. `None` — вид текста не называет, строка открывается с прежним.
    fn filter_text(&self) -> Option<String> {
        None
    }
    /// `args` действия манифеста `action`, вызванного клавишей без своих `args`: их знает только
    /// вид. `None` — вид аргументов дать не может, действие не выполняется.
    fn resolve_args(&self, _action: &str) -> Option<Value> {
        None
    }
    /// Действие манифеста `action`, вызванное клавишей без своих `args`, чью цель — строку под
    /// курсором — знает только вид. Хост спрашивает вид раньше [`PluginView::resolve_args`].
    /// `None` — вид действие сам не исполняет: оно идёт данным панели командой `panel.command`.
    fn key(&self, _action: &str) -> Option<KeyAnswer> {
        None
    }
    /// Исход sheet окна, который открыло тело через [`PanelSink::open_sheet`]. Вид без sheet метод
    /// не определяет.
    fn sheet(&mut self, _event: SheetEvent) {}
    /// Снимает подписки вида. Работу по токенам [`ViewWork`] хост отменяет сам до этого вызова.
    fn close_view(&mut self);
}

/// Что фабрика получает от хоста при построении тела.
pub struct ViewCtx<'a> {
    /// Главный поток: его требуют конструкторы компонентов.
    pub app: &'a App,
    pub theme: &'a AppTheme,
    /// Движение на момент построения; следующее приходит в [`PluginView::set_motion`].
    pub motion: Motion,
    /// Отправитель запросов, привязанный хостом к панели тела.
    pub sink: PanelSink,
    /// Читатель страниц каталога воркспейса вида: страницу, в отличие от проекций, вид запрашивает
    /// сам и читает заново, когда она устарела по [`Projections::catalog`].
    pub pages: PageReader,
    /// Токены работы этого тела.
    pub work: ViewWork,
    /// Проекции воркспейса панели на момент построения; следующие приходят в
    /// [`PluginView::project`].
    pub projections: &'a Projections,
    /// Значения настроек на момент построения; следующие приходят в [`PluginView::settings`].
    pub settings: &'a SettingsProjection,
    /// Видимость зон рабочей области панели на момент построения; следующая приходит в
    /// [`PluginView::zones`].
    pub zones: &'a ZonesProjection,
    /// Строки редактора клавиш на момент построения; следующие приходят в
    /// [`PluginView::keymap`].
    pub keymap: &'a KeymapProjection,
}
