# Z-Wave (zwave-js-server)

- Réutilisé : le protocole WebSocket de zwave-js-server ; les points viennent des valeurs
  (`commandClass`, `property`, `metadata`), sans code par marque.
- `fixtures/server-state.json` : échange fictif (version, `set_api_schema`, `start_listening`,
  5 nœuds), rejoué par les tests de `crates/moli-zwave/src/catalog.rs`.
- Identité : `n<nodeId>` (le `homeId` est personnel, jamais utilisé).
- Lecture seule dans cette version : aucun point n'est inscriptible.
- Reste : le pilote réseau (WebSocket) et son enregistrement dans `KINDS`.
