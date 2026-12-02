# Phase 1 — mesures macOS (à remplir par l'auteur)

Procédure : `docs/perf/PROCEDURE-macos.md`, section « Phase 1 ».

**Machine :** Mac ___ (puce ___), 8 Go, macOS ___, écrans : ___ (échelle et fréquence de chacun : ___).

| Mesure | Méthode | Résultat | Budget | OK |
|---|---|---|---|---|
| Démarrage → première image interactive | `scripts/perf/measure-macos.sh ~/big.rs`, médiane de 5 lancements | | < 1 500 ms | |
| Mémoire au repos : 1 fenêtre, fichier de 100 000 lignes, 1 terminal | même script (empreinte physique, app + processus WebKit + shell) | | < 300 Mo | |
| Fenêtre supplémentaire | même script | | < 80 Mo | |
| Latence frappe → affichage, 100 000 lignes | ~200 frappes au clavier en fin de fichier, lecture « frappe p50 · p95 » de la barre d'état | | p95 < 16 ms (voir `phase1-windows.md`) | |
| Même chose, fichier d'une ligne (plancher d'affichage) | idem dans un petit fichier | | — | |
| Terminal : `cat` de 50 Mo | « gel max » de la barre d'état, durée `real`, dernière ligne présente | | aucun gel > 100 ms | |

## Compilation
- [ ] `pnpm tauri build --no-bundle` réussit (erreur éventuelle : ___)

## Remarques
