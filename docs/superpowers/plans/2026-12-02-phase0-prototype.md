# Phase 0 — Prototype mesuré : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Prouver sur Windows puis macOS que Tauri + cscl-ui + dockview + CodeMirror 6 + xterm.js tiennent les budgets de performance et que le glisser-déposer d'un panneau entre deux fenêtres natives fonctionne, puis consigner les décisions (ADR) pour le go / no-go de l'auteur.

**Architecture:** Prototype **jetable** dans `spikes/phase0/`. Le processus Rust détient un registre `panneau → fenêtre` et les terminaux (PTY + historique) ; chaque fenêtre Tauri affiche ses panneaux avec dockview. Déplacer un panneau = changer sa fenêtre dans le registre, la ressource (terminal) continue de tourner. Le glisser-déposer entre fenêtres utilise la stratégie HTML5 de dockview : la fenêtre cible accepte le glisser « externe » et affiche l'aperçu de dépôt de dockview ; le cœur Rust sait quel panneau est en cours de glisser.

**Tech Stack:** Rust 1.100, Tauri 2.13 (`@tauri-apps/cli` via pnpm, pas de `cargo tauri`), React 19 + Vite + Tailwind v4, `@coresys/cscl-ui` v2.1.0 (dépendance git), dockview 8.11, CodeMirror 6, `@xterm/xterm` 6, `portable-pty`, pnpm 11, Node 24.

**Spec:** `docs/superpowers/specs/2026-12-02-phase0-1-fondations-design.md` (référence : `CAHIER_DES_CHARGES.md`).

## Global Constraints

- Prototype jetable : tout vit sous `spikes/phase0/`. Rien n'est importé plus tard tel quel ; seuls les ADR, le rapport de perf et les procédures survivent.
- Doit compiler et tourner sur **Windows et macOS**. Le développement et les mesures Windows sont faits par l'assistant ; les mesures macOS par l'auteur (Mac 8 Go, deux écrans) via la procédure de la Task 8.
- cscl-ui : `"@coresys/cscl-ui": "github:coresys-dev/cscl-ui#v2.1.0"`. Thème : `@import "tailwindcss"; @import "@coresys/cscl-ui/theme.css"; @source "../node_modules/@coresys/cscl-ui/dist";`. Sombre par défaut, clair via `document.documentElement.dataset.theme = "light"`.
- Une correction nécessaire dans cscl-ui se fait par une PR séparée sur `coresys-dev/cscl-ui`, pas par un contournement durable ici (contournement local toléré dans le spike, avec commentaire `shortcut:`).
- Budgets (spec §6), mesurés en build release : démarrage à froid → interactif < 1,5 s ; mémoire au repos (1 fenêtre, 1 fichier, 1 terminal, tous processus WebView compris) < 300 Mo ; par fenêtre supplémentaire < 80 Mo ; latence frappe → affichage p95 < 16 ms dans un fichier de 100 000 lignes ; terminal : `cat` d'un fichier de 50 Mo sans bloquer l'interface.
- Critère concret « sans bloquer l'interface » (choix de l'assistant) : aucune tâche longue (`PerformanceObserver` type `longtask`) > 100 ms pendant l'affichage.
- Aucun élément d'interface décoratif : chaque bouton/menu du spike fait réellement quelque chose.
- Toutes les fenêtres sont créées avec `drag_drop_enabled(false)` (sinon Tauri intercepte le glisser-déposer HTML5 sous Windows).

## Review Focus

