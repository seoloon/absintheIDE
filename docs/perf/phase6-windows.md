# Phase 6 — mesures Windows (2026-12-07)

**Peu de choses mesurées.** `ui/dist` : 3,1 Mo.

Non mesuré, à faire dans l'application : démarrage avec 10 plugins déclaratifs, activation d'un plugin WASM (à froid),
aller-retour d'une commande, mémoire, taille de `absinthe.exe` et de l'installateur avec wasmtime.

Par construction : le moteur WASM n'est créé qu'à la première commande WASM ; les langages des plugins sont lus une
fois, à la création du registre.
