# Panneaux d'extension : mises à jour partielles — plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans (ou subagent-driven-development). Les étapes se cochent (`- [ ]`).

**Goal:** Une extension n'envoie que ce qui change, et le dessin des grandes listes ne coûte que les lignes visibles.

**Architecture:** Le modèle des mises à jour (`Op`, `apply`) vit dans `crates/plugin-ui`, partagé par l'application et la bibliothèque des extensions. L'application garde la vue, y applique les opérations et la revérifie. `list`, `table`, `tree` et `log` passent par `uniform_list`. Le WIT ne change pas.

**Tech Stack:** Rust, GPUI (`gpui_kit`), serde_json.

**Spec:** `docs/superpowers/specs/2026-12-24-panneaux-mises-a-jour-design.md`

## Global Constraints
- Texte d'interface en anglais ET en français (`locales/*.json`, `tr!`) ; vérifié par `cargo test -p absinthe-i18n`.
- Vues complètes et extensions 1.0 à 1.2 inchangées ; `API_VERSION` passe à 1.3.0.
- Seuil de virtualisation : plus de 200 lignes ; hauteur 400 px, ou la place restante avec `fill`.
- Limites : 50 000 éléments ; journal 10 000 lignes et 4 Mio gardés ; message 4 Mio ; `post-to-panel` 1 Mio.
- Aucune dépendance nouvelle ; `plugin-ui` compile pour `wasm32-wasip2`.
- `CARGO_TARGET_DIR=D:\DEV\_build\absinthe`. Commits locaux, aucun push.

## Review Focus
1. Une valeur donnée par la vue, identique à la précédente, après que l'utilisateur a tapé (vider un champ par `value = ""`) : elle doit être réappliquée. (tâche 5)
2. Une mise à jour qui arrive avant la première vue, ou après réouverture du panneau : resynchronisation, pas d'erreur. (tâche 4)
3. `append` vers un `id` absent ou d'un autre genre : refusé, vue intacte. (tâche 3)
4. Chemin hors bornes ou traversant un élément sans enfants : refusé, vue intacte, même si les opérations précédentes étaient bonnes. (tâche 3)
5. Flot de journal au-delà des limites : les premières lignes tombent, pas de refus. (tâche 3)

---

### Task 1: Mesure de départ

**Files:** Modify `crates/plugins/src/view.rs` (test), `crates/app/src/plugins/panel.rs` ; Create `docs/superpowers/plans/2026-12-24-panneaux-mesures.md`.

- [ ] **Step 1:** Test `#[ignore] fn bench_views()` : une vue de 1 600 lignes × 2 cellules (sous la limite actuelle) ; affiche (`eprintln!`) la durée moyenne de 50 `parse`.
- [ ] **Step 2:** Sous `ABSINTHE_PANEL_TIMING`, `PluginPanel::render` note `Instant::now()` et journalise (`tracing::info!`) la durée jusqu'à `window.on_next_frame`.
- [ ] **Step 3:** `cargo test -p absinthe-plugins --release bench_views -- --ignored --nocapture`, puis l'app (`scripts/test/driver.ps1`, `ABSINTHE_DATA_DIR` jetable) avec une table de 1 600 lignes dans `ui-gallery`. Écrire les deux chiffres dans le fichier de mesures.
- [ ] **Step 4:** Commit `test(plugins): mesure des vues de panneaux`.

### Task 2: Virtualisation et identités stables

**Files:** Modify `crates/plugin-ui/src/{lib,build}.rs`, `crates/plugins/src/view.rs`, `crates/app/src/plugins/{draw,panel}.rs`.

**Interfaces — Produces:**
- `fill: bool` (serde default) sur `Node::List`, `Table`, `Tree` ; `Node::fill(self) -> Self` l'accepte.
- `view::MAX_NODES = 50_000`.
- `draw::scrolls(rows: usize) -> bool` (`rows > 200`) ; `draw::flatten(items: &[TreeItem]) -> Vec<(usize /*depth*/, TreeItem sans enfants)>`, branches fermées omises.
- `draw::element_key(path: &[usize], id: Option<&str>) -> SharedString` : `id` s'il existe, sinon le chemin (`"0.2.1"`).

