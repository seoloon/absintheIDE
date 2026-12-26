# Les extensions de langage déclarent leur stack

## Intention

L'analyse du projet (accueil, « Projet détecté » en bas de l'explorateur) ne connaît que ce qui est écrit dans
`crates/project/src/detect/`. Une extension de langage doit pouvoir y ajouter la sienne : ouvrir un projet Lua
montre « Lua », sa version, son gestionnaire de paquets, ses scripts et ses outils.

## Objectifs

- Technologie, version, gestionnaire de paquets et lockfile, scripts, outils recommandés.
- Visible partout où la détection l'est déjà : accueil (liste des récents et carte), explorateur, lancement des
  scripts (menu, palette, complétion du terminal).

## Hors périmètre

- Les services (Compose n'est pas propre à un langage).
- Les scripts lus *dans* un fichier du projet (l'équivalent de `scripts` de `package.json`).
- Toute exécution de code d'extension pendant l'analyse.
- Réécrire les détecteurs intégrés (Rust, Node, Python…) sous cette forme.

## Approches

| Approche | Pour | Contre |
|---|---|---|
| **Déclaratif, dans `languages.toml`** (retenu) | Aucun code, rien à lancer, sûr sur un projet non approuvé | Limité à ce que le format sait dire |
| Détecteur en WASM | Libre | Code d'extension lancé sur chaque projet récent dès l'accueil, nouvelle API, lent |

## Format

```toml
[[stack]]
id = "lua"
label = "Lua"
color = "#6b7fd7"                                   # optionnel : la puce de l'explorateur
files = ["*.lua", ".luarc.json", "*.rockspec"]      # un seul suffit
version = [{ file = ".lua-version", regex = "([0-9.]+)" }]   # la première qui répond gagne

[[stack.package_manager]]
name = "luarocks"
files = ["*.rockspec"]
lockfiles = ["luarocks.lock"]

[[stack.script]]
when = "main.lua"
run = ["lua", "main.lua"]

[[stack.tool]]
program = "luarocks"
label = "LuaRocks"
install = { windows = ["winget", "install", "..."], macos = ["brew", "install", "luarocks"] }
```

## Règles

- **Motifs** : un nom exact ou `*.ext`, cherchés dans les dossiers que l'analyse parcourt déjà (profondeur 2,
  `node_modules` etc. ignorés).
- **Dossier** : un gestionnaire et un script valent pour chaque dossier où leur motif est trouvé ; le script s'y
  exécute.
- **Version** : `file` est un nom exact, cherché à la racine ; le premier groupe de la regex est la version.
  Fichier de plus de 256 Ko : ignoré.
- **Permissions** : `run` et `install` sont des listes d'arguments (jamais une ligne de shell), chaque mot quoté,
  et leur programme doit être dans `permissions.process`. Sinon l'entrée est refusée et signalée dans
  Réglages › Plugins.
- **Confiance** : la détection lit seulement, elle vaut donc en mode restreint. Lancer un script reste refusé dans
  un projet non approuvé. L'installation d'un outil reste affichée puis confirmée.
- **Conflits** : l'intégré gagne sur un `id` identique ; entre extensions, la première.
- **Activation** : les extensions actives, en respectant la désactivation par projet. Lu à chaque analyse, sans
  redémarrage.
- **Textes** : les `label` viennent de l'extension ; tout message de l'IDE a sa clé en anglais et en français.

## Choix laissés à l'implémentation

- Le type des déclarations vit dans `absinthe-project` ; `detect()` les reçoit en argument. `absinthe-plugins`
  les valide.
- `PmKind` et `ScriptSource`, fermés aujourd'hui, doivent accepter un nom venu d'une extension.

## Livré avec

- L'exemple `examples/plugins/lua-language` déclare sa stack (version d'extension augmentée ; la permission
  `winget`/`brew` redemande le consentement).
- `docs/book/src/plugins-write.md`, version de l'API d'extension `1.9.0`.
- Tests : un projet Lua de test (détection complète), le refus d'un programme non autorisé, un `id` en conflit.
- Le dépôt du store (`seoloon/absinthe-plugins`) n'est pas touché ici.
