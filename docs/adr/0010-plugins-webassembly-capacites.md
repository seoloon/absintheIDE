# 0010 — Plugins : WebAssembly et capacités

Statut : accepté (2026-12-07)

## Décision
Un plugin est un manifeste, des fichiers déclaratifs (thèmes, langages, commandes) et, au besoin, un composant
WebAssembly (`absinthe:plugin@1.0.0`) exécuté par wasmtime sans dossier, réseau ni variable d'environnement : tout
passe par les fonctions `host`, qui vérifient les permissions acceptées par l'utilisateur.

## Conséquences
- Isolation forte pour le code WASM ; **aucune** pour les programmes lancés (`process`, serveurs de langage).
- wasmtime alourdit le binaire ; le moteur n'est créé qu'à la première commande WASM.
- Panneaux d'interface reportés : l'isolation d'une iframe vis-à-vis de l'IPC Tauri doit être prouvée dans l'application.
- Pas d'index signé tant que le dépôt officiel et sa clé n'existent pas.
