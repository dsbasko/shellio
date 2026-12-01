#!/usr/bin/env bash
# Удаляет из профилей cargo в target/ артефакты, которые не нужны дольше AGE (ADR-0042, ADR-0044).
#
# Вызов: clean-build.sh [--dry-run] <AGE>, AGE — <число>h или <число>d. Каталог — CARGO_TARGET_DIR или target/
# рабочего дерева. Профиль — каталог с .fingerprint/ не глубже трёх уровней под target/. Удаляются:
# - устаревшие единицы cargo: .fingerprint/<имя>-<хэш>/, которую не собирали дольше AGE и которая не нужна ни
#   одной единице, собранной позже (зависимости — по хэшам fingerprint в её JSON, транзитивно), вместе с
#   build/<имя>-<хэш>/ и записями deps/ с тем же хэшем;
# - каталоги incremental/<имя>/, внутри которых ничего не менялось дольше AGE;
# - объектные файлы deps/*.o старше AGE по mtime.
# Путь, на который ссылается карта отладки (OSO) сохраняемого Mach-O под target/, и каталог, внутри которого он
# лежит, не удаляются: иначе бинарь теряет отладку. Пропажу rlib, rmeta или бинаря cargo замечает и пересобирает.
#
# Подсчёт идёт без блокировок. Кандидаты переносятся в target/.clean-trash/ порциями по CLEAN_LOCK_CHUNK
# переименований (по умолчанию 10000), каждая порция — под блокировками cargo всех профилей (.cargo-lock,
# .cargo-build-lock, .cargo-artifact-lock): cargo ждёт только порцию. Пока cargo гоняет тесты, блокировки
# свободны, поэтому порция ждёт и тестовый бинарь из deps/, и cargo с рабочим каталогом в дереве этого target/.
# Сборка после подсчёта вызывает повторный подсчёт без блокировок. Корзина удаляется уже без них. Ожидание
# блокировок без продвижения ограничено CLEAN_LOCK_WAIT секунд (по умолчанию 1800), повторных подсчётов — пятью.
# Отказ удаляет то, что уже перенесено. --dry-run блокировок не берёт.
# Коды: 0 — готово, 1 — ошибка исполнения, 2 — неверный вызов, 3 — перенос не закончен: блокировки не получены за
# CLEAN_LOCK_WAIT или сборки идут чаще подсчёта.
set -euo pipefail
export LC_ALL=C

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=lib.sh
. "$here/lib.sh"

# Внутренний вызов под блокировками: --held <каталог подсчёта> <AGE>, порция — в окружении held_chunk.
held=""
if [[ "${1-}" == --held ]]; then
  held="${2:?}"
  shift 2
fi
clean_parse_args clean-build "$@"

root="$(git rev-parse --show-toplevel)"
target="${CARGO_TARGET_DIR:-$root/target}"
if [[ ! -d "$target" ]]; then
  echo "clean-build: каталога $target нет, удалять нечего"
  exit 0
fi
target="$(cd "$target" && pwd -P)"
trash_root="$target/.clean-trash"

