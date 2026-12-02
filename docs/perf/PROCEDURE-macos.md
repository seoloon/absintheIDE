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
