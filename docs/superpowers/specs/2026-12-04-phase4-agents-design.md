# AbsintheIDE — Conception Phase 4 (agents IA : Claude Code, Codex, OpenCode et autres)

Date : 2026-12-04 · Références : `CAHIER_DES_CHARGES.md` §3.3, §5, §9, §11, §12, §15 · ADR 0002, 0005, 0006, 0007 ·
conception Phase 3 (`2026-12-04-phase3-productivite-design.md` : Git, diff, palette, actions rapides, analyse des lignes
de commande) · maquettes `docs/design/jet-01/screens/Agents.png` (tableau de bord), `Main.png` (panneau de conversation
à droite, « Demander à Claude Code de corriger »), `Git.png` (« Changement proposé par Claude Code », « Rédiger le message
avec un agent »), `Palette.png` (groupe Agents), versions `.light` comprises.

> **Statut : rédigée par l'assistant pendant l'absence de l'auteur, à valider par l'auteur — les décisions marquées
> « choix de l'assistant » peuvent être changées.** Les autres découlent du cahier, des ADR, des règles de l'auteur ou
> d'une vérification faite le 2026-12-04 : documentation officielle de Claude Code (`code.claude.com/docs` : `claude -p`,
> `--input-format/--output-format stream-json`, `--permission-prompt-tool`, `--permission-prompts`, `--mcp-config`,
> `--strict-mcp-config`, `--resume`, `claude auth status` en JSON avec code de sortie 0/1, `claude update`, installation
> native `irm https://claude.ai/install.ps1 | iex` / `curl -fsSL https://claude.ai/install.sh | bash`, WinGet
> `Anthropic.ClaudeCode`, Homebrew `claude-code`, npm `@anthropic-ai/claude-code`) ; site du protocole ACP
> (`agentclientprotocol.com` : méthodes, liste des agents, adaptateurs `claude-agent-acp` et `codex-acp`, `gemini --acp`,
> `opencode acp`). Sur cette machine : Claude Code 2.1.335 installé (installation native), connecté au compte de l'auteur ;
> ni Codex, ni OpenCode, ni Gemini CLI ; Node 24 (Volta) ; Node 26 livré avec l'IDE (Phase 2).
>
> **Le monde des agents bouge vite** : la Task 1 commence par revérifier noms de paquets, commandes et capacités ACP de
> chaque agent. Tout ce qui est propre à un agent est une **donnée** (`agents.toml`), pas du code : une commande qui
> change se corrige sans toucher au cœur.

## 1. Objectifs, non-objectifs, anti-objectifs

**Objectifs** (cahier §5) : piloter Claude Code, OpenAI Codex, OpenCode (et Gemini CLI, et tout agent ACP déclaré par
l'utilisateur) depuis l'IDE ; détection, installation et mise à jour assistées, état de connexion ; plusieurs sessions
simultanées, sur plusieurs projets, **détenues par le cœur** (elles survivent aux fenêtres, ADR 0002) ; conversation
intégrée (Markdown, appels d'outils, plan de l'agent) ; **modifications de l'agent présentées comme des propositions**
relues dans un diff (accepter / rejeter par bloc, par fichier, tout) ; accès au projet contrôlé ; demandes de permission
visibles et non bloquantes, règles « Toujours / Demander / Jamais » ; serveurs MCP ; tableau de bord de toutes les
sessions ; « Corriger avec l'agent » sur les diagnostics (demande de l'auteur, 2026-12-03) ; points d'entrée annoncés par
les phases précédentes (onglet Agents de la palette, « Rédiger le message avec un agent » du panneau Git).

