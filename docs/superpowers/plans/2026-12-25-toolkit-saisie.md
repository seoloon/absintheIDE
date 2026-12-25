# Toolkit, lot 2 (la saisie) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Les panneaux d'extension gagnent secret, nombre, date, couleur, liste à recherche et message d'erreur sur un champ (API 1.5).

**Architecture:** Nouveaux nœuds dans `crates/plugin-ui`, avec une seule fonction (`keeps`) qui dit où va l'état de chaque élément. `crates/plugins/src/view.rs` garde l'entrée non fiable et tient les secrets hors des valeurs écrites. `crates/app/src/plugins/` dessine avec les widgets de la bibliothèque habillés comme l'application.

**Tech Stack:** Rust, GPUI (`gpui_kit`), serde, jiff, composants WebAssembly.

**Spec:** `docs/superpowers/specs/2026-12-25-toolkit-saisie-design.md`

## Global Constraints

- API **1.5.0** ; aucune extension existante ne change de comportement.
- Un secret n'est jamais écrit par l'IDE (fichier de valeurs, journal) et ne part qu'avec `click` et `submit`.
- Formats : date `YYYY-MM-DD`, couleur `#rrggbb`, nombre avec un point décimal ; vide permis pour les trois.
- `number`, `date`, `color`, `combobox` : refusés dans une ligne de `virtual`, permis dans popovers et dialogues.
- Aucun widget brut : habillage de l'application, maquettes `docs/design`.
- Tout texte d'interface en anglais **et** en français (`locales/en.json`, `locales/fr.json`) ; dates selon la langue ; guide en anglais.
- `CARGO_TARGET_DIR=D:\DEV\_build\absinthe` ; tests avec `-j 4` ; `git checkout -- examples/plugins/notes-panel/Cargo.lock` après les tests.
- Application vérifiée avec `scripts/test/driver.ps1`, un `ABSINTHE_DATA_DIR` de brouillon, captures de la seule fenêtre de l'application. Pas de push.

## Review Focus

1. Calendrier, palette ou liste d'une `combobox` ouverts depuis un **dialogue** ou un **popover** : ils s'affichent au-dessus, et y choisir ne ferme rien (tâche 5, à l'écran).
2. Clic sur un bouton sans avoir quitté le champ nombre : l'extension reçoit la valeur tapée, ramenée dans les bornes (tâche 2, test ; tâche 4, à l'écran).
3. Virgule décimale au clavier français (`1,5`) : devient `1.5`, pas vide (tâche 2, test).
4. Un champ secret dans un dialogue fermé puis rouvert sans quitter la vue garde son texte ; le panneau d'une extension désactivée puis réactivée ne le garde pas (tâche 6, à l’écran).
5. Une mise à jour qui change les `options` d'une `combobox` ou les bornes d'une `date` pendant que sa liste est ouverte : pas de panique, le nouveau contenu s'affiche (tâche 5, à l'écran).

---

### Task 1: Types, SDK et destination des états

**Files:**
- Modify: `crates/plugin-ui/src/lib.rs`, `build.rs`, `patch.rs`

**Interfaces — Produces:**

```rust
// lib.rs. Défauts omis à l'écriture, comme les champs voisins.
// Node::Input  : + secret: bool, error: Option<String>
// Node::Select : + error: Option<String>
Number { id: String, value: Option<String>, min: Option<Bound>, max: Option<Bound>, step: Option<f32>, placeholder: Option<String>, error: Option<String> },
Date { id: String, value: Option<String>, min: Option<Bound>, max: Option<Bound>, placeholder: Option<String>, error: Option<String> },
Color { id: String, value: Option<String>, error: Option<String> },
Combobox { id: String, options: Vec<Choice>, selected: Option<String>, placeholder: Option<String>, error: Option<String> },
#[serde(untagged)] pub enum Bound { Number(f64), Date(String) }   // From<f64>, From<&str>
pub enum Keep { Disk, Memory, Secret }
impl Node {
    pub fn ident(&self) -> Option<&str>;          // l'id de l'élément, quel qu'il soit
    pub fn keeps(&self) -> Option<(&str, Keep)>;  // None : pas d'état. `match` SANS `_`
}
// build.rs
pub fn number(id) -> Node; pub fn date(id) -> Node; pub fn color(id) -> Node; pub fn combobox(id, options) -> Node;
// Node : .secret(), .error(text), .min(impl Into<Bound>), .max(impl Into<Bound>)
// étendus : .value() (Number, Date, Color), .placeholder() (Number, Date, Combobox), .step() (Number), .selected() (Combobox)
```

