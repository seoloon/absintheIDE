# Design d'AbsintheIDE

Références visuelles de l'IDE et de sa marque, produites par jets successifs depuis un canvas Design. Claude Code s'en sert comme source de vérité visuelle ; le code reste la source de vérité fonctionnelle.

| Jet | Date | Contenu | Canvas |
|---|---|---|---|
| [jet-01](jet-01/README.md) | 2026-12-02 | Interface (6 écrans) et identité de marque complète | https://claude.ai/artifact/NegGynQeXog335XBCf5mXq |
| [jet-02](jet-02/README.md) | 2026-12-06 | Images des installateurs : NSIS, MSI (BMP) et fond du DMG macOS (PNG) | https://claude.ai/artifact/NegGynQeXog335XBCf5mXq |
| [jet-03](jet-03/README.md) | 2026-12-28 | Accueil : nouvel écran (remplace Welcome du jet 01), maquette manipulable | https://claude.ai/artifact/NegGynQeXog335XBCf5mXq |

## Conventions

- **Le jet le plus récent fait foi** pour un écran donné. Un nouveau jet ne modifie pas les précédents : il ajoute un dossier `jet-NN/` et une ligne au tableau ci-dessus.
- Un jet peut ne contenir que de nouvelles pages (par ex. Réglages, Débogage, SSH) : son `manifest.json` liste ses écrans, et `"replaces"` indique ceux qu'il remplace dans un jet précédent.
- Structure identique d'un jet à l'autre :

```
jet-NN/
  README.md       consignes d'implémentation, écran par écran
  manifest.json   liste lisible par machine des écrans et assets
  screens/        maquettes d'interface : .png (2×), .html (valeurs exactes), .light.* (thème clair)
  brand/          planches d'identité (.png, .html)
  assets/         logo, icônes d'app (SVG vectorisés, PNG 1024)
                  (un jet peut adapter cette structure à son contenu, ex. jet-02 : html/, png/, bmp/)
  tokens/         absinthe-theme.css (surcharge cscl-ui), tokens.json
  source/         fichiers du canvas (.dc.html, canvas.json) et générateurs
```

- Pour préparer un nouveau jet, repartir de `source/` du jet précédent (même en-tête, même barre d'activités, mêmes jetons).
