# Extensions : accès étendus et accès complet — conception

Statut : à valider (2026-12-16). Choix faits par Claude après la relecture (à vérifier par l'auteur) : § 1 refus
retenus et mode restreint, § 2 `git`, § 3 vie par projet, § 4 quoi lancer, § 5 connexions, § 6 projet en lecture seule par WASI.

## Pourquoi
L'auteur veut que les extensions fassent vivre Absinthe : presque des programmes à part entière, « sans aucune limite »,
**à condition que l'utilisateur y consente**. Aujourd'hui une extension (composant WebAssembly, `absinthe:plugin@1.0.0`,
ADR 0010) ne peut que lire et modifier du texte, lancer un programme qui se termine, faire une requête HTTPS vers un hôte
nommé, garder des secrets et dessiner un panneau déclaratif (ADR 0013). Exemple qui doit devenir possible : une
extension de développement FiveM qui lance un serveur FXServer en arrière-plan, lit sa console, lui parle en local,
publie des erreurs dans l'éditeur et installe son serveur de langage Lua.

Ce document couvre le premier des quatre chantiers convenus : **les accès** (y compris l'installation des outils d'un
langage). Les panneaux plus riches et le kit de développement (ADK) suivront, chacun avec sa conception.

## Objectifs
- Un niveau **« accès complet »** : l'extension peut faire ce qu'un programme installé fait (lancer n'importe quel
  programme, tout le disque, tout le réseau), après un consentement explicite et visible.
- Des **autorisations fines** pour tout le reste, cochées une par une à l'installation, comme les autorisations d'un bot
  Discord, et retirables à tout moment.
- Beaucoup plus de portes : processus en arrière-plan, réseau local et sockets, disque, événements de l'éditeur,
  diagnostics, barre d'état, questions à l'utilisateur, minuteries, réglages propres, outils de langage installés.
- Une extension 1.0 ou 1.1 continue de marcher sans changement.

## Non-objectifs (ce chantier)
- Code natif dans le processus d'Absinthe, interface GPUI écrite par l'extension, page web (ADR 0012, 0013).
- Panneaux plus riches (chantier 3) et ADK (chantier 4).
- API entre extensions, accès aux agents et à l'IA : plus tard.

## Anti-objectifs
- Une extension qui obtient un accès sans que l'utilisateur l'ait vu et accepté, y compris par une mise à jour.
- Une extension qui gèle ou fait planter l'IDE (ses appels restent bornés par les délais `epoch` existants ; un programme
  compagnon tourne dans son propre processus).
