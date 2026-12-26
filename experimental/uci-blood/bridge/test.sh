#!/bin/sh
# Builds the Blood library in a temporary workspace, then runs the Rust side against it.
# Needs blood 0.0.20, Clang 16+ and Cargo. Extra arguments go to `cargo test`.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(dirname -- "$here")
stage=$(mktemp -d "${TMPDIR:-/tmp}/uci-bridge.XXXXXX")
trap 'rm -rf -- "$stage"' EXIT

# `Dep` needs a workspace and the parent has none, so make one here.
mkdir "$stage/native" "$stage/uci" "$stage/uci_c" "$stage/static" "$stage/dylib"
cp "$root/package.blood" "$root/lib.blood" "$root/bridge.blood" "$stage/uci/"
cp "$here/package.blood" "$here/abi.blood" "$stage/uci_c/"
echo 'Workspace { members: ["uci", "uci_c"] }' > "$stage/workspace.blood"
# The all-Blood reference program is its own package: a workspace member's `main` gets no host.
cp "$root/package.blood" "$root/lib.blood" "$root/replay.blood" "$stage/native/"
(cd "$stage/native" && blood build uci.replay.main -o "$stage/replay")
cd "$stage"
blood check
blood lint
blood build uci_c --release --opt 3 --emit staticlib --emit-header uci_c.h -o static/libuci_c.a
blood build uci_c --release --opt 3 --emit cdylib -o dylib/libuci_c.so

# The generated header must have the layout src/lib.rs asserts.
cat > layout.c <<'C'
#include "uci_c.h"
#define AT(T, f, n) _Static_assert(offsetof(T, f) == n, #f)
AT(uci_bridge_InfoOut, nodes, 0); AT(uci_bridge_InfoOut, time_ms, 8);
AT(uci_bridge_InfoOut, pv_start, 16); AT(uci_bridge_InfoOut, pv_end, 24);
AT(uci_bridge_InfoOut, score, 32); AT(uci_bridge_InfoOut, depth, 40);
AT(uci_bridge_InfoOut, multipv, 44); AT(uci_bridge_InfoOut, score_kind, 48);
AT(uci_bridge_InfoOut, bound, 52); AT(uci_bridge_InfoOut, present, 56);
AT(uci_bridge_InfoOut, reserved, 60);
AT(uci_bridge_BestMoveOut, best_start, 0); AT(uci_bridge_BestMoveOut, best_end, 8);
AT(uci_bridge_BestMoveOut, ponder_start, 16); AT(uci_bridge_BestMoveOut, ponder_end, 24);
_Static_assert(sizeof(uci_bridge_InfoOut) == 64, "InfoOut");
_Static_assert(sizeof(uci_bridge_BestMoveOut) == 32, "BestMoveOut");
int32_t (*info)(const uint8_t *, size_t, uci_bridge_InfoOut *) = er_uci_parse_info;
int32_t (*bestmove)(const uint8_t *, size_t, uci_bridge_BestMoveOut *) = er_uci_parse_bestmove;
C
"${CC:-cc}" -std=c11 -Wall -Werror -fsyntax-only layout.c

cd "$here"
export UCI_REPLAY="$stage/replay"
for link in static dylib; do
    echo "== $link"
    export UCI_BRIDGE_LINK=$link UCI_BRIDGE_LIB="$stage/$link"
    cargo test --release --locked "$@"
    cargo run --release --locked --example cost
    cargo run --release --locked --example corpus
done
