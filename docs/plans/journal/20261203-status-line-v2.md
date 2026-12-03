# Журнал плана `status-line-v2`

Подробные записи исполнителя к [плану](../completed/20261203-status-line-v2.md) ([ADR-0041](../../adr/0041-execution-pace.md)). В плане остаётся строка решения со ссылкой сюда. Пути `target/` в записях — сырые выводы на машине исполнителя.

## Task 1: ADR до реализации

### Предусловия

- Первая попытка задачи (2026-12-03, 16:46–16:51) остановилась на предусловии «этот план, оба плана P1.8 и все пункты `.backlog/` лежат в git»: трёх планов и 34 пунктов `.backlog/` в git не было. Её незакоммиченные записи (⚠️ в плане и этот журнал) в рабочем дереве не сохранились. Владелец закоммитил планы и пункты бэклога, задача начата заново 2026-12-03, 17:33.
- `docs/plans/completed/20261128-navigator-panel.md` есть.
- Три плана (`20261203-status-line-v2.md`, `20261203-settings-panel.md`, `20261203-keymap-editor.md`) в git; `.backlog/` — 110 файлов, все в git (`git ls-files .backlog | wc -l` = `ls .backlog | wc -l` = 110).
- Рабочее дерево чистое до правок задачи (`git status --short` пуст).
- `make check-fast PKGS="shellio-theme"` (`target/runs/20261203-status-line-v2/task-1/check-fast-theme.log`) — код 2: `clippy` всего workspace прошёл, `shellio-theme --test icons` упал ровно на `every_prototype_icon_has_contours` и `product_icons_equal_prototype_icons` («значок awake расходится с прототипом»), третий тест набора и остальные наборы пакета прошли.
- `make check-fast PKGS="shellio-e2e"` (`task-1/check-fast-e2e.log`) — код 2: наборы `lib`, `shellio-e2e-oracle`, `calibrate`, `calibrate_script`, `codes` прошли, `conform` — 45 `ok`, 1 `FAILED`: `coverage_subcommand_passes_the_recorded_p15_window`. Наборы пакета после `conform` cargo не запускал (остановка на первом упавшем наборе), их подтверждает полный `make check` задачи 5, как записано в разделе «Предусловия».
- Других упавших тестов нет: предусловия выполнены.

### Документы

- Разделы «Уточнено в `status-line-v2` (планирование)» добавлены в ADR-0043, ADR-0010, ADR-0037, ADR-0021, ADR-0025 и ADR-0026 перед «Условием пересмотра». Содержание взято из разделов плана «Решения планирования», «Правила плана», «Правила выбора», «Остаток сверки», «Правки прототипа этого плана» и «Матрица приёмки»; новых правил сверх плана нет.
- Ссылки на пункты `.backlog/` в ADR записаны именами в обратных кавычках, а не ссылками: задачи 5, 10–13 и 15–18 удаляют эти файлы.
- ADR-0010: подсказка «поиск» раздела «Уточнено в P1.6 (планирование): наложения» названа недействующей вместе с правилами раздела «Уточнено в P1.6 (планирование)». Строки связи в шапке не добавлены: обе части уже покрывает решение ADR-0043 («Слот сообщения»), а сам раздел планирования решение ADR-0010 не меняет.
- ADR-0021: раздел отвечает на вопрос раздела «Уточнено в P1.7: навигатор», «Готовность при коде 3», формулировкой исходов задачи 22 плана.
- `docs/adr/README.md`: строки индекса 0010, 0021, 0025, 0026, 0037 и 0043 дополнены «при планировании `status-line-v2`».
- `docs/phase-1-shell.md`: вступление ссылается на план, таблица шага получила статус, ссылку на план и ADR-0021, 0025, 0026 в строке «Решения»; открытые вопросы о кнопках зон на Home, маршруте после CLI-переноса и «Выбрать папки…» получили решения владельца 2026-12-03 со ссылкой на план. Закрывает их задача 22 по итогу плана. Вопрос о краске нажатия кнопки sheet и вопрос об отмене скрытия план не решает и не трогает.

### Рубеж

- `make check-fast PKGS="shellio-conformance"` — `target/runs/20261203-status-line-v2/task-1/check-fast-conformance.log`: код 0, `fmt` и `clippy` всего workspace прошли, все наборы `shellio-conformance` (94 теста, в том числе проверки репозитория и раздела планов) прошли.

## Task 2: Строка статуса (этап 2): значки набора

- Фрагменты `awake`, `gauge`, `claude`, `codex`, `nvim` перенесены в `ICONS` (`crates/shellio-theme/src/icons.rs`) из `prototype/js/core/util.js` программно, строкой в строку, без правки контуров; места в таблице — по порядку байтов имён (`awake` перед `book`, `claude` перед `clock`, `codex` перед `commit`, `gauge` перед `gear`, `nvim` перед `okc`), его проверяет `table_is_sorted_and_every_icon_parses`.
- Потребителей с исчерпывающим разбором имён значков нет: имена — строки, неизвестное имя рисуется системным символом или значком по умолчанию. Других файлов задача не меняет.
- Новые тесты: `icons::tests::set_icons_keep_their_contours_and_paints` (состав и краска контуров пяти значков, дуга шкалы `gauge` кончается в своей цели, восемь лучей `claude`) и `shellio-appkit` `icon::tests::every_set_icon_draws_from_its_contours` (каждое имя набора, в том числе пять новых, даёт шаблонный и цветной `NSImage` своих контуров нужного размера). Отдельного теста отрисовки по всем именам в `shellio-appkit` до задачи не было.
- Рубеж `make check-fast PKGS="shellio-theme shellio-appkit"` — `target/runs/20261203-status-line-v2/task-2/check-fast.log`: код 0, `fmt` и `clippy` всего workspace прошли, `product_icons_equal_prototype_icons` и `every_prototype_icon_has_contours` проходят, упавших тестов нет.

## Task 3: Строка статуса (этап 2): плашка режима и слот без подсказок

### Код

- `crates/shellio-appkit/src/status_line.rs`: `MODE_WIDTH` 56, `mode_title` — «НАВИ» и «ВВОД», новая `mode_ax_name` — «Режим клавиатуры: навигация» и «Режим клавиатуры: ввод»; AX-имя плашки ставят `StatusView::new` и `set_left`, подпись поля — `apply_theme`. Узел `status.mode` берёт текст поля (`with_text_of`), поэтому сверке уходит «НАВИ», а не AX-имя.
- `StatusSlot::Hints` заменён на `StatusSlot::Empty`; `shows_text` — только сообщение. Удалены `StatusHint`, `HintFrames`, `hint_frames`, `HintViews`, `rebuild_hints`, `HINT_GAP`, `LABEL_GAP` и реэкспорт `StatusHint` в `lib.rs`. `key_badges`, `key_line` и `chip_badges` остались общими.
- `set_left(mode, &[String])`: префикс — строки аккордов маршрутизатора, пустой срез — префикса нет. Значки собирает `key_badges` и рисует `KeyBadge` (тот же вид, что у which-key и sheet); значки переиспользуются (`dress_prefix`: прежние получают новые подписи, лишние уходят из иерархии).
- Раскладка значков — чистая `prefix_frames`: с `left + 12`, через 3, высотой 17 по середине под линией (`.hints`, `.hints .h`, `kbd` прототипа). Значок не сжимается: не помещающийся целиком до правого поля строки 6 и отступа слота 12 не рисуется (`None`). Прототип в этом месте обрезает по `overflow: hidden`; в продукте префикс из двух-трёх значков в окно не меньше минимального всегда помещается, обрезка значка пополам показала бы нечитаемую клавишу.
- `inspect`: узел сообщения `status.message` — только в слоте «сообщение», значки `status.prefix.{n}` (`prefix_ids`) — только в слоте «префикс», уведомление — только в слоте «уведомление», пустой слот узлов не даёт. Ключей сверки значки префикса пока не несут: шаблоны `status.prefix` и их ключи — задача 7.
- `apps/shellio/src/window_ui.rs`: `show_hints` переименован в `show_status_left`; сборщик подсказок, `HintQuery`, `StatusText`, `StatusHint` и неиспользуемые `field` и `palette` ушли. Префикс — `status_prefix(&pending)`, строка `Chord::to_string` на аккорд; `sync_which_key(&snapshot.keymap, &pending)` получает прежний срез.
- Подпись плашки обрезалась на последней букве: снимок дымового прогона показал «НАВ» и «ВВО», та же обрезка видна на снимке до плана (`target/task8/old-mode.png`, «НАВИГАЦИ»). Кадр поля был `intrinsicContentSize` без полей ячейки. Поле подписи теперь ставит `style::label_field_rect` по ширине набора строки с разрядкой, как остальные подписи; повторный снимок — «НАВИ» и «ВВОД» целиком. Без исправления пункт задачи «подписи «НАВИ» и «ВВОД»» не выполнялся.

### Тесты

- `status_line.rs`: ожидания кадров сообщения и уведомления пересчитаны от 56 (`message_slot_wraps_the_text_with_its_padding` — по паспорту v2 `status-split-no-room`, слот с 56); новые `toast_of_the_notification_list_follows_the_mode_plate` (кадры паспорта v2 `notification-list`: группа с 56, заголовок 67, текст 346,75, действие 644,992188, `+N` 716,882812), `prefix_keys_follow_the_mode_plate` (68, 98 через 3, y 5), `narrow_line_drops_the_prefix_keys_that_do_not_fit_whole`, `prefix_nodes_are_numbered_in_order`; `mode_plate_names_the_mode` проверяет ширину, подписи и AX-имена; тесты слота — префикс, сообщение, уведомление, пусто.
- Четыре уровня важности: префикс > сообщение > уведомление — `StatusSlot::of` (тесты выше); уведомление с действием > без действия — `notifications::tests::action_outranks_newer_plain_and_counts_the_rest` (выбор `Notifications::shown`), он не менялся и проходит.
- `window_ui.rs`: `status_message_is_keyed_only_with_shown_text` без ключей `status.hint.*`, значки `status.prefix.{n}` ключа сообщения не получают; новый `status_prefix_and_which_key_read_the_same_chords` — на `[Space]`, `[Ctrl-w]` и `[Space, w]` префикс строки (`Space`; `Ctrl-w`; `Space`, `w`), значки (`Space`; `Ctrl`, `w`; `Space`, `w`), id узлов и `which_key(...).prefix` на тех же аккордах совпадают.
- `StatusLine::inspect` в юнит-тесте не построить: виду нужен `MainThreadMarker`, у потоков `cargo test` его нет, `App::at` закрыт в crate. Живой `inspect` на одном и на нескольких аккордах проверен дымовым прогоном ниже.

### Дымовой прогон

- `make bundle` — `target/runs/20261203-status-line-v2/task-3/bundle.log`, после исправления подписи — `bundle-2.log`, оба код 0. Сценарий `target/runs/20261203-status-line-v2/task-3/smoke.sh`, вывод — `smoke-run.log` и `smoke/`, первый проход (до исправления подписи) — `smoke-1/`. Профиль `/tmp/shellio-e2e.*` удалён после выхода владельца.
- Плашка: `status.mode` 56×25, подпись «НАВИ»; AX (System Events) — `AXButton`, «Режим клавиатуры: навигация», помощь «Переключить режим». В поле «Демо: поле» после `i` — «ВВОД», AX «Режим клавиатуры: ввод»; Esc — снова «НАВИ». Пустой слот — узлов после плашки нет.
- `Space`: один узел `status.prefix.1` «Space» (68, 41,5×17); which-key с префиксом `["Space"]`. Esc — узлов префикса нет. `Ctrl-w`: `status.prefix.1` «Ctrl» (68, 35,5×17) и `status.prefix.2` «w» (106,5, 17×17); Esc — узлов нет.
- Сообщение отказа: терминал в правой зоне, `Ctrl-w v` — `status.message` «Правая зона делится одна над другой: Ctrl-w s» с x 56.
- Щелчок плашки на терминале даёт `mode.toggle` с отказом `not_applicable` (`smoke-1/rc.stdout`): переключение режима у терминала не применимо, это прежнее поведение, а не правка задачи.

### Рубеж

- `make check-fast PKGS="shellio-appkit shellio"` — `target/runs/20261203-status-line-v2/task-3/check-fast.log` (до исправления подписи) и `check-fast-2.log` (итог): оба код 0, `fmt` и `clippy` всего workspace прошли, тесты обоих пакетов — 941 пройден, 0 упавших.

## Task 4: Строка статуса (этап 2): сборщик подсказок уходит

### Код

- Удалены `crates/shellio-keymap/src/status_hints.rs` и `crates/shellio-keymap/tests/status_hints.rs`; из `lib.rs` ушли `mod status_hints` и экспорт `Hint`, `HintQuery`, `PanelHint`, `StatusText`, `status_hints`. `MAX_HINTS` был закрытой константой модуля и ушёл вместе с ним.
- Потребителей вне модуля и его теста не было: `grep -rn` по `crates`, `apps`, `plugins` на `status_hints`, `PanelHint`, `HintQuery`, `MAX_HINTS`, `StatusText` и слово `Hint` нашёл только удалённые файлы и строку экспорта. `HintLabels`, `HintStep`, `hint_labels` — метки перехода `f` (модуль `hints`), остаются.
- `Keymap::key_for` остаётся: он публичный и используется в тестах `keymap.rs`. `serde_json` в `shellio-keymap` используют и другие модули, зависимость не меняется.
- Документация crate (`lib.rs`) и `docs/architecture.md` (раздел `shellio-keymap`) больше не называют выбор подсказок строки статуса.

### Рубеж

- `make check-fast PKGS="shellio-keymap shellio-appkit shellio"` — `target/runs/20261203-status-line-v2/task-4/check-fast.log`: код 0, `fmt` и `clippy` всего workspace прошли, тесты трёх пакетов — 1021 пройден, 0 упавших.

## Task 5: Строка статуса (этап 2): новая запись окна `p15`

### Съём

- `make bundle` — `target/runs/20261203-status-line-v2/task-5/bundle.log`, код 0.
- Способ — копия одного съёма ячейки свежего прогона `conformance.sh` на этом бандле (правило выбора «Запись окна»: состояние `layout-all-zones` идёт в прогоне третьим, ручная сборка сцены длиннее).
- Первый прогон `scripts/e2e/with-latin-input.sh scripts/e2e/conformance.sh` (`task-5/conformance.log`, каталог `target/e2e/conformance/20261203-180519-40889/`) — код 1 до первого пункта: «предусловие: запущен оконный менеджер AeroSpace». Исполнитель AeroSpace не выключает (как в плане `navigator-panel`, журнал, задачи 6 и 10).
- Второй прогон — копия сценария `task-5/conformance-nowm.sh`: от `scripts/e2e/conformance.sh` отличается двумя строками — абсолютный `here` и список оконных менеджеров `(NoSuchWindowManager)`; лог `task-5/conformance-2.log`, каталог `target/e2e/conformance/20261203-180724-44642/`. Окно владельца AeroSpace не трогал: подготовка состояния прочитала 1180×720.
- Ячейка `conform-layout-all-zones/light-normal/`: оракул принял пару на съёме 2 (код 0, «паспорт и продукт совпали»). В запись взяты `2.inspect.stdout`, `2.window.stdout` и `2.png` (не `2.raw.png`) одного съёма.
- Проверка записи: `ui.window` — режим `normal`, кадр 1180×720, масштаб 2, `sRGB IEC61966-2.1`, тема `light`, контраст `normal` (`override`); PNG 2360×1440. Узлы строки статуса в `ui.inspect` — только `status` (1180×26) и `status.mode` (56×25, подпись «НАВИ»): ни `status.hint.*`, ни узлов слота.
- Путь бандла `/Users/…/target/bundle/shellio.app/` в обеих JSON-записях заменён на `/fixture/`: шрифт `file:///fixture/Contents/Resources/Fonts/JetBrainsMono-Regular.ttf`, подстрока `/Contents/Resources/Fonts/`, по которой оракул узнаёт вложенный шрифт, сохранена; `/Users/` и `target/bundle` в записях не осталось. Прежняя запись держала полный путь бандла, хотя комментарий у `recorded` уже называл `/fixture/`.
- Экран прогона — внешний «Redmi 27 NU» с масштабом 2 (база P1.7 снималась на встроенном экране). Для записи это условие задачи выполняет; вердикты остальных ячеек прогона формальным исходом не являются. Замечено для задачи 9: в ячейках `dark-high` (и `dark-normal` у `layout-split-center`) этого прогона расходятся заливки `zone.*::after` приглушённых частей и маски значков вкладок нижней части — в базе эти ячейки останавливались на расхождениях `status.*`.

