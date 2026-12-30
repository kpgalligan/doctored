# mcp-proxy/CLAUDE.md — the stdio MCP helper's rules

Applies to everything under `mcp-proxy/`, the Blood program (`package.blood`) that is `doctored-mcp`:
the stdio MCP server bundled as `Doctored.app/Contents/Helpers/doctored-mcp`,
which external MCP clients start (decisions and traps in
`designs/agent-socket.md`, ported from Frame Job, then from Rust). `make mcp-test` checks, lints and
tests it and runs the black-box suite. `scripts/build_mcp_helper.sh` builds it, for `project.yml`'s
"Build MCP Helper" phase, which signs it (`--options runtime`, no entitlements), and for the tests;
"Write Agent Catalog" then writes the snapshot it falls back to. The crate here (`Cargo.toml`,
`build.rs`) is only those tests.

## Module map

One line per file; each file's `///` head and item docs hold its detail.

- `main.blood` — the stdin loop, the locks the session borrows, and one thread per request.
- `session.blood` — `dispatch` and `Session`: what is answered here and what is forwarded, the
  `list_changed` check and the stranded session.
- `socket.blood` — `socket_path`, `is_scratch`, `reach` and `post` (one `POST /mcp`, its body read by
  `Content-Length` or chunked).
- `launch.blood` — `ensure_running`: the locked launch of its own bundle and the poll until the
  socket answers or `launch_wait` ends; `open_arguments`, with the launch marker
  `HELPER_LAUNCH_ARGUMENT`.
- `bundle.blood` — `own_bundle` and `read_snapshot`, the catalog snapshot the build writes.
- `json.blood` — the JSON shapes it builds and `same`, JSON equality (`==` counts member order).
- `system.blood` — `Failure` (every failure is a sentence), OS error text, the environment read once
  at the start, and the libc calls `std` lacks.
- `mcp_versions.blood` — the helper's copy of `core/src/mcp_versions.rs`; the black-box suite holds
  the two equal.

## Rules

- **stdout is protocol only**; stderr lines start `doctored-mcp: `.
  **`initialize`, `ping` and `tools/list` never launch Doctored.**
- **The launch lock is held until the poll ends**, so a second helper's re-check
  finds the first one's instance. **No read timeout on a forwarded call** (a save
  may take minutes); only the session's `tools/list` passes `LIST_READ_TIMEOUT`.
- **Every launch ends `--args … -DRMCPHelperLaunch YES`** (`HELPER_LAUNCH_ARGUMENT`,
  the app's `AppUpdater.helperLaunchArgument`): no person opened the instance, so
  a published build's updater waits for the first activation. The person's socket
  gets `-n -g <bundle> --args -DRMCPHelperLaunch YES` and nothing else
  (`designs/sparkle-updates.md`).
- **A helper launches only its OWN bundle**; outside one a call answers the
  sentence naming the executable. No `std.Unsafe`; every `src/`
  file stays under 400 lines. Dependencies: Blood's `std` alone; the tests use `serde_json` and `tiny_http`
  0.12, the app's own transport, so a stub chunks exactly as the app does.
- Tests are black-box in `tests/stdio.rs`: the built binary copied into a fake
  bundle with a snapshot and a scratch `DR_AGENT_SOCKET`; a stub is `tiny_http`'s
  `Server::http_unix`. Only a `Fixture::launchable` fake bundle may reach
  `ensure_running`: its script records its launch, environment and arguments and
  exits without binding, and its `Drop` runs `lsregister -u`. Any other
  `tools/call` from a fake bundle is made only while a stub answers.
- The real `open` launch path is proved only by the recorded-launch case
  (`a_scratch_launch_forwards_the_environment_and_arguments`), and no drive
  launches the real app through the helper.
