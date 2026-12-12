# Migration Tauri → GPUI : plan

> **Statut : proposition, rien d'exécuté hors du spike** (`spike/gpui`, commit `a7d81f3`). Décision go/no-go à l'auteur
> à la fin de l'étape 0. Si go : nouvel ADR 0012 (remplace 0001, 0003, 0004, 0005), ADR 0001 marqué « remplacé ».

## Pourquoi, et ce qui est déjà établi

- L'auteur mesure ~500 Mo pour la ligne « interface » (processus WebView) avec un projet ouvert, au repos.
- **Mais l'ADR 0006 mesurait 153 Mo, tous processus WebView compris**, pour 1 fenêtre, 1 fichier, 1 terminal (budget
  < 300 Mo). Le spike GPUI (4 panneaux, 10 000 lignes, sans LSP ni terminal) tient à ~100–125 Mo : **à contenu quasi égal,
  l'écart avec le socle Tauri est faible (≈ 30 à 50 Mo)**. Les ~350 Mo en plus viennent donc très probablement du
  *contenu* de l'interface (panneaux ouverts, modèles d'éditeur, état JS, agents…) ou d'une régression depuis la phase 1,
  pas seulement du moteur web. Un port GPUI naïf peut retrouver le même appétit.
- Conséquence : **l'étape 0 est un point de passage obligatoire**, pas une formalité.

## Mesures de l'étape 0 (2026-12-09, Windows, build release sans LTO, instance isolée)

Deux métriques coexistent, **elles ne se comparent pas** : la jauge de l'IDE (`status.rs`, `PrivateUsage` : mémoire
privée *engagée*) et l'ADR 0006 (« mémoire de travail privée », colonne « Mémoire » du Gestionnaire des tâches).

| Scénario (instance neuve, 25-40 s de repos) | WebView, ADR (WS privé) | WebView, jauge de l'IDE | Total ADR |
|---|---|---|---|
| Accueil seul | 126 Mo | 281 Mo | 135 Mo |
| 1 fenêtre, `big.rs` 100 000 lignes, 1 terminal (scénario de l'ADR 0006) | 130 Mo | **251 Mo** | 179 Mo (ADR : 153 ; budget 300) |
| Projet `AbsintheIDE` (rust-analyzer chargé) | 150 Mo | 248 Mo | — |
| Spike GPUI (4 panneaux, 10 000 lignes, sans LSP ni terminal) | — | 156 à 181 Mo (process unique, GPU compris) | 98 à 125 Mo |

Lecture :
- **Une instance neuve respecte encore l'ADR 0006** (130 Mo de WebView, total 179 Mo, budget 300). Dans la jauge de l'IDE
  elle affiche ~250 Mo, **pas 500**. Les ~250 Mo manquants de la session de l'auteur viennent donc de l'*état accumulé*
  (durée de la session, nombre de fenêtres / fichiers / terminaux / agents, fuite éventuelle du renderer), pas du moteur web.
- Ventilation d'une instance neuve (jauge) : processus GPU 97-160 Mo (la plus grosse part, dont l'essentiel est de la
  mémoire engagée mais peu résidente : 28-39 Mo de WS), renderer 60-85 Mo, navigateur ~40 Mo, utilitaires ~20 Mo.
- **Gain réaliste de GPUI à contenu comparable : ~70 à 100 Mo dans la jauge (≈ 30-40 %), ~30 Mo en mémoire de travail.**
  Pas un facteur 5. Il ne résout pas à lui seul le 500 Mo de l'auteur : un état qui grossit en JS grossirait aussi en Rust.
- Hors périmètre « Interface » mais énorme : `rust-analyzer` sur ce dépôt = **3,5 Go** de mémoire de travail privée
  (4,2 Go engagés) ; suivi à part (`ra-memory.mjs`), aucun framework d'interface n'y change rien.

