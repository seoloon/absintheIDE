# Reprise

État (2026-12-07) : phases 0 à 6 et interface EN/FR dans `main`. Reste la phase 7 (`phase7-finition.md`) et les
vérifications manuelles (`a-verifier.md`). Demander avant de pousser.

## Maintenant (2026-12-08, arrêt après la tâche 2, à la demande de l'auteur)

Travail sur la branche **`phase7-finition`** (contient `main` jusqu'à `cc216d0`), rien de poussé ni fusionné.

- Faites et relues : 1b (Seoloon), 4 (dette, `phase7-dette.md`), 2 (complétion, jusqu'à `d35171a`).
- Restent, dans l'ordre : **1** (fidélité), 3 (fluidité), 4b (parcours), revue finale. La 5 est le passage manuel de
  l'auteur. Reprendre sur demande.
- Tâche 1 : les maquettes datent d'avant l'IDE, de petits écarts sont acceptés s'ils sont notés dans
  `phase7-fidelite.md` ; ne jamais retirer une fonction pour coller à une maquette.
- Tâche 3 a reçu de la dette : création de fichier/dossier dans l'arbre avec raccourcis, coût de la liste Tailwind dans
  la webview (voir `phase7-dette.md`).
- Tâche 4b : les corrections d'interface de la tâche 4 n'ont jamais été vues dans l'app.
- Pas vérifié : macOS (`PATH` du shell, Option+lettre, Tailwind qui ne démarre pas, cause inconnue), SSH avec
  variables d'environnement, tests de liens symboliques (sautés sous Windows).
- Limite connue : dans un projet approuvé, taplo lit un schéma `file://` désigné par le projet, partage réseau compris.
- À part, sur `main` (non poussé) : `cc216d0` (PATH macOS, installateur Windows périmé dans `release:build`). La beta.3
  est à publier avec `pnpm release:publish` : la release `updates` n'existe pas encore, aucune mise à jour n'est vue.
- Registre et consignes des sous-agents : `.superpowers/sdd/phase7-finition/` (`progress.md`, `constraints.md`).
- Le dossier de travail est partagé : repasser sur `main` avant de builder.

## Décisions de l'auteur à respecter

- **IDE « clé en main »** (2026-12-03) : serveurs officiels livrés en versions figées (Node + paquets npm d'un lockfile,
  binaires vérifiés par SHA-256), mis à jour depuis « Réglages › Modules » ; rien de système installé sans accord
  (commande montrée, exécutée dans un terminal visible). Un adaptateur de débogage est livré s'il ajoute ≤ 25 Mo à
  l'installateur, sinon module en un clic (codelldb : +34,8 Mo mesurés → module).
- **Éditeur : Seoloon**, jamais CoreSys, dans tout ce qui est nouveau. Identifiant `com.seoloon.absinthe` **en place** (migration par copie
  de `dev.coresys.absinthe`, `crates/core/src/migrate.rs`, jamais sur une instance `.verify`). Instance de vérification : `com.seoloon.absinthe.verify`.
- **Clavier AZERTY** : chaque action a une entrée visible et un raccourci sûr sur AZERTY (`KeyboardEvent.code` si
  AltGr, ni `Ctrl+.` ni `Ctrl+Alt+…`).
- **Liberté totale de disposition** (2026-12-04, mémoire `layout-freedom`) : aucun panneau verrouillé ; masquer un
  en-tête pour le design garde une poignée de déplacement ; toute la barre de titre déplace la fenêtre.
- **Confiance par projet** (2026-12-04) : aucun code du projet sans confiance (mode restreint, conception phase 3 §12) ;
  toute nouvelle fonction qui lance un processus dans le projet passe par `require_trust` / `trust::is_trusted`.
- **Réactivité avant tout** (2026-12-04) : complétion et suggestions le plus vite possible (pause de 100 ms de
  CodeMirror supprimée, anti-rebond du terminal mesuré sous 50 ms).
- **Fidélité au design** (mémoire `design-fidelity`) : maquettes `docs/design/jet-*` appliquées exactement, comparaison
  à 1440×900 avant de déclarer fini.

- **Réponses du 2026-12-04 (session 2)** :
  - Conceptions des phases 2 à 6 et choix d'exécution de la phase 3 : **validés**, phase 4 (agents : ACP, copie de
    session en worktree, propositions relues, permissions tenues par l'IDE) comprise.
  - **Mémoire** : budget « IDE + serveurs hors rust-analyzer » (tenu, ~965 Mo) ; rust-analyzer suivi à part, rien de
    coupé.
  - **Confiance par projet : oui** → mode restreint, conception phase 3 §12, plan phase 3 **Task 14** (avant la 13).
  - **Dépôt GitHub d'Absinthe public** (updater sans jeton, conception phase 6).
  - Identifiant `com.seoloon.absinthe` : accord.
  - Complétion la plus réactive possible : pause de 100 ms supprimée (`activateOnTypingDelay: 0`, `e8bc5f9`).
  - `jsdom` autorisé : `ui/src/lsp/sanitize.test.ts`.
  - cscl-ui **v2.2.0** publiée (champ `shortcut` des menus en amont, tag signé sur `coresys-dev/cscl-ui`) ; patch local
    retiré. pnpm 11 exige `allowBuilds` avec l'adresse exacte de l'archive dans `pnpm-workspace.yaml` : à mettre à
    jour à chaque nouvelle version de cscl-ui.

- **Décisions des 2026-12-05 et 06 (session 3)** :
  - **Builds sur D: uniquement** (C: plein) : `CARGO_TARGET_DIR=D:\DEV\_build\absinthe`, brouillons, clones et données
    de vérification sous `D:\DEV\_build\scratch\<tâche>`. À rappeler à chaque sous-agent.
  - cscl-ui **v2.2.1 → v2.2.4** publiées à sa demande (menus bornés et défilants, sous-menus tolérants au survol sans
    zone morte, focus sur le menu à l'ouverture, sous-menus gardés dans la fenêtre). AbsintheIDE est sur v2.2.4.
  - Demandes faites hors plan sur `phase4-agents` : barre d'activité en groupes séparés ; icônes de la barre (et
    « Historique » de Git) glissables sur le dock ; contrôle avant commit (avertissements signalés, erreurs bloquantes
    sauf « Commiter quand même ») ; icônes sur toutes les entrées de menu (même action → même icône) ; retirer un projet
    des projets récents (accueil, menu du projet) ; signature « by Seoloon » sur l'accueil.
  - **Accueil complet selon `Welcome.png`** : ajouté en **phase 5, Task 12b** (après SSH).
  - **Publication : builds sur les machines de l'auteur, pas de GitHub Actions** (plan et conception phase 6 révisés,
    `8a4add5`) ; la clé de l'updater ne va jamais dans GitHub.
  - **« Ouvrir avec Absinthe »** dans le menu clic droit de l'explorateur (Windows : dossiers de tout type et fichiers
    de code ; macOS : fichiers) : ajouté au plan de la phase 6, Task 11 (installateurs). Installateur Windows : licence
    **MIT** affichée, **dossier d'installation au choix**, options à cocher « Ouvrir avec Absinthe » et raccourci sur le
    Bureau (même Task 11). `LICENSE` (MIT, récupéré du dépôt distant) et manifestes passés en MIT le 2026-12-06 ; reste `bundle.licenseFile` (Phase 6, Task 11).

