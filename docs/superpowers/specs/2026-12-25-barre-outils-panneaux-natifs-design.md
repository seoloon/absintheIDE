# Barre d'outils réglable et panneaux d'extension natifs

Approuvé le 2026-12-25.

## Barre d'outils
- Liste à plat des icônes et des séparateurs `|`. Réglages `toolbarOrder` et `toolbarHidden`, communs aux projets.
- `Maj`+glisser réorganise ; une icône passe d'un groupe à l'autre ; un groupe vide perd son séparateur.
- Clic droit sur la barre, ou palette « Personnaliser la barre d'outils » : liste à cocher et « Ordre d'origine ».
- La barre défile (barre de défilement masquée) ; les icônes ne rétrécissent plus. « Réglages » reste fixe.

## Panneaux d'extension (API 1.8)
- `panels[]` : `icon` (nom Tabler), `title_fr`, `toolbar`, `location` (`left` ou `center` ; `left` si `toolbar`).
- `commands[].panel` : la commande ouvre ou ferme le panneau (raccourci, menu).
- À gauche : en-tête comme les panneaux natifs, avec les boutons de `view.header` (boutons et menus, 4 au plus).
- `host.set-badge(panel, n)` : pastille sur l'icône.
- `context: [entrées]` sur `div` et les lignes de `list` : menu du clic droit avec icônes et séparateurs ; événement `menu`.
- `host.clipboard-write` (permission `clipboard`), `host.reveal(path, system)` (`editor`), `host.project-root`
  (`fs:project:read`), événement `files-changed` sans nom de fichier (activation `files-changed`).

## Preuve
`examples/plugins/next-routes` reproduit le panneau Routes. Le panneau intégré reste.

## Non-objectifs
Retirer le panneau intégré, icônes SVG d'extension dans la barre.
