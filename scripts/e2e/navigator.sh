#!/usr/bin/env bash
# Сценарий make e2e «навигатор» (P1.7): поведенческие пункты матрицы приёмки плана navigator-panel на подписанном
# бандле и временных профилях.
#
#   navigator.sh [<бандл>]
#
# Бандл по умолчанию — target/bundle/shellio.app, его собирает и проверяет цель make e2e. shellioctl сценарий
# собирает сам (release, --locked). Профили — новые каталоги /tmp/shellio-e2e.*. Подготовка — штатный CLI:
# два воркспейса, пять проектов и четыре рабочие области основного профиля; сцену пункта готовит сам пункт. Пункты
# идут на одном профиле по порядку матрицы, каждый ставит нужное ему состояние сам; nav-rename и notify-list
# перезапускают владельца на том же профиле ради пустого потока уведомлений, workspace-popover останавливает его
# ради нового профиля с одним воркспейсом и поднимает снова.
#
# Каталог прогона — target/e2e/navigator/<время>-<pid>/: result.json (пункт, обязательность, статус, причина, путь
# сырого вывода относительно каталога прогона), журнал сценария log и сырой вывод каждого пункта в подкаталоге с
# его именем. Пробы предусловий пишут в preconditions/, уборка — в cleanup/.
#
# Предусловия, их отсутствие — ошибка исполнения «предусловие: …» до первого пункта: открытый сеанс GUI,
# разблокированный экран, запущенный Finder, бинарь бандла не запущен, запуск из процесса-потомка приложения
# терминала; у терминала-предка Accessibility с Automation для System Events; латинский источник ввода; AeroSpace
# и другие оконные менеджеры выключены. Снимков сценарий не делает, Screen Recording ему не нужен.
#
# Пункт добавляет задача плана, которая строит его поверхность: до неё пункт получает not_run «пункт этапа N» и
# необязателен (STAGE и DONE_STAGE). Клавишу пункт судит по имени действия keymap в ui.receipts, нажатие в теле
# панели — по имени команды ядра с источником button там же; набор текста идёт по латинской раскладке. Кнопки
# строки статуса нажимаются AXPress по описанию, кнопка воркспейса и колонка навигатора Home — щелчком мыши
# (CGEvent) в середину узла ui.inspect; поток уведомлений читается ui.notifications; пункты, которые судят
# уведомления, останавливают часы потока (ui notifications hold) до событий и пускают их после.
#
# Сигналы и уборка адресуют только PID, полученные через hello сокетов прогона и сверенные с бинарём бандла
# прогона. Внешние условия опрашиваются с крайним сроком, фиксированных пауз вместо условия нет.
#
# Выход — после записи result.json и уборки: 0 — все обязательные пункты pass, 1 — ошибка исполнения, 3 — ошибки
# исполнения нет, но хотя бы один обязательный пункт не pass. Необязательные пункты на код не влияют.
set -Eeuo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
cargo="${CARGO:-$HOME/.cargo/bin/cargo}"

FINDER_ID="com.apple.finder"
LSAPPINFO=/usr/bin/lsappinfo
# Оконные менеджеры, которые переставляют окна сами (P0.2).
WINDOW_MANAGERS=(AeroSpace yabai Amethyst)
# Латинские источники ввода: keystroke набирает текст по раскладке.
LATIN_LAYOUTS=(com.apple.keylayout.ABC com.apple.keylayout.US com.apple.keylayout.British
  com.apple.keylayout.British-PC)

# Сроки в секундах и миллисекундах.
OWNER_START_S=20
EXIT_S=10
KILL_S=5
SECOND_LAUNCH_S=20
POLL=0.1
CTL_TIMEOUT_MS=2000
# Срок, за который ui.inspect и ui.receipts показывают исход клавиши или команды.
MIRROR_MS=5000

# Коды клавиш System Events.
K_J=38
K_K=40
K_X=7
K_R=15
K_D=2
K_U=32
K_ENTER=36
K_ESC=53
K_SLASH=44
K_DOWN=125
K_V=9
K_T=17
K_L=37
K_H=4
K_W=13
K_N=45
K_E=14
K_C=8
K_S=1
K_A=0
K_TAB=48
K_SPACE=49
# Цифры 1–5 верхнего ряда: Cmd-<n> — воркспейс n.
K_DIGITS=(18 19 20 21 23)

# Тексты интерфейса, которые судят пункты.
MARK_UNLISTED="Вне списка"
MARK_REMOVED="Убран"
RESTORE_HINT="Вернуть проект (u)"
EMPTY_TITLE="Здесь пока ничего нет"
AGENT_LATER="Агенты появятся позже"
NVIM_LATER="Встроенный nvim появится позже"
NAV_STUB="Навигатор: здесь тесно"
RESTORE_ACTION="Вернуть проект"
SHOW_ACTION="Показать"
LIST_TITLE="Уведомления"
SHEET_BLOCKS="Открыт диалог: воркспейс не переключается"
DETAIL_BAR="Детали проекта"
NEW_FORM="Новый воркспейс"
EDIT_FORM="Воркспейс"
LAST_NOTE="Последний воркспейс удалить нельзя."
# Ширина min_size навигатора (MinSize::DEFAULT манифеста): уже неё — заглушка «Развернуть».
NAV_MIN_W=200

# Окно обычного режима (план P1.4, «Матрица приёмки»).
WINDOW_W=1180
WINDOW_H=720

# Пункты матрицы по порядку плана и этап плана navigator-panel, который доводит пункт и делает его обязательным;
# 0 — необязательный. Пункт более позднего этапа может судиться раньше своей частью (nav-show-hide без выбора):
# он необязателен до своего этапа.
ITEMS=(nav-open nav-show-hide nav-order nav-rename nav-remove-current nav-filter nav-cursor nav-zones nav-collapse
  empty-workbench picker-toggle picker-limit clone-unavailable add-folders scan-folder root-taken-offer move-sheet
  move-follow cli-move-notify forget-bulk bulk-remove workspace-popover home projects-per-workspace projects-zones
  switcher workbench-new notify-list attention-quiet attention search-scope search-stale search-history
  search-provider-public cmdline-go list-restore)
STAGE=(4 9 4 4 6 4 4 5 0 4 9 9 9 9 9 10 10 10 10 10 7 8 9 7 7 11 11 6 13 13 12 12 12 12 12 8)
# Этап, до которого сценарий доведён: пункты более поздних этапов без своей части не судятся.
DONE_STAGE=8

# Причина пункта, до которого прогон не дошёл.
NOT_REACHED="не выполнен: прогон остановлен раньше этого пункта"
REQUIRED=()
STATUS=()
REASON=()
for i in "${!ITEMS[@]}"; do
  REQUIRED[i]=0
  if ((STAGE[i] > 0 && STAGE[i] <= DONE_STAGE)); then
    REQUIRED[i]=1
  fi
  STATUS[i]=not_run
  REASON[i]="$NOT_REACHED"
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

run="$root/target/e2e/navigator/$(date +%Y%m%d-%H%M%S)-$$"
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
terminal_pid=""
terminal_id=""
profiles=()
known_pids=()
open_jobs=()
bg_jobs=()
failures=()

# Значения, которые функции отдают через глобальные переменные: $(…) потерял бы known_pids и задания.
HELLO_PID=""
OWNER_PID=""
NEW_PROFILE=""
WHY=""
GEN=""
REV=""

# Основной профиль: владелец, активный воркспейс пунктов и второй воркспейс для переноса, проекты и области.
profile=""
owner_pid=""
ws=""
ws2=""
roots=""
P_A=""
P_B=""
P_C=""
P_D=""
P_E=""
A1=""
A2=""
B1=""
B2=""
# Значения клавиш и чтений пунктов.
BEFORE=""
LAST=""
OUTCOME=""
KREV=""
# Панель каталога «Все проекты» пункта.
PJ=""
NAV=""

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

# Обязательность пункта по ходу прогона: set_required <пункт> 0|1.
set_required() {
  local i
  for i in "${!ITEMS[@]}"; do
    if [[ "${ITEMS[i]}" == "$1" ]]; then
      REQUIRED[i]="$2"
      return 0
    fi
  done
  fatal "неизвестный пункт $1"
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
    printf '  "scenario": "navigator",\n'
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
      printf '%s    {"item": %s, "required": %s, "status": %s, "reason": %s, "raw": %s}' "$sep" \
        "$(json_string "${ITEMS[i]}")" "$required" "$(json_string "${STATUS[i]}")" \
        "$(json_string "${REASON[i]}")" "$(json_string "${ITEMS[i]}")"
      sep=$',\n'
    done
    printf '\n  ]\n}\n'
  } >"$run/result.json.tmp"
  mv "$run/result.json.tmp" "$run/result.json"
}

# --- процессы ---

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

# --- профиль и управляющий сокет ---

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

# --- передний план и терминал ---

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

# --- сборка и уборка ---

# Бинарь пакета package с целью target из сообщения Cargo; путь — в BUILT.
BUILT=""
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

trap 'err_at=$LINENO' ERR
trap finish EXIT
trap 'on_signal SIGINT' INT
trap 'on_signal SIGTERM' TERM

# --- команды и чтения ---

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

# Окно обычного режима размера подготовки; иначе WHY.
window_ok() {
  local file="$1" w h
  w="$(jv "$file" ok.ui.window.frame.width || echo ?)"
  h="$(jv "$file" ok.ui.window.frame.height || echo ?)"
  WHY=""
  if [[ "$(jv "$file" ok.ui.window.mode || echo ?)" != normal ]]; then
    WHY="окно не в обычном режиме: $(jv "$file" ok.ui.window.mode || echo ?)"
  elif ! awk -v w="$w" -v h="$h" -v W="$WINDOW_W" -v H="$WINDOW_H" 'BEGIN { exit !(w == W && h == H) }'; then
    WHY="окно ${w}×${h}, а не ${WINDOW_W}×${WINDOW_H}: кадры AX и снимки несравнимы"
  fi
  [[ -z "$WHY" ]]
}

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

# ID объекта с названием title в tree --all основного профиля.
tree_id() {
  ctl "$profile" "$1/tree-$2" --json tree --all || return 1
  id_by_title "$1/tree-$2.stdout" "$3"
}

# --- подготовка ---

prepare() {
  local left
  app="${bundle_arg:-$root/target/bundle/shellio.app}"
  [[ -d "$app" ]] || fatal "нет бандла $app: соберите его через make bundle"
  app="$(cd "$app" && pwd -P)"
  exe="$app/Contents/MacOS/shellio"
  [[ -x "$exe" ]] || fatal "в бандле нет исполняемого $exe"
  [[ -x "$LSAPPINFO" ]] || fatal "нет $LSAPPINFO"
  /usr/bin/perl -MJSON::PP -e 1 2>/dev/null || fatal "нет модуля JSON::PP системного perl"
  left="$(run_processes)"
  [[ -z "$left" ]] || fatal "предусловие: бинарь бандла прогона уже запущен (PID $left), завершите его"
  [[ -n "$(finder_pid)" ]] || fatal "предусловие: Finder не запущен"
  find_terminal
  build_bin shellioctl shellioctl
  ctl_bin="$BUILT"
  log "каталог прогона: $run"
  log "бандл: $app, shellioctl: $ctl_bin"
}

# Пробы предусловий: оконные менеджеры, источник ввода, Automation и Accessibility по окну служебного владельца
# обычного режима; затем он завершается.
preconditions() {
  local dir="$run/preconditions" name layout ok pid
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
  new_profile
  log "== предусловия: служебный владелец, профиль $NEW_PROFILE"
  launch_owner "$NEW_PROFILE" "$dir" || fatal "предусловие: служебный владелец не поднят: $WHY"
  pid="$OWNER_PID"
  name="$(osascript -e "tell application \"System Events\" to get name of (first process whose unix id is $pid)" \
    2>"$dir/system-events.stderr" || true)"
  [[ -n "$name" ]] ||
    fatal "предусловие: System Events не прочитал процесс pid $pid (нет Automation у терминала-предка): $(oneline "$dir/system-events.stderr")"
  osascript -e "tell application \"System Events\" to count windows of (first process whose unix id is $pid)" \
    >"$dir/accessibility.stdout" 2>"$dir/accessibility.stderr" ||
    fatal "предусловие: System Events не прочитал окна pid $pid (нет Accessibility у терминала-предка): $(oneline "$dir/accessibility.stderr")"
  verified_hello "$NEW_PROFILE" "$dir/hello-stop" || fatal "предусловие: служебный владелец: $WHY"
  terminate "$HELLO_PID"
  ! alive "$pid" || fatal "предусловие: служебный владелец pid $pid не завершился"
}

# Основной профиль штатным CLI: владелец, воркспейс пунктов (активный) и второй воркспейс, пять проектов в списке
# воркспейса пунктов, по две области у alpha и beta; открыта a-main.
setup_main() {
  local dir="$run/preconditions/setup" name id
  mkdir -p "$dir"
  log "== подготовка основного профиля"
  new_profile
  profile="$NEW_PROFILE"
  launch_normal "$profile" "$dir"
  owner_pid="$OWNER_PID"
  roots="$(mktemp -d /tmp/shellio-e2e-project.XXXXXX)" || fatal "подготовка: каталог проектов не создан"
  profiles+=("$roots")
  core_cmd "$profile" "$dir/ws" workspace new "e2e-navigator-w-$$" --all || fatal "подготовка: $WHY"
  ws="$(jv "$dir/ws.stdout" ok.value.workspace)" || fatal "подготовка: нет id воркспейса: $(oneline "$dir/ws.stdout")"
  core_cmd "$profile" "$dir/ws2" workspace new "e2e-navigator-v-$$" --all || fatal "подготовка: $WHY"
  ws2="$(jv "$dir/ws2.stdout" ok.value.workspace)" || fatal "подготовка: нет id воркспейса: $(oneline "$dir/ws2.stdout")"
  core_cmd "$profile" "$dir/ws-focus" workspace focus --target "$ws" --all || fatal "подготовка: $WHY"
  for name in alpha beta gamma delta epsilon; do
    mkdir -p "$roots/$name"
    core_cmd "$profile" "$dir/project-$name" project add "$roots/$name" --title "$name" --workspace "$ws" ||
      fatal "подготовка: $WHY"
    id="$(jv "$dir/project-$name.stdout" ok.value.project)" ||
      fatal "подготовка: нет id проекта $name: $(oneline "$dir/project-$name.stdout")"
    case "$name" in
      alpha) P_A="$id" ;;
      beta) P_B="$id" ;;
      gamma) P_C="$id" ;;
      delta) P_D="$id" ;;
      epsilon) P_E="$id" ;;
    esac
  done
  A1="$(new_bench "$dir" "$P_A" a-main)" || fatal "подготовка: $WHY"
  A2="$(new_bench "$dir" "$P_A" a-feat)" || fatal "подготовка: $WHY"
  B1="$(new_bench "$dir" "$P_B" b-main)" || fatal "подготовка: $WHY"
  B2="$(new_bench "$dir" "$P_B" b-feat)" || fatal "подготовка: $WHY"
  core_cmd "$profile" "$dir/open" workbench open --target "$A1" --workspace "$ws" || fatal "подготовка: $WHY"
  ui_read "$profile" "$dir/window" window || fatal "подготовка: ui.window не прочитан"
  window_ok "$dir/window.stdout" || fatal "подготовка: $WHY"
}

# Новая рабочая область проекта: new_bench <каталог> <проект> <имя>, id печатается; иначе WHY. Вызывается через
# $(…), поэтому только чтения и команды без глобального состояния.
new_bench() {
  local dir="$1" project="$2" name="$3"
  ctl "$profile" "$dir/bench-$name" --json --timeout "$CTL_TIMEOUT_MS" workbench new --target "$project" "$name" \
    --workspace "$ws" || {
    WHY="workbench new $name: $(oneline "$dir/bench-$name.stdout") $(oneline "$dir/bench-$name.stderr")"
    return 1
  }
  jv "$dir/bench-$name.stdout" ok.value.workbench
}

# --- чтения навигатора ---

# Узел ui.inspect: comp <файл> <id> <поле>.
comp() {
  jv "$1" "ok.ui.inspect.components[id=$2].$3"
}

# Поле состояния дерева навигатора NAV.
tree_fact() {
  comp "$1" "layout.panel.$NAV.tree" "state.tree_list.$2"
}