**Conséquence pour la décision.** Avant tout port, trouver ce qui fait passer 250 Mo (neuf) à ~500 Mo (session de l'auteur) :
reproduire sa session (nombre de fenêtres, fichiers ouverts, terminaux, agents, durée) et mesurer la croissance. Si c'est une
fuite ou un état non libéré, c'est un correctif de quelques jours sur `phase7-finition` et le go GPUI doit se justifier par
d'autres raisons (latence, rendu, maîtrise), pas par la RAM.

## Ce qui est réutilisé, ce qui est réécrit

| Élément | Taille | Sort |
|---|---|---|
| `crates/*` (agents, core, lsp, git, db, project, plugins, dap, docker, remote, search, i18n) | ~38 000 lignes Rust | **réutilisé tel quel** (ADR 0002 : l'état vit dans le cœur Rust, l'UI est un client léger) |
| `src-tauri/src` (250 commandes `#[tauri::command]`) | ~12 400 lignes | **à remplacer** : la glue Tauri disparaît ; la logique qui s'y trouve doit passer dans le cœur |
| `ui/src` (React, 259 fichiers) | ~23 700 lignes TS/CSS | **réécrit en Rust/GPUI** |
| Design system `cscl-ui` (React + Tailwind, 92 fichiers l'utilisent) | externe | **à reproduire** en thème GPUI (jetons, composants) |
| `locales/*.json` | — | gardé ; il faut exposer les clés `area.key` (pas seulement `rs.*`) à GPUI |
| Installateur / mise à jour (Tauri bundler, `nsis/hooks.nsh`, ADR 0011) | — | **fait pour Windows** : updater porté, NSIS par le CLI Tauri utilisé seul comme empaqueteur (`docs/release.md`) |

Répartition de l'UI à porter (lignes) : git 3351 · agents 2994 · workbench 2568 · lsp 2499 · settings 1371 · db 1317 ·
lib 1027 · editor 929 · debug 921 · dock 842 · commands 793 · palette 717 · project 642 · search 618 · plugins 507 ·
deps 507 · docker 504 · terminal 484 · files 343 · markdown 309 · ssh 176.

## Points durs (par risque décroissant)

1. **Terminal.** xterm.js n'existe pas côté GPUI. Il faut `alacritty_terminal` (émulation) + rendu GPUI maison ;
   `portable-pty` (ADR 0005) reste. Budget : 50 Mo de sortie, gel max < 100 ms (déjà « non tenu » provisoire sous Tauri).
2. **Panneaux de plugins.** Ce sont des pages web dans une `iframe` sandbox (ADR 0010, doc publique de la phase 6).
   GPUI n'a pas d'iframe. Décision auteur requise : **(a)** garder une WebView *paresseuse*, créée seulement à l'ouverture
   d'un panneau de plugin (contrat public inchangé, RAM payée uniquement si utilisée ; intégration `wry` dans une fenêtre
   GPUI à prouver) ; **(b)** changer le contrat (panneaux déclaratifs) et réécrire la doc. Recommandation : (a), prouvé
   en étape 0.
3. **Éditeur.** CodeMirror 6 → éditeur de `gpui-component` (coloration tree-sitter, LSP, recherche). Doc du crate : « ~50 000
   lignes » ; budget ADR 0006 : frappe p95 < 16 ms à 100 000 lignes. À mesurer, pas à supposer. Vue de fusion/diff : module
   `diff` du crate. Autocomplétion « la plus complète possible » (phase 7) : à re-vérifier entièrement.
4. **Dock.** `DockArea` couvre découpe, onglets glissables, persistance. **Manque probable : glisser un panneau entre
   fenêtres** (ADR 0004) et « aucun panneau verrouillé » (mémoire `layout-freedom`) : à prouver en étape 0.
5. **Fidélité au design.** Les maquettes `docs/design/jet-*` doivent être refaites à l'identique en GPUI ; la
   comparaison 1440×900 recommence à zéro, clair et sombre.
6. **Fenêtre.** Barre de titre entièrement déplaçable, îlots alignés sur les contrôles de fenêtre, multi-fenêtres.
7. **Clavier AZERTY / IME / AltGr.** Test partiel dans le spike (caractères AltGr saisis) ; reste touches mortes, IME,
   raccourcis sur `KeyboardEvent.code` équivalent.
8. **Distribution et macOS.** Installateur NSIS + mises à jour signées à reconstruire ; Mac 8 Go de référence à remesurer.
9. **Maturité de GPUI.** Fourche `gpui-pre`, API qui bouge, doc surtout en code : épingler les versions exactes.

## Étapes

**Étape 0 — Mesurer et décider (≈ 2 à 4 jours).** Branche `spike/gpui`, rien ne touche `main`.
1. Profiler les ~500 Mo actuels : par processus, renderer avec panneaux fermés puis ouverts un à un ; refaire la mesure
   de l'ADR 0006 pour voir si 153 Mo est toujours vrai. **Si le contenu explique > 200 Mo : corriger sur place d'abord**
   (et le dire à l'auteur avant de continuer).
2. Spike v2 avec du vrai contenu : coloration `tree-sitter-rust`, fichier de 100 000 lignes, frappe p95 mesurée
   dans l'app (pas par `SendKeys`), `alacritty_terminal` + `portable-pty` affichant `cargo build`, deux fenêtres,
   glisser un panneau d'une fenêtre à l'autre, une WebView `wry` paresseuse dans un panneau, barre de titre custom.
3. Critères de **go** : RAM repos (1 fenêtre, 1 fichier, 1 terminal) ≤ 120 Mo *et* au moins 40 % sous le Tauri mesuré
   à contenu égal ; frappe p95 < 16 ms à 100 000 lignes ; terminal 50 Mo gel < 100 ms ; glisser entre fenêtres et
   WebView paresseuse faisables. Un seul critère raté → no-go ou décision explicite de l'auteur.

**Étape 1 — Socle (si go).** Branche `migration-gpui` depuis `phase7-finition` (voir « Branches »). Nouveau binaire `crates/app` (membre du workspace, `src-tauri` reste livrable pendant la
migration). **Décision d'architecture (2026-12-09) : on porte, on n'extrait pas.** `crates/core` est déjà indépendant de Tauri
(`App`, `Documents`, `Fs`, `Store`, `EventSink`, i18n : toutes les clés `area.key` y sont lisibles par `tr!`). Ce qui est lié à
Tauri, c'est la couche `src-tauri/src` (`Core`, 250 commandes, ~12 400 lignes, jusqu'à 100 références Tauri par fichier). La refactorer
pour les deux interfaces risquerait l'app livrable pour du code qui sera supprimé : `crates/app` réimplémente donc
l'orchestration au fur et à mesure de chaque panneau porté (module `shell`), `src-tauri` reste intact jusqu'à son retrait.
Seul point à reprendre dans `crates/core` : le protocole des documents parle `@codemirror/collab` (`Update.changes` en JSON
CodeMirror) ; `crates/app` l'alimente avec `changeset::diff` (O(n) par modification, noté `shortcut:`). Mesuré le 2026-12-10 :
16 à 18 ms à 9,7 Mo, une fois après chaque pause de frappe ; des éditions incrémentales ne s'imposent pas (voir la mesure plus bas).

**Avancement étape 1** (fait, vérifié sur la vraie fenêtre ; les captures sont celles de la seule fenêtre de l'app) :
`crates/app` (binaire `absinthe-gpui`) a : accueil + projets récents (clés `home.*` du catalogue), une fenêtre par dossier,
barre de titre sans barre native, dock (explorateur sur le `Fs` du cœur, un onglet par fichier), éditeur coloré (Rust, TOML,
TypeScript) et sauvegarde par le `Document` du cœur (BOM, CRLF conservés, refus si le fichier a changé : testé), terminal
(PTY du cœur, émulateur `alacritty_terminal`, rendu GPUI, collage assaini : testé), disposition sauvegardée et restaurée par
projet, notifications d'erreur, palette de commandes (Ctrl+Maj+P, bouton « Commandes »), confiance de projet (bandeau, liste
`trusted-projects.json` du cœur), thème Absinthe sombre/clair tiré des jetons jet 01, polices Sora et JetBrains Mono embarquées
(SIL OFL ; la police système de Windows dessinait « ( » et « ) » en « * » et « + » : défaut GPUI/Windows non élucidé, contourné),
langue et thème lus dans les réglages du cœur. Méthode 7c : `scripts/test/gpui-driver.ps1` (messages à la seule fenêtre de
l'app, capture par `PrintWindow`, rien ne touche le bureau).
Écarts connus : la barre d'activités, la barre d'état et les « îlots » de la maquette `jet-01/Main` ne sont pas faits (ils
viennent avec les panneaux qu'ils servent) ; l'écran Réglages arrive à l'étape 3 ; l'état déplié de l'explorateur n'est pas
restauré ; la confiance se résout en arrière-plan (un projet de confiance peut montrer le bandeau un instant au démarrage).

**Avancement étape 2** (en cours ; vérifié sur la vraie fenêtre) : superviseur LSP du cœur branché dans `Shell` (ouverture,
changements, enregistrement des documents ; serveurs lancés seulement pour un projet de confiance), diagnostics soulignés dans
l'éditeur (rust-analyzer livré : erreur de type vue), panneau Problèmes + barre d'état (erreurs/avertissements), complétion
(liste du serveur filtrée sur le mot tapé et classée par `sortText` : le serveur laisse le filtrage au client), survol et
« aller à la définition » (fournisseurs de l'éditeur), recherche ripgrep du cœur (Ctrl+Maj+F, texte non enregistré inclus).
Reste de l'étape 2 : `completion.ts` complet (résolution `completionItem/resolve`, `additionalTextEdits`, snippets, rejeu du
corpus `crates/lsp/tests/completion`), actions de code et `applyEdit`, remplacer dans le projet, panneau Sortie, état déplié
de l'explorateur.

**Mesure RAM (nouvelle app, scénario ADR 0006 : une fenêtre, 100 000 lignes / 9,7 Mo, un terminal ; jauge = mémoire privée)** :
141 Mo au repos, 174 Mo avec le fichier et le terminal (mémoire de travail 75 puis 114 Mo). **Piège trouvé** : la coloration
Rust d'un fichier de 9,7 Mo coûtait ~345 Mo (515 Mo au total) ; au-delà de 2 Mo l'éditeur n'est plus coloré (`HIGHLIGHT_LIMIT`,
`shortcut:` marqué). Ordre de grandeur face à Tauri (même scénario, instance neuve : 251 Mo à la jauge, 179 Mo de mémoire de
travail) : environ −30 %, pas ×5. Les ~500 Mo vus par l'auteur restent à expliquer par l'état accumulé de sa session.

**Latence de frappe (mesurée le 2026-12-10, build release, dans l'app : `ABSINTHE_TYPING_PROBE=<fichier>` note l'arrivée de
chaque touche et la peinture de l'image qui la montre)** : `big.rs` 100 000 lignes / 9,7 Mo (non coloré, au-delà de
`HIGHLIGHT_LIMIT`), 190 touches à ~40 par seconde : **p50 1,18 ms, p95 1,65 ms**, max 20,8 ms (une seule, la première).
Fichier Rust coloré de 90 000 lignes / 1,97 Mo : p50 1,29 ms, p95 1,72 ms. **Critère p95 < 16 ms tenu.** Reste : la remise du
texte au cœur (`sync_now`, 120 ms après la dernière touche, `changeset::diff` en O(n) sur le fil de l'interface) prend
16 à 18 ms à 9,7 Mo (1,2 ms à 2 Mo) ; une touche qui tombe pendant ce temps attend d'autant (≈ 20 ms au pire, rare).

**Étape 2 — Cœur d'IDE.** Explorateur de fichiers, éditeur + LSP (diagnostics, complétion, survol), recherche, terminal,
Problèmes/Sortie. Le client de complétion de la phase 7 (`completion.ts`) est porté ici et rejoué contre le corpus
`crates/lsp/tests/completion/`. À la fin : on peut éditer et compiler un projet Rust dans la nouvelle app.

**Étape 3 — Panneaux métier, un par un, du plus utilisé au moins utilisé :** git (le plus gros) → débogage → agents →
base de données → docker → ssh → dépendances → modules/réglages avancés → plugins (selon décision 2).

**Avancement étape 3** (2026-12-10 : faite) : Git (panneau, diff, historique, PR, remotes, Git absent, MinGit), débogage,
agents, bases de données, Docker, SSH (hôtes, tunnels ; un projet sur un hôte SSH ne s'ouvre pas encore), dépendances,
Cargo, routes Next.js, extensions (panneaux déclaratifs), Réglages complets (raccourcis enregistrables, import, modules,
MCP, trousseau), aide F1, thème clair, animations. Détail par commit et ce qui reste : `HANDOFF.md` §7 ter et §8.

**Étape 4 — Livraison.** Installateurs Windows/macOS + mise à jour signée, remesure complète des budgets de l'ADR 0006
(Windows et Mac 8 Go), vérification de fidélité écran par écran, doc `docs/book` (captures, raccourcis), ADR 0012,
retrait de `src-tauri/` et `ui/` seulement quand la parité est atteinte et validée par l'auteur.

## Branches : la migration part de `phase7-finition`, pas de `main`

Constat (`git diff main...phase7-finition`) : `phase7-finition` a ~38 commits d'avance sur `main` (tâches 1b, 2 et 4,
puis pause), et `main` a 2 commits absents de la branche (`e4a757b`, `397ac27` : beta.3). Ce que la branche contient :

| Zone | Changement | Après migration |
|---|---|---|
| `crates/lsp` | +756 −58 : serveur muet arrêté à 60 s, diagnostics un par un, fusion de complétion sans copie, schémas hors ligne, env. du serveur, **corpus de complétion rejoué contre les serveurs livrés** (`tests/completion/`) | **gardé tel quel**, c'est le gain principal de la phase 7 et il est indépendant de l'UI |
| `crates/agents`, `dap`, `git`, `remote`, `core` | ~130 lignes de correctifs (liens non suivis, points d'arrêt suivant un renommage, diff ~63k lignes, CRLF) | gardé tel quel |
| `servers/` | +17 600 lignes : schémas JSON/TOML hors ligne, licences | gardé tel quel |
| `src-tauri/src` | 77 lignes (agents, lsp, debug, documents…) | **à reprendre dans le cœur** à l'étape 1 de la migration (la glue Tauri disparaît) |
| `ui/src` | 416 lignes, dont **`lsp/completion.ts` (227 lignes + 105 de tests)**, `applyEdit`, `codeActions`, `keymap` (Option+lettre macOS) | **à porter en Rust/GPUI** : c'est de la logique d'interface (plage par élément, imports à la résolution, snippets, documentation) ; les tests TS deviennent des tests Rust contre le même corpus |
| `locales/*.json` | 2 fichiers | gardé |

**Marche à suivre** (chaque point demande l'accord de l'auteur : mémoire `project-state`, « demander avant de fusionner ou
pousser ») :
1. Fusionner `main` dans `phase7-finition` (reprendre beta.3), en local, sans pousser.
2. Créer `migration-gpui` **depuis `phase7-finition`**, et y reprendre le spike par `git cherry-pick a7d81f3`
   (le spike est autonome, hors workspace : aucun conflit).
3. `phase7-finition` reste vivante tant que la décision go/no-go n'est pas prise (étape 0), et sert de filet si no-go.
4. Toute correction du cœur Rust faite pendant la migration va d'abord sur `phase7-finition` (ou un commit séparé
   cherry-pické des deux côtés) pour ne pas diverger ; les crates restent communes aux deux interfaces jusqu'au retrait de Tauri.

## Refactor de la phase 7

La phase 7 (finition, fidélité, vérifications) est **la plus importante** et suppose aujourd'hui Tauri : maquettes
comparées sur des captures de WebView, éléments bruts de CodeMirror/dockview/xterm à redessiner avec `cscl-ui`, parcours
pilotés par CDP (`handoff.md`). Si le go est donné, elle est **découpée en trois**, rien n'est perdu ni fait deux fois :

**7a — Indépendante de l'interface, se poursuit maintenant sur `phase7-finition` (Rust, scripts, docs).**
- Tâche 1b (marque Seoloon) : fin de ce qui reste hors UI (métadonnées d'installateur, « À propos » → refaits à l'étape 4).
- Tâche 2 (complétion) : tout ce qui est côté serveurs et cœur (corpus de scénarios, schémas, environnement, latence).
  Le client de complétion (`completion.ts`) attend l'étape 2 de la migration.
- Tâche 4 (dette) : les lignes `minor (deferred)` qui touchent `crates/*`, `servers/`, scripts, docs ; chaque ligne
  touchant `ui/src` est marquée « **portée** » (refaite avec le port, pas corrigée en React) ou « **abandonnée** ».
- Mesure de référence Windows de l'ADR 0006 refaite à contenu égal (étape 0) : elle sert de ligne de base à la migration.

**7b — Fusionnée dans la migration (étapes 2 à 4), ne PAS la faire sur Tauri.**
- Tâche 1 (fidélité écran par écran ; éléments bruts de bibliothèques ; composants locaux qui contournent `cscl-ui`) :
  disparaît telle quelle, les éléments bruts de CodeMirror, dockview et xterm n'existent plus. Les maquettes `jet-*`
  deviennent le critère d'acceptation de **chaque panneau porté** (étape 3), vérifié à 1440×900, clair et sombre,
  *avant* de passer au panneau suivant, plus un audit global à l'étape 4.
- Tâche 3 (fluidité, états vides/chargement/erreur, navigation clavier) : définie une fois dans le socle GPUI (composants
  d'état communs à l'étape 1), pas panneau par panneau en React. Mesures comparées à l'ADR 0006.
- Tâche 4, lignes « portées » : résolues par le port.

**7c — Vérifications finales, refaites pour GPUI.**
- Tâche 4b (parcours complet par l'assistant) : la méthode **CDP ne fonctionne plus** (plus de WebView). Remplacement :
  tests d'intégration GPUI sans fenêtre (`TestAppContext` de `gpui-component` : clic, clavier, focus, accessibilité) pour
  les parcours, et captures d'écran Windows pilotées comme dans le spike pour la fidélité. Limites dites par écrit comme
  aujourd'hui : souris réelle, glisser entre fenêtres, macOS restent à l'auteur. Le skill/handoff « vérification » est
  à réécrire à l'étape 1 (avant le premier panneau, pas à la fin).
- Tâche 5 (point de passage final, liste complète Windows + Mac 8 Go, 1.0) : inchangée dans son rôle, **après** l'étape 4.
- `docs/a-verifier.md` : chaque entrée liée au web (WebView2/WKWebView, CodeMirror, xterm, dockview) est marquée
  « remplacée » avec sa nouvelle équivalence GPUI ; les autres restent.

Si l'étape 0 donne **no-go**, rien de ce découpage ne s'applique : la phase 7 reprend telle qu'écrite
(`phase7-finition.md`), et seules les mesures de l'étape 0 auront servi (dont la correction de la mémoire du contenu).

## Règles qui continuent de s'appliquer (CLAUDE.md et mémoire)

- Textes en anglais **et** français, clés dans `locales/en.json` et `locales/fr.json` ; tests `cargo test -p absinthe-i18n`.
- Éditeur **Seoloon**, aucune nouvelle trace CoreSys (`cscl-ui` vient de CoreSys : le thème GPUI repart des jetons, pas du paquet).
- Chaque action a une entrée visible *et* un raccourci sûr sur AZERTY ; aucun panneau verrouillé ; réactivité maximale.
- Builds sur `D:` (`CARGO_TARGET_DIR=D:\DEV\_build\absinthe`), sans debuginfo ni incrémental ; supprimer ses dossiers de build.
- Ne pas pousser ni fusionner sans l'accord de l'auteur. La phase 7 (`phase7-finition.md`) reste en pause ; ses tâches
  « fidélité » deviennent l'étape 4 si le go est donné.

## Ce que je ne sais pas encore

- La durée réelle : l'ordre de grandeur est de plusieurs mois pour une personne assistée ; je ne la chiffre pas avant
  l'étape 0.
- Si `@codemirror/collab` ou d'autres briques web sont réellement utilisées (à vérifier dans `ui/src/editor`).
- Le comportement de `gpui-component` sur macOS et la stabilité de l'API d'une version à l'autre.

## Parité visuelle avec Tauri (exigence de l'auteur, 2026-12-09, obligatoire)

L'app GPUI doit avoir **exactement le même rendu** que l'app Tauri. Référence : l'app Tauri qui tourne (écran par écran, thèmes
sombre et clair) et les maquettes `docs/design/jet-*`. Aucun panneau n'est « fini » sans ce contrôle.

**Méthode.** Mêmes données dans les deux apps (même projet, même fenêtre 1440×900, même langue), capture de la seule fenêtre de
chaque app (`scripts/test/gpui-driver.ps1` pour GPUI, CDP pour Tauri), puis `scripts/test/compare-mockup.py` pour empiler les
zones et un écart de pixels par zone. Chaque écart est corrigé ou listé à l'auteur avec sa cause.

**Limites à connaître d'avance** (à discuter avec l'auteur, pas à découvrir en fin de parcours) :
- Le rendu du texte diffère entre Chromium (Skia) et GPUI (DirectWrite) : même police et même taille, mais anti-crénage et
  hinting peuvent décaler de moins d'un pixel. Cible : mêmes tailles, positions, couleurs, espacements et rayons à ±1 px ; le
  lissage du texte ne peut pas être identique au pixel près.
- Les composants de `gpui-component` ont leur propre aspect : chacun est restylé aux jetons `cscl-ui` (rayons, bordures, états
  survol/actif/focus, tailles). Ce qui ne se restyle pas est réécrit.
- Écarts connus aujourd'hui (non conformes, à traiter avant tout nouveau panneau) : pas de barre d'activités ni d'« îlots » de
  la maquette `jet-01/Main`, barre de titre et barre d'état différentes, onglets, bandeau de confiance, palette, notifications,
  barres de défilement, rayons et ombres.

**Ordre.** Étape 1b, avant l'étape 2 : barre d'activités, îlots, barre de titre, barre d'état, onglets, explorateur, éditeur
(gouttière, numéros, ligne active), terminal, palette, notifications, bandeau, accueil, dans les deux thèmes ; puis chaque
panneau suivant est livré avec son contrôle de parité.
