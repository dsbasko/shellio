# Общая часть clean-build.sh и clean-runs.sh (ADR-0042). Подключается через `.`, сама не запускается.

clean_usage() {
  echo "вызов: $1 [--dry-run] <AGE>, AGE — <число>h или <число>d, например 12h или 3d" >&2
}

# Разбирает аргументы и задаёт dry_run, age_label, cutoff (секунды эпохи) и файл-отметку $work/cutoff с mtime
# на границе возраста. Без AGE или с неверным AGE выходит с кодом 2: пустой или опечатанный возраст не значит
# «всё».
clean_parse_args() {
  local name="$1"
  shift
  dry_run=0
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --dry-run) dry_run=1; shift ;;
      --) shift; break ;;
      -*) echo "$name: неизвестный флаг $1" >&2; clean_usage "$name"; exit 2 ;;
      *) break ;;
    esac
  done
  if [[ $# -ne 1 || -z "$1" ]]; then
    echo "$name: AGE обязателен" >&2
    clean_usage "$name"
    exit 2
  fi
  if [[ ! "$1" =~ ^([1-9][0-9]*)([hd])$ ]]; then
    echo "$name: неверный AGE «$1»" >&2
    clean_usage "$name"
    exit 2
  fi
  local n="${BASH_REMATCH[1]}" unit="${BASH_REMATCH[2]}" seconds
  if [[ "$unit" == h ]]; then seconds=$((n * 3600)); else seconds=$((n * 86400)); fi
  age_label="$1"
  cutoff=$(($(date +%s) - seconds))
}

# Отметка возраста: файл с mtime на границе. `find … -newer` отделяет свежее от старого.
clean_make_cutoff_file() {
  touch -m -t "$(date -r "$cutoff" +%Y%m%d%H%M.%S)" "$1"
}

clean_gib() {
  awk -v b="$1" 'BEGIN { printf "%.1f ГиБ", b / 1073741824 }'
}

# Процессы, при которых удалять нельзя: блокировки cargo от удаления каталогов не защищают.
clean_busy() {
  local p
  busy_names=""
  for p in ${CLEAN_BUSY_PROCS-cargo rustc ralphex}; do
    if pgrep -x "$p" >/dev/null 2>&1; then
      busy_names="${busy_names:+$busy_names, }$p"
    fi
  done
  [[ -n "$busy_names" ]]
}
