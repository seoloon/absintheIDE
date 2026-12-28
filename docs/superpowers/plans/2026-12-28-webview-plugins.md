# Webview pour les plugins Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Un panneau de plugin peut être une page HTML, CSS et JavaScript, ou afficher une page externe autorisée, avec la webview du système et un module facultatif.

**Architecture:** `absinthe-plugins` déclare et valide (manifeste, permission, API). L'application a un dossier `webview/` avec des fonctions pures (servir un fichier, autoriser une adresse, disponibilité) et un seul type qui touche `wry`. `PluginPanel` choisit entre sa vue native et la page ; le code WASM ne change pas de chemin de messages.

**Tech Stack:** Rust, GPUI, `wry` 0.58 (WebView2, WKWebView ; WebKitGTK à la tâche 11), WIT.

**Spec:** `docs/superpowers/specs/2026-12-28-webview-plugins-design.md`

## Global Constraints

- Module désactivé par défaut ; désactivé, aucune webview n'est créée.
- Pas de Wayland. Les panneaux natifs restent la voie normale.
- Page de plugin : servie par un protocole interne, ni réseau ni fichiers (CSP). Page externe : aucun pont vers l'IDE.
- Hôtes externes : `localhost` et `permissions.network` ; `full` : tous ; jamais en projet restreint.
- L'ancien champ `entry` reste ignoré.
- API d'extension : `1.12.0`.
- Tout texte de l'IDE a sa clé dans `locales/en.json` **et** `locales/fr.json` (`rs.app.webview.*`). Le guide est en anglais.
- Branche `feat/webview` (pas de commit sur `main`, pas de push). Commit signé impossible : le garder en attente.
- Avant tout `cargo` : `export CARGO_TARGET_DIR=/d/DEV/_build/absinthe CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0`.
- Les signatures `wry` citées sont à confirmer dans la documentation de la version ajoutée.

## Review Focus

- La page d'un plugin navigue vers un site distant : bloqué, sinon ce site hérite du pont (test tâche 5).
- Lien symbolique ou `..` qui sort du dossier du plugin : refusé (test tâche 4).
- Page externe autorisée qui redirige vers un hôte non autorisé : bloquée (test tâche 8).
- Plugin désactivé, désinstallé ou module coupé pendant que la page est ouverte : page détruite (vérification tâche 5).
- Onglet détaché dans une autre fenêtre, ou « Taille de l'interface » changée : la page suit son panneau (vérification tâche 5).

---

### Task 1: Prototype jetable (porte d'entrée)

**Files:**
- Create: `D:\DEV\_build\spike-webview\` (hors du dépôt, supprimé ensuite)
- Modify: la spec, nouvelle section `## Résultats du prototype`

**Interfaces:**
- Produces: la méthode de création (moment, parent), la règle de surcouche par système, la méthode de raccourcis. Les tâches 5 et 7 les lisent dans la spec.

