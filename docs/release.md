# Publier une version d'Absinthe (alpha comprise)

Les builds se font **sur les machines de l'auteur** (jamais GitHub Actions) ; GitHub héberge seulement les publications et
les fichiers de l'updater.

## Une fois : la clé de l'updater

- Clé privée et phrase secrète : `D:\DEV\_release-keys\absinthe-updater.key` et `.password` (hors dépôt). **À copier dans le
  gestionnaire de mots de passe et en sauvegarde hors ligne** : sans elle, aucune installation existante ne peut plus se
  mettre à jour (réinstallation manuelle). La clé publique est dans `crates/app/tauri.conf.json` (`plugins.updater.pubkey`) et `crates/app/src/shell/update.rs` (un test vérifie que
  c'est la même).
- Sur chaque machine de build : copier `.env.example` en `.env` à la racine (ignoré par Git) et y mettre
  `TAURI_SIGNING_PRIVATE_KEY` (contenu du fichier `.key`, ou son chemin) et `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
  Les scripts `release:*` le lisent seuls ; une vraie variable d'environnement prime.
- Sortie des builds : `<target>/release/windows/<version>` ou `<target>/release/macos/<version>` (`target/` du dépôt, ou
  `CARGO_TARGET_DIR` s'il est défini).
- `gh auth login` (publications) et le dépôt GitHub **public** (l'IDE télécharge sans jeton).

## Chaque version

```
pnpm release patch        # ou minor, major, 0.2.0, 0.2.0-beta.1
                          #   versions + CHANGELOG (depuis les commits) + cargo check + commit + tag + push
# sur chaque machine de build (Windows, puis Mac) : git pull --tags
pnpm release:build        # build signé de CETTE machine + envoi au brouillon GitHub
# relire les notes du brouillon sur GitHub, puis, une seule fois :
pnpm release:publish      # publie le brouillon et alimente le canal (stable, ou beta si -beta.N)
```

`release` refuse : arbre non propre, autre branche que `main`, versions divergentes, `cargo check` en échec.
`release:build` refuse : versions divergentes, fichiers suivis modifiés, étiquette absente de `HEAD`, clé absente.
`stable` alimente aussi `beta` (sans jamais le faire reculer). Une version à suffixe (`-beta.N`) ne va que dans `beta`.
Les scripts unitaires restent utilisables : `release:bump`, `release:check`, et `node scripts/release/upload.mjs|publish-channel.mjs`.

## Côté utilisateur

Réglages › Mises à jour : canal Stable / Bêta, vérification automatique (60 s après le démarrage puis toutes les 24 h,
désactivable), « Télécharger » (jamais automatique), « Redémarrer pour mettre à jour » (confirmation des documents non
enregistrés, arrêt de tous les serveurs, installateur NSIS en mode passif puis relance). Le paquet téléchargé est gardé
dans `<données>/updates/` : il survit à une fermeture (reproposé à la vérification suivante). Installation interrompue :
au lancement suivant, « La mise à jour vers X n'a pas abouti » + « Relancer l'installation ».

URL du canal : `https://github.com/seoloon/absintheIDE/releases/download/updates/{stable,beta}.json`, remplaçable par
`ABSINTHE_UPDATE_BASE_URL` (variable d'environnement au lancement). Un build de debug ne vérifie pas, sauf si cette variable est définie ; il
accepte aussi `ABSINTHE_UPDATE_PUBKEY` à la place de la clé publique, pour un essai avec une clé jetable.

## Essayer un installateur

`pnpm build` fabrique l'installateur de cette machine, **non signé** et sans lire la clé : sous Windows
`<target>/release/bundle/nsis/Absinthe_<version>_x64-setup.exe`, sous macOS `<target>/<architecture>/release/bundle/dmg/`.
Il remplace l'Absinthe installée.

L'empaqueteur est le CLI de Tauri (`crates/app/tauri.conf.json`, lancé depuis `crates/app`) ; l'application n'utilise pas
Tauri. Chaque paquet n'emporte que les serveurs de sa plateforme.

## Passage depuis 0.1.0-beta.3

La beta.3 était la dernière version faite avec Tauri. L'identifiant, le dossier de données, le trousseau, le canal, la clé et
les entrées de plateforme (`windows-x86_64-nsis`, `darwin-aarch64`, `darwin-x86_64`) n'ont pas changé : elle passe à la
suivante par la mise à jour habituelle. À essayer avant la première publication (`docs/a-faire.md`).
