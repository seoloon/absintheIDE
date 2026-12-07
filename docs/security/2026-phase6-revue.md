# Revue de sécurité — phase 6 (2026-12-07)

**Portée : le code ajouté en phase 6, relu par son auteur (l'assistant).** Une relecture d'ensemble par un agent neuf est faite en fin de phase (voir plus bas).

## Constats corrigés
| Constat | Gravité | Correction |
|---|---|---|
| L'export des réglages laissait passer des secrets écrits en clair | élevée | `c9f45e8` |
| Un plugin dont la permission `process` était retirée déclarait toujours son serveur de langage | moyenne | `63cdfc2` |
| `fs:project:write` permettait d'écrire un hook Git ou une tâche (exécution de code) | élevée | `f4aaef7` |
| Contrôle « le paquet a changé » inopérant à l'installation | faible | `6a2168f` |
| Un en-tête `Host` choisi par le plugin visait un autre site que celui autorisé | faible | `6a2168f` |
| Un panneau de plugin pouvait demander n'importe quel raccourci (exécuter, déboguer, terminal) | moyenne | navigation seulement (`0940698`) |
| serde_json : RUSTSEC-2026-0649 et 0650 | moyenne | 1.0.157 (`6a2168f`) |

## Panneaux de plugins (essayé dans l'application, Windows)
Depuis le cadre : aucune commande Tauri ne répond (fichier de raccourcis inchangé), pas de réseau, page parente et
stockage inaccessibles, navigation vers l'extérieur bloquée par la CSP de la fenêtre. Tauri injecte tout de même un
fragment de ses scripts dans le cadre : la barrière est la CSP et la clé d'appel.

## État des dépendances
`cargo deny check` (`deny.toml`) : avis, licences et sources acceptés. `pnpm audit --prod` : rien. Les deux sont en CI.

## Risques acceptés
- Pas de signature de code.
- `process` et serveurs de langage des plugins : non isolés (dit à l'utilisateur avant l'installation).
- Éditeur d'un plugin non vérifié ; seule une source par index signé est authentifiée.
- WebRTC n'est pas couvert par la CSP d'un panneau.
- Un fichier peut être remplacé par un lien entre le contrôle du chemin et l'écriture (il faut déjà un processus
  local pour cela).
- `fs:project:write` peut modifier du code que l'utilisateur lancera (scripts de `package.json`, `build.rs`).
- Un dossier de développement est relu à chaque démarrage.
