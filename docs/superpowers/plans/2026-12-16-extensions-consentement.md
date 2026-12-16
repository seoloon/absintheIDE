# Extensions, étape 1 : consentement à la carte et accès complet — plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** L'utilisateur coche une à une les autorisations d'une extension, peut accorder un « accès complet » signalé en rouge, et ses refus sont retenus.

**Architecture:** `Permissions` gagne `full` et des méthodes `allows_*` qui remplacent chaque contrôle direct ; le `Store` retient les refus et installe un sous-ensemble ; l'app montre une fenêtre à cases, confirme l'accès complet et permet d'accorder ou retirer chaque autorisation plus tard.

**Tech Stack:** Rust, wasmtime (hôte des extensions), GPUI (`gpui_kit`).

**Spec:** `docs/superpowers/specs/2026-12-16-extensions-acces-design.md` (§ 1 et 2 ; les autres paragraphes ont leurs propres plans).
Les nouvelles autorisations fines du § 2 (`network:localhost`, `fs:home`, `editor`, `tools`…) arrivent avec la porte qu'elles
ouvrent, dans les plans des étapes suivantes ; celui-ci pose `full` et le consentement.

## Global Constraints

- Textes en anglais et français (`locales/*.json`, `tr!`), clés nouvelles `rs.app.plugins.<clé>` ou `permissionText.<clé>`.
- Accès complet : **décoché par défaut**, en tête, en rouge, le cocher demande une confirmation ; texte : « Cette extension pourra tout faire sur votre ordinateur, comme un programme installé. »
- Une mise à jour ne redemande pas un refus ; seules les autorisations jamais vues reviennent.
- Le mode restreint s'applique aussi à l'accès complet (`run`, `open-terminal` refusés dans un projet non approuvé).
- Avec `full` : n'importe quel programme (nom du `PATH` ou chemin absolu), n'importe quel hôte HTTPS, tout le projet en lecture et écriture **y compris** `.git`, `.absinthe`, `.vscode`, `.husky`, les documents, les secrets.
- Builds : `CARGO_TARGET_DIR=D:/DEV/_build/absinthe CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`.

## Review Focus

