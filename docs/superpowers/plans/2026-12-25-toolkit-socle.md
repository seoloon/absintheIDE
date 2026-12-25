# Toolkit, lot 1 (le socle) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Les panneaux d'extension gagnent popover, menu, dialogue, repli, survol et focus, texte riche et liste virtualisée libre (API 1.4).

**Architecture:** Nouveaux nœuds dans `crates/plugin-ui` (un seul accès aux enfants : `Node::items`), gardés par `crates/plugins/src/view.rs` (entrée non fiable), dessinés par `crates/app/src/plugins/` avec le moteur de menus et l'allure de la modale de l'application. Ce qui n'est que de l'affichage (ouvrir, replier) reste dans l'application.

**Tech Stack:** Rust, GPUI (`gpui_kit`), serde, composants WebAssembly.

**Spec:** `docs/superpowers/specs/2026-12-24-toolkit-socle-design.md`

## Global Constraints

- API **1.4.0** ; aucune extension existante ne change de comportement.
- Limites : 5 000 dessinés, 50 000 au total, profondeur 16, 4 MiB par message ; contenu fermé compté ; `virtual` : 50 lignes à la taille de la plus grosse ; menu : 100 entrées, sous-menus compris ; `rich` : 1 000 fragments ; `row_height` de 16 à 400.
- Aucun widget brut : surfaces des menus et de la modale de l'application, maquettes `docs/design`.
- Tout texte d'interface en anglais **et** en français (`locales/en.json`, `locales/fr.json`) ; guide en anglais.
- `CARGO_TARGET_DIR=D:\DEV\_build\absinthe` ; tests avec `-j 4` ; `git checkout -- examples/plugins/notes-panel/Cargo.lock` après les tests.
- Application vérifiée avec `scripts/test/driver.ps1`, un `ABSINTHE_DATA_DIR` de brouillon, captures de la seule fenêtre de l'application. Pas de push.

## Review Focus

1. Un popover contenant une liste déroulante : choisir une option ne ferme pas le popover et ne perd pas le choix (tâche 4, à l'écran).
2. Une mise à jour qui remplace ou retire un dialogue ouvert : il se ferme ou reste proprement, et le texte tapé dans un champ du dialogue est gardé (tâche 4, à l'écran).
3. Un popover et un champ de même `id` : la valeur du champ n'est pas écrasée par `"true"`/`"false"` (tâche 2, test).
4. Un dialogue plus haut que la fenêtre : son contenu défile, l'en-tête et × restent visibles (tâche 4, à l'écran).
5. Des lignes ajoutées à une liste virtuelle pendant que l'utilisateur est remonté : la position ne bouge pas (tâche 5, à l'écran).

---

### Task 1: Types, SDK et mises à jour partielles

**Files:**
- Modify: `crates/plugin-ui/src/lib.rs`, `build.rs`, `patch.rs`

**Interfaces — Produces:**

```rust
// lib.rs, dans Node (serde "type" en minuscules, deny_unknown_fields, défauts omis à l'écriture)
Popover { id: String, trigger: Box<Node>, items: Vec<Node>, open: Option<bool>, change: bool },
Menu { id: String, trigger: Box<Node>, entries: Vec<MenuEntry> },
Dialog { id: String, title: String, items: Vec<Node>, trigger: Option<Box<Node>>, open: Option<bool>, change: bool },
Collapsible { id: String, title: String, items: Vec<Node>, open: Option<bool>, change: bool },
Rich { id: Option<String>, spans: Vec<Span> },
Virtual { id: String, row_height: f32, rows: Vec<Node>, fill: bool },
// Div : on_hover: bool, on_focus: bool
pub struct MenuEntry { id: String, label: String, icon: Option<String>, danger: bool, disabled: bool, checked: Option<bool>, separator: bool, entries: Vec<MenuEntry> }
pub struct Span { text: String, color: Option<String>, bg: Option<String>, bold: bool, italic: bool, underline: bool, strikethrough: bool, mono: bool, click: Option<String>, link: Option<String> }
impl Node {
    pub fn items(&self) -> &[Node];                  // Div, Row, Column, Split, Popover, Dialog, Collapsible, Virtual (rows)
    pub fn items_mut(&mut self) -> Option<&mut Vec<Node>>;
}
// patch.rs : Op::Append gagne `nodes: Vec<Node>` (pour Virtual)
// build.rs
pub fn popover(id, trigger: Node, items) -> Node;   pub fn menu(id, trigger: Node, entries) -> Node;
pub fn entry(id, label) -> MenuEntry;               pub fn separator_entry() -> MenuEntry;
pub fn dialog(id, title, items) -> Node;            pub fn collapsible(id, title, items) -> Node;
pub fn span(text) -> Span;                          pub fn rich(spans) -> Node;
pub fn virtual_list(id, row_height: f32, rows) -> Node;
// MenuEntry : .icon() .danger() .disabled(bool) .checked(bool) .entries([..])
// Span : .color() .bg() .bold() .italic() .underline() .strikethrough() .mono() .click() .link()
// Node : .open(bool), .with_trigger(Node) (Dialog), .id() (Rich) ; .on_change() et .fill() étendus
// Div : .on_hover(), .on_focus()
```

