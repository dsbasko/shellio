#!/usr/bin/env bash
# Сценарий make e2e «настройки» (P1.8): поведенческие пункты матриц приёмки планов settings-panel и keymap-editor на
# подписанном бандле и временных профилях.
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
# Пункты панели «Настройки» (этап 4) идут после cross-attention и до config-cli: home-refusal первым, пока у второго
# воркспейса нет открытой области, затем open, open-again (создаёт область a-feat и область b-main второго
# воркспейса), open-section, general, general-follows, appearance, filter и restore (перезапуск владельца), за ним
# zones (этап 5): панель в центре шире и уже 620 точек, под заглушкой ниже min_size, в правой, левой и нижней зонах;
# геометрию части судит query.layout, представление — видимость колонок в ui.inspect. За ними, тоже до config-cli, —
# пункты записи keymap.toml плана keymap-editor (этап 2): keymap bind и keymap unbind через CLI. Каждый начинает и
# кончает без keymap.toml с таблицей по умолчанию (keymap reload); правку руками применяет keymap reload, ответ записи
# приходит после применения таблицы окном, поэтому клавиши идут сразу за ним. Результат судят ответ записи,
# query.keymap, байты keymap.toml, ui.receipts, query.layout, подсказка which-key ui.overlay и эквивалент пункта меню
# по AX; «прежняя клавиша не действует» — ход из мёртвой и живой клавиш с одной квитанцией и одним переключением зоны. Клавиши
# панели — коды клавиш System Events, текст фильтра набирается keystroke латиницей, кириллический запрос ставит
# ui filter. Намерение строки на Enter своей квитанции не пишет: его исход читается опросом ui.inspect, panel get,
# layout get и config list. Состояние панели судят panel get (раздел, область, строка) и ui.inspect (видимые строки,
# курсор, подписи, переключатели, радио-кнопки).
#
# За пунктами записи keymap.toml, тоже до config-cli, — пункты раздела «Клавиши» плана keymap-editor (этап 4):
# keys-list, keys-search, keys-follows-file, keys-zones и unbind. Каждый начинает и кончает без keymap.toml, с
# панелью в центре и разделом «Общие» без запроса поля. Раздел с запросом открывает settings.cursor из CLI; строки
# списка, плашки, «Не назначено», поле и баннер судит ui.inspect, полный состав — обход страницами Ctrl-d против
# таблицы целей KEYS_ROWS и плашек по query.keymap.
#
# За ними, тоже до config-cli, — пункты записи сочетания плана keymap-editor (этап 5): record, record-edit,
# record-capture, record-refusals и record-late. Sheet записи открывает r на строке раздела, аккорды получает слой
# захвата без квитанций: свидетель каждого — запись sheet в ui.overlay, сохранение — уход sheet, баннер раздела и
# query.keymap. «Очистить запись» нажимается AXPress по ключу сверки. Системные Cmd-Space, Ctrl-Space и Cmd-Tab в
# sheet не нажимаются: их перехватывает macOS. record-capture закрывает окно и выходит Cmd-w и Cmd-q, record —
# перезапускает владельца; record-late держит запись службы, подменяя keymap.toml на FIFO.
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
K_SPACE=49
K_COMMA=43
K_J=38
K_K=40
K_L=37
K_H=4
K_W=13
K_Q=12
K_ENTER=36
K_ESC=53
K_SLASH=44
K_Z=6
K_Y=16
K_B=11
K_N=45
K_X=7
K_U=32
K_G=5
K_ZERO=29
K_ONE=18
K_BACKSLASH=42
K_I=34
K_D=2
K_DELETE=51
K_R=15
K_F=3
K_C=8
K_V=9
K_E=14
K_A=0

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
# Панель «Настройки»: меню, отказы, строки и пустая выдача.
APP_MENU="shellio"
SETTINGS_ITEM="Настройки…"
OPEN_PANEL_MENU="Открыть панель"
SETTINGS_TITLE="Настройки"
NO_WORKBENCH="Рабочая область не открыта"
RIGHT_EMPTY="Правая зона пуста"
ZONE_SHOWN="Показана"
ZONE_HIDDEN="Скрыта"
NAV_BUTTON="Навигация"
NOTHING_FOUND="Ничего не найдено"
RESET_FILTER="Сбросить фильтр"
APPEARANCE_TITLE="Оформление"
GENERAL_ROWS="workbench zone-left zone-right zone-bottom cross keys"
# Заглушка «Развернуть» места панели ниже min_size манифеста settings.
SETTINGS_TIGHT="$SETTINGS_TITLE: здесь тесно"
SETTINGS_MIN_W=300
SETTINGS_MIN_H=200
# Ширина тела центра и низа, с которой разделы и содержимое стоят рядом (plugins/settings/src/model.rs).
COLUMNS_FROM=620
# Раздел «Клавиши» (план keymap-editor, этап 4): текст строки без привязок, отказ снятия аккорда выхода и строки
# списка по порядку общей таблицы целей (apps/shellio/src/targets.rs, TABLE) с открытиями панелей по порядку
# реестра (apps/shellio/src/plugins.rs): id строки — действие, с args — через пробел их компактный JSON.
NOT_BOUND="Не назначено"
EXIT_REFUSAL="Аккорд выхода нельзя оставить без клавиши."
UNBOUND_NOTE="снята."
# Запись сочетания (план keymap-editor, этап 5): отказы проверок записи (crates/shellio-keymap/src/editor.rs,
# Refusal::message), хвост баннера «Сохранено» и кнопка «Очистить запись» тела sheet записи по ключу сверки.
REC_EMPTY="Нажмите сочетание или последовательность клавиш."
REC_OVERFLOW="Последовательность длиннее четырёх клавиш. Сократите её."
REC_RESERVED="Сочетание занято системой или переключением режима. Запишите другое."
REC_PANEL="Первую клавишу используют панели или режим ввода. Начните с сочетания с модификатором или Space."
REC_EXIT="Аккорд выхода — одно сочетание с Cmd или Ctrl."
SAVED_TAIL="Привязка уже действует."
REC_CLEAR_CK="sheet.body.content.record.action.2"
REC_CLEAR="Очистить запись"
KEYS_ROWS=(palette.open hints.open cmdline.open panel.filter history.back history.forward mode.toggle mode.input
  mode.navigation panel.open.terminal panel.open.navigator panel.open.projects panel.open.demo-list
  panel.open.demo-native panel.open.settings workbench.new workbench.switcher panel.focus.left panel.move.left
  panel.focus.down panel.move.down panel.focus.up panel.move.up panel.focus.right panel.move.right
  'layout.split {"axis":"row"}' 'layout.split {"axis":"stack"}' panel.move_part.next panel.move_part.prev panel.close
  layout.only layout.equal layout.wider layout.narrower layout.grow layout.shrink layout.zoom tab.prev tab.next
  list.down list.up list.top list.bottom list.page_down list.page_up list.collapse list.expand list.activate
  layout.toggle.navigator layout.toggle.bottom layout.toggle.side layout.toggle.plate layout.toggle.right
  ui.appearance.cycle ui.appearance.system ui.appearance.light ui.appearance.dark app.quit window.close
  workspace.popover projects.manage project.add_form project.picker notifications.open)

# Окно обычного режима (план P1.4, «Матрица приёмки»).
WINDOW_W=1180
WINDOW_H=720

# Пункты матрицы по порядку плана и этап плана settings-panel, который доводит пункт и делает его обязательным.
ITEMS=(persist-appearance hot-reload symlink-file bad-file bad-value unknown-key write-keeps-file write-creates
  write-refused config-cli cross-attention open open-again open-section home-refusal general general-follows
  appearance filter restore zones bind-cli-menu bind-cli-leader bind-slot bind-conflict-cli bind-shared-exit
  bind-resurrect bind-own-prefix bind-foreign unbind-cli unbind-masked bind-keeps-file bind-unreadable bind-stale
  bind-default keys-list keys-search keys-follows-file keys-zones unbind record record-edit record-capture
  record-refusals record-late conflict exit-chord flow-13)
STAGE=(2 2 2 2 2 2 2 2 2 2 2 4 4 4 4 4 4 4 4 4 5 2 2 2 2 2 2 2 2 2 2 2 2 2 2 4 4 4 4 4 5 5 5 5 5 5 5 5)
# Этап, до которого сценарий доведён: пункты более поздних этапов не судятся.
DONE_STAGE=5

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
kfile=""
# Значения клавиш и чтений пунктов.
BEFORE=""
LAST=""
OUTCOME=""
KREV=""
ATTN_CAUSE="e2e-settings-attention"
# Панель «Настройки» и области пунктов этапа 4: a-feat воркспейса пунктов и b-main второго воркспейса.
SP=""
A2=""
B1=""
NAV=""
FOCUS=""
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
    WHY="$name: квитанция «${got}», ожидалась «$action от ${source}»"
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
      WHY="$name: за $MIRROR_MS мс System Events не отдал пункт «$VIEW_MENU → $APPEARANCE_MENU → ${title}»: $(oneline "$dir/$name.find.stderr")"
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
  kfile="$conf/keymap.toml"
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

# --- панель «Настройки» ---

# Позиция слова в списке через пробел; -1 — слова нет.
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

# Набор текста по раскладке процессу на переднем плане: type_text <каталог> <текст латиницей>.
type_text() {
  to_front "$1" || return 1
  printf '%s keystroke %s\n' "$(now_ms)" "$2" >>"$1/keys.log"
  osascript -e "tell application \"System Events\" to keystroke \"$2\"" >>"$1/keys.log" 2>&1
}

# Пункт меню окна владельца по пути названий от строки меню: AX_MENU_JS <режим> <pid> <название>…; режим find только
# находит пункт, press нажимает его один раз, enabled печатает доступность, mark — знак отметки.
AX_MENU_JS='function run(argv) {
  const [mode, pid, ...path] = argv;
  const p = Application("System Events").processes.whose({unixId: Number(pid)})[0];
  let item = p.menuBars[0].menuBarItems.byName(path[0]);
  for (let i = 1; i < path.length; i++) item = item.menus[0].menuItems.byName(path[i]);
  if (item.name() !== path[path.length - 1]) throw new Error("нет пункта «" + path.join(" → ") + "»");
  if (mode === "press") { item.click(); return "pressed"; }
  if (mode === "enabled") return String(item.enabled());
  if (mode === "mark") {
    let mark = "";
    try { mark = item.attributes.byName("AXMenuItemMarkChar").value() || ""; } catch (e) { mark = ""; }
    return mark === "" ? "-" : mark;
  }
  return "found";
}'

# Пункт меню по пути: menu_ax <каталог> <имя> <режим> <название>…; вывод — <каталог>/<имя>.stdout. Сразу после
# запуска System Events отдаёт меню без пунктов, поэтому пункт сначала опрашивается чтением. Иначе WHY.
menu_ax() {
  local dir="$1" name="$2" mode="$3" deadline
  shift 3
  WHY=""
  to_front "$dir" || return 1
  deadline=$(($(now_ms) + MIRROR_MS))
  until osascript -l JavaScript -e "$AX_MENU_JS" find "$owner_pid" "$@" >"$dir/$name.find.stdout" \
    2>"$dir/$name.find.stderr"; do
    if (($(now_ms) >= deadline)); then
      WHY="$name: за $MIRROR_MS мс System Events не отдал пункт «$(printf '%s → ' "$@")»: $(oneline "$dir/$name.find.stderr")"
      return 1
    fi
    sleep "$POLL"
  done
  [[ "$mode" != press ]] || printf '%s AXPress «%s»\n' "$(now_ms)" "$*" >>"$dir/keys.log"
  osascript -l JavaScript -e "$AX_MENU_JS" "$mode" "$owner_pid" "$@" >"$dir/$name.stdout" 2>"$dir/$name.stderr" || {
    WHY="$name: пункт «$*» ($mode): $(oneline "$dir/$name.stderr")"
    return 1
  }
}

# Пункт меню и его квитанция panel.open от menu: menu_open <каталог> <имя> <название>…; иначе WHY.
menu_open() {
  local dir="$1" name="$2"
  shift 2
  receipts_last "$dir/$name.before" || return 1
  BEFORE="$LAST"
  menu_ax "$dir" "$name.press" press "$@" || return 1
  receipt_is "$dir" "$name" panel.open menu
}

# Сочетание из двух клавиш и его квитанция: chord <каталог> <имя> <действие> <код1> <модификатор1|-> <код2>. Первая
# клавиша сочетания (лидер, Ctrl-w) квитанции не пишет. Иначе WHY.
chord() {
  local dir="$1" name="$2" action="$3" first="$4" mod="$5" second="$6"
  WHY=""
  to_front "$dir" || return 1
  receipts_last "$dir/$name.before" || return 1
  BEFORE="$LAST"
  if [[ "$mod" == - ]]; then
    key "$dir/keys.log" "$first" || {
      WHY="первая клавиша $name не отправлена"
      return 1
    }
  else
    key "$dir/keys.log" "$first" "$mod" || {
      WHY="первая клавиша $name не отправлена"
      return 1
    }
  fi
  key "$dir/keys.log" "$second" || {
    WHY="вторая клавиша $name не отправлена"
    return 1
  }
  receipt_is "$dir" "$name" "$action" key
}

# Квитанция открытия, которую прочитал receipt_is: open_receipt <каталог> <имя> <исход>; панель — в SP_GOT,
# расхождение — в failures с меткой.
SP_GOT=""
open_receipt() {
  local file="$1/$2.receipts.stdout" want="$3" label="$4" got
  SP_GOT="$(rc "$file" 0 panel)"
  got="$(rc "$file" 0 plugin) $(rc "$file" 0 outcome) $OUTCOME"
  [[ "$got" == "settings $want ok" && "$SP_GOT" != нет ]] ||
    failures+=("$label: квитанция «плагин, исход, отказ» — «${got}», панель $SP_GOT, ожидалось «settings $want ok»")
}

# Новых квитанций после BEFORE ровно want: once <каталог> <имя> <want> <метка>; расхождение — в failures.
once() {
  local got
  if receipts_get "$1/$2.count" "$BEFORE"; then
    got="$(jv "$1/$2.count.stdout" 'ok.ui.receipts.receipts[#]' || echo ?)"
    [[ "$got" == "$3" ]] || failures+=("$4: квитанций после $BEFORE — $got, ожидалось $3: $(oneline "$1/$2.count.stdout")")
  else
    failures+=("$4: ui.receipts не прочитан")
  fi
}

