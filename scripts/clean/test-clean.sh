#!/usr/bin/env bash
# Тест clean-build.sh и clean-runs.sh на временном репозитории со своим target/.
#
# Старые файлы получают время 2020-01-01 через touch -t, свежие — текущее. Карту отладки даёт настоящий Mach-O,
# собранный cc -g из объектного файла в deps/. Занятость проверяется собственным процессом с особым именем.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
build="$here/clean-build.sh"
runs="$here/clean-runs.sh"

tmp="$(mktemp -d "${TMPDIR:-/tmp}/shellio-test-clean.XXXXXX")"
tmp="$(cd "$tmp" && pwd -P)"
busy_pid=""
cleanup() {
  [[ -z "$busy_pid" ]] || kill "$busy_pid" 2>/dev/null || true
  rm -rf "$tmp"
}
trap cleanup EXIT

out="$tmp/out"
checks=0
OLD=202001010000

fail() {
  echo "FAIL: $*" >&2
  [[ ! -s "$out" ]] || sed 's/^/  | /' "$out" >&2
  exit 1
}

ok() {
  checks=$((checks + 1))
  echo "ok: $*"
}

old() {
  find "$@" -exec touch -t "$OLD" {} +
}

present() {
  local p
  for p in "$@"; do [[ -e "$p" ]] || fail "нет $p"; done
}

absent() {
  local p
  for p in "$@"; do [[ ! -e "$p" ]] || fail "осталось $p"; done
}

expect_code() {
  local want="$1" desc="$2" code=0
  shift 2
  (cd "$repo" && "$@") >"$out" 2>&1 || code=$?
  [[ "$code" -eq "$want" ]] || fail "$desc: код $code, ожидался $want"
  ok "$desc"
}

repo="$tmp/repo"
mkdir -p "$repo/docs/plans/completed" "$repo/docs/plans/journal"
git -C "$repo" init -q
git -C "$repo" config user.name test
git -C "$repo" config user.email test@example.invalid
git -C "$repo" commit -q --allow-empty -m init

# --- clean-build -------------------------------------------------------------------------------------------

P="$repo/target/debug"
OLDH=1111111111111111
NEWH=2222222222222222
DEPH=3333333333333333
DEP2H=4444444444444444
mkdir -p "$P/.fingerprint/old-$OLDH" "$P/.fingerprint/new-$NEWH" "$P/.fingerprint/dep-$DEPH" \
  "$P/.fingerprint/dep2-$DEP2H" "$P/build/old-$OLDH/out" "$P/deps" "$P/incremental/old-aaaa/s-1" "$P/incremental/new-bbbb/s-2" \
  "$P/incremental/mixed-cccc/s-3"
touch "$P/.fingerprint/old-$OLDH/lib-old" "$P/.fingerprint/new-$NEWH/lib-new" \
  "$P/build/old-$OLDH/out/gen.rs" "$P/deps/libold-$OLDH.rlib" \
  "$P/deps/old-$OLDH.d" "$P/deps/libnew-$NEWH.rlib" "$P/deps/libdep-$DEPH.rlib" \
  "$P/incremental/old-aaaa/s-1/query-cache.bin" "$P/incremental/new-bbbb/s-2/query-cache.bin" \
  "$P/incremental/mixed-cccc/s-3/stale.o" "$P/incremental/mixed-cccc/s-3/dep-graph.bin"
printf 'int f(void) { return 1; }\n' >"$tmp/a.c"
printf 'int f(void);\nint main(void) { return f() - 1; }\n' >"$tmp/m.c"
cc -g -c "$tmp/a.c" -o "$P/deps/new-$NEWH.keep.rcgu.o"
cc -g "$tmp/m.c" "$P/deps/new-$NEWH.keep.rcgu.o" -o "$P/deps/new-$NEWH"
nm -pa "$P/deps/new-$NEWH" | grep -q "OSO $P/deps/new-$NEWH.keep.rcgu.o" || fail "cc не записал карту отладки"
# Второй Mach-O: nm с несколькими файлами печатает заголовки и пустые строки.
cc -g "$tmp/m.c" "$tmp/a.c" -o "$P/deps/other-$NEWH"
touch "$P/deps/new-$NEWH.fresh.rcgu.o"
printf x >"$P/deps/new-$NEWH.drop.rcgu.o"
ln "$P/deps/new-$NEWH.drop.rcgu.o" "$P/incremental/old-aaaa/s-1/drop.o"
old "$P/.fingerprint/old-$OLDH" "$P/build/old-$OLDH" "$P/deps/libold-$OLDH.rlib" "$P/deps/old-$OLDH.d" \
  "$P/incremental/old-aaaa" "$P/deps/new-$NEWH.keep.rcgu.o" "$P/deps/new-$NEWH.drop.rcgu.o" \
  "$P/incremental/mixed-cccc/s-3/stale.o"
