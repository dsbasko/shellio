SHELL := /bin/bash

CARGO_HOME ?= $(HOME)/.cargo
export PATH := $(CARGO_HOME)/bin:$(PATH)

# make 3.81 ищет простую команду по исходному PATH, поэтому инструменты вызываются по полному пути.
RUSTUP := $(CARGO_HOME)/bin/rustup
CARGO := $(CARGO_HOME)/bin/cargo

RUSTUP_INIT_URL := https://sh.rustup.rs

GHOSTTY_TOOLS := scripts/ghostty/tools.sh
GHOSTTY_BUILD := scripts/ghostty/build.sh
GHOSTTY_VENDOR := scripts/ghostty/vendor.sh
GHOSTTY_LOCK := scripts/ghostty/lock.sh
GHOSTTY_BINDINGS := scripts/ghostty/bindings.sh
GHOSTTY_LINK_AUDIT := scripts/ghostty/link-audit.sh
CONFORMANCE_TOOLS := scripts/conformance/tools.sh
BUNDLE := scripts/bundle.sh
CHECK_BUNDLE := scripts/check-bundle.sh
TEST_BUNDLE := scripts/test-bundle.sh
RUN := scripts/run.sh
E2E_SINGLE_INSTANCE := scripts/e2e/single-instance.sh
E2E_APPKIT := scripts/e2e/appkit.sh
E2E_LAYOUT := scripts/e2e/layout.sh
E2E_PLUGINS := scripts/e2e/plugins.sh
E2E_CONFORMANCE := scripts/e2e/conformance.sh
E2E_KEYBOARD := scripts/e2e/keyboard.sh
E2E_NAVIGATOR := scripts/e2e/navigator.sh
E2E_SETTINGS := scripts/e2e/settings.sh
E2E_CODES := scripts/e2e/codes.sh
PROBE_APPKIT := spikes/probe-appkit-shell/run.sh
PROBE_GHOSTTY := spikes/probe-ghostty-surface/run.sh
PROBE_SESSION := spikes/probe-session-survival/run.sh
PROBE_UPDATE := spikes/probe-update-lifecycle/run.sh
PROBE_DIFF := spikes/probe-diff-view/run.sh
PROBE_REVIEW := spikes/probe-review-api/run.sh
PROBE_RESOURCES := spikes/probe-resource-accounting/run.sh

# Цели, читающие vendor/ghostty/, выполняют весь рецепт под одной блокировкой набора: рецепт цели X
# лежит во внутренней цели locked-X и запускается вложенным make. Вторая такая цель сразу получает отказ.
LOCKED_TARGETS := ghostty check check-fast check-spikes bindings bindings-check link-audit bundle check-bundle run \
	run-demo run-keep test-bundle e2e probe-ghostty probe-ghostty-demo probe-session-surface calibrate

# Пакеты проб фазы 0: их тесты идут в check-spikes и CI, а не в check (ADR-0041).
SPIKE_PACKAGES := probe-appkit-shell probe-diff-view probe-ghostty-surface probe-resource-accounting \
	probe-review-api probe-session-survival probe-update-lifecycle

# Постоянный профиль make run-keep: вне настоящего каталога состояния и вне target/.
RUN_PROFILE := $(if $(SHELLIO_CACHE_DIR),$(SHELLIO_CACHE_DIR),$(HOME)/.cache/shellio)/run-profile

.PHONY: setup test-scripts clean clean-build clean-runs conformance-tools passports run-gallery run-keep-reset run-prototype probe-appkit probe-appkit-demo probe-session probe-update probe-update-tcc-grant probe-diff probe-diff-demo probe-review probe-review-live probe-resources $(LOCKED_TARGETS) $(addprefix locked-,$(LOCKED_TARGETS))

# Под make -j цели одного вызова иначе столкнулись бы на собственной блокировке.
.NOTPARALLEL:

