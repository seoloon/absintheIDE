# Phase 2 — liste de vérification

Colonne **Windows (assistant)** : vérifié par l'assistant en pilotant l'app via CDP (sans souris), avec la référence de la vérification. Colonnes **souris** et **Mac** : à remplir par l'auteur (OK / KO + remarque).

## Slint (Task 8)
| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| `.slint` coloré par slint-lsp (mots-clés, types, chaînes, nombres), recoloré après une frappe | OK (Task 8) | | |
| `.slint` : diagnostic souligné (« Cannot convert string to int »), complétion des propriétés, survol | OK (Task 8) | | |
| `.slint` : F12 vers la déclaration dans le même fichier | OK (Task 8) | | |
| Rust d'un projet Slint : F12 sur un composant dans `slint! { }` ouvre le `.slint` (bonne ligne ; colonne donnée par slint-lsp, approximative) | OK (Task 8) | | |
| Rust hors de `slint! { }` : complétion de rust-analyzer seulement (aucun mot-clé Slint) | OK (Task 8) | | |
| « Aperçu Slint » (œil de la barre d'onglets, menu « … », clic droit, Ctrl+Maj+V) : fenêtre « Slint Live-Preview » de slint-lsp, mise à jour à la frappe | OK (Task 8) | | |
| Fenêtre d'aperçu : style natif de Slint (pas le design AbsintheIDE) — à juger | à juger (refonte en phase 7) | | |
| « Valider (cargo check) » : panneau Cargo, résultat et avertissements | OK (Task 8) | | |
| Rust d'un projet Slint : rust-analyzer souligne `slint! { }` (« Cannot find requested import "../ui/app.slint" », « Unknown element ») alors que `cargo check` passe (limite des macros procédurales dans rust-analyzer) — à juger | à juger | | |
| IDE tué de force (Gestionnaire des tâches) avec l'aperçu Slint ouvert : aucun serveur ni fenêtre d'aperçu ne reste | OK (fix Task 8, Windows) | | |
| Aperçu Slint sur macOS (fenêtre native, focus, fermeture avec l'IDE) | non vérifiable (Windows) | | |
| Projet Slint réel de l'auteur (plusieurs `.slint`, `slint-build` au lieu de `slint!`) | non vérifié | | |
