set positional-arguments

# Where setup links libraries whose -dev packages are not installed.
export LIBRARY_PATH := justfile_directory() / ".cache/linkdeps"

default:
    @just --list

# Prepare development dependencies
setup: link
    cargo fetch --locked

# Make the linked system libraries available
[private]
link:
    bash scripts/link-linux-libs.sh

# Run unit tests only; an optional filter narrows them
test-unit *filter: link
    cargo test --locked --lib "$@"

# Run headless GPUI integration tests; an optional filter narrows them
test-headless *filter: link
    cargo test --locked --test headless -- "$@"

# Run documentation tests
test-doc: link
    cargo test --locked --doc

# Run the full test suite; an optional filter narrows unit and headless tests
test *filter: link
    #!/usr/bin/env bash
    set -euo pipefail
    if [ $# -eq 0 ]; then
      cargo test --locked --lib
      cargo test --locked --test headless
      cargo test --locked --doc
    else
      cargo test --locked --lib "$@"
      cargo test --locked --test headless -- "$@"
    fi

# Run only tests whose inputs differ from a base revision
test-affected base="": link
    bash scripts/test-affected.sh "{{ base }}"

# Run the demo screenshot example (pass subcommands like `list` or `capture .tmp/demo`)
example *args: link
    cargo run --locked --example demo -- "$@"

# Apply formatting
fmt:
    cargo fmt --all

# Fail on unformatted files without rewriting them
fmt-check:
    cargo fmt --all -- --check

# Run Clippy with warnings as errors and verify rustdoc links
lint: link
    cargo clippy --locked --all-targets -- -D warnings
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --locked

# Require 90% line and function coverage across non-test crate sources
coverage: link
    cargo llvm-cov --locked --ignore-filename-regex '/tests\.rs|tests/' --fail-under-lines 90 --fail-under-functions 90

# Validate without modifying files
check: fmt-check lint test

# Remove ignored, reinstallable outputs and expired scratch files
clean:
    #!/bin/sh
    set -eu
    git config --no-includes --file .cleanup --list >/dev/null
    targets=$(git config --no-includes --file .cleanup --get-all clean.path) || test "$?" -eq 1
    printf '%s\n' "$targets" | while IFS= read -r target; do
        case "$target" in
            '') continue ;;
            /*|../*|*/../*|*/..|..|.|./*|*/./*) exit 1 ;;
            */) [ -d "$target" ] && [ ! -L "${target%/}" ] || continue ;;
            *) [ -f "$target" ] && [ ! -L "$target" ] || continue ;;
        esac
        git --literal-pathspecs clean -fdX -- "$target"
    done
    if [ -d .tmp ] && [ ! -L .tmp ] && git check-ignore -q -- .tmp/; then
        find .tmp -xdev -mindepth 1 -maxdepth 1 -type f -mtime +0 -ctime +0 \
            -exec git --literal-pathspecs clean -fX -- {} +
    fi
