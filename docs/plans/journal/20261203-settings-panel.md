# Журнал плана `20261203-settings-panel`

## Task 1

Предусловия (2026-12-04):

- `docs/plans/completed/20261203-status-line-v2.md` на месте: план `status-line-v2` выполнен и перенесён.
- Рабочее дерево чистое на исходном коммите `44155f5f`.
- `make check` на исходном коммите — код 0, 2510 тестов в 90 целях (`target/runs/20261203-settings-panel/task-1/make-check.log`).

ADR. Разделы «Уточнено в P1.8 (планирование): настройки» добавлены в ADR-0018, ADR-0007, ADR-0025, ADR-0008, ADR-0010, ADR-0037 и ADR-0021 перед «Условием пересмотра», по образцу разделов планирования P1.7 и `status-line-v2`. Содержание взято из разделов плана «Решения планирования», «Правила плана», «Сверка с прототипом», «Technical Details» и «Правила выбора»; новых решений сверх плана разделы не вводят.

- ADR-0007: номер протокола в разделе не назван. План поднимает версию в задачах 6 и 8, правило «Протокол» раздела «Уточнено в P1.7 (планирование): навигатор» оставляет номер и задачу выводу плана. Текущий `PROTOCOL` — 8 (`crates/shellio-control/src/wire.rs:32`).
- ADR-0008: строка «Плагины первой поставки» раздела «Решение» не правится — принятое решение меняется только новым ADR, а плагин `projects` в неё тоже не внесён. Вхождение `settings` в список записано разделом уточнения. Место в порядке регистрации оставлено задаче 16.
- `docs/phase-1-shell.md`: статус, решения и план шага P1.8, ответы на четыре открытых вопроса шага, строка «Чем оформляется экран настроек» таблицы открытых вопросов фазы отмечена решённой. Строка «Сейчас в репозитории есть …» `docs/architecture.md` не тронута: crate и плагина ещё нет, их добавляют задачи 2 и 14.
- `docs/adr/README.md`: в название и последнюю колонку семи строк добавлено «при планировании настроек P1.8» с исходом `settings-panel`.

Рубеж: `make check-fast PKGS="shellio-conformance"` (`target/runs/20261203-settings-panel/task-1/check-fast.log`).

## Task 2

Crate `crates/shellio-settings`: `#![forbid(unsafe_code)]`, `[lints] workspace = true`, прямые зависимости `serde` (сериализация для провода задачи 6) и `toml` 0.9 из закреплённого `Cargo.lock`; новых внешних пакетов в графе нет, `Cargo.lock` получил только строку crate. Разбор устроен по образцу `crates/shellio-keymap/src/toml.rs`: места ключей — `toml::de::DeTable`, значения — `toml::Table`, номер строки — по смещению ключа.

Выборы вне буквы плана:

- Имя таблицы известного параметра со значением не таблицы (`appearance = "dark"`) — находка `bad_value` ««appearance» должна быть таблицей», параметры таблицы сохраняют прежние значения, как при неверном значении.
- Находка `unreadable` несёт номер строки, когда разбор TOML даёт место ошибки; сообщение — «settings.toml не прочитан: строка N: <причина> — действуют прежние настройки». У keymap номер строки входит в причину, а `line` пуст; здесь правило «Каждая находка несёт номер строки» плана. `Settings::rejected` (ошибка чтения файла службой) строки не несёт.
- Значение из файла, равное действующему (например, `theme = "system"` поверх умолчания), меняет источник на `file`, версию не меняет: версия растёт только при смене значений.
- Неизвестная таблица внутри известной (`[appearance.fonts]`) — `unknown_table` с полным именем, неизвестный ключ — `unknown_key` с полным именем; одна находка на таблицу, ключи внутри неизвестной таблицы отдельных находок не дают.
- Начальная версия снимка — 1.

`docs/architecture.md`: в строку «Сейчас в репозитории есть …» добавлен `shellio-settings` (передача задачи 1). Тест графа: crate в списке чистых и тест `settings_reaches_no_workspace_crate` с прямыми зависимостями ровно `serde` и `toml` — задача 3 добавляет туда `toml_edit`.

Рубежи: `make check-fast PKGS="shellio-settings shellio"` — код 0, 551 тест (`target/runs/20261203-settings-panel/task-2/check-fast.log`); `make check-spikes` — `target/runs/20261203-settings-panel/task-2/check-spikes.log`.

## Task 3

Правка — `shellio_settings::edit(file, key, value) -> Result<String, EditError>` в `crates/shellio-settings/src/edit.rs` на `toml_edit::DocumentMut`. Версия `toml_edit` — 0.24.1: последняя линия, которой хватает закреплённого `toml_datetime` 0.7.5 (0.25.x требует `toml_datetime` 1.x, то есть второй экземпляр рядом с `toml` 0.9.12). Новых пакетов, кроме самого `toml_edit`, в графе нет: `indexmap`, `toml_parser`, `toml_writer` и `winnow` 0.7.15 уже были; у `winnow` 0.7.15 в `Cargo.lock` появилась зависимость `memchr` (функция `std` по умолчанию), `memchr` в графе уже был. Тест графа: прямые зависимости crate — `serde`, `toml`, `toml_edit`.

Как правка держит прежние байты:

- Замена значения переносит украшение прежнего значения (пробел после `=` и комментарий в конце строки) на новое; встроенная таблица и ключ с точкой сохраняют свою форму. Литеральная строка (`theme = 'dark'`) остаётся литеральной: новое значение пишется в одинарных кавычках.
- Недостающая таблица дописывается в конец. Хвост документа `toml_edit` (пробелы и комментарии после последнего ключа) печатается после всех таблиц, поэтому он переносится в начало новой таблицы: прежний текст остаётся началом результата. Непустой файл отделяется от новой таблицы пустой строкой.
- Файл без перевода строки в конце остаётся без него; дописанная к нему таблица начинается с новой строки.
- `toml_edit` печатает концы строк `\n` и теряет `\r`: файл, в котором есть `\r\n`, получает `\r\n` во всех строках результата. Известный предел: файл со смешанными концами строк выходит с `\r\n` везде.
- Таблица, которая была неявной (`[appearance.fonts]` без `[appearance]`), получает заголовок перед подтаблицей.
- Значение, равное записанному, не трогается и даёт те же байты, в том числе в одинарных кавычках; решение «файл не трогать» при записи действующего значения остаётся за службой (задача 5) по снимку.
- Обе находки (потеря `\r\n` и смена кавычек) выявлены пробой перед закрытием задачи и исправлены в ней же.

Отказы `EditError`: `Unreadable { line, reason }` — текст не разобран (строка — по смещению ошибки, как в разборе); `WrongKind { key, value }` — значение не того вида; `Conflict { key, reason }` — имя таблицы параметра занято значением не таблицы (`appearance = "dark"`, `appearance = [1, 2]`) или результат не прошёл общий разбор. Результат каждой правки проверяется `Settings::new().apply`: файл читается, параметр взят из файла с новым значением.

Выбор вне буквы плана: `Conflict` — третий вид отказа правки, которого нет в правиле «Отказ записи». Задача 5 сопоставляет его отказу `settings_write_failed` с причиной из `EditError` (файл читается, но параметр нельзя записать, не тронув чужого); файл и настройки при этом прежние.

Тесты — `crates/shellio-settings/tests/edit.rs`, 19: отсутствующий и пустой файл, комментарии, порядок, пробелы, комментарий в строке значения, неизвестные ключи и таблицы, хвостовые комментарии, файл без перевода строки, неявная таблица, встроенная таблица и ключ с точкой, неверное значение перезаписывается, равное значение, нечитаемый текст и повтор ключа, значение не того вида, имя таблицы занято значением, общий разбор каждого результата, концы строк `\r\n`, литеральная строка.

Рубежи: первая попытка в 13:57 получила отказ «набор ghostty занят» (код 2): блокировку `vendor/ghostty.lock` держал `make run-demo`, запущенный владельцем в своём терминале; процесс не трогался, рубежи ждали освобождения блокировки (14:08). Пока она была занята, прямые `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` и `cargo test -p shellio-settings -p shellio --locked` прошли с кодом 0, 570 тестов (`target/runs/20261203-settings-panel/task-3/direct.log`); это проверка, не рубеж. Рубеж на итоговом коде: `make check-fast PKGS="shellio-settings shellio"` — код 0, 570 тестов (`target/runs/20261203-settings-panel/task-3/check-fast.log`); `make check-spikes` — код 0, 2072 теста (`target/runs/20261203-settings-panel/task-3/check-spikes.log`).

## Task 4

Модуль — `apps/shellio/src/config_watch.rs`: `ConfigWatch::start(config_dir, file_name, wake)`, где `wake` будит очередь службы и отвечает, жива ли она (`false` останавливает поток). Брошенный `ConfigWatch` шлёт потоку `Stop`. Служба keymap держит его полем вместо прежнего отправителя остановки: её порт, снимок, разбор и тесты не менялись, `WATCH_DEBOUNCE` реэкспортирован из прежнего места, имя потока прежнее (`shellio-keymap-watch`, из основы имени файла).

Сохранено из службы keymap: постановка наблюдения в потоке (старт ввода-вывода не делает), повтор переноса наблюдения, пока нужное не перестанет меняться, пробуждение очереди сразу после постановки, наблюдение ближайшего существующего каталога без рекурсии, отбор событий по имени, а не по пути (FSEvents называет путь без ссылок, `/private/tmp/…`), остановка при уничтожении службы.

Изменения устройства:

- Отбор событий перенесён из обратного вызова `notify` в поток наблюдения: набор имён меняется при замене ссылки. Чужие события срок объединения не продлевают (крайний срок вместо повторного `recv_timeout`): поток записей соседнего `state.db-wal` не откладывает перечитывание.
- Файл-ссылка: `link_chain(file)` — путь и цель каждой ссылки по порядку, относительная цель отсчитывается от каталога ссылки, предел 40 звеньев (петля обрывается). Для каждого звена наблюдается ближайший существующий каталог его пути, имена его пути входят в отбор. Правка цели приходит событием каталога цели, замена ссылки — событием каталога конфигурации под именем файла; после объединения наблюдение переносится до пробуждения очереди, поэтому правка новой цели не теряется.
- Ссылка в никуда: наблюдается ближайший существующий каталог пути цели; появление каталога цели переносит наблюдение на него, появление цели будит очередь. `link_chain` публичный: последний элемент — путь, который служба настроек (задача 5) читает и пишет.

Выбор вне буквы плана: чтение ссылки в никуда службой keymap осталось прежним — `fs::read_to_string` даёт `NotFound`, таблица по умолчанию без диагностики. Правило «Ссылка в никуда читается как отсутствие файла с диагностикой» для `keymap.toml` требует нового входа `shellio-keymap` (умолчания с диагностикой: `Keymap::rejected` оставляет прежнюю таблицу), а задача по своему пункту не меняет порт, снимок и тесты службы keymap. Находка записана в бэклог `.backlog/keymap-dangling-link-reads-without-diagnostic.md`; для `settings.toml` диагностику даёт служба настроек задачи 5.

Тесты — `config_watch::tests`, 7, без FSEvents: подставной бэкенд записывает наблюдаемые каталоги, события подаёт тест, каждое пробуждение очереди приносит набор каталогов; ожидание — каналом с крайним сроком 30 с, без `sleep`. Так тесты не зависят от доставки FSEvents (бэклог `adr-0018-keymap-watcher-tests-depend-on-fsevents.md`); настоящий FSEvents по-прежнему проверяют два прежних теста службы keymap. Покрыто: позднее создание каталога и события чужих имён (`state.db-wal`, `keymap.toml` рядом с `settings.toml`), правка цели файла-ссылки, замена ссылки на цель в другом каталоге и уход старой цели из отбора, относительная цепочка ссылок, ссылка в никуда с поздним созданием каталога цели и самой цели, петля ссылок, остановка потока при уничтожении наблюдения (поток роняет сигнал очереди) и при уснувшей очереди. Тест отбора `watch_events_concern_only_the_file_and_the_way_to_it` перенесён из службы keymap с прежними ожиданиями. Служба keymap держит `ConfigWatch` полем: её уничтожение — уничтожение наблюдения. 15 повторов тестов модуля подряд — все `ok` (0,41–0,43 с).

Рубеж: `make check-fast PKGS="shellio"` — код 0, 545 тестов, оба теста FSEvents службы keymap `ok` (`target/runs/20261203-settings-panel/task-4/check-fast.log`). После рубежа поправлен только перенос строки doc-комментария `keymap_service.rs`: `cargo fmt --all --check` и `cargo clippy -p shellio --all-targets --locked -- -D warnings` — код 0. Отдельный прогон тестов модуля — `target/runs/20261203-settings-panel/task-4/config-watch.log`.

## Task 5

Служба — `apps/shellio/src/settings_service.rs`: `SettingsService::start(runtime, config_dir, observe)` с первым снимком до возврата, порт `SettingsPort` (`current`, `subscribe`, `reload`, `change(Change)`, `set(key, value)`), изменения `Change::Set(key, value)` и `Change::CycleTheme`, отказы `SettingsError` с кодами `settings_unreadable`, `settings_write_failed`, `invalid_argument`, `unavailable` и сообщением строки статуса «settings.toml не записан: <причина>». Снимок — сам `shellio_settings::Settings` в `Arc`, отдельного представления нет: вид для провода строит задача 6.

Очередь. Задания `Reload` и `Change` идут одной очередью. Соседние перечитывания получают одно общее чтение, как у службы keymap; каждое изменение — своё чтение, правку и запись, поэтому два изменения подряд не теряют друг друга. Публикация — `send_if_modified` по равенству снимков: эхо собственной записи от наблюдения подписчиков не будит. Путь чтения и записи пересчитывается в каждом задании последним элементом `config_watch::link_chain`: ссылку могли заменить.

Запись: проверка вида значения (`invalid_argument`), сравнение с действующим значением снимка (равное — ответ прежним снимком без чтения файла и без публикации), чтение файла, `shellio_settings::edit`, временный файл `.settings.toml.<pid>.tmp` в каталоге цели (`create_new`, `0600`), `sync_all`, переименование на место, снимок `current.apply(новый текст)`. Каталог конфигурации, которого нет, создаётся рекурсивно с `0700`. При ошибке временный файл удаляется. Цикл оформления считается внутри задания от значения действующего снимка, порядок — `AppearanceChoice::next` ядра через сопоставление `Theme` ↔ `AppearanceChoice` (`next_theme`).

Чтение: файла нет или часть пути — не каталог — значения по умолчанию без диагностики (`apply(None)`); ссылка в никуда — `apply(None).rejected("ссылка ведёт в никуда")`: значения по умолчанию и находка `unreadable`; ошибка чтения и не UTF-8 — `rejected(причина)`: прежние значения и находка.

Выборы вне буквы плана:

- Находка ссылки в никуда — вида `unreadable` с причиной «ссылка ведёт в никуда»: нового вида находки в `shellio-settings` не заведено. Сообщение строки статуса — «settings.toml не прочитан: ссылка ведёт в никуда — действуют прежние настройки», хотя значения по умолчанию: прежними здесь считаются значения при отсутствии файла.
- Петля ссылок (последний элемент цепочки — снова ссылка) читается и пишется как ссылка в никуда с причиной «ссылки зациклены»: переименование на её место заменило бы ссылку.
- Сравнение с действующим значением идёт до чтения файла: выбор уже действующего значения при нечитаемом файле отвечает успехом без отказа — файл не трогается в обоих случаях. Пункт `write-refused` задачи 9 выбирает значение, отличное от действующего.
- Прежний файл при перезаписи сохраняет свои права; `0600` получает только новый файл.
- Проверка вида значения вынесена в `Key::accepts` (`crates/shellio-settings`): ей пользуются правка и служба, отказ `invalid_argument` не зависит от состояния файла.
- Главный поток получает снимок методом `Ui::settings` через общий `owner::feed_snapshots` (бывший `feed_keymap`, теперь обобщён по типу снимка): первый — до публикации сокета, в окне он лежит в ячейке `SETTINGS` (`window_ui::set_settings`). Получатели — `AppUi`, `shellio-owner-fixture`, `RaceUi` в `tests/mode_race.rs` и `LaunchUi` в тестах `owner.rs`. Порт службы главному потоку не передаётся: он нужен обработчикам `ui.appearance.*` задачи 7.

Тесты — `settings_service::tests`, 15, на временном каталоге без наблюдения (`observe: false`, применение через `reload`): старт без каталога и без файла, старт с файлом и перечитывание правки, нечитаемый TOML, запись с созданием каталога `0700` и файла `0600` без остатков временного файла, сохранение остального текста и прав файла, запись действующего значения (файл не создаётся, байты прежние, подписчики не будятся), запись в цель ссылки с сохранением ссылки, отказ на нечитаемом файле и не UTF-8, ссылка в никуда и петля ссылок, ошибка записи (часть пути — обычный файл), значение не того вида, два изменения подряд, цикл оформления от последнего принятого значения и после правки руками, остановленная служба.

Рубежи: `make check-fast PKGS="shellio-settings shellio"` — код 0, 591 тест (`target/runs/20261203-settings-panel/task-5/check-fast.log`); `make check-spikes` — код 0, 2072 теста (`target/runs/20261203-settings-panel/task-5/check-spikes.log`): `Cargo.lock` получил зависимость `shellio` → `shellio-settings`, крейт `shellio-settings` получил `Key::accepts`.

## Task 6

Провод — `crates/shellio-control/src/settings.rs`: `SettingsRequest` (`query.settings`, `settings.set {key, value}`, `settings.reload`, `settings.subscribe`) под ключом вида `settings` кадра, `SettingsView` (`version`, `values` — `key`, `value` JSON, `source` `default`/`file`, `diagnostics` — `line?`, `kind`, `reason`, `message`), ответ — `ok.settings`, кадр подписки — `settings`. Имя параметра и значение провод не разбирает: неизвестный параметр и `"sepia"` доходят до владельца и получают `invalid_argument`, а не `malformed_request`. Новые коды транспорта — `settings_unreadable`, `settings_write_failed`, `invalid_argument` (неповторяемые, код выхода 1); `unavailable` теперь отдаёт и сервер. `PROTOCOL` — 9, эталоны провода: 4 запроса, 2 ответа, 3 ошибки, прежние `hello` и `protocol_mismatch` с версией 9; утверждения версии в `tests/server.rs`, `tests/client.rs` и `apps/shellio/tests/owner.rs` подняты. Захардкоженной восьмёрки в `scripts/` и `conformance/` нет (поиск `"protocol": 8`).

Сервер — пятый параметр-порт `S: SettingsHandler` (`Server::start_with_services`; `start_with_keymap` остался с `WithoutSettings`). Порт сам переводит снимок в `SettingsView` (`fn view`): `AsRef<SettingsView> for Settings` в `apps/shellio` нарушил бы правило сирот. `settings.set` и `settings.reload` ждут порт под сроком `SETTINGS_TIMEOUT` (3 с), по сроку — `unavailable`. Клиент: `Expect::Settings`, `Stream::Settings`, `subscribe_settings`; `settings.set` считается повторяемым (не мутацией): то же значение даёт тот же файл, обрыв после отправки — `unavailable`, как в ADR.

Владелец — `owner::SettingsControl`: разбор `settings_service::parse_set` (JSON → `Key`/`Value`), запись через `SettingsPort::set`, затем ожидание применения. «Ответ после применения»: задача доставки снимков главному потоку (`SettingsControl::feed`, обёртка над `feed_snapshots`) после `Ui::settings` отмечает доставленный снимок в своём `watch`; ответ ждёт, пока отмеченный снимок `Arc::ptr_eq` действующему снимку службы. Единственный путь к главному потоку — эта доставка, поэтому более новый снимок не перекрывается старым; `send_if_modified` службы сохраняет `Arc` при отсутствии изменений, поэтому равное значение и перечитывание без правки отвечают сразу. По версии ответ не строится: снимок с новой диагностикой и прежними значениями версию не меняет. Тест — `owner::tests::settings_answer_after_the_main_thread_applied_the_snapshot`: доставка задержана семафором, ответа нет до её конца, ответ — последний доставленный снимок.