setup:
	@if [ ! -x "$(RUSTUP)" ]; then \
		echo "rustup не найден, устанавливаю в $(CARGO_HOME)"; \
		curl --proto '=https' --tlsv1.2 -sSf $(RUSTUP_INIT_URL) | \
			sh -s -- -y --no-modify-path --profile minimal \
				--default-toolchain none --default-host aarch64-apple-darwin; \
	fi
	$(RUSTUP) toolchain install
	$(RUSTUP) show active-toolchain
	$(GHOSTTY_TOOLS) zig
	$(GHOSTTY_TOOLS) metal
	$(GHOSTTY_TOOLS) bindgen

# Браузер съёмщика паспортов сверки (ADR-0037). make setup, make check и CI его не загружают.
conformance-tools:
	$(CONFORMANCE_TOOLS) chrome

passports:
	STATES="$(STATES)" scripts/conformance/passports.sh

$(LOCKED_TARGETS):
	@$(GHOSTTY_LOCK) $(MAKE) --no-print-directory locked-$@

locked-ghostty:
	@if $(GHOSTTY_VENDOR) --verify; then \
		echo "сборка ghostty не нужна"; \
	else \
		echo "собираю набор ghostty заново"; \
		build_dir="$$(mktemp -d "$${TMPDIR:-/tmp}/shellio-ghostty-set.XXXXXX")" && \
		trap 'rm -rf "$$build_dir"' EXIT && \
		$(GHOSTTY_VENDOR) --print-stamp >"$$build_dir/stamp" && \
		$(GHOSTTY_BUILD) "$$build_dir/set" && \
		$(GHOSTTY_VENDOR) publish "$$build_dir/set" "$$build_dir/stamp"; \
	fi

# Рубежи (ADR-0041). check — полный рубеж без тестов проб, check-spikes — тесты проб, check-fast — рубеж
# задачи плана: clippy всего workspace и тесты только названных пакетов, PKGS обязателен.
locked-check:
	$(GHOSTTY_VENDOR) --verify
	$(CARGO) fmt --check
	$(CARGO) fetch --locked
	$(CARGO) clippy --all-targets --locked -- -D warnings
	$(CARGO) test --locked --workspace $(addprefix --exclude ,$(SPIKE_PACKAGES))

locked-check-spikes:
	$(GHOSTTY_VENDOR) --verify
	$(CARGO) fetch --locked
	$(CARGO) test --locked $(addprefix -p ,$(SPIKE_PACKAGES))

locked-check-fast:
	@[ -n "$(strip $(PKGS))" ] || { echo 'error: make check-fast PKGS="<пакет>…": пакеты задачи не названы' >&2; exit 2; }
	$(GHOSTTY_VENDOR) --verify
	$(CARGO) fmt --check
	$(CARGO) fetch --locked
	$(CARGO) clippy --all-targets --locked -- -D warnings
	$(CARGO) test --locked $(addprefix -p ,$(PKGS))

locked-bindings:
	$(GHOSTTY_VENDOR) --verify
	$(GHOSTTY_BINDINGS)

locked-bindings-check:
	$(GHOSTTY_VENDOR) --verify
	$(GHOSTTY_BINDINGS) --check

# Весь архив без -dead_strip; дольше make check, поэтому входит в CI и приёмку, но не в check.
locked-link-audit:
	$(GHOSTTY_VENDOR) --verify
	$(GHOSTTY_LINK_AUDIT)

# bundle.sh сверяет набор сам, перед раскладкой бандла.
locked-bundle:
	CARGO=$(CARGO) $(BUNDLE)

locked-check-bundle:
	$(GHOSTTY_VENDOR) --verify
	$(CHECK_BUNDLE)

# Бандл собирается и проверяется скриптами внутри той же блокировки: вложенный вызов публичных целей
# bundle и check-bundle получил бы «набор ghostty занят». Владелец работает с временным профилем до выхода.
# ARGS — аргументы владельца, например ARGS="--gallery".
locked-run:
	CARGO=$(CARGO) $(BUNDLE)
	$(CHECK_BUNDLE)
	$(RUN) -- $(ARGS)