- Mise à jour d'une extension dont l'utilisateur a refusé une autorisation → la fenêtre ne la redemande pas (test tâche 2).
- Accès complet retiré dans les réglages → l'extension perd aussitôt ce que seul `full` permettait (test tâche 1 via `only`).
- Paquet modifié entre la lecture du plan et l'installation → toujours refusé, refus compris (test tâche 2).
- Installation de plusieurs extensions à la fois (dépendances) → chacune reçoit ses propres cases (tâche 3, vérification dans l'app).
- Fenêtre de cases fermée par Échap → rien n'est installé (tâche 3).

---

### Task 1: `full` et les contrôles `allows_*`

**Files:**
- Modify: `crates/plugins/src/manifest.rs` (`Permissions`, `list`, `only`, validation des serveurs l. ~218)
- Modify: `crates/plugins/src/host.rs` (`documents`, `project_path`, `service`, `run`, `open_terminal`, `fetch` l. ~385)
- Modify: `crates/plugins/src/contributions.rs:224`, `crates/app/src/shell/plugins.rs:654,673`
- Test: `crates/plugins/tests/manifest.rs`, `crates/plugins/tests/host.rs`, `crates/plugins/tests/contributions.rs`

**Interfaces:**
- Produces, sur `Permissions` : `pub full: bool` (TOML `full = true`, `list()` écrit `"full"`, `only()` le garde si `"full"` est accordé) et
  `pub fn allows_process(&self, program: &str) -> bool`, `pub fn allows_host(&self, host: &str) -> bool` (insensible à la casse), `pub fn allows_fs(&self, access: &str) -> bool`, `pub fn allows_documents(&self, access: &str) -> bool`, `pub fn allows_secrets(&self) -> bool` — chacune `full || <règle actuelle>`.

- [ ] **Step 1: Tests**
  - `manifest.rs` : `full_is_listed_kept_only_when_granted_and_allows_everything` — un manifeste `[permissions] full = true` : `list() == ["full"]` ; `only(&{})` n'autorise plus `allows_process("git")` ; `only(&{"full"})` autorise `allows_process("git")`, `allows_host("any.org")`, `allows_fs("project:write")`, `allows_documents("write")`, `allows_secrets()`.
  - `host.rs` : `full_access_runs_any_program_and_writes_anywhere_in_the_project` — `load(&e, Permissions { full: true, ..Default::default() })` : `run git` ne contient pas `Denied` ; `write .git/config` réussit et le fichier existe.
  - `host.rs` : `full_access_still_respects_restricted_mode` — même chargement, hôte non approuvé (le helper `env()` permet de le régler, sinon ajouter un champ) : `run cargo` contient `untrusted`/le message de `rs.plugins.host.untrusted_project`.
  - `contributions.rs` : `a_server_with_full_access_needs_no_program_listed` — `[permissions] full = true` et un `[[server]] command = "anything"` : accepté.
- [ ] **Step 2: Lancer, vérifier l'échec** — `cargo test -p absinthe-plugins` → erreurs de compilation (`full`, `allows_*` inconnus).
- [ ] **Step 3: Écrire** `full` et `allows_*` ; remplacer chaque contrôle listé ci-dessus par la méthode. Dans `host.rs` : avec `full`, `run`/`open_terminal` acceptent un chemin absolu existant (sinon `find_program`) ; `project_path` ne refuse plus les dossiers de `configures_programs`. `module`/`package` restent refusés pour un `[[server]]` d'extension.
- [ ] **Step 4: Relancer** — `cargo test -p absinthe-plugins` → tout passe.
- [ ] **Step 5: Commit** — `feat(plugins): acces complet et controles par allows`.

### Task 2: Le Store retient les refus

**Files:**
- Modify: `crates/plugins/src/store.rs` (`State`, `Installed`, `plan`, `install`, `revoke`, nouveau `grant`)
- Test: `crates/plugins/tests/store.rs`

**Interfaces:**
- Produces : `State.refused: BTreeSet<String>` (serde par défaut vide : les `state.json` existants se lisent) ; `Plan.new_permissions` = demandées − accordées − refusées ;
  `install(&self, source: &Path, accepted: &[String])` accorde `new ∩ accepted` et refuse `new − accepted` (plus d'erreur « tout ou rien ») ;
  `revoke(id, permission)` retire de `granted` **et** ajoute à `refused` ; `pub fn grant(&self, id: &str, permission: &str) -> Result<(), String>` fait l'inverse (seulement si la version installée la demande) ;
  `pub fn refused(&self) -> Vec<String>` sur `Installed` (demandées par cette version et refusées).

- [ ] **Step 1: Tests** (helpers `folder`/`manifest` existants, deux hôtes réseau `"a.org","b.org"`)
  - `a_partial_install_grants_what_was_checked_and_remembers_the_rest` : `install(dir, &["network:a.org"])` → `granted().allows_host("a.org")`, pas `b.org` ; `refused() == ["network:b.org"]`.
  - `an_update_does_not_ask_again_what_was_refused` : après ce qui précède, une version 2 qui ajoute `"c.org"` → `plan().new_permissions == ["network:c.org"]`.
  - `revoke_then_grant_moves_a_permission_back_and_forth` : `revoke` → dans `refused()` ; `grant` → de nouveau autorisé ; `grant` d'une permission non demandée → `Err`.
  - `a_package_changed_after_its_plan_is_refused` : le test existant d'installation reste vert (adapter s'il exigeait l'erreur « permission non acceptée »).
- [ ] **Step 2: Lancer, vérifier l'échec** — `cargo test -p absinthe-plugins --test store` → échecs / compilation.
- [ ] **Step 3: Écrire** les changements ; le contrôle « le paquet a changé » compte une permission comme connue si elle est accordée **ou** refusée.
- [ ] **Step 4: Relancer** — `cargo test -p absinthe-plugins` → tout passe.
- [ ] **Step 5: Commit** — `feat(plugins): les refus d'autorisation sont retenus`.

### Task 3: Les cases, l'accès complet et la page de l'extension

**Files:**
- Modify: `crates/app/src/ui/dialog.rs` (nouvelle sorte `Choose`)
- Modify: `crates/app/src/settings/plugins.rs` (fenêtre d'installation l. ~230-255, section « Autorisations » l. ~480, page du catalogue l. ~526, liste)
- Modify: `crates/app/src/shell/plugins.rs` (`Change::Grant`, `PluginView.refused`)
- Modify: `crates/app/src/plugins.rs` (`permission_text("full")`)
- Modify: `locales/en.json`, `locales/fr.json`, `docs/book/src/plugins-write.md` (section des autorisations)

**Interfaces:**
- Consumes : `Store::grant`, `Installed::refused`, `Permissions.full` (tâches 1, 2).
- Produces : `pub struct Choice { pub label: String, pub checked: bool, pub danger: bool }`, `pub struct Choose { pub title: String, pub body: Option<String>, pub items: Vec<Choice>, pub confirm_label: String }`, `pub fn choose(opts: Choose, window: &mut Window, cx: &mut App) -> oneshot::Receiver<Option<Vec<bool>>>` (`None` : annulé/Échap) ; `Change::Grant { id: String, permission: String }`.

- [ ] **Step 1: Fenêtre à cases** dans `dialog.rs`, dessinée comme `Confirm` (même file d'attente, mêmes touches), une `checkbox` par élément, `danger` en `theme.danger`.
- [ ] **Step 2: Installation** : remplacer le `confirm` par `choose`. Éléments, par extension prévue (préfixés de son nom s'il y en a plusieurs) : `full` d'abord (non cochée, `danger`), puis les autres (cochées). Si `full` est cochée → `confirm` destructif `rs.app.plugins.full_access_confirm` ; « Annuler » revient à l'installation sans `full`. `accepted` = éléments cochés de cette extension.
- [ ] **Step 3: Page de l'extension** : la section liste les autorisations demandées ; accordée → lien `pluginsPanel.remove` (`Change::Revoke`) ; refusée → texte atténué + lien `rs.app.plugins.grant` (`Change::Grant`, avec la même confirmation pour `full`). Ligne `full` en `theme.danger`. Badge `rs.app.plugins.full_access` en rouge dans l'en-tête de la page installée, de la page du catalogue et des lignes de liste quand `full` est demandé.
- [ ] **Step 4: Textes** : `permissionText.full_access` (« Tout faire sur cet ordinateur, comme un programme installé » / « Do anything on this computer, like an installed program »), `rs.app.plugins.full_access` (« Accès complet » / « Full access »), `rs.app.plugins.full_access_confirm` (texte des contraintes globales), `rs.app.plugins.grant` (« Accorder » / « Grant »). Guide : `full`, cases à l'installation, refus retenus.
- [ ] **Step 5: Vérifier** — `cargo test -p absinthe-i18n` et `cargo clippy -p absinthe-app` (aucun nouvel avertissement).
- [ ] **Step 6: Voir dans l'app** (dossier de données à part, `ABSINTHE_DATA_DIR`) avec une extension de dossier dont le manifeste demande `full` et deux hôtes : décocher un hôte, cocher `full` → confirmation ; installer ; la page montre l'hôte refusé avec « Accorder » et le badge rouge ; « Accorder » puis « Retirer » fonctionnent ; Échap sur la fenêtre n'installe rien.
- [ ] **Step 7: Commit** — `feat(plugins): autorisations a la carte et acces complet`.
