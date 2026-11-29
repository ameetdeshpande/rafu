#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

# Never block silently on a busy or stale `.build/.lock` — see
# script/await_build_lock.sh and AGENTS.md "Build lock".
"$ROOT_DIR/script/await_build_lock.sh"

# RAFU_TEST_FLAGS lets CI inject flags (e.g. --no-parallel) without changing
# the local default. Word splitting on the expansion is intentional.
#
# RAFU_TEST_WATCHDOG_SECONDS makes a hung suite name itself. A test process
# whose standard output is a pipe (CI) writes 64 KB at a time, so when one
# test hangs the log stops up to ~350 tests before it and the log alone cannot
# name it (the 2026-11-29 CI stall: 26 silent minutes, then the job timeout).
# After that many seconds the watchdog prints the last events of each SwiftPM
# event-stream file (SwiftPM gives each test host one, written event by event:
# the last "testStarted" without a later "testEnded" is the hung test), the
# process list (a stopped or waiting child process shows here) and a stack
# sample of each test host, then stops the run so the job fails with that
# evidence instead of a bare timeout.
# One sleep, no polling. A pseudo-terminal (`script`) must NOT be used instead:
# it gives the terminal tests a controlling tty and a spawned interactive zsh
# is stopped by SIGTTIN, a hang of its own (see
# docs/references/ci-headless-test-hang.md).
# shellcheck disable=SC2086
if [[ -z "${RAFU_TEST_WATCHDOG_SECONDS:-}" ]]; then
  swift test ${RAFU_TEST_FLAGS:-} "$@"
  exit $?
fi

# The event-stream flag makes SwiftPM keep one live event file for each test
# host (written event by event, unlike the 64 KB-buffered log).
swift test ${RAFU_TEST_FLAGS:-} --event-stream-version 0 \
  --event-stream-output-path "${TMPDIR:-/tmp}/rafu-test-events.jsonl" "$@" &
test_pid=$!

watchdog() {
  sleep "$RAFU_TEST_WATCHDOG_SECONDS" &
  local sleeper=$!
  trap 'kill "$sleeper" 2>/dev/null; exit 0' TERM
  wait "$sleeper" || exit 0
  echo "::error::RAFU_TEST_WATCHDOG: the test run is still going after ${RAFU_TEST_WATCHDOG_SECONDS}s"
  local stream
  for stream in "${TMPDIR:-/tmp}"/rafu-test-events*.jsonl \
    "${TMPDIR:-/tmp}"/swiftpm-test-output-*/event-stream-*.jsonl; do
    [[ -e "$stream" ]] || continue
    echo "---- last events of $stream"
    tail -n 4 "$stream" | cut -c1-500
  done
  echo "---- processes (system daemons left out)"
  ps -axo pid,ppid,pgid,stat,etime,pcpu,command | grep -vE " /(sbin|usr|System|Library)/" | cut -c1-220
  local host
  for host in $(pgrep -x -P "$test_pid" swiftpm-testing-helper); do
    echo "---- sample of test host $host (the frames below RafuAppTests/RafuCoreTests name the hung test)"
    sample "$host" 3 -file "${TMPDIR:-/tmp}/rafu-test-host-$host.sample.txt" >/dev/null 2>&1 || true
    grep -E "Tests\.|Tests\)|in Rafu(App|Core)" "${TMPDIR:-/tmp}/rafu-test-host-$host.sample.txt" | cut -c1-240 | head -60
  done
  kill "$test_pid" 2>/dev/null || true
  for host in $(pgrep -x -P "$test_pid" swiftpm-testing-helper); do kill "$host" 2>/dev/null || true; done
}
watchdog &
watchdog_pid=$!

status=0
wait "$test_pid" || status=$?
kill "$watchdog_pid" 2>/dev/null || true
exit "$status"

