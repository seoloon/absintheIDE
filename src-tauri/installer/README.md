# Habillage des installateurs

Les fichiers de ce dossier sont **provisoires** (icône sur fond uni) : remplacez-les par les vôtres **sous le même nom et
au même format**, sans toucher à la configuration.

| Fichier | Pour | Format |
|---|---|---|
| `header.bmp` | Windows (NSIS), bandeau en haut des pages | BMP 24 bits, **150 × 57** px |
| `sidebar.bmp` | Windows, page d'accueil et de fin | BMP 24 bits, **164 × 314** px |
| `../icons/icon.ico` | Windows, icône de l'installateur et de l'application | ICO multi-tailles |
| `dmg-background.png` | macOS, fond de la fenêtre du DMG | PNG **660 × 400** px |
| `dmg-background@2x.png` | macOS, même fond pour les écrans Retina | PNG **1320 × 800** px (voir note) |

L'icône de l'application (`src-tauri/icons/`) se régénère avec `pnpm tauri icon <image-1024.png>`.

Disposition du DMG (`tauri.conf.json`, `bundle.macOS.dmg`) : l'application à gauche (170, 200), le dossier Applications à
droite (490, 200), dans la fenêtre de 660 × 400 : laissez ces deux zones libres dans l'image, ou changez les positions.
Note : Tauri n'utilise qu'un seul fichier de fond ; si le `@2x` n'est pas pris en compte, mettre l'image 1320 × 800 dans
`dmg-background.png`, et ajuster `windowSize`/positions au double.