# Проверки ui.inspect панели настроек (последний аргумент — файл чтения). Узел панели: panel_at <панель> <зона>
# — видима в зоне и с фокусом; panel_hidden <панель> — узла нет или он скрыт.
panel_at() {
  [[ "$(comp "$3" "layout.panel.$1" visible 2>/dev/null || echo нет)" == true &&
    "$(comp "$3" "layout.panel.$1" state.panel.zone 2>/dev/null || echo нет)" == "$2" &&
    "$(comp "$3" "layout.panel.$1" state.panel.focused 2>/dev/null || echo нет)" == true ]]
}
panel_seen() {
  [[ "$(comp "$2" "layout.panel.$1" visible 2>/dev/null || echo нет)" == true ]]
}
panel_hidden() {
  jv "$2" ok.ui.inspect.generation >/dev/null 2>&1 || jv "$2" ok.ui.inspect.components >/dev/null 2>&1 || return 1
  [[ "$(comp "$2" "layout.panel.$1" visible 2>/dev/null || echo нет)" != true ]]
}
# Ни одной видимой панели плагина settings.
no_settings() {
  /usr/bin/perl -MJSON::PP -e 'local $/; my $v = eval { JSON::PP->new->utf8->decode(<STDIN>) } or exit 2;
    my $c = $v->{ok}{ui}{inspect}{components} or exit 2;
    for (@$c) { exit 1 if ($_->{state}{panel}{plugin} // "") eq "settings" && $_->{visible} }
    exit 0' <"$1"
}
home_shown() {
  [[ "$(comp "$1" home.catalog visible 2>/dev/null || echo нет)" == true ]]
}
# Видимые строки списка панели настроек через пробел: list_ids <sections|content> <файл>.
list_ids() {
  /usr/bin/perl -MJSON::PP -e 'my ($id) = @ARGV; local $/; my $v = eval { JSON::PP->new->utf8->decode(<STDIN>) } or exit 1;
    for my $c (@{ $v->{ok}{ui}{inspect}{components} // [] }) {
      next unless $c->{id} eq $id;
      print join(" ", map { $_->{id} } @{ $c->{state}{virtual_list}{visible} // [] }), "\n";
      exit 0;
    }
    exit 1' "layout.panel.$SP.$1" <"$2" 2>/dev/null || echo нет
}
list_sel() {
  comp "$2" "layout.panel.$SP.$1" state.virtual_list.selected 2>/dev/null || echo нет
}
ids_are() {
  [[ "$(list_ids "$1" "$3")" == "$2" ]]
}
sel_is() {
  [[ "$(list_sel "$1" "$3")" == "$2" ]]
}
# Строка зоны: подпись и переключатель — zone_row <строка> <Показана|Скрыта> <файл>.
zone_row() {
  local want=false
  [[ "$2" != "$ZONE_SHOWN" ]] || want=true
  [[ "$(comp "$3" "layout.panel.$SP.content.row.$1.sub" label 2>/dev/null || echo нет)" == "$2" &&
    "$(comp "$3" "layout.panel.$SP.content.row.$1.toggle" selected 2>/dev/null || echo нет)" == "$want" ]]
}
zone_text() {
  printf '%s, переключатель %s' "$(comp "$2" "layout.panel.$SP.content.row.$1.sub" label 2>/dev/null || echo нет)" \
    "$(comp "$2" "layout.panel.$SP.content.row.$1.toggle" selected 2>/dev/null || echo нет)"
}
toggle_is() {
  [[ "$(comp "$3" "layout.panel.$SP.content.row.$1.toggle" selected 2>/dev/null || echo нет)" == "$2" ]]
}
# Радио-кнопка выбрана только у строки темы: radio_only <тема> <файл>.
radio_only() {
  local t want
  for t in system light dark; do
    want=false
    [[ "$t" != "$1" ]] || want=true
    [[ "$(comp "$2" "layout.panel.$SP.content.row.$t.radio" selected 2>/dev/null || echo нет)" == "$want" ]] || return 1
  done
}
radio_text() {
  local t out=""
  for t in system light dark; do
    out="${out:+$out, }$t $(comp "$1" "layout.panel.$SP.content.row.$t.radio" selected 2>/dev/null || echo нет)"
  done
  printf '%s' "$out"
}
# Пустая выдача содержимого: «Ничего не найдено» и кнопка «Сбросить фильтр».
empty_shown() {
  [[ "$(comp "$1" "layout.panel.$SP.content.empty" visible 2>/dev/null || echo нет)" == true &&
    "$(comp "$1" "layout.panel.$SP.content.empty.block.title" label 2>/dev/null || echo нет)" == "$NOTHING_FOUND" &&
    "$(comp "$1" "layout.panel.$SP.content.empty.block.action.1" label 2>/dev/null || echo нет)" == "$RESET_FILTER" ]]
}
all_rows() {
  [[ "$(list_ids content "$1")" == "$GENERAL_ROWS" ]] &&
    [[ "$(comp "$1" "layout.panel.$SP.content.empty" visible 2>/dev/null || echo false)" != true ]]
}
mode_is() {
  [[ "$(jv "$2" ok.ui.mode.mode 2>/dev/null || echo ?)" == "$1" ]]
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

# Опрос чтения до истинности проверки: wait_read <prefix> <что ждём> <вызов shellioctl в кавычках> <проверка>
# [аргумент…]; файл чтения добавляется последним аргументом проверки. Иначе WHY.
wait_read() {
  local prefix="$1" what="$2" call="$3" deadline
  shift 3
  WHY=""
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    # shellcheck disable=SC2086
    if ctl "$profile" "$prefix" --json --timeout "$CTL_TIMEOUT_MS" $call && "$@" "$prefix.stdout"; then
      return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс shellioctl $call не показал: $what: $(oneline "$prefix.stdout")"
      return 1
    fi
    sleep "$POLL"
  done
}
# Данные панели настроек (panel get): data_is <раздел> <область> <строка|-> <файл>; «-» — строку не судить.
data_is() {
  local d="ok.value.data"
  [[ "$(jv "$4" "$d.section" 2>/dev/null || echo нет)" == "$1" && "$(jv "$4" "$d.area" 2>/dev/null || echo нет)" == "$2" ]] &&
    [[ "$3" == - || "$(jv "$4" "$d.row" 2>/dev/null || echo нет)" == "$3" ]]
}
data_text() {
  printf 'раздел %s, область %s, строка %s, область окна %s' "$(jv "$1" ok.value.data.section 2>/dev/null || echo нет)" \
    "$(jv "$1" ok.value.data.area 2>/dev/null || echo нет)" "$(jv "$1" ok.value.data.row 2>/dev/null || echo нет)" \
    "$(jv "$1" ok.value.panel.workbench 2>/dev/null || echo нет)"
}
wait_data() {
  wait_read "$1" "данные панели: $2 $3 $4" "panel get $SP --all" data_is "$2" "$3" "$4"
}
bench_is() {
  [[ "$(jv "$2" ok.value.panel.workbench 2>/dev/null || echo нет)" == "$1" ]]
}
# Скрытие зоны в layout get: hidden_is <navigator|right|bottom> <true|false> <файл>.
hidden_is() {
  [[ "$(jv "$3" "ok.value.layout.hidden.$1" 2>/dev/null || echo нет)" == "$2" ]]
}
overlay_owner() {
  [[ "$(jv "$2" ok.ui.overlay.popover.owner 2>/dev/null || echo нет)" == "$1" ]]
}
no_popover() {
  jv "$1" ok.ui.overlay >/dev/null 2>&1 || return 1
  [[ "$(jv "$1" ok.ui.overlay.popover 2>/dev/null || echo null)" == null ]]
}
# Режим и панель фокуса ui.mode: в MODE_PANEL, иначе WHY.
MODE_PANEL=""
mode_panel() {
  MODE_PANEL=""
  ctl "$profile" "$1" --json --timeout "$CTL_TIMEOUT_MS" ui mode get || {
    WHY="ui.mode не прочитан: $(oneline "$1.stderr")"
    return 1
  }
  MODE_PANEL="$(jv "$1.stdout" ok.ui.mode.panel 2>/dev/null || echo null)"
}

# Фокус на панели и режим навигации, владелец впереди: focus_panel <каталог> <имя> <панель>. Отказ — ошибка
# исполнения: клавиши пункта ушли бы не туда.
focus_panel() {
  local dir="$1" name="$2" panel="$3"
  core_cmd "$profile" "$dir/$name" panel focus "$panel" --all || fatal "$item: panel focus: $WHY"
  wait_read "$dir/$name-mode" "фокус у панели $panel в режиме navigation" "ui mode get" focus_on "$panel" ||
    fatal "$item: $WHY"
  front_ok "$owner_pid" "$dir" || fatal "$item: $WHY"
}
focus_on() {
  [[ "$(jv "$2" ok.ui.mode.panel 2>/dev/null || echo нет)" == "$1" && "$(jv "$2" ok.ui.mode.mode 2>/dev/null || echo нет)" == navigation ]]
}
# Навигатор показанной области: id — в NAV, фокус на нём.
nav_focus() {
  ctl "$profile" "$1/nav-layout" --json --timeout "$CTL_TIMEOUT_MS" layout get --all ||
    fatal "$item: query.layout не прочитан: $(oneline "$1/nav-layout.stdout")"
  NAV="$(jv "$1/nav-layout.stdout" ok.value.layout.navigator 2>/dev/null || echo null)"
  [[ "$NAV" != null && -n "$NAV" ]] || fatal "$item: в показанной области нет навигатора"
  focus_panel "$1" nav-focus "$NAV"
}

# Клавиша панели с квитанцией и ожиданием её исхода в ui.inspect: step_key <каталог> <имя> <действие> <код>
# <что ждём> <проверка> [аргумент…]. Квитанция list.* пишется до применения, поэтому исход опрашивается. Иначе WHY.
step_key() {
  local dir="$1" name="$2" action="$3" code="$4" what="$5"
  shift 5
  press "$dir" "$name" "$action" "$code" || return 1
  [[ "$OUTCOME" == ok ]] || {
    WHY="$name: отказ $OUTCOME"
    return 1
  }
  wait_ui "$dir/$name.after" "$what" "$@" || {
    WHY="$name: $WHY"
    return 1
  }
}

# Курсор списка панели на строку клавишами j и k: cursor_on <каталог> <sections|content> <строка> [строки]. Порядок
# строк — видимые строки ui.inspect или, если задан, список строк через пробел (низкий список видит не все). Иначе WHY.
cursor_on() {
  local dir="$1" list="$2" want="$3" fixed="${4:-}" step=0 ids sel i_sel i_want next
  ui_read "$profile" "$dir/cursor-$list-$want" inspect || {
    WHY="ui.inspect не прочитан"
    return 1
  }
  while :; do
    ids="${fixed:-$(list_ids "$list" "$dir/cursor-$list-$want.stdout")}"
    sel="$(list_sel "$list" "$dir/cursor-$list-$want.stdout")"
    [[ "$sel" != "$want" ]] || return 0
    i_sel="$(index_of "$ids" "$sel")"
    i_want="$(index_of "$ids" "$want")"
    ((i_want >= 0)) || {
      WHY="строки $want нет в списке $list: $ids"
      return 1
    }
    ((step < 8)) || {
      WHY="курсор $list не дошёл до $want за 8 клавиш: $sel"
      return 1
    }
    step=$((step + 1))
    if ((i_sel < 0)); then
      next="${ids%% *}"
      step_key "$dir" "cursor-$list-$want-$step" list.down "$K_J" "курсор $list на $next" sel_is "$list" "$next" || return 1
    elif ((i_sel < i_want)); then
      next="$(printf '%s\n' $ids | sed -n "$((i_sel + 2))p")"
      step_key "$dir" "cursor-$list-$want-$step" list.down "$K_J" "курсор $list на $next" sel_is "$list" "$next" || return 1
    else
      next="$(printf '%s\n' $ids | sed -n "${i_sel}p")"
      step_key "$dir" "cursor-$list-$want-$step" list.up "$K_K" "курсор $list на $next" sel_is "$list" "$next" || return 1
    fi
    cp "$dir/cursor-$list-$want-$step.after.stdout" "$dir/cursor-$list-$want.stdout"
  done
}

# Раздел панели в содержимом с клавиатуры: фокус, h к разделам, курсор на раздел, l. Иначе WHY.
to_section() {
  local dir="$1" section="$2"
  focus_panel "$dir" "focus-$section" "$SP"
  ctl "$profile" "$dir/data-$section" --json --timeout "$CTL_TIMEOUT_MS" panel get "$SP" --all || {
    WHY="panel get: $(oneline "$dir/data-$section.stdout")"
    return 1
  }
  if [[ "$(jv "$dir/data-$section.stdout" ok.value.data.area 2>/dev/null || echo нет)" == content ]]; then
    press "$dir" "back-$section" list.collapse "$K_H" || return 1
    wait_data "$dir/back-$section.data" "$(jv "$dir/data-$section.stdout" ok.value.data.section)" list - || return 1
  fi
  cursor_on "$dir" sections "$section" || return 1
  press "$dir" "open-$section" list.expand "$K_L" || return 1
  wait_data "$dir/open-$section.data" "$section" content -
}

# Тема окна, отметка меню «Вид → Оформление», подсказка кнопки заголовка и радио-кнопка совпадают: theme_agrees
# <каталог> <имя> <тема> <метка>; расхождение — в failures.
theme_agrees() {
  local dir="$1" name="$2" theme="$3" label="$4" t title mark help
  wait_window "$dir/$name-window" "выбор $theme" choice_is "$theme" || failures+=("$label: $WHY")
  wait_ui "$dir/$name-radio" "радио-кнопка $theme" radio_only "$theme" ||
    failures+=("$label: $WHY ($(radio_text "$dir/$name-radio.stdout"))")
  help="BUTTON_HELP_$theme"
  help="${!help}"
  [[ "$(comp "$dir/$name-radio.stdout" chrome.appearance help 2>/dev/null || echo нет)" == "$help" ]] ||
    failures+=("$label: подсказка кнопки заголовка «$(comp "$dir/$name-radio.stdout" chrome.appearance help 2>/dev/null || echo нет)», ожидалась «${help}»")
  for t in system light dark; do
    title="MENU_TITLE_$t"
    title="${!title}"
    if menu_ax "$dir" "$name-mark-$t" mark "$VIEW_MENU" "$APPEARANCE_MENU" "$title"; then
      mark="$(cat "$dir/$name-mark-$t.stdout")"
      if [[ "$t" == "$theme" ]]; then
        [[ "$mark" != - ]] || failures+=("$label: пункт «${title}» без отметки")
      else
        [[ "$mark" == - ]] || failures+=("$label: пункт «${title}» отмечен «${mark}»")
      fi
    else
      failures+=("$label: $WHY")
    fi
  done
}

# Cmd-, и Space , на главной второго воркспейса: панели нет, после каждого сочетания строка статуса — «Рабочая
# область не открыта», «Настройки…» и «Вид → Открыть панель → Настройки» недоступны.
item_home_refusal() {
  local item=home-refusal dir="$run/home-refusal" got
  failures=()
  log "== $item"
  core_cmd "$profile" "$dir/home" workspace focus --target "$ws2" --all || fatal "условие пункта: $WHY"
  wait_ui "$dir/home-shown" "главная второго воркспейса" home_shown || fatal "условие пункта: $WHY"
  if press "$dir" cmd panel.open "$K_COMMA" command; then
    got="$(rc "$dir/cmd.receipts.stdout" 0 plugin) $(rc "$dir/cmd.receipts.stdout" 0 panel)"
    [[ "$OUTCOME" != ok && "$got" == "settings нет" ]] ||
      failures+=("Cmd-,: отказ $OUTCOME, плагин и панель квитанции «${got}»")
    wait_ui "$dir/cmd-note" "«${NO_WORKBENCH}» в строке статуса" note_is "$NO_WORKBENCH" "" ||
      failures+=("Cmd-,: $WHY ($(note_text "$dir/cmd-note.stdout"))")
    no_settings "$dir/cmd-note.stdout" || failures+=("Cmd-,: на главной видна панель настроек")
  else
    failures+=("Cmd-,: $WHY")
  fi
  if chord "$dir" leader panel.open "$K_SPACE" - "$K_COMMA"; then
    got="$(rc "$dir/leader.receipts.stdout" 0 plugin) $(rc "$dir/leader.receipts.stdout" 0 panel)"
    [[ "$OUTCOME" != ok && "$got" == "settings нет" ]] ||
      failures+=("Space ,: отказ $OUTCOME, плагин и панель квитанции «${got}»")
    wait_ui "$dir/leader-note" "«${NO_WORKBENCH}» в строке статуса" note_is "$NO_WORKBENCH" "" ||
      failures+=("Space ,: $WHY ($(note_text "$dir/leader-note.stdout"))")
    no_settings "$dir/leader-note.stdout" || failures+=("Space ,: на главной видна панель настроек")
  else
    failures+=("Space ,: $WHY")
  fi
  if menu_ax "$dir" app-item enabled "$APP_MENU" "$SETTINGS_ITEM"; then
    [[ "$(cat "$dir/app-item.stdout")" == false ]] || failures+=("«$APP_MENU → ${SETTINGS_ITEM}» доступен на главной")
  else
    failures+=("$WHY")
  fi
  if menu_ax "$dir" view-item enabled "$VIEW_MENU" "$OPEN_PANEL_MENU" "$SETTINGS_TITLE"; then
    [[ "$(cat "$dir/view-item.stdout")" == false ]] ||
      failures+=("«$VIEW_MENU → $OPEN_PANEL_MENU → ${SETTINGS_TITLE}» доступен на главной")
  else
    failures+=("$WHY")
  fi
  core_cmd "$profile" "$dir/back" workspace focus --target "$ws" --all || fatal "$item: $WHY"
  wait_read "$dir/back-layout" "область a-main воркспейса пунктов" "layout get --all" bench_of "$A1" ||
    fatal "$item: $WHY"
  conclude "$item" "главная второго воркспейса: Cmd-, и Space , — по квитанции panel.open settings от key с отказом и без панели, после каждого в строке статуса «${NO_WORKBENCH}» (сообщение держится, поэтому второе сочетание судит прежде всего его квитанция с отказом), панели настроек нет; «$APP_MENU → ${SETTINGS_ITEM}» и «$VIEW_MENU → $OPEN_PANEL_MENU → ${SETTINGS_TITLE}» недоступны"
}
bench_of() {
  [[ "$(jv "$2" ok.value.workbench 2>/dev/null || echo нет)" == "$1" ]]
}

# Закрыть панель из CLI и дождаться, что её нет в окне. Отказ — ошибка исполнения.
close_panel() {
  core_cmd "$profile" "$1/close-$2" panel close "$2" --all || fatal "$item: panel close: $WHY"
  wait_ui "$1/closed-$2" "панели $2 нет" panel_hidden "$2" || fatal "$item: $WHY"
}

# Space , из навигатора, Cmd-, из поля фильтра навигатора, «shellio → Настройки…» и panel open settings --all: панель
# в центре одним действием, по одной квитанции своего источника, у CLI — PanelId без квитанции.
item_open() {
  local item=open dir="$run/open" got
  failures=()
  log "== $item"
  nav_focus "$dir"
  if chord "$dir" leader panel.open "$K_SPACE" - "$K_COMMA"; then
    open_receipt "$dir" leader created "Space ,"
    wait_ui "$dir/leader-panel" "панель $SP_GOT в центре с фокусом" panel_at "$SP_GOT" center || failures+=("Space ,: $WHY")
    once "$dir" leader 1 "Space ,"
    [[ "$SP_GOT" == нет ]] || close_panel "$dir" "$SP_GOT"
  else
    failures+=("Space ,: $WHY")
  fi
  nav_focus "$dir"
  ui_cmd "$profile" "$dir/nav-filter" ui filter || fatal "условие пункта: ui filter: $WHY"
  wait_read "$dir/nav-input" "режим input в поле фильтра навигатора" "ui mode get" mode_is input || fatal "условие пункта: $WHY"
  if press "$dir" cmd panel.open "$K_COMMA" command; then
    open_receipt "$dir" cmd created "Cmd-, из поля ввода"
    wait_ui "$dir/cmd-panel" "панель $SP_GOT в центре с фокусом" panel_at "$SP_GOT" center ||
      failures+=("Cmd-, из поля ввода: $WHY")
    once "$dir" cmd 1 "Cmd-, из поля ввода"
    [[ "$SP_GOT" == нет ]] || close_panel "$dir" "$SP_GOT"
  else
    failures+=("Cmd-, из поля ввода: $WHY")
  fi
  if menu_open "$dir" menu "$APP_MENU" "$SETTINGS_ITEM"; then
    open_receipt "$dir" menu created "«$APP_MENU → ${SETTINGS_ITEM}»"
    wait_ui "$dir/menu-panel" "панель $SP_GOT в центре с фокусом" panel_at "$SP_GOT" center ||
      failures+=("«${SETTINGS_ITEM}»: $WHY")
    once "$dir" menu 1 "«${SETTINGS_ITEM}»"
    [[ "$SP_GOT" == нет ]] || close_panel "$dir" "$SP_GOT"
  else
    failures+=("«${SETTINGS_ITEM}»: $WHY")
  fi
  receipts_last "$dir/cli.before" || fatal "$item: $WHY"
  BEFORE="$LAST"
  core_cmd "$profile" "$dir/cli" panel open settings --all || fatal "$item: panel open settings: $WHY"
  SP="$(jv "$dir/cli.stdout" ok.value.panel 2>/dev/null || echo нет)"
  got="$(jv "$dir/cli.stdout" ok.value.outcome 2>/dev/null || echo нет)"
  [[ "$SP" != нет && "$got" == created ]] || failures+=("panel open settings: панель $SP, исход $got")
  [[ "$SP" != нет ]] || fatal "$item: panel open settings не назвал панель: $(oneline "$dir/cli.stdout")"
  wait_ui "$dir/cli-panel" "панель $SP в центре с фокусом" panel_at "$SP" center || failures+=("panel open settings: $WHY")
  once "$dir" cli 0 "panel open settings"
  conclude "$item" "Space , в навигаторе, Cmd-, в поле фильтра навигатора (режим input) и «$APP_MENU → ${SETTINGS_ITEM}» — каждое по одной квитанции panel.open settings created своего источника (key, key, menu), панель в центре с фокусом; panel open settings --all — created с PanelId $SP, новой квитанции нет"
}

# Повтор Cmd-, из области a-feat того же воркспейса и из b-main другого: тот же PanelId переезжает с разделом;
# Ctrl-w q возвращает фокус панели-источнику.
item_open_again() {
  local item=open-again dir="$run/open-again" src label bench
  failures=()
  log "== $item"
  ctl "$profile" "$dir/a2" --json --timeout "$CTL_TIMEOUT_MS" workbench new --target "$P_A" a-feat --workspace "$ws" ||
    fatal "условие пункта: workbench new: $(oneline "$dir/a2.stdout")"
  A2="$(jv "$dir/a2.stdout" ok.value.workbench)" || fatal "условие пункта: нет id области a-feat"
  ctl "$profile" "$dir/b1" --json --timeout "$CTL_TIMEOUT_MS" workbench new --target "$P_ATTN" b-main --workspace "$ws2" ||
    fatal "условие пункта: workbench new: $(oneline "$dir/b1.stdout")"
  B1="$(jv "$dir/b1.stdout" ok.value.workbench)" || fatal "условие пункта: нет id области b-main"
  core_cmd "$profile" "$dir/section" panel command "$SP" settings.section --args '{"id":"appearance"}' --all ||
    fatal "условие пункта: $WHY"
  wait_data "$dir/section-data" appearance content - || fatal "условие пункта: $WHY"
  for bench in "$A2" "$B1"; do
    if [[ "$bench" == "$A2" ]]; then
      label="a-feat"
      core_cmd "$profile" "$dir/open-$label" workbench open --target "$A2" --workspace "$ws" || fatal "$item: $WHY"
    else
      label="b-main"
      core_cmd "$profile" "$dir/ws2-$label" workspace focus --target "$ws2" --all || fatal "$item: $WHY"
      core_cmd "$profile" "$dir/open-$label" workbench open --target "$B1" --workspace "$ws2" || fatal "$item: $WHY"
    fi
    wait_read "$dir/shown-$label" "показана область $label" "layout get --all" bench_of "$bench" || fatal "$item: $WHY"
    mode_panel "$dir/src-$label" || fatal "$item: $WHY"
    src="$MODE_PANEL"
    if press "$dir" "cmd-$label" panel.open "$K_COMMA" command; then
      open_receipt "$dir" "cmd-$label" moved "Cmd-, из $label"
      [[ "$SP_GOT" == "$SP" && "$(rc "$dir/cmd-$label.receipts.stdout" 0 workbench)" == "$bench" ]] ||
        failures+=("Cmd-, из $label: панель $SP_GOT в $(rc "$dir/cmd-$label.receipts.stdout" 0 workbench), ожидалась $SP в $bench")
      wait_read "$dir/data-$label" "панель в $label на разделе «Оформление»" "panel get $SP --all" moved_to "$bench" ||
        failures+=("Cmd-, из $label: $WHY ($(data_text "$dir/data-$label.stdout"))")
      wait_ui "$dir/panel-$label" "панель $SP в центре с фокусом" panel_at "$SP" center || failures+=("Cmd-, из $label: $WHY")
    else
      failures+=("Cmd-, из $label: $WHY")
    fi
  done
  if chord "$dir" close panel.close "$K_W" control "$K_Q"; then
    [[ "$OUTCOME" == ok ]] || failures+=("Ctrl-w q: отказ $OUTCOME")
    wait_ui "$dir/closed" "панели $SP нет" panel_hidden "$SP" || failures+=("Ctrl-w q: $WHY")
    wait_read "$dir/focus-back" "фокус у панели-источника $src" "ui mode get" focus_on "$src" ||
      failures+=("Ctrl-w q: $WHY")
  else
    failures+=("Ctrl-w q: $WHY")
  fi
  core_cmd "$profile" "$dir/ws-back" workspace focus --target "$ws" --all || fatal "$item: $WHY"
  core_cmd "$profile" "$dir/a1-back" workbench open --target "$A1" --workspace "$ws" || fatal "$item: $WHY"
  wait_read "$dir/a1-shown" "показана область a-main" "layout get --all" bench_of "$A1" || fatal "$item: $WHY"
  conclude "$item" "панель на «Оформлении»: Cmd-, из a-feat — panel.open moved с тем же PanelId $SP в a-feat, из b-main второго воркспейса — moved в b-main; panel get — область вслед, раздел «Оформление» в содержимом; Ctrl-w q — panel.close от key, фокус у панели-источника $src"
}
moved_to() {
  bench_is "$1" "$2" && data_is appearance content - "$2"
}

# panel open settings --args '{"section":"appearance"}' --all на открытой панели: тот же PanelId, раздел «Оформление»
# в содержимом.
item_open_section() {
  local item=open-section dir="$run/open-section" got
  failures=()
  log "== $item"
  core_cmd "$profile" "$dir/open" panel open settings --all || fatal "условие пункта: $WHY"
  SP="$(jv "$dir/open.stdout" ok.value.panel 2>/dev/null || echo нет)"
  [[ "$SP" != нет ]] || fatal "условие пункта: panel open settings не назвал панель: $(oneline "$dir/open.stdout")"
  wait_data "$dir/opened" general list - || fatal "условие пункта: $WHY"
  if core_cmd "$profile" "$dir/section" panel open settings --args '{"section":"appearance"}' --all; then
    got="$(jv "$dir/section.stdout" ok.value.panel 2>/dev/null || echo нет) $(jv "$dir/section.stdout" ok.value.outcome 2>/dev/null || echo нет)"
    [[ "$got" == "$SP focused" ]] || failures+=("ответ panel open --args: «${got}», ожидалось «$SP focused»")
    wait_data "$dir/data" appearance content - || failures+=("$WHY ($(data_text "$dir/data.stdout"))")
    wait_ui "$dir/view" "содержимое «${APPEARANCE_TITLE}»" content_title "$APPEARANCE_TITLE" || failures+=("$WHY")
  else
    failures+=("panel open --args: $WHY")
  fi
  conclude "$item" "panel open settings --args '{\"section\":\"appearance\"}' --all на открытой панели ($SP, раздел «Общие» в списке) — тот же PanelId с исходом focused, panel get — раздел appearance в содержимом, строка контекста содержимого «${APPEARANCE_TITLE}»"
}
content_title() {
  [[ "$(comp "$2" "layout.panel.$SP.content.bar.title" label 2>/dev/null || echo нет)" == "$1" ]]
}

# Переключатель зоны с клавиатуры: Enter на строке и ожидание подписи и layout get вместе. zone_flip <каталог>
# <строка> <зона layout> <Показана|Скрыта> <hidden>; расхождение — в failures.
zone_flip() {
  local dir="$1" row="$2" zone="$3" want="$4" hidden="$5" name="$2-$4"
  if press "$dir" "$name" list.activate "$K_ENTER"; then
    wait_ui "$dir/$name.row" "строка $row — $want" zone_row "$row" "$want" ||
      failures+=("$row → $want: $WHY ($(zone_text "$row" "$dir/$name.row.stdout"))")
    wait_read "$dir/$name.layout" "hidden.$zone $hidden" "layout get --all" hidden_is "$zone" "$hidden" ||
      failures+=("$row → $want: $WHY")
  else
    failures+=("$row → $want: $WHY")
  fi
}
attn_set() {
  [[ "$(setting "$2" workspaces.cross_attention)" == "$1" ]]
}

# «Общие» с клавиатуры: три зоны скрываются и показываются вместе с подписью строки, пустая правая — прежний отказ,
# внимание записано в файл, строка «Рабочая область» открывает переключатель.
item_general() {
  local item=general dir="$run/general" term right flag
  failures=()
  log "== $item"
  core_cmd "$profile" "$dir/term" panel open terminal --workbench "$A1" --zone bottom --all || fatal "условие пункта: $WHY"
  term="$(jv "$dir/term.stdout" ok.value.panel 2>/dev/null || echo нет)"
  to_section "$dir" general || fatal "$item: $WHY"
  wait_ui "$dir/start" "зоны: левая и нижняя показаны, правая скрыта" all_of "zone_row zone-left $ZONE_SHOWN" \
    "zone_row zone-bottom $ZONE_SHOWN" "zone_row zone-right $ZONE_HIDDEN" || fatal "условие пункта: $WHY"
  cursor_on "$dir" content zone-left || fatal "$item: $WHY"
  zone_flip "$dir" zone-left navigator "$ZONE_HIDDEN" true
  zone_flip "$dir" zone-left navigator "$ZONE_SHOWN" false
  cursor_on "$dir" content zone-bottom || fatal "$item: $WHY"
  zone_flip "$dir" zone-bottom bottom "$ZONE_HIDDEN" true
  zone_flip "$dir" zone-bottom bottom "$ZONE_SHOWN" false
  cursor_on "$dir" content zone-right || fatal "$item: $WHY"
  if press "$dir" zone-right list.activate "$K_ENTER"; then
    wait_ui "$dir/right-note" "«${RIGHT_EMPTY}…» в строке статуса" note_is "$RIGHT_EMPTY" "" ||
      failures+=("пустая правая зона: $WHY ($(note_text "$dir/right-note.stdout"))")
    zone_row zone-right "$ZONE_HIDDEN" "$dir/right-note.stdout" ||
      failures+=("пустая правая зона: строка — $(zone_text zone-right "$dir/right-note.stdout")")
  else
    failures+=("пустая правая зона: $WHY")
  fi
  core_cmd "$profile" "$dir/term-right" panel open terminal --workbench "$A1" --zone right --all || fatal "условие пункта: $WHY"
  right="$(jv "$dir/term-right.stdout" ok.value.panel 2>/dev/null || echo нет)"
  focus_panel "$dir" focus-right "$SP"
  wait_ui "$dir/right-start" "правая зона с терминалом — $ZONE_SHOWN" zone_row zone-right "$ZONE_SHOWN" ||
    fatal "условие пункта: $WHY ($(zone_text zone-right "$dir/right-start.stdout"))"
  cursor_on "$dir" content zone-right || fatal "$item: $WHY"
  zone_flip "$dir" zone-right right "$ZONE_HIDDEN" true
  zone_flip "$dir" zone-right right "$ZONE_SHOWN" false
  [[ "$right" == нет ]] || close_panel "$dir" "$right"
  focus_panel "$dir" focus-back "$SP"
  cursor_on "$dir" content cross || fatal "$item: $WHY"
  for flag in true false; do
    if press "$dir" "cross-$flag" list.activate "$K_ENTER"; then
      wait_conf "$dir/cross-$flag.conf" "cross_attention $flag" attn_set "$flag" || failures+=("внимание $flag: $WHY")
      grep -qx "cross_attention = $flag" "$file" || failures+=("внимание $flag: в файле $(oneline "$file")")
      wait_ui "$dir/cross-$flag.row" "переключатель внимания $flag" toggle_is cross "$flag" || failures+=("внимание $flag: $WHY")
    else
      failures+=("внимание $flag: $WHY")
    fi
  done
  cursor_on "$dir" content workbench || fatal "$item: $WHY"
  if press "$dir" workbench list.activate "$K_ENTER"; then
    wait_read "$dir/switcher" "переключатель «Проект и рабочая область»" "ui overlay" overlay_owner switcher ||
      failures+=("строка «Рабочая область»: $WHY")
    to_front "$dir" || fatal "$item: $WHY"
    key "$dir/keys.log" "$K_ESC" || fatal "$item: Esc не отправлен"
    wait_read "$dir/switcher-closed" "переключатель закрыт" "ui overlay" no_popover || fatal "$item: $WHY"
  else
    failures+=("строка «Рабочая область»: $WHY")
  fi
  [[ "$term" == нет ]] || close_panel "$dir" "$term"
  conclude "$item" "Enter на «Левая зона», «Нижняя зона» и «Правая зона» (в нижней и правой — терминал) — подпись «${ZONE_HIDDEN}»/«${ZONE_SHOWN}» и переключатель вместе с hidden в layout get; пустая правая — «$(note_text "$dir/right-note.stdout")», строка прежняя; «Показывать внимание…» — cross_attention true и false в config list и в файле, переключатель вслед; «Рабочая область» — переключатель switcher, Esc закрыл"
}

# Строки зон следуют области панели: кнопка заголовка «Навигация», перенос панели в a-feat со скрытой левой зоной,
# скрытие строкой зоны самой панели (низ) и повторный показ на том же разделе и строке.
item_general_follows() {
  local item=general-follows dir="$run/general-follows" state
  failures=()
  log "== $item"
  to_section "$dir" general || fatal "$item: $WHY"
  for state in "$ZONE_HIDDEN" "$ZONE_SHOWN"; do
    receipts_last "$dir/button-$state.before" || fatal "$item: $WHY"
    BEFORE="$LAST"
    printf '%s AXPress «%s»\n' "$(now_ms)" "$NAV_BUTTON" >>"$dir/keys.log"
    if osascript -l JavaScript -e "$AX_BUTTON_JS" "$owner_pid" "$NAV_BUTTON" >"$dir/button-$state.press.stdout" \
      2>"$dir/button-$state.press.stderr" && receipt_is "$dir" "button-$state" layout.toggle.navigator button; then
      wait_ui "$dir/button-$state.row" "строка левой зоны — $state" zone_row zone-left "$state" ||
        failures+=("кнопка «${NAV_BUTTON}» → $state: $WHY ($(zone_text zone-left "$dir/button-$state.row.stdout"))")
    else
      failures+=("кнопка «${NAV_BUTTON}» → $state: ${WHY:-$(oneline "$dir/button-$state.press.stderr")}")
    fi
  done
  core_cmd "$profile" "$dir/a2-hide" layout hide navigator --workbench "$A2" --workspace "$ws" || fatal "условие пункта: $WHY"
  core_cmd "$profile" "$dir/a2-open" workbench open --target "$A2" --workspace "$ws" || fatal "условие пункта: $WHY"
  wait_read "$dir/a2-shown" "показана область a-feat" "layout get --all" bench_of "$A2" || fatal "условие пункта: $WHY"
  if press "$dir" move-a2 panel.open "$K_COMMA" command; then
    wait_ui "$dir/a2-row" "строка левой зоны a-feat — $ZONE_HIDDEN" zone_row zone-left "$ZONE_HIDDEN" ||
      failures+=("перенос в a-feat: $WHY ($(zone_text zone-left "$dir/a2-row.stdout"))")
    core_cmd "$profile" "$dir/a2-show" layout show navigator --workbench "$A2" --workspace "$ws" || fatal "$item: $WHY"
    wait_ui "$dir/a2-row-shown" "строка левой зоны a-feat — $ZONE_SHOWN" zone_row zone-left "$ZONE_SHOWN" ||
      failures+=("показ левой зоны a-feat: $WHY ($(zone_text zone-left "$dir/a2-row-shown.stdout"))")
  else
    failures+=("перенос в a-feat: $WHY")
  fi
  core_cmd "$profile" "$dir/a1-open" workbench open --target "$A1" --workspace "$ws" || fatal "$item: $WHY"
  wait_read "$dir/a1-shown" "показана область a-main" "layout get --all" bench_of "$A1" || fatal "$item: $WHY"
  press "$dir" move-a1 panel.open "$K_COMMA" command || fatal "$item: возврат панели в a-main: $WHY"
  wait_read "$dir/a1-data" "панель в a-main" "panel get $SP --all" bench_is "$A1" || fatal "$item: $WHY"
  core_cmd "$profile" "$dir/to-bottom" panel move "$SP" --zone bottom --workspace "$ws" || fatal "условие пункта: $WHY"
  wait_ui "$dir/at-bottom" "панель внизу" panel_seen "$SP" || fatal "условие пункта: $WHY"
  to_section "$dir" general || fatal "$item: $WHY"
  cursor_on "$dir" content zone-bottom || fatal "$item: $WHY"
  if press "$dir" own-zone list.activate "$K_ENTER"; then
    wait_read "$dir/own-hidden" "нижняя зона скрыта" "layout get --all" hidden_is bottom true || failures+=("зона панели: $WHY")
    wait_ui "$dir/own-gone" "панель скрыта вместе с зоной" panel_hidden "$SP" || failures+=("зона панели: $WHY")
    mode_panel "$dir/own-focus" || fatal "$item: $WHY"
    [[ "$MODE_PANEL" != "$SP" ]] || failures+=("зона панели: фокус остался у скрытой панели")
    core_cmd "$profile" "$dir/own-show" layout show bottom --workbench "$A1" --workspace "$ws" || fatal "$item: $WHY"
    wait_ui "$dir/own-back" "панель снова видна с курсором на «Нижняя зона»" all_of "panel_seen $SP" \
      "sel_is content zone-bottom" "sel_is sections general" || failures+=("повторный показ: $WHY")
    wait_data "$dir/own-data" general content zone-bottom || failures+=("повторный показ: $WHY ($(data_text "$dir/own-data.stdout"))")
  else
    failures+=("зона панели: $WHY")
  fi
  core_cmd "$profile" "$dir/to-center" panel move "$SP" --zone center --workspace "$ws" || fatal "$item: $WHY"
  wait_ui "$dir/at-center" "панель в центре" panel_seen "$SP" || fatal "$item: $WHY"
  conclude "$item" "кнопка «${NAV_BUTTON}» — layout.toggle.navigator от button, строка левой зоны «${ZONE_HIDDEN}», затем «${ZONE_SHOWN}»; Cmd-, из a-feat со скрытой левой зоной — строка «${ZONE_HIDDEN}», layout show в a-feat — «${ZONE_SHOWN}»; панель внизу, Enter на «Нижняя зона» — зона скрыта вместе с панелью, фокус ушёл, layout show bottom — панель на «Общих» с курсором на «Нижняя зона»"
}

# «Оформление» с клавиатуры: каждая из трёх строк и правка файла руками при открытом разделе; тема окна, отметка
# меню, подсказка кнопки заголовка и радио-кнопка совпадают.
item_appearance() {
  local item=appearance dir="$run/appearance" theme
  failures=()
  log "== $item"
  to_section "$dir" appearance || fatal "$item: $WHY"
  for theme in system light dark; do
    cursor_on "$dir" content "$theme" || fatal "$item: $WHY"
    if press "$dir" "pick-$theme" list.activate "$K_ENTER"; then
      [[ "$OUTCOME" == ok ]] || failures+=("Enter на $theme: отказ $OUTCOME")
      theme_agrees "$dir" "pick-$theme" "$theme" "Enter на $theme"
      grep -qx "theme = \"$theme\"" "$file" || failures+=("Enter на $theme: в файле $(oneline "$file")")
    else
      failures+=("Enter на $theme: $WHY")
    fi
  done
  put_file "$dir/hand" "$file" $'[appearance]\ntheme = "light"\n\n[workspaces]\ncross_attention = false\n'
  wait_conf "$dir/hand-conf" "light из файла" values_are light false || failures+=("правка файла: $WHY")
  theme_agrees "$dir" hand light "правка файла"
  reset_file "$dir" dark false
  conclude "$item" "Enter на «Системная тема», «Светлая тема», «Тёмная тема» и правка файла (light): ui.window, отметка «$VIEW_MENU → ${APPEARANCE_MENU}», подсказка кнопки заголовка, радио-кнопка строки и settings.toml совпадают каждый раз"
}

# / в списке разделов и в содержимом, пустая выдача и «Сбросить фильтр».
item_filter() {
  local item=filter dir="$run/filter"
  failures=()
  log "== $item"
  to_section "$dir" general || fatal "$item: $WHY"
  press "$dir" to-list list.collapse "$K_H" || fatal "$item: $WHY"
  wait_data "$dir/to-list.data" general list - || fatal "$item: $WHY"
  if press "$dir" slash-list panel.filter "$K_SLASH"; then
    wait_read "$dir/list-input" "режим input" "ui mode get" mode_is input || failures+=("/ в списке: $WHY")
    ui_cmd "$profile" "$dir/list-query" ui filter "Офор" || failures+=("ui filter Офор: $WHY")
    wait_ui "$dir/list-found" "разделы по «Офор» — appearance" ids_are sections appearance ||
      failures+=("/ в списке: $WHY ($(list_ids sections "$dir/list-found.stdout"))")
    to_front "$dir" || fatal "$item: $WHY"
    key "$dir/keys.log" "$K_ESC" || fatal "$item: Esc не отправлен"
    wait_ui "$dir/list-cleared" "все разделы после Esc" ids_are sections "general appearance keys" ||
      failures+=("Esc в списке: $WHY ($(list_ids sections "$dir/list-cleared.stdout"))")
    wait_read "$dir/list-mode" "режим navigation" "ui mode get" mode_is navigation || fatal "$item: $WHY"
  else
    failures+=("/ в списке: $WHY")
  fi
  cursor_on "$dir" sections general || fatal "$item: $WHY"
  press "$dir" to-content list.expand "$K_L" || fatal "$item: $WHY"
  wait_data "$dir/to-content.data" general content - || fatal "$item: $WHY"
  if press "$dir" slash-content panel.filter "$K_SLASH"; then
    wait_read "$dir/content-input" "режим input" "ui mode get" mode_is input || failures+=("/ в содержимом: $WHY")
    type_text "$dir" alpha || failures+=("набор alpha: $(tail -n 1 "$dir/keys.log")")
    wait_ui "$dir/content-found" "строки по «alpha» — workbench" ids_are content workbench ||
      failures+=("/ в содержимом: $WHY ($(list_ids content "$dir/content-found.stdout"))")
    type_text "$dir" zzz || failures+=("набор zzz: $(tail -n 1 "$dir/keys.log")")
    wait_ui "$dir/content-empty" "«${NOTHING_FOUND}» и «${RESET_FILTER}»" empty_shown || failures+=("пустая выдача: $WHY")
    printf '%s AXPress «%s»\n' "$(now_ms)" "$RESET_FILTER" >>"$dir/keys.log"
    if osascript -l JavaScript -e "$AX_BUTTON_JS" "$owner_pid" "$RESET_FILTER" >"$dir/reset.stdout" 2>"$dir/reset.stderr"; then
      wait_ui "$dir/content-reset" "все строки «Общих» после сброса" all_rows ||
        failures+=("«${RESET_FILTER}»: $WHY ($(list_ids content "$dir/content-reset.stdout"))")
    else
      failures+=("«${RESET_FILTER}» не нажат по AX: $(oneline "$dir/reset.stderr")")
    fi
    to_front "$dir" || fatal "$item: $WHY"
    key "$dir/keys.log" "$K_ESC" || fatal "$item: Esc не отправлен"
    wait_read "$dir/content-mode" "режим navigation" "ui mode get" mode_is navigation || fatal "$item: $WHY"
  else
    failures+=("/ в содержимом: $WHY")
  fi
  conclude "$item" "/ в списке — panel.filter от key, режим input, «Офор» (ui filter) — один раздел appearance, Esc — оба раздела; / в содержимом «Общих», «alpha» — строка workbench (подпись alpha / a-main), «alphazzz» — «${NOTHING_FOUND}» с «${RESET_FILTER}», AXPress «${RESET_FILTER}» — пять строк «Общих»"
}

# Раздел и курсор переживают перезапуск: «Оформление», строка «Светлая тема».
item_restore() {
  local item=restore dir="$run/restore"
  failures=()
  log "== $item"
  to_section "$dir" appearance || fatal "$item: $WHY"
  cursor_on "$dir" content light || fatal "$item: $WHY"
  wait_data "$dir/before" appearance content light || fatal "$item: $WHY"
  restart_owner "$dir/restart"
  wait_ui "$dir/after" "панель на «Оформлении» с курсором на «Светлая тема»" all_of "panel_seen $SP" \
    "sel_is sections appearance" "sel_is content light" ||
    failures+=("после перезапуска: $WHY (разделы $(list_sel sections "$dir/after.stdout"), содержимое $(list_sel content "$dir/after.stdout"))")
  wait_data "$dir/data" appearance content light || failures+=("после перезапуска: $WHY ($(data_text "$dir/data.stdout"))")
  conclude "$item" "панель $SP на «Оформлении» с курсором на «Светлая тема» (panel get — appearance, content, light); после перезапуска владельца ui.inspect — разделы на appearance, курсор содержимого на light, panel get прежний"
}

# Часть query.layout с активной вкладкой panel: «зона номер класс ширина высота stub» тела; развёрнутая панель —
# «zoom - класс ширина высота stub» кадра frames.zoomed; пусто — части нет.
part_of() {
  /usr/bin/perl -MJSON::PP -e 'my ($panel) = @ARGV; local $/;
    my $v = eval { JSON::PP->new->utf8->decode(<STDIN>)->{ok}{value} } or exit 1;
    my $row = sub { my ($p, $zone, $index) = @_; join(" ", $zone, $index, $p->{geometry}{size} // "?",
      $p->{body}{width} // "?", $p->{body}{height} // "?", $p->{stub} ? "true" : "false") };
    if (($v->{layout}{zoomed} // "") eq $panel && $v->{frames}{zoomed}) { print $row->($v->{frames}{zoomed}, "zoom", "-"), "\n"; exit 0 }
    my ($p) = grep { ($_->{active} // "") eq $panel } @{ $v->{frames}{parts} // [] };
    print $p ? $row->($p, $p->{zone}, $p->{index}) : "", "\n"' "$2" <"$1" 2>/dev/null
}

# Опрос query.layout области a-main до части панели SP в зоне при ревизии зеркала ui.window не меньше rev:
# wait_part <prefix> <зона|zoom> <rev>. Поля части — в P_ZONE, P_INDEX, P_SIZE, P_W, P_H, P_STUB, иначе WHY.
P_ZONE=""
P_INDEX=""
P_SIZE=""
P_W=""
P_H=""
P_STUB=""
wait_part() {
  local prefix="$1" zone="$2" rev="$3" part="" seen="" deadline
  WHY=""
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if ui_read "$profile" "$prefix.window" window &&
      ctl "$profile" "$prefix" --json --timeout "$CTL_TIMEOUT_MS" layout get --workbench "$A1" --all; then
      seen="$(jv "$prefix.window.stdout" ok.ui.window.mirror_revision 2>/dev/null || echo 0)"
      part="$(part_of "$prefix.stdout" "$SP")"
      if [[ "$seen" =~ ^[0-9]+$ ]] && ((seen >= rev)) && [[ "$part" == "$zone "* ]]; then
        read -r P_ZONE P_INDEX P_SIZE P_W P_H P_STUB <<<"$part"
        return 0
      fi
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс query.layout не показал панель $SP в зоне $zone при ревизии зеркала $rev: часть «${part}», ревизия зеркала ${seen:-?}"
      return 1
    fi
    sleep "$POLL"
  done
}

# Вариант по таблице плагина для зоны и класса размера и представление тела по зоне, классу и ширине
# (plugins/settings/src/model.rs): сбоку и в классе narrow — вглубь, в центре и внизу от 620 точек — колонки.
# Развёрнутая панель стоит в центре.
variant_want() {
  case "$1.$2" in
    left.* | right.*) echo drill ;;
    *.narrow) echo drill ;;
    *.short_bar) echo bar ;;
    *.regular | *.wide) echo columns ;;
    *) echo "?" ;;
  esac
}
face_want() {
  case "$1" in
    center | bottom | zoom)
      if [[ "$2" != narrow ]] && awk -v w="$3" -v m="$COLUMNS_FROM" 'BEGIN { exit !(w >= m) }'; then
        echo columns
      else
        echo drill
      fi
      ;;
    *) echo drill ;;
  esac
}
below_min() {
  awk -v w="$1" -v h="$2" -v W="$SETTINGS_MIN_W" -v H="$SETTINGS_MIN_H" 'BEGIN { exit !(w < W || h < H) }'
}

# Представление тела по ui.inspect: face_is <columns|drill> <list|content> <файл>. columns — разделы, линия и
# содержимое видимы; drill — видим только список области курсора. Скрытая часть — узла нет или он не видим.
shown_of() {
  comp "$2" "layout.panel.$SP.$1" visible 2>/dev/null || echo нет
}
face_is() {
  local s c d
  s="$(shown_of sections "$3")"
  c="$(shown_of content "$3")"
  d="$(shown_of divider "$3")"
  case "$1.$2" in
    columns.*) [[ "$s" == true && "$c" == true && "$d" == true ]] ;;
    drill.list) [[ "$s" == true && "$c" != true && "$d" != true ]] ;;
    drill.content) [[ "$c" == true && "$s" != true && "$d" != true ]] ;;
    *) return 1 ;;
  esac
}
face_text() {
  printf 'разделы %s, линия %s, содержимое %s' "$(shown_of sections "$1")" "$(shown_of divider "$1")" \
    "$(shown_of content "$1")"
}
# Вариант и класс размера панели SP в ui.inspect: fact_is <вариант> <класс> <файл>.
fact_is() {
  [[ "$(comp "$3" "layout.panel.$SP" state.panel.variant 2>/dev/null || echo нет)" == "$1" &&
    "$(comp "$3" "layout.panel.$SP" state.panel.size 2>/dev/null || echo нет)" == "$2" ]]
}
fact_text() {
  printf 'вариант %s, класс %s' "$(comp "$1" "layout.panel.$SP" state.panel.variant 2>/dev/null || echo нет)" \
    "$(comp "$1" "layout.panel.$SP" state.panel.size 2>/dev/null || echo нет)"
}
# Заглушка места: stub_shown <узел заглушки> <файл> — видима, ExpandStub с подписью «Настройки: здесь тесно» и
# кнопкой «Развернуть», вид панели под ней скрыт.
stub_shown() {
  [[ "$(comp "$2" "$1" visible 2>/dev/null || echo нет)" == true &&
    "$(comp "$2" "$1" class 2>/dev/null || echo нет)" == ExpandStub &&
    "$(comp "$2" "$1" label 2>/dev/null || echo нет)" == "$SETTINGS_TIGHT" &&
    "$(comp "$2" "$1.expand" visible 2>/dev/null || echo нет)" == true &&
    "$(comp "$2" "layout.panel.$SP" state.panel.shown 2>/dev/null || echo нет)" == false ]]
}
stub_text() {
  printf 'заглушка %s %s «%s», кнопка %s, вид панели shown %s' "$(comp "$2" "$1" visible 2>/dev/null || echo нет)" \
    "$(comp "$2" "$1" class 2>/dev/null || echo нет)" "$(comp "$2" "$1" label 2>/dev/null || echo нет)" \
    "$(comp "$2" "$1.expand" visible 2>/dev/null || echo нет)" \
    "$(comp "$2" "layout.panel.$SP" state.panel.shown 2>/dev/null || echo нет)"
}

# Панель в месте последнего wait_part с клавиатуры: класс и вариант ui.inspect как в query.layout; l — содержимое
# «Общих», Enter на «Показывать внимание…» дважды — true и false в config list и переключателе, h — разделы;
# представление по зоне и ширине после l и после h; «Оформление» — Enter на «Светлая тема» и «Тёмная тема», выбор в
# config list и радио-кнопке. zone_pass <метка>; итог — в SEEN, расхождение — в failures.
SEEN=""
zone_pass() {
  local label="$1" dir="$run/zones/$1" want variant flag theme
  mkdir -p "$dir"
  want="$(face_want "$P_ZONE" "$P_SIZE" "$P_W")"
  variant="$(variant_want "$P_ZONE" "$P_SIZE")"
  [[ "$P_ZONE" != zoom ]] || variant="$(variant_want center "$P_SIZE")"
  wait_ui "$dir/fact" "панель $SP: класс $P_SIZE, вариант $variant" fact_is "$variant" "$P_SIZE" ||
    failures+=("$label: $WHY ($(fact_text "$dir/fact.stdout"))")
  to_section "$dir" general || {
    failures+=("$label: l к «Общим»: $WHY")
    return 0
  }
  wait_ui "$dir/l" "представление $want, содержимое" face_is "$want" content ||
    failures+=("$label: l: $WHY ($(face_text "$dir/l.stdout"))")
  if cursor_on "$dir" content cross; then
    for flag in true false; do
      if press "$dir" "cross-$flag" list.activate "$K_ENTER"; then
        wait_conf "$dir/cross-$flag.conf" "cross_attention $flag" attn_set "$flag" ||
          failures+=("$label: внимание $flag: $WHY")
        wait_ui "$dir/cross-$flag.row" "переключатель внимания $flag" toggle_is cross "$flag" ||
          failures+=("$label: внимание $flag: $WHY")
      else
        failures+=("$label: внимание $flag: $WHY")
      fi
    done
  else
    failures+=("$label: курсор на «Показывать внимание…»: $WHY")
  fi
  if press "$dir" h list.collapse "$K_H"; then
    wait_data "$dir/h.data" general list - || failures+=("$label: h: $WHY ($(data_text "$dir/h.data.stdout"))")
    wait_ui "$dir/h" "представление $want, разделы" face_is "$want" list ||
      failures+=("$label: h: $WHY ($(face_text "$dir/h.stdout"))")
  else
    failures+=("$label: h: $WHY")
  fi
  if to_section "$dir" appearance; then
    for theme in light dark; do
      if cursor_on "$dir" content "$theme" "system light dark" &&
        press "$dir" "pick-$theme" list.activate "$K_ENTER"; then
        wait_conf "$dir/pick-$theme.conf" "theme $theme" values_are "$theme" false ||
          failures+=("$label: Enter на $theme: $WHY")
        wait_ui "$dir/pick-$theme.radio" "радио-кнопка $theme" radio_only "$theme" ||
          failures+=("$label: Enter на $theme: $WHY ($(radio_text "$dir/pick-$theme.radio.stdout"))")
      else
        failures+=("$label: Enter на $theme: $WHY")
      fi
    done
  else
    failures+=("$label: l к «Оформлению»: $WHY")
  fi
  SEEN="${SEEN:+$SEEN; }$label — $P_ZONE $P_SIZE ${P_W}×${P_H}, $want ($variant)"
  log "$item: $label — $P_ZONE $P_SIZE ${P_W}×${P_H}, $want ($variant), расхождений всего ${#failures[@]}"
}

# Панель по зонам и ширинам с клавиатуры: центр при пустой правой зоне (от 620 — колонки) и с терминалом справа
# (уже 620 — вглубь); центр делится на две равные части при скрытой правой зоне (деление ниже min_size отказывает),
# её показ ставит панель ниже min_size — заглушка «Развернуть», Ctrl-w z разворачивает панель и возвращает заглушку;
# правая, левая и нижняя зоны. Геометрия каждого места — условие пункта по query.layout.
item_zones() {
  local item=zones dir="$run/zones" right extra stub
  failures=()
  SEEN=""
  log "== $item"
  wait_part "$dir/center-wide" center 0 || fatal "условие пункта: $WHY"
  [[ "$P_SIZE" != narrow ]] && ! awk -v w="$P_W" -v m="$COLUMNS_FROM" 'BEGIN { exit !(w < m) }' ||
    fatal "условие пункта: при пустой правой зоне тело центра ${P_W}×${P_H} ($P_SIZE) уже $COLUMNS_FROM"
  zone_pass center-wide

  core_cmd "$profile" "$dir/right" panel open terminal --workbench "$A1" --zone right --all || fatal "условие пункта: $WHY"
  right="$(jv "$dir/right.stdout" ok.value.panel 2>/dev/null || echo нет)"
  [[ "$right" != нет ]] || fatal "условие пункта: panel open terminal не назвал панель"
  wait_part "$dir/center-narrow" center "$REV" || fatal "условие пункта: $WHY"
  awk -v w="$P_W" -v m="$COLUMNS_FROM" 'BEGIN { exit !(w < m) }' ||
    fatal "условие пункта: с терминалом справа тело центра ${P_W}×${P_H} не уже $COLUMNS_FROM"
  ! below_min "$P_W" "$P_H" || fatal "условие пункта: с терминалом справа тело центра ${P_W}×${P_H} меньше min_size"
  focus_panel "$dir" focus-narrow "$SP"
  zone_pass center-narrow

  core_cmd "$profile" "$dir/hide-right" layout hide right --workbench "$A1" --workspace "$ws" ||
    fatal "условие пункта: $WHY"
  core_cmd "$profile" "$dir/split" layout split "$SP" --open terminal --workspace "$ws" || fatal "условие пункта: $WHY"
  extra="$(jv "$dir/split.stdout" ok.value.panel 2>/dev/null || echo нет)"
  [[ "$extra" != нет ]] || fatal "условие пункта: деление не назвало новую панель"
  core_cmd "$profile" "$dir/equal" layout equal --zone center --workbench "$A1" --workspace "$ws" ||
    fatal "условие пункта: $WHY"
  wait_part "$dir/halves" center "$REV" || fatal "условие пункта: $WHY"
  ! below_min "$P_W" "$P_H" ||
    fatal "условие пункта: при скрытой правой зоне тело половины центра ${P_W}×${P_H} меньше min_size"
  [[ "$P_STUB" == false ]] || failures+=("query.layout: тело ${P_W}×${P_H} не меньше min_size, а stub true")
  core_cmd "$profile" "$dir/show-right" layout show right --workbench "$A1" --workspace "$ws" ||
    fatal "условие пункта: $WHY"
  wait_part "$dir/stubbed" center "$REV" || fatal "условие пункта: $WHY"
  below_min "$P_W" "$P_H" ||
    fatal "условие пункта: в половине центра с терминалом справа тело ${P_W}×${P_H} не меньше ${SETTINGS_MIN_W}×${SETTINGS_MIN_H}"
  [[ "$P_STUB" == true ]] || failures+=("query.layout: тело ${P_W}×${P_H} меньше min_size, а stub false")
  stub="layout.part.center.$P_INDEX.stub"
  wait_ui "$dir/stub" "заглушка «${SETTINGS_TIGHT}» с «Развернуть», вид скрыт" stub_shown "$stub" ||
    failures+=("заглушка: $WHY ($(stub_text "$stub" "$dir/stub.stdout"))")
  SEEN="${SEEN:+$SEEN; }center.$P_INDEX ${P_W}×${P_H} — заглушка «${SETTINGS_TIGHT}»"
  # Заглушка с фокусом — часть без панели в ui.mode (ADR-0010): ждать фокус у панели здесь нечего.
  core_cmd "$profile" "$dir/focus-stub" panel focus "$SP" --all || fatal "$item: panel focus: $WHY"
  if chord "$dir" zoom layout.zoom "$K_W" control "$K_Z"; then
    if wait_part "$dir/zoomed" zoom 0; then
      [[ "$P_STUB" == false ]] || failures+=("Ctrl-w z: развёрнутая панель ${P_W}×${P_H} под заглушкой")
      wait_read "$dir/zoom-focus" "фокус у развёрнутой панели $SP" "ui mode get" focus_on "$SP" ||
        failures+=("Ctrl-w z: $WHY")
      zone_pass zoom
    else
      failures+=("Ctrl-w z: $WHY")
    fi
    if chord "$dir" unzoom layout.zoom "$K_W" control "$K_Z"; then
      wait_part "$dir/unzoomed" center 0 || failures+=("второй Ctrl-w z: $WHY")
      wait_ui "$dir/stub-back" "заглушка снова на месте" stub_shown "$stub" ||
        failures+=("второй Ctrl-w z: $WHY ($(stub_text "$stub" "$dir/stub-back.stdout"))")
    else
      failures+=("второй Ctrl-w z: $WHY")
    fi
  else
    failures+=("Ctrl-w z: $WHY")
  fi
  core_cmd "$profile" "$dir/close-extra" panel close "$extra" --all || fatal "$item: $WHY"
  wait_part "$dir/joined" center "$REV" || fatal "$item: $WHY"
  [[ "$P_STUB" == false ]] || failures+=("после закрытия второй части тело ${P_W}×${P_H} под заглушкой")

  core_cmd "$profile" "$dir/to-right" panel move "$SP" --zone right --workspace "$ws" || fatal "условие пункта: $WHY"
  wait_part "$dir/right-part" right "$REV" || fatal "условие пункта: $WHY"
  focus_panel "$dir" focus-right "$SP"
  zone_pass right

  core_cmd "$profile" "$dir/to-left" panel move "$SP" --zone left --workspace "$ws" || fatal "условие пункта: $WHY"
  wait_part "$dir/left-part" left "$REV" || fatal "условие пункта: $WHY"
  focus_panel "$dir" focus-left "$SP"
  zone_pass left

  close_panel "$dir" "$right"
  core_cmd "$profile" "$dir/to-bottom" panel move "$SP" --zone bottom --workspace "$ws" || fatal "условие пункта: $WHY"
  wait_part "$dir/bottom-part" bottom "$REV" || fatal "условие пункта: $WHY"
  focus_panel "$dir" focus-bottom "$SP"
  zone_pass bottom

  core_cmd "$profile" "$dir/to-center" panel move "$SP" --zone center --workspace "$ws" || fatal "$item: $WHY"
  wait_part "$dir/center-back" center "$REV" || fatal "$item: $WHY"
  conclude "$item" "по query.layout и ui.inspect: $SEEN; в каждом месте класс и вариант ui.inspect как в query.layout, l — «Общие» в содержимом, Enter на «Показывать внимание…» — cross_attention true и false, h — разделы, Enter на «Светлая тема» и «Тёмная тема» «Оформления» — выбор в config list и радио-кнопке; Ctrl-w z на заглушке — layout.zoom от key, панель развёрнута без заглушки, второй Ctrl-w z вернул заглушку"
}

# --- запись keymap.toml (план keymap-editor, этап 2) ---

# Команда keymap основного профиля с --json: km_cmd <prefix> <аргумент>…; код — в CODE.
km_cmd() {
  local prefix="$1"
  shift
  CODE=0
  ctl "$profile" "$prefix" --json --timeout "$CTL_TIMEOUT_MS" keymap "$@" || CODE=$?
}

# keymap.toml руками через временный файл и mv: km_put <prefix> <текст>; копия — <prefix>.keymap.toml. Текст пишется
# как есть, без перевода строки в конце.
km_put() {
  mkdir -p "$conf"
  printf '%s' "$2" >"$kfile.e2e-new"
  cp "$kfile.e2e-new" "$1.keymap.toml"
  mv "$kfile.e2e-new" "$kfile"
}

# Perl-условие над ответом shellioctl: $r — весь ответ, $k — таблица (ok.keymap или ok.keymap_edit.keymap), $e —
# details отказа; rows(<контекст>, <последовательность>) — действия строк, of(<действие>) — «контекст|последовательность»
# строк действия без args по порядку, conflicts() — «контекст|последовательность|действие» набора отказа по порядку.
KM_PERL='my $cond = shift; local $/; my $r = JSON::PP->new->utf8->decode(<STDIN>);
  my $k = $r->{ok}{keymap} // $r->{ok}{keymap_edit}{keymap} // {};
  my $e = $r->{error}{details} // {};
  sub rows { my ($c, $s) = @_; map { $_->{action} } grep { $_->{context} eq $c && $_->{sequence} eq $s } @{$k->{bindings} // []} }
  sub of { my ($a) = @_; map { "$_->{context}|$_->{sequence}" } grep { $_->{action} eq $a && !defined $_->{args} } @{$k->{bindings} // []} }
  sub conflicts { map { "$_->{context}|$_->{sequence}|$_->{action}" } @{$e->{effects}{conflicts} // []} }
  exit(eval($cond) ? 0 : 1)'

# Истинность perl-условия над файлом ответа: km_is <файл> <условие>.
km_is() {
  /usr/bin/perl -MJSON::PP -e "$KM_PERL" "$2" <"$1" 2>/dev/null
}

# Строки таблицы ответа «контекст|последовательность|действие|args|источник» по порядку сортировки.
km_lines() {
  /usr/bin/perl -MJSON::PP -e 'local $/; my $r = JSON::PP->new->utf8->decode(<STDIN>);
    my $k = $r->{ok}{keymap} // $r->{ok}{keymap_edit}{keymap} // {};
    my $j = JSON::PP->new->canonical;
    print map { "$_\n" } sort map { join "|", $_->{context}, $_->{sequence}, $_->{action},
      (defined $_->{args} ? $j->encode($_->{args}) : "-"), $_->{source} } @{$k->{bindings} // []}' <"$1"
}

# Версия и строки таблицы каноническим JSON: равенство до и после нечитаемого файла.
km_canon() {
  /usr/bin/perl -MJSON::PP -e 'local $/; my $k = JSON::PP->new->utf8->decode(<STDIN>)->{ok}{keymap};
    print JSON::PP->new->utf8->canonical->encode({ version => $k->{version}, bindings => $k->{bindings} }), "\n"' <"$1"
}

# Таблица ответа одной строкой для причин: строки действия.
km_text() {
  /usr/bin/perl -MJSON::PP -e 'my $a = shift; local $/; my $r = eval { JSON::PP->new->utf8->decode(<STDIN>) } or do { print "не JSON\n"; exit };
    if ($r->{error}) { print "отказ $r->{error}{code}: $r->{error}{message}\n"; exit }
    my $k = $r->{ok}{keymap} // $r->{ok}{keymap_edit}{keymap} // {};
    my @b = map { "$_->{context} $_->{sequence} ($_->{source})" } grep { $_->{action} eq $a } @{$k->{bindings} // []};
    my @d = map { "$_->{kind}:" . ($_->{line} // "-") } @{$k->{diagnostics} // []};
    print "$a: ", (@b ? join(", ", @b) : "нет строк"), "; находки ", (@d ? join(" ", @d) : "-"), "\n"' "$2" <"$1" 2>/dev/null ||
    echo "не прочитан"
}

# Опрос query.keymap до истинности perl-условия km_is; чтение — <prefix>.stdout, иначе WHY.
km_wait() {
  local prefix="$1" what="$2" cond="$3" deadline
  WHY=""
  deadline=$(($(now_ms) + WATCH_MS))
  while :; do
    if km_cmd "$prefix" list && km_is "$prefix.stdout" "$cond"; then
      return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $WATCH_MS мс query.keymap не показал: $what"
      return 1
    fi
    sleep "$POLL"
  done
}

# keymap reload после правки руками: таблица после применения — <prefix>.stdout; отказ — ошибка исполнения.
km_reload() {
  km_cmd "$1" reload
  [[ $CODE -eq 0 ]] || fatal "$item: keymap reload: код $CODE: $(oneline "$1.stdout") $(oneline "$1.stderr")"
}

# Файла keymap.toml нет, таблица по умолчанию без диагностики, сообщения keymap.toml в строке статуса нет. Отказ —
# ошибка исполнения: следующие пункты и перезапуски идут на таблице по умолчанию.
km_clean() {
  local dir="$1"
  # FIFO пункта record-late: перечитывание ждало бы писателя вечно.
  if [[ -p "$kfile" ]]; then
    fifo_release 1000 || true
  fi
  rm -f "$kfile" "$kfile.e2e-new"
  km_reload "$dir.clean"
  km_is "$dir.clean.stdout" '!@{$k->{diagnostics}} && !grep { $_->{source} ne "default" } @{$k->{bindings}}' ||
    fatal "$item: без keymap.toml таблица не по умолчанию: $(oneline "$dir.clean.stdout")"
  wait_ui "$dir.clean-note" "сообщение keymap.toml ушло" note_not "keymap.toml" ||
    fatal "$item: после уборки keymap.toml: $WHY ($(note_text "$dir.clean-note.stdout"))"
}

# Код отказа ответа и проверка: файл прежний (байты равны копии <before>, «нет» — файла нет). Расхождение — в failures.
same_file() {
  local before="$1" label="$2"
  if [[ "$before" == нет ]]; then
    [[ ! -e "$kfile" ]] || failures+=("$label: keymap.toml создан: $(tr '\n' '|' <"$kfile" | cut -c 1-200)")
  elif ! cmp -s "$before" "$kfile"; then
    failures+=("$label: keymap.toml изменён: $(tr '\n' '|' <"$kfile" | cut -c 1-200)")
  fi
}

# Копия keymap.toml в <prefix>.before; «нет» в KM_BEFORE, если файла нет.
KM_BEFORE=""
km_save() {
  if [[ -e "$kfile" ]]; then
    cp "$kfile" "$1.before"
    KM_BEFORE="$1.before"
  else
    KM_BEFORE=нет
  fi
}

# Запись, которая должна пройти: km_ok <prefix> <метка> <аргумент keymap>…; иначе — в failures, код 1.
km_ok() {
  local prefix="$1" label="$2"
  shift 2
  km_cmd "$prefix" "$@"
  if [[ $CODE -ne 0 ]]; then
    failures+=("$label: keymap $*: код $CODE: $(oneline "$prefix.stdout") $(oneline "$prefix.stderr")")
    return 1
  fi
  jv "$prefix.stdout" ok.keymap_edit.effects.fingerprint >/dev/null 2>&1 || {
    failures+=("$label: keymap $*: нет ответа keymap_edit: $(oneline "$prefix.stdout")")
    return 1
  }
}

# Отказ с кодом: km_refused <prefix> <метка> <код> <аргумент keymap>…; файл прежний. Иначе — в failures, код 1.
km_refused() {
  local prefix="$1" label="$2" want="$3"
  shift 3
  km_save "$prefix"
  km_cmd "$prefix" "$@"
  same_file "$KM_BEFORE" "$label"
  if [[ $CODE -ne 1 || "$(error_code "$prefix.stdout")" != "$want" ]]; then
    failures+=("$label: keymap $*: код $CODE, отказ $(error_code "$prefix.stdout"), ожидался $want: $(oneline "$prefix.stdout")")
    return 1
  fi
}

# Клавиша без квитанции: send <каталог> <код> [модификатор…]; отказ отправки — ошибка исполнения.
send() {
  local dir="$1"
  shift
  to_front "$dir" || fatal "$item: $WHY"
  key "$dir/keys.log" "$@" || fatal "$item: клавиша не отправлена: $(tail -n 1 "$dir/keys.log")"
}

# Номер последней квитанции в BEFORE; отказ — ошибка исполнения.
mark_receipts() {
  receipts_last "$1" || fatal "$item: $WHY"
  BEFORE="$LAST"
}

# Число квитанций действия с источником key после BEFORE: action_count <prefix> <действие>; «?» — не прочитано.
action_count() {
  receipts_get "$1" "$BEFORE" || {
    echo "?"
    return 0
  }
  /usr/bin/perl -MJSON::PP -e 'my $a = shift; local $/; my $r = JSON::PP->new->utf8->decode(<STDIN>);
    print scalar(grep { $_->{action} eq $a && ($_->{source} // "") eq "key" } @{$r->{ok}{ui}{receipts}{receipts} // []}), "\n"' \
    "$2" <"$1.stdout" 2>/dev/null || echo "?"
}

# Скрытие зоны в query.layout: zone_hidden <prefix> <navigator|right|bottom>; «?» — не прочитано.
zone_hidden() {
  ctl "$profile" "$1" --json --timeout "$CTL_TIMEOUT_MS" layout get --all || {
    echo "?"
    return 0
  }
  jv "$1.stdout" "ok.value.layout.hidden.$2" 2>/dev/null || echo "?"
}

# Ход из мёртвых и живой клавиш: квитанция живой — первая и единственная квитанция действия после хода, зона
# переключилась один раз. step_zone <каталог> <имя> <действие> <зона> <было> <клавиша…>; клавиши — «код[+мод…]» через
# пробел. Иначе — в failures с меткой имени.
step_zone() {
  local dir="$1" name="$2" action="$3" zone="$4" was="$5" spec want=true code mods n
  shift 5
  [[ "$was" != true ]] || want=false
  mark_receipts "$dir/$name.before"
  for spec in "$@"; do
    code="${spec%%+*}"
    mods=()
    if [[ "$spec" == *+* ]]; then
      IFS=+ read -r -a mods <<<"${spec#*+}"
    fi
    send "$dir" "$code" ${mods[@]+"${mods[@]}"}
  done
  if ! wait_read "$dir/$name.layout" "зона $zone скрыта — $want" "layout get --all" hidden_is "$zone" "$want"; then
    failures+=("$name: $WHY")
    return 0
  fi
  n="$(action_count "$dir/$name.count" "$action")"
  [[ "$n" == 1 ]] || failures+=("$name: квитанций $action от key — $n, ожидалась одна: $(oneline "$dir/$name.count.stdout")")
}

# Эквивалент пункта title меню bar по AX: «символ|модификаторы» (AXMenuItemCmdChar и AXMenuItemCmdModifiers: 0 — ⌘,
# 2 — ⌥⌘) равен want; чтение — <prefix>.stdout, иначе WHY.
AX_MENU_KEY_JS='function run(argv) {
  const [pid, bar, title] = argv;
  const p = Application("System Events").processes.whose({unixId: Number(pid)})[0];
  const item = p.menuBars[0].menuBarItems.byName(bar).menus[0].menuItems.byName(title);
  if (item.name() !== title) throw new Error("нет пункта «" + title + "»");
  const a = n => { try { return String(item.attributes.byName(n).value()); } catch (x) { return "нет"; } };
  return a("AXMenuItemCmdChar") + "|" + a("AXMenuItemCmdModifiers");
}'
wait_menu_key() {
  local prefix="$1" bar="$2" title="$3" want="$4" deadline got="?"
  WHY=""
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if osascript -l JavaScript -e "$AX_MENU_KEY_JS" "$owner_pid" "$bar" "$title" >"$prefix.stdout" 2>"$prefix.stderr"; then
      got="$(tr -d '\n' <"$prefix.stdout")"
      [[ "$got" != "$want" ]] || return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс эквивалент пункта «${title}» меню «${bar}» по AX — «${got}», ожидался «${want}» $(oneline "$prefix.stderr")"
      return 1
    fi
    sleep "$POLL"
  done
}

# Поле ui.overlay; «нет» — поля нет.
ov() {
  jv "$1" "ok.ui.overlay.$2" 2>/dev/null || echo нет
}

# Опрос подсказки which-key ui.overlay до префикса want (JSON, «нет» — подсказки нет); чтение — <prefix>.stdout, иначе
# WHY.
wk_wait() {
  local prefix="$1" want="$2" deadline got="?"
  WHY=""
  deadline=$(($(now_ms) + MIRROR_MS))
  while :; do
    if ui_read "$profile" "$prefix" overlay; then
      got="$(ov "$prefix.stdout" which_key.prefix)"
      [[ "$got" != null ]] || got=нет
      [[ "$got" != "$want" ]] || return 0
    fi
    if (($(now_ms) >= deadline)); then
      WHY="за $MIRROR_MS мс префикс which-key ui.overlay — «${got}», ожидался «${want}»"
      return 1
    fi
    sleep "$POLL"
  done
}

# Продолжение key подсказки чтения: «название|группа»; «нет» — продолжения нет.
wk_item() {
  local label
  label="$(ov "$1" "which_key.items[key=$2].label")"
  [[ "$label" != нет ]] || {
    echo нет
    return 0
  }
  echo "$label|$(ov "$1" "which_key.items[key=$2].group")"
}

# Префикс набран, у подсказки есть или нет продолжения: wk_check <каталог> <имя> <префикс JSON> <клавиша> <есть|нет>
# <метка>; затем Esc снимает префикс. Расхождение — в failures.
wk_check() {
  local dir="$1" name="$2" prefix="$3" cont="$4" want="$5" label="$6" got
  if wk_wait "$dir/$name.wk" "$prefix"; then
    got="$(wk_item "$dir/$name.wk.stdout" "$cont")"
    if [[ "$want" == есть && "$got" == нет ]]; then
      failures+=("$label: подсказка $prefix без продолжения $cont")
    elif [[ "$want" == нет && "$got" != нет ]]; then
      failures+=("$label: подсказка $prefix показывает продолжение $cont «${got}»")
    fi
  else
    failures+=("$label: $WHY")
  fi
  send "$dir" "$K_ESC"
  wk_wait "$dir/$name.esc" нет || fatal "$item: Esc не снял префикс $prefix: $WHY"
}

# Фокус на панели настроек в режиме navigation без префикса и наложения.
km_focus() {
  focus_panel "$1" "focus-$2" "$SP"
}

# Режим ui.mode: wait_mode <prefix> <режим>; иначе WHY.
wait_mode() {
  wait_read "$1" "режим $2" "ui mode get" mode_is "$2"
}

# Терминал в зоне области пунктов, чтобы переключение зоны не отказывало на пустой зоне: zone_panel <каталог> <имя>
# <зона>; id — в ZP. Отказ — ошибка исполнения.
ZP=""
zone_panel() {
  core_cmd "$profile" "$1/$2" panel open terminal --workbench "$A1" --zone "$3" --all || fatal "условие пункта: $WHY"
  ZP="$(jv "$1/$2.stdout" ok.value.panel 2>/dev/null || echo нет)"
  [[ "$ZP" != нет ]] || fatal "условие пункта: panel open terminal не назвал панель"
}

# Свободное Cmd-сочетание цели с пунктом меню: Cmd-Alt-b для layout.toggle.bottom (Cmd-j, «Вид → Нижняя зона»).
item_bind_cli_menu() {
  local item=bind-cli-menu dir="$run/bind-cli-menu" was zp
  failures=()
  log "== $item"
  km_clean "$dir/start"
  zone_panel "$dir" bottom bottom
  zp="$ZP"
  km_focus "$dir" start
  wait_menu_key "$dir/menu-before" "$VIEW_MENU" "Нижняя зона" "J|0" || failures+=("до записи: $WHY")
  if km_ok "$dir/bind" "keymap bind" bind layout.toggle.bottom Cmd-Alt-b; then
    km_is "$dir/bind.stdout" '$r->{ok}{keymap_edit}{effects}{write}{context} eq "global" && $r->{ok}{keymap_edit}{effects}{write}{sequence} eq "Cmd-Alt-b"' ||
      failures+=("ответ: запись не «global Cmd-Alt-b»: $(oneline "$dir/bind.stdout")")
    km_cmd "$dir/read" list
    km_is "$dir/read.stdout" 'join(",", sort(of("layout.toggle.bottom"))) eq "global|Cmd-Alt-b,navigation|Space z j"' ||
      failures+=("query.keymap: $(km_text "$dir/read.stdout" layout.toggle.bottom), ожидались global Cmd-Alt-b и navigation Space z j")
    km_is "$dir/read.stdout" '(grep { $_->{context} eq "global" && $_->{sequence} eq "Cmd-Alt-b" && $_->{source} eq "file" } @{$k->{bindings}}) && !rows("global", "Cmd-j")' ||
      failures+=("query.keymap: строка Cmd-Alt-b не из file или Cmd-j осталась: $(km_text "$dir/read.stdout" layout.toggle.bottom)")
    wait_menu_key "$dir/menu-after" "$VIEW_MENU" "Нижняя зона" "B|2" || failures+=("после записи: $WHY")
    was="$(zone_hidden "$dir/zone" bottom)"
    [[ "$was" == true || "$was" == false ]] || fatal "$item: query.layout не прочитан"
    step_zone "$dir" cmd-j-then-new layout.toggle.bottom bottom "$was" "$K_J+command" "$K_B+command+option"
    step_zone "$dir" new-back layout.toggle.bottom bottom "$([[ "$was" == true ]] && echo false || echo true)" \
      "$K_B+command+option"
  fi
  close_panel "$dir" "$zp"
  km_clean "$dir/end"
  wait_menu_key "$dir/menu-end" "$VIEW_MENU" "Нижняя зона" "J|0" || failures+=("после уборки: $WHY")
  conclude "$item" "keymap bind layout.toggle.bottom Cmd-Alt-b: ответ — запись global Cmd-Alt-b, query.keymap — строка global Cmd-Alt-b из file, Cmd-j в global нет, Space z j прежняя; пункт «Вид → Нижняя зона» по AX — ⌥⌘B (до записи ⌘J); ход Cmd-j, Cmd-Alt-b — одна квитанция layout.toggle.bottom от key и одно переключение нижней зоны, второй Cmd-Alt-b вернул зону; без файла пункт снова ⌘J"
}

# Свободная последовательность за лидером: Space y для layout.toggle.side (Space z l, Cmd-Alt-0).
item_bind_cli_leader() {
  local item=bind-cli-leader dir="$run/bind-cli-leader" was zp
  failures=()
  log "== $item"
  km_clean "$dir/start"
  zone_panel "$dir" right right
  zp="$ZP"
  km_focus "$dir" start
  if km_ok "$dir/bind" "keymap bind" bind layout.toggle.side "Space y"; then
    km_is "$dir/bind.stdout" 'join(",", sort(of("layout.toggle.side"))) eq "global|Cmd-Alt-0,navigation|Space y"' ||
      failures+=("ответ: $(km_text "$dir/bind.stdout" layout.toggle.side), ожидались global Cmd-Alt-0 и navigation Space y")
    send "$dir" "$K_SPACE"
    wk_check "$dir" space "[\"Space\"]" y есть "Space"
    send "$dir" "$K_SPACE"
    send "$dir" "$K_Z"
    wk_check "$dir" space-z "[\"Space\",\"z\"]" l нет "Space z"
    was="$(zone_hidden "$dir/zone" right)"
    [[ "$was" == true || "$was" == false ]] || fatal "$item: query.layout не прочитан"
    step_zone "$dir" old-then-new layout.toggle.side right "$was" "$K_SPACE" "$K_Z" "$K_L" "$K_SPACE" "$K_Y"
    wk_wait "$dir/old-then-new.wk" нет || failures+=("после хода: $WHY")
    step_zone "$dir" new-back layout.toggle.side right "$([[ "$was" == true ]] && echo false || echo true)" "$K_SPACE" "$K_Y"
  fi
  close_panel "$dir" "$zp"
  km_clean "$dir/end"
  conclude "$item" "keymap bind layout.toggle.side «Space y»: query.keymap — navigation Space y и прежняя global Cmd-Alt-0, Space z l нет; подсказка which-key [Space] показывает продолжение y, подсказка [Space, z] — без l; ход Space z l, Space y — одна квитанция layout.toggle.side от key и одно переключение правой зоны, второй Space y вернул зону"
}

# Слоты: последовательность за лидером у цели с Cmd-сочетанием (layout.toggle.bottom), Cmd-сочетание у цели с
# последовательностью за лидером (layout.toggle.navigator), цель с двумя умолчаниями navigation (panel.focus.left).
item_bind_slot() {
  local item=bind-slot dir="$run/bind-slot" was not zp
  failures=()
  log "== $item"
  km_clean "$dir/start"
  zone_panel "$dir" bottom bottom
  zp="$ZP"
  km_focus "$dir" start
  if km_ok "$dir/leader" "Space y у layout.toggle.bottom" bind layout.toggle.bottom "Space y"; then
    km_is "$dir/leader.stdout" 'join(",", sort(of("layout.toggle.bottom"))) eq "global|Cmd-j,navigation|Space y"' ||
      failures+=("Space y у layout.toggle.bottom: $(km_text "$dir/leader.stdout" layout.toggle.bottom), ожидались global Cmd-j и navigation Space y")
    was="$(zone_hidden "$dir/zone" bottom)"
    [[ "$was" == true || "$was" == false ]] || fatal "$item: query.layout не прочитан"
    not="$([[ "$was" == true ]] && echo false || echo true)"
    step_zone "$dir" nav-cmd-j layout.toggle.bottom bottom "$was" "$K_J+command"
    step_zone "$dir" nav-space-y layout.toggle.bottom bottom "$not" "$K_SPACE" "$K_Y"
    if press "$dir" slash panel.filter "$K_SLASH" && wait_mode "$dir/slash.mode" input; then
      step_zone "$dir" input-cmd-j layout.toggle.bottom bottom "$was" "$K_J+command"
      wait_mode "$dir/input-cmd-j.mode" input || failures+=("Cmd-j из поля ввода: $WHY")
      step_zone "$dir" input-cmd-j-back layout.toggle.bottom bottom "$not" "$K_J+command"
      send "$dir" "$K_ESC"
      wait_mode "$dir/esc.mode" navigation || fatal "$item: Esc не вернул Навигацию: $WHY"
    else
      failures+=("/ в панели: $WHY")
    fi
  fi
  close_panel "$dir" "$zp"
  km_clean "$dir/mid"
  km_focus "$dir" mid
  if km_ok "$dir/cmd" "Cmd-Alt-n у layout.toggle.navigator" bind layout.toggle.navigator Cmd-Alt-n; then
    km_is "$dir/cmd.stdout" 'join(",", sort(of("layout.toggle.navigator"))) eq "global|Cmd-Alt-n,navigation|Space z h"' ||
      failures+=("Cmd-Alt-n у layout.toggle.navigator: $(km_text "$dir/cmd.stdout" layout.toggle.navigator), ожидались global Cmd-Alt-n и navigation Space z h")
    was="$(zone_hidden "$dir/nzone" navigator)"
    [[ "$was" == true || "$was" == false ]] || fatal "$item: query.layout не прочитан"
    not="$([[ "$was" == true ]] && echo false || echo true)"
    step_zone "$dir" cmd0-then-new layout.toggle.navigator navigator "$was" "$K_ZERO+command" "$K_N+command+option"
    step_zone "$dir" nav-space-z-h layout.toggle.navigator navigator "$not" "$K_SPACE" "$K_Z" "$K_H"
    km_focus "$dir" input
    if press "$dir" slash2 panel.filter "$K_SLASH" && wait_mode "$dir/slash2.mode" input; then
      step_zone "$dir" input-new layout.toggle.navigator navigator "$was" "$K_N+command+option"
      step_zone "$dir" input-new-back layout.toggle.navigator navigator "$not" "$K_N+command+option"
      send "$dir" "$K_ESC"
      wait_mode "$dir/esc2.mode" navigation || fatal "$item: Esc не вернул Навигацию: $WHY"
    else
      failures+=("/ в панели: $WHY")
    fi
  fi
  km_clean "$dir/mid2"
  km_focus "$dir" mid2
  if km_ok "$dir/two" "Space y у panel.focus.left" bind panel.focus.left "Space y"; then
    km_is "$dir/two.stdout" 'join(",", of("panel.focus.left")) eq "navigation|Space y" && !rows("navigation", "Ctrl-w h") && !rows("navigation", "h")' ||
      failures+=("Space y у panel.focus.left: $(km_text "$dir/two.stdout" panel.focus.left), ожидалась только navigation Space y")
    grep -qxF '"Ctrl-w h" = false' "$kfile" && grep -qxF '"h" = false' "$kfile" ||
      failures+=("Space y у panel.focus.left: в keymap.toml нет строк false обоих умолчаний: $(tr '\n' '|' <"$kfile")")
    send "$dir" "$K_W" control
    wk_check "$dir" ctrl-w "[\"Ctrl-w\"]" h нет "Ctrl-w"
    if chord "$dir" space-y panel.focus.left "$K_SPACE" - "$K_Y"; then
      [[ "$OUTCOME" == ok ]] || failures+=("Space y: panel.focus.left отказало: $OUTCOME")
    else
      failures+=("Space y: $WHY")
    fi
  fi
  km_clean "$dir/end"
  km_focus "$dir" end
  conclude "$item" "Space y у layout.toggle.bottom — навигационная привязка заменена, global Cmd-j прежняя и переключает нижнюю зону из Навигации и из поля фильтра (режим input), Space y тоже; Cmd-Alt-n у layout.toggle.navigator — global заменена (ход Cmd-0, Cmd-Alt-n — одна квитанция), Space z h из Навигации действует, Cmd-Alt-n действует из поля ввода; Space y у panel.focus.left — оба умолчания navigation (Ctrl-w h и h) сняты строками false, подсказка [Ctrl-w] без h, Space y — panel.focus.left от key"
}

# Занятая последовательность без --replace и с ним: Cmd-k у layout.equal при ручной [navigation] «Cmd-k x».
item_bind_conflict_cli() {
  local item=bind-conflict-cli dir="$run/bind-conflict-cli" want
  failures=()
  log "== $item"
  km_clean "$dir/start"
  km_focus "$dir" start
  km_put "$dir/file" $'[navigation]\n"Cmd-k x" = "layout.only"\n'
  km_reload "$dir/file-reload"
  km_is "$dir/file-reload.stdout" '(rows("navigation", "Cmd-k x"))[0] eq "layout.only"' ||
    fatal "условие пункта: ручная строка Cmd-k x не применена: $(oneline "$dir/file-reload.stdout")"
  want="global|Cmd-k|palette.open,navigation|Cmd-k x|layout.only"
  if km_refused "$dir/plain" "без --replace" keymap_conflict bind layout.equal Cmd-k; then
    km_is "$dir/plain.stdout" "join(',', sort(conflicts())) eq '$want'" ||
      failures+=("без --replace: набор конфликтов — $(jv "$dir/plain.stdout" error.details.effects.conflicts 2>/dev/null || echo нет), ожидался $want")
    [[ "$(jv "$dir/plain.stdout" error.details.stale 2>/dev/null || echo нет)" == false ]] ||
      failures+=("без --replace: stale не false")
    [[ "$(jv "$dir/plain.stdout" error.details.effects.fingerprint 2>/dev/null || echo нет)" != нет ]] ||
      failures+=("без --replace: в наборе нет отпечатка")
  fi
  if km_ok "$dir/replace" "--replace" bind layout.equal Cmd-k --replace; then
    km_is "$dir/replace.stdout" '(rows("global", "Cmd-k"))[0] eq "layout.equal" && !rows("navigation", "Cmd-k x") && join(",", of("palette.open")) eq "navigation|Space Space"' ||
      failures+=("--replace: $(km_text "$dir/replace.stdout" layout.equal); $(km_text "$dir/replace.stdout" palette.open)")
    ! grep -qF 'Cmd-k x' "$kfile" || failures+=("--replace: строка Cmd-k x осталась в keymap.toml")
    if press "$dir" cmd-k layout.equal "$K_K" command; then
      :
    else
      failures+=("Cmd-k: $WHY")
    fi
  fi
  km_clean "$dir/end"
  conclude "$item" "ручная [navigation] «Cmd-k x» = layout.only; keymap bind layout.equal Cmd-k без --replace — keymap_conflict с набором global Cmd-k palette.open и navigation Cmd-k x layout.only, stale false, отпечаток, файл прежний; с --replace — Cmd-k у layout.equal, строка Cmd-k x удалена, у palette.open осталась Space Space; Cmd-k — квитанция layout.equal от key"
}

# Действующий Ctrl-\ цели mode.navigation: записи нет, оба перехода режима работают.
item_bind_shared_exit() {
  local item=bind-shared-exit dir="$run/bind-shared-exit" zp
  failures=()
  log "== $item"
  km_clean "$dir/start"
  km_focus "$dir" start
  if km_ok "$dir/bind" "keymap bind" bind mode.navigation 'Ctrl-\'; then
    km_is "$dir/bind.stdout" '!@{$r->{ok}{keymap_edit}{effects}{conflicts}} && !@{$r->{ok}{keymap_edit}{effects}{replaced}} && (rows("input", "Ctrl-\\"))[0] eq "mode.navigation" && (rows("navigation", "Ctrl-\\"))[0] eq "mode.toggle"' ||
      failures+=("ответ: конфликты или снятия есть, либо Ctrl-\\ не у обеих целей: $(oneline "$dir/bind.stdout")")
    [[ ! -e "$kfile" ]] || failures+=("keymap.toml создан: $(tr '\n' '|' <"$kfile")")
    if press "$dir" slash panel.filter "$K_SLASH" && wait_mode "$dir/slash.mode" input; then
      if press "$dir" exit mode.navigation "$K_BACKSLASH" control; then
        [[ "$OUTCOME" == ok ]] || failures+=("Ctrl-\\ из Ввода: mode.navigation отказало: $OUTCOME")
        wait_mode "$dir/exit.mode" navigation || failures+=("Ctrl-\\ из Ввода: $WHY")
      else
        failures+=("Ctrl-\\ из Ввода: $WHY")
      fi
      send "$dir" "$K_ESC"
      wait_mode "$dir/esc.mode" navigation || fatal "$item: Esc не вернул Навигацию: $WHY"
    else
      failures+=("/ в панели: $WHY")
    fi
    # mode.toggle действует только у панели с получателем Input: у настроек и терминала его нет, у «Демо: поле» есть.
    core_cmd "$profile" "$dir/field" panel open demo-native --workbench "$A1" --zone right --all ||
      fatal "условие пункта: $WHY"
    zp="$(jv "$dir/field.stdout" ok.value.panel 2>/dev/null || echo нет)"
    [[ "$zp" != нет ]] || fatal "условие пункта: panel open demo-native не назвал панель"
    core_cmd "$profile" "$dir/field-focus" panel focus "$zp" --all || fatal "$item: panel focus: $WHY"
    ui_cmd "$profile" "$dir/field-nav" ui mode navigation || fatal "$item: ui mode navigation: $WHY"
    wait_read "$dir/field-mode" "фокус у «Демо: поле» $zp в режиме navigation" "ui mode get" focus_on "$zp" || fatal "$item: $WHY"
    [[ "$(jv "$dir/field-mode.stdout" ok.ui.mode.receiver 2>/dev/null || echo null)" != null ]] ||
      fatal "условие пункта: у «Демо: поле» $zp нет получателя Input: $(oneline "$dir/field-mode.stdout")"
    # Переход в Навигацию взводит аккорд выхода: следующий Ctrl-\ вернул бы пару без действия. Ожидание снимает j.
    press "$dir" disarm panel.focus.down "$K_J" || failures+=("j в «Демо: поле»: $WHY")
    wait_read "$dir/disarm-mode" "фокус у «Демо: поле» $zp в режиме navigation" "ui mode get" focus_on "$zp" ||
      fatal "$item: $WHY"
    if press "$dir" toggle mode.toggle "$K_BACKSLASH" control; then
      [[ "$OUTCOME" == ok ]] || failures+=("Ctrl-\\ из Навигации: mode.toggle отказало: $OUTCOME")
      wait_mode "$dir/toggle.mode" input || failures+=("Ctrl-\\ из Навигации: $WHY")
    else
      failures+=("Ctrl-\\ из Навигации: $WHY")
    fi
    ui_cmd "$profile" "$dir/field-back" ui mode navigation || fatal "$item: ui mode navigation: $WHY"
    close_panel "$dir" "$zp"
  fi
  km_clean "$dir/end"
  km_focus "$dir" end
  conclude "$item" "keymap bind mode.navigation «Ctrl-\\»: ответ без конфликтов и снятий, keymap.toml не создан, Ctrl-\\ — mode.navigation в input и mode.toggle в navigation; в поле фильтра панели (/, режим input) Ctrl-\\ — квитанция mode.navigation от key, режим navigation; в «Демо: поле» правой зоны (получатель Input есть, у настроек и терминала его нет) Ctrl-\\ из Навигации — квитанция mode.toggle от key, режим input"
}

# Ручная строка заменила умолчание Ctrl-w h; запись общего префикса Ctrl-w у layout.equal с заменой.
item_bind_resurrect() {
  local item=bind-resurrect dir="$run/bind-resurrect" extra missing
  failures=()
  log "== $item"
  km_clean "$dir/start"
  km_focus "$dir" start
  km_put "$dir/file" $'[navigation]\n"Ctrl-w h" = "layout.only"\n'
  km_reload "$dir/file-reload"
  km_is "$dir/file-reload.stdout" '(rows("navigation", "Ctrl-w h"))[0] eq "layout.only"' ||
    fatal "условие пункта: ручная строка Ctrl-w h не применена: $(oneline "$dir/file-reload.stdout")"
  km_lines "$dir/file-reload.stdout" | grep -v '^navigation|Ctrl-w ' >"$dir/expected"
  printf 'navigation|Ctrl-w|layout.equal|-|file\n' >>"$dir/expected"
  LC_ALL=C sort -o "$dir/expected" "$dir/expected"
  if km_ok "$dir/replace" "--replace" bind layout.equal Ctrl-w --replace; then
    km_lines "$dir/replace.stdout" | LC_ALL=C sort >"$dir/after"
    extra="$(LC_ALL=C comm -13 "$dir/expected" "$dir/after" | tr '\n' ';')"
    missing="$(LC_ALL=C comm -23 "$dir/expected" "$dir/after" | tr '\n' ';')"
    [[ -z "$extra$missing" ]] ||
      failures+=("таблица после замены: лишние строки «${extra}», недостающие «${missing}»")
    km_is "$dir/replace.stdout" '!rows("navigation", "Ctrl-w h")' ||
      failures+=("скрытое умолчание Ctrl-w h вернулось: $(km_text "$dir/replace.stdout" panel.focus.left)")
    if press "$dir" ctrl-w layout.equal "$K_W" control; then
      :
    else
      failures+=("Ctrl-w: $WHY")
    fi
  fi
  km_clean "$dir/end"
  km_focus "$dir" end
  conclude "$item" "ручная [navigation] «Ctrl-w h» = layout.only; keymap bind layout.equal Ctrl-w --replace: таблица после ответа — прежняя без привязок Ctrl-w … (в том числе Ctrl-w = самой цели и ручной Ctrl-w h), с navigation Ctrl-w layout.equal из file, остальные строки и источники прежние; умолчание Ctrl-w h panel.focus.left не вернулось; Ctrl-w — квитанция layout.equal от key"
}

# Снятие цели с умолчаниями в двух контекстах и привязкой из файла: layout.toggle.bottom.
item_unbind_cli() {
  local item=unbind-cli dir="$run/unbind-cli"
  failures=()
  log "== $item"
  km_clean "$dir/start"
  km_put "$dir/file" $'[navigation]\n"Space y" = "layout.toggle.bottom"\n'
  km_reload "$dir/file-reload"
  km_is "$dir/file-reload.stdout" 'join(",", sort(of("layout.toggle.bottom"))) eq "global|Cmd-j,navigation|Space y,navigation|Space z j"' ||
    fatal "условие пункта: $(km_text "$dir/file-reload.stdout" layout.toggle.bottom)"
  if km_ok "$dir/unbind" "keymap unbind" unbind layout.toggle.bottom; then
    km_is "$dir/unbind.stdout" '!of("layout.toggle.bottom")' ||
      failures+=("после снятия: $(km_text "$dir/unbind.stdout" layout.toggle.bottom)")
    grep -qxF '"Cmd-j" = false' "$kfile" && grep -qxF '"Space z j" = false' "$kfile" ||
      failures+=("в keymap.toml нет строк false обоих умолчаний: $(tr '\n' '|' <"$kfile")")
    ! grep -qF '"Space y"' "$kfile" || failures+=("строка Space y осталась: $(tr '\n' '|' <"$kfile")")
  fi
  km_clean "$dir/end"
  conclude "$item" "умолчания global Cmd-j и navigation Space z j, ручная navigation Space y; keymap unbind layout.toggle.bottom: строк цели в query.keymap нет, в keymap.toml «\"Cmd-j\" = false» и «\"Space z j\" = false», строки Space y нет"
}

# Файл с комментариями, чужой и неверной строкой и привязкой через <leader>: запись и снятие layout.zoom.
KEEPS_TEXT='# Файл пункта bind-keeps-file: чужие байты остаются
[global]
# чужая строка
"Cmd-Alt-p" = "palette.open" # хвост чужой строки

[navigation]
"Ctrl-w y" = "no.such.action"
"<leader>y" = "layout.zoom"

# хвост файла
'
# Файл без строк цели layout.zoom: строки с её действием и строка false её умолчания убраны.
keeps_rest() {
  grep -vF '"layout.zoom"' "$1" | grep -vxF '"Ctrl-w z" = false' || true
}
# Причины диагностики «вид:причина» через «;».
km_reasons() {
  /usr/bin/perl -MJSON::PP -e 'local $/; my $r = JSON::PP->new->utf8->decode(<STDIN>);
    my $k = $r->{ok}{keymap} // $r->{ok}{keymap_edit}{keymap} // {};
    binmode STDOUT, ":utf8";
    print join(";", map { "$_->{kind}:$_->{reason}" } @{$k->{diagnostics} // []}), "\n"' <"$1" 2>/dev/null || echo "?"
}
item_bind_keeps_file() {
  local item=bind-keeps-file dir="$run/bind-keeps-file" reasons got
  failures=()
  log "== $item"
  km_clean "$dir/start"
  km_put "$dir/file" "$KEEPS_TEXT"
  km_reload "$dir/file-reload"
  km_is "$dir/file-reload.stdout" '(rows("navigation", "Space y"))[0] eq "layout.zoom" && @{$k->{diagnostics}} == 1' ||
    fatal "условие пункта: файл не применён: $(km_text "$dir/file-reload.stdout" layout.zoom)"
  reasons="$(km_reasons "$dir/file-reload.stdout")"
  keeps_rest "$dir/file.keymap.toml" >"$dir/rest.before"
  if km_ok "$dir/bind" "keymap bind" bind layout.zoom "Space u"; then
    km_is "$dir/bind.stdout" 'join(",", of("layout.zoom")) eq "navigation|Space u"' ||
      failures+=("запись: $(km_text "$dir/bind.stdout" layout.zoom)")
    cp "$kfile" "$dir/bind.keymap.toml"
    keeps_rest "$kfile" >"$dir/rest.bind"
    cmp -s "$dir/rest.before" "$dir/rest.bind" ||
      failures+=("запись: чужие байты изменились: $(diff "$dir/rest.before" "$dir/rest.bind" | tr '\n' '|' | cut -c 1-300)")
    grep -qxF '"Space u" = "layout.zoom"' "$kfile" && grep -qxF '"Ctrl-w z" = false' "$kfile" &&
      ! grep -qF '<leader>y' "$kfile" ||
      failures+=("запись: строки цели не те: $(tr '\n' '|' <"$kfile")")
    got="$(km_reasons "$dir/bind.stdout")"
    [[ "$got" == "$reasons" ]] || failures+=("запись: диагностика «${got}», была «${reasons}»")
  fi
  if km_ok "$dir/unbind" "keymap unbind" unbind layout.zoom; then
    km_is "$dir/unbind.stdout" '!of("layout.zoom")' || failures+=("снятие: $(km_text "$dir/unbind.stdout" layout.zoom)")
    cp "$kfile" "$dir/unbind.keymap.toml"
    keeps_rest "$kfile" >"$dir/rest.unbind"
    cmp -s "$dir/rest.before" "$dir/rest.unbind" ||
      failures+=("снятие: чужие байты изменились: $(diff "$dir/rest.before" "$dir/rest.unbind" | tr '\n' '|' | cut -c 1-300)")
    ! grep -qF '"Space u"' "$kfile" && grep -qxF '"Ctrl-w z" = false' "$kfile" ||
      failures+=("снятие: строки цели не те: $(tr '\n' '|' <"$kfile")")
    got="$(km_reasons "$dir/unbind.stdout")"
    [[ "$got" == "$reasons" ]] || failures+=("снятие: диагностика «${got}», была «${reasons}»")
  fi
  km_clean "$dir/end"
  conclude "$item" "файл с комментариями, чужой строкой Cmd-Alt-p, неверной Ctrl-w y и «<leader>y» = layout.zoom: keymap bind layout.zoom «Space u» и keymap unbind layout.zoom меняют только строки цели (<leader>y удалена, «\"Ctrl-w z\" = false» и «\"Space u\"» дописаны, затем Space u удалена), остальные байты файла после каждой правки прежние, диагностика неверной строки — прежние вид и причина ($reasons)"
}

# Нечитаемый keymap.toml и keymap bind: отказ keymap_unreadable, файл и таблица прежние. Часть sheet — задача 26.
item_bind_unreadable() {
  local item=bind-unreadable dir="$run/bind-unreadable" before want
  failures=()
  log "== $item"
  km_clean "$dir/start"
  before="$(km_canon "$dir/start.clean.stdout")"
  km_put "$dir/bad" $'[global\n"Cmd-Alt-y" = "layout.zoom"\n'
  km_reload "$dir/bad-reload"
  km_is "$dir/bad-reload.stdout" '@{$k->{diagnostics}} == 1 && $k->{diagnostics}[0]{kind} eq "unreadable"' ||
    fatal "условие пункта: нет диагностики unreadable: $(oneline "$dir/bad-reload.stdout")"
  [[ "$(km_canon "$dir/bad-reload.stdout")" == "$before" ]] ||
    failures+=("нечитаемый файл изменил версию или строки таблицы")
  km_refused "$dir/bind" "keymap bind" keymap_unreadable bind layout.zoom Cmd-Alt-z || true
  km_cmd "$dir/after" list
  [[ "$(km_canon "$dir/after.stdout")" == "$before" ]] || failures+=("после отказа версия или строки таблицы изменились")
  # Часть sheet: та же запись из раздела «Клавиши» на том же файле, причина — текст отказа CLI.
  want="$(jv "$dir/bind.stdout" error.message 2>/dev/null || echo нет)"
  keys_panel "$dir"
  rec_row "$dir" open layout.zoom
  km_save "$dir/sheet"
  if [[ "$want" == нет ]]; then
    failures+=("запись из панели: у отказа CLI нет error.message: $(oneline "$dir/bind.stdout")")
  elif rec_open "$dir" r && rec_key "$dir" chord "Cmd-Alt-z" "$K_Z" command option; then
    send "$dir" "$K_ENTER"
    rec_wait "$dir/enter" "sheet записи открыт с причиной «${want}»" rec_error "$want" || failures+=("запись из панели: $WHY")
  else
    failures+=("запись из панели: $WHY")
  fi
  rec_close "$dir" close
  same_file "$KM_BEFORE" "запись из панели"
  km_cmd "$dir/sheet-after" list
  [[ "$(km_canon "$dir/sheet-after.stdout")" == "$before" ]] ||
    failures+=("после записи из панели версия или строки таблицы изменились")
  km_clean "$dir/end"
  keys_reset "$dir" end
  conclude "$item" "нечитаемый keymap.toml — диагностика unreadable, версия и строки query.keymap прежние; keymap bind layout.zoom Cmd-Alt-z — код 1 и отказ keymap_unreadable, байты файла и таблица прежние; в разделе «Клавиши» r, Cmd-Alt-z, Enter у layout.zoom — sheet записи открыт без ожидания с причиной «${want}» (error.message отказа CLI), байты файла и таблица прежние"
}

# Подтверждение с прежним отпечатком после правки руками: stale_case <имя> <текст файла> <записано|устарело>
# [последовательность]. Отказ берётся заново на таблице по умолчанию перед каждой правкой.
stale_case() {
  local name="$1" text="$2" want="$3" seq="${4:-Cmd-k}" p="$dir/$1" fp fresh
  km_clean "$p-start"
  if ! km_refused "$p-refused" "$name: отказ" keymap_conflict bind layout.equal "$seq"; then
    return 0
  fi
  fp="$(jv "$p-refused.stdout" error.details.effects.fingerprint 2>/dev/null || echo нет)"
  [[ "$fp" != нет ]] || {
    failures+=("$name: в отказе нет отпечатка")
    return 0
  }
  km_put "$p-edit" "$text"
  if [[ "$want" == записано ]]; then
    if km_ok "$p-confirm" "$name: подтверждение" bind layout.equal "$seq" --replace --base "$fp"; then
      [[ "$(jv "$p-confirm.stdout" ok.keymap_edit.effects.fingerprint)" == "$fp" ]] ||
        failures+=("$name: отпечаток записанного набора не прежний")
      km_is "$p-confirm.stdout" "(rows('global', '$seq'))[0] eq 'layout.equal'" ||
        failures+=("$name: после подтверждения $(km_text "$p-confirm.stdout" layout.equal)")
    fi
  elif km_refused "$p-confirm" "$name: подтверждение" keymap_conflict bind layout.equal "$seq" --replace --base "$fp"; then
    fresh="$(jv "$p-confirm.stdout" error.details.effects.fingerprint 2>/dev/null || echo нет)"
    [[ "$(jv "$p-confirm.stdout" error.details.stale 2>/dev/null || echo нет)" == true ]] ||
      failures+=("$name: отказ без stale true")
    [[ "$fresh" != нет && "$fresh" != "$fp" ]] || failures+=("$name: новый набор без нового отпечатка ($fresh)")
  fi
  SEEN="${SEEN:+$SEEN, }$name — $want"
}
item_bind_stale() {
  local item=bind-stale dir="$run/bind-stale"
  failures=()
  SEEN=""
  log "== $item"
  stale_case comment $'# правка руками: только комментарий\n' записано
  stale_case other-slot $'[navigation]\n"Space y" = "layout.equal"\n' записано
  stale_case leader-explicit $'leader = "Ctrl-a"\n' записано
  stale_case replaced-slot $'[global]\n"Cmd-Alt-e" = "layout.equal"\n' устарело
  stale_case foreign $'[navigation]\n"Cmd-k x" = "layout.only"\n' устарело
  stale_case leader-sequence $'leader = "Ctrl-a"\n' устарело '<leader><leader>'
  km_clean "$dir/end"
  conclude "$item" "отказ keymap_conflict с отпечатком (layout.equal Cmd-k на таблице по умолчанию, у последнего — <leader><leader>), правка руками, keymap bind --replace --base <прежний отпечаток>: $SEEN; записанное подтверждение несёт прежний отпечаток, устаревшее — keymap_conflict со stale true и новым отпечатком, файл не изменён"
}

# Возврат к умолчанию: layout.zoom на Space u, затем Ctrl-w z.
item_bind_default() {
  local item=bind-default dir="$run/bind-default"
  failures=()
  log "== $item"
  km_clean "$dir/start"
  if km_ok "$dir/away" "Space u" bind layout.zoom "Space u" &&
    km_ok "$dir/back" "Ctrl-w z" bind layout.zoom "Ctrl-w z"; then
    km_is "$dir/back.stdout" 'join(",", of("layout.zoom")) eq "navigation|Ctrl-w z" && (grep { $_->{sequence} eq "Ctrl-w z" && $_->{source} eq "default" } @{$k->{bindings}})' ||
      failures+=("после возврата: $(km_text "$dir/back.stdout" layout.zoom)")
    if [[ -e "$kfile" ]] && grep -qF 'layout.zoom' "$kfile"; then
      failures+=("в keymap.toml осталась строка цели: $(tr '\n' '|' <"$kfile")")
    fi
    if [[ -e "$kfile" ]] && grep -qF '"Ctrl-w z"' "$kfile"; then
      failures+=("в keymap.toml осталась строка Ctrl-w z: $(tr '\n' '|' <"$kfile")")
    fi
  fi
  km_clean "$dir/end"
  conclude "$item" "keymap bind layout.zoom «Space u», затем «Ctrl-w z»: цель снова с одним умолчанием navigation Ctrl-w z из default, в keymap.toml нет строк layout.zoom и строки «\"Ctrl-w z\" = false»"
}

# Снятие palette.open при ручной [global] «Cmd-k» = history.forward: Cmd-k не трогается.
item_unbind_masked() {
  local item=unbind-masked dir="$run/unbind-masked"
  failures=()
  log "== $item"
  km_clean "$dir/start"
  km_focus "$dir" start
  km_put "$dir/file" $'[global]\n"Cmd-k" = "history.forward"\n'
  km_reload "$dir/file-reload"
  km_is "$dir/file-reload.stdout" '(rows("global", "Cmd-k"))[0] eq "history.forward"' ||
    fatal "условие пункта: ручная строка Cmd-k не применена: $(oneline "$dir/file-reload.stdout")"
  if km_ok "$dir/unbind" "keymap unbind" unbind palette.open; then
    km_is "$dir/unbind.stdout" '!of("palette.open") && (rows("global", "Cmd-k"))[0] eq "history.forward" && !rows("navigation", "Space Space")' ||
      failures+=("после снятия: $(km_text "$dir/unbind.stdout" palette.open); Cmd-k — $(km_text "$dir/unbind.stdout" history.forward)")
    ! grep -qxF '"Cmd-k" = false' "$kfile" || failures+=("в keymap.toml строка «\"Cmd-k\" = false»")
    grep -qxF '"Cmd-k" = "history.forward"' "$kfile" || failures+=("ручная строка Cmd-k изменена: $(tr '\n' '|' <"$kfile")")
    send "$dir" "$K_SPACE"
    wk_check "$dir" space "[\"Space\"]" Space нет "Space"
    if press "$dir" cmd-k history.forward "$K_K" command; then
      :
    else
      failures+=("Cmd-k: $WHY")
    fi
  fi
  km_clean "$dir/end"
  km_focus "$dir" end
  conclude "$item" "ручная [global] «Cmd-k» = history.forward; keymap unbind palette.open: строк palette.open нет, Cmd-k — history.forward, строки «\"Cmd-k\" = false» нет, ручная строка прежняя; подсказка [Space] без продолжения Space; Cmd-k — квитанция history.forward от key"
}

# Своя привязка-препятствие: ручная [navigation] «Cmd-g» = palette.open, запись «Cmd-g x» той же цели.
item_bind_own_prefix() {
  local item=bind-own-prefix dir="$run/bind-own-prefix" n
  failures=()
  log "== $item"
  km_clean "$dir/start"
  km_focus "$dir" start
  km_put "$dir/file" $'[navigation]\n"Cmd-g" = "palette.open"\n'
  km_reload "$dir/file-reload"
  km_is "$dir/file-reload.stdout" '(rows("navigation", "Cmd-g"))[0] eq "palette.open"' ||
    fatal "условие пункта: ручная строка Cmd-g не применена: $(oneline "$dir/file-reload.stdout")"
  if km_refused "$dir/plain" "без --replace" keymap_conflict bind palette.open "Cmd-g x"; then
    jv "$dir/plain.stdout" 'error.details.effects.conflicts[sequence=Cmd-g]' >"$dir/own" 2>/dev/null || true
    [[ "$(jv "$dir/plain.stdout" 'error.details.effects.conflicts[sequence=Cmd-g].context' 2>/dev/null || echo нет)" == navigation &&
      "$(jv "$dir/plain.stdout" 'error.details.effects.conflicts[sequence=Cmd-g].own' 2>/dev/null || echo нет)" == true ]] ||
      failures+=("без --replace: набор не называет свою привязку navigation Cmd-g: $(jv "$dir/plain.stdout" error.details.effects.conflicts 2>/dev/null || echo нет)")
  fi
  if km_ok "$dir/replace" "--replace" bind palette.open "Cmd-g x" --replace; then
    km_is "$dir/replace.stdout" '(rows("global", "Cmd-g x"))[0] eq "palette.open" && !rows("navigation", "Cmd-g")' ||
      failures+=("--replace: $(km_text "$dir/replace.stdout" palette.open)")
    mark_receipts "$dir/keys.before"
    send "$dir" "$K_G" command
    wk_wait "$dir/cmd-g.wk" '["Cmd-g"]' || failures+=("Cmd-g: $WHY")
    n="$(action_count "$dir/cmd-g.count" palette.open)"
    [[ "$n" == 0 ]] || failures+=("Cmd-g: квитанций palette.open — $n до x")
    send "$dir" "$K_X"
    if wait_read "$dir/x.overlay" "палитра открыта" "ui overlay" overlay_kind palette; then
      n="$(action_count "$dir/x.count" palette.open)"
      [[ "$n" == 1 ]] || failures+=("Cmd-g x: квитанций palette.open от key — $n, ожидалась одна")
    else
      failures+=("Cmd-g x: $WHY")
    fi
    send "$dir" "$K_ESC"
    wait_read "$dir/esc.overlay" "наложения нет" "ui overlay" overlay_kind null || fatal "$item: Esc не закрыл палитру: $WHY"
  fi
  km_clean "$dir/end"
  km_focus "$dir" end
  conclude "$item" "ручная [navigation] «Cmd-g» = palette.open; keymap bind palette.open «Cmd-g x» — keymap_conflict, набор называет свою (own) привязку navigation Cmd-g; с --replace — global Cmd-g x, строки navigation Cmd-g нет; Cmd-g — подсказка [Cmd-g] без квитанции, x — палитра открыта, одна квитанция palette.open от key; Esc закрыл палитру"
}
# Вид наложения ui.overlay: overlay_kind <вид|null> <файл>.
overlay_kind() {
  [[ "$(jv "$2" ok.ui.overlay.kind 2>/dev/null || echo нет)" == "$1" ]]
}

# Поле дерева tree --all на любой глубине: active — active_workspace, first — id первого воркспейса списка workspaces.
tree_field() {
  /usr/bin/perl -MJSON::PP -e 'my $want = shift; local $/; my $v = JSON::PP->new->utf8->decode(<STDIN>);
    my @q = ($v);
    while (@q) {
      my $n = shift @q;
      if (ref $n eq "HASH") {
        if ($want eq "active" && defined $n->{active_workspace} && !ref $n->{active_workspace}) { print "$n->{active_workspace}\n"; exit 0 }
        if ($want eq "first" && ref $n->{workspaces} eq "ARRAY" && @{$n->{workspaces}}) {
          my $w = $n->{workspaces}[0]; print((ref $w eq "HASH" ? $w->{id} : $w), "\n"); exit 0 }
        push @q, values %$n;
      } elsif (ref $n eq "ARRAY") { push @q, @$n }
    }
    print "нет\n"' "$2" <"$1" 2>/dev/null || echo нет
}
tree_active() {
  [[ "$(tree_field "$2" active)" == "$1" ]]
}

# Привязка вне редактора: Cmd-1 и ручная привязка с args вне таблицы; при пустом keymap.toml — свободная Space q.
item_bind_foreign() {
  local item=bind-foreign dir="$run/bind-foreign" flag first start
  failures=()
  log "== $item"
  km_clean "$dir/start"
  km_focus "$dir" start
  for flag in "" --replace; do
    if km_refused "$dir/cmd1$flag" "Cmd-1 $flag" keymap_foreign_binding bind layout.equal Cmd-1 $flag; then
      [[ "$(jv "$dir/cmd1$flag.stdout" error.details.binding.action 2>/dev/null || echo нет)|$(jv "$dir/cmd1$flag.stdout" error.details.binding.args.index 2>/dev/null || echo нет)|$(jv "$dir/cmd1$flag.stdout" error.details.binding.context 2>/dev/null || echo нет)" == "workspace.focus.index|1|global" ]] ||
        failures+=("Cmd-1 $flag: привязка отказа — $(jv "$dir/cmd1$flag.stdout" error.details.binding 2>/dev/null || echo нет)")
    fi
  done
  km_put "$dir/file" $'[navigation]\n"Space y" = { action = "workspace.focus.index", args = { index = 2 } }\n'
  km_reload "$dir/file-reload"
  km_is "$dir/file-reload.stdout" '(rows("navigation", "Space y"))[0] eq "workspace.focus.index"' ||
    fatal "условие пункта: ручная строка Space y не применена: $(oneline "$dir/file-reload.stdout")"
  for flag in "" --replace; do
    if km_refused "$dir/args$flag" "Space y $flag" keymap_foreign_binding bind layout.equal "Space y" $flag; then
      [[ "$(jv "$dir/args$flag.stdout" error.details.binding.action 2>/dev/null || echo нет)|$(jv "$dir/args$flag.stdout" error.details.binding.args.index 2>/dev/null || echo нет)|$(jv "$dir/args$flag.stdout" error.details.binding.context 2>/dev/null || echo нет)" == "workspace.focus.index|2|navigation" ]] ||
        failures+=("Space y $flag: привязка отказа — $(jv "$dir/args$flag.stdout" error.details.binding 2>/dev/null || echo нет)")
    fi
  done
  km_clean "$dir/mid"
  ctl "$profile" "$dir/tree" --json tree --all || fatal "$item: tree не прочитан"
  first="$(tree_field "$dir/tree.stdout" first)"
  [[ -n "$first" && "$first" != нет ]] || fatal "$item: в tree нет воркспейсов: $(oneline "$dir/tree.stdout")"
  start="$ws"
  [[ "$first" != "$ws" ]] || start="$ws2"
  core_cmd "$profile" "$dir/ws-start" workspace focus --target "$start" --all || fatal "$item: $WHY"
  wait_read "$dir/ws-start-tree" "активен $start" "tree --all" tree_active "$start" || fatal "$item: $WHY"
  if press "$dir" cmd-1 workspace.focus.index "$K_ONE" command; then
    [[ "$OUTCOME" == ok ]] || failures+=("Cmd-1: workspace.focus.index отказало: $OUTCOME")
    wait_read "$dir/cmd-1-tree" "активен первый воркспейс $first" "tree --all" tree_active "$first" ||
      failures+=("Cmd-1: $WHY")
  else
    failures+=("Cmd-1: $WHY")
  fi
  core_cmd "$profile" "$dir/ws-back" workspace focus --target "$ws" --all || fatal "$item: $WHY"
  wait_read "$dir/ws-back-tree" "активен $ws" "tree --all" tree_active "$ws" || fatal "$item: $WHY"
  : >"$kfile"
  if km_ok "$dir/empty" "Space q при пустом keymap.toml" bind layout.equal "Space q"; then
    grep -qxF '"Space q" = "layout.equal"' "$kfile" || failures+=("Space q: строки нет в keymap.toml: $(tr '\n' '|' <"$kfile")")
    km_is "$dir/empty.stdout" '(rows("navigation", "Space q"))[0] eq "layout.equal"' ||
      failures+=("Space q: $(km_text "$dir/empty.stdout" layout.equal)")
  fi
  km_clean "$dir/end"
  km_focus "$dir" end
  conclude "$item" "keymap bind layout.equal Cmd-1 с --replace и без — keymap_foreign_binding с привязкой global Cmd-1 workspace.focus.index {index: 1}; ручная navigation «Space y» = workspace.focus.index {index: 2}: запись Space y с --replace и без — keymap_foreign_binding с этой привязкой; файл каждый раз прежний; Cmd-1 из другого воркспейса — квитанция workspace.focus.index от key без отказа, активен первый воркспейс tree; при пустом keymap.toml запись Space q прошла"
}

# --- раздел «Клавиши» (план keymap-editor, этап 4) ---

# Видимые строки списка содержимого панели SP из чтения ui.inspect, по строке на строку списка: «id, название,
# подпись, подписи плашек через пробел, текст справа» через табуляцию; «-» — части нет.
KEYS_ROWS_PERL='use utf8; binmode STDOUT, ":encoding(UTF-8)"; my ($list) = @ARGV; local $/;
  my $v = eval { JSON::PP->new->utf8->decode(<STDIN>) } or exit 1;
  my %c = map { $_->{id} => $_ } @{ $v->{ok}{ui}{inspect}{components} // [] };
  my $l = $c{$list} or exit 1;
  my $label = sub { my $n = $c{$_[0]}; defined $n && defined $n->{label} && $n->{label} ne "" ? $n->{label} : "-" };
  for my $r (@{ $l->{state}{virtual_list}{visible} // [] }) {
    my $p = "$list.row.$r->{id}";
    my @k;
    for (my $n = 1; $c{"$p.key.$n"}; $n++) { push @k, $label->("$p.key.$n") }
    print join("\t", $r->{id}, $label->("$p.label"), $label->("$p.sub"), @k ? join(" ", @k) : "-",
      $label->("$p.trail")), "\n";
  }'
keys_rows() {
  /usr/bin/perl -MJSON::PP -e "$KEYS_ROWS_PERL" "layout.panel.$SP.content" <"$1" 2>/dev/null
}

# Ожидаемые строки по чтению query.keymap: для каждой строки KEYS_ROWS — «id, подписи плашек, текст справа» через
# табуляцию. Плашки — привязки цели (действие и равные args) по слотам global, navigation, input в порядке таблицы
# по правилу K.kbd: Ctrl — своя плашка, ⌥⇧⌘ — знаки в плашке клавиши, буква при знаке прописная; без привязок —
# «-» и «Не назначено».
KEYS_EXPECT_PERL='use utf8; binmode STDOUT, ":encoding(UTF-8)"; local $/;
  my $r = JSON::PP->new->utf8->decode(<STDIN>);
  my $k = $r->{ok}{keymap} // $r->{ok}{keymap_edit}{keymap} // {};
  my $j = JSON::PP->new->canonical;
  my %name = (Esc => "esc", Enter => "⏎", Up => "↑", Down => "↓", Left => "←", Right => "→");
  my $badges = sub { my @out;
    for my $chord (split / /, $_[0]) {
      my ($key, %held) = ($chord);
      while ($key =~ /^(Ctrl|Alt|Shift|Cmd)-(.+)$/) { $held{$1} = 1; $key = $2 }
      push @out, "Ctrl" if $held{Ctrl};
      my $signs = join "", map { $held{$_->[0]} ? $_->[1] : "" } (["Alt", "⌥"], ["Shift", "⇧"], ["Cmd", "⌘"]);
      push @out, $signs . ($name{$key} // ($signs ne "" && length($key) == 1 ? uc $key : $key));
    }
    @out };
  my $none = $ENV{KEYS_NONE}; utf8::decode($none);
  for my $id (split /\n/, $ENV{KEYS_IDS}) {
    my ($action, $args) = split / /, $id, 2;
    my @b;
    for my $context (qw(global navigation input)) {
      for my $x (@{ $k->{bindings} // [] }) {
        next unless $x->{context} eq $context && $x->{action} eq $action;
        my $got = defined $x->{args} ? $j->encode($x->{args}) : undef;
        next unless defined $args ? defined $got && $got eq $args : !defined $got;
        push @b, $badges->($x->{sequence});
      }
    }
    print join("\t", $id, @b ? (join(" ", @b), "-") : ("-", $none)), "\n";
  }'
keys_expect() {
  KEYS_IDS="$(printf '%s\n' "${KEYS_ROWS[@]}")" KEYS_NONE="$NOT_BOUND" \
    /usr/bin/perl -MJSON::PP -e "$KEYS_EXPECT_PERL" <"$1"
}

# Поле строки id видимой части списка: keys_field <id> <номер поля keys_rows> <файл>; «нет» — строки нет.
keys_field() {
  keys_rows "$3" | awk -F'\t' -v id="$1" -v f="$2" '$1 == id { print $f; found = 1; exit } END { if (!found) print "нет" }'
}
keys_count() {
  comp "$1" "layout.panel.$SP.content" state.virtual_list.count 2>/dev/null || echo нет
}
# Проверки ui.inspect раздела: строка с плашками или «Не назначено», курсор на строке с привязками, поле с текстом
# или пустое, ввод в поле, список сужен (строка want есть, строки absent нет, строк меньше полного списка), список
# полный.
row_badges() {
  [[ "$(keys_field "$1" 4 "$3")" == "$2" ]]
}
row_unbound() {
  [[ "$(keys_field "$1" 5 "$2")" == "$NOT_BOUND" && "$(keys_field "$1" 4 "$2")" == - ]]
}
row_on() {
  local trail
  trail="$(keys_field "$1" 5 "$2")"
  [[ "$(list_sel content "$2")" == "$1" && "$trail" != нет && "$trail" != "$NOT_BOUND" ]]
}
field_is() {
  [[ "$(comp "$2" "layout.panel.$SP.query.field" state.text_field.value 2>/dev/null || echo нет)" == "$1" ]]
}
field_empty() {
  field_is "" "$1"
}
field_focused() {
  [[ "$(comp "$2" "layout.panel.$SP.query.field" first_responder 2>/dev/null || echo нет)" == "$1" ]]
}
narrowed() {
  local count
  count="$(keys_count "$3")"
  [[ "$count" =~ ^[0-9]+$ ]] && ((count > 0 && count < ${#KEYS_ROWS[@]})) &&
    [[ "$(keys_field "$1" 1 "$3")" == "$1" && "$(keys_field "$2" 1 "$3")" == нет ]]
}
full_list() {
  [[ "$(keys_count "$1")" == "${#KEYS_ROWS[@]}" ]]
}
keys_text() {
  printf 'строк %s, курсор %s, поле «%s», видимые: %s' "$(keys_count "$1")" "$(list_sel content "$1")" \
    "$(comp "$1" "layout.panel.$SP.query.field" state.text_field.value 2>/dev/null || echo нет)" \
    "$(keys_rows "$1" | cut -f 1,4,5 | tr '\t\n' '/;' | cut -c 1-400)"
}
# Баннер раздела: подпись одного из узлов баннера содержит текст.
banner_has() {
  /usr/bin/perl -MJSON::PP -e 'use utf8; my ($base, $want) = @ARGV; utf8::decode($want); local $/;
    my $v = eval { JSON::PP->new->utf8->decode(<STDIN>) } or exit 1;
    for (@{ $v->{ok}{ui}{inspect}{components} // [] }) {
      exit 0 if index($_->{id}, $base) == 0 && $_->{visible} && index($_->{label} // "", $want) >= 0;
    }
    exit 1' "layout.panel.$SP.banner" "$1" <"$2" 2>/dev/null
}

# Панель настроек основного профиля в центре области a-main: PanelId — в SP. Отказ — ошибка исполнения.
keys_panel() {
  core_cmd "$profile" "$1/panel" panel open settings --all || fatal "условие пункта: panel open settings: $WHY"
  SP="$(jv "$1/panel.stdout" ok.value.panel 2>/dev/null || echo нет)"
  [[ "$SP" != нет ]] || fatal "условие пункта: panel open settings не назвал панель: $(oneline "$1/panel.stdout")"
  wait_part "$1/panel-part" center 0 || fatal "условие пункта: $WHY"
}

# Раздел «Клавиши» в содержимом с запросом поля (settings.cursor из CLI), фокус на панели в Навигации:
# keys_open <каталог> <имя> <запрос>. Курсор — первая показанная строка. Отказ — ошибка исполнения.
keys_open() {
  local dir="$1" name="$2" query="$3"
  core_cmd "$profile" "$dir/$name" panel command "$SP" settings.cursor \
    --args "{\"section\":\"keys\",\"area\":\"content\",\"query\":\"$query\"}" --all ||
    fatal "условие пункта: settings.cursor: $WHY"
  wait_data "$dir/$name.data" keys content - || fatal "условие пункта: $WHY ($(data_text "$dir/$name.data.stdout"))"
  focus_panel "$dir" "$name-focus" "$SP"
  wait_ui "$dir/$name.field" "раздел «Клавиши», поле «${query}»" field_is "$query" ||
    fatal "условие пункта: $WHY ($(keys_text "$dir/$name.field.stdout"))"
}

# Запрос поля снят, раздел «Общие» в списке: keys_reset <каталог> <имя>. Отказ — ошибка исполнения.
keys_reset() {
  core_cmd "$profile" "$1/reset-$2" panel command "$SP" settings.cursor \
    --args '{"section":"general","area":"list","row":"workbench"}' --all || fatal "$item: settings.cursor: $WHY"
  wait_data "$1/reset-$2.data" general list workbench || fatal "$item: $WHY"
}

# Все строки списка по страницам Ctrl-d от первой строки: keys_walk <каталог>; строки без повторов по порядку —
# в <каталог>/walk.rows, число строк списка — в KEYS_COUNT. Иначе WHY.
KEYS_COUNT=""
keys_walk() {
  local dir="$1" n=0 got sel
  : >"$dir/walk.all"
  ui_read "$profile" "$dir/walk-0" inspect || {
    WHY="ui.inspect не прочитан"
    return 1
  }
  KEYS_COUNT="$(keys_count "$dir/walk-0.stdout")"
  [[ "$KEYS_COUNT" =~ ^[0-9]+$ ]] || {
    WHY="у списка нет числа строк: $KEYS_COUNT"
    return 1
  }
  keys_rows "$dir/walk-0.stdout" >>"$dir/walk.all"
  while :; do
    awk -F'\t' '!seen[$1]++' "$dir/walk.all" >"$dir/walk.rows"
    got="$(wc -l <"$dir/walk.rows" | tr -d ' ')"
    ((got < KEYS_COUNT)) || return 0
    ((n < 30)) || {
      WHY="за 30 страниц собрано $got строк из $KEYS_COUNT"
      return 1
    }
    sel="$(list_sel content "$dir/walk-$n.stdout")"
    n=$((n + 1))
    press "$dir" "walk-$n" list.page_down "$K_D" control || return 1
    [[ "$OUTCOME" == ok ]] || {
      WHY="Ctrl-d: отказ $OUTCOME"
      return 1
    }
    wait_ui "$dir/walk-$n" "курсор ушёл со строки $sel" sel_moved "$sel" || {
      WHY="Ctrl-d $n: $WHY, собрано $got строк из $KEYS_COUNT"
      return 1
    }
    keys_rows "$dir/walk-$n.stdout" >>"$dir/walk.all"
  done
}
sel_moved() {
  [[ "$(list_sel content "$2")" != "$1" ]]
}

# Раздел «Клавиши» с клавиатуры: строки списка по порядку таблицы целей, плашки слотов и «Не назначено» по
# query.keymap.
item_keys_list() {
  local item=keys-list dir="$run/keys-list" diff
  failures=()
  log "== $item"
  km_clean "$dir/start"
  keys_panel "$dir"
  keys_reset "$dir" start
  to_section "$dir" keys || fatal "$item: $WHY"
  wait_ui "$dir/opened" "раздел «Клавиши»: пустое поле, полный список" all_of field_empty full_list ||
    failures+=("раздел «Клавиши»: $WHY ($(keys_text "$dir/opened.stdout"))")
  km_cmd "$dir/keymap" list
  [[ $CODE -eq 0 ]] || fatal "$item: query.keymap не прочитан: $(oneline "$dir/keymap.stdout")"
  keys_expect "$dir/keymap.stdout" >"$dir/expected" || fatal "$item: ожидание по query.keymap не построено"
  if keys_walk "$dir"; then
    [[ "$KEYS_COUNT" == "${#KEYS_ROWS[@]}" ]] ||
      failures+=("строк списка $KEYS_COUNT, в таблице целей ${#KEYS_ROWS[@]}")
    cut -f 1 "$dir/expected" >"$dir/expected.ids"
    cut -f 1 "$dir/walk.rows" >"$dir/walk.ids"
    diff="$(diff "$dir/expected.ids" "$dir/walk.ids" | grep '^[<>]' | head -n 8 | tr '\n' ';' || true)"
    [[ -z "$diff" ]] || failures+=("состав или порядок строк не как в таблице целей: $diff")
    cut -f 1,4,5 "$dir/walk.rows" >"$dir/walk.keys"
    diff="$(diff "$dir/expected" "$dir/walk.keys" | grep '^[<>]' | head -n 8 | tr '\n' ';' || true)"
    [[ -z "$diff" ]] || failures+=("плашки или «${NOT_BOUND}» не как в query.keymap: $diff")
  else
    failures+=("список: $WHY")
  fi
  keys_reset "$dir" end
  conclude "$item" "панель в центре, «Клавиши» с клавиатуры (h, j, l): строк $KEYS_COUNT — все строки таблицы целей по порядку (открытия панелей по порядку реестра, две строки layout.split), собраны страницами Ctrl-d; у каждой строки плашки по привязкам query.keymap слотов global, navigation, input по правилу K.kbd, у строк без привязок — «${NOT_BOUND}» без плашек"
}

# Отбор поля «Найти команду»: имя действия и клавиша — набором после i, название и группа — запросом
# settings.cursor (кириллицу keystroke не набирает); Esc возвращает Навигацию списку с прежним запросом.
item_keys_search() {
  local item=keys-search dir="$run/keys-search" n spec query want absent
  failures=()
  log "== $item"
  km_clean "$dir/start"
  keys_panel "$dir"
  keys_open "$dir" open ""
  wait_ui "$dir/full" "полный список" full_list || fatal "условие пункта: $WHY ($(keys_text "$dir/full.stdout"))"
  if press "$dir" i settings.find "$K_I"; then
    [[ "$OUTCOME" == ok ]] || failures+=("i: отказ $OUTCOME")
    wait_mode "$dir/i.mode" input || failures+=("i: $WHY")
    wait_ui "$dir/i.field" "ввод в поле" field_focused true || failures+=("i: $WHY")
    type_text "$dir" layout.toggle || failures+=("набор layout.toggle: $(tail -n 1 "$dir/keys.log")")
    wait_ui "$dir/action" "отбор по имени действия: layout.toggle.bottom есть, palette.open нет" \
      all_of "field_is layout.toggle" "narrowed layout.toggle.bottom palette.open" ||
      failures+=("имя действия: $WHY ($(keys_text "$dir/action.stdout"))")
    for ((n = 1; n <= 13; n++)); do
      send "$dir" "$K_DELETE"
    done
    wait_ui "$dir/cleared" "поле пусто, список полный" all_of field_empty full_list ||
      failures+=("Delete: $WHY ($(keys_text "$dir/cleared.stdout"))")
    type_text "$dir" Cmd-j || failures+=("набор Cmd-j: $(tail -n 1 "$dir/keys.log")")
    wait_ui "$dir/key" "отбор по клавише: layout.toggle.bottom есть, palette.open нет" \
      all_of "field_is Cmd-j" "narrowed layout.toggle.bottom palette.open" ||
      failures+=("клавиша: $WHY ($(keys_text "$dir/key.stdout"))")
    send "$dir" "$K_ESC"
    wait_read "$dir/esc.mode" "фокус у панели $SP в режиме navigation" "ui mode get" focus_on "$SP" ||
      failures+=("Esc: $WHY")
    wait_ui "$dir/esc" "поле без ввода, прежний запрос и суженный список" all_of "field_focused false" \
      "field_is Cmd-j" "narrowed layout.toggle.bottom palette.open" ||
      failures+=("Esc: $WHY ($(keys_text "$dir/esc.stdout"))")
    if press "$dir" esc-j list.down "$K_J"; then
      [[ "$OUTCOME" == ok ]] || failures+=("j после Esc: отказ $OUTCOME")
      wait_ui "$dir/esc-j.field" "поле прежнее после j" all_of "field_focused false" "field_is Cmd-j" ||
        failures+=("j после Esc: $WHY ($(keys_text "$dir/esc-j.field.stdout"))")
    else
      failures+=("j после Esc: $WHY")
    fi
  else
    failures+=("i: $WHY")
  fi
  for spec in "title|Метки перехода|hints.open|palette.open" "group|Оформление|ui.appearance.dark|palette.open"; do
    IFS='|' read -r n query want absent <<<"$spec"
    keys_open "$dir" "$n" "$query"
    wait_ui "$dir/$n.rows" "отбор «${query}»: $want есть, $absent нет" narrowed "$want" "$absent" ||
      failures+=("«${query}»: $WHY ($(keys_text "$dir/$n.rows.stdout"))")
  done
  keys_reset "$dir" end
  conclude "$item" "i — settings.find от key, режим input, ввод в поле; «layout.toggle» (имя действия) и «Cmd-j» (клавиша) набором — список сужен: строка layout.toggle.bottom есть, palette.open нет, строк меньше ${#KEYS_ROWS[@]}; Delete до пустого поля — полный список; Esc — Навигация, фокус у панели, поле без ввода, запрос и суженный список прежние, j — list.down от key списку, поле прежнее; запросом settings.cursor «Метки перехода» (название) — hints.open, «Оформление» (группа) — ui.appearance.dark, palette.open нет"
}

# Правка keymap.toml руками, keymap reload и запись из CLI при открытом разделе: строка layout.zoom показывает новые
# клавиши без перезапуска.
item_keys_follows_file() {
  local item=keys-follows-file dir="$run/keys-follows-file" want text
  failures=()
  log "== $item"
  km_clean "$dir/start"
  keys_panel "$dir"
  keys_open "$dir" open layout.zoom
  wait_ui "$dir/before" "layout.zoom — Ctrl w z" row_badges layout.zoom "Ctrl w z" ||
    fatal "условие пункта: $WHY ($(keys_text "$dir/before.stdout"))"
  for text in $'[navigation]\n"Space y" = "layout.zoom"\n' $'[navigation]\n"Ctrl-w z" = false\n"Space u" = "layout.zoom"\n'; do
    km_put "$dir/hand" "$text"
    km_reload "$dir/hand-reload"
    want="$(keys_expect "$dir/hand-reload.stdout" | awk -F'\t' '$1 == "layout.zoom" { print $2 }')"
    [[ "$want" == *Space* ]] || failures+=("правка «$(printf '%s' "$text" | tr '\n' '|')»: query.keymap без Space-привязки layout.zoom: $(km_text "$dir/hand-reload.stdout" layout.zoom)")
    wait_ui "$dir/hand-row" "layout.zoom — $want" row_badges layout.zoom "$want" ||
      failures+=("правка «$(printf '%s' "$text" | tr '\n' '|')»: $WHY ($(keys_text "$dir/hand-row.stdout"))")
  done
  if km_ok "$dir/unbind" "keymap unbind" unbind layout.zoom; then
    wait_ui "$dir/unbind-row" "layout.zoom — «${NOT_BOUND}»" row_unbound layout.zoom ||
      failures+=("keymap unbind: $WHY ($(keys_text "$dir/unbind-row.stdout"))")
  fi
  km_clean "$dir/end"
  wait_ui "$dir/end-row" "layout.zoom снова Ctrl w z" row_badges layout.zoom "Ctrl w z" ||
    failures+=("без файла: $WHY ($(keys_text "$dir/end-row.stdout"))")
  keys_reset "$dir" end
  conclude "$item" "раздел открыт с запросом layout.zoom (Ctrl w z): правка руками «Space y» и затем «Ctrl-w z = false, Space u» с keymap reload — строка показывает плашки по новой таблице, keymap unbind из CLI — «${NOT_BOUND}», без файла — снова Ctrl w z; без перезапуска владельца"
}

# Раздел в правой, левой и нижней зонах: представление по зоне и ширине, x снимает привязку строки под курсором.
item_keys_zones() {
  local item=keys-zones dir="$run/keys-zones" spec zone target want seen=""
  failures=()
  log "== $item"
  km_clean "$dir/start"
  keys_panel "$dir"
  for spec in "right layout.grow" "left layout.shrink" "bottom layout.narrower"; do
    zone="${spec%% *}"
    target="${spec#* }"
    core_cmd "$profile" "$dir/to-$zone" panel move "$SP" --zone "$zone" --workspace "$ws" || fatal "условие пункта: $WHY"
    wait_part "$dir/$zone-part" "$zone" "$REV" || fatal "условие пункта: $WHY"
    keys_open "$dir" "$zone-open" "$target"
    want="$(face_want "$P_ZONE" "$P_SIZE" "$P_W")"
    wait_ui "$dir/$zone-face" "представление $want, содержимое «Клавиш»" face_is "$want" content ||
      failures+=("$zone: $WHY ($(face_text "$dir/$zone-face.stdout"))")
    if ! wait_ui "$dir/$zone-row" "курсор на $target с привязкой" row_on "$target"; then
      failures+=("$zone: $WHY ($(keys_text "$dir/$zone-row.stdout"))")
    elif press "$dir" "$zone-x" settings.unbind "$K_X"; then
      [[ "$OUTCOME" == ok ]] || failures+=("$zone: x — отказ $OUTCOME")
      wait_ui "$dir/$zone-x.row" "$target — «${NOT_BOUND}»" row_unbound "$target" ||
        failures+=("$zone: x: $WHY ($(keys_text "$dir/$zone-x.row.stdout"))")
      km_cmd "$dir/$zone-x.km" list
      km_is "$dir/$zone-x.km.stdout" "!of('$target')" ||
        failures+=("$zone: x: $(km_text "$dir/$zone-x.km.stdout" "$target")")
    else
      failures+=("$zone: x: $WHY")
    fi
    seen="${seen:+$seen; }$zone $P_SIZE ${P_W}×${P_H} — $want, x снял $target"
    km_clean "$dir/$zone-clean"
  done
  core_cmd "$profile" "$dir/to-center" panel move "$SP" --zone center --workspace "$ws" || fatal "$item: $WHY"
  wait_part "$dir/center-back" center "$REV" || fatal "$item: $WHY"
  keys_reset "$dir" end
  conclude "$item" "по query.layout и ui.inspect: $seen; в каждой зоне раздел «Клавиши» в содержимом с представлением по зоне и ширине, x — settings.unbind от key, строка «${NOT_BOUND}», в query.keymap строк цели нет"
}

# x на строке с клавишами и на mode.navigation — клавишей и panel command settings.unbind из CLI.
item_unbind() {
  local item=unbind dir="$run/unbind" code
  failures=()
  log "== $item"
  km_clean "$dir/start"
  keys_panel "$dir"
  keys_open "$dir" zoom layout.zoom
  wait_ui "$dir/zoom-row" "курсор на layout.zoom с привязкой" row_on layout.zoom ||
    fatal "условие пункта: $WHY ($(keys_text "$dir/zoom-row.stdout"))"
  if press "$dir" x-zoom settings.unbind "$K_X"; then
    [[ "$OUTCOME" == ok ]] || failures+=("x на layout.zoom: отказ $OUTCOME")
    wait_ui "$dir/x-zoom.row" "layout.zoom — «${NOT_BOUND}», баннер о снятии" all_of "row_unbound layout.zoom" \
      "banner_has $UNBOUND_NOTE" || failures+=("x на layout.zoom: $WHY ($(keys_text "$dir/x-zoom.row.stdout"))")
    km_cmd "$dir/x-zoom.km" list
    km_is "$dir/x-zoom.km.stdout" '!of("layout.zoom")' ||
      failures+=("x на layout.zoom: $(km_text "$dir/x-zoom.km.stdout" layout.zoom)")
    grep -qxF '"Ctrl-w z" = false' "$kfile" || failures+=("x на layout.zoom: в keymap.toml нет «\"Ctrl-w z\" = false»")
    mark_receipts "$dir/dead.before"
    send "$dir" "$K_W" control
    send "$dir" "$K_Z"
    send "$dir" "$K_J"
    if receipt_is "$dir" dead list.down key; then
      [[ "$(zone_zoomed "$dir/dead.layout")" == null ]] || failures+=("Ctrl-w z после снятия развернул панель")
    else
      failures+=("Ctrl-w z, затем j: $WHY")
    fi
  else
    failures+=("x на layout.zoom: $WHY")
  fi
  keys_open "$dir" exit mode.navigation
  wait_ui "$dir/exit-row" "курсор на mode.navigation с привязкой" row_on mode.navigation ||
    fatal "условие пункта: $WHY ($(keys_text "$dir/exit-row.stdout"))"
  km_save "$dir/exit"
  if press "$dir" x-exit settings.unbind "$K_X"; then
    wait_ui "$dir/x-exit.note" "«${EXIT_REFUSAL}» в строке статуса" note_is "$EXIT_REFUSAL" "" ||
      failures+=("x на mode.navigation: $WHY ($(note_text "$dir/x-exit.note.stdout"))")
    row_on mode.navigation "$dir/x-exit.note.stdout" ||
      failures+=("x на mode.navigation: строка изменилась: $(keys_text "$dir/x-exit.note.stdout")")
  else
    failures+=("x на mode.navigation: $WHY")
  fi
  same_file "$KM_BEFORE" "x на mode.navigation"
  km_cmd "$dir/x-exit.km" list
  km_is "$dir/x-exit.km.stdout" '(rows("input", "Ctrl-\\"))[0] eq "mode.navigation"' ||
    failures+=("x на mode.navigation: $(km_text "$dir/x-exit.km.stdout" mode.navigation)")
  km_clean "$dir/mid"
  keys_open "$dir" equal layout.equal
  wait_ui "$dir/equal-row" "курсор на layout.equal с привязкой" row_on layout.equal ||
    fatal "условие пункта: $WHY ($(keys_text "$dir/equal-row.stdout"))"
  if core_cmd "$profile" "$dir/cli-equal" panel command "$SP" settings.unbind --all; then
    wait_ui "$dir/cli-equal.row" "layout.equal — «${NOT_BOUND}»" row_unbound layout.equal ||
      failures+=("CLI на layout.equal: $WHY ($(keys_text "$dir/cli-equal.row.stdout"))")
    km_cmd "$dir/cli-equal.km" list
    km_is "$dir/cli-equal.km.stdout" '!of("layout.equal")' ||
      failures+=("CLI на layout.equal: сразу после ответа $(km_text "$dir/cli-equal.km.stdout" layout.equal)")
  else
    failures+=("CLI на layout.equal: $WHY")
  fi
  km_clean "$dir/mid2"
  keys_open "$dir" exit2 mode.navigation
  wait_ui "$dir/exit2-row" "курсор на mode.navigation с привязкой" row_on mode.navigation ||
    fatal "условие пункта: $WHY ($(keys_text "$dir/exit2-row.stdout"))"
  code=0
  ctl "$profile" "$dir/cli-exit" --json --timeout "$CTL_TIMEOUT_MS" panel command "$SP" settings.unbind --all || code=$?
  [[ $code -ne 0 && "$(jv "$dir/cli-exit.stdout" core_error.details.reason 2>/dev/null || echo нет)" == keymap_exit_chord &&
    "$(jv "$dir/cli-exit.stdout" core_error.message 2>/dev/null || echo нет)" == "$EXIT_REFUSAL" ]] ||
    failures+=("CLI на mode.navigation: код $code, ответ $(oneline "$dir/cli-exit.stdout")")
  [[ ! -e "$kfile" ]] || failures+=("CLI на mode.navigation: keymap.toml создан: $(tr '\n' '|' <"$kfile")")
  km_clean "$dir/end"
  keys_reset "$dir" end
  conclude "$item" "x на layout.zoom — settings.unbind от key, строка «${NOT_BOUND}», баннер «… ${UNBOUND_NOTE}», в query.keymap строк цели нет, в keymap.toml «\"Ctrl-w z\" = false»; Ctrl-w z затем j — первая квитанция list.down, панель не развёрнута; x на mode.navigation — «${EXIT_REFUSAL}» в строке статуса, строка, таблица и файл прежние; panel command settings.unbind из CLI на layout.equal — ответ с ревизией, строка «${NOT_BOUND}», таблица сразу после ответа без цели; на mode.navigation — отказ keymap_exit_chord с текстом, файла нет"
}
# Развёрнутая панель query.layout: zone_zoomed <prefix>; «?» — не прочитано.
zone_zoomed() {
  ctl "$profile" "$1" --json --timeout "$CTL_TIMEOUT_MS" layout get --all || {
    echo "?"
    return 0
  }
  jv "$1.stdout" ok.value.layout.zoomed 2>/dev/null || echo null
}

# --- запись и конфликт (план keymap-editor, этап 5) ---

# Sheet записи чтения ui.overlay одной строкой для причин: владелец, цель, аккорды, ошибка, ожидание, конфликты.
SHEET_TEXT_PERL='binmode STDOUT, ":utf8"; local $/;
  my $o = eval { JSON::PP->new->utf8->decode(<STDIN>)->{ok}{ui}{overlay} } or do { print "не прочитан\n"; exit };
  my $s = $o->{sheet} or do { print "sheet нет\n"; exit };
  my $k = $s->{keymap} // {};
  my @c = map { "$_->{context} $_->{sequence} $_->{action}" } @{ ($k->{effects} // {})->{conflicts} // [] };
  printf "sheet %s, цель %s, аккорды [%s], ошибка %s, ожидание %s%s\n", $s->{owner}, $k->{action} // "-",
    join(" ", @{ $k->{chords} // [] }), $k->{error} // "нет", ($k->{pending} ? "да" : "нет"),
    (@c ? ", конфликты: " . join("; ", @c) : "")'
sheet_text() {
  /usr/bin/perl -MJSON::PP -e "$SHEET_TEXT_PERL" <"$1" 2>/dev/null || echo "не прочитан"
}

# Проверки чтения ui.overlay: rec_is <владелец> <аккорды через пробел|*> — sheet владельца, запись не ждёт службу,
# аккорды равны («*» — не судить); rec_none — sheet нет; rec_pending — sheet записи ждёт ответа службы keymap;
# rec_error <текст> — sheet записи без ожидания с ошибкой text.
SHEET_PERL='my ($want, $chords) = @ARGV; local $/;
  my $o = JSON::PP->new->utf8->decode(<STDIN>)->{ok}{ui}{overlay} or exit 2;
  my $s = $o->{sheet};
  exit(defined $s ? 1 : 0) if $want eq "none";
  exit 1 unless $s && $s->{keymap};
  exit($s->{owner} eq "keymap-record" && $s->{keymap}{pending} ? 0 : 1) if $want eq "pending";
  exit 1 unless $s->{owner} eq $want && !$s->{keymap}{pending};
  exit 0 if $chords eq "*";
  exit(join(" ", @{ $s->{keymap}{chords} }) eq $chords ? 0 : 1)'
rec_is() {
  /usr/bin/perl -MJSON::PP -e "$SHEET_PERL" "$1" "$2" <"$3" 2>/dev/null
}
rec_none() {
  rec_is none - "$1"
}
rec_pending() {
  rec_is pending - "$1"
}
rec_error() {
  rec_is keymap-record '*' "$2" && [[ "$(jv "$2" ok.ui.overlay.sheet.keymap.error 2>/dev/null || echo нет)" == "$1" ]]
}

# Опрос ui.overlay до истинности проверки: rec_wait <prefix> <что ждём> <проверка> [аргумент…]; иначе WHY с
# составом sheet.
rec_wait() {
  local prefix="$1" what="$2"
  shift 2
  wait_read "$prefix" "$what" "ui overlay" "$@" || {
    WHY="за $MIRROR_MS мс ui.overlay не показал: $what ($(sheet_text "$prefix.stdout"))"
    return 1
  }
}

# r на строке под курсором раздела: квитанция settings.record от key и sheet записи с пустой записью; иначе WHY.
rec_open() {
  local dir="$1" name="$2"
  press "$dir" "$name" settings.record "$K_R" || return 1
  [[ "$OUTCOME" == ok ]] || {
    WHY="$name: r — отказ $OUTCOME"
    return 1
  }
  rec_wait "$dir/$name.sheet" "sheet записи с пустой записью" rec_is keymap-record "" || {
    WHY="$name: $WHY"
    return 1
  }
}

# Аккорд в открытый sheet записи и запись после него: rec_key <каталог> <имя> <аккорды после> <код> [модификатор…].
# Квитанции у захвата нет: свидетель — запись sheet в ui.overlay. Иначе WHY.
rec_key() {
  local dir="$1" name="$2" want="$3"
  shift 3
  send "$dir" "$@"
  rec_wait "$dir/$name.sheet" "запись [$want]" rec_is keymap-record "$want" || {
    WHY="$name: $WHY"
    return 1
  }
}

# Sheet записи или конфликта закрыт: Esc, если он открыт; отказ — ошибка исполнения, следующие клавиши ушли бы в
# захват.
rec_close() {
  local dir="$1" name="$2"
  ui_read "$profile" "$dir/$name.check" overlay || fatal "$item: ui.overlay не прочитан"
  rec_none "$dir/$name.check.stdout" && return 0
  send "$dir" "$K_ESC"
  rec_wait "$dir/$name" "sheet закрыт" rec_none || fatal "$item: Esc не закрыл sheet: $WHY"
}

# Элемент AX окон владельца с действием AXPress, накрывающий середину кадра x y w h (точки CG): наименьший по площади
# (как AX_CK_JS сценария conformance.sh). Указатель не двигается.
AX_AT_JS='function run(argv) {
  const [pid, x, y, w, h] = argv;
  const cx = Number(x) + Number(w) / 2, cy = Number(y) + Number(h) / 2;
  const proc = Application("System Events").processes.whose({unixId: Number(pid)})[0];
  const prop = (f) => { try { const v = f(); return v === undefined ? null : v; } catch (e) { return null; } };
  let found = null, area = Infinity;
  function walk(e, depth) {
    const p = prop(() => e.position()), s = prop(() => e.size());
    const covers = p && s && p[0] <= cx && cx <= p[0] + s[0] && p[1] <= cy && cy <= p[1] + s[1];
    if (covers && s[0] * s[1] <= area && prop(() => e.actions.byName("AXPress").name()) !== null) {
      found = e;
      area = s[0] * s[1];
    }
    if (depth >= 16 || (p && s && s[0] * s[1] > 0 && !covers)) return;
    let kids = [];
    try { kids = e.uiElements(); } catch (x) {}
    for (const k of kids) walk(k, depth + 1);
  }
  for (const win of proc.windows()) walk(win, 0);
  if (!found) throw new Error("нет элемента с AXPress в точке " + cx + " " + cy);
  found.actions.byName("AXPress").perform();
  return "press " + (prop(() => found.role()) || "?");
}'

# AXPress видимого узла ui.inspect с ключом сверки ck и подписью label: ck_press <prefix> <ck> <подпись>. Кадр узла —
# в точках окна с началом снизу слева, кадр окна — в точках экрана с началом снизу слева главного экрана. Иначе WHY.
ck_press() {
  local prefix="$1" ck="$2" label="$3" node wx wy h rx ry rw rh frame
  node="ok.ui.inspect.components[ck=$ck]"
  if ! ui_read "$profile" "$prefix.window" window || ! ui_read "$profile" "$prefix.inspect" inspect; then
    WHY="ui.window или ui.inspect не прочитан"
    return 1
  fi
  if [[ "$(jv "$prefix.inspect.stdout" "$node.visible" 2>/dev/null || echo нет)" != true ||
    "$(jv "$prefix.inspect.stdout" "ok.ui.inspect.components[ck=$ck.label].label" 2>/dev/null || echo нет)" != "$label" ]]; then
    WHY="в ui.inspect нет видимой кнопки $ck «${label}»"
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
  frame="$(awk -v wx="$wx" -v wy="$wy" -v h="$h" -v rx="$rx" -v ry="$ry" -v rw="$rw" -v rh="$rh" \
    'BEGIN { printf "%.1f %.1f %.1f %.1f", wx + rx, h - (wy + ry + rh), rw, rh }')"
  # shellcheck disable=SC2086
  osascript -l JavaScript -e "$AX_AT_JS" "$owner_pid" $frame >"$prefix.press.stdout" 2>"$prefix.press.stderr" || {
    WHY="AXPress кнопки $ck не выполнен: $(oneline "$prefix.press.stderr")"
    return 1
  }
}

# Видимый узел баннера раздела панели SP в чтении ui.inspect: код 0 — баннер показан.
banner_shown() {
  /usr/bin/perl -MJSON::PP -e 'my ($base) = @ARGV; local $/;
    my $v = eval { JSON::PP->new->utf8->decode(<STDIN>) } or exit 2;
    for (@{ $v->{ok}{ui}{inspect}{components} // [] }) { exit 0 if index($_->{id}, $base) == 0 && $_->{visible} }
    exit 1' "layout.panel.$SP.banner" <"$1" 2>/dev/null
}
no_banner() {
  jv "$1" ok.ui.inspect.components >/dev/null 2>&1 && ! banner_shown "$1"
}

# Метки перехода клавишами Space y: квитанция hints.open от key, наложение hints, Esc его закрывает. Иначе — в failures.
hints_by_space_y() {
  local dir="$1" name="$2"
  if chord "$dir" "$name" hints.open "$K_SPACE" - "$K_Y"; then
    [[ "$OUTCOME" == ok ]] || failures+=("$name: Space y — hints.open отказало: $OUTCOME")
    wait_read "$dir/$name.overlay" "метки перехода открыты" "ui overlay" overlay_kind hints ||
      failures+=("$name: Space y: $WHY")
  else
    failures+=("$name: Space y: $WHY")
  fi
  send "$dir" "$K_ESC"
  wait_read "$dir/$name.esc" "наложения нет" "ui overlay" overlay_kind null || fatal "$item: Esc не закрыл метки: $WHY"
}

# Раздел «Клавиши» с курсором на строке цели: rec_row <каталог> <имя> <цель>. Отказ — ошибка исполнения.
rec_row() {
  keys_open "$1" "$2" "$3"
  wait_ui "$1/$2.row" "курсор на $3 с привязкой" row_on "$3" ||
    fatal "условие пункта: $WHY ($(keys_text "$1/$2.row.stdout"))"
}

# r, Space y и Enter у hints.open (f в navigation): новая клавиша действует сразу, баннер «Сохранено», после
# перезапуска владельца привязка на месте.
item_record() {
  local item=record dir="$run/record" title
  failures=()
  log "== $item"
  km_clean "$dir/start"
  keys_panel "$dir"
  rec_row "$dir" open hints.open
  if rec_open "$dir" r && rec_key "$dir" space "Space" "$K_SPACE" && rec_key "$dir" y "Space y" "$K_Y"; then
    title="$(jv "$dir/y.sheet.stdout" ok.ui.overlay.sheet.keymap.title 2>/dev/null || echo нет)"
    send "$dir" "$K_ENTER"
    if rec_wait "$dir/enter" "sheet записи закрыт после Enter" rec_none; then
      wait_ui "$dir/banner" "баннер «Команда «${title}»: Space y. ${SAVED_TAIL}»" banner_has \
        "Команда «${title}»: Space y. $SAVED_TAIL" || failures+=("Enter: $WHY ($(keys_text "$dir/banner.stdout"))")
      km_cmd "$dir/saved" list
      km_is "$dir/saved.stdout" 'join(",", of("hints.open")) eq "navigation|Space y" && (grep { $_->{sequence} eq "Space y" && $_->{source} eq "file" } @{$k->{bindings}})' ||
        failures+=("Enter: $(km_text "$dir/saved.stdout" hints.open), ожидалась только navigation Space y из file")
      grep -qxF '"Space y" = "hints.open"' "$kfile" 2>/dev/null ||
        failures+=("Enter: в keymap.toml нет строки «\"Space y\" = \"hints.open\"»")
      hints_by_space_y "$dir" live
    else
      failures+=("Enter: $WHY")
    fi
  else
    failures+=("запись: $WHY")
  fi
  rec_close "$dir" close
  restart_owner "$dir/restart"
  focus_panel "$dir" restart-focus "$SP"
  km_cmd "$dir/restart-keymap" list
  km_is "$dir/restart-keymap.stdout" 'join(",", of("hints.open")) eq "navigation|Space y"' ||
    failures+=("после перезапуска: $(km_text "$dir/restart-keymap.stdout" hints.open)")
  hints_by_space_y "$dir" restart
  km_clean "$dir/end"
  keys_reset "$dir" end
  conclude "$item" "строка hints.open (f), r — settings.record от key, sheet записи с пустой записью; Space и y — запись [Space y]; Enter — sheet закрыт, баннер «Команда «${title}»: Space y. ${SAVED_TAIL}», query.keymap — только navigation Space y из file, строка в keymap.toml; Space y — квитанция hints.open от key, метки открыты; после перезапуска владельца привязка та же и Space y снова открывает метки"
}

# Правка записи: Ctrl-Alt-z, Ctrl-Alt-x, Backspace, Ctrl-Enter, «Очистить запись», Ctrl-Alt-c, Esc.
item_record_edit() {
  local item=record-edit dir="$run/record-edit"
  failures=()
  log "== $item"
  km_clean "$dir/start"
  keys_panel "$dir"
  rec_row "$dir" open hints.open
  km_save "$dir/file"
  km_cmd "$dir/before" list
  if rec_open "$dir" r && rec_key "$dir" z "Ctrl-Alt-z" "$K_Z" control option &&
    rec_key "$dir" x "Ctrl-Alt-z Ctrl-Alt-x" "$K_X" control option &&
    rec_key "$dir" backspace "Ctrl-Alt-z" "$K_DELETE" &&
    rec_key "$dir" ctrl-enter "Ctrl-Alt-z Enter" "$K_ENTER" control; then
    if ck_press "$dir/clear" "$REC_CLEAR_CK" "$REC_CLEAR" &&
      rec_wait "$dir/clear.sheet" "запись пуста после «${REC_CLEAR}»" rec_is keymap-record ""; then
      rec_key "$dir" again "Ctrl-Alt-c" "$K_C" control option || failures+=("после очистки: $WHY")
    else
      failures+=("«${REC_CLEAR}»: $WHY")
    fi
    send "$dir" "$K_ESC"
    rec_wait "$dir/esc" "sheet записи закрыт после Esc" rec_none || failures+=("Esc: $WHY")
  else
    failures+=("запись: $WHY")
  fi
  rec_close "$dir" close
  same_file "$KM_BEFORE" "Esc"
  km_cmd "$dir/after" list
  [[ "$(km_lines "$dir/before.stdout")" == "$(km_lines "$dir/after.stdout")" ]] ||
    failures+=("Esc: таблица изменилась: $(km_text "$dir/after.stdout" hints.open)")
  km_clean "$dir/end"
  keys_reset "$dir" end
  conclude "$item" "sheet записи hints.open: Ctrl-Alt-z — [Ctrl-Alt-z], Ctrl-Alt-x — [Ctrl-Alt-z Ctrl-Alt-x], Backspace — [Ctrl-Alt-z], Ctrl-Enter — [Ctrl-Alt-z Enter], «${REC_CLEAR}» (AXPress) — [], Ctrl-Alt-c — [Ctrl-Alt-c]; Esc — sheet закрыт, keymap.toml не создан, таблица прежняя"
}

# Захват: Cmd-q, Cmd-w, Space и x в sheet записи не исполняют действий; после закрытия sheet те же клавиши действуют.
item_record_capture() {
  local item=record-capture dir="$run/record-capture" n wk
  failures=()
  log "== $item"
  km_clean "$dir/start"
  keys_panel "$dir"
  rec_row "$dir" open hints.open
  km_cmd "$dir/before" list
  if rec_open "$dir" r; then
    mark_receipts "$dir/capture.before"
    if rec_key "$dir" cmd-q "Cmd-q" "$K_Q" command && rec_key "$dir" cmd-w "Cmd-q Cmd-w" "$K_W" command &&
      rec_key "$dir" space "Cmd-q Cmd-w Space" "$K_SPACE" && rec_key "$dir" x "Cmd-q Cmd-w Space x" "$K_X"; then
      wk="$(ov "$dir/x.sheet.stdout" which_key)"
      [[ "$wk" == null || "$wk" == нет ]] || failures+=("в захвате показана подсказка which-key: $wk")
    else
      failures+=("захват: $WHY")
    fi
    if ! alive "$owner_pid"; then
      failures+=("владелец вышел в захвате после Cmd-q")
      mkdir -p "$dir/relaunch"
      launch_owner "$profile" "$dir/relaunch" || fatal "$item: владелец не поднят снова: $WHY"
      owner_pid="$OWNER_PID"
    else
      if receipts_get "$dir/capture.receipts" "$BEFORE"; then
        n="$(jv "$dir/capture.receipts.stdout" 'ok.ui.receipts.receipts[#]' 2>/dev/null || echo ?)"
        [[ "$n" == 0 ]] || failures+=("в захвате квитанций $n: $(oneline "$dir/capture.receipts.stdout")")
      else
        failures+=("ui.receipts не прочитан")
      fi
      ui_read "$profile" "$dir/capture.window" window || failures+=("ui.window не прочитан")
      window_hidden "$dir/capture.window.stdout" && failures+=("окно скрыто после Cmd-w в захвате")
      rec_close "$dir" close
      km_cmd "$dir/after" list
      [[ "$(km_lines "$dir/before.stdout")" == "$(km_lines "$dir/after.stdout")" ]] ||
        failures+=("таблица изменилась в захвате: $(km_text "$dir/after.stdout" hints.open)")
      wait_read "$dir/back" "фокус у панели $SP в режиме navigation" "ui mode get" focus_on "$SP" ||
        failures+=("после Esc: $WHY")
      send "$dir" "$K_SPACE"
      wk_check "$dir" space-after "[\"Space\"]" y нет "Space после sheet"
      if press "$dir" x-after settings.unbind "$K_X"; then
        [[ "$OUTCOME" == ok ]] || failures+=("x после sheet: отказ $OUTCOME")
        wait_ui "$dir/x-after.row" "hints.open — «${NOT_BOUND}»" row_unbound hints.open ||
          failures+=("x после sheet: $WHY ($(keys_text "$dir/x-after.row.stdout"))")
      else
        failures+=("x после sheet: $WHY")
      fi
      if press "$dir" cmd-w-after window.close "$K_W" command; then
        wait_window "$dir/cmd-w-after.window" "окно скрыто" window_hidden || failures+=("Cmd-w после sheet: $WHY")
      else
        failures+=("Cmd-w после sheet: $WHY")
      fi
      restart_owner "$dir/restart"
      to_front "$dir" || fatal "$item: $WHY"
      key "$dir/keys.log" "$K_Q" command || fatal "$item: Cmd-q не отправлен"
      if wait_gone "$owner_pid" "$EXIT_S"; then
        mkdir -p "$dir/relaunch"
        launch_owner "$profile" "$dir/relaunch" || fatal "$item: владелец не поднят после Cmd-q: $WHY"
        owner_pid="$OWNER_PID"
      else
        failures+=("Cmd-q после sheet: владелец pid $owner_pid не вышел за $EXIT_S с")
        restart_owner "$dir/restart-q"
      fi
    fi
  else
    failures+=("r: $WHY")
    rec_close "$dir" close
  fi
  km_clean "$dir/end"
  keys_reset "$dir" end
  conclude "$item" "sheet записи hints.open: Cmd-q, Cmd-w, Space, x — запись [Cmd-q Cmd-w Space x], ни одной квитанции, подсказки which-key нет, владелец жив, окно не скрыто, таблица прежняя; после Esc: Space — подсказка [Space], x — settings.unbind от key и «${NOT_BOUND}», Cmd-w — window.close от key и окно скрыто, Cmd-q (после перезапуска) — владелец вышел"
}

# Отказ записи: rec_refusal <каталог> <имя> <текст> [код[+мод…]…] — r, аккорды, Enter; sheet открыт с ошибкой text,
# затем Esc. Иначе — в failures.
rec_refusal() {
  local dir="$1" name="$2" text="$3" spec code mods
  shift 3
  if ! rec_open "$dir" "$name-r"; then
    failures+=("$name: $WHY")
    rec_close "$dir" "$name-close"
    return 0
  fi
  for spec in "$@"; do
    code="${spec%%+*}"
    mods=()
    if [[ "$spec" == *+* ]]; then
      IFS=+ read -r -a mods <<<"${spec#*+}"
    fi
    send "$dir" "$code" ${mods[@]+"${mods[@]}"}
  done
  send "$dir" "$K_ENTER"
  rec_wait "$dir/$name" "sheet записи открыт с отказом «${text}»" rec_error "$text" || failures+=("$name: $WHY")
  rec_close "$dir" "$name-close"
}

# Отказы записи: пятый аккорд, клавиша панели, пустая запись, пересечение с аккордом выхода; зарезервированное
# сочетание — через CLI; возврат panel.focus.left к умолчанию h проходит.
item_record_refusals() {
  local item=record-refusals dir="$run/record-refusals" title
  failures=()
  log "== $item"
  km_clean "$dir/start"
  keys_panel "$dir"
  rec_row "$dir" open hints.open
  km_save "$dir/file"
  rec_refusal "$dir" five "$REC_OVERFLOW" "$K_Z+control+option" "$K_X+control+option" "$K_C+control+option" \
    "$K_V+control+option" "$K_B+control+option"
  rec_refusal "$dir" panel-key "$REC_PANEL" "$K_X"
  rec_refusal "$dir" empty "$REC_EMPTY"
  same_file "$KM_BEFORE" "отказы sheet"
  if km_refused "$dir/system" "Cmd-y Cmd-Space из CLI" keymap_reserved bind hints.open "Cmd-y Cmd-Space"; then
    [[ "$(jv "$dir/system.stdout" error.message 2>/dev/null || echo нет)" == "$REC_RESERVED" ]] ||
      failures+=("Cmd-y Cmd-Space из CLI: текст отказа «$(jv "$dir/system.stdout" error.message 2>/dev/null || echo нет)»")
  fi
  km_put "$dir/exit" $'[input]\n"Cmd-e" = "mode.navigation"\n'
  km_reload "$dir/exit-reload"
  km_is "$dir/exit-reload.stdout" '(rows("input", "Cmd-e"))[0] eq "mode.navigation"' ||
    fatal "условие пункта: аккорд выхода Cmd-e не применён: $(oneline "$dir/exit-reload.stdout")"
  km_save "$dir/exit-file"
  focus_panel "$dir" exit-focus "$SP"
  rec_refusal "$dir" exit-overlap "$REC_RESERVED" "$K_E+command"
  same_file "$KM_BEFORE" "пересечение с аккордом выхода"
  km_clean "$dir/mid"
  if km_ok "$dir/away" "Space y у panel.focus.left" bind panel.focus.left "Space y"; then
    rec_row "$dir" left panel.focus.left
    if rec_open "$dir" left-r && rec_key "$dir" h "h" "$K_H"; then
      title="$(jv "$dir/h.sheet.stdout" ok.ui.overlay.sheet.keymap.title 2>/dev/null || echo нет)"
      send "$dir" "$K_ENTER"
      if rec_wait "$dir/h-enter" "sheet записи закрыт после Enter" rec_none; then
        km_cmd "$dir/back" list
        km_is "$dir/back.stdout" 'join(",", of("panel.focus.left")) eq "navigation|h" && (grep { $_->{sequence} eq "h" && $_->{source} eq "default" && $_->{action} eq "panel.focus.left" } @{$k->{bindings}})' ||
          failures+=("возврат к h: $(km_text "$dir/back.stdout" panel.focus.left)")
        wait_ui "$dir/h-banner" "баннер «Команда «${title}»: h»" banner_has "Команда «${title}»: h. $SAVED_TAIL" ||
          failures+=("возврат к h: $WHY")
      else
        failures+=("возврат к h: $WHY")
      fi
    else
      failures+=("возврат к h: $WHY")
    fi
    rec_close "$dir" left-close
  fi
  km_clean "$dir/end"
  keys_reset "$dir" end
  conclude "$item" "sheet записи hints.open, Enter: пять аккордов Ctrl-Alt-… — «${REC_OVERFLOW}», x (клавиша панели настроек) — «${REC_PANEL}», пустая запись — «${REC_EMPTY}», при аккорде выхода [input] Cmd-e запись Cmd-e — «${REC_RESERVED}»; каждый раз sheet открыт, файл прежний; keymap bind hints.open «Cmd-y Cmd-Space» — keymap_reserved с тем же текстом (системные сочетания в sheet не нажимаются: их перехватывает macOS); panel.focus.left после Space y — запись h проходит, цель снова на умолчании h из default, баннер «Сохранено»"
}

# keymap.toml — FIFO: чтение файла в очереди службы keymap ждёт писателя, запись из sheet остаётся ждущей.
fifo_hold() {
  rm -f "$kfile"
  mkdir -p "$conf"
  mkfifo -m 600 "$kfile"
}
# Писатель FIFO без записи, пока путь — FIFO: каждое ждущее чтение получает пустой файл; код 0 — запись службы
# заменила FIFO обычным файлом, 1 — срок вышел. Открытие без O_TRUNC обычный файл не меняет.
FIFO_PERL='use Fcntl; use Time::HiRes qw(time sleep); my ($path, $ms) = @ARGV; my $end = time + $ms / 1000;
  while (time < $end) {
    exit 0 unless -p $path;
    if (sysopen(my $fh, $path, O_WRONLY | O_NONBLOCK)) { close $fh }
    sleep 0.02;
  }
  exit 1'
fifo_release() {
  /usr/bin/perl -e "$FIFO_PERL" "$kfile" "$1"
}

# Поздний исход: запись ждёт службу (keymap.toml — FIFO), панель закрыта или закрыта и открыта заново, затем
# служба пишет: файл записан, новая панель сообщения «Сохранено» не показывает.
item_record_late() {
  local item=record-late dir="$run/record-late" spec name seq code want n seen=""
  failures=()
  log "== $item"
  km_clean "$dir/start"
  for spec in "closed|Ctrl-Alt-f|$K_F" "reopened|Ctrl-Alt-g|$K_G"; do
    IFS='|' read -r name seq code <<<"$spec"
    keys_panel "$dir"
    rec_row "$dir" "$name-open" hints.open
    fifo_hold
    if rec_open "$dir" "$name-r" && rec_key "$dir" "$name-chord" "$seq" "$code" control option; then
      send "$dir" "$K_ENTER"
      if rec_wait "$dir/$name-pending" "запись ждёт службу keymap" rec_pending; then
        close_panel "$dir" "$SP"
        rec_wait "$dir/$name-gone" "sheet записи закрыт вместе с панелью" rec_none || failures+=("$name: $WHY")
        if [[ "$name" == reopened ]]; then
          keys_panel "$dir"
          rec_row "$dir" "$name-new" hints.open
        fi
        [[ -p "$kfile" ]] || failures+=("$name: keymap.toml перестал быть FIFO до освобождения: запись не ждала")
        fifo_release "$WATCH_MS" || failures+=("$name: за $WATCH_MS мс служба не заменила FIFO файлом")
        if km_wait "$dir/$name-written" "navigation $seq у hints.open" "join(',', of('hints.open')) eq 'navigation|$seq'"; then
          [[ -f "$kfile" ]] && grep -qxF "\"$seq\" = \"hints.open\"" "$kfile" ||
            failures+=("$name: в keymap.toml нет строки «\"$seq\" = \"hints.open\"»")
          if [[ "$name" == reopened ]]; then
            want="$(keys_expect "$dir/$name-written.stdout" | awk -F'\t' '$1 == "hints.open" { print $2 }')"
            wait_ui "$dir/$name-row" "строка hints.open новой панели — $want" row_badges hints.open "$want" ||
              failures+=("$name: $WHY ($(keys_text "$dir/$name-row.stdout"))")
            for n in 1 2 3; do
              ui_read "$profile" "$dir/$name-banner-$n" inspect || failures+=("$name: ui.inspect не прочитан")
              no_banner "$dir/$name-banner-$n.stdout" ||
                failures+=("$name: новая панель показала баннер (чтение $n): $(keys_text "$dir/$name-banner-$n.stdout")")
              sleep "$POLL"
            done
          fi
          seen="${seen:+$seen; }$name — $seq"
        else
          failures+=("$name: $WHY")
        fi
      else
        failures+=("$name: $WHY")
      fi
    else
      failures+=("$name: $WHY")
    fi
    rec_close "$dir" "$name-close"
    km_clean "$dir/$name-clean"
  done
  keys_panel "$dir"
  keys_reset "$dir" end
  conclude "$item" "keymap.toml — FIFO (чтение службы ждёт писателя): r, аккорд, Enter — sheet записи ждёт службу (pending); panel close — sheet закрыт; у reopened панель открыта заново до ответа; затем FIFO освобождён: служба записала файл, query.keymap — navigation <аккорд> у hints.open ($seen); у новой панели строка hints.open с новой плашкой и без баннера в трёх чтениях"
}

# Sheet конфликта без ожидания с набором want: «контекст|последовательность|действие» по порядку сортировки через
# запятую.
CONFLICT_PERL='my $want = shift; local $/;
  my $s = JSON::PP->new->utf8->decode(<STDIN>)->{ok}{ui}{overlay}{sheet} or exit 1;
  exit 1 unless $s->{owner} eq "keymap-conflict" && $s->{keymap} && !$s->{keymap}{pending};
  my @c = sort map { "$_->{context}|$_->{sequence}|$_->{action}" } @{ ($s->{keymap}{effects} // {})->{conflicts} // [] };
  exit(join(",", @c) eq $want ? 0 : 1)'
rec_conflict() {
  /usr/bin/perl -MJSON::PP -e "$CONFLICT_PERL" "$1" <"$2" 2>/dev/null
}

# Видимые строки снимаемых привязок sheet конфликта в ui.inspect по порядку: «название|клавиши|контекст».
CONFLICT_ROWS_PERL='binmode STDOUT, ":utf8"; local $/;
  my $v = eval { JSON::PP->new->utf8->decode(<STDIN>) } or exit 1;
  my %c = map { ($_->{ck} // "") => $_ } grep { $_->{visible} } @{ $v->{ok}{ui}{inspect}{components} // [] };
  for (my $n = 1; exists $c{"sheet.body.content.row.$n"}; $n++) {
    my $p = "sheet.body.content.row.$n";
    print join("|", map { $c{"$p.$_"} ? $c{"$p.$_"}{label} // "-" : "-" } qw(label sub trail)), "\n";
  }'
conflict_rows() {
  /usr/bin/perl -MJSON::PP -e "$CONFLICT_ROWS_PERL" <"$1" 2>/dev/null
}
# Строк sheet конфликта want, клавиши строк по порядку сортировки — keys через запятую, контексты строк разные и
# непустые.
rows_are() {
  local want="$1" keys="$2" rows
  rows="$(conflict_rows "$3")"
  [[ -n "$rows" && "$(printf '%s\n' "$rows" | wc -l | tr -d ' ')" == "$want" ]] || return 1
  [[ "$(printf '%s\n' "$rows" | cut -d'|' -f 2 | sort | paste -sd, -)" == "$keys" ]] || return 1
  [[ "$(printf '%s\n' "$rows" | cut -d'|' -f 3 | awk '$0 != "-"' | sort -u | wc -l | tr -d ' ')" == "$want" ]]
}

# r, аккорды записи и Enter у строки под курсором: sheet конфликта с набором want. conflict_open <каталог> <имя>
# <набор> <запись> <код[+мод…]>…; название цели — в TITLE. Иначе WHY.
TITLE=""
conflict_open() {
  local dir="$1" name="$2" want="$3" chords="$4" spec code mods typed n=0
  shift 4
  TITLE=""
  rec_open "$dir" "$name-r" || return 1
  for spec in "$@"; do
    code="${spec%%+*}"
    mods=()
    if [[ "$spec" == *+* ]]; then
      IFS=+ read -r -a mods <<<"${spec#*+}"
    fi
    n=$((n + 1))
    typed="$(printf '%s\n' "$chords" | cut -d' ' -f "1-$n")"
    rec_key "$dir" "$name-chord-$n" "$typed" "$code" ${mods[@]+"${mods[@]}"} || return 1
  done
  TITLE="$(jv "$dir/$name-chord-$n.sheet.stdout" ok.ui.overlay.sheet.keymap.title 2>/dev/null || echo нет)"
  send "$dir" "$K_ENTER"
  rec_wait "$dir/$name-sheet" "sheet конфликта с набором $want" rec_conflict "$want" || {
    WHY="$name: $WHY"
    return 1
  }
}

# Конфликт записи: Cmd-k у layout.equal при ручной [navigation] «Cmd-k x» — точное совпадение в global и пересечение
# по префиксу в navigation; «Отменить» (Esc), «Записать другое» (r) и «Заменить» (Enter) sheet конфликта.
item_conflict() {
  local item=conflict dir="$run/conflict" want="global|Cmd-k|palette.open,navigation|Cmd-k x|layout.only"
  failures=()
  log "== $item"
  km_clean "$dir/start"
  keys_panel "$dir"
  km_put "$dir/file" $'[navigation]\n"Cmd-k x" = "layout.only"\n'
  km_reload "$dir/file-reload"
  km_is "$dir/file-reload.stdout" '(rows("navigation", "Cmd-k x"))[0] eq "layout.only"' ||
    fatal "условие пункта: ручная строка Cmd-k x не применена: $(oneline "$dir/file-reload.stdout")"
  km_save "$dir/kept"
  rec_row "$dir" open layout.equal
  km_cmd "$dir/before" list
  if conflict_open "$dir" cancel "$want" "Cmd-k" "$K_K+command"; then
    wait_ui "$dir/cancel-rows" "две строки снимаемых привязок: Cmd-k и Cmd-k x в разных контекстах" rows_are 2 "Cmd-k,Cmd-k x" ||
      failures+=("sheet конфликта: $WHY ($(conflict_rows "$dir/cancel-rows.stdout" | tr '\n' ';'))")
    send "$dir" "$K_ESC"
    rec_wait "$dir/cancel" "sheet конфликта закрыт после Esc" rec_none || failures+=("Отменить: $WHY")
    same_file "$KM_BEFORE" "Отменить"
    km_cmd "$dir/cancel-keymap" list
    [[ "$(km_lines "$dir/before.stdout")" == "$(km_lines "$dir/cancel-keymap.stdout")" ]] ||
      failures+=("Отменить: таблица изменилась: $(km_text "$dir/cancel-keymap.stdout" layout.equal)")
  else
    failures+=("Отменить: $WHY")
  fi
  rec_close "$dir" cancel-close
  if conflict_open "$dir" other "$want" "Cmd-k" "$K_K+command"; then
    send "$dir" "$K_R"
    if rec_wait "$dir/other" "sheet записи с пустой записью после r" rec_is keymap-record ""; then
      rec_key "$dir" other-chord "Ctrl-Alt-z" "$K_Z" control option || failures+=("Записать другое: $WHY")
    else
      failures+=("Записать другое: $WHY")
    fi
  else
    failures+=("Записать другое: $WHY")
  fi
  rec_close "$dir" other-close
  same_file "$KM_BEFORE" "Записать другое"
  if conflict_open "$dir" replace "$want" "Cmd-k" "$K_K+command"; then
    send "$dir" "$K_ENTER"
    if rec_wait "$dir/replace" "sheet конфликта закрыт после Enter" rec_none; then
      wait_ui "$dir/replace-banner" "баннер «Команда «${TITLE}»: Cmd-k. ${SAVED_TAIL}»" banner_has \
        "Команда «${TITLE}»: Cmd-k. $SAVED_TAIL" || failures+=("Заменить: $WHY")
      km_cmd "$dir/replaced" list
      km_is "$dir/replaced.stdout" '(rows("global", "Cmd-k"))[0] eq "layout.equal" && !rows("navigation", "Cmd-k x") && join(",", of("palette.open")) eq "navigation|Space Space"' ||
        failures+=("Заменить: $(km_text "$dir/replaced.stdout" layout.equal); $(km_text "$dir/replaced.stdout" palette.open)")
      ! grep -qF 'Cmd-k x' "$kfile" || failures+=("Заменить: строка Cmd-k x осталась в keymap.toml")
      press "$dir" cmd-k layout.equal "$K_K" command || failures+=("Cmd-k после замены: $WHY")
    else
      failures+=("Заменить: $WHY")
    fi
  else
    failures+=("Заменить: $WHY")
  fi
  rec_close "$dir" replace-close
  km_clean "$dir/end"
  keys_reset "$dir" end
  conclude "$item" "ручная [navigation] «Cmd-k x» = layout.only, строка layout.equal: r, Cmd-k, Enter — sheet «Конфликт клавиш» с набором global Cmd-k palette.open и navigation Cmd-k x layout.only, две строки снимаемых привязок с клавишами Cmd-k и Cmd-k x и разными контекстами; Esc — sheet закрыт, файл и таблица прежние; r — sheet записи с пустой записью, Ctrl-Alt-z попадает в запись; Enter — sheet закрыт, баннер «Команда «${TITLE}»: Cmd-k. ${SAVED_TAIL}», Cmd-k у layout.equal, строки Cmd-k x нет, у palette.open осталась Space Space; Cmd-k — квитанция layout.equal от key"
}

# Режим и состояние аккорда выхода ui.mode: exit_is <режим> <idle|armed> <файл>.
exit_is() {
  [[ "$(jv "$3" ok.ui.mode.mode 2>/dev/null || echo нет)" == "$1" && "$(jv "$3" ok.ui.mode.exit 2>/dev/null || echo нет)" == "$2" ]]
}
# Поле «Демо: поле» в ui.inspect: demo_field <панель> <текст> <файл> — ввод в поле, текст равен.
demo_field() {
  [[ "$(comp "$3" "layout.panel.$1.field" state.text_field.editing 2>/dev/null || echo нет)" == true &&
    "$(comp "$3" "layout.panel.$1.field" state.text_field.value 2>/dev/null || echo нет)" == "$2" ]]
}

# Аккорд выхода в «Демо: поле» правой зоны: exit_field <каталог> <имя> <код> <модификатор> [код прежнего аккорда].
# Ввод (i); прежний Ctrl-<код> уходит в поле (буква a после него дописывается в поле, режим input, квитанций нет);
# аккорд — квитанция mode.navigation от key, режим navigation, выход armed; второй аккорд подряд — режим input, выход
# idle, новых квитанций нет. Расхождение — в failures.
exit_field() {
  local dir="$1" name="$2" code="$3" mod="$4" old="${5:-}" zp value n
  core_cmd "$profile" "$dir/$name-field" panel open demo-native --workbench "$A1" --zone right --all ||
    fatal "условие пункта: $WHY"
  zp="$(jv "$dir/$name-field.stdout" ok.value.panel 2>/dev/null || echo нет)"
  [[ "$zp" != нет ]] || fatal "условие пункта: panel open demo-native не назвал панель"
  core_cmd "$profile" "$dir/$name-focus" panel focus "$zp" --all || fatal "$item: panel focus: $WHY"
  ui_cmd "$profile" "$dir/$name-nav" ui mode navigation || fatal "$item: ui mode navigation: $WHY"
  wait_read "$dir/$name-nav-mode" "фокус у «Демо: поле» $zp в режиме navigation" "ui mode get" focus_on "$zp" ||
    fatal "$item: $WHY"
  if ! press "$dir" "$name-i" mode.input "$K_I" ||
    ! wait_read "$dir/$name-i.mode" "режим input, выход idle" "ui mode get" exit_is input idle; then
    failures+=("$name: i в «Демо: поле»: $WHY")
  else
    ui_read "$profile" "$dir/$name-i.field" inspect || fatal "$item: ui.inspect не прочитан"
    value="$(comp "$dir/$name-i.field.stdout" "layout.panel.$zp.field" state.text_field.value 2>/dev/null || true)"
    mark_receipts "$dir/$name-mark"
    if [[ -n "$old" ]]; then
      send "$dir" "$old" control
      send "$dir" "$K_A"
      wait_ui "$dir/$name-old" "прежний аккорд ушёл в поле: ввод в поле, текст «${value}a»" demo_field "$zp" "${value}a" ||
        failures+=("$name: прежний аккорд: $WHY")
      wait_read "$dir/$name-old.mode" "режим input, выход idle" "ui mode get" exit_is input idle ||
        failures+=("$name: прежний аккорд: $WHY")
      if receipts_get "$dir/$name-old.receipts" "$BEFORE"; then
        n="$(jv "$dir/$name-old.receipts.stdout" 'ok.ui.receipts.receipts[#]' 2>/dev/null || echo ?)"
        [[ "$n" == 0 ]] || failures+=("$name: прежний аккорд дал квитанции ($n): $(oneline "$dir/$name-old.receipts.stdout")")
      else
        failures+=("$name: ui.receipts не прочитан")
      fi
    fi
    if press "$dir" "$name-exit" mode.navigation "$code" "$mod"; then
      [[ "$OUTCOME" == ok ]] || failures+=("$name: аккорд выхода: mode.navigation отказало: $OUTCOME")
      wait_read "$dir/$name-exit.mode" "режим navigation, выход armed" "ui mode get" exit_is navigation armed ||
        failures+=("$name: аккорд выхода: $WHY")
      send "$dir" "$code" "$mod"
      wait_read "$dir/$name-second.mode" "режим input, выход idle" "ui mode get" exit_is input idle ||
        failures+=("$name: второй аккорд: $WHY")
      n="$(action_count "$dir/$name-second.count" mode.navigation) $(action_count "$dir/$name-second.toggle" mode.toggle)"
      [[ "$n" == "1 0" ]] ||
        failures+=("$name: квитанций mode.navigation и mode.toggle от key после двух аккордов — $n, ожидалось «1 0»")
    else
      failures+=("$name: аккорд выхода: $WHY")
    fi
  fi
  ui_cmd "$profile" "$dir/$name-back" ui mode navigation || fatal "$item: ui mode navigation: $WHY"
  close_panel "$dir" "$zp"
}

# Запись аккорда выхода из раздела: r, Ctrl-y, Enter у mode.navigation — sheet закрыт без конфликта, баннер, строки
# цели — want, Ctrl-\ у mode.toggle, строка Ctrl-y в [input]. exit_record <каталог> <имя> <строки of(mode.navigation)
# по порядку сортировки через запятую>. Иначе — в failures.
exit_record() {
  local dir="$1" name="$2" want="$3" title
  rec_row "$dir" "$name-open" mode.navigation
  if rec_open "$dir" "$name-r" && rec_key "$dir" "$name-chord" "Ctrl-y" "$K_Y" control; then
    title="$(jv "$dir/$name-chord.sheet.stdout" ok.ui.overlay.sheet.keymap.title 2>/dev/null || echo нет)"
    send "$dir" "$K_ENTER"
    if rec_wait "$dir/$name-enter" "sheet записи закрыт после Enter без конфликта" rec_none; then
      wait_ui "$dir/$name-banner" "баннер «Команда «${title}»: Ctrl-y»" banner_has "Команда «${title}»: Ctrl-y. $SAVED_TAIL" ||
        failures+=("$name: $WHY")
      km_cmd "$dir/$name-saved" list
      km_is "$dir/$name-saved.stdout" "join(',', sort(of('mode.navigation'))) eq '$want' && (rows('navigation', 'Ctrl-\\\\'))[0] eq 'mode.toggle'" ||
        failures+=("$name: $(km_text "$dir/$name-saved.stdout" mode.navigation), ожидалось $want; $(km_text "$dir/$name-saved.stdout" mode.toggle)")
      /usr/bin/perl -e 'local $/; my $t = <STDIN>; exit($t =~ /^\[input\]\n(?:[^\[\n]*\n)*"Ctrl-y" = "mode\.navigation"$/m ? 0 : 1)' <"$kfile" 2>/dev/null ||
        failures+=("$name: в разделе [input] keymap.toml нет строки «\"Ctrl-y\" = \"mode.navigation\"»: $(tr '\n' '|' <"$kfile" 2>/dev/null | cut -c 1-200)")
    else
      failures+=("$name: $WHY")
    fi
  else
    failures+=("$name: запись: $WHY")
  fi
  rec_close "$dir" "$name-close"
}

# Аккорд выхода: Alt-x в sheet и Alt-j из CLI — отказ с текстом, keymap bind mode.navigation с Cmd-Tab и Cmd-y
# Cmd-Space — keymap_reserved, Ctrl-\ действует; запись Ctrl-y у mode.navigation — в input, выводит из Ввода, прежний
# Ctrl-\ уходит в поле, второй Ctrl-y возвращает Ввод; то же при ручной [navigation] «Ctrl-y» = mode.navigation.
item_exit_chord() {
  local item=exit-chord dir="$run/exit-chord" spec name seq code text
  failures=()
  log "== $item"
  km_clean "$dir/start"
  keys_panel "$dir"
  rec_row "$dir" open mode.navigation
  km_save "$dir/file"
  # Alt-j в sheet не нажимается: оконный менеджер владельца (AeroSpace, alt-j — focus down) забирает его до
  # приложения. Тот же отказ в sheet судит Alt-x (одно сочетание без Cmd и Ctrl, печатает текст), Alt-j — CLI.
  rec_refusal "$dir" alt-x "$REC_EXIT" "$K_X+option"
  same_file "$KM_BEFORE" "Alt-x"
  for spec in "alt-j|Alt-j|keymap_exit_chord|$REC_EXIT" "cmd-tab|Cmd-Tab|keymap_reserved|$REC_RESERVED" \
    "cmd-space|Cmd-y Cmd-Space|keymap_reserved|$REC_RESERVED"; do
    IFS='|' read -r name seq code text <<<"$spec"
    if km_refused "$dir/$name" "keymap bind mode.navigation «${seq}»" "$code" bind mode.navigation "$seq"; then
      [[ "$(jv "$dir/$name.stdout" error.message 2>/dev/null || echo нет)" == "$text" ]] ||
        failures+=("keymap bind mode.navigation «${seq}»: текст отказа «$(jv "$dir/$name.stdout" error.message 2>/dev/null || echo нет)»")
    fi
  done
  exit_field "$dir" default "$K_BACKSLASH" control
  exit_record "$dir" record "input|Ctrl-y"
  exit_field "$dir" record "$K_Y" control "$K_BACKSLASH"
  km_clean "$dir/mid"
  km_put "$dir/manual" $'[navigation]\n"Ctrl-y" = "mode.navigation"\n'
  km_reload "$dir/manual-reload"
  km_is "$dir/manual-reload.stdout" '(rows("navigation", "Ctrl-y"))[0] eq "mode.navigation"' ||
    fatal "условие пункта: ручная строка Ctrl-y не применена: $(oneline "$dir/manual-reload.stdout")"
  exit_record "$dir" manual "input|Ctrl-y,navigation|Ctrl-y"
  /usr/bin/perl -e 'local $/; my $t = <STDIN>; exit($t =~ /^\[navigation\]\n(?:[^\[\n]*\n)*"Ctrl-y" = "mode\.navigation"$/m ? 0 : 1)' <"$kfile" 2>/dev/null ||
    failures+=("manual: ручная строка [navigation] «Ctrl-y» пропала из keymap.toml: $(tr '\n' '|' <"$kfile" 2>/dev/null | cut -c 1-200)")
  exit_field "$dir" manual "$K_Y" control "$K_BACKSLASH"
  km_clean "$dir/end"
  keys_reset "$dir" end
  conclude "$item" "строка mode.navigation: Alt-x и Enter — sheet записи открыт с «${REC_EXIT}», файл прежний; keymap bind mode.navigation Alt-j — keymap_exit_chord с тем же текстом; Cmd-Tab и «Cmd-y Cmd-Space» — keymap_reserved с текстом «${REC_RESERVED}»; в «Демо: поле» (i) Ctrl-\\ — квитанция mode.navigation от key, выход armed, второй Ctrl-\\ — режим input, выход idle; r, Ctrl-y, Enter — без конфликта, баннер, Ctrl-y в [input], Ctrl-\\ у mode.toggle в navigation; в поле прежний Ctrl-\\ и a — a в поле, режим input, квитанций нет, Ctrl-y — mode.navigation от key, armed, второй Ctrl-y — input, idle; при ручной [navigation] «Ctrl-y» = mode.navigation запись Ctrl-y — тоже в [input] без конфликта, ручная строка на месте, в поле то же"
}

# Поток 13 с клавиатуры: Space , из навигатора, раздел «Клавиши» (h, j, k, l), i, набор hints.open, Esc, r, Space Space
# (занято palette.open), Enter, «Заменить» (Enter), Space Space — hints.open один раз.
item_flow_13() {
  local item=flow-13 dir="$run/flow-13" area n
  failures=()
  log "== $item"
  km_clean "$dir/start"
  ui_read "$profile" "$dir/start-panel" inspect || fatal "$item: ui.inspect не прочитан"
  ! panel_seen "$SP" "$dir/start-panel.stdout" || close_panel "$dir" "$SP"
  nav_focus "$dir"
  if ! chord "$dir" leader panel.open "$K_SPACE" - "$K_COMMA"; then
    failures+=("Space ,: $WHY")
  else
    open_receipt "$dir" leader created "Space ,"
    [[ "$SP_GOT" == нет ]] || SP="$SP_GOT"
    wait_ui "$dir/leader-panel" "панель $SP в центре с фокусом" panel_at "$SP" center || failures+=("Space ,: $WHY")
    ctl "$profile" "$dir/area" --json --timeout "$CTL_TIMEOUT_MS" panel get "$SP" --all ||
      fatal "$item: panel get: $(oneline "$dir/area.stdout")"
    area="$(jv "$dir/area.stdout" ok.value.data.area 2>/dev/null || echo нет)"
    if [[ "$area" == content ]]; then
      press "$dir" back list.collapse "$K_H" || failures+=("h к разделам: $WHY")
    fi
    if cursor_on "$dir" sections keys && press "$dir" open-keys list.expand "$K_L" &&
      wait_data "$dir/open-keys.data" keys content -; then
      if press "$dir" i settings.find "$K_I" && wait_mode "$dir/i.mode" input; then
        type_text "$dir" hints.open || failures+=("набор hints.open: $(tail -n 1 "$dir/keys.log")")
        wait_ui "$dir/typed" "отбор hints.open: строка hints.open есть, palette.open нет" \
          all_of "field_is hints.open" "narrowed hints.open palette.open" ||
          failures+=("поиск: $WHY ($(keys_text "$dir/typed.stdout"))")
        send "$dir" "$K_ESC"
        wait_read "$dir/esc.mode" "фокус у панели $SP в режиме navigation" "ui mode get" focus_on "$SP" ||
          failures+=("Esc: $WHY")
        wait_ui "$dir/row" "курсор на hints.open" row_on hints.open || failures+=("Esc: $WHY ($(keys_text "$dir/row.stdout"))")
        if conflict_open "$dir" record "navigation|Space Space|palette.open" "Space Space" "$K_SPACE" "$K_SPACE"; then
          send "$dir" "$K_ENTER"
          if rec_wait "$dir/replace" "sheet конфликта закрыт после Enter" rec_none; then
            wait_ui "$dir/banner" "баннер «Команда «${TITLE}»: Space Space. ${SAVED_TAIL}»" banner_has \
              "Команда «${TITLE}»: Space Space. $SAVED_TAIL" || failures+=("Заменить: $WHY")
            km_cmd "$dir/saved" list
            km_is "$dir/saved.stdout" 'join(",", of("hints.open")) eq "navigation|Space Space" && join(",", of("palette.open")) eq "global|Cmd-k"' ||
              failures+=("Заменить: $(km_text "$dir/saved.stdout" hints.open); $(km_text "$dir/saved.stdout" palette.open)")
            if chord "$dir" new hints.open "$K_SPACE" - "$K_SPACE"; then
              [[ "$OUTCOME" == ok ]] || failures+=("Space Space: hints.open отказало: $OUTCOME")
              wait_read "$dir/new.overlay" "метки перехода открыты" "ui overlay" overlay_kind hints ||
                failures+=("Space Space: $WHY")
              n="$(action_count "$dir/new.count" hints.open) $(action_count "$dir/new.palette" palette.open)"
              [[ "$n" == "1 0" ]] || failures+=("Space Space: квитанций hints.open и palette.open от key — $n, ожидалось «1 0»")
              send "$dir" "$K_ESC"
              wait_read "$dir/new.esc" "наложения нет" "ui overlay" overlay_kind null ||
                fatal "$item: Esc не закрыл метки: $WHY"
            else
              failures+=("Space Space: $WHY")
            fi
          else
            failures+=("Заменить: $WHY")
          fi
        else
          failures+=("запись: $WHY")
        fi
        rec_close "$dir" close
      else
        failures+=("i: $WHY")
      fi
    else
      failures+=("раздел «Клавиши»: $WHY")
    fi
  fi
  km_clean "$dir/end"
  keys_panel "$dir"
  keys_reset "$dir" end
  conclude "$item" "с клавиатуры: Space , в навигаторе — panel.open settings created, панель $SP в центре с фокусом; j, k, l — раздел «Клавиши»; i, набор «hints.open» — список сужен; Esc — Навигация, курсор на hints.open; r, Space, Space, Enter — sheet «Конфликт клавиш» с navigation Space Space palette.open; Enter («Заменить») — sheet закрыт, баннер «Команда «${TITLE}»: Space Space. ${SAVED_TAIL}», hints.open — только Space Space, у palette.open — Cmd-k; Space Space — одна квитанция hints.open от key, palette.open нет, метки открыты"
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
item_home_refusal
item_open
item_open_again
item_open_section
item_general
item_general_follows
item_appearance
item_filter
item_restore
item_zones
item_bind_cli_menu
item_bind_cli_leader
item_bind_slot
item_bind_conflict_cli
item_bind_shared_exit
item_bind_resurrect
item_bind_own_prefix
item_bind_foreign
item_unbind_cli
item_unbind_masked
item_bind_keeps_file
item_bind_unreadable
item_bind_stale
item_bind_default
item_keys_list
item_keys_search
item_keys_follows_file
item_keys_zones
item_unbind
item_record
item_record_edit
item_record_capture
item_record_refusals
item_record_late
item_conflict
item_exit_chord
item_flow_13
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
