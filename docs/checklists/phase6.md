# Phase 6 — à vérifier par l'auteur

Essayé par l'assistant dans une instance de test (identifiants `.verify` et `.updatetest`, Windows) : panneaux de
plugins et leur isolation, coloration / extraits / menu / raccourci d'un plugin, mode restreint, Réglages › Plugins,
installateur (entrées du clic droit, choix mémorisé, désinstallation), ouverture d'un fichier en argument.

## Dans l'application (à l'œil, clair et sombre, 1440×900)
- [ ] Réglages › Plugins : les quatre exemples de `examples/plugins/`, onglet « Parcourir et mettre à jour ».
- [ ] `F1` (guide), Réglages › Exporter et importer (cases à cocher), Sortie › Absinthe.
- [ ] Installateur à la main : page « Options » (case clic droit), case « raccourci bureau » décochée à la fin.
- [ ] Explorateur : « Ouvrir avec Absinthe » (sous Windows 11 : « Afficher plus d'options »).
- [ ] `node scripts/test/plugin-panel-isolation.mjs` après toute montée de version de Tauri ou de WebView2.
- [ ] Journaux, paquet de diagnostic, bandeau après plantage, export de la console SQL.

## Publication
- [ ] Sauvegarder la clé de l'updater (gestionnaire de mots de passe + copie hors ligne).
- [ ] La publication GitHub `updates` n'existe pas encore (`docs/release.md`).
- [ ] macOS : DMG, « Ouvrir avec », panneaux de plugins, mise à jour, mesures — rien n'a été essayé.

## Non fait
- Les thèmes et langages intégrés ne sont pas reconditionnés en plugin `absinthe.builtin` (refonte sans effet visible).
- Pas d'index de plugins officiel (il faut un dépôt et une clé de l'auteur).
- MSI : produit par `scripts/release/build.mjs` pour une version sans suffixe, jamais essayé.
- Le site du guide (`.github/workflows/pages.yml`) sera publié au premier push sur `main`, après Settings › Pages › Source « GitHub Actions » ; l'application affiche les mêmes pages (F1).
