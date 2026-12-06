# Jet 02 — Images des installateurs

Date : 2026-12-06 · Canvas source : https://claude.ai/artifact/NegGynQeXog335XBCf5mXq (page « Installers »)
Complète le [jet 01](../jet-01/README.md) (même identité, textes en anglais). Aperçu en situation : `preview/overview.png`.

## Fichiers

| Image | Cible | Taille | Fichier à utiliser | Réglage Tauri |
|---|---|---|---|---|
| Barre latérale (accueil, fin) | NSIS `.exe` | 164 × 314 | `bmp/nsis-sidebar.bmp` | `bundle.windows.nsis.sidebarImage` |
| En-tête (pages intérieures, désinstallation) | NSIS `.exe` | 150 × 57 | `bmp/nsis-header.bmp` | `nsis.headerImage`, `nsis.uninstallerHeaderImage` |
| Bannière (pages intérieures) | MSI (WiX) | 493 × 58 | `bmp/wix-banner.bmp` | `bundle.windows.wix.bannerPath` |
| Fond de dialogue (accueil, fin) | MSI (WiX) | 493 × 312 | `bmp/wix-dialog.bmp` | `bundle.windows.wix.dialogImagePath` |
| Fond de la fenêtre DMG | macOS | 660 × 400 | `png/dmg-background-light.png` | `bundle.macOS.dmg.background` |

- `bmp/` : BMP 24 bits sans transparence, à la taille exacte : c'est ce que NSIS et WiX lisent.
- `png/` : les mêmes images en PNG, en 1× et @2x (référence, retouches, documentation).
- `html/` : la source vectorielle de chaque image, ouvrable dans un navigateur pour lire les valeurs exactes.
- `source/` : planches du canvas et générateur (`installers.py`, avec `marks.py` pour le logo).

## Brancher dans Tauri

`tauri.bundle.json` contient le bloc à fusionner dans `src-tauri/tauri.conf.json` (chemins relatifs à `src-tauri/`). On peut aussi copier les fichiers dans `src-tauri/installer/` et adapter les chemins. Les icônes `.exe`/`.msi` (`nsis.installerIcon`, `uninstallerIcon`) viennent de `pnpm tauri icon` sur `../jet-01/assets/app-icon/app-icon-1024.png`.

## Choix à faire : fond du DMG

Deux versions : `dmg-background-light` (configurée par défaut) et `dmg-background-dark`. Le Finder écrit les noms des icônes en noir en apparence claire et en blanc en apparence sombre, et le fond ne change pas avec l'apparence : le fond clair n'est lisible qu'en apparence claire (défaut de macOS), le sombre qu'en apparence sombre. Un seul est livré.

Le DMG de Tauri prend un seul PNG. La version @2x sert si l'on veut un fond net sur écran Retina : la combiner avec la 1× dans un TIFF multi-résolution (`tiffutil -cathidpicheck dmg-background-light.png dmg-background-light@2x.png -out dmg-background.tiff`, sur macOS) et pointer `background` vers ce TIFF.

## Placement

Les positions par défaut de Tauri sont utilisées : application en (180, 170), dossier Applications en (480, 170), fenêtre 660 × 400. Le dessin du fond (zones arrondies, flèche `///`) en dépend : si ces valeurs changent, régénérer l'image.
