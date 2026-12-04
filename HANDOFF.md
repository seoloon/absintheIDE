# HANDOFF — AbsintheIDE (2026-12-04)

À lire en premier par la session suivante. Le reste du contexte est dans le dépôt :
`CAHIER_DES_CHARGES.md`, `docs/superpowers/specs/` (conceptions), `docs/superpowers/plans/` (feuille de route + plans
par phase, règle de révision dans `README.md`), `docs/adr/` (décisions, dont 0007 pour le LSP), `docs/perf/` (mesures
et procédure Mac), `docs/design/jet-01/` (référence visuelle), `docs/checklists/` (vérifications de fin de phase).

## Où on en est

- **Phases 0 et 1** : faites sous Windows. Restent côté auteur : `docs/checklists/phase1.md` (souris, macOS) et les
  mesures sur le Mac 8 Go (`docs/perf/PROCEDURE-macos.md`).
- **Phase 2 — Intelligence** : **faite sous Windows, en attente de la revue finale** (Tasks 1–11). Conception
  `docs/superpowers/specs/2026-12-02-phase2-intelligence-design.md`, plan `docs/superpowers/plans/2026-12-02-phase2-intelligence.md`,
  ADR 0007. Livré : multiplexeur LSP et superviseur, diagnostics, complétion, survol, navigation, renommage, actions de
  code, formatage, Problèmes / Sortie / état des serveurs, serveurs livrés dans l'installateur (onglet « Modules »),
  Cargo (tâches, runnables), TypeScript / Next / Tailwind / ESLint / Prettier, Slint (coloration, aperçu), débogage DAP
  (js-debug livré, codelldb en module « Installer »), menus contextuels, mesures (`docs/perf/phase2-windows.md`,
  `phase2-installer-windows.md`). Liste de vérification : `docs/checklists/phase2.md`.
  - **Mémoire au-dessus du budget** (objectif < 2,5 Go IDE + serveurs sur un projet Tauri) : **3,9 Go** sur ce dépôt,
    dont rust-analyzer **2,9 Go** ; aucun réglage de rust-analyzer ne la baisse dans l'IDE (`cachePriming` coupé :
    +520 Mo), aucun n'est livré. Chiffres et méthode : `docs/perf/phase2-windows.md`. La barre d'état détaille la
    mémoire par groupe de processus dans son infobulle.
  - **Prochaine étape** : revue finale de la phase 2 (registre ci-dessous : remarques mineures reportées à trancher),
    puis démarrage de la phase 3 après validation de sa conception par l'auteur.
