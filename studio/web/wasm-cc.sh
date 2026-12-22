#!/usr/bin/env bash
# sqlite-wasm-rs compiles SQLite C for wasm32-unknown-unknown. Apple clang has
# no wasm32 target, so a macOS browser build needs LLVM clang. Source this file
# so the compiler choice stays in the current shell.
#
#   source studio/web/wasm-cc.sh

wasm_cc_has_wasm32() {
  "$1" --print-targets 2>/dev/null | grep -Eq '^[[:space:]]*wasm32[[:space:]]'
}

wasm_cc_pick_llvm() {
  local formula prefix clang ar
  command -v brew >/dev/null 2>&1 || return 1
  for formula in llvm llvm@21 llvm@20 llvm@19 llvm@18; do
    prefix="$(brew --prefix "$formula" 2>/dev/null || true)"
    clang="$prefix/bin/clang"
    ar="$prefix/bin/llvm-ar"
    if [[ -x "$clang" ]] && wasm_cc_has_wasm32 "$clang"; then
      printf '%s\n%s\n' "$clang" "$ar"
      return 0
    fi
  done
  return 1
}

# cc-rs reads CC_wasm32_unknown_unknown. Bash cannot export the hyphenated name.
if [[ -z "${CC_wasm32_unknown_unknown:-}" ]]; then
  hyphen_cc="$(printenv 'CC_wasm32-unknown-unknown' || true)"
  if [[ -n "$hyphen_cc" ]]; then
    export CC_wasm32_unknown_unknown="$hyphen_cc"
  elif command -v clang >/dev/null 2>&1 && wasm_cc_has_wasm32 clang; then
    export CC_wasm32_unknown_unknown=clang
  else
    picked="$(wasm_cc_pick_llvm || true)"
    if [[ -z "$picked" ]] && command -v brew >/dev/null 2>&1; then
      brew install llvm
      picked="$(wasm_cc_pick_llvm || true)"
    fi
    if [[ -z "$picked" ]]; then
      echo "Studio's browser build needs a clang that can target wasm32-unknown-unknown." >&2
      echo "Apple clang cannot. On macOS: brew install llvm" >&2
      return 1 2>/dev/null || exit 1
    fi
    export CC_wasm32_unknown_unknown="$(printf '%s\n' "$picked" | sed -n '1p')"
    ar="$(printf '%s\n' "$picked" | sed -n '2p')"
    if [[ -x "$ar" ]]; then
      export AR_wasm32_unknown_unknown="$ar"
    fi
  fi
fi

if [[ -z "${AR_wasm32_unknown_unknown:-}" ]]; then
  hyphen_ar="$(printenv 'AR_wasm32-unknown-unknown' || true)"
  if [[ -n "$hyphen_ar" ]]; then
    export AR_wasm32_unknown_unknown="$hyphen_ar"
  elif [[ "${CC_wasm32_unknown_unknown}" == */* ]]; then
    dir="$(dirname "$CC_wasm32_unknown_unknown")"
    if [[ -x "$dir/llvm-ar" ]]; then
      export AR_wasm32_unknown_unknown="$dir/llvm-ar"
    fi
  elif command -v llvm-ar >/dev/null 2>&1; then
    export AR_wasm32_unknown_unknown=llvm-ar
  fi
fi
