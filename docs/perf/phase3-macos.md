# Phase 3 — mesures macOS (à remplir par l'auteur)

Procédure : `docs/perf/PROCEDURE-macos.md`, section « Phase 3 ». Référence Windows : `docs/perf/phase3-windows.md`.

**Machine :** Mac ___ (puce ___), 8 Go, macOS ___.

| Mesure | Méthode | Résultat | Budget | OK |
|---|---|---|---|---|
| Palette : `Cmd+K` → affichée | impression à la main (pas de sonde CDP sur le Mac), ce dépôt puis le dépôt de 100 000 fichiers | | < 50 ms | |
| Palette : frappe → fichiers filtrés, 100 000 chemins | impression à la main, en tapant `tenthous` | | < 30 ms p95 | |
| Recherche : premiers résultats / « Arrêter » (ce dépôt) | `Cmd+Maj+F`, `useState` ; puis `fn ` sur le dépôt de 100 000 fichiers et « Arrêter » | | < 300 ms / < 100 ms | |
| Recherche littérale complète, 100 000 fichiers | `marker_rare`, chronomètre jusqu'à « 1000 résultats dans 1000 fichiers » ; l'interface reste-t-elle fluide ? | | < 3 s, 60 i/s | |
| `git status` (ce dépôt / 100 000 fichiers) | la commande du cœur : `time git -c core.fsmonitor=false status --porcelain=v2 -z --untracked-files=all --ignored=matching >/dev/null`, 5 fois | | < 150 ms / < 1,5 s | |
| Historique : première page affichée | `Cmd+Maj+H` sur le dépôt de 100 000 fichiers | | < 300 ms | |
| Diff de `big/ten_thousand.rs` | double-clic dans « Modifiés » (Git) | | < 100 ms | |
| Terminal : espace → menu de suggestions (zsh) | `git checkout ` à la main | | < 50 ms p95 | |
| Mémoire au repos, dépôt de 100 000 fichiers, palette ouverte une fois | infobulle de la mémoire, 1 min après | | +< 30 Mo par rapport à la phase 2 | |

## Remarques
