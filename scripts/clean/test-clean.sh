#!/usr/bin/env bash
# Тест clean-build.sh и clean-runs.sh на временном репозитории со своим target/.
#
# Старые файлы получают время 2020-01-01 через touch -t, свежие — текущее. Карту отладки даёт настоящий Mach-O,
# собранный cc -g из объектного файла в deps/. Занятость — блокировка cargo, которую держит /usr/bin/lockf, и процесс,
# запущенный из deps/.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
build="$here/clean-build.sh"
runs="$here/clean-runs.sh"

tmp="$(mktemp -d "${TMPDIR:-/tmp}/shellio-test-clean.XXXXXX")"
tmp="$(cd "$tmp" && pwd -P)"
holder_pid=""
busy_pid=""
run_pid=""
cleanup() {
  [[ ! -s "$tmp/held.pid" ]] || kill "$(cat "$tmp/held.pid")" 2>/dev/null || true
  local p
  for p in "$holder_pid" "$busy_pid" "$run_pid"; do
    [[ -z "$p" ]] || kill "$p" 2>/dev/null || true
  done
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

# Ждёт условия без sleep: до 10 секунд.
await() {
  local desc="$1" deadline=$(($(date +%s) + 10))
  shift
  until "$@"; do
    [[ $(date +%s) -lt $deadline ]] || fail "не дождался: $desc"
  done
}

# lockf держит блокировку, пока жив его потомок; pid потомка — в held.pid.
hold_lock() {
  rm -f "$tmp/held.pid"
  /usr/bin/lockf -k -t 0 "$1" sh -c 'echo $$ >"$0"; exec "$1"' "$tmp/held.pid" "$tmp/clean-pause" &
  holder_pid=$!
  await "блокировка $1" test -s "$tmp/held.pid"
}

release_lock() {
  kill "$(cat "$tmp/held.pid")"
  wait "$holder_pid" 2>/dev/null || true
  holder_pid=""
  rm -f "$tmp/held.pid"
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
REVH=5555555555555555
mkdir -p "$P/.fingerprint/old-$OLDH" "$P/.fingerprint/new-$NEWH" "$P/.fingerprint/dep-$DEPH" \
  "$P/.fingerprint/dep2-$DEP2H" "$P/.fingerprint/revive-$REVH" "$P/build/old-$OLDH/out" "$P/deps" "$P/incremental/old-aaaa/s-1" "$P/incremental/new-bbbb/s-2" \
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
# revive устарела к подсчёту, но собирается заново, пока clean-build ждёт блокировку.
printf '0500000000000000\n' >"$P/.fingerprint/revive-$REVH/lib-revive"
printf '{"rustc":1,"deps":[],"local":[]}\n' >"$P/.fingerprint/revive-$REVH/lib-revive.json"
touch "$P/deps/librevive-$REVH.rlib"
old "$P/.fingerprint/revive-$REVH" "$P/deps/librevive-$REVH.rlib"

expect_code 2 "clean-build без AGE" "$build"
grep -q 'AGE обязателен' "$out" || fail "нет сообщения об AGE"
expect_code 2 "clean-build с пустым AGE" "$build" ""
expect_code 2 "clean-build с AGE без единицы" "$build" 7
expect_code 2 "clean-build с нулевым AGE" "$build" 0d
expect_code 2 "clean-build с неизвестным флагом" "$build" --force 1d

printf '#include <unistd.h>\nint main(void) { for (;;) pause(); }\n' >"$tmp/busy.c"
cc "$tmp/busy.c" -o "$tmp/clean-pause"

hold_lock "$P/.cargo-build-lock"
CLEAN_LOCK_WAIT=1 expect_code 3 "clean-build при занятой блокировке cargo" "$build" 1d
grep -q 'блокировки не получены' "$out" || fail "нет сообщения о блокировках"
present "$P/.fingerprint/old-$OLDH" "$P/deps/libold-$OLDH.rlib" "$P/incremental/old-aaaa"
expect_code 0 "clean-build --dry-run при занятой блокировке cargo" "$build" --dry-run 1d
release_lock

# Тестовый бинарь: cargo test отпускает блокировки на время прогона.
cp "$tmp/clean-pause" "$P/deps/clean-pause"
"$P/deps/clean-pause" &
busy_pid=$!
await "процесс из deps/" pgrep -q -x clean-pause
CLEAN_LOCK_WAIT=1 expect_code 3 "clean-build при процессе из deps/" "$build" 1d
grep -q 'идут тесты cargo' "$out" || fail "нет сообщения о тестах"
present "$P/.fingerprint/old-$OLDH" "$P/deps/libold-$OLDH.rlib"
kill "$busy_pid"
wait "$busy_pid" 2>/dev/null || true
busy_pid=""
rm "$P/deps/clean-pause"

# cargo test между бинарями: процесса из deps/ нет, но cargo с рабочим каталогом в дереве ещё жив.
mkdir "$tmp/bin"
cp "$tmp/clean-pause" "$tmp/bin/cargo"
(cd "$repo" && exec "$tmp/bin/cargo") &
busy_pid=$!
cargo_started() { [[ "$(ps -p "$busy_pid" -o comm= 2>/dev/null)" == "$tmp/bin/cargo" ]]; }
await "cargo в дереве" cargo_started
CLEAN_LOCK_WAIT=1 expect_code 3 "clean-build при cargo в дереве" "$build" 1d
grep -q 'идут тесты cargo' "$out" || fail "нет сообщения о тестах"
present "$P/.fingerprint/old-$OLDH" "$P/deps/libold-$OLDH.rlib"
kill "$busy_pid"
wait "$busy_pid" 2>/dev/null || true
busy_pid=""

expect_code 0 "clean-build --dry-run" "$build" --dry-run 1d
present "$P/.fingerprint/old-$OLDH" "$P/deps/libold-$OLDH.rlib" "$P/incremental/old-aaaa" \
  "$P/deps/new-$NEWH.drop.rcgu.o"
grep -q 'устаревших единиц cargo: 2$' "$out" || fail "dry-run: ожидались две устаревшие единицы"
grep -q 'каталогов incremental: 1$' "$out" || fail "dry-run: ожидался один каталог incremental"
grep -q 'защищено картами отладки: 1$' "$out" || fail "dry-run: ожидался один защищённый путь"
ok "clean-build --dry-run ничего не удаляет и считает"

hold_lock "$P/.cargo-build-lock"
(cd "$repo" && CLEAN_LOCK_WAIT=60 CLEAN_LOCK_CHUNK=2 "$build" 1d) >"$out" 2>&1 &
run_pid=$!
await "ожидание блокировки" grep -q 'блокировки cargo заняты' "$out"
touch "$P/.fingerprint/revive-$REVH/lib-revive.json"
release_lock
code=0
wait "$run_pid" || code=$?
run_pid=""
[[ "$code" -eq 0 ]] || fail "clean-build 1d после ожидания: код $code"
grep -q 'подсчёт повторён' "$out" || fail "нет повторного подсчёта после сборки"
grep -q 'порций [2-9]' "$out" || fail "перенос не разбит на порции"
ok "clean-build ждёт блокировку cargo, пересчитывает после сборки и переносит порциями"
absent "$P/.fingerprint/old-$OLDH" "$P/build/old-$OLDH" "$P/deps/libold-$OLDH.rlib" "$P/deps/old-$OLDH.d" \
  "$P/incremental/old-aaaa" "$P/deps/new-$NEWH.drop.rcgu.o"
present "$P/.fingerprint/new-$NEWH" "$P/.fingerprint/dep-$DEPH" "$P/.fingerprint/dep2-$DEP2H" "$P/deps/libdep-$DEPH.rlib" \
  "$P/deps/libnew-$NEWH.rlib" "$P/deps/new-$NEWH" "$P/deps/new-$NEWH.keep.rcgu.o" \
  "$P/deps/new-$NEWH.fresh.rcgu.o" "$P/incremental/new-bbbb" "$P/incremental/mixed-cccc/s-3/stale.o" \
  "$P/.fingerprint/revive-$REVH" "$P/deps/librevive-$REVH.rlib" "$P/.cargo-lock" "$P/.cargo-build-lock" \
  "$P/.cargo-artifact-lock"
absent "$repo/target/.clean-trash"
for l in .cargo-lock .cargo-build-lock .cargo-artifact-lock; do
  /usr/bin/lockf -k -t 0 "$P/$l" true || fail "блокировка $l осталась взятой"
done
ok "clean-build удаляет старое и оставляет свежее, зависимости свежего и нужное карте отладки"

expect_code 0 "clean-build, когда удалять нечего" "$build" 1d
grep -q 'удалено имён: 0,' "$out" || fail "повторный вызов что-то удалил"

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