# Варианты make run. run-gallery — галерея компонентов. run-demo — временный профиль с демо-сценой: проект из
# корня репозитория, рабочая область и панель каждого плагина реестра, их после строки готовности создаёт
# scripts/run-scene.sh штатными командами shellioctl. run-keep — то же на постоянном профиле RUN_PROFILE: сцена
# собирается, только пока в профиле нет проекта, дальше он восстанавливается как есть; run-keep-reset удаляет
# профиль, занятый — отказ. run-prototype открывает эталон вида в браузере без сборки и блокировки.
run-gallery:
	@$(MAKE) --no-print-directory run ARGS="--gallery"

locked-run-demo:
	CARGO=$(CARGO) $(BUNDLE)
	$(CHECK_BUNDLE)
	CARGO=$(CARGO) $(RUN) --scene

locked-run-keep:
	CARGO=$(CARGO) $(BUNDLE)
	$(CHECK_BUNDLE)
	CARGO=$(CARGO) $(RUN) --state "$(RUN_PROFILE)" --scene

run-keep-reset:
	@profile="$(RUN_PROFILE)"; \
	[ -d "$$profile" ] || { echo "профиля нет: $$profile"; exit 0; }; \
	if [ -e "$$profile/shellio.lock" ] && ! /usr/bin/lockf -s -k -t 0 "$$profile/shellio.lock" true; then \
		echo "error: профиль $$profile занят: закройте его окно" >&2; exit 1; \
	fi; \
	rm -rf "$$profile"; \
	echo "профиль удалён: $$profile"

run-prototype:
	open prototype/index.html

