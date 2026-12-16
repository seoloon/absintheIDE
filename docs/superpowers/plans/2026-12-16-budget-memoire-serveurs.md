# Budget mémoire des serveurs de langage — plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** « Mémoire des serveurs de langage » devient un budget total qu'Absinthe fait tenir par paliers, sans jamais redémarrer un serveur sans clic.

**Architecture:** Une fonction pure (`shell/governor.rs`) décide à chaque relevé : arrêter les serveurs inactifs, serrer ou desserrer `cargo check`, montrer l'avis. Une boucle unique dans `Shell` (runtime tokio, toutes les 3 s) mesure les arbres de processus des serveurs (`status.rs`), appelle la fonction et agit. La barre d'état lit l'avis ; le réglage devient un curseur.

**Tech Stack:** Rust, GPUI (`gpui_kit`), tokio, `sysinfo` (déjà là).

**Spec:** `docs/superpowers/specs/2026-12-16-budget-memoire-serveurs-design.md`

## Global Constraints

- Tout texte affiché a sa clé dans `locales/en.json` et `locales/fr.json` (`rs.app.memory.<clé>`), via `tr!` ; jamais dans un `const`.
- Seuils : 85 % (ménage, et retour à la normale) et 100 % (frein, avis). Moyenne des 3 derniers relevés.
- Aucun redémarrage ni arrêt d'un serveur qui a un document ouvert sans clic de l'utilisateur.
- `lsp_memory_mb` garde son nom ; 0 = sans budget (aucun palier). Défaut 4096.
- Builds : `CARGO_TARGET_DIR=D:/DEV/_build/absinthe CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`.

**Écarts à la conception, décidés en écrivant le plan** (à reporter dans le spec, tâche 4) :
- Palier 1 sans partage pondéré : rust-analyzer garde la table actuelle de `memory::rust_analyzer`, appliquée au total ; tsserver garde `maxTsServerMemory` = total. Pas de `--max-old-space-size` pour les serveurs Node : Node **plante** à sa limite de tas (anti-objectif).
- Palier 3 en un seul cran : `-j 1` et plus de vérification à l'enregistrement ensemble.
- L'avis n'a pas d'état « déjà vu » : la couleur et le menu restent tant que la mémoire est au-dessus ; un redémarrage la fait redescendre.

## Review Focus

