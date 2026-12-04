# Phase 2 — mesures Windows

Date : 2026-12-04 · Build : release (`pnpm tauri build --no-bundle`, identifiant de l'instance de vérification), binaire
`absinthe.exe` 8,1 Mo · branche `main` après la Task 10 (`94d23b1`) et la Task 11 · serveurs livrés : rust-analyzer
2026-11-29 (`0.3.3138-standalone`), vtsls 0.3.0, @tailwindcss/language-server 0.16.0, Node 26.14.0.

**Machine :** AMD Ryzen 7 7700X (8 cœurs), 31 Go, Windows 11 Pro build 26300, WebView2 158.0.4370.45.

**Projet mesuré :** ce dépôt (workspace Cargo de 4 crates dont l'application Tauri 2, monorepo pnpm `ui/` React +
Tailwind) : le « projet Tauri » du budget.

**Mémoire = octets privés** (`PrivateUsage`, `Get-Process … PrivateMemorySize64`) de chaque processus : c'est ce
qu'affiche la barre d'état, plus élevé que la colonne « Mémoire » du Gestionnaire des tâches (ensemble de travail
privé, utilisée par les budgets de la Phase 1). Pour rust-analyzer : 2 911 Mo privés pour 2 241 Mo d'ensemble de travail.

## Résumé

| Mesure | Résultat | Budget | OK |
|---|---|---|---|
| IDE + serveurs, ce dépôt, `status.rs` + `StatusBar.tsx` ouverts, 4 min après le lancement | **3,86–3,89 Go** (pic 4,13–4,15 Go) | < 2,5 Go *(choix de l'assistant)* | ❌ |
| dont rust-analyzer | **2,89–2,92 Go** | — | — |
| Complétion Rust (`sys.` dans `status.rs`, rust-analyzer), p95 de la frappe à la liste affichée | **152,1 ms** / **152,8 ms** (p50 144,6 / 145,7 ; 2 × 40) | — (pas de budget) | — |
| Complétion TSX (`core.` dans `StatusBar.tsx`, vtsls), p95 | **149,8 ms** (p50 142,1 ; n = 40) | — | — |
| Installateur NSIS avec les serveurs livrés | **65,43 Mo** (`phase2-installer-windows.md`) | — | — |

## Mémoire de rust-analyzer : ce que changent ses réglages

La mesure du contrôleur (2026-12-03, build de développement, ce dépôt) : **~3 800 Mo** dans la barre d'état, dont
rust-analyzer 3 407 Mo, WebView2 281, PowerShell 59, Node 28, `absinthe` 11.

**Méthode** (`scripts/perf/ra-memory.mjs`, Windows) : rust-analyzer livré lancé seul, sans l'IDE, avec les capacités
client de l'IDE ; un réglage par lancement (envoyé en `initializationOptions`, et en réponse à
`workspace/configuration`) ; ouverture de `src-tauri/src/status.rs` ; à la fin du chargement, un survol
(`System::new`), une complétion (`sys.`), un survol de `#[tauri::command]` ; puis octets privés de rust-analyzer et de
ses enfants (serveur de macros procédurales, `cargo`) relevés toutes les 10 s pendant **3 minutes**. « Au chargement »
= premier relevé, « pic » = maximum, « après 3 min » = dernier relevé. Un lancement à la fois, cache de `target/`
chaud (les scripts de build et les macros sont déjà compilés).

| Réglage (`rust-analyzer.…`) | Au chargement | Pic | Après 3 min | 1er survol | Complétion |
|---|---|---|---|---|---|
| aucun (défaut), 1er lancement | 3 794 Mo | 3 794 Mo | **2 984 Mo** | 810 ms | 18 ms |
| aucun (défaut), 2e lancement | 3 781 Mo | 3 781 Mo | **2 950 Mo** | 804 ms | 21 ms |
| `cachePriming.enable = false`, 1er lancement | **1 568 Mo** | 3 419 Mo | **2 782 Mo** | 8 306 ms | 21 ms |
| `cachePriming.enable = false`, 2e lancement | **1 566 Mo** | 3 434 Mo | **2 787 Mo** | 8 122 ms | 20 ms |
| `cachePriming.numThreads = 2` | 3 590 Mo | 3 590 Mo | 2 889 Mo | 797 ms | 20 ms |
| `cachePriming.numThreads = 1` | 3 629 Mo | 3 629 Mo | 2 908 Mo | 505 ms | 24 ms |
| `numThreads = 2` + `cachePriming.numThreads = 2` | 3 511 Mo | 3 511 Mo | 2 825 Mo | 789 ms | 21 ms |
| `lru.capacity = 32` (défaut 128) | 3 790 Mo | 3 790 Mo | 2 967 Mo | 819 ms | 21 ms |
| `cachePriming.enable = false` + `lru.capacity = 32` | 1 584 Mo | 3 463 Mo | 3 463 Mo | 8 531 ms | 21 ms |
| `procMacro.enable = false` | 3 616 Mo | 3 616 Mo | 2 837 Mo | 813 ms | 16 ms |
| `cargo.buildScripts.enable = false` | 3 796 Mo | 3 796 Mo | 2 996 Mo | 810 ms | 21 ms |
| `cargo.allTargets = false` | 3 772 Mo | 3 772 Mo | 2 883 Mo | 928 ms | 23 ms |
| `checkOnSave = false`, avec un enregistrement (`didSave`) | 3 664 Mo | 3 664 Mo | 2 922 Mo | 814 ms | 21 ms |
| aucun, avec un enregistrement (`didSave`) | 3 797 Mo | 3 797 Mo | 2 895 Mo | 819 ms | 20 ms |

Écart entre deux lancements identiques : ~35 Mo (défaut) et ~5 Mo (`cachePriming` coupé).

Survol et complétion corrects dans tous les cas (même type au survol, 40 à 46 propositions, aucun diagnostic sur
`status.rs`) : aucun réglage essayé ne casse l'analyse de ce fichier — mais `procMacro.enable = false` et
`cargo.buildScripts.enable = false` retirent l'expansion des macros (`#[derive(Serialize)]`, `#[tauri::command]`,
`generate_context!`) et les fichiers générés par les `build.rs` : de faux diagnostics et des complétions manquantes
ailleurs dans un projet Tauri. Ils ne sont pas retenus.

