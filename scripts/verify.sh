#!/usr/bin/env bash
#
# Verifies a koma checkout: format, wasm build, lint, and tests.
#
# `trunk build` comes before clippy and tests because the Tauri build script
# embeds dist/ and refuses to compile when that folder is missing. The script
# needs no display and no secret.
#
# Usage: bash scripts/verify.sh
# Exit:  0 when every step passed, 1 when a step failed, 2 on a bad argument or
#        a tool that is not on PATH.

set -uo pipefail

script_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(dirname "$script_dir")
cd "$repo_root" || exit 2

for argument in "$@"; do
  case "$argument" in
    -h | --help)
      sed -n '2,10p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      printf 'verify: unknown argument: %s\n' "$argument" >&2
      exit 2
      ;;
  esac
done

# `set -e` is off on purpose: one broken gate must not hide the others, so each
# step records its own result and the summary decides the exit code.
results=()
failures=0
started=$SECONDS

run_step() {
  local name="$1"
  shift

  printf '\n== %s ==\n' "$name"
  if "$@"; then
    results+=("PASS  $name")
  else
    local status=$?
    results+=("FAIL  $name (exit $status)")
    failures=$((failures + 1))
  fi
}

require_tool() {
  if ! command -v "$1" >/dev/null 2>&1; then
    printf 'verify: %s is not on PATH\n' "$1" >&2
    exit 2
  fi
}

require_tool cargo
require_tool trunk

printf 'verify: %s\n' "$repo_root"
printf 'verify: %s\n' "$(cargo --version)"
printf 'verify: %s\n' "$(trunk --version)"

run_step "rust format" cargo fmt --all --check
run_step "wasm build" trunk build
run_step "rust lint" cargo clippy --workspace --all-targets -- -D warnings
run_step "rust tests" cargo test --workspace

printf '\n== summary ==\n'
for result in "${results[@]}"; do
  printf '%s\n' "$result"
done
printf 'elapsed: %ss\n' "$((SECONDS - started))"

if [[ "$failures" -gt 0 ]]; then
  printf 'verify: %s step(s) failed\n' "$failures" >&2
  exit 1
fi

printf 'verify: ok\n'
