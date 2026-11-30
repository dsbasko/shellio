#!/usr/bin/env bash
# Удаляет из профилей cargo в target/ артефакты, которые не нужны дольше AGE (ADR-0042).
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
# Удаление идёт, только пока среди процессов нет cargo, rustc и ralphex (CLEAN_BUSY_PROCS): блокировки cargo от
# удаления не защищают. --dry-run только считает и работает и при идущей сборке.
# Коды: 0 — готово, 1 — ошибка исполнения, 2 — неверный вызов, 3 — идёт сборка.
set -euo pipefail
export LC_ALL=C

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=lib.sh
. "$here/lib.sh"
clean_parse_args clean-build "$@"

root="$(git rev-parse --show-toplevel)"
target="${CARGO_TARGET_DIR:-$root/target}"
if [[ ! -d "$target" ]]; then
  echo "clean-build: каталога $target нет, удалять нечего"
  exit 0
fi
target="$(cd "$target" && pwd -P)"

if [[ $dry_run -eq 0 ]] && clean_busy; then
  echo "clean-build: идёт сборка ($busy_names), удаление отложено" >&2
  exit 3
fi

work="$(mktemp -d "${TMPDIR:-/tmp}/shellio-clean-build.XXXXXX")"
trap 'rm -rf "$work"' EXIT
clean_make_cutoff_file "$work/cutoff"
ref="$work/cutoff"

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

# Сохраняемые Mach-O: исполняемые файлы и dylib под target/ вне кандидатов. Их карты отладки защищают пути.
find "$target" -type f \( -perm +111 -o -name '*.dylib' \) |
  awk 'NR == FNR { if ($1 == "d") dir[substr($0, 3)] = 1; else file[substr($0, 3)] = 1; next }
       { if ($0 in file) next
         p = $0
         while (match(p, /\/[^\/]*$/) && RSTART > 1) { p = substr(p, 1, RSTART - 1); if (p in dir) next }
         print }' "$work/cand" - >"$work/kept-bin"
# Каждый параллельный nm пишет в свой файл: строки общих писателей одного канала могут перемешаться.
echo 'NF >= 2 && $(NF - 1) == "OSO" { p = $NF; sub(/\(.*\)$/, "", p); print p }' >"$work/oso.awk"
mkdir "$work/oso.d"
tr '\n' '\0' <"$work/kept-bin" |
  { xargs -0 -n 16 -P 8 sh -c 'nm -pa "$@" 2>/dev/null | awk -f "$0/oso.awk" >"$0/oso.d/$$"' "$work" || true; }
find "$work/oso.d" -type f -exec cat {} + | sort -u >"$work/oso"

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

profiles_rel=$(sed "s#^$target#target#" "$work/profiles" | tr '\n' ' ')
echo "clean-build: AGE=$age_label, профили: ${profiles_rel% }"
echo "  устаревших единиц cargo: $units"
echo "  каталогов incremental: $incr"
echo "  объектных файлов в deps (в том числе единиц выше): $objs"
echo "  защищено картами отладки: $protected"
if [[ $dry_run -eq 1 ]]; then
  echo "  имён к удалению: $names, освободится $(clean_gib "$freed") (--dry-run: ничего не удалено)"
  exit 0
fi

if clean_busy; then
  echo "clean-build: за время подсчёта началась сборка ($busy_names), удаление отложено" >&2
  exit 3
fi
awk '$1 == "f" { print substr($0, 3) }' "$work/final" | tr '\n' '\0' | xargs -0 rm -f
awk '$1 == "d" { print substr($0, 3) }' "$work/final" | tr '\n' '\0' | xargs -0 rm -rf
echo "  удалено имён: $names, освобождено $(clean_gib "$freed")"