# Хэши fingerprint: файл единицы хранит u64 байтами little-endian, JSON зависимой единицы — тот же u64 десятично.
# new зависит от dep (хэш 1), dep — от dep2 (хэш 2); dep и dep2 собраны давно, old ни от кого не нужна.
printf 'ffffffffffffff00\n' >"$P/.fingerprint/new-$NEWH/lib-new"
printf '{"rustc":1,"deps":[[7,"dep",false,1]],"local":[]}\n' >"$P/.fingerprint/new-$NEWH/lib-new.json"
printf '0100000000000000\n' >"$P/.fingerprint/dep-$DEPH/lib-dep"
printf '{"rustc":1,"deps":[[8,"dep2",false,2]],"local":[]}\n' >"$P/.fingerprint/dep-$DEPH/lib-dep.json"
printf '0200000000000000\n' >"$P/.fingerprint/dep2-$DEP2H/lib-dep2"
printf '{"rustc":1,"deps":[],"local":[]}\n' >"$P/.fingerprint/dep2-$DEP2H/lib-dep2.json"
printf '0300000000000000\n' >"$P/.fingerprint/old-$OLDH/lib-old"
printf '{"rustc":1,"deps":[[9,"dep2",false,2]],"local":[]}\n' >"$P/.fingerprint/old-$OLDH/lib-old.json"
old "$P/.fingerprint/dep-$DEPH" "$P/.fingerprint/dep2-$DEP2H" "$P/deps/libdep-$DEPH.rlib"
old "$P/.fingerprint/old-$OLDH"

expect_code 2 "clean-build без AGE" "$build"
grep -q 'AGE обязателен' "$out" || fail "нет сообщения об AGE"
expect_code 2 "clean-build с пустым AGE" "$build" ""
expect_code 2 "clean-build с AGE без единицы" "$build" 7
expect_code 2 "clean-build с нулевым AGE" "$build" 0d
expect_code 2 "clean-build с неизвестным флагом" "$build" --force 1d

printf '#include <unistd.h>\nint main(void) { for (;;) pause(); }\n' >"$tmp/busy.c"
cc "$tmp/busy.c" -o "$tmp/clean-busy-test"
"$tmp/clean-busy-test" &
busy_pid=$!
deadline=$(($(date +%s) + 10))
until pgrep -x clean-busy-test >/dev/null; do
  [[ $(date +%s) -lt $deadline ]] || fail "процесс clean-busy-test не появился"
done
CLEAN_BUSY_PROCS=clean-busy-test expect_code 3 "clean-build при идущей сборке" "$build" 1d
present "$P/.fingerprint/old-$OLDH" "$P/deps/libold-$OLDH.rlib"
CLEAN_BUSY_PROCS=clean-busy-test expect_code 0 "clean-build --dry-run при идущей сборке" "$build" --dry-run 1d
kill "$busy_pid"
wait "$busy_pid" 2>/dev/null || true
busy_pid=""

export CLEAN_BUSY_PROCS=""
expect_code 0 "clean-build --dry-run" "$build" --dry-run 1d
present "$P/.fingerprint/old-$OLDH" "$P/deps/libold-$OLDH.rlib" "$P/incremental/old-aaaa" \
  "$P/deps/new-$NEWH.drop.rcgu.o"
grep -q 'устаревших единиц cargo: 1$' "$out" || fail "dry-run: ожидалась одна устаревшая единица"
grep -q 'каталогов incremental: 1$' "$out" || fail "dry-run: ожидался один каталог incremental"
grep -q 'защищено картами отладки: 1$' "$out" || fail "dry-run: ожидался один защищённый путь"
ok "clean-build --dry-run ничего не удаляет и считает"

expect_code 0 "clean-build 1d" "$build" 1d
absent "$P/.fingerprint/old-$OLDH" "$P/build/old-$OLDH" "$P/deps/libold-$OLDH.rlib" "$P/deps/old-$OLDH.d" \
  "$P/incremental/old-aaaa" "$P/deps/new-$NEWH.drop.rcgu.o"
