#!/usr/bin/env bash
# Сценарий make e2e «настройки» (P1.8): поведенческие пункты матрицы приёмки плана settings-panel на подписанном
# бандле и временных профилях.
#
#   settings.sh [<бандл>]
#
# Бандл по умолчанию — target/bundle/shellio.app, его собирает и проверяет цель make e2e. shellioctl сценарий
# собирает сам (release, --locked). Профили — новые каталоги /tmp/shellio-e2e.*. Подготовка — штатный CLI: воркспейс
# пунктов с проектом alpha и открытой областью a-main, второй воркспейс с проектом attn. Пункты идут на одном
# профиле, каждый ставит нужный ему settings.toml сам и возвращает исправный файл; write-creates идёт первым, пока у
# профиля нет каталога конфигурации. persist-appearance и cross-attention перезапускают владельца на том же профиле,
# config-cli закрывает окно и поэтому идёт последним. Файл руками пишется через временный
# файл и mv; правку руками применяет наблюдение за каталогом конфигурации, её ждёт опрос config list с крайним
# сроком. Ответ config set и ui appearance приходит после применения: их исход читается один раз. Оформление
# выбирается пунктом «Вид → Оформление → …» по System Events, кнопкой заголовка по AXPress, Cmd-Alt-t кодом клавиши
# и CLI; причину внимания во втором воркспейсе ставит служебная causes set.
#
# Каталог прогона — target/e2e/settings/<время>-<pid>/: result.json (пункт, обязательность, статус, причина, путь
# сырого вывода относительно каталога прогона), журнал сценария log и сырой вывод каждого пункта в подкаталоге с
# его именем. Пробы предусловий пишут в preconditions/, уборка — в cleanup/.
#
# Предусловия, их отсутствие — ошибка исполнения «предусловие: …» до первого пункта: открытый сеанс GUI,
# разблокированный экран, запущенный Finder, бинарь бандла не запущен, запуск из процесса-потомка приложения
# терминала; у терминала-предка Accessibility с Automation для System Events; латинский источник ввода; AeroSpace
# и другие оконные менеджеры выключены. Снимков и щелчков CGEvent сценарий не делает, Screen Recording ему не нужен.
#
# Пункт добавляет задача плана, которая строит его поверхность: до неё пункт получает not_run «пункт этапа N» и
# необязателен (STAGE и DONE_STAGE). Клавишу, пункт меню и кнопку пункт судит по имени действия в ui.receipts с
# источником key, menu или button.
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
# Срок, за который наблюдение за каталогом конфигурации применяет правку settings.toml руками.
WATCH_MS=5000
# Срок, за который подписка config list --follow отдаёт кадр.
FOLLOW_MS=5000

# Коды клавиш System Events.
K_T=17

# Тексты интерфейса, которые судят пункты.
NOTE_UNREADABLE="settings.toml не прочитан: "
NOTE_SKIPPED=" — параметр пропущен"
NOTE_KEPT=" — действуют прежние настройки"
NOTE_REFUSED="settings.toml не записан: "
VIEW_MENU="Вид"
APPEARANCE_MENU="Оформление"
# Пункты подменю «Оформление» и подсказка кнопки заголовка по выбору.
MENU_TITLE_system="Системное"
MENU_TITLE_light="Светлое"
MENU_TITLE_dark="Тёмное"
BUTTON_HELP_system="Оформление: системное"
BUTTON_HELP_light="Оформление: светлое"
BUTTON_HELP_dark="Оформление: тёмное"

# Окно обычного режима (план P1.4, «Матрица приёмки»).
WINDOW_W=1180
WINDOW_H=720

# Пункты матрицы по порядку плана и этап плана settings-panel, который доводит пункт и делает его обязательным.
ITEMS=(persist-appearance hot-reload symlink-file bad-file bad-value unknown-key write-keeps-file write-creates
  write-refused config-cli cross-attention open open-again open-section home-refusal general general-follows
  appearance filter restore zones)
STAGE=(2 2 2 2 2 2 2 2 2 2 2 4 4 4 4 4 4 4 4 4 5)
# Этап, до которого сценарий доведён: пункты более поздних этапов не судятся.
DONE_STAGE=2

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

run="$root/target/e2e/settings/$(date +%Y%m%d-%H%M%S)-$$"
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

# Основной профиль: владелец, воркспейс пунктов и второй воркспейс причины внимания, каталог проектов.
profile=""
owner_pid=""
ws=""
ws2=""
roots=""
P_A=""
P_ATTN=""
A1=""
# Каталог конфигурации и файл настроек основного профиля.
conf=""
file=""
# Значения клавиш и чтений пунктов.
BEFORE=""
LAST=""
OUTCOME=""
KREV=""
ATTN_CAUSE="e2e-settings-attention"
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
    printf '  "scenario": "settings",\n'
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

# --- окно и строка статуса ---