**Lecture (rust-analyzer seul) :**
- Sa mémoire sur un projet Tauri vient de l'analyse des **dépendances** dont le fichier ouvert a besoin (Tauri,
  `windows-sys`, `sysinfo`, `serde`…), pas d'un cache réglable : aucun réglage ne la fait passer sous ~2,8 Go après
  3 minutes. `lru.capacity` ne change rien.
- `cachePriming.enable = false` (pas de précalcul de tout le workspace au chargement) est le seul réglage qui
  compte **ici** : 1,57 Go au lieu de 3,79 Go tant qu'on n'a rien demandé, pic −360 Mo, −200 Mo après 3 min ; prix :
  premier survol d'un fichier ~8 s au lieu de 0,8 s. **Mais dans l'IDE, il fait l'inverse** (section suivante).
- Le nombre de fils (`numThreads`, `cachePriming.numThreads`) abaisse un peu le pic (−200 Mo), pas le reste.
- `checkOnSave` : le `cargo check` lancé à l'enregistrement est un processus à part, de courte durée (rien à recompiler
  ici) ; il ne change pas la mémoire de rust-analyzer.
- `procMacro` / `cargo.buildScripts` coupés : gain nul ou faible, et ils cassent l'analyse d'un projet Tauri.

## IDE + serveurs : avant / après

**Méthode** : build release, instance isolée, `ABSINTHE_PERF_FILE=src-tauri/src/status.rs` et ce dépôt en argument
(disposition vierge), `ui/src/workbench/StatusBar.tsx` ouvert 5 s après par `open_file` ; la commande `app_memory` de
la barre d'état (octets privés par groupe) relevée toutes les 10 s pendant 4 min, puis l'arbre de processus relevé par
PowerShell (`Get-Process`, ~60 Mo de plus : relevé un peu plus tard, `conhost` compris). L'IDE demande en plus du banc : indices en ligne, runnables, diagnostics.
« Avant » = rust-analyzer sans réglage (un `languages.toml` utilisateur via `ABSINTHE_CONFIG_DIR`), « essai » =
`cachePriming.enable = false`. Deux passages chacun, dans les deux ordres.

