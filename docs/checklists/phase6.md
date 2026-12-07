# Phase 6 — à vérifier par l'auteur

Rien de la phase 6 n'a été essayé dans l'application lancée.

## Dans l'application
- [ ] Réglages › Plugins : installer les trois exemples de `examples/plugins/` (dossier), clair et sombre, 1440×900.
- [ ] Thème « Night » appliqué puis retiré en désactivant le plugin.
- [ ] Palette : « Word count: current document » ; « Lua: run the current file » (projet approuvé).
- [ ] Après redémarrage : un `.lua` démarre `lua-language-server` s'il est dans le PATH.
- [ ] Journaux, paquet de diagnostic, export / import des réglages, bandeau après plantage.
- [ ] Export de la console SQL (permission `dialog:allow-save` ajoutée).

## Publication
- [ ] Sauvegarder la clé de l'updater (gestionnaire de mots de passe + copie hors ligne).
- [ ] La publication GitHub `updates` n'existe pas encore : aucune mise à jour n'est trouvable tant que
      `publish-channel` n'a pas tourné (`docs/release.md`).
- [ ] Essai complet de mise à jour : `docs/checklists/phase6-mise-a-jour.md`.
- [ ] macOS : DMG, Gatekeeper, mise à jour, mesures.

## Reporté
- Panneaux de plugins ; raccourcis, menus et extraits de plugins ; index en ligne signé et mises à jour de plugins.
- Installateur : « Ouvrir avec Absinthe » et ses options, MSI.
- Notification quand un module mis à jour est écarté ; « Au prochain démarrage ».
- Documentation livrée avec l'application (`F1`) ; `docs/book` jamais construit avec mdBook.
- Audit de sécurité complet, `cargo deny`, mesures de performance.