# Узел ui.inspect: comp <файл> <id> <поле>.
comp() {
  jv "$1" "ok.ui.inspect.components[id=$2].$3"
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

# Опрос ui.window до истинности проверки: wait_window <prefix> <что ждём> <проверка> [аргумент…]. Иначе WHY.
wait_window() {
  local prefix="$1" what="$2" deadline
  shift 2
  WHY=""
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if ui_read "$profile" "$prefix" window && "$@" "$prefix.stdout"; then
      return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс ui.window не показал: $what ($(window_text "$prefix.stdout"))"
      return 1
    fi
    sleep "$POLL"
  done
}

# Выбор оформления, светлота и внимание чтения ui.window одной строкой.
window_text() {
  printf 'выбор %s, светлота %s, внимание %s, видимо %s' "$(jv "$1" ok.ui.window.appearance_choice 2>/dev/null || echo ?)" \
    "$(jv "$1" ok.ui.window.lightness.value 2>/dev/null || echo ?)" \
    "$(jv "$1" ok.ui.window.cross_attention 2>/dev/null || echo нет)" "$(jv "$1" ok.ui.window.visible 2>/dev/null || echo ?)"
}

# Проверки ui.window: выбор оформления; выбор и внимание (on — true, off — ключа нет).
choice_is() {
  [[ "$(jv "$2" ok.ui.window.appearance_choice 2>/dev/null || echo ?)" == "$1" ]]
}
attn_is() {
  local got
  jv "$2" ok.ui.window.generation >/dev/null 2>&1 || return 1
  got="$(jv "$2" ok.ui.window.cross_attention 2>/dev/null || echo нет)"
  [[ "$1" == on && "$got" == true || "$1" == off && "$got" == нет ]]
}
window_is() {
  choice_is "$1" "$3" && attn_is "$2" "$3"
}
window_hidden() {
  [[ "$(jv "$1" ok.ui.window.visible 2>/dev/null || echo ?)" == false ]]
}

# Однократное чтение ui.window после ответа, который приходит после применения: window_now <prefix> <выбор>
# <внимание> <метка>; расхождение — в failures.
window_now() {
  if ! ui_read "$profile" "$1" window; then
    failures+=("$4: ui.window не прочитан: $(oneline "$1.stderr")")
  elif ! window_is "$2" "$3" "$1.stdout"; then
    failures+=("$4: сразу после ответа ui.window — $(window_text "$1.stdout"), ожидались выбор $2 и внимание $3")
  fi
}

# Сообщение строки статуса из чтения ui.inspect; код 1 — сообщения нет.
note_of() {
  local node="ok.ui.inspect.components[id=status.message]" seen label
  seen="$(jv "$1" "$node.visible" 2>/dev/null || echo false)"
  label="$(jv "$1" "$node.label" 2>/dev/null || echo null)"
  [[ "$seen" == true && -n "$label" && "$label" != null ]] || return 1
  printf '%s\n' "$label"
}
# Проверки строки статуса: сообщение начинается с prefix и кончается suffix; сообщения с prefix нет.
note_is() {
  local text
  text="$(note_of "$3")" || return 1
  [[ "$text" == "$1"* && "$text" == *"$2" ]]
}
note_not() {
  local text
  text="$(note_of "$2" || true)"
  [[ "$text" != "$1"* ]]
}
# Сообщение строки статуса последнего чтения для причины.
note_text() {
  note_of "$1" || echo "нет сообщения"
}

# --- клавиши, меню и кнопки ---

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

# Владелец на переднем плане перед клавишей; иначе WHY.
to_front() {
  [[ "$(front_pid)" != "$owner_pid" ]] || return 0
  front_ok "$owner_pid" "$1"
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

# Пункт подменю окна владельца по System Events: режим find только находит пункт, press — нажимает его один раз.
AX_SUBMENU_JS='function run(argv) {
  const [mode, pid, bar, sub, title] = argv;
  const p = Application("System Events").processes.whose({unixId: Number(pid)})[0];
  const parent = p.menuBars[0].menuBarItems.byName(bar).menus[0].menuItems.byName(sub);
  const item = parent.menus[0].menuItems.byName(title);
  if (item.name() !== title) throw new Error("нет пункта «" + title + "»");
  if (mode === "press") item.click();
  return mode + " " + title;
}'

# AXPress кнопки окна по описанию, заголовку или подсказке.
AX_BUTTON_JS='function run(argv) {
  const se = Application("System Events");
  const proc = se.processes.whose({unixId: Number(argv[0])})[0];
  const attr = (k, name) => { try { return k[name]() || ""; } catch (e) { return ""; } };
  const find = (el, depth) => {
    if (depth > 14) return null;
    let kids = [];
    try { kids = el.uiElements(); } catch (e) { return null; }
    for (const k of kids) {
      if (attr(k, "role") === "AXButton" &&
          [attr(k, "description"), attr(k, "title"), attr(k, "help")].includes(argv[1])) return k;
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

# Первая новая квитанция после BEFORE называет действие с источником; её отказ — в OUTCOME («ok» без отказа). Иначе
# WHY.
receipt_is() {
  local dir="$1" name="$2" action="$3" source="$4" got
  OUTCOME=""
  wait_receipts "$dir/$name.receipts" "$BEFORE" 1 || {
    WHY="$name: $WHY"
    return 1
  }
  got="$(rc "$dir/$name.receipts.stdout" 0 action) от $(rc "$dir/$name.receipts.stdout" 0 source)"
  if [[ "$got" != "$action от $source" ]]; then
    WHY="$name: квитанция «${got}», ожидалась «$action от $source»"
    return 1
  fi
  OUTCOME="$(rc "$dir/$name.receipts.stdout" 0 error)"
  [[ "$OUTCOME" != нет ]] || OUTCOME=ok
}

# Клавиша и её квитанция: press <каталог> <имя> <действие keymap> <код> [модификатор…]; иначе WHY.
press() {
  local dir="$1" name="$2" action="$3" code="$4"
  shift 4
  WHY=""
  to_front "$dir" || return 1
  receipts_last "$dir/$name.before" || return 1
  BEFORE="$LAST"
  key "$dir/keys.log" "$code" "$@" || {
    WHY="клавиша $name не отправлена: $(tail -n 1 "$dir/keys.log")"
    return 1
  }
  receipt_is "$dir" "$name" "$action" key
}

# Пункт «Вид → Оформление → <выбор>» и его квитанция: menu_pick <каталог> <имя> <выбор>; иначе WHY. Сразу после
# запуска System Events отдаёт меню без пунктов, поэтому пункт сначала опрашивается чтением.
menu_pick() {
  local dir="$1" name="$2" choice="$3" title deadline
  title="MENU_TITLE_$choice"
  title="${!title}"
  WHY=""
  to_front "$dir" || return 1
  deadline=$(($(now_ms) + MIRROR_MS))
  until osascript -l JavaScript -e "$AX_SUBMENU_JS" find "$owner_pid" "$VIEW_MENU" "$APPEARANCE_MENU" "$title" \
    >"$dir/$name.find.stdout" 2>"$dir/$name.find.stderr"; do
    if (($(now_ms) >= deadline)); then
      WHY="$name: за $MIRROR_MS мс System Events не отдал пункт «$VIEW_MENU → $APPEARANCE_MENU → $title»: $(oneline "$dir/$name.find.stderr")"
      return 1
    fi
    sleep "$POLL"
  done
  receipts_last "$dir/$name.before" || return 1
  BEFORE="$LAST"
  printf '%s AXPress «%s → %s → %s»\n' "$(now_ms)" "$VIEW_MENU" "$APPEARANCE_MENU" "$title" >>"$dir/keys.log"
  osascript -l JavaScript -e "$AX_SUBMENU_JS" press "$owner_pid" "$VIEW_MENU" "$APPEARANCE_MENU" "$title" \
    >"$dir/$name.press.stdout" 2>"$dir/$name.press.stderr" || {
    WHY="$name: пункт «${title}» не нажат: $(oneline "$dir/$name.press.stderr")"
    return 1
  }
  receipt_is "$dir" "$name" "ui.appearance.$choice" menu
}

# Кнопка оформления в заголовке по AXPress и её квитанция: button_cycle <каталог> <имя> <текущий выбор>; иначе WHY.
button_cycle() {
  local dir="$1" name="$2" help
  help="BUTTON_HELP_$3"
  help="${!help}"
  WHY=""
  receipts_last "$dir/$name.before" || return 1
  BEFORE="$LAST"
  printf '%s AXPress «%s»\n' "$(now_ms)" "$help" >>"$dir/keys.log"
  osascript -l JavaScript -e "$AX_BUTTON_JS" "$owner_pid" "$help" >"$dir/$name.press.stdout" 2>"$dir/$name.press.stderr" || {
    WHY="$name: кнопка «${help}» не нажата по AX: $(oneline "$dir/$name.press.stderr")"
    return 1
  }
  receipt_is "$dir" "$name" ui.appearance.cycle button
}

# --- настройки ---

# Файл руками: временный файл рядом и mv; put_file <prefix> <путь> <текст>, копия текста — <prefix>.toml.
put_file() {
  local prefix="$1" path="$2" text="$3"
  mkdir -p "$(dirname "$path")"
  printf '%s' "$text" >"$path.e2e-new"
  cp "$path.e2e-new" "$prefix.toml"
  mv "$path.e2e-new" "$path"
}

# Символическая ссылка на месте файла настроек: временная ссылка рядом и mv (переименование самой ссылки).
put_link() {
  rm -f "$file.e2e-link"
  ln -s "$1" "$file.e2e-link"
  mv -f "$file.e2e-link" "$file"
}

# Подпись файла: inode, время правки и контрольная сумма; «нет» — файла нет.
file_sig() {
  [[ -e "$1" ]] || {
    echo нет
    return 0
  }
  printf '%s %s\n' "$(stat -f '%i %m' "$1")" "$(cksum <"$1" | tr -s ' ' '-')"
}

# config list --json основного профиля в <prefix>.stdout; иначе WHY.
conf_list() {
  WHY=""
  ctl "$profile" "$1" --json --timeout "$CTL_TIMEOUT_MS" config list || {
    WHY="config list: $(oneline "$1.stdout") $(oneline "$1.stderr")"
    return 1
  }
}

# Команда config основного профиля с --json: conf_cmd <prefix> <аргумент>…; код — в CODE.
CODE=0
conf_cmd() {
  local prefix="$1"
  shift
  CODE=0
  ctl "$profile" "$prefix" --json --timeout "$CTL_TIMEOUT_MS" config "$@" || CODE=$?
}

# Поля снимка настроек: setting <файл> <ключ> [корень], source_of <файл> <ключ>, version_of <файл>; «нет» — поля нет.
setting() {
  jv "$1" "${3:-ok.settings}.values[key=$2].value" 2>/dev/null || echo нет
}
source_of() {
  jv "$1" "ok.settings.values[key=$2].source" 2>/dev/null || echo нет
}
version_of() {
  jv "$1" ok.settings.version 2>/dev/null || echo нет
}
# Находки снимка: «вид:строка» через пробел по порядку, «-» — находок нет.
diags() {
  /usr/bin/perl -MJSON::PP -e 'local $/; my $v = eval { JSON::PP->new->utf8->decode(<STDIN>) } or exit 1;
    my $s = $v->{ok}{settings} // $v->{settings} or exit 1;
    my @d = map { "$_->{kind}:" . ($_->{line} // "-") } @{ $s->{diagnostics} // [] };
    print @d ? join(" ", @d) : "-", "\n"' <"$1" 2>/dev/null || echo "?"
}
# Снимок одной строкой для причин.
conf_text() {
  printf 'версия %s, theme %s, cross_attention %s, находки %s' "$(version_of "$1")" \
    "$(setting "$1" appearance.theme)" "$(setting "$1" workspaces.cross_attention)" "$(diags "$1")"
}

# Проверки снимка для wait_conf: значения обоих параметров; значения и находки; находки по шаблону.
values_are() {
  [[ "$(setting "$3" appearance.theme)" == "$1" && "$(setting "$3" workspaces.cross_attention)" == "$2" ]]
}
values_diags() {
  values_are "$1" "$2" "$4" && [[ "$(diags "$4")" == "$3" ]]
}
# Находки по шаблону bash: diags_like <шаблон> <файл>.
diags_like() {
  # shellcheck disable=SC2053
  [[ "$(diags "$2")" == $1 ]]
}

# Опрос config list до истинности проверки: wait_conf <prefix> <что ждём> <проверка> [аргумент…]; правку руками
# применяет наблюдение за каталогом конфигурации. Иначе WHY.
wait_conf() {
  local prefix="$1" what="$2" deadline
  shift 2
  WHY=""
  deadline=$(($(now_ms) + WATCH_MS))
  while :; do
    if conf_list "$prefix" && "$@" "$prefix.stdout"; then
      return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $WATCH_MS мс config list не показал: $what ($(conf_text "$prefix.stdout"))"
      return 1
    fi
    sleep "$POLL"
  done
}

# Исправный файл настроек на месте ссылки или файла, config reload и уход сообщения settings.toml из строки статуса;
# reset_file <каталог> <тема> <внимание>. Отказ — ошибка исполнения: следующий пункт судил бы чужой файл.
reset_file() {
  local dir="$1" theme="$2" attn="$3"
  [[ ! -L "$file" ]] || rm -f "$file"
  put_file "$dir/reset" "$file" "$(printf '[appearance]\ntheme = "%s"\n\n[workspaces]\ncross_attention = %s\n' "$theme" "$attn")"
  conf_cmd "$dir/reset-reload" reload
  [[ $CODE -eq 0 ]] || fatal "$item: config reload исправного файла: код $CODE: $(oneline "$dir/reset-reload.stdout")"
  values_diags "$theme" "$attn" - "$dir/reset-reload.stdout" ||
    fatal "$item: исправный файл не применён: $(conf_text "$dir/reset-reload.stdout")"
  wait_ui "$dir/reset-note" "сообщение settings.toml ушло" note_not "settings.toml" ||
    fatal "$item: после исправного файла: $WHY ($(note_text "$dir/reset-note.stdout"))"
}

# Код отказа ответа shellioctl --json; «нет» — отказа нет.
error_code() {
  jv "$1" error.code 2>/dev/null || echo нет
}

# Строки, которыми различаются два файла: «номер:новая строка» через перевод строки; число строк разное — «размер».
changed_lines() {
  /usr/bin/perl -e 'my ($a, $b) = @ARGV;
    open my $fa, "<", $a or exit 2; open my $fb, "<", $b or exit 2;
    my @a = <$fa>; my @b = <$fb>;
    if (@a != @b) { print "размер ", scalar(@a), " → ", scalar(@b), "\n"; exit 0 }
    for my $i (0 .. $#a) { if ($a[$i] ne $b[$i]) { my $l = $b[$i]; chomp $l; print $i + 1, ":$l\n" } }' "$1" "$2"
}

# Правка своего ключа: в файле изменилась ровно строка line и она совпадает с perl-шаблоном; иначе — в failures.
only_line() {
  local before="$1" after="$2" line="$3" pattern="$4" label="$5" diff
  diff="$(changed_lines "$before" "$after")" || {
    failures+=("$label: файлы не сравнены")
    return 0
  }
  if [[ "$(printf '%s\n' "$diff" | wc -l | tr -d ' ')" != 1 || "${diff%%:*}" != "$line" ]]; then
    failures+=("$label: изменились строки «$(printf '%s' "$diff" | tr '\n' '|')», ожидалась только строка $line")
  elif ! printf '%s\n' "${diff#*:}" | /usr/bin/perl -ne "exit(/$pattern/ ? 0 : 1)"; then
    failures+=("$label: строка $line стала «${diff#*:}»")
  fi
}

# Причина внимания: causes_put <каталог> <имя> <список JSON>.
causes_put() {
  printf '{"causes":%s}\n' "$3" >"$1/$2.json"
  core_cmd "$profile" "$1/$2" causes set "$1/$2.json" || fatal "$item: causes set: $WHY"
}

# Проверки ui.inspect для wait_ui: число внимания на кнопке воркспейса. Нуль — узел кнопки есть, узла числа нет и
# поле attention состояния заголовка не больше нуля.
btn_count() {
  local want="$1" file="$2" got
  comp "$file" chrome.workspace class >/dev/null 2>&1 || return 1
  got="$(comp "$file" chrome state.chrome.attention 2>/dev/null || echo 0)"
  if [[ "$want" == 0 ]]; then
    [[ "$got" == 0 ]] && ! comp "$file" chrome.workspace.count class >/dev/null 2>&1
  else
    [[ "$got" == "$want" && "$(comp "$file" chrome.workspace.count label 2>/dev/null || echo нет)" == "$want" ]]
  fi
}

# Перезапуск владельца основного профиля: app quit, ожидание выхода и open -n; PID — в owner_pid.
restart_owner() {
  local dir="$1"
  mkdir -p "$dir"
  quit_owner "$profile" "$dir" "$owner_pid"
  owner_pid=""
  launch_owner "$profile" "$dir" || fatal "$item: владелец не поднят снова: $WHY"
  owner_pid="$OWNER_PID"
}

# --- подготовка ---

# Основной профиль штатным CLI: владелец, воркспейс пунктов (активный) с проектом alpha и открытой областью a-main,
# второй воркспейс с проектом attn причины внимания.
setup_main() {
  local dir="$run/preconditions/setup"
  mkdir -p "$dir"
  log "== подготовка основного профиля"
  new_profile
  profile="$NEW_PROFILE"
  conf="$profile/config"
  file="$conf/settings.toml"
  launch_normal "$profile" "$dir"
  owner_pid="$OWNER_PID"
  roots="$(mktemp -d /tmp/shellio-e2e-project.XXXXXX)" || fatal "подготовка: каталог проектов не создан"
  profiles+=("$roots")
  core_cmd "$profile" "$dir/ws" workspace new "e2e-settings-w-$$" --all || fatal "подготовка: $WHY"
  ws="$(jv "$dir/ws.stdout" ok.value.workspace)" || fatal "подготовка: нет id воркспейса: $(oneline "$dir/ws.stdout")"
  core_cmd "$profile" "$dir/ws2" workspace new "e2e-settings-v-$$" --all || fatal "подготовка: $WHY"
  ws2="$(jv "$dir/ws2.stdout" ok.value.workspace)" || fatal "подготовка: нет id воркспейса: $(oneline "$dir/ws2.stdout")"
  core_cmd "$profile" "$dir/ws-focus" workspace focus --target "$ws" --all || fatal "подготовка: $WHY"
  mkdir -p "$roots/alpha" "$roots/attn"
  core_cmd "$profile" "$dir/project-alpha" project add "$roots/alpha" --title alpha --workspace "$ws" ||
    fatal "подготовка: $WHY"
  P_A="$(jv "$dir/project-alpha.stdout" ok.value.project)" || fatal "подготовка: нет id проекта alpha"
  core_cmd "$profile" "$dir/project-attn" project add "$roots/attn" --title attn --workspace "$ws2" ||
    fatal "подготовка: $WHY"
  P_ATTN="$(jv "$dir/project-attn.stdout" ok.value.project)" || fatal "подготовка: нет id проекта attn"
  ctl "$profile" "$dir/bench" --json --timeout "$CTL_TIMEOUT_MS" workbench new --target "$P_A" a-main --workspace "$ws" ||
    fatal "подготовка: workbench new: $(oneline "$dir/bench.stdout") $(oneline "$dir/bench.stderr")"
  A1="$(jv "$dir/bench.stdout" ok.value.workbench)" || fatal "подготовка: нет id рабочей области"
  core_cmd "$profile" "$dir/open" workbench open --target "$A1" --workspace "$ws" || fatal "подготовка: $WHY"
  ui_read "$profile" "$dir/window" window || fatal "подготовка: ui.window не прочитан"
  window_ok "$dir/window.stdout" || fatal "подготовка: $WHY"
}

# --- пункты ---

# Профиль без каталога конфигурации, Cmd-Alt-t из окна: каталог 0700 и файл 0600 созданы, выбор записан.
item_write_creates() {
  local item=write-creates dir="$run/write-creates" mode
  failures=()
  log "== $item"
  [[ ! -e "$conf" ]] || fatal "условие пункта: у нового профиля уже есть $conf"
  ui_read "$profile" "$dir/start" window || fatal "$item: ui.window не прочитан"
  choice_is system "$dir/start.stdout" || fatal "условие пункта: выбор по умолчанию не system: $(window_text "$dir/start.stdout")"
  if ! press "$dir" cycle ui.appearance.cycle "$K_T" command option; then
    failures+=("$WHY")
  else
    [[ "$OUTCOME" == ok ]] || failures+=("Cmd-Alt-t отказал: $OUTCOME")
    window_now "$dir/after" light off "Cmd-Alt-t"
  fi
  if [[ -d "$conf" ]]; then
    mode="$(stat -f %Lp "$conf")"
    [[ "$mode" == 700 ]] || failures+=("каталог конфигурации с правами $mode, а не 700")
  else
    failures+=("каталог конфигурации не создан")
  fi
  if [[ -f "$file" ]]; then
    mode="$(stat -f %Lp "$file")"
    [[ "$mode" == 600 ]] || failures+=("settings.toml с правами $mode, а не 600")
    cp "$file" "$dir/settings.toml"
    grep -qx 'theme = "light"' "$file" || failures+=("в settings.toml нет theme = \"light\": $(oneline "$file")")
  else
    failures+=("settings.toml не создан")
  fi
  if conf_list "$dir/conf"; then
    [[ "$(setting "$dir/conf.stdout" appearance.theme)" == light && "$(source_of "$dir/conf.stdout" appearance.theme)" == file ]] ||
      failures+=("config list: $(conf_text "$dir/conf.stdout"), источник theme $(source_of "$dir/conf.stdout" appearance.theme)")
  else
    failures+=("$WHY")
  fi
  conclude "$item" "профиль без $conf: Cmd-Alt-t — одна запись ui.appearance.cycle от key, выбор light сразу после квитанции; каталог 0700 и settings.toml 0600 созданы с theme = \"light\", config list — light из file"
}

# Выбор оформления из меню, кнопки заголовка, Cmd-Alt-t и CLI, затем перезапуск: последний выбор с первого чтения
# окна; повтор действующего значения файл не трогает.
item_persist_appearance() {
  local item=persist-appearance dir="$run/persist-appearance" sig version
  failures=()
  log "== $item"
  if menu_pick "$dir" menu dark; then
    [[ "$OUTCOME" == ok ]] || failures+=("меню: отказ $OUTCOME")
    window_now "$dir/menu-window" dark off "меню «Тёмное»"
    grep -qx 'theme = "dark"' "$file" || failures+=("после меню в файле нет theme = \"dark\"")
  else
    failures+=("$WHY")
  fi
  if button_cycle "$dir" button dark; then
    [[ "$OUTCOME" == ok ]] || failures+=("кнопка: отказ $OUTCOME")
    window_now "$dir/button-window" system off "кнопка заголовка"
    grep -qx 'theme = "system"' "$file" || failures+=("после кнопки в файле нет theme = \"system\"")
  else
    failures+=("$WHY")
  fi
  if press "$dir" key ui.appearance.cycle "$K_T" command option; then
    [[ "$OUTCOME" == ok ]] || failures+=("Cmd-Alt-t: отказ $OUTCOME")
    window_now "$dir/key-window" light off "Cmd-Alt-t"
    grep -qx 'theme = "light"' "$file" || failures+=("после Cmd-Alt-t в файле нет theme = \"light\"")
  else
    failures+=("$WHY")
  fi
  if ui_cmd "$profile" "$dir/cli" ui appearance dark; then
    window_now "$dir/cli-window" dark off "ui appearance dark"
    grep -qx 'theme = "dark"' "$file" || failures+=("после CLI в файле нет theme = \"dark\"")
  else
    failures+=("CLI: $WHY")
  fi
  sig="$(file_sig "$file")"
  conf_list "$dir/same-before" || fatal "$item: $WHY"
  version="$(version_of "$dir/same-before.stdout")"
  ui_cmd "$profile" "$dir/same-cli" ui appearance dark || failures+=("повтор CLI: $WHY")
  if menu_pick "$dir" same-menu dark; then
    [[ "$OUTCOME" == ok ]] || failures+=("повтор меню: отказ $OUTCOME")
  else
    failures+=("повтор меню: $WHY")
  fi
  [[ "$(file_sig "$file")" == "$sig" ]] || failures+=("повтор действующего dark тронул файл: $sig → $(file_sig "$file")")
  if conf_list "$dir/same-after"; then
    [[ "$(version_of "$dir/same-after.stdout")" == "$version" ]] ||
      failures+=("повтор действующего dark сменил версию: $version → $(version_of "$dir/same-after.stdout")")
  else
    failures+=("$WHY")
  fi
  restart_owner "$dir/restart"
  if ui_read "$profile" "$dir/first" window; then
    [[ "$(jv "$dir/first.stdout" ok.ui.window.appearance_choice 2>/dev/null || echo ?)" == dark &&
      "$(jv "$dir/first.stdout" ok.ui.window.lightness.value 2>/dev/null || echo ?)" == dark ]] ||
      failures+=("первое чтение окна после перезапуска: $(window_text "$dir/first.stdout")")
  else
    failures+=("ui.window после перезапуска не прочитан")
  fi
  if conf_list "$dir/restart-conf"; then
    [[ "$(setting "$dir/restart-conf.stdout" appearance.theme)" == dark && "$(source_of "$dir/restart-conf.stdout" appearance.theme)" == file ]] ||
      failures+=("config list после перезапуска: $(conf_text "$dir/restart-conf.stdout")")
  else
    failures+=("$WHY")
  fi
  conclude "$item" "«Вид → Оформление → Тёмное» — запись ui.appearance.dark от menu, кнопка «Оформление: тёмное» — ui.appearance.cycle от button (system), Cmd-Alt-t — от key (light), ui appearance dark; каждый выбор сразу в ui.window и в settings.toml; повтор dark из CLI и меню — файл (inode, время, байты) и версия прежние; после перезапуска первое чтение ui.window — выбор и светлота dark, config list — dark из file"
}

# Правка appearance.theme и workspaces.cross_attention руками: окно и config list следуют файлу без перезапуска.
item_hot_reload() {
  local item=hot-reload dir="$run/hot-reload"
  failures=()
  log "== $item"
  put_file "$dir/light" "$file" $'[appearance]\ntheme = "light"\n\n[workspaces]\ncross_attention = true\n'
  wait_conf "$dir/light-conf" "light и true" values_are light true || failures+=("первая правка: $WHY")
  wait_window "$dir/light-window" "выбор light и внимание" window_is light on || failures+=("первая правка: $WHY")
  put_file "$dir/dark" "$file" $'[appearance]\ntheme = "dark"\n\n[workspaces]\ncross_attention = false\n'
  wait_conf "$dir/dark-conf" "dark и false" values_are dark false || failures+=("вторая правка: $WHY")
  wait_window "$dir/dark-window" "выбор dark без внимания" window_is dark off || failures+=("вторая правка: $WHY")
  conclude "$item" "settings.toml руками (временный файл и mv): theme light и cross_attention true, затем dark и false — config list и ui.window (выбор, внимание) следуют каждой правке без перезапуска за $WATCH_MS мс"
}

# settings.toml — ссылка на файл вне каталога конфигурации: правка цели руками, config set, замена ссылки.
item_symlink_file() {
  local item=symlink-file dir="$run/symlink-file" one="$roots/linked/one.toml" two="$roots/linked/two.toml"
  failures=()
  log "== $item"
  put_file "$dir/one" "$one" $'[appearance]\ntheme = "light"\n\n[workspaces]\ncross_attention = false\n'
  put_link "$one"
  wait_conf "$dir/link-conf" "light по ссылке" values_are light false || failures+=("ссылка: $WHY")
  wait_window "$dir/link-window" "выбор light" choice_is light || failures+=("ссылка: $WHY")
  put_file "$dir/one-dark" "$one" $'[appearance]\ntheme = "dark"\n\n[workspaces]\ncross_attention = false\n'
  wait_conf "$dir/target-conf" "dark после правки цели" values_are dark false || failures+=("правка цели: $WHY")
  wait_window "$dir/target-window" "выбор dark" choice_is dark || failures+=("правка цели: $WHY")
  conf_cmd "$dir/set" set appearance.theme light
  if [[ $CODE -ne 0 ]]; then
    failures+=("config set appearance.theme light: код $CODE: $(oneline "$dir/set.stdout") $(oneline "$dir/set.stderr")")
  else
    [[ "$(setting "$dir/set.stdout" appearance.theme)" == light ]] || failures+=("ответ config set: $(conf_text "$dir/set.stdout")")
    window_now "$dir/set-window" light off "config set по ссылке"
  fi
  [[ -L "$file" && "$(readlink "$file")" == "$one" ]] ||
    failures+=("после записи settings.toml не ссылка на $one: $(ls -l "$file" 2>&1)")
  grep -qx 'theme = "light"' "$one" || failures+=("запись не дошла до цели: $(oneline "$one")")
  put_file "$dir/two" "$two" $'[appearance]\ntheme = "system"\n\n[workspaces]\ncross_attention = true\n'
  put_link "$two"
  wait_conf "$dir/swap-conf" "system и true по новой ссылке" values_are system true || failures+=("замена ссылки: $WHY")
  wait_window "$dir/swap-window" "выбор system и внимание" window_is system on || failures+=("замена ссылки: $WHY")
  reset_file "$dir" dark false
  conclude "$item" "settings.toml — ссылка на $one вне каталога конфигурации: окно взяло light цели, правка цели руками — dark; config set appearance.theme light записал цель, ссылка осталась ссылкой; замена ссылки на $two — system и внимание подхвачены"
}

# Нечитаемый TOML поверх исправного файла: значения и версия прежние, находка новая, сообщение строки статуса уходит
# после исправления.
item_bad_file() {
  local item=bad-file dir="$run/bad-file" version
  failures=()
  log "== $item"
  conf_list "$dir/before" || fatal "$item: $WHY"
  values_diags dark false - "$dir/before.stdout" || fatal "условие пункта: $(conf_text "$dir/before.stdout")"
  version="$(version_of "$dir/before.stdout")"
  put_file "$dir/broken" "$file" $'[appearance\ntheme = "light"\n'
  if wait_conf "$dir/broken-conf" "находка unreadable со строкой" diags_like "unreadable:[0-9]*"; then
    values_are dark false "$dir/broken-conf.stdout" || failures+=("значения сменились: $(conf_text "$dir/broken-conf.stdout")")
    [[ "$(version_of "$dir/broken-conf.stdout")" == "$version" ]] ||
      failures+=("версия $version сменилась на $(version_of "$dir/broken-conf.stdout")")
  else
    failures+=("$WHY")
  fi
  wait_window "$dir/broken-window" "выбор dark" choice_is dark || failures+=("оформление: $WHY")
  wait_ui "$dir/broken-note" "сообщение «${NOTE_UNREADABLE}…${NOTE_KEPT}»" note_is "$NOTE_UNREADABLE" "$NOTE_KEPT" ||
    failures+=("строка статуса: $WHY ($(note_text "$dir/broken-note.stdout"))")
  put_file "$dir/fixed" "$file" $'[appearance]\ntheme = "light"\n\n[workspaces]\ncross_attention = false\n'
  wait_conf "$dir/fixed-conf" "light без находок" values_diags light false - || failures+=("исправление: $WHY")
  wait_ui "$dir/fixed-note" "сообщение settings.toml ушло" note_not "settings.toml" ||
    failures+=("после исправления: $WHY ($(note_text "$dir/fixed-note.stdout"))")
  conclude "$item" "нечитаемый TOML поверх dark и false: config list — значения и версия $version прежние, одна находка $(diags "$dir/broken-conf.stdout"), оформление dark, строка статуса «$(note_text "$dir/broken-note.stdout")»; исправленный файл — light, находок нет, сообщение ушло"
}

# theme = "sepia" рядом с верным cross_attention: оформление прежнее, внимание применено, находка называет строку.
item_bad_value() {
  local item=bad-value dir="$run/bad-value"
  failures=()
  log "== $item"
  put_file "$dir/sepia" "$file" $'[appearance]\ntheme = "sepia"\n\n[workspaces]\ncross_attention = true\n'
  wait_conf "$dir/conf" "light, true и находка bad_value:2" values_diags light true bad_value:2 || failures+=("$WHY")
  wait_window "$dir/window" "выбор light и внимание" window_is light on || failures+=("$WHY")
  wait_ui "$dir/note" "сообщение «settings.toml, строка 2: …${NOTE_SKIPPED}»" note_is "settings.toml, строка 2: " "$NOTE_SKIPPED" ||
    failures+=("строка статуса: $WHY ($(note_text "$dir/note.stdout"))")
  reset_file "$dir" dark false
  conclude "$item" "theme = \"sepia\" и cross_attention = true: config list — theme прежний light, cross_attention true, одна находка bad_value строки 2; окно light с вниманием; строка статуса «$(note_text "$dir/note.stdout")»"
}

# Неизвестные ключ и таблица: находка на каждую, после config set оба остались в файле.
item_unknown_key() {
  local item=unknown-key dir="$run/unknown-key" text want
  failures=()
  log "== $item"
  text=$'[appearance]\ntheme = "dark"\ncolour = "red"\n\n[sepia]\nshade = 1\n\n[workspaces]\ncross_attention = false\n'
  want="${text/theme = \"dark\"/theme = \"light\"}"
  put_file "$dir/file" "$file" "$text"
  wait_conf "$dir/conf" "находки unknown_key:3 и unknown_table:5" values_diags dark false "unknown_key:3 unknown_table:5" ||
    failures+=("$WHY")
  conf_cmd "$dir/set" set appearance.theme light
  if [[ $CODE -ne 0 ]]; then
    failures+=("config set: код $CODE: $(oneline "$dir/set.stdout") $(oneline "$dir/set.stderr")")
  else
    values_diags light false "unknown_key:3 unknown_table:5" "$dir/set.stdout" ||
      failures+=("ответ config set: $(conf_text "$dir/set.stdout")")
  fi
  cp "$file" "$dir/after.toml"
  printf '%s' "$want" >"$dir/want.toml"
  cmp -s "$dir/after.toml" "$dir/want.toml" ||
    failures+=("файл после config set не совпал с ожиданием: $(changed_lines "$dir/want.toml" "$dir/after.toml" | tr '\n' '|')")
  reset_file "$dir" dark false
  conclude "$item" "colour в [appearance] и таблица [sepia]: находки unknown_key строки 3 и unknown_table строки 5; config set appearance.theme light изменил только строку theme, colour и [sepia] на месте, находки те же"
}

# Файл с комментариями и своим порядком: config set и выбор оформления из окна меняют только свою строку.
item_write_keeps_file() {
  local item=write-keeps-file dir="$run/write-keeps-file"
  failures=()
  log "== $item"
  put_file "$dir/file" "$file" $'# мои настройки\n[workspaces]\ncross_attention   = false  # внимание\n\n# оформление\n[appearance]\ntheme = "dark"   # тема\n'
  conf_cmd "$dir/reload" reload
  [[ $CODE -eq 0 ]] && values_diags dark false - "$dir/reload.stdout" ||
    fatal "условие пункта: config reload: код $CODE, $(conf_text "$dir/reload.stdout")"
  cp "$file" "$dir/0.toml"
  conf_cmd "$dir/set" set workspaces.cross_attention true
  [[ $CODE -eq 0 ]] || failures+=("config set: код $CODE: $(oneline "$dir/set.stdout") $(oneline "$dir/set.stderr")")
  cp "$file" "$dir/1.toml"
  only_line "$dir/0.toml" "$dir/1.toml" 3 '^cross_attention\s*=\s*true\s*# внимание$' "config set"
  if press "$dir" key ui.appearance.cycle "$K_T" command option; then
    [[ "$OUTCOME" == ok ]] || failures+=("Cmd-Alt-t: отказ $OUTCOME")
    window_now "$dir/window" system on "Cmd-Alt-t"
  else
    failures+=("$WHY")
  fi
  cp "$file" "$dir/2.toml"
  only_line "$dir/1.toml" "$dir/2.toml" 7 '^theme\s*=\s*"system"\s*# тема$' "Cmd-Alt-t"
  reset_file "$dir" dark false
  conclude "$item" "файл с комментариями, [workspaces] перед [appearance] и своими пробелами: config set workspaces.cross_attention true изменил только строку 3 («$(sed -n 3p "$dir/1.toml")»), Cmd-Alt-t из окна — только строку 7 («$(sed -n 7p "$dir/2.toml")»)"
}

# Отказ записи: нечитаемый файл и ссылка в никуда, выбор оформления из окна и config set.
item_write_refused() {
  local item=write-refused dir="$run/write-refused" sig missing="$roots/nowhere/missing.toml"
  failures=()
  log "== $item"
  reset_file "$dir" system false
  put_file "$dir/broken" "$file" $'[appearance\ntheme = "dark"\n'
  wait_conf "$dir/broken-conf" "находка unreadable со строкой" diags_like "unreadable:[0-9]*" || fatal "условие пункта: $WHY"
  wait_ui "$dir/broken-note" "сообщение «${NOTE_UNREADABLE}…»" note_is "$NOTE_UNREADABLE" "$NOTE_KEPT" ||
    fatal "условие пункта: $WHY"
  sig="$(file_sig "$file")"
  if press "$dir" unreadable-key ui.appearance.cycle "$K_T" command option; then
    wait_ui "$dir/unreadable-note" "сообщение «${NOTE_REFUSED}…»" note_is "$NOTE_REFUSED" "" ||
      failures+=("нечитаемый, строка статуса: $WHY ($(note_text "$dir/unreadable-note.stdout"))")
    window_now "$dir/unreadable-window" system off "нечитаемый, Cmd-Alt-t"
  else
    failures+=("нечитаемый: $WHY")
  fi
  conf_cmd "$dir/unreadable-set" set appearance.theme dark
  [[ $CODE -ne 0 && "$(error_code "$dir/unreadable-set.stdout")" == settings_unreadable ]] ||
    failures+=("нечитаемый, config set: код $CODE, отказ $(error_code "$dir/unreadable-set.stdout")")
  [[ "$(file_sig "$file")" == "$sig" ]] || failures+=("нечитаемый файл изменён: $sig → $(file_sig "$file")")
  rm -f "$file"
  put_link "$missing"
  conf_cmd "$dir/dangling-reload" reload
  wait_conf "$dir/dangling-conf" "находка unreadable ссылки в никуда без строки" diags_like "unreadable:-" || fatal "условие пункта: $WHY"
  wait_ui "$dir/dangling-note" "сообщение «${NOTE_UNREADABLE}…»" note_is "$NOTE_UNREADABLE" "$NOTE_KEPT" ||
    fatal "условие пункта: $WHY ($(note_text "$dir/dangling-note.stdout"))"
  if press "$dir" dangling-key ui.appearance.cycle "$K_T" command option; then
    wait_ui "$dir/dangling-refused" "сообщение «${NOTE_REFUSED}…»" note_is "$NOTE_REFUSED" "" ||
      failures+=("ссылка в никуда, строка статуса: $WHY ($(note_text "$dir/dangling-refused.stdout"))")
    window_now "$dir/dangling-window" system off "ссылка в никуда, Cmd-Alt-t"
  else
    failures+=("ссылка в никуда: $WHY")
  fi
  conf_cmd "$dir/dangling-set" set appearance.theme dark
  [[ $CODE -ne 0 && "$(error_code "$dir/dangling-set.stdout")" == settings_write_failed ]] ||
    failures+=("ссылка в никуда, config set: код $CODE, отказ $(error_code "$dir/dangling-set.stdout")")
  [[ ! -e "$missing" && ! -e "$roots/nowhere" ]] || failures+=("по ссылке в никуда создан $(ls -ld "$roots/nowhere" "$missing" 2>&1 | tr '\n' ' ')")
  [[ -L "$file" && "$(readlink "$file")" == "$missing" ]] || failures+=("ссылка в никуда заменена: $(ls -l "$file" 2>&1)")
  reset_file "$dir" dark false
  conclude "$item" "нечитаемый файл: Cmd-Alt-t — строка статуса «$(note_text "$dir/unreadable-note.stdout")», оформление system, config set — settings_unreadable, файл прежний (inode, время, байты); ссылка в никуда: Cmd-Alt-t — «$(note_text "$dir/dangling-refused.stdout")», config set — settings_write_failed, цель не создана, ссылка осталась"
}

# config set workspaces.cross_attention true, причина во втором воркспейсе, перезапуск, правка файла руками.
item_cross_attention() {
  local item=cross-attention dir="$run/cross-attention" code=0
  failures=()
  log "== $item"
  causes_put "$dir" causes "[{\"id\":\"$ATTN_CAUSE\",\"kind\":\"agent_waiting\",\"project\":\"$P_ATTN\",\"title\":\"Агент attn ждёт ответа\"}]"
  wait_ui "$dir/off" "кнопка воркспейса без числа при выключенной настройке" btn_count 0 || fatal "условие пункта: $WHY"
  conf_cmd "$dir/set" set workspaces.cross_attention true
  if [[ $CODE -ne 0 ]]; then
    failures+=("config set: код $CODE: $(oneline "$dir/set.stdout")")
  else
    window_now "$dir/set-window" dark on "config set"
  fi
  wait_ui "$dir/on" "число 1 на кнопке воркспейса" btn_count 1 || failures+=("до перезапуска: $WHY")
  restart_owner "$dir/restart"
  if ui_read "$profile" "$dir/first" window; then
    attn_is on "$dir/first.stdout" || failures+=("первое чтение окна после перезапуска: $(window_text "$dir/first.stdout")")
  else
    failures+=("ui.window после перезапуска не прочитан")
  fi
  ctl "$profile" "$dir/causes" --json --timeout "$CTL_TIMEOUT_MS" causes || true
  if ! grep -q "$ATTN_CAUSE" "$dir/causes.stdout"; then
    log "$item: причина $ATTN_CAUSE не пережила перезапуск, ставлю её снова"
    causes_put "$dir" causes-again "[{\"id\":\"$ATTN_CAUSE\",\"kind\":\"agent_waiting\",\"project\":\"$P_ATTN\",\"title\":\"Агент attn ждёт ответа\"}]"
  fi
  wait_ui "$dir/restarted" "число 1 на кнопке после перезапуска" btn_count 1 || failures+=("после перезапуска: $WHY")
  put_file "$dir/off" "$file" $'[appearance]\ntheme = "dark"\n\n[workspaces]\ncross_attention = false\n'
  wait_window "$dir/file-window" "внимание выключено файлом" attn_is off || failures+=("правка файла: $WHY")
  wait_ui "$dir/file-off" "кнопка без числа после правки файла" btn_count 0 || failures+=("правка файла: $WHY")
  ctl "$profile" "$dir/prefs" --json --timeout "$CTL_TIMEOUT_MS" ui prefs cross-attention on || code=$?
  [[ $code -ne 0 ]] && grep -q "неизвестный вызов" "$dir/prefs.stderr" ||
    failures+=("ui prefs: код $code, $(oneline "$dir/prefs.stderr")")
  causes_put "$dir" reset "[]"
  conclude "$item" "config set workspaces.cross_attention true при agent_waiting проекта attn второго воркспейса: ui.window с вниманием сразу после ответа, число 1 на кнопке воркспейса; после перезапуска внимание включено с первого чтения окна, число 1 на кнопке; правка файла руками (false) — внимание ушло из ui.window, число с кнопки; shellioctl ui prefs — «неизвестный вызов»"
}

# Кадры подписки config list --follow в файле: число кадров с полем settings; «?» — не прочитан.
follow_frames() {
  /usr/bin/perl -MJSON::PP -ne 'my $v = eval { JSON::PP->new->utf8->decode($_) } or next; $n++ if $v->{settings};
    END { print $n // 0, "\n" }' "$1" 2>/dev/null || echo "?"
}
# Есть кадр подписки с версией и значением theme: follow_has <файл> <версия> <theme>.
follow_has() {
  /usr/bin/perl -MJSON::PP -ne 'BEGIN { ($ver, $theme) = splice @ARGV, 1, 2 }
    my $v = eval { JSON::PP->new->utf8->decode($_) } or next; my $s = $v->{settings} or next;
    my ($t) = grep { $_->{key} eq "appearance.theme" } @{ $s->{values} };
    $hit = 1 if $s->{version} == $ver && $t && $t->{value} eq $theme;
    END { exit($hit ? 0 : 1) }' "$1" "$2" "$3" 2>/dev/null
}
# Опрос файла подписки до истинности проверки с крайним сроком FOLLOW_MS; иначе WHY.
wait_follow() {
  local what="$1" deadline
  shift
  WHY=""
  deadline=$(($(now_ms) + FOLLOW_MS))
  until "$@"; do
    if (($(now_ms) >= deadline)); then
      WHY="за $FOLLOW_MS мс подписка не отдала: $what"
      return 1
    fi
    sleep "$POLL"
  done
}
follow_count_at_least() {
  local got
  got="$(follow_frames "$1")"
  [[ "$got" =~ ^[0-9]+$ ]] && ((got >= $2))
}

# config list, get, set, reload и list --follow при закрытом окне; неизвестный параметр и значение не того вида —
# invalid_argument.
item_config_cli() {
  local item=config-cli dir="$run/config-cli" follow_pid version text code
  failures=()
  log "== $item"
  ui_cmd "$profile" "$dir/close" window close || fatal "условие пункта: window close: $WHY"
  wait_window "$dir/closed" "окно скрыто" window_hidden || fatal "условие пункта: $WHY"
  code=0
  ctl "$profile" "$dir/list-text" --timeout "$CTL_TIMEOUT_MS" config list || code=$?
  text="$(cat "$dir/list-text.stdout" 2>/dev/null || true)"
  [[ $code -eq 0 && "$text" == "настройки версия "*", параметров 2, диагностика 0"* &&
    "$text" == *"  appearance.theme = dark  [file]"* && "$text" == *"  workspaces.cross_attention = false  [file]"* ]] ||
    failures+=("config list: код $code, «$(oneline "$dir/list-text.stdout")»")
  code=0
  ctl "$profile" "$dir/get-theme" --timeout "$CTL_TIMEOUT_MS" config get appearance.theme || code=$?
  [[ $code -eq 0 && "$(cat "$dir/get-theme.stdout")" == dark ]] ||
    failures+=("config get appearance.theme: код $code, «$(oneline "$dir/get-theme.stdout")»")
  code=0
  ctl "$profile" "$dir/get-attn" --timeout "$CTL_TIMEOUT_MS" config get workspaces.cross_attention || code=$?
  [[ $code -eq 0 && "$(cat "$dir/get-attn.stdout")" == false ]] ||
    failures+=("config get workspaces.cross_attention: код $code, «$(oneline "$dir/get-attn.stdout")»")
  conf_list "$dir/start" || fatal "$item: $WHY"
  version="$(version_of "$dir/start.stdout")"
  env -u SHELLIO_SOCKET "SHELLIO_STATE_DIR=$profile" "$ctl_bin" --json config list --follow \
    >"$dir/follow.stdout" 2>"$dir/follow.stderr" &
  follow_pid=$!
  bg_jobs+=("$follow_pid")
  wait_follow "первый кадр" follow_count_at_least "$dir/follow.stdout" 1 || failures+=("подписка: $WHY")
  follow_has "$dir/follow.stdout" "$version" dark || failures+=("первый кадр подписки не версия $version с dark: $(oneline "$dir/follow.stdout")")
  conf_cmd "$dir/set" set appearance.theme light
  if [[ $CODE -ne 0 ]]; then
    failures+=("config set: код $CODE: $(oneline "$dir/set.stdout")")
  else
    [[ "$(setting "$dir/set.stdout" appearance.theme)" == light ]] || failures+=("ответ config set: $(conf_text "$dir/set.stdout")")
    wait_follow "кадр версии $(version_of "$dir/set.stdout") с light" follow_has "$dir/follow.stdout" \
      "$(version_of "$dir/set.stdout")" light || failures+=("подписка после config set: $WHY: $(oneline "$dir/follow.stdout")")
  fi
  grep -qx 'theme = "light"' "$file" || failures+=("config set не записал файл: $(oneline "$file")")
  kill -TERM "$follow_pid" 2>/dev/null || true
  wait "$follow_pid" 2>/dev/null || true
  put_file "$dir/hand" "$file" $'[appearance]\ntheme = "system"\n\n[workspaces]\ncross_attention = false\n'
  conf_cmd "$dir/reload" reload
  [[ $CODE -eq 0 && "$(setting "$dir/reload.stdout" appearance.theme)" == system ]] ||
    failures+=("config reload: код $CODE, $(conf_text "$dir/reload.stdout")")
  conf_cmd "$dir/get-unknown" get nobody.knows
  [[ $CODE -ne 0 && "$(error_code "$dir/get-unknown.stdout")" == invalid_argument ]] ||
    failures+=("config get nobody.knows: код $CODE, отказ $(error_code "$dir/get-unknown.stdout")")
  conf_cmd "$dir/set-unknown" set nobody.knows sepia
  [[ $CODE -ne 0 && "$(error_code "$dir/set-unknown.stdout")" == invalid_argument ]] ||
    failures+=("config set nobody.knows: код $CODE, отказ $(error_code "$dir/set-unknown.stdout")")
  conf_cmd "$dir/set-sepia" set appearance.theme sepia
  [[ $CODE -ne 0 && "$(error_code "$dir/set-sepia.stdout")" == invalid_argument ]] ||
    failures+=("config set appearance.theme sepia: код $CODE, отказ $(error_code "$dir/set-sepia.stdout")")
  conf_cmd "$dir/set-kind" set workspaces.cross_attention dark
  [[ $CODE -ne 0 && "$(error_code "$dir/set-kind.stdout")" == invalid_argument ]] ||
    failures+=("config set workspaces.cross_attention dark: код $CODE, отказ $(error_code "$dir/set-kind.stdout")")
  grep -qx 'theme = "system"' "$file" || failures+=("отказ тронул файл: $(oneline "$file")")
  wait_window "$dir/still-closed" "окно скрыто до конца пункта" window_hidden || failures+=("$WHY")
  conclude "$item" "окно скрыто: config list — версия, оба параметра из file, без находок; config get — dark и false; config list --follow — кадр версии $version, после config set appearance.theme light — кадр с light; config reload применил правку руками (system); config get и set неизвестного параметра, sepia и dark для cross_attention — invalid_argument, файл прежний"
}

prepare
preconditions
setup_main
item_write_creates
item_persist_appearance
item_hot_reload
item_symlink_file
item_bad_file
item_bad_value
item_unknown_key
item_write_keeps_file
item_write_refused
item_cross_attention
item_config_cli
if [[ -n "$owner_pid" ]]; then
  mkdir -p "$run/cleanup"
  quit_owner "$profile" "$run/cleanup" "$owner_pid"
  owner_pid=""
fi
for i in "${!ITEMS[@]}"; do
  if ((STAGE[i] > DONE_STAGE)) && [[ "${STATUS[i]}" == not_run && "${REASON[i]}" == "$NOT_REACHED" ]]; then
    record "${ITEMS[i]}" not_run "пункт этапа ${STAGE[i]} плана settings-panel"
  fi
done
completed=1