1. **Glisser annulé (Échap) ou lâché sur la fenêtre d'origine** : le panneau doit rester où il était, aucune fenêtre ne doit être créée. → test `registry::drag_cancel_leaves_panel_in_place` (Task 4) + scénario manuel de la Task 6.
2. **Fermer la fenêtre qui contient un terminal en cours** : le terminal continue de tourner et son panneau réapparaît dans une autre fenêtre. → test `registry::close_window_moves_panels_to_fallback` (Task 4) + scénario manuel de la Task 5.
3. **Terminal qui sort beaucoup de données sans fenêtre attachée** (pendant un déplacement) : pas de blocage du PTY, pas de croissance mémoire illimitée. → test `scrollback::caps_at_capacity` (Task 3).
4. **Lâcher un onglet hors de toute fenêtre, sur un écran secondaire** : nouvelle fenêtre créée sous le curseur, sur cet écran. → scénario manuel de la Task 6 (mesuré sur deux écrans en Task 8).
5. **Déplacer le dernier panneau d'une fenêtre** : la fenêtre source ne reste pas vide et inutile ; elle se ferme. → test `registry::move_last_panel_reports_empty_source` (Task 4).

---

### Task 1: Squelette Tauri + cscl-ui + dockview thémé

**Files:**
- Create: `spikes/phase0/` (via `pnpm create tauri-app` template `react-ts`, identifiant `dev.coresys.absinthe.spike`), `spikes/phase0/src/theme.css`, `spikes/phase0/src/dockview-theme.css`, `spikes/phase0/src/App.tsx`
- Modify: `spikes/phase0/src-tauri/tauri.conf.json`, `spikes/phase0/src-tauri/src/lib.rs`
- Create: `.gitignore` (racine : `target/`, `node_modules/`, `dist/`, `.idea/workspace.xml`)

**Interfaces:**
- Produces: `App.tsx` lit `?window=<label>` dans l'URL (fenêtre initiale : `main`) ; composant `<Workbench windowLabel={string} />` qui monte un `DockviewReact` (`dndStrategy="html5"`) et expose son `DockviewApi` via un contexte React `useDock()`.
- Le thème est purement côté interface : un bouton de la barre de titre bascule `data-theme`.

- [ ] **Step 1:** Générer le projet, ajouter les dépendances (`dockview`, `@coresys/cscl-ui` en git, peers requis de cscl-ui : `class-variance-authority clsx tailwind-merge lucide-react @tauri-apps/api`), Tailwind v4 via `@tailwindcss/vite`.
- [ ] **Step 2:** Fenêtre `main` : Windows `"decorations": false` ; macOS `"titleBarStyle": "Overlay", "hiddenTitle": true`. Barre de titre = `TitleBar` + `WindowControls` de `@coresys/cscl-ui/tauri`. Côté Rust, intégrer la commande `position_traffic_lights` du `src/window/README.md` de cscl-ui, **mais avec l'état indexé par label de fenêtre** (`Mutex<HashMap<String, IslandRect>>`) puisque le spike aura plusieurs fenêtres. Ouvrir une issue/PR cscl-ui pour ce changement.
- [ ] **Step 3:** `dockview-theme.css` : une classe de thème dockview dont les variables `--dv-*` pointent vers les tokens cscl-ui (`--color-bg`, `--color-surface`, `--color-surface-raised`, `--color-border`, `--color-text`, `--color-text-muted`, `--color-accent`, `--font-sans`, `--radius-sm`). Disposition initiale : deux groupes côte à côte avec un panneau « Bienvenue » chacun.
- [ ] **Step 4: Vérifier** `pnpm tauri dev` sous Windows : fenêtre affichée, barre de titre cscl-ui fonctionnelle (réduire/agrandir/fermer), onglets déplaçables dans la fenêtre, bascule clair/sombre change dockview **et** le reste. Noter dans `spikes/phase0/NOTES.md` ce qui a dû être contourné pour le thème dockview.
- [ ] **Step 5: Commit** `spike(phase0): squelette tauri + cscl-ui + dockview`

### Task 2: Panneau éditeur CodeMirror 6

**Files:**
- Create: `spikes/phase0/src/panels/EditorPanel.tsx`, `spikes/phase0/src/panels/cmTheme.ts`, `spikes/phase0/src-tauri/src/files.rs`, `spikes/phase0/scripts/gen-big-file.mjs`

