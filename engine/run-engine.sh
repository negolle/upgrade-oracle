#!/usr/bin/env sh
# Starts the engine bridge. POB_DIR defaults to the vendored Path of Building checkout.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
POB_DIR="${POB_DIR:-$HERE/../vendor/PathOfBuilding-PoE2}"
LUAJIT="${LUAJIT:-luajit}"
cd "$POB_DIR/src"
export LUA_PATH="../runtime/lua/?.lua;../runtime/lua/?/init.lua;${LUA_PATH:-;}"
exec "$LUAJIT" "$HERE/bridge.lua"
