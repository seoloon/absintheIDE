# Phase 6 — mesures Windows (2026-12-07)

Version installée (release), identifiant de test, 4 plugins d'exemple (dont 2 avec WebAssembly).

| Mesure | Résultat |
|---|---|
| Démarrage jusqu'à la première image (projet ouvert), 5 lancements | 743, 644, 652, 639, 663 ms (médiane 652) |
| Mémoire privée, application et processus enfants | 296 Mo |
| Commande WASM à froid (création du moteur et chargement) | 25 ms |
| Commande WASM ensuite, médiane de 20 | 1,1 ms |
| Lecture des contributions de 14 plugins | 7 ms |
| `absinthe.exe` | 41,1 Mo |
| Installateur NSIS (serveurs de langage compris) | 71,9 Mo |

Non mesuré : démarrage avec les 14 plugins (leur lecture, 7 ms, est faite hors du premier affichage), macOS.
