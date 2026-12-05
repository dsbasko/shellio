#!/usr/bin/env bash
# Сценарий make e2e «сверка с прототипом» (ADR-0037): пункты матрицы приёмки плана prototype-conformance на
# подписанном бандле и временном профиле.
#
#   conformance.sh [<бандл>]
#
# Бандл по умолчанию — target/bundle/shellio.app, его собирает и проверяет цель make e2e. shellioctl и оракул
# shellio-e2e-oracle сценарий собирает сам (release, --locked). Профиль — новый каталог /tmp/shellio-e2e.*.
# Подготовка — штатный CLI по файлу сцены conformance/scenes/p15.json: воркспейс, проект, рабочая область,
# panel open с зоной для каждой вкладки сцены, которой нет в раскладке по умолчанию, panel select активной вкладки
# каждой части и panel focus части с фокусом. Собранная раскладка сверяется со сценой по query.layout: порядок
# вкладок по плагинам, активная вкладка и фокус; расхождение — ошибка исполнения.
#
# Состояние реестра собирается из чистой сцены по своему рецепту conformance/recipes/<состояние>.json: размер окна
# рецепта задаёт служебная команда ui window size и проверяет ui.window, шаги выполняет штатный CLI
# (hide_zone и show_zone — layout hide|show, split — layout split --open, zoom — layout zoom, focus — panel focus,
# move — panel move, с new_part — panel move-part к последней части зоны с краем after, close_tab — panel close),
# постусловия рецепта сверяются с query.layout, а если шаги увели окно на Home (route tree — workspace_home), —
# с видом Home по ui.inspect на поколении ui.window. Левая зона сцены — колонка навигатора (часть 1) и части левой
# плитки (части 2 и дальше). Состояние с шагами или своим размером окна оставляет сцену изменённой: следующее
# состояние получает новый профиль и нового владельца.
#
# Шаги клавиатуры идут в порядке рецепта вместе с командами: key — аккорды записи keymap по одному через
# System Events (key code с модификаторами, владелец на переднем плане), после последнего аккорда шага — запись
# ui.receipts исполненного действия не дольше KEY_GRACE_MS; keymap — текст шага пишется в
# config/keymap.toml профиля и применяется командой keymap reload; focus_field — panel focus активной панели части,
# first_responder поля этой панели в ui.inspect, клавиша Tab — только если панель сама фокус полю не отдала; filter — ui filter с текстом шага; query — ui palette open --query с текстом шага у открытой палитры. Шаг, который
# продукт не исполнил (отказ команды, поле без фокуса), — fail пункта, а не пропуск.
#
# Шаги поверхности press_control, set_field и surface_key идут в каждой ячейке после её осей по порядку рецепта.
# surface_key — аккорды по одному через System Events тому, у кого ввод (наложению, захвату клавиш, полю), свидетель
# каждого — изменившееся чтение ui.overlay без pid и без ждущей записи; после Enter, который закрыл sheet записи или
# конфликта, — ещё баннер раздела и новая привязка в query.keymap. После снимка ячейки с surface_key наложение закрывает Escape,
# баннер раздела — его кнопка «Закрыть», keymap.toml возвращается к байтам до шагов с keymap reload, и сценарий ждёт
# прежних query.keymap (без version) и состава видимых узлов. Поле панели (ключ zone.*), в которое писал set_field,
# после снимка очищается, пока оно в фокусе, затем Escape возвращает Навигацию к списку; сценарий ждёт пустых полей
# без фокуса, режима navigation у прежней панели и прежнего состава видимых узлов.
#
# Шаги split_refused, open_menu и open_picker — нажатия в окне, а не команды: штатным CLI шаг только переводит
# фокус в свою часть, а само нажатие идёт через AX в каждой ячейке после её осей и до снимка. split_refused —
# AXPress «Разделить» строки вкладок части и сообщение строки статуса; open_menu — фоновый AXPress «Действия
# панели» и открытое меню «…» по ui.inspect; open_picker — AXPress «Разделить» и открытый выбор «Открыть в новой
# части». Меню и выбор после снимка ячейки закрывает Escape. Такой шаг в рецепте — последний.
#
# Состояния поверхности palette (реестр) судятся снимком композиции: палитра — отдельное окно, поэтому снимается
# область окна владельца screencapture -R (подкоманда оракула region), а не окно -l. Шаги key и query рецепта
# идут в каждой ячейке после её осей: сначала основа — два совпавших снимка области при закрытой палитре, затем
# шаги со свидетелем каждого — новой подписью ui.overlay (вид, запрос, категория, выбранная строка). Перед каждым
# снимком оракул pair сверяет пару окон со списком окон экрана (CGWindowListCopyWindowInfo через JXA): чужое окно
# любого уровня, кроме указателя мыши (screencapture без -C его не снимает),
# над областью или другой экран — ошибка исполнения, палитра позади владельца или не на экране — fail. Принятый
# conform снимок судит controls против основы (заливка плашки, тень вниз, фон за полем тени). После снимка
# палитру закрывает Escape, закрытие подтверждают ui.overlay и pair.
#
# Состояния which-key (WHICH_STATES) судятся снимком окна, как поверхность layout, но шаг key их рецепта — префикс:
# действия он не исполняет и записи ui.receipts не оставляет. Шаг идёт в каждой ячейке после её осей: до него
# ui.overlay без наложения и без which_key, после — which_key.prefix рецепта не дольше MIRROR_MS (свидетель шага).
# После снимка ui.overlay ещё показывает подсказку, иначе снимок не годится; затем Escape снимает префикс, и
# which_key из ui.overlay уходит.
#
# Шаг hints рецепта (состояния меток) тоже идёт в каждой ячейке после её осей: до него ui.overlay без наложения,
# затем клавиша f и знаки набора кодами через System Events, после каждой — ui.overlay с видом hints и набором до
# этой клавиши не дольше MIRROR_MS (свидетель шага). Состав меток по порядку (текст и ключ цели) сверяется с
# паспортом: текст — узлы hints.item.{n}, цель номера n — n-я цель композиции паспорта в порядке прототипа;
# расхождение — fail. После снимка ui.overlay ещё показывает метки с тем же набором, иначе снимок не годится;
# затем Escape закрывает метки, и вид из ui.overlay уходит.
#
# Состояния командной строки (CMDLINE_STATES) судятся снимком окна, шаг key их рецепта (клавиша :) идёт в каждой
# ячейке после её осей: до него ui.overlay без наложения, после — вид cmdline с пустым текстом не дольше MIRROR_MS
# (свидетель шага). После снимка ui.overlay ещё показывает строку с пустым текстом, иначе снимок не годится; затем
# Escape закрывает строку, и вид из ui.overlay уходит.
#
# Каталог прогона — target/e2e/conformance/<время>-<pid>/: result.json (пункт, обязательность, статус, причина,
# путь сырого вывода относительно каталога прогона), журнал сценария log и каталог каждого пункта. У пункта
# conform-<состояние> — подкаталог ячейки с паспортом, чтениями ui.inspect и ui.window, PNG и отчётом оракула.
# Пробы предусловий пишут в preconditions/, уборка — в cleanup/.
#
# Предусловия — как у plugins.sh, их отсутствие — ошибка исполнения «предусловие: …» до первого пункта: открытый
# сеанс GUI, разблокированный экран, запущенный Finder, бинарь бандла не запущен, запуск из процесса-потомка
# приложения терминала; у терминала-предка Screen Recording и Accessibility с Automation для System Events;
# латинский источник ввода; AeroSpace и другие оконные менеджеры выключены. Пункты conform-* судятся в окне
# размера рецепта (1180×720, если рецепт не задаёт своего) на экране с масштабом 2, иначе пункт — ошибка
# исполнения «условие пункта».
#
# Пункт conform-<состояние> судит четыре ячейки (светлая и тёмная тема, обычный и повышенный контраст): ячейку
# задают ui appearance и ui cell, сценарий ждёт оси в ui.window на новом поколении и снимает окно в режиме без
# маркера, пока оракул conform не примет пару снимков подряд. Код 0 во всех ячейках — pass, код 3 — fail с
# перечнем расхождений из отчёта, код 4 и код 1 оракула — ошибка исполнения пункта. Отказ продукта в шаге
# рецепта и невыполненное постусловие — fail с причиной: оракул такую ячейку не судит. Нажатие, после которого
# окно не показало ожидаемого (сообщения, меню, выбора), — тоже fail, остальные ячейки пункта не судятся. Без
# conformance/calibration/calibration.json (make calibrate) оракул не вызывается: пункты conform-* получают
# not_run «нет калибровки».
#
# Пункты conform-* и порядок состояний берутся из conformance/registry.toml: каждое состояние реестра —
# обязательный пункт. Итог каждой ячейки пункта (pass, fail или error) идёт в result.json полем cells; пункт
# без итога всех четырёх ячеек не pass, это проверяет и codes.sh check.
#
# Сигналы и уборка адресуют только PID, полученные через hello сокета прогона и сверенные с бинарём бандла
# прогона. Внешние условия опрашиваются с крайним сроком, фиксированных пауз вместо условия нет.
#
# Выход — после записи result.json и уборки: 0 — все обязательные пункты pass, 1 — ошибка исполнения, 3 — ошибки
# исполнения нет, но хотя бы один обязательный пункт не pass. Необязательные пункты на код не влияют.
set -Eeuo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
cargo="${CARGO:-$HOME/.cargo/bin/cargo}"
# Сцена предусловий и пунктов инструмента. Сцену состояния называет его рецепт (state_scene).
scene="$root/conformance/scenes/p15.json"
registry="$root/conformance/registry.toml"
calibration="$root/conformance/calibration/calibration.json"
passports="$root/conformance/passports"

FINDER_ID="com.apple.finder"
LSAPPINFO=/usr/bin/lsappinfo
SRGB_PROFILE="/System/Library/ColorSync/Profiles/sRGB Profile.icc"
# Оконные менеджеры, которые переставляют окна сами (P0.2).
WINDOW_MANAGERS=(AeroSpace yabai Amethyst)
LATIN_LAYOUTS=(com.apple.keylayout.ABC com.apple.keylayout.US com.apple.keylayout.British
  com.apple.keylayout.British-PC)

# Сроки в секундах и миллисекундах.
OWNER_START_S=20
EXIT_S=10
KILL_S=5
SECOND_LAUNCH_S=20
MIRROR_MS=3000
# Срок новой ячейки в ui.window (план, «Гонка ячейки»).
SETTLE_MS=3000
# Фоновый AXPress меню «…» ждёт закрытия меню: срок его выхода, секунды.
MENU_OSA_S=20
KEY_ESC=53
# Срок ожидания следа клавиши шага рецепта: записи кольца квитанций и фокуса в поле без Tab.
KEY_GRACE_MS=1000
POLL=0.1
# Срок ухода двух простых уведомлений сброса мира поверхности: PLAIN_TTL_MS (3,8 с) каждое и запас.
RESET_TOAST_MS=10000
CTL_TIMEOUT_MS=2000

# Окно, в котором сняты паспорта, и масштаб экрана, на котором судятся снимки.
WINDOW_W=1180
WINDOW_H=720
SCALE=2

# Ячейки: имя паспорта, выбор ui appearance, аргумент ui cell --contrast и значение оси контраста в ui.window.
CELLS=(
  "light-normal|light|normal|normal"
  "light-high|light|high|increased"
  "dark-normal|dark|normal|normal"
  "dark-high|dark|high|increased"
)