# Продуктовый рубеж вне check и CI: сценарий второго запуска P1.2, затем сценарий окна и компонентов P1.3, затем
# сценарий раскладки P1.4 в обычном окне, затем сценарий хоста плагинов P1.5, затем сценарий сверки с прототипом
# (ADR-0037), затем сценарий клавиатуры P1.6, затем сценарий навигатора P1.7, затем сценарий настроек P1.8. Бандл собирается и проверяется скриптами внутри той же блокировки, shellioctl и оракул сценарии
# собирают сами. Нужны идентичность Shellio Dev, открытый сеанс GUI, разблокированный экран и запущенный Finder;
# цель запускается из процесса-потомка приложения терминала, а не из tmux, screen или ssh. appkit.sh, layout.sh,
# plugins.sh и conformance.sh нужны ещё Screen Recording и Accessibility у терминала-предка, keyboard.sh, navigator.sh и settings.sh
# снимков не делают и обходятся Accessibility; всем семи нужны латинский источник ввода (его на время команды включает
# scripts/e2e/with-latin-input.sh make e2e) и выключенные оконные менеджеры;
# conformance.sh судит окно на экране с масштабом 2 и без conformance/calibration/calibration.json (make calibrate)
# даёт пунктам conform-* not_run «нет калибровки». Итоги — result.json в
# target/e2e/single-instance/<время>-<pid>/, target/e2e/appkit/<время>-<pid>/, target/e2e/layout/<время>-<pid>/,
# target/e2e/plugins/<время>-<pid>/, target/e2e/conformance/<время>-<pid>/, target/e2e/keyboard/<время>-<pid>/, target/e2e/navigator/<время>-<pid>/ и target/e2e/settings/<время>-<pid>/; пункт single-instance второго сценария
# судится по result.json первого. Каждый следующий сценарий запускается после кода 0 или 3 предыдущего и не
# запускается после кода 1. Код цели — наибольший из кодов запущенных сценариев по порядку 1 > 3 > 0: 3 —
# обязательный пункт не pass, 1 — ошибка исполнения (scripts/e2e/codes.sh).
# tee игнорирует INT и TERM: иначе Ctrl-C закрывает канал, и уборка single-instance.sh гибнет от SIGPIPE.
locked-e2e:
	CARGO=$(CARGO) $(BUNDLE)
	$(CHECK_BUNDLE)
	@log="$$(mktemp "$${TMPDIR:-/tmp}/shellio-e2e-log.XXXXXX")"; \
	CARGO=$(CARGO) $(E2E_SINGLE_INSTANCE) | (trap '' INT TERM; exec tee "$$log"); first=$${PIPESTATUS[0]}; \
	result="$$($(E2E_CODES) result "$$log")"; \
	rm -f "$$log"; \
	[ "$$($(E2E_CODES) next $$first)" = 0 ] || { echo "make e2e: single-instance.sh — код $$first, appkit.sh, layout.sh, plugins.sh, conformance.sh, keyboard.sh, navigator.sh и settings.sh не запускаются" >&2; exit 1; }; \
	second=0; CARGO=$(CARGO) $(E2E_APPKIT) --single-instance "$$result" || second=$$?; \
	if [ "$$($(E2E_CODES) next $$second)" != 0 ]; then \
		echo "make e2e: appkit.sh — код $$second, layout.sh, plugins.sh, conformance.sh, keyboard.sh, navigator.sh и settings.sh не запускаются" >&2; \
		code="$$($(E2E_CODES) combine $$first $$second)"; \
		echo "make e2e: single-instance.sh — код $$first, appkit.sh — код $$second, итог $$code"; \
		exit $$code; \
	fi; \
	third=0; CARGO=$(CARGO) $(E2E_LAYOUT) || third=$$?; \
	if [ "$$($(E2E_CODES) next $$third)" != 0 ]; then \
		echo "make e2e: layout.sh — код $$third, plugins.sh, conformance.sh, keyboard.sh, navigator.sh и settings.sh не запускаются" >&2; \
		code="$$($(E2E_CODES) combine $$first $$second $$third)"; \
		echo "make e2e: single-instance.sh — код $$first, appkit.sh — код $$second, layout.sh — код $$third, итог $$code"; \
		exit $$code; \
	fi; \
	fourth=0; CARGO=$(CARGO) $(E2E_PLUGINS) || fourth=$$?; \
	if [ "$$($(E2E_CODES) next $$fourth)" != 0 ]; then \
		echo "make e2e: plugins.sh — код $$fourth, conformance.sh, keyboard.sh, navigator.sh и settings.sh не запускаются" >&2; \
		code="$$($(E2E_CODES) combine $$first $$second $$third $$fourth)"; \
		echo "make e2e: single-instance.sh — код $$first, appkit.sh — код $$second, layout.sh — код $$third, plugins.sh — код $$fourth, итог $$code"; \
		exit $$code; \
	fi; \
	fifth=0; CARGO=$(CARGO) $(E2E_CONFORMANCE) || fifth=$$?; \
	if [ "$$($(E2E_CODES) next $$fifth)" != 0 ]; then \
		echo "make e2e: conformance.sh — код $$fifth, keyboard.sh, navigator.sh и settings.sh не запускаются" >&2; \
		code="$$($(E2E_CODES) combine $$first $$second $$third $$fourth $$fifth)"; \
		echo "make e2e: single-instance.sh — код $$first, appkit.sh — код $$second, layout.sh — код $$third, plugins.sh — код $$fourth, conformance.sh — код $$fifth, итог $$code"; \
		exit $$code; \
	fi; \
	sixth=0; CARGO=$(CARGO) $(E2E_KEYBOARD) || sixth=$$?; \
	if [ "$$($(E2E_CODES) next $$sixth)" != 0 ]; then \
		echo "make e2e: keyboard.sh — код $$sixth, navigator.sh и settings.sh не запускаются" >&2; \
		code="$$($(E2E_CODES) combine $$first $$second $$third $$fourth $$fifth $$sixth)"; \
		echo "make e2e: single-instance.sh — код $$first, appkit.sh — код $$second, layout.sh — код $$third, plugins.sh — код $$fourth, conformance.sh — код $$fifth, keyboard.sh — код $$sixth, итог $$code"; \
		exit $$code; \
	fi; \
	seventh=0; CARGO=$(CARGO) $(E2E_NAVIGATOR) || seventh=$$?; \
	if [ "$$($(E2E_CODES) next $$seventh)" != 0 ]; then \
		echo "make e2e: navigator.sh — код $$seventh, settings.sh не запускается" >&2; \
		code="$$($(E2E_CODES) combine $$first $$second $$third $$fourth $$fifth $$sixth $$seventh)"; \
		echo "make e2e: single-instance.sh — код $$first, appkit.sh — код $$second, layout.sh — код $$third, plugins.sh — код $$fourth, conformance.sh — код $$fifth, keyboard.sh — код $$sixth, navigator.sh — код $$seventh, итог $$code"; \
		exit $$code; \
	fi; \
	eighth=0; CARGO=$(CARGO) $(E2E_SETTINGS) || eighth=$$?; \
	code="$$($(E2E_CODES) combine $$first $$second $$third $$fourth $$fifth $$sixth $$seventh $$eighth)"; \
	echo "make e2e: single-instance.sh — код $$first, appkit.sh — код $$second, layout.sh — код $$third, plugins.sh — код $$fourth, conformance.sh — код $$fifth, keyboard.sh — код $$sixth, navigator.sh — код $$seventh, settings.sh — код $$eighth, итог $$code"; \
	exit $$code