## Méthode qui marche (à réutiliser)

- **Piloter l'app sans souris** (l'auteur travaille sur la même machine) : une **instance isolée**, jamais celle de
  l'auteur : `pnpm tauri dev --no-watch --config '{"identifier":"com.seoloon.absinthe.verify"}'` (ou un build release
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
  rust-analyzer seul avec `scripts/perf/ra-memory.mjs`, complétion avec `scripts/perf/completion-latency.mjs` ; juger un réglage **dans l'IDE**, pas seulement sur le banc.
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
- `pnpm -C ui dev` prend le port **1420** = l'`app:dev` de l'auteur : pour un Vite de test, autre port
  (`pnpm -C ui exec vite --port 5174 --strictPort`).
- **Tests Git** : dépôts temporaires avec configuration locale (signature coupée, `credential.helper` vide,
  `core.autocrlf=false` sauf tests dédiés, `init -b main`), `GCM_INTERACTIVE=never`, `GIT_CEILING_DIRECTORIES` : la
  machine a la signature, Git Credential Manager, `autocrlf=true` et la branche `master` par défaut.
- Toute commande retapée dans un terminal passe ses morceaux par `absinthe_core::process::shell_quote` (guillemets
  typographiques de PowerShell compris) — deux injections trouvées par l'analyse de sécurité en phase 3.

- **Mode restreint** : une instance de vérification a son propre dossier de données (`trusted-projects.json`, marqueur
  de migration) ; un dépôt de test de la confiance s'ouvre en restreint — « Faire confiance » avant de tester Git,
  tâches ou rust-analyzer dessus.
- **Intégration du shell** : l'état `Prompt`/`Input` ne prouve jamais qu'aucune commande ne tourne (PowerShell sans
  PSReadLine reste à `Prompt`) ; il peut seulement ajouter un avertissement. Les marques OSC 633 `E`/`B` ne comptent que
  si le jeton du terminal correspond.
- **Guillemets** : `absinthe_core::quote` cite pour le shell cible (`ShellKind`), pas pour l'OS ; tout ce que l'IDE tape
  dans un terminal y passe.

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
