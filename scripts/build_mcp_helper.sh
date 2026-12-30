#!/bin/bash
# Builds doctored-mcp, the stdio MCP helper (mcp-proxy/, a Blood program), at the path given.
# The app build's "Build MCP Helper" phase and mcp-proxy/build.rs both build it here. The
# compiler is $BLOOD, else ~/.blood/bin/blood, else blood on PATH; package.blood pins its version.
#
#     bash scripts/build_mcp_helper.sh <output path>
set -euo pipefail
OUT="${1:?usage: build_mcp_helper.sh <output path>}"
BLOOD="${BLOOD:-$HOME/.blood/bin/blood}"
if [ ! -x "$BLOOD" ]; then BLOOD=blood; fi
cd "$(dirname "$0")/../mcp-proxy"
MACOSX_DEPLOYMENT_TARGET=15.0 "$BLOOD" build doctored_mcp.main -o "$OUT"
