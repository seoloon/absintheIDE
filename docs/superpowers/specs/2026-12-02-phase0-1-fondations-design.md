# AbsintheIDE — Design Phase 0 & Phase 1 (fondations)

Date : 2026-12-02 · Référence : `CAHIER_DES_CHARGES.md`

## 1. Intention

IDE desktop personnel, d'abord pour son auteur, ensuite potentiellement pour l'équipe CoreSys si le produit convainc. Il doit remplacer au quotidien JetBrains / VS Code / Zed pour Rust (Tauri, Slint) et le web.

Ce document couvre uniquement :

- **Phase 0** : valider l'architecture retenue par un prototype mesuré sur Windows et macOS, et consigner les décisions.
- **Phase 1** : une application utilisable au quotidien pour éditer des fichiers, avec docking multi-fenêtres/multi-écrans et terminal intégré.

Les phases 2 à 6 feront l'objet de designs séparés.

Conséquence du public visé (l'auteur + CoreSys, pas de distribution publique à court terme) : **la compatibilité avec les extensions VS Code n'est pas un objectif.**

## 2. Objectifs, non-objectifs, anti-objectifs

### Objectifs Phase 0
- Prototype jetable : fenêtre Tauri + thème cscl-ui + dockview thémé + CodeMirror 6 + terminal (xterm.js + portable-pty) + un panneau déplacé d'une fenêtre à une autre sur un second écran, sans que son contenu (terminal en cours) ne soit interrompu.
- **Glisser-déposer entre fenêtres (souhait de l'auteur)** : le prototype doit prouver qu'on peut glisser un onglet d'une fenêtre native et le déposer à un endroit précis (division ou groupe d'onglets) d'une autre fenêtre, avec aperçu de dépôt, sous WebView2 et WKWebView. dockview ne le fait qu'à l'intérieur d'une fenêtre : la coordination entre fenêtres (position du curseur, fenêtre survolée, aperçu) passe par le cœur Rust. C'est le point le plus risqué du projet.
- Mesures sur **Windows et macOS** par rapport aux budgets du §6.
- ADR (Architecture Decision Records) dans `docs/adr/` pour chaque décision du §4.
- Décision go / no-go : si un budget est manqué de façon non corrigible, on revient sur le choix avant la Phase 1.

### Objectifs Phase 1 (cf. cahier §14)
- Application desktop Tauri compilable et testée sur Windows et macOS.
- Interface principale avec thèmes clair/sombre issus de cscl-ui.
- Docking : déplacer, ancrer, grouper en onglets, diviser, redimensionner, détacher dans une fenêtre indépendante, ramener, réinitialiser la disposition.
- Entre fenêtres : **glisser-déposer complet** si le prototype de Phase 0 l'a validé sur Windows et macOS ; sinon, solution de repli : glisser un onglet hors d'une fenêtre ouvre une nouvelle fenêtre, et un menu « Envoyer vers la fenêtre… » le ramène dans une fenêtre existante.
- Plusieurs projets ouverts simultanément dans une seule instance de l'application, chaque projet ayant ses propres fenêtres. Ouvrir un projet alors qu'une fenêtre est déjà ouverte demande à l'utilisateur : **dans cette fenêtre** ou **dans une nouvelle fenêtre**.
- Multi-fenêtres / multi-écrans : fenêtres indépendantes, restauration automatique des positions, gestion du débranchement d'un écran.
- Gestion de projets : ouvrir un dossier, projets récents, arborescence de fichiers (créer, renommer, supprimer avec confirmation).
- Éditeur : ouvrir, éditer, enregistrer ; coloration syntaxique (grammaires Lezer de CodeMirror, sans LSP) ; recherche/remplacement dans le fichier ; même fichier ouvert dans deux fenêtres, synchronisé.
- Terminal intégré : plusieurs terminaux, survivant au déplacement entre fenêtres.
- Persistance : disposition et fenêtres par projet, projets récents.

### Non-objectifs (Phase 1)
LSP, diagnostics, autocomplétion intelligente (Phase 2) · Git (Phase 3) · Command Palette `Ctrl/Cmd+K` (Phase 3) · recherche dans tout le projet (Phase 3) · agents IA (Phase 4) · Docker/BDD/SSH (Phase 5) · plugins, installeur, mises à jour auto (Phase 6) · validation Linux (prévu, non bloquant) · plusieurs dispositions nommées à sauvegarder et restaurer (cahier §3.2) · restauration des modifications non enregistrées après un crash (« hot exit »).

### Anti-objectifs (échec même si « ça marche »)
- Un élément d'interface visible sans fonction réelle (cahier §15).
- Un traitement bloquant sur le thread UI.
- Une perte de données : fermeture avec fichiers modifiés sans confirmation, écriture de fichier non atomique, écrasement silencieux d'une modification faite hors de l'IDE.
- Un terminal ou un document perdu parce que sa fenêtre a été fermée ou qu'un panneau a été déplacé.
- Des fenêtres secondaires « de seconde zone » qui dépendent de la fenêtre principale.

## 3. Contraintes

- Rust pour le cœur, Tauri v2 pour l'interface (décidé, voir §4).
- cscl-ui (`@coresys/cscl-ui`, dernière version, React + Tailwind v4) comme design system. Il n'est pas publié sur npm : on l'installe comme dépendance git épinglée sur un tag (`github:coresys-dev/cscl-ui#v2.1.0` ; son script `prepare` le compile à l'installation). L'auteur est administrateur du dépôt : les corrections nécessaires (thème dockview, barre de titre macOS…) se font dans cscl-ui via des PR séparées, plutôt que par des contournements dans AbsintheIDE (choix de l'assistant). Il fournit déjà `TreeView`, `Tabs`/`TabBar`, `Menu`, `Modal`, `ConfirmDialog`, `Tooltip`, `TitleBar`/`WindowControls` (export `./tauri`) : on les utilise au lieu de les réécrire.
- Windows et macOS obligatoires à chaque phase (cahier §13).
- Réutiliser des briques éprouvées plutôt que réinventer (cahier §2, §15).
- Performances mesurées, pas revendiquées (cahier §12).

## 4. Approches et décisions

### 4.1 Framework d'interface — **Tauri** (décidé par l'auteur)
- **Slint** : plus léger (mémoire, démarrage), mais pas d'éditeur de code, de terminal, de diff ni de rendu Markdown prêts ; cscl-ui (React) à réécrire entièrement (~0 % de code réutilisé, double maintenance). Des mois de travail avant une Phase 1 utilisable.
- **Tauri** : réutilise cscl-ui tel quel et les briques web matures (CodeMirror, xterm.js). Coût : ~100–150 Mo de mémoire de plus au repos (estimation, à mesurer en Phase 0), démarrage un peu plus lent, différences WebView2 (Windows) / WKWebView (macOS) à tester.
- **Code-OSS / Theia** : écarté (Electron, workbench incompatible avec cscl-ui).

### 4.2 Où vit l'état — **A : le cœur Rust fait autorité** (décidé par l'auteur)
- **A (retenu)** : le processus Rust détient fenêtres, panneaux, documents, terminaux (et plus tard LSP, sessions d'agents). Chaque fenêtre n'est qu'une vue. Détacher un panneau = le rattacher à une autre fenêtre ; la ressource derrière (document, terminal) ne bouge pas. C'est ce qui rend possible « sessions indépendantes des fenêtres » (cahier §5) et un vrai multimoniteur (§3.3).
- **B (écarté)** : la fenêtre principale détient l'état, les autres se synchronisent. Plus simple au départ, mais fermer/planter la fenêtre principale perd tout et les autres fenêtres restent secondaires.
- **C (écarté)** : base Code-OSS (cf. 4.1).

### 4.3 Briques (choix de l'assistant, à confirmer par le prototype)
| Besoin | Choix | Pourquoi / alternatives écartées |
|---|---|---|
| Éditeur | **CodeMirror 6** | Léger, modulaire, client LSP officiel (`@codemirror/lsp-client`) pour la Phase 2, synchronisation de documents prévue (`@codemirror/collab`). Monaco : plus lourd, pensé pour VS Code, thème plus difficile à aligner sur cscl-ui, et la compatibilité VS Code n'est pas un objectif. |
| Docking | **dockview** (React, sans dépendance, sérialisation JSON) | rc-dock, FlexLayout, golden-layout : moins actifs ou moins bien intégrés à React. Point à vérifier en Phase 0 : thème via les variables de cscl-ui. |
| Terminal | **xterm.js** (vue) + **portable-pty** (Rust, issu de WezTerm) | Standard de fait ; ConPTY sous Windows géré par portable-pty. |
| Texte côté Rust | **ropey** | Structure éprouvée pour l'édition de gros fichiers. |
| Surveillance fichiers | **notify** | Standard de l'écosystème Rust. |

## 5. Architecture

### 5.1 Organisation du dépôt
```
Cargo.toml            # workspace
crates/core/          # Rust pur, SANS dépendance à Tauri : testable seul
src-tauri/            # app Tauri : commandes, événements, gestion des fenêtres
ui/                   # React + Vite + Tailwind v4 + cscl-ui + dockview + CodeMirror + xterm
docs/adr/             # décisions d'architecture
```

### 5.2 Modèle détenu par le cœur (`crates/core`)
- `App` : la liste des `Workspace` ouverts. **Une seule instance** de l'application (`tauri-plugin-single-instance`) : relancer l'IDE ou ouvrir un projet depuis l'extérieur transmet la demande à l'instance en cours au lieu de démarrer un second processus (ce qui évite aussi que deux processus écrivent les mêmes fichiers de persistance).
- `Workspace` : un projet ouvert (dossier racine), ses fenêtres, panneaux, documents, terminaux. Chaque fenêtre appartient à un seul projet.
- Ouvrir un projet « dans cette fenêtre » ferme le projet actuel de cette fenêtre (avec confirmation s'il reste des documents modifiés ou des processus en cours) et le remplace. Si ce projet avait d'autres fenêtres, elles sont fermées avec lui (choix de l'assistant).
- `Window` : id, position/taille, écran, disposition (le JSON sérialisé de dockview pour cette fenêtre).
- `Panel` : id, type (`editor`, `terminal`, `files`), id de la ressource affichée, fenêtre qui l'affiche.
- `Document` : chemin, texte (ropey), numéro de version, état modifié/enregistré.
- `Terminal` : processus PTY, tampon de défilement circulaire (taille à fixer en Phase 0) pour réafficher l'historique quand le panneau change de fenêtre.

Répartition des rôles pour la disposition : **dockview gère la géométrie à l'intérieur d'une fenêtre** (divisions, onglets, tailles) et envoie au cœur son JSON à chaque changement (avec un délai pour regrouper les changements rapprochés). **Le cœur gère tout ce qui traverse les fenêtres** : quel panneau est dans quelle fenêtre, création/fermeture de fenêtres, déplacement d'un panneau vers une autre fenêtre.

### 5.3 Flux principaux
- **Détacher un panneau** : la vue signale « panneau P sorti de la fenêtre W1 » → le cœur crée la fenêtre W2 (ou cible une fenêtre existante), y rattache P et demande à W1 de le retirer → W2 affiche P en se raccordant à la même ressource (document ou terminal).
- **Édition** : CodeMirror envoie ses modifications avec la version de départ ; le cœur les applique, incrémente la version et les diffuse aux autres vues du même document (modèle autoritaire de `@codemirror/collab`).
- **Enregistrement** : écrit par le cœur, de façon atomique (fichier temporaire puis renommage).
- **Modification externe** (via `notify`) : document non modifié dans l'IDE → rechargé ; modifié → l'utilisateur choisit (garder / recharger / comparer plus tard).
- **Terminal** : la sortie du PTY est transmise à la fenêtre qui affiche le panneau via un `Channel` Tauri ; en cas de changement de fenêtre, le tampon est réaffiché puis le flux reprend.
- **Fermeture** (choix de l'assistant) : il n'y a pas de fenêtre « principale ». Fermer une fenêtre déplace ses panneaux dans la dernière fenêtre active restante ; les terminaux continuent de tourner. Fermer la dernière fenêtre suit les conventions de la plateforme : sous Windows, l'application quitte ; sous macOS, elle reste active sans fenêtre. Quitter (dernière fenêtre sous Windows, Cmd+Q sous macOS) demande une confirmation s'il y a des documents modifiés ou des terminaux avec un processus en cours. Pas de réglage à ce sujet en Phase 1.

### 5.4 Communication Rust ↔ interface
- Commandes Tauri pour les requêtes, événements pour les diffusions (documents, disposition), `Channel` pour les flux (sortie terminal).
- Types TypeScript écrits à la main en Phase 0 ; génération automatique (ex. `tauri-specta`) à réévaluer si les types dérivent.

### 5.5 Fenêtres et écrans
- Chaque fenêtre charge la même interface avec son id en paramètre.
- Position, taille et écran mémorisés par fenêtre. Au démarrage ou au changement de configuration d'écrans, une fenêtre dont l'écran n'existe plus est replacée sur l'écran principal, en restant visible.
- Barre de titre : `TitleBar` / `WindowControls` de cscl-ui.

### 5.6 Persistance
JSON dans le dossier de données de l'application : disposition des fenêtres et panneaux par projet, projets récents. Écriture atomique. Un fichier illisible est mis de côté et remplacé par la disposition par défaut, pas un crash.

### 5.7 Thème
Les variables de `@coresys/cscl-ui/theme.css` sont la source unique : dockview, CodeMirror et xterm.js reçoivent des thèmes dérivés de ces variables, en clair et en sombre.

## 6. Budgets de performance (validés par l'auteur)

Mesurés en Phase 0 puis à chaque phase, sur Windows et macOS, en version release.

**Machine de référence macOS : le Mac de l'auteur, 8 Go de RAM**, avec deux écrans branchés pour le scénario multi-écrans. C'est la machine la plus contrainte : le budget mémoire y est jugé en priorité, LSP compris dès la Phase 2. Les mesures et vérifications sur Mac sont faites par l'auteur : le plan doit prévoir ces points de passage explicitement (procédure à suivre, résultats à rapporter). La décision go / no-go de la Phase 0 revient à l'auteur, sur la base de ces mesures.

| Mesure | Budget |
|---|---|
| Démarrage à froid → fenêtre interactive | < 1,5 s |
| Mémoire au repos, 1 fenêtre, 1 fichier, 1 terminal (tous processus, WebView compris) | < 300 Mo |
| Mémoire par fenêtre supplémentaire | < 80 Mo |
| Latence frappe → affichage dans un fichier de 100 000 lignes | < 16 ms (p95) |
| Terminal : `cat` d'un fichier de 50 Mo | interface utilisable pendant l'affichage |

Les mesures et la méthode sont consignées dans `docs/perf/` pour pouvoir les refaire.

## 7. Tests

- `crates/core` : tests unitaires sur les opérations de disposition entre fenêtres, l'application et la diffusion des modifications de documents, la persistance (aller-retour, fichier corrompu), l'écriture atomique.
- Intégration continue : compilation et tests sur `windows-latest` et `macos-latest`.
- Interface : liste de vérification manuelle par phase (le pilotage automatique de Tauri via WebDriver n'existe pas sous macOS), dont un scénario multi-écrans.

## 8. Laissé au constructeur

Versions exactes des dépendances, nommage interne des modules, raccourcis par défaut de la Phase 1, taille du tampon des terminaux, shell par défaut (PowerShell sous Windows, `$SHELL` sous macOS sauf meilleure idée), découpage précis des commandes Tauri.