CLI: `shellioctl config list [--follow]`, `config get <параметр>`, `config set <параметр> <значение>`, `config reload`; `--json` общий. Значение `config set`: `true`/`false` — логическое, остальное — строка; вид проверяет владелец. Текст `config list` — «настройки версия N, параметров 2, диагностика K», строки «<параметр> = <значение>  [источник]», затем «! <сообщение>».

Имена keymap: `settings.set` (`args` `{key, value}` обязательны, проверка тем же `parse_set`) и `settings.reload` в `HOST_ACTIONS`; путь клавиши — `KeyAction::Settings(SettingsAction)`, окно исполняет его через порт службы (`Ui::settings_port`, ячейка `SETTINGS_PORT`, `window_ui::change_settings`): отказ — сообщение «settings.toml не записан: <причина>» в строке статуса. Названий в палитре и which-key у них нет.

Выборы вне буквы плана:

- `config get` неизвестного параметра: отдельного запроса нет, CLI читает `query.settings` и сам отвечает отказом `invalid_argument` «неизвестный параметр «x»» с кодом выхода 1 — тот же код и выход, что у `config set` неизвестного параметра от владельца; с `--json` — кадр `error` без номера. Текст `config get` — только значение (`dark`, `true`), с `--json` — кадр `query.settings` как есть.
- `settings.set`, `settings.reload` и `settings.subscribe` лежат в пространстве id плагина `settings`: они добавлены в закрытый список `HOST_NAMES_IN_PLUGIN_NAMESPACES` (`shellio-plugin-api`), тест ядра `host_names_stay_in_namespaces_closed_to_plugins` читает и `crates/shellio-control/src/settings.rs`. Без этого плагин `settings` (задача 14) мог бы объявить действие с именем команды хоста, а тест ядра не видел бы новых имён.
- Порт службы передан главному потоку уже здесь (`Ui::settings_port`), а не в задаче 7: исполнение `settings.set` и `settings.reload` с клавиши требует его, тест `every_action_of_the_table_and_of_the_registry_has_a_path` требует пути у каждого имени хоста.
- Текст «какие значения принимает параметр» вынесен в `Key::expected` (`shellio-settings`): им пользуются отказ правки и отказ `parse_set`.

Тесты: `crates/shellio-control/tests/settings.rs` (7: чтение без окна и ядра, запись и перечитывание с применённым снимком, коды отказов, срок службы — `unavailable`, отказ без `hello`/с областью/с негодным телом, подписка до `owner_leaving`, клиент); юниты `settings.rs`, эталоны `tests/wire.rs`; `apps/shellio/tests/owner.rs::shellioctl_config_calls_work_without_a_window` — CLI отдельным процессом у владельца без окна: `not_running` без владельца, умолчания, текст, `get`, отказ `get` и `set` неизвестного параметра и значения не того вида, запись с созданием файла и повтор действующего значения без правки, нечитаемый файл (`settings_unreadable`, файл прежний), ссылка в никуда (`settings_write_failed`, цель не создана), поток `--follow` до записи и `owner_leaving` с кодом 75, доменная ревизия прежняя; `key_actions::tests::settings_actions_take_the_service_path`, проверка `args` в `keymap_service`; разбор аргументов и текст вывода `shellioctl`.

Квитанция клавиши `settings.set` и `settings.reload` (`window_ui::change_settings`) пишется после публикации снимка службой, а не после его применения в окне: доставка снимка и квитанция идут разными задачами runtime. Сейчас это безвредно — окно снимок только хранит, клавиши по умолчанию у `settings.set` нет; передача задаче 7 это называет.

После рубежа: строки `hello` с версией 8 в тестах строгого разбора `tests/wire.rs` подняты до 9 (на разбор версия не влияет), `cargo test -p shellio-control --test wire` — 34 `ok`, clippy пакета — код 0. Находка вне задачи — `.backlog/shellioctl-keymap-list-text-without-final-newline.md`: текст `keymap list` без последнего перевода строки.

Рубеж: `make check-fast PKGS="shellio-control shellioctl shellio shellio-settings shellio-plugin-api shellio-core"` — код 0, 1299 тестов (`target/runs/20261203-settings-panel/task-6/check-fast.log`). Пакеты сверх названных задачей — те, что задача тронула: `Key::expected`, закрытый список имён хоста и тест ядра. `Cargo.lock` не менялся: `make check-spikes` не нужен.

## Task 7

Окно меняет выбор оформления только снимком службы настроек: `window_ui::set_settings` кладёт снимок в ячейку `SETTINGS` и зовёт `OwnerWindow::apply_settings`, который переводит `appearance.theme` в выбор и зовёт `set_choice`, если выбор сменился (тот же снимок, пришедший дважды, поколение не прибавляет). Ячейку пишет только доставка; `apply_settings` идемпотентен и зовётся ещё из `render_layout` и из завершения задания окна: снимок, пришедший раньше окна или заставший его занятым (`with_window` пропускает повторный вход), применяется при раскладке и до ответа. Первая раскладка в `create` даёт первый показ с сохранённым выбором; в `serve` первый снимок доставляется до активации.

Главный поток получает не порт службы, а `owner::SettingsControl` (`Ui::settings_port` заменён на `Ui::settings_control`, вызов перенесён за `SettingsControl::feed`). Новые методы: `SettingsControl::change(Change)` — запись и ожидание `applied()`, `reload_applied()`; `set` сервера и `reload` идут через них. Окно отдаёт задания одной функцией `submit_settings(SettingsJob, done)`: задача runtime ждёт `change`/`reload_applied`, затем в очереди главного потока вызывается `done`. Входы интерфейса (меню, кнопка, клавиша) показывают отказ в строке статуса («settings.toml не записан: <причина>», `settings_ending`), отказ сокета получает вызывающий. Применение к окну идёт только доставкой `feed`, поэтому ответ после `applied()` видит новое оформление, а второго пути применения, который мог бы откатить окно к более старому снимку, нет.

Входы. `handle` для `ui.appearance.set` и `ui.appearance.cycle` (меню, кнопка заголовка, клавиша, строка команд `:theme`) зовёт `on_appearance`: `appearance_change(command)` даёт `Change::Set(appearance.theme, …)` или `Change::CycleTheme`, квитанция кольца — после применения, отказ — `NotApplicable`. Сокет: `AppUi::ui_request` перехватывает `UiRequest::Command` оформления, на главном потоке под `UiGate` зовёт `window_ui::request_appearance` (без окна — `no_ui` до изменения, как раньше), ответ `accepted` с поколением приходит каналом из `done`, отказ записи — новым видом `UiRefusal::Settings(SettingsRefusal)`, который сервер переводит тем же `settings_error`, что у `settings.set`: `settings_unreadable` и `settings_write_failed` с кодом выхода 1. Коды уже есть в протоколе 9, провод и эталоны не меняются; `UiRefusal` теряет `Copy` и `Hash` (их никто не использовал). Так исполнено правило ADR-0007 «Отказы»: «отказ из интерфейса показывает строка статуса, отказ CLI видит вызывающий». Клавиши `settings.set` и `settings.reload` (`change_settings`) идут тем же `submit_settings`: их квитанция теперь тоже после применения — передача задачи 6 закрыта.

Сообщения. `show_keymap_note` обобщён в `show_file_note(ячейка, сообщение, fresh)`; `show_settings_note` берёт первое сообщение диагностики снимка (`Diagnostic::message` уже даёт тексты правила «Сообщения строки статуса») со своей ячейкой `SETTINGS_NOTE`. Исправный снимок убирает только своё прежнее сообщение; `render_layout` показывает сообщение снимка, пришедшего раньше строки статуса. Показанный отказ записи тоже ложится в `SETTINGS_NOTE`: после «не прочитан» → отказ «не записан» → исправление файла исправный снимок убирает текст отказа, а не оставляет его.

Выборы вне буквы плана:

- `UiRefusal::Settings` добавлен в `crates/shellio-control` (вне списка файлов задачи): иначе `shellioctl ui appearance` при отказе записи получал бы `accepted`, а ADR-0007 требует, чтобы отказ CLI видел вызывающий. Рубеж задачи поэтому включает `shellio-control`, тест `server::tests::ui_settings_refusal_keeps_the_settings_code`.
- Сообщение отказа записи уходит со следующим исправным снимком настроек, как сообщение ошибки файла.
- Выбор уже действующего оформления поколение окна больше не прибавляет: файл и окно не меняются. Сценарии ждут поколение после `ui cell`, а не после `ui appearance` (`conformance.sh` `set_cell`).
- Ответ `ui.cmdline.run` с `:theme …` по-прежнему приходит до применения: правило называет только `ui.appearance.*`; квитанция кольца — после применения. Чтения сразу после `:theme` в `scripts/e2e/` нет.

Тесты: `owner::tests::appearance_change_writes_once_and_answers_after_application` — старт с сохранённым выбором (первый снимок доставлен до возврата), цикл и выбор: каждый — одна запись (новый inode, свой ключ, комментарий на месте), ответ задержан до конца доставки и равен применённому снимку, выбор действующего значения файл не трогает и доставок не будит; `owner::tests::refused_appearance_change_keeps_the_choice` — нечитаемый файл: `settings_unreadable` с сообщением строки статуса, файл и применённый снимок прежние; `window_ui::tests::every_appearance_entry_gives_one_settings_change` — меню, имена keymap и CLI сводятся к одному изменению. Применение к окну AppKit и текст строки статуса модульным тестом не наблюдаются: их судят пункты `persist-appearance`, `bad-file`, `bad-value` и `write-refused` задачи 9.

Рубеж: `make check-fast PKGS="shellio shellio-control"` — код 0, 757 тестов (`target/runs/20261203-settings-panel/task-7/check-fast.log`).

## Task 8

Окно читает настройку внимания только из снимка службы: ячейка `CROSS_ATTENTION` удалена, `window_ui::cross_attention()` берёт `Settings::cross_attention()` из ячейки `SETTINGS` (до первого снимка — `false`). Её зовут разбор `attention_marks` (число на кнопке воркспейса, строки поповера, открытие поповера) и `ui.window.cross_attention`. `set_settings` сравнивает значение до и после замены снимка; при смене зовёт `show_attention`, `sync_workspace_popover` и прибавляет поколение, если выбор оформления этого не сделал. Ответ `config set` сокета ждёт доставку снимка главному потоку (`owner::SettingsControl::applied`, задача 6), поэтому `ui.window` и `ui.inspect` сразу после ответа видят новое значение.

Удалены: `UiRequest::Prefs` и `PrefsArgs` с их проводом (`crates/shellio-control/src/ui.rs`), охрана профиля и её тест (`owner::admit_ui`), эталон `request.ui.prefs.json` и запрос 78 в `tests/wire.rs`, разбор `shellioctl ui prefs` с справкой и тестами. `PROTOCOL` поднят до 10 этой задачей: удалённый вариант меняет провод (ADR-0007, «Протокол»); строки `hello` эталонов и тестов (`request.hello.json`, `response.ok.hello.json`, `tests/wire.rs`, `tests/server.rs`, `tests/client.rs`, `apps/shellio/tests/owner.rs`) подняты до 10, «прежний клиент» в тестах отказа — версия 9.

Сценарии. Шаг мира `prefs` в `conformance.sh` зовёт `config set workspaces.cross_attention true|false` вместо `ui prefs cross-attention on|off`; ожидания нет — ответ приходит после применения. `prefs_set` в `navigator.sh` зовёт `config set` по коду выхода без `ui_cmd` (CLI квитанции `ui.accepted` не пишет) и ждёт значение в `ui.window` прежним `prefs_is`. Сцена сверки после шага и так берёт новый профиль (`fresh_scene` → `build_scene` → `new_profile`), поэтому файл настроек в следующее состояние не попадает. Разбор флагов проверен бинарём без владельца: `shellioctl --json --timeout 2000 config set workspaces.cross_attention true` — `not_running`, код 69, не ошибка использования. Дымового прогона на бандле нет: задача без GUI-результата, сценарные пункты прогоняют задачи 9 и 10.

Выборы вне буквы плана:

- `docs/build.md` (шаг рецепта `cross_attention`, список служебных входов с явным профилем, описание `navigator.sh`), `docs/ux.md` (место хранения настройки) и комментарий `attention.rs` поправлены: они описывали удалённый `ui prefs`.
- Смена настройки обновляет открытый поповер воркспейса (`sync_workspace_popover`): разбор поповера читает тот же параметр, прежний `ui.prefs` поповер не обновлял.
- Комментарий шага в `prototype/js/conformance.js:382` не тронут: это правка прототипа задачи 17 (таблица «Правки прототипа этого плана»), правка `prototype/` требует полного `make passports`.

Тесты: `window_ui::tests::attention_follows_the_settings_snapshot` — без снимка и с умолчаниями разбор пуст, снимок с `cross_attention = true` даёт число 1 у другого воркспейса, следующий с `false` снимает его; `wire::unknown_variant_is_malformed` — `ui.prefs` даёт `unknown variant`; тест разбора `shellioctl` — `ui prefs cross-attention on` получает «неизвестный вызов».

Первые два рубежа упали на литералах версии 9: `hello_must_come_first` (`tests/server.rs`, ответ `hello`) и `errors_match_goldens` (эталон `error.protocol_mismatch.json`) — оба подняты до 10, `cargo test -p shellio-control` — все `ok`.

Рубеж: `make check-fast PKGS="shellio shellio-control shellioctl shellio-conformance shellio-e2e"` — код 0, 1129 тестов (`target/runs/20261203-settings-panel/task-8/check-fast.log`). `Cargo.lock` не менялся: `make check-spikes` не нужен.

## Task 9

`scripts/e2e/settings.sh` — восьмой сценарий по образцу `navigator.sh`: каркас (разбор аргументов, `ITEMS`/`STAGE`/`DONE_STAGE`, `record`, `conclude`, `write_result`, ловушки, уборка, `prepare`, `preconditions`) перенят из `navigator.sh` без изменений, кроме имени сценария и каталога прогона `target/e2e/settings/`. `ITEMS` — все 21 поведенческий пункт матрицы по порядку плана: 11 пунктов этапа 2 обязательны (`DONE_STAGE=2`), девять пунктов этапа 4 и `zones` этапа 5 получают `not_run` «пункт этапа N плана settings-panel». Порядок исполнения от порядка матрицы отличается: `write-creates` идёт первым (только тогда у профиля нет `config/`), `config-cli` — последним (закрывает окно).

Пункты:

- Правка руками — временный файл рядом с целью и `mv`; её ждёт опрос `config list` (`WATCH_MS` 5000). Ответы `config set`, `config reload` и `ui appearance` читаются один раз: они приходят после применения.
- Меню — `«Вид → Оформление → <пункт>»` через System Events (свой JXA с подменю), кнопка заголовка — AXPress по подсказке «Оформление: …» (поиск по `description`, `title` и `help`), клавиша — `Cmd-Alt-t` кодом. Квитанции: меню — `ui.appearance.dark` от `menu`, кнопка — `ui.appearance.cycle` от `button`, клавиша — `ui.appearance.cycle` от `key`.
- «Файл не тронут» судится подписью inode, временем правки и `cksum`. «Окно с первого кадра» — первое чтение `ui.window` после ready-hello без опроса: выбор и светлота `dark`.
- `write-keeps-file` судит построчное сравнение: изменилась ровно строка своего ключа, комментарий в ней на месте; `unknown-key` — точное совпадение байтов с ожидаемым текстом.
- `cross-attention`: причина `causes set` живёт в памяти владельца и перезапуск не переживает (прогон 3: «причина … не пережила перезапуск, ставлю её снова»). Сценарий читает `shellioctl causes` и при отсутствии ставит причину снова: после перезапуска судится сохранённая настройка — внимание в первом чтении `ui.window` и число 1 на кнопке при той же причине.
- Строка статуса показывает одну находку; `bad-value` и `unknown-key` судят `diagnostics` (`kind:line`) из `query.settings`.

Выборы вне буквы плана:

- `crates/shellio-e2e/tests/codes.rs` вне списка файлов задачи: рубеж `PKGS="shellio-e2e"` гоняет именно его. Добавлены `target_code_of_eight_scenarios_includes_the_eighth`, `settings_scenario_writes_result_json_without_a_bundle` (21 `not_run`, 11 обязательных); тест рецепта переименован в `makefile_runs_eight_scenarios_in_order` и проверяет `next $$seventh`, `$(E2E_SETTINGS)` и `combine` восьми кодов; каркас без бандла вынесен в общий помощник.
- `scripts/e2e/codes.sh` не тронут: сценарии он не перечисляет, `combine` и `next` от их числа не зависят. Правило «Место сценария» исполнено рецептом цели в `Makefile`.
- Нечитаемый TOML даёт находку `unreadable` со строкой ошибки разбора (`unreadable:1`), ссылка в никуда — без строки: первый прогон ждал `unreadable:-` для обоих и упал на `bad-file`; ожидание стало шаблоном `unreadable:[0-9]*` для текста и `unreadable:-` для ссылки.

Прогоны (AeroSpace запущен, pid 46478; исполнитель его не выключает, как в плане `status-line-v2`): копия сценария `task-9/settings-nowm.sh` с абсолютным `here` и `WINDOW_MANAGERS=(NoSuchWindowManager)` под `scripts/e2e/with-latin-input.sh`. Бандл — `make bundle` на HEAD задачи 8 (`bundle.log`).

- `run-1.log` — код 1 до первого пункта: предусловие прочитало `RussianWin` через 16 с после выбора ABC обёрткой (сборка `shellioctl`); повтор без правок источник прочитал верно.
- `run-2.log` (`target/e2e/settings/20261204-153244-9493/`) — `bad-file` `fail` и ошибка исполнения в `write-refused`: ожидание `unreadable:-` (выше).
- `run-3.log` (`target/e2e/settings/20261204-153337-11868/`, копия `result-3.json`) — код 0: 11 пунктов этапа 2 `pass`, 10 пунктов этапов 4 и 5 `not_run`; `codes.sh check` — код 0.

Рубеж: первый `make check-fast PKGS="shellio-e2e"` — код 2 на `cargo fmt --check` (`codes.rs`, `check-fast-1.log`); после `cargo fmt` — `task-9/check-fast.log`.

## Task 10

Итерация 2026-12-04, 15:38–16:20. Сырые данные — `target/runs/20261203-settings-panel/task-10/`: `head` (код — `5bb80f25`, задача 9), `check.log`, `check.times`, `e2e-1.log`, `e2e-1.code`, `e2e-1.start`, копии сценариев `*-nowm.sh` и их журналы `*-1.log`, `navigator-2.log`, `copies.sh`, `copies.times`, `conformance.dir`, ключи сверки `cur.*` разбором `target/runs/20261203-status-line-v2/task-14/keys.py`, сравнение пунктов `cmp.py`. Среда та же, что в задачах 9, 14, 19 и 21 плана `status-line-v2`: AeroSpace запущен (pid 46478), экран — только внешний «Redmi 27 NU» (масштаб 2, 60 Гц), процессы `dndmode --watch` (pid 87411) и `dndmode --style none` (pid 34403). Исполнитель их не останавливает.

### Проверки

- `make check` (15:39:14–15:40:29) — код 0: 2586 тестов пройдено, 0 упавших.
- `scripts/e2e/with-latin-input.sh make e2e` (`e2e-1.log`, `e2e-1.code` — 2) — бандл собран, `single-instance.sh` — код 0 (`target/e2e/single-instance/20261204-154036-25290/`), `appkit.sh` — ошибка исполнения на предусловии «запущен оконный менеджер AeroSpace» (`target/e2e/appkit/20261204-154111-28756/`), остальные шесть сценариев не запускались — как в базе.
- Копии `*-nowm.sh` из текущих `scripts/e2e/*.sh` (отличия только абсолютный `here` и `WINDOW_MANAGERS=(NoSuchWindowManager)`), `copies.sh` — копия `status-line-v2` задачи 21 с каталогом `task-10`; по одному под `with-latin-input.sh` на бандле прогона `make e2e` в порядке conformance, keyboard, navigator, settings, appkit, plugins, layout (15:41–16:13), затем повтор navigator (16:12–16:16).

