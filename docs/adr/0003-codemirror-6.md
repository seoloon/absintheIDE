# 0003 — CodeMirror 6 comme éditeur

- **Remplacé par l'ADR 0012 (2026-12-12).**
- **Statut d'origine :** accepté (prototype).
- **Contexte :** besoin d'un éditeur de code rapide sur gros fichiers, thémable avec cscl-ui, avec un client LSP et une synchronisation multi-vues.
- **Options :** CodeMirror 6 ; Monaco (lourd, pensé pour VS Code ; la compatibilité VS Code n'est pas un objectif) ; éditeur maison (hors de question).
- **Décision :** CodeMirror 6.
- **Conséquences :** thème entièrement en variables CSS cscl-ui (bascule clair/sombre sans code). Fichier de 100 000 lignes : latence de frappe p95 11,5 ms sous Windows. La coloration est incrémentale : après un saut lointain, le texte apparaît d'abord sans couleur pendant ~1 s. Pour la Phase 2 : `@codemirror/lsp-client` ; pour la Phase 1 : `@codemirror/collab` pour la synchronisation entre fenêtres.
