## Quoi et pourquoi

Ajoute un pilote `androidtv` pour toute box ou télé Android TV sans API de constructeur (première cible : Freebox Player POP). Il n'ajoute aucun protocole : `moli-androidtv` contient déjà Android TV Remote v2, Google Cast, ADB et TvOverlay pour le pilote Philips ; ce pilote ne fait que déclarer les points et traduire les ordres en appels à ce cœur. Il vit dans `moli-androidtv` lui-même (`src/driver.rs`) : pas de nouvelle crate, et la règle du catalogue `crate = "moli-<kind>"` est respectée.

Points : `power` (lecture seule, dit par la télécommande Android), `app` (lecture et écriture : ouvre une appli), `key` et `hold` (touches, appuyées ou maintenues), `text`, `media_*` et `media_control` (Cast, puis ADB avec `adb = true`), `notify` (option `overlay = true`). Rien n'allume ni n'éteint la box (pas de Wake-on-LAN) et il n'y a pas de niveau de volume, seulement les touches de volume.

Sans l'appairage Android TV Remote (`atv_cert` / `atv_key`, repris de Home Assistant), le pilote démarre quand même, avec Cast seul. Le paquet `integrations/androidtv/` (manifeste, README, onboarding) et la section de `docs/components/pilotes.md` disent comment appairer et comment montrer la box sur la page Salon (`salon.tv` dans `home.json` ; l'étiquette de pièce seule ne suffit pas).

## Vérifié

- [x] `cargo fmt`, `cargo clippy -p moli-androidtv -p moli-philips --all-targets -- -D warnings`, `cargo test -p moli-androidtv -p moli-philips` (38 tests passent ; le pilote en ajoute 2 : chaque touche a son code Android, une touche de maintien inconnue est refusée)
- [x] `moli-os catalogue check integrations` sur un build Linux musl de cette branche : 56 paquets, `androidtv` passe (les 6 avertissements existaient déjà)
- [x] `node scripts/i18n-check.mjs`, nouveaux textes dans `locales/fr` **et** `locales/en`
- [x] `scripts/leak-check.sh` : la doc ne contient aucune vraie adresse, l'exemple utilise `192.168.1.x`
- [ ] `sh scripts/check.sh` en entier **non** lancé : `moli-zigbee` ne compile pas sous macOS, la CI sera donc le premier passage complet
- [x] Matériel réel : une Freebox Player POP (Android TV), novembre 2026, appairage repris de Home Assistant. La box est publiée, `power` et `app` sont lus, ADB se connecte (titre, appli, état et position d'une vidéo YouTube remontent), et la page Salon affiche la télécommande et le titre en cours
- [x] Essayés ensuite sur la même box par son propriétaire, et ça fonctionne : envoi de touches, touches maintenues, texte, ouverture d'une appli, `media_control`, TvOverlay

Implémenté par Freebuff (DeepSeek V4.1 Flash), puis relu et revérifié par Claude. Rebasé sur `main` actuel.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
