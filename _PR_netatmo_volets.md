# Brouillon de PR : Netatmo, volets Bubendorff

**Titre** : Netatmo : les volets roulants Bubendorff (iDiamant, module NBR) dans le pilote `netatmo`

**Base** : `main`, une fois #130 fusionnée. Les 4 derniers commits de la branche `netatmo-volets` sont les seuls à relire ; le premier est celui de #130 (supermomo31), repris tel quel pour pouvoir tester.

---

## What and why

Adds Bubendorff roller shutters (iDiamant, Netatmo module type `NBR`) to the `netatmo` driver from #130, instead of a second driver: the shutters use the same `homesdata` / `homestatus` / `setstate` calls and the same account, and a second driver on the same Netatmo account would invalidate the other one's rotating `refresh_token`.

The shutter code is in its own module (`crates/moli-netatmo/src/shutter.rs`); `lib.rs` only gains a few lines to discover, poll and route commands. The camera code is not changed.

Each shutter becomes a device with:

- `position` (sense `position`, 0 to 100 %, 100 = open, writable);
- `control` (`open`, `stop`, `close`, write-only, never a switch);
- `moving` (`up`, `down`, `stopped`, read-only, deduced from `current_position` and `target_position`).

What the real API taught us:

- `setstate` refuses a shutter ("Invalid device_id") unless the module is named with its `bridge` (the `NBG` gateway). The driver sends it.
- The status gives `target_position:step`. The shutters we tested have a step of 100, so they are all or nothing: the point announces `step = 100` and an intermediate order is refused with a clear message. A shutter with a finer step stays adjustable.
- `stop` is `target_position = -1`.
- The `NBG` gateway is in `homesdata` but is not a shutter; it is ignored.

The token needs two more scopes, `read_bubendorff` and `write_bubendorff`, but only for people who want shutters: the onboarding says to leave them out otherwise, so a camera-only user never has to redo their token. The integration package (`integration.toml`, README, onboarding), the fixture and the fr/en texts are included.

Not included: the preferred ("my") position. Some users report `target_position = -2` for it, but it is not in Netatmo's reference and we could not try it (not recorded on our shutters). Easy to add later.

## Checked

- [x] `cargo fmt`, `cargo clippy -p moli-netatmo --all-targets -D warnings`, `cargo test -p moli-netatmo` (5 tests: discovery, status, orders, step)
- [x] `node scripts/i18n-check.mjs` and `scripts/leak-check.sh`
- [x] `moli-os catalogue check integrations` (on a Linux build of the branch)
- [x] New texts in `locales/fr` **and** `locales/en`
- [x] No personal data: the fixture uses fictive identifiers (`aa:bb:cc:dd:ee:xx`), generic names, and has the shape of a real answer (gateway plus shutters)
- [x] Real hardware: three Bubendorff iDiamant `NBR` shutters behind an `NBG` gateway, November 2026. Discovery, position reading, `open`, `close` and `stop` commanded from Moli on one shutter, state restored afterwards.
- [ ] `sh scripts/check.sh` in full (Docker): not run locally, left to CI

Depends on #130 and on its review (the secrets cleared on a 400/403 and the other points raised there apply to the shutters too).

🤖 Generated with [Claude Code](https://claude.com/claude-code)