База — копии задачи 21 плана `status-line-v2` в той же среде (журнал `20261203-status-line-v2.md`, «Task 21»; итог — ADR-0037, «Уточнено в `status-line-v2`»). Сравнение — по каждому пункту: статус и причина с нормализованными числами (`cmp.py`), для сверки — ключи и значения расхождений.

### Сверка

`conformance-nowm.sh` (`target/e2e/conformance/20261204-154133-30117/`) — код 1: `pass` 16, `fail` 48, `not_run` 1 (`voiceover-speech`) — статусы всех 65 пунктов как в базе. Ключей расхождения 233 против 321 базы: новых ключей нет, значения всех общих ключей совпали. Ушли 88 пиксельных ключей `icon_mask` светлых ячеек (`light-normal`, `light-high`) под вуалью sheet в `add-scan-results`, `root-taken`, `workbench-new`, `workspace-edit` — по 11 на ячейку; это класс внешнего экрана «вуаль sheet светлых ячеек». `report.json` светлых ячеек этих состояний есть, список `covered` тот же, что в базе: маски судились и совпали; состояния остаются `fail` по `::after` `fill` частей зон (причины пунктов отличаются от базы только этим). Четыре `conform-palette-*` — та же ошибка исполнения «чужое окно … над областью снимка», но окно другое: окно 20 процесса Dock (PID 88702) во весь экран, в базе — окно `dndmode` (PID 87411). Перенятый ключ `workbench-switcher` `zone.center.part.1.tabs.tab.1::after` (`underline`) на месте во всех ячейках. Шаг мира `prefs` (теперь `config set`) и переключение ячеек через `ui.appearance.*` новых расхождений не дали: `cell-override` — `pass`, `unjudged` пуст, `status.*` нет.

### Остальные сценарии