`keeps` : `Popover`, `Dialog` → `Memory` ; `Input { secret: true }` → `Secret` ; `Input`, `Checkbox`, `Switch`, `Radio`, `Select`, `Tabs`, `Slider`, `List`, `Table`, `Tree`, `Collapsible`, `Number`, `Date`, `Color`, `Combobox` → `Disk` ; tous les autres variants nommés un à un → `None`. `Node::color(..)` existe déjà en méthode (Badge, Icon) : la fonction libre `color(id)` ne la gêne pas.

`given` gagne `Number`, `Date`, `Color` (`value`) et `Combobox` (`selected`).

- [ ] **Step 1: Tests** (`lib.rs`, `patch.rs`)

```rust
#[test]
fn the_fields_are_read_back() {
    let built = view([
        input("token").secret().error("Refused"),
        number("port").min(1.).max(65535.).step(1.).value("80"),
        date("since").min("2026-01-01").value("2026-12-25"),
        color("accent").value("#ff8800"),
        combobox("branch", [choice("main", "main")]).selected("main").placeholder("Branch"),
    ]);
    assert_eq!(serde_json::from_str::<View>(&built.to_json()).unwrap(), built);
}

#[test]
fn each_state_has_its_place() {
    assert!(matches!(input("a").keeps(), Some(("a", Keep::Disk))));
    assert!(matches!(input("a").secret().keeps(), Some(("a", Keep::Secret))));
    assert!(matches!(dialog("d", "t", []).keeps(), Some(("d", Keep::Memory))));
    assert!(button("b", "").keeps().is_none() && button("b", "").ident() == Some("b"));
}

// patch.rs : `.value("")` sur un secret repart même inchangé quand l'évènement ne l'a pas apporté
#[test]
fn a_secret_cleared_again_is_sent_again() {
    let mut panel = Panel::new();
    let shown = || view([input("t").secret().value("")]);
    panel.answer(shown(), &event("open", &[]));
    let sent = panel.answer(shown(), &event("change", &[]));
    assert!(sent.contains(r#""op":"replace""#));
}
```

- [ ] **Step 2:** `cargo test -j 4 -p absinthe-plugin-ui` → échec de compilation (`number` inconnu).
- [ ] **Step 3:** Implémenter les interfaces ci-dessus.
- [ ] **Step 4:** `cargo test -j 4 -p absinthe-plugin-ui` → tout passe ; `cargo build -p absinthe-plugin-ui --target wasm32-wasip2` → réussit.
- [ ] **Step 5:** `git commit -m "feat(plugin-ui): secret, nombre, date, couleur, liste a recherche, erreur de champ"`

### Task 2: La garde : vues refusées, secrets à part

**Files:**
- Modify: `crates/plugins/src/view.rs`, `crates/plugins/src/manifest.rs` (`API_VERSION` = 1.5.0), `crates/plugins/Cargo.toml` (`jiff = "0.2.46"`), `locales/en.json`, `locales/fr.json` si un message change

**Interfaces:**
- Consumes: `Node::{ident, keeps}`, `Keep`, `Bound` (tâche 1).
- Produces:

```rust
pub fn settle(nodes: &[Node], kept: &mut BTreeMap<String,String>, secrets: &mut BTreeMap<String,String>, shown: &mut BTreeMap<String,String>, gesture: bool);
/// Les ids des champs secrets de la vue.
pub fn secret_ids(items: &[Node]) -> HashSet<&str>;
impl Event { pub fn carries_secrets(&self) -> bool; }   // "click" | "submit"
/// Virgule → point, ramené dans les bornes ; illisible ou non fini → "".
pub fn number_value(text: &str, min: Option<f64>, max: Option<f64>) -> String;
/// Passe `number_value` sur chaque champ nombre de la vue.
pub fn clamp_numbers(items: &[Node], values: &mut BTreeMap<String,String>);
```

`settle` par destination : `Secret` → `kept.remove(id)`, et `secrets.remove(id)` si la vue donne `value: ""` ; `Disk` → `secrets.remove(id)` puis l'état donné va dans `kept` ; `Memory` → règle du geste, inchangée.

