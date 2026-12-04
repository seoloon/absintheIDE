# Procédure de vérification — Phase 0

Deux parties : **A.** vérifications à la souris sur Windows (5 min), **B.** mesures et vérifications sur le Mac 8 Go (≈ 30 min). Les résultats vont dans `docs/perf/2026-phase0-macos.md` (et, pour A, en bas de `docs/perf/2026-phase0-windows.md`).

## A. Windows — glisser-déposer avec une vraie souris

Ce que l'assistant n'a pas pu vérifier : le vrai glisser système d'une fenêtre WebView2 à une autre.

1. `cd spikes/phase0 && pnpm tauri dev` (ou lancer `src-tauri/target/release/phase0.exe`).
2. Dans `main` : bouton terminal (icône `>_`) puis bouton fenêtre (icône fenêtre) → une fenêtre `w1` s'ouvre ; la poser sur le second écran ; y ouvrir aussi un terminal.
3. Dans le terminal de `main`, lancer `ping -t 127.0.0.1`.
4. Scénario 1 : glisser l'onglet du terminal qui pingue de `main` vers le **bord droit** de `w1` → un aperçu doit apparaître, le panneau atterrir à droite, le ping continuer.
5. Scénario 2 : glisser un onglet et le lâcher **sur le bureau** du second écran → nouvelle fenêtre sous le curseur.
6. Scénario 3 : commencer un glisser, appuyer sur **Échap**, puis relâcher sur la fenêtre d'origine → rien ne change, aucune fenêtre créée.
7. Scénario 4 : glisser un onglet **au-dessus du bureau**, appuyer sur **Échap** (bouton toujours enfoncé), puis relâcher → rien ne change, aucune fenêtre créée.
8. Scénario 5 : dans une fenêtre qui n'a **qu'un seul onglet**, le glisser vers `main` → le panneau arrive dans `main` et la fenêtre vide se ferme.
9. Noter OK/KO pour chaque scénario, et si les deux écrans ont des **échelles différentes** (ex. 150 % et 100 %).

## B. Mac

### 1. Récupérer le dépôt (le dépôt n'a pas de remote)
Sur le PC : `git bundle create absinthe.bundle --all`, copier le fichier sur le Mac (AirDrop, clé USB…), puis sur le Mac : `git clone absinthe.bundle AbsintheIDE && cd AbsintheIDE && git checkout phase0-prototype`.

### 2. Prérequis
`xcode-select --install` · Rust : https://rustup.rs · Node 24 et pnpm (`corepack enable` puis `corepack prepare pnpm@11 --activate`).

### 3. Compiler (la première compilation macOS valide aussi le code de la barre de titre propre au Mac)
```
cd spikes/phase0
pnpm install
pnpm tauri build --no-bundle
node scripts/gen-big-file.mjs ~/big.rs 100000
node scripts/gen-50mb.mjs ~/big50.txt
chmod +x scripts/measure-macos.sh
```
Si la compilation échoue, copier l'erreur dans le rapport et s'arrêter là.

### 4. Démarrage et mémoire
Fermer Safari et Mail (leurs processus WebKit seraient comptés), puis `scripts/measure-macos.sh ~/big.rs` — des fenêtres s'ouvrent et se ferment ; recopier les lignes « Médiane » et « Total ». Si le script affiche « ERREUR : footprint… », le relancer avec `sudo`.

### 5. Latence de frappe
1. `SPIKE_OPEN=~/big.rs ./src-tauri/target/release/phase0`
2. Cliquer dans l'éditeur, `Cmd+↓` (fin du fichier), taper ~200 caractères au clavier. **Ne pas changer de fenêtre pendant la mesure** (une fenêtre masquée fausse les chiffres).
3. Cliquer « Latence p95 » en haut du panneau → recopier `p50` et `p95`.

### 6. Terminal
1. Relancer avec `SPIKE_TERMINAL=1 ./src-tauri/target/release/phase0`, ouvrir l'onglet du terminal.
2. Cliquer l'icône « activité » (courbe) de la barre du haut pour remettre le compteur à zéro, puis **recliquer dans le terminal** (sinon le bouton garde le focus et reçoit la frappe).
3. Taper `time cat ~/big50.txt; echo FINI` et attendre `FINI`. **Ne pas changer de fenêtre pendant l'affichage** : une fenêtre masquée n'affiche plus d'images et le « gel max » serait faux.
4. Vérifier que la **dernière ligne du fichier** (`00655359 abcdef…`) apparaît juste avant `FINI`. Si le terminal reste figé ou si `FINI` n'arrive jamais, le noter : c'est un résultat (pas de régulation du flux dans le prototype).
5. Recliquer l'icône « activité » → « gel max … ms » s'affiche à côté du nom de la fenêtre. Recopier ce chiffre et la durée (`real`).

### 7. Glisser-déposer entre fenêtres (deux écrans branchés)
Mêmes cinq scénarios que la partie A (avec `ping 127.0.0.1` au lieu de `ping -t`). Préciser l'échelle de chaque écran (Réglages Système > Moniteurs) : un écran Retina + un écran externe non Retina est le cas le plus piégeux.
Vérifier aussi que les boutons rouge/orange/vert sont bien dans l'îlot en haut à droite de **chaque** fenêtre.

