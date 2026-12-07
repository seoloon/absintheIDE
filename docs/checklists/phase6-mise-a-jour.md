# Mises à jour de l'IDE — vérification de bout en bout

Instance de test : identifiant `com.seoloon.absinthe.updatetest`, produit « Absinthe Test », **clé de test** (jamais la vraie),
serveur HTTP local, `plugins.updater.dangerousInsecureTransportProtocol = true` (build de test seulement).

| Vérification | Résultat |
|---|---|
| 0.1.0 installé (NSIS, par utilisateur) ; serveur local servant `stable.json` (0.1.1) ; lancé avec `ABSINTHE_UPDATE_BASE_URL` : `update_check` → « disponible 0.1.1 » | voir `docs/perf/phase6-update-windows.md` |
| `update_download` → progression puis « prête » ; `update_install(false)` avec un document modifié → liste, rien n'est fait | |
| `update_install(true)` → l'IDE se ferme, l'installateur passif tourne, 0.1.1 se relance | |
| Signature falsifiée (octet modifié dans l'installateur servi) → refus, version inchangée | |
| Serveur arrêté pendant le téléchargement → erreur, « Réessayer » possible, IDE intact | |
| Installateur tué pendant l'installation → au lancement, « La mise à jour vers X n'a pas abouti » | |
| Version servie plus ancienne ou égale → « à jour » (jamais de retour en arrière) | |
| Désinstallation de l'identifiant de test à la fin | |

## Essai du 2026-12-07 (assistant, Windows, clé et identifiant de test, serveur local)

0.6.0-test installé, mise à jour vers 0.6.1-test : signature falsifiée refusée ; paquet absent (404) → erreur, puis
nouvel essai réussi ; document non enregistré → l'installation le signale au lieu de continuer ; « Au prochain
démarrage » → installée et relancée en 0.6.1-test ; désinstallation propre. Non essayés : installateur tué pendant la
copie, serveur de langage en cours pendant la mise à jour, captures claire / sombre.
