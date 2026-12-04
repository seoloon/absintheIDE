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

## Débogage (Tasks 9–10)
| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| Script Node (js-debug livré, Node livré) : F5 sur `app.js` sans configuration → `.absinthe/launch.toml` montré puis écrit, arrêt au point d'arrêt, pile, variables, F10/F11, console (sortie + évaluation), Maj+F5 | OK (Task 10) | | |
| Points d'arrêt : clic dans la marge, F9, menu (supprimer, condition), suivent la frappe (Entrée au-dessus), gardés à la réouverture du projet ; vides tant que l'adaptateur ne les a pas pris | OK (Task 10) | | |
| Fenêtre rechargée, ou seconde fenêtre du projet fermée, pendant l'arrêt → session intacte | OK (Task 10) | | |
| codelldb : « Installer » dans Réglages › Modules, puis ▶ › Déboguer de `fn main` (compilation, configuration montrée, arrêt, variables, pas à pas, sortie du programme dans la console) | OK (Task 10) | | |
| codelldb sur macOS (`.vsix` extrait : bit exécutable, `--port`) | non vérifiable (Windows) | | |
| Déboguer un test Rust (▶ › Déboguer d'un `#[test]`) | non vérifié | | |
| Configuration Rust lancée depuis la barre de titre : le binaire n'est pas recompilé avant (pas de `preLaunchTask`) — à juger | à juger | | |

## Langages, Problèmes, Sortie (Tasks 3–7)
| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| Rust (rust-analyzer livré) : soulignés + carte d'erreur, complétion, survol, signature, F12, Maj+F12 (fichiers fermés compris), F2 avec aperçu, Alt+Entrée, Maj+Alt+F | OK (Tasks 3–4) | | |
| TypeScript / TSX (vtsls) dans `ui/` : mêmes fonctions ; ESLint et Tailwind dans un `.tsx` ; Prettier au formatage | OK (Task 7) | | |
| HTML, CSS, JSON, TOML : diagnostics, complétion ; survol `.json` / `.toml` absent (schémas non configurés) | OK, survol à juger (Phase 7) | | |
| Panneaux Problèmes (pastilles) et Sortie (journal par serveur), compteurs dans l'explorateur, état des serveurs dans la barre d'état, « Redémarrer » d'un serveur en échec | OK (Task 5) | | |
| Serveur absent (hors modules livrés) : commande d'installation montrée, exécutée dans un terminal visible après accord | OK (Task 5) | | |
| Cargo : build / check / clippy dans le panneau Cargo, diagnostics `cargo`, runnables ▶ (Exécuter, Tester, Déboguer) | OK (Task 6) | | |
| « Vérifier avec Clippy » appliqué dès le démarrage de rust-analyzer (avant la Task 11 : seulement après un changement du réglage) | corrigé (Task 11), à revoir à l'usage | | |
| Réglages › Modules : versions livrées, « Mettre à jour », « Revenir à la version livrée » | OK (Task 5b) | | |
| Premier lancement sur le Mac : serveurs livrés lancés depuis le `.app` (bit exécutable, quarantaine), Node livré | non vérifiable (Windows) | | |

## Mémoire et mesures (Task 11)
| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| Barre d'état : infobulle de la mémoire détaillée (« IDE · Interface · rust-analyzer · vtsls · Terminaux… ») | OK (Task 11) | | |
| Mémoire IDE + serveurs sur ce dépôt (rust-analyzer + vtsls + Tailwind) < 2,5 Go | **KO** avec rust-analyzer (3,9 Go) ; budget redéfini par l'auteur hors rust-analyzer : **OK** (~965 Mo), voir `docs/perf/phase2-windows.md` | | |
| Mesures Mac 8 Go : `docs/perf/PROCEDURE-macos.md`, section « Phase 2 », résultats dans `docs/perf/phase2-macos.md` | — | | |
