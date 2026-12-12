# HANDOFF : migration Tauri → GPUI, parité visuelle (étape 1b)

État au 2026-12-10, fin de journée : étape 3 faite (§7 ter), reste en §8. Branche locale `migration-gpui`. **Rien n'est
poussé ni fusionné.**

Lire aussi `docs/migration-gpui.md` (le plan : étapes, décisions, mesures) et `CLAUDE.md` (règle des langues).

---

## 1. Ce que l'auteur demande (ses mots, à respecter à la lettre)

- « tu t'arrêtes pas tant que l'app ne ressemble pas à 99% à la version Tauri »
- « c'est une migration intégrale […] on reproduis tout au milimètre près ». La règle du cahier §15 (pas d'interface
  décorative) **ne s'applique pas** : chaque élément de l'UI Tauri est reproduit, même si sa fonction n'est pas encore portée.
- « Base toi sur l'UI de la branche main et "traduis" la en GPUI ». La référence est le **code UI** (`ui/src/**/*.tsx`, les CSS,
  et la bibliothèque `ui/node_modules/@coresys/cscl-ui/dist/**.js`), **pas** les maquettes `docs/design/jet-*`, qui ont dérivé.
  `ui/` est quasi identique entre `main` et `migration-gpui` : lire l'arbre de travail suffit.
- « faut faire tous les écrans possible. Les menus, les submenus, les pop-up, les fenêtres, les modals etc... Tout de A à Z. »
- « ne t'arrêtes pas avant d'avoir finie » ; mode autonome (« full-auto ») : pas de questions, avancer, et ne signaler à la fin
  que ce que l'auteur doit regarder.

## 2. Règles permanentes

- **Langues** : aucun texte visible en dur. Chaque clé existe dans `locales/en.json` **et** `locales/fr.json`.
  - En Rust : `absinthe_i18n::tr!("cle")` ou `tr!("cle", nom = valeur)`, avec une clé littérale, jamais dans un `const`.
  - Pluriels : `absinthe_i18n::trn!("x_one", "x_other", n)`, ajouté dans cette session (`crates/i18n/src/lib.rs`, `is_one` : le
    français met 0 et 1 au singulier).
  - Vérification : `cargo test -p absinthe-i18n`.
  - Réutiliser les clés de l'UI Tauri (même nom), n'en créer que si elles manquent.
- **Builds sur D: seulement**, jamais dans le temp de C: (disque plein) :
  - Commande : `export CARGO_TARGET_DIR=D:/DEV/_build/absinthe && cargo build -p absinthe-app` (profil debug).
  - Binaire : `D:\DEV\_build\absinthe\debug\absinthe-gpui.exe`.
  - Pas de release sans raison (trop de disque).
- **Captures** : seulement la fenêtre de l'app (PrintWindow, CDP), **jamais l'écran entier** : les autres fenêtres de l'auteur
  sont privées.
- **Git** :
  - Un commit par morceau terminé, message en français sans accents, au style des précédents
    (`feat(app): panneau X comme X.tsx (…)`).
  - Terminer le message par `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` (ou le modèle utilisé).
  - Signature GPG : si elle échoue, ne **jamais** la contourner. Noter le commit dans `.superpowers/pending-commits.md`.
  - **Demander avant tout push ou merge.**
  - Attention aux fichiers parasites : `git status` avant `git add -A`.
- **Éditeur** : Seoloon. N'ajouter aucune trace de CoreSys (le nom du paquet `@coresys/cscl-ui` existe déjà, ne pas en ajouter).
- **Clavier AZERTY** : toute action a un point d'entrée visible.
- **Raccourcis de code** : une fonction non portée garde son entrée visible, inerte ou grisée, avec un commentaire
  `// shortcut: <limite>, <quand la lever>`. Il y en a 39 dans `crates/app/src` (`grep -rn "shortcut:" crates/app/src`).

## 3. Outils de comparaison (copiés dans `scripts/test/gpui-parity/`)

Ils écrivent dans `D:\DEV\_build\scratch\out` (hors du dépôt) ; les données de l'instance GPUI de test sont dans
`D:\DEV\_build\scratch\data`.

### Côté Tauri (la référence)

- **Instance de référence :** une instance Tauri release tourne déjà :
  - commande : `D:\DEV\_build\absinthe\release\absinthe.exe D:\DEV\AbsintheIDE\crates\core` ;
  - CDP ouvert sur le port 9222 (lancée avec `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222`) ;
  - fenêtre de 1280×720 en px CSS ;
  - **elle utilise le vrai dossier de données de l'auteur** : remettre en état tout ce qu'on y change (projets récents,
    disposition).
- **Si elle n'est plus là :** la relancer ainsi (PowerShell) :
  ```powershell
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9222'; & D:\DEV\_build\absinthe\release\absinthe.exe D:\DEV\AbsintheIDE\crates\core
  ```
- **Commandes CDP :** `node scripts/test/cdp.mjs home <cmd>`. `home` désigne la fenêtre de projet.

  | Commande | Effet |
  |---|---|
  | `click X Y` / `rclick X Y` | Clic gauche ou droit, en px CSS |
  | `type "texte"` | Saisie |
  | `key <Key> <vk> [mods]` | Touche, avec 2 = Ctrl et 8 = Maj |
  | `shot D:/DEV/_build/scratch/out/tauri-X.png` | Capture |
  | `eval "(function(){ … })()"` | Exécute du JS |

  - **Utiliser `eval` pour mesurer** : `getBoundingClientRect` et `getComputedStyle`. C'est la façon fiable d'obtenir les tailles
    exactes.
  - **Dans les `eval` :** écrire `function(){}` et pas `=>`. Le `>` passé par le shell a créé des fichiers parasites. Deux
    fichiers vides ont déjà été commités par erreur, puis retirés dans `3f2f09b`.