# id видимых строк дерева навигатора NAV через пробел по порядку.
tree_ids() {
  /usr/bin/perl -MJSON::PP -e 'my ($id) = @ARGV; local $/; my $v = eval { JSON::PP->new->utf8->decode(<STDIN>) } or exit 1;
    for my $c (@{ $v->{ok}{ui}{inspect}{components} // [] }) {
      next unless $c->{id} eq $id;
      print join(" ", map { $_->{id} } @{ $c->{state}{tree_list}{visible} // [] }), "\n";
      exit 0;
    }
    exit 1' "layout.panel.$NAV.tree" <"$1"
}

# Текст видимой строки дерева навигатора NAV; «нет» — строки нет.
row_text() {
  jv "$1" "ok.ui.inspect.components[id=layout.panel.$NAV.tree].state.tree_list.visible[id=$2].text" 2>/dev/null ||
    echo нет
}

# Подпись части строки дерева: row_part <файл> <строка> <часть>; «нет» — части нет.
row_part() {
  comp "$1" "layout.panel.$NAV.tree.row.$2.$3" label 2>/dev/null || echo нет
}

# Место id в списке через пробел с нуля; -1 — нет.
index_of() {
  local i=0 x
  for x in $1; do
    if [[ "$x" == "$2" ]]; then
      echo "$i"
      return 0
    fi
    i=$((i + 1))
  done
  echo -1
}

# Проверки ui.inspect для wait_ui: последний аргумент — файл чтения.
sel_is() {
  [[ "$(tree_fact "$2" selected 2>/dev/null || echo нет)" == "$1" ]]
}
has_row() {
  (($(index_of "$(tree_ids "$2" || true)" "$1") >= 0))
}
no_row() {
  tree_ids "$2" >/dev/null && ! has_row "$1" "$2"
}
unlisted_mark() {
  [[ "$(row_part "$2" "$1" mark)" == "$MARK_UNLISTED" ]]
}
removed_mark() {
  [[ "$(row_part "$2" "$1" mark)" == "$MARK_REMOVED" ]]
}
no_mark() {
  local mark
  mark="$(row_part "$2" "$1" mark)"
  has_row "$1" "$2" && [[ "$mark" == нет || "$mark" == null ]]
}
# Строка проекта — последняя строка проекта в дереве (за ней только её области).
last_project_is() {
  local ids x seen=0
  ids="$(tree_ids "$2")" || return 1
  for x in $ids; do
    if [[ "$x" == "$1" ]]; then
      seen=1
    elif ((seen)) && [[ "$x" == p:* ]]; then
      return 1
    fi
  done
  ((seen))
}
# Строка фильтра в дереве: плашка запроса с текстом или её отсутствие (текст «нет»).
chip_is() {
  [[ "$(row_text "$2" q:filter)" == "$1" ]]
}
panel_focused() {
  [[ "$(comp "$1" "layout.panel.$NAV" state.panel.focused 2>/dev/null || echo нет)" == true ]]
}
# Все проверки разом: all_of «проверка аргумент…» … файл; аргументы проверки — через пробел внутри строки, поэтому
# без пробелов в самих аргументах.
all_of() {
  local file="${!#}" check n=$(($# - 1)) i=1
  while ((i <= n)); do
    check="${!i}"
    # shellcheck disable=SC2086
    $check "$file" || return 1
    i=$((i + 1))
  done
}

# Опрос ui.inspect до истинности проверки: wait_ui <prefix> <что ждём> <проверка> [аргумент…]; файл чтения
# добавляется последним аргументом проверки. Чтение — <prefix>.stdout, иначе WHY.
wait_ui() {
  local prefix="$1" what="$2" deadline
  shift 2
  WHY=""
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if ui_read "$profile" "$prefix" inspect && "$@" "$prefix.stdout"; then
      return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс ui.inspect не показал: $what"
      return 1
    fi
    sleep "$POLL"
  done
}

# Режим клавиш панели с фокусом (ui.mode): опрос до want; иначе WHY.
wait_mode() {
  local prefix="$1" want="$2" deadline got="?"
  WHY=""
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if ctl "$profile" "$prefix" --json --timeout "$CTL_TIMEOUT_MS" ui mode get; then
      got="$(jv "$prefix.stdout" ok.ui.mode.mode || echo ?)"
      [[ "$got" != "$want" ]] || return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс режим ui.mode — $got, ожидался $want"
      return 1
    fi
    sleep "$POLL"
  done
}

# Маршрут окна (query.tree): id открытой рабочей области; «?» — не прочитан.
route_of() {
  ctl "$profile" "$1" --json --timeout "$CTL_TIMEOUT_MS" tree --all || {
    echo "?"
    return 0
  }
  jv "$1.stdout" ok.value.route.workbench 2>/dev/null || echo "?"
}

# Название проекта по query.tree; «?» — не прочитано.
title_of() {
  ctl "$profile" "$1" --json --timeout "$CTL_TIMEOUT_MS" tree --all || {
    echo "?"
    return 0
  }
  /usr/bin/perl -MJSON::PP -e 'my ($id) = @ARGV; local $/; my $v = JSON::PP->new->utf8->decode(<STDIN>);
    binmode STDOUT, ":utf8";
    for my $w (@{ $v->{ok}{value}{workspaces} }) { for my $p (@{ $w->{projects} }) {
      if ($p->{id} eq $id) { print "$p->{title}\n"; exit 0 } } }
    print "?\n"' "$2" <"$1.stdout" 2>/dev/null || echo "?"
}

# Раздел каталога воркспейса пунктов (project list): «название:позиция» через пробел; listed — по порядку списка,
# остальные — по имени. Пусто — не прочитан.
catalog() {
  local order=name
  [[ "$2" != listed ]] || order=list
  ctl "$profile" "$1" --json --timeout "$CTL_TIMEOUT_MS" project list --section "$2" --order "$order" \
    --workspace "$ws" || return 0
  /usr/bin/perl -MJSON::PP -e 'local $/; my $v = JSON::PP->new->utf8->decode(<STDIN>);
    binmode STDOUT, ":utf8";
    print join(" ", map { "$_->{title}:" . ($_->{position} // "-") } @{ $v->{ok}{value}{rows} }), "\n"' \
    <"$1.stdout" 2>/dev/null || true
}

# Позиция названия в строке catalog; «-» — нет позиции, «нет» — названия нет.
pos_in() {
  local x
  for x in $1; do
    if [[ "${x%:*}" == "$2" ]]; then
      echo "${x##*:}"
      return 0
    fi
  done
  echo нет
}

# Раскладка открытой рабочей области без кадров: зоны, фокус и панели каноническим JSON.
layout_canon() {
  ctl "$profile" "$1" --json --timeout "$CTL_TIMEOUT_MS" layout get --all || {
    echo "?"
    return 0
  }
  /usr/bin/perl -MJSON::PP -e 'local $/; my $v = JSON::PP->new->utf8->decode(<STDIN>)->{ok}{value};
    print JSON::PP->new->utf8->canonical->encode({ workbench => $v->{workbench}, layout => $v->{layout},
      panels => $v->{panels} }), "\n"' <"$1.stdout" 2>/dev/null || echo "?"
}

# --- клавиши ---

# Процесс pid на переднем плане: клавиши System Events идут ему; иначе WHY.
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

# ui.receipts профиля в <prefix>.stdout; с after — только записи с номером больше after.
receipts_get() {
  if [[ -n "${2:-}" ]]; then
    ctl "$profile" "$1" --json --timeout "$CTL_TIMEOUT_MS" ui receipts --after "$2"
  else
    ctl "$profile" "$1" --json --timeout "$CTL_TIMEOUT_MS" ui receipts
  fi
}

# Номер последней квитанции UI — в LAST; иначе WHY.
receipts_last() {
  WHY=""
  LAST=""
  if ! receipts_get "$1"; then
    WHY="ui.receipts не прочитан: $(oneline "$1.stdout") $(oneline "$1.stderr")"
    return 1
  fi
  LAST="$(jv "$1.stdout" ok.ui.receipts.last || true)"
  if [[ ! "$LAST" =~ ^[0-9]+$ ]]; then
    WHY="в ответе ui.receipts нет номера last: $(oneline "$1.stdout")"
    return 1
  fi
}

# Опрос ui.receipts до want записей с номером больше after; последнее чтение — <prefix>.stdout, иначе WHY.
wait_receipts() {
  local prefix="$1" after="$2" want="${3:-1}" deadline seen="?"
  WHY=""
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if receipts_get "$prefix" "$after"; then
      seen="$(jv "$prefix.stdout" 'ok.ui.receipts.receipts[#]' || echo ?)"
      [[ "$seen" =~ ^[0-9]+$ ]] && ((seen >= want)) && return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс квитанций UI с номером больше $after — $seen, ожидалось $want"
      return 1
    fi
    sleep "$POLL"
  done
}

# Поле field квитанции index чтения ui.receipts; «нет» — поля нет.
rc() {
  jv "$1" "ok.ui.receipts.receipts[$2].$3" 2>/dev/null || echo нет
}

# Клавиша кодом процессу на переднем плане: key <журнал> <код> [control|command|option|shift]…
key() {
  local out="$1" code="$2" mods="" m
  shift 2
  for m in "$@"; do
    mods="${mods:+$mods, }$m down"
  done
  if [[ -n "$mods" ]]; then
    printf '%s key code %s using {%s}\n' "$(now_ms)" "$code" "$mods" >>"$out"
    osascript -e "tell application \"System Events\" to key code $code using {$mods}" >>"$out" 2>&1
  else
    printf '%s key code %s\n' "$(now_ms)" "$code" >>"$out"
    osascript -e "tell application \"System Events\" to key code $code" >>"$out" 2>&1
  fi
}

# Набор латинского текста владельцу на переднем плане; иначе WHY.
type_text() {
  to_front "$1" || return 1
  printf '%s keystroke %s\n' "$(now_ms)" "$2" >>"$1/keys.log"
  osascript -e "tell application \"System Events\" to keystroke \"$2\"" >>"$1/keys.log" 2>&1
}

# Владелец на переднем плане перед клавишей; иначе WHY.
to_front() {
  [[ "$(front_pid)" != "$owner_pid" ]] || return 0
  front_ok "$owner_pid" "$1"
}

# Клавиша и её квитанция: press <каталог> <имя> <действие keymap> <код> [модификатор…]. Номер последней квитанции
# до клавиши — в BEFORE; первая новая запись обязана называть действие с источником key, её отказ — в OUTCOME («ok»
# без отказа), ревизия — в KREV. Иначе WHY.
press() {
  local dir="$1" name="$2" action="$3" code="$4" got
  shift 4
  WHY=""
  OUTCOME=""
  KREV=""
  to_front "$dir" || return 1
  receipts_last "$dir/$name.before" || return 1
  BEFORE="$LAST"
  key "$dir/keys.log" "$code" "$@" || {
    WHY="клавиша $name не отправлена: $(tail -n 1 "$dir/keys.log")"
    return 1
  }
  wait_receipts "$dir/$name.receipts" "$BEFORE" 1 || {
    WHY="клавиша $name: $WHY"
    return 1
  }
  got="$(rc "$dir/$name.receipts.stdout" 0 action) от $(rc "$dir/$name.receipts.stdout" 0 source)"
  if [[ "$got" != "$action от key" ]]; then
    WHY="клавиша $name: квитанция «${got}», ожидалась «$action от key»"
    return 1
  fi
  OUTCOME="$(rc "$dir/$name.receipts.stdout" 0 error)"
  [[ "$OUTCOME" != нет ]] || OUTCOME=ok
  KREV="$(rc "$dir/$name.receipts.stdout" 0 revision)"
}

# Квитанция номер index после BEFORE — команда ядра из тела панели: body_cmd <каталог> <имя> <команда> <index>.
# Отказ — в OUTCOME, ревизия — в KREV; иначе WHY.
body_cmd() {
  local dir="$1" name="$2" command="$3" index="$4" got
  WHY=""
  OUTCOME=""
  KREV=""
  wait_receipts "$dir/$name.body" "$BEFORE" $((index + 1)) || {
    WHY="$name: $WHY"
    return 1
  }
  got="$(rc "$dir/$name.body.stdout" "$index" action) от $(rc "$dir/$name.body.stdout" "$index" source)"
  if [[ "$got" != "$command от button" ]]; then
    WHY="$name: квитанция тела «${got}», ожидалась «$command от button»"
    return 1
  fi
  OUTCOME="$(rc "$dir/$name.body.stdout" "$index" error)"
  [[ "$OUTCOME" != нет ]] || OUTCOME=ok
  KREV="$(rc "$dir/$name.body.stdout" "$index" revision)"
}

# После клавиши и опроса исхода: записей кольца с номером больше BEFORE ровно n; иначе WHY.
receipts_count() {
  local dir="$1" name="$2" n="$3" seen
  WHY=""
  receipts_get "$dir/$name.count" "$BEFORE" || {
    WHY="ui.receipts не прочитан: $(oneline "$dir/$name.count.stderr")"
    return 1
  }
  seen="$(jv "$dir/$name.count.stdout" 'ok.ui.receipts.receipts[#]' || echo ?)"
  [[ "$seen" == "$n" ]] || {
    WHY="записей кольца после клавиши $name — $seen, ожидалось $n: $(oneline "$dir/$name.count.stdout")"
    return 1
  }
}

# --- уведомления ---

# Часы потока уведомлений: notify_hold <каталог> on|off; отказ — ошибка исполнения: без остановки пункт судил бы
# поток, который уходит по времени.
notify_hold() {
  ui_cmd "$profile" "$1/hold-$2" ui notifications hold "$2" || fatal "часы уведомлений ($2): $WHY"
}

# Поток активного воркспейса (ui.notifications) в <prefix>.stdout; иначе WHY.
notes_read() {
  WHY=""
  ctl "$profile" "$1" --json --timeout "$CTL_TIMEOUT_MS" ui notifications list || {
    WHY="ui.notifications не прочитан: $(oneline "$1.stdout") $(oneline "$1.stderr")"
    return 1
  }
}

# Поле показанного уведомления потока: shown_note <файл> <поле>; «нет» — показанного уведомления или поля нет.
shown_note() {
  local id
  id="$(jv "$1" ok.ui.notifications.shown 2>/dev/null || echo null)"
  if [[ "$id" == null ]]; then
    echo нет
    return 0
  fi
  jv "$1" "ok.ui.notifications.items[id=$id].$2" 2>/dev/null || echo нет
}

# Проверки потока для wait_notes: последний аргумент — файл чтения.
notes_count() {
  [[ "$(jv "$2" 'ok.ui.notifications.items[#]' 2>/dev/null || echo нет)" == "$1" ]]
}
# Показано уведомление с этим заголовком и подписью действия (null — без действия).
shown_is() {
  [[ "$(shown_note "$3" title)" == "$1" && "$(shown_note "$3" action)" == "$2" ]]
}
# В потоке n уведомлений и показано это: count_shown <n> <заголовок> <действие> <файл>.
count_shown() {
  notes_count "$1" "$4" && shown_is "$2" "$3" "$4"
}

# Опрос ui.notifications до истинности проверки: wait_notes <prefix> <что ждём> <проверка> [аргумент…]; файл
# чтения добавляется последним аргументом проверки. Иначе WHY.
wait_notes() {
  local prefix="$1" what="$2" deadline
  shift 2
  WHY=""
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if notes_read "$prefix" && "$@" "$prefix.stdout"; then
      return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс ui.notifications не показал: $what ($(oneline "$prefix.stdout"))"
      return 1
    fi
    sleep "$POLL"
  done
}

# Подпись узла ui.inspect по ключу сверки: ck_label <файл> <ключ>; «нет» — узла нет.
ck_label() {
  jv "$1" "ok.ui.inspect.components[ck=$2].label" 2>/dev/null || echo нет
}
# Уведомление в слоте строки статуса: заголовок и подпись действия («нет» — части нет).
toast_is() {
  [[ "$(ck_label "$3" status.toast.title)" == "$1" && "$(ck_label "$3" status.toast.action)" == "$2" ]]
}
# Уведомление в слоте со счётчиком: toast_more <заголовок> <действие> <подпись счётчика> <файл>.
toast_more() {
  toast_is "$1" "$2" "$4" && [[ "$(ck_label "$4" status.toast.more)" == "$3" ]]
}

# AXPress кнопки окна по описанию с записью в журнал клавиш: ax_press <каталог> <описание>; иначе WHY.
ax_press() {
  printf '%s AXPress «%s»\n' "$(now_ms)" "$2" >>"$1/keys.log"
  osascript -l JavaScript -e "$AX_PRESS_JS" "$owner_pid" "$2" >>"$1/keys.log" 2>&1 || {
    WHY="«${2}» не нажата по AX: $(tail -n 1 "$1/keys.log")"
    return 1
  }
}

# Поповер «Уведомления» (ui.overlay): строки новые сверху, курсор. ui.overlay — в <prefix>.stdout.
overlay_read() {
  ctl "$profile" "$1" --json --timeout "$CTL_TIMEOUT_MS" ui overlay
}
# Поле поповера ui.overlay: pop <файл> <путь от popover>; «нет» — поповера или поля нет.
pop() {
  jv "$1" "ok.ui.overlay.popover.$2" 2>/dev/null || echo нет
}
# Проверки поповера для wait_overlay: последний аргумент — файл чтения.
pop_is() {
  [[ "$(pop "$3" "$1")" == "$2" ]]
}
pop_closed() {
  [[ "$(jv "$1" ok.ui.overlay.pid 2>/dev/null || echo нет)" != нет && "$(pop "$1" owner)" == нет ]]
}

# Опрос ui.overlay до истинности проверки: wait_overlay <prefix> <что ждём> <проверка> [аргумент…]. Иначе WHY.
wait_overlay() {
  local prefix="$1" what="$2" deadline
  shift 2
  WHY=""
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if overlay_read "$prefix" && "$@" "$prefix.stdout"; then
      return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс ui.overlay не показал: $what ($(oneline "$prefix.stdout"))"
      return 1
    fi
    sleep "$POLL"
  done
}

# Панель навигатора открытой рабочей области — в NAV, фокус раскладки на ней, режим навигации, фильтра нет.
# Иначе ошибка исполнения: без фокуса у навигатора клавиши пункта ему не дойдут.
nav_focus() {
  local dir="$1" item="$2"
  ctl "$profile" "$dir/nav-layout" --json --timeout "$CTL_TIMEOUT_MS" layout get --all ||
    fatal "$item: query.layout не прочитан: $(oneline "$dir/nav-layout.stdout")"
  NAV="$(jv "$dir/nav-layout.stdout" ok.value.layout.navigator || echo null)"
  [[ "$NAV" != null && -n "$NAV" ]] || fatal "$item: в открытой рабочей области нет навигатора"
  core_cmd "$profile" "$dir/nav-focus" panel focus "$NAV" --workspace "$ws" || fatal "$item: $WHY"
  wait_ui "$dir/nav-focused" "фокус у панели навигатора $NAV" panel_focused || fatal "$item: $WHY"
  front_ok "$owner_pid" "$dir" || fatal "$item: $WHY"
  if ! chip_is нет "$dir/nav-focused.stdout"; then
    clear_filter "$dir" || fatal "$item: фильтр прошлого пункта не снят: $WHY"
  fi
  wait_mode "$dir/nav-mode" navigation || fatal "$item: $WHY"
}

# Снять фильтр навигатора: строка фильтра открывается с его текстом, Esc снимает фильтр и закрывает её. Иначе WHY.
clear_filter() {
  local dir="$1"
  ui_cmd "$profile" "$dir/filter-open" ui filter || return 1
  wait_mode "$dir/filter-input" input || return 1
  to_front "$dir" || return 1
  key "$dir/keys.log" "$K_ESC" || {
    WHY="Esc не отправлен"
    return 1
  }
  wait_ui "$dir/filter-cleared" "фильтр навигатора снят" chip_is нет || return 1
  wait_mode "$dir/filter-mode" navigation
}

# Курсор навигатора на строку id клавишами j и k: каждая клавиша — своя квитанция list.down или list.up. Иначе WHY.
cursor_to() {
  local dir="$1" want="$2" step=0 sel ids i_sel i_want
  while :; do
    ui_read "$profile" "$dir/cursor" inspect || {
      WHY="ui.inspect не прочитан: $(oneline "$dir/cursor.stderr")"
      return 1
    }
    sel="$(tree_fact "$dir/cursor.stdout" selected 2>/dev/null || echo нет)"
    [[ "$sel" != "$want" ]] || return 0
    ids="$(tree_ids "$dir/cursor.stdout" || true)"
    i_want="$(index_of "$ids" "$want")"
    i_sel="$(index_of "$ids" "$sel")"
    if ((i_want < 0)); then
      WHY="строки $want нет в дереве: $ids"
      return 1
    fi
    if ((step >= 20)); then
      WHY="курсор не дошёл до $want за 20 клавиш: курсор на $sel"
      return 1
    fi
    step=$((step + 1))
    if ((i_sel < 0 || i_sel > i_want)); then
      press "$dir" "cursor-$want-$step" list.up "$K_K" || return 1
    else
      press "$dir" "cursor-$want-$step" list.down "$K_J" || return 1
    fi
  done
}

# Enter на строке проекта: квитанции list.activate от клавиши и project.open из тела; маршрут — последняя область
# проекта. Расхождения — в failures.
enter_project() {
  local dir="$1" n="$2" project="$3" want="$4" route
  nav_focus "$dir" "$item"
  cursor_to "$dir" "p:$project" || {
    failures+=("$n: $WHY")
    return 0
  }
  press "$dir" "enter-$n" list.activate "$K_ENTER" || {
    failures+=("$n: $WHY")
    return 0
  }
  body_cmd "$dir" "enter-$n" project.open 1 || {
    failures+=("$n: $WHY")
    return 0
  }
  [[ "$OUTCOME" == ok ]] || failures+=("$n: project.open — отказ $OUTCOME")
  route="$(route_of "$dir/route-$n")"
  [[ "$route" == "$want" ]] || failures+=("Enter на проекте $n: маршрут $route, ожидалась его последняя область $want")
}

# --- пункты ---

# Enter на проекте открывает его последнюю область: alpha — a-feat, затем beta — b-feat (вторые области обоих).
item_nav_open() {
  local item=nav-open dir="$run/nav-open"
  failures=()
  log "== $item"
  core_cmd "$profile" "$dir/open-a2" workbench open --target "$A2" --workspace "$ws" || fatal "условие пункта: $WHY"
  core_cmd "$profile" "$dir/open-b2" workbench open --target "$B2" --workspace "$ws" || fatal "условие пункта: $WHY"
  enter_project "$dir" alpha "$P_A" "$A2"
  enter_project "$dir" beta "$P_B" "$B2"
  conclude "$item" "после посещения a-feat и b-feat Enter на alpha открыл a-feat, Enter на beta — b-feat; квитанции list.activate от key и project.open от button"
}

# x на текущем проекте (beta, область b-feat): одно действие, строка «Вне списка» последней, маршрут, раскладка и
# фокус прежние. Показ через выбор — этап 9.
item_nav_show_hide() {
  local item=nav-show-hide dir="$run/nav-show-hide" before after listed
  failures=()
  log "== $item"
  nav_focus "$dir" "$item"
  before="$(layout_canon "$dir/before.layout")"
  cursor_to "$dir" "p:$P_B" || {
    record "$item" fail "$WHY"
    return 0
  }
  if press "$dir" hide navigator.hide "$K_X"; then
    [[ "$OUTCOME" == ok && "$KREV" =~ ^[0-9]+$ ]] ||
      failures+=("x: исход $OUTCOME, ревизия $KREV")
    wait_ui "$dir/hidden" "строка beta с отметкой «${MARK_UNLISTED}» последней" all_of \
      "unlisted_mark p:$P_B" "last_project_is p:$P_B" || failures+=("$WHY")
    receipts_count "$dir" hide 1 || failures+=("$WHY")
    listed="$(catalog "$dir/listed" listed)"
    [[ "$(pos_in "$listed" beta)" == нет ]] || failures+=("beta в списке каталога: $listed")
    [[ "$(route_of "$dir/route")" == "$B2" ]] || failures+=("маршрут сменился: $(route_of "$dir/route")")
    after="$(layout_canon "$dir/after.layout")"
    [[ "$before" != "?" && "$after" == "$before" ]] || failures+=("раскладка или фокус изменились: $before → $after")
  else
    failures+=("$WHY")
  fi
  core_cmd "$profile" "$dir/show" project show "$P_B" --workspace "$ws" || fatal "$item: возврат beta в список: $WHY"
  conclude "$item" "x — одна квитанция navigator.hide; beta — последняя строка «${MARK_UNLISTED}», маршрут b-feat, раскладка и фокус прежние (показ через выбор — этап 9)"
}

# J и K с убранным gamma между beta и delta: живые меняются местами, позиция убранного не трогается; при фильтре K
# не действует.
item_nav_order() {
  local item=nav-order dir="$run/nav-order" cat removed pb pc pd step
  failures=()
  log "== $item"
  core_cmd "$profile" "$dir/order-b" project order "$P_B" --to 1 --workspace "$ws" || fatal "условие пункта: $WHY"
  core_cmd "$profile" "$dir/order-c" project order "$P_C" --to 2 --workspace "$ws" || fatal "условие пункта: $WHY"
  core_cmd "$profile" "$dir/order-d" project order "$P_D" --to 3 --workspace "$ws" || fatal "условие пункта: $WHY"
  core_cmd "$profile" "$dir/remove-c" project remove "$P_C" --workspace "$ws" || fatal "условие пункта: $WHY"
  nav_focus "$dir" "$item"
  cursor_to "$dir" "p:$P_D" || {
    record "$item" fail "$WHY"
    return 0
  }
  for step in K J; do
    if [[ "$step" == K ]]; then
      press "$dir" order-K navigator.list_up "$K_K" shift || {
        failures+=("$WHY")
        break
      }
    else
      press "$dir" order-J navigator.list_down "$K_J" shift || {
        failures+=("$WHY")
        break
      }
    fi
    [[ "$OUTCOME" == ok && "$KREV" =~ ^[0-9]+$ ]] || failures+=("$step: исход $OUTCOME, ревизия $KREV")
    cat="$(catalog "$dir/listed-$step" listed)"
    removed="$(catalog "$dir/removed-$step" removed)"
    pb="$(pos_in "$cat" beta)"
    pd="$(pos_in "$cat" delta)"
    pc="$(pos_in "$removed" gamma)"
    if [[ ! "$pb$pc$pd" =~ ^[0-9]+$ ]]; then
      failures+=("$step: позиции не прочитаны: список $cat, убранные $removed")
    elif [[ "$step" == K ]] && ! ((pd < pc && pc < pb)); then
      failures+=("K на delta: позиции delta $pd, убранный gamma $pc, beta $pb — ожидалось delta < gamma < beta")
    elif [[ "$step" == J ]] && ! ((pb < pc && pc < pd)); then
      failures+=("J на delta: позиции beta $pb, убранный gamma $pc, delta $pd — ожидалось beta < gamma < delta")
    fi
  done
  cat="$(catalog "$dir/listed-filter-before" listed)"
  ui_cmd "$profile" "$dir/filter" ui filter ta || fatal "$item: $WHY"
  wait_ui "$dir/filtered" "выдача фильтра «ta»" has_row "p:$P_D" || fatal "$item: $WHY"
  to_front "$dir" || fatal "$item: $WHY"
  key "$dir/keys.log" "$K_ENTER" || fatal "$item: Enter не отправлен"
  wait_mode "$dir/filter-left" navigation || fatal "$item: $WHY"
  wait_ui "$dir/chip" "плашка запроса «ta»" chip_is ta || failures+=("$WHY")
  if press "$dir" order-filter navigator.list_up "$K_K" shift; then
    [[ "$OUTCOME" == not_applicable ]] || failures+=("K при фильтре: исход $OUTCOME, ожидался not_applicable")
    [[ -n "$cat" && "$(catalog "$dir/listed-filter-after" listed)" == "$cat" ]] ||
      failures+=("K при фильтре изменил порядок: $cat → $(catalog "$dir/listed-filter-after" listed)")
  else
    failures+=("$WHY")
  fi
  clear_filter "$dir" || fatal "$item: $WHY"
  core_cmd "$profile" "$dir/restore-c" project restore "$P_C" --workspace "$ws" || fatal "$item: возврат gamma: $WHY"
  conclude "$item" "K и J на delta меняют её местами с beta через убранный gamma, позиция gamma между ними сохраняется; при фильтре «ta» K — not_applicable, порядок прежний"
}

# r на delta, новое имя omega, Enter; затем на пустом потоке уведомлений r, занятое имя beta, Enter: отказ name_taken и
# уведомление «Имя «beta» уже занято» тона wait в строке статуса. Уведомления прошлых пунктов с действием держали бы
# слот: поток пустеет перезапуском владельца (как в notify-list), часы стоят от занятого имени до суждения слота.
item_nav_rename() {
  local item=nav-rename dir="$run/nav-rename" field title
  failures=()
  log "== $item"
  nav_focus "$dir" "$item"
  cursor_to "$dir" "p:$P_D" || {
    record "$item" fail "$WHY"
    return 0
  }
  field="layout.panel.$NAV.tree.row.p:$P_D.input"
  rename_round "$dir" omega delta || {
    record "$item" fail "$WHY"
    return 0
  }
  [[ "$OUTCOME" == ok && "$KREV" =~ ^[0-9]+$ ]] || failures+=("project.rename omega: исход $OUTCOME, ревизия $KREV")
  title="$(title_of "$dir/title-1" "$P_D")"
  [[ "$title" == omega ]] || failures+=("имя в каталоге «${title}», ожидалось omega")
  empty_stream "$dir/relaunch" "$item"
  nav_focus "$dir/relaunch" "$item"
  cursor_to "$dir" "p:$P_D" || {
    record "$item" fail "$WHY"
    return 0
  }
  notify_hold "$dir" on
  if rename_round "$dir" beta omega; then
    [[ "$OUTCOME" == name_taken ]] || failures+=("занятое имя beta: исход $OUTCOME, ожидался name_taken")
    title="$(title_of "$dir/title-2" "$P_D")"
    [[ "$title" == omega ]] || failures+=("после занятого имени в каталоге «${title}», ожидалось прежнее omega")
    taken_note "$dir"
  else
    failures+=("$WHY")
  fi
  notify_hold "$dir" off
  conclude "$item" "r, omega, Enter — project.rename от button, имя omega в каталоге; занятое beta — отказ name_taken, имя прежнее, в строке статуса уведомление «${TAKEN_TITLE}» тона wait без действия"
}

TAKEN_TITLE="Имя «beta» уже занято"
TAKEN_TEXT="Имя проекта уникально внутри воркспейса."

# Уведомление занятого имени: показано в потоке (тон wait, текст прототипа, без действия) и в слоте строки статуса.
# Расхождения — в failures.
taken_note() {
  local dir="$1" got
  wait_notes "$dir/notes-taken" "показано «${TAKEN_TITLE}» без действия" shown_is "$TAKEN_TITLE" null || {
    failures+=("$WHY")
    return 0
  }
  got="$(shown_note "$dir/notes-taken.stdout" tone)|$(shown_note "$dir/notes-taken.stdout" text)"
  [[ "$got" == "wait|$TAKEN_TEXT" ]] || failures+=("уведомление занятого имени: «${got}», ожидалось «wait|$TAKEN_TEXT»")
  wait_ui "$dir/toast-taken" "в строке статуса «${TAKEN_TITLE}» без действия" toast_is "$TAKEN_TITLE" нет ||
    failures+=("$WHY")
}

# Пустой поток уведомлений: перезапуск владельца на том же профиле (запуск уведомлений не даёт), активный воркспейс —
# воркспейс пунктов. Иначе ошибка исполнения.
empty_stream() {
  local dir="$1" item="$2"
  mkdir -p "$dir"
  quit_owner "$profile" "$dir" "$owner_pid"
  owner_pid=""
  launch_normal "$profile" "$dir/relaunch"
  owner_pid="$OWNER_PID"
  notes_read "$dir/notes-empty" || fatal "$item: $WHY"
  [[ "$(jv "$dir/notes-empty.stdout" ok.ui.notifications.workspace || echo нет)" == "$ws" ]] ||
    fatal "$item: активный воркспейс после перезапуска не воркспейс пунктов: $(oneline "$dir/notes-empty.stdout")"
  notes_count 0 "$dir/notes-empty.stdout" || fatal "$item: поток после перезапуска не пуст: $(oneline "$dir/notes-empty.stdout")"
}

# Один круг переименования: r, поле с прежним именем, набор нового, Enter; квитанция project.rename — в OUTCOME и
# KREV. Иначе WHY.
rename_round() {
  local dir="$1" name="$2" old="$3"
  press "$dir" "rename-$name" navigator.rename "$K_R" || return 1
  wait_ui "$dir/field-$name" "поле имени с текстом $old" field_is "$old" || return 1
  type_text "$dir" "$name" || return 1
  wait_ui "$dir/typed-$name" "поле имени с текстом $name" field_is "$name" || return 1
  receipts_last "$dir/commit-$name.before" || return 1
  BEFORE="$LAST"
  to_front "$dir" || return 1
  key "$dir/keys.log" "$K_ENTER" || {
    WHY="Enter не отправлен"
    return 1
  }
  body_cmd "$dir" "commit-$name" project.rename 0
}
field_is() {
  [[ "$(comp "$2" "$field" state.text_field.value 2>/dev/null || echo нет)" == "$1" &&
    "$(comp "$2" "$field" first_responder 2>/dev/null || echo нет)" == true ]]
}

# D на текущем beta: «Убран» с подсказкой u, вид прежний, u возвращает; снова D и уход в alpha — строки beta нет,
# кнопка «Вернуть проект» уведомления в строке статуса возвращает beta на прежнее место. Часы потока стоят от
# второго D до возврата: клавиши ухода дольше времени уведомления в слоте.
item_nav_remove_current() {
  local item=nav-remove-current dir="$run/nav-remove-current" before after listed pos
  failures=()
  log "== $item"
  core_cmd "$profile" "$dir/open-b2" workbench open --target "$B2" --workspace "$ws" || fatal "условие пункта: $WHY"
  nav_focus "$dir" "$item"
  listed="$(catalog "$dir/listed-before" listed)"
  pos="$(pos_in "$listed" beta)"
  before="$(layout_canon "$dir/before.layout")"
  cursor_to "$dir" "p:$P_B" || {
    record "$item" fail "$WHY"
    return 0
  }
  press "$dir" remove-1 navigator.remove "$K_D" shift || {
    record "$item" fail "$WHY"
    return 0
  }
  [[ "$OUTCOME" == ok && "$KREV" =~ ^[0-9]+$ ]] || failures+=("D: исход $OUTCOME, ревизия $KREV")
  wait_ui "$dir/removed" "строка beta «${MARK_REMOVED}» с «${RESTORE_HINT}»" all_of "removed_mark p:$P_B" \
    "quick_is p:$P_B" || failures+=("$WHY")
  [[ "$(pos_in "$(catalog "$dir/removed-section" removed)" beta)" != нет ]] || failures+=("beta не в разделе убранных")
  [[ "$(route_of "$dir/route-1")" == "$B2" ]] || failures+=("после D маршрут $(route_of "$dir/route-1"), а не b-feat")
  after="$(layout_canon "$dir/after.layout")"
  [[ "$before" != "?" && "$after" == "$before" ]] ||
    failures+=("после D раскладка или фокус изменились: $before → $after")
  if press "$dir" restore navigator.restore "$K_U"; then
    [[ "$OUTCOME" == ok && "$KREV" =~ ^[0-9]+$ ]] || failures+=("u: исход $OUTCOME, ревизия $KREV")
    [[ "$(pos_in "$(catalog "$dir/listed-restored" listed)" beta)" == "$pos" ]] ||
      failures+=("после u beta в списке на месте $(pos_in "$(catalog "$dir/listed-restored" listed)" beta), а не $pos")
    wait_ui "$dir/restored" "строка beta без отметки" no_mark "p:$P_B" || failures+=("$WHY")
  else
    failures+=("$WHY")
  fi
  notify_hold "$dir" on
  if press "$dir" remove-2 navigator.remove "$K_D" shift; then
    enter_project "$dir" leave "$P_A" "$A2"
    nav_focus "$dir" "$item"
    if wait_ui "$dir/left" "строки beta нет после ухода" no_row "p:$P_B"; then
      restore_by_toast "$dir" "$pos"
    else
      failures+=("$WHY")
    fi
  else
    failures+=("$WHY")
  fi
  notify_hold "$dir" off
  if [[ "$(pos_in "$(catalog "$dir/removed-end" removed)" beta)" != нет ]]; then
    core_cmd "$profile" "$dir/restore-b" project restore "$P_B" --workspace "$ws" || fatal "$item: возврат beta: $WHY"
  fi
  conclude "$item" "D на текущем beta — «${MARK_REMOVED}» с «${RESTORE_HINT}», маршрут, раскладка и фокус прежние; u вернул beta на место $pos; после второго D и ухода в alpha строки beta нет, «${RESTORE_ACTION}» уведомления в строке статуса (notification.run от button) вернул её на место $pos"
}

# Возврат beta кнопкой «Вернуть проект» показанного уведомления строки статуса: restore_by_toast <каталог> <место>.
# Квитанция notification.run от button, beta снова в списке на прежнем месте и строкой без отметки. Расхождения — в
# failures.
restore_by_toast() {
  local dir="$1" pos="$2" title="Проект «beta» убран из каталога" got
  wait_notes "$dir/notes-left" "показано «${title}» с «${RESTORE_ACTION}»" shown_is "$title" "$RESTORE_ACTION" || {
    failures+=("$WHY")
    return 0
  }
  wait_ui "$dir/toast-left" "в строке статуса «${title}» с «${RESTORE_ACTION}»" toast_is "$title" "$RESTORE_ACTION" || {
    failures+=("$WHY")
    return 0
  }
  receipts_last "$dir/toast-run.before" || fatal "$item: $WHY"
  BEFORE="$LAST"
  ax_press "$dir" "$RESTORE_ACTION" || {
    failures+=("$WHY")
    return 0
  }
  if ! wait_receipts "$dir/toast-run" "$BEFORE" 1; then
    failures+=("«${RESTORE_ACTION}»: $WHY")
    return 0
  fi
  got="$(rc "$dir/toast-run.stdout" 0 action) от $(rc "$dir/toast-run.stdout" 0 source), отказ $(rc "$dir/toast-run.stdout" 0 error)"
  [[ "$got" == "notification.run от button, отказ нет" ]] ||
    failures+=("«${RESTORE_ACTION}»: квитанция «${got}», ожидалась «notification.run от button» без отказа")
  wait_ui "$dir/toast-restored" "строка beta без отметки после возврата из уведомления" no_mark "p:$P_B" ||
    failures+=("$WHY")
  [[ "$(pos_in "$(catalog "$dir/listed-toast" listed)" beta)" == "$pos" ]] ||
    failures+=("после «${RESTORE_ACTION}» beta в списке на месте $(pos_in "$(catalog "$dir/listed-toast" listed)" beta), а не $pos")
}
quick_is() {
  [[ "$(row_part "$2" "$1" action.quick)" == "$RESTORE_HINT" ]]
}

# /, запрос «l», x на epsilon в разделе «Не в списке»: проект показан, запрос и курсор сохранены.
item_nav_filter() {
  local item=nav-filter dir="$run/nav-filter"
  failures=()
  log "== $item"
  core_cmd "$profile" "$dir/hide-e" project hide "$P_E" --workspace "$ws" || fatal "условие пункта: $WHY"
  nav_focus "$dir" "$item"
  press "$dir" slash panel.filter "$K_SLASH" || {
    record "$item" fail "$WHY"
    return 0
  }
  wait_mode "$dir/typing" input || {
    record "$item" fail "$WHY"
    return 0
  }
  type_text "$dir" l || {
    record "$item" fail "$WHY"
    return 0
  }
  wait_ui "$dir/found" "выдача «l»: alpha в списке, epsilon в «Не в списке»" all_of "has_row p:$P_A" \
    "has_row s:outside" "has_row p:$P_E" || {
    record "$item" fail "$WHY"
    return 0
  }
  (($(index_of "$(tree_ids "$dir/found.stdout")" s:outside) < $(index_of "$(tree_ids "$dir/found.stdout")" "p:$P_E"))) ||
    failures+=("epsilon не в разделе «Не в списке»: $(tree_ids "$dir/found.stdout")")
  to_front "$dir" || fatal "$item: $WHY"
  key "$dir/keys.log" "$K_ENTER" || fatal "$item: Enter не отправлен"
  wait_mode "$dir/left" navigation || {
    record "$item" fail "$WHY"
    return 0
  }
  cursor_to "$dir" "p:$P_E" || {
    record "$item" fail "$WHY"
    return 0
  }
  if press "$dir" show navigator.hide "$K_X"; then
    [[ "$OUTCOME" == ok && "$KREV" =~ ^[0-9]+$ ]] || failures+=("x: исход $OUTCOME, ревизия $KREV")
    [[ "$(pos_in "$(catalog "$dir/listed" listed)" epsilon)" =~ ^[0-9]+$ ]] ||
      failures+=("epsilon не в списке каталога: $(catalog "$dir/listed" listed)")
    wait_ui "$dir/shown" "запрос «l» и курсор на epsilon после показа" all_of "chip_is l" "sel_is p:$P_E" \
      "no_row s:outside" || failures+=("$WHY")
  else
    failures+=("$WHY")
  fi
  clear_filter "$dir" || fatal "$item: $WHY"
  conclude "$item" "/ — panel.filter от key, «l» — epsilon в «Не в списке»; x — navigator.hide, epsilon в списке каталога, запрос «l» и курсор на epsilon сохранены"
}

# Курсор на omega (бывший delta); скрытие beta и перенос gamma в другой воркспейс из CLI курсор не сдвигают.
item_nav_cursor() {
  local item=nav-cursor dir="$run/nav-cursor"
  failures=()
  log "== $item"
  nav_focus "$dir" "$item"
  cursor_to "$dir" "p:$P_D" || {
    record "$item" fail "$WHY"
    return 0
  }
  core_cmd "$profile" "$dir/hide-b" project hide "$P_B" --workspace "$ws" || fatal "условие пункта: $WHY"
  wait_ui "$dir/hidden" "строки beta нет, курсор на omega" all_of "no_row p:$P_B" "sel_is p:$P_D" ||
    failures+=("скрытие beta: $WHY; курсор $(tree_fact "$dir/hidden.stdout" selected 2>/dev/null || echo нет)")
  core_cmd "$profile" "$dir/move-c" project move "$P_C" --to "$ws2" --all || fatal "условие пункта: $WHY"
  wait_ui "$dir/moved" "строки gamma нет, курсор на omega" all_of "no_row p:$P_C" "sel_is p:$P_D" ||
    failures+=("перенос gamma: $WHY; курсор $(tree_fact "$dir/moved.stdout" selected 2>/dev/null || echo нет)")
  core_cmd "$profile" "$dir/show-b" project show "$P_B" --workspace "$ws" || fatal "$item: возврат beta: $WHY"
  conclude "$item" "курсор на omega остался после скрытия beta и переноса gamma в другой воркспейс из CLI"
}

# Проект и область маршрута по query.tree: «название проекта<TAB>название области»; пусто — не прочитаны.
route_titles() {
  ctl "$profile" "$1" --json --timeout "$CTL_TIMEOUT_MS" tree --all || return 0
  /usr/bin/perl -MJSON::PP -e 'local $/; my $v = JSON::PP->new->utf8->decode(<STDIN>)->{ok}{value};
    binmode STDOUT, ":utf8"; my $wb = $v->{route}{workbench} // "";
    for my $w (@{ $v->{workspaces} }) { for my $p (@{ $w->{projects} }) { for my $b (@{ $p->{workbenches} // [] }) {
      if ($b->{id} eq $wb) { print "$p->{title}\t$b->{title}\n"; exit 0 } } } }' <"$1.stdout" 2>/dev/null || true
}

# Часть зоны, где активна панель навигатора NAV, по кадрам query.layout: «зона.номер ширина высота stub».
nav_part() {
  /usr/bin/perl -MJSON::PP -e 'my ($panel) = @ARGV; local $/; my $v = JSON::PP->new->utf8->decode(<STDIN>)->{ok}{value};
    for my $p (@{ $v->{frames}{parts} // [] }) {
      next unless ($p->{active} // "") eq $panel;
      printf "%s.%d %s %s %s\n", $p->{zone}, $p->{index}, $p->{body}{width}, $p->{body}{height}, $p->{stub} ? "true" : "false";
      exit 0;
    }
    exit 1' "$NAV" <"$1"
}

# Вид навигатора по зоне (ui.inspect), последний аргумент — файл чтения.
# Справа — дерево с видимыми строками, без обзора и крошек.
zone_tree() {
  [[ -n "$(tree_ids "$1" || true)" ]] &&
    [[ "$(comp "$1" "layout.panel.$NAV.overview" visible 2>/dev/null || echo нет)" != true ]] &&
    [[ "$(comp "$1" "layout.panel.$NAV.strip" visible 2>/dev/null || echo нет)" != true ]]
}
# В центре — обзор проекта маршрута с его названием, строк дерева нет.
zone_overview() {
  [[ "$(comp "$2" "layout.panel.$NAV.overview" visible 2>/dev/null || echo нет)" == true &&
    "$(comp "$2" "layout.panel.$NAV.overview.title" label 2>/dev/null || echo нет)" == "$1" &&
    -z "$(tree_ids "$2" || true)" ]]
}
# Внизу — крошки «воркспейс / проект / область» маршрута, строк дерева нет.
zone_strip() {
  [[ "$(comp "$3" "layout.panel.$NAV.strip" visible 2>/dev/null || echo нет)" == true &&
    "$(comp "$3" "layout.panel.$NAV.strip.crumbs.2" label 2>/dev/null || echo нет)" == "$1" &&
    "$(comp "$3" "layout.panel.$NAV.strip.crumbs.3" label 2>/dev/null || echo нет)" == "$2" &&
    -z "$(tree_ids "$3" || true)" ]]
}
# Заглушка «Развернуть» части place: видима, с подписью навигатора и кнопкой.
zone_stub() {
  [[ "$(comp "$2" "layout.part.$1.stub" visible 2>/dev/null || echo нет)" == true &&
    "$(comp "$2" "layout.part.$1.stub" label 2>/dev/null || echo нет)" == "$NAV_STUB" &&
    "$(comp "$2" "layout.part.$1.stub.expand" visible 2>/dev/null || echo нет)" == true ]]
}

# Навигатор переносится в правую, центральную и нижнюю зоны: справа дерево, в центре обзор открытого проекта, внизу
# крошки маршрута; внизу место уже min_size — заглушка «Развернуть». В конце лишние части закрываются, навигатор
# возвращается в колонку.
item_nav_zones() {
  local item=nav-zones dir="$run/nav-zones" titles project bench zone part placed n extra extras=()
  failures=()
  log "== $item"
  nav_focus "$dir" "$item"
  titles="$(route_titles "$dir/route")"
  project="${titles%%$'\t'*}"
  bench="${titles#*$'\t'}"
  [[ -n "$titles" && "$project" != "$titles" ]] || fatal "условие пункта: маршрут не прочитан: $(oneline "$dir/route.stdout")"
  for zone in right center bottom; do
    core_cmd "$profile" "$dir/move-$zone" panel move "$NAV" --zone "$zone" --workspace "$ws" ||
      fatal "условие пункта: $WHY"
    case "$zone" in
      right) wait_ui "$dir/$zone" "дерево навигатора справа без обзора и крошек" zone_tree ;;
      center) wait_ui "$dir/$zone" "обзор проекта $project в центре без строк дерева" zone_overview "$project" ;;
      bottom) wait_ui "$dir/$zone" "крошки $project / $bench внизу без строк дерева" zone_strip "$project" "$bench" ;;
    esac || failures+=("$zone: $WHY")
  done
  # Изменение размера не сжимает место ниже min_size, перенос в новую часть место не проверяет (ADR-0009): терминалы
  # встают частями рядом с навигатором, пока его место не станет уже min_size.
  placed=""
  for n in 1 2 3 4 5 6; do
    ctl "$profile" "$dir/parts-$n" --json --timeout "$CTL_TIMEOUT_MS" layout get --all || fatal "$item: query.layout не прочитан"
    placed="$(nav_part "$dir/parts-$n.stdout")" || fatal "$item: часть навигатора внизу не найдена в кадрах query.layout"
    awk -v w="$NAV_MIN_W" '$2 >= w { exit 1 }' <<<"$placed" && break
    core_cmd "$profile" "$dir/open-$n" panel open terminal --zone bottom --workspace "$ws" || fatal "условие пункта: $WHY"
    extra="$(jv "$dir/open-$n.stdout" ok.value.panel)" || fatal "условие пункта: panel open не назвал панель"
    extras+=("$extra")
    core_cmd "$profile" "$dir/part-$n" panel move-part "$extra" --to "$NAV" --edge after --workspace "$ws" ||
      fatal "условие пункта: $WHY"
  done
  printf '%s\n' "$placed" >"$dir/stub.part"
  read -r part _ _ _ <<<"$placed"
  awk -v w="$NAV_MIN_W" '$2 >= w || $4 != "true" { exit 1 }' <<<"$placed" ||
    failures+=("ниже min_size: часть $placed, ожидались ширина тела меньше $NAV_MIN_W и stub")
  wait_ui "$dir/stub" "заглушка «${NAV_STUB}» части $part" zone_stub "$part" || failures+=("заглушка: $WHY")
  for extra in ${extras[@]+"${extras[@]}"}; do
    core_cmd "$profile" "$dir/close-$extra" panel close "$extra" --workspace "$ws" || fatal "$item: $WHY"
  done
  core_cmd "$profile" "$dir/back" panel move "$NAV" --zone left --workspace "$ws" || fatal "$item: возврат в колонку: $WHY"
  wait_ui "$dir/left" "дерево навигатора в колонке" zone_tree || fatal "$item: навигатор не вернулся в колонку: $WHY"
  conclude "$item" "справа дерево, в центре обзор $project, внизу крошки $project / $bench, ниже min_size — заглушка «Развернуть»; навигатор вернулся в колонку"
}

# Кнопки окна по AX: «описание<TAB>подсказка<TAB>доступность» по строке.
AX_BUTTONS_JS='function run(argv) {
  const se = Application("System Events");
  const proc = se.processes.whose({unixId: Number(argv[0])})[0];
  const out = [];
  const walk = (el, depth) => {
    if (depth > 14) return;
    let kids = [];
    try { kids = el.uiElements(); } catch (e) { return; }
    for (const k of kids) {
      let role = "";
      try { role = k.role(); } catch (e) {}
      if (role === "AXButton") {
        let desc = "", help = "", en = "";
        try { desc = k.description(); } catch (e) {}
        try { help = k.help(); } catch (e) {}
        try { en = String(k.enabled()); } catch (e) {}
        out.push([desc, help, en].join("\t"));
      }
      walk(k, depth + 1);
    }
  };
  walk(proc.windows[0], 0);
  return out.join("\n");
}'

# AXPress первой кнопки окна с этим описанием.
AX_PRESS_JS='function run(argv) {
  const se = Application("System Events");
  const proc = se.processes.whose({unixId: Number(argv[0])})[0];
  const find = (el, depth) => {
    if (depth > 14) return null;
    let kids = [];
    try { kids = el.uiElements(); } catch (e) { return null; }
    for (const k of kids) {
      let role = "", desc = "";
      try { role = k.role(); } catch (e) {}
      if (role === "AXButton") {
        try { desc = k.description(); } catch (e) {}
        if (desc === argv[1]) return k;
      }
      const hit = find(k, depth + 1);
      if (hit) return hit;
    }
    return null;
  };
  const button = find(proc.windows[0], 0);
  if (!button) throw new Error("кнопки «" + argv[1] + "» нет в окне");
  button.actions.byName("AXPress").perform();
  return "pressed";
}'

# Плитка пустой рабочей области показана.
empty_shown() {
  [[ "$(comp "$1" layout.empty visible 2>/dev/null || echo нет)" == true &&
    "$(comp "$1" layout.empty.body.block.title label 2>/dev/null || echo нет)" == "$EMPTY_TITLE" ]]
}

# Кнопка пустой области в ui.inspect и AX: empty_button <файл inspect> <файл AX> <номер> <подпись> <доступность>
# <подсказка>; расхождения — в failures.
empty_button() {
  local file="$1" ax="$2" n="$3" label="$4" enabled="$5" help="$6" node="layout.empty.body.block.action.$3" line
  [[ "$(comp "$file" "$node" label || echo нет)" == "$label" ]] ||
    failures+=("кнопка $n: подпись «$(comp "$file" "$node" label || echo нет)», ожидалась «${label}»")
  [[ "$(comp "$file" "$node" enabled || echo нет)" == "$enabled" ]] ||
    failures+=("$label: enabled $(comp "$file" "$node" enabled || echo нет) в ui.inspect, ожидалось $enabled")
  [[ "$(comp "$file" "$node" help || echo нет)" == "$help" ]] ||
    failures+=("$label: подсказка «$(comp "$file" "$node" help || echo нет)» в ui.inspect, ожидалась «${help}»")
  line="$(grep -F "$label"$'\t' "$ax" | head -n 1 || true)"
  [[ "$line" == "$label"$'\t'"$help"$'\t'"$enabled" ]] ||
    failures+=("$label в AX: «$(printf '%s' "$line" | tr '\t' '|')», ожидалось «$label|$help|${enabled}»")
}

# «Терминал», «Агент», «nvim» пустой рабочей области: терминал открыт, «Агент» и «nvim» недоступны с объяснением в
# AX-help и нажатие не даёт квитанции.
item_empty_workbench() {
  local item=empty-workbench dir="$run/empty-workbench" bench panel n=0 panels
  failures=()
  log "== $item"
  bench="$(new_bench "$dir" "$P_D" o-empty)" || fatal "условие пункта: $WHY"
  core_cmd "$profile" "$dir/open" workbench open --target "$bench" --workspace "$ws" || fatal "условие пункта: $WHY"
  ctl "$profile" "$dir/layout" --json --timeout "$CTL_TIMEOUT_MS" layout get --all || fatal "$item: query.layout не прочитан"
  panels="$(/usr/bin/perl -MJSON::PP -e 'local $/; my $v = JSON::PP->new->utf8->decode(<STDIN>)->{ok}{value};
    print join(" ", map { $_->{id} } grep { $_->{plugin} ne "navigator" } @{ $v->{panels} }), "\n"' <"$dir/layout.stdout")"
  for panel in $panels; do
    n=$((n + 1))
    core_cmd "$profile" "$dir/close-$n" panel close "$panel" --workspace "$ws" || fatal "условие пункта: $WHY"
  done
  ((n > 0)) || fatal "условие пункта: в o-empty нечего закрывать"
  wait_ui "$dir/empty" "плитка «${EMPTY_TITLE}»" empty_shown || {
    record "$item" fail "$WHY"
    return 0
  }
  front_ok "$owner_pid" "$dir" || fatal "$item: $WHY"
  osascript -l JavaScript -e "$AX_BUTTONS_JS" "$owner_pid" >"$dir/ax.txt" 2>"$dir/ax.stderr" ||
    fatal "$item: кнопки окна по AX не прочитаны: $(oneline "$dir/ax.stderr")"
  empty_button "$dir/empty.stdout" "$dir/ax.txt" 1 Терминал true "Space t"
  empty_button "$dir/empty.stdout" "$dir/ax.txt" 2 Агент false "$AGENT_LATER"
  empty_button "$dir/empty.stdout" "$dir/ax.txt" 3 nvim false "$NVIM_LATER"
  receipts_last "$dir/press.before" || fatal "$item: $WHY"
  BEFORE="$LAST"
  for panel in Агент nvim Терминал; do
    printf '%s AXPress «%s»\n' "$(now_ms)" "$panel" >>"$dir/keys.log"
    osascript -l JavaScript -e "$AX_PRESS_JS" "$owner_pid" "$panel" >>"$dir/keys.log" 2>&1 ||
      failures+=("«${panel}» не нажата по AX: $(tail -n 1 "$dir/keys.log")")
  done
  if wait_receipts "$dir/pressed" "$BEFORE" 1; then
    [[ "$(jv "$dir/pressed.stdout" 'ok.ui.receipts.receipts[#]' || echo ?)" == 1 ]] ||
      failures+=("квитанций после трёх нажатий не одна: $(oneline "$dir/pressed.stdout")")
    [[ "$(rc "$dir/pressed.stdout" 0 action) $(rc "$dir/pressed.stdout" 0 source) $(rc "$dir/pressed.stdout" 0 plugin) $(rc "$dir/pressed.stdout" 0 outcome)" == "panel.open button terminal created" ]] ||
      failures+=("квитанция нажатий: $(oneline "$dir/pressed.stdout")")
    panel="$(rc "$dir/pressed.stdout" 0 panel)"
    ctl "$profile" "$dir/opened" --json --timeout "$CTL_TIMEOUT_MS" layout get --all || fatal "$item: query.layout не прочитан"
    [[ "$(jv "$dir/opened.stdout" "ok.value.layout.zones.center.parts[0].tabs[0]" || echo нет)" == "$panel" ]] ||
      failures+=("терминал $panel не в центре: $(oneline "$dir/opened.stdout" | cut -c 1-200)")
  else
    failures+=("«Терминал»: $WHY")
  fi
  conclude "$item" "«Терминал» открыл терминал в центре (panel.open от button, created), «Агент» и «nvim» недоступны в ui.inspect и AX с объяснением и квитанций не дали"
}

# Уведомление с действием, затем без действия: в строке статуса остаётся уведомление с действием и «+1», «+1»
# открывает «Уведомления» новыми сверху, строка исполняет действие по живой цели, повтор того же уведомления
# отклонён как устаревший. Поток воркспейса пунктов пуст после перезапуска владельца на том же профиле: события
# прошлых пунктов дали уведомления, а запуск их не даёт. Часы потока стоят от первого события до конца пункта.
item_notify_list() {
  local item=notify-list dir="$run/notify-list"
  failures=()
  log "== $item"
  core_cmd "$profile" "$dir/remove-e" project remove "$P_E" --workspace "$ws" || fatal "условие пункта: $WHY"
  empty_stream "$dir" "$item"
  notify_hold "$dir" on
  notify_steps "$dir"
  notify_hold "$dir" off
  conclude "$item" "скрытие alpha («${SHOW_ACTION}»), затем возврат epsilon без действия: в строке статуса скрытие с «${SHOW_ACTION}» и «+1»; «+1» (notifications.open от button) открыл «${LIST_TITLE}» — возврат, затем скрытие; Enter на строке скрытия — notification.run от key, alpha снова в списке; повтор того же уведомления — refused stale"
}

# Шаги notify-list по порядку; первое расхождение, после которого следующий шаг не судится, обрывает их.
notify_steps() {
  local dir="$1" hidden="Проект «alpha» скрыт из списка" plain="Проект «epsilon» возвращён" id got
  core_cmd "$profile" "$dir/hide-a" project hide "$P_A" --workspace "$ws" || fatal "условие пункта: $WHY"
  wait_notes "$dir/notes-1" "показано «${hidden}» с «${SHOW_ACTION}»" shown_is "$hidden" "$SHOW_ACTION" || {
    failures+=("$WHY")
    return 0
  }
  id="$(jv "$dir/notes-1.stdout" ok.ui.notifications.shown)"
  core_cmd "$profile" "$dir/restore-e" project restore "$P_E" --workspace "$ws" || fatal "условие пункта: $WHY"
  wait_notes "$dir/notes-2" "два уведомления, показано «${hidden}»" count_shown 2 "$hidden" "$SHOW_ACTION" || {
    failures+=("$WHY")
    return 0
  }
  got="$(jv "$dir/notes-2.stdout" ok.ui.notifications.shown) $(jv "$dir/notes-2.stdout" ok.ui.notifications.more)"
  got="$got|$(jv "$dir/notes-2.stdout" 'ok.ui.notifications.items[1].title')|$(jv "$dir/notes-2.stdout" 'ok.ui.notifications.items[1].action')"
  [[ "$got" == "$id 1|$plain|null" ]] ||
    failures+=("поток после возврата: «${got}», ожидалось «$id 1|$plain|null» (показано скрытие, +1, новое — без действия)")
  wait_ui "$dir/slot" "в строке статуса «${hidden}» с «${SHOW_ACTION}» и «+1»" toast_more "$hidden" "$SHOW_ACTION" +1 || {
    failures+=("$WHY")
    return 0
  }
  to_front "$dir" || fatal "$item: $WHY"
  receipts_last "$dir/more.before" || fatal "$item: $WHY"
  BEFORE="$LAST"
  ax_press "$dir" "Все уведомления: 2" || {
    failures+=("$WHY")
    return 0
  }
  wait_receipts "$dir/more" "$BEFORE" 1 || {
    failures+=("«+1»: $WHY")
    return 0
  }
  got="$(rc "$dir/more.stdout" 0 action) от $(rc "$dir/more.stdout" 0 source)"
  [[ "$got" == "notifications.open от button" ]] ||
    failures+=("«+1»: квитанция «${got}», ожидалась «notifications.open от button»")
  wait_overlay "$dir/list" "поповер «${LIST_TITLE}»" pop_is owner notifications || {
    failures+=("$WHY")
    return 0
  }
  got="$(pop "$dir/list.stdout" title)|$(pop "$dir/list.stdout" 'rows[#]')"
  got="$got|$(pop "$dir/list.stdout" 'rows[0].title') $(pop "$dir/list.stdout" 'rows[0].action')"
  got="$got|$(pop "$dir/list.stdout" 'rows[1].id') $(pop "$dir/list.stdout" 'rows[1].title') $(pop "$dir/list.stdout" 'rows[1].trail') $(pop "$dir/list.stdout" 'rows[1].action')"
  [[ "$got" == "$LIST_TITLE|2|$plain false|$id $hidden $SHOW_ACTION true" ]] ||
    failures+=("список: «${got}», ожидалось «$LIST_TITLE|2|$plain false|$id $hidden $SHOW_ACTION true»")
  to_front "$dir" || fatal "$item: $WHY"
  key "$dir/keys.log" "$K_DOWN" || fatal "$item: Down не отправлен"
  wait_overlay "$dir/cursor" "курсор списка на строке $id" pop_is cursor "$id" || {
    failures+=("$WHY")
    return 0
  }
  receipts_last "$dir/run.before" || fatal "$item: $WHY"
  BEFORE="$LAST"
  key "$dir/keys.log" "$K_ENTER" || fatal "$item: Enter не отправлен"
  wait_receipts "$dir/run" "$BEFORE" 1 || {
    failures+=("Enter на строке: $WHY")
    return 0
  }
  got="$(rc "$dir/run.stdout" 0 action) от $(rc "$dir/run.stdout" 0 source), отказ $(rc "$dir/run.stdout" 0 error)"
  [[ "$got" == "notification.run от key, отказ нет" ]] ||
    failures+=("Enter на строке: квитанция «${got}», ожидалась «notification.run от key» без отказа")
  wait_overlay "$dir/closed" "поповер закрыт" pop_closed || failures+=("$WHY")
  wait_notes "$dir/notes-3" "одно уведомление «${plain}»" count_shown 1 "$plain" null ||
    failures+=("$WHY")
  [[ "$(pos_in "$(catalog "$dir/listed" listed)" alpha)" =~ ^[0-9]+$ ]] ||
    failures+=("alpha после действия не в списке: $(catalog "$dir/listed" listed)")
  ctl "$profile" "$dir/again" --json --timeout "$CTL_TIMEOUT_MS" ui notifications run "$id" || true
  got="$(jv "$dir/again.stdout" ok.ui.notification.outcome || echo нет) $(jv "$dir/again.stdout" ok.ui.notification.reason || echo нет)"
  [[ "$got" == "refused stale" ]] ||
    failures+=("повтор уведомления $id: «${got}», ожидалось «refused stale»: $(oneline "$dir/again.stdout") $(oneline "$dir/again.stderr")")
}

# --- каталог «Все проекты» ---

# Sheet окна (ui.overlay): поле sheet; «нет» — sheet или поля нет.
sheet_of() {
  jv "$1" "ok.ui.overlay.sheet.$2" 2>/dev/null || echo нет
}
# Проверки sheet для wait_overlay: последний аргумент — файл чтения.
sheet_is() {
  [[ "$(sheet_of "$3" "$1")" == "$2" ]]
}
sheet_closed() {
  [[ "$(jv "$1" ok.ui.overlay.pid 2>/dev/null || echo нет)" != нет && "$(sheet_of "$1" ck)" == нет ]]
}
# Счётчик выбора каталога PJ в ui.inspect.
picked_is() {
  [[ "$(comp "$2" "layout.panel.$PJ.bar.count" label 2>/dev/null || echo нет)" == "$1" ]]
}

# Каталог в открытой рабочей области воркспейса пунктов: panel open projects, фокус на нём; PanelId — в PJ, исход
# открытия — в OUTCOME. Иначе ошибка исполнения.
catalog_focus() {
  local dir="$1" bench="$2"
  core_cmd "$profile" "$dir/catalog" panel open projects --workbench "$bench" --all || fatal "$item: $WHY"
  PJ="$(jv "$dir/catalog.stdout" ok.value.panel)" || fatal "$item: нет панели каталога: $(oneline "$dir/catalog.stdout")"
  OUTCOME="$(jv "$dir/catalog.stdout" ok.value.outcome || echo ?)"
  core_cmd "$profile" "$dir/catalog-focus" panel focus "$PJ" --all || fatal "$item: $WHY"
  front_ok "$owner_pid" "$dir" || fatal "$item: $WHY"
  wait_mode "$dir/catalog-mode" navigation || fatal "$item: $WHY"
}

# Массовое «Убрать» двух проектов каталога: выбор v, D — sheet тела панели с составом; пока sheet открыт, второй
# убран из CLI; Enter — отказ подтверждения (код invalid_argument: набор изменился) и повторный preview, снова
# sheet; Enter — оба в «Убранных». Проекты пункта свои: zz-bulk-1 и zz-bulk-2 стоят последними по имени.
item_bulk_remove() {
  local item=bulk-remove dir="$run/bulk-remove" b1 b2 name id got
  failures=()
  log "== $item"
  for name in zz-bulk-1 zz-bulk-2; do
    mkdir -p "$roots/$name"
    core_cmd "$profile" "$dir/add-$name" project add "$roots/$name" --title "$name" --workspace "$ws" ||
      fatal "условие пункта: $WHY"
    id="$(jv "$dir/add-$name.stdout" ok.value.project)" || fatal "условие пункта: нет id проекта $name"
    case "$name" in
      zz-bulk-1) b1="$id" ;;
      zz-bulk-2) b2="$id" ;;
    esac
  done
  core_cmd "$profile" "$dir/open" workbench open --target "$A1" --workspace "$ws" || fatal "условие пункта: $WHY"
  catalog_focus "$dir" "$A1"
  ui_cmd "$profile" "$dir/bottom" ui list bottom || fatal "$item: $WHY"
  bulk_steps "$dir" "$b1" "$b2"
  got="$(catalog "$dir/removed" removed)"
  for name in zz-bulk-1 zz-bulk-2; do
    [[ "$(pos_in "$got" "$name")" != нет ]] || failures+=("$name не в «Убранных»: $got")
  done
  conclude "$item" "v на zz-bulk-2 и zz-bulk-1 («Выбрано: 2»), D — projects.remove от key, sheet тела каталога «Убрать из каталога: 2 проекта» со строками обоих; zz-bulk-2 убран из CLI, Enter — project.remove от button с отказом invalid_argument и повторный preview, снова sheet; Enter — project.remove без отказа, sheet закрыт, оба в «Убранных»"
}

# Шаги bulk-remove по порядку; первое расхождение, после которого следующий шаг не судится, обрывает их.
bulk_steps() {
  local dir="$1" b1="$2" b2="$3" title="Убрать из каталога: 2 проекта" got
  press "$dir" pick-2 projects.select "$K_V" || {
    failures+=("$WHY")
    return 0
  }
  press "$dir" up list.up "$K_K" || {
    failures+=("$WHY")
    return 0
  }
  press "$dir" pick-1 projects.select "$K_V" || {
    failures+=("$WHY")
    return 0
  }
  wait_ui "$dir/picked" "«Выбрано: 2» в строке выбора каталога" picked_is "Выбрано: 2" || {
    failures+=("$WHY")
    return 0
  }
  press "$dir" remove projects.remove "$K_D" shift || {
    failures+=("$WHY")
    return 0
  }
  wait_overlay "$dir/sheet-1" "sheet «${title}»" sheet_is title "$title" || {
    failures+=("$WHY")
    return 0
  }
  got="$(sheet_of "$dir/sheet-1.stdout" owner) $(sheet_of "$dir/sheet-1.stdout" panel) $(sheet_of "$dir/sheet-1.stdout" 'actions[1].title') $(sheet_of "$dir/sheet-1.stdout" 'actions[1].enabled')"
  [[ "$got" == "panel $PJ Убрать true" ]] ||
    failures+=("sheet: «${got}», ожидалось «panel $PJ Убрать true» (владелец — тело каталога, «Убрать» доступна)")
  ui_read "$profile" "$dir/rows-1" inspect || fatal "$item: ui.inspect не прочитан"
  for got in "$b1" "$b2"; do
    comp "$dir/rows-1.stdout" "sheet.body.content.row.$got" ck >/dev/null ||
      failures+=("в составе sheet нет строки $got")
  done
  core_cmd "$profile" "$dir/cli-remove" project remove "$b2" --workspace "$ws" || fatal "условие пункта: $WHY"
  to_front "$dir" || fatal "$item: $WHY"
  receipts_last "$dir/confirm-1.before" || fatal "$item: $WHY"
  BEFORE="$LAST"
  key "$dir/keys.log" "$K_ENTER" || fatal "$item: Enter не отправлен"
  wait_receipts "$dir/confirm-1" "$BEFORE" 2 || {
    failures+=("первое подтверждение: $WHY")
    return 0
  }
  got="$(rc "$dir/confirm-1.stdout" 0 action) $(rc "$dir/confirm-1.stdout" 0 source) $(rc "$dir/confirm-1.stdout" 0 error)"
  got="$got|$(rc "$dir/confirm-1.stdout" 1 action) $(rc "$dir/confirm-1.stdout" 1 source) $(rc "$dir/confirm-1.stdout" 1 error)"
  [[ "$got" == "project.remove button invalid_argument|project.remove button нет" ]] ||
    failures+=("первое подтверждение: квитанции «${got}», ожидалось «project.remove button invalid_argument|project.remove button нет» (отказ, затем preview)")
  wait_overlay "$dir/sheet-2" "снова sheet «${title}»" sheet_is title "$title" || {
    failures+=("$WHY")
    return 0
  }
  receipts_last "$dir/confirm-2.before" || fatal "$item: $WHY"
  BEFORE="$LAST"
  to_front "$dir" || fatal "$item: $WHY"
  key "$dir/keys.log" "$K_ENTER" || fatal "$item: Enter не отправлен"
  wait_receipts "$dir/confirm-2" "$BEFORE" 1 || {
    failures+=("второе подтверждение: $WHY")
    return 0
  }
  got="$(rc "$dir/confirm-2.stdout" 0 action) $(rc "$dir/confirm-2.stdout" 0 source) $(rc "$dir/confirm-2.stdout" 0 error)"
  [[ "$got" == "project.remove button нет" ]] ||
    failures+=("второе подтверждение: квитанция «${got}», ожидалась «project.remove button» без отказа")
  wait_overlay "$dir/closed" "sheet закрыт" sheet_closed || failures+=("$WHY")
}

# Раздел каталога panel, выбранный сегментом центра: all, listed, removed; «нет» — сегментов нет.
section_of() {
  local s
  for s in all listed removed; do
    if [[ "$(comp "$1" "layout.panel.$2.bar.sections.section.$s" selected 2>/dev/null || echo нет)" == true ]]; then
      echo "$s"
      return 0
    fi
  done
  echo нет
}
# Проверки каталога для wait_ui: последний аргумент — файл чтения.
section_is() {
  [[ "$(section_of "$3" "$1")" == "$2" ]]
}
sections_shown() {
  [[ "$(section_of "$2" "$1")" != нет ]]
}
status_is() {
  [[ "$(ck_label "$2" status.message)" == "$1" ]]
}
# Каталог PJ в зоне zone вариантом variant с видимым списком.
pj_list() {
  [[ "$(comp "$3" "layout.panel.$PJ" state.panel.zone 2>/dev/null || echo нет)" == "$1" &&
    "$(comp "$3" "layout.panel.$PJ" state.panel.variant 2>/dev/null || echo нет)" == "$2" &&
    "$(comp "$3" "layout.panel.$PJ.list" visible 2>/dev/null || echo нет)" == true ]]
}
pj_shown() {
  [[ "$(comp "$2" "layout.panel.$PJ.$1" visible 2>/dev/null || echo нет)" == true ]]
}
# Центр — таблица; сбоку — список без деталей или детали без списка под крошкой «Детали проекта»; внизу — список
# и детали рядом через линию колонок.
pj_center() {
  pj_list center table "$1" && [[ "$(comp "$1" "layout.panel.$PJ.list" class 2>/dev/null || echo нет)" == DataTable ]]
}
pj_side_list() {
  pj_list "$1" side "$2" && ! pj_shown detail "$2"
}
pj_side_detail() {
  [[ "$(comp "$2" "layout.panel.$PJ" state.panel.zone 2>/dev/null || echo нет)" == "$1" &&
    "$(comp "$2" "layout.panel.$PJ" state.panel.variant 2>/dev/null || echo нет)" == side &&
    "$(comp "$2" "layout.panel.$PJ.bar" label 2>/dev/null || echo нет)" == "$DETAIL_BAR" ]] &&
    pj_shown detail "$2" && ! pj_shown list "$2"
}
pj_bottom() {
  pj_list bottom bar "$1" && pj_shown detail "$1" && pj_shown divider "$1"
}

# «Управление проектами…» (до этапа 8 — panel open projects) из двух областей воркспейса пунктов и из области
# второго воркспейса. В a-main каталог переходит в раздел «В списке», v и D открывают sheet «Убрать» над выбором;
# Cmd-<n> второго воркспейса под sheet — отказ в строке статуса, маршрут прежний; workbench.open a-feat паркует тело
# каталога и закрывает sheet без действия; panel open из a-feat — тот же PanelId с исходом moved, раздел прежний; во
# втором воркспейсе — свой каталог (created) в разделе «Все»; после возврата раздел первого прежний.
item_projects_per_workspace() {
  local item=projects-per-workspace dir="$run/projects-per-workspace" idx section next
  failures=()
  log "== $item"
  ws_number "$dir/tree" "$ws2" || fatal "условие пункта: второй воркспейс: $WHY"
  idx="$NUMBER"
  core_cmd "$profile" "$dir/open" workbench open --target "$A1" --workspace "$ws" || fatal "условие пункта: $WHY"
  catalog_focus "$dir" "$A1"
  wait_ui "$dir/all" "раздел «Все» каталога" section_is "$PJ" all || fatal "условие пункта: $WHY"
  catalog "$dir/removed-0" removed >"$dir/removed-0.txt"
  per_ws_steps "$dir" "$PJ" "$idx"
  # Окно возвращается в воркспейс пунктов, каталог — в раздел «Все».
  core_cmd "$profile" "$dir/home" workbench open --target "$A2" --workspace "$ws" || fatal "$item: $WHY"
  wait_overlay "$dir/home-sheet" "sheet закрыт" sheet_closed || fatal "$item: $WHY"
  catalog_focus "$dir" "$A2"
  ui_read "$profile" "$dir/restore" inspect || fatal "$item: ui.inspect не прочитан"
  section="$(section_of "$dir/restore.stdout" "$PJ")"
  # t ведёт по кругу «Все» → «В списке» → «Убранные»; выбор, который оставило расхождение, снимается v.
  if [[ "$section" == нет ]] && picked_is "Выбрано: 1" "$dir/restore.stdout"; then
    press "$dir" restore-unpick projects.select "$K_V" || fatal "$item: выбор каталога не снят: $WHY"
    wait_ui "$dir/restore" "сегменты разделов каталога" sections_shown "$PJ" || fatal "$item: $WHY"
    section="$(section_of "$dir/restore.stdout" "$PJ")"
  fi
  while [[ "$section" != all ]]; do
    case "$section" in
      listed) next=removed ;;
      removed) next=all ;;
      *) fatal "$item: раздел каталога не прочитан: $(oneline "$dir/restore.stdout" | cut -c 1-200)" ;;
    esac
    press "$dir" "restore-$next" projects.next_section "$K_T" || fatal "$item: раздел каталога не возвращён: $WHY"
    wait_ui "$dir/restore-$next" "раздел $next каталога" section_is "$PJ" "$next" || fatal "$item: $WHY"
    section="$next"
  done
  conclude "$item" "в a-main t — «В списке», v и D — sheet; Cmd-$idx под sheet — workspace.focus.index от key с отказом invalid_argument, «${SHEET_BLOCKS}» в строке статуса, маршрут и sheet прежние; workbench.open a-feat закрыл sheet без project.remove; panel open из a-feat — тот же PanelId, moved, в a-main его нет, раздел «В списке»; во втором воркспейсе свой каталог (created) в разделе «Все»; после возврата у первого «В списке»"
}

# Шаги projects-per-workspace по порядку; первое расхождение, после которого следующий шаг не судится, обрывает их.
per_ws_steps() {
  local dir="$1" pj="$2" idx="$3" title="Убрать из каталога: 1 проект" got other o_id o_bench
  press "$dir" section projects.next_section "$K_T" || {
    failures+=("$WHY")
    return 0
  }
  wait_ui "$dir/listed" "раздел «В списке» каталога" section_is "$pj" listed || {
    failures+=("$WHY")
    return 0
  }
  press "$dir" pick projects.select "$K_V" || {
    failures+=("$WHY")
    return 0
  }
  wait_ui "$dir/picked" "«Выбрано: 1» в строке выбора каталога" picked_is "Выбрано: 1" || {
    failures+=("$WHY")
    return 0
  }
  press "$dir" remove projects.remove "$K_D" shift || {
    failures+=("$WHY")
    return 0
  }
  wait_overlay "$dir/sheet" "sheet «${title}»" sheet_is title "$title" || {
    failures+=("$WHY")
    return 0
  }
  press "$dir" switch workspace.focus.index "${K_DIGITS[idx - 1]}" command || {
    failures+=("Cmd-$idx под sheet: $WHY")
    return 0
  }
  [[ "$OUTCOME" == invalid_argument ]] ||
    failures+=("Cmd-$idx под sheet: отказ «${OUTCOME}», ожидался invalid_argument (sheet_open)")
  wait_ui "$dir/status" "«${SHEET_BLOCKS}» в строке статуса" status_is "$SHEET_BLOCKS" || failures+=("Cmd-$idx: $WHY")
  got="$(route_of "$dir/route-switch")"
  [[ "$got" == "$A1" ]] || failures+=("Cmd-$idx под sheet сменил маршрут: $got, ожидалась a-main $A1")
  wait_overlay "$dir/sheet-kept" "sheet «${title}» после Cmd-$idx" sheet_is title "$title" || {
    failures+=("$WHY")
    return 0
  }
  receipts_last "$dir/park.before" || fatal "$item: $WHY"
  BEFORE="$LAST"
  core_cmd "$profile" "$dir/park" workbench open --target "$A2" --workspace "$ws" || fatal "условие пункта: $WHY"
  wait_overlay "$dir/park-sheet" "sheet закрыт парковкой тела" sheet_closed || {
    failures+=("workbench.open a-feat: $WHY")
    return 0
  }
  receipts_get "$dir/park.receipts" "$BEFORE" || fatal "$item: ui.receipts не прочитан"
  ! jv "$dir/park.receipts.stdout" 'ok.ui.receipts.receipts[action=project.remove]' >/dev/null 2>&1 ||
    failures+=("закрытие sheet парковкой исполнило project.remove: $(oneline "$dir/park.receipts.stdout")")
  catalog "$dir/removed-1" removed >"$dir/removed-1.txt"
  cmp -s "$dir/removed-0.txt" "$dir/removed-1.txt" ||
    failures+=("«Убранные» изменились: $(cat "$dir/removed-0.txt") → $(cat "$dir/removed-1.txt")")
  core_cmd "$profile" "$dir/moved" panel open projects --workbench "$A2" --all || fatal "условие пункта: $WHY"
  got="$(jv "$dir/moved.stdout" ok.value.panel || echo нет) $(jv "$dir/moved.stdout" ok.value.outcome || echo нет)"
  [[ "$got" == "$pj moved" ]] || failures+=("panel open из a-feat: «${got}», ожидалось «$pj moved»")
  ctl "$profile" "$dir/a-main" --json --timeout "$CTL_TIMEOUT_MS" layout get --workbench "$A1" --all ||
    fatal "$item: query.layout a-main не прочитан"
  ! jv "$dir/a-main.stdout" "ok.value.panels[id=$pj]" >/dev/null 2>&1 ||
    failures+=("каталог $pj остался в a-main после переезда")
  core_cmd "$profile" "$dir/moved-focus" panel focus "$pj" --workspace "$ws" || fatal "$item: $WHY"
  front_ok "$owner_pid" "$dir" || fatal "$item: $WHY"
  wait_mode "$dir/moved-mode" navigation || fatal "$item: $WHY"
  wait_ui "$dir/moved-picked" "выбор каталога пережил переезд" picked_is "Выбрано: 1" || {
    failures+=("после переезда: $WHY")
    return 0
  }
  press "$dir" unpick projects.select "$K_V" || {
    failures+=("$WHY")
    return 0
  }
  wait_ui "$dir/moved-listed" "раздел «В списке» каталога после переезда" section_is "$pj" listed || {
    failures+=("после переезда: $WHY")
    return 0
  }
  mkdir -p "$roots/zz-other"
  core_cmd "$profile" "$dir/other-add" project add "$roots/zz-other" --title zz-other --workspace "$ws2" ||
    fatal "условие пункта: $WHY"
  o_id="$(jv "$dir/other-add.stdout" ok.value.project)" || fatal "условие пункта: нет id проекта zz-other"
  core_cmd "$profile" "$dir/other-bench" workbench new --target "$o_id" o-main --workspace "$ws2" ||
    fatal "условие пункта: $WHY"
  o_bench="$(jv "$dir/other-bench.stdout" ok.value.workbench)" || fatal "условие пункта: нет id области o-main"
  core_cmd "$profile" "$dir/other-open" workbench open --target "$o_bench" --workspace "$ws2" ||
    fatal "условие пункта: $WHY"
  core_cmd "$profile" "$dir/other" panel open projects --workbench "$o_bench" --all || fatal "условие пункта: $WHY"
  other="$(jv "$dir/other.stdout" ok.value.panel || echo нет)"
  got="$(jv "$dir/other.stdout" ok.value.outcome || echo нет)"
  [[ "$other" != "$pj" && "$got" == created ]] ||
    failures+=("каталог второго воркспейса: «$other $got», ожидался новый PanelId (не $pj) с исходом created")
  wait_ui "$dir/other-all" "раздел «Все» каталога второго воркспейса" section_is "$other" all ||
    failures+=("второй воркспейс: $WHY")
  core_cmd "$profile" "$dir/back" workbench open --target "$A2" --workspace "$ws" || fatal "$item: $WHY"
  wait_ui "$dir/back-listed" "раздел «В списке» каталога после возврата" section_is "$pj" listed ||
    failures+=("после возврата: $WHY")
}

# Каталог в четырёх зонах: в центре таблица; справа и слева список, l — детали вместо списка, h — снова список;
# внизу список и детали рядом. В конце каталог возвращается в центр.
item_projects_zones() {
  local item=projects-zones dir="$run/projects-zones" zone
  failures=()
  log "== $item"
  core_cmd "$profile" "$dir/open" workbench open --target "$A2" --workspace "$ws" || fatal "условие пункта: $WHY"
  catalog_focus "$dir" "$A2"
  wait_ui "$dir/center" "таблица каталога в центре" pj_center || failures+=("центр: $WHY")
  for zone in right left bottom; do
    core_cmd "$profile" "$dir/move-$zone" panel move "$PJ" --zone "$zone" --workspace "$ws" ||
      fatal "условие пункта: $WHY"
    core_cmd "$profile" "$dir/focus-$zone" panel focus "$PJ" --workspace "$ws" || fatal "$item: $WHY"
    wait_mode "$dir/mode-$zone" navigation || fatal "$item: $WHY"
    case "$zone" in
      right | left) side_steps "$dir" "$zone" ;;
      bottom) wait_ui "$dir/bottom" "список и детали каталога рядом внизу" pj_bottom || failures+=("bottom: $WHY") ;;
    esac
  done
  core_cmd "$profile" "$dir/back" panel move "$PJ" --zone center --workspace "$ws" || fatal "$item: возврат в центр: $WHY"
  wait_ui "$dir/back" "таблица каталога снова в центре" pj_center || fatal "$item: каталог не вернулся в центр: $WHY"
  conclude "$item" "в центре таблица; справа и слева список, l (list.expand от key) — детали под «${DETAIL_BAR}» без списка, h (list.collapse от key) — снова список; внизу список и детали рядом через линию колонок; каталог вернулся в центр"
}

