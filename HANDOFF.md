# HANDOFF — AbsintheIDE (2026-12-07)

À lire en premier par la session suivante. Le reste du contexte est dans le dépôt :
`CAHIER_DES_CHARGES.md`, `docs/superpowers/specs/` (conceptions), `docs/superpowers/plans/` (feuille de route + plans
par phase, règle de révision dans `README.md`), `docs/adr/` (décisions, dont 0007 pour le LSP, 0010 pour les plugins),
`docs/perf/` (mesures et procédure Mac), `docs/design/jet-01/` (référence visuelle), `docs/checklists/`.

## Maintenant

- **Interface en anglais et en français** (fusionnée dans `main`, non poussée) : catalogues `locales/*.json`, règle dans
  `CLAUDE.md` (tout nouveau texte en EN+FR). Changer de langue recharge les fenêtres. Anglais à relire par l’auteur.

- **Phases 0 à 6 fusionnées dans `main`** (phase 6 : `0f252a1`). Les mentions « sur la branche …, rien de poussé » plus
  bas sont l'historique, pas l'état actuel.
- **`main` n'est pas poussé** : 28 commits d’avance sur `origin/main` (2026-12-07). L'auteur a réglé
  Settings › Pages › « GitHub Actions » et demandé la fusion seulement : **demander avant de pousser**.
- Au premier push : l'action `pages` publie le guide (`https://seoloon.github.io/absintheIDE/`) et `ci` compile sous
  Windows et macOS. Ni `pages.yml` ni le code macOS de la phase 6 n'ont jamais tourné : regarder l'onglet Actions
  (`gh run list`).
- Ensuite : phase 7 (finition, `docs/superpowers/plans/2026-12-03-phase7-finition.md`), sur demande.
- Restent à l'auteur : `docs/checklists/phase6.md` (et phase 4 / 5), sauvegarde de la clé de l'updater, la publication
  GitHub `updates` (`docs/release.md`), un index de plugins officiel (dépôt et clé à lui).
- Version dans `tauri.conf.json` : `0.1.0-beta.1`.

## Où on en est