---

# Procédure de vérification — Phase 1

Résultats dans `docs/perf/phase1-macos.md` ; cases « souris » et « Mac » de `docs/checklists/phase1.md`.

## 1. Récupérer le dépôt
Comme en Phase 0 (`git bundle create absinthe.bundle --all` sur le PC, puis `git clone absinthe.bundle AbsintheIDE` sur le Mac), branche `main`.

## 2. Compiler
```
pnpm install
pnpm tauri build --no-bundle
node scripts/perf/gen-big-file.mjs ~/big.rs 100000
node scripts/perf/gen-50mb.mjs ~/big50.txt
chmod +x scripts/perf/measure-macos.sh
```
Binaire : `target/release/absinthe`. Si la compilation échoue, copier l'erreur dans le rapport et s'arrêter là.

## 3. Démarrage et mémoire
Fermer Safari et Mail, puis `scripts/perf/measure-macos.sh ~/big.rs`. Recopier « Médiane » et les deux « Total ». Si « ERREUR : footprint… », relancer avec `sudo`.

## 4. Latence de frappe
1. `mkdir -p ~/perf-proj && cp ~/big.rs ~/perf-proj/ && ABSINTHE_PERF=1 ABSINTHE_PERF_FILE=~/perf-proj/big.rs ./target/release/absinthe ~/perf-proj`
2. Cliquer dans l'éditeur, `Cmd+↓`, taper ~200 caractères. Ne pas changer de fenêtre pendant la mesure.
3. Lire « frappe p50 · p95 » à gauche de la barre d'état. Refaire la même chose dans un petit fichier (créé depuis l'arborescence) pour le plancher d'affichage : noter aussi la fréquence de l'écran.

## 5. Terminal
1. Même lancement, ouvrir un terminal (`Ctrl+\``).
2. Cliquer « gel max » dans la barre d'état pour remettre à zéro, recliquer dans le terminal.
3. `time cat ~/big50.txt; echo FINI` ; ne pas changer de fenêtre. Vérifier que la dernière ligne (`00655359 abcdef…`) précède `FINI`. Recopier « gel max » et `real`.

## 6. Liste de vérification
Dérouler `docs/checklists/phase1.md`, colonne Mac, avec deux écrans branchés (préciser l'échelle de chacun). **En priorité : `Cmd+Q` avec un document modifié** — l'assistant n'a pas pu vérifier si `Cmd+Q` demande confirmation, quitte sans rien demander, ou ne fait rien.

---

# Procédure de vérification — Phase 2

Résultats dans `docs/perf/phase2-macos.md` ; colonne Mac de `docs/checklists/phase2.md`. Mesures Windows de
référence : `docs/perf/phase2-windows.md`.

## 1. Compiler et installer
Dépôt à jour (`git bundle` comme en Phase 1), puis `pnpm install` et `pnpm tauri build` (le script de build télécharge
les serveurs livrés pour le Mac, environ 150 Mo). Noter la taille du `.dmg` / `.app` produit. Lancer l'app depuis le
`.app` (les serveurs sont dans ses ressources).

## 2. Mémoire, projet Tauri (ce dépôt)
1. Fermer Safari et Mail. Ouvrir le dossier du dépôt dans AbsintheIDE, ouvrir `src-tauri/src/status.rs`, puis
   `ui/src/workbench/StatusBar.tsx` (démarre rust-analyzer, vtsls et Tailwind).
2. Attendre que les pastilles des serveurs de la barre d'état passent à ✓, puis **3 minutes** sans rien toucher.
3. Survoler la mémoire (à droite de la barre d'état) : recopier le total et le détail de l'infobulle. Sur le Mac,
   c'est la mémoire résidente (RSS) de chaque processus, et les processus WebKit ne sont pas comptés : relever aussi,
   dans le Moniteur d'activité (colonne « Mémoire »), `rust-analyzer`, `node` (×n), `Absinthe` et
   « Absinthe Web Content » / « Networking ».
4. Noter si le Mac a utilisé le swap (Moniteur d'activité › Mémoire › « Mémoire swap utilisée ») et si l'IDE reste
   fluide (frappe, défilement) pendant ces 3 minutes.

## 3. Complétion
Pas de sonde automatique sur le Mac (la mesure Windows passe par le protocole de débogage de WebView2). Dans
`status.rs` et `StatusBar.tsx`, taper `sys.` / `core.` une dizaine de fois : noter si la liste paraît instantanée ou
si un retard se voit.

## 4. Liste de vérification
Dérouler `docs/checklists/phase2.md`, colonne Mac, en priorité : aperçu Slint (fenêtre native, focus, fermeture avec
l'IDE), codelldb (« Installer » dans Réglages › Modules, puis ▶ › Déboguer de `fn main`), serveurs livrés lancés depuis
le `.app` (bit exécutable, quarantaine).
