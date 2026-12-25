#!/usr/bin/env bash
# Tests what a change can break: the crates it touches and every crate that
# depends on one of them. CI and releases test the whole workspace.
#
#   tools/test.sh          uncommitted changes
#   tools/test.sh main     everything since this branch left main
#   tools/test.sh --all    the whole workspace, as CI does
#   tools/test.sh --list   only name the crates
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

list=0
if [ "${1:-}" = --list ]; then list=1; shift; fi
all=(cargo test --workspace --all-features --no-fail-fast)
if [ "${1:-}" = --all ]; then exec "${all[@]}"; fi

base="$(git merge-base "${1:-HEAD}" HEAD)"
changed="$(git diff --name-only "$base"; git ls-files --others --exclude-standard)"

worlds=tektomancer-workspace-tests # tests/, the package at the root
crates=""
while IFS= read -r path; do
  case "$path" in
    crates/*/*.md | docs/* | apps/* | site/* | *.md) ;;
    crates/*/*) path="${path#crates/}"; crates+="${path%%/*} " ;;
    assets/tactical/*) crates+="tektomancer-tactical " ;;
    bindings/* | contract-kit/*) crates+="tektomancer-server " ;;
    tests/support/* | Cargo.toml | Cargo.lock | rust-toolchain.toml)
      if [ "$list" = 1 ]; then echo "everything ($path changed)"; exit 0; fi
      exec "${all[@]}" ;;
    tests/*) crates+="$worlds " ;;
  esac
done <<<"$changed"
if [ -z "$crates" ]; then echo "no Rust code changed"; exit 0; fi

affected="$(for crate in $(tr ' ' '\n' <<<"$crates" | sort -u); do
  # A deleted crate has no tests left to run.
  if [ -f "crates/$crate/Cargo.toml" ] || [ "$crate" = "$worlds" ]; then
    cargo tree --workspace --invert "$crate" --edges all --prefix none --format '{p}'
  fi
done | awk '/^tektomancer/ {print $1}' | sort -u)"
if [ "$list" = 1 ]; then echo "$affected"; exit 0; fi

status=0
packages=()
for crate in $affected; do
  if [ "$crate" != "$worlds" ]; then packages+=(-p "$crate"); fi
done
echo "testing:" $affected
if [ "${#packages[@]}" -gt 0 ]; then
  cargo test --all-features --no-fail-fast "${packages[@]}" || status=1
fi
# The pinned worlds take minutes and only change with the code that makes them.
is() { grep -qx "$1" <<<"$affected"; }
if is "$worlds"; then
  skip=()
  if ! is tektomancer && [[ " $crates" != *" $worlds "* ]]; then
    skip=(-- --skip recipe_ --skip the_legacy_world)
    if ! is tektomancer-refine; then skip+=(--skip arid_recipe7); fi
  fi
  cargo test -p "$worlds" --all-features ${skip[@]+"${skip[@]}"} || status=1
fi
exit "$status"