- **Phase 6 — Extensibilité** : **faite sous Windows, revue finale passée, tous les points corrigés** (2026-12-07).
  Plugins (thèmes, langages, coloration, extraits, commandes, menus, raccourcis, panneaux isolés, WebAssembly avec
  cache, événements, journal par plugin, index signé, Git), quatre exemples, export / import par parties, « Ouvrir avec
  Absinthe » et options de l'installateur, mises à jour (modules, au prochain démarrage), guide anglais (`docs/book` :
  dans l'application par `F1`, en site mdBook aux couleurs d'Absinthe), `deny.toml`, mesures.
  - Pas essayé en vrai : macOS, la page « Options » de l'installateur au clic, le message « fichier à la racine d'un
    disque », la fermeture d'une fenêtre pendant un choix de plugin (les deux derniers ont un test). MSI jamais essayé.
  - Choix faits sans l'auteur : guide affiché par l'application ; un fichier ouvert hors projet fait de son dossier le
    projet (refusé à la racine d'un disque) ; case « clic droit » après la copie des fichiers ; installation silencieuse
    avec raccourci bureau ; thèmes et langages intégrés non reconditionnés en plugin.
  - Pièges : les tests des plugins exigent la cible `wasm32-wasip2` ; le manifeste refuse les clés inconnues ; la CSP
    `frame-src` de `tauri.conf.json` est ce qui enferme les panneaux (testée) ; après un changement de raccourci,
    `UPDATE_DOCS=1 pnpm -C ui test` réécrit `docs/book/src/shortcuts.md` ; `node scripts/test/plugin-panel-isolation.mjs`
    après une montée de Tauri ou WebView2 (son dernier contrôle laisse le panneau bloqué : normal).
  - **Disque** : les dossiers de build ont rempli D: (~170 Go, `link.exe` LNK1318). Compiler avec
    `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0` et supprimer ses dossiers de build à la fin d'une phase.
  - Outils hors dépôt : `D:\DEV\_build\tools\bin` (`cargo-deny.exe`, `mdbook.exe` 0.5.4). Instance de test :
    `pnpm tauri build --debug --no-bundle --config 'D:\DEV\_build\scratch\p6\verify.json'`.
- **Phases 0 et 1** : faites sous Windows. Restent côté auteur : `docs/checklists/phase1.md` (souris, macOS) et les
  mesures sur le Mac 8 Go (`docs/perf/PROCEDURE-macos.md`).
- **Phase 2 — Intelligence** : **faite sous Windows, revue finale passée et corrigée** (Tasks 1–11, `36b3fbb`). Conception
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
  - Revue finale (2026-12-04) : 1 critique (bouton « Installer… » de la chaîne Rust) et 4 importants corrigés
    (commandes perdues au redémarrage d'un serveur, événements émis sous verrou, `env` masqué dans l'autorisation de
    `launch.toml`, risque « code du projet lancé à l'ouverture » documenté) ; mineures reportées dans le registre.
- **Phase 3 — Productivité** : **faite sous Windows, revue finale passée et corrigée** (Tasks 1–14 + 8b, 2026-12-04/05,
  `915047b..bbf79e1`). Livré : Git complet (`crates/git` : lecture, file d'écriture, panneau, diff interactif et
  conflits, historique en graphe, remotes, carte pull request `gh`), détection du projet et tâches (`crates/project`),
  recherche et remplacement (`crates/search`), registre de commandes et palette `Ctrl+K`, barre de titre déplaçable
  partout et panneaux latéraux libres (8b, demande de l'auteur), raccourcis personnalisables (`keybindings.json`) et
  actions rapides `Alt+Entrée`, panneau Dépendances (`Ctrl+Maj+J`), intégration du shell (OSC 133/633, jeton par
  terminal), autocomplétion du terminal (spécifications Fig sans générateurs), **confiance par projet / mode restreint**
  (Task 14 : rust-analyzer, ESLint, Tailwind, Git, tâches, Cargo et dépendances coupés tant que le projet n'est pas de
  confiance ; conception §12). Mesures : `docs/perf/phase3-windows.md` ; liste de vérification de l'auteur :
  `docs/checklists/phase3.md`. Budgets non tenus (documentés) : filtrage de la palette 62 ms p95 sur 100 000 fichiers
  (budget 30, sonde plafonnée ~29 ms à 60 Hz), diff de 10 000 lignes ~143 ms (budget 100), terminal 50 Mo médiane
  117 ms (budget 100, machine non au repos, le gel croît à chaque répétition dans le même terminal) → phase 7.
  Registre : `.superpowers/sdd/2026-12-02-phase3-productivite/progress.md` (toutes les « Ruling », mineures reportées,
  revue finale `final-review.md` avec le tri de la dette). Rien n'a été poussé (sauf cscl-ui v2.2.0, à la demande de
  l'auteur) ; aucun appel à GitHub avec les identifiants de l'auteur (`gh` simulé dans les tests).
  - **Jamais compilé ici : le code propre à Unix/macOS** (`setsid`, droits des hooks, tests de liens, repli non
    Windows du lanceur, ajouts de la vague finale) — premier contrôle : CI macOS ou `rustup target add` (voir « À
    valider »).
- **Phases 4 à 6** : conçues et planifiées dans la nuit du 2026-12-03 au 04 par l'assistant, **validées par l'auteur
  le 2026-12-04** (rappel des choix) :
  - Phase 4 Agents IA (`5d42b95`, `b11badf`) : ACP seulement, un worktree git par session, règles de permission tenues
    par l'IDE (une configuration d'agent du dépôt demande confirmation), raccourcis Ctrl+Maj+A/K, Alt+Maj+Entrée/A/R.
    **Sur la branche `phase4-agents`** (rien de poussé, `main` intact) : Tasks 1 à 6 revues et approuvées ; Tasks 7 à 10
    faites par l'assistant avec l'auteur (2026-12-06, **revue finale de la branche non faite**) : tableau de bord et
    disposition Agents, relecture des propositions dans le Diff (bloc par bloc, conflits), « Corriger avec l'agent »
    (Problèmes, palette), Réglages › Agents (installer, mettre à jour, se connecter dans un terminal visible) et
    Réglages › MCP (`crates/agents/src/mcp.rs` : fichier utilisateur + `.absinthe/mcp.toml` confirmé avec les autres
    fichiers d'agent, secrets au trousseau, import Claude Code / Codex). Mesures : `docs/perf/phase4-windows.md` (la
    comparaison des fichiers d'une session était 20 fois trop lente : corrigée). Liste de l'auteur :
    `docs/checklists/phase4.md`. **Phase 4 terminée côté code** (2026-12-06) : palette (onglet Agents, `#`), « Demander à l'agent de corriger » (carte d'erreur, Alt+Entrée, Problèmes), message de commit rédigé par un agent, agent par défaut, vérification des versions npm (au clic seulement), marques de marge des régions acceptées (annulables), ouverture d'un fichier proposé dans la relecture (tient lieu d'onglet AGENT), « Initialiser un dépôt Git » (panneau Git), croix de fermeture dans tous les modals. **Aussi livré** : « Nouvelle session avec ce contexte », badge de l'agent dans la liste des worktrees (« Ouvrir la session » au lieu de « Supprimer »), « Garder la branche ? » à la clôture ; déjà présents : stderr des agents dans « Sortie › Agents », notes « Modifié hors de la copie », `@` symboles et glisser depuis l'explorateur, trait `AgentAdapter`. **Reste** : vérifications avec de vrais comptes et sur Mac (`docs/checklists/phase4.md`, `docs/perf/phase4-macos.md`). Réglage « Densité » remplacé par « Taille de l'interface » (×0,5 à ×2, zoom du webview).
- **Phase 5 — Docker, bases de données, SSH** (branche `phase5-outils-avances`, rien de poussé, 2026-12-06) : **faite en
  partie**. Plan `docs/superpowers/plans/2026-12-02-phase5-outils-avances.md`. **Fait** : 5a Docker (`crates/docker`,
  panneau, Compose, complétion) ; 5b bases (`crates/db` : SQLite, PostgreSQL, MySQL/MariaDB, Redis ; explorateur,
  console SQL, grille en flux, historique, export, bases de test Docker, `.env`, environnements, navigateur Redis) ;
  12b accueil du jet-01 (pile et fenêtres des projets récents, carte de détection, cloner un dépôt) ; 5c **socle
  seulement** : `core::host` (URI de projet, chemins distants, `Exec`, `ProjectHost` local) et `crates/remote`
  (config OpenSSH, known_hosts, connexion `russh` stricte, `RemoteFs` SFTP, `SshExec`, traduction d'URI), testés contre
  un vrai `sshd` en Docker (`ABSINTHE_TEST_SSHD`, tests `#[ignore]`). **Pas fait** : migration des appelants du `fs`
  global vers l'hôte du projet (Task 8 étape 2), PTY / Git / recherche / surveillance distants, toute l'interface
  distante (Task 11), tunnels / Docker / agents distants (Task 12), mesures complètes (Task 13). Détail et liste de
  l'auteur : `docs/checklists/phase5.md` ; mesures partielles : `docs/perf/phase5-windows.md`.
  - Piège de la migration distante : un chemin distant dans un `PathBuf` Windows est corrompu par `Path::join` ; il
    faut un type de chemin par hôte (`ProjectUri`, `join_posix`) avant de migrer les appelants.
  - Bugs signalés par l'auteur en cours de route : Markdown façon GitHub (code coloré fait, images et HTML bruts non),
    « Ouvrir dans la même fenêtre fait crash » (non reproduit), interface agent compressée (colonne Plan masquée sous
    800 px).
  - Pièges d'outillage : les fichiers du dépôt sont en CRLF (`sub.py` de `D:/DEV/_build/scratch` remplace en
    respectant le CRLF) ; un heredoc shell mange les antislashs (écrire les fichiers qui en contiennent avec l'outil
    Write/Edit) ; `docker` peut échouer une fois sur `meta.json` pendant que Docker Desktop démarre (réessayer).
  - Phase 5 Docker, bases de données, SSH (`8bec938`) : `bollard` + CLI docker, pilotes de bases natifs, `russh`,
    raccourcis Ctrl+Maj+D/U/H.
  - Phase 6 Plugins, sécurité, distribution (`91540c0`, `6581974`) : **l'identifiant `com.seoloon.absinthe` (avec
    migration des données) est fait en Phase 6 Task 1**, avant le premier installateur. Dépôt GitHub public
    (décision de l'auteur, 2026-12-04).
- **Phase 7 Finition** (`2026-12-03-phase7-finition.md`, provisoire, demande de l'auteur) : fidélité aux maquettes de
  chaque écran, refonte de tous les éléments de bibliothèque encore bruts (recherche CodeMirror, etc.), complétion aussi
  fiable que VS Code / JetBrains, fluidité, dette reportée ; **marque Seoloon partout, jamais CoreSys** (Task 1b ;
  `@coresys/cscl-ui` est gardé tel quel, décision de l'auteur) ; création en ligne dans l'arborescence et raccourcis
  nouveau fichier / dossier.

Registres détaillés (décisions « Ruling », remarques mineures reportées, état des tâches), non versionnés, gardés sur
la machine car la phase 7 Task 4 les reprend : `.superpowers/sdd/2026-12-02-phase2-intelligence/progress.md` et
`.superpowers/sdd/2026-12-02-phase3-productivite/progress.md`, avec rapports et revues de chaque tâche dans le même
dossier.

**Prochaine étape** : voir « Maintenant » en tête.

## Décisions de l'auteur à respecter

- **IDE « clé en main »** (2026-12-03) : serveurs officiels livrés en versions figées (Node + paquets npm d'un lockfile,
  binaires vérifiés par SHA-256), mis à jour depuis « Réglages › Modules » ; rien de système installé sans accord
  (commande montrée, exécutée dans un terminal visible). Un adaptateur de débogage est livré s'il ajoute ≤ 25 Mo à
  l'installateur, sinon module en un clic (codelldb : +34,8 Mo mesurés → module).
- **Éditeur : Seoloon**, jamais CoreSys, dans tout ce qui est nouveau. Identifiant `com.seoloon.absinthe` **en place** (migration par copie
  de `dev.coresys.absinthe`, `crates/core/src/migrate.rs`, jamais sur une instance `.verify`). Instance de vérification : `com.seoloon.absinthe.verify` (les commandes plus bas en `dev.coresys.absinthe.verify` sont anciennes).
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
    coupé (`docs/perf/phase2-windows.md`).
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

## À valider par l'auteur

- **Compiler le code Unix/macOS** (revue finale phase 3, I5) : CI sur le Mac, ou m'autoriser
  `rustup target add x86_64-unknown-linux-gnu` (réversible) pour un `cargo check` des crates sans Tauri.
- **Budgets de la phase 3 non tenus** (ci-dessus) : reformuler le budget de filtrage de la palette (plafond de la
  sonde) ou viser 120 Hz ; diff de 10 000 lignes et terminal 50 Mo repris en phase 7.
- **Choix faits pendant la phase 3, à confirmer** : raccourci Dépendances `Ctrl+Maj+J` (`Ctrl+Maj+D` réservé aux
  bases de données) ; plusieurs panneaux latéraux dans la même colonne gardent le simple titre (pas d'onglets, la barre
  d'activité bascule) ; en mode restreint **rust-analyzer et Git sont coupés** et les commandes de dépendances
  demandent la confiance (les scripts `prepare`/`postinstall` exécutent du code du projet) ; « Rester en mode
  restreint » est retenu par fenêtre ; pas de raccourci pour « Faire confiance » ; tâches lancées sous PowerShell ;
  `Maj+F10` dans l'éditeur ouvre le menu contextuel ; les liens d'URL https masquent tout l'identifiant jusqu'au
  dernier `@` de la ligne.
- **Taille de `target/`** : `target/debug/build/absinthe` gardait une copie de la bibliothèque par empreinte (72 Go
  avant ton `cargo clean`) ; cause à chercher (phase 7 Task 4).
- Titres des actions de code en anglais (texte des serveurs).
- `workspace/applyEdit` envoyé par un serveur après une commande : appliqué par le cœur, pas annulable par Ctrl+Z.
- Les lignes « à juger » de `docs/checklists/phase2.md` (aperçu Slint au style natif, faux diagnostics de
  rust-analyzer dans `slint! { }`, configuration Rust lancée depuis la barre de titre sans recompilation).
- Survol `.json` / `.toml` absent (schémas non configurés) → Phase 7 Task 2.
- **Idée pour la phase 7** : marquer dans le graphe d'historique les branches qui ont une pull request ; la colonne du
  graphe garde la largeur maximale des couloirs (vide à droite du trait sur une portion linéaire).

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
