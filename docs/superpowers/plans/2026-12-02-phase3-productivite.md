# Phase 3 — Productivité (Git, palette, recherche, projet, dépendances, terminal) : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Révisé le 2026-12-04 par l'assistant pendant l'absence de l'auteur** (règle de révision, `README.md`). Conception :
> `docs/superpowers/specs/2026-12-04-phase3-productivite-design.md` (à valider par l'auteur). Les décisions marquées
> *(choix de l'assistant)* sont à confirmer. Découpage d'exécution proposé : 3a = Tasks 1–5 (Git), 3b = Tasks 6–9
> (projet et tâches, recherche, palette, raccourcis et actions rapides), 3c = Tasks 10–12 (dépendances, intégration
> shell, autocomplétion du terminal), 3d = Task 13 (mesures).

**Goal:** Faire de l'IDE l'outil du quotidien sans terminal : Git complet, diff interactif et comparaison de fichiers, recherche et remplacement dans le projet, palette `Ctrl/Cmd+K`, actions rapides contextuelles, raccourcis personnalisables, détection du projet et tâches, dépendances, autocomplétion dans le terminal.

**Architecture:** Trois nouveaux crates sans Tauri, détenus par le cœur (ADR 0002) : `absinthe-git` pilote **la commande `git`** (porcelaine v2 `-z`, `log -z`, file d'attente d'écriture par dépôt, aucun identifiant manipulé : gestionnaire de l'utilisateur, `GIT_TERMINAL_PROMPT=0`, repli « Réessayer dans un terminal ») ; `absinthe-search` (moteur de ripgrep : `ignore`, `grep-searcher`, `grep-regex`, résultats en flux, annulables) ; `absinthe-project` (détecteurs qui lisent sans exécuter, tâches, dépendances, moteur de complétion du terminal sans API de processus). L'interface ne fait qu'afficher : panneaux Git, Diff (`@codemirror/merge`, côté copie de travail lié au document du cœur), Historique, Rechercher, Dépendances ; palette locale sur primitives cscl-ui alimentée par un registre de commandes et par l'index de fichiers du cœur (`nucleo-matcher`). Toute commande qui modifie le projet ou le système est affichée, confirmée et exécutée dans un terminal visible.

**Tech Stack:** git ≥ 2.40 (système, sinon MinGit installé par l'IDE sous Windows) · `gh` (facultatif) · `ignore`, `grep-searcher`, `grep-regex`, `grep-matcher` · `nucleo-matcher` · `tokio-util` (`CancellationToken`, déjà dans l'arbre) · `reqwest` et `semver` (déjà dans l'arbre via Tauri) · `toml`, `serde_json` · `@codemirror/merge` · cscl-ui (`ShortcutRecorder`, `Kbd`, `Badge`, menus) · séquences OSC 133/633 · spécifications Fig (`@withfig/autocomplete`, MIT, converties en JSON) · `cargo metadata`, index « sparse » de crates.io, `npm/pnpm/yarn/bun outdated --json`, `uv pip list --outdated`.

**Spec:** cahier §4.1 (recherche, comparaison), §6, §7, §11, §12 ; `docs/superpowers/specs/2026-12-04-phase3-productivite-design.md`.

## Global Constraints

- **Identifiants** : l'IDE n'en lit, n'en stocke, n'en journalise aucun (conception §2.4). `GIT_TERMINAL_PROMPT=0` sur chaque appel ; authentification manquante → `GitError::AuthRequired` → « Réessayer dans un terminal » (commande affichée, terminal visible). Empreinte d'hôte SSH jamais acceptée automatiquement.
- **Confirmations** : opérations Git destructrices (`reset --hard`, abandon de modifications, `branch -D` non fusionnée, `stash drop`, worktree modifié supprimé, HEAD détaché, `push --force-with-lease` ; jamais `--force` nu) → confirmation qui nomme ce qui sera perdu ; fichier non suivi supprimé → corbeille (`Fs::remove_to_trash`). Manifestes et lockfiles jamais écrits par l'IDE : commande du gestionnaire affichée, confirmée, exécutée dans un terminal visible (cahier §7). Toute tâche du projet tourne dans un terminal visible ; commande de `.absinthe/run.toml` non écrite par l'IDE sur cette machine → confirmation au premier lancement (empreinte mémorisée).
- **Autocomplétion du terminal** (règle de l'auteur) : **ne jamais exécuter les « générateurs » des spécifications Fig** ; le moteur n'a aucune API de processus ; aucune touche interceptée hors état `Input` ni menu fermé.
- Processus externes (git, gh, cargo, gestionnaires) : `CREATE_NO_WINDOW`, Job Windows (`absinthe_core::process`, déplacé depuis `absinthe-lsp` en Task 1), `kill_on_drop`, annulables ; jamais de verrou `Core` tenu pendant un `await` ; commandes Tauri `async`.
- Git : une seule écriture à la fois par dépôt ; lectures avec `GIT_OPTIONAL_LOCKS=0` ; jamais deux `git status` en vol pour un dépôt ; `index.lock` étranger → erreur claire, jamais supprimé.
- Réseau seulement à la demande (fetch, pull, push, vérification des mises à jour de dépendances, état de pull request) ; récupération automatique désactivée par défaut.
- Budgets (conception §10, *proposés par l'assistant*) : palette affichée < 50 ms, filtrage de 100 000 fichiers < 30 ms p95 ; recherche : premiers résultats < 300 ms, annulation < 100 ms ; `git status` < 150 ms (AbsintheIDE) ; suggestions du terminal < 50 ms p95 ; mémoire ajoutée au repos < 30 Mo.
- **Interface** : chaque action a une entrée visible et son raccourci dans l'infobulle et dans « Réglages » (`BINDINGS` de `ui/src/workbench/keymap.ts` reste la source unique des combinaisons par défaut ; la Task 9 y ajoute les surcharges utilisateur) ; menus contextuels cscl-ui sur chaque liste et vue nouvelle (raccourcis rendus en touches via `shortcut`), menu natif bloqué ; raccourcis sûrs sur AZERTY (ni `Ctrl+.`, ni `Ctrl+Alt+…`, `code` quand le caractère demande AltGr). Raccourcis : palette `Ctrl+K`, fichiers `Ctrl+P`, commandes `Ctrl+Maj+P`, ligne `Ctrl+G` (remplace « occurrence suivante » de CodeMirror, qui reste sur `F3`), recherche projet `Ctrl+Maj+F`, Git `Ctrl+Maj+G` (« occurrence précédente » reste sur `Maj+F3`), commit `Ctrl+Entrée`, bloc suivant / précédent `F7` / `Maj+F7`, exécuter `Maj+F10`, arrêter `Ctrl+F2`, suggestions du terminal `Ctrl+Espace`. Français ; jamais « CoreSys » dans l'interface.
- **Fidélité jet-01** : `docs/design/jet-01/screens/Git.png`, `Palette.png` (et `.light`), méthode de `HANDOFF.md` (captures 1440×900 comparées, chaque écart corrigé). Les éléments de la maquette qui relèvent d'autres phases (agent, environnements) restent absents.
- Tests Git sur dépôts temporaires créés par le test (`tempfile`), avec `-c commit.gpgsign=false -c user.name=… -c user.email=…` passés par le test seulement ; jamais d'opération sur les remotes de l'auteur ni de pull request créée.
- Hors phase (conception §1) : rebase interactif, blame, pilotage des sous-modules et de LFS, plusieurs dépôts par projet, indexation ligne par ligne, forges autres que GitHub, agents (Phase 4), environnements et Docker (Phase 5), Linux.

## Review Focus

1. **Dépôt en plein rebase / merge avec conflits** à l'ouverture → état affiché, « Continuer / Abandonner / Passer ». → test `git::status_detects_rebase_in_progress` (Task 1), `git::merge_conflict_then_abort` (Task 2).
2. **Noms de fichiers avec espaces, accents, retours à la ligne** → statut et diff corrects. → test `git::porcelain_v2_parses_unicode_and_newline_paths` (Task 1).
3. **Dépôt `core.autocrlf=true`** → aucun faux diff de fins de ligne ; un bloc indexé garde les octets attendus. → tests `git::file_at_applies_eol_filters` (Task 1), `git::stage_content_applies_clean_filter` (Task 2).
4. **Push refusé ou authentification demandée** → message clair, aucune invite bloquée en arrière-plan. → tests `git::push_rejected_is_reported`, `git::auth_prompt_fails_fast_with_auth_required` (Task 2).
5. **Rafale de modifications** (`git checkout` de 1 000 fichiers, build) → un seul `git status` en vol, un dernier après la rafale. → test `refresh::burst_runs_one_status_then_one_more` (Task 3).
6. **Recherche dans un dépôt énorme ou avec binaires** → binaires ignorés, annulation immédiate ; remplacement refusé sur un fichier modifié depuis la recherche. → tests `search::skips_binary_and_cancels`, `search::replace_skips_changed_file` (Task 7).
7. **Projet avec plusieurs lockfiles** (package-lock + pnpm-lock) → signalé, aucun choix silencieux. → test `detect::conflicting_lockfiles_reported` (Task 6).
8. **Commande de tâche venue d'un dépôt cloné** → confirmation au premier lancement. → test `tasks::untrusted_run_config_needs_confirmation` (Task 6).
9. **Raccourci personnalisé en conflit ou demandant AltGr** → conflit signalé, `Ctrl+Alt` refusé sous Windows. → test TS `keybindings::conflicts_and_altgr_are_reported` (Task 9).
10. **Programme plein écran ou interactif dans le terminal** (`vim`, invite `y/n`, mot de passe) → aucune suggestion, aucune touche interceptée. → tests `shell::alternate_screen_means_running` (Task 11), `term_complete::no_suggestions_outside_prompt` (Task 12).
11. **Générateur Fig qui exécute une commande** → jamais exécuté. → test `term_complete::script_generators_are_never_run` (Task 12).
12. **Dépendances lues sans toucher au lockfile** → `Cargo.lock` identique octet pour octet après lecture. → test `deps::cargo_listing_leaves_lockfile_untouched` (Task 10).

---

### Task 1: Git, lecture (crate `absinthe-git`) — 3a

**Files:**
- Create: `crates/git/{Cargo.toml,src/lib.rs,src/runner.rs,src/locate.rs,src/repo.rs,src/status.rs,src/log.rs,src/graph.rs,src/refs.rs}`, `crates/git/tests/{common/mod.rs,read.rs}`, `crates/core/src/process.rs`
- Modify: `Cargo.toml` (membre `crates/git`), `crates/lsp/src/{job.rs → supprimé, process.rs, lib.rs}`, `crates/dap/src/*` et `src-tauri/src/{cargo.rs,lsp.rs}` (imports du Job depuis `absinthe_core::process`), `crates/core/{Cargo.toml,src/lib.rs}` (`windows-sys` sous `cfg(windows)`)

**Interfaces:**
- `absinthe_core::process` : `KillOnClose` (ex-`absinthe_lsp::job`), `fn command(program: &Path) -> tokio::process::Command` (`CREATE_NO_WINDOW`, `kill_on_drop`), `fn hold(child: &Child) -> Option<KillOnClose>`. `absinthe_lsp` réexporte pour ne rien casser.
- `runner` :
```rust
pub struct GitOutput { pub status: i32, pub stdout: Vec<u8>, pub stderr: String }
pub trait GitRunner: Send + Sync {   // processus local ; SSH en Phase 5
    fn run(&self, cwd: &Path, args: &[OsString], stdin: Option<Vec<u8>>, read_only: bool, cancel: CancellationToken)
        -> BoxFuture<'static, io::Result<GitOutput>>;
}
pub struct LocalGit { pub program: PathBuf }   // env : GIT_TERMINAL_PROMPT=0, GIT_PAGER=cat, GIT_OPTIONAL_LOCKS=0 si read_only ; -c core.quotepath=false -c color.ui=false
```
- `locate` : `find_git(user: Option<&Path>, modules_dir: &Path) -> Result<Located { program, version, source: User|System|Module }, GitMissing>` ; `parse_version("git version 2.45.1.windows.1") -> (2,45,1)` ; `MIN_VERSION = (2,40,0)` ; macOS : `xcode-select -p` testé avant `/usr/bin/git`.
- `repo` : `Repo::discover(runner, path) -> Result<Option<Repo>, GitError>` (`rev-parse --show-toplevel --git-dir --git-common-dir --absolute-git-dir`) ; `Repo { root, git_dir, common_dir }`.
- `GitError = NotARepo | Missing | Locked | AuthRequired { command } | Rejected { reason } | Conflict | Failed { command, stderr, code } | Cancelled` (`#[serde(tag = "kind")]`).
- `status` : `parse_porcelain_v2(bytes, git_dir) -> Status` ; `Status { branch: Option<String>, oid, upstream: Option<String>, ahead, behind, state: RepoState, entries: Vec<Entry>, stash_count, truncated }`, `RepoState = Clean | Merging | Rebasing { step, total } | CherryPicking | Reverting | Bisecting`, `Entry { path, orig_path: Option<String>, index: Change, worktree: Change, conflict: Option<ConflictKind>, submodule: bool }`, `Change = None|Added|Modified|Deleted|Renamed|Copied|TypeChanged|Untracked`. `Repo::status()` : `status --porcelain=v2 -z --branch --show-stash --untracked-files=all --ignore-submodules=dirty`, 10 000 entrées au plus.
- `log` : `Repo::log(LogQuery { all: bool, path: Option<String>, skip, limit }) -> Vec<Commit>` (`log -z --topo-order --format=%H%x00%P%x00%an%x00%ae%x00%at%x00%D%x00%s`, `--follow` si `path`) ; `Commit { oid, parents, author, email, time, refs: Vec<RefLabel>, subject }` ; `Repo::show(oid) -> CommitDetail { body, files: Vec<FileStat { path, orig_path, added, removed, binary }> }` (`show -z --numstat --format=…`).
- `graph` : `layout(commits: &[Commit]) -> Vec<GraphRow { lane, color, edges: Vec<Edge { from_lane, to_lane, kind: Straight|Merge|Branch }> }>` (fonction pure, couloirs réutilisés, couleur stable par branche) ; pages successives : `layout_continue(state, commits)`.
- `refs` : `Repo::branches() -> Vec<Branch { name, remote: Option<String>, upstream, ahead, behind, head: bool, last_commit_time }>` (`for-each-ref --format` à séparateurs NUL), `remotes() -> Vec<Remote { name, fetch_url, push_url }>`, `stashes() -> Vec<Stash { index, message, oid }>`, `worktrees() -> Vec<Worktree { path, branch, head, locked, prunable, current }>` (`worktree list --porcelain -z`), `Repo::file_at(rev: Rev, path) -> Option<Vec<u8>>` avec `Rev = Head | Index | Commit(String) | Stage(1|2|3)` (`cat-file --filters`).

- [ ] **Step 1 (process):** déplacer `job.rs` dans `absinthe_core::process` + `command()` ; tests existants de lsp/dap/cargo inchangés et verts.
- [ ] **Step 2 (locate, parseurs) :** tests `locate::parses_windows_and_apple_versions`, `locate::too_old_version_is_refused`, `status::porcelain_v2_parses_unicode_and_newline_paths` (octets écrits à la main : espace, `é`, retour à la ligne, renommage `2 R.`), `status::conflict_codes_are_mapped`, `log::nul_separated_log_with_decorations`, `graph::merge_and_branch_lanes`, `graph::lanes_are_reused_after_merge` → échouent ; écrire les modules ; passent.
- [ ] **Step 3 (dépôts réels, Review Focus):** `tests/common` crée des dépôts temporaires (`git init`, config locale de test, commits) ; tests `git::status_detects_rebase_in_progress` (rebase arrêté sur un conflit), `git::status_on_detached_head`, `git::file_at_applies_eol_filters` (`core.autocrlf=true`, fichier CRLF : `file_at(Head)` == contenu de la copie de travail), `git::worktrees_and_stashes_are_listed`, `git::discover_from_subfolder_and_from_worktree` → passent.
- [ ] **Step 4:** les 4 commandes (`cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `pnpm -C ui typecheck`, `pnpm -C ui test`).
- [ ] **Step 5: Commit** `feat(git): lecture du depot par la commande git (statut, historique, graphe, references)`

### Task 2: Git, écritures — 3a

**Files:**
- Create: `crates/git/src/{write.rs,queue.rs,errors.rs}`, `crates/git/tests/write.rs`
- Modify: `crates/git/src/lib.rs`

**Interfaces:**
- `queue` : `RepoQueue` — une écriture à la fois par dépôt (`tokio::sync::Mutex` par `common_dir`), lectures libres ; `index.lock` présent avant une écriture → `GitError::Locked`.
- `errors::classify(stderr, code, command) -> GitError` : `AuthRequired` (`terminal prompts disabled`, `could not read Username`, `Permission denied (publickey)`, `Host key verification failed`), `Rejected` (`[rejected]`, `non-fast-forward`, `fetch first`), `Conflict` (`CONFLICT`, `Automatic merge failed`), `Locked` (`index.lock': File exists`), sinon `Failed`.
- `write` (toutes `async`, sortie complète renvoyée pour « Sortie › Git ») :
```rust
pub enum GitOp {
  Stage { paths: Vec<String> }, Unstage { paths: Vec<String> }, StageAll, UnstageAll,
  StageContent { path: String, content: Vec<u8> },     // hash-object -w --stdin --path + update-index --cacheinfo (mode conservé)
  Discard { paths: Vec<String> },                      // restore --worktree (suivis seulement ; non suivis : corbeille côté src-tauri)
  Commit { message: String, amend: bool, sign_off: bool }, // commit -F - ; hooks et signature de l'utilisateur ; aucun délai
  Checkout { target: String, create: Option<String> }, CreateBranch { name, from: Option<String> },
  RenameBranch { from, to }, DeleteBranch { name, force: bool }, DeleteRemoteBranch { remote, name },
  Merge { from: String }, Rebase { onto: String }, CherryPick { oid }, Revert { oid },
  Reset { to: String, mode: ResetMode /*Soft|Mixed|Hard*/ },
  Continue, Abort, Skip,                                // selon RepoState ; -c core.editor=true
  Fetch { remote: Option<String>, prune: bool }, Pull { remote: Option<String>, strategy: Option<PullStrategy> },
  Push { remote: Option<String>, set_upstream: bool, force_with_lease: bool },
  AddRemote { name, url }, RemoveRemote { name }, RenameRemote { from, to }, SetRemoteUrl { name, url },
  StashPush { message: Option<String>, include_untracked: bool, paths: Vec<String> },
  StashApply { index: usize, pop: bool }, StashDrop { index: usize },
  WorktreeAdd { path: PathBuf, branch: String, create: bool }, WorktreeRemove { path: PathBuf, force: bool },
  TakeSide { paths: Vec<String>, side: Side /*Ours|Theirs*/ }, MarkResolved { paths: Vec<String> },
}
impl Repo { pub async fn apply(&self, op: GitOp, cancel: CancellationToken) -> Result<String, GitError>; pub fn command_line(&self, op: &GitOp) -> String; }
```
  `command_line` = commande lisible pour « Réessayer dans un terminal » et l'affichage ; `Pull` sans stratégie sur branches divergentes → `GitError::Failed` reconnu en `Diverged` (choix Fusionner / Rebaser dans l'interface) ; `Push` sans upstream → `NoUpstream`.
- `Repo::loss(&self, op: &GitOp) -> Option<Loss { files: Vec<String>, commits: usize, description }>` : ce qu'une opération destructrice ferait perdre (fichiers modifiés pour `Reset Hard`/`Discard`, commits non fusionnés pour `DeleteBranch{force}`, commits distants remplacés pour `force_with_lease` via `rev-list`), lu par l'interface pour sa confirmation.

- [ ] **Step 1:** tests `errors::classifies_auth_rejected_conflict_and_lock` (sorties réelles de git 2.45 copiées en fixtures) → code → passent.
- [ ] **Step 2 (Review Focus):** tests sur dépôts temporaires, un dépôt nu local (`file://`) servant de remote : `git::stage_single_hunk_by_content`, `git::stage_content_applies_clean_filter` (autocrlf), `git::amend_keeps_author`, `git::commit_hook_failure_is_reported` (hook `pre-commit` qui sort en 1, message du hook dans l'erreur), `git::merge_conflict_then_abort`, `git::rebase_conflict_take_theirs_and_continue`, `git::stash_roundtrip`, `git::worktree_add_and_remove`, `git::push_rejected_is_reported`, `git::push_without_upstream_is_reported`, `git::auth_prompt_fails_fast_with_auth_required` (remote `https://127.0.0.1:1/x.git` avec `credential.helper=` vide : erreur en < 5 s, aucune attente), `git::loss_lists_files_and_commits`, `queue::writes_are_serialized_reads_are_not`, `queue::foreign_index_lock_is_reported` → échouent ; écrire ; passent.
- [ ] **Step 3:** les 4 commandes ; **Commit** `feat(git): ecritures en file d'attente, erreurs classees, pertes annoncees`

### Task 3: Git, branchement et panneau « Git » — 3a

**Files:**
- Create: `src-tauri/src/git.rs`, `crates/git/src/refresh.rs`, `ui/src/git/{GitPanel.tsx,ChangesList.tsx,BranchPicker.tsx,CommitBox.tsx,StashList.tsx,WorktreeList.tsx,GitBanner.tsx,gitStore.ts,gitStore.test.ts,confirmLoss.tsx}`
- Modify: `crates/core/src/{events.rs,registry.rs,watch.rs,settings.rs}`, `src-tauri/src/{state.rs,lib.rs,projects.rs,watch.rs (ou équivalent),terminals.rs}`, `src-tauri/Cargo.toml`, `ui/src/lib/core.ts`, `ui/src/workbench/{ActivityBar.tsx,StatusBar.tsx,TitleRow.tsx,Workbench.tsx,keymap.ts}`, `ui/src/files/FileTree.tsx` (couleur d'état Git des fichiers), `ui/src/lsp/OutputPanel.tsx` (source « Git »), `ui/src/settings/{SettingsForm.tsx,ModulesPanel.tsx}`, `servers/manifest.toml` (MinGit, Windows)

**Interfaces:**
- `refresh::Refresher` : `request()` ; au plus un statut en vol, une demande pendant un statut → un seul statut de plus à la fin ; regroupement 300 ms. Déclencheurs : `FsChanged` du projet, `GitDirChanged` (nouveau : `watch::is_noise` laisse passer `HEAD`, `index`, `refs/**`, `packed-refs`, `MERGE_HEAD`, `*_HEAD`, `rebase-*` du dossier Git, surveillé explicitement s'il est hors du projet), fin de chaque `GitOp`.
- Événements : `CoreEvent::GitStatus { workspace, status: Option<Status> }` (`None` = pas de dépôt), `CoreEvent::GitOp { workspace, id, state: Running | Done | Failed(GitError) }`, `CoreEvent::GitLog { workspace, text }` (regroupé 200 ms, vers « Sortie › Git »).
- Commandes Tauri : `git_status(window)`, `git_op(window, op: GitOp) -> u64` (id ; résultat par `GitOp`), `git_loss(window, op)`, `git_command_line(window, op)`, `git_retry_in_terminal(window, op)` (ouvre un terminal du cœur à la racine du dépôt et y tape `command_line` — visible, l'utilisateur répond lui-même), `git_branches`, `git_remotes`, `git_stashes`, `git_worktrees`, `git_discard_untracked(window, paths)` (corbeille, après confirmation côté interface), `git_install_module(window)` (MinGit, comme `lsp_update_module`), `git_locate()`.
- Types de panneau `git` (un par fenêtre), réglages : chemin de git, récupération automatique (désactivée, minutes), « Toujours `--force-with-lease` ».
- UI (maquette `Git.png`, colonne gauche) : barre d'activité, icône Git avec pastille du nombre de modifications (`Ctrl+Maj+G`) ; en-tête « GIT » + Actualiser + menu « … » (Fetch, Pull, Push, Stash, Branche…, Remotes…, Ouvrir la sortie Git) ; sélecteur de branche + remote (`BranchPicker` : locales, distantes, créer, renommer, supprimer, fusionner dans la courante, rebaser la courante sur, comparer avec la copie de travail) ; Pull · Push (compteur `ahead`) · Stash ; message du commit (`Ctrl+Entrée`, case « Amend » dans le menu du bouton, premier vers 72 caractères signalé) ; « Commit (n fichiers) » · « Commit et push » ; listes « Indexés » (« Tout retirer ») et « Modifiés » + « Non suivis » (« Tout indexer »), icône de langage, dossier grisé, lettre colorée ; double-clic → diff (Task 4) ; Stash (appliquer, extraire, supprimer, comparer) ; Worktrees (ouvrir dans une nouvelle fenêtre, ajouter, supprimer). Menus contextuels de chaque ligne (Indexer, Désindexer, Rejeter les modifications, Ouvrir, Ouvrir le diff, Copier le chemin, Afficher dans l'explorateur, Ajouter au `.gitignore`). `GitBanner` : état du dépôt (fusion / rebase n/m / cherry-pick, conflits) avec Continuer / Abandonner / Passer ; erreurs (`AuthRequired` → « Réessayer dans un terminal » + commande ; `Diverged` → Fusionner / Rebaser ; `NoUpstream` → « Publier la branche » ; `Rejected` → « Pull puis push »).
- Barre d'état : branche (clic → sélecteur), `↑n ↓m` (clic → Pull/Push), comme la maquette ; barre de titre : branche à côté du nom du projet (maquette).
- Git absent : panneau « Git n'est pas installé » + « Installer Git pour AbsintheIDE » (Windows, MinGit, onglet Modules) et « Installer Git sur le système » (commande exacte, confirmation, terminal visible).

- [ ] **Step 1:** tests `refresh::burst_runs_one_status_then_one_more` (temps tokio en pause, faux `GitRunner` compteur), `watch::git_dir_signals_pass_the_noise_filter`, `events::git_status_serializes_with_kind`, TS `gitStore::groups_staged_unstaged_untracked_and_conflicts` → échouent → code → passent.
- [ ] **Step 2:** glue `src-tauri` (Repo par projet découvert à l'ouverture, Refresher, fermeture du projet), MinGit dans le manifeste des modules.
- [ ] **Step 3:** panneau Git, bannière, confirmations (`confirmLoss` affiche `Repo::loss`), barre d'état, barre de titre, explorateur, raccourcis `gitPanel`, `commit` dans `BINDINGS`.
- [ ] **Step 4: Vérifier** (instance isolée, pilote CDP, `HANDOFF.md`) sur une **copie** du dépôt dans le scratchpad (jamais le dépôt de travail) : modifier deux fichiers, indexer, commit (signature désactivée dans la copie), `Commit et push` vers un dépôt nu local, conflit de fusion → bannière, Abandonner ; remote HTTPS inaccessible sans identifiant → `AuthRequired` puis « Réessayer dans un terminal » visible ; `git checkout` de 500 fichiers dans un terminal → un seul rafraîchissement visible ; capture 1440×900 comparée à `Git.png` (colonne gauche, barre d'état), clair et sombre.
- [ ] **Step 5:** les 4 commandes ; **Commit** `feat(git): panneau git, rafraichissement regroupe, operations confirmees`

### Task 4: Diff, comparaison et conflits — 3a

**Files:**
- Create: `ui/src/git/{DiffPanel.tsx,diffSides.ts,diffSides.test.ts,hunks.ts,hunks.test.ts,gutter.ts,conflicts.ts,conflicts.test.ts}`
- Modify: `ui/package.json` (`@codemirror/merge`), `crates/core/src/registry.rs` (type `diff { left: DiffSide, right: DiffSide }`), `src-tauri/src/git.rs` (`git_file_at`, `git_stage_content` → `GitOp::StageContent`), `ui/src/editor/{EditorPanel.tsx,collab.ts}`, `ui/src/files/FileTree.tsx`, `ui/src/dock/Tab.tsx`, `ui/src/workbench/keymap.ts`

**Interfaces:**
- `DiffSide = { kind: "rev", rev: "HEAD"|"INDEX"|string, path } | { kind: "worktree", path } | { kind: "file", path } | { kind: "text", label, text }` ; `git_file_at(window, rev, path) -> { text?: string, binary: bool, size }` (UTF-8 ; non UTF-8 → binaire).
- `DiffPanel` (maquette `Git.png`, centre) : en-tête (icône, nom, `HEAD ↔ index`, `+a −b`), « Côte à côte / Unifié » (`Segmented` local), bloc précédent / suivant (`Maj+F7` / `F7`), action principale « Indexer le fichier » / « Retirer de l'index » ; barre de bloc « Rejeter le bloc » / « Indexer le bloc » (ou « Désindexer le bloc ») ; côté `worktree` **éditable, lié au document du cœur** (`coreCollab`, même document que les onglets) ; autres côtés en lecture seule ; binaire → « Fichier binaire : x Kio → y Kio » ; au-delà de 5 Mio / 50 000 lignes : `diffConfig.timeout` + avertissement.
- `hunks.ts` : `stageHunk(indexText, worktreeText, chunk) -> string` (nouveau contenu de l'index), `unstageHunk(headText, indexText, chunk) -> string`, `discardHunk(chunk) -> ChangeSpec` (appliqué en transaction locale au document : annulable par `Ctrl+Z`) ; fins de ligne du texte d'origine conservées.
- `gutter.ts` : repères ajouté / modifié / supprimé dans la marge de l'éditeur, par rapport à l'index (rafraîchi sur `GitStatus` et à la frappe, calcul `Chunk.build` borné) ; clic → mini-diff du bloc (Rejeter, Indexer, Ouvrir le diff).
- `conflicts.ts` : `findConflicts(text) -> Conflict[]` (`<<<<<<<`, `|||||||` diff3, `=======`, `>>>>>>>`) ; décorations + boutons « Garder la nôtre / la leur / les deux » (transaction locale annulable) ; bandeau d'éditeur « n conflits » avec « Comparer les versions » (`MergeView` lecture seule Stage 2 ↔ Stage 3), « Prendre la nôtre / la leur » (`TakeSide`), « Marquer comme résolu » (refusé s'il reste des marqueurs, avec « Marquer quand même »).
- « Comparer avec… » : menus de l'explorateur et des onglets (fichier choisi, presse-papiers, `HEAD`, une branche ou un commit) ; « Comparer avec HEAD » dans le menu de l'éditeur.

- [ ] **Step 1:** tests TS `hunks::stage_one_of_two_hunks`, `hunks::crlf_is_preserved`, `hunks::unstage_restores_head_lines`, `conflicts::parses_diff3_and_nested_markers`, `diffSides::titles_and_editability` → échouent → code → passent.
- [ ] **Step 2:** panneau Diff, marge, conflits, menus « Comparer avec… ».
- [ ] **Step 3: Vérifier** (copie du dépôt) : fichier avec deux blocs, n'en indexer qu'un → `git diff --cached` ne montre que lui ; rejeter un bloc puis `Ctrl+Z` le rétablit ; frappe dans le côté droit visible dans un onglet du même fichier d'une autre fenêtre ; dépôt `core.autocrlf=true` : aucun faux diff ; conflit de fusion résolu par les boutons puis « Marquer comme résolu » ; capture comparée à `Git.png` (centre), clair et sombre.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(git): diff interactif, comparaison de fichiers et resolution des conflits`

### Task 5: Historique, remotes et pull requests — 3a

**Files:**
- Create: `ui/src/git/{HistoryPanel.tsx,GraphCell.tsx,CommitDetails.tsx,RemotesDialog.tsx,PullRequestCard.tsx,CreatePrDialog.tsx}`, `crates/git/src/forge.rs`, `crates/git/tests/fixtures/gh-pr-view.json`
- Modify: `crates/core/src/registry.rs` (type `history`), `src-tauri/src/git.rs` (`git_log`, `git_show`, `git_pr`, `git_pr_create`), `ui/src/workbench/keymap.ts`

**Interfaces:**
- `git_log(window, query) -> { commits, graph: Vec<GraphRow> }` (pages de 500, état du graphe gardé par le cœur pour la page suivante) ; `git_show(window, oid)`.
- `forge` : `remote_web_url(url) -> Option<String>` (`git@github.com:o/r.git`, `https://…`, `ssh://…` → `https://github.com/o/r`) ; `parse_pr_view(json) -> PullRequest { number, draft, state, url, checks: Checks { passed, failed, pending } }` ; `gh` trouvé dans le `PATH` (pas livré) ; `gh pr view --json number,isDraft,state,url,statusCheckRollup` à l'affichage du panneau et après un push ; création : `gh pr create --title … --body-file - --base … [--draft]`.
- `HistoryPanel` (maquette `Git.png`, droite) : « HISTORIQUE », « Toutes les branches » (bascule), graphe coloré (`GraphCell`, SVG par ligne), sujet, pastilles `HEAD` / branches / tags, `auteur · date relative · hash court` ; liste virtualisée ; filtre texte (sujet, auteur, hash) ; historique d'un fichier (« Historique du fichier » dans les menus de l'éditeur et de l'explorateur) ; clic → `CommitDetails` (message, fichiers, `+/−`, clic → Diff `commit^ ↔ commit`). Menu contextuel : Copier le hash, Copier le message, Checkout (détaché, confirmation), Créer une branche ici, Cherry-pick, Revert, Réinitialiser la branche courante ici (Soft / Mixed / Hard, confirmation avec pertes), Comparer avec la copie de travail, Ouvrir sur GitHub.
- `PullRequestCard` (bas de l'historique) : « Pull request », pastille « BROUILLON #12 » / « OUVERTE #12 », dépôt · « n vérifications passées / échouées » ; « Ouvrir », « Créer une pull request » (boîte de dialogue titre, description, base, brouillon) ; `gh` absent → « Ouvrir dans le navigateur » + « Installer GitHub CLI » (commande exacte `winget install --id GitHub.cli -e` / `brew install gh`, confirmation, terminal visible) ; `gh` non connecté → « Se connecter » = `gh auth login` dans un terminal visible.
- `RemotesDialog` : liste, ajouter, renommer, changer l'URL, supprimer (confirmation), Fetch.

- [ ] **Step 1:** tests `forge::web_url_from_ssh_https_and_scp_remotes`, `forge::parses_pr_view_with_checks`, `git::log_pages_continue_the_graph` (dépôt temporaire avec fusions, deux pages de 3) → échouent → code → passent.
- [ ] **Step 2:** panneau Historique, détail, remotes, carte pull request.
- [ ] **Step 3: Vérifier** : historique du dépôt AbsintheIDE (lecture seule), « Toutes les branches », défilement de 5 000 commits sans saut (frameGap), détail d'un commit → diff ; carte pull request en **lecture seule** sur la branche courante (aucune création) ; remotes sur la copie du scratchpad ; capture comparée à `Git.png` (droite).
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(git): historique en graphe, remotes et pull requests github`

### Task 6: Détection du projet, tâches et configurations d'exécution (crate `absinthe-project`) — 3b

**Files:**
- Create: `crates/project/{Cargo.toml,src/lib.rs,src/detect/{mod.rs,cargo.rs,node.rs,tauri.rs,slint.rs,python.rs,compose.rs},src/tasks.rs,src/run_config.rs,src/url.rs}`, `crates/project/tests/fixtures/{tauri-app,next-pnpm,slint-app,uv-project,two-lockfiles,compose}/…`, `src-tauri/src/project.rs`, `ui/src/project/{DetectedProject.tsx,RunWidget.tsx,TaskStatus.tsx,runConfigs.ts}`
- Modify: `Cargo.toml`, `crates/core/src/next_routes.rs` → `crates/project/src/next_routes.rs` (et ses appelants), `crates/core/src/{events.rs,terminal/mod.rs}` (`spawn_cmd` avec `env`, observateur de sortie), `src-tauri/src/{lib.rs,projects.rs,terminals.rs}`, `ui/src/files/FileTree.tsx` (bloc « Projet détecté »), `ui/src/workbench/{TitleRow.tsx,StatusBar.tsx,keymap.ts}`

**Interfaces:**
- `detect(fs: &dyn Fs, root: &Path) -> ProjectProfile { technologies: Vec<Tech { id, label, version: Option<String> }>, package_managers: Vec<PackageManager { kind: Cargo|Npm|Pnpm|Yarn|Bun|Uv|Pip, dir, lockfile }>, scripts: Vec<Script { id, label, command, cwd, source: PackageJson|Cargo|Tauri|Uv }>, cargo: Option<CargoInfo { members, targets: Vec<Target { package, name, kind }> }>, services: Vec<Service { name, image }>, recommended_tools: Vec<ToolHint { id, label, present: bool, install: Option<String> }>, warnings: Vec<String> }` ; chaque détecteur ne lit que par `Fs`, n'exécute rien ; outils présents testés par recherche dans le `PATH` (pas d'exécution). Recalculé quand un manifeste change ; `CoreEvent::ProjectProfile { workspace, profile }`.
- `run_config` : `.absinthe/run.toml` (`[[run]] name, command, cwd, env, debug = "<nom de launch.toml>"`) ; `RunConfigs::load/save` ; confiance : `<données>/trusted-runs.json` (empreinte SHA-256 de `command+cwd+env` par projet), une configuration écrite par l'IDE est approuvée à l'écriture ; `is_trusted(cfg) -> bool`.
- `tasks` : `Tasks::run(cfg) -> TermId` (terminal du cœur visible, titre = nom de la tâche), `stop(id)`, état `CoreEvent::TaskState { workspace, task, running, url: Option<String> }` ; `url::find_local_url(text) -> Option<String>` (`http://localhost:1420/`, `127.0.0.1`, codes ANSI ignorés) appliqué à la sortie du terminal de la tâche.
- UI : bloc « Projet détecté » en bas de l'explorateur (pastilles de la maquette `Palette.png` ; clic → détail, outils recommandés manquants avec commande d'installation, confirmation, terminal visible ; avertissements) ; barre de titre `RunWidget` (maquette : sélecteur « tauri dev » listant scripts détectés + configurations, ▶ Exécuter `Maj+F10`, insecte Déboguer si une configuration `launch.toml` est liée — sinon infobulle qui explique et entrée « Créer une configuration de débogage », ■ Arrêter `Ctrl+F2`, « Enregistrer comme configuration… », « Modifier les configurations… » qui ouvre `.absinthe/run.toml`) ; barre d'état « tauri dev · :1420 » (clic → navigateur ; menu : Arrêter, Afficher le terminal).

- [ ] **Step 1 (Review Focus):** tests `detect::tauri_app`, `detect::next_pnpm`, `detect::slint_app`, `detect::uv_project`, `detect::conflicting_lockfiles_reported`, `detect::compose_services_listed`, `detect::cargo_workspace_members_and_targets`, `tasks::untrusted_run_config_needs_confirmation`, `run_config::roundtrip_and_trust_by_hash`, `url::finds_vite_and_next_urls_through_ansi`, `next_routes::*` (déplacés) → échouent → code → passent.
- [ ] **Step 2:** glue, `RunWidget`, bloc « Projet détecté », état de tâche dans la barre d'état ; raccourcis `runTask`, `stopTask` dans `BINDINGS`.
- [ ] **Step 3: Vérifier** sur le dépôt AbsintheIDE : pastilles Rust / Tauri 2 / React · Vite / pnpm ; « pnpm -C ui test » lancé depuis le widget dans un terminal visible ; un `pnpm dev` Vite temporaire (scratchpad) → « :5173 » dans la barre d'état, clic ouvre le navigateur ; `.absinthe/run.toml` écrit à la main → confirmation au premier lancement ; capture comparée à `Palette.png` (barre de titre, bloc « Projet détecté »).
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(project): detection du projet, taches et configurations d'execution`

### Task 7: Recherche et remplacement dans le projet (crate `absinthe-search`) — 3b

**Files:**
- Create: `crates/search/{Cargo.toml,src/lib.rs,src/query.rs,src/replace.rs}`, `crates/search/tests/search.rs`, `src-tauri/src/search.rs`, `ui/src/search/{SearchPanel.tsx,searchStore.ts,searchStore.test.ts,ReplacePreview.tsx}`
- Modify: `Cargo.toml`, `crates/core/src/{events.rs,registry.rs}` (type `search`), `src-tauri/src/{lib.rs,lsp.rs (apply_workspace_edit réutilisé)}`, `ui/src/workbench/{ActivityBar.tsx,keymap.ts}`

**Interfaces:**
```rust
pub struct Query { pub pattern: String, pub regex: bool, pub case_sensitive: bool, pub whole_word: bool,
                   pub include: Vec<String>, pub exclude: Vec<String>, pub include_ignored: bool, pub max_matches: usize }
pub struct LineMatch { pub line: u32, pub text: String /*tronqué à 2 000 car.*/, pub ranges: Vec<(u32, u32)> /*UTF-16*/ }
pub struct FileMatches { pub path: String, pub matches: Vec<LineMatch> }
pub fn search(root: &Path, q: &Query, overlay: &dyn Fn(&Path) -> Option<String>, cancel: CancellationToken,
              out: impl FnMut(FileMatches) + Send) -> Result<Summary { files, matches, truncated }, QueryError>;
pub fn plan_replace(text: &str, q: &Query, selected: &[(u32 line, u32 start)], replacement: &str) -> Result<Vec<TextEdit>, ReplaceError>;
```
  `overlay` = texte des documents ouverts et modifiés du cœur (cherchés à la place du disque). Parcours `ignore::WalkParallel` ; `grep-searcher` avec détection binaire `quit(b'\0')` ; regex invalide → `QueryError` lisible. `plan_replace` revérifie chaque correspondance sur le texte courant (absente → `ReplaceError::Changed`) ; captures `$1` en mode regex.
- Tauri : `search_start(window, query) -> u64` (annule la recherche précédente de la fenêtre), `search_cancel(id)`, `search_replace(window, files: Vec<{ path, selected }>, replacement) -> Summary` → `apply_workspace_edit` (Phase 2 : documents ouverts comme une frappe, fichiers fermés modifiés puis enregistrés, tout ou rien ; fichiers changés écartés et listés). `CoreEvent::SearchResults { search, files, done, truncated }` regroupés toutes les 50 ms, vers la fenêtre demandeuse.
- UI : panneau « Rechercher » (barre d'activité, `Ctrl+Maj+F`, sélection courante préremplie) : champ, options (`Aa`, `ab|`, `.*` avec infobulles et raccourcis `Alt+C`/`Alt+W`/`Alt+R`), inclure / exclure, « fichiers ignorés », champ « Remplacer » (dépliable) ; résultats groupés par fichier (compteur, réduire), lignes avec correspondance surlignée, clic → ouvre à la position ; « Remplacer tout » → `ReplacePreview` (diff par fichier, cases) puis confirmation ; « n résultats dans m fichiers », « résultats tronqués » ; menus contextuels (Ouvrir, Copier la ligne, Copier le chemin, Exclure ce fichier / dossier, Remplacer dans ce fichier).

- [ ] **Step 1 (Review Focus):** tests `search::respects_gitignore`, `search::skips_binary_and_cancels` (fichier binaire + 5 000 fichiers ; annulation en < 100 ms), `search::open_document_text_wins_over_disk`, `search::whole_word_and_case`, `search::utf16_ranges_after_non_ascii`, `search::regex_capture_replace`, `search::replace_skips_changed_file`, TS `searchStore::merges_batches_and_counts` → échouent → code → passent.
- [ ] **Step 2:** glue, panneau, aperçu de remplacement.
- [ ] **Step 3: Vérifier** sur AbsintheIDE : `BINDINGS` trouvé dans `ui/` en < 300 ms ; `target/` et `node_modules/` absents ; frappe rapide → anciennes recherches annulées ; remplacement d'un mot dans 3 fichiers dont 1 ouvert dans une autre fenêtre (modification visible, `Ctrl+Z` dans la fenêtre qui remplace), dépôt remis propre ensuite.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(search): recherche et remplacement dans le projet`

### Task 8: Registre de commandes et palette — 3b

**Files:**
- Create: `crates/project/src/files_index.rs`, `src-tauri/src/palette.rs`, `ui/src/commands/{registry.ts,registry.test.ts,builtin.ts,fuzzy.ts,fuzzy.test.ts}`, `ui/src/palette/{Palette.tsx,sources.ts,sources.test.ts}`
- Modify: `crates/lsp/src/{mux.rs,supervisor.rs}` (requête émise par le cœur : `workspace/symbol`), `src-tauri/src/{lib.rs,lsp.rs}`, `ui/src/workbench/{TitleRow.tsx,Workbench.tsx,keymap.ts}`, menus existants qui dupliquent une commande (lecture de `title`/raccourci depuis le registre)

**Interfaces:**
- `files_index::FilesIndex` : chemins relatifs du projet (`ignore`, mêmes règles que la recherche), mis à jour par `FsChanged` ; `query(&self, q: &str, limit: usize) -> Vec<Hit { path, score, positions: Vec<u32> }>` (`nucleo-matcher`, positions pour le surlignage) ; Tauri `palette_files(window, query, limit)`.
- `lsp_workspace_symbols(window, query) -> Vec<Symbol { name, kind, container, path, range, server }>` : le cœur envoie `workspace/symbol` à chaque serveur **en cours** du projet (identifiant de requête réservé au cœur dans le `Mux`, réponse non routée vers une fenêtre), fusion, délai 2 s par serveur.
- `registry.ts` :
```ts
export interface Command { id: string; title: string; category: string; shortcut?: ShortcutId; icon?: LucideIcon;
  when?: (ctx: Ctx) => boolean; run: (ctx: Ctx) => void | Promise<void> }
export interface Ctx { windowLabel: string; workspace?: Workspace; file?: string; language?: string;
  selection?: { from: number; to: number; text: string }; diagnostics?: Diagnostic[]; gitHunk?: Hunk; profile?: ProjectProfile }
export function registerCommand(c: Command): () => void; export function commands(ctx: Ctx): Command[];
```
  `builtin.ts` enregistre toutes les actions existantes (fichiers, fenêtres, terminal, réglages, LSP, Cargo, débogage, Git, recherche, tâches…).
- `fuzzy.ts` : même ordre que `nucleo-matcher` sur les cas de test partagés (sous-séquence, bonus de début de mot et de séparateur, casse) — pour commandes, scripts, projets.
- `Palette.tsx` (maquette `Palette.png`) : fenêtre modale au-dessus de l'éditeur ; champ avec étiquette du projet et `Esc` ; onglets **Tout · Fichiers · Commandes · Scripts · Symboles · Projets** ; groupes « Scripts et tâches » (▶, commande avec arguments grisés, gestionnaire · dossier, `↵` sur l'élément actif), « Commandes » (raccourci en `Kbd`), « Fichiers » (lettres trouvées surlignées en accent, dossier à droite), « Symboles », « Projets récents » ; pied « ↑ ↓ naviguer · ↵ exécuter · Tab actions » et rappel des préfixes `>` commandes · `@` symboles · `:` ligne ; `Tab` → actions secondaires de l'élément. Ouverture : `Ctrl+K` (Tout), `Ctrl+P` (Fichiers), `Ctrl+Maj+P` (Commandes), `Ctrl+G` (`:`), champ « Rechercher ou lancer une commande » de la barre de titre (maquette). Rendu < 50 ms : pas de requête au cœur avant la première frappe sauf fichiers récents en cache.

- [ ] **Step 1:** tests `files_index::ranks_basename_prefix_first`, `files_index::updates_on_fs_changes`, `mux::core_request_is_not_routed_to_clients`, TS `fuzzy::same_order_as_core_cases`, `registry::when_filters_by_context`, `sources::prefixes_select_sources` → échouent → code → passent.
- [ ] **Step 2:** palette, champ de la barre de titre, registre et commandes intégrées, raccourcis `palette`, `quickOpen`, `commands`, `goToLine` dans `BINDINGS`.
- [ ] **Step 3: Vérifier** : `Ctrl+K` puis « test » → scripts, commandes, fichiers comme la maquette ; `@` avec rust-analyzer en cours (PATH préfixé, `HANDOFF.md`) → symboles du projet ; `:120` ; projet récent ouvert ; temps d'ouverture et de filtrage relevés (sonde de latence existante) ; capture comparée à `Palette.png`, clair et sombre.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(palette): registre de commandes et palette ctrl+k`

### Task 9: Raccourcis personnalisables et actions rapides — 3b

**Files:**
- Create: `ui/src/settings/KeybindingsPanel.tsx`, `ui/src/workbench/{keybindings.ts,keybindings.test.ts}`, `ui/src/commands/quickActions.ts`, `ui/src/commands/quickActions.test.ts`
- Modify: `ui/src/workbench/{keymap.ts,shortcuts.ts}`, `ui/src/settings/SettingsPanel.tsx`, `ui/src/lsp/codeActions.tsx`, `crates/core/src/settings.rs` (lecture / écriture de `<config>/keybindings.json` par `Fs`), `src-tauri/src/lib.rs`

**Interfaces:**
- `keybindings.ts` : `effectiveBindings(defaults: Binding[], user: Record<ShortcutId, string | "">, isMac) -> { bindings: Binding[], conflicts: Conflict[], errors: string[] }` ; `parseCombo("Ctrl+Maj+K")` / `formatCombo` (noms français et anglais acceptés) ; `matchShortcut` lit les liaisons effectives ; combinaison vide = désactivée ; `Ctrl+Alt+…` refusé sous Windows (AltGr) ; caractère qui demande AltGr enregistré par `code`.
- Fichier `<config>/keybindings.json` (`{ "palette": "Ctrl+K" }`), rechargé à chaud ; JSON invalide → défauts + message dans « Sortie ».
- `KeybindingsPanel` (onglet « Raccourcis » des Réglages, à la place de la liste en lecture seule) : recherche, par portée (fenêtre / éditeur / terminal), `ShortcutRecorder` de cscl-ui par ligne, conflit en rouge avec le nom de l'autre commande, « Rétablir » par ligne et « Tout rétablir », « Ouvrir keybindings.json ».
- `quickActions.ts` : `contextCommands(ctx) -> Command[]` (commandes du registre dont `when` correspond) fusionnées dans la liste d'`Alt+Entrée` après les actions LSP, séparateur « Actions » ; fournies en Phase 3 : dépendance sous le curseur dans `Cargo.toml` / `package.json` → « Mettre à jour vers x.y » (Task 10, commande affichée + confirmation), bloc Git modifié → « Rejeter le bloc », « Indexer le bloc », « Afficher le diff », script de `package.json` → « Exécuter le script », marqueur de conflit → « Garder la nôtre / la leur / les deux », sélection → « Rechercher dans le projet », « Comparer avec le presse-papiers ».

- [ ] **Step 1 (Review Focus):** tests TS `keybindings::conflicts_and_altgr_are_reported`, `keybindings::user_override_and_disable`, `keybindings::parse_and_format_roundtrip_fr_en`, `quickActions::git_hunk_and_package_script_actions` → échouent → code → passent.
- [ ] **Step 2:** onglet Raccourcis, rechargement, actions rapides.
- [ ] **Step 3: Vérifier** (clavier AZERTY de la machine) : réassigner « Palette » à `Ctrl+Maj+K` puis l'utiliser, conflit volontaire signalé, `Ctrl+Alt+K` refusé avec explication, « Rétablir » ; `Alt+Entrée` sur un script de `ui/package.json` → « Exécuter le script » ; infobulles et menus affichent la nouvelle combinaison.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(ui): raccourcis personnalisables et actions rapides contextuelles`

### Task 10: Dépendances — 3c

**Files:**
- Create: `crates/project/src/deps/{mod.rs,cargo.rs,node.rs,python.rs,registry.rs}`, `crates/project/tests/fixtures/deps/{cargo-metadata.json,Cargo.lock,crates-index-serde.txt,npm-outdated.json,pnpm-outdated.json,yarn-outdated.jsonl,bun-outdated.txt,uv-outdated.json,npm-audit.json}`, `src-tauri/src/deps.rs`, `ui/src/deps/{DependenciesPanel.tsx,depsStore.ts,depsStore.test.ts}`
- Modify: `crates/project/Cargo.toml` (`reqwest`, `semver`), `crates/core/src/{events.rs,registry.rs}` (type `dependencies`), `src-tauri/src/lib.rs`, `ui/src/workbench/{ActivityBar.tsx,keymap.ts}`

**Interfaces:**
- `Dependency { name, manager, dir, kind: Normal|Dev|Build|Optional|Peer, requirement, resolved: Option<String>, latest: Option<String>, latest_compatible: Option<String>, issues: Vec<Issue { severity, id, title, url }> }`.
- `deps::cargo::list(root)` : `cargo metadata --format-version 1 --no-deps --locked --offline` (lancé par `absinthe_core::process`, cwd = dossier du manifeste) + `Cargo.lock` lu ; `deps::registry::crates_latest(name) -> Option<(latest, latest_compatible)>` (index sparse `https://index.crates.io/<préfixe>/<nom>`, versions retirées et préversions écartées ; cache mémoire de session) ; `cargo audit --json` si `cargo-audit` est dans le `PATH`.
- `deps::node::outdated(pm, dir)` : `npm outdated --json`, `pnpm outdated --format json`, `yarn outdated --json` (classique ; berry → message « non pris en charge »), `bun outdated` (tableau texte analysé) ; `audit` npm / pnpm à la demande ; `deps::python::outdated(dir)` : `uv pip list --outdated --format json`.
- `deps::command(action: Add { name, version, dev } | Update { name, to } | Remove { name }, manager, dir) -> CommandLine` : `cargo add/remove`, `cargo update -p name --precise v` ou `cargo add name@v`, `npm i`, `pnpm add/up/remove`, `yarn add/upgrade/remove`, `bun add/update/remove`, `uv add/remove` ; **jamais** d'édition directe.
- Tauri : `deps_list(window)`, `deps_check(window)` (réseau, à la demande), `deps_command(window, action)` → chaîne affichée, `deps_run(window, action)` → terminal visible **après confirmation côté interface** ; rechargement quand le manifeste ou le lockfile change (`FsChanged`). Gestionnaire absent → bandeau avec la commande d'installation (`corepack enable pnpm` avec le Node livré, rustup, uv), confirmation, terminal visible.
- UI : panneau « Dépendances » (barre d'activité) : une section par gestionnaire et dossier, colonnes nom, type, demandé, installé, dernière (pastille si mise à jour, couleur selon semver majeur / mineur), problèmes (`audit`) ; filtres (tout, à mettre à jour, problèmes), recherche ; boutons « Vérifier les mises à jour », « Ajouter… » ; menu de ligne : Mettre à jour (compatible / dernière), Supprimer, Ouvrir la page (crates.io / npmjs / PyPI), Copier le nom, Afficher dans le manifeste ; chaque action montre la commande exacte et les fichiers touchés (manifeste, lockfile) avant confirmation.

- [ ] **Step 1 (Review Focus):** capturer les sorties réelles dans des projets temporaires du scratchpad (aucune installation globale) ; tests `deps::cargo_listing_leaves_lockfile_untouched`, `deps::cargo_workspace_inheritance_and_renames`, `deps::crates_index_skips_yanked_and_prerelease`, `deps::npm_pnpm_yarn_bun_outdated_are_parsed`, `deps::uv_outdated_is_parsed`, `deps::commands_per_manager`, TS `depsStore::filters_updates_and_issues` → échouent → code → passent.
- [ ] **Step 2:** glue, panneau, confirmations, entrée « Mettre à jour vers x.y » des actions rapides (Task 9).
- [ ] **Step 3: Vérifier** : panneau sur AbsintheIDE (Cargo + pnpm `ui/`), « Vérifier les mises à jour » ; dans une **copie** du scratchpad, « Mettre à jour » une dépendance → commande affichée, confirmation, terminal visible, panneau rechargé ; capture clair et sombre.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(deps): panneau des dependances, mises a jour et commandes confirmees`

### Task 11: Intégration du shell — 3c

**Files:**
- Create: `crates/core/src/terminal/shell.rs`, `crates/core/src/terminal/integration/{absinthe.ps1,absinthe.bash,zshrc,absinthe.fish}`, `crates/core/src/terminal/launch.rs`
- Modify: `crates/core/src/terminal/mod.rs` (analyseur branché dans `reader_loop`, `spawn` par `launch`), `crates/core/src/{events.rs,settings.rs}`, `src-tauri/src/terminals.rs`, `ui/src/terminal/TerminalPanel.tsx` (repère `B` par `registerOscHandler`), `ui/src/settings/SettingsForm.tsx`

**Interfaces:**
- `shell::ShellState = Unknown | Prompt | Input | Running` ; `ShellTracker::feed(&mut self, bytes: &[u8]) -> Option<ShellState>` (OSC 133 `A`/`B`/`C`/`D[;code]`, OSC 633 `A`/`B`/`C`/`D`/`E`, terminés par BEL ou ST, séquences coupées entre deux lectures ; `ESC[?1049h`/`ESC[?47h` → `Running` jusqu'à la sortie) ; `last_command() -> Option<String>` (633 `E`, décodage `\xHH`).
- `launch::shell_command(shell: &Path, kind: ShellKind, integration: bool, dir: &Path) -> CommandBuilder` : PowerShell 5.1 / pwsh 7 → `-NoLogo -NoExit -EncodedCommand <UTF-16LE base64 du script>` (stratégie `Restricted`) ; bash → `--init-file <script>` (le script lit `~/.bashrc`) ; zsh → `ZDOTDIR=<données>/shell/zsh` (le `.zshrc` restaure `ZDOTDIR` puis lit celui de l'utilisateur) ; fish → `--init-command 'source …'` ; shell inconnu ou réglage désactivé → lancement actuel. Scripts copiés dans `<données>/shell/` au démarrage s'ils diffèrent (aucun fichier de l'utilisateur modifié). Le script PowerShell enveloppe la fonction `prompt` existante et lie `Enter` par PSReadLine pour émettre `C` et `E`.
- `CoreEvent::TerminalShell { term, state }` à chaque transition ; historique du projet (mémoire, 500 lignes, jamais écrit) alimenté par `last_command`.
- Réglage « Intégration du shell » (Réglages › Terminal, actif par défaut) ; choix du shell (PowerShell, pwsh si présent, Git Bash si présent, `$SHELL`).

- [ ] **Step 1 (Review Focus):** tests `shell::parses_osc_133_and_633`, `shell::split_sequences_across_reads`, `shell::alternate_screen_means_running`, `shell::exit_code_and_command_line`, `launch::powershell_args_use_encoded_command`, `launch::bash_init_file_sources_user_rc`, `launch::zsh_zdotdir_is_restored` → échouent → code → passent.
- [ ] **Step 2:** branchement dans `reader_loop` (l'analyse ne copie pas les octets, coût mesuré sur le test « terminal 50 Mo » de l'ADR 0006 : gel max toujours < 100 ms), événements, repère dans la vue, réglages.
- [ ] **Step 3: Vérifier** : PowerShell 5.1 (stratégie `Restricted` comprise : `Get-ExecutionPolicy` dans le terminal) et Git Bash → états `Prompt → Input → Running → Prompt` dans les événements (journal de test), profil de l'utilisateur toujours chargé ; `vim` de Git Bash → `Running` ; intégration désactivée → terminal identique à la Phase 1. zsh, fish, pwsh 7 → `docs/checklists/phase3.md`.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(terminal): integration du shell (osc 133/633) sans toucher aux fichiers de l'utilisateur`

### Task 12: Autocomplétion dans le terminal — 3c

**Demande de l'auteur (2026-12-02)** : taper `pnpm ` propose les scripts du projet ; même chose pour `cargo`, `git`, `docker`… **Règle de l'auteur : ne jamais exécuter les « générateurs » des spécifications Fig.**

**Files:**
- Create: `scripts/fig-specs.mjs`, `crates/project/fig/{*.json,LICENSE,VERSION}`, `crates/project/src/complete/{mod.rs,parse.rs,spec.rs,sources.rs}`, `src-tauri/src/term_complete.rs`, `ui/src/terminal/{Suggestions.tsx,suggest.ts,suggest.test.ts}`
- Modify: `crates/project/src/lib.rs`, `src-tauri/src/lib.rs`, `ui/src/terminal/TerminalPanel.tsx`, `ui/src/workbench/keymap.ts`, `THIRD_PARTY_LICENSES.md`

**Interfaces:**
- `scripts/fig-specs.mjs` : télécharge `@withfig/autocomplete` en version figée (`npm pack` dans un dossier temporaire), importe chaque spécification du jeu (cargo, rustup, rustc, git, gh, npm, npx, pnpm, yarn, bun, node, uv, pip, python, docker, docker-compose, next, vite, tauri si présente, ls, cd, cat), `JSON.stringify` avec un remplaçant qui **retire toute fonction** et réduit `generators` à `{ template }` ou `{ known: "<nom>" }` (table : `git` branches / remotes / tags / fichiers modifiés, `npm`/`pnpm`/`yarn`/`bun` scripts, `cargo` paquets / bins / exemples / tests, `docker` conteneurs / images → Phase 5) ; écrit `crates/project/fig/*.json` (versionnés) + licence MIT.
- `complete` (Rust pur, **aucune API de processus dans le module**, vérifié par le test ci-dessous) :
```rust
pub enum Kind { Subcommand, Option, Argument, Script, Path, Branch, History }
pub struct Suggestion { pub label: String, pub insert: String, pub kind: Kind, pub detail: Option<String> }
pub trait CompletionSource: Send + Sync { fn suggest(&self, need: &Need, prefix: &str) -> Vec<Suggestion>; }  // Phase 5 : Docker
pub fn complete(line: &str, cursor: usize, shell: ShellKind, ctx: &CompletionCtx) -> Vec<Suggestion>;
pub struct CompletionCtx<'a> { pub cwd: &'a Path, pub profile: Option<&'a ProjectProfile>, pub git: Option<&'a GitNames>,
                               pub history: &'a [String], pub fs: &'a dyn Fs, pub sources: &'a [Arc<dyn CompletionSource>] }
```
  `parse` : découpe la ligne (guillemets, échappements POSIX et PowerShell, `&&`, `|`, `;` : seule la dernière commande compte) ; spécification chargée au premier usage (`include_str!` + `OnceLock`) ; `template: filepaths|folders` → `Fs` (guillemets si espaces) ; `history` → historique ; `known` → sources du cœur ; tout autre générateur ignoré ; tri : correspondance de préfixe, puis floue (`nucleo-matcher`), 50 au plus.
- Tauri : `term_complete(window, term, line, cursor) -> Vec<Suggestion>` — vide si l'état du terminal n'est pas `Input` ; cwd = dernier dossier signalé par l'intégration (OSC 633 `P;Cwd=` / OSC 7), sinon dossier de lancement.
- UI : `Suggestions.tsx` au-dessus du curseur du terminal (sous si pas de place), même rendu que la complétion de l'éditeur (icône par type, détail à droite) ; ouverture automatique après un espace ou `-` en état `Input` (anti-rebond 30 ms), à la demande `Ctrl+Espace` ; `↑ ↓`, `Tab` / `Entrée` acceptent, `Échap` ferme ; touches interceptées **seulement menu ouvert** ; accepter = écrire dans le PTY le reste du mot, ou `DEL` × n puis le mot ; menu du terminal : « Suggestions » (case, = réglage) et « Afficher les suggestions » (`Ctrl+Espace`) ; raccourci `terminalSuggest` dans `BINDINGS` (portée terminal).

- [ ] **Step 1 (Review Focus):** tests `term_complete::no_suggestions_outside_prompt`, `term_complete::pnpm_lists_project_scripts`, `term_complete::cargo_subcommands_and_flags`, `term_complete::cargo_bin_from_profile`, `term_complete::git_checkout_lists_branches`, `term_complete::paths_with_spaces_are_quoted` (POSIX et PowerShell), `term_complete::only_last_command_of_a_pipeline`, `term_complete::script_generators_are_never_run` (spécification de test dont le générateur `script` est une commande qui créerait un fichier : aucun fichier créé, aucune suggestion de ce générateur ; et `grep` dans `crates/project/src/complete/` : ni `Command`, ni `process`, ni `spawn`), TS `suggest::insert_suffix_or_erase_then_insert` → échouent → code → passent.
- [ ] **Step 2:** conversion des spécifications (`node scripts/fig-specs.mjs`), glue, menu, menu du terminal, réglage.
- [ ] **Step 3: Vérifier** dans PowerShell 5.1 puis Git Bash, sur AbsintheIDE : `pnpm -C ui ` → scripts de `ui/package.json` ; `cargo t` → `test` ; `cargo test -p ` → membres ; `git checkout ` → branches ; `cd "docs/` → dossiers ; `vim` (Git Bash) et `Read-Host` (PowerShell) : aucun menu, aucune touche interceptée ; latence frappe → menu relevée ; capture clair et sombre. zsh (macOS) → `docs/checklists/phase3.md`.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(terminal): autocompletion du terminal (specifications fig sans generateurs, scripts, branches, chemins)`

### Task 14: Confiance par projet (mode restreint) — 3d, exécutée avant la Task 13

Décision de l'auteur (2026-12-04) ; conception §12.

**Files:**
- Create: `crates/core/src/trust.rs` (`Trust { trusted: Vec<PathBuf> }`, `is_trusted(root)`, `grant(path)`, `revoke(path)`, migration depuis les projets récents), `ui/src/workbench/TrustBanner.tsx`
- Modify: `crates/lsp/src/{config.rs,languages.toml,prettier.rs}` (réglages restreints par serveur, ESLint/Tailwind non démarrés), `crates/git/src/runner.rs` (`core.hooksPath` vide en mode restreint), `src-tauri/src/{lib.rs,lsp.rs,debug.rs,project.rs,state.rs}` (commandes `project_trust_get/grant/revoke`, événement `TrustChanged`, redémarrage des serveurs), `ui/src/workbench/{StatusBar.tsx,keymap.ts}`, `ui/src/project/`, `ui/src/debug/`, `ui/src/settings/`

- [ ] **Step 1:** tests `trust::unknown_project_is_restricted`, `trust::parent_folder_covers_children`, `trust::recent_projects_migrate_as_trusted`, `lsp::restricted_settings_never_use_project_code` (vtsls tsdk, rust-analyzer build scripts / macros / check, ESLint et Tailwind absents, Prettier du projet jamais lancé), `git::restricted_writes_skip_hooks`, `tasks::restricted_project_cannot_run` → échouent → code → passent.
- [ ] **Step 2:** bandeau, badge de la barre d'état, commandes de palette, « Réglages › Sécurité », boutons d'exécution désactivés avec infobulle.
- [ ] **Step 3: Vérifier** : clone local d'un dépôt de test avec `build.rs` qui écrit un fichier témoin et un crochet `pre-commit` → aucun fichier témoin en mode restreint (ouverture, édition, commit) ; « Faire confiance » → serveurs redémarrés, fichier témoin créé ; ce dépôt (projet récent) reste de confiance après mise à jour.
- [ ] **Commit** `feat(trust): confiance par projet et mode restreint`

### Task 13: Mesures et point de passage — 3d

- [ ] Script `scripts/test/gen-big-repo.mjs` (100 000 fichiers, 2 000 commits, déterministe, dans le scratchpad) ; mesures conception §10 sous Windows (palette, recherche, `git status`, historique, diff, suggestions du terminal, mémoire au repos) dans `docs/perf/phase3-windows.md`, gabarit macOS ; `docs/checklists/phase3.md` (zsh, fish, pwsh 7, macOS : `xcode-select`, osxkeychain, `Cmd+K`, captures) ; captures finales comparées à `Git.png` et `Palette.png` (clair, sombre) ; mise à jour de `HANDOFF.md` et du statut dans `README.md` ; ADR 0006 complété si un budget change.
- [ ] **Commit** `docs(phase3): mesures et liste de verification`
