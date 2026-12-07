# 0010 — Plugins : WebAssembly et capacités

Statut : accepté (2026-12-07)

## Décision
Un plugin est un manifeste, des fichiers déclaratifs (thèmes, langages, commandes) et, au besoin, un composant
WebAssembly (`absinthe:plugin@1.0.0`) exécuté par wasmtime sans dossier, réseau ni variable d'environnement : tout
passe par les fonctions `host`, qui vérifient les permissions acceptées par l'utilisateur.

## Conséquences
- Isolation forte pour le code WASM ; **aucune** pour les programmes lancés (`process`, serveurs de langage).
- wasmtime alourdit le binaire ; le moteur n'est créé qu'à la première commande WASM.
- Les panneaux sont des pages dans une iframe `sandbox="allow-scripts"` (origine opaque), servies par
  `absinthe-plugin://` avec une CSP sans réseau. Vérifié dans l'application sous Windows : aucune commande Tauri ne
  répond depuis le cadre, la page parente est inaccessible et la CSP de la fenêtre (`frame-src`) bloque toute
  navigation vers l'extérieur (test `the_window_lets_a_frame_go_nowhere_but_the_plugin_scheme`). Tauri injecte tout
  de même un fragment de ses scripts dans le cadre : la barrière est la CSP et la clé d'appel, pas leur absence.
  Non vérifié sous macOS ; WebRTC n'est pas couvert par la CSP.
- Catalogue : index statique signé (minisign), que l'utilisateur ajoute ; il n'y a pas d'index officiel tant que le
  dépôt et sa clé n'existent pas.
