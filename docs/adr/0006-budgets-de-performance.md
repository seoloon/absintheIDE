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
- **Remesure de fin de phase 3 (2026-12-05, `docs/perf/phase3-windows.md`)** : terminal 50 Mo, gel max **17 ms** au
  premier passage d'un terminal neuf, mais **médiane 117 ms, max 233 ms** sur 10 passages répétés dans le même
  terminal (le gel croît d'un passage à l'autre, dans deux instances) : budget **non tenu** dans ce scénario, à traiter
  en Phase 7 (fluidité). Les autres budgets de cet ADR n'ont pas été remesurés. Budgets inchangés ; ceux de la phase 3
  sont dans sa conception (§10), dont « palette : frappe → fichiers filtrés < 30 ms p95 », non tenu avec la sonde
  double rAF sur un écran 60 Hz (plancher ~29 ms) : formulation à décider par l'auteur, comme pour la frappe.