compute() {
  find "$target" -mindepth 2 -maxdepth 4 -type d -name .fingerprint -prune -print | sed 's#/\.fingerprint$##' |
    sort >"$work/profiles"
  if [[ ! -s "$work/profiles" ]]; then
    echo "clean-build: в $target нет профилей cargo, удалять нечего"
    exit 0
  fi

  # Кандидаты: строки «f <путь>» и «d <путь>».
  : >"$work/cand"
  units=0
  incr=0
  while IFS= read -r p; do
    # atime fingerprint о сборке не говорит: APFS обновляет его при чтении, только если он старше mtime. Поэтому
    # нужные единицы — собранные позже отметки и всё, от чего они зависят. JSON единицы перечисляет зависимости
    # хэшами fingerprint (u64 десятично), файл хэша зависимости хранит тот же хэш шестнадцатерично байтами
    # little-endian.
    fp="$p/.fingerprint"
    find "$fp" -mindepth 1 -maxdepth 1 -type d | sort >"$work/all"
    find "$fp" -mindepth 2 -maxdepth 2 -newer "$ref" | sed 's#/[^/]*$##' | sort -u >"$work/roots"
    find "$fp" -mindepth 2 -maxdepth 2 -type f ! -name '*.json' ! -name 'dep-*' ! -name 'output-*' \
      ! -name invoked.timestamp -print0 | { xargs -0 grep -H -E '^[0-9a-f]{16}$' || true; } |
      sed 's#/[^/:]*:# #' >"$work/hash-unit"
    find "$fp" -mindepth 2 -maxdepth 2 -type f -name '*.json' -print0 |
      { xargs -0 grep -H -o -E '"deps":\[.*\],"local"' || true; } |
      awk '{ i = index($0, ":"); u = substr($0, 1, i - 1); sub(/\/[^\/]*$/, "", u); s = substr($0, i + 1)
             while (match(s, /,[0-9]+\]/)) { print u, substr(s, RSTART + 1, RLENGTH - 2); s = substr(s, RSTART + RLENGTH) } }' \
      >"$work/edges"
    awk '{ print $2 }' "$work/edges" | sort -u >"$work/dec"
    { echo obase=16; cat "$work/dec"; } | bc | paste -d ' ' "$work/dec" - |
      awk '{ h = tolower($2); while (length(h) < 16) h = "0" h
             le = ""; for (i = 15; i >= 1; i -= 2) le = le substr(h, i, 2); print $1, le }' >"$work/dec-hex"
    awk 'FILENAME == ARGV[1] { d2h[$1] = $2; next }
         FILENAME == ARGV[2] { h2u[$2] = h2u[$2] "\n" $1; next }
         FILENAME == ARGV[3] { if ($2 in d2h) adj[$1] = adj[$1] " " d2h[$2]; next }
         FILENAME == ARGV[4] { if (!($0 in used)) { used[$0] = 1; q[++n] = $0 }; next }
         { all[++m] = $0 }
         END { for (i = 1; i <= n; i++) { k = split(adj[q[i]], hs, " ")
                 for (j = 1; j <= k; j++) { c = split(h2u[hs[j]], us, "\n")
                   for (t = 2; t <= c; t++) if (!(us[t] in used)) { used[us[t]] = 1; q[++n] = us[t] } } }
               for (i = 1; i <= m; i++) if (!(all[i] in used)) print all[i] }' \
      "$work/dec-hex" "$work/hash-unit" "$work/edges" "$work/roots" "$work/all" |
      grep -E -- '-[0-9a-f]{16}$' >"$work/stale" || true
    if [[ -s "$work/stale" ]]; then
      units=$((units + $(wc -l <"$work/stale")))
      sed 's#.*-##' "$work/stale" | sort -u >"$work/hashes"
      sed 's#^#d #' "$work/stale" >>"$work/cand"
      sed 's#.*/##' "$work/stale" | while IFS= read -r n; do
        [[ ! -d "$p/build/$n" ]] || printf 'd %s\n' "$p/build/$n"
      done >>"$work/cand"
      if [[ -d "$p/deps" ]]; then
        { find "$p/deps" -mindepth 1 -maxdepth 1 -type f | sed 's#^#f #'
          find "$p/deps" -mindepth 1 -maxdepth 1 -type d | sed 's#^#d #'; } |
          awk 'NR == FNR { h[$0] = 1; next }
               { b = $0; sub(/.*\//, "", b)
                 if (match(b, /-[0-9a-f]{16}(\.|$)/) && (substr(b, RSTART + 1, 16) in h)) print }' \
            "$work/hashes" - >>"$work/cand"
      fi
    fi

    if [[ -d "$p/incremental" ]]; then
      while IFS= read -r d; do
        if [[ -z "$(find "$d" -newer "$ref" -print -quit)" ]]; then
          printf 'd %s\n' "$d" >>"$work/cand"
          incr=$((incr + 1))
        fi
      done < <(find "$p/incremental" -mindepth 1 -maxdepth 1 -type d)
    fi

    [[ ! -d "$p/deps" ]] || find "$p/deps" -mindepth 1 -maxdepth 1 -type f -name '*.o' ! -newer "$ref" |
      sed 's#^#f #' >>"$work/cand"
  done <"$work/profiles"
  sort -u "$work/cand" -o "$work/cand"

  # Сохраняемые Mach-O: исполняемые файлы и dylib под target/ вне кандидатов и вне корзины. Их карты отладки
  # защищают пути.
  find "$target" -path "$trash_root" -prune -o -type f \( -perm +111 -o -name '*.dylib' \) -print |
    awk 'NR == FNR { if ($1 == "d") dir[substr($0, 3)] = 1; else file[substr($0, 3)] = 1; next }
         { if ($0 in file) next
           p = $0
           while (match(p, /\/[^\/]*$/) && RSTART > 1) { p = substr(p, 1, RSTART - 1); if (p in dir) next }
           print }' "$work/cand" - >"$work/kept-bin"
  # Каждый параллельный nm пишет в свой файл: строки общих писателей одного канала могут перемешаться.
  echo 'NF >= 2 && $(NF - 1) == "OSO" { p = $NF; sub(/\(.*\)$/, "", p); print p }' >"$work/oso.awk"
  rm -rf "$work/oso.d"
  mkdir "$work/oso.d"
  tr '\n' '\0' <"$work/kept-bin" |
    { xargs -0 -n 16 -P 8 sh -c 'nm -pa "$@" 2>/dev/null | awk -f "$0/oso.awk" >"$0/oso.d/$$"' "$work" || true; }
  find "$work/oso.d" -type f -exec cat {} + | sort -u >"$work/oso"

  rm -f "$work/protected"
  awk 'NR == FNR { keep[$0] = 1; p = $0
                   while (match(p, /\/[^\/]*$/) && RSTART > 1) { p = substr(p, 1, RSTART - 1); anc[p] = 1 }
                   next }
       { path = substr($0, 3)
         if (($1 == "f" && (path in keep)) || ($1 == "d" && (path in anc))) { print > prot; next }
         print }' prot="$work/protected" "$work/oso" "$work/cand" >"$work/final"
  protected=0
  [[ ! -f "$work/protected" ]] || protected=$(($(wc -l <"$work/protected")))
  objs=$(($(awk '$1 == "f" && /\.o$/' "$work/final" | wc -l)))

  # Освобождается inode, у которого удаляются все имена: deps и incremental делят объекты жёсткими ссылками.
  { awk '$1 == "f" { print substr($0, 3) }' "$work/final"
    awk '$1 == "d" { print substr($0, 3) }' "$work/final" | tr '\n' '\0' | xargs -0 -J % find % -type f; } |
    sort -u >"$work/names"
  names=$(($(wc -l <"$work/names")))
  freed=$(tr '\n' '\0' <"$work/names" | { xargs -0 stat -f '%i %l %b' 2>/dev/null || true; } |
    awk '{ c[$1]++; l[$1] = $2; b[$1] = $3 } END { s = 0; for (i in c) if (c[i] >= l[i]) s += b[i] * 512; printf "%.0f", s }')
}

