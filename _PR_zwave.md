## What and why

Adds a Z-Wave driver (`moli-zwave`) that talks to a running zwave-js-server (zwave-js-ui or the `zwave-js-server` container) over its WebSocket. Nodes become Moli devices (`n<nodeId>`, never the homeId) and points come from the values' command class, property and metadata, so there is no per-brand code. Reading is the default; with `write = true`, binary and multilevel switches (on/off, dimming) become writable through `node.set_value` on `targetValue`. Node `alive`/`dead`/`sleep`/`wake up` events drive availability.

The plain `ws://` connection reuses `WebSocket::connect_plain` added with the Shelly driver, so `moli-net` is untouched. The integration package (`integration.toml`, README, onboarding), fixtures and fr/en texts are included.

## Checked

- [x] `sh scripts/check.sh` (fmt, clippy, tests, catalogue, leak check): CHECK_RESULT
- [x] `npm run build` in `web/` and `node scripts/i18n-check.mjs`
- [x] New texts in `locales/fr` **and** `locales/en`
- [x] No personal data: the fixture uses a fake homeId and fictive nodes
- [x] Real hardware: Qubino ZMNHSD dimmers behind zwave-js-ui, October 2026. Six nodes read, on/off and dimming commanded from Moli, state restored afterwards. Note in the README: on this model the binary value and the dimming level can contradict each other; Moli publishes both as the server reports them.

Rebased on current `main`; the WebSocket plain-connection commit was dropped because Shelly already provides it.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