- [ ] **Step 1:** Une fenêtre GPUI (mêmes `[patch]` que le dépôt) avec une zone, un menu, une infobulle, un dialogue, et `wry::WebViewBuilder::build_as_child(window)` sur la zone.
- [ ] **Step 2:** Noter pour Windows puis macOS, oui ou non : création sans panique (différée hors d'un `update` GPUI) ; suit le redimensionnement et le zoom ; menu, infobulle, liste, dialogue et palette visibles par-dessus ; `Ctrl/Cmd+Maj+P` reçu par l'application quand la page a le focus ; le focus revient à l'éditeur au clic ; `drop` libère les processus de la webview.
- [ ] **Step 3:** Écrire les résultats dans la spec. **S'arrêter et les présenter à l'auteur** avant la tâche 2 si une réponse est « non » sans contournement, ou s'il manque un Mac.

### Task 2: Manifeste, permission, version d'API

**Files:**
- Modify: `crates/plugins/src/manifest.rs`, `crates/app/src/plugins.rs` (`permission_text`), `locales/{en,fr}.json`
- Test: `crates/plugins/tests/manifest.rs`

**Interfaces:**
- Produces: `Permissions.webview: bool` (dans `list()` : `"webview"`), `PanelDecl.page: Option<String>`, `API_VERSION = 1.12.0`.

- [ ] **Step 1: Tests** : `page_needs_the_webview_permission` ; `page_stays_inside_the_plugin` (`"../x.html"` refusé) ; `page_needs_api_1_12` (une plage `api` qui accepte `1.11.0` est refusée, comme pour `requires`) ; `an_old_entry_declares_no_page` (`entry` seul : `page == None`) ; `a_theme_with_a_page_panel_is_not_a_theme` déjà couvert par `panels` non vide, ne rien ajouter.
- [ ] **Step 2:** `cargo test -p absinthe-plugins --test manifest` : ÉCHEC.
- [ ] **Step 3:** Ajouter les champs, les trois refus et le texte `permissionText.show_web_pages` (« Afficher des pages web »).
- [ ] **Step 4:** `cargo test -p absinthe-plugins -p absinthe-i18n` : OK.
- [ ] **Step 5: Commit** `feat(plugins): une permission webview et des panneaux en page (API 1.12)`

### Task 3: Module et disponibilité

**Files:**
- Create: `crates/app/src/webview/mod.rs`
- Modify: `crates/core/src/settings.rs`, `crates/app/src/settings/modules.rs`, `locales/{en,fr}.json`

**Interfaces:**
- Produces: `Settings.webview_module: bool` (défaut `false`) ; `pub enum Availability { Ready, Off, Wayland, NoRuntime, Unsupported }` ; `pub fn availability(enabled: bool, os: &str, wayland: bool, runtime: bool) -> Availability`.

- [ ] **Step 1: Test** `availability_says_why` : `(false,"windows",false,true) == Off` ; `(true,"linux",true,true) == Wayland` ; `(true,"linux",false,true) == Unsupported` (jusqu'à la tâche 11) ; `(true,"windows",false,false) == NoRuntime` ; `(true,"macos",false,true) == Ready`.
- [ ] **Step 2:** `cargo test -p absinthe-app availability` : ÉCHEC.
- [ ] **Step 3:** Implémenter ; `runtime` vient de `wry::webview_version().is_ok()` ; ajouter la dépendance pour les cibles Windows et macOS seulement. Une ligne « Webview » sous les serveurs dans Réglages › Modules, avec *Activer* / *Désactiver* et la raison d'indisponibilité. `NoRuntime` : un bouton qui ouvre la page de téléchargement officielle de WebView2 (l'IDE n'exécute pas d'installeur).
- [ ] **Step 4:** `cargo test -p absinthe-app -p absinthe-i18n` : OK.
- [ ] **Step 5: Commit** `feat(app): module Webview facultatif`

### Task 4: Servir les fichiers d'un plugin

**Files:**
- Create: `crates/app/src/webview/serve.rs`

**Interfaces:**
- Produces: `pub fn serve(root: &Path, path: &str) -> Option<(Vec<u8>, &'static str)>` (octets, type MIME) ; `pub const PAGE_CSP: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'"`.

- [ ] **Step 1: Tests** sur un dossier temporaire : `serves_a_file_with_its_type` (`/ui/app.js` : `text/javascript`) ; `refuses_to_leave_the_plugin` (`/../secret`, `/%2e%2e/secret`, `/C:/x`, chemin absolu, lien symbolique vers l'extérieur : `None`) ; `refuses_more_than_16_mib`.
- [ ] **Step 2:** `cargo test -p absinthe-app serve` : ÉCHEC.
- [ ] **Step 3:** Décoder le `%`, `canonicalize` le fichier et la racine, exiger le préfixe.
- [ ] **Step 4:** Même commande : OK.
- [ ] **Step 5: Commit** `feat(app): protocole interne des pages de plugin`

### Task 5: La page dans le panneau

**Files:**
- Create: `crates/app/src/webview/pane.rs`
- Modify: `crates/app/src/plugins/panel.rs`, `locales/{en,fr}.json`

**Interfaces:**
- Consumes: `availability`, `serve`, `PAGE_CSP`, `PanelDecl.page`.
- Produces: `pub enum Content { Plugin { root: PathBuf, page: String }, External(Url) }` ; `WebPane::new(content: Content, data: PathBuf, window, cx) -> Result<Entity<WebPane>, String>` (un `Render` qui place la webview sur sa zone) ; `WebPane::set_visible(bool)` ; `WebPane::post(&self, message: &str)` ; `pub fn stays(content_url: &Url, to: &Url) -> bool`.

- [ ] **Step 1: Test** `a_plugin_page_never_leaves_itself` : depuis `absinthe-plugin` (forme `http://absinthe-plugin.localhost/` sous Windows), `stays` est vrai pour un autre fichier du même plugin, faux pour `https://example.com`, `file:///x`, `data:text/html,x`.
- [ ] **Step 2:** `cargo test -p absinthe-app never_leaves` : ÉCHEC.
- [ ] **Step 3:** Construire selon la tâche 1 : `with_custom_protocol` (en-tête `Content-Security-Policy: PAGE_CSP`), `with_navigation_handler`, nouvelles fenêtres ouvertes dans le navigateur (http/https seulement), téléchargements refusés, `WebContext` par plugin sous `<data>/webview/<plugin>`, variables CSS du thème en script d'initialisation (`--absinthe-bg`, `-fg`, `-muted`, `-accent`, `-border`), rejouées au changement de thème.
- [ ] **Step 4:** `PluginPanel` : avec `page`, afficher `WebPane` ; sinon, selon `Availability`, « Ce panneau a besoin du module Webview » avec *Activer*, ou la raison. Masquer quand `active` est faux ; détruire quand le panneau est retiré, le plugin arrêté ou le module coupé.
- [ ] **Step 5:** `cargo test -p absinthe-app` : OK. À la main avec un plugin de développement : les deux dernières lignes de Review Focus.
- [ ] **Step 6: Commit** `feat(app): un panneau de plugin peut être une page`

### Task 6: Messages entre la page et le code

**Files:**
- Modify: `crates/app/src/webview/pane.rs`, `crates/app/src/plugins/panel.rs`
- Test: `crates/app/src/webview/pane.rs`

**Interfaces:**
- Consumes: `Project::plugin_panel_message(window, plugin, panel, message, by_user, file, selection)`, `Action::Panel`.
- Produces: en page, `window.absinthe.postMessage(string)` et `window.absinthe.onMessage(callback)` ; `pub fn delivery(message: &str) -> String` (le script évalué).

- [ ] **Step 1: Test** `a_message_is_data_not_code` : pour `"'); alert(1); ('"`, `"</script>"` et `"a\u{2028}b"`, `delivery(m)` est `window.absinthe.receive(<m en JSON>)`, avec `\u2028` échappé.
- [ ] **Step 2:** `cargo test -p absinthe-app data_not_code` : ÉCHEC.
- [ ] **Step 3:** Le pont n'est injecté et l'IPC branché que pour `Content::Plugin`. Page vers code : au plus 1 Mio, `by_user = false`, la réponse est livrée à la page. Code vers page : `Action::Panel` d'un panneau à `page` appelle `WebPane::post` au lieu de lire une vue.
- [ ] **Step 4:** Même commande : OK ; à la main, un aller-retour avec le plugin de développement.
- [ ] **Step 5: Commit** `feat(app): une page de plugin parle à son code`

### Task 7: Surcouches et clavier

**Files:**
- Modify: `crates/app/src/webview/pane.rs`, les surcouches désignées par la tâche 1

**Interfaces:**
- Consumes: les résultats de la tâche 1, `WebPane::set_visible`.

- [ ] **Step 1:** Appliquer la règle de la spec : là où la surcouche passe dessous, masquer les pages tant qu'elle est ouverte (dialogue, palette, glissement d'onglet, et menus si la tâche 1 le dit). Un seul compteur « pages masquées » dans `webview/mod.rs`, pas un appel par surcouche et par panneau.
- [ ] **Step 2:** Raccourcis de l'IDE depuis une page, par la méthode retenue en tâche 1, sans ajouter de pont à une page externe.
- [ ] **Step 3:** À la main, sur chaque système, avec clavier AZERTY : la liste de la tâche 1, Step 2.
- [ ] **Step 4: Commit** `fix(app): menus, dialogues et raccourcis avec une page ouverte`

### Task 8: Pages externes

**Files:**
- Create: `crates/app/src/webview/url.rs`
- Modify: `crates/plugins/wit/absinthe-plugin.wit`, `crates/plugins/src/host.rs`, `crates/app/src/shell/plugins.rs`, `crates/app/src/workbench/plugins.rs`, `crates/app/src/plugins/panel.rs`
- Test: `crates/plugins/tests/api.rs`, `crates/app/src/webview/url.rs`

**Interfaces:**
- Consumes: `Permissions::{allows_host, allows_local}`, `Content::External`.
- Produces: WIT `show-url: func(panel: string, url: string) -> result<_, error>;` (1.12) ; `Action::ShowUrl { plugin, panel, url }` ; `pub fn allowed(url: &str, p: &Permissions, restricted: bool) -> Option<Url>`.

- [ ] **Step 1: Tests** `allowed` : avec `network:["localhost"]`, `http://localhost:5173`, `http://127.0.0.1:1` et `http://[::1]:1` passent, `http://localhost.evil.com` et `http://user@evil.com` non ; un hôte déclaré passe en `https` seulement ; `full` passe tout http(s) ; `file:`, `data:`, `javascript:` jamais ; `restricted` jamais. Dans `api.rs` : `show_url_needs_the_webview_permission` (`denied`).
- [ ] **Step 2:** `cargo test -p absinthe-plugins --test api && cargo test -p absinthe-app webview::url` : ÉCHEC.
- [ ] **Step 3:** Implémenter ; `allowed` est rappelée à **chaque** navigation de la page externe (redirections comprises).
- [ ] **Step 4:** Mêmes commandes : OK.
- [ ] **Step 5: Commit** `feat: show-url, des pages externes sans lien avec l'IDE`

### Task 9: Aperçu en direct

**Files:**
- Create: `examples/plugins/live-preview/{Cargo.toml,absinthe-plugin.toml,icon.svg,README.md,src/lib.rs,plugin.wasm}`
- Test: `crates/plugins/tests/examples.rs`

**Interfaces:**
- Consumes: `show-url`.

- [ ] **Step 1:** Ajouter l'exemple à `examples.rs`, sur le modèle de `notes-panel` : il se charge et n'a que `webview` et `network:localhost`.
- [ ] **Step 2:** Un panneau natif (champ d'adresse, *Afficher*, *Recharger*, *Ouvrir dans le navigateur*) qui appelle `show-url` vers un second panneau page externe ; adresse gardée par `storage-set`. Si l'API ne permet pas cette barre, **s'arrêter** et le signaler : c'est le test de l'API.
- [ ] **Step 3:** `cargo test -p absinthe-plugins --test examples` : OK.
- [ ] **Step 4: Commit** `feat: plugin d'exemple « aperçu en direct »`

### Task 10: Guide et mémoire

**Files:**
- Modify: `docs/book/src/{plugins-write.md,plugins-guide.md,plugins-use.md}`

- [ ] **Step 1:** Écrire ce que liste la section *Documentation* de la spec, en anglais, avec un exemple complet (`index.html`, `app.js`, manifeste, `on-panel-message`).
- [ ] **Step 2:** À la main : ouvrir puis fermer une page, le détail de RAM compte les processus de la webview et les rend. Sinon, les ajouter au compte.
- [ ] **Step 3: Commit** `docs: les panneaux de plugin en page web`

### Task 11: Linux X11

**Préalable :** une machine X11, et l'accord de l'auteur : la release ne construit aujourd'hui aucun paquet Linux (`scripts/release/build.mjs`).

- [ ] **Step 1:** Prototype de la tâche 1 sous X11, avec la boucle GTK. S'arrêter s'il échoue.
- [ ] **Step 2:** `wry` pour Linux derrière une fonctionnalité cargo `webview-linux` (pour ne pas exiger WebKitGTK de qui compile aujourd'hui) ; `availability` rend `Ready` avec elle ; mettre son test à jour.
- [ ] **Step 3: Commit** `feat(app): webview sous Linux X11`