report() {
  local profiles_rel
  profiles_rel=$(sed "s#^$target#target#" "$work/profiles" | tr '\n' ' ')
  echo "clean-build: AGE=$age_label, профили: ${profiles_rel% }"
  echo "  устаревших единиц cargo: $units"
  echo "  каталогов incremental: $incr"
  echo "  объектных файлов в deps (в том числе единиц выше): $objs"
  echo "  защищено картами отладки: $protected"
}

# Блокировки свободны, но target/ в работе: тестовый бинарь из deps/ профиля или cargo с рабочим каталогом в
# дереве этого target/ (cargo test отпускает блокировки на время тестов, в том числе между бинарями).
tests_running() {
  local hit proj
  proj="$(dirname "$target")"
  # awk выходит на первом совпадении, источник получает SIGPIPE: код конвейера здесь ничего не значит.
  hit=$(ps -axo comm= | awk 'NR == FNR { d[$0 "/deps/"] = 1; next }
                       { for (p in d) if (index($0, p) == 1) { print; exit } }' "$work/profiles" - || true)
  [[ -z "$hit" ]] || return 0
  hit=$(lsof -a -c cargo -d cwd -Fn 2>/dev/null | sed -n 's/^n//p' |
    awk -v r="$proj" '$0 == r || index($0, r "/") == 1 { print; exit }' || true)
  [[ -n "$hit" ]]
}

built_since_count() {
  local p
  while IFS= read -r p; do
    [[ -z "$(find "$p/.fingerprint" "$p/incremental" -mindepth 2 -maxdepth 2 -newer "$work/started" -print -quit \
      2>/dev/null)" ]] || return 0
  done <"$work/profiles"
  return 1
}

# Одна порция под блокировками. Итог — в $work/status: busy — идут тесты, stale — после подсчёта шла сборка,
# moved — порция перенесена, entered — фаза оборвалась ошибкой.
held_phase() {
  work="$held"
  echo entered >"$work/status"
  local from
  from=$(date +%s)
  if tests_running; then
    echo busy >"$work/status"
    return 0
  fi
  if built_since_count; then
    echo stale >"$work/status"
    return 0
  fi
  # Переименование внутри файловой системы не трогает данные. Кандидат, который cargo успел убрать сам, пропускается.
  perl -e 'use strict; while (my $l = <STDIN>) { chomp $l; my ($d, $p) = split /\t/, $l, 2; (my $b = $p) =~ s#.*/##;
           next if rename($p, "$d/$b"); next if $!{ENOENT}; die "clean-build: $p: $!\n" }' <"$held_chunk"
  echo $(($(date +%s) - from)) >"$work/held-last"
  echo moved >"$work/status"
}

