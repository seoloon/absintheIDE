# Publier une version d'Absinthe (alpha comprise)

Les builds se font **sur les machines de l'auteur** (jamais GitHub Actions) ; GitHub héberge seulement les publications et
les fichiers de l'updater. Conception : `docs/superpowers/specs/2026-12-04-phase6-extensibilite-design.md` §4.

## Une fois : la clé de l'updater

- Clé privée et phrase secrète : `D:\DEV\_release-keys\absinthe-updater.key` et `.password` (hors dépôt). **À copier dans le
  gestionnaire de mots de passe et en sauvegarde hors ligne** : sans elle, aucune installation existante ne peut plus se
  mettre à jour (réinstallation manuelle). La clé publique est dans `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`).
- Sur chaque machine de build, avant `release:build` :
  ```powershell
  $env:TAURI_SIGNING_PRIVATE_KEY = "D:\DEV\_release-keys\absinthe-updater.key"
  $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = Get-Content D:\DEV\_release-keys\absinthe-updater.password
  ```
- Sur le Mac, le chemin n'a pas à être le même : copie `absinthe-updater.key` et `.password` où tu veux (ex. `~/.absinthe-release/`) et exporte les
  deux variables avec ce chemin :
  ```sh
  export TAURI_SIGNING_PRIVATE_KEY="$HOME/.absinthe-release/absinthe-updater.key"
  export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(cat "$HOME/.absinthe-release/absinthe-updater.password")"
  ```
  Dossier de sortie par défaut du Mac : `~/absinthe-release/<version>` (`ABSINTHE_RELEASE_DIR` le remplace, sur les deux machines).
- `gh auth login` (publications) et le dépôt GitHub **public** (l'IDE télécharge sans jeton).

## Chaque version

```
pnpm release:bump 0.2.0            # ou 0.2.0-beta.1 : versions + section de CHANGELOG.md
# écrire les notes dans CHANGELOG.md, puis :
cargo check                         # met Cargo.lock à jour
git commit -am "chore: version 0.2.0" && git tag v0.2.0
pnpm release:build                  # installateur signé de CETTE machine → D:\DEV\_build\release\0.2.0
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