present "$P/.fingerprint/new-$NEWH" "$P/.fingerprint/dep-$DEPH" "$P/.fingerprint/dep2-$DEP2H" "$P/deps/libdep-$DEPH.rlib" \
  "$P/deps/libnew-$NEWH.rlib" "$P/deps/new-$NEWH" "$P/deps/new-$NEWH.keep.rcgu.o" \
  "$P/deps/new-$NEWH.fresh.rcgu.o" "$P/incremental/new-bbbb" "$P/incremental/mixed-cccc/s-3/stale.o"
ok "clean-build удаляет старое и оставляет свежее, зависимости свежего и нужное карте отладки"

expect_code 0 "clean-build без target/" env CARGO_TARGET_DIR="$tmp/none" "$build" 1d

# --- clean-runs --------------------------------------------------------------------------------------------

T="$repo/target"
mkdir -p "$T/passports/20200101-000000-1" "$T/passports/20200101-000000-4" "$T/passports/20200101-000000-5" \
  "$T/e2e/appkit/20200101-000000-2" "$T/e2e/appkit/20200101-000000-6" "$T/probes/x/20200101-000000-7/bundle" \
  "$T/np-task2" "$T/runs/20200101-done/task1" "$T/runs/20200102-recent/task1" "$T/runs/20200103-moving/task1" \
  "$T/runs/20990101-open/task1" "$T/passports/20200101-000000-3"
for d in "$T"/passports/* "$T"/e2e/appkit/* "$T/probes/x/20200101-000000-7/bundle" "$T/np-task2" "$T"/runs/*/task1; do
  touch "$d/out.log"
done
printf 'Выход — `target/passports/<время>-<pid>/`. Прогон: target/passports/20200101-000000-1/out.log.\n' \
  >"$repo/docs/plans/20990101-open.md"
printf 'Сверка: `target/e2e/appkit/20200101-000000-2`.\n' >"$repo/docs/plans/journal/20990101-open.md"
printf 'план\n' >"$repo/docs/plans/completed/20200101-done.md"
git -C "$repo" add docs/plans/completed/20200101-done.md
GIT_COMMITTER_DATE="2020-01-02T00:00:00" GIT_AUTHOR_DATE="2020-01-02T00:00:00" \
  git -C "$repo" commit -q -m "move done"
printf 'план\n' >"$repo/docs/plans/completed/20200102-recent.md"
git -C "$repo" add docs/plans/completed/20200102-recent.md
git -C "$repo" commit -q -m "move recent"
printf 'Прогон target/passports/20200101-000000-3.\n' >"$repo/docs/plans/completed/20200103-moving.md"
old "$T/passports/20200101-000000-1" "$T/passports/20200101-000000-3" "$T/passports/20200101-000000-4" \
  "$T/e2e" "$T/probes" "$T/np-task2" "$T/runs"

expect_code 2 "clean-runs без AGE" "$runs"
expect_code 2 "clean-runs с AGE в минутах" "$runs" 30m
expect_code 0 "clean-runs --dry-run" "$runs" --dry-run 1d
present "$T/passports/20200101-000000-4" "$T/runs/20200101-done/task1"
grep -q 'прогонов к удалению: 4,' "$out" || fail "dry-run: ожидались четыре прогона"
grep -q 'оставлено по ссылке незакрытого плана: 3$' "$out" || fail "dry-run: ожидались три ссылки"
ok "clean-runs --dry-run ничего не удаляет и считает"

expect_code 0 "clean-runs 1d" "$runs" 1d
absent "$T/passports/20200101-000000-4" "$T/e2e/appkit/20200101-000000-6" "$T/probes/x/20200101-000000-7" \
  "$T/runs/20200101-done/task1"
present "$T/passports/20200101-000000-1" "$T/passports/20200101-000000-3" "$T/passports/20200101-000000-5" \
  "$T/e2e/appkit/20200101-000000-2" "$T/np-task2" "$T/runs/20200102-recent/task1" \
  "$T/runs/20200103-moving/task1" "$T/runs/20990101-open/task1"
ok "clean-runs удаляет старые прогоны и выводы закрытых планов, ссылки и неизвестное оставляет"

echo "test-clean: проверок $checks, все прошли"
