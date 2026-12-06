# AbsintheIDE — Conception Phase 6 (plugins, documentation, sécurité, optimisation, distribution)

Date : 2026-12-04 · Références : `CAHIER_DES_CHARGES.md` §2 (« Extensibilité »), §10, §12, §13, §15 · ADR 0002, 0006, 0007 ·
conceptions des phases 2 (`languages.toml`, serveurs livrés, onglet « Modules »), 3 (palette et registre de commandes,
raccourcis personnalisables `<config>/keybindings.json`, confiance par empreinte de `run.toml`, analyseur de lignes de
commande) et 4 (trousseau `keyring`, modules facultatifs, règles de permission) · `docs/perf/phase2-installer-windows.md`
(installateur NSIS de 64 Mo avec les serveurs livrés ; codelldb module téléchargeable) · `HANDOFF.md` (« Pièges connus »).

> **Statut : rédigée par l'assistant pendant l'absence de l'auteur, à valider par l'auteur — les décisions marquées
> « choix de l'assistant » peuvent être changées.** Les autres découlent du cahier, des ADR, des règles de l'auteur ou
> de faits relevés dans le dépôt le 2026-12-04 : `src-tauri/tauri.conf.json` (version 0.1.0, `bundle.targets = "all"`,
> serveurs en ressources, CSP stricte), `capabilities/default.json` (toutes les fenêtres, permissions minimales), CI
> Windows + macOS (`.github/workflows/ci.yml`, `tauri build --no-bundle`), dépôt `github.com/seoloon/absintheIDE`,
> modules mis à jour dans `<données>/servers/<module>` toujours prioritaires sur la version livrée
> (`crates/lsp/src/resolve.rs`), réglages `settings.json` tolérants aux champs inconnus mais sans numéro de version.
>
> **Décision de l'auteur conservée** : pas de signature de code Apple (Developer ID, notarisation) ni Windows pour le
> moment. **Faits imposés** : l'éditeur du produit est **Seoloon** (métadonnées des installateurs et des mises à jour,
> « À propos ») ; identifiant final `com.seoloon.absinthe` avec migration du dossier de données (décision de l'auteur
> du 2026-12-03, rangée en Phase 7 — voir §2) ; cscl-ui reste la bibliothèque de l'interface ; installateurs
> « clé en main » (serveurs livrés inclus).
>
> **Bibliothèques qui bougent** (`wasmtime`, `tauri-plugin-updater`, bundler Tauri) : chaque tâche concernée commence
> par revérifier noms d'options, clés de configuration et versions dans la documentation officielle, et corrige cette
> conception si besoin.

## 1. Objectifs, non-objectifs, anti-objectifs

**Objectifs** (cahier §10, §12, §13, §14 « Phase 6 ») : une API de plugins documentée, avec manifeste, dépendances,
activation et désactivation, **permissions et isolation**, versions et compatibilité, distribution et mise à jour ;
des plugins qui ajoutent langages, outils, thèmes, panneaux et intégrations ; des installateurs Windows et macOS ; des
**mises à jour automatiques** de l'IDE qui mettent aussi à jour les serveurs livrés ; journaux et diagnostic ;
import/export des réglages ; une revue de sécurité complète ; une passe d'optimisation mesurée ; une documentation
utilisateur et développeur.