- `settings-nowm.sh` (`target/e2e/settings/20261204-160052-19807/`) — код 0: 11 пунктов этапа 2 `pass` (`persist-appearance`, `hot-reload`, `symlink-file`, `bad-file`, `bad-value`, `unknown-key`, `write-keeps-file`, `write-creates`, `write-refused`, `config-cli`, `cross-attention`), 10 пунктов этапов 4 и 5 — необязательные `not_run`.
- `keyboard-nowm.sh` (`target/e2e/keyboard/20261204-155242-86513/`) — код 3: 52 `pass`; `not_run` — `palette-latency`, `palette-latency-345` (экран 60 Гц), `exit-chord-hid`, `folder-drop-hid`. Против базы три `fail` щелчков `CGEvent` (`palette-open`, `palette-shadow-click`, `exit-chord-cancel`) стали `pass`; перенятый `palette-latency` — `not_run`, как в базе.
- `navigator-nowm.sh`, первый прогон (`target/e2e/navigator/20261204-155650-4393/`) — код 3: `workspace-popover` и `home` стали `pass` (в базе — `fail` щелчков), но `nav-cursor` — `fail`: «клавиша cursor-p:…-1: за 5000 мс квитанций UI с номером больше 22 — 0, ожидалось 1»; `keys.log` фиксирует отправленный код 38, квитанций нет. Чтения пункта: `front` — ok, `ui.mode` — режим `navigation` с панелью навигатора, ключевое окно продукта. Правки `navigator.sh` задачами плана (`git diff 44155f5f HEAD`) — заголовок, `prefs_set` и пункты внимания; `nav_focus`, `cursor_to` и `item_nav_cursor` не тронуты, навигатор не правился; повтор всей копии на том же бандле (`navigator-2.log`, `target/e2e/navigator/20261204-161250-45524/`) — код 0: 35 `pass`, `nav-collapse` — необязательный `not_run`. Потерянное нажатие без свидетеля — пункт `.backlog/nav-cursor-key-press-lost-once.md`.
- `appkit-nowm.sh` (`target/e2e/appkit/20261204-160105-21973/`) — код 3: `fail` — `snapshot-dark`, `contrast-cells`, `appearance-live` (тёмный тон внешнего экрана, медиана #111415 против #101011 — те же причины, что в базе: перенос оформления в файл задачей 7 их не изменил), `tabstrip-regimes`, `key-latency-60`; `list-click-label` стал `pass`.
- `plugins-nowm.sh` (`target/e2e/plugins/20261204-160452-35351/`) — код 3, статусы и причины как в базе (`demo-snapshot` — `fail` тёмной ячейкой, `voiceover-speech` — `not_run`).
- `layout-nowm.sh` (`target/e2e/layout/20261204-160847-40812/`) — код 3 против 1 базы: перетаскивания `CGEvent` (`move-drag`, `move-drag-body`, `resize-drag`) прошли, поэтому сценарий дошёл до конца: 19 `pass`, единственный `fail` — `layout-snapshot` тёмной ячейкой (как в базе), `voiceover-speech` и `system-contrast` — необязательные `not_run`.
- Отказа, которого нет в базе в той же среде, после повтора navigator нет ни в одном сценарии; щелчки и перетаскивания `CGEvent` в этот раз доходили, причина перемены в тех же трёх условиях среды не установлена. Правок продукта задача не делала.

### Исход

- `make check` — код 0.
- `make e2e`: цель — код 2 на предусловии AeroSpace, сценарии судились копиями по правилу задач `status-line-v2`. Пункты этапа 2 — все 11 `pass`. Перенятые пункты — как в базе или лучше: сверх базы прошли щелчки и перетаскивания `CGEvent`; не судились, как в базе, пиксельные поля внешнего экрана, тёмный тон снимков вне сверки, `palette-latency` (60 Гц), `tabstrip-regimes`, `key-latency-60` — получатель `.backlog/status-line-v2-formal-e2e-not-run-on-builtin-screen.md`.

## Task 11

Итерация 2026-12-04. Сырые данные — `target/runs/20261203-settings-panel/task-11/`.

### Компоненты

- `Toggle` (`crates/shellio-appkit/src/toggle.rs`): дорожка 30×18 с радиусом 9, `chrome-press` / `nav-chip`, ручка 14 цветом `nav-ink` в 2 от края, у включённого — сдвиг 12 (`toggle_paint`, `toggle_knob_frame`). Конечное состояние ставится сразу под `without_actions`, переход идёт поверх явными анимациями, как прокрутка полосы вкладок (`tab_strip/view.rs`): ручка — `transform.translation.x` от прежнего места к нулю, дорожка — вид `fade` прежнего цвета под ручкой, его `opacity` 1 → 0; длительность и кривая — `AppTheme::motion(Normal)`. Правило перехода — `toggle_animates`: только при смене состояния и `Motion::Normal`; `set_motion(Reduced)` снимает идущие анимации. Анимировать `backgroundColor` слоя напрямую не стал: значение `CGColor` в `fromValue` требует моста CF → `AnyObject`, а гаснущий вид обходится числами `NSNumber`; стиль узла дорожки при этом сразу называет новый цвет.
- `Radio` (`radio.rs`): круг 14, линия 1,25 `text-3`, выбранная — 4,5 `nav-chip` без заливки (`radio_line`), перехода нет, как у `.radio`.
- `Chip` (`chip.rs`): высота 20, поля 7, радиус `pill` (не больше 10), кегль `small`; тоны `Plain` (`.chip`), `Info`, `Wait`, `Ok`, `Err` по парам токенов `status_*_tint` и `accent_nav_line` / `status_warn` / `status_ok` / `status_error` (`chip_paint`). Подложку, подпись и место подписи даёт общий код плашки строки крошек (`crumb_bar::new_chip`, `name_chip`, `chip_width`, `place_chip`); сам `crumb_bar.rs` не менялся. Ширина — `chip_width` от `attributedStringValue().size()` поля, округлённая вверх: замер `chip_typeset_width` по строке без атрибутов идёт с кернингом шрифта, а поле рисует `spaced_text` с `NSKern` 0, то есть без кернинга и шире (ниже, «Дымовой прогон»).
- Нажатие: общий класс `ShellioPressPlate` (`toggle.rs`) — щелчок и `AXPress` зовут функцию владельца; без неё `mouseDown:` уходит суперклассу, то есть строке под контролом (задаче 12 это нужно для намерения строки). `CheckBox` устроен так же, но глотает щелчок без функции — для флажка таблицы это верно, для контрола в строке нет.
- AX: `Toggle` — роль `AXCheckBox` с подролью `AXSwitch`, значение 0/1; `Radio` — `AXRadioButton`, значение 0/1; `Chip` — `AXStaticText`, значение — подпись, поле подписи не отдельный элемент. Узлы: `Toggle` + `ToggleKnob` (`<ck>`, `<ck>.knob`), `Radio` (`<ck>`), `Chip` + `Label` (`<ck>`, `<ck>.label`); у переключателя и радио `facts.selected`.

### Ключи

- Шаблоны `zone.{zone}.part.{n}.body.row.{n}.toggle`, `.toggle.knob`, `.radio` (строка тела панели, куда задача 12 ставит контрол); плашка тела — прежние `body.chip`, `body.chip.{n}` с `.label`.
- `cdp::kind_of`: правило «радио, переключатель и ручка — плитки» распространено с выбора тела sheet на строку тела (`switch_owner`). Файла `cdp.rs` нет в списке задачи, но без него новые ключи прототипа получили бы вид `Text` вместо `Plate`.

### Галерея

- Новая страница галереи — новый запрос провода `gallery.*` (как `gallery.calibration`): `shellio-control`, `shellioctl`, версия протокола и эталоны; их нет в задаче, а провод план меняет только в задачах 6 и 8. Поэтому контролы — участок существующей сцены компонентов: `Layout::controls` под приёмником ввода в подложке с фокусом, 372×46 (ряд переключателей и радио высотой 18, зазор 8, ряд пяти плашек высотой 20). «Обе темы» — существующее переопределение `gallery theme`; `Controls::set_theme` получает и движение. Участок держится дальше 4 точек от соседей и участков оракула `appkit-expect` (тест `controls_stay_clear_of_their_neighbours_and_the_oracle_regions`).

### Дымовой прогон

`make bundle`, владелец `--gallery` через `open -n` с временным `SHELLIO_STATE_DIR` (`/tmp/shellio-e2e.task11.*`, удалён), `gallery cell light|dark normal`, `ui inspect`, снимок `screencapture -l` окна; остановка — `SIGTERM` PID из `ui.window`.

- Первый прогон (`inspect-*.json`, `gallery-dark.png`): 16 узлов контролов в обеих темах, заливки и линии — токены ячейки (светлая `info-tint` #E3E9F1, тёмная #262D36 и т. д.), роли `AXCheckBox` и `AXRadioButton`, `selected` по фикстуре, `animation_keys` 0. Подпись «Готово» нарисована «Готов»: `truncated: true` у `gallery.chip.ok.label`.
- Второй (`inspect2-*.json`): ширина округлена вверх — подпись всё ещё обрезана; причина — замер с кернингом против рисунка без него (выше). Та же разница у плашек строки крошек — `.backlog/crumb-chip-width-measured-with-kerning.md`.
- Третий (`inspect3-*.json`, `gallery3-{light,dark}-crop.png`): обрезанных подписей нет в обеих темах.

Переход переключателя на живом окне не наблюдался: у контролов галереи нет функции нажатия (намерение галереи — новый вид записи `IntentKind` провода). Правило перехода закрывает тест `toggle_animates`, путь `set_motion(Reduced)` снимает анимации по их ключам.

Освобождение (`rebuild-*.json`, `stats.json`): три `gallery rebuild` подряд — прежние деревья 1–3 по 265 наблюдаемых объектов, живых 0; `ShellioPressPlate` создано 16, освобождено 12 — живы четыре контрола текущего дерева. Тот же счёт ведёт пункт циклов `appkit.sh`.

### Узлы

Состав узлов — чистые функции `toggle_keys`, `radio_keys`, `chip_keys` поверх `PartKey::parts` (`toggle.rs`): корень `<id>` с ключом `<ck>`, части `<id>.<суффикс>` с ключами `<ck>.<суффикс>`; `inspect_keyed` каждого компонента строит узлы по ним. Тесты закрывают оба варианта — с ключом и без: галерея зовёт `inspect_keyed` без ключа, путь с ключом в продукте первой исполнит задача 12.

### Рубеж

`check-fast.log` — первый прогон до правки ширины плашки, код 0 (1088 тестов); `check-fast-2.log` — после неё, код 0 (1088); `check-fast-3.log` — после выноса состава узлов, код 0 (1091 тест).

## Task 12

Итерация 2026-12-04. Сырые данные — `target/runs/20261203-settings-panel/task-12/`.

### Строка с контролом

- `ItemRow::control: Option<ItemControl>` — `Toggle(bool)` или `Radio(bool)`; имя `RowControl` уже занято выбором sheet (`sheet_rows`), поэтому `ItemControl`. Правило выбора плана исполнено: новое поле `ItemRow`, нового компонента списка нет.
- Место справа: число, контрол, кнопки через 6 (`item_row_slots`, слот `control`); высота части справа — наибольшая из частей. Прежняя формула высоты (`body` без кнопок, иначе `max(22, body при числе)`) даёт те же значения, кадры прежних тестов не менялись, им добавлено только `control: None`.
- Вид строки держит один `Toggle` и одну `Radio` на весь срок вида (правило «Один элемент управления переиспользуется»), ненужный скрыт. Переход переключателя идёт, только если вид показывает ту же строку с тем же видом контрола; переиспользованный под другую строку вид ставит состояние сразу (`Toggle::set_on_now`, крейтовый). AX-имя контрола — название строки (`set_label` у обоих: имя задавалось только в `new`). `Toggle::new` требует `&App`, у `RowViews::make` есть только маркер потока — `App::at(mtm)`.
- Намерение: нажатие контрола (щелчок и `AXPress`) — `ItemIntent::Toggle { id }` через чистую `control_intent` по показанной строке; общий для замыкания и вида `shown` стал `Rc<RefCell<…>>`, как `id` флажка. Строку нажатие не выбирает — как флажок и кнопки строки. Без функции нажатия `AXPress` подложки вернул бы `false`, поэтому от строки (`mouseDown:` суперкласса) намерение не ведётся.
- Высота — выбор владельца на весь список: `ItemListState::height: RowHeight { tall, sub }`, по умолчанию обычная с подписью (прежние 36 при `LINES`). Выводить высоту из строк (`any(has_sub)`) не стал: пустой список сменил бы шаг страницы `row_height()` каталога. Высокая строка — отступ 5 (`.row.tall`): с подписью 42, без неё 28. Смена высоты подмешивается в ревизию каждой строки (у высоты по умолчанию ревизия прежняя), список перезагружает строки и зовёт `noteHeightOfRowsWithIndexesChanged` (`apply_rows`).
- Узлы: `<id>.toggle` и `<id>.toggle.knob` или `<id>.radio` под частью справа `<id>.trail`; ключи — от ключа строки (`<ck>.toggle`, `<ck>.toggle.knob`, `<ck>.radio`), как шаблоны задачи 11; состав — чистая `control_node`.

### Наведение

- Слежение за указателем — область `ListRow` (вид строки таблицы) во всю строку; подложка контрола своей области не заводит, `mouseEntered:`/`mouseExited:` строки от подвидов не зависят.
- Выбор тона вынесен из `drawBackgroundInRect:`/`drawSelectionInRect:` в чистую `row_tone(hover, selected)` и `RowTone::fill` (`components/virtual_list/view.rs`): покой — без заливки, наведение — `hover`, выбранная (и под указателем) — `sel`. Рисование зовёт эту функцию; тест — в обеих темах.

### Движение

`ViewCtx` и `PluginView` движения не несут (`set_motion` зовут только плиты `home_ui`/`layout_ui` и галерея). `ItemList::set_motion` добавлен; до его вызова переход переключателя не идёт (`Motion::Reduced`): Reduce Motion не нарушается, обычное движение без проводки контракта не включается. Проводку движения в тело плагина — задаче 13 или 15.

### Окно

Потребителя строки с контролом в продукте пока нет (каталог проектов контролов не показывает), поэтому щелчок по контролу, `AXPress`, наведение на строку с контролом и переход переключателя на окне не наблюдались; дымового прогона в задаче нет. Закрыто чистыми тестами раскладки, намерения, ключей и тона; первое наблюдение — вид настроек (задачи 15 и 17).

### Рубеж

`check-fast.log` — `make check-fast PKGS="shellio-appkit shellio plugin-projects"`, код 0, 1078 тестов: единственный потребитель `ItemRow` — `plugins/projects` (литерал строки, состояние списка, `match` намерений с новой веткой `Toggle`).

Не проверено: анимационная ветка `show_control` предполагает, что `reloadDataForRowIndexes` возвращает строке тот же вид; если таблица отдаёт другой вид из очереди, переход не играет (состояние верное, перехода нет). Каждый вид строки списка проектов теперь держит скрытые `Toggle` и `Radio`; на окне этот путь исполнят дымовые прогоны задач 16 и 17.

## Task 13

Итерация 2026-12-04. Сырые данные — `target/runs/20261203-settings-panel/task-13/`.

### Проекции

- `shellio-plugin-api`: собственные типы `SettingsProjection { version, theme: ThemeView, cross_attention }` и `ZonesProjection { left, right, bottom }`, константы `SETTING_THEME`, `SETTING_CROSS_ATTENTION` и `SettingsProjection::set_args` для `args` намерения. От `shellio-settings` crate не зависит, `Cargo.lock` не менялся. Перевод из снимка службы — `projections::settings`, как перевод причин.
- Проекции в `Projections` не вошли: тот кэш строится один раз на воркспейс и ревизию ядра, а видимость зон принадлежит рабочей области панели, и снимок настроек ревизию ядра не трогает. Поэтому две отдельные проекции и два метода `PluginView::settings` и `zones` — как `set_keyboard` у `Bodies`.
- Видимость зон — `projections::zones(state, panel)` по раскладке рабочей области записи панели, а не по показанной сцене: строки описывают область, где стоит панель, и следуют за её переносом. Предикат один с кнопкой зон: `button_shown` разделён, общая часть — `scene::layout_shown`; случай пустой рабочей области (`no_panels`) у области с панелью настроек не наступает. Пустая зона читается `false` — её переключение даёт прежний отказ пустой зоны.
- Доставка: `Bodies::set_settings` зовёт `settings` у тела, получившего другой снимок (равенство включает версию: новый снимок с прежними значениями тело тоже получает), новое тело получает снимок при построении (`Build::settings`); `Bodies::sync` сравнивает видимость зон с полученной телом и зовёт `zones` по событию раскладки и после переноса. Home получает настройки (`HomeHost::set_settings`) и пустую видимость зон: рабочей области у него нет.
- «Ответ после применения»: `OwnerWindow::apply_settings` теперь отдаёт проекцию раскладке (`LayoutUi::set_settings`) синхронно; он вызывается из `set_settings`, из `submit_settings` до `done` и из `render_layout` (так новая раскладка получает снимок до первой доставки тел).

### Намерения

- Пять намерений закрытого списка: `settings.set`, `layout.toggle.navigator`, `layout.toggle.right`, `layout.toggle.bottom`, `workbench.switcher` (имена — ADR-0008, «Уточнено в P1.8»). `layout.toggle.side` и `plate` в список не вошли: строки «Общие» называют левую, правую и нижнюю зоны.
- Путь — новый `Lane::Action`: `action_intent` разбирает намерение тем же разбором, что привязку клавиши (`key_actions::settings_set`, `UiCommand::from_keymap_name`), и даёт `HostIntent::Settings(SettingsAction)` или `HostIntent::Ui { command, workbench }`. Окно исполняет их тем же обработчиком: `submit_settings(settings_job(action))`, как `change_settings` клавиши, и `handle(app, command, None)`, как клавиша, меню и CLI `ui`.
- `run_host_then`: `settings.set` отвечает виду и пишет квитанцию клавиши в колбэке службы после применения снимка; отказ записи показывает строка статуса и сообщение уходит со следующим исправным снимком (`SETTINGS_NOTE`), код отказа — тот же, что у CLI (`settings_unreadable`, `settings_write_failed`, `invalid_argument`, `unavailable`). Остальные оконные намерения — прежний синхронный `run_host`.
- Переключение зоны несёт рабочую область панели (`route` берёт её из записи панели, `route_in` получил параметр `bench`, Home передаёт `None`): если окно показывает другую область или Home, отказ `stale` — иначе `on_toggle` переключил бы зону показанной области. `workbench.switcher` проверяет только активный воркспейс, как остальные оконные намерения.

### Движение

Передача задачи 12 закрыта здесь: `ViewCtx::motion` и `PluginView::set_motion` (по умолчанию пустой). `LayoutUi::set_theme` и `HomeHost::set_theme` зовут его рядом с `set_theme`. Чтобы не превысить предел параметров clippy, `Body::build` принимает `Seed` (всё, что даёт хост, кроме токенов работы).

### Тесты

- `bodies::settings_and_zones_reach_bodies_with_the_snapshot_and_the_layout`: снимок при построении, один вызов на новый снимок у каждого тела, повтор снимка без вызова, скрытие левой зоны — один вызов `zones`, событие без изменения зон — без вызова.
- `intents::settings_intents_take_the_handler_of_the_key_and_the_cli`: `settings.set` даёт то же `SettingsAction`, что `recognize` привязки, и те же ключ и значение, что `parse_set` сервера CLI; зоны и переключатель — тот же `UiCommand`, что у привязки; Home — без рабочей области. `settings_intents_refuse_wrong_fields_before_the_window`: неизвестный параметр, значение не того вида, лишнее поле, аргументы у действия без аргументов — `invalid_args`.
- Закрытый список: `Intent::ALL` — 29, `layout.toggle.side`, `plate` и `settings.reload` вне списка; `closed_list_is_the_catalog_without_untargeted_commands` перечисляет пять намерений пути `Action`; `plugin_contract::settings_intents_are_actions_of_the_keymap` — каждое из них распознаёт разбор keymap.

### Рубеж

`check-fast.log` — `make check-fast PKGS="shellio-plugin-api shellio-plugin-view shellio plugin-navigator plugin-projects plugin-demo-list plugin-demo-native plugin-terminal"`, код 0, 912 тестов: плагины — потребители `PluginView` и `ViewCtx`.

Не проверено на окне: намерения пока никто не шлёт (плагина настроек нет до задачи 14), проводка `run_host_then` и `apply_settings` закрыта сборкой и чистыми тестами; первое наблюдение — дымовые прогоны задач 16 и 17.

Решения, оставленные дальше: путь выбора строки «Оформление» (`ui.appearance.set` по ADR-0008 против `settings.set appearance.theme` закрытого списка) — задаче 18; квитанции намерений вида на `l`/`Enter` нет — пунктам задачи 20.


## Task 14

### Манифест

- `plugins/settings` (`plugin-settings`): `PerApp`, центр по умолчанию, все четыре зоны, `min_size` 300×200, `list_keys` и `filter`, без ввода, `state_version` 1, значок `gear` (прототип). Клавиш по умолчанию нет: `h`, `l`, `Enter` и движения — действия `list.*` хоста, `Space ,` и `Cmd-,` — `panel.open.settings` задачи 16.
- Действия: `settings.section {id}`, `settings.back {}` и третье — `settings.cursor {section, area, row}`. Названий у всех трёх нет: в палитру и which-key они не входят, и перенятые паспорта палитры задачи 16 строк не получают (раздел «Сверка с прототипом» называет только группу «Панели»).
- Почему третье действие: единственный путь записи данных панели из вида — `PanelRequest::Command` своего плагина (`crates/shellio-plugin-view/src/sink.rs:14`), а план и ADR-0008 кладут в данные панели раздел, область и строку, и пункт `restore` судит их после перезапуска. `settings.section` открывает содержимое, `settings.back` возвращает к списку, а движение `j`/`k` в списке (раздел под курсором) и в содержимом (строка) ни одним из них не записать. Образец — скрытое `demo-list.select`. Отвергнуто: необязательные поля `area` и `row` у `settings.section` — одно действие с двумя смыслами и CLI `panel command settings.section` с неочевидными аргументами.

### Данные панели

- `State { section, area, row }`: закрытые перечисления с именами прототипа (`general`, `appearance`; `list`, `content`; `workbench`, `zone-left`, `zone-right`, `zone-bottom`, `cross`, `system`, `light`, `dark`), `deny_unknown_fields`, инвариант «строка из раздела курсора» — иначе `state_corrupt`.
- Строка хранится id, а не номером: фильтр сдвигает номера. Курсор, чьей строки нет в выдаче (строка «Рабочая область» без области, фильтр), читается как отсутствие позиции: движение ставит его на первую показанную строку.
- Фильтр в данные панели не входит (прототип: `p.filter` отдельно от `p.state`, `navigate` и `back` его снимают): текст строки фильтра хоста вид передаёт функциям модели параметром.
- `init` без контекста — список разделов на «Общих»; с `{section}` — содержимое раздела (прототип: `opts.section` ставит `area = content`). `reopen` и `settings.section` открывают раздел; тот же раздел в содержимом сохраняет строку под курсором и данных не меняет (прототип сбрасывает строку на первую — расхождение без следа в паспорте: `reopen` в рецептах плана нет). `settings.back` сохраняет раздел и строку.

### Раздел «Оформление» до задачи 18

Признак `Model::appearance`: `Model::SHIPPED` (поставка, `false`) регистрирует `entry()`, `Model::FULL` — тесты. Скрытый раздел: отказ `section_unknown` у `init`, `reopen`, `settings.section` и `settings.cursor`; разбор сохранённых данных признак не видит и раздел принимает, а список разделов его не показывает. Задача 18 меняет `SHIPPED` одной строкой.

### Строки

- Тексты, значки и порядок — прототип и правила плана «Раздел «Общие»» и «Раздел «Оформление»»: «Рабочая область» (`grid`, подпись «<проект> / <область>» из маршрута `Projections` — `workbench_label`), три зоны с «Показана»/«Скрыта» и переключателем, «Показывать внимание других воркспейсов» с подписью прототипа; «Системная тема» (`appearanceSystem`), «Светлая тема» (`sun`), «Тёмная тема» (`moon`) с радио-кнопкой. Пояснение «Контраст и движение берутся из настроек системы.», заголовок «Разделы», пустые выдачи «Раздел не найден» (список, прототип) и «Ничего не найдено» (содержимое), «Сбросить фильтр», «К разделам» — константы модели для вида.
- Действие строки — намерение закрытого списка с `args` (`Ask`): `workbench.switcher`, `layout.toggle.navigator|right|bottom`, `settings.set` с противоположным значением внимания. Строки «Оформление» — пока `settings.set appearance.theme`: выбор пути (`ui.appearance.set` по ADR-0008) и тест равенства оставлены задаче 18, как записала задача 13.
- Контрол строки — свой тип модели `Control::{Toggle, Radio}`: тип строки списка компонентов модели недоступен (тест `model_imports.rs`).

### Фильтр и курсор

- Совпадение — перенос `S.match` прототипа (`prototype/js/core/util.js:14`): подстрока или буквы запроса по порядку без учёта регистра. Общего сопоставителя в `shellio-plugin-api` нет (`search.rs` ранжирует строки поиска хоста). Следствие переноса: «зона» находит и строку внимания (буквы по порядку в названии и подписи) — тест записывает это поведение.
- Разделы фильтр сужает только с курсором в списке, строки содержимого — всегда (прототип: `sectionList`, `rows`). Строка ищется по «название подпись».
- `Model::step` — движения списка своим перечислением `Move` (тип движений контракта вида модели недоступен): в списке курсор — раздел, смена раздела сбрасывает строку на первую (прототип `move`), в содержимом — строка. `refilter` переносит курсор на первый показанный, если раздел или строка выдачу не прошли; пустая выдача курсор не трогает. `activate` (`l`, `Enter`): в списке — открыть раздел под курсором (или первый показанный), в содержимом — намерение строки.

### Представления

- `contract::judge` требует вариант из таблицы зоны и класса размера, а порог 620 лежит внутри `Regular` (480–1100): вариант от ширины не зависит, как `wide_table` каталога. Варианты: `drill` — левая и правая зоны и класс `Narrow` центра и низа; `columns` — центр и низ в `Regular` и `Wide`; `bar` — центр и низ в `ShortBar`.
- `layout(geometry)`: колонки только в центре и внизу вне `Narrow` и от 620 точек, колонка 210 в `Wide`, иначе 180; строки высокие вне `ShortBar`. Регионы: вглубь — один регион области курсора (`sections` или `content`) на всё тело, в колонках — `sections` шириной колонки и `content` за линией `METRICS.line`. Каждое действие прямое.
- `min_size` 300×200 — класс `ShortBar` уже 620 точек: вглубь, строки обычной высоты.

### До регистрации

- `apps/shellio/tests/model_imports.rs`: исключение `UNREGISTERED = ["settings"]` только в сравнении каталогов с реестром; запрет импортов модели и проверка `forbid(unsafe_code)` и модуля `view` плагин покрывают. `view.rs` — нейтральная карточка `NeutralFactory`, как у `plugin-terminal`.
- Вне списка файлов: `apps/shellio/tests/dependency_graph.rs`. Первый прогон рубежа (`check-fast-1.log`, код 2) уронил `walk_sees_the_dependencies_that_exist`: тест требует, чтобы приложение доходило до каждого плагина `plugins/`, а незарегистрированный `plugin-settings` в зависимостях приложения появится только задачей 16. Исключение того же правила `UNREGISTERED = ["plugin-settings"]` снимает только эту проверку; запреты графа (`plugins_do_not_reach_each_other_the_core_or_apps`) и остальные проверки обхода плагин покрывают. Задача 16 убирает оба исключения.

### Тесты

27 тестов `plugins/settings/src/model/tests.rs`: манифест и регистрация (`Registry::build`, `check_examples`), данные панели и инвариант, скрытый раздел, `reopen`, три действия и отказы, строки обоих разделов из проекций и подпись области, фильтр, пустая выдача, движения, `refilter`, `activate`, `layout` на границах 619/620, 1099/1100, `ShortBar` и `min_size`, регионы, таблица вариантов 16 пар и контракт геометрии на фикстурах раскладки обеих моделей.

### Рубеж

`target/runs/20261203-settings-panel/task-14/`: `check-fast-1.log` — код 2 (`dependency_graph`, см. «До регистрации»); `check-fast.log` — `make check-fast PKGS="plugin-settings shellio"`, код 0, 599 тестов; `check-spikes.log` — код 0 (`Cargo.lock` получил пакет `plugin-settings`).

## Task 15

### Вид

- Чистое ядро `Screen` (модель, курсор `Shown`, обстановка `Facts`, фильтр) переводит намерения хоста и щелчки в запросы `Out::Cursor` и `Out::Ask`; `Face` решает, что показать, `frames` — где стоят части. Оболочка `SettingsView` раскладывает компоненты: две `ContextBar`, три `ItemList` (разделы, содержимое, строка предпросмотра), два `EmptyState`, `Rule`, две `Caption`, три `Chip`. Компоненты строятся один раз; перенос панели меняет только кадры и состояния, строки не пересоздаются (id строк — `SectionId::id`, `RowId::id`).
- Раскладка: колонки и высота строк — `model::layout(geometry)`, область вглубь — курсор тела, поэтому открытие раздела не ждёт данных панели. Тест `frames_take_the_regions_of_the_model_presentation` сверяет кадры колонок с регионами `Model::adapt` на семи геометриях и трёх курсорах.
- Курсор: тело показывает свой курсор сразу и записывает его `settings.cursor`, `settings.section` и `settings.back`; данные панели подтверждают записи по образцу `demo-list` (`Shown { sent, settled }`): данные первой записи не возвращают курсор второй, отказ возвращает курсор данных. Значения переключателей и радио-кнопок — только проекции: изменение уходит `PanelRequest::Intent`, вид контрол сам не переключает (правило «Один источник»).
- Ввод: движения `list.*` → `Model::step`; `l` и `Enter` → `Model::activate` (в списке — `settings.section`, в содержимом — намерение строки); `h` → `settings.back`. Щелчок по разделу открывает его, по строке содержимого — курсор на строку и её намерение (прототип `activate`); нажатие контрола (`ItemIntent::Toggle { id }`) — намерение строки с этим id без движения курсора. Кнопка «К разделам» — то же, что `h`. `resolve_args`: `settings.back` → `{}`, `settings.section` → раздел курсора, `settings.cursor` → курсор.
- Фильтр живёт в виде: его снимают открытие раздела, «К разделам», «Сбросить фильтр» и `reopen` с разделом (прототип: `navigate`, `back`, `clearFilter`); `filter_text` отдаёт текст вида, `filterable` — всегда.
- Узлы `inspect_keyed` от ключа тела: `toolbar` с подписью `toolbar.title`, `detail.toolbar` с `detail.title` и кнопкой `detail.back`; строки обоих списков и строка предпросмотра — `row.<n>` одним счётом сверху вниз через колонки (`shift_row_key` сдвигает номера второго списка); `divider.1`; `empty` у пустой выдачи области курсора (вторая пустая выдача колонок ключа не получает); `note.1`, `section.1` (`.title`), `chip.<n>` (`.label`). Шаблонов `toolbar.title`, `detail.title` и `detail.back.label` в `crates/shellio-conformance/src/keys.rs` нет: их согласует задача 17 вместе с `data-ck` прототипа.

### Решения

- «К разделам» показана только в классе `Narrow`, как в `settings.js` (`geo.size === 'Narrow'`), а не во всяком представлении вглубь, как пишет правило «Представления»: эталон — прототип (ADR-0037). Назад везде ведёт `h`. Меняется одной строкой `Face::content_bar`.
- Пояснение и заголовок предпросмотра — новый компонент `shellio_appkit::Caption` (`.sec` и `.row-s` в `.pad`): компонента текста в теле панели в `shellio-appkit` не было, сырые `objc2` в плагине запрещены. Стиль заголовка — те же константы, что у заголовков sheet (`SECTION_HEIGHT`, `SECTION_KERN`, `SECTION_PAD`). `Chip::set_hidden` добавлен: плашки предпросмотра прячутся вместе с разделом.
- Блок предпросмотра стоит под списком строк, список — высотой своих строк (у «Оформления» три строки, прокрутки нет); при пустой выдаче фильтра блока нет, прототип оставляет его и под пустой выдачей. Форму блока по эталону доводит задача 18.
- Отвергнуто: строки пояснения и предпросмотра в самом списке содержимого — курсор и счёт строк шли бы через них.

### Расхождения для видимых задач

- `EmptyState` всегда рисует значок (взят `filter`, как у каталога), у `K.empty` настроек прототипа значка нет — состояние `settings-filter-empty` задачи 19.
- Подпись строки контекста — `ContextItem::Text` весом 500, у `K.ctx('Разделы')` прототипа вес обычный — сверка задачи 17.
- Промежуток плашек предпросмотра `CHIP_GAP` 4 — пробел строки `.pad` на глаз, мерит задача 18.

### Вне списка файлов

- `plugins/settings/Cargo.toml` (зависимость `shellio-appkit`) и `Cargo.lock` (одна строка) — поэтому в рубеже `make check-spikes`.
- `crates/shellio-appkit/src/caption.rs` (новый), `lib.rs`, `piece.rs` (`Piece::Caption`), `chip.rs` (`set_hidden`).

### Не наблюдалось

Плагин не зарегистрирован: окна с панелью нет, дымового прогона нет. Щелчок и `AXPress` контрола, наведение на строку с контролом, переход переключателя (тот же `ItemRowView` после `set_state`), вид пояснения и предпросмотра на окне — передача задачам 16 и 17.

### Тесты

21 тест `plugins/settings/src/view/tests.rs`: три представления и их кадры, колонка 180 и 210, `ShortBar`, совпадение кадров с регионами модели, пояснение и предпросмотр «Оформления», плашки, пустые выдачи с кнопкой обычного варианта (`EmptyAction::kind()`), «К разделам» плоским вариантом только в `Narrow`, движения и их запросы, намерения строк, нажатие контрола по id, щелчки, фильтр и его снятие, подтверждение курсора данными, уход строки курсора со сменой обстановки, контракт намерений `check_intents` на зонах и областях, `resolve_args`, `page`, сквозной счёт ключей строк, строки из модели, фабрика. 2 теста `caption.rs`: высоты и ключи.

### Рубеж

`target/runs/20261203-settings-panel/task-15/`: `check-fast-1.log` — код 2 на `cargo fmt --check` (переносы строк вида и тестов), после `cargo fmt` — `check-fast.log`, `make check-fast PKGS="plugin-settings shellio-appkit shellio"`, код 0, 1053 теста; `check-spikes.log` — код 0, 2072 теста.

## Task 16

### Регистрация и клавиши

- `plugin_settings::entry()` и `view::factory()` стоят в `apps/shellio/src/plugins.rs` после «Все проекты» и до демо: порядок прототипа (`index.html`: `settings.js` перед `demo.js`). Тот же порядок — в каталогах сцен `p15` и `p17` и в `CATALOG` `scripts/e2e/plugins.sh`. Исключения `UNREGISTERED` в `model_imports.rs` и `dependency_graph.rs` удалены. `plugin_contract.rs`: настройки объявляют `list_keys` и `filter`, их контракт намерений — тест вида `every_declared_intent_is_handled_in_every_zone_and_area`.
- Клавиши по умолчанию: `<leader>,` в `navigation` сразу за `<leader>t` (порядок команд прототипа: `terminal.new`, `settings`, `wb.new`) и `Cmd-,` в `global` за `Cmd-k`. Название продолжения «Открыть: Настройки» дают общие правила `which_titles` по манифесту, правки не понадобилось.
- Следствие: лидер `,` больше не собирается — `<leader>,` с лидером-запятой совпадает с `<leader><leader>` палитры. Файл с `leader = ","` получает диагностику `BadLeader` «лидер «,» занят: последовательность уже занята, действует Space» (обычный путь `Keymap::apply`). Это правило ADR-0010 («Уточнено …», файл keymap): «Лидер, который не аккорд или пересёкся с умолчанием, даёт диагностику, действует `Space`»; продолжение `,` «Открыть: Настройки» ADR-0010 тоже называет. Тесты, где запятая служила примером переназначенного лидера (`defaults.rs`, `which_key.rs`, `tests/keymap_file.rs`), переведены на `;`, отказ запятой закреплён. `docs/ux.md` («Подсказка which-key») называет новое продолжение и это следствие. Пункт бэклога `.backlog/comma-leader-refused-by-settings-key.md`.

### Меню

- `PanelRow::settings` — строка панели настроек (`plugins::SETTINGS_PLUGIN`, ветка по id в списке плагинов, а не в `shellio-appkit`). Меню приложения: «Настройки…» с id `panel.open.settings`, разделитель, «Выйти из shellio». Пункт «Вид → Открыть панель → Настройки» берёт id `menu.view.open_panel.settings`: `check_ids` отказывает повтору на любой глубине, а отказ `rebuild` уходит только в stderr — меню перестало бы обновляться. Клавишу (`menu_keys` по `panel.open.settings`) получает только пункт меню приложения, как велит правило «Меню»; оба id — `MenuAction::OpenPanel` той же строки, один обработчик `on_open_panel`. e2e адресует пункты по AX-названиям (`plugins.sh`, `menu_items`), смена id их не задевает.
- Доступность «Настройки…» — та же `open_enabled`, что у пунктов «Открыть панель».

### Главная воркспейса

`KeyAction::Open` без открытой рабочей области заканчивался `not_applicable()` без сообщения. Теперь `scene::key_open_command` отдаёт `panel.open` с `workbench` открытой области или без неё; ядро без рабочей области отвечает общим отказом `no_open_workbench`, `on_refused` пишет «Рабочая область не открыта» (`refusal_text`). Скрытое окно по-прежнему молчит. Действует для всех `panel.open.*` клавишей, палитрой и строкой `:` — тот же общий отказ; e2e тихого исхода на главной не ждёт (поиск `not_applicable` в `keyboard.sh` и `navigator.sh`). `open_panel_command_with` слит в `open_panel_command` (без аргументов — пункт меню) и `key_open_command`.

### Прототип и сцены

- `keyboard.js`: `LEADER_P16` получил `settings: 'Открыть: Настройки'`. `commands.js`: `settings` с `when: inWb`. `settings.js`: таблица мира сцены `SECTIONS_P18 = ['general']`, `ROWS_ABSENT_P18 = ['quit', 'keys']`, функция `shown()` заменяет `sections` в выборе раздела, списке, переходе, движении и `init`; демо-мир прежний.
- Каталоги `p15.json` и `p17.json`: `settings` (`gear`, `per_app`, четыре зоны, центр, 300×200, `list_keys`, `filter`) между `projects` и `demo-list`.
- ⚠️ вне списка файлов: `conformance/recipes/picker-new-part.json` — постусловие рецепта перечисляет пункты выбора, первый `make passports` упал на нём («постусловие рецепта не выполнено», `passports-1.log`); добавлен пункт «Настройки» доступным, как велит раздел «Сверка с прототипом» для задачи 16. Второй прогон (`passports-2.log`) упал на `--locked`: `Cargo.lock` ещё не знал зависимость приложения, обновлён `cargo metadata --offline` (одна строка).

### e2e

`plugins.sh`: строка `settings` в `CATALOG`. `keyboard.sh`, пункт `whichkey-continuation`: после `Space` продолжение `,` — «Открыть: Настройки» (путь `which_key.items[key=,]` разбирает `jv`). Сценарии в задаче не прогонялись (их прогон — задача 21), `bash -n` — код 0.

### Дымовой прогон

`target/runs/20261203-settings-panel/task-16/smoke/`, бандл `make bundle` (`bundle.log`, код 0), профиль `/tmp/shellio-smoke.*` (удалён), окно 1180×720, масштаб 2.

- Главная нового профиля: `Cmd-,` и `Space ,` — по одной записи `ui.receipts` `panel.open settings` с источником `key` и `error: invalid_argument`, `workbench: null`; `ui.inspect` показывает «Рабочая область не открыта» после каждого. AX: «Настройки…» и «Вид → Открыть панель → Настройки» недоступны (`menu-home.txt`).
- Рабочая область (`project add`, `workbench new`, `workbench open`): `Cmd-,` — `created`, панель в центре, вид «Общие» с колонкой разделов и пятью строками (`win-key-small.png`); AXPress «Настройки…» и «Вид → Открыть панель → Настройки» — по записи `focused` с источником `menu`; `panel open settings --all` — ответ `focused` с тем же `PanelId`, новой записи нет; `Space ,` в Navigation — запись `focused` от `key`. AX пункта меню приложения: `AXMenuItemCmdChar` «,», модификаторы 0 (`Cmd`).
- Передача задач 12 и 15: указатель над строкой «Правая зона» даёт тон наведения строки (`hover-small.png`). Щелчок CGEvent по переключателю «Левая зона» скрыл левую зону, подпись — «Скрыта», ручка ушла влево; `ui.inspect` сразу после щелчка — `animation_keys` 2 у переключателя и 1 у ручки, через секунду 0: переход играет на переиспользованном виде строки (`after-click-small.png`). AXPress контрола — `not_run`: проба `osascript` упала на самом выражении (`every checkbox of entire contents of window 1 … whose name is …`, ошибка -1700 «не удаётся превратить в тип specifier»), AX-дерево не обходилось, о доступности это ничего не говорит; узел переключателя есть в `ui.inspect` с ролью `AXCheckBox` и подписью строки — передача задаче 17.

### Паспорта

`passports.log` — третий полный `make passports`, код 0: набор опубликован, инвентарь записан. Сравнение с HEAD без поля `validity`: содержимое изменилось только у `palette-groups`, `picker-new-part` и `whichkey-leader` (по 4 ячейки: в `picker-new-part` — пункт «Настройки» и сдвиг пунктов после него, в `whichkey-leader` — продолжение `,` «Открыть: Настройки» и рост плашки, в `palette-groups` — только высота группы `palette.group.3` «Панели» 270 → 304: новая строка за краем видимой области), у остальных 58 состояний (232 ячейки) — только штампы, маски значков не изменились. Это ровно перечень раздела «Сверка с прототипом» для задачи 16.

### Проверки без правок

- Пустая рабочая область (`empty_workbench.rs`) строит фиксированные три кнопки («Терминал», «Агент», «nvim»), а не кнопки по привязкам `panel.open.*`: кнопки «Настройки» там нет.
- Сцена `hints-f-label` (`keyboard.sh`) — терминалы и «Демо: список»; регистрация плагина и клавиша целей меток не добавили, число целей прежнее.

### Рубеж

`target/runs/20261203-settings-panel/task-16/`: `check-fast-1.log` — код 2, `key_actions::tests::open_panel_items_take_the_keys_of_their_actions` ждал, что по умолчанию у пунктов «Открыть панель» клавиш нет; теперь у `panel.open.settings` есть `cmd+,`, тест закрепляет её и считает два пункта с клавишей после правки файла. `check-fast.log` — `make check-fast PKGS="shellio shellio-keymap shellio-appkit shellio-conformance plugin-settings"`, код 0, 1236 тестов; `check-spikes.log` — код 0, 2072 теста (`Cargo.lock` получил зависимость приложения от `plugin-settings`).

## Task 17

### Прототип

- `settings.js`: ключ тела — `p.geo.ck`, как в `projects.js` и `navigator.js`. Строка контекста разделов — `toolbar` с подписью `toolbar.title`, строка раздела — `detail.toolbar` с подписью `detail.title` и кнопкой «К разделам» `detail.back` (`.label` даёт `K.btn`), строки обоих списков — `row.<n>` одним счётом сверху вниз через колонки (в представлении вглубь — с 1), линия колонок — `divider.1` третьим аргументом `K.cols`, пустая выдача — `empty` с `empty.title` и `empty.action.1`. Пустая выдача обоих списков несёт `empty` только в области курсора — правило `inspect_keyed` вида продукта. Переключатель строки получает ключ `<строка>.toggle` с ручкой: хвост строки «Общие» — функция ключа строки (`toggle(on)(ck)`), прежние строки других разделов демо-мира не тронуты.
- `.row-r` строки с одним переключателем ключа `.trail` не несёт (`trailCk: false`): первый частичный съём (`passports-partial.log`) упал на `row.3.trail` — тип `Text` без значения (`cdp.rs`, `.row-r` без своего текста). Правило съёмщика не менялось: `.body.row.<n>.trail` с текстом у обзора проекта остаётся текстом.
- `kit.js` не менялся: `K.row`, `K.toggle`, `K.ctx`, `K.cols`, `K.empty` и `K.btn` уже принимают ключи.
- `conformance.js`: список содержимого настроек — класс `set-list` у `K.scroll` содержимого — в `CLIP_LISTS`; описание шага `cross_attention` называет параметр `workspaces.cross_attention` вместо удалённой `ui prefs`.

### Продукт и ключи

- ⚠️ вне списка файлов: `crates/shellio-conformance/src/keys.rs` — шаблоны `body.toolbar.title`, `body.detail.title`, `body.detail.back.label` (передача задачи 15); `crates/shellio-appkit/src/item_list.rs` — `ItemRow::trail_keyed`: часть справа с одним контролом узел оставляет, ключа `.trail` не получает, как `.row-r` прототипа; тест `a_lone_control_leaves_the_trail_unkeyed`. Строки каталога проектов (число и кнопки) ключ сохраняют.

### Реестр и рецепт

- `settings-center` (P1.8, `layout`, `p17`) после состояний P1.7; назначение `settings` × центр — `recipes = ["settings-center"]`. Списки исключений кнопок окна, начала кнопки воркспейса, тел и значков демо и карточки терминала дополнены; список заглушек статуса панели (кончается `cmdline`) — нет: таблица исключений плана его не называет.
- Рецепт: `hide_zone right`, `key "Space ,"`. Постусловие — центр `[terminal, demo-native, settings]` с активной третьей, левая и нижняя зоны сцены, фокус центра. Ширину тела и обе колонки схема постусловия (`parts`, `composition`) не выражает: их несёт паспорт — тело 936 точек, `divider.1`, `toolbar` и `detail.toolbar` во всех четырёх ячейках (`passports-partial-2.log`).

### Паспорта

`passports.log` — полный `make passports`, код 0: 248 ячеек, два съёма каждой совпали, набор и `inventory.json` опубликованы. `passport-diff.txt` (сравнение с HEAD без `validity`): у 61 перенятого состояния (244 файла) изменились только штампы, масок значков в изменениях нет; новые — четыре паспорта `settings-center`. Это перечень раздела «Сверка с прототипом» для задачи 17.

### Дымовой прогон

`make bundle` — `bundle.log`, код 0. `smoke-conformance.sh` — копия текущего `scripts/e2e/conformance.sh` с тремя отличиями: абсолютный `here`, `WINDOW_MANAGERS=(NoSuchWindowManager)` (AeroSpace запущен, как в задаче 10), `STATES=(settings-center)` после цикла реестра. Запуск через `with-latin-input.sh`, `smoke.log`, каталог `target/e2e/conformance/20261204-183842-28111/`; `dndmode --watch` запущен, снимкам окна не помешал.

- Рецепт исполнен на бандле до снимка: «окно 1180×720, шагов рецепта 2, постусловия выполнены». Отчёты ячеек (`conform-settings-center/<ячейка>/2.report.json`): `unjudged` пуст во всех четырёх, недостающего наблюдения нет; `ck-coverage` прогона судит `layout-all-zones`, о ключах настроек он не говорит.
- `conform-settings-center` — `fail`, 3 расхождения в каждой ячейке: шрифт `toolbar.title` и `detail.title` — 500 у продукта (`ContextItem::Text`, `<b style="font-weight:500">`) против 400 у `K.ctx` прототипа, и вслед кадр `toolbar.title` (56×16 против 54,3×18). Передача задачи 16 это и называла. В `dark-high` ещё три — заливка `zone.bottom.part.1::after` (34 против 39) и маски `zone.bottom.part.1.tabs.tab.1.icon` (0,71) и `.close.icon` (0,36): нижняя зона сцены, не тело настроек. Устранение — задача 21 по правилу «Сверка — в «Рубеже»»: строке контекста нужна подпись обычного веса, вариант `ContextItem` в `shellio-appkit`.

### Рубеж

`check-fast.log` — `make check-fast PKGS="plugin-settings shellio-conformance shellio-appkit plugin-projects"`, код 0, 663 теста: `shellio-appkit` и его потребитель `ItemRow` `plugin-projects` добавлены за правку `item_list.rs`. `Cargo.lock` не менялся: `make check-spikes` не нужен.

## Task 18

### Прототип

- `settings.js`: `SECTIONS_P18 = ['general', 'appearance']`. Строки раздела «Оформление» в обоих мирах — «Системная тема» (`appearanceSystem`), «Светлая тема» (`sun`), «Тёмная тема» (`moon`): радио-кнопка — `S.appearance() === <тема>`, действие `theme` зовёт `S.setAppearance`. Переключатели «Увеличить контраст» и «Уменьшить движение» и действия `contrast` и `motion` убраны в обоих мирах; `S.st.prefs` разделом больше не читается.
- Ключи по `inspect_keyed` вида: радио-кнопка — хвост-функция `radio(on)(ck)` с ключом `<строка>.radio` (`trailCk: false`, как у переключателя); пояснение — `note.1` на `span.row-s` в `.pad` с `display:flex`: элемент `span` даёт тип `Text` (`cdp::kind_of`, `p` и `div` — `Container`), строка флекса держит высоту `--lh-cap` и ширину текста, как `Caption` вида `Note`; заголовок — `K.sec(…, '', section.1)` → `section.1.title`; плашки — `chip.1`…`chip.3` с `.label`; строка предпросмотра — `row.<n>` продолжением счёта строк тела.
- Решение исполнителя: пояснение и блок предпросмотра стоят под строками раздела и при пустой выдаче фильтра уходят вместе с ними (`id === 'appearance' && list.length`). Так уже делал вид продукта задачи 15; прототип прежде оставлял блок и под пустой выдачей. Пустую выдачу «Оформления» состояние сверки не судит (`settings-filter-empty` задачи 19 — своё состояние), правка выравнивает прототип и продукт без исключения; отвергнуто — двигать пустое состояние продукта над блоком предпросмотра ради вида, который никто не судит.

### Продукт

- `Model::SHIPPED.appearance = true`: раздел открыт в поставке. Тесты скрытого раздела переведены на модель `Model { appearance: false }` (`HIDDEN` в тестах модели), признак остаётся для будущих разделов.
- `CHIP_GAP` 4 → 3,5859375: ширина пробела между плашками строки `.pad` по частичному паспорту (`chip.2.x − (chip.1.x + chip.1.w)` = `chip.3.x − (chip.2.x + chip.2.w)` = 3,5859375 во всех ячейках). Остальная геометрия блока совпала со структурой вида задачи 15: строки 28, пояснение 12 + 14 + 12, отступ 4 и заголовок 30, полоса плашек 12 + 20 + 12, строка в фокусе 36.
- ⚠️ путь выбора строки «Оформления» (передача задачи 13): ADR-0008 «Выбор строки раздела «Оформление» проходит обработчик `ui.appearance.set`». Нового намерения нет: закрытый список правила «Путь от вида к службе» называет только `settings.set`, переключение зоны и переключатель; строка шлёт `settings.set` с `appearance.theme`, хост разбирает его `intents::action_intent` в `HostIntent::Settings`, а `settings_job` даёт то же `SettingsChange::Set(AppearanceTheme, Theme(…))`, что `appearance_change(UiCommand::AppearanceSet(…))` обработчика `ui.appearance.*`; дальше один путь — `submit_settings` службы настроек. Равенство закрепляет тест `window_ui::tests::settings_panel_appearance_rows_give_the_ui_appearance_set_change` по трём строкам модели. Отвергнуто: новое намерение `ui.appearance.set` в `shellio-plugin-api` — расширение закрытого списка и ADR-0008 ради уже совпадающего изменения.

### Реестр и рецепт

- `settings-appearance` (P1.8, `layout`, `p17`) за `settings-center`; назначение `settings` × центр — `recipes = ["settings-center", "settings-appearance"]`; пять списков исключений, где стоит `settings-center` (кнопки окна, начало кнопки воркспейса, тела и значки демо, карточка терминала), дополнены.
- Рецепт: `hide_zone right`, `key "Space ,"`, `key "j"`, `key "l"`; постусловие — как у `settings-center`. Выбор оформления ячейки равен её теме (`conformance.js:400`, `ui appearance` в `conformance.sh`): выбрана «Светлая тема» или «Тёмная тема».

### Паспорта

`passports-partial.log` — частичный съём `settings-appearance`: четыре ячейки, два съёма совпали, инвентарь — отказ на устаревших штампах остальных состояний (ожидаемо до полного пересъёма). `passports.log` — полный `make passports`, код 0, набор и `inventory.json` опубликованы. `passport-diff.txt` (сравнение с HEAD без `validity`): содержимое изменилось только у `settings-center` — колонка разделов получила строку «Оформление» (`row.2`), строки содержимого сдвинулись на номер (`row.3`…`row.7`, маски значков вслед); новые — четыре паспорта `settings-appearance`; у остальных перенятых — только штампы. Это перечень раздела «Сверка с прототипом» для задачи 18.

### Дымовой прогон

`make bundle` — `bundle.log`, код 0 (после правки `CHIP_GAP`). `smoke-conformance.sh` — копия текущего `scripts/e2e/conformance.sh` с теми же тремя отличиями, что в задаче 17 (абсолютный `here`, `WINDOW_MANAGERS=(NoSuchWindowManager)`, `STATES=(settings-appearance)`), запуск через `with-latin-input.sh`, `smoke.log`, каталог `target/e2e/conformance/20261204-192549-52519/`.

- Рецепт исполнен на бандле до снимка: «окно 1180×720, шагов рецепта 4, постусловия выполнены». Отчёты ячеек (`conform-settings-appearance/<ячейка>/2.report.json`): `unjudged` пуст во всех четырёх, недостающего наблюдения нет.
- `conform-settings-appearance` — `fail`, 11 расхождений в каждой ячейке, передача задаче 21:
  - шрифт и вслед кадр `toolbar.title` и `detail.title` — 500 против 400 (передача задачи 17, та же причина: `ContextItem::Text`);
  - радиус `chip.1`…`chip.3` — 999 у прототипа (`--r-pill`) против 10 у продукта: на экране оба — полукруг высоты 20, CSS ограничивает радиус половиной стороны, а съёмщик пишет заданное значение; правка — радиус плашки продукта или приведение радиуса к половине стороны в съёмщике (`cdp.rs`), решает задача 21;
  - кадры `chip.2`, `chip.3` и их `.label` — ширина подписи продукта 54 и 42 против 52,4 и 39,3 у прототипа, отсюда сдвиг следующей плашки (1,6 и 2,7 точки): ширина `Chip` меряется по строке с кернингом и округляется — пункт `.backlog/crumb-chip-width-measured-with-kerning.md`; `chip.1` в допуске.
- В `dark-high` ещё три — заливка `zone.bottom.part.1::after` и маски значков вкладки нижней зоны: те же, что в задаче 17, нижняя зона сцены, не тело настроек.
- Пояснение `note.1`, заголовок `section.1.title`, радио-кнопки строк, строки `row.3`…`row.6` и промежуток плашек после правки `CHIP_GAP` расхождений не дали.

### Рубеж

`check-fast-1.log` — код 2: `shellio-conformance` `tests/repo.rs` (`inventory_matches_prototype`, `registry_passports_are_valid`) — паспорта устарели, рубеж шёл параллельно полному пересъёму. После пересъёма `check-fast.log` — `make check-fast PKGS="plugin-settings shellio-conformance shellio"`, код 0, 723 теста: `shellio` добавлен за тест пути «Оформления» в `window_ui.rs`. `Cargo.lock` не менялся: `make check-spikes` не нужен.

## Task 19

### Реестр и рецепт

- `settings-filter-empty` (P1.8, `layout`, `p17`) за `settings-appearance`; назначение `settings` × центр — `recipes = ["settings-center", "settings-appearance", "settings-filter-empty"]`; пять списков исключений, где стоят `settings-center` и `settings-appearance`, дополнены.
- Рецепт: `hide_zone right`, `key "Space ,"`, `key "l"`, `filter "zzz"`; постусловие — как у `settings-center`. `l` в широком представлении переводит курсор в содержимое «Общие», фильтр в области содержимого фильтрует строки, а колонка разделов остаётся полной (`sectionList` прототипа фильтрует разделы только в области списка). Пустая выдача содержимого несёт ключ `empty` — «Ничего не найдено» и «Сбросить фильтр» из пункта «Сверка с прототипом». Запрос `zzz` не совпадает ни с названием, ни с подписью строк «Общие» сцены `p17`.
- Отвергнуто: фильтр в списке разделов — пустая выдача там «Раздел не найден», а таблица состояний судит «Ничего не найдено».

### Паспорта

`passports.log` — `make passports STATES="settings-filter-empty"`, код 0: четыре ячейки, два съёма совпали, набор и инвентарь опубликованы; `git status` — перенятые паспорта и `inventory.json` не менялись. Тело паспорта: `toolbar`, `row.1` «Общие», `row.2` «Оформление», `divider.1`, `detail.toolbar` «Общие», `empty` 755×90 на `y` 115, `empty.title` «Ничего не найдено» на 131, `empty.action.1` «Сбросить фильтр» на 163; значка у пустого состояния нет.

### Дымовой прогон

`make bundle` — `bundle.log`, код 0. `smoke-conformance.sh` — копия текущего `scripts/e2e/conformance.sh` с теми же тремя отличиями, что в задачах 17 и 18 (абсолютный `here`, `WINDOW_MANAGERS=(NoSuchWindowManager)`, `STATES=(settings-filter-empty)`), запуск через `with-latin-input.sh`, `smoke.log`, каталог `target/e2e/conformance/20261204-222248-85474/`.

- Рецепт исполнен на бандле до снимка: «окно 1180×720, шагов рецепта 4, постусловия выполнены». Отчёты ячеек: `unjudged` пуст во всех четырёх, недостающего наблюдения нет.
- `conform-settings-filter-empty` — `fail`, 8 расхождений в каждой ячейке, передача задаче 21:
  - шрифт `toolbar.title` и `detail.title` — 500 против 400 и вслед кадр `toolbar.title` (передача задачи 17, `ContextItem::Text`);
  - форма пустого состояния (передача задачи 15): узел продукта `empty.icon` без элемента паспорта; `empty` — 755×330 (всё место под строкой контекста) против 755×90, заголовок, кнопка и её подпись ниже на 136 точек: плагин отдаёт компоненту всё место под строкой контекста (`view.rs:653`), `empty_state.rs:179` ставит блок по центру этого места и всегда отводит место значку, `K.empty` без `icon` значка не рисует, а `.empty` стоит от верха прокрутки.
- В `dark-high` расхождений нижней зоны задач 17 и 18 в этот раз нет.

### Решение

Форма пустого состояния не правится в этой задаче: нужны место высотой блока от плагина и `EmptyState` без значка — правка `shellio-appkit` вне списка файлов задачи, а правило «Сверка — в «Рубеже»» отдаёт устранение расхождений задаче 21. `plugins/settings/src/` не менялся. Отвергнуто: убрать значок только в плагине — `EmptyCard.icon` обязателен, а положение блока задаёт компонент.

### Рубеж

`check-fast.log` — `make check-fast PKGS="plugin-settings shellio-conformance"`, код 0, 149 тестов. `Cargo.lock` не менялся: `make check-spikes` не нужен.

## Task 20

Итерация 2026-12-04. Сырые данные — `target/runs/20261203-settings-panel/task-20/`: `bundle.log` (`make bundle`, код 0), проба `probe/` (снимки `ui.inspect`, `panel get`, `layout get` на изолированном профиле, удалён), журналы прогонов `settings-*.log` и `debug-*.log`, копия сценария `settings-nowm.sh`, `check-fast-1.log`, `check-fast.log`.

### Разведка на бандле

Проба перед пунктами (профиль `/tmp/shellio-e2e.*`, удалён) установила чтения, которые судят пункты:

- `panel get` отдаёт данные панели `{section, area, row}`.
- `ui.inspect` панели:
  - `layout.panel.<id>.sections` и `.content` — `VirtualList` с `state.virtual_list.visible` и `selected` (курсор);
  - строки `content.row.<id>` с `.sub` (подпись «Показана»/«Скрыта», «alpha / a-main»), `.toggle` (`selected` — значение) и `.radio`;
  - пустая выдача `content.empty` с `empty.block.title` и `empty.block.action.1` (AXButton «Сбросить фильтр»);
  - строка контекста `content.bar.title`.
- Квитанции:
  - `Space ,` и `Cmd-,` пишут по одной `panel.open` от `key` с полями `plugin`, `outcome`, `panel`, `workbench`, первая клавиша сочетания квитанции не пишет;
  - на главной квитанция без `panel` с `error: invalid_argument`, сообщение «Рабочая область не открыта» держится в строке статуса;
  - `h`, `l`, `j`, `k`, `Enter` — `list.collapse`, `list.expand`, `list.down`, `list.up`, `list.activate`;
  - кнопка заголовка «Навигация» — `layout.toggle.navigator` от `button`.
- Пустая правая зона: строка «Правая зона» — «Скрыта», Enter даёт «Правая зона пуста: перенесите в неё панель».
- Строка «Рабочая область» открывает поповер `ui overlay` с `owner: switcher`.
- Меню:
  - AX: «shellio → Настройки…», «Вид → Открыть панель → Настройки»;
  - отметка выбора оформления — `AXMenuItemMarkChar` «✓».
- Закрытие `Ctrl-w q` — `panel.close`, фокус у `opened_from`.

### Пункты

`DONE_STAGE` 4: пункты этапа 4 обязательны. Порядок прогона:

1. `home-refusal` первым после `cross-attention`: у второго воркспейса ещё нет области.
2. `open`, `open-again`, `open-section`, `general`, `general-follows`, `appearance`, `filter`.
3. `restore` с перезапуском.
4. `config-cli`: он закрывает окно и остаётся последним.

`appearance` возвращает исправный файл `dark`/`false`, которого ждёт `config-cli`.

Пункты по матрице:

- `home-refusal`: `Cmd-,` и `Space ,` на главной второго воркспейса. После каждого сочетания — квитанция с отказом и без панели, «Рабочая область не открыта» в строке статуса, видимой панели `settings` нет. Оба пункта меню недоступны, `enabled` по AX. Сообщение держится в строке статуса (на пробе — и через 6 с), поэтому после второго сочетания проверка сообщения не отличает его от первого: второе сочетание судит прежде всего его квитанция с отказом.
- `open`: панель между способами закрывается из CLI. Источники:
  - `Space ,` из навигатора;
  - `Cmd-,` из поля фильтра навигатора (`ui filter`, режим `input`);
  - «shellio → Настройки…» по AXPress.

  Каждый способ дал ровно одну квитанцию своего источника с исходом `created`, панель в центре с фокусом. `panel open settings --all` — `created` с `PanelId`, новых квитанций 0.
- `open-again`: задача создаёт области `a-feat` и `b-main` (второй воркспейс). Панель стоит на «Оформлении» (`panel command settings.section`). `Cmd-,` из каждой области — `moved` с тем же `PanelId`, `panel get` — область вслед, раздел прежний. `Ctrl-w q` — фокус у панели, которая была в фокусе до `Cmd-,`.
- `open-section`: `panel open --args '{"section":"appearance"}'` на открытой панели (раздел «Общие» в списке). Ответ — `focused` с тем же `PanelId`, данные — `appearance`/`content`, строка контекста «Оформление».
- `general`: терминал открывается в нижней зоне, чтобы она была непустой.
  - Enter на строках левой и нижней зон: подпись и переключатель меняются вместе с `hidden` в `layout get`.
  - Пустая правая зона — прежний отказ, строка не меняется.
  - Затем терминал открывается справа, Enter на «Правая зона» скрывает и показывает её так же (тело центра уже 620 — панель вглубь, судится только содержимое), терминал закрывается.
  - Строка внимания: `true`, затем `false` в `config list` и в файле, переключатель меняется вслед.
  - «Рабочая область» открывает `switcher`, Esc закрывает его.
- `general-follows`:
  - кнопка «Навигация» по AXPress — строка левой зоны «Скрыта», затем «Показана»;
  - `a-feat` со скрытой левой зоной (`layout hide navigator --workbench`): после `Cmd-,` строка «Скрыта», после `layout show` — «Показана»;
  - панель возвращена в `a-main` и перенесена вниз, Enter на «Нижняя зона» — `hidden.bottom` и панель скрыта, фокус ушёл;
  - после `layout show bottom` панель видна на «Общих» с курсором и данными на `zone-bottom`.
- `appearance`: Enter на каждой из трёх строк и правка файла (`light`). Совпадают `ui.window`, отметка меню, подсказка `chrome.appearance` и радио-кнопка, файл следует.
- `filter`:
  - `/` в списке — `panel.filter` от `key` и режим `input`;
  - «Офор» через `ui filter` — один раздел, Esc — оба раздела;
  - в содержимом «Общих» запрос «alpha» набирается клавишами — строка `workbench`, «alphazzz» — «Ничего не найдено» с «Сбросить фильтр»;
  - AXPress «Сбросить фильтр» — пять строк.
- `restore`: «Оформление», курсор на «Светлая тема», перезапуск — `ui.inspect` и `panel get` прежние.

Курсор ведёт помощник `cursor_on`: клавиши `j`/`k` с квитанцией, после каждой — опрос `selected` списка, потому что квитанция `list.*` пишется до применения. Исход намерения строки на Enter опрашивается чтениями, а не квитанцией (передача задачи 13).

### Решения

- Кириллический запрос фильтра списка разделов ставит `ui filter` после `/`: keystroke латинской раскладки (предусловие сценария) кириллицу не набирает. В разделах нет латиницы. В содержимом «alpha» набирается клавишами и совпадает с подписью строки «Рабочая область».
- «Сбросить фильтр» вида возвращает строки, но строка фильтра хоста остаётся открытой с прежним текстом в режиме `input`: хост перечитывает `filter_text` только при следующем открытии. Каталог проектов снимает фильтр тем же путём. Пункт судит критерий матрицы «сброс возвращает строки», расхождение записано в `.backlog/filter-bar-keeps-text-after-view-clears-filter.md`.
- bash 3.2 читает байты «»» после `$ИМЯ` как часть имени. Первый полный прогон (`settings-2.log`) упал на `NO_WORKBENCH…: unbound variable`. Все такие места взяты в `${…}`.

### Прогоны

AeroSpace запущен, исполнитель его не выключает (как в задачах 9 и 10). Прогоны — копия сценария с абсолютным `here` и `WINDOW_MANAGERS=(NoSuchWindowManager)` под `with-latin-input.sh`.

- `settings-1.log` — сам сценарий: ошибка предусловия AeroSpace.
- `settings-2.log`, `settings-3.log` — `unbound variable` и отсутствующий `all_of`.
- `debug-1.log`, `debug-2.log` — копия без пунктов этапа 2: не хватало `type_text`, затем все пункты этапа 4 `pass`.
- `settings-4.log` — полная копия, код 0, каталог `target/e2e/settings/20261204-224236-7137/`: 20 обязательных пунктов `pass`, `zones` — `not_run` «пункт этапа 5».
- `settings-5.log` — полная копия после переключения правой зоны в `general`, код 0, каталог `target/e2e/settings/20261204-224838-18569/`: 20 обязательных пунктов `pass`, `zones` — `not_run`.

`docs/build.md` (вне списка файлов): описание `settings.sh` называет пункты панели, их порядок, перезапуск в `restore` и способы ввода.

### Рубеж

- `check-fast-1.log` — код 2: `codes::settings_scenario_writes_result_json_without_a_bundle` ждал 11 обязательных пунктов. Тест (вне списка файлов) теперь ждёт 20 и необязательный `zones`.
- `check-fast.log` — `make check-fast PKGS="shellio-e2e"`, код 0, 190 тестов.

## Task 21

Итерация 2026-12-04, 22:48–23:10. Сырые данные — `target/runs/20261203-settings-panel/task-21/`: `head` (код — `dbaf707c`, задача 20), `bundle.log`, `smoke-conformance.sh`, `smoke.log`, `smoke.dir`, `check.log`. Среда та же, что в задаче 10: AeroSpace (pid 46478), внешний экран, `dndmode --watch` (pid 87411) и `dndmode --style none` (pid 34403).

### Правки продукта

- Вес подписей строки контекста (передача задачи 17). `ContextItem::Text` получил поле `strong`: `true` — вес 500 (`<b style="font-weight:500">`, «Выбрано: N» каталога проектов), `false` — обычный вес шрифта `body` (`<span>` в `K.ctx`). Строки контекста настроек (`title_bar`) — `strong: false`. Отвергнут новый вариант `ContextItem::Label`: разборы частей в `context_bar.rs` (узлы `ui.inspect` и раскладка) кончаются `_ => {}`, и вариант без своей ветки молча потерял бы узел и кадр. Проверка `strong: false` у обеих строк контекста добавлена в тест `side_zone_goes_deep_from_the_list_to_the_content` (`plugins/settings/src/view/tests.rs`).
- Радиус `Chip` (передача задачи 18) не устранён. Первая попытка — токен `--r-pill` (999) без `.min(CHIP_HEIGHT / 2)`, как у плашки категории палитры (`command_palette/view.rs:880`, паспорт `palette-tab-narrowed` — 999). Первый дымовой прогон дал `pass`, но на снимке (`20261204-230017-30111/conform-settings-appearance/*/2.png`) плашек нет вовсе: `layer::set_radius` включает `masksToBounds`, и слой с радиусом больше половины стороны не рисует ни подложку, ни подпись; сверка этого не видит — радиус и кадры читает `ui.inspect`, заливка плашки по снимку не судится. Приведение возвращено, плашки видны (`20261204-230553-39478/`, второй прогон). Отвергнуто: приведение пиксельного радиуса к половине стороны в съёмщике `cdp.rs` (как уже сделано для процентов) — меняет паспорта `settings-appearance` и `palette-tab-narrowed`, а пересъём ради прохождения пункта плану запрещён; радиус 999 в `ui.inspect` при нарисованных 10 — чтение не того, что на экране. Передача — задаче 21.1; плашка палитры — пункт `.backlog/palette-category-pill-radius-999-may-hide-badge.md`.
- Ширина `Chip` (передача задачи 18). Подпись набирается `style::typeset_text` — с парным кернингом шрифта, как в браузере, — вместо `spaced_text(…, 0.0)`, который кернинг снимал; `Chip::width` больше не округляет вверх. Замер и отрисовка идут по одной строке, поэтому обрезки задачи 11 нет: `truncated` подписей плашек в прогоне — `false`. Пункт `.backlog/crumb-chip-width-measured-with-kerning.md` о плашках строки крошек остаётся.
- Пустое состояние (передача задачи 19). `EmptyCard.icon` — `Option<&'static str>`: `None` — значка нет, узла `.icon` нет, `empty_layout` (новый аргумент `icon`) не отводит место значку, заголовок стоит от поля блока. Новая чистая `empty_block_height(icon, line, hint, rows)` даёт высоту блока; `empty_layout` считает ею же. Плагин `settings`: карточки без значка (константа `EMPTY_ICON` удалена), `Heights.empty` = `empty_block_height(false, body, None, 1)` = 90, обе пустые выдачи — место этой высоты от верха под строкой контекста (`min` с местом). Каталог проектов и пустая рабочая область — `Some(значок)`, вид прежний. Тесты: `block_without_an_icon_starts_with_the_title` (90, заголовок на 16, кнопка на 48; с значком и пояснением — 158, как у пустой рабочей области), пустая выдача в `empty_results_show_their_card_with_the_plain_clear_button`.

Файлы вне списка задачи (у задачи «Рубеж» списка нет): `crates/shellio-appkit/src/{context_bar,chip,empty_state,lib}.rs`, `plugins/settings/src/view.rs` и тесты, `plugins/projects/src/view.rs`, `apps/shellio/src/empty_workbench.rs`. Прототип, реестр, паспорта и `crates/shellio-conformance` не менялись.

### Проверки

- `cargo clippy` пакетов `shellio-appkit`, `plugin-settings`, `plugin-projects`, `shellio` — без предупреждений; тесты `shellio-appkit`, `plugin-settings`, `plugin-projects` — код 0.
- `make bundle` — `bundle.log`, код 0.
- Дымовой прогон 1 — копия `smoke-conformance.sh` задачи 19 с `STATES=(settings-center settings-appearance settings-filter-empty)`, под `with-latin-input.sh`, `smoke.log`, код 0, каталог `target/e2e/conformance/20261204-230017-30111/`: все три `pass` в четырёх ячейках, расхождений нижней зоны сцены в `dark-high` (задачи 17 и 18) нет; но у `settings-appearance` плашки на снимке пропали (радиус 999, см. выше). Пустая выдача на снимке `settings-filter-empty` — заголовок и кнопка под строкой контекста, место ниже блока — фон тела.
- `make bundle` после возврата приведения радиуса — `bundle-2.log`, код 0. Дымовой прогон 2 — `smoke-2-conformance.sh` с `STATES=(settings-appearance)`, `smoke-2.log`, код 3, каталог `target/e2e/conformance/20261204-230553-39478/`: `conform-settings-appearance` — `fail`, по 3 расхождения в ячейке, только радиус `chip.1`…`chip.3` 999 против 10; кадры плашек и подписей после набора с кернингом — в допуске, плашки на снимке видны.
- `make check` (23:01–23:03) — `check.log`, код 0, 2666 тестов; прогон шёл с радиусом 999, возврат приведения — та же строка, что до задачи, тесты `chip` после него — код 0.

### Деление

Полный `make e2e` при запущенном AeroSpace судится копиями восьми сценариев; в задаче 10 копии шли 32 минуты, `settings.sh` с тех пор вырос с 11 до 20 обязательных пунктов. К 23:10 до конца итерации оставалось меньше 45 минут, а фоновая работа смену итерации не переживает. Остаток — задача 21.1.


## Task 21.1

Итерация 2026-12-04, 23:10–23:56. Сырые данные — `target/runs/20261203-settings-panel/task-21.1/`: `head` (код — `37b29406`, задача 21), `bundle.log` и `bundle-2.log`, `smoke-conformance.sh`, `smoke.log`, `smoke.dir`, `full-light.png`, `e2e-1.log`, `e2e-1.code`, `e2e-1.start`, копии `*-nowm.sh` из текущих `scripts/e2e/*.sh`, их журналы `*-1.log`, `copies.sh`, `copies.times`, `cmp.py`, `dirs.txt`. Среда: AeroSpace (pid 46478), `dndmode --watch` (pid 87411) и `dndmode --style none` (pid 34403) запущены, как в задачах 10 и 21, но экран теперь — только встроенный «Built-in Retina Display» (1512×982, масштаб 2, 120 Гц); внешнего «Redmi 27 NU» задачи 10 нет.

### Радиус `Chip`

Одна попытка устранить в продукте `fail` `conform-settings-appearance` (999 паспорта против 10): `layer::set_corner(&fill, pill)` — радиус 999 без `masksToBounds`, вариант, который задача 21 не пробовала. `make bundle` — `bundle.log`, код 0; дымовой прогон `smoke-conformance.sh` (`STATES=(settings-appearance)`) — код 0, `conform-settings-appearance` `pass` в четырёх ячейках (`target/e2e/conformance/20261204-231335-45345/`), но на снимке (`full-light.png`, ячейка `light-normal`) у плашек «Выбрано», «В работе», «Готово» видны только подписи, подложек нет: слой с радиусом больше половины высоты не рисует фон и без обрезки. Правка возвращена (`git checkout`), `make bundle` — `bundle-2.log`, код 0; продукт равен коммиту задачи 21, поэтому `make check` не повторялся. Попробованы два варианта слоя (с обрезкой — задача 21, без неё — здесь; второй смотрел только снимок `light-normal`), оба стирают подложку. Приведение радиуса в съёмщике меняет паспорта, пересъём ради пункта исполнителю запрещён — `fail` остаётся, пункт `.backlog/settings-chip-radius-999-fails-conformance.md`.

### Прогоны

- `scripts/e2e/with-latin-input.sh make e2e` (23:14:48–23:15:27, `e2e-1.log`, `e2e-1.code` — 2): бандл, `single-instance.sh` — код 0 (`target/e2e/single-instance/20261204-231452-47735/`), `appkit.sh` — код 1 на предусловии оконного менеджера AeroSpace, остальные шесть не запускались — как в задаче 10.
- Копии без проверки оконного менеджера (отличия от `scripts/e2e/*.sh` — абсолютный `here` и `WINDOW_MANAGERS=(NoSuchWindowManager)`), по одному под `with-latin-input.sh` на бандле прогона `make e2e`, 23:15–23:51 в порядке conformance, settings, keyboard, navigator, appkit, plugins, layout. Каталоги — `dirs.txt`. База — копии задачи 10 (журнал, «Task 10»), сравнение по пунктам — `cmp.py`.

### Исход по сценариям

- `settings-nowm.sh` (`target/e2e/settings/20261204-232645-10811/`) — код 0: 20 обязательных пунктов `pass` — 11 этапа 2 и 9 этапа 4 (`open`, `open-again`, `open-section`, `home-refusal`, `general`, `general-follows`, `appearance`, `filter`, `restore`); `zones` — необязательный `not_run` этапа 5.
- `conformance-nowm.sh` (`target/e2e/conformance/20261204-231536-52433/`) — код 1: 68 пунктов, `pass` 61, `fail` 6, `not_run` 1 (`voiceover-speech`). Новые состояния: `conform-settings-center` и `conform-settings-filter-empty` — `pass` в четырёх ячейках; `conform-settings-appearance` — `fail`, по 3 расхождения в каждой ячейке, только `radius` `chip.1`…`chip.3` 999 против 10. Перенятые: 43 из 48 пунктов `fail` базы стали `pass` — классы внешнего экрана задачи 10 (`::after` `fill` частей зон, вуаль sheet) на встроенном экране не возникают; `conform-workbench-switcher` — перенятый `fail` ADR-0037 по ключу `zone.center.part.1.tabs.tab.1::after` (`underline`), теперь по одному расхождению в каждой ячейке (в базе в `light-high` — 2); четыре `conform-palette-*` — та же ошибка исполнения, что в базе: окно 20 процесса Dock (PID 88702) над областью снимка.
- `keyboard-nowm.sh` (`target/e2e/keyboard/20261204-232736-16226/`) — код 3: 53 `pass`; на экране 120 Гц `palette-latency` судится и даёт перенятый `fail` ADR-0037 (b1 и b2 — p95 открытия 19,6 и 19,1 мс, закрытия 23,9 и 23,4 мс против бюджета 16, `.backlog/palette-close-latency-over-budget.md`), `palette-latency-345` — `pass` (в базе оба `not_run` экрана 60 Гц); `exit-chord-hid`, `folder-drop-hid` — необязательные `not_run`, как в базе.
- `navigator-nowm.sh` (`target/e2e/navigator/20261204-233929-53660/`) — код 0 с первого прогона: 35 `pass`, `nav-collapse` — необязательный `not_run`; потерянного нажатия задачи 10 нет.
- `appkit-nowm.sh` (`target/e2e/appkit/20261204-234233-66315/`) — код 0 против 3 базы: `snapshot-dark`, `contrast-cells`, `tabstrip-regimes`, `appearance-live` стали `pass`, `key-latency-120` — `pass`, `key-latency-60` — `not_run` (экрана 60 Гц нет).
- `plugins-nowm.sh` (`target/e2e/plugins/20261204-234544-78073/`) — код 0 против 3 базы: `demo-snapshot` — `pass`.
- `layout-nowm.sh` (`target/e2e/layout/20261204-234811-83213/`) — код 0 против 3 базы: `layout-snapshot` — `pass`.

### Вывод

Пункты этапов 2 и 4 — все 20 `pass`. Из трёх новых `conform-*` два `pass`, `conform-settings-appearance` — `fail` радиуса плашек, в продукте не устранён (выше). Перенятые пункты — как в базе предусловий или лучше: не-`pass` сверх `fail` радиуса — только перенятые `conform-workbench-switcher` и `palette-latency` ADR-0037 и ошибка исполнения `conform-palette-*` чужим окном Dock. Формальный `make e2e` не дошёл до сценариев из-за AeroSpace — вердикт по копиям.

## Task 22

Итерация 2026-12-04, 23:57 – 2026-12-05. Сырые данные — `target/runs/20261203-settings-panel/task-22/`: `head` (код — `5650e57e`, задача 21.1), `passports.log`, `bundle.log`, `smoke-conformance.sh`, `smoke.log`, `smoke.dir`, `check-fast.log`. Среда та же, что в задаче 21.1: встроенный экран, AeroSpace (pid 46478), `dndmode --watch` (pid 87411) и `dndmode --style none` (pid 34403).

### Реестр и рецепты

- `settings-left` и `settings-left-content` (P1.8, `layout`, `p17`) за `settings-filter-empty`; назначение `settings` × левая — `recipes = ["settings-left", "settings-left-content"]`; пять списков исключений, где стоят состояния задач 17–19 (кнопки окна, начало кнопки воркспейса, тела и значки демо, карточка терминала), дополнены.
- Рецепт `settings-left`: `key "Space ,"` (панель в центре), `move` центра, часть 1, `settings` → левая, `hide_zone right`, `focus` левой части 2. `settings-left-content` — тот же и `key "l"`: в представлении вглубь `l` открывает раздел под курсором («Общие»). Постусловие — левая зона из двух частей (навигатор и `[settings]`), центр `[terminal, demo-native]`, фокус левой части 2.
- Решение исполнителя: образец — `projects-left` (тот же перенос без `new_part`, тот же `hide_zone right` и `focus`). Шаг `Focus` правило «Рецепты» не называет, но он не нажимает контрол и не вводит нового шага: он закрепляет, что `l` уходит в панель настроек, а не в часть, куда фокус вернул бы перенос. `hide_zone right` повторяет образец и даёт левой плитке те же 370 точек тела, что у `projects-left`. Отвергнуто: `move` с `new_part` — перенос в левую зону и без него создаёт вторую часть, как у `projects-left`.
- Первый съём упал на постусловии: «зона center, часть 1: активная вкладка ожидается Some(1), наблюдается Some(2)» — после ухода вкладки «Настройки» прототип активирует соседнюю «Демо: поле», а не «Терминал». Постусловие исправлено на `active: 2`; продукт на дымовом прогоне выполнил то же постусловие, расхождения поведения нет.

### Паспорта

`passports.log` — `make passports STATES="settings-left settings-left-content"`, код 0: восемь ячеек, два съёма каждой совпали, набор и инвентарь опубликованы; `git status` — перенятые паспорта и `inventory.json` не менялись. Тело левой части 2 (370×606 на `x` 237):

- `settings-left`: `toolbar` «Разделы», `row.1` «Общие» и `row.2` «Оформление» высотой 26 со значком и подписью `.label`; `divider.1` и `detail.toolbar` нет.
- `settings-left-content`: `detail.toolbar`, `detail.title` «Общие», `detail.back` «К разделам», строки высотой 42 — `row.1` «Рабочая область» со значком и подписью «orbit / feature-sso», `row.2`…`row.5` — три зоны («Показана», «Скрыта», «Показана») и внимание с `.toggle` и `.knob`.

### Дымовой прогон

`make bundle` — `bundle.log`, код 0. `smoke-conformance.sh` — копия текущего `scripts/e2e/conformance.sh` с теми же тремя отличиями, что в задачах 17–19 (абсолютный `here`, `WINDOW_MANAGERS=(NoSuchWindowManager)`, `STATES=(settings-left settings-left-content)`); `conformance.sh` с задачи 19 не менялся. Запуск через `with-latin-input.sh`, `smoke.log`, код 0, каталог `target/e2e/conformance/20261204-235958-89803/`.

- Рецепты исполнены на бандле до снимка: «шагов рецепта 4» и «5», «постусловия выполнены».
- `conform-settings-left` и `conform-settings-left-content` — `pass` в четырёх ячейках: в каждом `2.report.json` `mismatches`, `unjudged` и `covered` пусты. Снимки `dark-normal` просмотрены: список разделов и «Общие» вглубь с «К разделам» и переключателями нарисованы, плашки и контролы видны.

### Рубеж

`check-fast.log` — `make check-fast PKGS="plugin-settings shellio-conformance"`, код 0, 149 тестов. Код продукта и `Cargo.lock` не менялись: `make check-spikes` не нужен.

## Task 23

Итерация 2026-12-05. Сырые данные — `target/runs/20261203-settings-panel/task-23/`: `head` (код — `51c53bf9`, задача 22), `passports.log`, `bundle.log`, `smoke-conformance.sh`, `smoke.log`, `check-fast.log`. Среда та же, что в задаче 22: встроенный экран, AeroSpace (pid 46478), `dndmode --watch` (pid 87411) и `dndmode --style none` (pid 34403).

### Реестр и рецепты

- `settings-right` и `settings-bottom` (P1.8, `layout`, `p17`) за `settings-left-content`; назначения `settings` × правая — `recipes = ["settings-right"]`, × низ — `recipes = ["settings-bottom"]`; те же пять списков исключений, что в задаче 22 (кнопки окна, начало кнопки воркспейса, тела и значки демо, карточка терминала), дополнены обоими состояниями.
- Рецепт `settings-right`: `key "Space ,"`, `move` центра, часть 1, `settings` → правая, `focus` правой части 1, `key "j"`, `key "l"`. Образец — `projects-right`: перенос в правую зону без `new_part` кладёт вкладку в её часть 1 (`[demo-list, terminal, settings]`, `active: 3`), `focus` закрепляет, что `j` и `l` уходят в панель настроек. Вглубь `j` ставит курсор на «Оформление», `l` открывает раздел. Центр после переноса — `[terminal, demo-native]`, `active: 2`, как в задаче 22. Правая зона не скрывается: она и есть место панели.
- Рецепт `settings-bottom`: `hide_zone right` по правилу «Широкие состояния», `key "Space ,"`, `move` центра, часть 1, `settings` → низ, `focus` нижней части 1. Перенос без `new_part` кладёт вкладку в часть 1 низа (`[terminal, settings]`, `active: 2`). Постусловие — состав и фокус; ширина тела и обе колонки проверены по паспорту (ниже), как у `settings-center`: поля ширины у постусловий рецепта нет (`recipe.rs`, `Postconditions`).
- Постусловия обоих рецептов прошли с первого съёма.

### Паспорта

`passports.log` — `make passports STATES="settings-right settings-bottom"`, код 0: восемь ячеек, два съёма каждой совпали, набор и инвентарь опубликованы; `git status` — перенятые паспорта и `inventory.json` не менялись.

- `settings-right`, тело правой части 1 — 370×606 на `x` 803: `detail.toolbar`, `detail.title` «Оформление», `detail.back` «К разделам»; `row.1`…`row.3` «Системная тема», «Светлая тема», «Тёмная тема» высотой 28 со значком и `.radio`; `note.1`, `section.1.title` «Предпросмотр темы», `chip.1`…`chip.3`, `row.4` «Строка в фокусе» высотой 36. Колонки разделов нет — представление вглубь.
- `settings-bottom`, тело нижней части 1 — 936×200 на `x` 237 (не меньше 620): `toolbar` «Разделы» и `row.1`, `row.2` колонкой 180, `divider.1`, `detail.toolbar` «Общие» и `row.3`…`row.7` шириной 747 — разделы и содержимое рядом. Часть высотой 236 — класс `ShortBar` (порог 240, `prototype/js/core/shell.js:193`): строки содержимого 36 — две строки текста без высокой строки (у `settings-left-content` те же строки — 42), строки разделов 26. Последняя строка «Показывать внимание других воркспейсов» обрезана краем тела, как и в прототипе.

### Дымовой прогон

`make bundle` — `bundle.log`, код 0. `smoke-conformance.sh` — копия текущего `scripts/e2e/conformance.sh` с теми же тремя отличиями, что в задаче 22 (абсолютный `here`, `WINDOW_MANAGERS=(NoSuchWindowManager)`, `STATES=(settings-right settings-bottom)`). Запуск через `with-latin-input.sh`, `smoke.log`, код 3, каталог `target/e2e/conformance/20261205-000528-94953/`.

- Рецепты исполнены на бандле до снимка: «шагов рецепта 5» и «4», «постусловия выполнены».
- `conform-settings-bottom` — `pass` в четырёх ячейках: `mismatches`, `unjudged` и `covered` пусты.
- `conform-settings-right` — `fail` в четырёх ячейках только на радиусе `chip.1`…`chip.3`: 999 паспорта против 10 продукта, `unjudged` и `covered` пусты. Это то же расхождение, что у `conform-settings-appearance` (задачи 21 и 21.1): блок предпросмотра один и тот же. Продукт и паспорт не менялись — исполнителю пересъём ради пункта запрещён, решение за владельцем по пункту `.backlog/settings-chip-radius-999-fails-conformance.md`, в который добавлен паспорт `settings-right`.
- Снимки `dark-normal` просмотрены: справа «Оформление» вглубь с «К разделам», радио-кнопками, пояснением, плашками и строкой в фокусе; внизу колонка разделов и «Общие» с переключателями рядом.

### Рубеж

`check-fast.log` — `make check-fast PKGS="plugin-settings shellio-conformance"`, код 0, 149 тестов. Код продукта и `Cargo.lock` не менялись: `make check-spikes` не нужен.

## Task 24

Итерация 2026-12-05. Сырые данные — `target/runs/20261203-settings-panel/task-24/`: `head` (`7e9ebf03`), `make-copies.py` (копии сценария), `settings-nowm.sh` и `zones-dev.sh`, отладочные прогоны `dev-1.log`…`dev-3.log`, полные прогоны `settings-1.log`…`settings-3.log`, рубежи `check-fast-1.log`…`check-fast-3.log` и `check-fast.log`. Среда та же, что в задаче 23: встроенный экран, AeroSpace (pid 46478), `dndmode --watch` и `dndmode --style none`. Бандл — `make bundle` задачи 23 (00:05): продукт не менялся с коммита задачи 21 (`git diff --stat 37b29406 HEAD -- crates plugins apps Cargo.lock` пуст).

### Пункт

`zones` идёт за `restore` и до `config-cli`, `DONE_STAGE` 5 — пункт обязателен. Места панели по очереди, геометрию каждого места `query.layout` (`frames.parts` с активной вкладкой панели или `frames.zoomed`) проверяет как условие пункта, а не как ожидание:

1. центр при пустой правой зоне — тело 936×606, `regular`, не меньше 620 → колонки;
2. `panel open terminal --zone right` — тело центра 558×606 → вглубь при варианте `columns`: порог 620 лежит внутри класса `regular`, вариант ui.inspect его не показывает, поэтому представление судит видимость `sections`, `divider` и `content` в `ui.inspect` (колонки — все три видимы, вглубь — видим только список области курсора);
3. `layout hide right`, `layout split` панели с терминалом, `layout equal --zone center`, `layout show right` — половина центра 275×606 меньше 300×200: `stub` в `query.layout`, узел `layout.part.center.0.stub` — `ExpandStub` «Настройки: здесь тесно» с видимой `.expand`, `state.panel.shown` панели — `false`;
4. `Ctrl-w z` на заглушке — `layout.zoom` от `key`, `frames.zoomed` 1166×606 `wide` без заглушки, фокус у панели, колонки; второй `Ctrl-w z` вернул заглушку; закрытие терминала второй части убрало её;
5. `panel move --zone right` — 370×606 `narrow`, вглубь; `--zone left` — 370×606 `narrow`, вглубь;
6. терминал справа закрыт, `panel move --zone bottom` — 936×200 `short_bar`, вариант `bar`, колонки;
7. панель возвращена в центр.

В каждом месте (кроме заглушки) — класс и вариант `ui.inspect` как ждёт таблица плагина для класса `query.layout`, `l` открывает «Общие» (`panel get` — `content`), `Enter` на «Показывать внимание других воркспейсов» дважды — `cross_attention` true и false в `config list` и переключатель вслед, `h` — разделы (`panel get` — `list`); представление проверено после `l` и после `h`. Затем «Оформление»: `Enter` на «Светлая тема» и «Тёмная тема» — выбор в `config list` и радио-кнопка только у выбранной строки. Файл в конце — тот же `dark` и `false`, который ждёт `config-cli`. Порядок строк темы `cursor_on` берёт из списка `system light dark`: низкий список показывает не все строки, а курсор идёт клавишами `j` и `k` по `selected`.

### Отладка

- `dev-1.log`: `layout split` при показанной правой зоне — отказ `invalid_argument` «новой части не хватит места: панели … нужно 300×200, будет 275×606»: деление проверяет место. Рецепт заглушки взят из `stub-min-size` P1.5 — деление при скрытой правой зоне (половина 466×606 — без заглушки, это тоже проверяется), затем показ правой зоны.
- `dev-2.log`: после `panel focus` панели под заглушкой `ui.mode` отдаёт `panel: null` — по ADR-0010 заглушка с фокусом сама принимает `Enter` и `Ctrl-w z`, а клавиши панели скрытый вид не получает. Ожидание фокуса у панели перед разворотом снято; фокус у панели проверяется уже у развёрнутой.
- `dev-3.log`: копия только с подготовкой, открытием панели и `zones` — пункт `pass`.

### Прогон и рубеж

- `settings-1.log`: полная копия `settings-nowm.sh` (абсолютный `here`, `WINDOW_MANAGERS=(NoSuchWindowManager)`) через `with-latin-input.sh` без шага «Оформления» — код 0, все 21 пункт `pass`, `zones` — 15 с, каталог `target/e2e/settings/20261205-001852-12849/`.
- Шаг «Оформления» добавлен, чтобы «действия разделов с клавиатуры в каждой зоне» покрывали оба раздела. `settings-2.log` (`target/e2e/settings/20261205-002403-23505/`): внизу `cursor_on` не нашёл строк `light` и `dark` среди видимых. `ui.inspect` внизу (`zones/bottom/cursor-content-light.stdout`): `content` — `VirtualList` 755×14 на `y` 185, `count` 3, `max_offset` 64, видима одна строка `system`; над ним `note` 755×38, `preview.title` 755×30, плашки и `preview.row` 755×36 — неподвижно. У прототипа строки, пояснение (`note.1`), «Предпросмотр темы», плашки и «Строка в фокусе» стоят в одном `K.scroll` (`prototype/js/plugins/settings.js:241`, `:255`) и прокручиваются вместе. Состояния прототипа для «Оформления» внизу нет, поэтому сверка этого не видела.
- `settings-3.log` (`target/e2e/settings/20261205-002624-36420/`, код 3): с порядком строк из списка выбор внизу дошёл до `config list` (`light`, затем `dark`), но радио-кнопок строк `system` и `dark` (затем `light`) в окне нет — список показывает одну строку. `zones` — `fail` только внизу на радио-кнопках, остальные 20 пунктов `pass`. Пункт не ослаблялся: панель обязана быть удобной в каждой зоне, а одна строка из трёх — нет. Исправление в продукте — задача 25.
- Вне списка файлов: `crates/shellio-e2e/tests/codes.rs` — тест каркаса ждал 20 обязательных пунктов и `zones` необязательным; `docs/build.md` — описание пункта `zones` в абзаце `settings.sh`.
- `check-fast.log` — `make check-fast PKGS="shellio-e2e"` после последних правок сценария, код 0, 190 тестов (`check-fast-1.log`…`check-fast-3.log` — прогоны после промежуточных правок, все код 0).

## Task 25

Итерация 2026-12-05, 00:28–01:20. Сырые данные — `target/runs/20261203-settings-panel/task-25/`: `head` (`1de9511e`), `check-fast-1.log` и `check-fast-2.log`, `check.log`, `e2e-1.log`, `e2e-1.code`, `e2e-1.start`, `make-copies.py` и копии `*-nowm.sh` текущих `scripts/e2e/*.sh`, `copies.sh`, `copies.times`, журналы копий `*-1.log`, `cmp.py`. Среда та же, что в задачах 21.1–24: встроенный экран, AeroSpace (pid 46478), `dndmode`.

### «Оформление» в низкой части

- Правка — `frames` в `plugins/settings/src/view.rs`: строки раздела получают свою полную высоту (`rows.min(room)`), а не остаток после пояснения и предпросмотра; пояснение и блок предпросмотра (заголовок, плашки, «Строка в фокусе» — одним блоком) встают под строками, только если помещаются целиком, иначе их кадр `None`, часть скрыта и в `ui.inspect` не входит. Когда строки и всё под ними помещаются, кадры прежние: центр 936×606 и правая зона 370×606 не меняются (сверка `settings-appearance` и `settings-right` — те же расхождения радиуса, что в задачах 21.1 и 23). `Heights::extras` больше не нужен и удалён.
- Тест `low_appearance_keeps_its_rows_and_hides_what_does_not_fit`: внизу 936×200 — список высотой трёх строк, пояснение есть, предпросмотра нет; 936×90 — строки во всё место под строкой контекста, пояснения и плашек нет; каждый показанный кадр ниже строк и внутри высоты, блок предпросмотра — всё или ничего.
- На бандле (`target/e2e/settings/20261205-003535-70116/zones/bottom/cursor-content-light-1.after.stdout`): внизу 936×200 `content` — 755×78, видимы `system`, `light`, `dark` с радио-кнопками, `note` 755×38 под ними, узлов предпросмотра нет.
- Остаток: у прототипа строки, пояснение и предпросмотр прокручиваются одним `K.scroll`, в продукте не помещающийся предпросмотр скрыт и прокруткой не открывается — общего прокручиваемого контейнера в `shellio-appkit` нет. Пункт `.backlog/settings-appearance-preview-not-scrollable-in-low-part.md`.
- Отвергнуто: прокручиваемый контейнер тела в `shellio-appkit` — новый компонент с `unsafe` и своей раскладкой, в итерацию рубежа не помещается; размещение предпросмотра за краем тела без скрытия — кадры вне места панели.

### Радиус `Chip`

Не трогался: третий вариант слоя не пробовался, съёмщик `cdp.rs`, паспорта и допуски не менялись (правило плана). `conform-settings-appearance` и `conform-settings-right` — `fail` только на `radius` `chip.1`…`chip.3` 999 против 10 в четырёх ячейках; решение владельца — `.backlog/settings-chip-radius-999-fails-conformance.md`.

### Прогоны

- `check-fast-1.log` — `fail` нового теста: при высоте 120 три строки по 26 точек помещаются (78 из 86), высота теста сменена на 90; `check-fast-2.log` — `make check-fast PKGS="plugin-settings"`, код 0, 49 тестов.
- `check.log` — `make check`, код 0, 2667 тестов.
- `scripts/e2e/with-latin-input.sh make e2e` (`e2e-1.log`, код 2): бандл собран заново с правкой (`Compiling plugin-settings`, подпись `Shellio Dev`), `single-instance.sh` — код 0 (`target/e2e/single-instance/20261205-003442-55968/`), `appkit.sh` — код 1 на предусловии AeroSpace, остальные не запускались — как в задачах 10 и 21.1.
- Первый запуск копий фоновой подоболочкой (`*-detached.log`, `copies-detached.times`) отказал на предусловии «make e2e запущен не из приложения терминала»: процесс потерял предка-терминал. Копии перезапущены из оболочки инструмента по одной; каталоги `*-detached` в вердикт не входят.
- Копии на бандле прогона `make e2e`, база — копии задачи 21.1 (журнал, «Task 21.1»), сравнение `cmp.py`:
  - `settings-nowm.sh` (`target/e2e/settings/20261205-003535-70116/`) — код 0, 21 обязательный пункт `pass`, `zones` — `pass`.
  - `conformance-nowm.sh` (`target/e2e/conformance/20261205-003711-80068/`) — код 1: 72 пункта, `pass` 64, `fail` 7, `not_run` 1 (`voiceover-speech`). Семь новых: `conform-settings-center`, `-filter-empty`, `-left`, `-left-content`, `-bottom` — `pass` в четырёх ячейках; `-appearance` и `-right` — `fail` радиуса (выше). Перенятые — без изменения статусов против базы: `conform-workbench-switcher` — перенятый `fail` ADR-0037 (`tabs.tab.1::after` `underline`), четыре `conform-palette-*` — та же ошибка исполнения окном 20 процесса Dock (PID 88702).
  - `keyboard-nowm.sh` (`target/e2e/keyboard/20261205-004847-42899/`) — код 3, как в базе: не-`pass` — перенятый `fail` ADR-0037 `palette-latency` и необязательные `not_run` `exit-chord-hid`, `folder-drop-hid`.
  - `navigator-nowm.sh` (`target/e2e/navigator/20261205-010029-80799/`), `appkit-nowm.sh` (`target/e2e/appkit/20261205-010328-93484/`), `plugins-nowm.sh` (`target/e2e/plugins/20261205-010631-5701/`), `layout-nowm.sh` (`target/e2e/layout/20261205-010855-11005/`) — код 0, как в базе; `cmp.py` расхождений статусов и причин не нашёл. Каталоги — `dirs.txt`.

### Вывод

Пункты этапов 2, 4 и 5 — все 21 `pass`, `zones` — `pass` после правки раскладки. Из семи новых `conform-*` пять `pass`, `conform-settings-appearance` и `conform-settings-right` — `fail` радиуса плашек, ждут решения владельца. Перенятые — как в базе предусловий (задача 21.1). Формальный `make e2e` не дошёл до сценариев из-за AeroSpace — вердикт по копиям.

## Task 26

Итерация 2026-12-05. Сырые данные — `target/runs/20261203-settings-panel/task-26/`: `head` (`4d3d8a34`), `bundle.log` (`make bundle`, код 0), помощники `start.sh`, `ctl.sh`, `key.sh`, `idof.py` (копии прохода задачи 20 плана `status-line-v2`, `start.sh` перезапускает тот же профиль по `PROFILE`), `menu.js` и `button.js` (`AX_MENU_JS` и `AX_BUTTON_JS` из `scripts/e2e/settings.sh`), `hover.py`, `acceptance.sh` и `acceptance.log`, чтения и снимки `acc/`, суждения `verdict.py`, `verdict.log` и `result.json`, проба `probe/`, `check-fast.log`. Среда та же, что в задачах 21.1–25: встроенный экран (масштаб 2, 120 Гц), AeroSpace, `dndmode`.

### Документы

- `docs/ux.md`, поток 16: снята оговорка «до P1.8», выбор оформления хранится в `appearance.theme` и переживает перезапуск, повтор действующего варианта файл не трогает; строка «Настройки» потока (`Space ,`, `Cmd-,`, «shellio → Настройки…», 1 действие); CLI `panel open settings --all` и `config …`; клавиши `Cmd-,` (`global`, действует из поля) и `<leader>,` (`navigation`), клавишу показывает только пункт меню приложения.
- `docs/ux.md`, «Пограничные пути»: неверное значение, неизвестная таблица или ключ, нечитаемый `settings.toml` с отказом записи `settings_unreadable`, файл-ссылка (общее правило `settings.toml` и `keymap.toml`), ссылка в никуда с отказом `settings_write_failed`, каталог без записи, `Cmd-,` и `Space ,` на главной воркспейса. Тексты — из `Diagnostic::message` (`crates/shellio-settings/src/lib.rs:226`), причин разбора (`parse.rs:36`–`:67`) и `SettingsError::message` (`apps/shellio/src/settings_service.rs:76`).
- Строка «Ссылка `settings.toml` ведёт в никуда»: `load` в ветке `BrokenLink` применяет умолчания (`current.apply(None).rejected(…)`, `apps/shellio/src/settings_service.rs:382`), а диагностика вида `Unreadable` печатает «… — действуют прежние настройки»; так и в выводе `write-refused` задачи 25 (`target/e2e/settings/20261205-003535-70116/write-refused/dangling-reload.stdout`: оба параметра с источником `default`). Документ передаёт текст как есть с пометкой, расхождение — `.backlog/settings-dangling-link-message-says-previous-settings.md`; продукт не правился (вне задачи).
- `docs/ux.md`, «Режимы и клавиши»: абзац `settings.toml` рядом с `keymap.toml` — параметры и умолчания, горячая перезагрузка, запись только своего ключа, права `0700` и `0600`, предел гарантии, `config list|get|set|reload`. «Фильтр панели» называет «Настройки».
- `docs/ux.md`, «Раскладка по умолчанию»: «Вид → Открыть панель» с пунктом «Настройки» в порядке регистрации (`apps/shellio/src/plugins.rs:42`), зона по умолчанию — центр, «Настройки» — одна панель на приложение, повтор из другого воркспейса переносит её вместе с разделом и курсором.
- `docs/ux.md`, «Строка статуса»: сообщение об ошибке и отказе записи `settings.toml`, уход сообщения после исправления файла.
- `docs/ux.md`, «Адаптация панелей к зонам»: строка «Настройки» таблицы (сбоку вглубь, центр колонками 180/210 от 620 точек, низ колонками с обычными строками; передача задачи 25 — в низкой части «Оформление» показывает строки и пояснение, не помещающийся предпросмотр скрыт) и два абзаца о панели: разделы и строки, строка зоны самой панели, клавиши, фильтр и пустые выдачи («Раздел не найден», «Ничего не найдено», «Сбросить фильтр» — `plugins/settings/src/view.rs:395`), данные панели, CLI.
- Заголовок окна: служебной `ui prefs` в `docs/ux.md` уже не было (строка о внимании других воркспейсов называет `workspaces.cross_attention` и `config set`) — правки не потребовалось.
- `docs/architecture.md`: служба настроек `settings_service.rs` (очередь, порядок записи, первый снимок, ответ после применения, подписка) и общее наблюдение `config_watch.rs` (имя файла и сигнал очереди, каталог цели ссылки, объединение 100 мс — `WATCH_DEBOUNCE`, остановка вместе со службой); плагин `settings` — проекции `SettingsProjection` и `ZonesProjection`, намерения `settings.set`, `layout.toggle.*`, `workbench.switcher`, данные панели, контролы `ItemRow`; `plugins/settings` в перечне плагинов репозитория.
- `docs/build.md`, `settings.sh`: снята устаревшая фраза «пункты этапов панели до своих задач — `not_run`» — с задачи 24 `DONE_STAGE` 5 и все 21 пункт обязательны, каркас этапов сохранён; ответ после применения и запись выбора темы ячейки и шага `cross_attention` в `settings.toml` профиля прогона.

### Приёмочный проход

Бандл — `make bundle` этой задачи (продукт равен коммиту задачи 25). Один профиль `/tmp/shellio-e2e.*` на весь проход (удалён после выхода вместе с каталогом проекта), владелец перезапускался пять раз. Клавиши — коды System Events, меню и кнопка заголовка — AX, мышь — только движение указателя в парах наведения. Суждения — `verdict.py` по чтениям `acc/`, итог `result.json`: 15 `pass`, `voiceover-read` — `not_run`.

- `home-refusal`: на главной `Cmd-,` и `Space ,` — по квитанции `panel.open` от `key` с `invalid_argument`, после каждого сочетания строка статуса «Рабочая область не открыта», «shellio → Настройки…» и «Вид → Открыть панель → Настройки» недоступны (`acc/home-menu.txt`).
- Поток 16, каждый выбор через перезапуск: «Вид → Оформление → Тёмное» — `dark`; кнопка «Оформление: тёмное» — `system`; `Cmd-Alt-t` — `light`; панель (`Cmd-,`, `j`, `l`, `j j`, `Enter` на «Тёмная тема») — `dark`; `ui appearance light` — `light`. До перезапуска и в первом чтении после готовности владельца `ui.window.appearance_choice` и `config list` называют выбор с источником `file`, светлота окна вслед (`first-*.png`). Внимание из панели (`Enter` на строке) — `true` в файле и переключателе, после перезапуска `ui.window.cross_attention` — `true`; раздел и курсор (`general`, `content`, `cross`) пережили перезапуск.
- Панель без мыши: в каждом месте `h`, `k k`, `l`, курсор `k`×5 и `j`×4 на строку внимания, `Enter` дважды, `h`, затем `j l k k k j Enter` («Светлая тема») и `j Enter` («Тёмная тема»), `h k`. Перенос — `Ctrl-w L`, `Ctrl-w H`, `Ctrl-w J`, `Ctrl-w K`, каждый одним нажатием дошёл до своей зоны. Центр 936×606 и низ 936×200 — колонки после `l` и `h`; правая и левая 370×606 — список, после `l` содержимое, после `h` снова список. Везде: внимание `true → false → true` с переключателем вслед, тема `light`, затем `dark` в файле и окне, радио-кнопка только у выбранной строки, в конце — список на «Общих». Внизу видны все три строки «Оформления» и пояснение (`bottom-light.png`).
- Наведение по правилу «Наведение» — три пары `hover.py`: указатель уводится событием движения в угол экрана вне окна, снимок окна `screencapture -l`, затем 40 событий движения к центру узла без щелчка, второй снимок; `ui.inspect` до и после каждого снимка. Окно между снимками пары не менялось: вне кадра цели ни одного изменённого пикселя, чтения различаются только стилем целевой кнопки (заливка наведения) и поздним радиусом контролов, над которыми прошёл путь указателя.
  - невыбранная строка раздела «Оформление» (курсор на «Общих» в списке): тон у края 16 → 42, изменено 16808 из 17888 пикселей кадра; выбранная «Общие» — 50, выбор сильнее наведения, как `.row` прототипа;
  - невыбранная строка «Правая зона» с переключателем (курсор в содержимом на строке внимания): 16 → 42, 122507 из 125496;
  - «Сбросить фильтр» пустой выдачи содержимого (`ui filter zzzz`): 16 → 42, `style.fill` кнопки 10/9/8 → 37/36/33, 11260 из 13520.
- `voiceover-read` — `not_run`: речь VoiceOver автоматика не наблюдает; AX-роли и подписи контролов (`AXCheckBox` переключателей с подписью строки, `AXRow` строк, `AXButton` «Сбросить фильтр») прочитаны `ui.inspect`.
- Проба `probe/` перед проходом (отдельный профиль, удалён) установила координаты: кадры `ui.inspect` — в точках окна снизу вверх, экран событий — сверху вниз.

### Рубеж

`check-fast.log` — `make check-fast PKGS="shellio"`, код 0: `fmt` и `clippy` всего workspace прошли, тесты пакета — 574 пройдено, 0 упавших.

## Task 27

Итерация 2026-12-05, 01:24–02:10. Сырые данные — `target/runs/20261203-settings-panel/task-27/`: `head` (`cb32faf4`), `check.log`, `check.code`, `e2e-1.log`, `e2e-1.code`, `e2e-1.start`, `make-copies.py` и копии `*-nowm.sh`, `copies.sh`, `copies.times`, журналы копий `*-1.log`, `cmp.py`, `dirs.txt`. Среда та же, что в задачах 21.1–26: встроенный экран, AeroSpace (pid 46478), `dndmode --watch`. Продукт не менялся с коммита задачи 25.

### Прогоны

- `check.log` — `make check`, код 0, 2667 тестов, ни одного `failed`.
- `scripts/e2e/with-latin-input.sh make e2e` (`e2e-1.log`, код 2): бандл без пересборки, `single-instance.sh` — код 0 (`target/e2e/single-instance/20261205-012913-29189/`), `appkit.sh` — код 1 на предусловии «запущен оконный менеджер AeroSpace», остальные не запускались — как в задачах 10, 21.1 и 25.
- Копии `*-nowm.sh` сделаны `make-copies.py` задачи 25 и побайтно совпали с её копиями: сценарии `scripts/e2e/` с задачи 25 не менялись. Копии шли по одной под `with-latin-input.sh` одним фоновым запуском `copies.sh` из оболочки инструмента; терминал-предок (agterm) найден, отказа предусловия, как у отсоединённого запуска задачи 25, не было.
- Сравнение `cmp.py` с копиями задачи 25 (журнал, «Task 25»): ни одного расхождения статуса и ни одного расхождения причины не-`pass` пунктов ни в одном сценарии.
  - `settings-nowm.sh` (`target/e2e/settings/20261205-013000-33735/`) — код 0, 21 обязательный пункт `pass`.
  - `conformance-nowm.sh` (`target/e2e/conformance/20261205-013124-43701/`) — код 1: 72 пункта, `pass` 64, `fail` 7, `not_run` 1 (`voiceover-speech`). `conform-settings-appearance` и `conform-settings-right` — `fail` только `radius` `chip.1`…`chip.3` 999 против 10 в четырёх ячейках; `conform-workbench-switcher` — перенятый `fail` ADR-0037; четыре `conform-palette-*` — та же ошибка исполнения окном 20 процесса Dock (PID 88702).
  - `keyboard-nowm.sh` (`target/e2e/keyboard/20261205-014258-6149/`) — код 3: перенятый `fail` ADR-0037 `palette-latency`, необязательные `not_run` `exit-chord-hid`, `folder-drop-hid`.
  - `navigator-nowm.sh`, `appkit-nowm.sh`, `plugins-nowm.sh`, `layout-nowm.sh` — код 0; каталоги — `dirs.txt`.

### Вывод

Формальный рубеж не выполнен по двум причинам, обе известны и не новы: `make e2e` не доходит до сценариев при запущенном AeroSpace, а `conform-settings-appearance` и `conform-settings-right` падают на радиусе плашек до решения владельца по `.backlog/settings-chip-radius-999-fails-conformance.md`. Остальное — `pass` или перенятые исходы базы предусловий; против задачи 25 изменений нет.

## Task 28

Итерация 2026-12-05. Сырые данные — `target/runs/20261203-settings-panel/task-28/`: `head` (`f1c7f8be`, задача 27), `check.log`, `check-spikes.log` и времена запуска. Продукт не менялся с коммита задачи 25, задача правит только документы.

### ADR

Разделы «Уточнено в P1.8: настройки» добавлены перед «Условием пересмотра» в ADR-0018, ADR-0007, ADR-0008, ADR-0010, ADR-0021, ADR-0025 и ADR-0037 по образцу итоговых разделов P1.7 и `status-line-v2`. Пути прогонов — рубеж задачи 27 (`task-27/check.log`, копии `settings.sh` `target/e2e/settings/20261205-013000-33735/`, `conformance.sh` `target/e2e/conformance/20261205-013124-43701/`, `keyboard.sh` `target/e2e/keyboard/20261205-014258-6149/`, остальные — `task-27/dirs.txt`) и приёмочный проход задачи 26. Формы, которые планирование не задавало, собраны из строк ⚠️ задач 2–25 и записей журнала; имена тестов проверены по коду.

- ADR-0018: подтверждено для `settings.toml` — строка «TOML, горячая перезагрузка» и правило последней исправной версии; основанием статуса `Proposed` остаётся пакетная запись частых событий (P2.2). Отрицательные выводы — ссылка в никуда `keymap.toml` без диагностики, текст сообщения ссылки в никуда `settings.toml`, предел гарантии записи.
- ADR-0007: номера протокола, которые раздел планирования оставил выводу, — 9 (задача 6) и 10 (задача 8).
- ADR-0021 и ADR-0037: формальный рубеж не получен, правило «Готовность при коде 3» не снято; не-`pass` по состоянию и ключу перечислены.
- `docs/adr/README.md`: в название семи строк добавлено «в настройках P1.8», в последнюю колонку — исход.

### Решение

Не-`pass`, которые план оставил, записаны в ADR-0021 как не блокирующие готовность следующего плана, пока у них нет решения: радиус плашек `conform-settings-appearance` и `conform-settings-right` ждёт владельца, `conform-workbench-switcher` и `palette-latency` перенятые, `conform-palette-*` — ошибка исполнения чужим окном. Основание: предусловие плана `keymap-editor` берёт правило готовности и перенятые `fail` из итога этого плана; без записи он не мог бы начаться без решения владельца, а ADR-0036 запрещает исполнителю останавливаться ради него. Отвергнуто: считать радиус плашек блокирующим — исполнитель его устранить не может (пересъём и правка меры запрещены). Решение обратимо: владелец по пункту `.backlog/settings-chip-radius-999-fails-conformance.md` меняет его.

### Документы и перенос

- `docs/phase-1-shell.md`: статус шага P1.8 (⬜, план `settings-panel` выполнен, `keymap-editor` не начат), раздел «Итог плана `settings-panel`» с передачами плану `keymap-editor`, три ссылки на план переведены на `completed/`.
- План перенесён `git mv` в `docs/plans/completed/`; внутри — ссылки `../` → `../../`, журнал `journal/` → `../journal/`, `completed/20261203-status-line-v2.md` и `20261203-keymap-editor.md` — соседний и родительский каталоги; проверка всех относительных ссылок перенесённого плана — ни одной битой.
- Ссылки на план: семь разделов планирования ADR, `docs/plans/20261203-keymap-editor.md` (Overview и предусловие, которое получило ссылку), `docs/plans/completed/20261203-status-line-v2.md` (Overview). Пути в обратных кавычках (список файлов задачи 22 плана `status-line-v2`, журналы и записи хода исполнения) — история, не правились.
- Строка P1.8 `docs/roadmap.md` остаётся ⬜: её отмечает план `keymap-editor`.

### Рубеж

После переноса, одним фоновым запуском подряд: `make check` (`check.log`, 02:15–02:16) — код 0, 2667 тестов, 0 упавших; `make check-spikes` (`check-spikes.log`, 02:16–02:17) — код 0, 2072 теста, 0 упавших.
