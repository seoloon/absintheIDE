# Phase 0 — mesures macOS (à remplir par l'auteur)

Suivre `docs/perf/PROCEDURE-macos.md`.

**Machine :** modèle, puce (M1/M2/… ou Intel), 8 Go, version de macOS : …

| Mesure | Résultat | Budget | OK |
|---|---|---|---|
| Démarrage → première image interactive (médiane de 5) | … ms | < 1 500 ms | |
| Mémoire : 1 fenêtre, fichier de 100 000 lignes, 1 terminal | … Mo (… processus) | < 300 Mo | |
| Fenêtre supplémentaire | +… Mo | < 80 Mo | |
| Latence frappe p50 / p95 | … / … ms | p95 < 16 ms | |
| Terminal 50 Mo : gel max / durée / dernière ligne affichée ? | … ms / … s / oui-non | gel < 100 ms | |

## Glisser-déposer entre fenêtres (deux écrans branchés)

| Scénario | Résultat (OK / KO + ce qui s'est passé) |
|---|---|
| 1. Onglet de `main` → zone précise (gauche/droite/haut/bas/centre) de `w1` sur l'autre écran : aperçu affiché, panneau au bon endroit, terminal continue | |
| 2. Onglet lâché sur le bureau du second écran : nouvelle fenêtre sous le curseur, sur cet écran | |
| 3. Échap pendant le glisser, puis lâcher sur la fenêtre d'origine : rien ne change, aucune fenêtre créée | |
| 4. Échap avec le curseur au-dessus du bureau : rien ne change, aucune fenêtre créée | |
| 5. Seul onglet d'une fenêtre glissé vers `main` : il y arrive, la fenêtre vide se ferme | |
| Échelles des deux écrans (ex. 200 % Retina + 100 %) | |

## Autres observations
- Boutons rouge/orange/vert bien placés dans l'îlot de la barre de titre, dans chaque fenêtre ? …
- Problèmes de compilation rencontrés : …