**Non-objectifs** *(choix de l'assistant)* : complétion en ligne de type Copilot (texte fantôme) ; agent ou appel de
modèle écrit par l'IDE lui-même (l'IDE ne parle à aucune API de modèle) ; sessions dans le nuage (Claude Code sur le web,
Codex Cloud), agents en arrière-plan planifiés ; orchestration de plusieurs agents entre eux ; images et pièces jointes
binaires dans la conversation ; édition assistée des fichiers de configuration des agents (`CLAUDE.md`, `AGENTS.md` : ils
s'ouvrent dans l'éditeur, c'est tout) ; agents sur une machine distante (Phase 5, par le trait `Launcher`) ; adaptateurs
« natifs » hors ACP (§2.4) ; sandbox des commandes sous Windows (§8) ; Linux.

**Anti-objectifs** (échec même si « ça marche ») : un fichier de la copie de travail de l'utilisateur modifié par un
agent sans que l'utilisateur ait accepté la modification ; une permission accordée automatiquement par une règle venue
du dépôt ; une commande composée (`a && b`, `|`, `;`, `$(…)`, redirection) autorisée par une règle ; une clé d'API ou un
jeton en clair (réglages, journaux, environnement affiché) ; une demande de permission qui bloque l'interface, disparaît
avec une fenêtre ou s'accepte par une touche tapée par mégarde ; un processus d'agent orphelin après la fermeture de
l'IDE ; une session qui tourne sans apparaître dans le tableau de bord ; un élément de maquette affiché sans fonction
réelle (cahier §15) ; un raccourci qui demande AltGr sur AZERTY ; « CoreSys » dans l'interface.

## 2. Protocole : ACP pour tous les agents (crate `absinthe-agents`)

### 2.1 Les options

| | **ACP** (retenu) | Interfaces propres à chaque agent | Agent SDK dans un processus Node de l'IDE |
|---|---|---|---|
| Claude Code | adaptateur `claude-agent-acp` (construit sur le Claude Agent SDK officiel) | `claude -p --input-format stream-json --output-format stream-json` : le protocole de contrôle (permissions par l'hôte) est celui de l'Agent SDK, **non documenté comme contrat stable** pour un autre hôte ; ou `--permission-prompt-tool` = un serveur MCP à écrire | réécrire ce que fait déjà `claude-agent-acp` |
| Codex | adaptateur `codex-acp` (organisation ACP) | `codex app-server` (JSON-RPC propre) | — |
| OpenCode, Gemini CLI, Copilot CLI, Cursor, Goose… | **natif** (`opencode acp`, `gemini --acp`, …) | HTTP (`opencode serve`), autres | — |
| Permissions, modifications, plan, MCP, reprise | dans le protocole (`session/request_permission`, contenus `diff`, `plan`, `mcpServers`, `session/load`) | un format par agent | Claude seulement |
| Nouvel agent | une ligne de table | un adaptateur à écrire | impossible |

**Décision *(choix de l'assistant)* : un seul client ACP dans le cœur ; chaque agent est une entrée de table
(`agents.toml`) qui dit comment le lancer en ACP, le détecter, l'installer, le mettre à jour et le connecter.**
ACP (JSON-RPC 2.0 sur l'entrée/sortie standard, conçu pour relier éditeurs et agents) couvre messages, pensées, appels
d'outils et leur contenu (texte, diff, terminal), plan, modes, demandes de permission, transmission de serveurs MCP et
reprise de session. C'est l'interface officiellement supportée par OpenCode, Gemini CLI et la plupart des agents récents ;
pour Claude Code et Codex, les adaptateurs ACP reposent sur leurs bibliothèques officielles (Claude Agent SDK, cœur de
Codex). Le cahier (§5) demande des interfaces officielles et aucun enfermement : le cœur ne connaît qu'ACP, publié et
versionné, et aucun type propre à un fournisseur.

### 2.2 Le client ACP

- Processus de l'agent lancé par le cœur (`absinthe_core::process::command` de la Phase 3 : `CREATE_NO_WINDOW`, Job
  Windows, `kill_on_drop`), dossier courant = **copie de session** (§4), environnement de l'utilisateur + variables de la
  session (§4.3, §8). Cadrage : une ligne JSON par message ; stderr → « Sortie › Agents ».
- **Types ACP écrits à la main pour le sous-ensemble utilisé** *(choix de l'assistant, comme l'ADR 0007 sans
  `lsp-types`)* : `initialize`, `authenticate`, `session/new`, `session/load`, `session/prompt`, `session/cancel`,
  `session/set_mode`, notifications `session/update` (morceaux de message et de pensée, `tool_call`, `tool_call_update`,
  `plan`, mode courant, commandes disponibles), requête client `session/request_permission`. Analyse **tolérante** :
  champ ou genre inconnu → conservé en JSON brut et affiché comme bloc « autre », jamais une erreur. Le crate officiel
  `agent-client-protocol` reste une option si le sous-ensemble grossit (ADR 0008, Task 1).
- Capacités annoncées par l'IDE : **ni `fs`, ni `terminal`** en Phase 4 *(choix de l'assistant)* : l'agent lit et écrit
  dans sa copie de session (§4), qui est la seule vérité ; l'IDE n'a pas à servir de fichiers. Les commandes que l'agent
  lance restent les siennes (sortie dans le bloc d'outil). Les capacités `terminal` (commandes dans un terminal visible
  du cœur) et `fs` (lecture des documents non enregistrés) sont des évolutions possibles, sans changer le modèle.
- Délais : `initialize` 30 s, `session/new` 60 s (serveurs MCP à connecter) ; aucun délai sur `session/prompt` (un tour
  peut durer des heures) ni sur une permission en attente. Processus qui meurt → session « Interrompue » (§5).

### 2.3 La table des agents (`agents.toml`)

Livrée dans le crate (`include_str!`), surchargée par `<config>/agents.toml` (agents personnalisés, chemins). Une
entrée : `id`, `name`, `badge` (`CC`, `CX`, `OC`, `GE` de la maquette), lancement ACP (`command`, `args`, ou `adapter` =
module de l'IDE + programme de l'agent à lui indiquer), détection (`version_command`, expression de version,
`auth_status_command` et son interprétation), `login_command`, installation et mise à jour par système et par méthode,
paquet npm de référence pour connaître la dernière version, variables d'environnement de clé d'API acceptées.

| Agent | Lancement ACP | Détection / connexion | Installation (commande affichée, confirmée, terminal visible) | Mise à jour |
|---|---|---|---|---|
| **Claude Code** | module `claude-agent-acp` (npm `@agentclientprotocol/claude-agent-acp`, Node livré) ; `CLAUDE_CODE_EXECUTABLE` = le `claude` de l'utilisateur (2.1.328 ou plus récent) | `claude --version` ; `claude auth status` (JSON `loggedIn`, code 0/1) ; connexion `claude auth login` | Windows `irm https://claude.ai/install.ps1 \| iex` ou `winget install Anthropic.ClaudeCode` ; macOS `curl -fsSL https://claude.ai/install.sh \| bash` ou `brew install --cask claude-code` (installeurs officiels, sans droits administrateur) | automatique (installation native) ; bouton = `claude update` |
| **Codex** | module `codex-acp` (npm `@agentclientprotocol/codex-acp`, Node livré, comme `claude-agent-acp` : plus de binaire publié) ; `CODEX_PATH` = le `codex` de l'utilisateur | `codex --version` ; `codex login status` (code 0/1) ; `codex login` | `npm install -g @openai/codex` (npm de l'utilisateur) ; sans npm : « Installer pour AbsintheIDE » avec le Node livré dans `<données>/agents/npm` ; macOS aussi `curl -fsSL https://chatgpt.com/codex/install.sh \| sh`, `brew install --cask codex` | même commande que l'installation |
| **OpenCode** | `opencode acp` | `opencode --version` ; pas de statut de connexion (`opencode auth list` sans code ni format documentés) ; `opencode auth login` | `npm install -g @opencode/cli` (version 2 ; `opencode-ai` = version 1) ; macOS `curl -fsSL https://opencode.ai/v2/install \| bash`, `brew install anomalyco/tap/opencode-v2` | `opencode upgrade` |
| **Gemini CLI** | `gemini --acp` | `gemini --version` ; connexion demandée au premier `session/new` (méthodes ACP) | `npm install -g @google/gemini-cli` ; macOS `brew install gemini-cli` | même commande |
| **Agent ACP personnalisé** | commande et arguments saisis par l'utilisateur | `--version` facultatif | — | — |

Valeurs revérifiées le 2026-12-05 (Task 1, sources dans l'ADR 0008) ; chaque ligne d'installation nomme son shell
(`powershell` ou `bash`) dans `agents.toml`. Copilot
CLI (`copilot --acp --stdio`), Cursor, Goose… : ajoutables comme agents personnalisés, sans entrée livrée *(choix de
l'assistant : le cahier nomme trois agents ; Gemini est livré parce qu'il parle ACP sans adaptateur)*.

**Modules** (onglet « Modules » des Réglages, Phase 2) : les adaptateurs `claude-agent-acp` et `codex-acp` sont des
modules **facultatifs** (`optional = true` dans `servers/manifest.toml`, pas dans l'installateur), versions figées,
installés après confirmation au premier choix de l'agent (« Claude Code se pilote par l'adaptateur ACP, ~N Mo :
installer ? ») — `npm ci` d'un `package.json` + `package-lock.json` figés (empreintes d'intégrité vérifiées par npm) avec le
Node livré dans `<données>/servers/<module>` (préflight F13 ; les deux adaptateurs sont des paquets npm depuis la
revérification du 2026-12-05). « Mettre à jour » / « Revenir à la version
livrée » comme les serveurs de langage. **Les agents eux-mêmes ne sont jamais livrés ni installés en silence** : ce sont
les outils de l'utilisateur, avec son compte (cahier §5 « installation et mise à jour assistées » = commande officielle
affichée, confirmée, exécutée dans un terminal visible du cœur, comme `gh` et Git en Phase 3).

