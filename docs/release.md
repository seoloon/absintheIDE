# Publier une version d'Absinthe (alpha comprise)

Les builds se font **sur les machines de l'auteur** (jamais GitHub Actions) ; GitHub héberge seulement les publications et
les fichiers de l'updater.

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
`ABSINTHE_UPDATE_BASE_URL` (variable d'environnement au lancement, ou au build). Les versions de développement
(`tauri dev`) ne vérifient pas, sauf si cette variable est définie.

## App GPUI (branche `migration-gpui`)

`pnpm build:gpui` fabrique l'installateur Windows **non signé**, à essayer sur sa machine :
`<target>/release/bundle/nsis/Absinthe GPUI_<version>_x64-setup.exe`. Il s'installe **à côté** d'Absinthe, sous le nom
« Absinthe GPUI », avec son propre dossier de données (`%APPDATA%\com.seoloon.absinthe.gpui`). Le CLI Tauri ne sert qu'à
empaqueter (`crates/app/tauri.conf.json`) : l'app n'utilise pas Tauri.

Pour la publier avec une version : `node scripts/release/gpui.mjs --release` entre `release:build` et `release:publish`
(mêmes refus que `release:build`, signature, fragment `latest-windows-x86_64-gpui.json`), puis
`node scripts/release/upload.mjs <version>`. Sans ce passage, rien ne change dans la publication.

Même canal, même clé, mêmes règles de signature (version signée exigée), mais l'app GPUI ne lit que sa propre entrée de
plateforme, `windows-x86_64-gpui` : elle n'installe jamais l'app Tauri. Tant qu'aucune version ne la contient, elle répond
que la dernière version n'est pas publiée pour cette plateforme. `ABSINTHE_UPDATE_PUBKEY` remplace la clé publique, en
build de debug seulement.

À la bascule, pour que les installations Tauri passent à l'app GPUI : dans `crates/app/tauri.conf.json`, `productName`
« Absinthe » et l'identifiant `com.seoloon.absinthe` (l'installateur remplace alors `absinthe.exe`), et publier ce même
installateur aussi sous l'entrée `windows-x86_64-nsis`. Le dossier de données et le trousseau de l'app doivent changer en
même temps (`data_dir`, `secrets_service`).
