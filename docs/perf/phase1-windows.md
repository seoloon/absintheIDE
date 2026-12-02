# Phase 1 — mesures Windows

Date : 2026-12-02 · Build : release (`pnpm tauri build --no-bundle`), binaire `absinthe.exe` 6,8 Mo · branche `main` après le commit `e096e5a` (taille minimale, réinitialisation de la disposition).

**Machine :** AMD Ryzen 7 7700X (8 cœurs), 31 Go, Windows 11 Pro build 26300, WebView2 158.0.4370.45, 2 écrans (écran de mesure à 120 Hz).

| Mesure | Méthode | Résultat | Budget | OK |
|---|---|---|---|---|
| Démarrage → première image interactive | `scripts/perf/measure-windows.ps1`, 5 lancements, médiane (horloge murale de `Start-Process` jusqu'à la métrique `startup_interactive_ms`), fenêtre d'accueil | **763 ms** (749–840) ; 616–646 ms depuis `main()` | < 1 500 ms | ✅ |
| Mémoire au repos : 1 fenêtre, fichier de 100 000 lignes ouvert, 1 terminal | même script : projet neuf passé en argument, scénario `ABSINTHE_PERF_FILE` + `ABSINTHE_PERF_TERMINAL`, mémoire privée (colonne « Mémoire » du Gestionnaire des tâches) de **tous** les processus descendants, 10 s après lancement | **172,9 Mo** (9 processus) | < 300 Mo | ✅ |
| Fenêtre supplémentaire | même scénario + `ABSINTHE_PERF_EXTRA_WINDOWS=1` (fenêtre du même projet) | **+39,0 Mo** (211,9 Mo au total) | < 80 Mo | ✅ |
| Latence frappe → affichage, 100 000 lignes | 600 frappes en fin de fichier injectées via CDP, sonde `keydown` → **double** `requestAnimationFrame` (jusqu'à la présentation de l'image) | **p50 15,4 ms, p95 22,1 ms** | p95 < 16 ms | ⚠️ voir ci-dessous |
| Même sonde, fichier d'une ligne (plancher d'affichage) | 200 frappes, même session | p50 12,2 ms, p95 17,1 ms | — | référence |
| Terminal : afficher 50 Mo | `type` d'un fichier de 50 Mo dans le terminal intégré (Task 9, build release, régulation du flux active) | **gel max 25 ms**, dernière ligne affichée, 60,3 Mo reçus du PTY, 41 s | aucun gel > 100 ms | ✅ |

## La latence de frappe : la sonde a changé, pas le code

- **Phase 0** : la sonde s'arrêtait au premier `requestAnimationFrame`, c'est-à-dire au **début** de l'image qui contient la frappe (p95 11,5 ms).
- **Phase 1** : la revue de la Phase 0 a demandé un double `requestAnimationFrame`, qui mesure jusqu'à la **présentation** de cette image. Cela ajoute par construction une image entière (8,3 ms à 120 Hz, 16,7 ms à 60 Hz) plus l'attente de la prochaine image.
- Sur un fichier d'une ligne, sans travail notable, on mesure donc déjà p50 12,2 ms : c'est le plancher de l'écran à 120 Hz. **Sur un écran à 60 Hz, aucune application ne peut tenir < 16 ms avec cette sonde.**
- Ce qui revient vraiment au fichier de 100 000 lignes : environ **+3 ms en p50 et +5 ms en p95** au-dessus de ce plancher. Avec la définition de la Phase 0 (une image de moins), le p95 serait d'environ 13,8 ms, donc dans le budget.
- **Décision à prendre par l'auteur** (ADR 0006) : soit garder la sonde et reformuler le budget, par exemple « p95 ≤ plancher d'affichage + 8 ms » ; soit revenir au simple `requestAnimationFrame` pour le budget et garder le double comme information.

## Réserves
- « À froid » = nouveau processus à chaque lancement, cache disque du système chaud.
- Les frappes injectées par CDP ne passent pas par la file d'événements de Windows : la latence réelle au clavier est légèrement supérieure.
- La mémoire affichée dans la barre d'état (octets privés de l'arbre de processus) est plus élevée que la colonne « Mémoire » du Gestionnaire des tâches (ensemble de travail privé) : ~340–380 Mo contre ~173 Mo pour le même scénario. Les budgets se jugent avec le script.
- Premier passage du script : un lancement est parti pendant que l'instance précédente se fermait encore ; l'instance unique l'a absorbé et le relevé ne comptait que 3 processus (38 Mo). `Stop-App` attend désormais la fin réelle du processus.
- Le terminal de 50 Mo n'a pas été remesuré après le design jet-01 : la mesure date de la Task 9 (même build release, avant le design).
