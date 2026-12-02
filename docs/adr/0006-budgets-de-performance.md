# 0006 — Budgets de performance

- **Statut :** budgets acceptés par l'auteur ; **tenus sous Windows** ; en attente des mesures macOS (Mac 8 Go de référence).

| Mesure | Budget | Windows (Ryzen 7 7700X, 31 Go) | macOS (8 Go) |
|---|---|---|---|
| Démarrage → interactif | < 1,5 s | 586 ms | à mesurer |
| Repos : 1 fenêtre, 1 fichier, 1 terminal | < 300 Mo | 153 Mo | à mesurer |
| Par fenêtre supplémentaire | < 80 Mo | +31 Mo | à mesurer |
| Frappe p95 (100 000 lignes) | < 16 ms | 11,5 ms | à mesurer |
| Terminal 50 Mo : gel max | < 100 ms | 33 ms | à mesurer |

- **Méthode :** scripts `spikes/phase0/scripts/measure-windows.ps1` / `measure-macos.sh` (mémoire de tous les processus, WebView compris), sondes dans l'app (latence, intervalle entre images), détails dans `docs/perf/`.
- **Décision go / no-go de la Phase 1 :** à l'auteur, après les mesures macOS et la vérification du glisser à la souris (ADR 0004).