| Groupe (barre d'état) | Sans réglage (= défaut livré) | `cachePriming.enable = false` (essai, non retenu) |
|---|---|---|
| rust-analyzer (+ serveur de macros) | **2 924 / 2 893 Mo** | 3 449 / 3 416 Mo |
| vtsls (+ 2 `tsserver` + `typesMap`) | 424 / 426 Mo | 427 / 425 Mo |
| tailwindcss-language-server | 325 / 326 Mo | 329 / 321 Mo |
| Interface (WebView2, 6 processus) | 205 / 206 Mo | 202 / 259 Mo |
| IDE (`absinthe.exe`) | 9 / 8 Mo | 8 / 9 Mo |
| **Total** | **3 889 / 3 861 Mo** (pic 4 154 / 4 133) | 4 417 / 4 431 Mo (pic 4 672 / 4 702) |

- rust-analyzer atteint son palier en moins de 15 s et n'en bouge plus pendant les 4 minutes (les deux réglages).
- **Dans l'IDE, couper le précalcul coûte ~520 Mo** au lieu d'en faire gagner 200 : les indices en ligne, les
  runnables et les diagnostics du fichier sont calculés sans les caches précalculés. **Aucun réglage de mémoire n'est
  donc livré** (commit `c21a973`, qui annule l'essai de `e033bf8`).
- **Budget de 2,5 Go non tenu : 3,9 Go**, dont 2,9 Go pour rust-analyzer seul ; sans lui, IDE + vtsls + Tailwind +
  interface = ~965 Mo. Le budget ne peut pas être tenu sur un projet Tauri avec rust-analyzer complet ; options pour
  l'auteur : un budget « IDE + serveurs hors rust-analyzer » (< 1,2 Go) et rust-analyzer suivi à part, ou couper
  des fonctions de rust-analyzer (macros procédurales, scripts de build) au prix de faux diagnostics.
  **Décision de l'auteur (2026-12-04)** : budget « IDE + serveurs hors rust-analyzer » (tenu : ~965 Mo) ;
  rust-analyzer suivi à part, rien n'est coupé.
- Mesure du contrôleur (build de développement, ~3 800 Mo dont rust-analyzer 3 407 Mo) cohérente : même ordre de
  grandeur ; rust-analyzer y était au-dessus du palier mesuré ici, probablement après plus de travail dans le projet (plusieurs
  fichiers ouverts, recherches).
- Correction trouvée en route (commit `e033bf8`) : rust-analyzer ne lit que `initializationOptions` au démarrage et ne
  demande sa configuration qu'après `workspace/didChangeConfiguration` ; le cœur la lui envoie désormais juste après
  `initialized`. Avant, « Vérifier avec Clippy » ne s'appliquait qu'après un changement du réglage.
- **Infobulle de la barre d'état** : la mémoire se détaille par groupe (« rust-analyzer 2,9 Go · vtsls 424 Mo ·
  tailwindcss-language-server 325 Mo · Interface 205 Mo · IDE 8 Mo », du plus gros au plus petit, plus « Terminaux » et chaque adaptateur de débogage) ; un groupe = un
  enfant direct de l'IDE et tout ce qu'il a lancé, nommé par son programme ou, pour Node, par son script.

## Latence de complétion

**Méthode** (`scripts/perf/completion-latency.mjs`) : instance isolée (release, `--remote-debugging-port=9222`), une
ligne `sys` (Rust) ou `core` (TSX) insérée dans une fonction du fichier ouvert ; 41 fois : frappe de `.` (événement
clavier CDP), puis Échap et Retour arrière, 400 ms d'attente. Sonde dans la page : `keydown` (capture) → la liste
`.cm-tooltip-autocomplete` apparaît avec des éléments (MutationObserver) → **double** `requestAnimationFrame` (même
fin que la sonde de frappe de la Phase 1 : image présentée). Le premier relevé (cache froid) est écarté.

| Langage (serveur) | Session | n | 1er (froid) | p50 | p95 | max |
|---|---|---|---|---|---|---|
| Rust (rust-analyzer), `sys.` dans `status.rs` | tous les serveurs, sans réglage | 40 | 184 ms | 144,6 ms | **152,1 ms** | 152,4 ms |
| Rust, 2e passage | idem | 40 | 189 ms | 145,7 ms | **152,8 ms** | 154,0 ms |
| Rust, essai `cachePriming.enable = false` | idem | 2 × 40 | 186–189 ms | 144,0–144,9 ms | 151,1–152,2 ms | 152,3 ms |
| TSX (vtsls), `core.` dans `StatusBar.tsx` | vtsls + Tailwind seuls | 40 | 167 ms | 142,1 ms | **149,8 ms** | 151,9 ms |

- **Plancher de 100 ms** : `@codemirror/autocomplete` attend `activateOnTypingDelay` (100 ms par défaut) avant de
  demander la complétion d'une frappe. Le serveur et l'affichage ne comptent que pour le reste (~45 ms en Rust comme en TSX).
  Piste pour la Phase 7 (Task 2, « complétion complète et fiable ») : abaisser ce délai pour les caractères
  déclencheurs (`.`, `::`), en mesurant l'effet sur la charge des serveurs.
- Frappes injectées par CDP : pas de file d'événements Windows, la latence réelle au clavier est un peu plus élevée.

## Réserves

- Mesures sur une machine de 31 Go : la mémoire de rust-analyzer ne dépend presque pas de la machine, mais le Mac 8 Go
  risque le swap au pic du chargement — à mesurer (`PROCEDURE-macos.md`, section « Phase 2 »).
- Un seul fichier Rust ouvert et un seul survol : en travaillant (plusieurs fichiers, recherche de références dans tout
  le workspace), rust-analyzer garde davantage de résultats en mémoire.
- Le banc de rust-analyzer tourne sans l'IDE ; l'IDE lui-même ajoute WebView2 (~200–300 Mo) et ses autres serveurs.