# Список сбоку, l — детали вместо списка, h — снова список; расхождения — в failures.
side_steps() {
  local dir="$1" zone="$2"
  wait_ui "$dir/$zone" "список каталога без деталей в зоне $zone" pj_side_list "$zone" || {
    failures+=("$zone: $WHY")
    return 0
  }
  press "$dir" "$zone-l" list.expand "$K_L" || {
    failures+=("$zone: $WHY")
    return 0
  }
  wait_ui "$dir/$zone-detail" "детали проекта вместо списка в зоне $zone" pj_side_detail "$zone" || {
    failures+=("$zone: $WHY")
    return 0
  }
  press "$dir" "$zone-h" list.collapse "$K_H" || {
    failures+=("$zone: $WHY")
    return 0
  }
  wait_ui "$dir/$zone-list" "список каталога снова в зоне $zone" pj_side_list "$zone" || failures+=("$zone: $WHY")
}

# --- воркспейсы, Home и положение списков (этап 8) ---

# Номер воркспейса id среди неудалённых по query.tree (Cmd-<n> и цифра строки поповера) — в NUMBER; чтение —
# <prefix>.stdout. Номер без клавиши K_DIGITS — тоже отказ. Иначе WHY.
NUMBER=""
ws_number() {
  local prefix="$1" id="$2"
  NUMBER=""
  WHY=""
  ctl "$profile" "$prefix" --json --timeout "$CTL_TIMEOUT_MS" tree --all || {
    WHY="query.tree не прочитан: $(oneline "$prefix.stdout") $(oneline "$prefix.stderr")"
    return 1
  }
  NUMBER="$(/usr/bin/perl -MJSON::PP -e 'my ($id) = @ARGV; local $/; my $v = JSON::PP->new->utf8->decode(<STDIN>);
    my $i = 0; for my $w (@{ $v->{ok}{value}{workspaces} }) { $i++; if ($w->{id} eq $id) { print "$i\n"; exit 0 } }
    exit 1' "$id" <"$prefix.stdout")" || {
    WHY="воркспейса $id нет в query.tree"
    return 1
  }
  ((NUMBER >= 1 && NUMBER <= ${#K_DIGITS[@]})) || {
    WHY="воркспейс $NUMBER-й, клавиши Cmd-<n> сценарий знает только до ${#K_DIGITS[@]}"
    return 1
  }
}

# Проверки query.tree для wait_tree: последний аргумент — файл чтения.
active_is() {
  [[ "$(jv "$2" ok.value.active_workspace 2>/dev/null || echo нет)" == "$1" ]]
}
# Активный воркспейс с этим названием.
active_titled() {
  local id
  id="$(jv "$2" ok.value.active_workspace 2>/dev/null)" || return 1
  [[ "$(jv "$2" "ok.value.workspaces[id=$id].title" 2>/dev/null || echo нет)" == "$1" ]]
}
# Воркспейса id в дереве нет (удалён), активный — другой.
ws_gone() {
  jv "$2" ok.value.workspaces >/dev/null 2>&1 && ! jv "$2" "ok.value.workspaces[id=$1]" >/dev/null 2>&1 &&
    ! active_is "$1" "$2"
}
route_home() {
  [[ "$(jv "$1" ok.value.route 2>/dev/null || echo нет)" == workspace_home ]]
}

# Опрос query.tree до истинности проверки: wait_tree <prefix> <что ждём> <проверка> [аргумент…]; файл чтения
# добавляется последним аргументом проверки. Иначе WHY.
wait_tree() {
  local prefix="$1" what="$2" deadline
  shift 2
  WHY=""
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if ctl "$profile" "$prefix" --json --timeout "$CTL_TIMEOUT_MS" tree --all && "$@" "$prefix.stdout"; then
      return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс query.tree не показал: $what ($(oneline "$prefix.stdout" | cut -c 1-300))"
      return 1
    fi
    sleep "$POLL"
  done
}

# Щелчок мышью событиями CGEvent: перемещение, нажатие, отпускание в точке экрана (начало сверху слева). Паузы —
# темп событий HID, а не ожидание состояния: без них щелчок по кнопке воркспейса поповер не открывал, а клавиши
# после него не действовали (сокет отвечал); причина не исследована.
CLICK_JS='ObjC.import("CoreGraphics");
function run(argv) {
  const p = $.CGPointMake(Number(argv[0]), Number(argv[1]));
  for (const t of [$.kCGEventMouseMoved, $.kCGEventLeftMouseDown, $.kCGEventLeftMouseUp]) {
    $.CGEventPost($.kCGHIDEventTap, $.CGEventCreateMouseEvent(null, t, p, $.kCGMouseButtonLeft));
    delay(0.08);
  }
  return "ok";
}'

# Щелчок мышью по середине видимого узла ui.inspect с этим id: кадр узла (окно, начало снизу) переводится в точку
# экрана через кадр окна ui.window. Владелец выводится вперёд. Иначе WHY.
click_node() {
  local dir="$1" id="$2" point
  WHY=""
  to_front "$dir" || return 1
  ui_read "$profile" "$dir/click-window" window && ui_read "$profile" "$dir/click-inspect" inspect || {
    WHY="ui.window или ui.inspect не прочитан"
    return 1
  }
  point="$(/usr/bin/perl -MJSON::PP -e 'my ($wf, $if, $id) = @ARGV; local $/;
    open my $a, "<", $wf or exit 2; my $w = JSON::PP->new->utf8->decode(<$a>)->{ok}{ui}{window};
    open my $b, "<", $if or exit 2; my $i = JSON::PP->new->utf8->decode(<$b>)->{ok}{ui}{inspect};
    my ($n) = grep { $_->{id} eq $id && $_->{visible} } @{ $i->{components} }; exit 1 unless $n;
    my $f = $n->{frame}; my $h = $w->{screens}[0]{frame}{height};
    printf "%.1f %.1f\n", $w->{frame}{x} + $f->{x} + $f->{width} / 2, $h - ($w->{frame}{y} + $f->{y} + $f->{height} / 2)' \
    "$dir/click-window.stdout" "$dir/click-inspect.stdout" "$id")" || {
    WHY="видимого узла $id нет в ui.inspect"
    return 1
  }
  printf '%s щелчок %s (%s)\n' "$(now_ms)" "$id" "$point" >>"$dir/keys.log"
  # shellcheck disable=SC2086
  osascript -l JavaScript -e "$CLICK_JS" $point >>"$dir/keys.log" 2>&1 || {
    WHY="щелчок по $id не отправлен: $(tail -n 1 "$dir/keys.log")"
    return 1
  }
}