- [ ] **Step 1:** Tests : `long_lists_scroll_by_themselves` (`!scrolls(200) && scrolls(201)`) ; `a_closed_branch_is_not_listed` (arbre a{b{c}}, `b` fermé → `[(0,a),(1,b)]`) ; `an_element_keeps_its_key` (`element_key(&[0,1], Some("q")) == element_key(&[5], Some("q"))`) ; dans `view.rs`, `an_invalid_view_says_why` passe à 50 001 séparateurs.
- [ ] **Step 2:** `cargo test -p absinthe-app -p absinthe-plugins` → FAIL.
- [ ] **Step 3:** Implémenter. Les clés positionnelles `at`/`key` de `draw.rs` deviennent `element_key` (les clés par ligne la combinent à l'id de la ligne). Au-delà du seuil : `uniform_list` avec `cx.entity()` dans la fermeture, comme `db/console.rs:511` ; hauteurs : liste 26 px, table 28 px, arbre 24 px. L'arbre aplati est calculé dans `show`, pas à chaque rendu.
- [ ] **Step 4:** Tests → PASS. Dans l'app : table de 1 600 lignes, défilement, sélection, menu contextuel, arbre ouvert et fermé ; rejouer la mesure de rendu et l'ajouter au fichier.
- [ ] **Step 5:** Commit `feat(plugins): listes virtualisees et identites stables dans les panneaux`.

### Task 3: Journal et modèle des mises à jour

**Files:** Create `crates/plugin-ui/src/patch.rs` ; Modify `crates/plugin-ui/src/{lib,build}.rs`, `crates/app/src/plugins/{draw,panel}.rs`.

**Interfaces — Produces:**
```rust
Node::Log { id: String, lines: Vec<String>, follow: bool /* défaut true */, fill: bool }
pub fn log<'a>(id: impl Into<String>, lines: impl IntoIterator<Item = &'a str>) -> Node
View { items, style, rev: Option<u64> }
pub struct Patch { pub base: u64, pub rev: u64, pub patch: Vec<Op> }
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Op { Replace { at: Vec<usize>, node: Node }, Insert { at: Vec<usize>, node: Node }, Remove { at: Vec<usize> },
    Append { id: String, lines: Vec<String>, rows: Vec<TableRow>, items: Vec<Item> } } // listes vides omises
pub fn apply(view: &mut View, patch: &Patch) -> Result<(), &'static str>  // sur une copie jetée en cas d'erreur
pub fn trim_logs(view: &mut View)  // 10 000 lignes et 4 Mio par journal, les premières tombent
```
`apply` refuse : `view.rev != Some(base)`, chemin vide ou hors bornes, passage par un élément sans enfants (`div`, `row`, `column`, `split` en ont), `id` d'`append` absent ou dont le genre ne prend pas le champ fourni. Il appelle `trim_logs` et pose `rev`.

- [ ] **Step 1:** Tests dans `patch.rs` : `each_operation_changes_its_place` (les quatre) ; `a_wrong_base_is_refused` (rev absent et rev différent) ; `a_wrong_path_is_refused` (`[9]`, `[]`, à travers un `text`) ; `append_needs_the_right_element` (absent ; `rows` vers un `log`) ; `the_oldest_log_lines_go` (10 005 lignes → 10 000, la première est la 6e ; et plus de 4 Mio).
- [ ] **Step 2:** `cargo test -p absinthe-plugin-ui` → FAIL.
- [ ] **Step 3:** Implémenter ; dessiner `log` : chasse fixe 12 px, lignes de 18 px, toujours en `uniform_list`, suit la fin si `follow` et que l'utilisateur est en bas. `// shortcut:` les lignes trop longues sont coupées, pas de défilement horizontal.
- [ ] **Step 4:** → PASS ; `cargo test -p absinthe-app` compile et passe.
- [ ] **Step 5:** Commit `feat(plugins): journal et operations de mise a jour des vues`.

### Task 4: L'application applique les mises à jour

**Files:** Modify `crates/plugins/src/{view.rs,manifest.rs}`, `crates/app/src/plugins/panel.rs`, `locales/{en,fr}.json`.

**Interfaces — Consumes:** `Patch`, `apply`, `trim_logs`. **Produces:**
```rust
pub struct Received { pub view: View, pub brought: Vec<Node>, pub whole: bool }
pub enum Refused { Resync(String), Invalid(String) }
pub fn receive(current: &View, json: &str) -> Result<Received, Refused>  // remplace `parse` dans `show`
pub fn settle(nodes: &[Node], kept: &mut BTreeMap<String, String>)       // avant : &View
```
Une chaîne portant `patch` est une mise à jour : copie de `current`, `apply`, mêmes vérifications qu'une vue complète. Ses refus sont `Resync` ; une vue complète fautive est `Invalid`. `brought` : les nœuds de la vue complète, ou ceux des `replace` et `insert`.

- [ ] **Step 1:** Tests `view.rs` : `a_patch_before_any_view_asks_again` (`receive(&View::default(), …)` → `Resync`) ; `a_refused_patch_leaves_the_view` (2e opération fausse) ; `patches_cannot_pass_the_limits` (`append` au-delà de 50 000 → `Resync`) ; `only_what_was_brought_sets_states` (champ à `value:"a"` gardé, utilisateur tape `b`, patch ailleurs → reste `b`).
- [ ] **Step 2:** `cargo test -p absinthe-plugins` → FAIL.
- [ ] **Step 3:** Implémenter. Dans `PluginPanel` : champ `refused: bool` ; sur `Resync`, envoyer `Event::new("open", "")` et journaliser ; si `refused` l'était déjà, afficher l'erreur sans renvoyer. Une vue complète acceptée le remet à faux. `API_VERSION = 1.3.0`.
- [ ] **Step 4:** `cargo test -p absinthe-plugins -p absinthe-app -p absinthe-i18n` → PASS.
- [ ] **Step 5:** Commit `feat(plugins): mises a jour partielles des panneaux (API 1.3)`.

### Task 5: `Panel` dans la bibliothèque des extensions

**Files:** Modify `crates/plugin-ui/src/{lib,patch}.rs`.

**Interfaces — Consumes:** `Patch`, `Op`, `apply`. **Produces:**
```rust
pub struct Panel { /* dernière vue, rev, valeurs connues */ }
impl Panel {
    pub const fn new() -> Self;
    pub fn answer(&mut self, view: View, event: &Event) -> String;  // complète à `open` ou la première fois
    pub fn update(&mut self, view: View) -> String;
    pub fn append(&mut self, id: &str, lines: impl IntoIterator<Item = String>) -> String;  // journal
}
```
Différence : style de vue différent → vue complète. Sinon, rang par rang : égaux → rien ; même conteneur aux mêmes attributs → descendre ; sinon `replace`. Ajouts en `insert` à la fin, retraits en `remove` du dernier au premier. Un élément qui donne un état (`value`, `checked`, `selected`) différent de la valeur connue (`event.values`) est remplacé même s'il n'a pas changé. Si la mise à jour est plus longue que la vue complète, envoyer la vue complète.

- [ ] **Step 1:** Tests : `applying_the_answer_gives_the_view` (ajout, retrait, changement profond : `apply` sur l'ancienne == nouvelle) ; `open_answers_a_whole_view` ; `one_text_is_one_operation` ; `a_state_given_again_is_sent_again` (champ `value:""`, `event.values` = `"tapé"` → un `replace`) ; `append_keeps_the_copy` (après `append`, `update` de la vue équivalente n'envoie aucune opération) ; `a_bigger_patch_is_sent_whole`.
- [ ] **Step 2:** `cargo test -p absinthe-plugin-ui` → FAIL.
- [ ] **Step 3:** Implémenter.
- [ ] **Step 4:** → PASS ; `cargo build -p absinthe-plugin-ui --target wasm32-wasip2`.
- [ ] **Step 5:** Commit `feat(plugins): Panel envoie les differences`.

### Task 6: Galerie, guide, mesure finale

**Files:** Modify `examples/plugins/ui-gallery/{absinthe-plugin.toml,src/lib.rs}`, `docs/book/src/{plugins-guide,plugins-write}.md`, le fichier de mesures.

- [ ] **Step 1:** `ui-gallery` : `api = "^1.3"`, réponses par `Panel`, un onglet « console » (bouton qui ajoute 1 000 lignes) et une table de 10 000 cellules.
- [ ] **Step 2:** Guide (anglais) : `Panel`, format des mises à jour pour les autres langages, `log`, `fill`, limites.
- [ ] **Step 3:** `cargo test --workspace` ; les tests d'exemples passent (échecs connus : `a_connection_talks_both_ways`, `shells_start_with_the_default`).
- [ ] **Step 4:** Dans l'app : changer un texte à côté de la grande table (visé < 16 ms), console, défilement, FR et EN, clair et sombre. Chiffres dans le fichier de mesures, y compris si l'objectif est manqué.
- [ ] **Step 5:** Commit `docs(plugins): mises a jour partielles et journal`.