# Калибровка допусков сверки (ADR-0037) вне check и CI: замер двух сторон на материалах conformance/calibration/
# и запись calibration.json. Сценарий сам собирает и проверяет бандл внутри этой блокировки, съём идёт под
# passports.lock. Запись уже есть — отказ: после состоявшейся калибровки повтор запрещён. Нужны идентичность
# Shellio Dev, открытый сеанс GUI, Screen Recording у терминала-предка, выключенные оконные менеджеры и экран с
# масштабом 2, где тон в допуске. Сырые данные — target/calibrate/<время>-<pid>/. Коды: 0 — записано, 1 — ошибка
# исполнения (в том числе контроли не разделены), 2 — неверный вызов.
locked-calibrate:
	CARGO=$(CARGO) scripts/conformance/calibrate.sh

# Отказы check-bundle.sh на копиях бандла; нужна настоящая идентичность, поэтому не в test-scripts.
locked-test-bundle:
	$(GHOSTTY_VENDOR) --verify
	$(TEST_BUNDLE)

test-scripts:
	scripts/ghostty/test-publish.sh
	scripts/signing/test-identity.sh
	scripts/clean/test-clean.sh

# Уборка target/ (ADR-0042) вне блокировки набора: AGE обязателен, <число>h или <число>d; DRY_RUN=1 только
# считает. clean-build удаляет под блокировками cargo (ADR-0044) и при занятых дольше CLEAN_LOCK_WAIT отказывает кодом 3.
# clean — обе уборки с одним AGE: сначала clean-runs, она работает и при идущей сборке.
clean: clean-runs clean-build

clean-build:
	scripts/clean/clean-build.sh $(if $(DRY_RUN),--dry-run) "$(AGE)"

clean-runs:
	scripts/clean/clean-runs.sh $(if $(DRY_RUN),--dry-run) "$(AGE)"

# Пробы фазы 0 (ADR-0034) идут вне check. SCENARIOS — имена сценариев через пробел, пусто — все;
# ARGS — флаги демонстрации.
# Проба P0.2 probe-appkit набор ghostty не читает и идёт без блокировки.
probe-appkit:
	CARGO=$(CARGO) $(PROBE_APPKIT) scenarios $(SCENARIOS)

probe-appkit-demo:
	CARGO=$(CARGO) $(PROBE_APPKIT) demo $(ARGS)

# Проба P0.3 probe-ghostty читает набор ghostty и держит блокировку весь рецепт, демонстрация — пока
# открыто её окно; отказ «набор ghostty занят» у другой цели в это время ожидаем (ADR-0034).
locked-probe-ghostty:
	CARGO=$(CARGO) $(PROBE_GHOSTTY) scenarios $(SCENARIOS)

locked-probe-ghostty-demo:
	CARGO=$(CARGO) $(PROBE_GHOSTTY) demo $(ARGS)

