#!/usr/bin/env bash
# Run only the test targets whose inputs differ from a base revision.
set -euo pipefail

cd "$(dirname "$0")/.."
if [ $# -gt 0 ] && [ -n "$1" ]; then
  base="$1"
elif git rev-parse --verify origin/main >/dev/null 2>&1; then
  base=$(git merge-base HEAD origin/main)
elif git rev-parse --verify HEAD >/dev/null 2>&1; then
  base="HEAD"
else
  echo "test-affected: no git history yet; running full test suite"
  exec just test
fi

files=$({ git diff --name-only "$base" --; git ls-files --others --exclude-standard; } | sort -u)
if [ -z "$files" ]; then
  echo "test-affected: no changed files relative to $base"
  exit 0
fi

run_lib=0
run_doc=0
run_headless=0
run_examples=0
unknown_reasons=()

while IFS= read -r file; do
  [ -z "$file" ] && continue
  case "$file" in
    Cargo.toml | Cargo.lock | .cargo/* | rust-toolchain* | scripts/link-linux-libs.sh | src/*)
      run_lib=1
      run_doc=1
      run_headless=1
      run_examples=1
      ;;
    tests/headless.rs)
      run_headless=1
      ;;
    examples/*)
      run_examples=1
      ;;
    README.md | AGENTS.md | LICENSE | .gitignore | .github/* | docs/* | justfile | scripts/test-affected.sh)
      ;;
    *)
      run_lib=1
      run_doc=1
      run_headless=1
      unknown_reasons+=("$file")
      ;;
  esac
done <<<"$files"

selected=()
[ "$run_lib" = 1 ] && selected+=(lib)
[ "$run_headless" = 1 ] && selected+=(headless)
[ "$run_doc" = 1 ] && selected+=(doc)
[ "$run_examples" = 1 ] && selected+=(examples)

if [ ${#selected[@]} -eq 0 ]; then
  echo "test-affected: no test inputs differ from $base"
  exit 0
fi

if [ ${#unknown_reasons[@]} -gt 0 ]; then
  echo "test-affected: unknown impact for ${unknown_reasons[*]}; selecting crate tests"
fi
echo "test-affected: ${selected[*]} (base $base)"

if [ "$run_lib" = 1 ]; then
  just test-unit
fi
if [ "$run_headless" = 1 ]; then
  just test-headless
fi
if [ "$run_doc" = 1 ]; then
  just test-doc
fi
if [ "$run_examples" = 1 ]; then
  cargo check --locked --examples
fi