**Interfaces:**
- Produces (Rust) : `#[tauri::command] fn read_file(path: String) -> Result<String, String>` (UTF-8 seulement dans le spike).
- Produces (TS) : composant dockview `"editor"` avec `params: { path: string }`.
- Produces : `scripts/gen-big-file.mjs <out> <lines>` génère un fichier Rust de N lignes (défaut 100 000).

- [ ] **Step 1:** Dépendances `@codemirror/state @codemirror/view @codemirror/commands @codemirror/search @codemirror/language @codemirror/lang-rust @codemirror/lang-javascript`. `EditorPanel` crée un `EditorView` (basicSetup minimal : numéros de ligne, historique, recherche, coloration) sur le contenu de `read_file`.
- [ ] **Step 2:** `cmTheme.ts` : thème CodeMirror (`EditorView.theme`, `{dark: true}` et variante claire) basé sur les variables CSS cscl-ui ; `--font-mono` pour le texte.
- [ ] **Step 3:** Instrumentation latence : sur `keydown` (capture) mémoriser `event.timeStamp` ; dans un `ViewPlugin.update` avec `docChanged`, programmer `requestAnimationFrame` qui calcule `performance.now() - t`. Conserver les échantillons ; bouton « Latence p95 » dans l'en-tête du panneau qui affiche p50/p95/n et les envoie via la commande `report_metric` (Task 7).
- [ ] **Step 4:** Menu « Ouvrir un fichier » dans la barre de titre (`@tauri-apps/plugin-dialog`) → ajoute un panneau `editor`.
- [ ] **Step 5: Vérifier** : générer `node scripts/gen-big-file.mjs big.rs 100000`, l'ouvrir, faire défiler du début à la fin sans saccade visible, taper 200 caractères au milieu du fichier, p95 affiché.
- [ ] **Step 6: Commit** `spike(phase0): panneau éditeur codemirror`

### Task 3: Terminaux côté Rust (PTY + historique)

**Files:**
- Create: `spikes/phase0/src-tauri/src/terminal/mod.rs`, `spikes/phase0/src-tauri/src/terminal/scrollback.rs`
- Modify: `spikes/phase0/src-tauri/src/lib.rs` (état géré + commandes)

**Interfaces:**
- Produces :
  - `pub struct Scrollback { /* VecDeque<u8> */ }` avec `pub fn new(cap: usize) -> Self`, `pub fn push(&mut self, bytes: &[u8])`, `pub fn snapshot(&self) -> Vec<u8>`. Capacité utilisée : `1 << 20` (1 Mio).
  - `pub struct Terminals` (état Tauri) ; commandes :
    - `spawn_terminal(cols: u16, rows: u16) -> Result<u32, String>` (shell : `powershell.exe` sous Windows, `$SHELL` sinon `/bin/zsh` sous macOS ; répertoire = dossier personnel)
    - `attach_terminal(id: u32, on_data: tauri::ipc::Channel<Vec<u8>>) -> Result<(), String>` : envoie d'abord `snapshot()` puis le flux en direct ; remplace tout canal précédent.
    - `write_terminal(id: u32, data: String) -> Result<(), String>`
    - `resize_terminal(id: u32, cols: u16, rows: u16) -> Result<(), String>`
- Un thread lecteur par PTY : pousse dans `Scrollback` puis tente `channel.send` ; si l'envoi échoue (fenêtre fermée), il met le canal à `None` et **continue de lire** (le PTY ne doit jamais bloquer).

- [ ] **Step 1: Tests qui échouent** dans `scrollback.rs` :
```rust
#[test] fn keeps_everything_under_capacity() { let mut s = Scrollback::new(8); s.push(b"abc"); s.push(b"de"); assert_eq!(s.snapshot(), b"abcde"); }
#[test] fn caps_at_capacity() { let mut s = Scrollback::new(4); s.push(b"abcdef"); s.push(b"gh"); assert_eq!(s.snapshot(), b"efgh"); }
#[test] fn single_push_larger_than_capacity() { let mut s = Scrollback::new(3); s.push(b"123456789"); assert_eq!(s.snapshot(), b"789"); }
```
- [ ] **Step 2:** `cargo test -p <crate> scrollback` → échec (type absent).
- [ ] **Step 3:** Implémenter `Scrollback`. `// shortcut: la coupure peut tomber au milieu d'une séquence UTF-8/ANSI au réaffichage ; à couper sur une frontière de ligne en Phase 1.`
- [ ] **Step 4:** `cargo test` → PASS.
- [ ] **Step 5:** Implémenter `Terminals` et les commandes avec `portable-pty` (`native_pty_system()`).
- [ ] **Step 6: Commit** `spike(phase0): terminaux pty avec historique`

