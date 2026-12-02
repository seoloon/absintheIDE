# 0007 — Le cœur est le seul client LSP, multiplexé vers les fenêtres

- **Statut :** proposé (assistant, 2026-12-02, pendant l'absence de l'auteur) — à valider par l'auteur.
- **Contexte :** cahier §4 (intelligence par les language servers), §12 (mémoire, processus externes) ; ADR 0002
  (ressources détenues par le cœur), ADR 0003 (`@codemirror/lsp-client`). Plusieurs fenêtres peuvent afficher le même
  fichier ; le Mac de référence a 8 Go.
- **Options :**
  - **A — le cœur est le seul client** de chaque serveur (un processus par serveur et par racine) et multiplexe les
    messages vers un `LSPClient` de `@codemirror/lsp-client` par fenêtre.
  - **B — un client par fenêtre** : chaque fenêtre lance ou partage un serveur et lui parle directement. Deux `didOpen`
    du même fichier, mémoire doublée, serveur perdu avec la fenêtre.
  - **C — client entièrement en Rust**, l'interface n'affiche que des résultats : il faudrait réécrire complétion,
    survol, signature, diagnostics que la bibliothèque CodeMirror fournit déjà.
- **Décision :** A. Le cœur répond à `initialize` depuis le cache, renumérote les requêtes, ignore les notifications de
  synchronisation des fenêtres (il envoie lui-même `didOpen`/`didChange`/`didClose` depuis ses documents, versions =
  versions collab), diffuse les notifications, répond aux requêtes du serveur, remplace une réponse devenue périmée par
  `ContentModified`. Positions en UTF-16 (seul encodage de `@codemirror/lsp-client`). Cadrage JSON-RPC écrit à la main
  (~100 lignes testées) ; pas de `lsp-types` en Phase 2a : le multiplexeur ne fait que router du JSON.
- **Vérifié** dans le code de `@codemirror/lsp-client` 6.3.1 : `Transport` (3 méthodes sur des chaînes) et `Workspace`
  remplaçables ; une seule extension LSP par vue (d'où un « canal » qui agrège plusieurs serveurs pour un même fichier) ;
  renommage limité aux fichiers ouverts et sans `documentChanges`, pas d'actions de code : ces fonctions appliquent
  leurs modifications par le cœur.
- **Conséquences :** un seul processus par serveur quel que soit le nombre de fenêtres ; serveurs indépendants des
  fenêtres (redémarrage, arrêt à l'inactivité, journal par le cœur) ; le transport doit attendre que les frappes locales
  soient acceptées par le cœur avant d'envoyer une requête (ordre `didChange` → requête) ; lancement par un trait
  `Launcher`, qui accueillera le distant (Phase 5). Conception : `docs/superpowers/specs/2026-12-02-phase2-intelligence-design.md`.
