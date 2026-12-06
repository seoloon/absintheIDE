# Publier une version d'Absinthe (alpha comprise)

Les builds se font **sur les machines de l'auteur** (jamais GitHub Actions) ; GitHub héberge seulement les publications et
les fichiers de l'updater. Conception : `docs/superpowers/specs/2026-12-04-phase6-extensibilite-design.md` §4.

## Une fois : la clé de l'updater

- Clé privée et phrase secrète : `D:\DEV\_release-keys\absinthe-updater.key` et `.password` (hors dépôt). **À copier dans le
  gestionnaire de mots de passe et en sauvegarde hors ligne** : sans elle, aucune installation existante ne peut plus se
  mettre à jour (réinstallation manuelle). La clé publique est dans `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`).
- Sur chaque machine de build : copier `.env.example` en `.env` à la racine (ignoré par Git) et y mettre
  `TAURI_SIGNING_PRIVATE_KEY` (contenu du fichier `.key`, ou son chemin) et `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
  Les scripts `release:*` le lisent seuls ; une vraie variable d'environnement prime.
- Sortie des builds : `<target>/release/windows/<version>` ou `<target>/release/macos/<version>` (`target/` du dépôt, ou
  `CARGO_TARGET_DIR` s'il est défini).
- `gh auth login` (publications) et le dépôt GitHub **public** (l'IDE télécharge sans jeton).

## Chaque version

```
pnpm release:bump 0.2.0            # ou 0.2.0-beta.1 : versions + section de CHANGELOG.md
# écrire les notes dans CHANGELOG.md, puis :
cargo check                         # met Cargo.lock à jour
git commit -am "chore: version 0.2.0" && git tag v0.2.0
pnpm release:build                  # installateur signé de CETTE machine → target/release/<plateforme>/0.2.0
pnpm release:upload 0.2.0           # publication GitHub en BROUILLON (à relancer sur le Mac pour les DMG)
# relire le brouillon sur GitHub, le publier, puis :
pnpm release:channel 0.2.0 stable   # ou beta : les utilisateurs voient la version à ce moment seulement
```

`release:build` refuse : versions divergentes, fichiers suivis modifiés, étiquette absente de `HEAD`, clé absente.
`stable` alimente aussi `beta` (sans jamais le faire reculer). Une version à suffixe (`-beta.N`) ne va que dans `beta`.

## Côté utilisateur

Réglages › Mises à jour : canal Stable / Bêta, vérification automatique (60 s après le démarrage puis toutes les 24 h,
désactivable), « Télécharger » (jamais automatique), « Redémarrer pour mettre à jour » (confirmation des documents non
enregistrés, arrêt de tous les serveurs, installateur NSIS en mode passif puis relance). Installation interrompue :
au lancement suivant, « La mise à jour vers X n'a pas abouti » + « Relancer l'installation ».

URL du canal : `https://github.com/seoloon/absintheIDE/releases/download/updates/{stable,beta}.json`, remplaçable par
`ABSINTHE_UPDATE_BASE_URL` (variable d'environnement au lancement, ou au build). Les versions de développement
(`tauri dev`) ne vérifient pas, sauf si cette variable est définie.
