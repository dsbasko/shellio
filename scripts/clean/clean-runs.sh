#!/usr/bin/env bash
# Удаляет из target/ сырые выводы прогонов старше AGE (ADR-0042).
#
# Вызов: clean-runs.sh [--dry-run] <AGE>, AGE — <число>h или <число>d. Каталог — CARGO_TARGET_DIR или target/
# рабочего дерева. Единицы удаления:
# - прогон цели: каталог <ГГГГММДД>-<ччммсс>-<pid> на втором или третьем уровне под target/ (target/passports/…,
#   target/e2e/<сценарий>/…, target/probes/<проба>/…, target/calibrate/…), внутри которого ничего не менялось
#   дольше AGE;
# - выводы исполнителя target/runs/<имя плана>/<задача>/, если план перенесён в docs/plans/completed/ коммитом
#   старше AGE и внутри ничего не менялось дольше AGE.
# Единица, на которую (или внутрь которой) ссылается незакрытый план docs/plans/*.md или его журнал, остаётся.
# Незакрытым считается и план, перенос которого в completed/ ещё не закоммичен. Всё остальное в target/ команда
# не трогает. Коды: 0 — готово, 1 — ошибка исполнения, 2 — неверный вызов.
set -euo pipefail
export LC_ALL=C

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=lib.sh
. "$here/lib.sh"
clean_parse_args clean-runs "$@"

root="$(git rev-parse --show-toplevel)"
target="${CARGO_TARGET_DIR:-$root/target}"
if [[ ! -d "$target" ]]; then
  echo "clean-runs: каталога $target нет, удалять нечего"
  exit 0
fi
target="$(cd "$target" && pwd -P)"
plans="$root/docs/plans"

work="$(mktemp -d "${TMPDIR:-/tmp}/shellio-clean-runs.XXXXXX")"
trap 'rm -rf "$work"' EXIT
clean_make_cutoff_file "$work/cutoff"
ref="$work/cutoff"

committed() {
  git -C "$root" cat-file -e "HEAD:docs/plans/completed/$1.md" 2>/dev/null
}

# Незакрытые планы и их журналы — источники ссылок.
: >"$work/open"
if [[ -d "$plans" ]]; then
  find "$plans" -mindepth 1 -maxdepth 1 -type f -name '*.md' >>"$work/open"
  if [[ -d "$plans/completed" ]]; then
    find "$plans/completed" -mindepth 1 -maxdepth 1 -type f -name '*.md' | while IFS= read -r f; do
      n="${f##*/}"
      committed "${n%.md}" || echo "$f"
    done >>"$work/open"
  fi
fi
while IFS= read -r f; do
  n="${f##*/}"
  [[ ! -f "$plans/journal/$n" ]] || echo "$plans/journal/$n"
done <"$work/open" >"$work/journals"
cat "$work/journals" >>"$work/open"
: >"$work/refs"
if [[ -s "$work/open" ]]; then
  tr '\n' '\0' <"$work/open" | xargs -0 grep -ohE 'target/[A-Za-z0-9._=+-]+(/[A-Za-z0-9._=+-]+)*' |
    sed 's#[./]*$##' | sort -u >"$work/refs" || true
fi

# Единицы-кандидаты, по одной на строку.
: >"$work/units"
find -E "$target" -mindepth 2 -maxdepth 3 -type d -regex '.*/[0-9]{8}-[0-9]{6}-[0-9]+' -prune >>"$work/units"
if [[ -d "$target/runs" ]]; then
  find "$target/runs" -mindepth 1 -maxdepth 1 -type d | while IFS= read -r d; do
    plan="${d##*/}"
    [[ ! -e "$plans/$plan.md" ]] || continue
    committed "$plan" || continue
    closed=$(git -C "$root" log -1 --diff-filter=A --format=%ct HEAD -- "docs/plans/completed/$plan.md")
    [[ -n "$closed" && "$closed" -lt "$cutoff" ]] || continue
    find "$d" -mindepth 1 -maxdepth 1 -type d
  done >>"$work/units"
fi

: >"$work/delete"
kept_ref=0
kept_fresh=0
while IFS= read -r u; do
  rel="target/${u#"$target"/}"
  if awk -v u="$rel" '$0 == u || index($0, u "/") == 1 { found = 1; exit } END { exit !found }' "$work/refs"; then
    kept_ref=$((kept_ref + 1))
    continue
  fi
  if [[ -n "$(find "$u" -newer "$ref" -print -quit)" ]]; then
    kept_fresh=$((kept_fresh + 1))
    continue
  fi
  echo "$u" >>"$work/delete"
done < <(sort -u "$work/units")

count=$(wc -l <"$work/delete" | tr -d ' ')
kib=0
[[ $count -eq 0 ]] || kib=$(tr '\n' '\0' <"$work/delete" | xargs -0 du -sck | tail -1 | awk '{ print $1 }')
echo "clean-runs: AGE=$age_label, каталог ${target}"
echo "  прогонов к удалению: $count, $(clean_gib $((kib * 1024)))"
echo "  оставлено по ссылке незакрытого плана: $kept_ref"
echo "  оставлено как свежие: $kept_fresh"
if [[ $dry_run -eq 1 ]]; then
  sed "s#^$target#  target#" "$work/delete"
  echo "  --dry-run: ничего не удалено"
  exit 0
fi
[[ $count -eq 0 ]] || tr '\n' '\0' <"$work/delete" | xargs -0 rm -rf
echo "  удалено"