`check` refuse (`invalid_view`) :
- secret : `value` non vide, `change`, `lines > 1`, `fill`, ou un `ident()` égal ailleurs dans la vue (déclencheurs et lignes compris) ;
- `number` : `min`/`max` non `Bound::Number` fini, `min >= max`, `step <= 0`, `value` non vide illisible ;
- `date` : bornes ou `value` non vide qui ne sont pas des `jiff::civil::Date` `YYYY-MM-DD` (10 caractères), `min > max` ;
- `color` : `value` non vide autre que `#` suivi de 6 chiffres hexadécimaux.

`combobox` compte ses `options` comme `select`.

- [ ] **Step 1: Tests**

```rust
fn field(json: &str) -> bool { parse(&format!(r#"{{"items":[{json}]}}"#)).is_ok() }

#[test]
fn a_secret_stands_alone() {
    assert!(field(r#"{"type":"input","id":"t","secret":true,"value":""}"#));
    for more in [r#""value":"x""#, r#""change":true"#, r#""lines":2"#, r#""fill":true"#] {
        assert!(!field(&format!(r#"{{"type":"input","id":"t","secret":true,{more}}}"#)), "{more}");
    }
    assert!(!field(r#"{"type":"input","id":"t","secret":true},{"type":"button","id":"t"}"#));
    assert!(!field(r#"{"type":"input","id":"t","secret":true},{"type":"column","items":[{"type":"checkbox","id":"t"}]}"#));
}

#[test]
fn values_that_cannot_be_read_are_refused() {
    for bad in [
        r#"{"type":"number","id":"n","min":2,"max":1}"#,
        r#"{"type":"number","id":"n","step":0}"#,
        r#"{"type":"number","id":"n","value":"abc"}"#,
        r#"{"type":"number","id":"n","min":"1"}"#,
        r#"{"type":"date","id":"d","value":"2026-02-30"}"#,
        r#"{"type":"date","id":"d","min":3}"#,
        r#"{"type":"color","id":"c","value":"red"}"#,
        r#"{"type":"virtual","id":"v","row_height":28,"rows":[{"type":"date","id":"d"}]}"#,
    ] {
        assert!(!field(bad), "{bad}");
    }
    assert!(field(r#"{"type":"number","id":"n","value":""},{"type":"date","id":"d","value":"2026-12-25"},{"type":"color","id":"c","value":"#aaBB00"}"#));
}

#[test]
fn a_secret_never_stays_in_what_is_kept() {
    let (mut kept, mut secrets, mut shown) = (BTreeMap::from([("t".to_string(), "clear".to_string())]), BTreeMap::new(), BTreeMap::new());
    let secret = parse(r#"{"items":[{"type":"input","id":"t","secret":true}]}"#).unwrap();
    settle(&secret.items, &mut kept, &mut secrets, &mut shown, true);
    assert!(kept.is_empty());
    secrets.insert("t".into(), "s3cret".into());
    let plain = parse(r#"{"items":[{"type":"input","id":"t"}]}"#).unwrap();
    settle(&plain.items, &mut kept, &mut secrets, &mut shown, true);
    assert!(secrets.is_empty() && kept.is_empty());
}

#[test]
fn secrets_go_with_a_click_or_a_submit_only() {
    for name in ["click", "submit"] { assert!(Event::new(name, "x").carries_secrets()); }
    for name in ["open", "change", "select", "menu", "key", "drop", "pointer", "hover", "focus", "blur"] {
        assert!(!Event::new(name, "x").carries_secrets(), "{name}");
    }
}

#[test]
fn a_typed_number_is_read() {
    assert_eq!(number_value("1,5", None, None), "1.5");
    assert_eq!(number_value("70000", Some(1.), Some(65535.)), "65535");
    assert_eq!(number_value(" -3 ", Some(0.), None), "0");
    for bad in ["", "abc", "inf", "NaN"] { assert_eq!(number_value(bad, Some(0.), Some(1.)), ""); }
}
```

- [ ] **Step 2:** `cargo test -j 4 -p absinthe-plugins --lib view` → échec de compilation.
- [ ] **Step 3:** Implémenter. Les tests existants de `settle` passent une table `secrets` vide.
- [ ] **Step 4:** `cargo test -j 4 -p absinthe-plugins` → tout passe (seul instable admis : `a_connection_talks_both_ways`).
- [ ] **Step 5:** `git commit -m "feat(plugins): API 1.5 ; secrets hors des valeurs gardees, saisies verifiees"`

### Task 3: L'application : secrets et messages d'erreur

**Files:**
- Modify: `crates/app/src/plugins/panel.rs`, `draw.rs`
- Test: `panel.rs`

