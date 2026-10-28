# Z-Wave (zwave-js-server)

- Réutilisé : le protocole WebSocket de zwave-js-server ; les points viennent des valeurs
  (`commandClass`, `property`, `metadata`), sans code par marque.
- `fixtures/server-state.json` : échange fictif (version, `set_api_schema`, `start_listening`,
  5 nœuds), rejoué par les tests de `crates/moli-zwave/src/catalog.rs`.
- Identité : `n<nodeId>` (le `homeId` est personnel, jamais utilisé).
- Lecture seule par défaut. Avec `write = true`, les interrupteurs et variateurs
  (`binary_switch`, `multilevel_switch`) deviennent inscriptibles : la commande part en
  `node.set_value` sur `targetValue`. Les autres points restent en lecture.
- Disponibilité : `alive`, `wake up` et `sleep` donnent « en ligne », `dead` « hors ligne ».
- Le serveur est joint en clair (`ws://`) : à réserver au réseau local.

## Essayé sur du vrai matériel

- Qubino ZMNHSD (variateur), octobre 2026, derrière zwave-js-ui (Z-Wave JS Server, port 3000) :
  lecture des 6 nœuds, allumage, extinction et réglage de niveau depuis Moli, état rétabli après
  l'essai.
- Constaté : sur ce variateur, la valeur binaire `current_value` et le niveau
  (`multilevel_switch`) peuvent se contredire (binaire vrai, niveau 0). Moli publie les deux tels
  que le serveur les donne.
