# Viessmann (pompes à chaleur et chaudières, via le cloud ViCare)

Pilote natif `crates/moli-vicare`, **lecture et commandes**.

- **Pourquoi le cloud** : la passerelle Wi-Fi (Vitoconnect) n'ouvre aucun port sur le réseau
  de la maison ; elle ne parle qu'au cloud Viessmann.
- **Transport** : `api.viessmann-climatesolutions.com/iot/v2` et `iam.viessmann-climatesolutions.com/idp/v3`,
  **HTTPS seulement**. Connexion comme l'application ViCare, sans navigateur : e-mail et mot de
  passe (Basic) contre un code d'autorisation (PKCE S256), puis jeton d'accès d'une heure,
  renouvelé par le jeton de rafraîchissement. Une seule requête lit toute la PAC, toutes les
  2 min 30 : le cloud limite à environ 1 450 appels par jour et 120 par 10 minutes ; un refus
  pour quota attend l'heure de reprise que le cloud indique.
- **Appareils** : la PAC (`pac` : températures extérieure, départ, retour, source, ballon
  tampon et ECS ; compresseur : actif, phase, charge, démarrages, heures ; COP ; ECS en charge ;
  durée de l'appoint électrique par niveau, en secondes) et un appareil par circuit de chauffage
  (`circuit<n>`, nommé comme dans ViCare : mode, programme actif, consignes, températures de
  pièce et de départ, pompe, hors gel, pente et décalage de la courbe de chauffe en lecture).
- **Consommation estimée** (option) : le cloud ne donne pas la consommation électrique de
  l'installation de référence (l'application ViCare l'affiche, l'API gratuite non). Avec des
  coefficients calés sur ses propres chiffres, la PAC gagne deux points en W,
  `heating_power_estimated` et `dhw_power_estimated`, recalculés à chaque lecture, compresseur
  en marche seulement :
  - eau chaude (ECS en charge) : `dhw_kw` ;
  - chauffage : `heating_kw + heating_kw_per_k × (départ − extérieur)` (température de départ
    du circuit secondaire), jamais négatif : baisser la courbe de chauffe se voit donc dans
    l'estimation.

  ```toml
  [driver.options.estimate]
  heating_kw = -0.3        # kW (exemple), à caler
  heating_kw_per_k = 0.04  # kW par degré d'écart départ − extérieur, à caler
  dhw_kw = 1.2             # kW en charge d'eau chaude, à caler
  ```

  Aucune valeur par défaut : sans ce bloc, rien n'est estimé. Calage : moindres carrés entre les
  heures de marche du compresseur (par semaine, séparées chauffage / ECS) et les kWh
  hebdomadaires de l'application ViCare, vérifiés contre le compteur Linky la nuit. L'appoint
  électrique n'est pas compté (sa puissance par niveau est un réglage de l'installateur).
  Pour en faire des kWh gardés à vie : un compteur d'énergie `role = "appliance"`,
  `integrate = true`, `estimate = true` sur chaque point (voir
  `docs/components/historique-energie.md`).
- **Commandes** : mode du circuit (parmi ceux que le cloud liste), consignes confort / normale /
  réduite, confort activé, consignes ECS, charge unique de l'ECS. Les bornes viennent des
  commandes du cloud, jamais supposées. Un point sans commande acceptée reste en lecture seule.
- **Origine** : voir `integration.toml`. Réponses réelles capturées puis anonymisées (`fixtures/`).
- **Pas encore** : plannings (chauffage, ECS), réglage de la courbe de chauffe, vacances, ventilation,
  refroidissement, appareils autres que la PAC (thermostat d'ambiance, gestion de la demande),
  consommations électriques mesurées (l'installation de référence n'en expose pas).