`items()` remplace `children`, `inside` et la récursion de `logs` dans `patch.rs` : aucune autre liste des conteneurs ne reste dans ce crate. `trigger` n'est pas un enfant (un bouton n'a pas d'état).

- [ ] **Step 1: Tests** (`lib.rs` et `patch.rs`)

```rust
#[test]
fn the_new_elements_are_read_back() {
    let built = view([
        popover("p", button("pb", "More"), [text("a")]).on_change(),
        menu("m", button("mb", "File"), [entry("new", "New").icon("plus"), separator_entry(), entry("more", "More").entries([entry("x", "X").checked(true)])]),
        dialog("d", "Delete?", [text("sure")]).with_trigger(button("db", "Delete").danger()).open(true),
        collapsible("c", "Network", [input("host")]),
        rich([span("3 errors").color("danger").click("errors"), span("main.rs").mono()]).id("r"),
        virtual_list("v", 28., [row([text("1")])]).fill(),
        div().id("h").on_hover().on_focus().into(),
    ]);
    assert_eq!(serde_json::from_str::<View>(&built.to_json()).unwrap(), built);
}
```

Dans `patch.rs` :
- `paths_go_through_the_new_containers` : sur `view([collapsible("c","t",[text("a")]), virtual_list("v",28.,[text("0")])])` avec `rev` 1, appliquer `Replace{at:[0,0]}`, `Replace{at:[1,0]}` et `Append{id:"v", nodes:[text("1")]}` ; la vue vaut l'attendue.
- `appended_rows_are_bounded_in_depth` : `Append` d'un nœud de 20 `column` imbriquées → `Err`.
- `panel_sends_only_the_changed_row` : `Panel::answer` puis `update` avec une ligne changée sur 100 → le message contient `"op":"replace"` et `"at":[0,7]`.
- `an_open_dialog_the_user_closed_is_sent_again` : `answer(open)`, puis un événement dont `values["d"] == "false"` et la même vue avec `.open(true)` → le patch remplace le dialogue.
- `a_log_in_a_dialog_is_trimmed` : 10 005 lignes dans `dialog` → 10 000 après `trim_logs`.

- [ ] **Step 2:** `cargo test -j 4 -p absinthe-plugin-ui` → échec de compilation (`popover` inconnu).
- [ ] **Step 3: Implémenter.** `given()` rend `(id, "true"/"false")` pour `Popover`, `Dialog`, `Collapsible` dont `open` est donné. `shell()` couvre les quatre nouveaux conteneurs ; `compare` ne descend dans un conteneur que si `!(given(b) diffère de kept)`, sinon il le remplace. `growing` accepte `Virtual`. `only_logs` exige aussi `nodes` vide. `apply` borne la profondeur des `nodes` ajoutés comme celle d'un `Replace` à `[chemin, i]`.
- [ ] **Step 4:** `cargo test -j 4 -p absinthe-plugin-ui` → tout passe ; `cargo build -p absinthe-plugin-ui --target wasm32-wasip2` → réussit.
- [ ] **Step 5:** `git commit -am "feat(plugin-ui): popover, menu, dialogue, repli, texte riche, liste virtuelle"`