# Состояния реестра по порядку записи.
registry_states() {
  awk '
    /^\[/ { state = ($0 == "[[state]]") }
    state && $1 == "id" { v = $3; gsub(/"/, "", v); print v }
  ' "$registry"
}
# Поле записи состояния реестра: registry_field <состояние> <поле>.
registry_field() {
  awk -v want="$1" -v field="$2" '
    /^\[/ { state = ($0 == "[[state]]"); id = "" }
    state && $1 == "id" { id = $3; gsub(/"/, "", id) }
    state && id == want && $1 == field { v = $3; gsub(/"/, "", v); print v; exit }
  ' "$registry"
}
# Рецепт состояния — поле recipe его записи реестра, сцена состояния — поле scene рецепта.
state_recipe() {
  local name
  name="$(registry_field "$1" recipe)"
  [[ -n "$name" ]] || return 1
  printf '%s\n' "$root/conformance/recipes/$name.json"
}
state_scene() {
  local recipe name
  recipe="$(state_recipe "$1")" && name="$(jv "$recipe" scene)" && [[ -n "$name" ]] || return 1
  printf '%s\n' "$root/conformance/scenes/$name.json"
}
# Пункты матрицы: пункты инструмента и пункт conform-<состояние> на каждое состояние реестра. Состояние реестра
# обязательно: новое состояние получает пункт вместе с записью реестра, без правки этого списка.
STATES=()
while IFS= read -r state; do
  STATES+=("$state")
done < <(registry_states)
((${#STATES[@]})) || { echo "conformance.sh: в реестре $registry нет состояний" >&2; exit 1; }
ITEMS=(cell-override fonts-bundled ck-coverage)
for state in "${STATES[@]}"; do
  ITEMS+=("conform-$state")
done
ITEMS+=(voiceover-speech)
# Необязательные пункты: речь VoiceOver автоматика не наблюдает.
OPTIONAL=(voiceover-speech)
# Пункты палитры судит снимок композиции, пункты which-key — снимок окна после префикса, пункты меток — снимок
# окна после клавиши f и набора, пункт командной строки — снимок окна после клавиши :.
# Состояния, чей шаг key — префикс со свидетелем ui.overlay (which_key), а не действие с записью ui.receipts.
WHICH_STATES=(whichkey-leader whichkey-ctrlw)
# Состояния, чей шаг key открывает командную строку: свидетель — ui.overlay с видом cmdline в каждой ячейке.
CMDLINE_STATES=(cmdline)
# Плашка клавиши поиска: её шрифт судит пункт fonts-bundled.
KBD_CK="chrome.search.kbd"
MONO_FAMILY="JetBrains Mono"

REQUIRED=()
STATUS=()
REASON=()
# Итоги ячеек пункта conform-<состояние>: слова «ячейка=pass|fail|error» через пробел.
CELL_RESULTS=()
for i in "${!ITEMS[@]}"; do
  REQUIRED[i]=1
  for x in "${OPTIONAL[@]}"; do
    [[ "${ITEMS[i]}" != "$x" ]] || REQUIRED[i]=0
  done
  CELL_RESULTS[i]=""
  STATUS[i]=not_run
  REASON[i]="не выполнен: прогон остановлен раньше этого пункта"
done

bundle_arg=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    -*)
      echo "usage: $0 [<бандл>]" >&2
      exit 2
      ;;
    *)
      [[ -z "$bundle_arg" ]] || {
        echo "usage: $0 [<бандл>]" >&2
        exit 2
      }
      bundle_arg="$1"
      shift
      ;;
  esac
done

run="$root/target/e2e/conformance/$(date +%Y%m%d-%H%M%S)-$$"
mkdir -p "$run/preconditions"
for item in "${ITEMS[@]}"; do
  mkdir -p "$run/$item"
done
: >"$run/log"

error=""
err_at=""
# bash 3.2 после ошибки set -u отдаёт ловушке EXIT код 0: незаконченный прогон узнаётся по этому флагу.
completed=0
app=""
exe=""
ctl_bin=""
oracle_bin=""
terminal_pid=""
terminal_id=""
profiles=()
known_pids=()
open_jobs=()
bg_jobs=()
failures=()

# Значения, которые функции отдают через глобальные переменные: $(…) потерял бы known_pids.
HELLO_PID=""
OWNER_PID=""
NEW_PROFILE=""
WHY=""
GEN=""
REV=""
BUILT=""

profile=""
owner_pid=""
ws=""
wb=""
# Сцена владельца не менялась шагами рецепта и размером окна.
scene_clean=0
# Сцена, по которой собран живой владелец.
built_scene=""
# Размер окна состояния и род отказа подготовки состояния: fail — отказ продукта или постусловие, broken — ошибка
# исполнения.
STATE_W=""
STATE_H=""
STEP_KIND=""
# Нажатие состояния (последний шаг рецепта split_refused, open_menu или open_picker), описание строки вкладок его
# части и ключ кнопки меню «…» этой части; пусто — нажатия нет.
PRESS_OP=""
PRESS_STRIP=""
PRESS_MENU_CK=""
# Поверхность состояния по реестру и отложенные шаги открытия палитры (номер шага и строка плана по одной на строку).
STATE_SURFACE=""
PALETTE_STEPS=""
# Шаги press_control, set_field и surface_key состояния: «номер шага<TAB>press|field|key».
SURFACE_STEPS=""
# Шаги set_cause сцены владельца по порядку: «имя=0|1».
CAUSE_SET=()
bg_job=""
STATUS_TEXT=""

log() {
  printf '%s\n' "$*"
  printf '%s %s\n' "$(date +%H:%M:%S)" "$*" >>"$run/log"
}

add_error() {
  error="${error:+$error; }$1"
  log "ошибка исполнения: $1"
}

# Ошибка исполнения: сценарий не может судить о пунктах. Ловушка EXIT пишет result.json и убирает.
fatal() {
  add_error "$1"
  exit 1
}

on_signal() {
  # Повторный сигнал группе процессов не прерывает уборку: result.json и остановка владельцев идут до конца.
  trap '' INT TERM
  add_error "прерван сигналом $1"
  exit 1
}

now_ms() {
  /usr/bin/perl -MTime::HiRes=time -e 'printf "%d\n", time * 1000'
}

oneline() {
  [[ -f "$1" ]] || return 0
  tr '\n' ' ' <"$1" | cut -c 1-400
}

# Строка JSON: управляющие символы заменяются пробелом, обратная косая и кавычка экранируются.
json_string() {
  local text
  text="$(printf '%s' "$1" | LC_ALL=C tr '\001-\037' ' ')"
  text="${text//\\/\\\\}"
  text="${text//\"/\\\"}"
  printf '"%s"' "$text"
}

# Значение по пути в JSON-файле: ключи через точку, [N] — элемент массива, [ключ=значение] — первый элемент с
# таким полем, [#] — длина массива. Скаляр печатается как есть (true, false, null), объект и массив — JSON.
# Код 1 — пути нет, 2 — файл не JSON.
jv() {
  /usr/bin/perl -MJSON::PP -e '
    my ($file, $path) = @ARGV;
    open my $fh, "<", $file or exit 2;
    local $/;
    my $node = eval { JSON::PP->new->utf8->decode(<$fh>) };
    exit 2 if $@;
    while ($path =~ /([^.\[\]]+)|\[([^\]]*)\]/g) {
      my ($key, $sel) = ($1, $2);
      if (defined $key) {
        exit 1 unless ref $node eq "HASH" && exists $node->{$key};
        $node = $node->{$key};
      } elsif ($sel eq "#") {
        exit 1 unless ref $node eq "ARRAY";
        $node = scalar @$node;
      } elsif ($sel =~ /^\d+$/) {
        exit 1 unless ref $node eq "ARRAY" && $sel < @$node;
        $node = $node->[$sel];
      } elsif ($sel =~ /^([^=]+)=(.*)$/) {
        exit 1 unless ref $node eq "ARRAY";
        my ($field, $want) = ($1, $2);
        my ($hit) = grep { ref $_ eq "HASH" && defined $_->{$field} && $_->{$field} eq $want } @$node;
        exit 1 unless $hit;
        $node = $hit;
      } else {
        exit 1;
      }
    }
    binmode STDOUT, ":utf8";
    if (!defined $node) { print "null\n" }
    elsif (JSON::PP::is_bool($node)) { print $node ? "true\n" : "false\n" }
    elsif (ref $node) { print JSON::PP->new->canonical->encode($node), "\n" }
    else { print "$node\n" }
  ' "$1" "$2"
}

# Итог ячейки пункта conform-<состояние>: pass, fail или error. Попадает в result.json полем cells.
cell_result() {
  local item="$1" cell="$2" result="$3" i
  for i in "${!ITEMS[@]}"; do
    if [[ "${ITEMS[i]}" == "$item" ]]; then
      CELL_RESULTS[i]="${CELL_RESULTS[i]:+${CELL_RESULTS[i]} }$cell=$result"
      return 0
    fi
  done
  fatal "неизвестный пункт $item"
}

# Число ячеек пункта с итогом.
cells_judged() {
  local item="$1" i words
  for i in "${!ITEMS[@]}"; do
    if [[ "${ITEMS[i]}" == "$item" ]]; then
      read -r -a words <<<"${CELL_RESULTS[i]}"
      echo "${#words[@]}"
      return 0
    fi
  done
  echo 0
}

# Поле cells пункта: объект «ячейка: итог», пусто — поля нет.
cells_json() {
  local words word sep="" out=""
  read -r -a words <<<"$1"
  ((${#words[@]})) || return 0
  for word in "${words[@]}"; do
    out="$out$sep$(json_string "${word%%=*}"): $(json_string "${word#*=}")"
    sep=", "
  done
  printf ', "cells": {%s}' "$out"
}

record() {
  local item="$1" status="$2" reason="$3" i
  for i in "${!ITEMS[@]}"; do
    if [[ "${ITEMS[i]}" == "$item" ]]; then
      STATUS[i]="$status"
      REASON[i]="$reason"
      log "$item: $status — $reason"
      return 0
    fi
  done
  fatal "неизвестный пункт $item"
}

# Итог пункта по списку failures: пусто — pass с текстом $2.
conclude() {
  local item="$1" ok="$2" text="" x
  for x in ${failures[@]+"${failures[@]}"}; do
    text="${text:+$text; }$x"
  done
  if [[ -n "$text" ]]; then
    record "$item" fail "$text"
  else
    record "$item" pass "$ok"
  fi
}

verdict() {
  local i
  if [[ -n "$error" ]]; then
    echo 1
    return
  fi
  for i in "${!ITEMS[@]}"; do
    if ((REQUIRED[i])) && [[ "${STATUS[i]}" != pass ]]; then
      echo 3
      return
    fi
  done
  echo 0
}

write_result() {
  local code="$1" i sep="" required
  {
    printf '{\n'
    printf '  "scenario": "conformance",\n'
    printf '  "run_dir": %s,\n' "$(json_string "$run")"
    printf '  "bundle": %s,\n' "$(json_string "$app")"
    printf '  "exit": %d,\n' "$code"
    if [[ -n "$error" ]]; then
      printf '  "error": %s,\n' "$(json_string "$error")"
    else
      printf '  "error": null,\n'
    fi
    printf '  "items": [\n'
    for i in "${!ITEMS[@]}"; do
      required=false
      if ((REQUIRED[i])); then
        required=true
      fi
      printf '%s    {"item": %s, "required": %s, "status": %s, "reason": %s, "raw": %s%s}' "$sep" \
        "$(json_string "${ITEMS[i]}")" "$required" "$(json_string "${STATUS[i]}")" \
        "$(json_string "${REASON[i]}")" "$(json_string "${ITEMS[i]}")" "$(cells_json "${CELL_RESULTS[i]}")"
      sep=$',\n'
    done
    printf '\n  ]\n}\n'
  } >"$run/result.json.tmp"
  mv "$run/result.json.tmp" "$run/result.json"
}

alive() {
  local stat
  [[ -n "$1" ]] || return 1
  stat="$(ps -o stat= -p "$1" 2>/dev/null || true)"
  stat="${stat//[[:space:]]/}"
  [[ -n "$stat" && "$stat" != Z* ]]
}

comm_of() {
  [[ -n "$1" ]] || return 0
  ps -ww -p "$1" -o comm= 2>/dev/null || true
}

is_run_exe() {
  [[ -n "$1" && "$(comm_of "$1")" == "$exe" ]]
}

wait_gone() {
  local pid="$1" deadline
  deadline=$(($(now_ms) + $2 * 1000))
  while alive "$pid"; do
    (($(now_ms) < deadline)) || return 1
    sleep "$POLL"
  done
}

parent_of() {
  ps -o ppid= -p "$1" 2>/dev/null | tr -d '[:space:]' || true
}

# PID процессов с бинарём бандла прогона через пробел.
run_processes() {
  ps -ax -ww -o pid=,comm= | awk -v exe="$exe" '
    { pid = $1; line = $0; sub(/^ *[0-9]+ +/, "", line); if (line == exe) { printf "%s%s", sep, pid; sep = " " } }
  '
}

remember_pid() {
  local pid
  for pid in ${known_pids[@]+"${known_pids[@]}"}; do
    [[ "$pid" != "$1" ]] || return 0
  done
  known_pids+=("$1")
}

# SIGTERM, а без выхода в срок — SIGKILL; только процессу бандла прогона.
terminate() {
  local pid="$1"
  if ! is_run_exe "$pid"; then
    log "pid $pid — не бинарь бандла прогона: сигнал не отправлен"
    return 0
  fi
  log "SIGTERM pid $pid"
  kill -TERM "$pid" 2>/dev/null || true
  wait_gone "$pid" "$EXIT_S" && return 0
  log "pid $pid не вышел за $EXIT_S с после SIGTERM, SIGKILL"
  kill -KILL "$pid" 2>/dev/null || true
  wait_gone "$pid" "$KILL_S" || log "pid $pid не вышел и после SIGKILL"
}

new_profile() {
  NEW_PROFILE="$(mktemp -d /tmp/shellio-e2e.XXXXXX)" || fatal "временный профиль не создан"
  profiles+=("$NEW_PROFILE")
}

lock_held() {
  [[ -f "$1/shellio.lock" ]] || return 1
  ! /usr/bin/lockf -s -k -t 0 "$1/shellio.lock" true 2>/dev/null
}

ctl() {
  local state="$1" prefix="$2"
  shift 2
  env -u SHELLIO_SOCKET "SHELLIO_STATE_DIR=$state" "$ctl_bin" "$@" >"$prefix.stdout" 2>"$prefix.stderr"
}

# Чтение ui.<what> в <prefix>.stdout; код shellioctl.
ui_read() {
  ctl "$1" "$2" --json --timeout "$CTL_TIMEOUT_MS" ui "$3"
}

# Команда shellioctl с квитанцией ui.accepted; поколение — в GEN, иначе причина в WHY.
ui_cmd() {
  local state="$1" prefix="$2" code=0
  shift 2
  GEN=""
  WHY=""
  ctl "$state" "$prefix" --json --timeout "$CTL_TIMEOUT_MS" "$@" || code=$?
  if [[ $code -ne 0 ]]; then
    WHY="shellioctl $*: код $code: $(oneline "$prefix.stdout") $(oneline "$prefix.stderr")"
    return 1
  fi
  if ! GEN="$(jv "$prefix.stdout" ok.ui.accepted.generation)"; then
    WHY="shellioctl $*: нет квитанции ui.accepted: $(oneline "$prefix.stdout")"
    return 1
  fi
}

# hello по сокету профиля; PID — в HELLO_PID. Режим ready принимает только готового владельца, any — и уходящего.
hello() {
  local state="$1" prefix="$2" mode="${3:-ready}" pid owner
  HELLO_PID=""
  ctl "$state" "$prefix" --json --timeout "$CTL_TIMEOUT_MS" version || return 1
  pid="$(plutil -extract ok.hello.pid raw -o - "$prefix.stdout" 2>/dev/null)" || return 1
  owner="$(plutil -extract ok.hello.owner raw -o - "$prefix.stdout" 2>/dev/null)" || return 1
  [[ "$pid" =~ ^[0-9]+$ ]] || return 1
  [[ "$mode" == any || "$owner" == ready ]] || return 1
  HELLO_PID="$pid"
  remember_pid "$pid"
}

# hello с PID процесса бандла прогона; иначе причина в WHY.
verified_hello() {
  WHY=""
  if ! hello "$1" "$2"; then
    WHY="владелец не ответил на hello: $(oneline "$2.stdout") $(oneline "$2.stderr")"
    return 1
  fi
  if ! is_run_exe "$HELLO_PID"; then
    WHY="PID $HELLO_PID из hello — не бинарь бандла прогона: $(comm_of "$HELLO_PID")"
    return 1
  fi
}

wait_owner() {
  local state="$1" prefix="$2" deadline
  deadline=$(($(now_ms) + OWNER_START_S * 1000))
  while ! hello "$state" "$prefix"; do
    (($(now_ms) < deadline)) || return 1
    sleep "$POLL"
  done
}

# Владелец профиля через open -n с аргументами владельца; вывод — <dir>/owner.{stdout,stderr}. PID из hello — в
# OWNER_PID, иначе WHY.
launch_owner() {
  local state="$1" dir="$2" status=0 args=()
  shift 2
  if [[ $# -gt 0 ]]; then
    args=(--args "$@")
  fi
  OWNER_PID=""
  WHY=""
  : >"$dir/owner.stdout"
  : >"$dir/owner.stderr"
  open -n --env "SHELLIO_STATE_DIR=$state" --stdout "$dir/owner.stdout" --stderr "$dir/owner.stderr" "$app" \
    ${args[@]+"${args[@]}"} >"$dir/open.log" 2>&1 || status=$?
  if [[ $status -ne 0 ]]; then
    WHY="open -n завершился с кодом $status: $(oneline "$dir/open.log")"
    return 1
  fi
  if ! wait_owner "$state" "$dir/hello"; then
    WHY="владелец не ответил на hello за $OWNER_START_S с: $(oneline "$dir/hello.stdout") $(oneline "$dir/owner.stderr")"
    return 1
  fi
  if ! is_run_exe "$HELLO_PID"; then
    WHY="PID $HELLO_PID из hello — не бинарь бандла прогона: $(comm_of "$HELLO_PID")"
    return 1
  fi
  OWNER_PID="$HELLO_PID"
}

app_pid() {
  "$LSAPPINFO" info -only pid "$1" 2>/dev/null | grep -oE '"?pid"? ?= ?[0-9]+' | grep -oE '[0-9]+$' | head -n 1
}

front_pid() {
  local asn
  asn="$("$LSAPPINFO" front 2>/dev/null)" || return 0
  [[ -n "$asn" ]] || return 0
  app_pid "$asn" || true
}

finder_pid() {
  "$LSAPPINFO" info -only pid -app "$FINDER_ID" 2>/dev/null | grep -oE '"?pid"? ?= ?[0-9]+' |
    grep -oE '[0-9]+$' | head -n 1 || true
}

# Терминал-предок: первый предок процесса сценария по цепочке ppid, которого знает lsappinfo.
find_terminal() {
  local pid asn chain=""
  pid="$(parent_of $$)"
  while [[ "$pid" =~ ^[0-9]+$ ]] && ((pid > 1)); do
    chain="${chain:+$chain ← }$pid $(comm_of "$pid")"
    asn="$("$LSAPPINFO" find "pid=$pid" 2>/dev/null || true)"
    if [[ -n "$asn" ]]; then
      log "цепочка предков: $chain"
      terminal_pid="$pid"
      terminal_id="$("$LSAPPINFO" info -only bundleid "$asn" 2>/dev/null |
        sed -n 's/.*bundleID="\([^"]*\)".*/\1/p' | head -n 1 || true)"
      log "терминал-предок: pid $terminal_pid, ${terminal_id:-без идентификатора бандла}"
      return 0
    fi
    pid="$(parent_of "$pid")"
  done
  log "цепочка предков: $chain"
  fatal "предусловие: make e2e запущен не из приложения терминала (tmux, screen, ssh)"
}

build_bin() {
  local package="$1" target="$2" messages line
  BUILT=""
  messages="$(cd "$root" && "$cargo" build --release --locked -p "$package" --message-format=json-render-diagnostics)" ||
    fatal "cargo build -p $package завершился ошибкой"
  while IFS= read -r line; do
    [[ "$line" == *'"reason":"compiler-artifact"'* && "$line" != *'"executable":null'* ]] || continue
    [[ "$(plutil -extract target.name raw -o - - <<<"$line")" == "$target" ]] || continue
    [[ -z "$BUILT" ]] || fatal "Cargo сообщил больше одного бинаря $target"
    BUILT="$(plutil -extract executable raw -o - - <<<"$line")" || fatal "в сообщении Cargo о $target нет пути"
  done <<<"$messages"
  [[ -n "$BUILT" && -x "$BUILT" ]] || fatal "Cargo не сообщил о собранном бинаре $target"
}

stop_profile() {
  local state="$1" prefix deadline
  [[ -d "$state" ]] || return 0
  lock_held "$state" || return 0
  prefix="$run/cleanup/hello-$(basename "$state")"
  deadline=$(($(now_ms) + OWNER_START_S * 1000))
  while ! hello "$state" "$prefix" any; do
    lock_held "$state" || return 0
    if (($(now_ms) >= deadline)); then
      log "уборка: блокировку профиля $state держат, а hello нет — PID не сверить"
      return 0
    fi
    sleep "$POLL"
  done
  terminate "$HELLO_PID"
}

wait_jobs() {
  local deadline pid busy
  deadline=$(($(now_ms) + SECOND_LAUNCH_S * 1000))
  while :; do
    busy=""
    for pid in ${open_jobs[@]+"${open_jobs[@]}"} ${bg_jobs[@]+"${bg_jobs[@]}"}; do
      if alive "$pid"; then
        busy="$busy $pid"
      fi
    done
    [[ -n "$busy" ]] || break
    (($(now_ms) < deadline)) || break
    sleep "$POLL"
  done
  # Задание open или osascript — сам этот процесс, а не приложение: его завершение экземпляр не трогает.
  for pid in ${open_jobs[@]+"${open_jobs[@]}"} ${bg_jobs[@]+"${bg_jobs[@]}"}; do
    if alive "$pid"; then
      kill -TERM "$pid" 2>/dev/null || true
    fi
  done
  for pid in ${open_jobs[@]+"${open_jobs[@]}"} ${bg_jobs[@]+"${bg_jobs[@]}"}; do
    if ! alive "$pid"; then
      wait "$pid" 2>/dev/null || true
    fi
  done
}

cleanup() {
  local round state pid left
  mkdir -p "$run/cleanup"
  for round in 1 2; do
    for state in ${profiles[@]+"${profiles[@]}"}; do
      stop_profile "$state"
    done
    for pid in ${known_pids[@]+"${known_pids[@]}"}; do
      if alive "$pid"; then
        terminate "$pid"
      fi
    done
    log "уборка: круг $round, жду фоновые запуски"
    wait_jobs
  done
  for state in ${profiles[@]+"${profiles[@]}"}; do
    [[ -d "$state" ]] || continue
    if lock_held "$state"; then
      add_error "экземпляр прогона держит блокировку профиля $state, профиль оставлен"
    else
      rm -rf "$state"
    fi
  done
  if [[ -n "$exe" ]]; then
    left="$(run_processes)"
    [[ -z "$left" ]] || add_error "остались процессы бандла прогона: PID $left"
  fi
}

finish() {
  local status=$? code
  trap '' INT TERM
  trap - ERR
  # Без -u: ошибка set -u в ловушке EXIT у bash 3.2 тоже даёт код 0, минуя exit "$code".
  set +eu
  if [[ $completed -ne 1 && -z "$error" ]]; then
    add_error "сценарий остановился до конца: код $status${err_at:+, последний отказ команды в строке $err_at}"
  fi
  write_result "$(verdict)"
  cleanup
  code="$(verdict)"
  write_result "$code"
  log "итог: код $code, result.json — $run/result.json"
  exit "$code"
}

# Команда shellioctl с ответом ревизии; ревизия — в REV, иначе причина в WHY.
core_cmd() {
  local state="$1" prefix="$2" code=0
  shift 2
  REV=""
  WHY=""
  ctl "$state" "$prefix" --json --timeout "$CTL_TIMEOUT_MS" "$@" || code=$?
  if [[ $code -ne 0 ]]; then
    WHY="shellioctl $*: код $code: $(oneline "$prefix.stdout") $(oneline "$prefix.stderr")"
    return 1
  fi
  if ! REV="$(jv "$prefix.stdout" ok.revision)"; then
    WHY="shellioctl $*: нет ревизии в ответе: $(oneline "$prefix.stdout")"
    return 1
  fi
}

# ID объекта с полем title, равным title, в любом месте JSON-файла.
id_by_title() {
  /usr/bin/perl -COEA -Mutf8 -MJSON::PP -e '
    my ($file, $title) = @ARGV;
    open my $fh, "<", $file or exit 2;
    local $/;
    my $root = JSON::PP->new->utf8->decode(<$fh>);
    my @queue = ($root);
    while (@queue) {
      my $node = shift @queue;
      if (ref $node eq "HASH") {
        if (defined $node->{title} && !ref $node->{title} && $node->{title} eq $title && defined $node->{id}) {
          print "$node->{id}\n";
          exit 0;
        }
        push @queue, values %$node;
      } elsif (ref $node eq "ARRAY") {
        push @queue, @$node;
      }
    }
    exit 1;
  ' "$1" "$2"
}

# query.layout рабочей области wb профиля state в <prefix>.stdout.
layout_get() {
  ctl "$1" "$2" --json --timeout "$CTL_TIMEOUT_MS" layout get --workbench "$3" --all
}

# Опрос: ui.window показывает ревизию зеркала не меньше rev, query.layout отдаёт кадры. Ответы — <prefix>.window и
# <prefix>.layout; иначе WHY.
settle_layout() {
  local state="$1" prefix="$2" bench="$3" rev="$4" deadline seen
  WHY=""
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if ui_read "$state" "$prefix.window" window && layout_get "$state" "$prefix.layout" "$bench"; then
      seen="$(jv "$prefix.window.stdout" ok.ui.window.mirror_revision || echo 0)"
      if [[ "$seen" =~ ^[0-9]+$ ]] && ((seen >= rev)) &&
        [[ "$(jv "$prefix.layout.stdout" ok.value.frames || echo null)" != null ]]; then
        return 0
      fi
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс ui.window не показал ревизию $rev или query.layout без кадров: ревизия зеркала ${seen:-?}, $(oneline "$prefix.layout.stdout" | cut -c 1-200)"
      return 1
    fi
    sleep "$POLL"
  done
}

# Опрос окна на Home: ui.window показывает ревизию зеркала не меньше rev, ui.inspect прочитан на поколении не
# меньше поколения ui.window перед ним, постусловия рецепта по виду Home выполнены. Ответы — <prefix>.window,
# <prefix>.inspect и <prefix>.verify. К сроку MIRROR_MS невыполненные постусловия — STEP_KIND=fail, иначе
# ошибка исполнения; причина в WHY.
settle_home() {
  local prefix="$1" recipe="$2" rev="$3" deadline seen="" gen igen
  WHY=""
  rm -f "$prefix.verify"
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if ui_read "$profile" "$prefix.window" window; then
      seen="$(jv "$prefix.window.stdout" ok.ui.window.mirror_revision || echo 0)"
      gen="$(jv "$prefix.window.stdout" ok.ui.window.generation || echo 0)"
      if [[ "$seen" =~ ^[0-9]+$ && "$gen" =~ ^[0-9]+$ ]] && ((seen >= rev)) &&
        ui_read "$profile" "$prefix.inspect" inspect; then
        igen="$(jv "$prefix.inspect.stdout" ok.ui.inspect.generation || echo 0)"
        if [[ "$igen" =~ ^[0-9]+$ ]] && ((igen >= gen)); then
          recipe_plan home "$recipe" "$prefix.inspect.stdout" >"$prefix.verify" || {
            STEP_KIND=broken
            WHY="постусловия рецепта на Home не сверены"
            return 1
          }
          [[ -s "$prefix.verify" ]] || return 0
        fi
      fi
    fi
    if (($(now_ms) >= deadline)); then
      if [[ -s "$prefix.verify" ]]; then
        STEP_KIND=fail
        WHY="постусловие рецепта не выполнено: $(oneline "$prefix.verify")"
      else
        STEP_KIND=broken
        WHY="за $MIRROR_MS мс ui.window не показал ревизию $rev или ui.inspect не догнал поколение ui.window: ревизия зеркала ${seen:-?}"
      fi
      return 1
    fi
    sleep "$POLL"
  done
}

# ID объекта tree с названием title; чтение — <dir>/tree-<name>.stdout.
tree_id() {
  ctl "$profile" "$1/tree-$2" --json tree --all || return 1
  id_by_title "$1/tree-$2.stdout" "$3"
}

# Владелец профиля в обычном режиме; PID — в OWNER_PID, иначе ошибка исполнения.
launch_normal() {
  local state="$1" dir="$2"
  mkdir -p "$dir"
  launch_owner "$state" "$dir" || fatal "владелец профиля $state не поднят: $WHY"
}

# app quit и ожидание выхода PID владельца; иначе ошибка исполнения.
quit_owner() {
  local state="$1" dir="$2" pid="$3"
  ui_cmd "$state" "$dir/quit" app quit || core_cmd "$state" "$dir/quit" app quit || true
  wait_gone "$pid" "$EXIT_S" || fatal "владелец pid $pid не вышел за $EXIT_S с после app quit"
}

# Процесс pid на переднем плане: меню и клавиши идут ему; иначе WHY.
front_ok() {
  local pid="$1" dir="$2" deadline
  WHY=""
  osascript -l JavaScript -e "
    const se = Application('System Events');
    se.processes.whose({unixId: $pid})[0].frontmost = true;
    'ok'" >"$dir/front.stdout" 2>"$dir/front.stderr" || {
    WHY="владелец не выведен вперёд: $(oneline "$dir/front.stderr")"
    return 1
  }
  deadline=$(($(now_ms) + MIRROR_MS))
  until [[ "$(front_pid)" == "$pid" ]]; do
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс на переднем плане не владелец, а pid $(front_pid)"
      return 1
    fi
    sleep "$POLL"
  done
}

trap 'err_at=$LINENO' ERR
trap finish EXIT
trap 'on_signal SIGINT' INT
trap 'on_signal SIGTERM' TERM

# --- ячейка и снимок ---

# ui cell с аргументами; поколение ответа — в GEN, иначе причина в WHY. Ответ — <prefix>.stdout.
cell_cmd() {
  local state="$1" prefix="$2" code=0
  shift 2
  GEN=""
  WHY=""
  ctl "$state" "$prefix" --json --timeout "$CTL_TIMEOUT_MS" ui cell "$@" || code=$?
  if [[ $code -ne 0 ]]; then
    WHY="shellioctl ui cell $*: код $code: $(oneline "$prefix.stdout") $(oneline "$prefix.stderr")"
    return 1
  fi
  if ! GEN="$(jv "$prefix.stdout" ok.ui.cell.generation)"; then
    WHY="shellioctl ui cell $*: нет поколения в ответе: $(oneline "$prefix.stdout")"
    return 1
  fi
}

# Опрос ui.window: светлота и контраст равны ожидаемым на поколении не меньше gen; ответ — <prefix>.stdout,
# иначе WHY.
wait_cell() {
  local prefix="$1" lightness="$2" contrast="$3" gen="$4" deadline seen="" l="" c=""
  WHY=""
  deadline=$(($(now_ms) + SETTLE_MS))
  while :; do
    if ui_read "$profile" "$prefix" window; then
      seen="$(jv "$prefix.stdout" ok.ui.window.generation || echo 0)"
      l="$(jv "$prefix.stdout" ok.ui.window.lightness.value || echo ?)"
      c="$(jv "$prefix.stdout" ok.ui.window.contrast.value || echo ?)"
      if [[ "$l" == "$lightness" && "$c" == "$contrast" && "$seen" =~ ^[0-9]+$ ]] && ((seen >= gen)); then
        return 0
      fi
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $SETTLE_MS мс ui.window не показал ячейку $lightness, $contrast на поколении $gen: светлота $l, контраст $c, поколение ${seen:-?}"
      return 1
    fi
    sleep "$POLL"
  done
}

# Ячейка окна: ui appearance, затем ui cell --contrast, затем оси в ui.window на новом поколении; иначе WHY.
set_cell() {
  local dir="$1" lightness="$2" contrast_arg="$3" contrast="$4"
  ui_cmd "$profile" "$dir/appearance" ui appearance "$lightness" || return 1
  cell_cmd "$profile" "$dir/cell" --contrast "$contrast_arg" || return 1
  wait_cell "$dir/axes" "$lightness" "$contrast" "$GEN"
}

# Окно владельца — обычное окно W×H на экране с масштабом 2; иначе WHY.
window_ok() {
  local file="$1" WINDOW_W="$2" WINDOW_H="$3" w h scale
  w="$(jv "$file" ok.ui.window.frame.width || echo ?)"
  h="$(jv "$file" ok.ui.window.frame.height || echo ?)"
  scale="$(jv "$file" ok.ui.window.backing_scale_factor || echo ?)"
  WHY=""
  if [[ "$(jv "$file" ok.ui.window.mode || echo ?)" != normal ]]; then
    WHY="окно не в обычном режиме: $(jv "$file" ok.ui.window.mode || echo ?)"
  elif ! awk -v w="$w" -v h="$h" -v W="$WINDOW_W" -v H="$WINDOW_H" \
    'BEGIN { exit !(w - W <= 1 && W - w <= 1 && h - H <= 1 && H - h <= 1) }'; then
    WHY="окно ${w}×${h}, а не ${WINDOW_W}×${WINDOW_H}"
  elif ! awk -v s="$scale" -v S="$SCALE" 'BEGIN { exit !(s == S) }'; then
    WHY="окно на экране с масштабом $scale, а не $SCALE"
  fi
  [[ -z "$WHY" ]]
}

# Сверка паспорта состояния с окном в режиме без маркера: снимки повторяются, пока оракул conform не примет пару
# подряд (код 0 или 3) либо срок не истёк (код 4 с retry: false). Код оракула — в snap_code, причина — в
# snap_reason. Сырые файлы — <dir>/<N>.{window.stdout,inspect.stdout,png,report.json}, принятая пара — <dir>/report.json.
snap_code=""
snap_reason=""
conform_snapshot() {
  local state="$1" cell="$2" dir="$3" t0 n=0 number code prev="" elapsed cur
  snap_code=""
  snap_reason=""
  t0="$(now_ms)"
  while :; do
    n=$((n + 1))
    cur="$dir/$n"
    ui_read "$profile" "$cur.window" window || fatal "$state $cell: ui.window не прочитан: $(oneline "$cur.window.stdout")"
    ui_read "$profile" "$cur.inspect" inspect ||
      fatal "$state $cell: ui.inspect не прочитан: $(oneline "$cur.inspect.stdout")"
    number="$(jv "$cur.window.stdout" ok.ui.window.window_number)" || fatal "$state $cell: в ui.window нет window_number"
    # Первый снимок уводит указатель: следующий снимок пары подтверждает, что наведение снято.
    ((n > 1)) || park_pointer "$state $cell" "$cur" "$cur.window.stdout"
    /usr/sbin/screencapture -x -o -l "$number" "$cur.raw.png" >"$cur.capture.log" 2>&1 ||
      fatal "$state $cell: screencapture -l $number отказал: $(oneline "$cur.capture.log")"
    [[ -s "$cur.raw.png" ]] || fatal "$state $cell: screencapture -l $number не записал PNG"
    sips --matchTo "$SRGB_PROFILE" "$cur.raw.png" --out "$cur.png" >"$cur.sips.log" 2>&1 ||
      fatal "$state $cell: sips не перевёл PNG в sRGB: $(oneline "$cur.sips.log")"
    if [[ -n "$prev" ]]; then
      elapsed=$(($(now_ms) - t0))
      code=0
      "$oracle_bin" conform --passport "$passports/$state/$cell.json" --inspect "$cur.inspect.stdout" \
        --window "$cur.window.stdout" --png "$cur.png" --registry "$registry" --calibration "$calibration" \
        --previous-window "$prev.window.stdout" --previous-png "$prev.png" --elapsed-ms "$elapsed" \
        >"$cur.report.json" 2>"$cur.oracle.stderr" || code=$?
      case $code in
        0 | 3)
          snap_code=$code
          snap_reason="$(jv "$cur.report.json" reason || oneline "$cur.oracle.stderr")"
          cp "$cur.report.json" "$dir/report.json"
          log "$state $cell: код оракула $code за $n снимк., $snap_reason"
          return 0
          ;;
        4)
          if [[ "$(jv "$cur.report.json" retry || echo false)" != true ]]; then
            snap_code=4
            snap_reason="отрисовка не наблюдалась: $(oneline "$cur.oracle.stderr")"
            log "$state $cell: $snap_reason"
            return 0
          fi
          ;;
        *)
          snap_code=$code
          snap_reason="оракул — ошибка исполнения (код $code): $(oneline "$cur.oracle.stderr")"
          log "$state $cell: $snap_reason"
          return 0
          ;;
      esac
    fi
    prev="$cur"
  done
}

# Расхождения отчёта conform одной строкой: число и первые пять «ключ поле: ожидание против факта».
mismatches_of() {
  /usr/bin/perl -Mutf8 -MJSON::PP -e '
    my ($file) = @ARGV;
    open my $fh, "<", $file or exit 0;
    local $/;
    my $r = eval { JSON::PP->new->utf8->decode(<$fh>) } or exit 0;
    my @m = @{ $r->{mismatches} // [] };
    my @u = @{ $r->{unjudged} // [] };
    binmode STDOUT, ":utf8";
    my @head = map { "$_->{ck} $_->{field}: $_->{expected} против $_->{actual}" } @m[0 .. ($#m < 4 ? $#m : 4)];
    print "расхождений " . scalar(@m) . (@u ? ", полей без суждения " . scalar(@u) : "") .
      (@head ? ": " . join("; ", @head) : "") . ($#m > 4 ? "; …" : "") . "\n";
  ' "$1"
}

# --- сцена ---

# План сцены по файлу сцены и ответу query.layout. Режим opens печатает «зона плагин» для каждой вкладки сцены,
# которой в раскладке ещё нет, по порядку; check — строки «select <панель>» активной вкладки каждой части и
# «focus <панель>» части с фокусом; verify — расхождения раскладки со сценой, по одному на строку. Раскладка,
# которую сцена не продолжает (другой плагин на месте вкладки, лишняя вкладка или часть), — строка «error: …».
scene_plan() {
  /usr/bin/perl -Mutf8 -MJSON::PP -e '
    my ($mode, $scene_file, $layout_file) = @ARGV;
    sub load { open my $fh, "<", $_[0] or die "$_[0]: $!\n"; local $/; JSON::PP->new->utf8->decode(<$fh>) }
    my $scene = load($scene_file);
    my $value = load($layout_file)->{ok}{value};
    my $layout = $value->{layout};
    my %plugin = map { $_->{id} => $_->{plugin} } @{ $value->{panels} };
    binmode STDOUT, ":utf8";
    my @out;
    my $focus = $scene->{focus};
    for my $zone (@{ $scene->{zones} }) {
      my $name = $zone->{zone};
      my @want = @{ $zone->{parts} };
      # Левая зона сцены с одним навигатором — колонка навигатора продукта, а не часть левой плитки.
      if ($name eq "left" && @want == 1 && @{ $want[0]{tabs} } == 1 && $want[0]{tabs}[0]{plugin} eq "navigator") {
        my $nav = $layout->{navigator};
        push @out, "error: в раскладке нет навигатора" unless defined $nav && ($plugin{$nav} // "") eq "navigator";
        push @out, "error: левая плитка не пуста" if @{ $layout->{zones}{left}{parts} };
        push @out, "focus $nav" if $mode eq "check" && defined $nav && $focus->{zone} eq "left";
        if ($mode eq "verify" && $focus->{zone} eq "left" && ($layout->{focus}[-1] // "") ne ($nav // "")) {
          push @out, "фокус не в колонке навигатора";
        }
        next;
      }
      my @have = @{ $layout->{zones}{$name}{parts} };
      push @out, "error: в зоне $name частей " . scalar(@have) . ", в сцене " . scalar(@want) if @have > @want;
      push @out, "error: сцена делит зону $name на части: деление — шаг рецепта" if @want > 1;
      for my $p (0 .. $#want) {
        my @tabs = @{ $want[$p]{tabs} };
        my @ids = $p <= $#have ? @{ $have[$p]{tabs} } : ();
        push @out, "error: в части " . ($p + 1) . " зоны $name вкладок " . scalar(@ids) . ", в сцене " . scalar(@tabs)
          if @ids > @tabs;
        my $active = 0;
        for my $t (0 .. $#tabs) {
          $active = $t if $tabs[$t]{active};
          if ($t <= $#ids) {
            my $is = $plugin{ $ids[$t] } // "?";
            push @out, ($mode eq "verify" ? "" : "error: ") .
              "вкладка " . ($t + 1) . " части " . ($p + 1) . " зоны $name — $is, в сцене $tabs[$t]{plugin}"
              if $is ne $tabs[$t]{plugin};
          } elsif ($mode eq "opens") {
            push @out, "$name $tabs[$t]{plugin}";
          } else {
            push @out, ($mode eq "verify" ? "" : "error: ") .
              "нет вкладки " . ($t + 1) . " части " . ($p + 1) . " зоны $name ($tabs[$t]{plugin})";
          }
        }
        next if $active > $#ids;
        my $here = $focus->{zone} eq $name && $focus->{part} == $p + 1;
        if ($mode eq "check") {
          push @out, "select $ids[$active]";
          push @out, "focus $ids[$active]" if $here;
        } elsif ($mode eq "verify") {
          push @out, "активная вкладка части " . ($p + 1) . " зоны $name — " . ($have[$p]{active} + 1) .
            ", в сцене " . ($active + 1) if $have[$p]{active} != $active;
          push @out, "фокус не в части " . ($p + 1) . " зоны $name"
            if $here && ($layout->{focus}[-1] // "") ne $ids[$active];
        }
      }
    }
    # Команда focus идёт последней: select другой части фокус не возвращает.
    print "$_\n" for (grep { !/^focus / } @out), (grep { /^focus / } @out);
  ' "$1" "$scene" "$2"
}

# План мира сцены с записями проектов. records <сцена> — 1, если мир называет проекты, маршрут на проект или
# больше одного воркспейса; dirs — строки «base <каталог сцены>» и «repo <папка>» корней и фикстур; fixture
# <сцена> - <имя> — каталог фикстуры; sql — правки last_opened_at по смещениям сцены от текущего времени.
# Режимы с чтением tree --all: start — «rename <id> <название>» первого воркспейса профиля и «new <название>»
# остальных; add — вызовы project add по воркспейсам; shape — project hide, project remove и workbench new;
# route — строки «ws <id>», «project <id>», «wb <id>» маршрута; id <сцена> <tree> project|workspace <имя> — id
# записи; verify — расхождения tree с миром по одному на строку. Поля строк делит табуляция. Отказ — «error: …».
world_plan() {
  /usr/bin/perl -Mutf8 -MJSON::PP -e '
    my ($mode, $scene_file, $tree_file, @rest) = @ARGV;
    sub load { open my $fh, "<", $_[0] or die "$_[0]: $!\n"; local $/; JSON::PP->new->utf8->decode(<$fh>) }
    binmode STDOUT, ":utf8";
    utf8::decode($_) for @rest;
    my $world = load($scene_file)->{world} // {};
    my @spaces = @{ $world->{workspaces} // [] };
    if ($mode eq "records") {
      my $records = grep { @{ $_->{projects} // [] } } @spaces;
      print(($records || @spaces > 1 || defined $world->{route}{project}) ? "1\n" : "0\n");
      exit 0;
    }
    sub fail { print "error: $_[0]\n"; exit 0 }
    my $roots = $world->{roots} // "";
    (my $base = $roots) =~ s{/[^/]+$}{};
    # Каталог сцены стирается перед сборкой: годится только свой каталог в /private/tmp.
    fail("каталог сцены «$base» не лежит в /private/tmp/shellio-conformance-*")
      unless $base =~ m{^/private/tmp/shellio-conformance-[A-Za-z0-9_-]+$} && $roots =~ m{^\Q$base\E/[A-Za-z0-9_-]+$};
    if ($mode eq "dirs") {
      print "base\t$base\n";
      for my $w (@spaces) { print "repo\t$roots/$_->{name}\n" for @{ $w->{projects} // [] } }
      for my $f (@{ $world->{fixtures} // [] }) {
        print "repo\t$base/$f->{name}/" . sprintf("%s-%03d", $f->{prefix}, $_) . "\n" for 1 .. $f->{count};
      }
      exit 0;
    }
    if ($mode eq "fixture") {
      my ($f) = grep { $_->{name} eq $rest[0] } @{ $world->{fixtures} // [] };
      fail("в сцене нет фикстуры $rest[0]") unless $f;
      print "$base/$f->{name}\n";
      exit 0;
    }
    if ($mode eq "sql") {
      my $now = time * 1000;
      for my $w (@spaces) {
        for my $p (@{ $w->{projects} // [] }) {
          my ($ws, $name) = map { (my $v = $_) =~ s/\x27/\x27\x27/g; $v } $w->{name}, $p->{name};
          my $at = defined $p->{opened_ago_s} ? $now - 1000 * $p->{opened_ago_s} : "NULL";
          print "UPDATE projects SET last_opened_at = $at WHERE title = \x27$name\x27 " .
            "AND workspace_id IN (SELECT id FROM workspaces WHERE title = \x27$ws\x27);\n";
        }
      }
      exit 0;
    }
    my $tree = load($tree_file)->{ok}{value};
    my @have = @{ $tree->{workspaces} // [] };
    if ($mode eq "start") {
      fail("в новом профиле воркспейсов " . scalar(@have) . ", а не один") unless @have == 1;
      print "rename\t$have[0]{id}\t$spaces[0]{name}\n";
      print "new\t$spaces[$_]{name}\n" for 1 .. $#spaces;
      exit 0;
    }
    my %ws = map { $_->{title} => $_ } @have;
    # Файл causes set: причины сцены, стоящие с начала или поставленные шагом; «имя=0|1» — шаги по порядку.
    if ($mode eq "causes") {
      my %set = map { /^(.*)=([01])$/ ? ($1 => $2) : () } @rest;
      my @out;
      for my $c (@{ $world->{causes} // [] }) {
        next unless $set{ $c->{name} } // ($c->{on} ? 1 : 0);
        my @ids;
        for my $name ($c->{project}, @{ $c->{related} // [] }) {
          my ($p) = map { grep { $_->{title} eq $name } @{ $_->{projects} // [] } } @have;
          fail("в tree нет проекта «$name» причины «$c->{name}»") unless $p;
          push @ids, $p->{id};
        }
        my $project = shift @ids;
        push @out, { id => $c->{name}, kind => $c->{kind}, project => $project, title => $c->{title} // $c->{name},
          related => \@ids };
      }
      print JSON::PP->new->canonical->encode({ causes => \@out }), "\n";
      exit 0;
    }
    # Проект воркспейса tree по корню сцены: названия областей и проектов разных воркспейсов могут совпадать.
    sub project_of {
      my ($space, $name) = @_;
      my ($p) = grep { grep { $_->{path} eq "$roots/$name" } @{ $_->{roots} // [] } } @{ $space->{projects} // [] };
      return $p;
    }
    if ($mode eq "id") {
      my ($kind, $name) = @rest;
      if ($kind eq "workspace") {
        fail("в tree нет воркспейса «$name»") unless $ws{$name};
        print "$ws{$name}{id}\n";
        exit 0;
      }
      for my $space (@have) {
        my ($p) = grep { $_->{title} eq $name } @{ $space->{projects} // [] };
        if ($p) { print "$p->{id}\n"; exit 0 }
      }
      fail("в tree нет проекта «$name»");
    }
    my @out;
    for my $w (@spaces) {
      my $space = $ws{ $w->{name} } or fail("в tree нет воркспейса «$w->{name}»");
      my @projects = @{ $w->{projects} // [] };
      if ($mode eq "add") {
        push @out, join("\t", "project", "add", (map { "$roots/$_->{name}" } @projects), "--workspace", $space->{id})
          if @projects;
        next;
      }
      my (@hide, @remove);
      for my $p (@projects) {
        my $got = project_of($space, $p->{name});
        if ($mode eq "shape") {
          fail("в tree нет проекта $p->{name} воркспейса «$w->{name}»") unless $got;
          # project add ставит проект в список, а project restore возвращает убранный туда, где он стоял:
          # убранный проект вне списка сцены скрывается до project remove.
          push @hide, $got->{id} unless $p->{listed};
          push @remove, $got->{id} if $p->{removed};
          push @out, join("\t", "workbench", "new", "--target", $got->{id}, $_, "--workspace", $space->{id})
            for @{ $p->{workbenches} // [] };
        } elsif ($mode eq "route") {
          my $r = $world->{route};
          next unless $r->{workspace} eq $w->{name} && defined $r->{project} && $r->{project} eq $p->{name};
          fail("в tree нет проекта маршрута $p->{name}") unless $got;
          my ($b) = grep { $_->{title} eq $r->{workbench} } @{ $got->{workbenches} // [] };
          fail("в tree нет рабочей области маршрута $r->{workbench}") unless $b;
          push @out, "project\t$got->{id}", "wb\t$b->{id}";
        } elsif ($mode eq "verify") {
          # Убранный проект tree может не показывать: судится только то, что его нет в списке.
          if (!$got) { push @out, "нет проекта $p->{name} воркспейса «$w->{name}»" unless $p->{removed}; next }
          push @out, "проект $p->{name} назван «$got->{title}»" if $got->{title} ne $p->{name};
          my $listed = defined $got->{list_position} ? 1 : 0;
          push @out, "проект $p->{name}: в списке — $listed, в сцене — " . ($p->{listed} ? 1 : 0)
            if $listed != ($p->{listed} && !$p->{removed} ? 1 : 0);
          my $is = join(", ", map { $_->{title} } @{ $got->{workbenches} // [] });
          my $exp = join(", ", @{ $p->{workbenches} // [] });
          push @out, "области проекта $p->{name} — $is, в сцене — $exp" if $is ne $exp;
          my $at = $got->{last_opened_at};
          if (defined $p->{opened_ago_s}) {
            my $want = time * 1000 - 1000 * $p->{opened_ago_s};
            push @out, "время открытия проекта $p->{name} — " . ($at // "null") . ", в сцене — около $want"
              unless defined $at && abs($at - $want) < 600_000;
          } elsif (defined $at) {
            push @out, "проект $p->{name} открывался ($at), в сцене — нет";
          }
        }
      }
      if ($mode eq "shape") {
        push @out, join("\t", "project", "hide", @hide, "--workspace", $space->{id}) if @hide;
        push @out, join("\t", "project", "remove", @remove, "--workspace", $space->{id}) if @remove;
      } elsif ($mode eq "route") {
        unshift @out, "ws\t$space->{id}" if $world->{route}{workspace} eq $w->{name};
      } elsif ($mode eq "verify") {
        my @order = map { $_->{title} }
          sort { $a->{list_position} <=> $b->{list_position} } grep { defined $_->{list_position} } @{ $space->{projects} // [] };
        my @want = map { $_->{name} } grep { $_->{listed} && !$_->{removed} } @projects;
        push @out, "список воркспейса «$w->{name}» — @order, в сцене — @want" if "@order" ne "@want";
        my $extra = grep { !$_->{removed} } @projects;
        my $live = grep { !defined $_->{removed_at} } @{ $space->{projects} // [] };
        push @out, "проектов воркспейса «$w->{name}» в tree больше, чем в сцене: $live против $extra"
          if $live > @projects;
      }
    }
    if ($mode eq "verify") {
      my $is = join(", ", map { $_->{title} } @have);
      my $exp = join(", ", map { $_->{name} } @spaces);
      push @out, "воркспейсы — $is, в сцене — $exp" if $is ne $exp;
      my $active = $ws{ $world->{route}{workspace} };
      push @out, "активный воркспейс не «$world->{route}{workspace}»"
        unless $active && ($tree->{active_workspace} // "") eq $active->{id};
    }
    print "$_\n" for @out;
  ' "$@"
}

# Вызовы плана мира по одному на строку (поля делит табуляция) штатным CLI; чтения — <dir>/<имя>-<n>.
world_calls() {
  local dir="$1" name="$2" plan="$3" n=0 line
  local -a args
  while IFS= read -r line; do
    [[ "$line" != error:* ]] || fatal "подготовка: мир сцены: ${line#error: }"
    n=$((n + 1))
    IFS=$'\t' read -r -a args <<<"$line"
    core_cmd "$profile" "$dir/$name-$n" "${args[@]}" || fatal "подготовка: $WHY"
  done <"$plan"
}

# Мир сцены с записями проектов штатным CLI: каталог корней и фикстур, воркспейсы, проекты, список, убранные,
# рабочие области и маршрут. Воркспейс и рабочая область маршрута — в ws и wb, без области маршрута wb пуст.
build_world() {
  local dir="$1" kind path line verb id title
  [[ -x /usr/bin/sqlite3 ]] || fatal "нет /usr/bin/sqlite3"
  world_plan dirs "$scene" - >"$dir/world.dirs" || fatal "подготовка: план каталога сцены не построен"
  while IFS=$'\t' read -r kind path; do
    [[ "$kind" != error:* ]] || fatal "подготовка: мир сцены: ${kind#error: }"
    case "$kind" in
      base)
        [[ "$path" == /private/tmp/shellio-conformance-* && "$path" != *..* ]] ||
          fatal "подготовка: каталог сцены $path не стирается"
        rm -rf "$path"
        mkdir -p "$path"
        ;;
      repo)
        git init -q "$path" >>"$dir/world.git.log" 2>&1 || fatal "подготовка: git init $path: $(oneline "$dir/world.git.log")"
        ;;
    esac
  done <"$dir/world.dirs"
  ctl "$profile" "$dir/tree-start" --json tree --all || fatal "подготовка: tree не прочитан"
  world_plan start "$scene" "$dir/tree-start.stdout" >"$dir/world.start" || fatal "подготовка: план воркспейсов не построен"
  while IFS=$'\t' read -r verb id title; do
    [[ "$verb" != error:* ]] || fatal "подготовка: мир сцены: ${verb#error: }"
    if [[ "$verb" == rename ]]; then
      core_cmd "$profile" "$dir/ws-rename" workspace rename --target "$id" "$title" --all || fatal "подготовка: $WHY"
    else
      core_cmd "$profile" "$dir/ws-new-$id" workspace new "$id" --all || fatal "подготовка: $WHY"
    fi
  done <"$dir/world.start"
  ctl "$profile" "$dir/tree-ws" --json tree --all || fatal "подготовка: tree не прочитан"
  world_plan add "$scene" "$dir/tree-ws.stdout" >"$dir/world.add" || fatal "подготовка: план проектов не построен"
  world_calls "$dir" world-add "$dir/world.add"
  ctl "$profile" "$dir/tree-add" --json tree --all || fatal "подготовка: tree не прочитан"
  world_plan shape "$scene" "$dir/tree-add.stdout" >"$dir/world.shape" || fatal "подготовка: план списка не построен"
  world_calls "$dir" world-shape "$dir/world.shape"
  ctl "$profile" "$dir/tree-shape" --json tree --all || fatal "подготовка: tree не прочитан"
  world_plan route "$scene" "$dir/tree-shape.stdout" >"$dir/world.route" || fatal "подготовка: маршрут не построен"
  ws=""
  wb=""
  while IFS=$'\t' read -r kind id; do
    [[ "$kind" != error:* ]] || fatal "подготовка: мир сцены: ${kind#error: }"
    case "$kind" in
      ws) ws="$id" ;;
      wb) wb="$id" ;;
    esac
  done <"$dir/world.route"
  [[ -n "$ws" ]] || fatal "подготовка: воркспейс маршрута сцены не найден в tree"
  if [[ -n "$wb" ]]; then
    core_cmd "$profile" "$dir/open" workbench open --target "$wb" --workspace "$ws" || fatal "подготовка: $WHY"
  else
    core_cmd "$profile" "$dir/open" workspace focus --target "$ws" --all || fatal "подготовка: $WHY"
  fi
}

# Время открытия проектов мира: смещения сцены пишутся в state.db остановленного владельца, причины, стоящие с
# начала сцены, — в фикстуру профиля fixtures/causes.json с id из tree, тот же профиль запускается снова, мир
# сверяется с tree --all, причины — с causes --all.
stamp_world() {
  local dir="$1" ids
  mkdir -p "$dir/stamp"
  ctl "$profile" "$dir/tree-causes" --json tree --all || fatal "подготовка: tree не прочитан"
  world_plan causes "$scene" "$dir/tree-causes.stdout" >"$dir/world.causes.json" ||
    fatal "подготовка: фикстура причин не построена"
  [[ "$(head -c 6 "$dir/world.causes.json")" != error: ]] ||
    fatal "подготовка: фикстура причин: $(oneline "$dir/world.causes.json")"
  ids="$(world_causes_ids "$dir/world.causes.json")" || fatal "подготовка: фикстура причин не прочитана"
  quit_owner "$profile" "$dir/stamp" "$owner_pid"
  owner_pid=""
  world_plan sql "$scene" - >"$dir/world.sql" || fatal "подготовка: правки времени открытия не построены"
  /usr/bin/sqlite3 "$profile/state.db" <"$dir/world.sql" >"$dir/world.sqlite.log" 2>&1 ||
    fatal "подготовка: sqlite3 не записал время открытия: $(oneline "$dir/world.sqlite.log")"
  if [[ -n "$ids" ]]; then
    mkdir -p "$profile/fixtures"
    cp "$dir/world.causes.json" "$profile/fixtures/causes.json"
  fi
  launch_normal "$profile" "$dir/stamp"
  owner_pid="$OWNER_PID"
  if [[ -n "$wb" ]]; then
    settle_layout "$profile" "$dir/stamp" "$wb" 0 || fatal "подготовка: $WHY"
  fi
  ctl "$profile" "$dir/tree-world" --json tree --all || fatal "подготовка: tree не прочитан"
  world_plan verify "$scene" "$dir/tree-world.stdout" >"$dir/world.verify" || fatal "подготовка: мир сцены не сверен"
  [[ ! -s "$dir/world.verify" ]] || fatal "подготовка: мир расходится со сценой: $(oneline "$dir/world.verify")"
  [[ -n "$ids" ]] || return 0
  # Наблюдаемая причина до снимка: владелец прочитал фикстуру при запуске.
  ctl "$profile" "$dir/causes-world" --json --timeout "$CTL_TIMEOUT_MS" causes --all ||
    fatal "подготовка: causes --all: $(oneline "$dir/causes-world.stdout") $(oneline "$dir/causes-world.stderr")"
  world_causes_seen "$dir/causes-world.stdout" $ids >"$dir/world.causes.verify" ||
    fatal "подготовка: ответ causes --all не прочитан"
  [[ ! -s "$dir/world.causes.verify" ]] ||
    fatal "подготовка: причины сцены не стоят у владельца: $(oneline "$dir/world.causes.verify")"
}

# Id причин файла фикстуры через пробел.
world_causes_ids() {
  /usr/bin/perl -MJSON::PP -e 'open my $fh, "<", $ARGV[0] or exit 1; local $/;
    my $v = JSON::PP->new->utf8->decode(<$fh>); print join(" ", map { $_->{id} } @{ $v->{causes} // [] })' "$1"
}

# Id причин, которых нет в ответе causes --all, по строке на каждую.
world_causes_seen() {
  /usr/bin/perl -MJSON::PP -e 'my ($file, @ids) = @ARGV; open my $fh, "<", $file or exit 1; local $/;
    my $v = JSON::PP->new->utf8->decode(<$fh>); my $value = $v->{ok}{value} // exit 1;
    my %seen = map { $_->{id} => 1 } @{ ref $value eq "ARRAY" ? $value : $value->{causes} // [] };
    print "$_\n" for grep { !$seen{$_} } @ids' "$@"
}

prepare() {
  local left
  app="${bundle_arg:-$root/target/bundle/shellio.app}"
  [[ -d "$app" ]] || fatal "нет бандла $app: соберите его через make bundle"
  app="$(cd "$app" && pwd -P)"
  exe="$app/Contents/MacOS/shellio"
  [[ -x "$exe" ]] || fatal "в бандле нет исполняемого $exe"
  [[ -x "$LSAPPINFO" ]] || fatal "нет $LSAPPINFO"
  /usr/bin/perl -MJSON::PP -e 1 2>/dev/null || fatal "нет модуля JSON::PP системного perl"
  for left in "$scene" "$registry"; do
    [[ -f "$left" ]] || fatal "нет файла $left"
  done
  left="$(run_processes)"
  [[ -z "$left" ]] || fatal "предусловие: бинарь бандла прогона уже запущен (PID $left), завершите его"
  [[ -n "$(finder_pid)" ]] || fatal "предусловие: Finder не запущен"
  find_terminal
  build_bin shellioctl shellioctl
  ctl_bin="$BUILT"
  build_bin shellio-e2e shellio-e2e-oracle
  oracle_bin="$BUILT"
  log "каталог прогона: $run"
  log "бандл: $app, shellioctl: $ctl_bin, оракул: $oracle_bin"
}

# Пробы предусловий до владельца: оконные менеджеры, источник ввода, Screen Recording.
preconditions() {
  local dir="$run/preconditions" name layout ok preflight pid
  for name in "${WINDOW_MANAGERS[@]}"; do
    pid="$(pgrep -x "$name" | head -n 1 || true)"
    [[ -z "$pid" ]] ||
      fatal "предусловие: запущен оконный менеджер $name (pid $pid), он переставляет окна: выключите его на время прогона"
  done
  layout="$(defaults read com.apple.HIToolbox AppleCurrentKeyboardLayoutInputSourceID 2>/dev/null || true)"
  ok=0
  for name in "${LATIN_LAYOUTS[@]}"; do
    [[ "$layout" != "$name" ]] || ok=1
  done
  ((ok)) || fatal "предусловие: источник ввода ${layout:-не прочитан}, нужен латинский (ABC, US или British): keystroke набирает текст по раскладке"
  log "источник ввода: $layout"
  preflight="$(osascript -l JavaScript -e 'ObjC.import("CoreGraphics"); ObjC.bindFunction("CGPreflightScreenCaptureAccess", ["bool", []]); String($.CGPreflightScreenCaptureAccess())' 2>"$dir/preflight.stderr" || true)"
  [[ "$preflight" == true ]] ||
    fatal "предусловие: нет Screen Recording у терминала-предка ${terminal_id:-pid $terminal_pid}: CGPreflightScreenCaptureAccess — ${preflight:-ошибка $(oneline "$dir/preflight.stderr")}"
}

# Новый профиль и владелец со сценой, собранной штатным CLI по файлу сцены. С probe=1 — ещё пробы Automation,
# Accessibility и снимка на окне владельца.
build_scene() {
  local dir="$1" probe="${2:-0}" project dir1 title zone plugin verb panel n=0 name number records
  mkdir -p "$dir"
  log "== профиль по сцене $scene"
  new_profile
  profile="$NEW_PROFILE"
  launch_normal "$profile" "$dir"
  owner_pid="$OWNER_PID"
  scene_clean=0
  CAUSE_SET=()
  if ((probe)); then
  name="$(osascript -e "tell application \"System Events\" to get name of (first process whose unix id is $owner_pid)" \
    2>"$dir/system-events.stderr" || true)"
  [[ -n "$name" ]] ||
    fatal "предусловие: System Events не прочитал процесс pid $owner_pid (нет Automation у терминала-предка): $(oneline "$dir/system-events.stderr")"
  osascript -e "tell application \"System Events\" to count windows of (first process whose unix id is $owner_pid)" \
    >"$dir/accessibility.stdout" 2>"$dir/accessibility.stderr" ||
    fatal "предусловие: System Events не прочитал окна pid $owner_pid (нет Accessibility у терминала-предка): $(oneline "$dir/accessibility.stderr")"
  fi
  records="$(world_plan records "$scene")" || fatal "подготовка: сцена $scene не прочитана"
  if [[ "$records" == 1 ]]; then
    build_world "$dir"
  else
    dir1="$(mktemp -d /tmp/shellio-e2e-project.XXXXXX)"
    profiles+=("$dir1")
    title="$(jv "$scene" world.route.workspace)" || fatal "подготовка: в сцене нет названия воркспейса"
    core_cmd "$profile" "$dir/ws" workspace new "$title" --all || fatal "подготовка: $WHY"
    ws="$(tree_id "$dir" ws "$title")" || fatal "подготовка: воркспейс «$title» не найден в tree"
    core_cmd "$profile" "$dir/project" project add "$dir1" --title "conformance-p" --workspace "$ws" ||
      fatal "подготовка: $WHY"
    project="$(tree_id "$dir" project "conformance-p")" || fatal "подготовка: проект не найден в tree"
    core_cmd "$profile" "$dir/wb" workbench new --target "$project" "conformance-wb" --workspace "$ws" ||
      fatal "подготовка: $WHY"
    wb="$(tree_id "$dir" wb "conformance-wb")" || fatal "подготовка: рабочая область не найдена в tree"
    core_cmd "$profile" "$dir/open" workbench open --target "$wb" --workspace "$ws" || fatal "подготовка: $WHY"
  fi
  # Маршрут без рабочей области (Home) раскладки не собирает.
  if [[ -n "$wb" ]]; then
    settle_layout "$profile" "$dir/settle" "$wb" "$REV" || fatal "подготовка: $WHY"
    scene_plan opens "$dir/settle.layout.stdout" >"$dir/opens" || fatal "подготовка: план сцены не построен"
    while IFS=' ' read -r zone plugin; do
      [[ "$zone" != error: ]] || fatal "подготовка: сцена не продолжает раскладку по умолчанию: $plugin"
      n=$((n + 1))
      core_cmd "$profile" "$dir/open-$n" panel open "$plugin" --workbench "$wb" --zone "$zone" --all ||
        fatal "подготовка: $WHY"
    done <"$dir/opens"
    layout_get "$profile" "$dir/opened" "$wb" || fatal "подготовка: query.layout не прочитан: $(oneline "$dir/opened.stderr")"
    scene_plan check "$dir/opened.stdout" >"$dir/selects" || fatal "подготовка: план сцены не построен"
    n=0
    while IFS=' ' read -r verb panel; do
      [[ "$verb" != error: ]] || fatal "подготовка: раскладка не собрана по сцене: $panel"
      n=$((n + 1))
      core_cmd "$profile" "$dir/$verb-$n" panel "$verb" "$panel" --all || fatal "подготовка: $WHY"
    done <"$dir/selects"
    settle_layout "$profile" "$dir/scene" "$wb" "$REV" || fatal "подготовка: $WHY"
    scene_plan verify "$dir/scene.layout.stdout" >"$dir/verify" || fatal "подготовка: сцена не сверена"
    [[ ! -s "$dir/verify" ]] || fatal "подготовка: раскладка расходится со сценой: $(oneline "$dir/verify")"
  fi
  if [[ "$records" == 1 ]]; then
    stamp_world "$dir"
    # Владелец запущен заново: раскладка сверяется со сценой ещё раз, чтения окна и раскладки — нового владельца.
    if [[ -n "$wb" ]]; then
      settle_layout "$profile" "$dir/scene" "$wb" 0 || fatal "подготовка: $WHY"
      scene_plan verify "$dir/scene.layout.stdout" >"$dir/verify" || fatal "подготовка: сцена не сверена"
      [[ ! -s "$dir/verify" ]] ||
        fatal "подготовка: раскладка после повторного запуска расходится со сценой: $(oneline "$dir/verify")"
    fi
  fi
  # Часы потока уведомлений стоят у владельца сцены до его завершения: уведомления шагов мира живут, пока снимаются
  # все ячейки, как у прототипа, таймеры которого без явного шага не ходят.
  ctl "$profile" "$dir/hold" --json --timeout "$CTL_TIMEOUT_MS" ui notifications hold on ||
    fatal "подготовка: ui notifications hold on: $(oneline "$dir/hold.stdout") $(oneline "$dir/hold.stderr")"
  front_ok "$owner_pid" "$dir" || fatal "подготовка: $WHY"
  if ((probe)); then
    number="$(jv "$dir/scene.window.stdout" ok.ui.window.window_number)" || fatal "подготовка: в ui.window нет window_number"
    /usr/sbin/screencapture -x -o -l "$number" "$dir/probe.png" >"$dir/probe.log" 2>&1 ||
      fatal "предусловие: screencapture -l $number отказал (нет Screen Recording): $(oneline "$dir/probe.log")"
  fi
  scene_clean=1
  built_scene="$scene"
  log "воркспейс $ws, рабочая область $wb: сцена собрана и сверена с query.layout"
}

# Чистая сцена: владелец с изменённой сценой завершается, сцена собирается в новом профиле.
fresh_scene() {
  local dir="$1"
  # Владелец другой сцены чистой сценой состояния не служит.
  [[ "$built_scene" == "$scene" ]] || scene_clean=0
  ((!scene_clean)) || return 0
  mkdir -p "$dir"
  if [[ -n "$owner_pid" ]]; then
    quit_owner "$profile" "$dir" "$owner_pid"
    owner_pid=""
  fi
  build_scene "$dir"
}

# --- рецепт ---

# План рецепта. count <рецепт> — число шагов; window <рецепт> <W> <H> — размер окна рецепта или W H по умолчанию;
# step <рецепт> <query.layout> <N> <рабочая область> — вызовы shellioctl шага N по одному на строку (без --all)
# либо строка «error: …»; press <рецепт> <query.layout> — нажатие последнего шага строкой «шаг зона часть
# номер-плитки число-плиток» (номер плитки с нуля, как в описании строки вкладок), пусто — нажатия нет;
# verify <рецепт> <query.layout> — невыполненные постусловия по одному на строку. Левая зона сцены — колонка
# навигатора (часть 1) и части левой плитки (части 2 и дальше). home <рецепт> <ui.inspect> — то же для
# окна на Home.
recipe_plan() {
  /usr/bin/perl -Mutf8 -MJSON::PP -e '
    my ($mode, $recipe_file, @rest) = @ARGV;
    sub load { open my $fh, "<", $_[0] or die "$_[0]: $!\n"; local $/; JSON::PP->new->utf8->decode(<$fh>) }
    my $recipe = load($recipe_file);
    my @steps = @{ $recipe->{steps} // [] };
    binmode STDOUT, ":utf8";
    if ($mode eq "count") { print scalar(@steps), "\n"; exit 0 }
    # Текст шага N: keymap.toml шага keymap, текст фильтра шага filter или запроса шага query, без перевода строки в конце.
    if ($mode eq "text") {
      my $s = $steps[ $rest[0] - 1 ] or die "в рецепте нет шага $rest[0]\n";
      defined $s->{text} or die "у шага $rest[0] нет текста\n";
      print $s->{text};
      exit 0;
    }
    # Поле шага N по имени: названия записей мира с пробелами и кириллицей в строку плана не идут.
    if ($mode eq "field") {
      my $s = $steps[ $rest[0] - 1 ] or die "в рецепте нет шага $rest[0]\n";
      defined $s->{ $rest[1] } or die "у шага $rest[0] нет поля $rest[1]\n";
      print $s->{ $rest[1] };
      exit 0;
    }
    # Виртуальные коды клавиш раскладки ANSI и модификаторы System Events.
    my %MOD = (Cmd => "command", Ctrl => "control", Alt => "option", Shift => "shift");
    my %CODE = (
      a => 0, s => 1, d => 2, f => 3, h => 4, g => 5, z => 6, x => 7, c => 8, v => 9, b => 11, q => 12, w => 13,
      e => 14, r => 15, y => 16, t => 17, 1 => 18, 2 => 19, 3 => 20, 4 => 21, 6 => 22, 5 => 23, "=" => 24, 9 => 25,
      7 => 26, "-" => 27, 8 => 28, 0 => 29, "]" => 30, o => 31, u => 32, "[" => 33, i => 34, p => 35, Enter => 36,
      l => 37, j => 38, "\x27" => 39, k => 40, ";" => 41, "\\" => 42, "," => 43, "/" => 44, n => 45, m => 46,
      "." => 47, Tab => 48, Space => 49, "`" => 50, Backspace => 51, Esc => 53, Delete => 117, Left => 123,
      Right => 124, Down => 125, Up => 126,
    );
    my %SHIFTED = (
      "+" => 24, "_" => 27, "}" => 30, "{" => 33, "\x22" => 39, ":" => 41, "|" => 42, "<" => 43, "?" => 44,
      ">" => 47, "~" => 50,
    );
    # Аккорд записи keymap → «код модификаторы» (модификаторы через запятую, «-» — без них); общий разбор шагов key
    # и surface_key. Неразобранный — undef.
    sub chord_code {
      my ($name) = @_;
      my ($rest, @mods) = ($name);
      while ($rest =~ /^(Cmd|Ctrl|Alt|Shift)-(.+)$/) { push @mods, $MOD{$1}; $rest = $2 }
      my $code = $CODE{$rest};
      if (!defined $code && defined $SHIFTED{$rest}) { $code = $SHIFTED{$rest}; push @mods, "shift" }
      if (!defined $code && $rest =~ /^[A-Z]$/) { $code = $CODE{ lc $rest }; push @mods, "shift" }
      return undef unless defined $code;
      my %seen;
      @mods = grep { !$seen{$_}++ } @mods;
      return "$code " . (@mods ? join(",", @mods) : "-");
    }
    # Аккорды шага surface_key N по одному на строку: «код модификаторы аккорд»; неразобранный — строка error.
    if ($mode eq "chords") {
      my $s = $steps[ $rest[0] - 1 ] or die "в рецепте нет шага $rest[0]\n";
      $s->{op} eq "surface_key" or die "шаг $rest[0] — не surface_key\n";
      for my $name (split / /, $s->{keys} // "") {
        my $c = chord_code($name);
        print defined $c ? "$c $name\n" : "error: аккорд $name не разобран\n";
      }
      exit 0;
    }
    # Набор шага hints рецепта: знаки после клавиши входа f, пустая строка — ничего не набрано.
    if ($mode eq "typed") {
      my ($s) = grep { $_->{op} eq "hints" } @steps;
      print(($s ? $s->{typed} // "" : "") . "\n");
      exit 0;
    }
    if ($mode eq "window") {
      my $w = $recipe->{window} // {};
      print(($w->{width} // $rest[0]) . " " . ($w->{height} // $rest[1]) . "\n");
      exit 0;
    }
    # Постусловия на Home по ui.inspect: у Home нет панелей ядра и query.layout (ADR-0025). Части — видимые
    # узлы с ключом zone.<зона>.part.N подряд, как состав оракула (conform.rs, composition): вкладки — kind
    # строки вкладок части, без строки — колонка навигатора; фокус — строка вкладок части с фокусом.
    if ($mode eq "home") {
      my @nodes = @{ load($rest[0])->{ok}{ui}{inspect}{components} // [] };
      my %keyed;
      for my $n (@nodes) {
        next unless defined $n->{ck} && $n->{visible};
        $keyed{ $n->{ck} } //= $n;
      }
      my $post = $recipe->{post} // {};
      my $comp = $post->{composition};
      my (@out, %have);
      for my $zone (qw(left center right bottom)) {
        for (my $i = 1; my $part = $keyed{"zone.$zone.part.$i"}; $i++) {
          my $strip = ($keyed{"zone.$zone.part.$i.tabs"} // {})->{state}{tab_strip};
          my $state = $part->{state} // {};
          my $own = $state->{part} // $state->{panel};
          if ($strip) {
            my @tabs = @{ $strip->{tabs} // [] };
            my ($at) = grep { defined $strip->{selected} && $tabs[$_]{id} eq $strip->{selected} } 0 .. $#tabs;
            push @{ $have{$zone} }, { tabs => [ map { $_->{kind} } @tabs ], active => defined $at ? $at + 1 : undef,
              focused => $strip->{focused} };
          } else {
            push @{ $have{$zone} }, { tabs => ["navigator"], active => 1, focused => $own ? $own->{focused} : undef };
          }
        }
        my @have = @{ $have{$zone} // [] };
        my @want = $comp ? @{ $comp->{zones}{$zone} // [] } : ();
        my $count = $post->{parts}{$zone} // 0;
        push @out, "Home: частей зоны $zone — " . scalar(@have) . ", постусловие — $count" if @have != $count;
        for my $p (0 .. $#want) {
          last if $p > $#have;
          my $is = join(", ", @{ $have[$p]{tabs} });
          my $exp = join(", ", @{ $want[$p]{tabs} });
          push @out, "Home: вкладки части " . ($p + 1) . " зоны $zone — $is, постусловие — $exp" if $is ne $exp;
          push @out, "Home: активная вкладка части " . ($p + 1) . " зоны $zone — " . ($have[$p]{active} // "нет") .
            ", постусловие — $want[$p]{active}"
            if defined $want[$p]{active} && ($have[$p]{active} // 0) != $want[$p]{active};
        }
      }
      if ($comp && $comp->{focus}) {
        my $f = $comp->{focus};
        my $part = ($have{ $f->{zone} } // [])->[ $f->{part} - 1 ];
        if (!$part) {
          push @out, "Home: нет части $f->{part} зоны $f->{zone} для фокуса";
        } elsif (!defined $part->{focused}) {
          push @out, "Home: фокус части $f->{part} зоны $f->{zone} не наблюдается: у части нет строки вкладок и состояния фокуса";
        } elsif (!$part->{focused}) {
          push @out, "Home: фокус не в части $f->{part} зоны $f->{zone}";
        }
      }
      print "$_\n" for @out;
      exit 0;
    }
    my $value = load($rest[0])->{ok}{value};
    my $layout = $value->{layout};
    my $hidden = $layout->{hidden} // {};
    my %plugin = map { $_->{id} => $_->{plugin} } @{ $value->{panels} };
    # Части зоны по счёту сцены; visible — только показанные.
    sub parts {
      my ($zone, $visible) = @_;
      my @parts;
      if ($zone eq "left") {
        push @parts, { tabs => [ $layout->{navigator} ], active => 0 }
          if defined $layout->{navigator} && !($visible && $hidden->{navigator});
        push @parts, @{ $layout->{zones}{left}{parts} } unless $visible && $hidden->{plate};
      } elsif ($zone eq "center" || !($visible && $hidden->{$zone})) {
        @parts = @{ $layout->{zones}{$zone}{parts} };
      }
      return @parts;
    }
    sub fail { print "error: $_[0]\n"; exit 0 }
    my %press = map { $_ => 1 } qw(split_refused open_menu open_picker);
    if ($mode eq "press") {
      my $s = $steps[-1];
      exit 0 unless $s && $press{ $s->{op} };
      my $zone = $s->{zone};
      my @plates = @{ $layout->{zones}{$zone}{parts} };
      my $index = $s->{part} - 1 - ($zone eq "left" ? 1 : 0);
      fail("у части $s->{part} зоны $zone нет строки вкладок") if $index < 0 || $index > $#plates;
      print "$s->{op} $zone $s->{part} $index " . scalar(@plates) . "\n";
      exit 0;
    }
    if ($mode eq "step") {
      my ($n, $wb) = @rest[1, 2];
      my $s = $steps[$n - 1] or fail("в рецепте нет шага $n");
      my ($op, $zone) = ($s->{op}, $s->{zone});
      fail("шаг $op — нажатие в окне, в рецепте он должен быть последним") if $press{$op} && $n != @steps;
      if ($op eq "key") {
        my @names = split / /, $s->{keys} // "";
        for my $at (0 .. $#names) {
          my $name = $names[$at];
          my $code = chord_code($name);
          fail("аккорд $name не разобран") unless defined $code;
          # Действие исполняет только последний аккорд шага: прежние — набранный префикс.
          print "!key $code $name " . ($at == $#names ? "last" : "prefix") . "\n";
        }
        exit 0;
      }
      if ($op eq "hints") {
        my $typed = $s->{typed} // "";
        fail("набор меток $typed — не знаки алфавита asdfjklgh") unless $typed =~ /^[asdfjklgh]*$/;
        print "!hints " . join(" ", map { $CODE{$_} } split //, $typed) . "\n";
        exit 0;
      }
      if ($op eq "keymap") { print "!keymap\n"; exit 0 }
      if ($op eq "filter") { print "!filter\n"; exit 0 }
      if ($op eq "query") { print "!query\n"; exit 0 }
      if ($op eq "hide_zone" || $op eq "show_zone") {
        my $verb = $op eq "hide_zone" ? "hide" : "show";
        fail("центр не скрывается") if $zone eq "center";
        if ($zone eq "left") {
          print "layout $verb navigator --workbench $wb\n";
          print "layout $verb plate --workbench $wb\n" if @{ $layout->{zones}{left}{parts} };
        } else {
          print "layout $verb $zone --workbench $wb\n";
        }
        exit 0;
      }
      # Шаги мира идут один раз до ячеек: перенос и возврат проекта из CLI, регистрация проектов фикстуры, причина и
      # показ внимания других воркспейсов.
      if ($op eq "move_project_cli") { print "!world move\n"; exit 0 }
      if ($op eq "restore_project_cli") { print "!world restore\n"; exit 0 }
      if ($op eq "register_projects") { print "!world register\n"; exit 0 }
      if ($op eq "set_cause") { print "!world cause\n"; exit 0 }
      if ($op eq "cross_attention") { print "!world prefs\n"; exit 0 }
      # Нажатие контрола и ввод в поле повторяются в каждой ячейке после её осей.
      if ($op eq "press_control") { print "!surface press\n"; exit 0 }
      if ($op eq "set_field") { print "!surface field\n"; exit 0 }
      if ($op eq "surface_key") {
        defined chord_code($_) or fail("аккорд $_ не разобран") for split / /, $s->{keys} // "";
        print "!surface key\n";
        exit 0;
      }
      my @parts = parts($zone, 0);
      my $part = $parts[ $s->{part} - 1 ] or fail("в зоне $zone нет части $s->{part}");
      my $active = $part->{tabs}[ $part->{active} ];
      my ($tab) = grep { ($plugin{$_} // "") eq ($s->{plugin} // "") } @{ $part->{tabs} };
      if ($op eq "split") { print "layout split $active --open $s->{plugin}\n" }
      elsif ($op eq "zoom") { print "layout zoom $active\n" }
      # Нажатие идёт в части с фокусом: штатным CLI шаг только переводит туда фокус.
      elsif ($op eq "focus" || $press{$op}) { print "panel focus $active\n" }
      elsif ($op eq "focus_field") { print "panel focus $active\n!field $active\n" }
      elsif ($op eq "move" || $op eq "close_tab") {
        fail("в части $s->{part} зоны $zone нет вкладки $s->{plugin}") unless defined $tab;
        if ($op eq "close_tab") { print "panel close $tab\n" }
        elsif ($s->{new_part}) {
          my @to = parts($s->{to}, 0);
          fail("в зоне $s->{to} нет части для края новой части") unless @to;
          print "panel move-part $tab --to $to[-1]{tabs}[ $to[-1]{active} ] --edge after\n";
        } else { print "panel move $tab --zone $s->{to}\n" }
      }
      else { fail("шаг $op сценарий не выполняет") }
      exit 0;
    }
    my $post = $recipe->{post} // {};
    my $comp = $post->{composition};
    my @out;
    if (defined $layout->{zoomed}) {
      my @zones = keys %{ $post->{parts} // {} };
      my $zone = $zones[0];
      if (@zones != 1 || $post->{parts}{$zone} != 1) {
        push @out, "панель развёрнута, а постусловие ждёт части зон " . join(", ", sort @zones);
      } else {
        push @out, "развёрнутая панель не в зоне $zone"
          unless grep { grep { $_ eq $layout->{zoomed} } @{ $_->{tabs} } } parts($zone, 0);
        my $tabs = $comp ? $comp->{zones}{$zone}[0]{tabs} : undef;
        push @out, "развёрнута панель " . ($plugin{ $layout->{zoomed} } // "?") . ", постусловие — " . join(", ", @$tabs)
          if $tabs && !(@$tabs == 1 && $tabs->[0] eq ($plugin{ $layout->{zoomed} } // ""));
      }
    } else {
      for my $zone (qw(left center right bottom)) {
        my @have = parts($zone, 1);
        my @want = $comp ? @{ $comp->{zones}{$zone} // [] } : ();
        my $count = $post->{parts}{$zone} // 0;
        # Пустая рабочая область: сцена называет пустую часть, раскладка продукта части не держит.
        next if !@have && $count == 1 && @want == 1 && !@{ $want[0]{tabs} };
        push @out, "частей зоны $zone — " . scalar(@have) . ", постусловие — $count" if @have != $count;
        for my $p (0 .. $#want) {
          last if $p > $#have;
          my $is = join(", ", map { $plugin{$_} // "?" } @{ $have[$p]{tabs} });
          my $exp = join(", ", @{ $want[$p]{tabs} });
          push @out, "вкладки части " . ($p + 1) . " зоны $zone — $is, постусловие — $exp" if $is ne $exp;
          push @out, "активная вкладка части " . ($p + 1) . " зоны $zone — " . ($have[$p]{active} + 1) .
            ", постусловие — $want[$p]{active}"
            if defined $want[$p]{active} && $have[$p]{active} + 1 != $want[$p]{active};
        }
      }
    }
    if ($comp && $comp->{focus}) {
      my $f = $comp->{focus};
      my @have = parts($f->{zone}, 0);
      my $part = $have[ $f->{part} - 1 ];
      push @out, "фокус не в части $f->{part} зоны $f->{zone}"
        unless $part && ($layout->{focus}[-1] // "") eq $part->{tabs}[ $part->{active} ];
    }
    print "$_\n" for @out;
  ' "$@"
}

# Размер окна в ответе ui.window равен W×H в пределах 1 точки.
size_is() {
  awk -v w="$(jv "$1" ok.ui.window.frame.width || echo 0)" -v h="$(jv "$1" ok.ui.window.frame.height || echo 0)" \
    -v W="$2" -v H="$3" 'BEGIN { exit !(w - W <= 1 && W - w <= 1 && h - H <= 1 && H - h <= 1) }'
}

# Окно владельца размера W×H: ui window size, затем опрос ui.window; иначе WHY. AX размер окна не задаёт: шире
# экрана окно через AXSize не становится.
resize_window() {
  local dir="$1" w="$2" h="$3" deadline
  WHY=""
  ui_read "$profile" "$dir/size-before" window || {
    WHY="ui.window не прочитан: $(oneline "$dir/size-before.stdout")"
    return 1
  }
  ! size_is "$dir/size-before.stdout" "$w" "$h" || return 0
  ui_cmd "$profile" "$dir/resize" ui window size "$w" "$h" || return 1
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if ui_read "$profile" "$dir/size-after" window && size_is "$dir/size-after.stdout" "$w" "$h"; then
      return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс после ui window size окно не стало ${w}×${h}: $(jv "$dir/size-after.stdout" ok.ui.window.frame || echo "ui.window не прочитан")"
      return 1
    fi
    sleep "$POLL"
  done
}

# Строка вкладок окна по описанию: обход дерева AX до глубины 12, внутрь групп вкладок не заходит; AXPress кнопки
# строки, описание которой начинается с prefix.
AX_STRIP_JS='function run(argv) {
  const [pid, strip, prefix] = argv;
  const se = Application("System Events");
  const w = se.processes.whose({unixId: Number(pid)})[0].windows[0];
  const prop = (f) => { try { const v = f(); return v === undefined ? null : v; } catch (x) { return null; } };
  let found = null;
  function walk(e, depth) {
    if (found) return;
    const role = prop(() => e.role());
    if (role === "AXTabGroup") {
      if (prop(() => e.description()) === strip) found = e;
      return;
    }
    if (depth >= 12) return;
    let kids = [];
    try { kids = e.uiElements(); } catch (x) {}
    for (const k of kids) walk(k, depth + 1);
  }
  walk(w, 0);
  if (!found) throw new Error("нет строки вкладок «" + strip + "»");
  const hit = found.buttons().map((b) => ({ element: b, description: prop(() => b.description()) || "" }))
    .find((b) => b.description.startsWith(prefix));
  if (!hit) throw new Error("нет кнопки «" + prefix + "» в строке «" + strip + "»");
  hit.element.actions.byName("AXPress").perform();
  return "pressed " + hit.description;
}'

# Описание строки вкладок плитки index (с нуля) зоны zone из count плиток, как его задаёт адаптер.
strip_label() {
  local zone="$1" index="$2" count="$3" name
  case "$zone" in
    left) name="левой зоны" ;;
    right) name="правой зоны" ;;
    center) name="центра" ;;
    bottom) name="нижней зоны" ;;
  esac
  if ((count > 1)); then
    printf 'Вкладки %s, часть %s\n' "$name" $((index + 1))
  else
    printf 'Вкладки %s\n' "$name"
  fi
}

# AXPress кнопки prefix строки вкладок strip окна владельца; иначе WHY.
strip_press() {
  local strip="$1" prefix="$2" out="$3"
  WHY=""
  osascript -l JavaScript -e "$AX_STRIP_JS" "$owner_pid" "$strip" "$prefix" >"$out.stdout" 2>"$out.stderr" || {
    WHY="AXPress кнопки «${prefix}» строки «${strip}» не выполнен: $(oneline "$out.stderr")"
    return 1
  }
}

# Клавиша key code через System Events; журнал — <out>.
se_key() {
  printf '%s key code %s\n' "$(now_ms)" "$1" >>"$2"
  osascript -e "tell application \"System Events\" to key code $1" >>"$2" 2>&1
}

# Аккорд через System Events: код клавиши и модификаторы через запятую, «-» — без них; журнал — <out>.
se_chord() {
  local code="$1" mods="$2" out="$3" using=""
  if [[ "$mods" != - ]]; then
    using=" using {${mods//,/ down, } down}"
  fi
  printf '%s key code %s%s\n' "$(now_ms)" "$code" "$using" >>"$out"
  osascript -e "tell application \"System Events\" to key code $code$using" >>"$out" 2>&1
}

# Шаг рецепта, который не команда ядра: строка плана «!key код модификаторы аккорд», «!keymap», «!field панель»
# «!filter» или «!query». Отказ — причина в WHY и род в STEP_KIND: fail — продукт шаг не исполнил, broken — ошибка
# исполнения.
keyboard_step() {
  local line="$1" recipe="$2" n="$3" dir="$4" prefix="$5" kind code mods name place panel text deadline node before
  STEP_KIND=broken
  WHY=""
  read -r kind code mods name place <<<"$line"
  case "$kind" in
    '!key')
      front_ok "$owner_pid" "$dir" || return 1
      before=""
      if [[ "$place" == last ]]; then
        ui_read "$profile" "$prefix.receipts-before" receipts &&
          before="$(jv "$prefix.receipts-before.stdout" ok.ui.receipts.last || true)"
        [[ "$before" =~ ^[0-9]+$ ]] || {
          WHY="ui.receipts перед аккордом $name не прочитан: $(oneline "$prefix.receipts-before.stdout")"
          return 1
        }
      fi
      se_chord "$code" "$mods" "$prefix.keys.log" || {
        WHY="аккорд $name не отправлен: $(oneline "$prefix.keys.log")"
        return 1
      }
      # Исполненное клавишей действие пишет запись кольца квитанций при завершении: следующий шаг читает
      # раскладку после неё. Клавиша, которую маршрутизатор пропустил (Esc в поле), записи не оставляет: её
      # ждут не дольше KEY_GRACE_MS.
      if [[ -n "$before" ]]; then
        deadline=$(($(now_ms) + KEY_GRACE_MS))
        until ui_read "$profile" "$prefix.receipts" receipts &&
          [[ "$(jv "$prefix.receipts.stdout" ok.ui.receipts.last || echo 0)" =~ ^[0-9]+$ ]] &&
          (($(jv "$prefix.receipts.stdout" ok.ui.receipts.last) > before)); do
          (($(now_ms) < deadline)) || break
          sleep "$POLL"
        done
      fi
      ;;
    '!keymap')
      mkdir -p "$profile/config"
      recipe_plan text "$recipe" "$n" >"$profile/config/keymap.toml" 2>"$prefix.stderr" || {
        WHY="текст keymap.toml шага не прочитан: $(oneline "$prefix.stderr")"
        return 1
      }
      cp "$profile/config/keymap.toml" "$prefix.keymap.toml"
      ctl "$profile" "$prefix" --json --timeout "$CTL_TIMEOUT_MS" keymap reload || {
        STEP_KIND=fail
        WHY="keymap reload: $(oneline "$prefix.stdout") $(oneline "$prefix.stderr")"
        return 1
      }
      ;;
    '!field')
      panel="$code"
      node="ok.ui.inspect.components[id=layout.panel.$panel.field].first_responder"
      front_ok "$owner_pid" "$dir" || return 1
      # Панель, взявшая фокус, сама отдаёт его своему полю: Tab нужен только виду, который этого не сделал, а у
      # поля с фокусом он увёл бы фокус дальше.
      deadline=$(($(now_ms) + KEY_GRACE_MS))
      until ui_read "$profile" "$prefix" inspect && [[ "$(jv "$prefix.stdout" "$node" || echo ?)" == true ]]; do
        if (($(now_ms) >= deadline)); then
          se_chord 48 - "$prefix.keys.log" || {
            WHY="Tab не отправлен: $(oneline "$prefix.keys.log")"
            return 1
          }
          break
        fi
        sleep "$POLL"
      done
      deadline=$(($(now_ms) + MIRROR_MS))
      until ui_read "$profile" "$prefix" inspect && [[ "$(jv "$prefix.stdout" "$node" || echo ?)" == true ]]; do
        if (($(now_ms) >= deadline)); then
          STEP_KIND=fail
          WHY="за $MIRROR_MS мс поле панели $panel не стало первым ответчиком по ui.inspect"
          return 1
        fi
        sleep "$POLL"
      done
      ;;
    '!filter')
      text="$(recipe_plan text "$recipe" "$n" 2>"$prefix.stderr")" || {
        WHY="текст фильтра шага не прочитан: $(oneline "$prefix.stderr")"
        return 1
      }
      ui_cmd "$profile" "$prefix" ui filter "$text" || {
        STEP_KIND=fail
        return 1
      }
      ;;
    '!query')
      text="$(recipe_plan text "$recipe" "$n" 2>"$prefix.stderr")" || {
        WHY="текст запроса шага не прочитан: $(oneline "$prefix.stderr")"
        return 1
      }
      ui_cmd "$profile" "$prefix" ui palette open --query "$text" || {
        STEP_KIND=fail
        return 1
      }
      ;;
    *)
      WHY="строка плана шага не разобрана: $line"
      return 1
      ;;
  esac
  STEP_KIND=""
}

# Выход фонового osascript до срока MENU_OSA_S от его старта t0; иначе WHY.
await_bg() {
  local job="$1" t0="$2"
  while alive "$job"; do
    if (($(now_ms) - t0 >= MENU_OSA_S * 1000)); then
      kill -TERM "$job" 2>/dev/null || true
      WHY="фоновый AXPress не вышел за $MENU_OSA_S с"
      return 1
    fi
    sleep "$POLL"
  done
  wait "$job" 2>/dev/null || true
}

# Опрос ui.inspect: меню узла по пути path (jv) открыто или закрыто, как в want; последнее чтение —
# <prefix>.stdout, иначе WHY. С job срок — MENU_OSA_S: фоновый osascript до нажатия обходит дерево AX окна, и
# опрос кончается раньше срока, если он уже вышел.
wait_menu() {
  local prefix="$1" path="$2" want="$3" job="${4:-}" limit="$MIRROR_MS" deadline seen=""
  WHY=""
  [[ -z "$job" ]] || limit=$((MENU_OSA_S * 1000))
  deadline=$(($(now_ms) + limit))
  while :; do
    if ui_read "$profile" "$prefix" inspect; then
      seen="$(jv "$prefix.stdout" "$path.state.menu.open" || echo ?)"
      [[ "$seen" == "$want" ]] && return 0
    fi
    if (($(now_ms) >= deadline)) || { [[ -n "$job" ]] && ! alive "$job"; }; then
      WHY="за $limit мс меню $path open — ${seen:-?}, а не $want"
      return 1
    fi
    sleep "$POLL"
  done
}

# Опрос ui.inspect до видимого сообщения строки статуса; текст — в STATUS_TEXT, последнее чтение — <prefix>.stdout,
# иначе WHY.
wait_status() {
  local prefix="$1" deadline node="ok.ui.inspect.components[id=status.message]"
  WHY=""
  STATUS_TEXT=""
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if ui_read "$profile" "$prefix" inspect && [[ "$(jv "$prefix.stdout" "$node.visible" || echo ?)" == true ]]; then
      STATUS_TEXT="$(jv "$prefix.stdout" "$node.label" || echo null)"
      [[ -n "$STATUS_TEXT" && "$STATUS_TEXT" != null ]] && return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс строка статуса не показала сообщение"
      return 1
    fi
    sleep "$POLL"
  done
}

PICKER_NODE="ok.ui.inspect.components[id=layout.picker]"

# Нажатие состояния в окне владельца: PRESS_OP на строке вкладок PRESS_STRIP. Отказ — причина в WHY и род в
# STEP_KIND: fail — нажатие прошло, а окно не показало ожидаемого, broken — ошибка AX.
press_state() {
  local dir="$1" t0
  STEP_KIND=broken
  front_ok "$owner_pid" "$dir" || return 1
  case "$PRESS_OP" in
    split_refused)
      strip_press "$PRESS_STRIP" "Разделить" "$dir/press" || return 1
      wait_status "$dir/status" || {
        STEP_KIND=fail
        WHY="«Разделить» строки «${PRESS_STRIP}»: $WHY"
        return 1
      }
      printf '%s\n' "$STATUS_TEXT" >"$dir/status.txt"
      ;;
    open_menu)
      t0="$(now_ms)"
      osascript -l JavaScript -e "$AX_STRIP_JS" "$owner_pid" "$PRESS_STRIP" "Действия панели" \
        >"$dir/press.stdout" 2>"$dir/press.stderr" &
      bg_job=$!
      bg_jobs+=("$bg_job")
      wait_menu "$dir/menu" "ok.ui.inspect.components[ck=$PRESS_MENU_CK]" true "$bg_job" || {
        # Вышедший AXPress без открытого меню — отказ AX, живой — меню не открылось.
        alive "$bg_job" && STEP_KIND=fail
        WHY="«Действия панели» строки «${PRESS_STRIP}»: $WHY $(oneline "$dir/press.stderr")"
        se_key "$KEY_ESC" "$dir/keys.log" || true
        await_bg "$bg_job" "$t0" || true
        return 1
      }
      ;;
    open_picker)
      strip_press "$PRESS_STRIP" "Разделить" "$dir/press" || return 1
      wait_menu "$dir/menu" "$PICKER_NODE" true || {
        STEP_KIND=fail
        WHY="«Разделить» строки «${PRESS_STRIP}»: выбор «Открыть в новой части» не открылся: $WHY"
        return 1
      }
      ;;
  esac
}

# Меню или выбор, открытые нажатием состояния, закрывает Escape; иначе WHY.
release_state() {
  local dir="$1" t0
  case "$PRESS_OP" in
    open_menu)
      t0="$(now_ms)"
      se_key "$KEY_ESC" "$dir/keys.log" || {
        WHY="Escape не отправлен: $(oneline "$dir/keys.log")"
        return 1
      }
      await_bg "$bg_job" "$t0" || return 1
      wait_menu "$dir/menu-closed" "ok.ui.inspect.components[ck=$PRESS_MENU_CK]" false
      ;;
    open_picker)
      se_key "$KEY_ESC" "$dir/keys.log" || {
        WHY="Escape не отправлен: $(oneline "$dir/keys.log")"
        return 1
      }
      wait_menu "$dir/menu-closed" "$PICKER_NODE" false
      ;;
  esac
}

# --- шаги поверхности: нажатие контрола и ввод в поле по ключу сверки ---

# Элемент AX окон владельца, накрывающий середину кадра x y w h (точки CG, начало сверху слева главного экрана):
# наименьший по площади с нужным действием — кадр кнопки AX бывает шире кадра узла ui.inspect. press — AXPress
# (указатель не двигается, наведения в снимке нет), focus — фокус текстовому полю. Обход спускается только в
# элементы, накрывающие точку, и в элементы без кадра или с пустым кадром: полный обход таблицы каталога шёл дольше срока шага.
AX_CK_JS='function run(argv) {
  const [pid, x, y, w, h, action] = argv;
  const cx = Number(x) + Number(w) / 2, cy = Number(y) + Number(h) / 2;
  const se = Application("System Events");
  const proc = se.processes.whose({unixId: Number(pid)})[0];
  const prop = (f) => { try { const v = f(); return v === undefined ? null : v; } catch (e) { return null; } };
  const fits = (e) => action === "focus" ? /^AX(TextField|TextArea|SearchField|ComboBox)$/.test(prop(() => e.role()) || "")
    : prop(() => e.actions.byName("AXPress").name()) !== null;
  let found = null, area = Infinity;
  function walk(e, depth) {
    const p = prop(() => e.position()), s = prop(() => e.size());
    const covers = p && s && p[0] <= cx && cx <= p[0] + s[0] && p[1] <= cy && cy <= p[1] + s[1];
    if (covers && s[0] * s[1] <= area && fits(e)) {
      found = e;
      area = s[0] * s[1];
    }
    if (depth >= 16 || (p && s && s[0] * s[1] > 0 && !covers)) return;
    let kids = [];
    try { kids = e.uiElements(); } catch (x) {}
    for (const k of kids) walk(k, depth + 1);
  }
  for (const win of proc.windows()) walk(win, 0);
  if (!found) throw new Error("в дереве AX окон владельца нет элемента с действием " + action + " в точке " + cx + " " + cy);
  if (action === "focus") found.focused = true; else found.actions.byName("AXPress").perform();
  return action + " " + (prop(() => found.role()) || "?") + " " + (prop(() => found.description()) || "");
}'

# Подпись чтения ui.inspect: ids — состав видимых узлов, full — ещё их доступность, выбор, раскрытие, фокус и
# состояние.
inspect_sig() {
  /usr/bin/perl -MJSON::PP -MDigest::MD5=md5_hex -e '
    my ($file, $mode) = @ARGV;
    open my $fh, "<", $file or die "$file: $!\n";
    local $/;
    my @c = grep { $_->{visible} } @{ JSON::PP->new->utf8->decode(<$fh>)->{ok}{ui}{inspect}{components} // [] };
    my $j = JSON::PP->new->canonical->allow_nonref;
    my $sig = join "\n", map {
      my $c = $_;
      $mode eq "ids" ? $c->{id} : $j->encode([ map { $c->{$_} } qw(id enabled selected expanded first_responder state) ])
    } sort { $a->{id} cmp $b->{id} } @c;
    utf8::encode($sig);
    print md5_hex($sig), "\n";
  ' "$1" "$2"
}

# Кадр видимого узла ui.inspect с ключом ck в точках CG — в CK_FRAME («x y w h»): кадры ui.inspect — в точках окна
# с началом снизу слева, кадр окна — в точках экрана с началом снизу слева главного экрана. Чтения — <prefix>.window
# и <prefix>.inspect. Иначе WHY и STEP_KIND.
CK_FRAME=""
ck_frame() {
  local prefix="$1" ck="$2" node wx wy h rx ry rw rh
  node="ok.ui.inspect.components[ck=$ck]"
  if ! ui_read "$profile" "$prefix.window" window || ! ui_read "$profile" "$prefix.inspect" inspect; then
    WHY="ui.window или ui.inspect не прочитан"
    return 1
  fi
  if [[ "$(jv "$prefix.inspect.stdout" "$node.visible" 2>/dev/null || echo ?)" != true ]]; then
    STEP_KIND=fail
    WHY="в ui.inspect нет видимого узла с ключом $ck"
    return 1
  fi
  wx="$(jv "$prefix.window.stdout" ok.ui.window.frame.x || true)"
  wy="$(jv "$prefix.window.stdout" ok.ui.window.frame.y || true)"
  h="$(jv "$prefix.window.stdout" 'ok.ui.window.screens[0].frame.height' || true)"
  rx="$(jv "$prefix.inspect.stdout" "$node.frame.x" || true)"
  ry="$(jv "$prefix.inspect.stdout" "$node.frame.y" || true)"
  rw="$(jv "$prefix.inspect.stdout" "$node.frame.width" || true)"
  rh="$(jv "$prefix.inspect.stdout" "$node.frame.height" || true)"
  if [[ -z "$wx" || -z "$wy" || -z "$h" || -z "$rx" || -z "$ry" || -z "$rw" || -z "$rh" ]]; then
    WHY="в ui.window или ui.inspect нет кадра окна, экрана или узла $ck"
    return 1
  fi
  CK_FRAME="$(awk -v wx="$wx" -v wy="$wy" -v h="$h" -v rx="$rx" -v ry="$ry" -v rw="$rw" -v rh="$rh" \
    'BEGIN { printf "%.1f %.1f %.1f %.1f", wx + rx, h - (wy + ry + rh), rw, rh }')"
}

# Текст <text> в поле <ck> окна владельца: фокус полю через AX, стирание прежнего текста и набор нового, свидетель —
# значение поля в ui.inspect. Чтение ui.inspect с кадром поля — <prefix>.inspect.stdout (ck_frame). Отказ — причина
# в WHY и род в STEP_KIND, как у surface_step.
field_fill() {
  local prefix="$1" ck="$2" text="$3" node old deadline
  node="ok.ui.inspect.components[ck=$ck]"
  if [[ "$(jv "$prefix.inspect.stdout" "$node.state.text_field.editable" 2>/dev/null || echo ?)" != true ]]; then
    STEP_KIND=fail
    WHY="узел $ck — не редактируемое поле"
    return 1
  fi
  # shellcheck disable=SC2086
  osascript -l JavaScript -e "$AX_CK_JS" "$owner_pid" $CK_FRAME focus >"$prefix.focus.stdout" \
    2>"$prefix.focus.stderr" || {
    WHY="фокус полю $ck не отдан: $(oneline "$prefix.focus.stderr")"
    return 1
  }
  deadline=$(($(now_ms) + MIRROR_MS))
  until ui_read "$profile" "$prefix.focused" inspect &&
    [[ "$(jv "$prefix.focused.stdout" "$node.first_responder" 2>/dev/null || echo ?)" == true ]]; do
    if (($(now_ms) >= deadline)); then
      STEP_KIND=fail
      WHY="за $MIRROR_MS мс поле $ck не стало первым ответчиком по ui.inspect"
      return 1
    fi
    sleep "$POLL"
  done
  # Прежний текст поля стирает Delete по числу его знаков: поле, получившее фокус, выделено целиком или держит
  # курсор в конце, а «Выделить всё» у владельца нет. Свидетель — пустое значение в ui.inspect.
  old="$(jv "$prefix.focused.stdout" "$node.state.text_field.value" 2>/dev/null || true)"
  if [[ -n "$old" ]]; then
    printf '%s key code 51 × %s\n' "$(now_ms)" "${#old}" >>"$prefix.keys.log"
    osascript -e "tell application \"System Events\" to repeat ${#old} times" -e "key code 51" -e "end repeat" \
      >>"$prefix.keys.log" 2>&1 || {
      WHY="Delete не отправлен: $(oneline "$prefix.keys.log")"
      return 1
    }
    deadline=$(($(now_ms) + MIRROR_MS))
    until ui_read "$profile" "$prefix.cleared" inspect &&
      [[ "$(jv "$prefix.cleared.stdout" "$node.state.text_field.value" 2>/dev/null || echo ?)" == "" ]]; do
      if (($(now_ms) >= deadline)); then
        STEP_KIND=fail
        WHY="за $MIRROR_MS мс поле $ck не очищено: «$(jv "$prefix.cleared.stdout" "$node.state.text_field.value" 2>/dev/null || echo "не читается")»"
        return 1
      fi
      sleep "$POLL"
    done
  fi
  if [[ -n "$text" ]]; then
    printf '%s keystroke %s\n' "$(now_ms)" "$text" >>"$prefix.keys.log"
    osascript -e 'on run argv' -e 'tell application "System Events" to keystroke (item 1 of argv)' -e 'end run' \
      "$text" >>"$prefix.keys.log" 2>&1 || {
      WHY="текст поля $ck не набран: $(oneline "$prefix.keys.log")"
      return 1
    }
  fi
  deadline=$(($(now_ms) + MIRROR_MS))
  until ui_read "$profile" "$prefix.after" inspect &&
    [[ "$(jv "$prefix.after.stdout" "$node.state.text_field.value" 2>/dev/null || echo)" == "$text" ]]; do
    if (($(now_ms) >= deadline)); then
      STEP_KIND=fail
      WHY="за $MIRROR_MS мс значение поля $ck — «$(jv "$prefix.after.stdout" "$node.state.text_field.value" 2>/dev/null || echo "не читается")», а не «${text}»"
      return 1
    fi
    sleep "$POLL"
  done
}

# Шаг поверхности N рецепта в окне владельца: press — AXPress контрола с ключом шага, свидетель — изменившееся
# чтение ui.inspect; field — фокус полю с ключом шага, стирание и набор текста шага, свидетель — значение поля в
# ui.inspect. Отказ — причина в WHY и род в STEP_KIND: fail — продукт шаг не исполнил, broken — ошибка исполнения.
surface_step() {
  local kind="$1" recipe="$2" n="$3" prefix="$4" ck text node before deadline job
  STEP_KIND=broken
  WHY=""
  ck="$(recipe_plan field "$recipe" "$n" ck 2>"$prefix.stderr")" || {
    WHY="ключ шага $n не прочитан: $(oneline "$prefix.stderr")"
    return 1
  }
  node="ok.ui.inspect.components[ck=$ck]"
  ck_frame "$prefix" "$ck" || return 1
  case "$kind" in
    press)
      if [[ "$(jv "$prefix.inspect.stdout" "$node.enabled" 2>/dev/null || echo null)" == false ]]; then
        STEP_KIND=fail
        WHY="контрол $ck недоступен"
        return 1
      fi
      before="$(inspect_sig "$prefix.inspect.stdout" full)" || {
        WHY="подпись ui.inspect не построена"
        return 1
      }
      # AXPress идёт в фоне: нажатие, открывшее меню, не возвращается до его закрытия.
      # shellcheck disable=SC2086
      osascript -l JavaScript -e "$AX_CK_JS" "$owner_pid" $CK_FRAME press >"$prefix.press.stdout" \
        2>"$prefix.press.stderr" &
      job=$!
      bg_jobs+=("$job")
      deadline=$(($(now_ms) + MIRROR_MS + MENU_OSA_S * 1000))
      until ui_read "$profile" "$prefix.after" inspect &&
        [[ "$(inspect_sig "$prefix.after.stdout" full || echo "$before")" != "$before" ]]; do
        # Вышедший с ошибкой AXPress — отказ AX, а не продукта.
        if ! alive "$job" && ! wait "$job"; then
          WHY="AXPress контрола $ck не выполнен: $(oneline "$prefix.press.stderr")"
          return 1
        fi
        if (($(now_ms) >= deadline)); then
          STEP_KIND=fail
          WHY="после нажатия $ck чтение ui.inspect не изменилось"
          return 1
        fi
        sleep "$POLL"
      done
      ;;
    field)
      text="$(recipe_plan text "$recipe" "$n" 2>"$prefix.stderr")" || {
        WHY="текст шага $n не прочитан: $(oneline "$prefix.stderr")"
        return 1
      }
      # keystroke набирает по раскладке: латинский источник ввода — предусловие сценария, другой текст он не наберёт.
      if [[ ! "$text" =~ ^[\ -~]*$ ]]; then
        WHY="текст поля $ck шага $n — не печатные знаки ASCII: System Events его не наберёт"
        return 1
      fi
      field_fill "$prefix" "$ck" "$text" || return 1
      ;;
    *)
      WHY="шаг поверхности $kind не разобран"
      return 1
      ;;
  esac
  STEP_KIND=""
}

# Подпись всего чтения ui.overlay в <файл> без pid владельца: вид, источник и состав каждого слоя.
overlay_full_sig() {
  /usr/bin/perl -MJSON::PP -MDigest::MD5=md5_hex -e '
    open my $fh, "<", $ARGV[0] or exit 2;
    local $/;
    my $o = JSON::PP->new->utf8->decode(<$fh>)->{ok}{ui}{overlay} or exit 2;
    delete $o->{pid};
    print md5_hex(JSON::PP->new->utf8->canonical->encode($o)), "\n";
  ' "$1"
}

# В чтении ui.overlay <файл> нет ни наложения, ни поповера, ни sheet: код 0 — пусто.
overlay_empty() {
  /usr/bin/perl -MJSON::PP -e '
    open my $fh, "<", $ARGV[0] or exit 2;
    local $/;
    my $o = JSON::PP->new->utf8->decode(<$fh>)->{ok}{ui}{overlay} or exit 2;
    exit((!defined $o->{kind} && !grep { defined $o->{$_} } qw(palette hints cmdline which_key popover sheet)) ? 0 : 1);
  ' "$1"
}

# Запись sheet keymap-record или keymap-conflict в чтении ui.overlay <файл> ждёт ответа службы keymap: код 0.
keymap_sheet_pending() {
  /usr/bin/perl -MJSON::PP -e '
    open my $fh, "<", $ARGV[0] or exit 2;
    local $/;
    my $k = (JSON::PP->new->utf8->decode(<$fh>)->{ok}{ui}{overlay}{sheet} // {})->{keymap} or exit 1;
    exit($k->{pending} ? 0 : 1);
  ' "$1"
}

# Sheet записи или конфликта чтения ui.overlay <до> ушёл в чтении <после>: код 0. Иначе 1.
keymap_sheet_left() {
  /usr/bin/perl -MJSON::PP -e '
    my $read = sub { open my $fh, "<", $_[0] or exit 2; local $/; JSON::PP->new->utf8->decode(<$fh>)->{ok}{ui}{overlay} or exit 2 };
    exit 1 unless (($read->($ARGV[0])->{sheet} // {})->{keymap});
    exit(defined $read->($ARGV[1])->{sheet} ? 1 : 0);
  ' "$1" "$2"
}

# Свидетель сохранения записи (правило плана keymap-editor «Шаг рецепта SurfaceKey»): query.keymap <keymap> несёт
# привязку цели sheet записи или конфликта чтения ui.overlay <до> с её args и последовательностью — у конфликта
# записью набора эффектов, у записи аккордами сеанса. Код 0 — привязка действует, иначе 1.
keymap_sheet_saved() {
  /usr/bin/perl -MJSON::PP -e '
    my $json = JSON::PP->new->utf8->canonical;
    my $read = sub { open my $fh, "<", $_[0] or exit 2; local $/; $json->decode(<$fh>)->{ok} or exit 2 };
    my $before = ($read->($ARGV[0])->{ui}{overlay}{sheet} // {})->{keymap} or exit 1;
    my $seq = (($before->{effects} // {})->{write} // {})->{sequence} // join(" ", @{ $before->{chords} // [] });
    my $args = defined $before->{args} ? $json->encode($before->{args}) : "null";
    for my $b (@{ ($read->($ARGV[1])->{keymap} // {})->{bindings} // [] }) {
      next unless $b->{action} eq $before->{action} && $b->{sequence} eq $seq;
      exit 0 if (defined $b->{args} ? $json->encode($b->{args}) : "null") eq $args;
    }
    exit 1;
  ' "$1" "$2"
}

# Баннер тела панели (ключ zone.<зона>.part.<n>.body.banner) виден в чтении ui.inspect <файл>: код 0.
section_banner_shown() {
  /usr/bin/perl -MJSON::PP -e '
    open my $fh, "<", $ARGV[0] or exit 2;
    local $/;
    for my $c (@{ JSON::PP->new->utf8->decode(<$fh>)->{ok}{ui}{inspect}{components} // [] }) {
      exit 0 if $c->{visible} && ($c->{ck} // "") =~ /^zone\.[a-z]+\.part\.\d+\.body\.banner$/;
    }
    exit 1;
  ' "$1"
}

# Шаг surface_key N рецепта: аккорды по одному через System Events тому, у кого ввод окна владельца, — наложению,
# захвату клавиш или полю. Свидетель каждого аккорда — подпись ui.overlay, отличная от подписи перед ним, не дольше
# MIRROR_MS; квитанция не нужна. Запись, которая ждёт ответа службы keymap (pending), исходом не считается: свидетель
# ждёт, пока ожидание не снимется. Enter, после которого sheet записи или конфликта ушёл, — сохранение: свидетель ещё
# ждёт баннер раздела и новую действующую привязку в query.keymap. Отказ — причина в WHY и род в STEP_KIND, как у
# surface_step.
surface_keys() {
  local recipe="$1" n="$2" prefix="$3" code mods name at=0 before after="" deadline
  STEP_KIND=broken
  WHY=""
  recipe_plan chords "$recipe" "$n" >"$prefix.chords" 2>"$prefix.stderr" || {
    WHY="аккорды шага $n не прочитаны: $(oneline "$prefix.stderr")"
    return 1
  }
  if grep -q '^error: ' "$prefix.chords"; then
    WHY="$(grep -m 1 '^error: ' "$prefix.chords" | cut -c8-)"
    return 1
  fi
  while read -r code mods name <&5; do
    at=$((at + 1))
    front_ok "$owner_pid" "${prefix%/*}" || return 1
    if ! ui_read "$profile" "$prefix.$at.before" overlay ||
      ! before="$(overlay_full_sig "$prefix.$at.before.stdout")"; then
      WHY="ui.overlay перед аккордом $name не прочитан: $(oneline "$prefix.$at.before.stdout")"
      return 1
    fi
    se_chord "$code" "$mods" "$prefix.keys.log" || {
      WHY="аккорд $name не отправлен: $(oneline "$prefix.keys.log")"
      return 1
    }
    deadline=$(($(now_ms) + MIRROR_MS))
    until ui_read "$profile" "$prefix.$at.after" overlay &&
      after="$(overlay_full_sig "$prefix.$at.after.stdout")" && [[ "$after" != "$before" ]]; do
      if (($(now_ms) >= deadline)); then
        STEP_KIND=fail
        WHY="после аккорда $name ($at-го шага) чтение ui.overlay не изменилось за $MIRROR_MS мс"
        return 1
      fi
      sleep "$POLL"
    done
    while keymap_sheet_pending "$prefix.$at.after.stdout"; do
      if (($(now_ms) >= deadline)); then
        STEP_KIND=fail
        WHY="после аккорда $name ($at-го шага) запись ждёт ответа службы keymap дольше $MIRROR_MS мс"
        return 1
      fi
      sleep "$POLL"
      ui_read "$profile" "$prefix.$at.after" overlay || true
    done
    if [[ "$name" != Enter ]] || ! keymap_sheet_left "$prefix.$at.before.stdout" "$prefix.$at.after.stdout"; then
      continue
    fi
    until ui_read "$profile" "$prefix.$at.saved" inspect && section_banner_shown "$prefix.$at.saved.stdout" &&
      ctl "$profile" "$prefix.$at.keymap" --json --timeout "$CTL_TIMEOUT_MS" keymap list &&
      keymap_sheet_saved "$prefix.$at.before.stdout" "$prefix.$at.keymap.stdout"; do
      if (($(now_ms) >= deadline)); then
        STEP_KIND=fail
        WHY="после $name ($at-го шага) sheet записи ушёл, а баннер раздела и новая привязка в query.keymap не появились за $MIRROR_MS мс"
        return 1
      fi
      sleep "$POLL"
    done
  done 5<"$prefix.chords"
  STEP_KIND=""
}

# Подпись query.keymap в <файл>: лидер, строки (контекст, последовательность, действие, args, источник) и
# диагностика каноническим JSON; монотонная version в подпись не входит.
keymap_sig() {
  /usr/bin/perl -MJSON::PP -MDigest::MD5=md5_hex -e '
    open my $fh, "<", $ARGV[0] or exit 2;
    local $/;
    my $k = JSON::PP->new->utf8->decode(<$fh>)->{ok}{keymap} or exit 2;
    delete $k->{version};
    print md5_hex(JSON::PP->new->utf8->canonical->encode($k)), "\n";
  ' "$1"
}

# Ячейка с шагом surface_key может записать keymap.toml и показать баннер раздела: до шагов запоминаются подпись
# query.keymap (SURFACE_KEYMAP) и байты keymap.toml профиля (<dir>/keymap-before.toml, SURFACE_KEYMAP_FILE 0 —
# файла нет). Иначе WHY.
SURFACE_KEYS=0
SURFACE_KEYMAP=""
SURFACE_KEYMAP_FILE=0
surface_keys_mark() {
  local dir="$1"
  WHY=""
  SURFACE_KEYMAP_FILE=0
  if [[ -f "$profile/config/keymap.toml" ]]; then
    cp "$profile/config/keymap.toml" "$dir/keymap-before.toml"
    SURFACE_KEYMAP_FILE=1
  fi
  if ! ctl "$profile" "$dir/keymap-before" --json --timeout "$CTL_TIMEOUT_MS" keymap list ||
    ! SURFACE_KEYMAP="$(keymap_sig "$dir/keymap-before.stdout")"; then
    WHY="query.keymap до шагов поверхности не прочитан: $(oneline "$dir/keymap-before.stdout")"
    return 1
  fi
}

# Поле панели (ключ zone.*), в которое пишет шаг set_field, переживает Escape вместе с текстом: Escape только
# возвращает панель в Навигацию, а суженный текстом список остаётся. Ключи таких полей ячейки — в SURFACE_FIELDS по
# одному на строку, панель с фокусом до шагов — в SURFACE_FIELD_PANEL; до шагов панель в Навигации. Поле наложения
# (ключ sheet.*, chrome.*) уходит вместе с наложением и сюда не входит. Иначе WHY.
SURFACE_FIELDS=""
SURFACE_FIELD_PANEL=""
surface_fields_mark() {
  local dir="$1" recipe="$2" steps="$3" n kind ck
  WHY=""
  SURFACE_FIELDS=""
  SURFACE_FIELD_PANEL=""
  while IFS=$'\t' read -r n kind <&4; do
    [[ "$kind" == field ]] || continue
    ck="$(recipe_plan field "$recipe" "$n" ck 2>"$dir/fields-mark.stderr")" || {
      WHY="ключ шага $n не прочитан: $(oneline "$dir/fields-mark.stderr")"
      return 1
    }
    [[ "$ck" == zone.* ]] || continue
    grep -qxF -- "$ck" <<<"$SURFACE_FIELDS" || SURFACE_FIELDS="${SURFACE_FIELDS:+$SURFACE_FIELDS$'\n'}$ck"
  done 4<"$steps"
  [[ -n "$SURFACE_FIELDS" ]] || return 0
  ctl "$profile" "$dir/fields-mode" --json --timeout "$CTL_TIMEOUT_MS" ui mode get || {
    WHY="ui mode до шагов поверхности не прочитан: $(oneline "$dir/fields-mode.stdout") $(oneline "$dir/fields-mode.stderr")"
    return 1
  }
  if [[ "$(jv "$dir/fields-mode.stdout" ok.ui.mode.mode 2>/dev/null || echo ?)" != navigation ]]; then
    WHY="до шагов поверхности панель не в Навигации: $(oneline "$dir/fields-mode.stdout")"
    return 1
  fi
  SURFACE_FIELD_PANEL="$(jv "$dir/fields-mode.stdout" ok.ui.mode.panel 2>/dev/null || echo null)"
}

# Поля SURFACE_FIELDS в чтении ui.inspect <файл> пусты и без фокуса: код 0. Иначе причина в WHY.
surface_fields_settled() {
  local file="$1" ck node value responder
  while IFS= read -r ck; do
    node="ok.ui.inspect.components[ck=$ck]"
    value="$(jv "$file" "$node.state.text_field.value" 2>/dev/null || echo "не читается")"
    responder="$(jv "$file" "$node.first_responder" 2>/dev/null || echo ?)"
    if [[ -n "$value" ]]; then
      WHY="поле $ck не пусто: «$value»"
      return 1
    fi
    if [[ "$responder" != false ]]; then
      WHY="поле $ck осталось первым ответчиком ($responder)"
      return 1
    fi
  done <<<"$SURFACE_FIELDS"
}

# Конец ячейки с set_field в поле панели (правило плана keymap-editor «Конец ячейки»): каждое поле очищается, пока
# оно в фокусе, затем Escape возвращает Навигацию к списку. Ожидание — пустые поля без фокуса, режим navigation у
# панели с фокусом до шагов и состав видимых узлов до шагов: сравнение по id режим, фокус и значение поля не
# различает. Ячейка без такого шага сюда не заходит. Иначе WHY и род в STEP_KIND.
surface_field_reset() {
  local dir="$1" ck at=0 deadline mode="" panel="" why=""
  STEP_KIND=broken
  WHY=""
  [[ -n "$SURFACE_FIELDS" ]] || return 0
  while IFS= read -r ck <&4; do
    at=$((at + 1))
    front_ok "$owner_pid" "$dir" || return 1
    ck_frame "$dir/field-reset-$at" "$ck" || return 1
    field_fill "$dir/field-reset-$at" "$ck" "" || {
      WHY="очистка поля после снимка: $WHY"
      return 1
    }
  done 4<<<"$SURFACE_FIELDS"
  front_ok "$owner_pid" "$dir" || return 1
  se_key "$KEY_ESC" "$dir/keys.log" || {
    WHY="Escape не отправлен: $(oneline "$dir/keys.log")"
    return 1
  }
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    why=""
    if ! ctl "$profile" "$dir/field-mode" --json --timeout "$CTL_TIMEOUT_MS" ui mode get; then
      why="ui mode не прочитан"
    else
      mode="$(jv "$dir/field-mode.stdout" ok.ui.mode.mode 2>/dev/null || echo ?)"
      panel="$(jv "$dir/field-mode.stdout" ok.ui.mode.panel 2>/dev/null || echo null)"
      if [[ "$mode" != navigation || "$panel" != "$SURFACE_FIELD_PANEL" ]]; then
        why="режим $mode у панели $panel, а не navigation у $SURFACE_FIELD_PANEL"
      elif ! ui_read "$profile" "$dir/field-left" inspect; then
        why="ui.inspect не прочитан"
      elif ! surface_fields_settled "$dir/field-left.stdout"; then
        why="$WHY"
      elif [[ "$(inspect_sig "$dir/field-left.stdout" ids || true)" != "$SURFACE_BASE" ]]; then
        why="состав окна не вернулся к составу до шагов поверхности"
      fi
    fi
    [[ -n "$why" ]] || break
    if (($(now_ms) >= deadline)); then
      STEP_KIND=fail
      WHY="за $MIRROR_MS мс после очистки поля и Escape: $why"
      return 1
    fi
    sleep "$POLL"
  done
  STEP_KIND=""
  WHY=""
}

# Шаги поверхности состояния в ячейке после её осей, по порядку рецепта. Состав видимых узлов до шагов — в
# SURFACE_BASE: по нему surface_close судит, что поверхность снята.
SURFACE_BASE=""
surface_open() {
  local dir="$1" recipe="$2" steps="$3" n kind
  STEP_KIND=broken
  WHY=""
  SURFACE_BASE=""
  SURFACE_KEYS=0
  front_ok "$owner_pid" "$dir" || return 1
  if ! ui_read "$profile" "$dir/surface-base" inspect ||
    ! SURFACE_BASE="$(inspect_sig "$dir/surface-base.stdout" ids)"; then
    WHY="ui.inspect до шагов поверхности не прочитан"
    return 1
  fi
  if grep -q $'\tkey$' "$steps"; then
    surface_keys_mark "$dir" || return 1
    SURFACE_KEYS=1
  fi
  surface_fields_mark "$dir" "$recipe" "$steps" || return 1
  while IFS=$'\t' read -r n kind <&4; do
    if [[ "$kind" == key ]]; then
      surface_keys "$recipe" "$n" "$dir/surface-$n" || {
        WHY="шаг $n рецепта: $WHY"
        return 1
      }
      continue
    fi
    if ! surface_step "$kind" "$recipe" "$n" "$dir/surface-$n"; then
      WHY="шаг $n рецепта: $WHY"
      return 1
    fi
  done 4<"$steps"
  STEP_KIND=""
}

# Конец ячейки с шагом surface_key (правило плана keymap-editor «Конец ячейки»): открытое наложение закрывает Escape,
# баннер раздела — его кнопка «Закрыть», keymap.toml возвращается к байтам до шагов (или к отсутствию файла) и
# применяется keymap reload; затем ожидание, пока подпись query.keymap и состав видимых узлов не вернутся к значениям
# до шагов. Если файл не менялся и подпись уже прежняя, ожидание кончается сразу. Байты файла сверяются отдельно.
# Ячейка без такого шага сюда не заходит. Иначе WHY.
surface_keys_reset() {
  local dir="$1" try deadline before ck="" sig="" ids=""
  STEP_KIND=broken
  WHY=""
  ((SURFACE_KEYS)) || return 0
  for try in 1 2 3; do
    ui_read "$profile" "$dir/keys-overlay-$try" overlay || {
      WHY="ui.overlay после снимка не прочитан"
      return 1
    }
    ! overlay_empty "$dir/keys-overlay-$try.stdout" || break
    before="$(overlay_full_sig "$dir/keys-overlay-$try.stdout" || true)"
    front_ok "$owner_pid" "$dir" || return 1
    se_key "$KEY_ESC" "$dir/keys.log" || {
      WHY="Escape не отправлен: $(oneline "$dir/keys.log")"
      return 1
    }
    deadline=$(($(now_ms) + MIRROR_MS))
    until ui_read "$profile" "$dir/keys-esc-$try" overlay &&
      [[ "$(overlay_full_sig "$dir/keys-esc-$try.stdout" || true)" != "$before" ]]; do
      (($(now_ms) < deadline)) || break
      sleep "$POLL"
    done
  done
  if ! ui_read "$profile" "$dir/keys-overlay-closed" overlay || ! overlay_empty "$dir/keys-overlay-closed.stdout"; then
    WHY="после Escape ui.overlay ещё показывает наложение или не прочитан"
    return 1
  fi
  ui_read "$profile" "$dir/keys-banner" inspect || {
    WHY="ui.inspect после снятия наложения не прочитан"
    return 1
  }
  ck="$(/usr/bin/perl -Mutf8 -MJSON::PP -e '
    open my $fh, "<", $ARGV[0] or exit 2;
    local $/;
    binmode STDOUT, ":utf8";
    for my $c (@{ JSON::PP->new->utf8->decode(<$fh>)->{ok}{ui}{inspect}{components} // [] }) {
      next unless $c->{visible} && ($c->{ck} // "") =~ /^zone\.[a-z]+\.part\.\d+\.body\.banner\.action\.\d+$/;
      if (($c->{label} // "") eq "Закрыть") { print $c->{ck}, "\n"; exit 0 }
    }
  ' "$dir/keys-banner.stdout")" || {
    WHY="кнопки баннера раздела в ui.inspect не разобраны"
    return 1
  }
  if [[ -n "$ck" ]]; then
    STEP_KIND=broken
    ck_frame "$dir/keys-banner-close" "$ck" || return 1
    # shellcheck disable=SC2086
    osascript -l JavaScript -e "$AX_CK_JS" "$owner_pid" $CK_FRAME press >"$dir/keys-banner-close.press.stdout" \
      2>"$dir/keys-banner-close.press.stderr" || {
      WHY="AXPress кнопки «Закрыть» баннера $ck не выполнен: $(oneline "$dir/keys-banner-close.press.stderr")"
      return 1
    }
  fi
  if ((SURFACE_KEYMAP_FILE)); then
    if ! cmp -s "$dir/keymap-before.toml" "$profile/config/keymap.toml"; then
      cp "$dir/keymap-before.toml" "$profile/config/keymap.toml"
      ctl "$profile" "$dir/keys-reload" --json --timeout "$CTL_TIMEOUT_MS" keymap reload || {
        WHY="keymap reload после возврата файла: $(oneline "$dir/keys-reload.stdout") $(oneline "$dir/keys-reload.stderr")"
        return 1
      }
    fi
  elif [[ -e "$profile/config/keymap.toml" ]]; then
    rm -f "$profile/config/keymap.toml"
    ctl "$profile" "$dir/keys-reload" --json --timeout "$CTL_TIMEOUT_MS" keymap reload || {
      WHY="keymap reload после удаления файла: $(oneline "$dir/keys-reload.stdout") $(oneline "$dir/keys-reload.stderr")"
      return 1
    }
  fi
  deadline=$(($(now_ms) + MIRROR_MS))
  until ctl "$profile" "$dir/keys-after" --json --timeout "$CTL_TIMEOUT_MS" keymap list &&
    sig="$(keymap_sig "$dir/keys-after.stdout")" && [[ "$sig" == "$SURFACE_KEYMAP" ]] &&
    # Текст поля панели держит список суженным до surface_field_reset: состав сверяет она.
    { [[ -n "$SURFACE_FIELDS" ]] || {
      ui_read "$profile" "$dir/keys-left" inspect &&
        ids="$(inspect_sig "$dir/keys-left.stdout" ids)" && [[ "$ids" == "$SURFACE_BASE" ]]
    }; }; do
    if (($(now_ms) >= deadline)); then
      if [[ "$sig" != "$SURFACE_KEYMAP" ]]; then
        WHY="за $MIRROR_MS мс query.keymap не вернулся к таблице до шагов поверхности"
      else
        WHY="за $MIRROR_MS мс состав окна не вернулся к составу до шагов поверхности после снятия наложения и баннера"
      fi
      return 1
    fi
    sleep "$POLL"
  done
  if ((SURFACE_KEYMAP_FILE)) && ! cmp -s "$dir/keymap-before.toml" "$profile/config/keymap.toml"; then
    WHY="байты keymap.toml после возврата не равны байтам до шагов поверхности"
    return 1
  fi
  if ((!SURFACE_KEYMAP_FILE)) && [[ -e "$profile/config/keymap.toml" ]]; then
    WHY="после возврата keymap.toml есть, а до шагов поверхности его не было"
    return 1
  fi
}

# Поверхность, открытую шагами ячейки, закрывает Escape: состав видимых узлов возвращается к составу до шагов.
# Состав, который шаги не меняли, Escape не получает. Иначе WHY.
surface_close() {
  local dir="$1" deadline
  WHY=""
  [[ -n "$SURFACE_BASE" ]] || return 0
  ui_read "$profile" "$dir/surface-left" inspect || {
    WHY="ui.inspect после снимка не прочитан"
    return 1
  }
  [[ "$(inspect_sig "$dir/surface-left.stdout" ids || true)" != "$SURFACE_BASE" ]] || return 0
  se_key "$KEY_ESC" "$dir/keys.log" || {
    WHY="Escape не отправлен: $(oneline "$dir/keys.log")"
    return 1
  }
  deadline=$(($(now_ms) + MIRROR_MS))
  until ui_read "$profile" "$dir/surface-closed" inspect &&
    [[ "$(inspect_sig "$dir/surface-closed.stdout" ids || true)" == "$SURFACE_BASE" ]]; do
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс после Escape состав окна не вернулся к составу до шагов поверхности"
      return 1
    fi
    sleep "$POLL"
  done
}

# Id проектов всех воркспейсов из ответа tree --all в <файл>, по одному на строку, по порядку.
project_ids() {
  /usr/bin/perl -MJSON::PP -e '
    open my $fh, "<", $ARGV[0] or exit 2;
    local $/;
    my $tree = JSON::PP->new->utf8->decode(<$fh>)->{ok}{value} or exit 2;
    print "$_->{id}\n" for sort { $a->{id} cmp $b->{id} } map { @{ $_->{projects} // [] } } @{ $tree->{workspaces} // [] };
  ' "$1"
}

# Проекты до шагов поверхности ячейки — в SURFACE_PROJECTS, показ тоста строки статуса — в SURFACE_TOAST (1 —
# есть). Иначе WHY.
SURFACE_PROJECTS=""
SURFACE_TOAST=0
surface_world_mark() {
  local dir="$1"
  WHY=""
  SURFACE_PROJECTS=""
  SURFACE_TOAST=0
  if ! ctl "$profile" "$dir/world-before" --json --timeout "$CTL_TIMEOUT_MS" tree --all ||
    ! SURFACE_PROJECTS="$(project_ids "$dir/world-before.stdout")"; then
    WHY="tree до шагов поверхности не прочитан: $(oneline "$dir/world-before.stderr")"
    return 1
  fi
  ui_read "$profile" "$dir/world-before-ui" inspect || {
    WHY="ui.inspect до шагов поверхности не прочитан"
    return 1
  }
  ! toast_shown "$dir/world-before-ui.stdout" || SURFACE_TOAST=1
}

# Шаг поверхности может менять мир: «Найти» формы каталога регистрирует находки. Следующая ячейка судит тот же мир,
# поэтому проекты, которых до шагов не было, после снятия поверхности убираются и забываются штатным CLI, окно
# доходит до ревизии забывания, а уведомления сброса уходят: часы потока, остановленные сценой, на это время
# пускаются. Уведомление, показанное до шагов, ушло бы вместе с ними — такой сброс не выполняется. Иначе WHY.
surface_world_reset() {
  local dir="$1" fresh deadline seen=""
  WHY=""
  ctl "$profile" "$dir/world-after" --json --timeout "$CTL_TIMEOUT_MS" tree --all || {
    WHY="tree после снятия поверхности не прочитан: $(oneline "$dir/world-after.stderr")"
    return 1
  }
  fresh="$(comm -13 <(printf '%s\n' "$SURFACE_PROJECTS") <(project_ids "$dir/world-after.stdout"))" || {
    WHY="проекты после снятия поверхности не прочитаны"
    return 1
  }
  [[ -n "$fresh" ]] || return 0
  if ((SURFACE_TOAST)); then
    WHY="до шагов поверхности строка статуса показывала уведомление: сброс мира снял бы и его"
    return 1
  fi
  # shellcheck disable=SC2086
  core_cmd "$profile" "$dir/world-remove" project remove $fresh --all || return 1
  # shellcheck disable=SC2086
  core_cmd "$profile" "$dir/world-forget" project forget $fresh --all || return 1
  log "проекты, зарегистрированные шагами поверхности, убраны и забыты: $(wc -l <<<"$fresh" | tr -d ' ')"
  deadline=$(($(now_ms) + MIRROR_MS))
  until ui_read "$profile" "$dir/world-settled" window &&
    seen="$(jv "$dir/world-settled.stdout" ok.ui.window.mirror_revision)" &&
    [[ "$seen" =~ ^[0-9]+$ ]] && ((seen >= REV)); do
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс ui.window не показал ревизию забывания $REV: ревизия зеркала ${seen:-?}"
      return 1
    fi
    sleep "$POLL"
  done
  # Уведомления сброса («Убрать из каталога», «Забыто») — простые, команды закрытия у них нет.
  ctl "$profile" "$dir/world-run" --json --timeout "$CTL_TIMEOUT_MS" ui notifications hold off || {
    WHY="ui notifications hold off: $(oneline "$dir/world-run.stdout") $(oneline "$dir/world-run.stderr")"
    return 1
  }
  deadline=$(($(now_ms) + RESET_TOAST_MS))
  until ui_read "$profile" "$dir/world-quiet" inspect && ! toast_shown "$dir/world-quiet.stdout"; do
    if (($(now_ms) >= deadline)); then
      WHY="за $RESET_TOAST_MS мс строка статуса не сняла уведомления сброса мира"
      return 1
    fi
    sleep "$POLL"
  done
  ctl "$profile" "$dir/world-hold" --json --timeout "$CTL_TIMEOUT_MS" ui notifications hold on || {
    WHY="ui notifications hold on: $(oneline "$dir/world-hold.stdout") $(oneline "$dir/world-hold.stderr")"
    return 1
  }
}

# Видимый тост строки статуса в чтении ui.inspect <файл>: код 0 — есть.
toast_shown() {
  /usr/bin/perl -MJSON::PP -e '
    open my $fh, "<", $ARGV[0] or exit 2;
    local $/;
    my @c = @{ JSON::PP->new->utf8->decode(<$fh>)->{ok}{ui}{inspect}{components} // [] };
    exit((grep { $_->{visible} && ($_->{ck} // "") eq "status.toast" } @c) ? 0 : 1);
  ' "$1"
}

# --- снимок композиции палитры ---

# Окна экрана спереди назад: CGWindowListCopyWindowInfo, только показанные, без рабочего стола.
LIST_WINDOWS_JS='ObjC.import("CoreGraphics");
function run() {
  const all = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(1 | 16, 0)));
  return JSON.stringify(all.map((w) => ({ kCGWindowNumber: w.kCGWindowNumber, kCGWindowOwnerPID: w.kCGWindowOwnerPID,
    kCGWindowLayer: w.kCGWindowLayer, kCGWindowBounds: w.kCGWindowBounds })));
}'

# Поверхность состояния по реестру.
state_surface() {
  awk -v id="$1" '
    /^\[\[/ { cur = "" }
    $1 == "id" { v = $3; gsub(/"/, "", v); cur = v }
    $1 == "surface" && cur == id { v = $3; gsub(/"/, "", v); print v; exit }
  ' "$registry"
}

# Пара окон владельца перед снимком: ui.window в <prefix>.window.stdout, список окон экрана и оракул pair с
# ожиданием open или closed. Код оракула — в PAIR_CODE (1 — снимок не годится, 3 — дефект палитры), причина — в WHY.
PAIR_CODE=""
palette_pair() {
  local prefix="$1" expect="$2" code=0
  PAIR_CODE=1
  WHY=""
  ui_read "$profile" "$prefix.window" window || {
    WHY="ui.window не прочитан: $(oneline "$prefix.window.stdout")"
    return 1
  }
  osascript -l JavaScript -e "$LIST_WINDOWS_JS" >"$prefix.listed.json" 2>"$prefix.listed.stderr" || {
    WHY="список окон экрана не прочитан: $(oneline "$prefix.listed.stderr")"
    return 1
  }
  "$oracle_bin" pair --window "$prefix.window.stdout" --listed "$prefix.listed.json" --palette "$expect" \
    --scale "$SCALE" >"$prefix.pair.stdout" 2>"$prefix.pair.stderr" || code=$?
  PAIR_CODE=$code
  if [[ $code -ne 0 ]]; then
    WHY="пара окон ($expect), код $code: $(oneline "$prefix.pair.stdout") $(oneline "$prefix.pair.stderr")"
    return 1
  fi
}

# Указатель уводится за окно владельца (кадр ui.window <window>) событием движения мыши в угол главного экрана
# вне окна: паспорт снят без наведения, а указатель владельца над окном дал бы заливку :hover в снимке продукта.
# Событие, а не перенос курсора: перенос не присылает окну mouseExited. Сбой — fatal.
PARK_JS='function run(argv) {
  ObjC.import("CoreGraphics");
  const [x, y, w, h] = argv[0].split(",").map(Number);
  const screen = $.CGDisplayBounds($.CGMainDisplayID());
  const sw = screen.size.width, sh = screen.size.height, m = 2;
  const corners = [[m, sh - m], [sw - m, sh - m], [m, m], [sw - m, m]];
  const out = corners.find(([cx, cy]) => cx < x || cx >= x + w || cy < y || cy >= y + h);
  if (!out) throw new Error("все углы экрана под окном");
  $.CGEventPost($.kCGHIDEventTap, $.CGEventCreateMouseEvent(null, $.kCGEventMouseMoved, $.CGPointMake(out[0], out[1]), $.kCGMouseButtonLeft));
  return out.join(",");
}'
park_pointer() {
  local what="$1" cur="$2" window="$3" region
  region="$("$oracle_bin" region --window "$window" 2>"$cur.park.stderr")" ||
    fatal "$what: область окна для увода указателя не построена: $(oneline "$cur.park.stderr")"
  osascript -l JavaScript -e "$PARK_JS" "$region" >"$cur.park.stdout" 2>>"$cur.park.stderr" ||
    fatal "$what: указатель не уведён за окно: $(oneline "$cur.park.stderr")"
}

# Снимок области окна владельца (кадр ui.window <window>) screencapture -R в sRGB: <cur>.png; сбой — fatal.
region_capture() {
  local what="$1" cur="$2" window="$3" region
  park_pointer "$what" "$cur" "$window"
  region="$("$oracle_bin" region --window "$window" 2>"$cur.region.stderr")" ||
    fatal "$what: область снимка не построена: $(oneline "$cur.region.stderr")"
  /usr/sbin/screencapture -x -R "$region" "$cur.raw.png" >"$cur.capture.log" 2>&1 ||
    fatal "$what: screencapture -R $region отказал: $(oneline "$cur.capture.log")"
  [[ -s "$cur.raw.png" ]] || fatal "$what: screencapture -R $region не записал PNG"
  sips --matchTo "$SRGB_PROFILE" "$cur.raw.png" --out "$cur.png" >"$cur.sips.log" 2>&1 ||
    fatal "$what: sips не перевёл PNG в sRGB: $(oneline "$cur.sips.log")"
}

# Подпись палитры в ui.overlay: вид наложения, запрос, категория и выбранная строка.
overlay_sig() {
  printf '%s|%s|%s|%s' "$(jv "$1" ok.ui.overlay.kind || echo -)" "$(jv "$1" ok.ui.overlay.palette.query || echo -)" \
    "$(jv "$1" ok.ui.overlay.palette.category || echo -)" "$(jv "$1" ok.ui.overlay.palette.selected || echo -)"
}

# Опрос ui.overlay до подписи, отличной от before, не дольше MIRROR_MS; подпись — в SIG, иначе WHY.
SIG=""
overlay_changed() {
  local prefix="$1" before="$2" deadline
  SIG=""
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if ui_read "$profile" "$prefix" overlay; then
      SIG="$(overlay_sig "$prefix.stdout")"
      [[ "$SIG" != "$before" ]] && return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс ui.overlay не изменился: ${SIG:-не прочитан}"
      return 1
    fi
    sleep "$POLL"
  done
}

# Основа контрольных пикселей: палитра закрыта по ui.overlay и паре окон, два совпавших снимка области подряд —
# <dir>/base.png. Отказ — причина в WHY и род в STEP_KIND: fail — палитра видима, broken — ошибка исполнения.
palette_base() {
  local state="$1" cell="$2" dir="$3" n=0 cur prev="" deadline
  STEP_KIND=broken
  ui_read "$profile" "$dir/closed-overlay" overlay || {
    WHY="ui.overlay не прочитан: $(oneline "$dir/closed-overlay.stdout")"
    return 1
  }
  if [[ "$(jv "$dir/closed-overlay.stdout" ok.ui.overlay.kind || echo ?)" != null ]]; then
    STEP_KIND=fail
    WHY="до открытия палитры ui.overlay — $(jv "$dir/closed-overlay.stdout" ok.ui.overlay.kind || echo ?)"
    return 1
  fi
  deadline=$(($(now_ms) + SETTLE_MS))
  while :; do
    n=$((n + 1))
    cur="$dir/base-$n"
    if ! palette_pair "$cur" closed; then
      [[ "$PAIR_CODE" == 3 ]] && STEP_KIND=fail
      return 1
    fi
    region_capture "$state $cell: основа" "$cur" "$cur.window.stdout"
    if [[ -n "$prev" ]] && cmp -s "$prev.png" "$cur.png"; then
      cp "$cur.png" "$dir/base.png"
      return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $SETTLE_MS мс два снимка области до открытия палитры подряд не совпали ($n снимк.)"
      return 1
    fi
    prev="$cur"
  done
}

# Открытие палитры шагами рецепта, отложенными prepare_state (<recipe dir>/palette.steps: номер шага и строка
# плана). Свидетель каждого шага — новая подпись ui.overlay, после шагов наложение — палитра. Отказ — WHY и
# STEP_KIND, как у keyboard_step.
palette_open() {
  local dir="$1" recipe="$2" steps="$3" n line m=0 before
  while IFS=$'\t' read -r n line <&4; do
    m=$((m + 1))
    STEP_KIND=broken
    ui_read "$profile" "$dir/open-$m.before" overlay || {
      WHY="ui.overlay перед шагом $n не прочитан: $(oneline "$dir/open-$m.before.stdout")"
      return 1
    }
    before="$(overlay_sig "$dir/open-$m.before.stdout")"
    keyboard_step "$line" "$recipe" "$n" "$dir" "$dir/open-$m" || {
      WHY="шаг $n рецепта: $WHY"
      return 1
    }
    overlay_changed "$dir/open-$m.overlay" "$before" || {
      STEP_KIND=fail
      WHY="шаг $n рецепта (${line#\!}): $WHY"
      return 1
    }
  done 4<"$steps"
  if [[ "${SIG%%|*}" != palette ]]; then
    STEP_KIND=fail
    WHY="после шагов рецепта ui.overlay — ${SIG%%|*}, а не палитра"
    return 1
  fi
}

# Закрытие палитры после снимка: Escape, ui.overlay без наложения и пара окон без палитры. Отказ — WHY и
# STEP_KIND.
palette_close() {
  local dir="$1" before
  STEP_KIND=broken
  ui_read "$profile" "$dir/close-before" overlay || {
    WHY="ui.overlay перед закрытием не прочитан: $(oneline "$dir/close-before.stdout")"
    return 1
  }
  before="$(overlay_sig "$dir/close-before.stdout")"
  front_ok "$owner_pid" "$dir" || return 1
  se_key "$KEY_ESC" "$dir/close-keys.log" || {
    WHY="Escape не отправлен: $(oneline "$dir/close-keys.log")"
    return 1
  }
  if ! overlay_changed "$dir/close-overlay" "$before" || [[ "${SIG%%|*}" != null ]]; then
    STEP_KIND=fail
    WHY="Escape не закрыл палитру: ${WHY:-ui.overlay — ${SIG%%|*}}"
    return 1
  fi
  if ! palette_pair "$dir/close" closed; then
    [[ "$PAIR_CODE" == 3 ]] && STEP_KIND=fail
    return 1
  fi
}

# Подсказка which-key набранного префикса в ui.overlay: чтение — <prefix>.stdout, префикс — канонический JSON
# want. Нет подсказки или префикс другой — 1 и причина в WHY.
which_shown() {
  local prefix="$1" want="$2" seen
  WHY=""
  ui_read "$profile" "$prefix" overlay || {
    WHY="ui.overlay не прочитан: $(oneline "$prefix.stdout")"
    return 1
  }
  seen="$(jv "$prefix.stdout" ok.ui.overlay.which_key.prefix || echo нет)"
  if [[ "$seen" != "$want" ]]; then
    WHY="ui.overlay — which_key.prefix $seen, а не $want"
    return 1
  fi
}

# Префикс which-key отложенными шагами key рецепта (<recipe dir>/which.steps: номер шага и строка плана). До
# первого шага ui.overlay без наложения и без подсказки, свидетель последнего — which_key.prefix из аккордов шагов
# не дольше MIRROR_MS. Префикс — в WHICH_PREFIX. Отказ — WHY и STEP_KIND, как у keyboard_step.
WHICH_PREFIX=""
which_open() {
  local dir="$1" steps="$2" n line m=0 kind code mods name place chords=() deadline
  STEP_KIND=broken
  WHICH_PREFIX=""
  ui_read "$profile" "$dir/which-before" overlay || {
    WHY="ui.overlay перед префиксом не прочитан: $(oneline "$dir/which-before.stdout")"
    return 1
  }
  if [[ "$(jv "$dir/which-before.stdout" ok.ui.overlay.kind || echo ?)" != null ]] ||
    [[ "$(jv "$dir/which-before.stdout" ok.ui.overlay.which_key || echo null)" != null ]]; then
    STEP_KIND=fail
    WHY="до префикса ui.overlay — $(oneline "$dir/which-before.stdout")"
    return 1
  fi
  while IFS=$'\t' read -r n line <&4; do
    m=$((m + 1))
    read -r kind code mods name place <<<"$line"
    chords+=("$name")
    front_ok "$owner_pid" "$dir" || return 1
    se_chord "$code" "$mods" "$dir/which-$m.keys.log" || {
      WHY="шаг $n рецепта: аккорд $name не отправлен: $(oneline "$dir/which-$m.keys.log")"
      return 1
    }
  done 4<"$steps"
  ((${#chords[@]})) || {
    WHY="в рецепте нет шага key"
    return 1
  }
  WHICH_PREFIX="$(printf '%s\n' "${chords[@]}" | /usr/bin/perl -MJSON::PP -e 'chomp(my @c = <STDIN>); print JSON::PP->new->canonical->encode(\@c)')"
  deadline=$(($(now_ms) + MIRROR_MS))
  until which_shown "$dir/which-shown" "$WHICH_PREFIX"; do
    if (($(now_ms) >= deadline)); then
      STEP_KIND=fail
      WHY="за $MIRROR_MS мс после префикса ${chords[*]} подсказка не появилась: $WHY"
      return 1
    fi
    sleep "$POLL"
  done
}

# Снятие префикса после снимка: Escape, ui.overlay без which_key не дольше MIRROR_MS. Отказ — WHY и STEP_KIND.
which_close() {
  local dir="$1" deadline
  STEP_KIND=broken
  front_ok "$owner_pid" "$dir" || return 1
  se_key "$KEY_ESC" "$dir/which-close-keys.log" || {
    WHY="Escape не отправлен: $(oneline "$dir/which-close-keys.log")"
    return 1
  }
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if ui_read "$profile" "$dir/which-closed" overlay &&
      [[ "$(jv "$dir/which-closed.stdout" ok.ui.overlay.which_key || echo null)" == null ]] &&
      [[ "$(jv "$dir/which-closed.stdout" ok.ui.overlay.kind || echo ?)" == null ]]; then
      return 0
    fi
    if (($(now_ms) >= deadline)); then
      STEP_KIND=fail
      WHY="за $MIRROR_MS мс Escape не снял префикс: ui.overlay — $(oneline "$dir/which-closed.stdout")"
      return 1
    fi
    sleep "$POLL"
  done
}

# Ожидаемые метки состояния: пары «текст, ключ цели» по порядку целей одной строкой JSON. Текст — typed и remaining
# узлов hints.item.{n} паспорта по номеру цели, цель номера n — n-я цель композиции паспорта в порядке прототипа:
# кнопки заголовка, части зон левой, центральной, нижней и правой (вкладки, затем кнопки строки вкладок), строка
# статуса. Два источника независимы от продукта: номер метки и её цель сводит только порядок.
hints_expect() {
  /usr/bin/perl -MJSON::PP -e '
    open my $fh, "<", $ARGV[0] or die "$ARGV[0]: $!\n";
    local $/;
    my $p = JSON::PP->new->utf8->decode(<$fh>);
    my $c = $p->{composition};
    my @targets = @{ $c->{titlebar} // [] };
    for my $zone (qw(left center bottom right)) {
      my $n = 0;
      for my $part (@{ $c->{zones}{$zone} // [] }) {
        $n++;
        push @targets, map { "zone.$zone.part.$n.tabs.tab.$_" } 1 .. scalar @{ $part->{tabs} // [] };
        push @targets, map { "zone.$zone.part.$n.tabs.$_" } @{ $part->{tools} // [] };
      }
    }
    push @targets, @{ $c->{statusline} // [] };
    my (%text, @order);
    for my $e (@{ $p->{elements} }) {
      next unless $e->{ck} =~ /^hints\.item\.(\d+)(?:\.(typed|remaining))?$/;
      push @order, $1 unless defined $2;
      $text{$1}{$2} = $e->{text} if defined $2;
    }
    my @out;
    for my $n (sort { $a <=> $b } @order) {
      die "у метки $n нет цели в композиции паспорта\n" if $n > @targets;
      push @out, [ ($text{$n}{typed} // "") . ($text{$n}{remaining} // ""), $targets[ $n - 1 ] ];
    }
    print JSON::PP->new->canonical->encode(\@out), "\n";
  ' "$1"
}

# Метки в ui.overlay: чтение — <prefix>.stdout, набор — typed. Нет меток или набор другой — 1 и причина в WHY.
hints_shown() {
  local prefix="$1" typed="$2" seen
  WHY=""
  ui_read "$profile" "$prefix" overlay || {
    WHY="ui.overlay не прочитан: $(oneline "$prefix.stdout")"
    return 1
  }
  seen="$(jv "$prefix.stdout" ok.ui.overlay.kind || echo ?)"
  if [[ "$seen" != hints ]]; then
    WHY="ui.overlay — вид $seen, а не hints"
    return 1
  fi
  seen="$(jv "$prefix.stdout" ok.ui.overlay.hints.typed || echo ?)"
  if [[ "$seen" != "$typed" ]]; then
    WHY="ui.overlay — набор «$seen», а не «$typed»"
    return 1
  fi
}

# Метки отложенным шагом hints рецепта (HINTS_STEP: «!hints коды набора»): до клавиши f ui.overlay без наложения,
# после неё — метки с пустым набором, после каждого знака — набор до этого знака, каждое не дольше MIRROR_MS.
# Затем состав меток (текст и цель по порядку) сверяется с ожиданием паспорта <passport>. Отказ — WHY и STEP_KIND.
hints_open() {
  local dir="$1" recipe="$2" passport="$3" typed want="" code m=0 deadline seen expect
  STEP_KIND=broken
  typed="$(recipe_plan typed "$recipe")" || {
    WHY="набор шага hints не прочитан"
    return 1
  }
  ui_read "$profile" "$dir/hints-before" overlay || {
    WHY="ui.overlay перед метками не прочитан: $(oneline "$dir/hints-before.stdout")"
    return 1
  }
  if [[ "$(jv "$dir/hints-before.stdout" ok.ui.overlay.kind || echo ?)" != null ]]; then
    STEP_KIND=fail
    WHY="до меток ui.overlay — $(oneline "$dir/hints-before.stdout")"
    return 1
  fi
  # Клавиша входа f, затем знаки набора: код каждого — из плана шага.
  for code in 3 ${HINTS_STEP#!hints}; do
    m=$((m + 1))
    ((m == 1)) || want="${typed:0:m-1}"
    front_ok "$owner_pid" "$dir" || return 1
    se_key "$code" "$dir/hints-$m.keys.log" || {
      WHY="клавиша $m меток не отправлена: $(oneline "$dir/hints-$m.keys.log")"
      return 1
    }
    deadline=$(($(now_ms) + MIRROR_MS))
    until hints_shown "$dir/hints-$m" "$want"; do
      if (($(now_ms) >= deadline)); then
        STEP_KIND=fail
        if ((m == 1)); then
          WHY="за $MIRROR_MS мс после f метки не открылись: $WHY"
        else
          WHY="за $MIRROR_MS мс после набора «$want» метки его не показали: $WHY"
        fi
        return 1
      fi
      sleep "$POLL"
    done
  done
  expect="$(hints_expect "$passport" 2>"$dir/hints-expect.stderr")" || {
    WHY="ожидание меток по паспорту не построено: $(oneline "$dir/hints-expect.stderr")"
    return 1
  }
  printf '%s\n' "$expect" >"$dir/hints-expect.json"
  seen="$(/usr/bin/perl -MJSON::PP -e '
    open my $fh, "<", $ARGV[0] or exit 2;
    local $/;
    my $o = JSON::PP->new->utf8->decode(<$fh>)->{ok}{ui}{overlay}{hints}{labels} // [];
    print JSON::PP->new->canonical->encode([ map { [ $_->{text}, $_->{target} ] } @$o ]), "\n";
  ' "$dir/hints-$m.stdout")" || {
    WHY="метки ui.overlay не разобраны"
    return 1
  }
  if [[ "$seen" != "$expect" ]]; then
    STEP_KIND=fail
    WHY="метки ui.overlay $(printf '%s' "$seen" | cut -c 1-300) против паспорта $(printf '%s' "$expect" | cut -c 1-300)"
    return 1
  fi
  HINTS_TYPED="$want"
}

# Отмена меток после снимка: Escape, ui.overlay без наложения не дольше MIRROR_MS. Отказ — WHY и STEP_KIND.
hints_close() {
  local dir="$1" deadline
  STEP_KIND=broken
  front_ok "$owner_pid" "$dir" || return 1
  se_key "$KEY_ESC" "$dir/hints-close-keys.log" || {
    WHY="Escape не отправлен: $(oneline "$dir/hints-close-keys.log")"
    return 1
  }
  deadline=$(($(now_ms) + MIRROR_MS))
  until ui_read "$profile" "$dir/hints-closed" overlay &&
    [[ "$(jv "$dir/hints-closed.stdout" ok.ui.overlay.kind || echo ?)" == null ]]; do
    if (($(now_ms) >= deadline)); then
      STEP_KIND=fail
      WHY="за $MIRROR_MS мс Escape не закрыл метки: ui.overlay — $(oneline "$dir/hints-closed.stdout")"
      return 1
    fi
    sleep "$POLL"
  done
}

# Командная строка в ui.overlay: чтение — <prefix>.stdout, текст поля — text. Нет строки или текст другой — 1 и
# причина в WHY.
cmdline_shown() {
  local prefix="$1" text="$2" seen
  WHY=""
  ui_read "$profile" "$prefix" overlay || {
    WHY="ui.overlay не прочитан: $(oneline "$prefix.stdout")"
    return 1
  }
  seen="$(jv "$prefix.stdout" ok.ui.overlay.kind || echo ?)"
  if [[ "$seen" != cmdline ]]; then
    WHY="ui.overlay — вид $seen, а не cmdline"
    return 1
  fi
  seen="$(jv "$prefix.stdout" ok.ui.overlay.cmdline.text || echo ?)"
  if [[ "$seen" != "$text" ]]; then
    WHY="ui.overlay — текст строки «$seen», а не «$text»"
    return 1
  fi
}

# Командная строка отложенными шагами key рецепта (<recipe dir>/cmdline.steps: номер шага и строка плана). До
# первого шага ui.overlay без наложения, после последнего — вид cmdline с пустым текстом не дольше MIRROR_MS.
# Отказ — WHY и STEP_KIND, как у keyboard_step.
cmdline_open() {
  local dir="$1" steps="$2" n line m=0 kind code mods name place deadline
  STEP_KIND=broken
  ui_read "$profile" "$dir/cmdline-before" overlay || {
    WHY="ui.overlay перед командной строкой не прочитан: $(oneline "$dir/cmdline-before.stdout")"
    return 1
  }
  if [[ "$(jv "$dir/cmdline-before.stdout" ok.ui.overlay.kind || echo ?)" != null ]]; then
    STEP_KIND=fail
    WHY="до командной строки ui.overlay — $(oneline "$dir/cmdline-before.stdout")"
    return 1
  fi
  while IFS=$'\t' read -r n line <&4; do
    m=$((m + 1))
    read -r kind code mods name place <<<"$line"
    front_ok "$owner_pid" "$dir" || return 1
    se_chord "$code" "$mods" "$dir/cmdline-$m.keys.log" || {
      WHY="шаг $n рецепта: аккорд $name не отправлен: $(oneline "$dir/cmdline-$m.keys.log")"
      return 1
    }
  done 4<"$steps"
  ((m)) || {
    WHY="в рецепте нет шага key"
    return 1
  }
  deadline=$(($(now_ms) + MIRROR_MS))
  until cmdline_shown "$dir/cmdline-shown" ""; do
    if (($(now_ms) >= deadline)); then
      STEP_KIND=fail
      WHY="за $MIRROR_MS мс после клавиши $name командная строка не открылась: $WHY"
      return 1
    fi
    sleep "$POLL"
  done
}

# Закрытие командной строки после снимка: Escape, ui.overlay без наложения не дольше MIRROR_MS. Отказ — WHY и
# STEP_KIND.
cmdline_close() {
  local dir="$1" deadline
  STEP_KIND=broken
  front_ok "$owner_pid" "$dir" || return 1
  se_key "$KEY_ESC" "$dir/cmdline-close-keys.log" || {
    WHY="Escape не отправлен: $(oneline "$dir/cmdline-close-keys.log")"
    return 1
  }
  deadline=$(($(now_ms) + MIRROR_MS))
  until ui_read "$profile" "$dir/cmdline-closed" overlay &&
    [[ "$(jv "$dir/cmdline-closed.stdout" ok.ui.overlay.kind || echo ?)" == null ]]; do
    if (($(now_ms) >= deadline)); then
      STEP_KIND=fail
      WHY="за $MIRROR_MS мс Escape не закрыл командную строку: ui.overlay — $(oneline "$dir/cmdline-closed.stdout")"
      return 1
    fi
    sleep "$POLL"
  done
}

# Сверка паспорта палитры по снимку композиции: перед каждым снимком пара окон (палитра над владельцем), снимок
# области окна владельца, conform над парой снимков подряд, затем controls принятого снимка против основы
# <dir>/base.png. Итог — snap_code и snap_reason, как у conform_snapshot; код 3 controls — дефект продукта, его
# причина — в CONTROLS_FAIL.
CONTROLS_FAIL=""
palette_snapshot() {
  local state="$1" cell="$2" dir="$3" t0 n=0 code prev="" elapsed cur
  snap_code=""
  snap_reason=""
  CONTROLS_FAIL=""
  t0="$(now_ms)"
  while :; do
    n=$((n + 1))
    cur="$dir/$n"
    if ! palette_pair "$cur" open; then
      snap_code="$PAIR_CODE"
      snap_reason="$WHY"
      log "$state $cell: $snap_reason"
      return 0
    fi
    ui_read "$profile" "$cur.inspect" inspect ||
      fatal "$state $cell: ui.inspect не прочитан: $(oneline "$cur.inspect.stdout")"
    region_capture "$state $cell" "$cur" "$cur.window.stdout"
    if [[ -n "$prev" ]]; then
      elapsed=$(($(now_ms) - t0))
      code=0
      "$oracle_bin" conform --passport "$passports/$state/$cell.json" --inspect "$cur.inspect.stdout" \
        --window "$cur.window.stdout" --png "$cur.png" --registry "$registry" --calibration "$calibration" \
        --previous-window "$prev.window.stdout" --previous-png "$prev.png" --elapsed-ms "$elapsed" \
        >"$cur.report.json" 2>"$cur.oracle.stderr" || code=$?
      case $code in
        0 | 3)
          snap_code=$code
          snap_reason="$(jv "$cur.report.json" reason || oneline "$cur.oracle.stderr")"
          cp "$cur.report.json" "$dir/report.json"
          log "$state $cell: код оракула $code за $n снимк., $snap_reason"
          code=0
          "$oracle_bin" controls --passport "$passports/$state/$cell.json" --window "$cur.window.stdout" \
            --base "$dir/base.png" --png "$cur.png" >"$dir/controls.json" 2>"$dir/controls.stderr" || code=$?
          log "$state $cell: controls — код $code, $(oneline "$dir/controls.json")"
          case $code in
            0) ;;
            3) CONTROLS_FAIL="контрольные пиксели: $(jv "$dir/controls.json" reason || oneline "$dir/controls.stderr")" ;;
            *)
              snap_code=1
              snap_reason="controls — ошибка исполнения (код $code): $(jv "$dir/controls.json" reason || oneline "$dir/controls.stderr")"
              ;;
          esac
          return 0
          ;;
        4)
          if [[ "$(jv "$cur.report.json" retry || echo false)" != true ]]; then
            snap_code=4
            snap_reason="отрисовка не наблюдалась: $(oneline "$cur.oracle.stderr")"
            log "$state $cell: $snap_reason"
            return 0
          fi
          ;;
        *)
          snap_code=$code
          snap_reason="оракул — ошибка исполнения (код $code): $(oneline "$cur.oracle.stderr")"
          log "$state $cell: $snap_reason"
          return 0
          ;;
      esac
    fi
    prev="$cur"
  done
}

# Шаг мира рецепта штатным CLI: move — перенос проекта шага в воркспейс шага (project move), restore — возврат
# убранного проекта шага в каталог (project restore), register — поиск в каталоге фикстуры шага (project scan) в
# воркспейсе маршрута, cause — причина сцены ставится или снимается
# служебной causes set, prefs — показ внимания других воркспейсов параметром workspaces.cross_attention через
# config set (settings.toml профиля сцены: после шага сцена не чиста, следующее состояние берёт новый профиль). Записи названы именами
# сцены. Отказ — причина в WHY
# и род в STEP_KIND: fail — продукт отказал в команде, broken — ошибка исполнения.
world_step() {
  local kind="$1" recipe="$2" n="$3" prefix="$4" name to project target folder
  STEP_KIND=broken
  WHY=""
  REV=""
  case "$kind" in
    move)
      name="$(recipe_plan field "$recipe" "$n" project 2>"$prefix.stderr")" &&
        to="$(recipe_plan field "$recipe" "$n" to 2>>"$prefix.stderr")" || {
        WHY="поля шага переноса не прочитаны: $(oneline "$prefix.stderr")"
        return 1
      }
      ctl "$profile" "$prefix.tree" --json tree --all || {
        WHY="tree не прочитан: $(oneline "$prefix.tree.stderr")"
        return 1
      }
      project="$(world_plan id "$scene" "$prefix.tree.stdout" project "$name")" &&
        target="$(world_plan id "$scene" "$prefix.tree.stdout" workspace "$to")" || {
        WHY="записи шага переноса не найдены в tree"
        return 1
      }
      if [[ "$project" == error:* || "$target" == error:* ]]; then
        WHY="${project#error: } ${target#error: }"
        return 1
      fi
      core_cmd "$profile" "$prefix" project move "$project" --to "$target" --all || {
        [[ "$(jv "$prefix.stdout" err.code 2>/dev/null || true)" == "" ]] || STEP_KIND=fail
        return 1
      }
      ;;
    restore)
      name="$(recipe_plan field "$recipe" "$n" project 2>"$prefix.stderr")" || {
        WHY="поле шага возврата не прочитано: $(oneline "$prefix.stderr")"
        return 1
      }
      # tree убранных проектов не показывает: id берётся из раздела removed каталога воркспейса маршрута.
      ctl "$profile" "$prefix.removed" --json --timeout "$CTL_TIMEOUT_MS" project list --section removed \
        --workspace "$ws" || {
        WHY="project list --section removed: $(oneline "$prefix.removed.stdout") $(oneline "$prefix.removed.stderr")"
        return 1
      }
      project="$(/usr/bin/perl -MJSON::PP -e 'my ($file, $name) = @ARGV; open my $fh, "<", $file or exit 1;
        local $/; my $v = JSON::PP->new->utf8->decode(<$fh>); utf8::decode($name);
        my ($row) = grep { $_->{title} eq $name } @{ $v->{ok}{value}{rows} // [] }; exit 1 unless $row;
        print "$row->{id}\n"' "$prefix.removed.stdout" "$name")" || {
        WHY="убранного проекта «$name» нет в разделе removed воркспейса $ws"
        return 1
      }
      core_cmd "$profile" "$prefix" project restore "$project" --all || {
        [[ "$(jv "$prefix.stdout" err.code 2>/dev/null || true)" == "" ]] || STEP_KIND=fail
        return 1
      }
      ;;
    register)
      name="$(recipe_plan field "$recipe" "$n" fixture 2>"$prefix.stderr")" &&
        folder="$(world_plan fixture "$scene" - "$name")" || {
        WHY="фикстура шага не прочитана: $(oneline "$prefix.stderr")"
        return 1
      }
      if [[ "$folder" == error:* || ! -d "$folder" ]]; then
        WHY="каталог фикстуры $name не подготовлен: ${folder#error: }"
        return 1
      fi
      core_cmd "$profile" "$prefix" project scan "$folder" --workspace "$ws" || {
        [[ "$(jv "$prefix.stdout" err.code 2>/dev/null || true)" == "" ]] || STEP_KIND=fail
        return 1
      }
      ;;
    cause)
      name="$(recipe_plan field "$recipe" "$n" cause 2>"$prefix.stderr")" &&
        to="$(recipe_plan field "$recipe" "$n" on 2>>"$prefix.stderr")" || {
        WHY="поля шага причины не прочитаны: $(oneline "$prefix.stderr")"
        return 1
      }
      ctl "$profile" "$prefix.tree" --json tree --all || {
        WHY="tree не прочитан: $(oneline "$prefix.tree.stderr")"
        return 1
      }
      CAUSE_SET+=("$name=$to")
      world_plan causes "$scene" "$prefix.tree.stdout" "${CAUSE_SET[@]}" >"$prefix.causes.json" || {
        WHY="файл причин не построен"
        return 1
      }
      if [[ "$(head -c 6 "$prefix.causes.json")" == error: ]]; then
        WHY="$(oneline "$prefix.causes.json")"
        return 1
      fi
      # causes set заменяет весь набор фикстуры: файл несёт все стоящие причины сцены.
      ctl "$profile" "$prefix" --json --timeout "$CTL_TIMEOUT_MS" causes set "$prefix.causes.json" || {
        [[ "$(jv "$prefix.stdout" err.code 2>/dev/null || true)" == "" ]] || STEP_KIND=fail
        WHY="causes set: $(oneline "$prefix.stdout") $(oneline "$prefix.stderr")"
        return 1
      }
      REV="$(jv "$prefix.stdout" ok.revision 2>/dev/null || true)"
      ;;
    prefs)
      to="$(recipe_plan field "$recipe" "$n" on 2>"$prefix.stderr")" || {
        WHY="поле шага настройки не прочитано: $(oneline "$prefix.stderr")"
        return 1
      }
      # Поле шага Perl печатает числом: true — 1, false — 0. Ответ config set приходит после применения
      # снимка окном: ui.window следующего шага уже видит значение.
      [[ "$to" == 1 ]] && to=true || to=false
      ctl "$profile" "$prefix" --json --timeout "$CTL_TIMEOUT_MS" config set workspaces.cross_attention "$to" || {
        [[ "$(jv "$prefix.stdout" err.code 2>/dev/null || true)" == "" ]] || STEP_KIND=fail
        WHY="config set workspaces.cross_attention $to: $(oneline "$prefix.stdout") $(oneline "$prefix.stderr")"
        return 1
      }
      ;;
    *)
      WHY="шаг мира $kind не разобран"
      return 1
      ;;
  esac
  STEP_KIND=""
}

# Состояние рецепта на чистой сцене: размер окна рецепта, шаги штатным CLI, постусловия по query.layout или, на
# Home, по ui.inspect. Размер окна — в STATE_W и STATE_H, нажатие последнего шага — в PRESS_OP, PRESS_STRIP и
# PRESS_MENU_CK. Отказ — причина в WHY и род в STEP_KIND: fail — продукт отказал в шаге или постусловие не
# выполнено, broken — ошибка исполнения.
prepare_state() {
  local state="$1" dir="$2" recipe count size n m line rev=0 op zone part index
  local plates
  STEP_KIND=broken
  WHY=""
  PRESS_OP=""
  PRESS_STRIP=""
  PRESS_MENU_CK=""
  mkdir -p "$dir"
  recipe="$(state_recipe "$state")" && [[ -f "$recipe" ]] || {
    WHY="нет рецепта состояния $state"
    return 1
  }
  scene="$(state_scene "$state")" && [[ -f "$scene" ]] || {
    WHY="нет сцены рецепта $recipe"
    return 1
  }
  count="$(recipe_plan count "$recipe")" && size="$(recipe_plan window "$recipe" "$WINDOW_W" "$WINDOW_H")" || {
    WHY="рецепт $recipe не прочитан"
    return 1
  }
  STATE_W="${size% *}"
  STATE_H="${size#* }"
  STATE_SURFACE="$(state_surface "$state")"
  PALETTE_STEPS="$dir/palette.steps"
  : >"$PALETTE_STEPS"
  WHICH_STEPS="$dir/which.steps"
  : >"$WHICH_STEPS"
  HINTS_STEP=""
  CMDLINE_STEPS="$dir/cmdline.steps"
  : >"$CMDLINE_STEPS"
  SURFACE_STEPS="$dir/surface.steps"
  : >"$SURFACE_STEPS"
  STATE_WHICH=0
  if [[ " ${WHICH_STATES[*]} " == *" $state "* ]]; then
    STATE_WHICH=1
  fi
  STATE_CMDLINE=0
  if [[ " ${CMDLINE_STATES[*]} " == *" $state "* ]]; then
    STATE_CMDLINE=1
  fi
  fresh_scene "$dir/scene"
  if [[ "$size" != "$WINDOW_W $WINDOW_H" ]]; then
    scene_clean=0
  fi
  if ! resize_window "$dir" "$STATE_W" "$STATE_H"; then
    WHY="условие пункта: $WHY"
    return 1
  fi
  for ((n = 1; n <= count; n++)); do
    scene_clean=0
    layout_get "$profile" "$dir/step-$n.layout" "$wb" || {
      WHY="шаг $n: query.layout не прочитан: $(oneline "$dir/step-$n.layout.stderr")"
      return 1
    }
    recipe_plan step "$recipe" "$dir/step-$n.layout.stdout" "$n" "$wb" >"$dir/step-$n.plan" || {
      WHY="шаг $n: план шага не построен"
      return 1
    }
    m=0
    while IFS= read -r line <&3; do
      if [[ "$line" == error:* ]]; then
        WHY="шаг $n рецепта: ${line#error: }"
        return 1
      fi
      m=$((m + 1))
      # Палитру открывают шаги клавиш и запроса в каждой ячейке после её осей: повторный Cmd-k при пустом запросе
      # закрыл бы палитру, открытую до перебора ячеек.
      if [[ "$STATE_SURFACE" == palette && ("$line" == '!key '* || "$line" == '!query') ]]; then
        printf '%s\t%s\n' "$n" "$line" >>"$PALETTE_STEPS"
        continue
      fi
      # Префикс which-key набирается в каждой ячейке после её осей: смена ячейки не должна решать, дожил ли он.
      if ((STATE_WHICH)) && [[ "$line" == '!key '* ]]; then
        printf '%s\t%s\n' "$n" "$line" >>"$WHICH_STEPS"
        continue
      fi
      # Командная строка открывается в каждой ячейке после её осей, как префикс which-key.
      if ((STATE_CMDLINE)) && [[ "$line" == '!key '* ]]; then
        printf '%s\t%s\n' "$n" "$line" >>"$CMDLINE_STEPS"
        continue
      fi
      # Метки открываются в каждой ячейке после её осей, как префикс which-key.
      if [[ "$line" == '!hints'* ]]; then
        HINTS_STEP="$line"
        continue
      fi
      if [[ "$line" == '!world '* ]]; then
        if ! world_step "${line#!world }" "$recipe" "$n" "$dir/step-$n-$m"; then
          WHY="шаг $n рецепта: $WHY"
          return 1
        fi
        [[ -z "$REV" ]] || rev="$REV"
        continue
      fi
      # Нажатие контрола и ввод в поле идут в каждой ячейке после её осей (правило «Рецепты поверхностей»).
      if [[ "$line" == '!surface '* ]]; then
        printf '%s\t%s\n' "$n" "${line#!surface }" >>"$SURFACE_STEPS"
        continue
      fi
      if [[ "$line" == '!'* ]]; then
        if ! keyboard_step "$line" "$recipe" "$n" "$dir" "$dir/step-$n-$m"; then
          WHY="шаг $n рецепта: $WHY"
          return 1
        fi
        STEP_KIND=broken
        continue
      fi
      # shellcheck disable=SC2086
      if ! core_cmd "$profile" "$dir/step-$n-$m" $line --all; then
        if [[ "$(jv "$dir/step-$n-$m.stdout" err.code 2>/dev/null || true)" != "" ]]; then
          STEP_KIND=fail
        fi
        WHY="шаг $n рецепта: $WHY"
        return 1
      fi
      rev="$REV"
    done 3<"$dir/step-$n.plan"
  done
  # Шаги, которые увели окно на Home, сверяются по виду Home: раскладки рабочей области на экране нет.
  ctl "$profile" "$dir/route" --json --timeout "$CTL_TIMEOUT_MS" tree --all || {
    WHY="tree после шагов рецепта не прочитан: $(oneline "$dir/route.stdout") $(oneline "$dir/route.stderr")"
    return 1
  }
  if [[ "$(jv "$dir/route.stdout" ok.value.route || true)" == workspace_home ]]; then
    op="$(recipe_plan field "$recipe" "$count" op 2>/dev/null || true)"
    if [[ " split_refused open_menu open_picker " == *" $op "* ]]; then
      WHY="нажатие $op на Home сценарий не выполняет"
      return 1
    fi
    rev="$(jv "$dir/route.stdout" ok.revision)" || {
      WHY="в ответе tree нет ревизии: $(oneline "$dir/route.stdout")"
      return 1
    }
    settle_home "$dir/settled" "$recipe" "$rev" || return 1
    log "$state: окно ${STATE_W}×${STATE_H}, шагов рецепта $count, окно на Home, постусловия выполнены по ui.inspect"
    return 0
  fi
  settle_layout "$profile" "$dir/settled" "$wb" "$rev" || return 1
  recipe_plan verify "$recipe" "$dir/settled.layout.stdout" >"$dir/verify" || {
    WHY="постусловия рецепта не сверены"
    return 1
  }
  if [[ -s "$dir/verify" ]]; then
    STEP_KIND=fail
    WHY="постусловие рецепта не выполнено: $(oneline "$dir/verify")"
    return 1
  fi
  recipe_plan press "$recipe" "$dir/settled.layout.stdout" >"$dir/press.plan" || {
    WHY="нажатие рецепта не разобрано"
    return 1
  }
  if [[ -s "$dir/press.plan" ]]; then
    line="$(head -n 1 "$dir/press.plan")"
    if [[ "$line" == error:* ]]; then
      WHY="нажатие рецепта: ${line#error: }"
      return 1
    fi
    read -r op zone part index plates <<<"$line"
    PRESS_OP="$op"
    PRESS_STRIP="$(strip_label "$zone" "$index" "$plates")"
    PRESS_MENU_CK="zone.$zone.part.$part.tabs.menu"
  fi
  log "$state: окно ${STATE_W}×${STATE_H}, шагов рецепта $count, постусловия выполнены${PRESS_OP:+, нажатие $PRESS_OP на строке «${PRESS_STRIP}»}"
}

# --- пункты матрицы ---

# Состояние реестра в четырёх ячейках: сцена по рецепту состояния, затем сверка каждой ячейки.
item_conform() {
  local state="$1" item="conform-$1" dir entry cell lightness contrast_arg contrast broken=""
  failures=()
  log "== $item"
  if [[ ! -f "$calibration" ]]; then
    record "$item" not_run "нет калибровки: нет файла conformance/calibration/calibration.json (make calibrate)"
    return 0
  fi
  if ! prepare_state "$state" "$run/$item/recipe"; then
    if [[ "$STEP_KIND" == fail ]]; then
      record "$item" fail "$WHY"
    else
      add_error "$item: $WHY"
      record "$item" fail "ошибка исполнения пункта: $WHY"
    fi
    return 0
  fi
  for entry in "${CELLS[@]}"; do
    IFS='|' read -r cell lightness contrast_arg contrast <<<"$entry"
    dir="$run/$item/$cell"
    mkdir -p "$dir"
    if [[ ! -f "$passports/$state/$cell.json" ]]; then
      broken="${broken:+$broken; }$cell: нет паспорта $passports/$state/$cell.json"
      continue
    fi
    cp "$passports/$state/$cell.json" "$dir/passport.json"
    if ! set_cell "$dir" "$lightness" "$contrast_arg" "$contrast"; then
      broken="${broken:+$broken; }$cell: $WHY"
      continue
    fi
    if ! window_ok "$dir/axes.stdout" "$STATE_W" "$STATE_H"; then
      broken="${broken:+$broken; }$cell: условие пункта: $WHY"
      continue
    fi
    if [[ -n "$PRESS_OP" ]] && ! press_state "$dir"; then
      # Окно после несостоявшегося нажатия — не состояние рецепта: остальные ячейки не судятся.
      if [[ "$STEP_KIND" == fail ]]; then
        failures+=("$cell: $WHY")
      else
        broken="${broken:+$broken; }$cell: $WHY"
      fi
      break
    fi
    if [[ -s "$SURFACE_STEPS" ]] && ! surface_world_mark "$dir"; then
      broken="${broken:+$broken; }$cell: $WHY"
      break
    fi
    if [[ -s "$SURFACE_STEPS" ]] && ! surface_open "$dir" "$(state_recipe "$state")" "$SURFACE_STEPS"; then
      # Окно без нажатого контрола и набранного поля — не состояние рецепта: остальные ячейки не судятся.
      if [[ "$STEP_KIND" == fail ]]; then
        failures+=("$cell: $WHY")
      else
        broken="${broken:+$broken; }$cell: $WHY"
      fi
      break
    fi
    if [[ "$STATE_SURFACE" == palette ]]; then
      # Окно без открытой палитры — не состояние рецепта: остальные ячейки не судятся.
      if ! palette_base "$state" "$cell" "$dir" || ! palette_open "$dir" "$(state_recipe "$state")" \
        "$PALETTE_STEPS"; then
        if [[ "$STEP_KIND" == fail ]]; then
          failures+=("$cell: $WHY")
        else
          broken="${broken:+$broken; }$cell: $WHY"
        fi
        break
      fi
      palette_snapshot "$state" "$cell" "$dir"
      [[ -z "$CONTROLS_FAIL" ]] || failures+=("$cell: $CONTROLS_FAIL")
    elif [[ -n "$HINTS_STEP" ]]; then
      # Окно без открытых меток с набором рецепта — не состояние рецепта: остальные ячейки не судятся.
      if ! hints_open "$dir" "$(state_recipe "$state")" "$passports/$state/$cell.json"; then
        if [[ "$STEP_KIND" == fail ]]; then
          failures+=("$cell: $WHY")
        else
          broken="${broken:+$broken; }$cell: $WHY"
        fi
        break
      fi
      conform_snapshot "$state" "$cell" "$dir"
      if ! hints_shown "$dir/hints-after" "$HINTS_TYPED"; then
        broken="${broken:+$broken; }$cell: после снимка $WHY: снимок не годится"
        break
      fi
    elif ((STATE_CMDLINE)); then
      # Окно без открытой командной строки — не состояние рецепта: остальные ячейки не судятся.
      if ! cmdline_open "$dir" "$CMDLINE_STEPS"; then
        if [[ "$STEP_KIND" == fail ]]; then
          failures+=("$cell: $WHY")
        else
          broken="${broken:+$broken; }$cell: $WHY"
        fi
        break
      fi
      conform_snapshot "$state" "$cell" "$dir"
      if ! cmdline_shown "$dir/cmdline-after" ""; then
        broken="${broken:+$broken; }$cell: после снимка $WHY: снимок не годится"
        break
      fi
    elif ((STATE_WHICH)); then
      # Окно без подсказки набранного префикса — не состояние рецепта: остальные ячейки не судятся.
      if ! which_open "$dir" "$WHICH_STEPS"; then
        if [[ "$STEP_KIND" == fail ]]; then
          failures+=("$cell: $WHY")
        else
          broken="${broken:+$broken; }$cell: $WHY"
        fi
        break
      fi
      conform_snapshot "$state" "$cell" "$dir"
      if ! which_shown "$dir/which-after" "$WHICH_PREFIX"; then
        broken="${broken:+$broken; }$cell: после снимка $WHY: снимок не годится"
        break
      fi
    else
      conform_snapshot "$state" "$cell" "$dir"
    fi
    case "$snap_code" in
      0) cell_result "$item" "$cell" pass ;;
      3)
        cell_result "$item" "$cell" fail
        if [[ -f "$dir/report.json" ]]; then
          failures+=("$cell: $(mismatches_of "$dir/report.json")")
        else
          failures+=("$cell: $snap_reason")
        fi
        ;;
      *)
        cell_result "$item" "$cell" error
        broken="${broken:+$broken; }$cell: $snap_reason"
        ;;
    esac
    if [[ -s "$SURFACE_STEPS" ]] && ! surface_keys_reset "$dir"; then
      broken="${broken:+$broken; }$cell: $WHY"
      break
    fi
    # Поле панели, не очищенное к следующей ячейке, — дефект продукта, если он не исполнил очистку или Escape.
    if [[ -s "$SURFACE_STEPS" ]] && ! surface_field_reset "$dir"; then
      if [[ "$STEP_KIND" == fail ]]; then
        failures+=("$cell: $WHY")
      else
        broken="${broken:+$broken; }$cell: $WHY"
      fi
      break
    fi
    if [[ -s "$SURFACE_STEPS" ]] && ! { surface_close "$dir" && surface_world_reset "$dir"; }; then
      broken="${broken:+$broken; }$cell: $WHY"
      break
    fi
    if [[ -n "$HINTS_STEP" ]] && ! hints_close "$dir"; then
      if [[ "$STEP_KIND" == fail ]]; then
        failures+=("$cell: $WHY")
      else
        broken="${broken:+$broken; }$cell: $WHY"
      fi
      break
    fi
    if ((STATE_CMDLINE)) && ! cmdline_close "$dir"; then
      if [[ "$STEP_KIND" == fail ]]; then
        failures+=("$cell: $WHY")
      else
        broken="${broken:+$broken; }$cell: $WHY"
      fi
      break
    fi
    if ((STATE_WHICH)) && ! which_close "$dir"; then
      if [[ "$STEP_KIND" == fail ]]; then
        failures+=("$cell: $WHY")
      else
        broken="${broken:+$broken; }$cell: $WHY"
      fi
      break
    fi
    if [[ "$STATE_SURFACE" == palette ]] && ! palette_close "$dir"; then
      if [[ "$STEP_KIND" == fail ]]; then
        failures+=("$cell: $WHY")
      else
        broken="${broken:+$broken; }$cell: $WHY"
      fi
      break
    fi
    if [[ -n "$PRESS_OP" ]] && ! release_state "$dir"; then
      broken="${broken:+$broken; }$cell: $WHY"
      break
    fi
  done
  # Пункт без итога всех ячеек не pass: ячейка без снимка — ошибка исполнения, а не согласие с паспортом.
  if [[ -z "$broken" ]] && ((${#failures[@]} == 0)) && (($(cells_judged "$item") != ${#CELLS[@]})); then
    broken="итог есть у $(cells_judged "$item") ячеек из ${#CELLS[@]}"
  fi
  if [[ -n "$broken" ]]; then
    add_error "$item: $broken"
    record "$item" fail "ошибка исполнения пункта: $broken"
    return 0
  fi
  conclude "$item" "conform — код 0 в четырёх ячейках, паспорт, чтения, PNG и отчёт — в каталоге ячейки"
}

# ui cell переопределяет контраст и движение в обычном окне и возвращает их системе; поколение растёт.
item_cell_override() {
  local dir="$run/cell-override" gen0 gen1 gen2 seen axis file
  failures=()
  log "== cell-override"
  ui_read "$profile" "$dir/before" window || fatal "cell-override: ui.window не прочитан"
  gen0="$(jv "$dir/before.stdout" ok.ui.window.generation)" || fatal "cell-override: в ui.window нет поколения"
  if cell_cmd "$profile" "$dir/override" --contrast high --motion reduce; then
    gen1="$GEN"
    ((gen1 > gen0)) || failures+=("поколение после переопределения $gen1 не больше прежнего $gen0")
    ui_read "$profile" "$dir/overridden" window || fatal "cell-override: ui.window не прочитан"
    seen="$(jv "$dir/overridden.stdout" ok.ui.window.generation || echo 0)"
    ((seen >= gen1)) || failures+=("ui.window на поколении $seen раньше ответа ui.cell $gen1")
    for file in "$dir/override.stdout:ok.ui.cell" "$dir/overridden.stdout:ok.ui.window"; do
      for axis in "contrast increased" "motion reduced"; do
        [[ "$(jv "${file%%:*}" "${file#*:}.${axis% *}.value" || echo ?)" == "${axis#* }" &&
          "$(jv "${file%%:*}" "${file#*:}.${axis% *}.source" || echo ?)" == override ]] ||
          failures+=("${file#*:}.${axis% *} после переопределения — $(jv "${file%%:*}" "${file#*:}.${axis% *}" || echo нет), а не ${axis#* } с источником override")
      done
    done
    if cell_cmd "$profile" "$dir/system" --contrast system --motion system; then
      gen2="$GEN"
      ((gen2 > gen1)) || failures+=("поколение после возврата $gen2 не больше прежнего $gen1")
      ui_read "$profile" "$dir/returned" window || fatal "cell-override: ui.window не прочитан"
      seen="$(jv "$dir/returned.stdout" ok.ui.window.generation || echo 0)"
      ((seen >= gen2)) || failures+=("ui.window на поколении $seen раньше ответа ui.cell $gen2")
      for file in "$dir/system.stdout:ok.ui.cell" "$dir/returned.stdout:ok.ui.window"; do
        for axis in contrast motion; do
          [[ "$(jv "${file%%:*}" "${file#*:}.$axis.source" || echo ?)" == system ]] ||
            failures+=("${file#*:}.$axis после возврата — $(jv "${file%%:*}" "${file#*:}.$axis" || echo нет), источник не system")
        done
      done
    else
      failures+=("$WHY")
    fi
  else
    failures+=("$WHY")
  fi
  conclude cell-override "ui.cell и ui.window: контраст increased и движение reduced с источником override, затем источник system; поколения $gen0 → ${gen1:-?} → ${gen2:-?}"
}

# Плашка ⌘K нарисована вложенным JetBrains Mono: семейство и файл шрифта из бандла прогона.
item_fonts_bundled() {
  local dir="$run/fonts-bundled" family file fonts
  failures=()
  log "== fonts-bundled"
  ui_read "$profile" "$dir/inspect" inspect || fatal "fonts-bundled: ui.inspect не прочитан"
  family="$(jv "$dir/inspect.stdout" "ok.ui.inspect.components[ck=$KBD_CK].style.font.family" || true)"
  file="$(jv "$dir/inspect.stdout" "ok.ui.inspect.components[ck=$KBD_CK].style.font.file" || true)"
  fonts="file://$app/Contents/Resources/Fonts/"
  [[ "$family" == "$MONO_FAMILY" ]] || failures+=("семейство шрифта $KBD_CK — «${family:-не читается}», а не «$MONO_FAMILY»")
  [[ "$file" == "$fonts"* ]] || failures+=("файл шрифта $KBD_CK — ${file:-не читается}, а не из $fonts")
  conclude fonts-bundled "$KBD_CK: семейство $family, файл $file"
}

# Ключи сверки состояния layout-all-zones: состав сцены найден, у каждого сверяемого узла ключ из таблицы
# ключей. Судит подкоманда coverage оракула по одному чтению ui.inspect: калибровка и снимок ей не нужны,
# ключи от ячейки не зависят.
item_ck_coverage() {
  local state=layout-all-zones dir="$run/ck-coverage" code=0
  failures=()
  log "== ck-coverage"
  if ! prepare_state "$state" "$dir/recipe"; then
    if [[ "$STEP_KIND" == fail ]]; then
      record ck-coverage fail "$WHY"
    else
      add_error "ck-coverage: $WHY"
      record ck-coverage fail "ошибка исполнения пункта: $WHY"
    fi
    return 0
  fi
  cp "$passports/$state/light-normal.json" "$dir/passport.json"
  if ! ui_read "$profile" "$dir/inspect" inspect; then
    add_error "ck-coverage: ui.inspect не прочитан: $(oneline "$dir/inspect.stderr")"
    record ck-coverage fail "ошибка исполнения пункта: ui.inspect не прочитан"
    return 0
  fi
  "$oracle_bin" coverage --passport "$passports/$state/light-normal.json" --inspect "$dir/inspect.stdout" \
    --registry "$registry" >"$dir/report.json" 2>"$dir/oracle.stderr" || code=$?
  case $code in
    0) ;;
    3) failures+=("$(mismatches_of "$dir/report.json")") ;;
    *)
      add_error "ck-coverage: оракул — ошибка исполнения (код $code): $(oneline "$dir/oracle.stderr")"
      record ck-coverage fail "ошибка исполнения пункта: оракул вышел кодом $code"
      return 0
      ;;
  esac
  conclude ck-coverage "coverage — код 0: состав сцены $state найден, у каждого сверяемого узла ключ из таблицы ключей; паспорт, чтение и отчёт — в каталоге пункта"
}

# --- ход сценария ---

prepare
preconditions
build_scene "$run/preconditions/setup" 1
item_cell_override
item_fonts_bundled
item_ck_coverage
# Состояния реестра: без шагов рецепта — первыми на одной сцене, остальные получают новый профиль.
for phase in stepless stepped; do
  for state in "${STATES[@]}"; do
    recipe="$(state_recipe "$state")" && steps="$(recipe_plan count "$recipe")" ||
      fatal "рецепт состояния $state не прочитан"
    if [[ "$phase" == stepless ]]; then
      ((steps == 0)) || continue
    else
      ((steps > 0)) || continue
    fi
    item_conform "$state"
  done
done
if [[ -n "$owner_pid" ]]; then
  mkdir -p "$run/cleanup"
  cell_cmd "$profile" "$run/cleanup/cell" --contrast system --motion system || log "уборка: $WHY"
  quit_owner "$profile" "$run/cleanup" "$owner_pid"
  owner_pid=""
fi
record voiceover-speech not_run "речь VoiceOver автоматика не наблюдает"
completed=1
