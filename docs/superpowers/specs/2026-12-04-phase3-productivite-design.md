# AbsintheIDE — Conception Phase 3 (productivité : Git, palette, recherche, projet, dépendances, terminal)

Date : 2026-12-04 · Références : `CAHIER_DES_CHARGES.md` §4.1, §6, §7, §11, §12, §15 · ADR 0002, 0005, 0006, 0007 ·
maquettes `docs/design/jet-01/screens/Git.png`, `Palette.png` (et `.light`)

> **Statut : rédigée par l'assistant pendant l'absence de l'auteur, à valider par l'auteur — les décisions marquées
> « choix de l'assistant » peuvent être changées.** Les autres découlent du cahier, des ADR, des règles de l'auteur ou
> d'une vérification faite sur cette machine (git 2.45.1 avec Git Credential Manager, `gh` 2.92 connecté, pnpm, npm,
> yarn, bun, uv, cargo, Git Bash présents ; ni pwsh 7, ni zsh, ni fish ; `CommandPalette` et `ShortcutRecorder` de
> cscl-ui lus dans `ui/node_modules/@coresys/cscl-ui/dist`).

## 1. Objectifs, non-objectifs, anti-objectifs

**Objectifs** (cahier §4.1, §6, §7, §11) : Git utilisable sans terminal (statut, indexation par fichier et par bloc,
commit, amend, branches, fusion, rebase, cherry-pick, revert, reset, historique en graphe, pull/push/fetch, remotes,
stash, worktrees, conflits, pull request GitHub) ; diff interactif et comparaison de deux fichiers quelconques ;
recherche et remplacement dans tout le projet ; palette `Ctrl+K` (commandes, fichiers, symboles, scripts, projets,
aller à la ligne) ; actions rapides contextuelles ; raccourcis personnalisables ; détection du projet (langages,
frameworks, gestionnaires, scripts, services, outils) et configurations d'exécution lancées dans un terminal visible ;
panneau Dépendances (versions, mises à jour, problèmes, ajout/mise à jour/suppression confirmés) ; autocomplétion du
terminal (demande de l'auteur : `pnpm ` propose les scripts du projet ; `cargo`, `git`, `docker`…).

**Non-objectifs** *(choix de l'assistant)* : rebase interactif, blame (annotations), gestion des sous-modules et de
Git LFS (affichés, pas pilotés), plusieurs dépôts dans un même projet (seul le dépôt qui contient la racine du projet
est géré), indexation ligne par ligne (par bloc seulement), forges autres que GitHub au-delà d'un lien « ouvrir dans le
navigateur », recherche sur disque distant (Phase 5 : les crates passent par le trait `Fs` et un lanceur remplaçable),
environnements de la palette (Phase 5), onglet Agents de la palette et « Rédiger le message avec un agent » (Phase 4),
Linux.

**Anti-objectifs** (échec même si « ça marche ») : un identifiant, un jeton ou une phrase secrète stocké, journalisé ou
transmis par l'IDE ; une invite d'authentification bloquée en arrière-plan ; une opération destructrice (perte de
modifications non validées, de commits non poussés, de fichiers non suivis) sans confirmation qui nomme ce qui sera
perdu ; un manifeste ou un lockfile modifié par l'IDE lui-même ou sans confirmation ; une commande lancée pour compléter
une saisie du terminal ; une touche du terminal interceptée pendant qu'un programme interactif tourne ; un `git status`
relancé en boucle (une rafale de fichiers = un seul statut) ; une recherche qui gèle l'interface ou qu'on ne peut pas
arrêter ; un élément visible sans fonction réelle (onglet Agents, Environnements) ; un raccourci qui demande AltGr sur
AZERTY.

## 2. Git : la commande `git`, pas une bibliothèque (crate `absinthe-git`)

**Décision *(choix de l'assistant)* : le crate `absinthe-git` pilote la commande `git` du système** (sorties stables
`--porcelain=v2 -z`, `log -z --format` à séparateurs NUL, `for-each-ref --format`), sans libgit2 ni gix.

| | `git` (retenu) | libgit2 (`git2`) | gitoxide (`gix`) |
|---|---|---|---|
| Hooks (`pre-commit`, husky, lint-staged) | oui | non | partiel |
| Signature GPG/SSH (`commit.gpgsign` : l'auteur signe ses commits) | oui, pinentry de l'utilisateur | à réimplémenter | non |
| Gestionnaires d'identifiants (GCM, osxkeychain), clés SSH, agent | oui | rappels à écrire, GCM non | partiel |
| Filtres (autocrlf, LFS, `.gitattributes`), `includeIf`, fsmonitor, sparse, worktrees | oui | partiel | partiel |
| push, merge, rebase, cherry-pick | oui | bas niveau | push et rebase absents |
| Coût | processus (~10–30 ms sous Windows), analyse de texte | lien C, build | gros arbre de dépendances |

C'est aussi le choix de VS Code et de JetBrains. Le coût d'un processus par appel est tenu par le regroupement des
rafraîchissements (§2.3) et mesuré (§10).

### 2.1 Trouver `git`

Ordre : chemin réglé dans « Réglages › Git » → `git` du `PATH` → **MinGit installé par l'IDE** dans
`<données>/modules/git` (Windows). Version minimale **2.40** (vérifiée au démarrage du crate ; plus ancienne → bandeau
avec la commande de mise à jour). Le `git` du système passe **avant** celui de l'IDE, à l'inverse des serveurs LSP :
c'est l'outil de l'utilisateur, sa configuration, ses identifiants et ses hooks doivent s'appliquer.

**Git absent** *(choix de l'assistant)* : le panneau Git affiche « Git n'est pas installé » et deux entrées :
« Installer Git pour AbsintheIDE » (Windows : MinGit officiel, version figée dans `servers/manifest.toml`, SHA-256
vérifié, ~30 Mo, téléchargé **après confirmation** dans `<données>/modules/git`, rien dans le système ; même mécanisme
que codelldb en Phase 2, visible dans l'onglet « Modules ») et « Installer Git sur le système » (commande exacte
`winget install --id Git.Git -e` / `xcode-select --install`, confirmation, terminal visible). Pas de MinGit dans
l'installateur : presque tous les développeurs ont déjà git, et l'installateur grossit déjà de ~55 Mo (Phase 2).
Sous macOS, `/usr/bin/git` est un leurre qui ouvre la boîte d'installation des outils Xcode : on teste
`xcode-select -p` avant de l'appeler.

### 2.2 Exécution

- Le dépôt est celui qui contient la racine du projet (`git rev-parse --show-toplevel --git-dir --git-common-dir`,
  worktrees compris : `.git` peut être un fichier qui pointe ailleurs).
- Chaque appel : `CREATE_NO_WINDOW`, Job Windows (le `job.rs` de la Phase 2 passe dans `absinthe-core`, réutilisé par
  lsp, dap, git, projet), `kill_on_drop`, annulable. Environnement : `GIT_TERMINAL_PROMPT=0`, `GIT_PAGER=cat`,
  `GCM_INTERACTIVE` laissé tel quel (GCM ouvre sa propre fenêtre), `LC_ALL`/`LANG` non touchés (les messages d'erreur
  restent dans la langue de l'utilisateur ; on n'analyse que les sorties porcelaine), `-c core.quotepath=false`,
  `-c color.ui=false`. Lectures avec `GIT_OPTIONAL_LOCKS=0` (pas de verrou `index.lock` pris par un simple statut
  pendant que l'utilisateur travaille dans un terminal).
- **File d'attente** : une seule opération d'écriture à la fois par dépôt (les lectures passent en parallèle). Un
  `index.lock` présent (autre processus) → erreur claire « Une autre opération Git est en cours », jamais de suppression
  automatique du verrou.
- Messages de commit passés par l'entrée standard (`commit -F -`), jamais d'éditeur ; `merge/rebase --continue` avec
  `-c core.editor=true` (message préparé gardé). Pas de délai maximal sur `commit` : un hook ou pinentry peuvent
  attendre l'utilisateur. Sortie complète de chaque opération (hooks compris) dans « Sortie › Git ».
- **Lanceur remplaçable** (trait `GitRunner`) : processus local aujourd'hui, SSH en Phase 5.

### 2.3 Statut et rafraîchissement

- `git status --porcelain=v2 -z --branch --untracked-files=all --ignore-submodules=dirty` (+ `--show-stash`) →
  branche, upstream, en avance / en retard, entrées (indexé / modifié / non suivi / conflit, renommages avec chemin
  d'origine), état du dépôt lu dans le dossier Git (`MERGE_HEAD`, `rebase-merge/`, `rebase-apply/`,
  `CHERRY_PICK_HEAD`, `REVERT_HEAD`, `BISECT_LOG`). Plus de **10 000 entrées** → liste tronquée et bandeau
  *(choix de l'assistant)*.
- Déclencheurs : `FsChanged` du projet (déjà regroupé par le `Debouncer` de la Phase 1) et changements dans le dossier
  Git. Le filtre `is_noise` de `watch.rs` ignore `.git` : il laisse désormais passer `HEAD`, `index`, `refs/**`,
  `packed-refs`, `MERGE_HEAD`, `rebase-*`, `*_HEAD` vers un événement interne `GitDirChanged` (le dossier Git d'un
  worktree, hors projet, est surveillé explicitement). Regroupement 300 ms ; **jamais deux statuts en vol** pour un
  dépôt (un statut demandé pendant un autre est fusionné et relancé une fois à la fin). Après chaque opération
  d'écriture, un statut est demandé.
- `CoreEvent::GitStatus { workspace, status }` diffusé à toutes les fenêtres du projet (le cœur détient le dernier
  statut ; une fenêtre qui s'ouvre le demande par `git_status`).
- Récupération automatique (`fetch`) périodique : **désactivée par défaut**, réglage « Récupérer toutes les n min »
  *(choix de l'assistant)*.

### 2.4 Identifiants (sécurité)

- **L'IDE ne voit, ne stocke ni ne transmet aucun identifiant.** Il compte sur le gestionnaire configuré par
  l'utilisateur : Git Credential Manager (Windows, présent ici), osxkeychain (macOS), agent SSH / trousseau macOS pour
  les clés. GCM ouvre sa propre fenêtre de connexion ; pinentry ouvre la sienne pour GPG.
- `GIT_TERMINAL_PROMPT=0` : aucun processus n'attend une saisie invisible. Si git a besoin d'un identifiant qu'aucun
  gestionnaire ne fournit (sortie reconnue : `terminal prompts disabled`, `could not read Username`,
  `Permission denied (publickey)`, `Host key verification failed`), l'opération échoue avec `AuthRequired` et le
  bandeau propose **« Réessayer dans un terminal »** : la même commande, affichée, tapée dans un terminal visible du
  cœur où l'utilisateur répond lui-même *(choix de l'assistant ; pas d'`askpass` en Phase 3)*. Même chose pour une
  empreinte d'hôte SSH inconnue (jamais acceptée automatiquement).
- `gh` (pull requests) garde sa propre connexion (`gh auth`, trousseau du système).

### 2.5 Écritures et confirmations

- Indexer / désindexer : chemins (`add`, `restore --staged`, `rm --cached` pour un nouveau fichier) ou **contenu d'un
  bloc** : l'interface calcule le nouveau contenu de l'index (contenu de l'index + le bloc), le cœur l'écrit avec
  `git hash-object -w --stdin --path <chemin>` (filtres et fins de ligne appliqués comme par `git add`) puis
  `git update-index --cacheinfo <mode>,<oid>,<chemin>` *(choix de l'assistant : comme VS Code, pas de `git apply`
  d'un correctif, qui échoue au moindre décalage)*.
- Contenus comparés : `git cat-file --filters <rév>:<chemin>` (filtres de sortie appliqués) pour que HEAD et l'index
  se comparent à la copie de travail sans faux diff de fins de ligne (dépôt `core.autocrlf=true`).
- **Rejeter un bloc** de la copie de travail = modification du document du cœur (annulable par `Ctrl+Z` dans la
  fenêtre qui l'a faite, comme les renommages de la Phase 2) ; rejeter un fichier suivi = `git restore` après
  confirmation qui nomme le fichier ; supprimer un fichier non suivi = **corbeille du système**
  (`Fs::remove_to_trash`, déjà là) après confirmation.
- Confirmation explicite nommant la perte : `reset --hard` (fichiers modifiés listés), abandon de toutes les
  modifications, suppression d'une branche non fusionnée (`branch -D`, nombre de commits perdus), `stash drop`,
  suppression d'un worktree avec des modifications, checkout en HEAD détaché, `push --force-with-lease` (jamais
  `--force` nu ; nombre de commits distants remplacés). Pas de confirmation pour ce qui se défait (commit, stage,
  checkout propre, création de branche).
- Pull : respecte `pull.rebase`/`pull.ff` de l'utilisateur ; branches divergentes sans réglage → choix « Fusionner »
  / « Rebaser » (une fois ou mémorisé dans la config du dépôt après confirmation). Push sans upstream → proposition
  `push -u <remote> <branche>`. Push refusé (non fast-forward) → message clair + « Pull puis push ».

### 2.6 Conflits

État du dépôt affiché en bandeau du panneau Git et de l'éditeur (« Fusion en cours : 3 conflits ») avec
**Continuer / Abandonner / Passer** (rebase). Résolution *(choix de l'assistant)* : dans l'éditeur normal, les
marqueurs `<<<<<<< ======= >>>>>>>` (et `|||||||` diff3) sont décorés et portent des boutons « Garder la nôtre /
la leur / les deux » qui modifient le document (annulable) ; une vue « Comparer les versions » montre « nôtre » et
« leur » côte à côte (`@codemirror/merge`, lecture seule). Fichier entier : « Prendre la nôtre / la leur »
(`checkout --ours/--theirs`). « Marquer comme résolu » = `git add` (refusé tant qu'il reste des marqueurs, avec
« Marquer quand même »). Pas de vue à trois volets : `@codemirror/merge` n'en a pas, et la résolution dans le
document garde LSP, annulation et collaboration multi-fenêtres.

### 2.7 Historique, forge

- `git log -z --format=%H%x00%P%x00%an%x00%ae%x00%at%x00%D%x00%s --topo-order` par pages de 500 (HEAD ou
  « Toutes les branches » = `--branches --remotes --tags`), historique d'un fichier (`--follow -- <chemin>`).
  Disposition du graphe (couloirs, couleurs, fusions) **calculée dans le cœur** (fonction pure testée), liste
  virtualisée dans l'interface. Détail d'un commit : `show --numstat -z` + diff par fichier dans la vue de diff.
- GitHub *(choix de l'assistant)* : par `gh` s'il est installé (`gh pr view --json number,isDraft,state,url,statusCheckRollup`
  pour la branche courante ; « Créer une pull request » = boîte de dialogue → `gh pr create --title … --body-file - --base … [--draft]`).
  `gh` absent → lien « Ouvrir dans le navigateur » (URL déduite du remote) et proposition d'installation (commande
  exacte, confirmation, terminal visible). `gh` n'est pas livré avec l'IDE. Autres forges : lien seulement.

## 3. Diff et comparaison (`@codemirror/merge`)

- Panneau `diff` (type de panneau du registre, détachable comme les autres) : gauche = révision (`HEAD`, index, un
  commit, ou un fichier), droite = index, copie de travail, commit ou fichier. Entête de la maquette : nom,
  `HEAD ↔ index`, `+6 −4`, « Côte à côte / Unifié » (`MergeView` / `unifiedMergeView`), bloc précédent / suivant,
  action principale (« Indexer » / « Retirer de l'index »). Barre de bloc : « Rejeter le bloc », « Indexer le bloc »
  (ou « Désindexer »).
- **Côté droit = copie de travail → éditable et lié au document du cœur** (même extension `coreCollab` qu'un onglet
  d'éditeur : la frappe y est vue par les autres fenêtres et par le LSP) *(choix de l'assistant)* ; autres côtés en
  lecture seule.
- Fichiers binaires (octet NUL dans les 8 premiers Kio, comme git) → « Fichier binaire : 12 Kio → 14 Kio ». Au-delà
  de 5 Mio ou 50 000 lignes → diff calculé avec `diffConfig.timeout` et avertissement.
- Marge de l'éditeur : repères ajouté / modifié / supprimé par rapport à l'index (comme JetBrains) ; clic → petite
  vue du bloc avec « Rejeter », « Indexer », « Ouvrir le diff ».
- « Comparer avec… » (explorateur, onglet, palette) : deux fichiers quelconques, le presse-papiers, une révision
  (`HEAD`, branche, commit).

## 4. Recherche dans le projet (crate `absinthe-search`)

- Moteur de ripgrep : `ignore` (parcours parallèle, `.gitignore`, `.ignore`, fichiers cachés exclus par défaut),
  `grep-searcher` + `grep-regex` (détection binaire par octet NUL, mémoire bornée). Options : regex, casse, mot entier,
  inclure / exclure (globs), fichiers ignorés inclus ou non.
- Les **documents ouverts et modifiés** sont cherchés dans le texte du cœur, pas sur le disque *(choix de l'assistant ;
  sinon la recherche contredit l'éditeur)*.
- Résultats en flux : `CoreEvent::SearchResults { search, files, done, truncated }` regroupés toutes les 50 ms ;
  plafonds 10 000 correspondances et 2 000 caractères par ligne affichée (réglables). Une nouvelle frappe annule la
  recherche précédente (`CancellationToken`) ; annulation en < 100 ms.
- **Remplacer** : aperçu par fichier (diff), cases à cocher par correspondance, puis application **par le cœur** avec
  le même chemin que les renommages LSP de la Phase 2 (`apply_workspace_edit` : documents ouverts modifiés comme une
  frappe, fichiers fermés ouverts, modifiés, enregistrés ; tout ou rien). Avant d'appliquer, chaque correspondance est
  revérifiée dans le texte courant ; un fichier qui a changé est écarté et signalé. Captures `$1` en mode regex.
- Panneau « Rechercher » (barre d'activité, `Ctrl+Maj+F`), maquette : liste par fichier, compteurs, clic → ouvre à la
  position.

## 5. Palette, registre de commandes, raccourcis, actions rapides

- **Registre de commandes (interface)** : `registerCommand({ id, title, category, shortcut?, when?, run })`. Une
  commande est déclarée une fois ; palette, menus et actions rapides la lisent. Les combinaisons restent dans `BINDINGS`
  (`ui/src/workbench/keymap.ts`), source unique des raccourcis (infobulles, menus, Réglages).
- **Palette** (`Ctrl+K`, cahier ; `Ctrl+P` l'ouvre sur l'onglet Fichiers *(choix de l'assistant)* ; champ
  « Rechercher ou lancer une commande » de la barre de titre de la maquette = entrée visible). Maquette `Palette.png` :
  onglets **Tout · Fichiers · Commandes · Scripts · Symboles · Projets** (Agents en Phase 4 : absent d'ici là),
  groupes « Scripts et tâches », « Commandes » (raccourci en touches), « Fichiers » (lettres trouvées surlignées,
  dossier à droite), étiquette du projet et `Esc` à droite du champ, pied « ↑ ↓ naviguer · ↵ exécuter · Tab actions »
  et préfixes `>` commandes, `@` symboles, `:` ligne (`#` agents en Phase 4). `Tab` sur un élément ouvre ses actions
  secondaires (fichier : ouvrir à côté, révéler, copier le chemin, comparer ; script : exécuter, déboguer, ouvrir dans
  un terminal).
- `CommandPalette` de cscl-ui n'a ni onglets, ni pied, ni surlignage : **composant local** `ui/src/palette/Palette.tsx`
  construit sur les primitives cscl-ui (fenêtre modale, `Kbd`, `Badge`), candidat à une évolution de cscl-ui en
  Phase 7 *(choix de l'assistant, comme `Segmented.tsx`)*.
- **Fichiers** : index de tous les chemins du projet (`ignore`) tenu par le cœur, mis à jour par `FsChanged` ;
  correspondance floue `nucleo-matcher` **dans le cœur** (100 000 chemins n'ont pas à traverser l'IPC à chaque frappe) ;
  la commande renvoie les 50 meilleurs avec les positions à surligner. Commandes, scripts et projets récents (quelques
  centaines) sont filtrés dans l'interface par le même algorithme (port TS de quelques lignes testé contre le cœur sur
  les mêmes cas).
- **Symboles** : `workspace/symbol` envoyé par le cœur aux serveurs LSP en cours du projet (requête émise par le
  cœur, réponses fusionnées) ; sans serveur, symboles du document courant (`documentSymbol`).
- **Raccourcis personnalisables** : `<config>/keybindings.json` (`{ "id": "combinaison" }`, combinaison vide =
  désactivé) par-dessus `BINDINGS` ; onglet « Raccourcis » des Réglages : liste, `ShortcutRecorder` de cscl-ui,
  recherche, conflits signalés (même portée, même combinaison), « Rétablir ». L'enregistreur note `code` quand la
  touche demande AltGr et refuse `Ctrl+Alt+…` sous Windows (= AltGr) avec une explication.
- **Actions rapides** (`Alt+Entrée`, déjà les actions de code LSP) : la même liste reçoit les commandes du registre
  dont `when` correspond au contexte (`{ file, language, selection, diagnostics, gitHunk, project }`) : ex. sur une
  ligne de dépendance de `Cargo.toml`/`package.json` « Mettre à jour vers x.y » ; sur un bloc modifié « Rejeter le
  bloc », « Indexer le bloc » ; sur un script de `package.json` « Exécuter » ; sur un marqueur de conflit « Garder la
  nôtre / la leur ».

## 6. Projet : détection, tâches, dépendances (crate `absinthe-project`)

- **Détection** : détecteurs indépendants qui **lisent** des fichiers par le trait `Fs`, n'exécutent rien :
  Cargo (workspace, membres, cibles `bin`/`example`/`test`/`bench`), Tauri (`tauri.conf.json`, version, `devUrl`),
  Slint, Node (`package.json`, `packageManager`, lockfiles), Next.js, React, Vite, Tailwind, Python (`pyproject.toml`,
  uv), Docker Compose (services), `.env.example`. Résultat `ProjectProfile` diffusé (`CoreEvent::ProjectProfile`) et
  recalculé quand un manifeste change. `next_routes.rs` (Phase 2) déménage ici. Plusieurs lockfiles d'écosystème
  (`package-lock.json` + `pnpm-lock.yaml`) → avertissement, aucun choix silencieux.
- Maquette : bloc « Projet détecté » en bas de l'explorateur (pastilles `Rust 1.91`, `Tauri 2`, `React · Vite`,
  `pnpm` ; clic → détail et outils recommandés manquants avec leur commande d'installation, confirmation, terminal
  visible).
- **Tâches** : scripts détectés (`package.json` scripts, `cargo run/test/bench` par cible, `tauri dev/build`,
  `uv run`) + configurations enregistrées dans `.absinthe/run.toml` (nom, commande, dossier, variables). **Toute tâche
  s'exécute dans un terminal visible** (PTY du cœur), commande affichée avant (infobulle, palette). Une commande de
  `.absinthe/run.toml` que l'IDE n'a pas écrite sur cette machine (dépôt cloné) demande une confirmation au premier
  lancement, mémorisée par empreinte *(choix de l'assistant ; la Phase 2 avait refusé un `languages.toml` par projet
  pour la même raison)*. Barre de titre (maquette) : sélecteur de configuration « tauri dev », ▶ Exécuter, insecte
  Déboguer (configurations de `launch.toml`, Phase 2), ■ Arrêter ; barre d'état « tauri dev · :1420 » : adresse
  `http://localhost:NNNN` relevée dans la sortie de la tâche (clic → navigateur).
- **Dépendances** (panneau, par gestionnaire) — tout **à la demande** (bouton « Vérifier les mises à jour » ;
  ouverture du panneau), jamais au chargement du projet, car il faut le réseau *(choix de l'assistant)* :
  - Cargo : `cargo metadata --format-version 1 --no-deps --locked --offline` (héritage `workspace = true`, renommages,
    cibles) + `Cargo.lock` lu (versions résolues) ; dernière version par l'index « sparse » de crates.io
    (`https://index.crates.io/…`, `reqwest` déjà dans l'arbre via Tauri, versions retirées et préversions écartées,
    `semver`) ; `cargo audit --json` si installé.
  - npm/pnpm/yarn/bun : `<pm> outdated --json` (formats propres à chacun, fixtures réelles), `npm audit --json` /
    `pnpm audit --json` à la demande ; gestionnaire choisi par `packageManager` puis lockfile.
  - uv/pip : `uv pip list --outdated --format json` (environnement du projet).
  - Ajouter / mettre à jour / supprimer → **commande du gestionnaire affichée puis exécutée après confirmation dans un
    terminal visible** (`cargo add serde@1.0.210`, `pnpm add -D vitest`, `uv add httpx`…). L'IDE n'écrit jamais
    lui-même un manifeste ou un lockfile ; le panneau se recharge quand le lockfile change.
  - Gestionnaire absent → bandeau avec la commande d'installation (`corepack enable pnpm` avec le Node livré, rustup,
    uv), confirmation, terminal visible.

## 7. Autocomplétion du terminal

Demande de l'auteur (2026-12-02), avec la règle : **jamais exécuter les « générateurs » des spécifications Fig.**

- **Intégration shell** : un script injecté au lancement émet les séquences OSC 133 (`A` invite, `B` début de saisie,
  `C` exécution, `D;code` fin) et 633 `E` (ligne exécutée). Injection **sans modifier aucun fichier de l'utilisateur** :
  - Windows PowerShell 5.1 / pwsh 7 : `-NoLogo -NoExit -EncodedCommand <script>` (un `. script.ps1` serait refusé par
    la stratégie d'exécution `Restricted` par défaut de Windows) ; le script enveloppe la fonction `prompt` existante
    (oh-my-posh, starship) et un gestionnaire PSReadLine `Enter` ;
  - bash (Git Bash vérifiable ici, bash de macOS) : `--init-file` qui lit d'abord `~/.bashrc` ;
  - zsh : `ZDOTDIR` temporaire dont le `.zshrc` restaure `ZDOTDIR` et lit celui de l'utilisateur, puis ajoute
    `precmd`/`preexec` ;
  - fish : `--init-command 'source …'`.
  Shell non reconnu ou réglage « Intégration du shell » désactivé → terminal normal, sans suggestions.
- **État dans le cœur** : le lecteur du PTY (déjà dans le cœur, ADR 0005) passe les octets à un analyseur
  `ShellState` (`Unknown | Prompt | Input | Running`), qui suit aussi l'écran alternatif (`ESC[?1049h`, `vim`,
  `htop` → `Running`). Transitions → `CoreEvent::TerminalShell { term, state }`. L'état survit au déplacement du
  terminal entre fenêtres.
- **Ligne saisie** : lue par la vue dans le tampon xterm, du repère posé à `B` jusqu'au curseur (le cœur n'émule pas
  l'écran ; xterm le fait déjà). Le texte affiché après le curseur (prédictions grisées de PSReadLine) est ignoré.
- **Moteur** (`absinthe_project::complete`, Rust pur, **sans aucune API de processus** : il ne peut rien lancer) :
  analyse la ligne (guillemets, échappements PowerShell / POSIX), trouve la spécification de la commande, propose
  sous-commandes, options, arguments. Sources : spécifications Fig converties, `ProjectProfile` (scripts → `pnpm `,
  `npm run `, `yarn `, `bun run ` ; membres et cibles Cargo → `cargo -p`, `--bin`, `--example`), branches et remotes
  (dernier statut du crate Git, déjà en mémoire), chemins (trait `Fs`, guillemets si espaces), historique des commandes
  du projet (mémoire seulement, 500 lignes, jamais écrit sur disque : il peut contenir des secrets *(choix de
  l'assistant)*). Point d'extension `CompletionSource` (Docker en Phase 5).
- **Spécifications Fig** (`@withfig/autocomplete`, MIT) *(choix de l'assistant)* : converties en JSON par
  `scripts/fig-specs.mjs` (version figée), qui retire toute fonction ; les `generators` deviennent des marqueurs
  (`template: filepaths|folders|history` → sources du cœur ; générateurs connus `git` branches, `npm` scripts… → table
  de correspondance vers les sources ; le reste est ignoré). JSON versionné dans le dépôt, embarqué (`include_str!`)
  et analysé au premier usage de la commande. Jeu initial : cargo, rustup, rustc, git, gh, npm, npx, pnpm, yarn, bun,
  node, uv, pip, python, docker, docker-compose, next, vite, tauri (si présente), ls/cd/cat (chemins).
- **Interface** : menu au-dessus (ou au-dessous) du curseur du terminal, même rendu que la complétion de l'éditeur
  (icône par type, détail à droite), ouverture automatique après un espace ou un `-` en état `Input`, ou à la demande
  `Ctrl+Espace` (masque le `MenuComplete` de PSReadLine seulement quand l'intégration est active) ; `↑ ↓`, `Tab` /
  `Entrée` acceptent, `Échap` ferme ; une touche n'est interceptée que menu ouvert. Accepter = écrire dans le PTY le
  reste du mot (ou des effacements `DEL` puis le mot quand il ne prolonge pas la saisie). Entrée visible : menu du
  terminal (« Suggestions » cochable, « Afficher les suggestions » avec son raccourci) ; raccourcis dans `BINDINGS`.

## 8. Flux cœur ↔ interface

| Domaine | Commandes Tauri (toutes `async`) | Événements cœur |
|---|---|---|
| Git | `git_status`, `git_log`, `git_show`, `git_file_at`, `git_op(op)` (énumération des écritures), `git_stage_content`, `git_branches`, `git_remotes`, `git_stashes`, `git_worktrees`, `git_pr` | `GitStatus`, `GitOp { id, state }`, `GitLog` (« Sortie › Git ») |
| Recherche | `search_start(query) -> id`, `search_cancel(id)`, `search_replace(plan)` | `SearchResults` |
| Palette | `palette_files(query, limit)`, `lsp_workspace_symbols(query)`, `recent_projects` (existe) | `FsChanged` (index) |
| Projet | `project_profile`, `task_run(id)`, `task_stop`, `run_config_save` | `ProjectProfile`, `TaskState { url }` |
| Dépendances | `deps_list(manager)`, `deps_check_updates`, `deps_command(action) -> String` (commande affichée), `deps_run(action)` | `DepsUpdated` |
| Terminal | `term_complete(term, line, cursor)` | `TerminalShell` |

Toute ressource longue (opération Git, recherche, tâche, vérification de dépendances) appartient au cœur et survit à
la fenêtre qui l'a lancée (ADR 0002). Aucun verrou `Core` tenu pendant un `await`.

## 9. Interface (règles de l'auteur)

- Chaque action a une entrée visible (bouton, menu, panneau) et son raccourci dans l'infobulle et dans « Réglages »
  (`BINDINGS` source unique) ; menus contextuels cscl-ui partout (raccourcis rendus en touches via `shortcut`), menu
  natif bloqué (Phase 2, Task 5c). Interface en français ; jamais « CoreSys » dans l'interface.
- Raccourcis proposés, sûrs sur AZERTY : palette `Ctrl+K` (`Cmd+K`), fichiers `Ctrl+P`, commandes `Ctrl+Maj+P`,
  aller à la ligne `Ctrl+G`, rechercher dans le projet `Ctrl+Maj+F`, panneau Git `Ctrl+Maj+G`, valider le commit
  `Ctrl+Entrée` (champ de message), bloc suivant / précédent `F7` / `Maj+F7` (diff), suggestions du terminal
  `Ctrl+Espace`, exécuter la configuration `Maj+F10`, arrêter `Ctrl+F2` *(choix de l'assistant, conventions JetBrains)*.
- **Fidélité jet-01** (`Git.png`, `Palette.png`, clair et sombre) : panneau Git à gauche (branche + remote, Pull, Push
  avec compteur, Stash ; message du commit ; « Commit (n fichiers) » / « Commit et push » ; Indexés / Modifiés avec
  « Tout retirer » / « Tout indexer », icône de langage, dossier grisé, lettre d'état colorée ; Stash ; Worktrees),
  diff au centre, Historique à droite (graphe coloré, pastilles `HEAD` / branches, auteur · date · hash court,
  « Toutes les branches », carte « Pull request » en bas), barre d'état (branche, `↑1 ↓0`, tâche et port), pastille
  de compteur sur l'icône Git de la barre d'activité. Méthode : `HANDOFF.md` (« Fidélité au design »), captures
  1440×900 comparées.
- Éléments de maquette d'autres phases (« Rédiger le message avec un agent », badge « CLAUDE CODE » d'un worktree,
  « Changement proposé par Claude Code », onglet Agents, Environnements) : **absents** jusqu'à leur phase (cahier §15).

## 10. Budgets de performance *(proposés par l'assistant, mesurés en fin de phase)*

| Mesure | Budget |
|---|---|
| Palette : appui sur `Ctrl+K` → affichée | < 50 ms |
| Palette : frappe → fichiers filtrés (100 000 chemins, IPC comprise) | < 30 ms p95 |
| Recherche : premiers résultats (dépôt AbsintheIDE) / annulation | < 300 ms / < 100 ms |
| Recherche littérale complète, dépôt synthétique de 100 000 fichiers | < 3 s, interface à 60 i/s |
| `git status` (AbsintheIDE / 100 000 fichiers) | < 150 ms / < 1,5 s ; un seul en vol |
| Historique : première page (500 commits) affichée | < 300 ms ; défilement sans saut d'image |
| Diff d'un fichier de 10 000 lignes | < 100 ms |
| Terminal : frappe → menu de suggestions | < 50 ms p95 |
| Mémoire au repos ajoutée par la phase (index de fichiers de 100 000 chemins compris) | < 30 Mo |

Le dépôt de 100 000 fichiers est **généré par un script** (aucun gros clone obligatoire) ; un vrai gros dépôt
(`rust-lang/rust`) reste une mesure facultative de l'auteur.

## 11. Ce qui est vérifiable sur cette machine (Windows)

- Git 2.45.1 + Git Credential Manager : statut, indexation par bloc, commit **signé GPG** (pinentry de l'auteur :
  commits de test dans des dépôts temporaires **sans** signature, `-c commit.gpgsign=false` dans les tests seulement),
  branches, fusion avec conflit, rebase, stash, worktree, tous dans des dépôts temporaires. Push / pull contre un dépôt
  nu local (`file://`) ; authentification réelle non testée automatiquement (jamais sur les remotes de l'auteur).
- `gh` connecté : lecture seule (`gh pr view` sur ce dépôt) ; **aucune création de pull request** pendant les
  vérifications.
- PowerShell 5.1 et Git Bash : intégration shell et suggestions ; zsh, fish et pwsh 7 → liste de vérification de
  l'auteur (`docs/checklists/phase3.md`), macOS aussi.
- pnpm, npm, yarn, bun, uv, cargo : sorties JSON réelles capturées en fixtures dans des projets temporaires du
  scratchpad (aucune installation globale).
- MinGit : téléchargement et empreinte vérifiés dans un dossier de données de test (pas dans le `PATH`).

## 12. Confiance par projet (décision de l'auteur, 2026-12-04)

L'auteur a répondu « oui » à la question ouverte de la phase 2 (§13 de sa conception) : ouvrir un dépôt cloné ne doit
plus exécuter son code sans décision. Le modèle suit celui de VS Code (« mode restreint ») ; les détails ci-dessous
sont des *choix de l'assistant*.

- **Deux états par projet** : *de confiance* ou *restreint*. Mémorisé dans `<données>/trusted-projects.json` ; une
  entrée peut couvrir un dossier parent, « Faire confiance à tous les projets de `D:\DEV` ». Jamais dans le dépôt. Un
  dossier est de confiance seulement si **son chemin tel qu'écrit et son chemin canonique** (liens et jonctions
  résolus) sont tous deux couverts : un lien d'un projet restreint vers un dossier de confiance ne l'est pas. Les
  processus d'un projet tournent dans son dossier canonique. Entrées résolues une fois (chargement, ajout) : un contrôle
  ne lit le disque que pour le dossier demandé. Migration marquée par `<données>/trust-migrated`, écrit avant.
- **Ce que le mode restreint coupe** (tout ce qui lance du code du projet) :
  - vtsls utilise le TypeScript livré (`autoUseWorkspaceTsdk = false`), pas `node_modules/typescript` ;
  - « Formater » n'utilise pas le Prettier du projet (formateur du serveur seulement) ;
  - les serveurs ESLint et Tailwind ne démarrent pas (ils chargent des configurations JS) ;
  - rust-analyzer ne démarre pas (révisé le 2026-12-05) : même sans scripts de build ni macros, son `cargo metadata` et
    ses sondes `rustc` suivent le `.cargo/config.toml` (`rustc-wrapper`, `build.rustc`) et le `rust-toolchain.toml` du
    projet, constaté dans l'app ; le bandeau dit que l'aide Rust attend la confiance. slint-lsp démarre (il n'appelle
    ni Cargo ni rustc) ;
  - tâches, scripts, `run.toml`, `launch.toml`, débogage et builds Cargo : boutons présents mais désactivés, infobulle
    « Faire confiance au projet pour exécuter » ;
  - Git : désactivé, comme dans VS Code (révisé le 2026-12-05) — aucun état, historique ni écriture lancé par l'IDE, pas
    de couleurs Git dans l'explorateur ; le panneau dit « Git est désactivé en mode restreint » avec « Faire confiance ».
    La configuration d'un dépôt (`.git/config` : filtres, gpg, ssh, crochets, assistants d'identifiants) ne se
    neutralise pas clé par clé. Git tapé dans le terminal reste celui de l'utilisateur. Les lectures d'un projet de
    confiance gardent `core.fsmonitor=false` ;
  - dépendances : listage, vérification, commandes et exécution refusés (révisé le 2026-12-05) — un gestionnaire suit
    la configuration du projet et une installation lance ses scripts ; boutons du panneau inertes avec l'infobulle ;
    « Installer » d'un outil recommandé aussi.
- **Ce qui reste permis** : lecture, édition, recherche, palette, comparaison de fichiers, terminal (l'utilisateur tape
  lui-même ses commandes).
- **À l'ouverture d'un projet inconnu** : bandeau « Ce projet peut exécuter du code dès son ouverture (serveurs de
  langage, scripts de build, tâches). Il est ouvert en mode restreint. » avec **Faire confiance**, **Faire confiance au
  dossier parent** (pas proposé quand ce parent est une racine de lecteur ou de partage, le dossier de l'utilisateur ou
  un dossier au-dessus, les téléchargements) et **Rester en mode restreint**. Accorder la confiance redémarre les
  serveurs concernés, sans recharger la fenêtre.
- **Entrées visibles** : badge « Mode restreint » dans la barre d'état (clic → même choix), commande de palette
  « Faire confiance au projet » / « Retirer la confiance », liste éditable dans « Réglages › Sécurité ».
- **Projets créés par l'IDE** : de confiance d'office. **Migration** : les projets déjà dans la liste des projets
  récents au premier lancement de cette version sont de confiance (l'auteur les a déjà ouverts sans restriction).
- **Les autorisations par empreinte restent** (`launch.toml`, `run.toml`, et plus tard configuration d'agent et MCP en
  phase 4, Compose en phase 5) : elles protègent contre un fichier qui change après la confiance (un `git pull`).
