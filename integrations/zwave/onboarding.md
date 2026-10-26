# Onboarding : Z-Wave

1. Demander : où tourne zwave-js-server (hôte, port, 3000 par défaut).
2. Appairer les appareils dans zwave-js lui-même (Moli ne fait pas l'inclusion Z-Wave).
3. Déclarer `kind = "zwave"` ; `moli-os check-config`, redémarrer ; les nœuds prêts
   apparaissent (contrôleur exclu), en lecture seule.
4. Comparer avec l'autre système en charge de la maison avant de s'y fier.