**« À jour »** (maquette, bloc « Agents détectés ») : la dernière version est lue **à la demande** (ouverture des Réglages
› Agents, bouton « Vérifier les mises à jour ») dans le registre npm (`https://registry.npmjs.org/<paquet>/latest`,
`reqwest` déjà présent), gardée 24 h ; sans vérification, la ligne montre la version installée seule *(choix de
l'assistant : aucun accès réseau au démarrage, règle de la Phase 3)*.

### 2.4 Trait d'adaptateur

```rust
pub trait AgentAdapter: Send + Sync {          // une implémentation générique (AcpAdapter + entrée de table)
    fn spec(&self) -> &AgentSpec;
    fn detect(&self) -> BoxFuture<'_, Detection>;   // Missing | Installed { version, path } | NeedsAuth { version, login } | Broken { message }
    fn launch(&self, cwd: &Path, env: &Env) -> Result<LaunchSpec, AgentError>;
}
```
Un adaptateur natif (protocole propre à un agent) resterait possible derrière le même `AgentSession` (§5), mais aucun
n'est écrit en Phase 4 : ACP suffit pour les quatre agents livrés.

## 3. Sessions détenues par le cœur

- `SessionManager` dans le crate (testable sans fenêtre), branché dans l'état de `src-tauri` : sessions **par projet** (`WorkspaceId`), toutes
  listées par le tableau de bord quel que soit le projet ou la fenêtre (maquette : groupes ABSINTHEIDE, CORE-WEBSITE,
  SLDR ; « affichée dans la fenêtre 1 », « autre fenêtre »). Une fenêtre fermée ne touche à aucune session ; une
  permission en attente reste en attente et s'affiche dans toute fenêtre du projet (ADR 0002).
- **États** : `Démarrage → Prête → En cours → (Permission) → Prête … → Terminée | Interrompue | Erreur`. Badges de la
  maquette : PERMISSION, EN COURS, TERMINÉE, ERREUR (+ « 4 fichiers à relire » quand des propositions restent).
- **Journal** : chaque événement de session (messages fusionnés par bloc, outils, permissions et décisions, changements
  de fichiers) est ajouté à `<données>/agents/sessions/<id>.jsonl` (écritures regroupées, 50 Mio au plus par session,
  au-delà les blocs les plus anciens sont résumés en « n messages plus anciens »). Liste des sessions dans
  `<données>/agents/sessions.json`. Au redémarrage de l'IDE, les sessions réapparaissent : terminées ou interrompues,
  historique relisible, propositions encore relisibles tant que la copie de session existe.
- **Reprise** : agent qui annonce `loadSession` → « Reprendre » relance le processus et `session/load` ; sinon
  « Nouvelle session avec ce contexte » (le résumé du journal est proposé comme premier message, modifiable).
- **Arrêt à l'inactivité** *(choix de l'assistant)* : processus d'une session prête et sans permission en attente arrêté
  après 15 min **seulement si l'agent sait reprendre** ; le message suivant le relance sans que l'utilisateur ait à le
  faire. Sinon, jamais d'arrêt automatique.
- **Fermeture d'un projet / de l'IDE** avec des sessions en cours : la confirmation existante (`ConfirmClose { running }`)
  nomme les sessions ; les processus sont arrêtés (`session/cancel`, 2 s, puis arrêt du Job). Les copies de session
  restent sur disque (§4.5).
