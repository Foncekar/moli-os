# Mission : couche de traduction du futur pilote Z-Wave de Moli (lecture seule, sans réseau)

Tu travailles dans ce dépôt (Moli OS, Rust), branche `zwave-driver`, dossier courant. **Ne fais aucun `git push`, aucune PR, aucune fusion.** Ne touche à aucun fichier hors du périmètre ci-dessous. Tu ne peux pas compiler ici (pas de Rust/Docker sur cette machine) : écris du Rust **simple et conservateur**, calqué sur le code existant, et dis-le franchement dans ton compte rendu (« non compilé »). Ne coche rien sans la sortie réelle d'une commande.

## Lis d'abord (dans cet ordre)
1. `AGENTS.md` (règles : fixtures fictives, textes via `tr!`, pas de donnée personnelle, pas de LLM dans l'exécution).
2. `docs/ARCHITECTURE.md` (section « paquet d'intégration »), `docs/components/pilotes.md` (z2m, igd).
3. `crates/moli-z2m/` en entier (Cargo.toml, `src/lib.rs`, `src/catalog.rs`) : **c'est le modèle à imiter** (comment un pilote déclare ses appareils, ses points, `PointSpec`, `Semantic`, `Kind`, les unités).
4. `crates/moli-core/` (types `Device`, `PointSpec`, `Kind`, `Semantic`, `Unit`, `Value`), `crates/moli-runtime/` (trait `Driver`, `DriverCtx`).
5. La fixture : `integrations/zwave/fixtures/server-state.json` (déjà fournie, **fictive**, ne la modifie pas).

## Ce que la fixture est
Un vrai échange avec un serveur WebSocket **zwave-js-server 3.11 (driver 15.31, schéma 51)** : un message `version`, puis `result` de `set_api_schema`, puis `result` de `start_listening` dont `result.state` = `{ driver, controller, nodes[] }`. 5 nœuds : le contrôleur (id 1), des variateurs « Multilevel Switch » (10, 15), un interrupteur « Binary Switch » (16, pas prêt), un capteur « Notification Sensor » (21). Chaque nœud a `nodeId`, `ready`, `status` (0 inconnu, 1 endormi, 2 éveillé, 3 mort, 4 vivant), `deviceClass`, `manufacturer`/`deviceConfig`, et `values[]` : chacune avec `commandClass`, `commandClassName`, `endpoint`, `property`, `propertyKey?`, `metadata` (`type`, `readable`, `writeable`, `label`, `unit?`, `min?`, `max?`, `states?`), `value`.

## À faire (périmètre : un nouveau crate `crates/moli-zwave` + une ligne dans le workspace)
1. `crates/moli-zwave/Cargo.toml` (mêmes dépendances et lints que `moli-z2m`), ajouter le membre au `Cargo.toml` du workspace. **Ne touche pas** à `crates/moli-os/src/main.rs` ni à `moli-net` (je m'en charge).
2. Module pur `src/protocol.rs` : types serde pour lire les messages de zwave-js-server (`version`, `result`, et les évènements `event` source `node` : `value updated`, `value added`, `status changed`…) **sans réseau**. Tolérant : champs inconnus ignorés, `Option` partout où la fixture n'est pas sûre. Pas de `unwrap`/`expect` hors tests.
3. Module `src/catalog.rs` (calqué sur `moli-z2m/src/catalog.rs`) : fonction pure `devices_from_state(&State) -> Vec<DeviceSpec>` :
   - un appareil par nœud **prêt et hors contrôleur** ; id d'appareil stable `n<nodeId>` (pas de `homeId`, qui est personnel) ; nom = `deviceConfig.label` sinon « Nœud <id> » ; fabricant/modèle depuis la config de l'appareil.
   - un point par valeur **lisible** reconnue, **toujours en lecture seule dans cette version** (`write = false`) : Binary Switch `currentValue` → `on_off` ; Multilevel Switch `currentValue` → `brightness` (0–99, borne depuis `metadata`) ; Meter → `power`/`energy` avec l'unité de `metadata.unit` ; Multilevel Sensor → sémantique selon l'unité (°C → `temperature`, %, lux…) ; Notification → `smoke`/`water_leak`/`contact`… quand l'état s'y prête, sinon `other` ; Battery → `battery`. Valeur non reconnue : ignorée, jamais d'erreur.
   - clé de point stable et lisible, construite depuis `endpoint`/`commandClassName`/`property` (documente la règle en commentaire).
   - `status` du nœud → disponibilité (vivant/éveillé/endormi = en ligne ; mort/inconnu = hors ligne).
4. Fonction pure `apply_event(&Event) -> Option<(DeviceKey, PointKey, Value)>` pour `value updated`, avec conversion de `Value` (bool, nombre, texte).
5. **Tests unitaires** (`#[cfg(test)]`) qui chargent la fixture par `include_bytes!` et vérifient : nombre d'appareils (le contrôleur et le nœud non prêt sont exclus), points du variateur, unité des mesures, disponibilité selon `status`, tolérance à un champ manquant, évènement `value updated`.
6. Textes visibles pour l'utilisateur : `tr!("…")` avec les clés dans `locales/fr` **et** `locales/en`, comme `moli-z2m`.
7. Commits petits et clairs, **messages neutres** (rien qui désigne une maison, une personne ou un lieu), sur la branche `zwave-driver`. **Rien de non commité à la fin.** Aucun fichier parasite (le fichier `_BRIEF.md` n'est pas à commiter).

## Hors périmètre (ne pas faire)
WebSocket / réseau, `moli-net`, enregistrement dans `KINDS`, paquet `integrations/zwave/` (manifeste), écritures et commandes, tableau de bord. Pas de secret, pas de donnée personnelle, pas de dépendance nouvelle sans la justifier.

## Compte rendu attendu (à la fin)
Liste des fichiers créés ; pour chaque règle de mapping, la valeur de la fixture qui la justifie ; ce que tu n'as pas pu vérifier (compilation, tests) ; toute hypothèse. Aucune case cochée sans sortie réelle.