**Non-objectifs** *(choix de l'assistant)* : marketplace (site, comptes, notes, recherche en ligne — le cahier demande
seulement ses fondations) ; signature de code Apple / Windows (décision de l'auteur) ; Linux (paquets, AppImage) ;
mises à jour différentielles (chaque mise à jour est un installateur complet) ; télémétrie et envoi automatique de
rapports de plantage ; synchronisation des réglages (cahier : « à terme ») ; compatibilité avec les extensions VS Code ;
grammaires TextMate ou tree-sitter fournies par un plugin ; binaires natifs téléchargés par un plugin ; recommandations
de plugins par un dépôt ; plugins qui pilotent des sessions d'agents ; processus de plugins sur une machine distante
(Phase 5) ; rechargement à chaud hors du mode développement.

**Anti-objectifs** (échec même si « ça marche ») : du code de plugin qui s'exécute hors du bac à sable WebAssembly sans
permission « exécuter un programme » nommée et accordée ; une permission accordée sans que l'utilisateur l'ait vue ; un
plugin installé, mis à jour ou activé en silence, ou par le contenu d'un dépôt ; une mise à jour de l'IDE installée sans
vérification de signature ; une mise à jour interrompue qui laisse l'IDE inutilisable ou perd des réglages ; une donnée
envoyée par l'IDE sans action explicite de l'utilisateur ; un secret dans un journal, un paquet de diagnostic ou un
export de réglages ; une version livrée d'un serveur masquée par une « mise à jour » plus ancienne de l'utilisateur ; un
élément visible sans fonction réelle (cahier §15) ; un raccourci qui demande AltGr sur AZERTY ; un autre éditeur que
Seoloon nommé dans un texte nouveau, l'interface, les métadonnées ou la documentation livrée.

## 2. Identité du produit : avancer en Phase 6 le changement d'identifiant

**Décision *(choix de l'assistant)* : la partie « identifiant et migration » de la Phase 7 (Task 1b) est faite au début
de la Phase 6**, avant le premier installateur. Raisons : l'identifiant fixe le dossier d'installation et la clé de
désinstallation NSIS, le code de mise à niveau MSI, les dossiers de données, de configuration et de journaux, le
dossier de données de WebView2, les noms de service du trousseau et l'instance unique. Un installateur publié avec
l'ancien identifiant obligerait la mise à jour suivante à changer tout cela **pendant** une mise à jour automatique —
deux installations côte à côte, une chaîne de mises à jour cassée. Le reste de la Task 1b de la Phase 7 (textes,
maquettes, jetons, documents historiques) y reste.

- `identifier = "com.seoloon.absinthe"` ; instance de vérification `com.seoloon.absinthe.verify` ;
  `bundle.publisher = "Seoloon"`, `bundle.copyright = "© 2026 Seoloon"`, catégorie « DeveloperTool ».
- **Migration au premier lancement** : si le dossier de données du nouvel identifiant n'existe pas et que celui de
  l'ancien existe, **copie** (jamais un déplacement) de réglages, raccourcis, dispositions, projets récents, données par
  projet, modules mis à jour, sessions d'agents (Phase 4) et réglages des phases suivantes ; fichier
  `migrated-from.json` (ancien chemin, date). Entrées du trousseau recopiées sous le nouveau nom de service, anciennes
  laissées. L'ancien dossier n'est jamais supprimé par l'IDE ; « Réglages › Avancé » propose de le supprimer (chemin
  et taille affichés, confirmation). Échec d'une copie → journalisé, l'IDE démarre avec ce qui a été copié, bandeau.
  Le dossier de données WebView2 n'est pas migré : l'interface n'utilise pas `localStorage` (vérifié le 2026-12-04).
- Code de mise à niveau WiX fixé explicitement dans la configuration (pas dérivé du nom) ; version publiée de départ :
  **0.6.0** *(choix de l'assistant : numéro de la phase ; 1.0.0 en fin de Phase 7)*.

## 3. Plugins

### 3.1 Les options

| | **WebAssembly (composants, wasmtime) + panneaux en iframe** (retenu) | Node/JS non isolé (modèle VS Code) | Bibliothèques natives chargées (`dlopen`) | Scripts JS dans la webview |
|---|---|---|---|---|
| Isolation | mémoire, aucun accès hors des fonctions importées | aucune | aucune, un plantage fait tomber l'IDE | accès à l'IPC de Tauri |
| Permissions | vérifiées par l'hôte à chaque appel | déclaratives, non appliquées | impossibles | impossibles |
| Langages des auteurs | Rust, C/C++, Go, JS (ComponentizeJS), Python… | JS/TS | Rust/C, ABI instable | JS |
| Coût | + moteur wasmtime dans le binaire (mesuré, §9) | un Node par IDE | nul | nul |

Le cahier (§10) exige « permissions et isolation » : seul le premier modèle les tient sans dépendre de la bonne foi du
plugin. **Décision *(choix de l'assistant)* : trois niveaux, du plus sûr au plus puissant, décrits par un même
manifeste `absinthe-plugin.toml`.**

1. **Contributions déclaratives** (aucun code) : thèmes, langages et serveurs LSP/DAP (format `languages.toml` de la
   Phase 2), raccourcis, extraits de code, commandes « terminal », entrées de menus.
2. **Logique en WebAssembly** : un composant WASM (interface WIT `absinthe:plugin@1`) exécuté par `wasmtime` dans le
   cœur, qui n'atteint le monde que par les fonctions de l'hôte, chacune vérifiée contre les permissions accordées.
3. **Panneaux d'interface** : page HTML/JS du plugin dans une `iframe` isolée d'un panneau dockview, qui ne parle qu'à
   la partie WASM de son plugin par `postMessage`, avec un kit de styles cscl-ui fourni.

### 3.2 Manifeste et cycle de vie (crate `absinthe-plugins`, sans Tauri)

```toml
id = "seoloon.exemple-lua"          # éditeur.nom : [a-z0-9-] et un point ; unique
name = "Lua"
version = "1.2.0"                  # semver
publisher = "Seoloon"
description = "Langage Lua : coloration, serveur lua-language-server."
license = "MIT"
repository = "https://github.com/…"
api = "^1.0"                       # version de l'API (WIT absinthe:plugin), indépendante de la version de l'IDE
activation = ["language:lua"]      # startup | language:<id> | command:<id> | file:<glob> ; défaut : à la demande
wasm = "plugin.wasm"               # facultatif (niveau 2)

[dependencies]
"seoloon.lua-commun" = "^1"

[permissions]
process = ["lua-language-server"]  # programmes que le plugin (ou son serveur déclaré) peut lancer
network = ["api.example.com"]      # hôtes HTTPS
fs = ["project:read"]              # project:read | project:write
documents = ["read"]               # read | write
secrets = true                     # entrées du trousseau propres au plugin

[contributes]
languages = "languages.toml"       # même format que la Phase 2 (langages, serveurs, extensions)
themes = [{ id = "lua-nuit", label = "Lua nuit", kind = "dark", tokens = "themes/nuit.json" }]
keybindings = [{ command = "seoloon.exemple-lua.lancer", key = "F6" }]
snippets = [{ language = "lua", path = "snippets/lua.json" }]
commands = [
  { id = "seoloon.exemple-lua.lancer", title = "Lua : exécuter le fichier", terminal = ["lua", "${file}"] },
  { id = "seoloon.exemple-lua.formater", title = "Lua : formater", wasm = true },
]
menus = [{ where = "editor", command = "seoloon.exemple-lua.formater", when = "language:lua" }]
panels = [{ id = "apercu", title = "Aperçu Lua", entry = "panels/apercu/index.html", icon = "panels/apercu/icon.svg" }]
```

- **API versionnée à part** *(choix de l'assistant)* : `api = "^1.0"` vise le paquet WIT, pas la version de l'IDE
  (sinon chaque version 0.x de l'IDE casserait tous les plugins). Ajouter une fonction = version mineure ; une rupture =
  `absinthe:plugin@2`, l'hôte gardant la 1 pendant une transition (le linker wasmtime fournit les deux). Plugin
  incompatible → désactivé avec « Nécessite l'API ^2.0 ; cet IDE fournit 1.3 », jamais chargé « pour voir ».
- **Dépendances** : exigences semver sur d'autres plugins ; résolues à l'activation (installé, activé, compatible),
  sinon plugin désactivé avec la raison ; cycle → erreur de manifeste. L'installation propose les dépendances manquantes
  trouvées dans le même index (une seule confirmation qui liste tout et leurs permissions).
- **États** : installé, activé / désactivé (global), désactivé pour un projet (`<données>/projects/<empreinte>/
  plugins.json`), incompatible, en erreur (pour la session). Rangement : `<données>/plugins/<id>/<version>/` (fichiers
  du plugin, jamais modifiés), `<données>/plugins/<id>/data/` (stockage du plugin), `<données>/plugins/state.json`
  (activation, source, permissions accordées avec l'empreinte du manifeste, version précédente gardée pour « Revenir à
  la version précédente »).
- **Chargement à la demande** (cahier §12) : au démarrage, seuls les manifestes des plugins activés sont lus et leurs
  contributions déclaratives fusionnées ; aucun moteur WASM n'est créé tant qu'aucun plugin WASM n'est activé par son
  événement d'activation.
- **Plugin interne `absinthe.builtin`** *(choix de l'assistant)* : le `languages.toml` livré (Phase 2) et les deux thèmes
  intégrés passent par le même chemin de fusion que les plugins (ordre : intégré → plugins → `languages.toml` de
  l'utilisateur), sans changer de fichier. L'IDE utilise ainsi sa propre API ; le plugin interne ne peut être ni
  désactivé ni désinstallé.

### 3.3 Contributions déclaratives

- **Langages et serveurs** : format `languages.toml` de la Phase 2. Un serveur LSP/DAP déclaré par un plugin est un
  **programme lancé** : sa commande doit figurer dans `permissions.process`, montrée à l'installation (« Ce plugin lance
  `lua-language-server`, un programme non isolé »). Programme absent → « En échec » avec la commande `install` du
  manifeste, affichée et confirmée comme en Phase 2. Coloration d'un nouveau langage : un mode de
  `@codemirror/legacy-modes` nommé dans le manifeste (`highlight = "lua"`) ou aucune (le serveur fournit le reste)
  *(choix de l'assistant ; grammaires TextMate / tree-sitter : non-objectif)*.
- **Thèmes** : un fichier JSON de jetons (variables CSS de cscl-ui et couleurs de la coloration, une clé par étiquette
  de CodeMirror). Chaque valeur est **validée comme une couleur** (`#rgb[a]`, `#rrggbb[aa]`, `rgb()`, `hsl()`,
  `oklch()`) : aucune autre valeur CSS n'atteint la page (pas d'`url()`, pas d'injection). Le choix « Clair / Sombre /
  Système » des Réglages devient une liste qui contient les thèmes des plugins, groupés par genre.
- **Raccourcis** : ajoutés au registre `BINDINGS` (source unique, Phase 3 : surcharges `<config>/keybindings.json`) avec
  la provenance du plugin. **Un raccourci intégré gagne toujours** ; un conflit (intégré ou entre plugins) est signalé
  dans « Réglages › Raccourcis » (« en conflit avec … ») où l'utilisateur choisit. Même validation que les raccourcis
  intégrés : refus d'une combinaison qui demande AltGr sur AZERTY (`code` physique ou lettre).
- **Extraits de code** : format JSON des extraits de VS Code (préfixe, corps, description), convertis en
  `snippetCompletion` de CodeMirror, proposés avec la source « Extrait · <plugin> ».
- **Commandes** : `terminal = [...]` (lancée dans un terminal visible du cœur, racine du projet, variables `${file}`,
  `${projectRoot}`, `${selection}` substituées comme arguments séparés, jamais par un shell ; programme dans
  `permissions.process`) ou `wasm = true` (traitée par le plugin). Toute commande apparaît dans la palette avec le nom du
  plugin ; menus et raccourcis sont facultatifs. Une entrée de menu ne peut viser que les commandes de son plugin.
- **Menus** : `editor`, `editor-tab`, `explorer`, `problems` — groupe du plugin en bas des menus contextuels cscl-ui,
  raccourcis rendus en touches.

### 3.4 Niveau 2 : WebAssembly

**Moteur** : `wasmtime` (modèle de composants, compilateur Cranelift), `wasmtime-wasi` pour la bibliothèque standard
des plugins (**WASI sans dossier ouvert, sans réseau, sans variables d'environnement** ; stdout/stderr → journal du
plugin). Les plugins Rust se compilent pour `wasm32-wasip2` avec `wit-bindgen`.

```wit
package absinthe:plugin@1.0.0;

interface types {
  record position { line: u32, character: u32 }
  record range { start: position, end: position }
  record text-edit { range: range, new-text: string }
  variant event { project-opened(string), document-opened(string), document-saved(string), document-closed(string) }
  variant host-error { denied(string), not-found(string), io(string), timeout, invalid(string) }
  enum level { trace, debug, info, warn, error }
}
interface log       { use types.{level}; log: func(level: level, message: string); }
interface documents { use types.{text-edit, host-error};
  text: func(path: string) -> result<string, host-error>;                          // documents:read
  apply-edits: func(path: string, edits: list<text-edit>) -> result<_, host-error>; // documents:write (annulable)
  active: func() -> option<string>; selection: func() -> option<string>; }
interface fs        { use types.{host-error};                                       // fs project:read / project:write
  read: func(path: string) -> result<list<u8>, host-error>;
  write: func(path: string, data: list<u8>) -> result<_, host-error>;
  list: func(dir: string) -> result<list<string>, host-error>; }
interface process   { use types.{host-error};                                       // process (programme listé)
  record output { code: option<s32>, stdout: string, stderr: string }
  run: func(program: string, args: list<string>, timeout-ms: u32) -> result<output, host-error>;
  open-terminal: func(program: string, args: list<string>) -> result<_, host-error>; }
interface http      { use types.{host-error};                                       // network (hôte listé, HTTPS)
  record request { method: string, url: string, headers: list<tuple<string, string>>, body: option<list<u8>> }
  record response { status: u16, headers: list<tuple<string, string>>, body: list<u8> }
  fetch: func(req: request) -> result<response, host-error>; }
interface ui        { use types.{level};                                            // toujours permis
  notify: func(level: level, message: string);
  pick: func(title: string, items: list<string>) -> option<u32>;
  post-to-panel: func(panel: string, message: string); }
interface storage   { get: func(key: string) -> option<string>; set: func(key: string, value: option<string>); }
interface secrets   { use types.{host-error};                                       // secrets
  get: func(name: string) -> result<option<string>, host-error>;
  set: func(name: string, value: option<string>) -> result<_, host-error>; }

world plugin {
  import log; import documents; import fs; import process; import http; import ui; import storage; import secrets;
  use types.{event};
  export activate: func() -> result<_, string>;
  export deactivate: func();
  export run-command: func(id: string, args: string) -> result<string, string>;   // arguments et résultat en JSON
  export on-event: func(e: event);
  export on-panel-message: func(panel: string, message: string) -> option<string>;
}
```

**Capacités** *(choix de l'assistant)* : chaque fonction importée vérifie la permission accordée avant d'agir ; refus →
`host-error::denied` rendu au plugin, ligne dans le journal du plugin et compteur visible dans l'écran Plugins (« 3 accès
refusés »), jamais de boîte de dialogue en rafale.
- `fs` : chemins relatifs à la racine du projet ; résolus par le cœur (`..`, liens symboliques et jonctions suivis puis
  revérifiés, chemins UNC, `\\?\`, chemins de lecteur relatifs, flux NTFS `:` refusés) ; tout ce qui sort de la racine
  est refusé. Lecture/écriture par le trait `Fs` (un projet distant de la Phase 5 marche sans changement). Le stockage
  propre du plugin (`storage`, `<données>/plugins/<id>/data/`) n'a pas besoin de permission.
- `documents:write` : modifications appliquées comme les renommages de la Phase 2 (document ouvert dans la fenêtre
  active → transaction locale annulable par `Ctrl+Z` ; sinon modification du cœur) ; jamais d'enregistrement sur disque
  par ce chemin.
- `process` : programme dont le nom figure dans la liste (résolu dans le `PATH`, jamais un chemin absolu fourni par le
  plugin), arguments en tableau, **jamais de shell** ; `absinthe_core::process::command` (Job Windows,
  `CREATE_NO_WINDOW`, `kill_on_drop`) ; dossier courant = racine du projet ; délai demandé plafonné à 10 min. Sur un
  projet distant (Phase 5) : refusé en Phase 6.
- `network` : HTTPS seulement, hôte exact de la liste (`*` possible mais affiché en rouge à l'installation), 30 s,
  réponse plafonnée à 50 Mo, redirections revérifiées contre la liste.
- `secrets` : entrées du trousseau sous le service `com.seoloon.absinthe.plugin.<id>`, jamais celles d'un autre.

**Limites** : une `Store` par plugin, appels sérialisés sur un **thread dédié par plugin actif** (file de messages ;
les fonctions d'hôte asynchrones s'exécutent sur le runtime tokio et le thread attend) ; mémoire linéaire plafonnée
(`StoreLimits`, 256 Mo par défaut) ; **interruption par époques** (un minuteur fait avancer l'époque toutes les 100 ms ;
échéance 5 s pour `run-command` et `on-panel-message`, 1 s pour `on-event` et `activate`, le temps passé dans les
fonctions d'hôte n'est pas compté) *(choix de l'assistant : époques plutôt que « carburant », moins coûteuses à
l'exécution)*. Dépassement, piège (`trap`) ou plantage → plugin désactivé **pour la session**, notification « Le plugin X
s'est arrêté (délai dépassé) » avec « Voir le journal » et « Réactiver », l'IDE reste réactif. Compilation mise en cache
(`<cache>/plugins/<id>-<sha256>.cwasm`, invalidée par la version de wasmtime).

### 3.5 Niveau 3 : panneaux

- Fichiers servis par un protocole propre `absinthe-plugin://<id>/<chemin>` (sous Windows, WebView2 l'expose en
  `http://absinthe-plugin.localhost/…`) : seuls les fichiers du dossier du plugin, en-tête CSP
  `default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self';
  connect-src 'none'; frame-ancestors <origine de l'IDE>`. **Aucun accès réseau depuis un panneau**, même avec la
  permission `network` : le réseau passe par la partie WASM *(choix de l'assistant : un seul point de contrôle)*.
- `<iframe sandbox="allow-scripts">` (sans `allow-same-origin`, donc origine opaque) dans un panneau dockview
  `PanelKind::Plugin { plugin, panel }` détenu par le cœur : déplaçable, détachable sur un autre écran, restauré avec la
  disposition comme les autres. L'iframe se recharge quand le panneau change de fenêtre ; son état passe par
  `absinthe.state` (gardé par le cœur).
- **Pont** : `kit.js` (servi par l'hôte sous `/_absinthe/`) expose `absinthe.post(msg)` → `postMessage` au parent, qui
  vérifie la source (`event.source` = cette iframe), relaie au cœur (`plugin_panel_message`), appelle
  `on-panel-message` et rend la réponse ; `ui.post-to-panel` envoie dans l'autre sens. Le kit fournit aussi
  `kit.css` (jetons cscl-ui du thème courant, mis à jour au changement de thème, classes de base des boutons, champs,
  listes), `absinthe.contextMenu(items)` (le parent ouvre un menu cscl-ui : règle du clic droit partout) et transmet au
  parent les touches qui correspondent à un raccourci de `BINDINGS` (les raccourcis globaux marchent quand le focus est
  dans le panneau). Un plugin sans WASM peut avoir un panneau statique (documentation, aperçu).
- **Vérification obligatoire** (Task 13) : depuis l'iframe, `window.__TAURI_INTERNALS__` absent, appel IPC refusé,
  `fetch` refusé, navigation du parent impossible.

### 3.6 Distribution des plugins

- **Paquet** `.absplugin` = archive zip (manifeste à la racine, `plugin.wasm`, panneaux, ressources, `README.md`,
  `LICENSE`, `CHANGELOG.md`). Extraction défensive : chemins absolus, `..`, `:` et liens symboliques refusés ; plafonds
  100 Mo compressés, 500 Mo décompressés, 20 000 fichiers *(choix de l'assistant)*.
- **Index statique signé** : `index.json` + `index.json.minisig` (signature Ed25519 au format minisign, vérifiée par
  `minisign-verify`, Rust pur). Entrée : id, nom, description, éditeur, dépôt, et pour chaque version : `api`, URL du
  paquet, SHA-256, taille, résumé des permissions, `revoked` facultatif (raison). L'index officiel est hébergé sur
  GitHub (dépôt `seoloon/absinthe-plugins`, fichiers servis en HTTPS) et sa clé publique est compilée dans l'IDE ;
  l'utilisateur peut ajouter d'autres index avec leur clé publique (badge « index tiers »). **Deux clés distinctes**
  pour l'index et pour les mises à jour de l'IDE *(choix de l'assistant : la fuite de l'une ne donne pas l'autre)*.
  Un futur marketplace n'aura qu'à produire ce même index.
- **Sources** : index (paquet téléchargé, SHA-256 vérifiée) ; **fichier** `.absplugin` ; **dossier** (mode
  développement : lié, pas copié, rechargé quand ses fichiers changent, badge DEV) ; **URL git** (`git clone --depth 1`
  avec le Git de l'utilisateur, étiquette `v<version>` la plus haute ; le dépôt doit contenir le plugin construit —
  l'IDE ne compile rien *(choix de l'assistant)*). Fichier, dossier et git → badge « non vérifié ».
- **Accord des permissions** : boîte à l'installation qui liste chaque permission en français, avec son risque (« Lancer
  `cargo` », « Accéder à `api.github.com` », « Modifier les fichiers du projet ») ; tout ou rien à l'installation ;
  chaque permission est ensuite **retirable** dans l'écran Plugins (les appels correspondants sont alors refusés).
  **Mise à jour qui demande une permission nouvelle** → la version actuelle reste active tant que l'utilisateur n'a pas
  accepté (« Mise à jour en attente : nouvelle permission réseau `api.x.com` »).
- **Mises à jour** : vérifiées avec celles de l'IDE (§4.2 : même réglage, même cadence) ; installées par « Mettre à
  jour » / « Tout mettre à jour », jamais en silence *(choix de l'assistant)* ; version précédente gardée (« Revenir à
  la version précédente »). Version marquée `revoked` dans l'index → plugin désactivé avec la raison.
- **Désinstallation** : dossier et permissions supprimés ; case « Supprimer aussi ses données » (stockage, secrets).
- **Outil de développement** `absinthe-plugin` (binaire du crate) : `pack <dossier>` (vérifie le manifeste, produit le
  `.absplugin` et sa SHA-256), `index add <index.json> <paquet> <url>`, `index sign <index.json> <clé>`.

## 4. Mises à jour de l'IDE

### 4.1 Mécanisme

`tauri-plugin-updater` (+ `tauri-plugin-process` pour relancer). Artefacts signés par la clé de l'updater
(`bundle.createUpdaterArtifacts`), clé publique dans `tauri.conf.json` ; le plugin refuse un artefact dont la signature
ne correspond pas et toute version qui n'est pas plus récente (pas de retour en arrière par l'updater).

- **Canaux** *(choix de l'assistant)* : « Stable » (défaut) et « Bêta » (versions semver avec suffixe `-beta.N`). Deux
  fichiers statiques `stable.json` et `beta.json` au format de l'updater (`version`, `notes`, `pub_date`, `platforms` :
  `windows-x86_64-nsis`, `windows-x86_64-msi`, `darwin-aarch64`, `darwin-x86_64`). Hébergement par défaut : pièces
  jointes d'une publication GitHub permanente nommée `updates` du dépôt `seoloon/absintheIDE`
  (`…/releases/download/updates/stable.json`), remplacées à chaque version ; l'URL de base est une valeur de build
  (`ABSINTHE_UPDATE_BASE_URL`) pour que l'auteur puisse héberger ailleurs. **Le dépôt GitHub d'Absinthe sera public**
  (décision de l'auteur, 2026-12-04) : l'updater télécharge directement les pièces jointes des publications, sans
  jeton. Le canal choisi passe l'URL à l'updater à l'exécution. Passer de Bêta à Stable ne
  rétrograde pas : « Vous resterez en 0.7.0-beta.2 jusqu'à la prochaine version stable plus récente. »
- **Publication en deux temps** (révisé le 2026-12-06, décision de l'auteur : **builds sur ses machines, pas de GitHub
  Actions**) : sur l'étiquette `v<version>`, l'auteur lance `release:build` sous Windows puis sur le Mac, qui construisent
  et signent les artefacts localement, et `release:upload`, qui les envoie dans une publication GitHub **brouillon** ; l'auteur la relit puis lance
  `scripts/release/publish-channel.mjs <version> <canal>` qui met à jour `stable.json` / `beta.json`. Les utilisateurs
  ne voient une version qu'après ce geste explicite.
- **Clé de l'updater** (gratuite, obligatoire) : générée par l'auteur (`pnpm tauri signer generate`), protégée par une
  phrase secrète ; clé privée jamais dans le dépôt — dans le gestionnaire de mots de passe de l'auteur, une copie de
  sauvegarde hors ligne, et sur les deux machines de build (`TAURI_SIGNING_PRIVATE_KEY` / `…_PASSWORD` dans
  l'environnement au moment du build), jamais dans GitHub. **Perte de la clé = plus
  aucune mise à jour automatique possible** pour les installations existantes (réinstallation manuelle) : la sauvegarde
  est une étape de la liste de vérification. Rotation documentée : une version signée par l'ancienne clé embarque la
  nouvelle clé publique, les suivantes sont signées par la nouvelle. Les tests utilisent une **clé de test** générée
  dans le dossier temporaire, jamais la vraie.

### 4.2 Expérience

- **Vérification** : une fois par 24 h, au plus tôt 60 s après le démarrage, en tâche de fond, réglage « Rechercher les
  mises à jour automatiquement » **activé par défaut** *(choix de l'assistant : c'est le seul accès réseau automatique
  de l'IDE ; la règle « aucun réseau au démarrage » des phases 3 et 4 est tenue par le délai, et le réglage le coupe)*.
  « Rechercher maintenant » (Réglages › À propos et mises à jour, palette). Plugins vérifiés au même moment.
- **Annonce discrète** : élément de la barre d'état « Mise à jour 0.7.0 » ; aucune boîte modale. Clic → Réglages › À
  propos et mises à jour : version installée, canal, dernière vérification, notes de version (Markdown rendu par
  `MarkdownText`, assaini), taille, « Télécharger et redémarrer ». Téléchargement **jamais automatique** *(choix de
  l'assistant : 64 Mo, et l'utilisateur choisit le moment)* ; progression dans la barre d'état ; une fois téléchargée et
  vérifiée : « Redémarrer pour mettre à jour » ou « Au prochain démarrage » (installée à la fermeture suivante).
- **Redémarrer** = le chemin de fermeture existant : confirmation des documents non enregistrés et des tâches, sessions
  d'agents, terminaux et débogages en cours (`ConfirmClose`), puis **arrêt de tous les processus enfants** (serveurs de
  langage, adaptateurs, terminaux : sous Windows, un `node.exe` ou un `rust-analyzer.exe` en cours verrouillerait les
  fichiers que l'installateur remplace), puis installation et relance.

### 4.3 Mise à jour interrompue

| Moment | Effet | Protection |
|---|---|---|
| Téléchargement coupé (réseau, veille) | rien n'a changé | fichier temporaire jeté ; « Réessayer » |
| Signature invalide | rien n'a changé | refus par le plugin, message et journal |
| Windows, installateur NSIS interrompu (coupure de courant) | copie partielle possible | installateur gardé dans `<données>/updates/<version>/` avec `pending-update.json` ; au lancement suivant, version ≠ attendue → bandeau « La mise à jour vers X n'a pas abouti » + « Relancer l'installation » ; si l'IDE ne démarre plus : relancer cet installateur ou celui de la publication (procédure dans la documentation). L'installation est idempotente. |
| macOS | l'archive `.app.tar.gz` est extraite à part puis l'application est remplacée d'un coup | l'ancienne application reste tant que le remplacement n'a pas eu lieu |
| Données | jamais touchées par l'installateur | réglages migrés seulement au premier lancement de la nouvelle version, après copie `settings.v<N>.json.bak` (§6) |

Fichiers livrés obsolètes : l'installateur NSIS vide `servers/` avant de copier (crochet `NSIS_HOOK_PREINSTALL`), pour
qu'une version ne garde pas les fichiers d'un serveur retiré.

### 4.4 Serveurs livrés et onglet « Modules » après une mise à jour

L'installateur apporte les serveurs de la nouvelle version (« clé en main »). Une version mise à jour par l'utilisateur
dans `<données>/servers/<module>` reste prioritaire (Phase 2) : il faut donc éviter qu'une vieille mise à jour masque
une version livrée plus récente.

- Au premier lancement d'une nouvelle version de l'IDE, pour chaque module mis à jour : version livrée **≥** version
  mise à jour → la mise à jour est **mise de côté** (mécanisme `replace_module` existant) et une notification le dit
  (« rust-analyzer : la version livrée 2027-01-12 remplace votre mise à jour 2026-12-20 ») ; version mise à jour plus
  récente → gardée, l'onglet Modules affiche « livrée X, utilisée Y (mise à jour) ». Comparaison par module : semver si
  les deux s'analysent, sinon date `AAAA-MM-JJ`, sinon « différente » (gardée, signalée).
- Modules facultatifs (codelldb, adaptateurs d'agents) : si le manifeste de la nouvelle version fige une version plus
  récente que celle installée, une notification propose « Mettre à jour » (téléchargement confirmé, empreinte
  vérifiée) ; l'ancienne continue de marcher en attendant *(choix de l'assistant : pas de téléchargement de 50 Mo sans
  accord)*.

## 5. Installateurs

| Cible | Format | Détails *(choix de l'assistant sauf mention)* |
|---|---|---|
| Windows x64 | **NSIS par utilisateur** (principal, utilisé par l'updater) | `installMode = "currentUser"` (pas de droits administrateur), langue française, éditeur Seoloon, raccourci du menu Démarrer, WebView2 : `embedBootstrapper` (+≈ 2 Mo, installation possible sans le site de Microsoft), crochet qui vide `servers/` |
| Windows x64 | **MSI** (WiX), par machine | pour un déploiement par un service informatique ; **canal Stable seulement** (le format MSI n'accepte pas les suffixes `-beta.N`) ; code de mise à niveau fixe ; abandonné si la construction avec ~7 700 fichiers de serveurs pose problème (mesuré en Task 11) |
| macOS Apple Silicon | **DMG `aarch64`** + `.app.tar.gz` (updater) | signature ad hoc (`signingIdentity = "-"`, indispensable pour lancer du code arm64) ; pas de Developer ID ni de notarisation (décision de l'auteur) |
| macOS Intel | **DMG `x86_64`** + `.app.tar.gz` | même chose |

- **Deux DMG plutôt qu'un universel** *(choix de l'assistant)* : les serveurs livrés sont propres à chaque architecture
  (Node, rust-analyzer, slint-lsp, taplo) ; un universel embarquerait les deux jeux (≈ ×2). `fetch-servers.mjs` reçoit
  la plateforme cible en argument pour construire le DMG Intel sur un exécutant Apple Silicon.
- **Sans signature de code** : sous Windows, avertissement SmartScreen (« Informations complémentaires › Exécuter quand
  même ») ; sous macOS, première ouverture par clic droit › Ouvrir, ou `xattr -dr com.apple.quarantine
  /Applications/Absinthe.app`. **Risque à vérifier sur le Mac** : les programmes livrés (`node`, `rust-analyzer`…)
  portent eux aussi l'attribut de quarantaine et Gatekeeper peut bloquer leur lancement par l'IDE. Parade prévue : au
  premier lancement, l'IDE retire l'attribut de quarantaine de son propre dossier `servers/` (cela ne touche pas aux
  signatures), message dans le journal ; à confirmer par la liste de vérification. La documentation d'installation
  explique ces étapes, captures à l'appui. À reconsidérer si l'IDE est distribué au-delà de l'auteur.
- **Taille** : budget NSIS **< 75 Mo** (64 Mo aujourd'hui + moteur WASM + documentation) ; mesurée à chaque version
  (`docs/perf/`).
- **Version unique** : `scripts/release/bump.mjs <version>` met à jour `tauri.conf.json`, les `Cargo.toml`,
  `ui/package.json` et une section de `CHANGELOG.md` (en français, source des notes de version) ; la CI vérifie qu'ils
  concordent.

## 6. Réglages : versions, import et export

- **Fichiers versionnés** : `settings.json` reçoit `"version": N` ; une chaîne de migrations `vN → vN+1` (fonctions
  pures, testées) s'applique au chargement ; avant toute migration, copie `settings.v<N>.json.bak`. Un fichier **plus
  récent** que l'IDE (retour à une version antérieure) est lu tel quel et **ses champs inconnus sont conservés** à
  l'écriture (`#[serde(flatten)]`) : revenir en arrière ne détruit rien. Même règle pour `keybindings.json` et les
  fichiers des phases suivantes qui n'ont pas de version.
- **Export** (Réglages › Avancé, palette) : un fichier `absinthe-reglages-<date>.json` :
  `{ "format": "absinthe-settings", "version": 1, "app": "0.6.0", "exported_at", "parts": { … } }` avec, cochables :
  réglages, raccourcis, `languages.toml` et `agents.toml` de l'utilisateur, serveurs MCP globaux (références au trousseau
  seulement), règles globales des agents, dispositions enregistrées, thèmes et **liste** des plugins (id, version,
  source, activé — pas leur code). **Aucun secret** : les noms des secrets référencés sont listés pour être ressaisis.
- **Import** : aperçu de ce qui change par partie (« 12 réglages, 3 raccourcis, 2 plugins à installer »), parties
  cochables ; **sauvegarde de l'état actuel** (`<données>/backups/`, 5 dernières) puis application ; « Annuler l'import »
  restaure. Fichier d'une version antérieure → migré ; version postérieure → refus clair (« exporté par une version plus
  récente ; mettez l'IDE à jour ») ; fichier corrompu ou d'un autre format → refus, **rien n'est changé**. Plugins listés
  → installés un par un par le chemin normal (source, permissions accordées par l'utilisateur), jamais en silence.

## 7. Journaux, plantages, diagnostic

- **Journaux** : `tracing` + `tracing-subscriber` + `tracing-appender`, fichiers tournants quotidiens dans le dossier
  de journaux de l'application, **7 fichiers et 50 Mo au plus** *(choix de l'assistant)* ; niveau réglable (Erreurs /
  Avertissements / Infos / Débogage ; `ABSINTHE_LOG` le surcharge) ; les `eprintln!` des crates passent par `tracing` ;
  canal « AbsintheIDE » du panneau Sortie (Phase 2) pour lire le journal en direct ; « Ouvrir le dossier des journaux ».
  Journal propre à chaque plugin (`<données>/plugins/<id>/plugin.log`, 1 Mo tournant).
- **Expurgation** (couche `tracing` + passage sur le paquet) : motifs de jetons (`ghp_`, `github_pat_`, `sk-`,
  `sk-ant-`, `AKIA`, `xox?-`, JWT, `Bearer …`, `password=`/`token=`/`secret=`), informations d'identification dans les
  URL (`https://user:pass@`), valeurs des variables d'environnement transmises aux processus. Défense en profondeur : les
  secrets du trousseau ne sont de toute façon jamais journalisés.
- **Plantages** : crochet de panique Rust (`crash-<date>.txt` : message, trace, version, OS, dernières lignes du
  journal) ; erreurs JS (`window.onerror`, `unhandledrejection`, limitées à 20 par minute) envoyées au journal ; **une
  borne d'erreur React par panneau** (« Ce panneau a rencontré une erreur » + « Recharger le panneau » + « Copier
  l'erreur ») — un panneau qui plante ne fait plus tomber la fenêtre. Au démarrage qui suit un plantage : bandeau
  « AbsintheIDE s'est fermé de façon inattendue » avec « Voir le rapport » et « Créer un paquet de diagnostic ».
- **Paquet de diagnostic** (Réglages › À propos, palette, bandeau de plantage) : `system.txt` (version, canal, OS,
  architecture, version de WebView2 / WebKit, mémoire, processeur), réglages, liste des plugins (version, activé,
  permissions), modules (version, provenance), état des serveurs de langage, journaux des 2 derniers jours et rapports
  de plantage, **expurgés**, dossier personnel remplacé par `~` et nom d'utilisateur par `<utilisateur>`. **Relu avant
  tout partage** : une boîte liste chaque fichier, avec son contenu consultable et une case pour le retirer, et un champ
  libre ; « Enregistrer le zip… » seulement. **L'IDE n'envoie rien** *(choix de l'assistant : aucun point de collecte)* ;
  « Ouvrir un ticket » ouvre la page de nouveau ticket du dépôt dans le navigateur, sans données.

## 8. Revue de sécurité (liste)

Menée avec la compétence `security-audit`, résultats et corrections dans `docs/security/2026-phase6-revue.md`.

1. **Capacités Tauri** : commandes de l'application soumises à permission (`tauri_build` : manifeste d'application),
   accordées seulement aux fenêtres de l'IDE ; aucune aux origines `absinthe-plugin` ; `opener` limité à `http(s)` et
   `mailto` ; outils de développement de la webview absents en version publiée.
2. **CSP** : celle de l'IDE + `frame-src` limité au protocole des plugins ; aucune `unsafe-eval` ; CSP des panneaux
   (§3.5) ; vérification de l'isolement des iframes (pas d'IPC, pas de réseau, pas de navigation du parent).
3. **Entrées de toutes les commandes Tauri** : inventaire ; chaque chemin résolu et vérifié (projet ouvert ou choix
   explicite de l'utilisateur ; `..`, liens symboliques, jonctions, UNC, `\\?\`, flux NTFS, noms réservés `CON`/`NUL`) ;
   tests d'attaque par commande.
4. **Injection de commandes** : configurations d'exécution (Phase 3), serveurs de `languages.toml`, commandes de
   plugins, installations de modules et d'agents : jamais de shell implicite ; tout lancement de `.cmd`/`.bat` sous
   Windows revu (échappement des arguments par `cmd.exe`) ; `shell_quote` relu.
5. **Contenu HTML externe** (serveurs, agents, notes de version, README de plugins) : DOMPurify partout ; liens ouverts
   dans le navigateur seulement s'ils sont `http(s)`.
6. **Secrets** : trousseau seulement ; test qui parcourt tous les fichiers écrits par la suite de tests (journaux,
   exports, réglages, journaux d'agents) à la recherche des secrets de test.
7. **Chaîne d'approvisionnement** : `cargo deny` (avis de sécurité, licences, sources) et `pnpm audit` en CI ;
   empreintes de `servers/manifest.toml` ; `THIRD_PARTY_LICENSES.md` complet (wasmtime, updater…).
8. **Mises à jour et plugins** : clé publique figée, HTTPS seulement, pas de retour en arrière ; index signé,
   SHA-256, extraction défensive, révocation ; permissions revérifiées à chaque appel.
9. **Instance unique** : arguments reçus d'une seconde instance (chemins) validés comme des entrées.
10. **Permissions des agents** (Phase 4) et règles : relues avec le même regard (commandes composées, règles venues du
    dépôt).

## 9. Performance

Passe complète contre l'ADR 0006 et les budgets des phases 2 à 5 (Windows ; Mac 8 Go par l'auteur), profilage du
démarrage par les étendues `tracing` (`startup::*`, durées dans le journal au niveau Débogage), découpage de l'interface
par domaine (panneaux Git, Agents, Docker, BDD chargés à la première ouverture : `import()` de Vite), moteur WASM créé
seulement au premier plugin WASM actif. Régression → corrigée ou budget renégocié par écrit (ADR 0006 complété).

Budgets nouveaux *(proposés par l'assistant, mesurés en fin de phase)* :

| Mesure | Budget |
|---|---|
| Démarrage avec 10 plugins installés (déclaratifs, aucun WASM activé) | + < 50 ms |
| Activation d'un plugin WASM (module en cache) / première compilation | < 100 ms / < 1 s |
| Aller-retour d'une commande WASM simple | < 5 ms |
| Mémoire par plugin WASM actif (hors sa mémoire linéaire propre) | < 10 Mo |
| Binaire `absinthe.exe` avec wasmtime | + < 15 Mo |
| Installateur NSIS (serveurs, documentation compris) | < 75 Mo |
| Paquet de diagnostic (journaux de 50 Mo) : préparation | < 2 s, hors du thread de l'interface |

## 10. Documentation

**mdBook**, en français, dans `docs/book/` *(choix de l'assistant)* :
- **Guide utilisateur** : installation par système (SmartScreen, Gatekeeper, quarantaine), premiers pas, panneaux,
  fenêtres et écrans, éditeur et langages, Git, agents, Docker / bases de données / SSH (Phase 5), réglages, **page des
  raccourcis générée depuis `BINDINGS`** (script, source unique), plugins (installer, permissions, retirer), mises à
  jour et canaux, diagnostic, **confidentialité** (liste exhaustive des accès réseau de l'IDE : vérification des mises à
  jour et des plugins, installations confirmées, versions des agents à la demande).
- **Guide des plugins** : tutoriels (un thème, un langage avec serveur, un plugin WASM en Rust, un panneau), référence
  du manifeste, **référence WIT incluse depuis le fichier source** (`{{#include}}`, jamais recopiée), permissions et
  limites, publier dans un index (`absinthe-plugin pack/index`).
- **Livrée avec l'IDE** (`resources/docs/`, ≈ 1–2 Mo) et ouverte dans le navigateur par « Aide › Documentation »
  (fonctionne hors ligne) *(choix de l'assistant, plutôt qu'un site à héberger)* ; construite et vérifiée par la CI
  (liens internes).
- ADR : un ADR « Plugins : WebAssembly, capacités, panneaux isolés » et un ADR « Distribution : installateurs, updater,
  canaux, clés » (numéros : les suivants libres au moment de l'écriture — la Phase 5 en ajoute peut-être).

## 11. Interface (règles de l'auteur)

Aucun de ces écrans n'a de maquette : ils suivent les règles du jet le plus proche (onglet « Modules » des Réglages,
listes et badges de `Agents.png`), clair et sombre, captures 1440×900 relues (méthode `HANDOFF.md`). Français ; aucun
autre éditeur que Seoloon nommé ; menus contextuels cscl-ui sur chaque ligne (plugin, permission, module, fichier du paquet de diagnostic) ;
raccourcis dans les infobulles, menus et Réglages depuis `BINDINGS`.

| Action | Entrées visibles | Raccourci *(choix de l'assistant, sûr sur AZERTY)* |
|---|---|---|
| Plugins (installés, parcourir, mises à jour) | Réglages › Plugins, palette | `Ctrl+Maj+X` |
| Installer depuis un fichier, un dossier, une URL git | écran Plugins (« Installer… »), palette | — |
| Activer / désactiver (global, pour ce projet), retirer une permission, désinstaller, revenir à la version précédente | ligne du plugin et son menu contextuel | — |
| Recharger les plugins en développement | écran Plugins (DEV), palette | — |
| Rechercher les mises à jour / Télécharger et redémarrer | barre d'état, Réglages › À propos et mises à jour, palette | — |
| Exporter / importer les réglages | Réglages › Avancé, palette | — |
| Créer un paquet de diagnostic / Ouvrir le dossier des journaux | Réglages › À propos, bandeau de plantage, palette | — |
| Documentation | Réglages › À propos, palette (« Aide ») | `F1` |
| Commandes des plugins | palette (toujours), menus et raccourcis déclarés | ceux du manifeste, validés |

## 12. Ce qui est vérifiable sur cette machine (Windows, en l'absence de l'auteur)

- **Tout le crate `absinthe-plugins`** : manifestes, dépendances, conflits, permissions, hôte WASM avec des plugins de
  test en Rust compilés pour `wasm32-wasip2` (cible ajoutée à `rust-toolchain.toml`), plugin qui boucle, plugin qui
  tente `~/.ssh`, réseau sans permission (serveur HTTP local), paquets malveillants (zip-slip, bombe), index signé avec
  une clé de test.
- **Panneaux** : instance de vérification pilotée par CDP (`scripts/test/cdp.mjs`) : iframe chargée, pont, kit, menus,
  raccourcis, et les tests d'isolement (IPC, `fetch`, navigation du parent).
- **Installateurs Windows** : NSIS et MSI construits localement (`pnpm tauri build`), tailles mesurées.
- **Mise à jour de bout en bout** : identifiant de test `com.seoloon.absinthe.updatetest` et nom « Absinthe Test »
  (surcharge de configuration), clé de l'updater de test, serveur HTTP local qui sert `stable.json` et les artefacts ;
  installation par utilisateur de 0.6.0-test, mise à jour vers 0.6.1-test, téléchargement coupé, signature falsifiée,
  installateur interrompu (`taskkill`) puis relancé, module mis à jour mis de côté ; **désinstallation à la fin** (rien
  ne reste de l'identifiant de test hors du dossier temporaire). Aucune installation sous le vrai identifiant.
- **Migration de l'identifiant** : dossier de données factice de l'ancien identifiant dans un dossier temporaire
  (`APPDATA`/`LOCALAPPDATA` redirigés), jamais celui de l'auteur.
- **Documentation** : mdBook téléchargé dans le dossier temporaire, construction et liens.
- **Côté auteur** (`docs/checklists/phase6.md`) : génération et sauvegarde des vraies clés (updater, index officiel),
  clé de l'updater sur les deux machines de build, première publication ; DMG arm64 et x64 sur le Mac (Gatekeeper, quarantaine des programmes livrés,
  mise à jour, Mac 8 Go) ; SmartScreen avec un installateur téléchargé ; choix de l'hébergement des mises à jour si le
  dépôt reste privé.
