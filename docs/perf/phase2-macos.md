# Phase 2 — mesures macOS (à remplir par l'auteur)

Procédure : `docs/perf/PROCEDURE-macos.md`, section « Phase 2 ». Référence Windows : `docs/perf/phase2-windows.md`.

**Machine :** Mac ___ (puce ___), 8 Go, macOS ___.

| Mesure | Méthode | Résultat | Budget | OK |
|---|---|---|---|---|
| Mémoire IDE + serveurs, ce dépôt ouvert (`status.rs` + `StatusBar.tsx`), 3 min après ✓ | infobulle de la mémoire (RSS) + Moniteur d'activité | | < 2,5 Go | |
| dont rust-analyzer | Moniteur d'activité | | — | |
| dont vtsls + Tailwind (`node`) | Moniteur d'activité | | — | |
| Swap utilisé pendant la mesure | Moniteur d'activité › Mémoire | | aucun | |
| Complétion `sys.` (Rust) et `core.` (TSX) | impression à la main | | — | |
| Taille de l'installateur (`.dmg`) | Finder | | — | |

## Compilation
- [ ] `pnpm tauri build` réussit et télécharge les serveurs Mac (erreur éventuelle : ___)

## Remarques
