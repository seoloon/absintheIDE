# Sources du jet 01

- `*.dc.html` et `canvas.json` : les fichiers du canvas Design tels que publiés. Ils se rechargent dans un canvas Design (même format), et sont la base pour un jet suivant.
- `generators/` : scripts qui ont produit ces fichiers, pour garder les mêmes gabarits d'un jet à l'autre.
  - `build.py` assemble `src/*.dc.html` avec les morceaux partagés (`helmet.txt`, `header.txt`, `rail.txt`, `footer.txt`) ; `Main.dc.html` est écrit directement.
  - `brand.py` + `marks.py` génèrent les planches de marque (`brand_helmet.txt`).
  - Les chemins absolus dans les scripts pointent vers l'espace de travail d'origine : à adapter avant usage.