**Interfaces:**
- Consumes: tâche 2.
- Produces:

```rust
// panel.rs : PluginPanel gagne `secrets: BTreeMap<String,String>` (privé, jamais sérialisé) ; enum Field gagne Secret(Entity<InputState>)
fn event_values(event: &view::Event, items: &[Node], shown, kept, secrets) -> BTreeMap<String,String>;
// draw.rs : toute saisie passe par ceci ; rend le contrôle, puis le message s'il y en a un
fn with_error(&self, control: Div, error: Option<&str>, in_row: bool, cx) -> AnyElement;
```

`event_values` : `shown`, puis `kept`, puis `clamp_numbers`, puis `secrets` seulement si `carries_secrets()`. `next()` l'utilise.

Règles dans `panel.rs` :
- champ secret : `InputState` avec `masked(true)`, dessiné avec `Input::mask_toggle()` ; il lit et écrit `secrets`, jamais `values` ; frappe → `secrets`, sans évènement ; Entrée → `submit` ;
- après chaque vue (`show`) : `secrets.retain` et retrait des `Field::Secret` dont l'id n'est plus dans `secret_ids` ;
- extension désactivée (là où `shown.clear()` est appelé) : `secrets.clear()` et retrait des `Field::Secret` ;
- `keep` ignore un id présent dans `secret_ids` (garde en profondeur).

`with_error` : bordure `theme.danger` sur le cadre, texte 11 px `theme.danger` dessous, annoncé par les lecteurs d'écran (`gpui_kit::component::live_region`). Appliqué à `Input` et `Select` ici, aux autres aux tâches 4 et 5.

- [ ] **Step 1: Test**

```rust
#[test]
fn a_secret_goes_with_a_click_only() {
    let view = super::view::parse(r#"{"items":[{"type":"input","id":"t","secret":true},{"type":"number","id":"n","max":10}]}"#).unwrap();
    let kept = [("n".to_string(), "99".to_string())].into();
    let secrets = [("t".to_string(), "s3cret".to_string())].into();
    let of = |name| super::event_values(&Event::new(name, "x"), &view.items, &Default::default(), &kept, &secrets);
    assert_eq!(of("click").get("t").map(String::as_str), Some("s3cret"));
    assert_eq!(of("click")["n"], "10");
    assert!(!of("change").contains_key("t"));
}
```

- [ ] **Step 2:** `cargo test -j 4 -p absinthe-app a_secret_goes` → échec de compilation.
- [ ] **Step 3:** Implémenter.
- [ ] **Step 4:** `cargo test -j 4 -p absinthe-app -p absinthe-plugins -p absinthe-i18n` → tout passe ; `cargo build -j 4 -p absinthe-app` sans avertissement nouveau.
- [ ] **Step 5:** `git commit -m "feat(plugins): champs secrets et messages d'erreur dans les panneaux"`

La vérification à l'écran (masquage, copie bloquée, fichier `panel-gallery.json` sans le secret) est à la tâche 6.

### Task 4: Nombre et date

**Files:**
- Modify: `crates/app/src/plugins/panel.rs`, `draw.rs`, `locales/en.json`, `locales/fr.json`

**Interfaces:**
- Consumes: `with_error`, `number_value`.
- Produces: `Field::Number(Entity<InputState>)`, `Field::Date(Entity<DatePickerState>, Option<(Option<Bound>, Option<Bound>)>)` (les bornes avec lesquelles il a été fait).

Nombre (`gpui_kit::component::input::NumberInput`, `InputState::{step, min, max}`) :
- la frappe va dans `values` sans évènement ; `change` part à Entrée, à la perte du focus et à chaque pas, avec le texte passé par `number_value`, que le champ affiche alors ;
- la virgule doit pouvoir être tapée : si le widget la filtre, la remplacer par un point à la frappe ;
- `step` en `f32` converti par son texte (`s.to_string().parse::<f64>()`), 1 par défaut ;
- le remplacement de texte d'un pas est « silencieux » dans `gpui-base` : vérifier que la valeur arrive bien, sinon l'écouter par `NumberInput::on_step`.

Date (`gpui_kit::component::time::date_picker`) :
- `DatePickerEvent::Change` → `choose(id, "YYYY-MM-DD")`, vide si effacée ;
- bornes par `disabled_matcher` ; bornes changées → état refait ;
- format affiché par une clé `rs.app.plugins.date_format` (`%m/%d/%Y` en, `%d/%m/%Y` fr) ;
- mois et jours du calendrier : vérifier qu'ils suivent la langue de l'application ; sinon régler la langue de la bibliothèque là où `set_language` est appliqué.