- Un accès complet qui passe inaperçu : il est toujours signalé (installation, catalogue, page de l'extension).

## Approches
- **A. WebAssembly + niveau « accès complet » + programme compagnon (retenue par l'auteur).** Un seul `.wasm` pour les
  trois systèmes, stable d'une version d'Absinthe à l'autre, isolé en cas de plantage. Le travail lourd peut aller dans un
  programme compagnon (n'importe quel langage) que l'extension lance et à qui elle parle.
- B. Extensions natives chargées dans l'IDE : une version par version d'Absinthe et par système, un plantage emporte
  l'IDE (ADR 0013).
- C. Moteur JavaScript intégré (Node/Deno) : 50 à 100 Mo et de la mémoire en plus, un second écosystème ; le JavaScript
  peut déjà viser WebAssembly.

## Conception

### 1. Consentement
- **Installation à la carte.** La fenêtre d'installation liste chaque autorisation demandée avec une case, cochée par
  défaut ; l'utilisateur décoche ce qu'il refuse. Une autorisation refusée fait répondre `denied` aux fonctions qui en
  dépendent : l'extension doit le supporter. (Aujourd'hui `Store::install` exige tout ou rien : il accepte désormais un
  sous-ensemble.)
- **Accès complet** (`full = true` dans `[permissions]`) : en tête de liste, en rouge, **décoché par défaut**, avec le
  texte « Cette extension pourra tout faire sur votre ordinateur, comme un programme installé ». Le cocher demande une
  confirmation (`ui::dialog::Confirm`). Sans lui, l'extension garde ses autorisations fines.
- **Mises à jour** : toute autorisation nouvelle repasse par la même fenêtre (comportement actuel de `new_permissions`,
  étendu à `full`). Une mise à jour ne peut jamais élargir ses droits en silence.
- **Refus retenus** : une case décochée ou une autorisation retirée est enregistrée comme refusée ; une mise à jour ne
  la redemande pas (seules les autorisations vraiment nouvelles reviennent).
- **Retrait et ajout plus tard** : Réglages › Extensions montre chaque autorisation demandée, accordée ou refusée, et
  permet de retirer ou d'accorder sans réinstaller ; accorder l'accès complet passe par la même confirmation.
- **Catalogue et page** : un badge « Accès complet » sur la fiche et dans la liste.
- **Pas de question à chaque appel**, sauf l'installation d'un outil (§ 6), qui télécharge des programmes.
- **Mode restreint** : dans un projet non approuvé, l'extension charge et tourne comme aujourd'hui, mais rien n'est
  **lancé** pour ce projet (processus, programmes compagnons, outils, terminaux, `git`), accès complet compris. Le disque
  et le réseau restent régis par les autorisations : le danger d'un projet non approuvé vient de ses fichiers, pas du
  code de l'extension.

### 2. Autorisations
Existantes : `process:<programme>`, `network:<hôte>`, `fs:project:read|write`, `documents:read|write`, `secrets`.
Nouvelles :
- `network:localhost` : HTTP (pas seulement HTTPS) et sockets vers `localhost`/`127.0.0.1`/`::1`.
- `fs:home:read|write`, `fs:any:read|write` : au-delà du projet.
- `editor` : décorer, ouvrir des fichiers, lire la sélection et l'éditeur actif ; `diagnostics` : publier des erreurs ;
  `status-bar` ; `git` (le git d'Absinthe, arguments libres : présenté comme « lancer git, non isolé », comme un
  `process`, et soumis au mode restreint) ; `terminal` (écrire dans un terminal qu'elle a ouvert).
- `tools` : installer les outils déclarés (§ 6).
- `full` : couvre tout ce qui précède, plus `process:*` (programmes par chemin compris) et tout le réseau.
Chaque autorisation a son texte en anglais et en français (`permissionText.*`).

### 3. Vie d'une extension
- **Une instance par extension et par projet** (plus par fenêtre). Ses processus, minuteries, connexions et éléments de
  barre d'état appartiennent à ce projet : visibles dans toutes ses fenêtres, arrêtés quand sa dernière fenêtre se ferme.
- `activation = ["project-opened"]` (ou `"*"`) démarre l'extension à l'ouverture du projet ; sinon elle démarre au premier
  besoin, comme aujourd'hui.
- Un changement d'extension (installation, activation, retrait d'autorisation) ne recharge **que** cette extension ; les
  autres gardent leurs processus.
- Un piège (`trap`) arrête l'instance et ses processus ; un message dit quelle extension a planté.

### 4. Processus en arrière-plan
`spawn(program, args, cwd, env) -> result<u32, error>`, `write-stdin(id, bytes)`, `kill(id)` ; l'extension exporte
`on-process-output(id, stream, data)` et `on-process-exit(id, code)`. Sortie livrée au fil de l'eau, morceaux fusionnés
tant que l'extension n'a pas fini le précédent (pas de délai fixe). Les processus d'une extension s'arrêtent avec elle
(§ 3), comme les serveurs de langage (Job Object sous Windows). L'actuel `run` (programme qui se termine) reste.
- **Quoi lancer** : `program` est (a) un nom du `PATH` couvert par `process:<nom>`, (b) l'identifiant d'un outil (§ 7),
  y compris un programme compagnon que l'extension déclare comme outil, sous `tools`, (c) un programme que l'utilisateur a
  lui-même choisi par `pick-program(title) -> option<string>` (sélecteur de fichier d'Absinthe ; le choix vaut
  consentement et est retenu pour cette extension, retirable dans ses réglages), ou (d) n'importe quoi avec `full`.
  Exemple FiveM : FXServer est choisi une fois par l'utilisateur, sans accès complet.

### 5. Connexions
`connect(kind, host, port) -> result<u32, error>` (`kind` = tcp|udp), `send(id, bytes)`, `close(id)` ; exports
`on-socket-data(id, data)` et `on-socket-closed(id)`, même mécanique que les processus (lecture par l'hôte, livraison au
fil de l'eau). Permis vers `localhost` avec `network:localhost`, vers un hôte nommé avec `network:<hôte>`, partout avec
`full`.

### 6. Réseau et disque, par WASI
Le contexte WASI aujourd'hui vide (`WasiCtxBuilder::new()`) reçoit, selon les autorisations accordées : les dossiers
préouverts et les sockets TCP/UDP de WASI p2, filtrées par adresse (`localhost` seulement, ou tout pour `full`), pour
les usages courts et bloquants de la bibliothèque standard (les connexions longues passent par § 5).
- **Dossiers** : le projet est préouvert **en lecture seule** même avec `fs:project:write` ; l'écriture dans le projet
  reste sur `write-file`, qui garde son refus d'écrire dans `.git`, `.absinthe`, `.vscode` et `.husky` (sinon
  `fs:project:write` deviendrait un moyen de lancer du code). `fs:home:*` et `fs:any:*` préouvrent le dossier personnel
  ou tous les disques, dans le mode accordé. `full` préouvre tout en écriture. `fetch` accepte HTTP vers `localhost` avec
`network:localhost`, tout avec `full`. Les langages qui compilent vers WASI (Rust, Go, C, JavaScript…) utilisent alors
leur bibliothèque standard.

### 7. Éditeur et IDE
- Événements (`on-event`) : en plus de `document-opened`/`document-saved`, `document-changed` (fusionnés),
  `document-closed`, `active-editor-changed`, `selection-changed`, `project-opened`, `project-closed`,
  `settings-changed`.
- `open-file(path, line, col)`, `publish-diagnostics(path, list)` / `clear-diagnostics()` (s'appuie sur
  `Lsp::publish_diagnostics`), `set-status(id, text, tooltip, command)` / `clear-status(id)`,
  `ask(message, buttons) -> option<u32>`, `prompt(title, placeholder, value) -> option<string>`.
- Minuteries : `set-timer(id, ms, repeat)`, `clear-timer(id)`, export `on-timer(id)`.
- Réglages propres : `[[setting]]` dans le manifeste (`id`, `type` = bool|string|number|choice, `default`, libellés
  en/fr), affichés sur la page de l'extension ; `setting-get(id)`.
- Git : `git(args) -> output` par le git d'Absinthe. Terminal : `terminal-send(id, text)` vers un terminal ouvert par
  l'extension.

### 8. Outils de langage
- Manifeste : `[[tool]]` avec `id`, `version`, et par plateforme (`windows-x64`, `linux-x64`, `macos-arm64`…) une URL
  HTTPS, un SHA-256 et le chemin du programme dans l'archive.
- Un `[[server]]` ou `[[debugger]]` de l'extension peut viser `tool = "<id>"` au lieu d'un programme du `PATH`.
- Un outil peut aussi pointer dans le paquet de l'extension (`path` au lieu d'une URL) : c'est ainsi qu'elle livre un
  programme compagnon par plateforme sans téléchargement.
- Au premier besoin (ou par `install-tool(id)`), si `tools` est accordé : une carte « L'extension X veut installer
  lua-language-server 3.13 (12 Mo) depuis github.com — Installer / Refuser ». Accepté : téléchargement, vérification du
  SHA-256, décompression dans `<données>/servers/plugins/<extension>/<outil>/`. Refusé : redemandé seulement à l'action
  suivante de l'utilisateur, jamais en boucle.
- Les outils apparaissent dans Réglages › Modules (version, mise à jour, désinstallation), comme les serveurs livrés.
  `tool-path(id) -> option<string>` pour l'extension.

### 9. Version de l'API
Paquet WIT `absinthe:plugin@1.2.0` (aujourd'hui le WIT est `@1.0.0` ; « 1.1 » n'existe que comme `API_VERSION` du
manifeste, pour les vues de panneaux). L'hôte garde la liaison 1.0 : un composant qui n'exporte pas les nouvelles
fonctions se charge comme avant. `api = "^1.2"` dans le manifeste pour utiliser les nouveautés ; une ancienne version
d'Absinthe refuse une extension 1.2.

### Livraison par étapes (chacune utilisable seule)
1. Consentement à la carte, refus retenus et accès complet (§ 1, 2).
2. Vie par projet, processus en arrière-plan, minuteries, nouveaux événements (§ 3, 4, 7).
3. Connexions, réseau et disque par WASI (§ 5, 6).
4. Diagnostics, barre d'état, questions, ouverture de fichiers, réglages, git, terminal (§ 7).
5. Outils de langage et programmes compagnons (§ 8).
Le guide (`docs/book`, anglais) et l'exemple d'extension suivent chaque étape.

## Laissé au constructeur
- Forme exacte des signatures WIT et des enregistrements, tant que les noms ci-dessus restent.
- Moyen de garder les liaisons 1.0/1.1 à côté de 1.2.
- Format exact de `[[tool]]` (archive zip/tar.gz) et emplacement des cartes de consentement.
