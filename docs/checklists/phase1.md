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
| Déplacer et redimensionner une fenêtre pendant que la disposition s'enregistre → aucun gel (200 déplacements, le cœur répond en 5 ms) | OK (revue finale) | | |
| Infobulles : une seule par contrôle (pas d'infobulle native en double), à droite pour la barre d'activité, dessous pour la barre de titre, dessus pour la barre d'état, jamais coupées au bord (fenêtre 760 × 520) | OK (revue finale) | | |

## Projets
| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| Ouvrir un dossier depuis l'accueil ; projets récents filtrables | OK (Task 6) | | |
| Ouvrir un 2ᵉ projet : choix « Dans cette fenêtre » / « Nouvelle fenêtre » | OK (Task 6) | | |
| Relancer l'app avec un chemin pendant qu'elle tourne → ouvert dans l'instance existante | OK (Task 6) | | |
| Arborescence : créer, renommer, mettre à la corbeille (avec confirmation) | OK (Task 6) | | |
| Explorateur : bouton « Nouveau dossier » → demande le nom | OK (revue finale) | | |
| Arborescence au clavier : ↑/↓, Début/Fin, →/← (ouvrir, replier, parent), Entrée, F2 (renommer, le focus reste sur la ligne), Suppr (confirmation), Maj+F10 / touche Menu (menu contextuel) | OK (revue finale) | | |
| Renommer ou supprimer la racine du projet, ou un fichier ouvert → refusé avec un message | OK (revue finale) | | |
| Accueil : « Ouvrir un dossier » suit le choix « Cette fenêtre / Nouvelle fenêtre » | OK (revue finale) | | |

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
| `Ctrl+S` juste après une frappe → tout le texte tapé est enregistré, document propre | OK (revue finale) | | |
| Enregistrer pendant un conflit, ou après une modification externe non vue par la surveillance → refusé, bandeau de conflit, rien d'écrasé | OK (revue finale) | | |
| Rechargement après modification externe : seule la partie changée est remplacée (curseur conservé ailleurs) | OK (revue finale) | | |
| Menu « … » d'un groupe d'éditeurs : Enregistrer, Rechercher / remplacer, Diviser vers le bas | OK (revue finale) | | |

## Fermeture et quitter
| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| Fermer une fenêtre qui a une sœur du même projet → ses panneaux passent dans la sœur | OK (Task 6) | | |
| Fermer la dernière fenêtre d'un projet avec un document modifié ou un processus en cours → confirmation | OK (Task 9) | | |
| Menu du projet › « Fermer le projet » avec un document modifié → « Fermer le projet quand même ? » ; bouton de fermeture de la dernière fenêtre → même question ; Annuler → rien ne se ferme | OK (revue finale) | | |
| Dernière fenêtre fermée : Windows quitte ; macOS reste actif, clic sur l'icône du Dock → accueil | Windows OK | | |
| macOS : `Cmd+Q` (menu Absinthe › « Quitter Absinthe », élément ordinaire et non plus `terminate:`) avec un document modifié ou un `ping` en cours dans un terminal → la dernière fenêtre de projet active passe au premier plan et demande « Quitter Absinthe quand même ? » ; Annuler → rien ne se ferme ; confirmer → l'app quitte et les dispositions sont enregistrées (relancer : fenêtres restaurées). Sans rien à perdre → quitte tout de suite | — | — | **à vérifier en priorité** |
| macOS : menus Édition (annuler, couper, copier, coller, tout sélectionner), Présentation (plein écran), Fenêtre (réduire, zoom), À propos / Masquer / Masquer les autres / Tout afficher ; `Cmd+W` ferme l'onglet actif (plus la fenêtre) | — | — | à vérifier |

## Terminal
| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| Terminal ouvert dans le dossier du projet ; plusieurs terminaux | OK (Task 9) | | |
| `ping` qui continue après déplacement du terminal vers une autre fenêtre | OK (Task 9) | | |
| 50 Mo affichés sans gel > 100 ms, dernière ligne présente | OK (Task 9, gel max 25 ms) | | |
| Fermer un terminal où une commande tourne (`ping -n 60`) : croix ou `Ctrl+W` hors du terminal → « Fermer le terminal « powershell » ? » ; Annuler → il continue | OK (revue finale) | | |
| Dans le terminal, `Ctrl+W/S/F/O` vont au shell ; `Ctrl+Tab`, `Ctrl+Maj+Tab` et `Ctrl+²` restent à l'IDE | OK (revue finale) | | |
| Barre d'activité : bouton « Nouveau terminal » → un terminal s'ouvre | OK (revue finale) | | |

## Raccourcis (clavier AZERTY, Windows)
| Raccourci | Accueil | Fenêtre (focus hors éditeur) | Arborescence | Éditeur | Terminal |
|---|---|---|---|---|---|
| `Ctrl+S` enregistrer | — | éditeur actif | éditeur actif | OK (CRLF conservé) | au shell |
| `Ctrl+F` rechercher / remplacer | — | éditeur actif | éditeur actif | OK | au shell |
| `Ctrl+W` fermer l'onglet | — | OK (confirmation si besoin) | OK | OK | au shell |
| `Ctrl+Tab` / `Ctrl+Maj+Tab` | — | OK | OK | OK | OK |
| `Ctrl+²` nouveau terminal (touche physique sous Échap ; `Ctrl+Alt+7` ne fait rien) | — | OK | OK | OK | OK |
| `Ctrl+Maj+N` nouvelle fenêtre | OK | OK | OK | OK | au shell |
| `Ctrl+O` ouvrir un dossier | OK | OK | OK | OK | au shell |
| `Ctrl+,` réglages | OK (fenêtre modale) | OK | OK | OK | au shell |
| `Ctrl+Maj+V` aperçu Markdown | — | OK | OK | OK | au shell |

Colonne Windows (assistant), vérifiée via CDP le 2026-12-02. Touches du navigateur WebView2 désactivées (`F5`, `Ctrl+R`, `Ctrl+P`, barre de recherche) : elles rechargeaient ou imprimaient l'interface là où la page ne prend pas la touche. Les touches d'édition (copier, coller…) restent.

| Vérification | Windows (assistant) | Windows souris | Mac |
|---|---|---|---|
| Réglages › « Raccourcis clavier » : liste en lecture seule, libellés du système (`Ctrl+Maj+N` / `⇧⌘N`) | OK (revue finale) | | |
| Infobulles des boutons (nouvelle fenêtre, nouveau terminal, aperçu) avec leur raccourci | OK (revue finale) | | |

## Reste connu
- « Fermer tous les onglets » sur un groupe qui a deux onglets du même document modifié : les deux fermetures se croisent et la confirmation peut ne pas apparaître pour le second (m9).
- Mémoire dans la barre d'état : interrogée toutes les 3 s dans chaque fenêtre (un parcours de la table des processus à chaque fois) et chiffre différent de celui du script de mesure, qui ne compte pas les mêmes processus (m14).
- Fins de ligne mélangées (CRLF et LF dans le même fichier) : l'enregistrement écrit tout en CRLF dès que le fichier en contenait une seule à l'ouverture (m15).
- macOS : Dock › Quitter et la fermeture de session passent encore par `terminate:` et quittent sans demander de confirmation ; seul `Cmd+Q` / Absinthe › Quitter demande.

Mesures : `docs/perf/phase1-windows.md`, `docs/perf/phase1-macos.md`.