### Task 2: Limites, états et API 1.4

**Files:**
- Modify: `crates/plugins/src/view.rs`, `crates/plugins/src/manifest.rs` (`Version::new(1, 4, 0)`), `crates/plugins/tests/manifest.rs`

**Interfaces:**
- Consumes: `Node::items`, les nouveaux nœuds.
- Produces:

```rust
impl Event { pub fn gesture(&self) -> bool } // by_user() || name == "change" || name == "key"
/// Les états donnés remplacent les gardés ; `open` d'un popover ou d'un dialogue va dans `shown`
/// (jamais sur le disque) et n'ouvre que si `gesture`.
pub fn settle(nodes: &[Node], kept: &mut BTreeMap<String, String>, shown: &mut BTreeMap<String, String>, gesture: bool);
```

- [ ] **Step 1: Tests** (`view.rs`)
  - `floating_content_counts_and_cannot_nest` : 5 001 `text` dans un popover fermé → `Err` ; `popover` dans `dialog`, `dialog` dans `popover` (même sous un `column`) → `Err` ; `menu` et `select` dans un `popover` → `Ok` ; `trigger` qui n'est pas un `button` → `Err` ; 20 niveaux dans un dialogue → `Err`.
  - `a_virtual_list_counts_its_largest_row` : 10 000 lignes `row` de 3 `text` → `Ok` ; lignes de 100 `text` (50 × 101 > 5 000) → `Err` ; 13 000 lignes de 3 `text` (> 50 000) → `Err` ; une ligne contenant `input`, `image`, `canvas`, `list`, `virtual` ou `popover` → `Err` ; `row_height` 15 ou 401 → `Err` ; une ligne refusée **ajoutée par patch** → `Refused::Resync`.
  - `menus_and_rich_text_are_bounded` : 101 entrées en comptant un sous-menu → `Err` ; entrée sans `id` ni `separator` → `Err` ; 1 001 `span` → `Err`.
  - `hover_and_focus_need_an_id` : `div().on_hover()` sans id → `Err`.
  - `opening_takes_a_gesture` : `dialog("d",..).open(true)` avec `gesture=false` → `shown` vide ; `true` → `"true"` ; `open(false)` avec `gesture=false` → `"false"` ; `collapsible(..).open(true)` avec `gesture=false` → `kept["c"] == "true"`.
  - `a_popover_does_not_overwrite_a_field` : `popover("q",..).open(true)` et `input("q").value("x")` → `kept["q"] == "x"`.
  - `waiting_hovers_replace_each_other` : `Event::new("hover","h").item("enter").superseded_by(&Event::new("hover","h").item("leave"))` ; `hover`, `focus`, `blur` : `!gesture()`.