- [ ] **Step 1:** Implémenter (le modèle est couvert par les tâches 1 à 3 ; le dessin se vérifie à l'écran).
- [ ] **Step 2:** `cargo test -j 4 -p absinthe-app -p absinthe-i18n` → tout passe ; `cargo build -j 4 -p absinthe-app` sans avertissement nouveau.
- [ ] **Step 3:** `git commit -m "feat(plugins): saisie de nombre et de date"`

### Task 5: Couleur, liste à recherche, et les fenêtres flottantes

**Files:**
- Modify: `crates/app/src/plugins/panel.rs`, `draw.rs`, `float.rs`

**Interfaces:**
- Consumes: `with_error`.
- Produces: `Field::Color(Entity<ColorPickerState>)`, `Field::Combobox(Entity<ComboboxState<SearchableVec<Picked>>>, Vec<Choice>)`, avec `Picked(Choice)` qui implémente `SearchableListItem` (titre = `label`, valeur = `id`).

Couleur : `ColorPickerEvent::Change(Some(c))` → `choose(id, "#rrggbb")` (l'alpha est abandonné) ; `None` → `""`. Valeur lue par `crate::style::hex`.

Liste à recherche : `searchable(true)`, choix unique ; `ComboboxEvent::Change` → `choose(id, id_du_choix)` ; options changées → état refait, sélection gardée si elle existe encore.

`float.rs` : un clic dans le calendrier, la palette ou la liste ouverts depuis un popover ou un dialogue ne doit ni le fermer ni passer derrière lui (le dialogue est à la priorité 19 ; le popover ne s'épargne aujourd'hui que pour `menu::is_open`). Étendre cette condition à ces trois widgets ; Échap ferme d'abord le widget, puis la fenêtre.

- [ ] **Step 1:** Implémenter.
- [ ] **Step 2:** `cargo test -j 4 -p absinthe-app` → tout passe ; `cargo build -j 4 -p absinthe-app` sans avertissement nouveau.
- [ ] **Step 3:** `git commit -m "feat(plugins): couleur et liste a recherche, ouvrables dans un dialogue"`

### Task 6: Galerie, guide et vérification

**Files:**
- Modify: `examples/plugins/ui-gallery/src/lib.rs`, `absinthe-plugin.toml` (`version = "1.3.0"`, `api = "^1.5"`), `plugin.wasm`, `README.md`
- Modify: `docs/book/src/plugins-guide.md`, `plugins-write.md`

Galerie : un onglet `fields` (« Fields ») avec chaque élément, un bouton « Check » qui met `error` sur les champs vides, et pour le secret **seulement sa longueur** affichée (jamais sa valeur). Un dialogue et un popover contenant une date, une couleur et une combobox.

Guide : les lignes du tableau des éléments, `error`, le besoin `api = "^1.5"`, et une section « Secrets » : ce que l'IDE garantit (jamais écrit, envoyé avec `click`/`submit`), ce qu'il ne garantit pas, garder avec `secret-set` (permission `secrets`) et jamais `storage-set`, ne pas renvoyer un secret dans une vue.

- [ ] **Step 1:** Écrire la galerie et le guide.
- [ ] **Step 2:** `cargo build --release --target wasm32-wasip2` dans le dossier de la galerie, copier en `plugin.wasm` ; construire l'application en release ; installer dans le `ABSINTHE_DATA_DIR` de brouillon.
- [ ] **Step 3:** À l'écran, sombre et clair, anglais et français : chaque champ à la souris et au clavier AZERTY, à côté des maquettes `docs/design` ; les points 1, 2, 4 et 5 de Review Focus.
- [ ] **Step 4:** Secret : taper `s3cret-zz`, cliquer « Check », puis `grep -r "s3cret-zz" <ABSINTHE_DATA_DIR>` → aucun résultat ; Ctrl+A, Ctrl+C dans le champ → le presse-papiers est inchangé.
- [ ] **Step 5:** `cargo test -j 4 --workspace --no-fail-fast` → seuls échecs admis : `shells_start_with_the_default`, `a_connection_talks_both_ways`. `git checkout -- examples/plugins/notes-panel/Cargo.lock`.
- [ ] **Step 6:** `git commit -m "docs(plugins): galerie et guide de la saisie"`