### Task 4: Registre panneaux ↔ fenêtres et multi-fenêtres

**Files:**
- Create: `spikes/phase0/src-tauri/src/registry.rs`, `spikes/phase0/src-tauri/src/windows.rs`
- Modify: `spikes/phase0/src-tauri/src/lib.rs`

**Interfaces:**
- Produces (Rust, `registry.rs`, sans dépendance Tauri) :
```rust
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PanelKind { Editor { path: String }, Terminal { term_id: u32 }, Welcome }
#[derive(Clone, Serialize, Debug)] #[serde(rename_all = "camelCase")]
pub struct PanelInfo { pub id: String, pub title: String, pub kind: PanelKind }
pub struct Registry { /* panels: HashMap<String, (PanelInfo, String /*window*/)>, drag: Option<String> */ }
pub struct Moved { pub from: String, pub source_now_empty: bool }
impl Registry {
  pub fn add(&mut self, info: PanelInfo, window: &str);
  pub fn remove(&mut self, id: &str) -> Option<PanelInfo>;
  pub fn window_of(&self, id: &str) -> Option<&str>;
  pub fn panels_in(&self, window: &str) -> Vec<PanelInfo>;           // trié par id pour un ordre stable
  pub fn move_to(&mut self, id: &str, to: &str) -> Result<Moved, String>; // Err si id inconnu ; Ok avec from==to si même fenêtre
  pub fn close_window(&mut self, window: &str, fallback: &str) -> Vec<PanelInfo>; // panneaux déplacés vers fallback
  pub fn begin_drag(&mut self, id: &str);
  pub fn end_drag(&mut self) -> Option<String>;                       // rend et efface le glisser en cours
}
```
- Produces (commandes Tauri, `windows.rs`) :
  - `list_panels(window: String) -> Vec<PanelInfo>`
  - `add_panel(window: String, kind: PanelKind) -> PanelInfo` (id = `p<n>` ; pour `Terminal`, le terminal existe déjà via `spawn_terminal`)
  - `close_panel(id: String)` (tue le terminal si c'en est un)
  - `move_panel(id: String, to: String, drop: Option<DropTarget>) -> Result<(), String>`
  - `new_window(x: Option<f64>, y: Option<f64>) -> Result<String, String>` (label `w<n>`, `drag_drop_enabled(false)`, même URL avec `?window=<label>`, position physique si fournie)
- Événements émis **vers une fenêtre précise** (`emit_to`) :
  - `panel-removed` → `{ id: string }` à la fenêtre source
  - `panel-added` → `{ panel: PanelInfo, drop: DropTarget | null }` à la fenêtre cible
  - `DropTarget = { groupId: string | null, position: "left" | "right" | "top" | "bottom" | "center" }` (struct Rust `DropTarget` en `Serialize + Deserialize`, `rename_all = "camelCase"`)
- Règles : quand `move_to` rend `source_now_empty`, la fenêtre source est fermée (sauf si c'est la dernière fenêtre). Sur `WindowEvent::CloseRequested` d'une fenêtre qui n'est pas la dernière : `close_window(label, fallback = dernière fenêtre active restante)` puis `panel-added` pour chaque panneau déplacé.

- [ ] **Step 1: Tests qui échouent** dans `registry.rs` :
```rust
fn term(id: &str, t: u32) -> PanelInfo { PanelInfo { id: id.into(), title: "t".into(), kind: PanelKind::Terminal { term_id: t } } }
#[test] fn move_changes_window() { let mut r = Registry::default(); r.add(term("p1",1),"main"); r.add(term("p2",2),"main"); let m = r.move_to("p1","w1").unwrap(); assert_eq!(m.from,"main"); assert!(!m.source_now_empty); assert_eq!(r.window_of("p1"), Some("w1")); }
#[test] fn move_last_panel_reports_empty_source() { let mut r = Registry::default(); r.add(term("p1",1),"w1"); assert!(r.move_to("p1","main").unwrap().source_now_empty); }
#[test] fn move_unknown_panel_errors() { assert!(Registry::default().move_to("nope","main").is_err()); }
#[test] fn drag_cancel_leaves_panel_in_place() { let mut r = Registry::default(); r.add(term("p1",1),"main"); r.begin_drag("p1"); assert_eq!(r.end_drag().as_deref(), Some("p1")); assert_eq!(r.end_drag(), None); assert_eq!(r.window_of("p1"), Some("main")); }
#[test] fn close_window_moves_panels_to_fallback() { let mut r = Registry::default(); r.add(term("p1",1),"w1"); r.add(term("p2",2),"main"); let moved = r.close_window("w1","main"); assert_eq!(moved.len(),1); assert_eq!(r.panels_in("main").len(),2); }
```
- [ ] **Step 2:** `cargo test registry` → échec.
- [ ] **Step 3:** Implémenter `Registry`.
- [ ] **Step 4:** `cargo test` → PASS.
- [ ] **Step 5:** Implémenter `windows.rs` (commandes + gestion `CloseRequested` + suivi de la dernière fenêtre focalisée via `WindowEvent::Focused`).
- [ ] **Step 6: Commit** `spike(phase0): registre panneaux/fenetres`

### Task 5: Panneau terminal + « Envoyer vers la fenêtre… »

C'est la solution de repli (B) de la spec ; elle sert aussi de base au glisser-déposer.

**Files:**
- Create: `spikes/phase0/src/panels/TerminalPanel.tsx`, `spikes/phase0/src/dock/sync.ts`
- Modify: `spikes/phase0/src/App.tsx`

**Interfaces:**
- Consumes : commandes et événements des Tasks 3 et 4.
- Produces (TS, `sync.ts`) : `bindWindow(api: DockviewApi, windowLabel: string): () => void` — au montage, `list_panels` puis `api.addPanel` pour chacun ; écoute `panel-added` (place selon `drop` : `position: { referenceGroup: drop.groupId, direction }`, `center` = dans le groupe) et `panel-removed` (`api.getPanel(id)?.api.close()` **sans** appeler `close_panel`).
- Fermer un onglet par l'utilisateur → `close_panel(id)` ; un retrait déclenché par `panel-removed` ne doit pas appeler `close_panel` (drapeau local).
- Au tout premier lancement, si `list_panels("main")` est vide, ajouter un panneau `Welcome` via `add_panel` (remplace la disposition codée en dur de la Task 1).

- [ ] **Step 1:** `TerminalPanel` (`@xterm/xterm` + `@xterm/addon-fit`) : à l'affichage, `attach_terminal(termId, channel)` ; `onData` → `write_terminal` ; `ResizeObserver` → fit + `resize_terminal`. Thème xterm dérivé des variables cscl-ui.
- [ ] **Step 2:** Bouton « Nouveau terminal » (barre de titre) : `spawn_terminal` puis `add_panel`. Bouton « Nouvelle fenêtre » : `new_window()`.
- [ ] **Step 3:** Menu contextuel d'onglet (`Menu` de cscl-ui) : « Envoyer vers la fenêtre… » listant les autres fenêtres + « Nouvelle fenêtre » → `move_panel`.
- [ ] **Step 4: Vérifier (manuel, Windows)** : lancer `ping -t 127.0.0.1` dans un terminal ; l'envoyer dans une nouvelle fenêtre placée sur le second écran ; le ping continue sans trou visible et l'historique est là ; fermer cette fenêtre → le panneau revient dans `main`, le ping tourne toujours (Review Focus 2). Déplacer le dernier panneau d'une fenêtre → elle se ferme (Review Focus 5).
- [ ] **Step 5: Commit** `spike(phase0): terminal et envoi vers une autre fenetre`

### Task 6: Glisser-déposer entre fenêtres (approche A)

**Files:**
- Create: `spikes/phase0/src/dock/crossWindowDnd.ts`
- Modify: `spikes/phase0/src-tauri/src/windows.rs`, `spikes/phase0/src/App.tsx`

**Interfaces:**
- Produces (Rust) : `begin_panel_drag(id: String)`, `drop_panel_here(window: String, drop: DropTarget) -> Result<(), String>` (prend `end_drag()`, puis `move_panel` ; si `end_drag()` est `None` → `Ok(())` sans rien faire), `end_panel_drag_outside(id: String) -> Result<Option<String>, String>` (si le glisser est encore actif et que `app.cursor_position()` n'est dans les bornes d'aucune fenêtre : `end_drag()`, `new_window` à la position du curseur, `move_panel` dedans, rend le label ; si le curseur est dans une fenêtre : **ne touche pas** au glisser et rend `None`, car le `drop_panel_here` de la fenêtre cible peut arriver après le `dragend` de la source — un glisser abandonné est simplement remplacé au prochain `begin_panel_drag`).
- Produces (TS) : `bindCrossWindowDnd(api: DockviewApi, windowLabel: string): () => void`.

- [ ] **Step 1:** Fenêtre source : `api.onWillDragPanel(e => { e.nativeEvent.dataTransfer?.setData("application/x-absinthe-panel", e.panel.id); invoke("begin_panel_drag", { id: e.panel.id }) })` ; sur `dragend` de l'onglet : `invoke("end_panel_drag_outside", { id })`.
- [ ] **Step 2:** Fenêtre cible : `api.onUnhandledDragOver(e => { if (e.nativeEvent instanceof DragEvent && e.nativeEvent.dataTransfer?.types.includes("application/x-absinthe-panel")) e.accept() })` → dockview affiche son aperçu de dépôt ; `api.onDidDrop(e => invoke("drop_panel_here", { window, drop: { groupId: e.group?.id ?? null, position: e.position } }))`. Le glisser interne à une fenêtre reste géré par dockview (vérifier que `getData()` non nul ⇒ on n'intercepte pas).
- [ ] **Step 3: Vérifier (manuel, Windows, deux écrans)** et consigner chaque résultat dans `NOTES.md` :
  1. glisser un onglet de `main` vers une zone précise (gauche/droite/haut/bas/centre) de `w1` sur l'autre écran → l'aperçu s'affiche, le panneau atterrit au bon endroit, le terminal continue ;
  2. lâcher sur le bureau du second écran → nouvelle fenêtre sous le curseur, sur cet écran ;
  3. Échap pendant le glisser, puis lâcher sur la fenêtre d'origine → rien ne change, aucune fenêtre créée (Review Focus 1).
- [ ] **Step 4:** Si l'étape 3 échoue sous WebView2 (les données du glisser ne traversent pas les fenêtres) : essayer `dndStrategy="pointer"` avec suivi du curseur par le cœur (`cursor_position` + bornes des fenêtres) et `api.dispatchUnhandledDragOver(...)` côté cible ; consigner quelle stratégie fonctionne. Si aucune ne fonctionne proprement, le noter : la Phase 1 basculera sur la solution B (Task 5).
- [ ] **Step 5: Commit** `spike(phase0): glisser-deposer entre fenetres`

### Task 7: Instrumentation et scripts de mesure

**Files:**
- Create: `spikes/phase0/src-tauri/src/metrics.rs`, `spikes/phase0/scripts/measure-windows.ps1`, `spikes/phase0/scripts/measure-macos.sh`, `spikes/phase0/scripts/gen-50mb.mjs`

**Interfaces:**
- Produces : `report_metric(name: String, value: f64)` ajoute une ligne `name,value,timestamp` à `<app_data_dir>/metrics.csv`.
- Démarrage : `Instant` noté au tout début de `main()` et gardé dans l'état ; commande `mark_interactive()` qui écrit `startup_interactive_ms` (écart depuis cet instant), une seule fois par processus. La fenêtre `main` l'appelle au premier `requestAnimationFrame` après le montage de dockview.
- Tâches longues : un `PerformanceObserver({ type: "longtask" })` enregistre la plus longue ; bouton « Rapport » → `report_metric("max_longtask_ms", …)` puis remise à zéro.

- [ ] **Step 1:** Implémenter `metrics.rs`, `mark_interactive`, l'observateur de tâches longues.
- [ ] **Step 2:** `measure-windows.ps1` : lance le binaire release, attend 10 s, somme la mémoire privée (Private Working Set) du processus et de **tous ses descendants** (dont `msedgewebview2.exe`) via `Win32_Process.ParentProcessId` ; répète pour 1 puis 2 fenêtres (l'utilisateur ouvre la seconde quand le script le demande) ; affiche le tableau.
- [ ] **Step 3:** `measure-macos.sh` : même chose avec `footprint` ; les processus WebKit (`com.apple.WebKit.WebContent`, `.Networking`, `.GPU`) ne sont pas des descendants du binaire : identifier ceux apparus après le lancement (liste avant/après) et les additionner.
- [ ] **Step 4:** `gen-50mb.mjs` génère un fichier texte de 50 Mo (lignes de 80 caractères).
- [ ] **Step 5: Vérifier** : `pnpm tauri build` puis `measure-windows.ps1` affiche des valeurs non nulles et cohérentes (comparer avec le Gestionnaire des tâches).
- [ ] **Step 6: Commit** `spike(phase0): instrumentation et scripts de mesure`

### Task 8: Mesures Windows, procédure macOS, ADR

**Files:**
- Create: `docs/perf/2026-phase0-windows.md`, `docs/perf/2026-phase0-macos.md` (gabarit à remplir par l'auteur), `docs/perf/PROCEDURE-macos.md`
- Create: `docs/adr/0001-tauri-plutot-que-slint.md`, `0002-etat-detenu-par-le-coeur-rust.md`, `0003-codemirror-6.md`, `0004-dockview-et-glisser-entre-fenetres.md`, `0005-terminal-xterm-portable-pty.md`, `0006-budgets-de-performance.md`

- [ ] **Step 1:** Exécuter toutes les mesures sous Windows (build release) : démarrage (5 lancements à froid, médiane), mémoire 1 et 2 fenêtres, latence p95 (100 000 lignes, 200 frappes), `cat` 50 Mo (`Get-Content` sous PowerShell) avec `max_longtask_ms`. Remplir `2026-phase0-windows.md` : machine (CPU, RAM, Windows), valeurs, budget, OK/KO.
- [ ] **Step 2:** `PROCEDURE-macos.md` : pas à pas pour l'auteur — récupérer le dépôt sur le Mac, prérequis (Xcode CLT, Rust, Node 24, pnpm), `pnpm install && pnpm tauri build`, puis chaque mesure (mêmes scénarios que Windows, dont les trois scénarios de glisser-déposer de la Task 6 avec deux écrans branchés), et où reporter les chiffres dans `2026-phase0-macos.md`.
- [ ] **Step 3:** Rédiger les ADR (format : contexte, options, décision, conséquences, statut). `0004` indique la stratégie de glisser qui a fonctionné (ou l'échec et le repli B). `0006` reprend les budgets et les résultats Windows ; le statut reste « en attente des mesures macOS ».
- [ ] **Step 4: Commit** `docs(phase0): mesures windows, procedure macos, ADR`
- [ ] **Step 5: Point de passage auteur** : l'auteur suit `PROCEDURE-macos.md` et remplit `2026-phase0-macos.md`. Ensuite, l'assistant met à jour les ADR avec les résultats macOS, et l'auteur prend la décision go / no-go de la Phase 1.