- [ ] **Step 2:** `cargo test -j 4 -p absinthe-plugins --lib view` → échec de compilation.
- [ ] **Step 3: Implémenter.** `check` prend un drapeau « déjà flottant » et un drapeau « dans une ligne » (liste blanche de la spec) ; pour `Virtual`, chaque ligne est comptée à part (total additionné, dessiné = `min(rows, 50) × max`). `inside` disparaît au profit de `Node::items`.
- [ ] **Step 4:** `cargo test -j 4 -p absinthe-plugins` → tout passe (l'appelant `settle` de l'application est corrigé à la tâche 3 ; `cargo test` de ce crate seul n'en dépend pas).
- [ ] **Step 5:** `git commit -am "feat(plugins): API 1.4 ; limites et ouverture des nouveaux elements"`

### Task 3: Repli, texte riche, menu, survol et focus (dessin)

**Files:**
- Modify: `crates/app/src/plugins/draw.rs`, `panel.rs`, `crates/app/src/ui/menu.rs` (`Entry::Item.svg: Option<SharedString>`)

**Interfaces:**
- Consumes: `settle(.., shown, gesture)`, `Event::gesture`.
- Produces: `PluginPanel.shown: BTreeMap<String,String>` (popovers et dialogues) ; `PluginPanel::show(&mut self, json, opening, gesture: bool, window, cx)` ; `PluginPanel::toggle(&mut self, id, open: bool, floating: bool, change: bool, window, cx)`.

`next` retient `event.gesture()` pour la réponse ; `post-to-panel` (`workbench/plugins.rs`) passe `false`. Les valeurs envoyées à l'extension sont `shown` puis `values` par-dessus (le champ gagne). `shown` est purgé des `id` absents de la vue. `found` et `shown_trees` passent par `Node::items`.

- `collapsible` : en-tête avec le chevron des arbres, `toggle` au clic, contenu dessiné seulement si `values[id] == "true"`.
- `rich` : `StyledText::with_runs` dans un `InteractiveText` ; `click` envoie `Event::new("click", id ou "").item(x)` ; `link` passe par `open_link` et est souligné en couleur d'accent.
- `menu` : `menu::dropdown` ; `checked` → `Entry::Check`, sous-menus → `Entry::Submenu`, `separator` → `Entry::Separator` ; choix : `Event::new("menu", id).item(entrée)`. Icône : `tabler/<nom>.svg` si `crates::icons::tabler` la connaît.
- `on_hover` : `el.on_hover` → `hover` / `enter`|`leave` ; `on_focus` : `FocusHandle` créé dans `show`, abonnements `on_focus_in` / `on_focus_out` → `focus` / `blur`.

- [ ] **Step 1: Test** dans `draw.rs` : `runs_cover_the_text` — `spans_runs(&[span("ab").click("x"), span("cd")])` rend le texte `"abcd"`, deux longueurs `[2, 2]` et les plages cliquables `[(0..2, "x")]`.
- [ ] **Step 2:** `cargo test -j 4 -p absinthe-app runs_cover` → échec de compilation.
- [ ] **Step 3: Implémenter** les points ci-dessus.
- [ ] **Step 4:** `cargo test -j 4 -p absinthe-app -p absinthe-plugins` → tout passe ; `cargo build -j 4 -p absinthe-app` sans avertissement nouveau.
- [ ] **Step 5:** `git commit -am "feat(plugins): repli, texte riche, menus, survol et focus dans les panneaux"`

### Task 4: Popover et dialogue

**Files:**
- Create: `crates/app/src/plugins/float.rs`
- Modify: `crates/app/src/plugins/draw.rs`, `panel.rs`, `crates/app/src/ui/modal.rs` (la surface de la modale devient `pub fn surface(width, cx) -> Div`, utilisée par les deux), `crates/app/src/ui/menu.rs` (`pub fn is_open(window, cx) -> bool`)

**Interfaces:**
- Consumes: `shown`, `toggle`.
- Produces: `float::popover(...)` et `float::dialog(...)`, appelées par `draw`.

- Popover : sous son bouton, `deferred(anchored().snap_to_window_with_margin(px(8.)))`, surface des menus. Fermé par Échap, un clic dehors (ni sur son bouton, ni tant qu'un menu est ouvert) ou son bouton.
- Dialogue : `deferred` plein écran dessiné par le panneau, fond noir 60 %, `modal::surface`, `key_context("AbModal")` + `on_action(Close)`, focus pris à l'ouverture et rendu à la fermeture. En-tête : **nom de l'extension** (celui du manifeste, petit, atténué) au-dessus du `title`, et ×. Contenu défilant, hauteur 80 % de la fenêtre au plus. Un seul dessiné : le premier ouvert dans l'ordre de la vue.
- `BasePanel::set_active(false)` ferme popovers et dialogue (et envoie `change` s'il est demandé). Extension désactivée : `shown` vidé.

- [ ] **Step 1: Test** dans `panel.rs` : `only_known_floating_states_are_kept` — `prune_shown(&view, &mut shown)` retire les `id` absents et garde un popover présent sous un `collapsible`.
- [ ] **Step 2:** `cargo test -j 4 -p absinthe-app only_known_floating` → échec de compilation.
- [ ] **Step 3: Implémenter.**
- [ ] **Step 4:** `cargo test -j 4 -p absinthe-app -p absinthe-i18n` → tout passe.
- [ ] **Step 5:** `git commit -am "feat(plugins): popovers et dialogues des panneaux"`

(Vérification à l'écran à la tâche 6, avec la galerie : Review Focus 1, 2 et 4.)

### Task 5: Liste virtualisée libre

**Files:**
- Modify: `crates/app/src/plugins/draw.rs`, `panel.rs`

**Interfaces:** Consumes `Node::Virtual`, `PluginPanel::long`.

`virtual` utilise `long(id, path, rows.len(), fill, cx)` quel que soit le nombre de lignes ; `row` gagne le cas `Virtual` : une boîte de `row_height`, `overflow_hidden`, contenant `self.node(&rows[i], [path.., i], false, cx)`. `show` enregistre son défilement comme pour une liste.

- [ ] **Step 1:** Le modèle est couvert par les tâches 1 et 2 ; le dessin se vérifie à l'écran (tâche 6). `cargo test -j 4 -p absinthe-app` après implémentation.
- [ ] **Step 2: Implémenter.**
- [ ] **Step 3:** `git commit -am "feat(plugins): liste virtualisee a contenu libre"`

### Task 6: Galerie, guide, mesure et vérification à l'écran

**Files:**
- Modify: `examples/plugins/ui-gallery/{src/lib.rs, absinthe-plugin.toml (api "^1.4", version "1.2.0"), README.md, Cargo.lock}`, `docs/book/src/plugins-guide.md`, `plugins-write.md`

- [ ] **Step 1:** Nouvel onglet « Overlays » : popover (avec une liste déroulante et un champ), menu (sous-menu, coché, désactivé, danger), dialogue ouvert par son bouton, dialogue plus haut que la fenêtre, dialogue ouvert par la réponse à un clic, repli, texte riche (clic et lien), boîte `on_hover`/`on_focus` qui écrit l'événement reçu, liste virtuelle de 10 000 lignes avec bouton « Add 100 rows ».
- [ ] **Step 2:** Construire l'extension (`cargo build --release --target wasm32-wasip2` dans son dossier) et l'application en release ; l'installer dans le `ABSINTHE_DATA_DIR` de brouillon.
- [ ] **Step 3: À l'écran**, thèmes sombre et clair, en français, à la souris puis au clavier (Échap, ↑/↓ des menus), à côté des maquettes : chaque brique, puis Review Focus 1, 2, 4 et 5. Attendu : aucune perte de saisie, rien hors de la fenêtre, le nom de l'extension sur chaque dialogue.
- [ ] **Step 4:** Mesure avec `ABSINTHE_PANEL_TIMING=1` en faisant défiler la liste de 10 000 lignes : médiane et maximum sous 16 ms, notés à la fin de ce plan.
- [ ] **Step 5:** Guide : une section par brique avec l'exemple SDK de la spec, les limites, la règle d'ouverture (`open` ne s'applique qu'en réponse à un geste ; le donner seulement quand on le veut : une vue qui garde `.open(true)` rouvre au geste suivant).
- [ ] **Step 6:** `cargo test -j 4 --workspace --no-fail-fast` → seul échec admis : `shells_start_with_the_default`. Restaurer `notes-panel/Cargo.lock`.
- [ ] **Step 7:** `git commit -am "docs(plugins): galerie et guide du socle du toolkit"`

## Mesures et vérification (release)

Liste virtuelle de 10 000 lignes libres, en la faisant défiler (75 images) : médiane 2,0 ms, p90 3,0 ms, maximum
16,4 ms. Les lignes font 4 éléments (`row`, `text`, `badge`, `button`) : à 5, les 10 000 dépassent les 50 000.

Vu dans l'application, en sombre et en clair (français) : chaque brique, les points 1, 2, 4 et 5 de « Review Focus »
(ajout de lignes, liste remontée : la position ne bouge pas), Échap, menus au clavier, un contenu de popover qui
tente de couvrir le nom de l'extension (découpé).
