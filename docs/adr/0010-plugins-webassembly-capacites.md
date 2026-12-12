# 0010 — Plugins : WebAssembly et capacités

Statut : accepté (2026-12-07)

## Décision
Un plugin est un manifeste, des fichiers déclaratifs (thèmes, langages, commandes) et, au besoin, un composant
WebAssembly (`absinthe:plugin@1.0.0`) exécuté par wasmtime sans dossier, réseau ni variable d'environnement : tout
passe par les fonctions `host`, qui vérifient les permissions acceptées par l'utilisateur.

## Conséquences
- Isolation forte pour le code WASM ; **aucune** pour les programmes lancés (`process`, serveurs de langage).
- wasmtime alourdit le binaire ; le moteur n'est créé qu'à la première commande WASM.
- Un panneau est une vue décrite en JSON par le code du plugin et dessinée par l'IDE, sans page web (ADR 0012 ; avant :
  une page dans une iframe isolée). Un plugin n'affiche donc que les composants prévus.
- Catalogue : index statique signé (minisign), que l'utilisateur ajoute ; il n'y a pas d'index officiel tant que le
  dépôt et sa clé n'existent pas.
