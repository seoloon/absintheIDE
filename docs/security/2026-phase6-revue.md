# Revue de sécurité — phase 6 (2026-12-07)

**Portée : le code ajouté en phase 6, relu par son auteur (l'assistant).** Ce n'est pas l'audit de tout le dépôt prévu
à la tâche 13 (capacités Tauri, entrées de chaque commande, HTML externe) : il reste à faire, avec un regard neuf.

## Constats corrigés
| Constat | Gravité | Correction |
|---|---|---|
| L'export des réglages laissait passer des secrets écrits en clair | élevée | `c9f45e8` |
| Un plugin dont la permission `process` était retirée déclarait toujours son serveur de langage | moyenne | `63cdfc2` |
| `fs:project:write` permettait d'écrire un hook Git ou une tâche (exécution de code) | élevée | `f4aaef7` |
| Contrôle « le paquet a changé » inopérant à l'installation | faible | `6a2168f` |
| Un en-tête `Host` choisi par le plugin visait un autre site que celui autorisé | faible | `6a2168f` |
| serde_json : RUSTSEC-2026-0649 et 0650 | moyenne | 1.0.157 (`6a2168f`) |

## État des dépendances
`cargo audit` : aucune vulnérabilité ; avertissements « non maintenu » (chrono, zbus_names, zvariant,
zvariant_derive, et un sur pin-project-lite). `pnpm audit --prod` : rien. `cargo deny` non installé, pas de `deny.toml`.

## Risques acceptés
- Pas de signature de code.
- `process` et serveurs de langage des plugins : non isolés (dit à l'utilisateur avant l'installation).
- Éditeur d'un plugin et source d'un paquet non vérifiés (pas d'index signé).
- Un fichier peut être remplacé par un lien entre le contrôle du chemin et l'écriture (il faut déjà un processus
  local pour cela).
- `fs:project:write` peut modifier du code que l'utilisateur lancera (scripts de `package.json`, `build.rs`).
- Un fichier appelé `plugin.wasm` n'est pas signé ; un dossier de développement est relu à chaque démarrage.
