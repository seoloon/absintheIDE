# Phase 1 — liste de vérification

Colonne **Windows (assistant)** : vérifié par l'assistant en pilotant l'app via CDP (sans souris), avec la référence de la vérification. Colonnes **souris** et **Mac** : à remplir par l'auteur (OK / KO + remarque).

## Docking
| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| Déplacer un onglet dans la fenêtre, diviser à droite / en bas, regrouper en onglets | OK (Task 6, design) | | |
| Redimensionner ; à l'agrandissement de la fenêtre, l'explorateur et le terminal gardent leur taille | OK (passe de fidélité) | | |
| Glisser un onglet vers une autre fenêtre (aperçu de dépôt, dépôt au bon endroit) | non vérifiable sans souris | | |
| Glisser un onglet sur le bureau → nouvelle fenêtre sous le curseur | non vérifiable sans souris | | |
| Échap pendant un glisser → rien ne change | non vérifiable sans souris | | |
| Clic droit sur un onglet → « Envoyer vers la fenêtre… » ne liste que les fenêtres du même projet | OK (Task 6) | | |
| Menu du projet → « Réinitialiser la disposition » : arborescence à gauche (256 px), éditeurs, terminal en bas ; le terminal continue de tourner | OK (2026-12-02, panneaux conservés dans le cœur) | | |
| Disposition restaurée à la réouverture du projet (fenêtres et panneaux) | OK (Task 6) | | |

## Fenêtres, écrans, responsive
| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| Taille minimale 720 × 480 sur toutes les fenêtres | configuré (non mesuré à la souris) | | |
| Fenêtre étroite (≈ 760 × 520) : accueil en une colonne, barre d'état allégée, groupes utilisables | OK (captures CDP) | | |
| Fenêtre posée sur le second écran, écran débranché, relance → fenêtre visible sur l'écran restant | logique testée (`geometry::clamp_*`) | | |
| Deux écrans d'échelles différentes : placement correct des nouvelles fenêtres | non vérifié | | |
| Barre de titre : boutons de fenêtre dans l'îlot en haut à droite de **chaque** fenêtre | OK (Windows) | | |

## Projets
| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| Ouvrir un dossier depuis l'accueil ; projets récents filtrables | OK (Task 6) | | |
| Ouvrir un 2ᵉ projet : choix « Dans cette fenêtre » / « Nouvelle fenêtre » | OK (Task 6) | | |
| Relancer l'app avec un chemin pendant qu'elle tourne → ouvert dans l'instance existante | OK (Task 6) | | |
| Arborescence : créer, renommer, mettre à la corbeille (avec confirmation) | OK (Task 6) | | |

## Éditeur et conflits de fichiers
| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| Même fichier dans deux fenêtres, frappes alternées → textes identiques | OK (Task 8) | | |
| Enregistrer : CRLF et BOM conservés | OK (Task 8) | | |
| Fichier modifié hors de l'IDE, document propre → rechargé | OK (Task 8) | | |
| Fichier modifié hors de l'IDE, document modifié → bandeau de conflit, rien d'écrasé | OK (Task 8) | | |
| Fichier binaire → message clair, pas d'onglet | OK (Task 8) | | |
| Revenir au texte enregistré → document propre | OK (design) | | |
| Aperçu Markdown (`Ctrl/Cmd+Maj+V`) | OK (design) | | |

## Fermeture et quitter
| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| Fermer une fenêtre qui a une sœur du même projet → ses panneaux passent dans la sœur | OK (Task 6) | | |
| Fermer la dernière fenêtre d'un projet avec un document modifié ou un processus en cours → confirmation | OK (Task 9) | | |
| Dernière fenêtre fermée : Windows quitte ; macOS reste actif, clic sur l'icône du Dock → accueil | Windows OK | | |
| macOS : `Cmd+Q` (menu Absinthe › « Quitter Absinthe », élément ordinaire et non plus `terminate:`) avec un document modifié ou un `ping` en cours dans un terminal → la dernière fenêtre de projet active passe au premier plan et demande « Quitter Absinthe quand même ? » ; Annuler → rien ne se ferme ; confirmer → l'app quitte et les dispositions sont enregistrées (relancer : fenêtres restaurées). Sans rien à perdre → quitte tout de suite | — | — | **à vérifier en priorité** |
| macOS : menus Édition (annuler, couper, copier, coller, tout sélectionner), Présentation (plein écran), Fenêtre (réduire, zoom), À propos / Masquer / Masquer les autres / Tout afficher ; `Cmd+W` ferme l'onglet actif (plus la fenêtre) | — | — | à vérifier |

## Terminal
| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| Terminal ouvert dans le dossier du projet ; plusieurs terminaux | OK (Task 9) | | |
| `ping` qui continue après déplacement du terminal vers une autre fenêtre | OK (Task 9) | | |
| 50 Mo affichés sans gel > 100 ms, dernière ligne présente | OK (Task 9, gel max 25 ms) | | |

Mesures : `docs/perf/phase1-windows.md`, `docs/perf/phase1-macos.md`.