# Проверки ui.overlay для wait_overlay: последний аргумент — файл чтения.
overlay_none() {
  pop_closed "$1" && [[ "$(sheet_of "$1" ck)" == нет ]]
}
ws_sheet() {
  [[ "$(sheet_of "$2" owner)" == workspace && "$(sheet_of "$2" title)" == "$1" ]]
}
# Фокус формы: id узла first responder ui.inspect и focus_action ui.overlay через «|» — в FOCUS; иначе WHY.
FOCUS=""
form_focus() {
  local prefix="$1" fr
  FOCUS=""
  WHY=""
  ui_read "$profile" "$prefix.inspect" inspect && overlay_read "$prefix.overlay" || {
    WHY="ui.inspect или ui.overlay не прочитан"
    return 1
  }
  fr="$(/usr/bin/perl -MJSON::PP -e 'local $/; my $v = eval { JSON::PP->new->utf8->decode(<STDIN>) } or exit 1;
    my ($n) = grep { $_->{first_responder} } @{ $v->{ok}{ui}{inspect}{components} // [] };
    print $n ? "$n->{id}\n" : "нет\n"' <"$prefix.inspect.stdout")" || fr="?"
  FOCUS="$fr|$(sheet_of "$prefix.overlay.stdout" focus_action)"
}
# Опрос фокуса формы до значения, отличного от prev; иначе WHY.
wait_focus() {
  local prefix="$1" prev="$2" deadline
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if form_focus "$prefix" && [[ "$FOCUS" != "$prev" ]]; then
      return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс фокус формы не ушёл с $prev"
      return 1
    fi
    sleep "$POLL"
  done
}
# Проверки ui.inspect формы воркспейса.
form_field_is() {
  [[ "$(comp "$2" sheet.body.content.form.field state.text_field.value 2>/dev/null || echo нет)" == "$1" ]]
}
form_note_is() {
  [[ "$(comp "$2" sheet.body.content.form.note label 2>/dev/null || echo нет)" == "$1" ]]
}

# Наложение окна закрыто: Esc, пока ui.overlay показывает поповер или sheet (до трёх раз). Открытый sheet
# держит замок и сорвал бы следующие пункты.
overlay_clear() {
  local dir="$1" n
  for n in 1 2 3; do
    overlay_read "$dir/clear-$n" || return 0
    ! overlay_none "$dir/clear-$n.stdout" || return 0
    to_front "$dir" || return 0
    key "$dir/keys.log" "$K_ESC" || return 0
    wait_overlay "$dir/clear-$n-after" "наложение закрыто" overlay_none || true
  done
}

# Поповер воркспейса: щелчок мышью по кнопке воркспейса открывает его с галочкой у активного, повторный щелчок
# закрывает; Space ⇧W открывает; цифра строки второго воркспейса переключает одним действием. Формы: n — «Новый
# воркспейс», имя и Enter создают воркспейс и переходят в него; e — «Воркспейс», новое имя и Enter переименовывают;
# e, Tab до «Удалить» и Space удаляют пустой. Поповер, закрытый сменой воркспейса из CLI, своей клавишей ничего не
# меняет. На новом профиле с одним воркспейсом «Удалить» недоступна с примечанием прототипа.
item_workspace_popover() {
  local item=workspace-popover dir="$run/workspace-popover"
  failures=()
  log "== $item"
  core_cmd "$profile" "$dir/open" workbench open --target "$A2" --workspace "$ws" || fatal "условие пункта: $WHY"
  ws_number "$dir/tree-ws2" "$ws2" || fatal "условие пункта: второй воркспейс: $WHY"
  popover_steps "$dir" "$NUMBER"
  overlay_clear "$dir"
  core_cmd "$profile" "$dir/back-1" workspace focus --target "$ws" --all || fatal "$item: $WHY"
  form_steps "$dir"
  overlay_clear "$dir"
  core_cmd "$profile" "$dir/back-2" workspace focus --target "$ws" --all || fatal "$item: $WHY"
  stale_steps "$dir"
  overlay_clear "$dir"
  core_cmd "$profile" "$dir/back-3" workspace focus --target "$ws" --all || fatal "$item: $WHY"
  last_steps "$dir"
  conclude "$item" "щелчок мышью по кнопке воркспейса — поповер с галочкой у активного, повторный щелчок закрыл; Space ⇧W — workspace.popover от key; цифра второго воркспейса — одна квитанция, активный — второй; n — «${NEW_FORM}», имя и Enter — воркспейс создан и активен; e — «${EDIT_FORM}», новое имя и Enter — переименован; e, Tab до «Удалить», Space — пустой удалён; поповер закрыт сменой воркспейса из CLI, его цифра — клавиша рабочей области, активный прежний; на новом профиле с одним воркспейсом «Удалить» недоступна, «${LAST_NOTE}»"
}

# Щелчки, Space ⇧W и цифра строки; расхождения — в failures.
popover_steps() {
  local dir="$1" number="$2" got
  click_node "$dir" chrome.workspace || {
    failures+=("щелчок: $WHY")
    return 0
  }
  wait_overlay "$dir/click-open" "поповер воркспейса после щелчка" pop_is owner workspace || {
    failures+=("щелчок по кнопке: $WHY")
    return 0
  }
  got="$(pop "$dir/click-open.stdout" "rows[id=ws.$ws].current") $(pop "$dir/click-open.stdout" "rows[id=ws.$ws2].current")"
  [[ "$got" == "true нет" ]] || failures+=("галочка: «${got}», ожидалась у активного (true) и не у второго (нет)")
  click_node "$dir" chrome.workspace || {
    failures+=("повторный щелчок: $WHY")
    return 0
  }
  wait_overlay "$dir/click-close" "поповер закрыт повторным щелчком" pop_closed || failures+=("повторный щелчок: $WHY")
  overlay_clear "$dir"
  to_front "$dir" || fatal "$item: $WHY"
  key "$dir/keys.log" "$K_SPACE" || fatal "$item: Space не отправлен"
  press "$dir" leader workspace.popover "$K_W" shift || {
    failures+=("Space ⇧W: $WHY")
    return 0
  }
  wait_overlay "$dir/leader-open" "поповер воркспейса после Space ⇧W" pop_is owner workspace || {
    failures+=("Space ⇧W: $WHY")
    return 0
  }
  press "$dir" digit workspace.popover "${K_DIGITS[number - 1]}" || {
    failures+=("цифра $number: $WHY")
    return 0
  }
  wait_tree "$dir/switched" "активный — второй воркспейс" active_is "$ws2" || failures+=("цифра $number: $WHY")
  receipts_count "$dir" digit 1 || failures+=("цифра $number: $WHY")
  wait_overlay "$dir/digit-closed" "поповер закрыт выбором строки" pop_closed || failures+=("цифра $number: $WHY")
}

# Открыть поповер воркспейса из CLI и нажать его клавишу code: форма sheet title; иначе WHY.
form_open() {
  local dir="$1" name="$2" code="$3" title="$4"
  ui_cmd "$profile" "$dir/$name-pop" ui workspace popover || return 1
  wait_overlay "$dir/$name-popover" "поповер воркспейса" pop_is owner workspace || return 1
  to_front "$dir" || return 1
  key "$dir/keys.log" "$code" || {
    WHY="клавиша поповера не отправлена"
    return 1
  }
  wait_overlay "$dir/$name-sheet" "форма «${title}»" ws_sheet "$title"
}

# Новый, изменение и удаление пустого; расхождения — в failures.
form_steps() {
  local dir="$1" made got prev n
  form_open "$dir" new "$K_N" "$NEW_FORM" || {
    failures+=("n: $WHY")
    return 0
  }
  type_text "$dir" zznew || fatal "$item: $WHY"
  wait_ui "$dir/new-typed" "поле формы с текстом zznew" form_field_is zznew || {
    failures+=("новый: $WHY")
    return 0
  }
  got="$(sheet_of "$dir/new-sheet.stdout" 'actions[1].title') $(sheet_of "$dir/new-sheet.stdout" 'actions[1].enabled')"
  [[ "$got" == "Создать false" ]] || failures+=("пустое поле: «${got}», ожидалось «Создать false»")
  to_front "$dir" || fatal "$item: $WHY"
  key "$dir/keys.log" "$K_ENTER" || fatal "$item: Enter не отправлен"
  wait_overlay "$dir/new-closed" "форма закрыта" overlay_none || failures+=("Создать: $WHY")
  wait_tree "$dir/new-active" "активный — новый воркспейс zznew" active_titled zznew || {
    failures+=("Создать: $WHY")
    return 0
  }
  made="$(jv "$dir/new-active.stdout" ok.value.active_workspace)" || fatal "$item: нет активного воркспейса"
  form_open "$dir" edit "$K_E" "$EDIT_FORM" || {
    failures+=("e: $WHY")
    return 0
  }
  wait_ui "$dir/edit-field" "поле формы с именем zznew" form_field_is zznew || failures+=("изменение: $WHY")
  to_front "$dir" || fatal "$item: $WHY"
  key "$dir/keys.log" "$K_A" command || fatal "$item: Cmd-A не отправлен"
  type_text "$dir" zzedit || fatal "$item: $WHY"
  wait_ui "$dir/edit-typed" "поле формы с текстом zzedit" form_field_is zzedit || {
    failures+=("изменение: $WHY")
    return 0
  }
  to_front "$dir" || fatal "$item: $WHY"
  key "$dir/keys.log" "$K_ENTER" || fatal "$item: Enter не отправлен"
  wait_overlay "$dir/edit-closed" "форма закрыта" overlay_none || failures+=("Сохранить: $WHY")
  wait_tree "$dir/edit-active" "активный zznew переименован в zzedit" all_of "active_is $made" "active_titled zzedit" ||
    failures+=("Сохранить: $WHY")
  form_open "$dir" delete "$K_E" "$EDIT_FORM" || {
    failures+=("e: $WHY")
    return 0
  }
  got="$(sheet_of "$dir/delete-sheet.stdout" 'actions[1].title') $(sheet_of "$dir/delete-sheet.stdout" 'actions[1].enabled')"
  [[ "$got" == "Удалить true" ]] || {
    failures+=("пустой воркспейс: «${got}», ожидалось «Удалить true»")
    return 0
  }
  # Tab ведёт фокус по кругу контролов формы: поле, «Выше», «Ниже», затем действия; у поля и сдвигов
  # focus_action — null, поэтому шаг узнаётся по смене first responder формы или focus_action.
  form_focus "$dir/delete-focus-0" || fatal "$item: $WHY"
  for n in 1 2 3 4 5 6 7 8; do
    [[ "$FOCUS" != *"|1" ]] || break
    prev="$FOCUS"
    to_front "$dir" || fatal "$item: $WHY"
    key "$dir/keys.log" "$K_TAB" || fatal "$item: Tab не отправлен"
    wait_focus "$dir/delete-focus-$n" "$prev" || {
      failures+=("Tab $n: $WHY")
      return 0
    }
  done
  [[ "$FOCUS" == *"|1" ]] || {
    failures+=("Tab не довёл фокус до «Удалить»: first responder и focus_action — $FOCUS")
    return 0
  }
  to_front "$dir" || fatal "$item: $WHY"
  key "$dir/keys.log" "$K_SPACE" || fatal "$item: Space не отправлен"
  wait_overlay "$dir/delete-closed" "форма закрыта" overlay_none || failures+=("Удалить: $WHY")
  wait_tree "$dir/deleted" "воркспейс zzedit удалён" ws_gone "$made" || failures+=("Удалить: $WHY")
}

# Поповер, открытый в воркспейсе пунктов, закрывает смена воркспейса из CLI; цифра его строки после этого — клавиша
# рабочей области (выбор вкладки), а не строка поповера: среди новых квитанций workspace.popover только у Space ⇧W,
# активный — второй воркспейс. Расхождения — в failures.
stale_steps() {
  local dir="$1"
  ws_number "$dir/tree-ws" "$ws" || fatal "$item: воркспейс пунктов: $WHY"
  ui_cmd "$profile" "$dir/stale-pop" ui workspace popover || fatal "$item: $WHY"
  wait_overlay "$dir/stale-open" "поповер воркспейса" pop_is owner workspace || {
    failures+=("устаревший: $WHY")
    return 0
  }
  core_cmd "$profile" "$dir/stale-focus" workspace focus --target "$ws2" --all || fatal "$item: $WHY"
  wait_overlay "$dir/stale-closed" "поповер закрыт сменой воркспейса" pop_closed || {
    failures+=("смена воркспейса из CLI: $WHY")
    return 0
  }
  to_front "$dir" || fatal "$item: $WHY"
  receipts_last "$dir/stale.before" || fatal "$item: $WHY"
  BEFORE="$LAST"
  key "$dir/keys.log" "${K_DIGITS[NUMBER - 1]}" || fatal "$item: цифра не отправлена"
  key "$dir/keys.log" "$K_SPACE" || fatal "$item: Space не отправлен"
  key "$dir/keys.log" "$K_W" shift || fatal "$item: ⇧W не отправлен"
  wait_receipts "$dir/stale-receipts" "$BEFORE" 1 || {
    failures+=("устаревший: $WHY")
    return 0
  }
  wait_overlay "$dir/stale-marker" "поповер Space ⇧W" pop_is owner workspace || failures+=("устаревший: $WHY")
  receipts_get "$dir/stale-all" "$BEFORE" || fatal "$item: ui.receipts не прочитан"
  /usr/bin/perl -MJSON::PP -e 'local $/; my $v = JSON::PP->new->utf8->decode(<STDIN>);
    my @r = @{ $v->{ok}{ui}{receipts}{receipts} }; my @p = grep { $_->{action} eq "workspace.popover" } @r;
    exit !(@p == 1 && $p[0] == $r[-1] && !defined $p[0]{revision})' <"$dir/stale-all.stdout" ||
    failures+=("цифра закрытого поповера: квитанции «$(oneline "$dir/stale-all.stdout" | cut -c 1-300)», ожидалась одна workspace.popover без ревизии — последней, от Space ⇧W")
  wait_tree "$dir/stale-active" "активный — по-прежнему второй воркспейс" active_is "$ws2" ||
    failures+=("цифра закрытого поповера: $WHY")
}

# Новый профиль с одним воркспейсом: основной владелец останавливается, служебный открывает «Изменить…», затем
# основной поднимается снова. Расхождения — в failures.
last_steps() {
  local dir="$1" main="$profile" got
  mkdir -p "$dir/last"
  quit_owner "$profile" "$dir/last" "$owner_pid"
  owner_pid=""
  new_profile
  profile="$NEW_PROFILE"
  launch_normal "$profile" "$dir/last/owner"
  owner_pid="$OWNER_PID"
  if form_open "$dir" last "$K_E" "$EDIT_FORM"; then
    got="$(sheet_of "$dir/last-sheet.stdout" 'actions[1].title') $(sheet_of "$dir/last-sheet.stdout" 'actions[1].enabled')"
    [[ "$got" == "Удалить false" ]] || failures+=("единственный воркспейс: «${got}», ожидалось «Удалить false»")
    wait_ui "$dir/last-note" "примечание «${LAST_NOTE}»" form_note_is "$LAST_NOTE" || failures+=("единственный: $WHY")
  else
    failures+=("единственный воркспейс, e: $WHY")
  fi
  overlay_clear "$dir"
  quit_owner "$profile" "$dir/last" "$owner_pid"
  profile="$main"
  launch_normal "$profile" "$dir/last/main"
  owner_pid="$OWNER_PID"
}

# Home каталога PJ: проверки ui.inspect для wait_ui; последний аргумент — файл чтения.
home_shown() {
  [[ "$(comp "$1" home.navigator visible 2>/dev/null || echo нет)" == true &&
    "$(comp "$1" home.catalog visible 2>/dev/null || echo нет)" == true ]]
}
home_empty() {
  home_shown "$1" &&
    [[ "$(jv "$1" 'ok.ui.inspect.components[ck=zone.center.part.1.body.empty].visible' 2>/dev/null || echo нет)" == true ]]
}
home_focus_is() {
  [[ "$(comp "$2" home.catalog.part.tabs state.tab_strip.focused 2>/dev/null || echo нет)" == "$1" ]]
}
home_row() {
  [[ "$(comp "$2" "home.catalog.list.row.$1" visible 2>/dev/null || echo нет)" == true ]]
}
# Раздел и подпись сортировки каталога по префиксу узлов: home.catalog или layout.panel.<id>.
section_at() {
  local s
  for s in all listed removed; do
    if [[ "$(comp "$1" "$2.bar.sections.section.$s" selected 2>/dev/null || echo нет)" == true ]]; then
      echo "$s"
      return 0
    fi
  done
  echo нет
}
sort_at() {
  comp "$1" "$2.bar.button.sort" label 2>/dev/null || echo нет
}
browse_is() {
  [[ "$(section_at "$4" "$1")" == "$2" && "$(sort_at "$4" "$1")" == "$3" ]]
}
sort_not() {
  [[ "$(sort_at "$3" "$1")" != "$2" && "$(sort_at "$3" "$1")" != нет ]]
}

# Home пустого воркспейса: маршрут workspace_home без рабочей области, колонка навигатора и пустой каталог. Два
# проекта из CLI окно на Home оставляют. Щелчок в колонку навигатора снимает фокус с каталога, «Управление
# проектами…» поповера (c) возвращает его телу каталога. t и s на Home — раздел «В списке» и следующая сортировка;
# первая панель projects первой области воркспейса начинает с них. Добавление папки кнопкой Home — задача 36.
item_home() {
  local item=home dir="$run/home" ws3 name id h1="" code sort bench pj2
  failures=()
  log "== $item"
  core_cmd "$profile" "$dir/ws" workspace new "e2e-navigator-h-$$" --all || fatal "условие пункта: $WHY"
  ws3="$(jv "$dir/ws.stdout" ok.value.workspace)" || fatal "условие пункта: нет id воркспейса: $(oneline "$dir/ws.stdout")"
  core_cmd "$profile" "$dir/focus" workspace focus --target "$ws3" --all || fatal "условие пункта: $WHY"
  wait_tree "$dir/route" "маршрут workspace_home" route_home || failures+=("пустой воркспейс: $WHY")
  code=0
  ctl "$profile" "$dir/layout" --json --timeout "$CTL_TIMEOUT_MS" layout get --all || code=$?
  [[ $code -ne 0 && "$(jv "$dir/layout.stdout" core_error.details.reason || echo нет)" == no_open_workbench ]] ||
    failures+=("на Home есть открытая рабочая область: $(oneline "$dir/layout.stdout" | cut -c 1-200)")
  wait_ui "$dir/empty" "Home: колонка навигатора и пустой каталог" home_empty || failures+=("пустой воркспейс: $WHY")
  for name in hone htwo; do
    mkdir -p "$roots/$name"
    core_cmd "$profile" "$dir/add-$name" project add "$roots/$name" --title "$name" --workspace "$ws3" ||
      fatal "условие пункта: $WHY"
    id="$(jv "$dir/add-$name.stdout" ok.value.project)" || fatal "условие пункта: нет id проекта $name"
    [[ -n "$h1" ]] || h1="$id"
  done
  wait_ui "$dir/rows" "строка hone в каталоге Home" home_row "$h1" || {
    record "$item" fail "$WHY"
    return 0
  }
  wait_tree "$dir/route-2" "маршрут workspace_home после добавления" route_home || failures+=("после добавления: $WHY")
  home_steps "$dir"
  sort="$SORT"
  core_cmd "$profile" "$dir/bench" workbench new --target "$h1" h-main --workspace "$ws3" || fatal "условие пункта: $WHY"
  bench="$(jv "$dir/bench.stdout" ok.value.workbench)" || fatal "условие пункта: нет id области h-main"
  core_cmd "$profile" "$dir/bench-open" workbench open --target "$bench" --workspace "$ws3" ||
    fatal "условие пункта: $WHY"
  ui_cmd "$profile" "$dir/manage" ui projects manage || fatal "$item: $WHY"
  pj2="$(wait_panel "$dir" projects)" || fatal "$item: $WHY"
  if [[ -n "$sort" ]]; then
    wait_ui "$dir/panel" "панель каталога области — «В списке», «${sort}»" browse_is "layout.panel.$pj2" listed "$sort" ||
      failures+=("первая панель projects: $WHY")
  fi
  overlay_clear "$dir"
  core_cmd "$profile" "$dir/back" workspace focus --target "$ws" --all || fatal "$item: $WHY"
  conclude "$item" "пустой воркспейс — маршрут workspace_home, layout get — no_open_workbench, колонка навигатора и пустой каталог; щелчок в колонку снял фокус каталога, Space ⇧W и c — projects.manage от key, фокус в теле каталога; t и s на Home — «В списке» и «${sort}»; ui projects manage в первой области — панель $pj2 с тем же разделом и сортировкой"
}

# Шаги Home с клавиатуры; сортировка после s — в SORT (пусто — не дошли). Расхождения — в failures.
SORT=""
home_steps() {
  local dir="$1" before
  SORT=""
  click_node "$dir" home.navigator.column || {
    failures+=("щелчок в колонку навигатора: $WHY")
    return 0
  }
  wait_ui "$dir/unfocused" "фокус ушёл из каталога Home" home_focus_is false || {
    failures+=("щелчок в колонку навигатора: $WHY")
    return 0
  }
  to_front "$dir" || fatal "$item: $WHY"
  key "$dir/keys.log" "$K_SPACE" || fatal "$item: Space не отправлен"
  press "$dir" leader workspace.popover "$K_W" shift || {
    failures+=("Space ⇧W: $WHY")
    return 0
  }
  wait_overlay "$dir/popover" "поповер воркспейса" pop_is owner workspace || {
    failures+=("Space ⇧W: $WHY")
    return 0
  }
  press "$dir" manage projects.manage "$K_C" || {
    failures+=("«Управление проектами…»: $WHY")
    return 0
  }
  [[ "$OUTCOME" == ok ]] || failures+=("«Управление проектами…»: отказ $OUTCOME")
  wait_ui "$dir/focused" "фокус в теле каталога Home" home_focus_is true || {
    failures+=("«Управление проектами…»: $WHY")
    return 0
  }
  press "$dir" section projects.next_section "$K_T" || {
    failures+=("t: $WHY")
    return 0
  }
  wait_ui "$dir/listed" "раздел «В списке» каталога Home" section_is_at home.catalog listed || {
    failures+=("t: $WHY")
    return 0
  }
  before="$(sort_at "$dir/listed.stdout" home.catalog)"
  press "$dir" sort projects.sort "$K_S" || {
    failures+=("s: $WHY")
    return 0
  }
  wait_ui "$dir/sorted" "сортировка каталога Home сменилась с «${before}»" sort_not home.catalog "$before" || {
    failures+=("s: $WHY")
    return 0
  }
  SORT="$(sort_at "$dir/sorted.stdout" home.catalog)"
}
section_is_at() {
  [[ "$(section_at "$3" "$1")" == "$2" ]]
}

# Панель плагина plugin открытой рабочей области: опрос query.layout, id печатается; иначе WHY. Вызывается через
# $(…).
wait_panel() {
  local dir="$1" plugin="$2" deadline
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if ctl "$profile" "$dir/panel-$plugin" --json --timeout "$CTL_TIMEOUT_MS" layout get --all &&
      jv "$dir/panel-$plugin.stdout" "ok.value.panels[plugin=$plugin].id" 2>/dev/null; then
      return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс в открытой области нет панели $plugin: $(oneline "$dir/panel-$plugin.stdout" | cut -c 1-200)"
      return 1
    fi
    sleep "$POLL"
  done
}

# Проверка навигатора NAV и каталога PJ после возврата: курсор, раскрытие, строка фильтра и сортировка.
lists_are() {
  local file="${!#}"
  [[ "$(tree_fact "$file" selected 2>/dev/null || echo нет)" == "$1" &&
    "$(tree_fact "$file" expanded 2>/dev/null || echo нет)" == "$2" &&
    "$(row_text "$file" q:filter)" == "$3" &&
    "$(sort_at "$file" "layout.panel.$PJ")" == "$4" ]]
}
expanded_has() {
  [[ "$(tree_fact "$2" expanded 2>/dev/null || echo нет)" == *"\"$1\""* ]]
}

# Положение списков: фильтр «om» навигатора, курсор и раскрытие omega (не текущий проект), сортировка каталога s;
# Cmd-<n> второго воркспейса и Cmd-<n> воркспейса пунктов — всё восстановлено. Навигатор после возврата не
# фокусируется заново: nav_focus снял бы фильтр.
item_list_restore() {
  local item=list-restore dir="$run/list-restore" n_ws n_ws2 sel expanded chip sort
  failures=()
  log "== $item"
  core_cmd "$profile" "$dir/open" workbench open --target "$A2" --workspace "$ws" || fatal "условие пункта: $WHY"
  ws_number "$dir/tree-ws" "$ws" || fatal "условие пункта: $WHY"
  n_ws="$NUMBER"
  ws_number "$dir/tree-ws2" "$ws2" || fatal "условие пункта: $WHY"
  n_ws2="$NUMBER"
  catalog_focus "$dir" "$A2"
  ui_read "$profile" "$dir/sort-0" inspect || fatal "$item: ui.inspect не прочитан"
  sort="$(sort_at "$dir/sort-0.stdout" "layout.panel.$PJ")"
  press "$dir" sort projects.sort "$K_S" || {
    record "$item" fail "s: $WHY"
    return 0
  }
  wait_ui "$dir/sorted" "сортировка каталога сменилась с «${sort}»" sort_not "layout.panel.$PJ" "$sort" || {
    record "$item" fail "s: $WHY"
    return 0
  }
  sort="$(sort_at "$dir/sorted.stdout" "layout.panel.$PJ")"
  nav_focus "$dir" "$item"
  press "$dir" slash panel.filter "$K_SLASH" || {
    record "$item" fail "$WHY"
    return 0
  }
  wait_mode "$dir/typing" input || {
    record "$item" fail "$WHY"
    return 0
  }
  type_text "$dir" om || fatal "$item: $WHY"
  wait_ui "$dir/found" "выдача «om»: omega" has_row "p:$P_D" || {
    record "$item" fail "$WHY"
    return 0
  }
  to_front "$dir" || fatal "$item: $WHY"
  key "$dir/keys.log" "$K_ENTER" || fatal "$item: Enter не отправлен"
  wait_mode "$dir/left" navigation || {
    record "$item" fail "$WHY"
    return 0
  }
  cursor_to "$dir" "p:$P_D" || {
    record "$item" fail "$WHY"
    return 0
  }
  ui_read "$profile" "$dir/expanded-0" inspect || fatal "$item: ui.inspect не прочитан"
  if ! expanded_has "p:$P_D" "$dir/expanded-0.stdout"; then
    press "$dir" expand list.expand "$K_L" || {
      record "$item" fail "$WHY"
      return 0
    }
  fi
  wait_ui "$dir/before" "omega раскрыта, курсор на ней, запрос «om»" all_of "expanded_has p:$P_D" "sel_is p:$P_D" \
    "chip_is om" || {
    record "$item" fail "$WHY"
    return 0
  }
  sel="$(tree_fact "$dir/before.stdout" selected)"
  expanded="$(tree_fact "$dir/before.stdout" expanded)"
  chip="$(row_text "$dir/before.stdout" q:filter)"
  press "$dir" away workspace.focus.index "${K_DIGITS[n_ws2 - 1]}" command || {
    record "$item" fail "Cmd-$n_ws2: $WHY"
    return 0
  }
  wait_tree "$dir/away" "активный — второй воркспейс" active_is "$ws2" || failures+=("Cmd-$n_ws2: $WHY")
  press "$dir" back workspace.focus.index "${K_DIGITS[n_ws - 1]}" command || {
    record "$item" fail "Cmd-$n_ws: $WHY"
    return 0
  }
  wait_tree "$dir/back" "активный — воркспейс пунктов" active_is "$ws" || failures+=("Cmd-$n_ws: $WHY")
  [[ "$(route_of "$dir/route")" == "$A2" ]] || failures+=("маршрут после возврата — $(route_of "$dir/route"), ожидалась a-feat $A2")
  wait_ui "$dir/restored" "курсор $sel, раскрытие $expanded, запрос «${chip}», сортировка «${sort}»" lists_are "$sel" \
    "$expanded" "$chip" "$sort" || failures+=("после возврата: $WHY")
  mkdir -p "$dir/clear"
  nav_focus "$dir/clear" "$item"
  conclude "$item" "s каталога — «${sort}»; навигатор: / «om», курсор и раскрытие omega; Cmd-$n_ws2 и Cmd-$n_ws — workspace.focus.index от key, маршрут a-feat; курсор, раскрытие, запрос и сортировка восстановлены"
}

prepare
preconditions
setup_main
item_nav_open
item_nav_show_hide
item_nav_order
item_nav_rename
item_nav_remove_current
item_nav_filter
item_nav_cursor
item_nav_zones
record nav-collapse not_run "необязательный: у навигатора нет действия, которое сворачивает или раскрывает больше одного корня (клавиши строки и list.* действуют на один узел); групповую свёртку умеет только модель TreeList, замер 100 корней — приёмочный проход"
item_empty_workbench
item_notify_list
item_bulk_remove
item_projects_per_workspace
item_projects_zones
item_workspace_popover
item_home
item_list_restore
record clone-unavailable not_run "пункт этапа 9; часть «пустой каталог» до Home недостижима: каталог открывается панелью рабочей области, область принадлежит проекту своего воркспейса, а пустое состояние каталога — ни одного зарегистрированного и убранного проекта; «Забыть» последнего проекта стирает его области и уводит маршрут на Home (этап 8). Пустой каталог на Home, выбор и форма — задача 36"
if [[ -n "$owner_pid" ]]; then
  mkdir -p "$run/cleanup"
  quit_owner "$profile" "$run/cleanup" "$owner_pid"
  owner_pid=""
fi
for i in "${!ITEMS[@]}"; do
  if ((STAGE[i] > DONE_STAGE)) && [[ "${STATUS[i]}" == not_run && "${REASON[i]}" == "$NOT_REACHED" ]]; then
    record "${ITEMS[i]}" not_run "пункт этапа ${STAGE[i]} плана navigator-panel"
  fi
done
completed=1