# Порции переноса: строки «каталог корзины<TAB>путь», каталоги кандидатов первыми. Родитель кандидата получает
# свой каталог корзины: у .fingerprint/ и build/ одни и те же имена единиц.
prepare_chunks() {
  round=$((round + 1))
  sed 's#^[fd] ##' "$work/final" | awk -v t="$trash_root/$$-$round" '{ d = $0; sub(/\/[^\/]*$/, "", d)
      if (!(d in n)) n[d] = ++k; printf "%s/%d\t%s\n", t, n[d], $0 }' >"$work/moves"
  cut -f1 "$work/moves" | sort -u | tr '\n' '\0' | xargs -0 mkdir -p
  rm -rf "$work/chunks"
  mkdir "$work/chunks"
  split -l "$chunk_size" "$work/moves" "$work/chunks/c."
  chunks=()
  local c
  for c in "$work"/chunks/c.*; do
    [[ ! -f "$c" ]] || chunks+=("$c")
  done
}

if [[ -n "$held" ]]; then
  held_phase
  exit 0
fi

work="$(mktemp -d "${TMPDIR:-/tmp}/shellio-clean-build.XXXXXX")"
trap 'rm -rf "$work"' EXIT
clean_make_cutoff_file "$work/cutoff"
ref="$work/cutoff"
touch "$work/started"
compute
report
if [[ $dry_run -eq 1 ]]; then
  echo "  имён к удалению: $names, освободится $(clean_gib "$freed") (--dry-run: ничего не удалено)"
  exit 0
fi

# Каждую блокировку пробуют без ожидания и при отказе отпускают все: ждать одну, держа другую, значит рисковать
# взаимной блокировкой с cargo. -k оставляет файл: cargo держит блокировку на нём же.
lock_cmd=()
while IFS= read -r p; do
  for l in .cargo-build-lock .cargo-artifact-lock .cargo-lock; do
    lock_cmd+=(/usr/bin/lockf -k -t 0 "$p/$l")
  done
done <"$work/profiles"
wait_s="${CLEAN_LOCK_WAIT:-1800}"
chunk_size="${CLEAN_LOCK_CHUNK:-10000}"
round=0
prepare_chunks
i=0
held_total=0
held_max=0
moved_n=0
deadline=$(($(date +%s) + wait_s))
waited=""
code=0
while [[ $i -lt ${#chunks[@]} ]]; do
  rm -f "$work/status"
  held_chunk="${chunks[$i]}" "${lock_cmd[@]}" "$0" --held "$work" "$age_label" 2>"$work/lock-err" || true
  status="$(cat "$work/status" 2>/dev/null || true)"
  grep -v "already locked" "$work/lock-err" >&2 || true
  case "$status" in
    moved)
      read -r s <"$work/held-last"
      held_total=$((held_total + s))
      [[ $s -le $held_max ]] || held_max=$s
      i=$((i + 1))
      moved_n=$((moved_n + 1))
      deadline=$(($(date +%s) + wait_s))
      waited=""
      continue
      ;;
    stale)
      if [[ $round -ge 6 ]]; then
        echo "clean-build: сборки идут чаще подсчёта, перенос прерван после пяти повторных подсчётов" >&2
        code=3
        break
      fi
      echo "clean-build: после подсчёта шла сборка, подсчёт повторён"
      touch "$work/started"
      compute
      report
      prepare_chunks
      i=0
      continue
      ;;
    entered)
      echo "clean-build: ошибка под блокировками, удаление прервано, перенесённое лежит в $trash_root" >&2
      exit 1
      ;;
  esac
  if [[ -z "$waited" ]]; then
    if [[ "$status" == busy ]]; then
      echo "clean-build: идут тесты cargo этого дерева, жду до $wait_s с"
    else
      echo "clean-build: блокировки cargo заняты, жду до $wait_s с"
    fi
    waited=1
  fi
  if [[ $(date +%s) -ge $deadline ]]; then
    echo "clean-build: блокировки не получены за $wait_s с, перенос прерван" >&2
    code=3
    break
  fi
  sleep 2
done

# Освобождается inode, у которого в корзине все имена.
names=0
freed=0
if [[ -d "$trash_root" ]]; then
  find "$trash_root" -type f -print0 | { xargs -0 stat -f '%i %l %b' 2>/dev/null || true; } >"$work/trash-stat"
  names=$(($(wc -l <"$work/trash-stat")))
  freed=$(awk '{ c[$1]++; l[$1] = $2; b[$1] = $3 } END { s = 0; for (i in c) if (c[i] >= l[i]) s += b[i] * 512; printf "%.0f", s }' \
    "$work/trash-stat")
  rm -rf "$trash_root"
fi
echo "  удалено имён: $names, освобождено $(clean_gib "$freed")"
echo "  блокировки cargo держались: всего $held_total с, порций $moved_n, дольше всего $held_max с за раз"
exit "$code"