### Тесты

- Комментарии у `recorded` и `p15_inspect` (`crates/shellio-e2e/tests/conform.rs`) описывают строку статуса v2 и происхождение записи. Записи `workspace-edit-*` и `tolerances.json` не тронуты.
- Пункт `.backlog/status-line-v2-breaks-recorded-window-coverage.md` удалён: запись окна снята со строки v2.
- Записи `workspace-edit-*` не переснимались: их тесты проходят.

### Рубеж

- Полный `make check` — `target/runs/20261203-status-line-v2/task-5/check.log`: код 0, 2476 тестов пройдено, 0 упавших. `coverage_subcommand_passes_the_recorded_p15_window` и все 46 тестов `--test conform` проходят; красных тестов предусловия больше нет, другого упавшего теста нет.

## Task 6: Строка статуса (этап 2): сцена и ключи без подсказок

### Код

- `crates/shellio-conformance/src/scene.rs`: удалены поле `Capabilities::hints`, поле `SceneStatus::hints`, тип `StatusHint` и проверка «больше трёх подсказок» в `Scene::check`. Обе структуры остаются `deny_unknown_fields`: сцена с полем `hints` теперь отвергается как с неизвестным полем.
- `crates/shellio-conformance/src/keys.rs`: шаблоны `status.hint.{n}`, `.key`, `.key.{n}`, `.label` удалены из таблицы ключей.
- Правило `kind_of` «`span` с номером после `.hint.` — группа» (`src/cdp.rs`) остаётся: его использует подвал палитры `palette.footer.hint.{n}`; комментарий называет теперь подвал палитры, а не строку статуса.
- `crates/shellio-e2e/tests/conform.rs` подсказок не читал: правка не понадобилась.

### Тесты

- `tests/library.rs`: шаблоны `status.hint.1`, `status.hint.1.key.1`, `status.hint.1.label` добавлены в отвергаемые ключи; разбор возможностей плагина проверяет `input` и `list_keys` вместо подсказки; отказ «больше трёх подсказок» заменён отказом неизвестного поля `hints` у возможностей плагина и у `status` сцены.
- `src/keys.rs` и `tests/cdp.rs`: проверки вида узла по ключу `status.hint.*` переписаны на ключи подвала палитры (`palette.footer.hint.*`), принадлежность поверхности палитре — на `status.message`.
- Сцены `conformance/scenes/p15.json` и `p17.json` поле `hints` не задают и читаются без изменений (тесты разбора сцен проходят).

### Рецепты `hints-full` и `hints-partial`

- Сверены без правки файлов: в `post.composition.statusline` обоих рецептов стоит ровно `["status.mode"]`, как отдаёт `SceneStatus::controls` сцены без `load`.

### Рубеж

- Первый запуск `make check-fast PKGS="shellio-conformance shellio-e2e"` упал на `cargo fmt --check` (длинные строки `tests/cdp.rs`); после `cargo fmt` повтор — `target/runs/20261203-status-line-v2/task-6/check-fast.log`: код 0, `fmt` и `clippy` всего workspace прошли, тесты двух пакетов — 0 упавших.

## Task 7: Строка статуса (этап 2): префикс под сверкой и порядок слота

### Прототип

- `prototype/js/core/shell.js`: обёртка префикса — `<div class="sb-prefix">` вместо `.hints`, значки — `K.kbd(St.pending.join(' '), 'status.prefix')`: один значок — `status.prefix`, несколько — `status.prefix.{n}`. Сообщение берётся из `S.statusMsg()`; `toastHtml` и `statusClass` читают `S.slotToast()`.
- `prototype/js/core/overlays.js`: `S.statusMsg` (отказ живой строки или сообщение сцены) и `S.slotToast` — уведомление слота, `undefined`, пока есть префикс или сообщение. Отрисовка, класс строки и часы действия (`expire`: `onScreen` растёт, только если `S.slotToast() === t`) читают это одно условие.
- `prototype/css/app.css`: правила `.hints` переименованы в `.sb-prefix` с теми же значениями; мёртвые `.hints .h em` и `.hints .to` (подсказки) ушли; `.status.has-act .hints` удалено, медиа-правило `≤1440px` прячет при уведомлении только `.sb-opt`. Других элементов с классом `hints` в прототипе нет (`grep` по `prototype/js` и `prototype/css`): метки перехода рисуются классом `hint`.
- `prototype/js/conformance.js`: умолчание `hints: []` возможностей плагина сцены убрано. Полей `hints` у плагинов прототипа не было.

### Проверка прототипа

- Страница `target/runs/20261203-status-line-v2/task-7/slot-check.html` (скрипты прототипа плюс сценарий проверки), `chrome-headless-shell --virtual-time-budget=15000 --dump-dom`, вывод — `slot-check.txt`. Отрисовка в проверке синхронная (`S.renderNow`): `requestAnimationFrame` в виртуальном времени не срабатывает.
- Уведомление с действием и сроком 2000 мс: через 1 с в слоте `status.toast` с действием, `onScreen` 1000. `S.refuse` — в слоте только `status.message`, класс строки без `has-toast`/`has-act`; 5 с под сообщением — уведомление живо, `onScreen` всё ещё 1000. Сообщение снято — уведомление с действием вернулось.
- Префикс `Ctrl-w` закрыл уведомление (узлы `status.prefix.1`, `status.prefix.2`), 3 с под префиксом — живо, `onScreen` 1500 не растёт; префикс `Space` — один узел `status.prefix`. Префикс снят — уведомление вернулось и ушло, набрав на экране ровно 2000.

### Ключи и продукт

- `crates/shellio-conformance/src/keys.rs`: шаблоны `status.prefix` и `status.prefix.{n}`; тест `prefix_keys_are_key_badges_of_the_status_line` — ключи принадлежат поверхности строки статуса, `kbd` с ними — вид `Badge`, `status.prefix.0`, `status.prefix.1.key`, `status.hint.1` отвергаются.
- `crates/shellio-appkit/src/inspect.rs`: `ck::STATUS_PREFIX` в списке `ALL`. `status_line.rs`: чистая `prefix_cks(count)` по правилу `K.kbd`; `inspect` даёт значкам префикса ключ по порядку из полного числа значков, id узлов прежние `status.prefix.{n}`. Тест `prefix_keys_follow_the_kbd_rule` («Space» — один ключ без номера, «Ctrl-w» — два с номерами). Комментарии с классами прототипа названы `.sb-prefix`.
- Вне списка файлов задачи: `crates/shellio-appkit/src/lib.rs` — реэкспорт `prefix_cks`; `apps/shellio/src/window_ui.rs` — комментарий `status_keyed` и тесты: значки префикса проходят с собственным ключом, ключа сообщения не получают, `prefix_cks` на тех же аккордах. Поэтому рубеж задачи назвал и пакет `shellio`.

### Паспорта

- `make passports` — `target/runs/20261203-status-line-v2/task-7/passports.log`, код 0: 244 ячейки, два съёма каждой совпали, набор и `inventory.json` опубликованы (в инвентаре изменилась одна строка).
- Сравнение с HEAD без поля `validity` — `passport-diff.py`, вывод `passport-diff.txt`: изменились только `whichkey-leader` (во всех четырёх ячейках добавлен `status.prefix`, badge «Space», 68, 41,5×17) и `whichkey-ctrlw` (добавлены `status.prefix.1` «Ctrl» 68, 35,203×17 и `status.prefix.2` «w» 106,203, 17×17). Других добавленных, удалённых или изменённых элементов и полей нет, у остальных 236 паспортов изменился только штамп; новых и удалённых файлов в `conformance/` нет. `hints-full` и `hints-partial` — только штамп.

### Дымовой прогон

- `make bundle` — `task-7/bundle.log`, код 0. Сценарий `task-7/smoke-conformance.sh` — копия `scripts/e2e/conformance.sh` с тремя отличиями: абсолютный `here`, список оконных менеджеров `(NoSuchWindowManager)` (как в задаче 5) и `STATES=(whichkey-leader whichkey-ctrlw)`. Запуск через `scripts/e2e/with-latin-input.sh`, лог `task-7/smoke.log`, каталог `target/e2e/conformance/20261203-192130-29732/`.
- Оба рецепта исполнены до снимка: «шагов рецепта 1, постусловия выполнены», снимки сняты во всех четырёх ячейках. В `light-normal`, `light-high`, `dark-normal` обоих состояний оракул — код 0 «паспорт и продукт совпали». В `dark-high` обоих — код 3, четыре расхождения вне `status.*`: заливки `zone.bottom.part.1::after` и `zone.right.part.1::after`, маски значка и крестика вкладки нижней части — те же, что задача 5 видела в `dark-high` на внешнем экране. Судит их «Рубеж» 9.
- Узлы префикса продукта (`light-normal/2.inspect.stdout`): `whichkey-leader` — `status.prefix.1`, `KeyBadge`, ключ `status.prefix`, «Space»; `whichkey-ctrlw` — `status.prefix.1` ключ `status.prefix.1` «Ctrl» (68, 4, 35,5×17) и `status.prefix.2` ключ `status.prefix.2` «w». Отчёт ячейки перечисляет только расхождения: узлы префикса есть в паспорте и в чтении, расхождений по ним нет.

### Рубеж

- `make check-fast PKGS="shellio-conformance shellio-appkit shellio shellio-e2e"` — `target/runs/20261203-status-line-v2/task-7/check-fast.log`: код 0, `fmt` и `clippy` всего workspace прошли, тесты четырёх пакетов — 1208 пройдено, 0 упавших. Пакет `shellio` добавлен к названным в задаче: его тесты используют новый `prefix_cks` (правило «задача, которая меняет API crate, добавляет его потребителей»).

## Task 8: Строка статуса (этап 2): пункты `keyboard.sh`

### Подписи плашки

- `scripts/e2e/keyboard.sh`: `wait_mode` ждёт подпись «НАВИ» в Навигации и «ВВОД» во Вводе; тексты пунктов `filter` и `field-input` называют плашку «НАВИ». `scripts/e2e/plugins.sh`: комментарий `field_input` — режим Navigation, плашка «НАВИ». Других подписей «НАВИГАЦИЯ» в `scripts/e2e/*.sh` нет.

### Сверка чтений и ожиданий снимков

- `layout.sh` (`wait_status`, `:1388`) читает `status.message` по id: узел остался, текст сообщения тот же, сдвиг слота к 56 чтение не задевает.
- `navigator.sh`: `toast_is` и `toast_more` (`:1307`–`:1312`) читают части уведомления по ключам `status.toast.title`, `.action`, `.more` — ключи прежние; свой `wait_mode` читает только `ui.mode`, подпись плашки не читает. Нажатия кнопок строки статуса по AX-описанию — «Вернуть проект» (`:1753`), «Все уведомления: 2» (`:2101`), «Перейти» (`:4169`): это части уведомления, их описания v2 не меняет, AXPress от положения не зависит.
- `keyboard.sh`: `hints-f-label` ждёт 29-ю метку `fs status.mode` — id плашки прежний; `mute_facts` перечисляет видимые `status.*` с подписью без привязки к ключам подсказок.
- `*-expect/` (`appkit-expect` — 4 файла, `layout-expect` и `plugins-expect` — по 2): участки привязаны к компонентам `chrome`, `gallery.*` и `layout.panel.*`, ни одного — к `status` или `status.*`. `place` (`crates/shellio-e2e/src/expect.rs`) отвергает участок ближе `MIN_INSET` = 4 точки к любому видимому узлу, кроме самого компонента и его предков, а `status` и `status.mode` видимы всегда: участок, который задевал бы левые 112 точек строки, был бы ошибкой исполнения уже в базе. Плашка сузилась до 56 и места только освободила. Ожидания v2 никому не понадобились, файлы не менялись.

### Пункты

