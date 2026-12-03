# Phase 4 — Agents IA : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Révisé le 2026-12-04 par l'assistant pendant l'absence de l'auteur** (règle de révision, `README.md`). Conception :
> `docs/superpowers/specs/2026-12-04-phase4-agents-design.md` (à valider par l'auteur). Les décisions marquées
> *(choix de l'assistant)* sont à confirmer. **Prérequis : Phase 3 faite** (`absinthe_core::process`, crate
> `absinthe-git` avec worktrees, analyseur de lignes de commande de `absinthe-project`, panneau Diff, palette et registre
> de commandes, actions rapides, confirmation par empreinte de `run.toml`). Découpage d'exécution proposé : 4a = Tasks 1–5
> (cœur), 4b = Tasks 6–9 (interface), 4c = Tasks 10–11 (réglages, MCP, mesures).

**Goal:** Piloter Claude Code, Codex, OpenCode, Gemini CLI et tout agent ACP depuis l'IDE : détection, installation et mise à jour assistées, sessions multiples détenues par le cœur sur plusieurs projets, conversation intégrée, modifications de l'agent présentées en propositions relues dans un diff (accepter / rejeter par bloc ou fichier), permissions visibles et non bloquantes avec règles de l'IDE, serveurs MCP, tableau de bord, « Corriger avec l'agent ».

**Architecture:** Crate `absinthe-agents` sans Tauri : **un seul client ACP** (JSON-RPC 2.0 par lignes sur stdio, types du sous-ensemble utilisé écrits à la main, analyse tolérante) et une **table d'agents en données** (`agents.toml` : lancement ACP natif ou par module adaptateur `claude-agent-acp` / `codex-acp`, détection, connexion, installation, mise à jour). Chaque session travaille dans une **copie de session** (worktree Git `agent/<nom>` hors du projet, ou copie du dossier hors Git) créée depuis l'état réel de l'utilisateur (fichiers modifiés et documents non enregistrés, sans les fichiers ignorés) ; le cœur calcule les **propositions** par diff à trois textes (base / agent / utilisateur), et seule une acceptation les applique aux documents du cœur (chemin des renommages de la Phase 2). Le `SessionManager` (crate, branché dans `src-tauri`) détient sessions, journal JSONL, demandes de permission et **règles de l'IDE** (jamais dans le dépôt ; aucune autorisation automatique d'une commande composée). L'interface affiche : tableau de bord Agents, panneau Conversation, relecture dans le panneau Diff de la Phase 3.

**Tech Stack:** Agent Client Protocol (ACP) · `tokio` (process, sync) · `serde_json` · `similar` (diff ligne à ligne, Rust pur) · `keyring` (avancé de la Phase 5) · `sysinfo` (déjà là) · `notify` / `Debouncer` de la Phase 1 · `reqwest` (déjà dans l'arbre) · Node livré (modules npm) · `@codemirror/merge` · cscl-ui (`MarkdownText`, menus, `Kbd`, `Badge`) · adaptateurs `claude-agent-acp`, `codex-acp` (modules facultatifs) · CLI des agents de l'utilisateur.

**Spec:** cahier §5 (et §3.3, §9 secrets, §11 palette, §12) ; `docs/superpowers/specs/2026-12-04-phase4-agents-design.md`.

## Global Constraints

- **Aucune écriture silencieuse dans le projet** : l'agent travaille dans sa copie de session ; toute modification n'atteint la copie de travail de l'utilisateur qu'après acceptation, par les documents du cœur (document ouvert dans la fenêtre qui accepte → transaction locale annulable ; ouvert ailleurs → modification du cœur ; fermé → ouvert, modifié, enregistré). Région changée depuis la relecture → conflit, rien d'écrasé. Suppression → corbeille. L'IDE ne crée **aucun commit** ni objet signé (l'auteur signe ses commits).
- **Permissions** : carte non bloquante dans toute fenêtre du projet ; aucun raccourci clavier n'autorise ; règles de l'IDE (globales et par projet, stockées dans `<config>` / `<données>`, jamais dans le dépôt) ; « Toujours » ne s'applique qu'à une commande simple (analyseur de la Phase 3) ; « Jamais » livré pour `git push *`, `git reset --hard *`, `rm -rf *`, `Remove-Item * -Recurse *`, éditions hors copie ; « Toujours pour ce projet » = règle de l'IDE + réponse `allow_once` (rien écrit dans la configuration de l'agent).
- **Confiance** : configuration d'agent fournie par le dépôt (hooks `.claude/settings*.json`, `.mcp.json`, `.codex/`, `opencode.json`, `.gemini/settings.json`) et `.absinthe/mcp.toml` non écrit par l'IDE sur cette machine → confirmation qui montre les commandes, mémorisée par empreinte.
- **Secrets** : clés d'API et valeurs secrètes MCP dans le trousseau (`keyring`) seulement, injectées dans l'environnement du processus de l'agent ; jamais dans un fichier, un journal, une trace (masquées) ni affichées.
- **Installation** : les agents ne sont jamais livrés ni installés en silence : commande officielle affichée, confirmée, exécutée dans un terminal visible du cœur ; adaptateurs ACP = modules facultatifs de l'onglet « Modules » (versions figées, empreintes vérifiées, installés après confirmation). Réseau seulement à la demande (vérification des versions : registre npm, gardée 24 h).
- **Processus** : `absinthe_core::process::command` (Job Windows, `CREATE_NO_WINDOW`, `kill_on_drop`) ; arrêt garanti à la fermeture du projet ou de l'IDE (confirmation `ConfirmClose { running }` qui nomme les sessions) ; jamais de verrou `Core` pendant un `await` ; commandes Tauri `async`.
- **Ressources du cœur** (ADR 0002) : sessions, permissions en attente, copies de session et journaux appartiennent au cœur et survivent aux fenêtres et au redémarrage de l'IDE (sessions relisibles, reprise si l'agent annonce `loadSession`).
- **Données propres aux agents dans `agents.toml`**, jamais dans le code : une commande, un paquet ou une option qui change se corrige dans la table. Task 1 Step 0 revérifie chaque valeur.
- Budgets (conception §11, *proposés par l'assistant*) : < 15 Mo par session côté IDE ; 2 000 blocs à 60 i/s ; fragment → affiché < 50 ms ; permission → carte < 100 ms ; copie de session d'AbsintheIDE < 3 s ; accepter un bloc < 50 ms ; + < 30 ms au démarrage avec 10 sessions enregistrées.
- **Interface** : chaque action a une entrée visible et son raccourci dans l'infobulle, les menus et « Réglages » (`BINDINGS` de `ui/src/workbench/keymap.ts`, surcharges de la Phase 3) ; menus contextuels cscl-ui sur chaque liste, carte, bloc et vue nouvelle (raccourcis rendus en touches), menu natif bloqué ; raccourcis sûrs sur AZERTY : tableau de bord `Ctrl+Maj+A`, demander à l'agent / envoyer la sélection `Ctrl+Maj+K`, corriger avec l'agent `Alt+Maj+Entrée`, accepter / rejeter le bloc `Alt+Maj+A` / `Alt+Maj+R` (relecture), bloc suivant / précédent `F7` / `Maj+F7`, arrêter le tour `Ctrl+F2` (portée session), mode `Maj+Tab` (champ de saisie), envoyer `Entrée`. Français ; jamais « CoreSys » dans l'interface.
- **Fidélité jet-01** : `Agents.png`, `Main.png` (colonne droite, carte d'erreur), `Git.png` (légende « Changement proposé par … »), `Palette.png` (groupe Agents), clair et sombre ; méthode de `HANDOFF.md` (captures 1440×900 comparées, chaque écart corrigé).
- **Tests sans les comptes de l'auteur** : faux agent ACP rejouant des scénarios NDJSON ; agents réels installés dans le scratchpad avec un dossier personnel temporaire (détection, poignée de main) ; Claude Code de l'auteur en lecture seule (`--version`, `auth status`) ; **aucune session réelle ni jeton dépensé** par les vérifications automatiques. Dépôts temporaires avec `-c commit.gpgsign=false` dans les tests seulement.
- Hors phase (conception §1) : complétion en ligne, appels de modèle par l'IDE, sessions dans le nuage, orchestration multi-agents, images, adaptateurs natifs hors ACP, capacités ACP `fs` et `terminal`, sandbox des commandes, agents distants (Phase 5), Linux.

## Review Focus

1. **Agent qui modifie un fichier que l'utilisateur modifie aussi** → conflit présenté, rien d'écrasé. → tests `proposals::same_region_changed_by_both_is_conflict` (Task 3), `apply::region_changed_since_review_is_not_overwritten` (Task 5).
2. **Commande de l'agent qui écrit un fichier** (formateur, générateur) → proposition dans la copie de session, copie de travail de l'utilisateur intacte. → test `workspace::command_written_file_is_a_proposal_not_a_write` (Task 2).
3. **L'agent part de ce que voit l'utilisateur** (fichiers modifiés, non suivis, documents non enregistrés) **sans les secrets ignorés** (`.env`). → test `workspace::snapshot_includes_dirty_and_unsaved_excludes_ignored` (Task 2).
4. **Aucun commit ni objet signé créé par l'IDE** ; branche avec des commits de l'agent gardée à la clôture. → tests `workspace::creates_no_commit_object`, `workspace::close_keeps_branch_with_commits` (Task 2).
5. **Processus d'agent qui meurt ou ne répond plus** → session « Interrompue », historique conservé, reprise possible. → test `session::crashed_process_marks_session_interrupted` (Task 4).
6. **Fenêtre fermée pendant qu'un agent attend une permission** → la demande reste en attente et réapparaît dans une autre fenêtre du projet. → test `session::pending_permission_survives_window_close` (Task 4).
7. **Commande composée** (`cargo check && curl … | sh`) sous une règle « Toujours cargo check » → demandée, jamais autorisée seule ; « Jamais » s'applique à une partie. → tests `rules::compound_command_is_never_auto_allowed`, `rules::never_matches_any_part` (Task 4).
8. **Dépôt cloné qui configure l'agent ou des serveurs MCP** → confirmation avant la première session. → tests `trust::repo_agent_config_requires_confirmation` (Task 4), `mcp::untrusted_project_servers_need_confirmation` (Task 10).
9. **Agent absent, ou présent mais non connecté** → état clair et action proposée (installer / se connecter), pas d'erreur brute. → test `detect::reports_missing_installed_and_needs_auth` (Task 1).
10. **Secrets** → jamais en clair dans la trace, le journal, les réglages. → tests `trace::secret_values_are_masked` (Task 1), `mcp::secret_values_are_keyring_references` (Task 10).
11. **Fermeture de l'IDE avec des sessions en cours** → confirmation qui les nomme, aucun processus orphelin. → test `session::shutdown_stops_agent_processes` (Task 4).
12. **Très longue conversation** (milliers de blocs, gros diffs) → panneau fluide, mémoire bornée. → test TS `conversation::merges_chunks_and_caps_blocks` (Task 6), mesure Task 11.

---

### Task 1: Crate `absinthe-agents` — table, détection, client ACP, faux agent — 4a

**Files:**
- Create: `crates/agents/{Cargo.toml,agents.toml,src/lib.rs,src/spec.rs,src/detect.rs,src/acp/{mod.rs,framing.rs,types.rs,client.rs},src/trace.rs,src/bin/fake_acp_agent.rs}`, `crates/agents/tests/{acp.rs,detect.rs,scenarios/*.ndjson}`, `docs/adr/0008-agents-acp-et-copie-de-session.md`
- Modify: `Cargo.toml` (membre `crates/agents`)

**Interfaces:**
- `spec` : `AgentSpec { id, name, badge, launch: Launch, version_command: Option<Vec<String>>, version_regex, auth: Option<AuthSpec { command, logged_in: AuthCheck /*ExitZero|JsonField(..)*/ }>, login_command, install: Vec<InstallMethod { os, label, command, scope: System|Ide }>, update: Option<…>, npm_package: Option<String>, api_key_env: Vec<String> }` ; `Launch = Native { command, args } | Adapter { module, args, agent_env: Option<String> /* variable qui désigne le programme de l'agent */ }` ; `load_specs(builtin: &str, user: Option<&str>) -> Result<Vec<AgentSpec>, SpecError>` (surcharge par `id`, agents personnalisés, erreurs avec ligne).
- `agents.toml` livré : `claude-code`, `codex`, `opencode`, `gemini` (valeurs de la conception §2.3, revérifiées en Step 0).
- `detect` : `Detection = Missing | Installed { version, path } | NeedsAuth { version, path, login: Vec<String> } | Broken { message }` ; `detect(spec, path_env, modules_dir) -> Detection` (chaque commande avec délai 10 s, `CREATE_NO_WINDOW`) ; `parse_version(spec, stdout)`.
- `acp::framing` : lecteur/écrivain NDJSON (une ligne = un message, lignes vides ignorées, ligne > 64 Mio refusée).
- `acp::types` : sous-ensemble ACP (conception §2.2) en `serde`, champs inconnus gardés (`#[serde(flatten)] extra`), genres inconnus → `Other(Value)`.
- `acp::client` : `AcpClient::spawn(launch: LaunchSpec, sink) -> AcpClient` ; `initialize() -> AgentCaps { load_session, prompt_caps, mcp_caps, auth_methods }` (délai 30 s) ; `authenticate(method)` ; `new_session(cwd, mcp) -> NewSession { id, modes, models? }` (60 s) ; `load_session(id, cwd, mcp)` ; `prompt(blocks) -> StopReason` (sans délai) ; `cancel()` ; `set_mode(id)` ; requêtes de l'agent : `session/request_permission` → `SessionEvent::PermissionRequest` ; toute autre requête client (`fs/*`, `terminal/*`) → erreur JSON-RPC « méthode non prise en charge » (capacités non annoncées). Fin du processus → `SessionEvent::Exited { code, stderr_tail }`.
- `SessionEvent` et `AgentSession` : conception §5.
- `trace` : `ABSINTHE_AGENT_TRACE=<fichier>` → chaque ligne échangée (sens + horodatage) ; valeurs de `env`, `headers` des `mcpServers` et variables de clés masquées.
- `fake_acp_agent --scenario <fichier.ndjson>` : rejoue la trace (lignes de l'agent envoyées, lignes du client attendues par méthode), plus des actions (`{"fake":"write","path":…,"text":…}`, `{"fake":"exit","code":…}`, `{"fake":"hang"}`, `{"fake":"stderr",…}`).

- [ ] **Step 0 (revérification) :** pour chaque agent, relire la documentation officielle et le site ACP : paquet et commande des adaptateurs (`@agentclientprotocol/claude-agent-acp` ou `@zed-industries/…`, variable qui désigne le `claude` de l'utilisateur, publication de `codex-acp`), `gemini --acp`, `opencode acp`, commandes de statut de connexion (`codex login status`, `opencode auth list`), commandes d'installation et de mise à jour par système, capacités ACP réellement annoncées (`loadSession`, modes, MCP http). Corriger `agents.toml` et la conception (§2.3) ; noter les sources et la date dans l'ADR 0008.
- [ ] **Step 1:** tests `spec::builtin_table_parses`, `spec::user_table_overrides_and_adds`, `detect::parses_versions` (sorties réelles copiées : `2.1.335 (Claude Code)`, Codex, OpenCode, Gemini), `framing::split_and_partial_lines`, `types::unknown_update_kind_is_kept_raw`, `trace::secret_values_are_masked` → échouent → code → passent.
- [ ] **Step 2 (Review Focus 9) :** `detect::reports_missing_installed_and_needs_auth` avec de faux programmes de test (`version` + `auth status` à code 1) → passe.
- [ ] **Step 3:** faux agent + tests `acp::initialize_and_new_session`, `acp::full_turn_with_tool_call_and_plan`, `acp::permission_roundtrip`, `acp::unsupported_client_method_is_refused`, `acp::exit_is_reported_with_stderr_tail`, `acp::cancel_stops_turn` → passent.
- [ ] **Step 4:** ADR 0008 (statut « proposé (assistant) ») : ACP pour tous les agents, table en données, copie de session, types écrits à la main.
- [ ] **Step 5:** les 4 commandes (`cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `pnpm -C ui typecheck`, `pnpm -C ui test`) ; **Commit** `feat(agents): table des agents, detection et client acp teste par un faux agent`

### Task 2: Copie de session (worktree ou copie du dossier) — 4a

**Files:**
- Create: `crates/agents/src/workspace/{mod.rs,git.rs,copy.rs,snapshot.rs,watch.rs}`, `crates/agents/tests/workspace.rs`
- Modify: `crates/agents/{Cargo.toml,src/lib.rs}` (dépendances `absinthe-git`, `ignore`), `crates/git/src/write.rs` si une opération manque (`WorktreeAdd` avec point de départ et `-b`)

**Interfaces:**
```rust
pub struct SessionCopy { pub root: PathBuf, pub kind: CopyKind /* Worktree { branch, head_oid } | Folder */, base_dir: PathBuf }
pub struct Snapshot { pub dirty: Vec<(String, Vec<u8>)> }   // fichiers modifiés et non suivis non ignorés + documents non enregistrés (texte du cœur)
impl SessionCopy {
  pub async fn create(project: &Path, repo: Option<&Repo>, name: &str, snapshot: Snapshot, data_dir: &Path) -> Result<SessionCopy, CopyError>;
  pub fn base(&self, path: &str) -> io::Result<Option<Vec<u8>>>;          // HEAD:<chemin> ou base/<chemin>
  pub fn current(&self, path: &str) -> io::Result<Option<Vec<u8>>>;
  pub fn changed_files(&self) -> io::Result<Vec<String>>;                // depuis la base (git status du worktree + base/ ; hors Git : comparaison au base/)
  pub async fn sync_from_user(&mut self, user_changed: &[(String, Option<Vec<u8>>)]) -> Vec<String /* touchés des deux côtés */>;
  pub async fn close(self, repo: Option<&Repo>) -> Result<CloseOutcome { branch_kept: bool }, CopyError>;
}
pub fn session_env(project_hash: &str, data_dir: &Path) -> Vec<(String, String)>;   // CARGO_TARGET_DIR partagé par projet
```
- Emplacement `<données>/agents/worktrees/<empreinte>/<nom>` ; `git worktree add -b agent/<nom> <dossier> <HEAD>` (HEAD détaché si fusion / rebase en cours ; nom déjà pris → suffixe `-2`) ; **aucun commit** : base = `HEAD` + fichiers de l'instantané gardés dans `<données>/agents/sessions/<id>/base/`.
- Hors Git : copie par `ignore` (cachés, `target`, `node_modules`, `.env*` exclus), plafond 20 000 fichiers / 500 Mo → `CopyError::TooLarge { files, bytes }`.
- `watch` : surveillance de la copie (Debouncer 300 ms de la Phase 1) → liste des fichiers changés.
- Clôture : `git worktree remove --force` ; `git branch -D agent/<nom>` seulement si `rev-list base..agent/<nom>` est vide.

- [ ] **Step 1 (Review Focus 2, 3, 4) :** tests sur dépôts temporaires : `workspace::snapshot_includes_dirty_and_unsaved_excludes_ignored` (fichier modifié, non suivi, document non enregistré présents dans la copie ; `.env` et `target/` ignorés absents), `workspace::command_written_file_is_a_proposal_not_a_write` (un programme lancé dans la copie écrit un fichier : présent dans `changed_files`, projet inchangé octet pour octet), `workspace::creates_no_commit_object` (nombre d'objets commit et références inchangés hors `refs/heads/agent/*`), `workspace::close_keeps_branch_with_commits`, `workspace::close_removes_worktree_and_empty_branch`, `workspace::sync_copies_user_changes_not_touched_by_agent`, `workspace::folder_copy_refuses_too_large`, `workspace::name_collision_gets_suffix` → échouent → code → passent.
- [ ] **Step 2:** mesure locale de la création sur une copie d'AbsintheIDE dans le scratchpad (notée pour la Task 11).
- [ ] **Step 3:** les 4 commandes ; **Commit** `feat(agents): copie de session (worktree sans commit, instantane de l'utilisateur, copie hors git)`

### Task 3: Propositions (diff à trois textes) — 4a

**Files:**
- Create: `crates/agents/src/proposals.rs`, `crates/agents/tests/proposals.rs`
- Modify: `crates/agents/{Cargo.toml (similar),src/lib.rs}`

**Interfaces:**
```rust
pub enum FileProposal { Text { path, hunks: Vec<Hunk> }, Created { path, bytes: usize }, Deleted { path }, Renamed { from, to }, Binary { path, before: usize, after: usize } }
pub struct Hunk { pub id: HunkId /* empreinte (chemin, texte de base, texte proposé) */, pub base_range: Range<usize>, pub user_range: Range<usize>,
                  pub user_text: String, pub agent_text: String, pub conflict: bool }
pub fn file_proposal(path: &str, base: Option<&[u8]>, agent: Option<&[u8]>, user: Option<&[u8]>, rejected: &HashSet<HunkId>) -> Option<FileProposal>;
pub fn summary(p: &FileProposal) -> FileSummary { status, added, removed, conflicts };
pub struct ApplyPlan { pub path: String, pub edits: Vec<TextEdit /* plage dans le texte utilisateur + nouveau texte */>, pub expect: String /* texte utilisateur attendu */ }
pub fn plan_accept(p: &FileProposal, hunks: &[HunkId]) -> Result<ApplyPlan, ProposalError /* Conflict */>;
pub fn plan_undo(applied: &ApplyPlan, current: &str) -> Option<ApplyPlan>;   // None si la région a bougé
```
- Diff ligne à ligne base→agent et base→utilisateur (`similar`, délai 200 ms puis repli « fichier entier ») ; bloc agent sans recouvrement côté utilisateur → proposition ; recouvrement → `conflict` ; identique des deux côtés → rien ; binaire (NUL dans 8 Kio) ou > 5 Mio → `Binary` / fichier entier ; fins de ligne : comparées après normalisation, texte proposé écrit avec les fins de ligne du fichier de l'utilisateur.

- [ ] **Step 1 (Review Focus 1) :** tests `proposals::agent_only_change_is_proposed`, `proposals::same_region_changed_by_both_is_conflict`, `proposals::same_text_on_both_sides_is_not_proposed`, `proposals::rejected_hunk_hidden_until_agent_changes_it_again`, `proposals::created_deleted_binary_files`, `proposals::crlf_user_file_keeps_crlf`, `proposals::accept_plan_then_undo`, `proposals::undo_refused_when_region_moved` → échouent → code → passent.
- [ ] **Step 2:** test de durée : 200 fichiers changés → liste < 300 ms, fichier de 10 000 lignes < 100 ms (mode release, noté pour la Task 11).
- [ ] **Step 3:** les 4 commandes ; **Commit** `feat(agents): propositions calculees sur trois textes, conflits et rejets memorises`

### Task 4: Sessions, permissions, règles, confiance, journal — 4a

**Files:**
- Create: `crates/agents/src/{session.rs,manager.rs,rules.rs,trust.rs,journal.rs}`, `crates/agents/tests/{session.rs,rules.rs,trust.rs}`
- Modify: `crates/agents/{Cargo.toml (absinthe-project pour l'analyseur de lignes),src/lib.rs}`

**Interfaces:**
- `session` : `SessionId`, `SessionState = Starting | Ready | Running { tool: Option<String> } | Permission | Finished | Interrupted { reason } | Error { message }` ; `SessionInfo { id, workspace, agent, title, state, copy: CopySummary, plan_progress, pending_permissions, files_to_review, memory_bytes, created, last_active }`.
- `manager::SessionManager` (pas de Tauri ; `EventSink` du cœur) : `new_session(workspace, project_root, agent, opts) -> SessionId` (vérifie la confiance, crée la copie, lance l'agent, `session/new` avec les MCP résolus), `prompt(id, blocks)` (synchronisation de la copie avant envoi, Task 2), `cancel`, `set_mode`, `answer(id, request, option)`, `close(id)`, `resume(id)`, `list()`, `history(id, before, limit)`, `shutdown()` (`session/cancel`, 2 s, arrêt du Job) ; permissions en attente gardées dans le manager (aucune fenêtre n'en est propriétaire) ; arrêt à l'inactivité (15 min, seulement si `loadSession`) ; plafond « sessions actives » (réglage, 4).
- `rules` : `Rule { kind: ToolKind, pattern: String, verdict: Always | Ask | Never, scope: Global | Project }` ; `evaluate(rules, request: &PermissionRequestView { kind, command: Option<String>, paths: Vec<PathBuf> }, copy_root) -> Verdict` ; commande découpée par l'analyseur de la Phase 3 (`absinthe_project::complete::parse`) ; `Always` seulement pour une commande simple ; `Never` si une partie correspond ; chemins hors copie pour `edit`/`delete`/`move` → `Never` (règle livrée) ; stockage `<config>/agent-rules.toml` et `<données>/projects/<empreinte>/agent-rules.toml`.
- `trust` : `scan(project) -> Vec<AgentConfigFile { path, hooks: Vec<String>, servers: Vec<String> }>` ; `Trust = Trusted | NeedsConfirmation(Vec<…>)` par empreinte, mémorisée dans `<données>/projects/<empreinte>/trust.toml`.
- `journal` : ajout JSONL regroupé (`<données>/agents/sessions/<id>.jsonl`, 50 Mio au plus), `sessions.json` ; relecture paginée ; jamais l'environnement.

- [ ] **Step 1 (Review Focus 7) :** tests `rules::simple_command_always`, `rules::compound_command_is_never_auto_allowed` (`&&`, `||`, `;`, `|`, `$(`, `` ` ``, `>`, retour à la ligne, en POSIX et PowerShell), `rules::never_matches_any_part`, `rules::edit_outside_copy_is_refused`, `rules::project_rule_not_read_from_repo` → échouent → code → passent.
- [ ] **Step 2 (Review Focus 8) :** `trust::repo_agent_config_requires_confirmation` (`.claude/settings.json` avec `hooks`, `.mcp.json`), `trust::changed_config_asks_again` → passent.
- [ ] **Step 3 (Review Focus 5, 6, 11) :** avec le faux agent : `session::pending_permission_survives_window_close` (aucune fenêtre abonnée pendant la demande, réponse donnée plus tard), `session::rule_answers_without_card` (événement journalisé « autorisé par la règle »), `session::crashed_process_marks_session_interrupted`, `session::resume_with_load_session`, `session::idle_stop_only_when_resumable`, `session::shutdown_stops_agent_processes` (plus aucun processus enfant), `session::active_limit_is_enforced`, `journal::roundtrip_and_paging`, `journal::environment_never_written` → passent.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(agents): sessions detenues par le coeur, regles de permission de l'ide, confiance du projet, journal`

### Task 5: Branchement Tauri, application des propositions, secrets, modules — 4a

**Files:**
- Create: `src-tauri/src/agents.rs`, `src-tauri/src/secrets.rs`
- Modify: `crates/core/src/{events.rs,settings.rs}`, `src-tauri/src/{lib.rs,state.rs,documents.rs (application d'un ApplyPlan),quit.rs,status.rs,projects.rs}`, `src-tauri/Cargo.toml` (`keyring`, `absinthe-agents`), `servers/manifest.toml` (`claude-agent-acp`, `codex-acp` facultatifs), `servers/agents/claude-agent-acp/{package.json,package-lock.json}`, `scripts/fetch-servers.mjs` (modules npm facultatifs installés par `npm ci --prefix` avec le Node livré), `THIRD_PARTY_LICENSES.md`

**Interfaces:**
- Événements : `CoreEvent::AgentSession { session, events: Vec<SessionEvent> }` (regroupés 50 ms), `AgentSessionState { info: SessionInfo }`, `AgentChanges { session, files: Vec<FileSummary> }`, `AgentsDetected { agents: Vec<(String, Detection, Option<String> /* dernière version */)> }`.
- Commandes : conception §9 (toutes `async`). `proposals_apply(session, window, selection)` : pour chaque fichier, `ApplyPlan` revérifié contre le texte courant du document (`expect`), puis application par le chemin de `apply_workspace_edit` (document ouvert dans `window` → renvoyé à la fenêtre pour une transaction locale annulable, comme `ui/src/lsp/applyEdit.ts` ; ouvert ailleurs → modification du cœur ; fermé → ouvert, modifié, enregistré) ; création par `Fs`, suppression par `Fs::remove_to_trash` ; régions acceptées retenues par document (repositionnées à chaque modification) pour la marge et la légende Git.
- `secrets` : `secret_set(name, value)`, `secret_get(name)` (cœur seulement, jamais renvoyé à l'interface), `secret_delete`, `secret_exists` ; service `AbsintheIDE`, compte = nom ; environnement des agents : clés d'API de l'agent + valeurs MCP résolues au lancement.
- Fermeture : `ConfirmClose { running }` nomme les sessions en cours ; `quit.rs` appelle `SessionManager::shutdown()`.
- Mémoire par session : arbre de processus par `sysinfo` (comme les terminaux), publiée dans `SessionInfo` toutes les 5 s quand le tableau de bord est ouvert.
- Modules : adaptateurs facultatifs dans l'onglet « Modules » (installer, mettre à jour, revenir à la version livrée), comme codelldb.

- [ ] **Step 1 (Review Focus 1) :** tests `apply::region_changed_since_review_is_not_overwritten` (frappe simulée dans le document entre relecture et acceptation → conflit), `apply::closed_file_is_opened_modified_and_saved`, `apply::deleted_file_goes_to_trash`, `apply::accepted_regions_follow_edits`, `events::agent_events_serialize_with_kind`, `secrets::value_never_in_settings_file` → échouent → code → passent.
- [ ] **Step 2:** glue (`SessionManager` dans l'état, sink, fermeture de projet et de l'IDE), modules et licences ; installation des modules vérifiée dans un dossier de données de test.
- [ ] **Step 3: Vérifier** (instance isolée, pilote CDP, `HANDOFF.md`) avec le faux agent déclaré comme agent personnalisé : session créée sur une **copie** d'AbsintheIDE dans le scratchpad, événements reçus dans la console de la webview, permission en attente après fermeture de la fenêtre, quitter → confirmation, plus aucun processus `fake_acp_agent`.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(agents): branchement du coeur, propositions appliquees aux documents, secrets dans le trousseau, modules adaptateurs`

### Task 6: Panneau Conversation, carte de permission, champ de saisie — 4b

**Files:**
- Create: `ui/src/agents/{agentsStore.ts,agentsStore.test.ts,conversation.ts,conversation.test.ts,ConversationPanel.tsx,MessageList.tsx,ToolBlock.tsx,PermissionCard.tsx,ChangesCard.tsx,Composer.tsx,contextChips.ts,contextChips.test.ts,AgentBadge.tsx}`
- Modify: `ui/src/lib/core.ts`, `crates/core/src/registry.rs` (types de panneau `agentConversation`, `agentSessions`, `agentSettings`), `ui/src/workbench/{Workbench.tsx,ActivityBar.tsx,keymap.ts}`

**Interfaces:**
- `conversation.ts` (pur, testé) : fusion des fragments en blocs, mise à jour des outils par `id`, plan courant, 500 derniers blocs en mémoire (le reste par `session_history` au défilement vers le haut).
- `ConversationPanel` (maquette `Main.png`, colonne droite) : onglets des sessions du projet (point d'état), « + » (choix de l'agent), Détacher ; ligne « worktree · agent/<nom> · durée » ; `MessageList` virtualisée (bulles de l'utilisateur à droite, texte de l'agent en `MarkdownText` de cscl-ui assaini, pensées repliées, `ToolBlock` repliables : ✓ / en cours / échec, genre, emplacements cliquables, diff ou sortie en police fixe tronquée « Afficher tout ») ; `ChangesCard` (« n fichiers modifiés +a −r », lignes avec NOUVEAU, mini-diff du premier bloc, Rejeter / Voir le diff / Accepter) ; `PermissionCard` (titre selon le genre : « veut exécuter une commande », « veut modifier … », commande exacte, dossier de la copie, Refuser / Toujours pour ce projet / Autoriser une fois ; aucun raccourci) ; ligne « autorisé par la règle … ».
- `Composer` : puces de contexte (fichier courant, sélection `L25–30`, `MCP · n`, retirables), `@` (fichiers par `palette_files`, « sélection », « problèmes du fichier »), `/` (commandes annoncées), mode (`Maj+Tab`), envoyer (`Entrée`), `Maj+Entrée` nouvelle ligne, Arrêter (`Ctrl+F2`) pendant un tour.
- Menus contextuels : bloc de message (Copier, Copier en Markdown, Citer dans la réponse), bloc d'outil (Copier la commande, Ouvrir le fichier, Copier la sortie), onglet de session (Renommer, Détacher, Arrêter, Clore la session).
- Raccourcis `agentsDashboard` (`Ctrl+Maj+A`), `askAgent` (`Ctrl+Maj+K`), `agentStop` (`Ctrl+F2`, portée session) dans `BINDINGS`.

- [ ] **Step 1 (Review Focus 12) :** tests TS `conversation::merges_chunks_and_caps_blocks`, `conversation::tool_update_replaces_by_id`, `agentsStore::pending_permission_shown_in_every_window_of_project`, `contextChips::selection_label_and_mentions` → échouent → code → passent.
- [ ] **Step 2:** composants, branchement des événements, icône Agents de la barre d'activité avec pastille (permissions en attente + fichiers à relire).
- [ ] **Step 3: Vérifier** avec le faux agent (scénario « tour complet » : messages, outils, plan, permission, fichiers créés) : conversation, carte de permission dans deux fenêtres, réponse depuis la seconde ; capture 1440×900 de la colonne droite comparée à `Main.png`, clair et sombre ; chaque écart corrigé.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(agents): panneau conversation, carte de permission et champ de saisie`

### Task 7: Tableau de bord Agents et réglages de la session — 4b

**Files:**
- Create: `ui/src/agents/{SessionsPanel.tsx,SessionRow.tsx,DetectedAgents.tsx,SessionHeader.tsx,PlanColumn.tsx,SessionSettingsPanel.tsx,RulesEditor.tsx,NewSessionDialog.tsx,sessionsFilter.ts,sessionsFilter.test.ts}`
- Modify: `ui/src/workbench/{TitleRow.tsx (disposition « Agents »),StatusBar.tsx}`, `ui/src/dock/*` (disposition enregistrée), `ui/src/agents/ConversationPanel.tsx` (variante large avec colonne Plan / Modifications)

**Interfaces:**
- Disposition « Agents » (maquette `Agents.png`) : `agentSessions` à gauche, `agentConversation` large au centre (colonne **PLAN n/m** et **MODIFICATIONS** + « Relire le diff »), `agentSettings` à droite ; ajoutée au sélecteur « Disposition » de la barre de titre.
- `SessionsPanel` : « SESSIONS » + « Nouvelle » ; filtres Toutes / En attente / Actives avec compteurs ; groupes par projet (tous les projets ouverts) ; `SessionRow` (badge d'agent, titre, sous-titre d'état, badge PERMISSION / EN COURS / TERMINÉE / ERREUR / INTERROMPUE) ; menu contextuel (Ouvrir, Ouvrir dans une nouvelle fenêtre, Renommer, Arrêter, Reprendre, Clore la session, Supprimer l'historique) ; « AGENTS DÉTECTÉS » (état, « à jour » / « Mettre à jour » / « Installer » / « Se connecter », Task 10) ; mémoire par session et totale.
- `SessionHeader` : titre, « agent · projet · worktree agent/<nom> · affichée dans la fenêtre n », Détacher, Arrêter.
- `SessionSettingsPanel` : Mode de permission (modes annoncés par l'agent, libellés français connus), Accès au projet (faits : lecture de la copie, écriture dans la copie, secrets exclus, dossiers ajoutés), Règles (`RulesEditor` : Toujours / Demander / Jamais, ajout, suppression, portée), Serveurs MCP (interrupteurs, « Ajouter un serveur » → Réglages › MCP).
- `NewSessionDialog` : agent (détectés en premier ; absent → « Installer »), titre facultatif, mode, confiance du projet si nécessaire (carte « Ce projet configure l'agent » avec les commandes en clair).
- Barre d'état : sessions actives et permissions en attente (clic → tableau de bord).

- [ ] **Step 1:** tests TS `sessionsFilter::counts_and_groups_by_project`, `sessionsFilter::waiting_means_permission_or_review` → échouent → code → passent.
- [ ] **Step 2:** composants, disposition, menus contextuels.
- [ ] **Step 3: Vérifier** : trois sessions de faux agents sur deux projets dans deux fenêtres, filtres, arrêt, reprise, clôture (confirmation qui compte les fichiers à relire) ; capture 1440×900 comparée à `Agents.png` (clair et sombre) ; chaque écart corrigé.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(agents): tableau de bord des sessions, plan, modifications et reglages de session`

### Task 8: Relecture des propositions — 4b

**Files:**
- Create: `ui/src/agents/{ReviewSource.ts,reviewActions.ts,reviewActions.test.ts,AcceptedMarks.ts}`
- Modify: `ui/src/git/DiffPanel.tsx` (ou nom de la Phase 3 : source « session »), `ui/src/editor/EditorPanel.tsx` (marge des régions acceptées, onglet AGENT lecture seule), `ui/src/git/GitPanel.tsx` / vue de bloc (légende « Changement proposé par <agent>, session « <titre> » »), `ui/src/workbench/keymap.ts`

**Interfaces:**
- Source « session » du panneau Diff : gauche = copie de travail, droite = proposition (lecture seule des deux côtés) ; en-tête « <agent> · session « <titre> » », `+a −r`, liste des fichiers de la session ; par bloc : Accepter / Rejeter (`Alt+Maj+A` / `Alt+Maj+R`), conflit → « Garder la mienne » / « Prendre celle de l'agent » (confirmation qui nomme le texte remplacé) ; par fichier et « Tout accepter » / « Tout rejeter » ; « Le dire à l'agent » ; `F7` / `Maj+F7`.
- `reviewActions` (pur) : sélection → `proposals_apply` / `proposals_reject` ; transaction locale reçue pour un document ouvert dans cette fenêtre (annulable par `Ctrl+Z`), comme `applyEdit.ts`.
- Fichier créé par l'agent : onglet lecture seule avec la pastille AGENT (maquette `Main.png`), bandeau « Proposé par <agent> » + Accepter / Rejeter.
- Après acceptation : marque de marge sur les régions acceptées (clic → « Annuler l'acceptation », « Ouvrir la session ») ; légende du bloc dans la vue Git (maquette `Git.png`).
- Menus contextuels : ligne de fichier de la relecture (Accepter le fichier, Rejeter le fichier, Ouvrir, Ouvrir la version de l'agent, Copier le chemin), bloc (Accepter, Rejeter, Copier le texte proposé).

- [ ] **Step 1:** tests TS `reviewActions::accept_local_transaction_is_undoable`, `reviewActions::conflict_requires_explicit_choice` → échouent → code → passent.
- [ ] **Step 2:** source, actions, marques, légende, raccourcis.
- [ ] **Step 3: Vérifier** avec le faux agent sur une copie d'AbsintheIDE dans le scratchpad : accepter un bloc (document ouvert → `Ctrl+Z` le défait), rejeter un bloc (ne revient pas), modifier la région puis accepter → conflit, fichier créé accepté, fichier supprimé → corbeille ; légende dans le diff Git ; capture comparée à `Git.png` (zone du bloc) et à `Main.png` (carte) ; chaque écart corrigé.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(agents): relecture des propositions dans le diff, accepter ou rejeter par bloc et par fichier`

### Task 9: Points d'entrée — « Corriger avec l'agent », palette, message de commit — 4b

**Demande de l'auteur (2026-12-03)** : « Corriger avec l'agent » sur les diagnostics, avec le format `diagnosticText` de la Phase 2.

**Files:**
- Create: `ui/src/agents/{fixWithAgent.ts,fixWithAgent.test.ts,askAgent.ts}`
- Modify: `ui/src/lsp/{ProblemsPanel.tsx,codeActions.tsx (carte d'erreur et liste Alt+Entrée)}`, menus contextuels de l'éditeur et des onglets (Phase 2 Task 5c), `ui/src/palette/*` (onglet Agents, préfixe `#`), `ui/src/git/CommitBox.tsx` (« Rédiger le message avec un agent »), `ui/src/workbench/keymap.ts`

**Interfaces:**
- `fixWithAgent.ts` (pur) : `buildFixPrompt(diagnostics: LocatedDiagnostic[], root, readLines) -> ContentBlock[]` = consigne courte en français + `diagnosticText(...)` + pour chaque problème ±10 lignes numérotées en bloc de code (fusionnées si elles se recouvrent), plafond 200 problèmes / 2 000 lignes (au-delà : « … et n autres ») ; `targetSession(project, defaultAgent)` = session active prête du projet, sinon nouvelle (`Maj` au clic = choisir l'agent).
- Entrées : carte d'erreur (« Demander à <agent par défaut> de corriger », maquette `Main.png`), liste `Alt+Entrée` (même libellé, icône étincelle), ligne et fichier du panneau Problèmes, menus contextuels de l'éditeur, « Corriger tous les problèmes du fichier » (ligne de fichier de Problèmes, menu de l'onglet) ; raccourci `fixWithAgent` (`Alt+Maj+Entrée`, éditeur).
- `askAgent` (`Ctrl+Maj+K`) : ouvre le panneau Conversation, met la sélection en puce de contexte et le curseur dans le champ.
- Palette : onglet **Agents** et préfixe `#` (maquette `Palette.png`) : sessions (état), « Nouvelle session <agent> », « Demander à <agent> : <texte saisi> », « Corriger les problèmes du fichier ».
- Panneau Git : « Rédiger le message avec un agent » → message à une session (diff indexé en bloc de code) ; le dernier message de l'agent porte « Utiliser comme message du commit » (remplit le champ, rien n'est commité).

- [ ] **Step 1:** tests TS `fixWithAgent::prompt_uses_diagnostic_text_and_numbered_context`, `fixWithAgent::overlapping_contexts_are_merged_and_capped`, `fixWithAgent::targets_ready_session_else_new` → échouent → code → passent.
- [ ] **Step 2:** entrées, palette, Git, raccourcis, menus.
- [ ] **Step 3: Vérifier** sur une copie d'AbsintheIDE dans le scratchpad avec une erreur rust-analyzer réelle (`HANDOFF.md` : vrai rust-analyzer) et le faux agent qui « corrige » : message envoyé visible dans la conversation (format `diagnosticText`), proposition reçue, acceptée, diagnostic disparu ; palette `#` ; capture de la carte d'erreur comparée à `Main.png`.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(agents): corriger avec l'agent, onglet agents de la palette, message de commit redige par un agent`

### Task 10: Réglages › Agents et MCP, installation, connexion — 4c

**Files:**
- Create: `crates/agents/src/mcp.rs`, `crates/agents/tests/mcp.rs`, `ui/src/settings/{AgentsSettings.tsx,McpSettings.tsx}`
- Modify: `src-tauri/src/agents.rs`, `ui/src/settings/{SettingsPanel.tsx,ModulesPanel.tsx}`, `crates/core/src/settings.rs` (agent par défaut, sessions actives au plus, arrêt à l'inactivité)

**Interfaces:**
- `mcp` : `McpServer { name, transport: Stdio { command, args, env: Vec<(String, Value)> } | Http { url, headers: Vec<(String, Value)> } }`, `Value = Plain(String) | Secret { secret: String }` ; `load(global: &Path, project: &Path) -> Result<Vec<…>>` ; confiance du `.absinthe/mcp.toml` par empreinte (mécanisme de `run.toml`) ; `resolve(servers, secrets) -> Vec<acp::McpServer>` au lancement ; `import(agent) -> Vec<McpServer>` (`.mcp.json`, `~/.claude.json`, `~/.codex/config.toml`, `opencode.json` ; valeurs ressemblant à des jetons proposées pour le trousseau).
- Réglages › Agents : pour chaque agent de la table : état (`Detection`), version installée / dernière (« Vérifier les mises à jour » : registre npm, gardé 24 h), **Installer** (méthodes de la table : « sur le système » / « pour AbsintheIDE » ; commande exacte affichée, confirmation, terminal visible du cœur), **Mettre à jour**, **Se connecter** (commande de connexion dans un terminal visible), clé d'API facultative (trousseau ; champ masqué, « Supprimer »), chemin personnalisé ; agent par défaut ; agents personnalisés (nom, commande, arguments → `<config>/agents.toml`) ; sessions actives au plus ; arrêt à l'inactivité ; nettoyage des copies de sessions closes depuis 30 jours ; mention claire : pas de sandbox des commandes sous Windows.
- Réglages › MCP : listes globale et du projet, ajout / modification (valeurs secrètes → trousseau), « Importer depuis… », état de confiance du fichier du projet.
- Onglet « Modules » : adaptateurs `claude-agent-acp`, `codex-acp`.

- [ ] **Step 1 (Review Focus 8, 10) :** tests `mcp::untrusted_project_servers_need_confirmation`, `mcp::secret_values_are_keyring_references` (le fichier écrit ne contient que `{ secret = "…" }`), `mcp::resolve_injects_secrets_only_at_launch`, `mcp::import_claude_and_codex_configs` (fixtures) → échouent → code → passent.
- [ ] **Step 2:** commandes, écrans, onglet Modules.
- [ ] **Step 3: Vérifier** : Codex, OpenCode et Gemini CLI installés dans un préfixe npm du scratchpad avec un dossier personnel temporaire → « installé, non connecté », « Se connecter » ouvre un terminal visible (abandonné sans saisie) ; poignée de main ACP jusqu'à `session/new` / `auth_required` (tests `#[ignore]`, `ABSINTHE_TEST_AGENTS=1`) ; Claude Code de l'auteur : `claude --version` et `claude auth status` seulement ; module `claude-agent-acp` installé dans un dossier de données de test ; serveur MCP de test transmis au faux agent (vu dans `session/new`) ; captures des réglages, clair et sombre.
- [ ] **Step 4:** les 4 commandes ; **Commit** `feat(agents): reglages des agents et des serveurs mcp, installation et connexion confirmees`

### Task 11: Mesures et point de passage — 4c

- [ ] Mesures conception §11 sous Windows avec le faux agent (scénario de 2 000 blocs avec gros diffs, 200 fichiers changés, 10 sessions enregistrées) : mémoire par session côté IDE, défilement, latences fragment → affichage et permission → carte, création de copie de session, acceptation ; `docs/perf/phase4-windows.md` et gabarit macOS ; ADR 0006 complété si un budget change.
- [ ] `docs/checklists/phase4.md` (auteur) : une session complète par agent avec un vrai compte (Claude Code, Codex, OpenCode, Gemini CLI : installation, connexion, tour avec outil, permission, proposition acceptée, reprise), trace enregistrée (`ABSINTHE_AGENT_TRACE`) ajoutée aux scénarios de test ; macOS (Trousseau, `brew`, installeurs) ; mémoire avec 1 puis 3 sessions sur le Mac 8 Go ; captures finales comparées à `Agents.png`, `Main.png`, `Git.png`, `Palette.png` (clair, sombre).
- [ ] Mise à jour de `HANDOFF.md` et du statut dans `README.md`.
- [ ] **Commit** `docs(phase4): mesures et liste de verification`
