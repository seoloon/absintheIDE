# 0011 — Distribution : installateurs, updater, canaux, clés

Statut : accepté (2026-12-07)

## Décision
Builds de publication sur les machines de l'auteur (jamais GitHub Actions) ; installateur NSIS par utilisateur ;
mises à jour signées (format et signatures de l'updater de Tauri, lus par notre propre code depuis l'ADR 0012 ; version signée exigée) ; canaux `stable.json` / `beta.json` dans la
publication GitHub permanente `updates`. La clé privée ne quitte pas les machines de build.

## Conséquences
- Pas de signature de code : SmartScreen et Gatekeeper avertissent.
- Perdre la clé empêche toute mise à jour des installations existantes : la sauvegarder hors ligne.
- Procédure : `docs/release.md`.