- Срез 14 (`STAGE`, `DONE_STAGE=14`), вызов после пунктов каталога у основного владельца, в своём воркспейсе `e2e-keyboard-s-<pid>`: его поток уведомлений пуст, его главная — главная пустого воркспейса. Пункт `remove-current-view` оставляет в основном воркспейсе уведомление с действием, а лишний воркспейс до пунктов каталога сдвинул бы `other` в `digit_scene`, поэтому пункты идут последними и в своём воркспейсе.
- Чтение строки — `status_of`: «подпись плашки|слот», слот — `empty`, `prefix:<ключ>=<подпись>…`, `message:<текст>`, `toast:<заголовок>|<действие>`, несколько видов через «+», любой узел `status.hint.*` — `hints:…`, нет плашки — «нет». Ожидание — `wait_slot`, опрос `ui.inspect` с крайним сроком `MIRROR_MS`; плашка входит в то же чтение, поэтому пустое или несвежее чтение пустым слотом не считается.
- `status-no-hints`: главная пустого воркспейса (`tree --all`: активный — новый воркспейс, маршрута нет), «Демо: список» в Навигации и во Вводе строки фильтра (`/`), «Демо: поле» во Вводе и после Esc в Навигации — «НАВИ|empty» или «ВВОД|empty».
- `status-mode-badge` на «Демо: поле»: переключение режима действует только у панели с получателем ввода (`applies` в `key_router.rs`), у терминала и списка `mode.toggle` даёт `not_applicable`. Подпись и ширина 56 — `ui.inspect`, AX-имя — описание кнопки через System Events (`AX_BUTTON_JS`, правило выбора «AX-имя в чтении»), щелчок — AXPress по AX-имени, свидетель — запись `mode.toggle` от `button`; клавиша — `Ctrl-\` в Навигации, запись `mode.toggle` от `key`.
- `status-prefix`: `Space` — `prefix:status.prefix=Space`, Esc — пусто без записи кольца и which-key; `Ctrl-w` — `prefix:status.prefix.1=Ctrl status.prefix.2=w`, Esc — пусто; продолжение `h` — запись `panel.focus.left` от `key`, слот пуст, which-key снят.
- `status-slot-order`: часы потока стоят (`ui notifications hold on`) от `project hide` собственного проекта пункта до «Показать»; в правой зоне вторая вкладка-терминал, как в `wrong-axis`. Уведомление «Проект «…» скрыт из списка» с «Показать» → `Space` даёт только префикс → Esc возвращает уведомление с действием → `Ctrl-w v` даёт только сообщение отказа «Правая зона делится одна над другой: Ctrl-w s» → `h` возвращает уведомление → «Показать» (AXPress) — запись `notification.run` от `button`, поток пуст, слот пуст.
- `ax_press` в `keyboard.sh` своя (как в `navigator.sh`), общий JXA `AX_BUTTON_JS` с режимами `read` и `press`. `fkey` модификаторы не передаёт: `Ctrl-w` шлёт `key … control`.

### Прогоны

- `make bundle` — `target/runs/20261203-status-line-v2/task-8/bundle.log`, код 0.
- Копии сценария для прогона собирает `task-8/make-copy.py`: абсолютный `here` и список оконных менеджеров `(NoSuchWindowManager)`, как в задачах 5 и 7 (AeroSpace запущен, исполнитель его не выключает); с `--only…` — только названные пункты. Запуск через `scripts/e2e/with-latin-input.sh`.
- Только срез 14 (`status-1.log`, `target/e2e/keyboard/20261203-193600-40523/`): четыре новых пункта — `pass`. После правки `status_of` (`-Mutf8`: «нет» в чтении без плашки печаталось бы двойной кодировкой; проверено на чтении без узлов — «нет|empty») повтор — `status-2.log`, `target/e2e/keyboard/20261203-194822-71361/`: четыре пункта — `pass`.
- Полный `keyboard.sh` (`full-1.log`, `target/e2e/keyboard/20261203-193653-43722/`) — код 3, 56 пунктов: 49 `pass`, среди них четыре новых, `field-input` и `filter`; `fail` — `palette-open` (щелчок по «⌘K поиск»), `palette-shadow-click` (щелчок в поле тени), `exit-chord-cancel` (щелчок в точке галереи); `not_run` — `palette-latency` и `palette-latency-345` («нет встроенного экрана 120 Гц»: окно на внешнем «Redmi 27 NU», 60 Гц), `exit-chord-hid`, `folder-drop-hid`. База (`navigator-panel`, задача 57) — 49 `pass` из 52, `fail` только `palette-latency`.
- Три отказа — щелчки `CGEvent` по координатам экрана. Повтор этих пунктов на том же бандле двумя копиями: со сценарием задачи (`three-new.log`, `target/e2e/keyboard/20261203-194149-61485/`) и со сценарием HEAD до задачи (`git cat-file -p HEAD:scripts/e2e/keyboard.sh`, `three-head.log`, `target/e2e/keyboard/20261203-194209-64906/`) — в обоих `palette-open`, `palette-shadow-click`, `exit-chord-cancel` — `fail` с теми же причинами, `exit-chord` — `pass`. Правка сценария этих отказов не вносит. Продукт (бандл после задач 3–7) и окружение (запущенный AeroSpace, внешний экран, проверка оконных менеджеров снята в копии) против базы на встроенном экране без оконного менеджера этим прогоном не разделены: здесь эти три пункта и `palette-latency` не судятся, их исход в базовом окружении судит полный `make e2e` «Рубежа» 9 (передача в плане).

### Рубеж

- `make check-fast PKGS="shellio-e2e"` — `target/runs/20261203-status-line-v2/task-8/check-fast.log`: код 0, `fmt` и `clippy` всего workspace прошли, 14 наборов `shellio-e2e`, 171 тест пройден, 0 упавших.

## Task 9: Рубеж поверхности «Строка статуса»

Итерация 2026-12-03, 19:48–20:35. Сырые данные — `target/runs/20261203-status-line-v2/task-9/`: `check.log`, `check.summary`, `e2e-1.log`, `e2e-1.code`, копии сценариев `*-nowm.sh` и их журналы `*-1.log`, `copies.times`, разбор сверки `keys.py` и его выходы `base.*`, `cur.*`, `new.np`, `gone.np`, `*.lpx`. Код — `903fd573` (задача 8). AeroSpace запущен (pid 46478), исполнитель его не выключает. Экран — только внешний «Redmi 27 NU» (вид 2560×1440, масштаб 2, 60 Гц), встроенного нет. Поверх экрана — окно 68608 процесса `/opt/homebrew/bin/dndmode --watch` (pid 87411): 2560×1440, слой 2147483628, alpha 1.

### Проверки

- `make check` (19:50:53–19:51:34, сборка из кэша) — код 0: `--verify`, `fmt`, `clippy` всего workspace, тесты workspace без проб — 2478 пройдено, 0 упавших.
- `scripts/e2e/with-latin-input.sh make e2e` (`e2e-1.log`, 19:52:43–19:53:22) — код 2 цели, итог сценариев 1: бандл собран, `single-instance.sh` — код 0 (`target/e2e/single-instance/20261203-195247-79014/`), `appkit.sh` — ошибка исполнения до первого пункта «предусловие: запущен оконный менеджер AeroSpace (pid 46478)» (`target/e2e/appkit/20261203-195321-82607/`), остальные сценарии не запускались.
- Копии `*-nowm.sh` — из текущих `scripts/e2e/*.sh`, отличия только абсолютный `here` и `WINDOW_MANAGERS=(NoSuchWindowManager)`, как в задаче 37 плана `navigator-panel`. Запуск по одному под `with-latin-input.sh` на бандле прогона `make e2e`, одной фоновой командой инструмента в порядке conformance, keyboard, navigator, appkit, plugins, layout. `appkit` получил `--single-instance` с `result.json` прогона `make e2e`.

### Сверка

`conformance-nowm.sh` (`conformance-1.log`, `target/e2e/conformance/20261203-195330-83868/`, 19:53–20:04) — код 1: `pass` 11 — `cell-override`, `fonts-bundled`, `ck-coverage`, `conform-chrome-titlebar`, `chrome-statusline`, `layout-default`, `layout-zoom`, `tabs-wide`, `status-split-no-room`, `status-wrong-axis`, `status-keymap-error`; `voiceover-speech` — `not_run`; `fail` 53.

- Ключи «состояние|ячейка|поле|ключ» из `report.json` ячеек (`keys.py`): база `20261203-034907-24285` — 4278, прогон — 1678. Ключей `status.*` в прогоне нет ни в одной ячейке ни одного состояния, `unjudged` пуст. `ck-coverage` — `pass` (coverage — код 0 на `layout-all-zones`).
- Поля `ui.inspect` (всё, кроме `fill`, `icon_mask`, `color`, `underline`) вне `status.*`: база — 1288 ключей, прогон — 1260. Новых нет (`new.np` пуст), значения ожидания и наблюдения у оставшихся совпали с базой (`cur.npv` против `base.npv`). Ушли 28 — `palette-groups` (16) и `palette-providers` (12): они до оракула не дошли (ниже).
- Состояния, у которых в базе расходилось только `status.*`, по полям `ui.inspect` чисты. 7 из них `pass` во всех ячейках, у 34 остаются только пиксельные поля. Это тёмные ячейки (`::after` частей, маски значков, тон #111415 против #101011), а в светлых — `hints-full` (маска `chrome.zones.right.icon`) и `workspace-edit` (заливки частей и маски строк навигатора под вуалью sheet). Ровно этот класс внешнего экрана записан задачей 37 плана `navigator-panel` (бэклог `conformance-screen-color-profile-not-checked`). На встроенном экране в базе эти состояния расходились только `status.*`.
- 14 состояний остатка, дошедших до оракула, — только ключи классов таблицы «Остаток сверки» по полям `ui.inspect`, как в базе. Светлые пиксельные ключи сверх базы — та же вуаль sheet внешнего экрана (`add-scan-results`, `root-taken`, `workbench-new`, `project-forget`, `ws-move-block`) и значок закрытия нижней вкладки под переключателем у `workbench-switcher` — класс «Линия вкладки и значок закрытия под плашкой».
- `conform-ws-cli-move` — `fail` на постусловии «Home: вкладки части 1 зоны center — projects, постусловие — terminal», до оракула не дошёл, как в базе.
- `conform-palette-groups`, `palette-tab-narrowed`, `palette-no-results`, `palette-providers` — ошибка исполнения пункта: «пара окон (closed), код 1: чужое окно 68608 (PID 87411) над областью снимка». Снимок композиции палитры судит экран, окно `dndmode` его накрывает. В 20:21 окно на месте, повтор копией только этих состояний (`conformance-palette.sh`) не запускался: он дал бы ту же ошибку. Процесс владельца исполнитель не останавливает.

### Остальные сценарии

База — задача 37 плана `navigator-panel` (та же среда: внешний экран, AeroSpace, копии) и формальный прогон задачи 57 (встроенный экран).

- `keyboard-nowm.sh` (`target/e2e/keyboard/20261203-200358-39480/`, 20:04–20:08) — код 3: 49 `pass`, в их числе `status-mode-badge`, `status-no-hints`, `status-prefix`, `status-slot-order`, `field-input`, `filter`. `fail` — `palette-open`, `palette-shadow-click`, `exit-chord-cancel`; `not_run` — `palette-latency` и `palette-latency-345` (экран 60 Гц), `exit-chord-hid`, `folder-drop-hid`.
- `navigator-nowm.sh` (`target/e2e/navigator/20261203-200807-57299/`, 20:08–20:12) — код 3: 33 `pass`, `fail` — `workspace-popover` («щелчок по кнопке: за 5000 мс ui.overlay не показал») и `home` (`empty-add`, `empty-scan` — то же), `nav-collapse` — необязательный `not_run`.
- `appkit-nowm.sh` (`target/e2e/appkit/20261203-201222-70733/`, 20:12–20:16) — код 3: 20 `pass`. `fail` тёмного тона внешнего экрана (`snapshot-dark`, `contrast-cells`, `appearance-live`), `tabstrip-regimes` и `key-latency-60` — как в задаче 37. Сверх неё `list-click-label`: «после щелчка по подписи … выбор s0.r00000».
- `plugins-nowm.sh` (`target/e2e/plugins/20261203-201558-83672/`, 20:16–20:20) — код 3: 25 `pass`, `demo-snapshot` — `fail` тёмной ячейкой (внешний экран), `voiceover-speech` — `not_run`; как в задаче 37.
- `layout-nowm.sh` (`target/e2e/layout/20261203-201952-89085/`, 20:20–20:21) — код 1: 4 `pass`, `layout-snapshot` — `fail` тёмной ячейкой, `move-drag`, `move-drag-body`, `resize-drag` — `fail` (перетаскивание `CGEvent` не дошло). Затем ошибка исполнения «условие пункта: shellioctl panel move ?» — следствие несделанного перетаскивания.
- Общее у всех отказов сверх задачи 37: щелчок или перетаскивание `CGEvent` по координатам экрана, в том числе в местах, которых план не касался (галерея `appkit.sh`, полоса вкладок `layout.sh`, кнопка воркспейса). Пункты с AXPress прошли, в их числе четыре пункта строки статуса и нажатия кнопок уведомления. Задача 8 получила те же три отказа `keyboard.sh` и со сценарием HEAD до неё. Предположение — окно `dndmode` поверх экрана: в задаче 37 (2026-12-02, 12:33) палитра и щелчки проходили, тогда снимки композиции палитры ошибки «чужое окно» не давали. Проба попадания `NSWindow.windowNumber(at:)` из `swift` вне приложения вернула 0, перехват не доказан. Строки статуса v2 эти пункты не читают, расхождения v2 в них нет, правка продукта не делалась. Пункт бэклога `e2e-mouse-events-have-no-foreign-overlay-precondition`.

### Исход

- Расхождений `status.*` нет ни в одной ячейке, дошедшей до оракула; `ck-coverage` — `pass`; поля `ui.inspect` 41 состояния, у которых в базе было только `status.*`, чисты; у 14 состояний остатка — только классы таблицы; `ws-cli-move` — на постусловии. Отказа из-за строки статуса v2 нет ни в одном сценарии: устранять в продукте нечего.
- Не судились в этой среде: пиксельные поля сверки — нет встроенного экрана. Четыре состояния палитры, в их числе `palette-groups` и `palette-providers` остатка, — окно `dndmode` над областью снимка. Щелчки и перетаскивания `CGEvent` в `keyboard.sh`, `navigator.sh`, `appkit.sh`, `layout.sh` и остаток `layout.sh` после `only-bottom` — то же окно. `palette-latency` — экран 60 Гц. Получатель — следующий полный `make e2e`, «Рубеж» 14 (передача в плане).

## Task 10: Остаток: прототип (этап 3): «Папка» и «Открыт» таблицы каталога

Сырые данные — `target/runs/20261203-status-line-v2/task-10/`: `passports.log`, `passport-diff.py` и `passport-diff.txt`, `opened-units.js` и `opened-units.txt`, `bundle.log`, `smoke-conformance.sh`, `smoke.log`, `smoke-texts.py` и `smoke-texts.txt`, `check-fast.log`.

### Прототип

- `prototype/js/plugins/projects.js`: ячейка «Папка» — `span` с классами `mono cat-path`. `prototype/css/app.css`: `.tbl td .cat-path { display: inline-block; max-width: 100%; overflow: hidden; text-overflow: ellipsis; vertical-align: middle; }`. Обрезка стоит на элементе с ключом: кадр — ширина набора, но не шире места ячейки (как `Label` продукта: 374,5 у пути, который помещается, 377 у обрезанного), `truncated` считается на нём же. Вариант `display: block` отвергнут: кадр короткого пути был бы шириной ячейки, а продукт отдаёт ширину набора.
- `whenOpened` строит подпись по единицам `face::opened` (`plugins/projects/src/face.rs:254`): «не открывался», «только что» до минуты, «N мин назад», «N ч назад», «N дн назад», будущее время — «только что». Давность — `Date.now() - lastOpenedAt`; в мире сцены `Date.now()` — управляемые часы, а `lastOpenedAt` уже строится из `opened_ago_s` (`prototype/js/conformance.js:130`), поэтому `conformance.js` из списка файлов задачи не правился.
- ⚠️ Метки `lastOpenedAt` демо-мира (`prototype/js/core/world.js`: 3000…9000) — порядковые числа, а не время; правило продукта дало бы им «20454 дн назад». Метка меньше суток от эпохи остаётся «недавно», как было. Основание: `world.js` вне правок плана, демо-мир в паспорта не входит, в мире сцены и после открытия проекта в демо (`S.noteOpen` — `Date.now()`) действует правило продукта. Отвергнуто: правка `world.js` (вне таблицы «Правки прототипа этого плана»).
- Сверка единиц с тестом `face.rs:948`–`:954`: `opened-units.js` повторяет функцию и проверяет те же шесть случаев от эпохи сцены плюс порядковую метку — все `ok` (`opened-units.txt`).

### Паспорта

- `make passports` — код 0: 244 ячейки, два съёма каждой совпали, набор и `inventory.json` опубликованы (в инвентаре изменилась одна строка — хеш `prototype`).
- `passport-diff.txt` (сравнение с HEAD без штампа): изменились только элементы `….table.row.N.folder.label` и `….table.row.N.opened.label` состояний `projects-center`, `projects-bulk`, `project-forget`, `ws-move-block` (оба) и `navigator-list-empty` (только `folder`). Посторонних элементов, добавленных, удалённых и других полей паспорта нет; маски `.icons` и другие файлы `conformance/` не изменились.
- Поля: у `folder.label` — `truncated` и ширина места ячейки у обрезанных путей (176 элементов): 377 в таблицах каталога, 262 у `navigator-list-empty` — как продукт в пункте бэклога (262, `truncated: true`), высота 15,5 → 18 и `y` на −0,58 у всех (260): у `inline-block` высота — строка 18, у строчного `span` была область шрифта. Оракул судит однострочный текст по середине строки (`crates/shellio-e2e/src/conform.rs:608`): середина сдвинулась на 0,67 от середины продукта (16 высотой с отступом 6 от ячейки), допуск 1 — повторный съём ради высоты не нужен. У `opened.label` — текст и ширина (72). Поле `font` (число глифов по начертаниям) меняется вслед за текстом: многоточие обрезки рисуется теперь JetBrains Mono на самом элементе, а не SF ячейки; новый текст «Открыт» короче.
- В `projects-center` теперь: строки 2, 3, 5, 20 — «3 ч назад», «2 ч назад», «5 ч назад», «6 ч назад», остальные — «не открывался»; обрезаны 13 путей из 20.

### Дымовой прогон

- `make bundle` — код 0 (продукт в задаче не менялся). `smoke-conformance.sh` — копия `scripts/e2e/conformance.sh` с абсолютным `here`, `WINDOW_MANAGERS=(NoSuchWindowManager)` (AeroSpace запущен) и `STATES=(projects-center)`; запуск под `scripts/e2e/with-latin-input.sh`, каталог `target/e2e/conformance/20261203-204325-4830/`.
- Рецепт исполнен до снимка во всех четырёх ячейках («шагов рецепта 4, постусловия выполнены»). `dark-normal`, `dark-high` — код оракула 0. `light-normal`, `light-high` — код 3, по два расхождения `icon_mask` у `row.20.action.1.icon` и `row.20.action.2.icon` — класс «Маска значка у края прокрутки» задачи 18.
- `smoke-texts.txt`: во всех четырёх ячейках 40 ключей `folder.label` и `opened.label` паспорта и чтения продукта совпали текстом и признаком обрезки, лишних нет, в отчётах оракула ячеек эти ключи не упоминаются. Классы «Путь «Папка» мерится за обрезкой ячейки» и «Открыт» всегда «только что» у `projects-center` закрыты; остальные состояния классов судит «Рубеж» 14.

### Рубеж

- `make check-fast PKGS="shellio-conformance shellio-e2e"` — `check-fast.log`, код 0: `fmt` и `clippy` всего workspace прошли, тесты двух пакетов — 266 пройдено, 0 упавших.
- Пункты бэклога `prototype-folder-span-measured-past-cell-clip.md` и `prototype-when-opened-ignores-scene-offsets.md` удалены.

## Task 11: Остаток: прототип (этап 3): главная воркспейса

Сырые данные — `target/runs/20261203-status-line-v2/task-11/`: `landing-route.js` и `landing-route.txt`, `passports.log`, `passport-diff.py` и `passport-diff.txt`, `bundle.log`, `smoke-conformance.sh`, `smoke.log`, `check-fast.log`.

### Прототип

- `prototype/js/core/shell.js`: `zoneBtn` получает признак недоступности; без открытой рабочей области (`!S.wb()`) все три кнопки зон — `disabled`, без класса `on` и с `aria-pressed="false"`. Вид — вид ненажатой `.ib`: значок `--text-3`, заливки нет. Так рисует продукт (`chrome_bar.rs`, `zone_pressed` и `style_zone_buttons`: недоступная кнопка не нажата, оттенок `text_3`, без заливки; база `ws-empty` мерила значок продукта (102, 97, 90) — `--text-3` светлой темы без приглушения).
- ⚠️ Приглушение `opacity: .45` (`.btn:disabled`) кнопкам зон не дано. Основание: продукт рисует недоступную кнопку зоны полным `--text-3`; съёмщик учитывает только собственную непрозрачность элемента (`conformance.js:428`), поэтому `opacity` на кнопке оставила бы цвет значка в паспорте полным, а страница рисовала бы 45 % — расхождение, которого мера не видит; `app.css` нет в файлах задачи. Команда `zone.toggle` и клавиши не менялись: таблица правок называет только кнопки.
- `prototype/js/core/projects.js`: `S.landing` — последний действительный маршрут воркспейса, иначе его главная; выбор недавно открытого проекта ушёл. Это меняет и `S.goWs`, и уход с забытого проекта (`eraseProject`) в демо-мире: воркспейс без последнего маршрута открывается главной, как `focus` ядра (`handler.rs:580`).
- Перенос проектов: `delete St.lastKey[from]` был безусловным, теперь последний маршрут сбрасывается, если его область ушла с набором, или если ушёл текущий проект (`moving`). Второе условие нужно потому, что `St.lastKey[ws]` прототипа пишется только при уходе из воркспейса (`S.goWs`, `state.js:191`), а `last_workbench` ядра — при каждом открытии области: у активного воркспейса последний маршрут ядра — текущая область. Без него сценарий A→B→A, затем другая область, затем перенос текущего проекта из сокета вёл бы на устаревшую область, а ядро — на главную.

### Сверка с `workspace_route`

- `landing-route.js` берёт из `projects.js` настоящие фрагменты (`validKey` и `S.landing`, строки сброса при переносе) и повторяет тесты ядра `crates/shellio-core/src/project_move.rs`: `current_project_from_socket_leaves_the_window_in_source` (в том числе с устаревшим `lastKey` после A→B→A), `socket_move_keeps_window_on_other_project_and_fixes_last_workbench_of_inactive_source`, `current_project_from_interface_takes_the_window_along`; плюс перенос соседнего проекта (живая область неактивного воркспейса остаётся) и воркспейс без последнего маршрута — главная. Все 10 проверок — `ok` (`landing-route.txt`).
- Тот же разрыв `lastKey` и `last_workbench` есть у «Забыть» текущий проект (`eraseProject`): правка вне таблицы задачи, записана в бэклог `prototype-erase-current-project-lands-on-stale-last-route.md`. Состояний сверки, которые доходят до этого пути с непустым `lastKey`, нет.

### Рецепт

- `conformance/recipes/ws-cli-move.json`: постусловие — главная воркспейса: центр — вкладка `projects` (вид как у `ws-empty`), остальное без изменений, строка статуса — `status.mode` и `status.toast.action` (уведомление переноса из сокета с действием «Перейти»).

### Паспорта

- `make passports` — код 0, все ячейки, два съёма каждой совпали, набор и `inventory.json` опубликованы.
- `passport-diff.txt`: у `ws-empty` и `navigator-list-empty` во всех четырёх ячейках изменились только `chrome.zones.left` и `chrome.zones.bottom` (`fill` — заливки нажатия нет, `color` — `--text-3`) и их значки (`color`); `chrome.zones.right` не изменился — он и раньше не был нажат. `ws-cli-move` переснят целиком (4 файла). Посторонних элементов, полей, добавленных и удалённых нет. Других состояний на главной в реестре нет: все рецепты `Cmd-3` ведут в пустую «Песочницу», где маршрут и раньше был главной.

### Дымовой прогон

- `make bundle` — код 0 (продукт в задаче не менялся). `smoke-conformance.sh` — копия `scripts/e2e/conformance.sh` с абсолютным `here`, `WINDOW_MANAGERS=(NoSuchWindowManager)` (AeroSpace запущен) и `STATES=(ws-empty ws-cli-move)`, под `scripts/e2e/with-latin-input.sh`; каталог `target/e2e/conformance/20261203-210914-20007/`. `dndmode --watch` запущен, на эти состояния не повлиял.
- `ws-empty`: окно на Home, постусловия выполнены, код оракула 0 во всех четырёх ячейках — класс «Кнопки зон на главной» у `ws-empty` закрыт.
- `ws-cli-move`: впервые доходит до оракула — окно на Home, постусловия выполнены. `dark-normal`, `dark-high` — код 0; `light-normal`, `light-high` — код 3, по два расхождения `icon_mask` у `zone.center.part.1.body.table.row.20.action.1.icon` и `.action.2.icon` — класс «Маска значка у края прокрутки» задачи 18. Расхождений `status.*` нет. `navigator-list-empty` и остальные состояния судит «Рубеж» 14.

### Рубеж

- `make check-fast PKGS="shellio-conformance shellio-e2e"` — `check-fast.log`, код 0: `fmt` и `clippy` всего workspace прошли, тесты двух пакетов — 266 пройдено, 0 упавших; записи окна не переснимались.
- Пункты бэклога `home-zone-buttons-prototype-vs-ux.md` и `ws-cli-move-lands-on-home-prototype-on-last-area.md` удалены, добавлен `prototype-erase-current-project-lands-on-stale-last-route.md`.

## Task 12: Остаток: прототип (этап 3): формы каталога

Сырые данные — `target/runs/20261203-status-line-v2/task-12/`: `passports.log`, `passport-diff.py` и `passport-diff.txt`, `passport-values.txt`, `bundle.log`, `smoke-conformance.sh`, `smoke.log`, `smoke-compare.py` и `smoke-compare.txt`, `check-fast.log`.

### Прототип

- `prototype/js/core/projects.js`, `S.projAdd`, вкладка «Найти в папке»: `scanDone` классифицирует находки один раз, новые сразу регистрирует вне списка (`createProject(…, false)`) и хранит пары путь — проект, занятые корни — путями. Строки рисуются из сохранённого итога, а не повторной классификацией: после регистрации `classify` дал бы «здесь», а `nameFor` — имя с `-2`.
- Состав и порядок — по `catalog_form::view`, `Stage::Results`: сначала находки («Добавлен как «<имя проекта>»», галочка «Показать слева», пока проект вне списка), затем занятые корни строкой с исходом (`statusRow`), флажка отбора `.pick` и отступа под него нет. Убранный проект своего воркспейса — занятый корень с подписью «Был убран из каталога…»: `project.scan` возвращает убранные только в режиме `project.add` (`crates/shellio-core/src/project_add.rs:170`).
- Главное действие: до итогов на вкладке поиска — «Добавить», недоступно (как `add_view`); на итогах — «Готово» или «Показать N проектов», доступно всегда; исполнение показывает отмеченные (`S.projShow`) и закрывает форму. Уведомления при поиске нет, как у продукта: постусловие рецепта `add-scan-results` — строка статуса только `status.mode`. Подпись вкладки «Папки» прежняя по правилу `add_title`.
- Решение исполнителя: в демо-мире строки итогов рисуются только после завершения поиска (им нужны id зарегистрированных проектов), во время поиска — только примечание «Просмотрено папок…». Мир сцены отдаёт находки сразу, паспорта от этого не зависят.
- «Выбрать папки…»: малая кнопка `K.btn` с ключом `sheet.body.content.folders.choose` (подпись — `.choose.label`) под полем вкладки «Папки», обёртка `display:flex; margin-top: 8px` (без строчной коробки под кнопкой), список строк — прежний `.add-list` с отступом 10. Действие условное: в поле дописывается строка `~/src/new-service`. `app.css` не правился.
- Расхождения продукта с ADR-0025 по итогам поиска нет: регистрация самим поиском, без открытия, с галочкой «Показать слева» у каждой новой находки.

### Паспорта

- `make passports` — код 0, 244 ячейки, два съёма каждой совпали, набор и `inventory.json` опубликованы.
- `passport-diff.txt`: изменились только `add-scan-results` и `root-taken` (по 4 файла), у остальных — штамп. Прочих полей паспорта и новых файлов нет.
- `add-scan-results`: удалены `folders.row.N.pick`; у строк — кадр (x 335 → 313, ширина 412 → 434, как `ROW_MARGIN` 4 и строка до галочки у продукта), признак обрезки и кадр пути, текст подписи «Добавлен как «repo-00N»»; `sheet.action.2.label` — «Готово» и кадр, кадры подвала; `zone.left.part.1.body.section.1.detail` — «4 из 48» (было «4 из 45»).
- `root-taken`: добавлены `folders.choose` (309, 178, 116×22) и `.choose.label`; строка, sheet, тело и подвал ниже на 30 (кнопка 22 и отступ 8). Отступы как у `sheet_folders_layout`: кнопка на 8 ниже нижней границы строки textarea (поле 68 + 4 строчной коробки `textarea`), строка на 10 ниже кнопки.

### Дымовой прогон

- `make bundle` — код 0 (продукт не менялся). `smoke-conformance.sh` — копия `scripts/e2e/conformance.sh` с абсолютным `here`, `WINDOW_MANAGERS=(NoSuchWindowManager)` и `STATES=(add-scan-results root-taken)`, под `scripts/e2e/with-latin-input.sh`; каталог `target/e2e/conformance/20261203-213154-37142/`.
- Оба рецепта исполнены до снимка во всех четырёх ячейках, постусловия выполнены.
- `smoke-compare.txt` (против базы `20261203-034907-24285`): у `add-scan-results` ушли все ключи класса — `.pick`, кадры и подписи строк, `sheet.action.2.label`, счётчик навигатора; ключи формы на обеих сторонах совпали, тексты совпали (кроме поля: чтение продукта отдаёт подпись поля, оракул текст поля не судит). Остаток: `dark-*` — 3 (`chrome.workspace.chevron` цвет, линия и значок закрытия вкладки центра — классы задачи 16), `light-*` — 15–16: маски значков строк навигатора и заливки `::after` зон под затемнением sheet, в базе их нет.
- `root-taken`: ушёл состав `folders.choose`; осталось `folders.choose` и `.choose.label` кадр — продукт ставит кнопку на 3 выше (175 против 178: у продукта нет 4 точек строчной коробки под `textarea`), подпись высотой 15 против 18; sheet ниже на 3 и сдвиги под ним — тот же источник. Устраняется в продукте в «Рубеже» 14.

### Рубеж

- `make check-fast PKGS="shellio-conformance shellio-e2e"` — `check-fast.log`, код 0: `fmt` и `clippy` всего workspace прошли, тесты двух пакетов — 266 пройдено, 0 упавших.
- Пункты бэклога `prototype-scan-results-pick-before-registration.md` и `catalog-add-form-choose-folders-has-no-prototype.md` удалены.

## Task 13: Остаток: прототип (этап 3): источники мира сцены

Сырые данные — `target/runs/20261203-status-line-v2/task-13/`: `sources-dom.mjs` и `sources-dom.txt`, `p17-sources.json`, `head/` (прототип HEAD для сравнения демо-мира), `passports-1.log` и `passport-diff-1.txt` (первый съём), `passports.log`, `passport-diff.py` и `passport-diff.txt`, `passport-values.txt`, `bundle.log`, `smoke-conformance.sh`, `smoke.log`, `smoke-compare.py` и `smoke-compare.txt`, `check-fast.log`.

### Сцена

- `crates/shellio-conformance/src/scene.rs`: поле `Scene::sources` (`serde(default)`, без поля — пусто и не пишется в каноническую запись) и закрытый словарь `SOURCES` (`branches`, `accounts`, `cause_cancel`); `Scene::check` отвергает неизвестное слово и повтор, как `capabilities_absent`. `CAPABILITIES` не менялся.
- Тест `scene_reads_sources_of_its_world` (`tests/library.rs`): `p17` без поля читается с пустым `sources` и не пишет поле; все три слова и одно слово приняты, запись переживает круг сериализации; `git`, повтор `branches` и `Branches` отвергнуты с причиной `sources`.

### Прототип

- `prototype/js/conformance.js`: загрузчик кладёт `scene.sources || []` в `St.sceneInputs.sources`.
- `prototype/js/core/projects.js`: `S.sourced(word)` — истина в демо-мире (`St.sceneInputs` нет) и в мире сцены со словом. Подпись ветки строки области переключателя — только при `branches`; `accounts()` sheet переноса без `accounts` отдаёт пустые `lacking` и `choices`, поэтому нет ни `.add-note`, ни выбора аккаунта (`data-do="acc"`); «Отменить» у строки препятствия (`data-do="drop"`) — только при `cause_cancel`, условие стоит на месте отрисовки, данные `S.moveBlockers` не менялись. Без кнопок у строки нет и обработчиков `acc` и `drop`: вызвать их нечем. Текст `sheet.note` и общая «Отменить» sheet не зависят от слов.
- `sources-dom.mjs` в `chrome-headless-shell` по DOM: демо-мир рабочего дерева совпадает с HEAD (переключатель и sheet переноса `payments-gateway`: подписи веток, `.add-note`, два `drop`, sheet 364); сцена `p17` без поля после рецептов `workbench-switcher` и `ws-move-block` — подписей ветки, `.add-note`, `acc` и `drop` нет, `sheet.note` и «Отменить» на месте, sheet 374; копия `p17` со всеми словами — все три элемента есть, sheet 414. Итог 11 проверок — `ok`.
- Решение исполнителя: строка препятствия без кнопок не рисует хвост `.row-r` (`trail: … || null`). Первый съём (`passports-1.log`, `passport-diff-1.txt`) и дымовой прогон по нему (`smoke-1.log`, `smoke-compare-1.txt`) показали `row.2.label` и `.sub` шириной 450 против 458 у продукта: пустой хвост отнимал зазор строки 8. Хвост — следствие правки этой задачи, а не вид продукта, поэтому он убран той же правкой `:400`, и паспорта сняты заново.

### Паспорта

- `make passports` — код 0, 244 ячейки, два съёма каждой совпали, набор и `inventory.json` опубликованы.
- `passport-diff.txt`: изменились только `workbench-switcher` и `ws-move-block` (по 4 файла), у остальных — штамп. Прочих полей паспорта и новых файлов нет.
- `workbench-switcher`: удалены `chrome.switcher.workbenches.row.{1,2,3}.sub`; строки областей в одну строку — высота 36 → 26, `y` 171,5 / 197,5 / 223,5, список 108 → 78; кадры значков и подписей строк ниже. Плашка переключателя (396) не изменилась.
- `ws-move-block`: удалены `sheet.body.content.row.1.button.2`, `row.2.button.1` и их подписи; `sheet` 414 → 374, `sheet.body` 296 → 256, `sheet.body.content` 276 → 236, `sheet.footer`, `sheet.note`, `sheet.action.*` выше на 40 — сходится с базой (продукт: тело 256, sheet 375). Кроме кадров у `row.1.sub` изменились `font` и `truncated` (true → false, ширина 228,6 → 310,7): у строки осталась одна кнопка, и пояснение помещается целиком, как у продукта (`row.1.sub` 311, не обрезан); `row.2.label` и `.sub` — ширина 373,9 → 458, как у продукта.

### Дымовой прогон

- `make bundle` — код 0 (продукт не менялся). `smoke-conformance.sh` — копия `smoke-conformance.sh` задачи 12 со `STATES=(workbench-switcher ws-move-block)`, под `scripts/e2e/with-latin-input.sh`; каталог по второму съёму — `target/e2e/conformance/20261203-221547-68066/` (по первому — `20261203-215739-55166`).
- Оба рецепта исполнены до снимка во всех четырёх ячейках, постусловия выполнены, код оракула 3.
- `smoke-compare.txt` (против базы `20261203-034907-24285`): у `workbench-switcher` ушли `workbenches.row.N.sub` (состав); кадры строк областей совпали размером (269×26, подпись 229 в ширину), а остаток класса — `x` на 3 и `y` до 1,5 всей плашки и её потомков, это класс задачи 17 («Плашка сдвинута вместе с кнопкой воркспейса»). Остальное — `status.*` базы ушло. Новые против базы: `light-high` — `zone.bottom.part.1.tabs.tab.1.close.icon` маска (ключ класса задачи 16); `dark-high` — `zone.bottom.part.1.tabs.tab.1.icon` маска и `zone.right.part.1::after` заливка — таких ключей в таблице «Остаток сверки» нет, судит Рубеж 14.
- `ws-move-block`: 3–4 расхождения против 82 в базе — `opt.{1,2}.radio` радиус (класс задачи 15). Новые против базы, судит Рубеж 14: светлые ячейки — `zone.center.part.1::after` заливка, тёмные — `chrome.workspace.chevron` цвет и `zone.center.part.1.tabs.tab.1::after` линия; состояния `ws-move-block` нет в строках класса задачи 16, а затемнение sheet задача 16 судит прежним правилом. Ключи класса примечания и «Отменить» препятствия — sheet, тело, подвал, `sheet.note`, `sheet.action.*`, кнопки строк — ушли.

### Рубеж

- `make check-fast PKGS="shellio-conformance shellio-e2e"` — `check-fast.log`, код 0: `fmt` и `clippy` всего workspace прошли, тесты двух пакетов — 267 пройдено, 0 упавших.
- Пункты бэклога `prototype-switcher-workbench-branch-without-source.md` и `prototype-move-sheet-account-note-without-source.md` удалены.

## Task 14: Рубеж поверхности «Остаток: прототип»

Итерация 2026-12-03, 22:19–23:12. Сырые данные — `target/runs/20261203-status-line-v2/task-14/`: `e2e-1.log`, `check.log`, `check.times`, копии сценариев `*-nowm.sh` и их журналы `*-1.log`, `copies.sh`, `copies.times`, разбор сверки `keys.py` (из задачи 9) с выходами `cur.keys`, `cur.vals`, `cur.status` и раскладка по классам `classify.py` с выходом `classify.txt`. Среда та же, что в задаче 9: AeroSpace запущен (pid 46478), экран — только внешний «Redmi 27 NU» (масштаб 2, 60 Гц), поверх экрана — окно 68608 процесса `dndmode --watch` (pid 87411). Исполнитель ни то ни другое не останавливает.

### Продукт

- `root-taken` (передача задачи 12): продукт ставил «Выбрать папки…» на 3 выше прототипа, строки, подвал и sheet — вслед за ней. Причина — строчная коробка многострочного поля: в прототипе `textarea` — строчный элемент, и под полем 68 остаётся нижняя часть строки тела, 4 (кнопка на 8 ниже коробки 72). Относительно `sheet.body.content` паспорт ставит кнопку на 136, продукт ставил на 132; оставшаяся 1 — начало содержимого (43 против 42), то же смещение, что у `ws-move-block` (sheet 374 против 375) без расхождения.
- `crates/shellio-appkit/src/sheet_folders.rs`: `SheetFoldersSpec::field_area` (поле многострочное) и `AREA_DESCENT` 4 после поля без кнопки справа; однострочное поле «Найти в папке» раскладывается как раньше. Высота подписи кнопки 15 против 18 — общая для всех кнопок продукта, оракул судит однострочный текст по середине строки, и расхождение подписи уходит вместе со сдвигом.
- Тесты `tabs_label_and_field_stack_by_the_css_of_the_prototype` (высота 128), `rows_carry_small_buttons_at_the_right_edge` (кнопка 136, строки 168 и 204), `find_button_sits_right_of_the_field` (однострочное поле — без коробки).
- В прогоне: поле 68, кнопка на 12 ниже его края, sheet 307 против 306 паспорта (в допуске); у `root-taken` расхождений `frame` нет ни в одной ячейке.
- Разбор ключей класса 17 по сдвигу (за вычетом `x`, текст в одну строку — по середине строки, допуск кадра 1, `FRAME_TOLERANCE`): у `workspace-popover` и `ws-other-wait-on` остаётся только `x` −3 (−3,4 у части подписей), `y` +0,5. У `workbench-switcher` сверх `x` — 43 ключа в ячейке со сдвигом `y` −1,5 (поле, колонки, строки списков, линия) и высота плашки 394 против 396; так было и в базе. Правило «Якорь плашки» переносит только `x`, поэтому это расхождение продукта вне класса 17, а не его часть, как записала задача 13.
- Причина: `.sw-now` задаёт только размер `--t-sm`, высота строки тела `--lh-body` 18 наследуется от `body`; продукт ставил строку «Сейчас» высотой строки `--t-sm` 16. `crates/shellio-appkit/src/switcher_body.rs`: `SwitcherBodySpec::row` — высота строки «Сейчас», `switcher_view.rs` даёт ей `line_height.body`; текст — строкой 16 по её середине. Тесты `now_field_and_two_columns_stack_with_the_paddings_of_the_prototype` (поле 26, колонки 64, высота 206) и `closed_place_is_one_label`.
- `make bundle` — код 0 (`bundle-2.log`), `make check-fast PKGS="shellio-appkit shellio"` — код 0, 942 теста (`check-fast.log`). Дымовой прогон — копия `conformance-nowm.sh` (`smoke-conformance.sh`, `smoke.log`, `target/e2e/conformance/20261203-225801-95583/`): `STATES` получил три состояния, но цикл реестра их дополнил, и прогон пошёл по всему реестру; остановлен после первых трёх состояний, их ячейки разобраны. `workbench-switcher` и `workspace-popover` во всех четырёх ячейках — кадры плашки только `x` −3, `y` +0,5 (класс 17); `root-taken` — без кадров; остальное — пиксельные поля внешнего экрана, `unjudged` пуст.

### Проверки

- `make check` (22:25:32–22:26:23) — код 0: `--verify`, `fmt`, `clippy` всего workspace, тесты workspace без проб — 2479 пройдено, 0 упавших. Шёл параллельно с копией `conformance.sh`.
- `scripts/e2e/with-latin-input.sh make e2e` (`e2e-1.log`, до 22:25:23) — код 2 цели, итог сценариев 1: бандл собран с правкой, `single-instance.sh` — код 0, `appkit.sh` — ошибка исполнения на предусловии AeroSpace, остальные сценарии не запускались — как в задаче 9.
- Копии `*-nowm.sh` — из текущих `scripts/e2e/*.sh`, отличия только абсолютный `here` и `WINDOW_MANAGERS=(NoSuchWindowManager)`; `copies.sh` запускает их по одному под `with-latin-input.sh` на бандле прогона `make e2e` в порядке conformance, keyboard, navigator, appkit, plugins, layout, `appkit` — с `--single-instance` того же `make e2e`.

### Сверка

`conformance-nowm.sh` (`conformance-1.log`, `target/e2e/conformance/20261203-222531-80597/`, 22:25–22:36) — код 1: `pass` 13 — `cell-override`, `fonts-bundled`, `ck-coverage`, `conform-chrome-titlebar`, `chrome-statusline`, `layout-default`, `layout-zoom`, `tabs-wide`, `status-split-no-room`, `status-wrong-axis`, `status-keymap-error`, `ws-empty`, `navigator-list-empty`; `voiceover-speech` — `not_run`; `fail` 51: 47 состояний с расхождениями и четыре состояния палитры с ошибкой исполнения.

- Ключей «состояние|ячейка|поле|ключ» — 882 (задача 9 — 1678, база `20261203-034907-24285` — 4278). `status.*` нет ни в одной ячейке, `unjudged` пуст, `ck-coverage` — `pass`.
- `classify.txt` раскладывает ключи по классам таблицы «Остаток сверки»: класс 15 (радиус `opt.N.radio`, `toggle.knob` у `workbench-new` и `ws-move-block`) — 24; класс 16 (линия и значок закрытия под плашкой) — 43, (тень плашки) — 9; класс 17 (кадры `chrome.switcher*`, `chrome.workspace.popover*` у `workbench-switcher`, `workspace-popover`, `ws-other-wait-on`) — 468; класс 18 (маски у края прокрутки `projects-bottom`, `projects-bulk`, `projects-center`, `ws-cli-move`) — 18. Поля `ui.inspect` остались только у `workbench-new` (16), `ws-move-block` (8), `workbench-switcher` (216), `workspace-popover` (124), `ws-other-wait-on` (128): классы 15 и 17 по ключам, но у `workbench-switcher` 172 из них несли и сдвиг `y` вне класса 17 — устранён в продукте (раздел «Продукт», дымовой прогон после правки).
- Пиксельных ключей вне классов — 320, все до одного есть в прогоне задачи 9 на том же внешнем экране (`task-9/cur.keys`) — класс внешнего экрана задачи 37 плана `navigator-panel`: тёмный тон `::after` частей и масок, вуаль sheet в светлых ячейках, `hints-full` `chrome.zones.right.icon`. Новых против задачи 9 — 4 ключа, все класса 18: `ws-cli-move` светлых ячеек, `row.20.action.{1,2}.icon`. Передачи задач 12 и 13 (маски строк навигатора и заливки зон под sheet у `add-scan-results` и `root-taken`, `ws-move-block` — `zone.center.part.1::after`, `chrome.workspace.chevron`, линия вкладки, `workbench-switcher` `dark-high` — маска значка нижней вкладки и `zone.right.part.1::after`) — тоже ключи задачи 9: на внешнем экране их давала и база задачи 9, до правок задач 10–13. Отличить их от расхождения вида без встроенного экрана нельзя — не судятся.
- Классы задач 10–13 закрыты по всем судимым полям во всех ячейках: ключей `folder.label`, `opened.label`, `chrome.zones.left` и `.bottom`, `folders.row.N.pick`, `folders.choose`, `switcher.workbenches.row.N.sub`, `sheet.note`, кнопок строк препятствий нет; `ws-empty` и `navigator-list-empty` — `pass` во всех четырёх ячейках. Против задачи 9: `add-scan-results` 137 → 37, `root-taken` 109 → 37, `ws-move-block` 270 → 14, `workbench-switcher` 242 → 230 (остаток — класс 17).
- `conform-ws-cli-move` доходит до оракула: постусловия выполнены, `dark-*` — `pass`, `light-*` — по два ключа класса 18; `status.*` нет.
- `conform-palette-groups`, `palette-tab-narrowed`, `palette-no-results`, `palette-providers` — ошибка исполнения «чужое окно 68608 (PID 87411) над областью снимка», как в задаче 9. Класс 18 палитры (`palette.group.3.title`, `palette.group.5.row.1.*`) здесь не наблюдается.

### Остальные сценарии

База — задача 9 (та же среда, копии).

- `keyboard-nowm.sh` (`target/e2e/keyboard/20261203-223615-42573/`, 22:36–22:40) — код 3: 49 `pass`, в их числе четыре пункта строки статуса; `fail` — `palette-open`, `palette-shadow-click`, `exit-chord-cancel` (щелчки `CGEvent`); `not_run` — `palette-latency` и `palette-latency-345` (экран 60 Гц), `exit-chord-hid`, `folder-drop-hid` — как в задаче 9.
- `navigator-nowm.sh` (`target/e2e/navigator/20261203-224023-60318/`, 22:40–22:44) — код 3: 33 `pass`, `fail` — `workspace-popover` и `home` (щелчок по кнопке, `ui.overlay` не показал), `nav-collapse` — необязательный `not_run` — как в задаче 9.
- `appkit-nowm.sh` (`target/e2e/appkit/20261203-224436-73567/`, 22:44–22:48) — код 3: 20 `pass`; `fail` — тёмный тон внешнего экрана (`snapshot-dark`, `contrast-cells`, `appearance-live`), `tabstrip-regimes`, `key-latency-60`, `list-click-label` (щелчок `CGEvent`) — как в задаче 9.
- `plugins-nowm.sh` (`target/e2e/plugins/20261203-224808-86428/`, 22:48–22:52) — код 3: 25 `pass`, `demo-snapshot` — `fail` тёмной ячейкой, `voiceover-speech` — `not_run` — как в задаче 9.
- `layout-nowm.sh` (`target/e2e/layout/20261203-225202-91786/`, 22:52–22:53) — код 1: 4 `pass`, `layout-snapshot` — `fail` тёмной ячейкой, `move-drag`, `move-drag-body`, `resize-drag` — `fail` (перетаскивание `CGEvent`), дальше ошибка исполнения и 14 `not_run` «прогон остановлен раньше» — как в задаче 9.
- Отказа из-за правок задач 10–14 нет ни в одном сценарии.

### Исход

- Судимое в этой среде дало названный задачей исход: классы задач 10–13 закрыты во всех ячейках по полям `ui.inspect` и по пиксельным полям, которые отличимы от внешнего экрана (`ws-empty`, `navigator-list-empty` — `pass`); `conform-ws-cli-move` доходит до оракула без `status.*`; поля `ui.inspect` всех состояний — только классы 15 и 17; расхождения продукта — `root-taken` и сдвиг `y` переключателя `workbench-switcher` — устранены в продукте. Пункт бэклога ни одного класса задач 10–13 не возвращается.
- Не судились в этой среде, второй раз после задачи 9: пиксельные поля сверки (нет встроенного экрана; на внешнем все 320 пиксельных ключей вне классов повторяют прогон задачи 9), четыре состояния палитры, в их числе класс 18 палитры (окно `dndmode` над областью снимка), щелчки и перетаскивания `CGEvent` и остаток `layout.sh` (то же окно), `palette-latency` (экран 60 Гц). Получатель — «Рубеж» 19 (передача в плане). Без прогона на встроенном экране без AeroSpace и без чужого окна поверх экрана задачи 19 и 21 кода 0 `conformance.sh` не получат.

## Task 15: Остаток: мера (этап 4): радиус в процентах

Сырые данные — `target/runs/20261203-status-line-v2/task-15/`: `passports.log`, `passport-diff.py` (копия задачи 13) и `passport-diff.txt`, `radius-values.txt`, `check-fast.log`.

### Съёмщик

- `conformance.facts()` отдаёт `cs.borderTopLeftRadius` строкой, как остальные поля стиля; разбирает их сборка элемента `cdp::element`. До задачи радиус читался `parse_px`, и `50%` давал `None` → 0.
- Решение исполнителя: перевод — `cdp::parse_radius(text, frame)` в `crates/shellio-conformance/src/cdp.rs`, а не в `prototype/js/conformance.js:481`, названном таблицей «Правки прототипа». Тесты съёмщика идут на записанных ответах CDP без браузера, браузерного теста `conformance.js` в репозитории нет: правка JS осталась бы без теста, которого требует пункт. Вход штампа — схема съёмщика: `SNAP_SCHEMA` 8 → 9, без этого паспорта не устаревают.
- Правило: проценты — от меньшей стороны кадра, не больше её половины (так CSS сводит одинаковые углы, не помещающиеся на стороне; продукт рисует скругление одним радиусом). Радиус в точках читается как раньше, без ограничения кадром; эллиптическая запись (`6px 3px`) и нечисло — нет значения → 0, как раньше. Все проценты в `prototype/css/app.css` — `50%` у квадратных элементов (`.tl`, `.dot`, `.st-b`, `.radio`, `.toggle i`, псевдоэлементы `.res.meas` и `.st`), неквадратных среди изменённых нет.
- Тест `percent_radius_is_read_in_points_by_the_frame` (`tests/cdp.rs`): `50%` у 16×16 → 8, `25%` → 4, `50%` у 30×16 → 8, `100%` у 16×16 → 8; `4px`, `40px`, `0px` — как раньше; `parse_radius`: `50%` у 14×14 → 7, `6px 3px` и `abc%` — нет значения.

### Паспорта

- `make passports` — код 0, 244 ячейки, два съёма каждой совпали, набор и `inventory.json` опубликованы.
- `passport-diff.txt`: вне штампа изменилось только поле `radius`, прочих полей и файлов нет.
- Изменённые радиусы (`radius-values.txt`), во всех четырёх ячейках:
  - `sheet.body.content.opt.1.radio`, `opt.2.radio`: 0 → 7 (кадр 14×14) — `workbench-new`, `ws-move-block`;
  - `sheet.body.content.opt.3.radio`, `opt.4.toggle.knob`: 0 → 7 (кадр 14×14) — `workbench-new`;
  - `chrome.window.close`, `.minimize`, `.zoom`: 0 → 6 (кадр 12×12) — 53 состояния с кнопками окна. Поля `frame`, `radius`, `fill` этих ключей — исключение реестра ADR-0023 («Кнопки окна системные»): продукт их стиля не отдаёт, «Рубеж» их радиус не судит.
- По этому списку «Рубеж» 19 сверяет радиус продукта у радио и ручки переключателя sheet: ожидание — 7.

### Рубеж

- `make check-fast PKGS="shellio-conformance shellio-e2e"` — `check-fast.log`, код 0: `fmt` и `clippy` всего workspace прошли, тесты двух пакетов — 268 пройдено, 0 упавших. Записи окна `crates/shellio-e2e/tests/fixtures/conform/` не переснимались: тест `conform` прошёл.
- Пункт бэклога `passport-percent-radius-read-as-zero.md` удалён.

## Task 16: Остаток: мера (этап 4): закрытое и затенённое наложением

Сырые данные — `target/runs/20261203-status-line-v2/task-16/`: `covered-mirror.tsv` (закрытые поля всех паспортов на зеркале паспорта, временным тестом, который в коммит не вошёл), `check-fast.log`.

### Правило

- Стадия снимка (`conform::snapshot_stage`) до суждения поля считает участок меры (`measure_area`) в координатах паспорта: столбец серии линии — один пиксель снимка шириной через середину узла вкладки, от `ABOVE` над её низом до `BELOW` под ним; маска и цвет значка — кадр узла; непрозрачная заливка — кадр узла или паспорта, как у суждения; вуаль и тон части — свободный промежуток строки вкладок (`veil_base`, вынесен из суждения без изменения порядка основ). Подпись кнопки по чернилам и кольцо участком не мерятся и правило не получают.
- Плашка наложения — ключ из `keys::OVERLAY_PLATES` (`sheet`, `chrome.workspace.popover`, `chrome.switcher`, `chrome.picker`, `palette`, `whichkey`, `zone.{zone}.part.{n}.menu`) по шаблону таблицы ключей, видимая с предками. `sheet.dim`, кнопка «…» строки вкладок (`…tabs.menu`) и псевдоэлементы плашек плашками не являются.
- «Выше по слоям» — позже в паспорте: съёмщик собирает элементы `querySelectorAll('[data-ck]')` в порядке документа, слой `#overlays` (`z-index: 50`) лежит после окна, порядок наложений в нём — порядок отрисовки. Поддерево плашки (сама плашка, потомки по цепочке `parent`, её псевдоэлементы) своей плашкой не закрывается.
- Сначала кадр плашки (исход `plate`, «закрыто наложением «…»»), затем — только у заливки участка и цвета значка — досягаемость внешних теней плашки: кадр, сдвинутый на смещение тени и расширенный на размытие и разлёт (исход `shadow`, «под тенью наложения «…»»). Пересечение — по площади, касание краем не считается.
- Закрытое поле идёт в `Staged::covered` и в поле `covered` отчёта `conform` (`plate`, `cover`, `reason`); вердикт и код оракула считаются без него. `conformance.sh` копирует отчёт ячейки в `report.json` целиком, правка сценария не нужна.

### Решения исполнителя

- Выбор «Открыть в новой части» (`picker`) в число плашек не входит: правило называет «выбор проекта» — это `chrome.picker`; в базе у `picker-new-part` расхождений класса нет.
- Тень не закрывает маску и линию: правило «Под тенью наложения» называет участок цвета или заливки. Если «Рубеж» покажет маску или линию, расходящуюся только тенью, — это остаток класса с возвратом пункта.

### Охват на зеркале паспорта (`covered-mirror.tsv`)

- Строки таблицы «Остаток сверки» задачи 16 закрыты во всех четырёх ячейках: `tab.1::after` и `tab.1.close.icon` — `add-scan-results`, `project-picker` (линия — центра, значок закрытия — нижней части), `workbench-switcher` (только значок закрытия: линия центра в стороне от плашки), `workspace-popover`, `ws-other-wait-on`; шеврон `chrome.workspace.chevron` под тенью — `workbench-switcher`, `workspace-popover`, `ws-other-wait-on`; `zone.bottom.part.1::after` под тенью — `workbench-switcher`.
- `root-taken` зеркалом не строится: у пустого многострочного поля `sheet.body.content.folders.field` шрифт без начертаний, вспомогательная `style` теста на нём падает (список состояний теста зеркала `root-taken` не содержит). По действующему паспорту `zone.center.part.1.tabs.tab.1.close.icon` (341,6, 58,5, 10×10) и столбец линии `tab.1` (x 300,5, y 72,5–86,5) лежат внутри `sheet` (290, 0, 600×306), элементы стоят раньше него (64 и 59 против 115) — закрыты тем же правилом.
- Сверх строк таблицы правило закрывает: маски `chrome.search.icon` (sheet опускается от верха окна и закрывает поле поиска заголовка) — `add-scan-results`, `project-forget`, `workbench-new`, `workspace-edit`, `ws-move-block`; маски `zone.center.part.1.tabs.{menu,split,zoom}.icon` — `add-scan-results`, `workbench-new`, `workspace-edit`; `tab.1.icon` — `workspace-popover`, `ws-other-wait-on`, `project-picker` (bottom); `zone.left.part.1.body.section.1.action.1.icon` — `workspace-popover`, `ws-other-wait-on`. Под тенью: `zone.center.part.1::after` — `add-scan-results`, `project-forget`, `project-picker`, `workbench-switcher`, `ws-move-block`; `zone.bottom.part.1::after` — `project-picker`; `zone.right.part.1::after` — `menu-panel` (тень меню центра).
- Из передачи задачи 13: `ws-move-block` `zone.center.part.1::after` (светлые ячейки) теперь под тенью sheet; `ws-move-block` шеврон и `tab.1::after` (тёмные) и `workbench-switcher` `dark-high` `zone.bottom.part.1.tabs.tab.1.icon` и `zone.right.part.1::after` правилом не закрыты — их судит «Рубеж» 19.
- Затемнение sheet: в `workspace-edit` вуали `zone.bottom.part.1::after` и `zone.right.part.1::after` вне досягаемости тени sheet (x 322–858, y до 308; свободный промежуток правой части правее) и судятся прежним правилом; тесты `part_veil_under_the_sheet_is_judged_with_the_scrim_share` и `conform_subcommand_judges_the_recorded_sheet_under_its_scrim` не менялись и проходят.

### Тесты

- `keys::tests::overlay_plates_are_templates_and_spare_their_parts_and_the_scrim` — таблица плашек из таблицы ключей, `sheet.dim`, `picker`, `…tabs.menu`, потомки и псевдоэлемент плашкой не считаются.
- `tests/conform.rs`: `fields_under_an_overlay_plate_and_its_shadow_are_covered_not_judged` (линия и маска закрыты поповером, цвет шеврона под его тенью, во всех ячейках; та же плашка скрыта — все три судятся), `plate_beside_the_series_column_and_the_plate_subtree_are_judged` (плашка до четверти вкладки — линия судится; маски строк поповера судятся), `inspect_fields_of_a_covered_element_are_judged_as_before` (сдвиг закрытого значка — расхождение `frame`), `veil_within_the_shadow_reach_is_covered_and_beyond_it_is_judged` (вуаль нижней части под тенью переключателя; при короткой тени и у правой части — судится), `sheet_scrim_is_not_an_overlay_plate`, `colour_area_under_the_plate_is_covered_by_the_plate_before_its_shadow` (шеврон под поднятой плашкой — исход `plate`, не `shadow`), `conform_subcommand_lists_covered_fields_and_keeps_its_code` (отчёт подкоманды перечисляет закрытые поля, их нет в `mismatches` и `unjudged`, код — 1 только при поле без суждения, 3 — только при расхождении).

### Рубеж

- `make check-fast PKGS="shellio-e2e shellio-conformance"` — `check-fast.log`, код 0: `fmt` и `clippy` всего workspace прошли, тесты двух пакетов — 276 пройдено, 0 упавших. Паспорта, реестр, допуски и записи окна не менялись.
- Пункты бэклога `conform-overlay-covers-the-tab-underline.md` и `conform-overlay-shadow-darkens-chrome-ink.md` удалены.

## Task 17: Остаток: мера (этап 4): положение плашки от кнопки

### Правило

- Таблица якорей — строки `[[anchor]]` в `conformance/registry.toml` (`plate`, `anchor`, `adr`): `chrome.workspace.popover` → `chrome.workspace` и `chrome.switcher` → `chrome.workspace`, обе по ADR-0037. Разбор `registry::Anchor`, поиск — `Registry::anchor_of`.
- `Registry::check`: плашка и якорь — ключи таблицы ключей (`keys::check_key`), плашка не равна своему якорю, `adr` не пуст, плашка в таблице один раз.
- `validity::check_registry`: в паспорте каждой ячейки каждого состояния плашка таблицы якорей лежит без родителя, иначе паспорт негоден («плашка якоря «…» лежит под «…», а не без родителя»). Реестр в штамп паспорта не входит, правило паспортов не меняет: проверка прошла на всех паспортах репозитория (`registry_passports_are_valid`).
- Общая функция `conform::x_origin` отдаёт начало `x` на обеих сторонах для обоих мест расчёта: кадра (`Judge::frame`) и чернил подписи кнопки (`snapshot_stage`, `ButtonTitleInk`). Порядок: родитель с исключением `frame_x` — как раньше; иначе цепочка `parent` паспорта до корня, и если корень — плашка таблицы якорей, начало — `x` якоря паспорта и `x` узла якоря продукта. Нет якоря на одной из сторон — от начала окна, как раньше. Обход ограничен числом элементов паспорта.

### Решения исполнителя

- Колонка `adr` у строки якоря обязательна, как у исключения: строка таблицы называет решение, по которому мера меняет начало.
- Проверка «плашка без родителя» стоит в `check_registry`, а не в `Registry::check`: разбор реестра паспортов не читает.
- Родитель с исключением `frame_x` побеждает якорь: у частей плашек такого родителя нет, а у кнопки воркспейса и её подписи суждение остаётся прежним.
- «Плашка без якоря судится как раньше» проверена реестром с очищенной таблицей якорей на тех же деревьях: другой плашки, открытой от сдвинутой кнопки, в паспортах нет.

### Тесты

- `tests/conform.rs`: `plate_moved_with_its_button_follows_the_anchor` — `workspace-popover`, `ws-other-wait-on`, `workbench-switcher` во всех четырёх ячейках: кнопка и плашка с частями на 3 точки левее — расхождений нет; без таблицы якорей — расхождения `frame` только у плашки и её частей; плашка сдвинута от кнопки на 2 — расхождение `frame`, на 1 — в допуске; заголовок плашки сдвинут внутри неё — единственное расхождение.
- `tests/conform.rs`: `button_title_inside_an_anchored_plate_is_inked_from_the_anchor` — подпись `chrome.workspace.popover.row.4.label` классом `ButtonTitle` на синтетическом снимке: чернила вместе с кнопкой проходят, без якоря — расхождение, чернила сдвинуты внутри плашки на 2 — расхождение и с якорем.
- `tests/library.rs`: `registry_anchor_names_keys_of_the_key_table_once_per_plate` (ключ вне таблицы у якоря и у плашки, свой же якорь, пустой `adr`, повтор плашки), `anchored_plate_with_a_parent_in_the_passport_is_reported` (плашка без родителя — паспорт годен, с родителем — негоден).
- Прежние `frame_x_exception_covers_only_x_and_children_follow_the_parent`, `button_title_is_left_to_the_snapshot_stage` и `mirror_of_every_passport_has_no_mismatch` не менялись и проходят.

### Рубеж

- `make check-fast PKGS="shellio-e2e shellio-conformance"` — `target/runs/20261203-status-line-v2/task-17/check-fast.log`, код 0: `fmt` и `clippy` всего workspace прошли, тесты двух пакетов — 280 пройдено, 0 упавших. Паспорта, допуски и записи окна не менялись.
- Прогон оракула на настоящих деревьях `ui.inspect` в задаче не делался: неравномерные сдвиги (3,4 точки у `ws-other-wait-on`) судит «Рубеж» 19.
- Пункт бэклога `workspace-popover-shifted-with-the-workspace-button.md` удалён.

## Task 18: Остаток: мера (этап 4): видимая часть у края прокрутки

### Вид палитры

- `PaletteRowView::nodes` (`crates/shellio-appkit/src/command_palette/view.rs`) больше не проверяет `visibleRect`: строка и заголовок группы, пересекающие край списка, отдают части (`icon`, `title`, `detail`, клавиши) и узел `PaletteGroupTitle` с текстом, как видимые целиком. Кадры — полные (`convertRect_toView` границ вида), признак `visible` от обрезки не зависит: так их пишет паспорт.
- Строки вне видимой области список не перечисляет (`VirtualList::shown_views` — строки, пересекающие видимую область), лишних узлов правка не даёт.

### Правило «Видимая часть»

- `conform::visible_part`: набор ключей — предки значка по цепочке `parent` паспорта, которые есть и среди предков узла продукта по ключам (`Product::parent_key`). Кадр каждой стороны пересекается со своими кадрами этих предков. Значок целиком в кадрах предков получает свой кадр без изменений; пустое пересечение — отказ («значок вне видимой части предка …»), поле уходит в `unjudged`.
- `conform::crop_reference`: эталонная маска обрезается в своих пикселях при `dpr` паспорта — область `PixelClip` видимой части внутри `PixelClip` кадра. Совпадение областей — маска без изменений; маска другого размера, чем кадр, — отказ.
- Маска продукта — `mask_at` по видимой части кадра узла с тем же фоном `product_backdrop`. `product_mask`, `mask_at`, `aligned_coverage` и мера калибровки (`calibrate.rs`) не менялись, паспорта и маски в репозитории тоже.
- Участок меры маски для правил «Закрытое наложением» и «Под тенью наложения» (`measure_area`) — тоже видимая часть кадра: закрытость считается по участку, который мерит суждение (правило задачи 16).
- Охват по паспортам репозитория (все ячейки, только видимые элементы): кадр значка выходит за кадр предка с ключом только у нижнего края прокрутки — `palette.group.5.row.1.icon` (`palette-providers`, `palette.list`), `list.row.5.icon` и `.action.1.icon`, `.action.2.icon` (`projects-bottom`), `table.row.20.action.1.icon`, `.action.2.icon` (`projects-center`, `projects-bulk`, `ws-cli-move`, `ws-move-block`). Остальные значки судятся как раньше.

### Тесты

- `src/conform.rs`: `reference_mask_is_cropped_in_its_own_pixels_and_whole_one_is_kept` — обрезка по нижнему и правому краю на сетке DPR 2, целая маска не меняется, маска другого размера — отказ.
- `tests/conform.rs` на настоящих паспортах и эталонных масках, во всех четырёх ячейках, синтетический снимок: силуэт эталона выше края, под краем — цвет ровно на пороге `ICON_FG` от фона, как фон зоны под плиткой:
  - `icon_cut_by_the_scroll_edge_is_judged_by_its_visible_part` — `projects-center` `row.20.action.1.icon` и `palette-providers` `palette.group.5.row.1.icon` в допуске; маска по всему кадру на том же снимке ниже порога (прежний отказ); видимая часть кончается краем предка на обеих сторонах;
  - `other_silhouette_in_the_visible_part_is_a_mask_mismatch` — обращённый силуэт в видимой части даёт расхождение `icon_mask`;
  - `icon_inside_its_ancestors_is_judged_as_before` — `row.1.action.1.icon`: видимая часть — весь кадр, силуэт проходит, обращённый расходится;
  - `ancestor_keyed_on_one_side_does_not_cut_the_icon` — без узла тела части у продукта значок не обрезается.
- `tests/conform.rs`: `palette_row_crossing_the_list_edge_gives_its_parts` на записях окна `tests/fixtures/conform/palette-groups-light-normal.inspect.json` и `palette-providers-light-normal.inspect.json` (чтения `ui.inspect` бандла задачи, ниже; путь шрифта бандла заменён на `file:///fixture/…`, как в записи `p15`): строка пересекает нижний край списка, расхождений по `palette.group.3.title` и `palette.group.5.row.1` с частями нет; запись без частей строки (прежний вид) даёт расхождение состава `palette.group.5.row.1.title`.
- Вид AppKit в `cargo test` не создаётся (тесты идут не на главном потоке, в `shellio-appkit` и `apps/shellio` тестов видов нет), поэтому «тест вида» — запись настоящего окна, а не вид в процессе теста.

### Дымовой прогон

- `make bundle` — `target/runs/20261203-status-line-v2/task-18/bundle.log`, код 0.
- `smoke-conformance.sh` — копия `scripts/e2e/conformance.sh` с абсолютным `here`, `WINDOW_MANAGERS=(NoSuchWindowManager)` и `STATES=(palette-groups palette-providers projects-center)`; копия дописывает к ним все состояния реестра, поэтому прогон вышел полным (61 состояние, три названных — дважды). Под `scripts/e2e/with-latin-input.sh`, лог `task-18/smoke.log`, каталог `target/e2e/conformance/20261204-000843-71113/`, код 1.
- `projects-center`, `projects-bulk`, `ws-cli-move` — `pass` во всех четырёх ячейках; `projects-bottom` — `pass` в трёх ячейках, в `dark-high` расхождения только вне класса (`zone.center.part.1::after`, значок и крестик вкладки, `zone.right.part.1::after`). Ключи `row.20.*.icon` и `list.row.5.*` в логе прогона не встречаются ни разу: класс «Маска значка у края прокрутки» закрыт во всех ячейках внешнего экрана. Повтор `projects-center` в той же папке дал «итог есть у 8 ячеек из 4» — следствие повтора состояния в копии, а не продукта.
- `palette-groups` и `palette-providers`: рецепт исполнен, снимок отказан — «чужое окно 68608 (PID 87411) над областью снимка» (`/opt/homebrew/bin/dndmode --watch`, процесс владельца, не останавливался).
- Наблюдение палитры: `observe-palette.sh` — та же копия только с двумя состояниями палитры, без основы и с чтением `ui.inspect` перед парой окон (`observe-N.inspect`); лог `task-18/observe.log`, каталог `target/e2e/conformance/20261204-002024-28856/`. В `light-normal` обоих состояний рецепт дошёл до открытой палитры: `palette.group.3.title` — `PaletteGroupTitle` «Панели» (271; 563,5; 638×32) против паспорта (271; 563,39; 638×32); `palette.group.5.row.1` — узлы `icon` «analytics-pipeline» 14×14, `title` «analytics-pipeline», `detail` «1 репозиторий, вне списка», кадры в пределах точки от паспорта. Эти чтения — записи окна теста выше.
- Не наблюдалось: маска `palette.group.5.row.1.icon` по снимку и пиксельные поля палитры — `not_run` (окно `dndmode`), их судит полный `make e2e` «Рубежа» 19 на встроенном экране без чужого окна.

### Рубеж

- `make check-fast PKGS="shellio-appkit shellio-e2e shellio"` — `target/runs/20261203-status-line-v2/task-18/check-fast.log`, код 0: `fmt` и `clippy` всего workspace прошли, тесты трёх пакетов — 1128 пройдено, 0 упавших. Паспорта, допуски и прежние записи окна не менялись, добавлены две записи окна палитры.
- Пункты бэклога `palette-edge-row-parts-only-when-whole.md` и `icon-mask-shell-background-at-fg-threshold.md` удалены.

## Task 19: Рубеж поверхности «Остаток: мера»

Итерация 2026-12-04, 00:27–01:05. Сырые данные — `target/runs/20261203-status-line-v2/task-19/`: `e2e-1.log`, `e2e-1.code`, `check.log`, `check.times`, копии сценариев `*-nowm.sh` и их журналы `*-1.log`, `copies.sh`, `copies.times`, разбор сверки `keys.py` и `classify.py` задачи 14 с выходами `cur.keys`, `cur.vals`, `cur.status`, `classify.txt`, проверки `verify.py` с выходом `verify.txt`, разбор прогона задачи 18 тем же кодом `pre.*`. Код — `1aa1d7b0` (задача 18). Среда та же, что в задачах 9 и 14: AeroSpace запущен (pid 46478), экран — только внешний «Redmi 27 NU» (масштаб 2, 60 Гц), поверх экрана — окно 68608 процесса `dndmode --watch` (pid 87411). Исполнитель ни то ни другое не останавливает.

### Проверки

- `make check` (00:28:44–00:29:33) — код 0: `--verify`, `fmt`, `clippy` всего workspace, тесты workspace без проб — 2498 пройдено, 0 упавших.
- `scripts/e2e/with-latin-input.sh make e2e` (`e2e-1.log`) — код 2 цели, итог сценариев 1: бандл собран, `single-instance.sh` — код 0 (`target/e2e/single-instance/20261204-002759-35417/`), `appkit.sh` — ошибка исполнения на предусловии AeroSpace, остальные сценарии не запускались — как в задачах 9 и 14.
- Копии `*-nowm.sh` — из текущих `scripts/e2e/*.sh`, отличия только абсолютный `here` и `WINDOW_MANAGERS=(NoSuchWindowManager)`; `copies.sh` запускает их по одному под `with-latin-input.sh` на бандле прогона `make e2e` в порядке conformance, keyboard, navigator, appkit, plugins, layout (00:28–00:57).

### Сверка

`conformance-nowm.sh` (`conformance-1.log`, `target/e2e/conformance/20261204-002842-40091/`, 00:28–00:39) — код 1: `pass` 16 — `cell-override`, `fonts-bundled`, `ck-coverage`, `conform-chrome-titlebar`, `chrome-statusline`, `layout-default`, `layout-zoom`, `tabs-wide`, `status-split-no-room`, `status-wrong-axis`, `status-keymap-error`, `projects-center`, `projects-bulk`, `ws-empty`, `navigator-list-empty`, `ws-cli-move`; `voiceover-speech` — `not_run`; `fail` 48: 44 состояния с расхождениями и четыре состояния палитры с ошибкой исполнения «чужое окно 68608 (PID 87411) над областью снимка».

- Ключей «состояние|ячейка|поле|ключ» — 321 (задача 14 — 882, задача 9 — 1678, база `20261203-034907-24285` — 4278). Набор совпал ключ в ключ с полным дымовым прогоном задачи 18 (`target/e2e/conformance/20261204-000843-71113/`, `pre.keys`). `status.*` нет, `unjudged` пуст во всех ячейках, `ck-coverage` — `pass`.
- Полей `ui.inspect` нет ни одного: классы 15 и 17 закрыты во всех ячейках. Радиус по чтению значений (`verify.txt`): `sheet.body.content.opt.{1,2,3}.radio` и `opt.4.toggle.knob` у `workbench-new`, `opt.{1,2}.radio` у `ws-move-block` — паспорт 7, продукт 7 во всех четырёх ячейках; правка продукта не нужна. Кадры `chrome.workspace.popover*` и `chrome.switcher*` у `workspace-popover`, `ws-other-wait-on`, `workbench-switcher` — без расхождений: неравномерный сдвиг 3,4 у `ws-other-wait-on` правило «Якорь плашки» держит в допуске.
- Класс 18 таблицы и списка каталога закрыт: ключей `row.20.*.icon`, `list.row.5.*` нет, `projects-center`, `projects-bulk`, `ws-cli-move` — `pass` во всех ячейках, `projects-bottom` — только тёмный тон `dark-high`.
- `covered` (`verify.txt`): 188 полей; против зеркала задачи 16 (`task-16/covered-mirror.tsv`, 160) — сверх него 28 полей `root-taken` (семь на ячейку: маски заголовка и кнопок строки вкладок, линия и значок закрытия под sheet, вуаль центра под тенью — то, что задача 16 вывела для `root-taken` по действующему паспорту), и у `workbench-switcher` вуаль `zone.center.part.1::after` закрыта самой плашкой, а не её тенью, как на зеркале: свободный промежуток строки вкладок продукта пересекает кадр плашки. Исход тот же — поле не судится.
- 317 пиксельных ключей — класс внешнего экрана: все до одного есть в прогоне задачи 9 на том же экране и ни одного нет в базе встроенного экрана (тёмный тон `::after` частей и масок `dark-high`, вуаль sheet светлых ячеек у `add-scan-results`, `root-taken`, `workbench-new`, `workspace-edit`, `hints-full` `chrome.zones.right.icon`). Ключи передачи задачи 13 — `ws-move-block` тёмных ячеек (`chrome.workspace.chevron` цвет, `zone.center.part.1.tabs.tab.1::after` линия), `workbench-switcher` `dark-high` (`zone.bottom.part.1.tabs.tab.1.icon` маска, `zone.right.part.1::after` заливка) — из их числа: в базе встроенного экрана их нет. Тоже — `workbench-switcher` `light-high` `zone.bottom.part.1.tabs.tab.1.close.icon` и `dark-high` `zone.bottom.part.1::after` и `close.icon` у `workspace-popover` и `ws-other-wait-on`. Без встроенного экрана они не судятся.
- 4 ключа есть и в базе встроенного экрана: `workbench-switcher`, `zone.center.part.1.tabs.tab.1::after`, поле `underline`, во всех четырёх ячейках — «в столбце нет пикселей цвета линии».

### Остаток класса «Тень плашки»

- Столбец серии линии — x ≈ 70,8 по паспорту (вкладка 11…130,6), левее плашки `chrome.switcher` (x 84…604, y 36,5…432,5): закрытым плашкой он не считается (задача 16, «Охват на зеркале паспорта»). Тени плашки — размытие 48 со сдвигом y 18 и 8 со сдвигом 2: столбец в досягаемости первой.
- Снимок `light-normal` (`conform-workbench-switcher/light-normal/2.png`, пиксели 141–142, строки 157–160): линия есть, толщиной 2 и на месте паспорта, цвет (70, 99, 135) против #48678C (72, 103, 140); у x 30 — (72, 103, 139). `dark-normal`: (109, 133, 166) против #7F9BC0 (127, 155, 192), у x 30 — (126, 154, 191). Поле требует точный цвет линии, тень плашки его темнит; прототип темнит ту же линию той же тенью, паспорт держит цвет CSS.
- Правило «Под тенью наложения» закрывает только участок цвета и заливки (решение задачи 16), линия под тенью судится по снимку. Это остаток класса меры, а не вида продукта: правки продукта нет, мера и допуски исполнителем не меняются (план, «Куда устраняется расхождение»). Пункт `.backlog/conform-overlay-shadow-darkens-chrome-ink.md` возвращён с описанием остатка.

### Остальные сценарии

База — задача 14 (та же среда, копии).

- `keyboard-nowm.sh` (`target/e2e/keyboard/20261204-003927-1850/`) — код 3: 49 `pass`, в их числе четыре пункта строки статуса; `fail` — `palette-open`, `palette-shadow-click`, `exit-chord-cancel` (щелчки `CGEvent`); `not_run` — `palette-latency`, `palette-latency-345` (экран 60 Гц), `exit-chord-hid`, `folder-drop-hid` — как в задаче 14.
- `navigator-nowm.sh` (`target/e2e/navigator/20261204-004335-19470/`) — код 3: 33 `pass`, `fail` — `workspace-popover` и `home` (щелчок по кнопке, `ui.overlay` не показал), `nav-collapse` — необязательный `not_run` — как в задаче 14.
- `appkit-nowm.sh` (`target/e2e/appkit/20261204-004752-32657/`) — код 3: 20 `pass`; `fail` — `snapshot-dark`, `contrast-cells`, `appearance-live` (тёмный тон внешнего экрана), `tabstrip-regimes`, `key-latency-60`, `list-click-label` (щелчок `CGEvent`) — как в задаче 14.
- `plugins-nowm.sh` (`target/e2e/plugins/20261204-005127-45483/`) — код 3: 25 `pass`, `demo-snapshot` — `fail` тёмной ячейкой, `voiceover-speech` — `not_run` — как в задаче 14.
- `layout-nowm.sh` (`target/e2e/layout/20261204-005520-50695/`) — код 1: 4 `pass`, `layout-snapshot` — `fail` тёмной ячейкой, `move-drag`, `move-drag-body`, `resize-drag` — `fail` (перетаскивание `CGEvent`), дальше ошибка исполнения и 14 `not_run` — как в задаче 14.
- Отказа из-за правок задач 15–18 нет ни в одном сценарии.

### Исход

- Судимое в этой среде: классы 15, 17 и 18 таблицы и списка каталога закрыты во всех ячейках, класс 16 закрыт, кроме линии вкладки центра `workbench-switcher` под тенью переключателя — `fail` с возвратом пункта бэклога; поля `ui.inspect` всех состояний чисты, `unjudged` пуст. Устранять в продукте нечего.
- Не судились, третий раз после задач 9 и 14: пиксельные поля вне базы (нет встроенного экрана), четыре состояния палитры, в их числе маска `palette.group.5.row.1.icon` класса 18 (окно `dndmode` над областью снимка), щелчки и перетаскивания `CGEvent` и остаток `layout.sh`, `palette-latency` (экран 60 Гц). Кода 0 `conformance.sh` в этой среде нет; задача 21 получит его только на встроенном экране без AeroSpace и без окна `dndmode` поверх экрана, и даже там линия `workbench-switcher` останется `fail`, пока пункт бэклога не закрыт.

## Task 20: Приёмка (этап 5): документы поведения и приёмочный проход

Сырые данные — `target/runs/20261203-status-line-v2/task-20/`: `bundle.log`, `acceptance.sh` и `acceptance.log`, `acceptance-2.sh` и `acceptance-2.log`, чтения и снимки `acc/`, итог `result.json`, `check-fast.log`. Помощники `start.sh`, `ctl.sh`, `key.sh`, `ax.js`, `press.js`, `idof.py` — копии дымового прогона задачи 3 с каталогом вывода `acc/`.

### Документы

- `docs/ux.md`, «Строка статуса»: снята фраза о прежней плашке «НАВИГАЦИЯ» и трёх подсказках до плана; плашка получила AX-имя; добавлен пункт о начале последовательности значками клавиш («Space» и «w», «Ctrl» и «w»), продолжение или `Esc` убирает его и возвращают сообщение или уведомление; узкое окно — сообщение и уведомление сокращаются многоточием и не заходят на правую часть, значок префикса, не помещающийся целиком, не рисуется (решение задачи 3).
- `docs/ux.md`, формы каталога (итог задачи 12): «Выбрать папки…» под полем «Папок» — системный выбор каталогов, пути дописываются в поле (`choose_folders` и `chose` в `window_ui.rs`, `catalog_form::with_chosen`); итог поиска — строки «Добавлен как «…»» с галочкой «Показать слева», без флажка отбора, затем занятые корни, главное действие «Показать N проектов» или «Готово» (`catalog_form::results_title`).
- `docs/ux.md`, переключатель и sheet переноса (итог задачи 13): строка области — название в одну строку, подпись ветки приходит в P3.1; выбор и примечание об аккаунте — P4.1, «Отменить» у строки препятствия — P2.5. Главная воркспейса (итог задачи 11): «Без открытой рабочей области кнопки и пункты недоступны» и маршрут после CLI-переноса на главную уже записаны в разделах «Заголовок окна» и «Раскладка по умолчанию» — правки не потребовалось.
- `docs/architecture.md`: абзац `shellio-keymap` — сборщика подсказок нет, окно передаёт виду строки статуса режим и аккорды строками, префикс рисуется общим с which-key кодом; абзац `shellio-conformance` — поле сцены `sources` и правила меры со ссылкой на ADR-0037.
- `docs/build.md`, пункт «Сверка с прототипом»: поле сцены `sources` и его словарь, радиус в процентах у съёмщика, таблица `[[anchor]]` реестра, поле `covered` отчёта ячейки с причинами «закрыто наложением» и «под тенью наложения» (`Cover` и `Covered` в `crates/shellio-e2e/src/conform.rs`), видимая часть маски значка. Пункты строки статуса `keyboard.sh` описала задача 8.

### Приёмочный проход

- `make bundle` — `bundle.log`, код 0. Владелец бандла на временном `SHELLIO_STATE_DIR` из `mktemp -d /tmp/shellio-e2e.XXXXXX`, профиль и каталоги проектов удалены после выхода. Среда — как в задачах 9–19: внешний экран (снимки 2360×1440, масштаб 2), AeroSpace запущен; клавиши — System Events, щелчок — AXPress, без `CGEvent`.
- Первый проход (`acceptance.log`): «Демо: поле» после открытия берёт ввод, поэтому первое чтение — «ВВОД». AXPress плашки: «ВВОД» → «НАВИ» → «ВВОД», AX-имя «Режим клавиатуры: ввод» и «…: навигация», `ui.receipts` — `mode.toggle` от `button` дважды. `Ctrl-\`: «ВВОД» → «НАВИ» (`mode.navigation` от `key`, автомат выхода `armed`), второй — «ВВОД» по `ui.mode`.
- Префиксы: `Ctrl-w` — `status.prefix.1` «Ctrl» и `status.prefix.2` «w», `Esc` — пусто; `g` на «Демо: список» — один значок с ключом `status.prefix`, `Esc` — пусто; `Space` в Навигации — `status.prefix` «Space» (ячейки `light-high`, `dark-*`, Reduce Motion, второй проход). Первые нажатия `Space` в проходе пришлись на «Ввод» поля и ушли в поле — это поведение режима, а не слота; пункт судится по нажатиям в Навигации.
- Сообщение отказа: `Ctrl-w v` на терминале правой зоны — `status.message` «Правая зона делится одна над другой: Ctrl-w s» от x 56, следующая клавиша убирает.
- Уведомление: часы потока стоят (`ui notifications hold on`), два `project hide` — «Проект «acc-p» скрыт из списка», «Показать», `+1` (`ui notifications list`: `more` 1), с третьим — `+2`. Префикс закрывает уведомление целиком (в чтении только плашка и `status.prefix`), `Esc` возвращает его с действием и `+N`; сообщение отказа закрывает его, следующая клавиша возвращает.
- Окно наименьшей ширины: `ui window size 1180 720` (минимум окна), заголовок уведомления 100 знаков помещается без обрезки. Второй проход (`acceptance-2.log`) — заголовок ~230 знаков: `status.toast.title` `truncated: true`, ширина 1021 от x 67, «Показать» 1096–1164, уведомление до 1174 из 1180; на снимке `acc/long-strip.png` — многоточие перед «Показать». Узлов правой части строки (`status.load*`) в фазе 1 нет, поэтому «не заходит на правую часть» судится по правому краю строки.
- Оформление: `ui appearance light|dark` и `ui cell --contrast normal|high` в четырёх ячейках — состав и кадры слота одинаковы, снимки `toast-*`, `prefix-*`, `input-*`: «НАВИ» синяя, «ВВОД» зелёная, значок «Space» рамкой, уведомление с действием и `+2`. Повышенный контраст задаёт служебная ячейка, системную настройку Increase Contrast проход не меняет. `ui cell --motion reduce`: порядок слота прежний (уведомление, префикс, возврат, сообщение, возврат); анимации у слота нет и в обычном движении. После прохода ячейка и оформление возвращены к `system`.
- `voiceover-read` — `not_run`: речь VoiceOver автоматика не наблюдает, доступное имя плашки прочитано через System Events.
- Итог по пунктам — `result.json`: 12 `pass`, `voiceover-read` — `not_run`.

### Рубеж

- `make check-fast PKGS="shellio"` — `check-fast.log`, код 0: `fmt` и `clippy` всего workspace прошли, тесты пакета — 538 пройдено, 0 упавших.

## Task 21: Приёмка (этап 5): формальный рубеж

Итерация 2026-12-04, 01:06–01:45. Сырые данные — `target/runs/20261203-status-line-v2/task-21/`: `head` (код — `bd9394fd`, задача 20; против задачи 19 менялись только документы), `check.log`, `check.times`, `e2e-1.log`, `e2e-1.code`, `e2e-1.start`, копии сценариев `*-nowm.sh` и их журналы `*-1.log`, `copies.sh`, `copies.times`, ключи сверки `cur.*` и базы `base.*` разбором `task-14/keys.py`. Среда та же, что в задачах 9, 14 и 19: AeroSpace запущен (pid 46478), экран — только внешний «Redmi 27 NU» (масштаб 2, 60 Гц), поверх экрана — окно процесса `dndmode --watch` (pid 87411). Исполнитель ни то ни другое не останавливает.

### Проверки

- `make check` (01:07:31–01:08:09) — код 0: `--verify`, `fmt`, `clippy` всего workspace, тесты workspace без проб — 2498 пройдено, 0 упавших.
- `scripts/e2e/with-latin-input.sh make e2e` (`e2e-1.log`, `e2e-1.code` — 2) — бандл собран, `single-instance.sh` — код 0 (`target/e2e/single-instance/20261204-010907-61139/`), `appkit.sh` — ошибка исполнения на предусловии «запущен оконный менеджер AeroSpace» (`target/e2e/appkit/20261204-010941-64632/`), `layout.sh`, `plugins.sh`, `conformance.sh`, `keyboard.sh`, `navigator.sh` не запускались — как в задачах 9, 14 и 19.
- Копии `*-nowm.sh` из текущих `scripts/e2e/*.sh` (отличия только абсолютный `here` и `WINDOW_MANAGERS=(NoSuchWindowManager)`), `copies.sh` — копия задачи 19 с каталогом `task-21`; по одному под `with-latin-input.sh` на бандле прогона `make e2e` в порядке conformance, keyboard, navigator, appkit, plugins, layout (01:09–01:37).

### Сверка

`conformance-nowm.sh` (`target/e2e/conformance/20261204-010946-65902/`) — код 1: `pass` 16, `fail` 48, `not_run` 1 (`voiceover-speech`). Статусы пунктов и 321 ключ «состояние|ячейка|поле|ключ» совпали с задачей 19 ключ в ключ (`cur.keys` против `task-19/cur.keys`, разности нет). `unjudged` пуст, `status.*` и полей `ui.inspect` нет.

Исход по классам, против базы встроенного экрана `target/e2e/conformance/20261203-034907-24285/` (`base.keys`):

- `fail`, который есть и в базе, — 4 ключа: `workbench-switcher`, `zone.center.part.1.tabs.tab.1::after`, поле `underline`, все четыре ячейки (линия под тенью переключателя, задача 19, «Остаток класса «Тень плашки»»). Получатель — `.backlog/conform-overlay-shadow-darkens-chrome-ink.md`.
- `fail` класса внешнего экрана — 317 пиксельных ключей, ни одного нет в базе; перечень и состояния — как в задаче 19, «Сверка». Получатель — `.backlog/status-line-v2-formal-e2e-not-run-on-builtin-screen.md` (заведён этой задачей).
- Ошибка исполнения «чужое окно … над областью снимка» (окно `dndmode`) — `conform-palette-groups`, `conform-palette-tab-narrowed`, `conform-palette-no-results`, `conform-palette-providers`, в их числе маска `palette.group.5.row.1.icon`. Получатель — тот же пункт и `.backlog/e2e-mouse-events-have-no-foreign-overlay-precondition.md`.
- `conformance.sh` кода 0 в этой среде нет; в условиях плана ожидаемый остаток — только линия `workbench-switcher`, то есть и там код 0 не получится, пока пункт тени не закрыт.

### Остальные сценарии

База — формальный прогон P1.7 (ADR-0021, «Уточнено в P1.7: навигатор», «Формальный рубеж»): `single-instance.sh`, `appkit.sh`, `layout.sh`, `plugins.sh`, `navigator.sh` — код 0, `keyboard.sh` — код 3 с одним `fail` `palette-latency`.

- `keyboard-nowm.sh` (`target/e2e/keyboard/20261204-012021-21492/`) — код 3: 49 `pass`, в их числе новые пункты `status-mode-badge`, `status-no-hints`, `status-prefix`, `status-slot-order`; `fail` — `palette-open`, `palette-shadow-click`, `exit-chord-cancel` (щелчки `CGEvent`); `not_run` — `palette-latency`, `palette-latency-345` (экран 60 Гц), `exit-chord-hid`, `folder-drop-hid`. Против базы: `palette-latency` — `not_run` вместо перенятого `fail`, три `fail` щелчков — среда.
- `navigator-nowm.sh` (`target/e2e/navigator/20261204-012429-39019/`) — код 3: 33 `pass`, `fail` — `workspace-popover` и `home` (щелчок по кнопке, `ui.overlay` не показал), `nav-collapse` — необязательный `not_run`. Против базы: два `fail` щелчков — среда.
- `appkit-nowm.sh` (`target/e2e/appkit/20261204-012847-52225/`) — код 3: 20 `pass`; `fail` — `snapshot-dark`, `contrast-cells`, `appearance-live` (тёмный тон внешнего экрана, медиана #111415 против #101011), `tabstrip-regimes` (меню «…» не открылось за 3000 мс: срок включает обход AX, на внешнем экране нажатие уходит через 4,6 с — `.backlog/tabstrip-regimes-menu-deadline-includes-ax-walk.md`), `key-latency-60` (p95 блоков без тактов 18,9 мс против 16 — `.backlog/key-latency-item-has-no-witness-of-desktop-state.md`), `list-click-label` (щелчок `CGEvent`). В базе `appkit.sh` — код 0; здесь те же шесть, что в задачах 14 и 19 в этой среде.
- `plugins-nowm.sh` (`target/e2e/plugins/20261204-013222-65130/`) — код 3: 25 `pass`, `demo-snapshot` — `fail` тёмной ячейкой (тот же тон), `voiceover-speech` — `not_run`.
- `layout-nowm.sh` (`target/e2e/layout/20261204-013616-71606/`) — код 1: 4 `pass`, `layout-snapshot` — `fail` тёмной ячейкой, `move-drag`, `move-drag-body`, `resize-drag` — `fail` (перетаскивание `CGEvent`), затем ошибка исполнения в условии пункта `hide-zones` (`shellioctl panel move ?` — панели для переноса нет после несостоявшихся перетаскиваний) и 14 `not_run` — как в задачах 14 и 19. Правило «Известная нестабильность меры» не применимо: `layout-split-picker-press-lost-stops-e2e.md` описывает отказ `split-single-picker` и `fatal` в `only-bottom`, а здесь `split-single-picker` не запускался и `fatal` — в `hide-zones`; `key-latency-measurer-lost-press.md` — сбой измерителя без отметки отрисовки, а `key-latency-60` ниже — суждение p95 по бюджету; `ws-move-block-escape-left-the-sheet-open.md` — пункт сверки, он прошёл. Повтора нет.
- Отказа, которого нет в задаче 19 в той же среде, нет ни в одном сценарии; правок продукта задача не делала.

### Исход

- `make check` — код 0, условие пункта выполнено.
- `make e2e` — условие пункта не выполнено четвёртый раз: цель остановилась на предусловии, `conformance.sh` копией — код 1, в `keyboard.sh` сверх `palette-latency` — три `fail` щелчков, а сам `palette-latency` — `not_run`. Формального рубежа плана в этой среде нет; нужен прогон на встроенном экране 120 Гц без AeroSpace и без окна `dndmode` поверх экрана, пункт `.backlog/status-line-v2-formal-e2e-not-run-on-builtin-screen.md`.
- Задача 22 идёт веткой «иначе правило остаётся». Для итога в ADR исход делится на три группы:
  - наблюдён и есть в базе — 4 ключа линии `workbench-switcher` `zone.center.part.1.tabs.tab.1::after`, `.backlog/conform-overlay-shadow-darkens-chrome-ink.md`;
  - перенят из базы, здесь `not_run` (экран 60 Гц) — `palette-latency`, `.backlog/palette-close-latency-over-budget.md`;
  - не судилось в условиях плана (среда) — 317 пиксельных ключей внешнего экрана, `conform-palette-*`, щелчки и перетаскивания `CGEvent`, тёмный тон снимков вне сверки (`snapshot-dark`, `contrast-cells`, `appearance-live`, `demo-snapshot`, `layout-snapshot`), `tabstrip-regimes`, `key-latency-60` — `.backlog/status-line-v2-formal-e2e-not-run-on-builtin-screen.md`.

## Task 22: [Final] Итог в ADR и перенос плана

Итерация 2026-12-04, 01:46–01:55. Сырые данные — `target/runs/20261203-status-line-v2/task-22/`: `check.log`, `check-spikes.log`, `codes.txt`. Код продукта не менялся: против задачи 21 правятся только документы.

### Документы

- Разделы «Уточнено в `status-line-v2`» добавлены после разделов планирования в ADR-0043, ADR-0010, ADR-0025, ADR-0026, ADR-0021 и ADR-0037. Источник фактов — строки ⚠️ плана и разделы журнала задач 3–21; пути прогонов — рубеж задачи 21 (`target/e2e/*/20261204-01*`) и приёмочный проход задачи 20.
- Правило готовности — ветка «иначе»: формального прогона нет, а в условиях плана ожидается остаток линии `workbench-switcher`. ADR-0021 и ADR-0037 делят исход задачи 21 на три группы, как её «Исход»: перенятый и наблюдённый `fail` сверки (`conform-workbench-switcher`, `zone.center.part.1.tabs.tab.1::after`, `underline`, четыре ячейки), перенятый `palette-latency` (здесь `not_run`) и не судившееся в условиях плана с получателем `.backlog/status-line-v2-formal-e2e-not-run-on-builtin-screen.md`. Не судившееся не названо ни `pass`, ни перенятым `fail`.
- Формулировка рубежа в ADR-0021 следует образцу «Рубеж `layout.sh` формально не пройден» (P1.4): наблюдение копиями рубежом не считается, формальный прогон передан.
- `docs/phase-1-shell.md`: вступление ссылается на выполненный план, статус таблицы — ✅ с оговоркой о формальном рубеже (как закрытие P1.7 при невыполненном критерии: отказы — перенятые и средовые классы с получателями, нового отказа нет), раздел «Итог плана», два открытых вопроса P1.7 о кнопках зон и об остатке сверки перенесены в «Снятые вопросы», строки таблицы открытых вопросов фазы о правиле готовности и о расхождениях продукта и прототипа закрыты. Заголовок раздела плана не менялся: на его якорь ссылаются план и таблица шагов.
- `docs/roadmap.md`: абзац о плане получил ссылку на выполненный план, строки в таблице шагов у плана нет. `docs/adr/README.md`: строки шести ADR получили «в `status-line-v2`» и итог в колонке исхода.

### Перенос

- `git mv` в `docs/plans/completed/`; ссылки плана на ADR и `phase-1-shell.md` — на уровень глубже, на планы P1.8 — `../`, путь журнала стал ссылкой `../journal/…`, как у плана `navigator-panel`. Ссылка журнала на план — `../completed/…`.
- Ссылки на план в шести ADR и в `docs/phase-1-shell.md` переведены на `completed/`. В плане `keymap-editor` ссылок на этот план нет; в плане `settings-panel` предусловие «План `status-line-v2` выполнен» получило ссылку на выполненный план.
- Каталог памяти и `.ralphex/` (кроме `progress/`) путь плана не содержат.
- Все относительные ссылки изменённых файлов проверены разрешением пути: битых нет.
- Вне задачи замечено: вступление и таблица шага P1.8 в `docs/phase-1-shell.md` пишут, что у P1.8 плана нет, хотя оба плана лежат в git — пункт `.backlog/phase-1-shell-intro-says-p18-has-no-plan.md`.

### Рубеж

- `make check` (01:47:21–01:48:03, `check.log`) — код 0: `--verify`, `fmt`, `clippy` всего workspace, тесты workspace без проб — 2498 пройдено, 0 упавших.
- `make check-spikes` (01:48:03–01:49:01, `check-spikes.log`) — код 0: 2072 теста проб пройдено, 0 упавших.
