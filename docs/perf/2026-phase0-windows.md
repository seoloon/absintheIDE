# Phase 0 — mesures Windows

Date : 2026-12-02 · Build : release (`pnpm tauri build --no-bundle`), binaire `phase0.exe` 5,3 Mo · Prototype `spikes/phase0` (commit de la Task 7).

**Machine :** AMD Ryzen 7 7700X (8 cœurs), 31 Go, Windows 11 Pro build 26300, WebView2 158.0.4370.45, 2 écrans.

| Mesure | Méthode | Résultat | Budget | OK |
|---|---|---|---|---|
| Démarrage → première image interactive | `scripts/measure-windows.ps1`, 5 lancements, médiane (horloge murale depuis `Start-Process` jusqu'à la métrique `startup_interactive_ms`) | **586 ms** (573–676) ; 462–490 ms depuis `main()` | < 1 500 ms | ✅ |
| Mémoire au repos : 1 fenêtre, fichier de 100 000 lignes ouvert, 1 terminal | même script, mémoire privée (colonne « Mémoire » du Gestionnaire des tâches) de **tous** les processus descendants (WebView2 et shell compris), 10 s après lancement | **153,1 Mo** (9 processus) | < 300 Mo | ✅ |
| Fenêtre supplémentaire (vide) | même scénario + `SPIKE_EXTRA_WINDOWS=1` | **+30,6 Mo** (183,7 Mo au total) | < 80 Mo | ✅ |
| Latence frappe → affichage | 200 frappes en fin de fichier de 100 000 lignes, sonde `keydown` → image suivante, frappes injectées via CDP | **p50 6,0 ms, p95 11,5 ms** | p95 < 16 ms | ✅ |
| Terminal : afficher 50 Mo | `cmd /c type big50.txt` (52 428 800 octets) dans le terminal intégré ; plus long intervalle entre deux images pendant l'affichage ; octets reçus du PTY comptés par le cœur | **gel max 33 ms** ; **53 084 663 octets** reçus du PTY (le fichier + CRLF et séquences de ConPTY), dernière ligne affichée ; durée 38–40 s (≈ 1,3 Mo/s) | aucun gel > 100 ms | ✅ |

## Réserves
- « À froid » = nouveau processus à chaque lancement, cache disque du système chaud. Le tout premier lancement après redémarrage sera plus lent (non mesuré).
- Les frappes injectées par CDP passent par le pipeline d'entrée du navigateur mais pas par la file d'événements de Windows : la latence réelle au clavier est légèrement supérieure.
- Le gel d'interface est mesuré par intervalle entre images (`requestAnimationFrame`) car WebKit (macOS) n'a pas l'API `longtask` ; même méthode sur les deux plateformes.
- Débit terminal (1,3 Mo/s) limité par ConPTY + un message IPC par lecture de 16 Ko : à regrouper en Phase 1 si besoin. Non budgété. ConPTY ralentit le flux mais n'a rien perdu (octets comptés).
- Pas de régulation du flux (xterm ↔ PTY) dans le prototype : sur une plateforme qui débite plus vite que Windows (macOS), xterm peut rejeter des données au-delà de ~50 Mo en attente ; elles sont alors perdues (plus de gel, depuis la correction de revue). Régulation à prévoir en Phase 1.
- Coloration syntaxique : après un saut en fin de fichier de 100 000 lignes, le texte apparaît d'abord sans couleur le temps que l'analyse incrémentale de CodeMirror rattrape (≈ 1 s). Comportement normal de CodeMirror, à garder en tête.

## Vérification à la souris (à remplir par l'auteur, procédure partie A)
| Scénario | Résultat |
|---|---|
| 1. Onglet → bord de l'autre fenêtre sur le second écran | |
| 2. Onglet lâché sur le bureau du second écran | |
| 3. Échap pendant le glisser | |
| 4. Échap avec le curseur au-dessus du bureau | |
| 5. Seul onglet d'une fenêtre glissé vers `main` | |
