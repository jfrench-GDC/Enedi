#!/usr/bin/env bash
# sqlite-wasm-rs compiles SQLite with clang --target=wasm32-unknown-unknown.
# Apple clang does not ship that backend. Homebrew LLVM does.
set -euo pipefail

clang_has_wasm32() {
  command -v clang >/dev/null 2>&1 || return 1
  clang -print-targets 2>/dev/null | grep -Eq '(^|[[:space:]])wasm32[[:space:]]'
}

use_llvm_bin() {
  local llvm_bin="$1"
  [[ -x "$llvm_bin/clang" ]] || return 1
  export PATH="$llvm_bin:$PATH"
  export CC_wasm32_unknown_unknown="$llvm_bin/clang"
  if [[ -d "$(dirname "$llvm_bin")/lib" ]]; then
    export LIBCLANG_PATH="$(dirname "$llvm_bin")/lib"
  fi
}

if [[ "$(uname -s)" == Darwin ]] && command -v brew >/dev/null 2>&1; then
  brew list llvm >/dev/null 2>&1 || brew install llvm
  use_llvm_bin "$(brew --prefix llvm)/bin"
fi

if ! clang_has_wasm32; then
  echo "clang cannot target wasm32-unknown-unknown; install LLVM with a wasm32 backend" >&2
  return 1 2>/dev/null || exit 1
fi

if [[ -z "${CC_wasm32_unknown_unknown:-}" ]]; then
  export CC_wasm32_unknown_unknown="$(command -v clang)"
fi