- Budget changé à 0 pendant que le frein est serré → le frein doit se desserrer au relevé suivant (test tâche 1).
- Aucun serveur ne tourne (relevés vides) → aucune action, aucun avis (test tâche 1).
- Un pic d'un seul relevé au-dessus du budget → pas de frein (moyenne sur 3) (test tâche 1).
- Entre 85 % et 100 % avec le frein serré → il reste serré (pas d'oscillation) (test tâche 1).
- La fenêtre se ferme ou le `Shell` est détruit → la boucle s'arrête (référence faible, tâche 2).

---

### Task 1: La décision, en fonction pure

**Files:**
- Create: `crates/app/src/shell/governor.rs` (déclaré `mod governor;` dans `crates/app/src/shell.rs`, à côté de `mod memory;`)

**Interfaces:**
- Produces:
  - `pub(crate) struct Governor` (`Default`) : les 3 derniers totaux, `brake: bool`, `notice: Option<Notice>`.
  - `#[derive(Clone, Debug, PartialEq)] pub(crate) struct Notice { pub used_mb: u64, pub budget_mb: u64, pub biggest: ServerKey }`
  - `#[derive(Debug, Default, PartialEq)] pub(crate) struct Step { pub stop_idle: bool, pub brake: Option<bool> }` — `brake` = `Some(nouvel état)` seulement s'il change.
  - `impl Governor { pub fn step(&mut self, budget_mb: u32, readings: &[(ServerKey, u64)]) -> Step; pub fn notice(&self) -> Option<Notice>; pub fn brake(&self) -> bool; pub fn used_mb(&self) -> u64 }` — `readings` en octets, par serveur (arbre compris).

Règles de `step` (moyenne `m` des 3 derniers totaux, budget `b` en octets) :
- Tant qu'il n'y a pas 3 relevés : aucune action (`Step::default()`), `notice = None`. `used_mb()` = `m` en Mio.
- `b == 0` : historique vidé, `notice = None`, `brake: Some(false)` si le frein était serré, rien d'autre.
- `m >= 85 % de b` → `stop_idle: true`.
- `m >= b` → frein serré (`Some(true)` s'il ne l'était pas). `m < 85 % de b` → desserré. Entre les deux : inchangé.
- `notice = Some(..)` si `m >= b` **et** le frein était déjà serré avant ce relevé ; `biggest` = le serveur au plus gros relevé. Sinon `None`.

- [ ] **Step 1: Écrire les tests** (dans `governor.rs`, `#[cfg(test)] mod tests`, aide `fn r(id: &str, mb: u64) -> (ServerKey, u64)`)

```rust
#[test] fn under_85_percent_does_nothing() {
    let mut g = Governor::default();
    for _ in 0..3 { assert_eq!(g.step(4096, &[r("rust-analyzer", 3000)]), Step::default()); }
    assert_eq!(g.notice(), None);
}
#[test] fn over_85_percent_stops_idle_servers() {
    let mut g = Governor::default();
    for _ in 0..3 { g.step(4096, &[r("rust-analyzer", 3600)]); }
    assert!(g.step(4096, &[r("rust-analyzer", 3600)]).stop_idle);
    assert!(!g.brake());
}
#[test] fn one_spike_does_not_brake() {
    let mut g = Governor::default();
    g.step(4096, &[r("rust-analyzer", 1000)]); g.step(4096, &[r("rust-analyzer", 1000)]);
    assert_eq!(g.step(4096, &[r("rust-analyzer", 6000)]).brake, None);
}
#[test] fn over_budget_brakes_then_asks_with_the_biggest() {
    let mut g = Governor::default();
    let over = [r("rust-analyzer", 4000), r("vtsls", 500)];
    g.step(4096, &over); g.step(4096, &over);
    assert_eq!(g.step(4096, &over).brake, Some(true));
    assert_eq!(g.notice(), None);
    g.step(4096, &over);
    assert_eq!(g.notice().map(|n| (n.biggest.server, n.used_mb, n.budget_mb)), Some(("rust-analyzer".into(), 4500, 4096)));
}
#[test] fn between_85_and_100_keeps_the_brake() {
    let mut g = Governor::default();
    for _ in 0..3 { g.step(4096, &[r("rust-analyzer", 5000)]); }
    for _ in 0..3 { assert_eq!(g.step(4096, &[r("rust-analyzer", 3800)]).brake, None); }
    assert!(g.brake() && g.notice().is_none());
    for _ in 0..3 { g.step(4096, &[r("rust-analyzer", 1000)]); }
    assert!(!g.brake());
}
#[test] fn no_budget_releases_the_brake() {
    let mut g = Governor::default();
    for _ in 0..3 { g.step(4096, &[r("rust-analyzer", 5000)]); }
    assert_eq!(g.step(0, &[r("rust-analyzer", 5000)]), Step { stop_idle: false, brake: Some(false) });
    assert_eq!(g.notice(), None);
}
#[test] fn no_server_no_action() {
    let mut g = Governor::default();
    for _ in 0..3 { assert_eq!(g.step(4096, &[]), Step::default()); }
}
```
(`r` met `mb * 1024 * 1024` octets ; `ServerKey { server: id.into(), root: "C:/p".into() }`.)

- [ ] **Step 2: Lancer, vérifier l'échec** — `cargo test -p absinthe-app governor` → erreurs de compilation (`Governor` inconnu).
- [ ] **Step 3: Écrire `Governor`** selon les règles ci-dessus.
- [ ] **Step 4: Relancer** — `cargo test -p absinthe-app governor` → 7 passed.
- [ ] **Step 5: Commit** — `feat(lsp): decision du budget memoire des serveurs`.

### Task 2: Mesurer et agir, depuis le Shell

**Files:**
- Modify: `crates/app/src/status.rs` (nouvelle fonction de mesure, réutilise `SYSTEM`, `tree_of`, `private_bytes`)
- Modify: `crates/lsp/src/supervisor.rs` (`Lsp::stop_idle`)
- Modify: `crates/app/src/shell/memory.rs` (frein dans `rust_analyzer`)
- Modify: `crates/app/src/shell.rs` (champ, boucle, `apply_to_servers`, accesseurs)

**Interfaces:**
- Consumes: `Governor`, `Notice`, `Step` (tâche 1) ; `Lsp::processes() -> Vec<(ServerKey, u32)>` (existe).
- Produces:
  - `pub fn trees_memory(roots: &[u32]) -> Vec<u64>` dans `status.rs` : octets de chaque racine et de tout ce qu'elle a lancé, dans l'ordre de `roots`. Bloquant.
  - `pub fn stop_idle(&self)` sur `Lsp` : envoie `Cmd::StopIfIdle` à chaque serveur (ceux qui ont un document ouvert l'ignorent déjà).
  - `pub(super) fn rust_analyzer(mb: u32, brake: bool) -> Value` : avec `brake`, `check.extraArgs = ["-j", "1"]` et `"checkOnSave": false` par-dessus.
  - Sur `Shell` : champ `memory: Mutex<governor::Governor>` ; `pub fn server_memory_notice(&self) -> Option<governor::Notice>` ; `pub fn server_memory_mb(&self) -> u64`.

- [ ] **Step 1: Test du frein** dans `memory.rs` :

```rust
#[test]
fn the_brake_checks_on_one_core_and_not_on_save() {
    let v = rust_analyzer(4096, true);
    assert_eq!(v["check"]["extraArgs"], serde_json::json!(["-j", "1"]));
    assert_eq!(v["checkOnSave"], false);
    assert!(rust_analyzer(4096, false).get("checkOnSave").is_none());
    assert_eq!(rust_analyzer(0, true)["checkOnSave"], false);
}
```
(adapter le test existant à la nouvelle signature, `brake = false`).
- [ ] **Step 2: Lancer, vérifier l'échec** — `cargo test -p absinthe-app memory` → erreur de signature.
- [ ] **Step 3: Écrire** `rust_analyzer(mb, brake)`, `Lsp::stop_idle`, `trees_memory`.
- [ ] **Step 4: Brancher dans `Shell`** :
  - `apply_to_servers` passe `self.memory.lock().unwrap().brake()` à `memory::rust_analyzer`.
  - Dans `Shell::new`, après `apply_to_servers` : une tâche sur `shell.rt` qui tient un `Weak<Shell>` et boucle toutes les 3 s — `spawn_blocking(trees_memory)` sur les pid de `lsp.processes()`, `governor.step(settings.lsp_memory_mb, …)`, puis `lsp.stop_idle()` si `stop_idle`, `apply_to_servers(&settings)` si `brake` est `Some`. Elle s'arrête quand le `Weak` ne se résout plus. Le verrou du `Governor` n'est jamais tenu pendant un `await`.
- [ ] **Step 5: Lancer** — `cargo test -p absinthe-app memory governor` et `cargo test -p absinthe-lsp` → tout passe.
- [ ] **Step 6: Commit** — `feat(lsp): Absinthe tient le budget memoire des serveurs`.

### Task 3: L'avis dans la barre d'état

**Files:**
- Modify: `crates/app/src/workbench/chrome.rs` (bouton `status-memory`, ~ligne 617)
- Modify: `locales/en.json`, `locales/fr.json`

**Interfaces:**
- Consumes: `Shell::server_memory_notice()`, `Shell::server_memory_mb()` (tâche 2), via `self.project.shell()` comme `update_status` ; `restart_server(&str)` (existe, `id@root` = `ServerKey` en `Display`) ; `self.show_settings(crate::settings::Tab::General, window, cx)`.

- [ ] **Step 1: Infobulle** : sous les lignes par groupe, une ligne `rs.app.memory.servers_of_budget` (« Serveurs de langage : {used} sur {budget} » / « Language servers: {used} of {budget} »), seulement si le budget n'est pas 0. Go avec une décimale, nombre formaté selon la langue comme le reste de l'app.
- [ ] **Step 2: Avis** : si `server_memory_notice()` est `Some`, le bouton prend `t.accent_2` (comme « Mode restreint »), et devient un `menu::dropdown` (même forme que `status-restricted`) avec :
  - `rs.app.memory.restart_server` (« Redémarrer {server} » / « Restart {server} »), icône `RotateCw` → `restart_server(&notice.biggest.to_string())`.
  - `rs.app.memory.raise_budget` (« Augmenter le budget » / « Raise the budget »), icône `Settings2` → `show_settings(Tab::General)`.
  Sinon le bouton reste tel quel.
- [ ] **Step 3: Vérifier** — `cargo test -p absinthe-i18n` → passe (mêmes clés dans les deux langues).
- [ ] **Step 4: Voir dans l'app** (skill `run`) avec un budget de 1 Go sur ce dépôt : la mémoire passe en couleur, le menu montre rust-analyzer ; un clic le redémarre ; capture d'écran.
- [ ] **Step 5: Commit** — `feat(statut): avis quand les serveurs depassent leur budget`.

### Task 4: Le réglage en curseur, et le spec à jour

**Files:**
- Modify: `crates/app/src/settings/general.rs` (`ceiling`, ~ligne 450 ; champ et abonnement dans `General::new`)
- Modify: `locales/en.json`, `locales/fr.json` (`rs.app.memory.ceiling`, `rs.app.memory.ceiling_hint`)
- Modify: `docs/superpowers/specs/2026-12-16-budget-memoire-serveurs-design.md` (les trois écarts ci-dessus)
- Modify: `docs/book` si une page décrit ce réglage (`grep -ri "language server memory" docs/book`)

- [ ] **Step 1: Curseur** : champ `memory_slider: Entity<SliderState>` dans `General`, créé dans `new` avec `SliderState::new().min(0.).max(16384.).step(512.).default_value(s.lsp_memory_mb as f32)` ; abonnement comme `plugins/panel.rs:340`, sur `SliderEvent::Release(v)` → `self.set(|s| s.lsp_memory_mb = v as u32, cx)`. À côté, la valeur : « Sans limite » à 0, sinon `rs.app.memory.gb` (une décimale). Remplace la rangée `segmented`.
- [ ] **Step 2: Textes** : `ceiling` → « Mémoire des serveurs de langage » / « Language server memory » ; `ceiling_hint` → ce qu'Absinthe fait au-delà (arrête les serveurs inactifs, ralentit `cargo check`, propose un redémarrage), en une ou deux phrases, en anglais et en français.
- [ ] **Step 3: Vérifier** — `cargo test -p absinthe-i18n` et `cargo clippy -p absinthe-app -- -D warnings` → passent.
- [ ] **Step 4: Voir dans l'app** : Réglages › Général, le curseur bouge, 0 affiche « Sans limite », la valeur survit à un redémarrage.
- [ ] **Step 5: Commit** — `feat(reglages): budget memoire des serveurs en curseur`.