- **Phases 3 à 6** : conçues et planifiées dans la nuit du 2026-12-03 au 04 par l'assistant, **à valider par l'auteur**
  avant exécution (décisions marquées *choix de l'assistant*) :
  - Phase 3 Productivité (`e949ea6`) : git en ligne de commande (MinGit en module en un clic), aucune gestion
    d'identifiants (`GIT_TERMINAL_PROMPT=0`, nouvel essai dans un terminal), indexation par bloc en réécrivant l'index,
    conflits dans l'éditeur (pas de vue à trois volets), palette locale, recherche floue `nucleo` dans le cœur,
    `run.toml` confirmé la première fois, contrôle des dépendances à la demande, historique du terminal en mémoire,
    `gh` s'il est installé, récupération automatique désactivée, raccourcis Ctrl+G / Ctrl+Maj+G réaffectés.
  - Phase 4 Agents IA (`5d42b95`, `b11badf`) : ACP seulement, un worktree git par session, règles de permission tenues
    par l'IDE (une configuration d'agent du dépôt demande confirmation), raccourcis Ctrl+Maj+A/K, Alt+Maj+Entrée/A/R.
  - Phase 5 Docker, bases de données, SSH (`8bec938`) : `bollard` + CLI docker, pilotes de bases natifs, `russh`,
    raccourcis Ctrl+Maj+D/U/H.
  - Phase 6 Plugins, sécurité, distribution (`91540c0`, `6581974`) : **l'identifiant `com.seoloon.absinthe` (avec
    migration des données) est fait en Phase 6 Task 1**, avant le premier installateur. Question ouverte : le dépôt
    GitHub sera-t-il public (téléchargements de l'updater) ?
- **Phase 7 Finition** (`2026-12-03-phase7-finition.md`, provisoire, demande de l'auteur) : fidélité aux maquettes de
  chaque écran, refonte de tous les éléments de bibliothèque encore bruts (recherche CodeMirror, etc.), complétion aussi
  fiable que VS Code / JetBrains, fluidité, dette reportée ; **marque Seoloon partout, jamais CoreSys** (Task 1b ;
  `@coresys/cscl-ui` est gardé tel quel, décision de l'auteur) ; création en ligne dans l'arborescence et raccourcis
  nouveau fichier / dossier.

Registre détaillé de la phase 2 (décisions « Ruling », remarques mineures reportées, état des tâches) :
`.superpowers/sdd/2026-12-02-phase2-intelligence/progress.md` (non versionné, gardé sur la machine), avec les rapports
et revues de chaque tâche dans le même dossier. Reprendre avec le skill `superpowers:subagent-driven-development`.

## Décisions de l'auteur à respecter

- **IDE « clé en main »** (2026-12-03) : serveurs officiels livrés en versions figées (Node + paquets npm d'un lockfile,
  binaires vérifiés par SHA-256), mis à jour depuis « Réglages › Modules » ; rien de système installé sans accord
  (commande montrée, exécutée dans un terminal visible). Un adaptateur de débogage est livré s'il ajoute ≤ 25 Mo à
  l'installateur, sinon module en un clic (codelldb : +34,8 Mo mesurés → module).
- **Éditeur : Seoloon**, jamais CoreSys, dans tout ce qui est nouveau. Identifiant définitif `com.seoloon.absinthe`
  (Phase 6 Task 1). L'instance de vérification garde provisoirement `dev.coresys.absinthe.verify`.
- **Clavier AZERTY** : chaque action a une entrée visible et un raccourci sûr sur AZERTY (`KeyboardEvent.code` si
  AltGr, ni `Ctrl+.` ni `Ctrl+Alt+…`).
- **Fidélité au design** (mémoire `design-fidelity`) : maquettes `docs/design/jet-*` appliquées exactement, comparaison
  à 1440×900 avant de déclarer fini.

## À valider par l'auteur

- Les conceptions des phases 2 à 6 et leurs décisions *(choix de l'assistant)* (ci-dessus et dans chaque document).
- **Mémoire** : budget de 2,5 Go non tenu (3,9 Go, dont rust-analyzer 2,9 Go ; `docs/perf/phase2-windows.md`) :
  accepter un budget « IDE + serveurs hors rust-analyzer » (~1 Go mesuré) et suivre rust-analyzer à part, ou couper
  des fonctions de rust-analyzer (macros procédurales, scripts de build : faux diagnostics sur un projet Tauri).
- **Complétion** : p95 ~150 ms en Rust et en TSX, dont 100 ms d'attente fixe de `@codemirror/autocomplete`
  (`activateOnTypingDelay`) : à abaisser en Phase 7 Task 2.
- **Test automatique de l'assainissement HTML** : il faut `jsdom` en dépendance de dev (refusé par les permissions) ;
  aujourd'hui vérifié à la main dans la webview.
- **Patch local de cscl-ui** (`patches/`, `patchedDependencies` dans `pnpm-workspace.yaml`) : champ `shortcut?: string`
  des entrées de menu. À reprendre dans cscl-ui (dépôt de l'auteur), puis retirer le patch.
- Titres des actions de code en anglais (texte des serveurs).
- `workspace/applyEdit` envoyé par un serveur après une commande : appliqué par le cœur, pas annulable par Ctrl+Z.
- Les lignes « à juger » de `docs/checklists/phase2.md` (aperçu Slint au style natif, faux diagnostics de
  rust-analyzer dans `slint! { }`, configuration Rust lancée depuis la barre de titre sans recompilation).
- Survol `.json` / `.toml` absent (schémas non configurés) → Phase 7 Task 2.
- Plan phase 3, autocomplétion du terminal : ne jamais exécuter les « générateurs » des spécifications Fig.
- **Code du projet lancé à l'ouverture** (risque accepté, conception phase 2 §13 : tsserver du projet via vtsls,
  Prettier du projet, configurations JS d'ESLint et Tailwind, `build.rs` et macros procédurales via rust-analyzer) :
  « Ajouter une confiance par projet (comme VS Code) avant de lancer le code du projet ? »

## Méthode qui marche (à réutiliser)

- **Piloter l'app sans souris** (l'auteur travaille sur la même machine) : une **instance isolée**, jamais celle de
  l'auteur : `pnpm tauri dev --no-watch --config '{"identifier":"dev.coresys.absinthe.verify"}'` (ou un build release
  avec le même `--config` et `CARGO_TARGET_DIR` dans le scratchpad), `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=9222"`,
  et si l'interface change, **son propre Vite** sur un autre port (configuration temporaire, voir
  `.superpowers/sdd/2026-12-02-phase2-intelligence/fix-menu-keys-report.md`). Puis
  `node scripts/test/cdp.mjs <label-fenêtre> eval|click|rclick|type|enter|key|shot|shotat|evalat …`
  (`shotat <png> 1440 900` = capture à la taille des maquettes). Vue CodeMirror depuis la page :
  `document.querySelector(".cm-content").cmTile.view`. Commandes du cœur : `window.__TAURI_INTERNALS__.invoke(...)`.
  Comparaison : `python scripts/test/compare-mockup.py <maquette.png> <capture.png> <sortie.png> x y w h`.
  Passer le JS par fichier (`eval @fichier.js`) : le lanceur Volta de `node` interprète `>`, `|` et `=>` dans les
  arguments (un fichier parasite a déjà été créé ainsi à la racine).
  Quitter ses instances à la fin, par PID (jamais `Stop-Process -Name absinthe` : tuerait celle de l'auteur).
- **Mesurer** : build release ; mémoire privée par processus (`Get-Process … PrivateMemorySize64`, = barre d'état) ;
  rust-analyzer seul avec `scripts/perf/ra-memory.mjs`, complétion avec `scripts/perf/completion-latency.mjs`
  (méthodes dans `docs/perf/phase2-windows.md`) ; juger un réglage **dans l'IDE**, pas seulement sur le banc.
- **rust-analyzer** : celui du `PATH` est le proxy rustup sans composant (échoue → « En échec », normal) ; l'app prend
  le livré (`src-tauri/resources/servers/windows-x64/rust-analyzer/`). Test réel :
  `ABSINTHE_TEST_RUST_ANALYZER=<binaire> cargo test -p absinthe-lsp --test rust_analyzer -- --ignored`.
- Scénarios de renommage / correction sur le dépôt lui-même : toujours remettre le dépôt propre, jamais de commit du
  symbole renommé.

## Pièges connus

- **Signature GPG** : cache de l'agent réglé à 12 h (`%APPDATA%/gnupg/gpg-agent.conf`, `default-cache-ttl` et
  `max-cache-ttl` 43200) ; au-delà, un commit échoue par délai dépassé. Laisser les changements indexés, noter la
  commande dans `.superpowers/pending-commits.md`, relancer depuis la session principale (l'auteur saisit la phrase).
  Ne jamais contourner la signature.
- **rust-analyzer ne lit que `initializationOptions` au démarrage** : le cœur lui envoie `workspace/didChangeConfiguration`
  juste après `initialized` (sinon « Vérifier avec Clippy » et les réglages de `languages.toml` ne s'appliquaient pas
  avant le premier changement). Sa réponse à `workspace/configuration` **remplace** toute sa configuration : un réglage
  rust-analyzer va dans `[server.settings."rust-analyzer"]`, pas dans `init_options`.
- **`tauri dev` de l'auteur** surveille les sources : toute modification de `src-tauri/` ou `crates/` le recompile et le
  relance. Son Vite (1420) garde un cache de dépendances (cscl-ui patché : redémarrer avec `--force`).
- **Tauri copie les ressources sans supprimer** : `target/*/servers` garde des fichiers périmés (ex. TypeScript 4.9
  imbriqué) ; l'installateur, lui, part de `src-tauri/resources/`.
- **@codemirror/lsp-client 6.3.1** : renommage sans `documentChanges` ni fichiers fermés, pas d'actions de code,
  références limitées aux fichiers ouverts, erreurs par `showDialog` non stylé, HTML non assaini → remplacé chez nous
  (`ui/src/lsp/`). `LSPPlugin.prototype.reportError` est remplacé globalement (`shortcut:`). Une seule plage de
  remplacement pour toute une liste de complétion multi-serveurs.
- **@codemirror/collab** : une mise à jour reçue est « distante » et hors historique d'annulation ; une modification
  annulable s'applique en transaction locale dans la fenêtre (`ui/src/lsp/applyEdit.ts`).
- `Lsp::open` fait un `tokio::spawn` : l'appeler depuis une commande `async` ou une tâche tokio. Ordre des verrous
  `app` → `doc_servers` (`src-tauri/src/state.rs`) ; jamais de verrou `Core` pendant un `await`.
- **Processus enfants sous Windows** : `kill_on_drop` ne joue pas sur le runtime statique de Tauri ; les serveurs et
  builds Cargo sont dans un job Windows (`KILL_ON_JOB_CLOSE`) ; `taskkill /T` pour un arbre.
- **codelldb** : le mode stdio plante ; il est lancé en TCP. `runInTerminal` est refusé par le cœur
  (`terminal = "console"` dans les configurations générées).
- **Barres obliques inverses** : l'outil shell les réécrit dans les heredocs et le Python en ligne ; écrire ces
  fichiers avec l'outil d'écriture. Python : toujours `encoding="utf-8"` et `newline=""`. `core.autocrlf=true` :
  des LF dans la copie de travail sont normalisés au commit.
- **cscl-ui** : `rounded-lg` = 14 px, `rounded-md` = 8 px (jetons cscl). Maquette : lignes 6 px, contrôles 8 px,
  panneaux 14 px. `ui/src/lib/Segmented.tsx` et `ui/src/lib/Tooltip.tsx` sont des copies locales (`shortcut:`).
- **dockview** : paquet React `dockview-react` ; priorité de mise en page via le champ interne `_priority` +
  `proportionalLayout={false}` — à revérifier à chaque mise à jour.
- **ConPTY** envoie `ESC[6n` au démarrage d'un terminal et attend la réponse (xterm.js répond).
- Commandes Tauri qui touchent disque, processus ou fenêtres : toujours `async`.
- Jamais de capture d'écran complète du bureau : elle capture les autres applications de l'auteur.

## Commandes

```
pnpm install                     # racine (workspace pnpm : ui/)
pnpm tauri dev                   # app en développement (télécharge les serveurs livrés au premier lancement)
pnpm tauri build --no-bundle     # release : target/release/absinthe.exe
pnpm tauri bundle --bundles nsis # installateur Windows (≈ 65 Mo avec les serveurs)
cargo test --workspace           # tests Rust (1 ignoré : rust-analyzer réel)
cargo clippy --workspace --all-targets -- -D warnings
pnpm -C ui typecheck && pnpm -C ui test
```
