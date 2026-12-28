# Webview pour les plugins : conception

État : **approuvé le 2026-12-28**. Les points marqués « (mon choix) » n'ont pas été discutés.

## Intention

Ouvrir aux extensions ce que les panneaux natifs ne permettent pas (afficher une page web), en commençant par un
aperçu en direct du site qu'on développe. Proprement, multiplateforme dès la conception, sans retirer à une extension
aucune des permissions qu'elle peut avoir aujourd'hui.

## Objectifs

- Un panneau de plugin peut être une page web ; son code WASM et ses permissions ne changent pas.
- Module « Webview » facultatif : un plugin qui en a besoin le déclare, l'IDE propose de l'activer.
- Windows, macOS et Linux X11.

## Hors objectifs

- Linux sous Wayland (choisi). Le module y est annoncé indisponible, avec la raison.
- Remplacer les panneaux natifs : ils restent la voie normale.
- Utiliser une webview dans l'interface de l'IDE elle-même.
- Outils de développement (inspecteur) dans la première version (mon choix).

## Échec, même si ça marche techniquement

Une page qui contourne les permissions du plugin ; une page distante qui peut parler à l'IDE ; un menu caché derrière
la page ; un clavier coincé dans la page ; de la mémoire non rendue à la fermeture.

## Approches

| | Pour | Contre |
|---|---|---|
| **A. Webview du système** (retenue) | presque rien à télécharger, mises à jour de sécurité par le système | pas de Wayland, rendu différent selon le système, superposition à traiter |
| B. Chromium rendu en image dans l'interface | identique partout, aucune superposition | 100 à 200 Mo (ordre de grandeur), ses failles à notre charge, gros travail |
| C. A sur Windows et macOS, B sur Linux | léger là où c'est possible | deux moteurs à maintenir |

Choix de l'auteur : **A**, pour la légèreté. Le contrat des plugins ne dépend pas du moteur : B reste possible plus
tard sans toucher aux plugins.

## Le module

Avec A, il n'y a pas de programme séparé à télécharger (sur macOS, une vue ne peut pas être placée dans la fenêtre par
un autre processus). Le module est donc **un interrupteur dans Réglages › Modules**, désactivé par défaut (mon choix) :

- désactivé : aucune webview n'est créée, rien n'est chargé ;
- Windows : WebView2 est présent sur Windows 11 ; s'il manque, l'activation le télécharge ;
- macOS : WebKit est fourni par le système ;
- Linux X11 : les paquets dépendent de WebKitGTK (mon choix).

Un panneau qui en a besoin, module désactivé, affiche « Ce panneau a besoin du module Webview » et un bouton
*Activer*. La fiche du plugin le signale avant l'installation.

## Contrat d'un plugin

- Manifeste : une permission `webview`, et `page = "ui/index.html"` sur un panneau. L'ancien champ `entry` reste
  ignoré : un vieux plugin ne doit pas se mettre à afficher une page.
- Messages : `post-to-panel` et `on-panel-message`, déjà là. La page a `absinthe.postMessage` et un écouteur.
- Page externe : une fonction d'API `show-url(panel, url)`. Hôtes admis : `localhost` et ceux de
  `permissions.network` ; `full` : tous (mon choix).

## Sécurité

- **Page du plugin** : servie depuis son dossier par un protocole interne. Elle n'a ni réseau ni fichiers (CSP) : tout
  passe par le code WASM, donc par les permissions déjà accordées.
- **Page externe** : aucun pont vers l'IDE, affichage seul.
- Les deux : données séparées par plugin, pas de téléchargement, pas de `file:`, les nouvelles fenêtres s'ouvrent dans
  le navigateur du système.
- Projet restreint : les pages externes ne s'affichent pas (mon choix).

## Comportement dans l'interface

- Une surcouche de l'IDE qui recouvre la page doit rester visible. Là où elle est une fenêtre native au-dessus de la
  page, rien à faire ; sinon la page est masquée le temps de la surcouche (dialogue, palette, glissement d'onglet).
- Onglet non visible : page masquée. Onglet fermé ou projet fermé : page détruite, mémoire rendue et comptée dans le
  détail de RAM.
- Clavier : les raccourcis de l'IDE (palette, changement d'onglet) doivent fonctionner quand la page a le focus.
- La page reçoit les couleurs du thème en variables CSS (mon choix).

## Premier plugin officiel : l'aperçu en direct

Un champ d'adresse, *Recharger*, *Ouvrir dans le navigateur*. Le rechargement automatique reste celui du serveur de
développement. S'il manque quelque chose à l'API pour l'écrire, la communauté le manquerait aussi.

## Documentation

Le guide (`docs/book`, en anglais) l'annonce et l'explique, **livré avec la fonction et pas avant** :

- `plugins-write.md` et `plugins-guide.md` : un panneau peut être une page HTML, CSS et JavaScript ; la permission,
  les messages avec le code WASM, ce que la page ne peut pas faire, et un exemple complet ;
- `plugins-use.md` : le module Webview, son activation, les systèmes pris en charge.

## Étapes

1. **Prototype jetable** sur les trois systèmes : page dans un panneau, menu et dialogue par-dessus, raccourcis depuis
   la page, et sous X11 la boucle GTK que WebKitGTK exige à côté de notre interface.
2. Module, permission, page de plugin.
3. Pages externes et aperçu en direct.

Si le prototype échoue sur un système (le risque est surtout X11), on en reparle avant de continuer.

## Non vérifié

- Que les menus de l'IDE passent aujourd'hui au-dessus d'une webview (lu dans le code Windows, pas essayé).
- L'équivalent sur macOS et X11.
- Les essais macOS et Linux demandent ces machines : le développement actuel est sur Windows.