### Côté GPUI

- **Capture :** `powershell -NoProfile -File scripts/test/gpui-parity/shot.ps1 -name gpui-X -clicks "x,y;r:x,y;m:x,y" [-after "texte"] [-keys "..."] [-folder none]`.
  - Le script lance `absinthe-gpui.exe` avec `ABSINTHE_DATA_DIR=D:\DEV\_build\scratch\data` sur `crates\core`, à la même
    taille que Tauri.
  - Il envoie des messages souris à **sa** fenêtre : `r:` pour le clic droit, `m:` pour un survol seul suivi de 900 ms
    d'attente (infobulles).
  - Il tape `-after`, capture, puis ferme l'app.
  - Il s'appuie sur `scripts/test/gpui-driver.ps1`.
- **Avant chaque capture GPUI**, `rm -rf /d/DEV/_build/scratch/data/gpui-layout` : sinon la disposition enregistrée de la
  capture précédente est restaurée.
- **Ouvrir `Cargo.toml` :** le clic `175,185` (dans l'explorateur) l'ouvre, comme dans l'état habituel de Tauri.

### Comparer

- **Écart de pixels :**
  ```
  python3 scripts/test/gpui-parity/cmp.py D:/DEV/_build/scratch/out/tauri-X.png D:/DEV/_build/scratch/out/gpui-X.png D:/DEV/_build/scratch/out/X [x y w h]
  ```
  - Le script empile Tauri, GPUI et la différence (×4) dans `X.png`, puis affiche le pourcentage de pixels différents.
  - La capture GPUI a 8 px de bordure invisible à gauche, que le script retire ; elle n'a pas de décalage vertical.
  - Toujours **regarder l'image** (outil Read), pas seulement le pourcentage.
- **Transitions de couleur :** `python3 scripts/test/gpui-parity/col.py x y0 y1 prefix` liste les changements de couleur le long
  d'une colonne dans `tauri-prefix.png` et `gpui-prefix.png`. C'est utile pour mesurer les hauteurs et les marges au pixel près.
- **Zoomer sur un détail :** recadrer avec PIL et agrandir ×3, puis lire l'image.
- **Cible :**
  - moins de 3 à 4 % de pixels différents par zone ;
  - le reste doit venir du lissage du texte : DirectWrite et Skia ne sont pas identiques, c'est accepté ;
  - même taille, même position, même couleur et même rayon à ±1 px.

## 4. Où en est la parité (commits de cette branche, du plus récent au plus ancien)

| Commit | Écran | Écart mesuré |
|---|---|---|
| `27b8823` | Panneau Dépendances (`DependenciesPanel.tsx`) : 360 px, sections par gestionnaire, filtres, recherche, « Vérifier les mises à jour » (réseau), menus ; chaque action tapée dans un terminal après confirmation (`TerminalPanel::open_typed`) | visuel vérifié |
| `2f1f9b9` | Panneau Git (`GitPanel.tsx`, `workbench/git_panel.rs`) : branche, Pull/Push/Stash, message et Commit (Ctrl+Entrée, Amend), listes et menus, Stash, Worktrees, bandeau d'état ; Ctrl+Maj+G | visuel vérifié |
| `ea8c8b9` | Panneau Sortie (`OutputPanel.tsx`, `output.rs`) : journal des serveurs suivi en direct | visuel vérifié |
| `be456cc` | Explorateur : créer, renommer en ligne, couleurs Git, ignorés, compteurs d'erreurs, clavier | |
| `8f9d9d8` `cddfac1` `7b641d4` | Accueil : Cloner, SSH (formulaire), Réglages en modale ; Paquet de diagnostic ; `ui::modal` | |
| `ab12068` … `ae7bb9d` | Réglages complets (tous les onglets) | 3,6 à 8,3 % selon l'onglet (données différentes) |
| `65148ff` | Panneau Problèmes (`ProblemsPanel.tsx`) : filtres par gravité avec nombres, champ Filtrer, groupes par fichier, menus clic droit (copier ; agent et correctifs grisés), pastilles d'erreurs et d'avertissements dans l'onglet | 2,8 % (zone du panneau) |
| `60096b8` | Panneau Rechercher (`SearchPanel.tsx`) : colonne de 298 px sans barre d'onglets, champs, Aa / ab\| / .*, Remplacer replié (inerte), interrupteur des fichiers ignorés, résultats virtualisés, marques, pastilles | 4,3 % vide ; 6,6 % avec résultats (texte) |
| `75d078b` | Terminal façon xterm (marges, ANSI du thème, curseur), groupe du bas à 244 px, barre d'état suivant le groupe actif, infobulles placées (`ui::Tipped`), raccourcis lus sur le clavier (Ctrl+² en AZERTY) | terminal 2,3 % |
| `54d7d0d` | Éditeur façon CodeMirror : chemin, gouttière, lignes de 21 px, ligne active, couleurs TOML ; badge de type et point « non enregistré » dans l'onglet ; barres de défilement fines | éditeur 3,9 % |
| `ca10a7f` `427b8a8` | Barre d'état : serveurs de langage, menu des problèmes, Ln/Col, indentation, encodage, fin de ligne, langage, menu du mode restreint, Pull et Push | égale, hors valeurs |
| `85aeb36` | Bandeau de confiance, Exécuter et Déboguer grisés en mode restreint, onglets au gabarit de dockview | 2,9 % |
| `8bfc130` | Accueil (`Home.tsx`) : marque, actions, projets récents en dossiers, carte de détection, fond à points errants | 3,2 % |
| `9d2a7e3` | Menu des branches (`BranchPicker.tsx`), opérations Git avec confirmation | |
| `733ee10` | Palette (`Palette.tsx`) : onglets, scripts, commandes, fichiers, projets, `:ligne`, menu d'actions | |
| `948ad5f` | Dialogues cscl-ui (confirmer, saisir, échec), corbeille de l'explorateur | |
| plus anciens | Ligne de titre en îlots et leurs menus, barre d'activités, îlots flottants, onglets de 36 px, menus contextuels d'onglet et d'explorateur | atelier complet 4,2 % |

## 5. Architecture de `crates/app` (binaire `absinthe-gpui`)

| Fichier | Rôle |
|---|---|
| `main.rs` | Polices (Sora, JetBrains Mono), thème `assets/themes/absinthe.json` (sombre et clair), assets : icônes Lucide avec un trait passé à 1,75, `brand/*.svg`, liaisons de touches |
| `shell.rs` | `Shell` (runtime tokio, fs, `store`, terminaux, confiance, LSP, événements) et `Project` : problèmes, serveurs, recherche, Git, détection |
| `windows.rs` | Ouverture de l'accueil et des fenêtres de projet |
| `workbench.rs` | Fenêtre de projet : `DockArea`, enregistrement des panneaux (`register_panel` pour la restauration, global `Restoring`), `add(...)`, `show_search`, `show_problems`, `toggle_*`, confiance, raccourcis. `BOTTOM_HEIGHT = 246` |
| `workbench/chrome.rs` | Ligne de titre (îlots, menus), barre d'activités, barre d'état |
| `workbench/group.rs` | Actions de groupe, `LastEditor` (onglet actif du groupe actif, utilisé par la barre d'état) |
| `workbench/tab_menu.rs` | Menu clic droit des onglets |
| `workbench/branches.rs` | Menu des branches |
| `ui/mod.rs` | Primitives cscl-ui : voir le détail sous le tableau |
| `ui/menu.rs` | Menus (`Entry::item(..).icon().shortcut().disabled()`, `Entry::Separator`, sous-menus), `menu::show(items, pos, end, window, cx)`, `menu::dropdown`, `menu::context`. Placement et animation repris de `Menu.js` (fondu et échelle 0,92) |
| `ui/dialog.rs` | `confirm`, `prompt`, `fail` (modales cscl-ui), `dialog::field` (TextField de 36 px) |
| `style.rs` | Jetons absents du thème gpui (`style::tokens(cx)` : surface_raised, accent_muted, accent_2, accent_2_muted, danger_muted, syntax_*…), `badge(label, color, width)` des types de fichier, `file_type(name…)` |
| `home.rs` | Accueil |
| `palette.rs` | Palette |
| `commands.rs` | Registre des commandes de la palette (beaucoup en `pending`) |
| `keymap.rs` | Port de `keymap.ts` : `keymap::label(id)` pour afficher, `physical_key(id)` |
| `explorer.rs` | Explorateur |
| `editor.rs` | Panneau éditeur, `status()` |
| `terminal.rs` | Terminal |
| `search_panel.rs` | Rechercher |
| `problems.rs` | Problèmes |
| `servers.rs`, `status.rs` | Serveurs de langage, statut |
| `welcome.rs` | Onglet Bienvenue |

`ui/mod.rs` regroupe les primitives cscl-ui :
- `icon(name, size)`, `icon_button(..)` ;
- `button(id, label, Variant::{Primary, Secondary, Ghost, Destructive, Warning}, small, cx)` ;
- `kbd`, `keys` ;
- `rule_h`, `rule_v` ;
- `badge_dot` ;
- les infobulles : `.tip(Side::{Top, Bottom, Right}, label, shortcut)` et `.tip_with(..)`, via le trait `Tipped`, placées comme
  `Tooltip.tsx`.

**Fork vendu de gpui-component** : `third_party/gpui-component`, branché par `[patch.crates-io]` (Apache-2.0). Les correctifs
Absinthe :

| Fichier | Correctif |
|---|---|
| `dock/tab_panel.rs` | Habillage dockview ; barre d'onglets masquée quand aucun panneau visible ne la veut (`Panel::title_bar` faux) |
| `dock/dock.rs`, `dock/mod.rs`, `dock/panel.rs` | `dirty()` (point « non enregistré »), tailles |
| `tab/tab.rs`, `tab/tab_bar.rs` | Onglets de 36 px |
| `input/input.rs` | Marges de 4 px de l'éditeur de code |
| `input/gutter_style.rs` | `with_line_number_leading` |
| `highlighter/absinthe/toml.scm`, `highlighter/languages.rs` | TOML comme le mode legacy de CodeMirror |
| `theme/mod.rs` | Barres de défilement de 6 px, rayon 3, retrait de 2 px |
| `tooltip.rs` | Infobulles |

`gpui-kit` et `gpui-base` 0.13 viennent du registre (non vendus), dans `~/.cargo/registry/src/*/gpui-kit-0.13.0` et
`gpui-base-0.13.0`.

## 6. Pièges GPUI déjà rencontrés

- `KeyBinding::new` veut un `&'static str` : `.leak()` pour la seule liaison dynamique (Ctrl+²).
- Les en-têtes de groupe se dessinent après le workbench : appeler `window.refresh()` quand l'onglet actif change (`group.rs`).
- `gpui_kit::base::scrollbar` est privé : passer par `gpui_kit::component::scroll::{Scrollbar, ScrollbarMode}`. Le mode
  « toujours visible » se règle dans le code (`main.rs`), la clé du JSON de thème n'est pas lue.
- Glyphes absents de JetBrains Mono (⚙) : GPUI bascule sur une police emoji trop grande. `style::badge` utilise
  « Segoe UI Symbol » pour les caractères non ASCII.
- Les raccourcis s'affichent par code de balayage (`MapVirtualKeyW`), pas par VK, sinon on obtient « Ctrl+Ù » au lieu de
  « Ctrl+² ».
- La barre de défilement native de WebView2 prend environ 10 px de largeur quand une liste déborde, alors que celle de GPUI
  recouvre le contenu. Réserver la place, comme dans `search_panel.rs` (`overflows`).
- `rounded-md` de cscl-ui = **8 px** (`--radius-md`), `rounded-[6px]` = 6, `radius-lg` = 14. Mesurer au besoin avec
  `getComputedStyle`.
- Texte : `letter-spacing` (`tracking-[0.06em]` des titres en capitales) n'est pas reproduit ; écart accepté jusqu'ici.
- `tr!` renvoie `&'static str` sans argument, `String` avec arguments.
- Lire le `Workbench` dans le `new` d'un panneau qu'il crée (ou qu'une disposition restaure) panique (« already being
  updated ») : différer avec `cx.defer` (voir `git_panel.rs`, `deps_panel.rs`).
- `Textarea` / `Input` : la taille du texte vient de `Size` (`text_sm`) et la hauteur de ligne est fixée à 1,25 rem ;
  surcharger avec `.text_size(..)` et `.line_height(..)` sur l'élément lui-même.
- Pluriels : `absinthe_i18n::trn!("k_one", "k_other", n)` (français : 0 est « one »), jamais `n == 1`.
- Les panneaux latéraux qui ont besoin du workbench (Git, Dépendances) sont des sous-modules de `workbench` et tiennent un
  `WeakEntity<Workbench>` ; `Restoring.workbench` le donne aux constructeurs de la disposition restaurée.
- `shot.ps1` : les clics sont en pixels client, environ 8 px de moins que sur la capture.
- Les placeholders des `InputState` sont fixés à leur création : un changement de langue à chaud ne les met pas à jour
  (à noter en `shortcut:` le jour où la langue change à chaud).

## 7. Fait dans la session suivante (2026-12-09, soir)

| Commit | Quoi |
|---|---|
| `4926b88` | Panneau Docker branché (dock droit 360 px, Ctrl+Maj+O, barre d'activités, palette) ; Ctrl+Maj+J et palette vers Dépendances |
| `6a5b3e9` | Exécuter les tâches : ▶, Maj+F10, menu, palette (scripts) → terminal au nom de la tâche (`Project::run_task`, `Tasks` du cœur) ; ■ et Ctrl+F2 ; point vert pendant l'exécution |
| `…` | Ctrl+F (barre de recherche de l'éditeur gpui-component, `searchable(true)`) ; libellés internes gpui-component en français (`locales/ui.yml` vendu, `set_locale`) |
| `04a0f3e` | Commenter la ligne (Ctrl+/ physique, palette ; `toggle_comment` testé) ; Ctrl+Tab / Ctrl+Maj+Tab |
| `7d8f175` | Garde-fous de fermeture : onglet modifié / terminal occupé (crochet `CloseGuard` du dock vendu), fenêtre (`on_window_should_close`) et « Fermer le projet » nomment les fichiers non enregistrés |
| `673717b` | Faire confiance / Retirer la confiance (palette) |

Pièges vus :
- `use super::*` dans un module de test importe la macro `test` de gpui (« recursion limit reached while expanding #[test] ») :
  importer les noms un par un.
- `shot.ps1` : `t:texte` tape au milieu des clics, `close` envoie `WM_CLOSE` (un clic posté sur la croix ne passe pas par la
  zone non cliente). Le pilote ne simule pas Maj : `>` devient `<` (passer par l'onglet « Commandes » de la palette).
- Une tâche lancée par ▶ dans l'instance de test compile dans `D:\DEV\AbsintheIDE\target` (84 Go déjà là avant).

Docker : raccourcis assumés (`shortcut:` dans `docker_panel.rs`) : pas de « Machine » SSH, case « volumes anonymes » en second
bouton, inspection en texte brut, ANSI retirés. Docker Desktop arrêté ici : seul l'état « pas démarré » a été comparé (6 %, dû
au décalage de 2 px de la colonne).

## 7 bis. Fait dans la session du 2026-12-09 (nuit) → 2026-12-10

Tout est commité sur `migration-gpui` (rien de poussé). Ordre chronologique :

| Commit | Quoi |
|---|---|
| `4967670` | Panneau Diff (`workbench/diff_panel.rs`) : côte à côte / unifié, blocs, F7 / Maj+F7, indexer / désindexer / rejeter le bloc, indexer le fichier ; ouvert par Git (double-clic, Ouvrir le diff, Comparer les versions) et « Comparer avec » (HEAD, un fichier, le presse-papiers) de l'explorateur et des onglets ; `ui/menu.rs` `MEASURED = 1` (un menu haut reste dans la fenêtre) |
| `288da4a` | Sélecteur `ui/picker.rs` (`pick(...)`, look de CommandPalette, `modal::open_top`) ; « Comparer avec › Une branche ou un commit » |
| `012529f` | Panneau Historique (`workbench/history_panel.rs`) : graphe page par page (`LogPages`), filtre, toutes les branches, historique d'un fichier, détail du commit + fichiers, menu du commit (copier, checkout, branche, cherry-pick, revert, reset, comparer, ouvrir sur la forge), Ctrl+Maj+H |
| `b32ab23` | « Comparer » d'un stash et « Comparer avec la copie de travail » d'une branche (`Workbench::compare_files`) |
| `1593223` | Carte Pull request sous l'historique (`workbench/pull_request.rs`) : `gh` (état, vérifications), dialogue Créer une PR (commande montrée), installer gh / se connecter dans un terminal visible après confirmation |
| `18a5c5c` | Dialogue Remotes (`workbench/remotes.rs`) depuis le menu « … » du panneau Git |
| `3078a0a` | Bandeau d'échec Git dans le panneau Git (au lieu d'un dialogue) : `git_apply` renvoie `GitError` typé, `Workbench.git_failure`, actions Réessayer dans un terminal / Fusionner / Rebaser / Publier la branche / Pull puis push / Sortie Git / Fermer ; le panneau Git s'affiche sur un échec |
| `5a9ad9d` | Sortie › Git : chaque écriture logue `$ commande` + réponse (`Events::git_log`, 1 Mo, sans mot de passe) |
| `7764163` | Journaux de l'IDE (`crates/app/src/logs.rs`, copie de `src-tauri/src/logs.rs`) : `<data>/logs`, niveau des Réglages, rapport de plantage ; Sortie › Absinthe (relu chaque seconde) ; bandeau après plantage (Voir le rapport en boîte défilante, Paquet de diagnostic, Ignorer) ; « Ouvrir le dossier » ; palette `help.logs` / `help.diagnostics` |
| `5a04482` | `revealFile` : `Explorer::reveal(path)` (ouvre les dossiers, sélectionne, défile) via `Workbench::reveal_file`, depuis la palette, Git, l'historique et `Act::Reveal` ; « Comparer avec le fichier actif » de la palette |
| `8fb0740` | **Bug de la dock corrigé** : `DockArea::split_at` insérait l'onglet sans le retirer de son groupe (onglet dupliqué). Remplacé partout par `workbench::split_tab` (= `move_panel` + `InsertTarget::Split`). « Ouvrir à côté » de la palette (`open_beside` → `open_at(.., beside=true)` → `split_beside` différé) |
| `b99a24c` | Remplacer tout / Remplacer dans ce fichier (`crates/app/src/replace.rs`, `ReplacePreview`) : aperçu par `plan_replace`, cases par occurrence / fichier, éditeurs ouverts modifiés sans enregistrer (`EditorPanel::set_text`), fichiers fermés écrits via document du cœur (`open_doc` → `set_text` → `save`, encodage et fins de ligne gardés) ; menus clic droit des résultats (Ouvrir, Copier la ligne / le chemin, Exclure ce fichier / dossier, Remplacer dans ce fichier) ; `apply_edits` testé. Vérifié : remplacement réel dans un fichier fermé (puis restauré par git) |

### Méthode de travail (comme la session précédente)

1. Lire le composant Tauri de référence dans `ui/src/...` (+ la commande Rust dans `src-tauri/src/...`).
2. Chercher le `// shortcut:` correspondant dans `crates/app/src` (`grep -rn "shortcut:" crates/app/src`) : c'est la liste
   des dettes ; chaque entrée inerte y est notée. ~55 restent.
3. Porter en réutilisant : `ui::{button, icon, modal, dialog, menu, picker, switch, checkbox}`, `style::tokens(cx)`,
   `Workbench::{run_op, run_op_then, open_path, open_diff, compare_files, reveal_file, typed_terminal, show_output,
   editor_of, editor_text}`, `Project::{git_*, open_doc, set_text, save, read_text, read_dir}`.
4. Toute chaîne visible : `tr!("clé.existante")` (les clés Tauri existent déjà presque toutes dans `locales/*.json`) ; une
   nouvelle clé → `rs.app.<zone>.<clé>` dans **les deux** fichiers `locales/en.json` et `locales/fr.json`.
5. `cargo build -p absinthe-app` puis capture `shot.ps1`, lire le PNG, corriger ; `cargo test -p absinthe-app` et
   `cargo test -p absinthe-i18n` ; `git status` puis commit en français sans accents
   (`feat(app): …` + ligne `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`).

### Pièges de cette session (en plus de §6)

- **Réentrance** : un callback exécuté *pendant* une mise à jour du `Workbench` (les `then` de `run_op_then`,
  `show_history`, …) ne doit pas appeler un panneau qui relit le workbench : `cx.defer(...)`, sinon panique « cannot read
  Workbench while it is already being updated ».
- `Workbench::open` est asynchrone (lit le fichier) : agir sur le nouvel onglet *après* (`open_at(.., beside)`), et la
  dock ne connaît le panneau qu'après un `defer_in`.
- `DockArea::split_at` duplique l'onglet : toujours `workbench::split_tab`.
- L'API de dock est dans `~/.cargo/registry/.../gpui-base-0.13.0/src/dock/` (`dock_area.rs`, `layout/`), pas dans
  `third_party/gpui-component` (qui n'est que le skin). `PaneRef`, `InsertTarget`, `NodeId` sont réexportés par
  `gpui_kit::component::dock`.
- `dialog::confirm` n'a pas de corps défilant : pour un long texte, un petit modal dédié (voir `logs::show_report`).
- **Pilote de test (`gpui-driver.ps1` `Send`)** : poste des WM_KEYDOWN *sans modificateurs* → majuscules perdues, `.`
  devient `;` (AZERTY), `^+f` est tapé **littéralement** dans le champ focalisé (ça a tapé dans un éditeur une fois, non
  enregistré). Ne jamais taper de raccourci avec `t:` ; ouvrir les panneaux par clic. Une touche `{ENTER}` dans la palette
  exécute le *premier* résultat (ça a lancé une tâche `cargo test`) : cliquer la ligne voulue.
- Les boutons de la barre d'activités **basculent** selon la disposition sauvée du run précédent
  (`D:\DEV\_build\scratch\data\gpui-layout\*.json`) : regarder la capture précédente avant de cliquer, ou effacer ce
  fichier pour repartir de la disposition par défaut.
- Tester une opération Git qui échoue sans effet de bord : « Branche… » avec le nom `main` (existe déjà). **Ne pas** taper
  un nom avec `.` (un `bad;;name` a été créé puis supprimé).
- Le projet ouvert par `shot.ps1` est `D:\DEV\AbsintheIDE\crates\core` (le vrai dépôt) : toute écriture de test doit être
  restaurée par `git checkout -- <fichier>` aussitôt (fait pour `crates/core/src/app.rs`, `quote.rs`).
- rust-analyzer démarre dans l'instance de test (jusqu'à 6 Go) : ajouter des `m:x,y` (attentes) avant de lire des résultats.

## 7 ter. Fait le 2026-12-10 (deux sessions) : fin de l'étape 3

Tout est commité sur `migration-gpui`, **rien n'est poussé**. Ordre chronologique :

| Commit | Quoi |
|---|---|
| `6dccee9` | Langage dans l'éditeur : définition dans un autre fichier (F12, Ctrl+clic), corrections (Alt+Entrée), renommer (F2), références, formater, survol |
| `0972480` | Menu Exécuter avec `.absinthe/run.toml` (autorisation, commande affichée), Enregistrer comme configuration |
| `091ca0f` | Débogage (points d'arrêt, `launch.toml`, DAP js-debug, pile, variables, console, barre dans l'îlot) |
| `0c28198` | Agents (sessions, conversation, permissions, propositions, règles, disposition Agents, sortie Agents) |
| `867641c` | Bases de données (explorateur, connexions, console SQL, grille, historique, export, Redis, base de test Docker) |
| `7d7ea8e` | Menu contextuel de l'éditeur comme Tauri ; menu des points d'arrêt |
| `3bc6f9f` | SSH, panneau Cargo, routes Next.js |
| `12cf1bf` | Extensions (Réglages › Plugins, installation, catalogues, thème de plugin, commandes et panneaux déclaratifs) |
| `91e4c41` | Aide F1 (guide intégré, blocs de code affichés : **le bug Tauri signalé par l'auteur, les blocs de code absents de l'aide F1, n'existe pas ici** ; Tauri non corrigé), aperçus Markdown et Slint, Ouvrir un terminal ici |
| `0a36a2b` | Complétion (Ctrl+Espace) et aide de signature |
| `fee1d6c` | Détacher un onglet / l'envoyer vers une autre fenêtre |
| `7b5b7a4` | Raccourcis de l'utilisateur : `keybindings.json` à chaud, table id → action (`keymap::targets`), enregistreur, conflits, Rétablir / Désactiver |
| `76cca4a` | Importer des réglages (aperçu, programmes montrés, parties, confirmation) |
| `9842111` | Modules : Mettre à jour, Installer, Revenir à la version livrée, Désinstaller (`fetch-servers.mjs` livré) |
| `e5dd893` | Trousseau du système (`crates/app/src/secrets.rs`) ; clés d'API des agents et valeurs MCP au lancement ; Réglages › MCP complet |
| `033fb9e` | Mots de passe des bases et secrets des extensions dans le trousseau ; **un serveur MCP ne lit que les secrets de son origine** (voir §9) |
| `eecf566` | Vérifier les mises à jour des agents (registre npm, au clic, une fois par jour) |
| `94cd248` | Git absent ou trop ancien (vue dédiée, MinGit pour l'IDE ou Git système, confirmés) ; Annuler une écriture Git |
| `7466ab8` | Animations cscl-ui : entrée des modales, dialogues et palette (200 ms, fondu + 4 px), fond qui s'assombrit, menus 140 ms, interrupteur 200 ms (`ui::{quart, entrance, backdrop_in}`, élément `Knob`) |
| `354559f` | Diff : défilement latéral (molette latérale ou Maj+molette, numéros fixes) ; un diff restauré n'est plus rouvert en double |
| `4da26c4` | Agents arrêtés quand leur projet perd la confiance (`Shell::change_trust`, comme `announce` de Tauri) ; « Docker n'est pas démarré » sur l'accueil ; **`tip_with` écrasait `absolute()`** (lignes des projets récents trop hautes) |
| `a0a2c58` | Worktree d'une session d'agent : badge, « Ouvrir la session de l'agent » |
| `fe8f7bd` | Bloc à chasse fixe des dialogues pour les fichiers perdus (Git), la commande d'une dépendance, le JSON d'un conteneur |
| `5befb12` | Date de l'historique SQL à l'heure locale |

Thème clair : recomparé sur l'accueil, les Réglages et la fenêtre de projet (panneau Git) ; identique à Tauri.

**Noms du trousseau** : l'app GPUI écrit sous `com.seoloon.absinthe.gpui`, les essais (avec `ABSINTHE_DATA_DIR`) sous
`com.seoloon.absinthe.gpui.test`, jamais sous le service de Tauri (`shell.rs`, `shortcut:` : reprendre celui de Tauri à
la livraison).

**Outils ajoutés** : `shot.ps1` accepte `h:x,y,n` (molette latérale, à droite si n > 0).

## 7 quater. Fait le 2026-12-10 (nuit) → 2026-12-11 : les écarts du §8 de la veille

| Commit | Contenu |
|---|---|
| `c37ac66` | Côtés du diff en éditeurs (`EditorState`) : sélection, copier, rechercher ; copie de travail liée au document et à son onglet ; « Rejeter le bloc » annulable jusqu'à Ctrl+S. Fork : `with_line_numbers` (gouttière), `no_active_line`. Vue unifiée en lecture seule (`shortcut:`). |
| `b755b9d` | Texte sélectionnable dans Sortie, console de débogage, Cargo : `ui/log_view.rs` (`TextareaState` en lecture seule, couleurs en décorations, mises à jour incrémentales). Fork : `paddings`, `no_caret`. `shot.ps1` : `d:` glisser, `dc:` / `tc:` double et triple clic. |
| `4ed0de7` | Console SQL colorée (`tree-sitter-sql` de gpui-kit) ; l'éditeur colore les langages de `languageFor` de Tauri (JS, JSX, TSX, JSON, CSS, HTML, Markdown, YAML). Badges de trois lettres sur une ligne (débordent à droite, comme la webview). |
| `e29907b` | Sonde `ABSINTHE_TYPING_PROBE=<fichier>` (touche → peinture de l'image, et `sync_now`). Mesure release : p95 1,65 ms à 100 000 lignes / 9,7 Mo, 1,72 ms sur 90 000 lignes colorées : critère de l'ADR 0006 tenu (détails dans `docs/migration-gpui.md`). |
| `53396ef` | Projets SSH ouverts dans l'app GPUI : `RoutingFs`, terminaux, recherche (`rg` de l'hôte), palette, Git et serveurs de langage sur l'hôte, récent `ssh://`, `SshStatusItem` et ses états. `shot.ps1` : `-data`, `-userprofile`, `u:`. |
| `2142785` | **Cœur (vaut aussi pour Tauri)** : un projet sur un hôte SSH peut recevoir la confiance (son chemin sur l'hôte fait foi, casse gardée) ; avant, il restait en mode restreint pour toujours. |
| `9464586` | Surveillance des fichiers (`shell/watch.rs`) : `notify` en local, sondage de l'hôte en SSH, rafales de 100 ms ; explorateur, Git, éditeurs rechargés ou bandeau de conflit, diff, détection, dépendances, routes. La relecture de Git à l'activation de la fenêtre est retirée (Tauri n'en a pas). `shot.ps1` : `x:<commande>`, `s:<nom>`. |
| `a208054` | Sessions d'agent en plein tour prévenues des changements faits hors de leur copie (`shell/outside.rs`, une fois par projet depuis `watch.rs`) ; `Terminals::of(projet)` ajouté au cœur. « Ajouter au .gitignore » passe par `fs` : n'écrase plus un fichier non UTF-8, échappe les caractères spéciaux, garde les fins de ligne, suit l'hôte SSH. |
| `303f3b1` | Programme de mise à jour (`shell/update.rs`, `updates.rs`, `settings/updates.rs`, barre d'état) : même canal, même clé publique et mêmes arguments d'installateur que Tauri, mais une entrée de plateforme propre, `windows-x86_64-gpui`. Essayé avec un serveur local, une clé jetable et un faux installateur ; `verify` essayé sur la vraie `beta.3` signée. |
| `1820c5d` | Un côté de la fenêtre dont le dernier panneau est fermé rend sa place (`drop_empty_docks`). |
| `de9cf45`, `366d2d7`, `41cbda6` | Installateur Windows de l'app GPUI : `pnpm build:gpui` (`scripts/release/gpui.mjs`, `crates/app/tauri.conf.json`), empaqueté par le CLI Tauri seul (même modèle NSIS, mêmes crochets). Icône et version de l'exécutable (`build.rs`, `app.rc`), pas de console en release, une instance par dossier de données (`instance.rs` : verrou + tube nommé), ouverture d'un dossier ou d'un fichier (`windows::open_asked`), modules revérifiés après une mise à jour. |

**Banc de mise à jour** (jamais le vrai canal ni la vraie clé) : `D:\DEV\_build\scratch\upd\` : `server.py` (127.0.0.1:22480),
`fake_setup.exe` (note ses arguments dans `ran.txt`), clé jetable `test.key`, `app.ps1` (= `outside.ps1` avec
`ABSINTHE_UPDATE_BASE_URL` et `ABSINTHE_UPDATE_PUBKEY`, cette dernière lue en debug seulement). Pour une vraie mise à jour :
deux paquets de debug (`tauri bundle --debug` depuis `crates/app`, signés par `test.key`, la seconde version dans un
`git worktree` renuméroté), installés par `inst.ps1` (`/S /NS /D=…\upd\installed`), `server9.py`, `app9.ps1` ; `state.ps1`
compare le registre avant et après (l'Absinthe de l'auteur ne doit pas bouger).

**Banc d'agent de test** (sans compte ni réseau) : `D:\DEV\_build\scratch\outside.ps1` (`-start <dossier>`, `-clicks`, `-send`,
`-name`, `-stop` ; l'app reste ouverte entre deux appels), données `outside-data` dont l'`agents.toml` déclare un « Faux agent »
(`fake_acp_agent.exe --scenario outside-scenario.ndjson`, qui garde son tour ouvert).

**Banc SSH de test** (jamais les vrais hôtes, clés, `~/.ssh` ou agent de l'auteur) : `D:\DEV\_build\scratch\ssh-home\`
(sshd de Git pour Windows sur 127.0.0.1:22422, `sshd/sshd_config`, clés jetables, `.ssh/config` avec l'alias
`scratchhost`, `IdentityAgent none`). Lancer `/usr/bin/sshd -D -e -f …/sshd/sshd_config` en arrière-plan, l'app avec
`shot.ps1 -userprofile D:\DEV\_build\scratch\ssh-home -data D:\DEV\_build\scratch\ssh-home\data`, arrêter sshd par son PID
(`sshd/sshd.pid`). `ssh-home\bin` contient `rg` et `git` en enveloppes qui rendent des chemins POSIX (Git pour Windows
répond `D:/x` là où un hôte Linux répond `/d/x`).

**Non fait, limite de la plateforme :** transition de survol de 150 ms et `scale(0.96)` (GPUI n'a ni transition sur
`hover` ni transformation des `div`).

## 8. Reste à faire (état au 2026-12-12)

Les `shortcut:` restants (`grep -rn "// shortcut:" crates/app/src`) sont des limites notées. Les plus visibles :

1. **Vue unifiée du diff** en lecture seule (Tauri en édite le nouveau côté).
2. **Remise du texte au cœur** (`sync_now`) : 16 à 18 ms à 9,7 Mo sur le fil de l'interface après chaque pause de frappe ;
   à rendre incrémentale seulement si un fichier plus gros l'exige.
3. **Étape 4 (livraison), décisions de l'auteur** : bascule (nom « Absinthe », identifiant et
   dossier de données repris, entrée `windows-x86_64-nsis` du canal : `docs/release.md`), paquet et mise à jour sur macOS, zoom de l'interface (`general.rs`, GPUI n'a pas de facteur d'échelle par fenêtre), dossier
   de config partagé avec Tauri (`keybindings.json`, `mcp.toml`, `agents.toml` lus dans le dossier de données GPUI),
   service du trousseau, installateurs, remesure de la RAM de l'ADR 0006, retrait de `src-tauri` / `ui` après validation,
   puis réécriture de `docs/book` (mémoire `mdbook-rewrite-after-migration`).

## 9. À signaler à l'auteur au rapport final (ce qu'il doit regarder)

- **Fork de gpui-component :** `third_party/gpui-component` (5,6 Mo, Apache-2.0) et ses correctifs (section 5). Il faut
  décider si on le garde dans le dépôt.
- **Ses données dans l'instance Tauri de référence :** elle utilise son vrai dossier de données. Pendant les tests, `crates\core`
  a été ouvert et un projet de test non approuvé a été ouvert puis retiré de ses projets récents. Sa disposition a pu changer.
- **Entrée inerte :** zoom. Les autres `shortcut:` sont des limites notées.
- **Confiance des projets SSH (cœur, `2142785`) :** corrigée aussi pour Tauri, mais vérifiée dans l'app GPUI seulement
  (l'instance Tauri utilise les vraies données). Les liens symboliques sur l'hôte ne sont pas résolus (`shortcut:`).
- **Serveurs de langage sur un hôte SSH :** câblés comme Tauri, pas vus démarrer (pas de rust-analyzer sur l'hôte de test).
- **Watcher :** la libération à la fermeture d'une fenêtre est couverte par un test, pas vue dans l'app.
- **Flou d'arrière-plan :** absent, GPUI n'a pas de flou d'arrière-plan.
- **Erreurs de commit :** l'amend de `13b8cbd` (non poussé) et le commit `3f2f09b`, qui retire deux fichiers parasites.
- **Liaison de touche :** la liaison Ctrl+² est une chaîne `.leak()` (fuite unique, voulue).
- **Groupe actif après restauration :** dans une disposition restaurée, le dernier groupe dessiné devient le groupe actif.
- **Infobulles :** une infobulle GPUI peut rester affichée si on clique juste après le survol. C'est une limite de GPUI.
- **Corrections propres à GPUI :** ligne Journal, cases à cocher stylées, largeurs des modales (640 pour le Paquet de
  diagnostic, 520 pour Cloner et SSH, au lieu des 384 px que `max-w-sm` impose dans Tauri), boutons du Paquet de
  diagnostic que Tauri coupe.
- **Non testé de bout en bout :** le clonage par le réseau, un commit et un push depuis le panneau Git (seule l'indexation
  l'a été), une action de dépendance confirmée.
- **Données lues dans le dossier de données :** `mcp.toml`, `agents.toml`, `keybindings.json` de l'utilisateur.
- **Mise à jour et installateur :** essayés de bout en bout en builds de debug (beta.3 installée, vers une beta.9 de test),
  et l'installateur optimisé installé, lancé puis désinstallé. Pas essayés : `gpui.mjs --release` (il lit la clé de
  signature de l'auteur), les pages de l'installateur à l'écran, le passage d'une installation Tauri à l'app GPUI.
  Les bases de test temporaires
  ne sont retirées qu'à la fermeture du projet ou à une mise à jour, pas à une fermeture simple de l'app (`shortcut:`).
- **Journaux :** portés depuis `7764163` (`<data GPUI>/logs`).
- **Dock :** `DockArea::split_at` (gpui-base, crate externe) duplique l'onglet ; contourné dans l'app (`split_tab`). À
  signaler en amont si on garde gpui-base.
- **Tests de la session 2026-12-10 dans le vrai dépôt :** une branche `bad;;name` créée par erreur puis supprimée ;
  `crates/core/src/app.rs` modifié par un remplacement de test puis restauré (`git checkout`). Vérifié propre.
- **Référence Tauri :** le panneau Historique avait été ouvert dans l'instance Tauri (vraies données de l'auteur) pour
  comparer ; un clic de fermeture a été envoyé, état non revérifié. Le 2026-12-10 : son aide F1 a été fermée, son thème
  passé en clair **sans enregistrer** (attribut retiré ensuite), et l'onglet Réglages ouvert puis fermé dans `crates\core`.
- **Faille Tauri non corrigée dans Tauri :** la résolution des secrets MCP de Tauri donne à un serveur n'importe quel
  secret `mcp:` (un `.mcp.json` de dépôt peut demander la clé d'un autre projet). Corrigé dans GPUI seulement (`033fb9e`).
- **Bug Tauri non corrigé dans Tauri :** l'aide F1 n'affiche pas les blocs de code (ex. le manifeste du chapitre 9) ;
  l'aide GPUI les affiche.
- **Non testé dans l'app :** une session d'agent dans un worktree (badge et menu), le mot de passe d'une base (pas de
  serveur de base ici), l'arrêt des agents quand la confiance est retirée, Annuler une écriture Git, l'aperçu d'Importer
  (dialogue de fichier natif).