- **Mémoire (Mac 8 Go)** : chaque session = un processus d'agent (et son adaptateur) ; mémoire de l'arbre de processus
  relevée par `sysinfo` (comme les terminaux et le total de la barre d'état) et affichée par session et au total dans le
  tableau de bord. Réglage « Sessions actives au plus » (4 par défaut) : au-delà, la création demande d'arrêter une
  session prête *(choix de l'assistant)*. Le cœur garde en mémoire les 500 derniers blocs par session ; le reste se lit
  dans le journal par pages.

## 4. Les modifications de l'agent sont des propositions : la copie de session

### 4.1 Principe

**Décision *(choix de l'assistant, conforme à la maquette : « Écriture : worktree de la session », « worktree
agent/monitor-fallback »)* : l'agent ne travaille jamais dans la copie de travail de l'utilisateur.** Chaque session a sa
**copie de session** : un *worktree* Git (projet dans un dépôt) ou une copie du dossier (projet hors Git, §4.6). L'agent y
lit, y écrit, y lance ses commandes (`cargo test`, générateurs, `sed`…). Tout ce qu'il change devient une **proposition**,
appliquée à la copie de travail de l'utilisateur **seulement après acceptation**.

Pourquoi pas l'interception des écritures par le protocole (`fs/write_text_file`) : elle ne voit que les outils d'édition ;
une commande lancée par l'agent (formateur, générateur, `git apply`) écrirait en silence dans le projet. La copie de
session tient la règle de l'auteur pour **tous** les agents et toutes les écritures, sans dépendre de ce que chaque
adaptateur route par le protocole. Elle permet aussi plusieurs agents sur le même projet sans qu'ils se marchent dessus,
et rend sûr le mode « Éditions » (l'agent écrit sans demander… dans sa copie).

### 4.2 Création

1. Dossier : `<données>/agents/worktrees/<empreinte du projet>/<nom>` — **hors du projet** (ni l'explorateur, ni la
   surveillance de fichiers, ni rust-analyzer ne le voient). Nom lisible tiré du titre de la session (`monitor-fallback`).
2. Git : `git worktree add -b agent/<nom> <dossier> <HEAD>` (branche visible dans le panneau Git ; liste des worktrees de
   la Phase 3 avec la pastille de l'agent, maquette `Git.png`). HEAD détaché si le dépôt est en fusion ou en rebase.
3. **Instantané de l'état de l'utilisateur** : les fichiers modifiés et non suivis **non ignorés** (`git status`, Phase 3)
   sont copiés dans le worktree, et les documents **non enregistrés** y sont écrits avec le texte du cœur. L'agent part
   donc de ce que l'utilisateur voit, pas du dernier commit.
4. **Base** = l'état de départ de chaque fichier : `HEAD:<chemin>` (OID noté) ou la copie gardée dans
   `<données>/agents/sessions/<id>/base/` pour les fichiers de l'instantané. **Aucun commit, aucun objet signé** n'est créé
   par l'IDE (l'auteur signe ses commits ; rien ne doit ouvrir pinentry).
5. Les fichiers ignorés (`.env`, `target/`, `node_modules/`, clés) **ne sont pas copiés** : ils n'existent pas pour
   l'agent (maquette « .env, clés et secrets exclus »). Une installation de dépendances (`pnpm install`) dans la copie est
   une commande de l'agent, donc une permission. Rust : `CARGO_TARGET_DIR=<données>/agents/target/<empreinte du projet>`,
   **partagé entre les sessions du même projet** et distinct du `target/` de l'utilisateur *(choix de l'assistant : les
   dépendances ne se compilent qu'une fois, aucune attente sur le verrou de cargo de l'utilisateur)*.

Coût mesuré en Task 11 (création < 3 s pour AbsintheIDE, disque affiché dans le tableau de bord).

### 4.3 Propositions (calculées par le cœur)

Pour chaque fichier, trois textes : **base** (départ), **agent** (copie de session maintenant), **utilisateur** (document
du cœur s'il est ouvert, sinon disque). Diff ligne à ligne base→agent et base→utilisateur (`similar`, Rust pur *(choix de
l'assistant)*) :
- bloc changé par l'agent, région intacte côté utilisateur → **proposition** applicable ;
- bloc changé des deux côtés → **conflit** : jamais appliqué tel quel ; choix « Garder la mienne » / « Prendre celle de
  l'agent » (confirmation qui nomme ce qui sera remplacé) / « Comparer » ;
- texte identique des deux côtés → rien (déjà accepté, ou même correction) ;
- fichier créé / supprimé / renommé (même contenu) / binaire (octet NUL dans 8 Kio) / > 5 Mio : proposition de fichier
  entier.

Les propositions **acceptées disparaissent d'elles-mêmes** (utilisateur = agent sur ce bloc) ; les **rejetées** sont
mémorisées par (chemin, empreinte du texte de base, empreinte du texte proposé) et ne reviennent que si l'agent change
encore ce bloc. Changements surveillés dans la copie (surveillance regroupée 300 ms, comme la Phase 1) →
`CoreEvent::AgentChanges { session, files: [{ path, status, added, removed, conflicts }] }` (maquette : « MODIFICATIONS
monitor.rs +42, workspace.rs +6 −4 », « NOUVEAU »). Les blocs détaillés se calculent à l'ouverture de la relecture.

**Synchronisation avant chaque message de l'utilisateur** : un fichier que l'utilisateur a changé depuis la base et que
l'agent n'a pas touché est recopié dans la copie de session (sa base avance) ; un fichier changé des deux côtés est laissé
tel quel et signalé dans la session. L'agent travaille ainsi sur un état récent sans rien perdre.

### 4.4 Accepter, rejeter, annuler

- **Relecture** : le panneau Diff de la Phase 3 (`@codemirror/merge`) avec une source « session » : gauche = copie de
  travail (lecture seule), droite = proposition de l'agent (lecture seule) ; en-tête « Claude Code · session « Docking » »,
  `+42 −4`, navigation par bloc (`F7` / `Maj+F7`), par bloc « Accepter » / « Rejeter », par fichier, « Tout accepter » /
  « Tout rejeter ». Carte de la conversation (maquette `Main.png` : « 2 fichiers modifiés +48 −4 », mini-diff,
  Rejeter / Voir le diff / Accepter).
- **Accepter = une modification du document du cœur**, par le chemin des renommages de la Phase 2 et des remplacements
  de la Phase 3 : document ouvert dans la fenêtre qui accepte → transaction locale (annulable par `Ctrl+Z` dans cette
  fenêtre) ; ouvert ailleurs → modification du cœur (diffusée, LSP prévenu) ; fermé → ouvert, modifié, enregistré.
  Juste avant d'appliquer, la région est revérifiée dans le texte courant (une frappe entre-temps → conflit, rien
  d'écrasé). Fichier créé → créé par `Fs` ; fichier supprimé → **corbeille du système** (`Fs::remove_to_trash`).
- **Après acceptation** : le cœur retient, en mémoire, les régions acceptées par session (repositionnées par les
  modifications suivantes) → marque dans la marge de l'éditeur et légende « Changement proposé par Claude Code, session
  « Docking » » sur le bloc correspondant du diff Git (maquette `Git.png`) ; « Annuler l'acceptation » remet le texte de
  départ si la région n'a pas bougé depuis.
- **Rejeter** ne touche à rien chez l'utilisateur. Bouton « Le dire à l'agent » : ajoute au prochain message la liste des
  blocs refusés.
- **Ouvrir un fichier proposé** (onglet avec la pastille AGENT, maquette `Main.png`) : vue lecture seule de la version de
  l'agent avec ses blocs à accepter ; la modifier passe par l'acceptation.
- **Git** : rien n'est indexé ni commité par l'IDE ; les blocs acceptés sont des modifications ordinaires de la copie de
  travail (panneau Git, indexation par bloc de la Phase 3). Si l'agent fait lui-même des commits dans sa branche
  `agent/<nom>` (une commande, donc une permission), les propositions restent calculées sur les fichiers.

### 4.5 Fin de session

« Clore la session » : s'il reste des propositions, la confirmation les compte (« 4 fichiers à relire seront perdus ») ;
la copie est supprimée (`git worktree remove --force` puis `git branch -D agent/<nom>` **seulement si** la branche n'a
aucun commit au-delà de la base, sinon la branche est gardée et la confirmation le dit). Le journal reste (historique)
jusqu'à « Supprimer l'historique ». Copies de sessions closes depuis plus de 30 jours sans proposition : proposées au
nettoyage dans Réglages › Agents (jamais supprimées seules).

### 4.6 Projet hors Git

Copie du dossier (parcours `ignore` : fichiers cachés et `target`/`node_modules`/`.env*` exclus) et base gardée à côté,
limitée à **20 000 fichiers et 500 Mo** *(choix de l'assistant)* ; au-delà, la session ne démarre pas et propose
« Initialiser un dépôt Git » (commande affichée, confirmée). Pas de mode « écriture directe dans le projet » en Phase 4.

### 4.7 Écriture hors de la copie

L'agent peut viser un chemin absolu hors de sa copie : les demandes d'édition hors copie sont **refusées par défaut** (règle
« Jamais » livrée, §6) et journalisées. Une commande peut écrire n'importe où (pas de sandbox sous Windows) : pendant un
tour, tout changement de fichier du **projet** qui ne vient ni d'un document du cœur ni d'un terminal de l'utilisateur est
signalé dans la session (« Modifié hors de la copie de session pendant le tour : … »).

## 5. Interface du crate

```rust
pub trait AgentSession: Send {
    fn prompt(&mut self, content: Vec<ContentBlock>) -> BoxFuture<'_, Result<StopReason, AgentError>>;
    fn answer_permission(&mut self, req: RequestId, outcome: PermissionOutcome) -> Result<(), AgentError>;
    fn set_mode(&mut self, mode: &str) -> BoxFuture<'_, Result<(), AgentError>>;
    fn cancel(&mut self) -> Result<(), AgentError>;
}
pub enum SessionEvent {
    Message { role: Role, blocks: Vec<ContentBlock> },     // morceaux fusionnés ; pensées à part (repliées)
    ToolCall { id, title, kind: ToolKind, status, locations, content },  // kind ACP : read, edit, delete, move, search, execute, think, fetch, other
    Plan(Vec<PlanEntry>), Mode(String), Commands(Vec<AvailableCommand>),
    PermissionRequest { id, tool_call, options: Vec<PermissionOption> },
    Finished(StopReason), Exited { code: Option<i32>, stderr_tail: String }, Raw(serde_json::Value),
}
```
Tout passe par un `SessionSink` (canal) ; `src-tauri` relaie en `CoreEvent::AgentSession { session, event }` regroupés
toutes les 50 ms pour l'interface.

## 6. Permissions

- **Demande ACP `session/request_permission`** → carte dans la conversation (maquette : « Claude Code veut exécuter une
  commande », commande exacte en police fixe, dossier « Dans le worktree agent/monitor-fallback », **Refuser /
  Toujours pour ce projet / Autoriser une fois**), badge PERMISSION sur la session, pastille sur l'icône Agents de la
  barre d'activité, notification discrète dans toute fenêtre du projet. **Non bloquante** : l'interface reste utilisable,
  d'autres sessions continuent ; l'agent attend sans délai maximal. **Aucun raccourci n'autorise** *(choix de
  l'assistant)* : ni `Entrée` ni lettre ; clic ou Tab + Entrée sur le bouton (pas d'autorisation par une frappe destinée
  au champ de saisie).
- **L'IDE est l'autorité** : avant d'afficher une demande, le cœur applique les **règles de l'IDE** (maquette, bloc
  « Règles » : TOUJOURS `cargo check · cargo clippy`, DEMANDER `cargo test · pnpm *`, JAMAIS `git push · rm -rf`).
  Règle = genre d'outil (`execute`, `edit`, `delete`, `move`, `fetch`, `read` hors copie…) + motif (commande : mots
  exacts puis `*` final ; chemin : glob). « Toujours » répond `allow_once` à l'agent sans afficher la carte (ligne « autorisé
  par la règle `cargo check` » dans la conversation) ; « Jamais » répond `reject_once`. **Les décisions mémorisées
  restent chez l'IDE** : « Toujours pour ce projet » crée une règle du projet et répond `allow_once` (l'IDE n'écrit pas
  dans la configuration de l'agent).
- **Commandes composées** : une règle « Toujours » ne s'applique qu'à une commande **simple** (analyseur de lignes de
  commande de la Phase 3 : guillemets, échappements POSIX et PowerShell) ; `&&`, `||`, `;`, `|`, `` ` ``, `$(`, `>`, `<`,
  retour à la ligne → toujours demandé. Une règle « Jamais » s'applique si **une** des commandes de la ligne correspond.
- **Où vivent les règles** : réglages de l'IDE (globales) et `<données>/projects/<empreinte>/agents.toml` (par projet),
  **jamais dans le dépôt** : un dépôt cloné ne peut pas s'accorder de permissions *(choix de l'assistant, même raison que
  `languages.toml` en Phase 2 et `run.toml` en Phase 3)*. Règles livrées : Jamais `git push *`, `git reset --hard *`,
  `rm -rf *`, `Remove-Item * -Recurse *`, édition ou suppression hors de la copie de session ; aucune règle Toujours.
- **Mode de permission** (maquette : Demander / Éditions / Plan seul ; `Main.png` : « Demander avant d'écrire ») = les
  modes annoncés par l'agent (`session/set_mode` ; Claude Code : `default`, `acceptEdits`, `plan`…) avec des libellés
  français pour les identifiants connus, sinon le nom de l'agent. Par défaut « Demander ». Changer de mode : sélecteur du
  champ de saisie, `Maj+Tab` dans le champ.
- **Accès au projet** (maquette) : « Lecture : tout le dépôt » (la copie), « Écriture : worktree de la session », « .env,
  clés et secrets exclus » (§4.2) — affichage de faits, pas de cases décoratives. « Ajouter un dossier au contexte » :
  explicite (chemin transmis comme dossier supplémentaire quand l'agent le permet, sinon refusé avec explication).

## 7. Serveurs MCP

- Listes : **globale** (`<config>/mcp.toml`) et **par projet** (`.absinthe/mcp.toml`, versionnable). Entrée : nom,
  transport `stdio` (commande, arguments, variables) ou `http` (URL, en-têtes). Valeurs secrètes (jetons, clés) =
  **références au trousseau** (`{ secret = "github-token" }`), jamais en clair ; saisies dans Réglages › MCP, stockées par
  `keyring` (Gestionnaire d'identification Windows, Trousseau macOS) — `keyring` arrive donc en Phase 4 au lieu de 5.
- **Confiance** : un `.absinthe/mcp.toml` que l'IDE n'a pas écrit sur cette machine (dépôt cloné) demande une
  confirmation qui montre chaque commande, mémorisée par empreinte (même mécanisme que `run.toml`, Phase 3).
- Transmission : `session/new { mcpServers }` (variables et en-têtes résolus à ce moment, seulement pour le processus).
  Bascule par session (maquette : interrupteurs tauri-docs / github / postgres-local, « Ajouter un serveur ») : une bascule
  prend effet à la session suivante ou après « Redémarrer la session » si l'agent ne sait pas changer à chaud
  *(à vérifier en Task 1)*.
- Configurations des agents (`.mcp.json`, `~/.claude.json`, `~/.codex/config.toml`, `opencode.json`) : l'agent les lit
  lui-même ; l'IDE n'importe rien en silence. « Importer depuis Claude Code / Codex / OpenCode » propose une liste à
  cocher, secrets déplacés vers le trousseau.

## 8. Sécurité

- **Injection de consignes par le contenu du dépôt** (README, commentaires, sorties de compilateur, pages web lues par
  l'agent) : on ne peut pas l'empêcher ; on en limite l'effet. (1) Écritures confinées à la copie de session, rien
  n'atteint le projet sans relecture (§4). (2) Commandes : règles de l'IDE, jamais d'autorisation automatique d'une
  commande composée, `git push` et suppressions massives refusés par défaut. (3) Secrets ignorés absents de la copie.
  (4) Aucune règle ni serveur MCP venu du dépôt sans confirmation.
- **Configuration d'agent fournie par le dépôt** : la documentation de Claude Code indique qu'en mode programmatique les
  hooks de `.claude/settings.json` et les serveurs de `.mcp.json` du projet s'exécutent **sans boîte de confiance**. Avant
  la première session d'un agent dans un projet, le cœur cherche les fichiers de configuration d'agent du dépôt
  (`.claude/settings*.json` avec `hooks`, `.mcp.json`, `.codex/`, `opencode.json`, `.gemini/settings.json`) ; s'il y en a,
  une carte « Ce projet configure l'agent » les liste (commandes des hooks et serveurs en clair) et demande
  « Faire confiance et démarrer » / « Annuler » ; confiance mémorisée par empreinte de ces fichiers, redemandée s'ils
  changent *(choix de l'assistant)*.
- **Clés d'API** : facultatives (la connexion propre à chaque agent suffit) ; saisies dans Réglages › Agents, stockées
  dans le trousseau, injectées seulement dans l'environnement du processus de l'agent (`ANTHROPIC_API_KEY`,
  `OPENAI_API_KEY`, `GEMINI_API_KEY`…) ; jamais dans un fichier de réglages, jamais journalisées (le journal de session
  n'enregistre pas l'environnement ; la trace de protocole de débogage, `ABSINTHE_AGENT_TRACE`, masque les valeurs des
  variables et des en-têtes MCP).
- **Réseau** : l'IDE ne relaie rien ; chaque agent parle à son fournisseur. Les outils `fetch` de l'agent passent par les
  permissions. L'IDE lui-même n'accède au réseau que pour : vérifier les versions (à la demande), installer un module
  (confirmé).
- **Processus** : Job Windows / groupe de processus, arrêt garanti à la fermeture ; aucune sandbox des commandes sous
  Windows (Claude Code n'en propose pas en natif) — dit clairement dans Réglages › Agents ; la barrière est la permission.
- **Projet** : la confiance accordée à un projet et les règles sont dans `<données>`, pas dans le dépôt.

## 9. Flux cœur ↔ interface

| Domaine | Commandes Tauri (toutes `async`) | Événements cœur |
|---|---|---|
| Agents | `agents_detect`, `agents_check_updates`, `agent_install(id, method)`, `agent_login(id)` (terminal visible), `agent_command_line(id, action) -> String` | `AgentsDetected` |
| Sessions | `session_new(workspace, agent, title?, mode?)`, `session_prompt(id, blocks)`, `session_cancel`, `session_set_mode`, `session_answer(id, request, option)`, `session_close(id, keep_branch)`, `session_resume`, `session_history(id, before, limit)`, `sessions_list` | `AgentSession { session, event }`, `AgentSessionState`, `AgentChanges` |
| Relecture | `proposals_file(session, path) -> { base, agent, user, hunks }`, `proposals_apply(session, window, selection)`, `proposals_reject(session, selection)`, `proposals_undo(session, window, id)` | `AgentChanges`, `DocChanged` |
| Permissions, MCP | `agent_rules_get/set(scope)`, `project_agent_trust(workspace) -> Trust`, `mcp_list`, `mcp_save(scope, server)`, `mcp_import(agent)`, `secret_set(name)`, `secret_delete(name)` | `SettingsChanged` |

## 10. Interface (règles de l'auteur, maquettes jet-01)

- **Tableau de bord Agents** (`Agents.png`, disposition « Agents » ajoutée aux dispositions enregistrées) :
  - gauche « SESSIONS » + « Nouvelle » ; filtres **Toutes n · En attente n · Actives n** (En attente = permission ou
    propositions à relire) ; groupes par projet ; ligne = badge d'agent (CC, CX, OC, GE), titre, sous-titre (agent ·
    tâche en cours, « 3/5 étapes », « cargo test en attente », « 4 fichiers à relire », « build échoué »), badge d'état ;
    en bas « AGENTS DÉTECTÉS » (✓ à jour, ⚠ « Mettre à jour », absent → « Installer ») ;
  - centre : en-tête (titre, « Claude Code · AbsintheIDE · worktree agent/… · affichée dans la fenêtre 1 », **Détacher**,
    **Arrêter**), conversation, colonne **PLAN n/m** (entrées cochées / en cours / à faire) et **MODIFICATIONS** (fichiers,
    `+/−`, « Relire le diff ») ; champ « Répondre à Claude Code… », « @ contexte », envoyer ;
  - droite « RÉGLAGES DE LA SESSION » : Mode de permission, Accès au projet, Règles, Serveurs MCP (interrupteurs,
    « Ajouter un serveur »).
- **Panneau Conversation compact** (`Main.png`, à droite) : onglets par session du projet (point d'état), « + »,
  détacher ; ligne « worktree · agent/… · 12 min » ; carte des modifications ; carte de permission ; puces de contexte
  (fichier courant, « Sélection L25–30 », « MCP · 2 ») ; « Demander à Claude Code… » ; mode « Demander avant d'écrire ».
  Panneaux détachables et déplaçables sur un autre écran comme les autres (cahier §3.3).
- **Conversation** : liste virtualisée (même technique que l'historique Git de la Phase 3), Markdown par `MarkdownText` de
  cscl-ui (HTML assaini comme en Phase 2), blocs d'outils repliables (✓ « Lecture `layout.rs` … », « MCP · tauri-docs »,
  « Création `monitor.rs` +42 », « Modification `workspace.rs` +6 −4 »), pensées repliées, sortie de commande en police
  fixe tronquée (« Afficher tout »). `@` dans le champ : fichiers du projet (index de la palette, Phase 3), symboles,
  « sélection », « problèmes du fichier » ; glisser un fichier de l'explorateur. Les commandes `/` annoncées par l'agent
  sont proposées.
- **Entrées visibles et raccourcis** (`BINDINGS` source unique, infobulles, Réglages, menus contextuels cscl-ui avec
  raccourcis en touches) *(choix de l'assistant, sûrs sur AZERTY)* :

| Action | Entrées | Raccourci |
|---|---|---|
| Tableau de bord Agents | barre d'activité (icône + pastille), palette | `Ctrl+Maj+A` |
| Demander à l'agent / envoyer la sélection | menu de l'éditeur, palette, panneau | `Ctrl+Maj+K` |
| Corriger avec l'agent | carte d'erreur, Problèmes (ligne, fichier), `Alt+Entrée`, menus | `Alt+Maj+Entrée` |
| Nouvelle session | « Nouvelle », « + », palette (`# `) | — |
| Envoyer / nouvelle ligne | champ de saisie | `Entrée` / `Maj+Entrée` |
| Changer de mode de permission | sélecteur du champ | `Maj+Tab` (champ) |
| Arrêter le tour | « Arrêter » | `Ctrl+F2` (portée session, comme « Arrêter » de la Phase 3) |
| Accepter / rejeter le bloc | relecture, carte, marge | `Alt+Maj+A` / `Alt+Maj+R` (portée relecture) |
| Bloc suivant / précédent | relecture | `F7` / `Maj+F7` (Phase 3) |
| Autoriser / refuser une permission | carte | **aucun** (§6) |

- **« Corriger avec l'agent »** (demande de l'auteur) : sur un diagnostic (carte d'erreur de l'éditeur — libellé de la
  maquette « Demander à Claude Code de corriger », avec le nom de l'agent par défaut —, ligne du panneau Problèmes, liste
  `Alt+Entrée`, menus contextuels de la Phase 2 Task 5c) et « Corriger tous les problèmes du fichier » (ligne de fichier
  de Problèmes, menu de l'onglet). Message envoyé : consigne courte en français (« Corrige ces problèmes… ») + le texte
  **`diagnosticText`** (format unique de la Phase 2, `ui/src/lsp/diagnosticText.ts`) + pour chaque problème
  **±10 lignes de code** numérotées *(choix de l'assistant)*, marquées comme données (bloc de code). Cible : la session
  active du projet si elle est prête, sinon une nouvelle avec l'agent par défaut (réglage) ; `Maj` en cliquant = choisir
  l'agent. Les corrections reviennent en propositions (§4).
- **Points d'entrée des autres phases** : palette, onglet **Agents** et préfixe `#` (sessions, « Nouvelle session
  <agent> », « Demander à <agent> : <texte> ») ; panneau Git « Rédiger le message avec un agent » (envoie le diff indexé
  à une session ; le dernier message de l'agent porte « Utiliser comme message du commit ») ; pastille AGENT sur l'onglet
  d'un fichier proposé ; légende des blocs acceptés dans le diff Git.
- Français ; jamais « CoreSys » ; fidélité `Agents.png`, `Main.png` (colonne droite), `Git.png` (légende), `Palette.png`
  (groupe Agents), clair et sombre, méthode de `HANDOFF.md` (captures 1440×900 comparées).

## 11. Budgets *(proposés par l'assistant, mesurés en fin de phase)*

| Mesure | Budget |
|---|---|
| Mémoire ajoutée par l'IDE par session (hors processus de l'agent) | < 15 Mo |
| Conversation de 2 000 blocs (gros diffs compris) : défilement / mémoire de la vue | 60 i/s / < 60 Mo |
| Fragment de message reçu → affiché | < 50 ms (regroupement 50 ms) |
| Demande de permission → carte affichée (fenêtre au premier plan) | < 100 ms |
| Création de la copie de session (AbsintheIDE, instantané compris) | < 3 s |
| Propositions d'une session de 200 fichiers changés : liste / diff d'un fichier de 10 000 lignes | < 300 ms / < 100 ms |
| Accepter un bloc → document mis à jour dans toutes les fenêtres | < 50 ms |
| Démarrage de l'IDE avec 10 sessions enregistrées | + < 30 ms (aucun processus lancé) |

Mémoire des processus d'agents : relevée et publiée (1 puis 3 sessions sur le Mac 8 Go), pas de budget : elle dépend de
l'agent.

## 12. Ce qui est vérifiable sur cette machine (Windows, sans les comptes de l'auteur)

- **Faux agent ACP** (`fake_acp_agent`, binaire de test du crate) qui rejoue un **scénario NDJSON** : réponses aux
  requêtes, notifications (messages, outils avec diff, plan, modes), demandes de permission avec la décision attendue,
  écritures de fichiers et commandes dans sa copie, attente infinie, sortie avec un code, `auth_required`. Le format du
  scénario est celui de la **trace de protocole** (`ABSINTHE_AGENT_TRACE=<fichier>` écrit les lignes dans les deux sens,
  valeurs secrètes masquées) : une vraie session enregistrée par l'auteur devient un scénario rejouable sans compte.
- Tout le reste se teste avec le faux agent : sessions, journal, reprise, permissions et règles, copies de session Git et
  hors Git (dépôts temporaires, `-c commit.gpgsign=false` dans les tests seulement), propositions, conflits, acceptation
  dans les documents, fermeture de fenêtre, plantage, inactivité, MCP transmis (vérifié dans `session/new` reçu).
- **Agents réels, sans compte** : Codex, OpenCode et Gemini CLI installés dans un préfixe npm du scratchpad, avec un
  dossier personnel temporaire (`HOME`/`USERPROFILE`, `CODEX_HOME`) → détection « installé, non connecté », poignée de main
  ACP (`initialize`, `session/new` jusqu'à `auth_required`) ; adaptateurs `claude-agent-acp` / `codex-acp` installés
  comme modules dans un dossier de données de test. Tests `#[ignore]` lancés par variable d'environnement.
- **Claude Code de l'auteur** (installé, connecté) : seulement `claude --version` et `claude auth status` (lecture seule) ;
  **aucune session réelle, aucun jeton dépensé** par les vérifications automatiques. Une session complète par agent avec
  un vrai compte → `docs/checklists/phase4.md` (auteur), qui enregistre aussi des traces pour les tests.
- macOS (Trousseau, installeurs, `brew`, Mac 8 Go) → liste de vérification de l'auteur.