# Проба P0.4 probe-session headless: набор ghostty не читает и vendor/ghostty.lock не берёт. Наборы
# пробы zmx, zmx-prev и vt run.sh собирает или сверяет под их собственными блокировками <набор>.lock,
# занятая сразу даёт отказ. clippy и тесты с функцией vt идут здесь, а не в check (ADR-0034,
# «Уточнено в P0.4»; ADR-0035).
probe-session:
	CARGO=$(CARGO) $(PROBE_SESSION) scenarios $(SCENARIOS)

# Проба P0.4 в поверхности libghostty: читает набор ghostty и держит vendor/ghostty.lock весь рецепт,
# наборы пробы собирает или сверяет под их блокировками, как probe-session; clippy и тесты с функцией
# surface идут здесь (ADR-0034, ADR-0035).
locked-probe-session-surface:
	CARGO=$(CARGO) $(PROBE_SESSION) surface $(SCENARIOS)

# Проба P0.5 probe-update набор ghostty не читает и идёт без блокировки: run.sh собирает только её
# пакет, для сценариев не из стенда ещё поколения бандлов, подписанные Shellio Dev. Сценарий smoke
# проверяет разрешения Accessibility и Screen Recording терминала, из которого идёт make (ADR-0034).
probe-update:
	CARGO=$(CARGO) $(PROBE_UPDATE) scenarios $(SCENARIOS)

# Шаг выдачи TCC для владельца между запусками P0.5 (план, «Предусловия»): сброс разрешений
# SystemPolicyDocumentsFolder только идентификаторов пробы с журналом tccutil.log, затем бандл пробы
# («Разрешить») и контроль .denied («Не разрешать»), запись tcc-grant.json. В check и CI не входит.
probe-update-tcc-grant:
	CARGO=$(CARGO) $(PROBE_UPDATE) tcc-grant

# Проба P0.6 probe-diff набор ghostty не читает и идёт без блокировки vendor/ghostty.lock. VARIANTS
# («a b») и MODES («unified side») сужают оси сценариев вида, FIXTURES («added modified sparse wrap
# real threads») — ось фикстур сценариев open, open-warm, frames, anchor и pairs, пусто — все;
# FRAMES_PATH («none», «xctrace», «screencapturekit», пусто — none) — путь замера кадров frames,
# работает только none: остальные дают ошибку исполнения, ни один путь не откалиброван (ADR-0034).
probe-diff:
	CARGO=$(CARGO) VARIANTS="$(VARIANTS)" MODES="$(MODES)" FIXTURES="$(FIXTURES)" FRAMES_PATH="$(FRAMES_PATH)" $(PROBE_DIFF) scenarios $(SCENARIOS)

probe-diff-demo:
	CARGO=$(CARGO) $(PROBE_DIFF) demo $(ARGS)

# Проба P0.7 probe-review набор ghostty не читает и vendor/ghostty.lock не берёт. run.sh держит
# замерную блокировку measure.lock весь рецепт (срок захвата 5 минут, иначе код 4 «не начат»);
# снаружи цели lockf не оборачивается. HOSTS сужает столбцы, SERIES объединяет вызовы в серию.
# probe-review — столбец fake (forge-fake на loopback), probe-review-live — живые песочницы и
# локальный GitLab CE в docker (ADR-0034).
probe-review:
	CARGO=$(CARGO) HOSTS="$(HOSTS)" SERIES="$(SERIES)" $(PROBE_REVIEW) fake $(SCENARIOS)

probe-review-live:
	CARGO=$(CARGO) HOSTS="$(HOSTS)" SERIES="$(SERIES)" $(PROBE_REVIEW) live $(SCENARIOS)

# Проба P0.8 probe-resources headless, набор ghostty не читает и vendor/ghostty.lock не берёт. Замерные
# сценарии run.sh запускает под машинной замерной блокировкой measure.lock в SHELLIO_CACHE_DIR с
# проверкой фона, процесс без блокировки или тишины даёт код 3 «не начат». SCENARIOS и POINTS сужают
# оси, RUN продолжает прогон по его status (ADR-0034).
probe-resources:
	CARGO=$(CARGO) POINTS="$(POINTS)" RUN="$(RUN)" $(PROBE_RESOURCES) scenarios $(SCENARIOS)
