# 0008 — Agents : ACP pour tous, table en données, copie de session, types écrits à la main

- **Statut :** proposé (assistant, 2026-12-05) — à valider par l'auteur.
- **Contexte :** cahier §5 (piloter Claude Code, Codex, OpenCode depuis l'IDE, interfaces officielles, aucun
  enfermement), §9 (secrets), §12 (processus externes) ; ADR 0002 (ressources détenues par le cœur), ADR 0007 (cadrage
  JSON-RPC écrit à la main). Conception `docs/superpowers/specs/2026-12-04-phase4-agents-design.md` (validée par l'auteur
  le 2026-12-04), pré-contrôle de la phase 4 (F1, F15, F17, F32, F33).
- **Options :**
  - **A — ACP pour tous** : un client Agent Client Protocol (JSON-RPC 2.0, une ligne par message sur stdio) dans le
    cœur ; OpenCode et Gemini CLI le parlent nativement, Claude Code et Codex par les adaptateurs officiels de
    l'organisation ACP (construits sur le Claude Agent SDK et sur Codex).
  - **B — l'interface propre à chaque agent** : `claude -p --input-format stream-json` (protocole de contrôle non
    documenté comme contrat pour un autre hôte), `codex app-server`, `opencode serve` (HTTP)… : un format par agent.
  - **C — Agent SDK dans un processus Node de l'IDE** : Claude seulement, et c'est ce que fait déjà l'adaptateur.
- **Décision :** A.
  1. **ACP pour tous les agents.** Le cœur ne connaît qu'ACP (version 1), publié et versionné ; aucun type propre à
     un fournisseur. Capacités annoncées par l'IDE : ni `fs` ni `terminal` (l'agent travaille dans sa copie de session,
     §3) ; toute requête `fs/*` ou `terminal/*` reçoit « méthode non prise en charge » (-32601). Délais : `initialize`
     30 s, `session/new` et `session/load` 60 s, aucun sur `session/prompt` ni sur une permission.
  2. **Table en données** : `crates/agents/agents.toml` (lancement natif ou par module adaptateur, détection, statut de
     connexion, connexion, installation et mise à jour par système **avec leur shell**, paquet npm de référence,
     variables de clé d'API), surchargée par `<config>/agents.toml` (clés remplacées par `id`, agents personnalisés).
     Une commande qui change chez un éditeur se corrige sans toucher au code.
  3. **Copie de session** : l'agent ne travaille jamais dans la copie de travail de l'utilisateur ; chaque session a
     un worktree Git (ou une copie du dossier hors Git) et ses modifications deviennent des propositions relues
     (conception §4, Tasks 2 et 3).
  4. **Types ACP écrits à la main** pour le sous-ensemble utilisé, comme l'ADR 0007 sans `lsp-types` : analyse
     tolérante (champs inconnus gardés dans `extra`, genre inconnu ou illisible → `Other(json)`, jamais une erreur). Le
     crate officiel `agent-client-protocol` reste une option si le sous-ensemble grossit.
  5. Événements par un canal propre au crate (`SessionSink`), jamais l'`EventSink` du cœur ; `src-tauri` les regroupe
     (F1). Processus lancés par `absinthe_core::process::command` après résolution par `PATH` + `PATHEXT` (les agents
     npm sont des `.cmd` sous Windows), tenus par un Job Windows pendant toute leur vie (F15).
- **Revérification du 2026-12-05** (Task 1, Step 0 ; lecture seule, aucun agent installé, aucune connexion) :
  - Site ACP, `agentclientprotocol.com/overview/agents` : `gemini --acp`, `opencode acp`, `copilot --acp --stdio` ;
    adaptateurs `claude-agent-acp` et `codex-acp`. `agentclientprotocol.com/protocol/initialization` : version 1,
    `agentCapabilities.{loadSession, promptCapabilities.{image,audio,embeddedContext}, mcpCapabilities.{http,sse}}`,
    `authMethods`.
  - **Claude Code** : `code.claude.com/docs/en/setup` (installeurs `irm https://claude.ai/install.ps1 | iex`,
    `curl -fsSL https://claude.ai/install.sh | bash`, `winget install Anthropic.ClaudeCode`,
    `brew install --cask claude-code`, `claude update`, sortie de `claude --version` « `2.1.211 (Claude Code)` »).
    Sur cette machine : `claude --version` → `2.1.337 (Claude Code)` (2.1.335 la veille, mise à jour automatique) ;
    `claude auth status` → JSON avec `loggedIn` booléen, code 0 (connecté).
    Adaptateur : npm `@agentclientprotocol/claude-agent-acp` 0.115.0 (registre npm ; `bin` `claude-agent-acp`, Node
    ≥ 22, Claude Agent SDK 0.3.333 ; dépôt `github.com/agentclientprotocol/claude-agent-acp`, déplacé de
    `@zed-industries`). README : `CLAUDE_CODE_EXECUTABLE` désigne le `claude` de l'utilisateur (**2.1.328 ou plus
    récent**) ; `CLAUDE_AGENT_ACP_PROTOCOL` (`auto` par défaut : v1 et v2) ; `session/load` (v1), `session/resume` et
    `session/fork` (v2) ; serveurs MCP du client acceptés (transports http/sse non précisés). Les publications GitHub
    ont aussi des exécutables autonomes (sans Node, avec un `claude` embarqué) : non retenus, l'IDE pilote le `claude`
    de l'utilisateur.
  - **Codex** : `codex-acp` est désormais **un paquet npm** (`@agentclientprotocol/codex-acp` 2.13.0, `bin`
    `dist/index.js`, dépend de `@openai/codex` ^0.172.0 ; la publication GitHub v2.13.0 du 2026-12-02 n'a que deux
    fichiers, non identifiés comme binaires). README : `CODEX_PATH` remplace le Codex embarqué, `CODEX_API_KEY` /
    `OPENAI_API_KEY`, `NO_BROWSER`, MCP stdio et HTTP. **Conséquence : `codex-acp` s'installe comme `claude-agent-acp`
    (npm figé, Node livré), pas comme un binaire vérifié par SHA-256** (à reprendre en Task 5, F13). CLI :
    `learn.chatgpt.com/docs/codex/cli` (`curl -fsSL https://chatgpt.com/codex/install.sh | sh`, macOS/Linux) ;
    `codex login status` cité par la page d'authentification d'OpenAI, code 1 si non connecté selon
    `simplified.guide/codex/login-status-check` (source tierce) ; format de `codex --version` « `codex-cli X.Y.Z` »
    (`simplified.guide/codex/version-check`) ; npm `@openai/codex` 0.174.0.
  - **OpenCode** : `opencode.ai/docs/cli/acp` (`opencode acp`, ACP 1 en NDJSON, création / chargement / reprise de
    session, MCP stdio et HTTP, pas SSE ; connexion préalable par `opencode auth login`). Paquet **`@opencode/cli`**
    (version 2, 2.4.5, dépôt `anomalyco/opencode` ; `opencode-ai` 1.19.6 = version 1). Installation
    (`opencode.ai/docs`) : `curl -fsSL https://opencode.ai/v2/install | bash`, `brew install anomalyco/tap/opencode-v2`,
    `npm install -g @opencode/cli` ; « Windows package managers are not supported ». `opencode upgrade` (alias
    `update`). `opencode auth list` existe (`--format json`) mais ni code de sortie ni format ne sont documentés :
    **aucune vérification de connexion livrée** pour OpenCode.
  - **Gemini CLI** : `geminicli.com/docs/cli/acp-mode` (`gemini --acp` ; `loadSession`, `setSessionMode`) ; npm
    `@google/gemini-cli` 0.72.0. La page signale que Gemini CLI est remplacé par Antigravity CLI pour les comptes
    gratuits et Google One depuis le 2026-06-18 : l'entrée reste livrée (comptes payants, clé d'API).
  - **Non revérifié** (gardé de la conception) : `brew install --cask codex`, `brew install gemini-cli`, un installeur
    Windows de Codex (onglet illisible), les sorties réelles de `--version` de Codex, OpenCode et Gemini (formats tirés
    des sources ci-dessus, indiqués comme tels dans le test, F17), les capacités réellement annoncées par chaque agent
    dans `initialize` (à relever en Task 10 avec les agents installés dans le scratchpad), le changement de serveurs MCP
    pendant une session (aucune des pages lues n'en parle : prise d'effet à la session suivante, conception §7).
- **Conséquences :** crate `absinthe-agents` (table, détection avec délai de 10 s par commande, client ACP, trace de
  protocole `ABSINTHE_AGENT_TRACE` aux secrets masqués, faux agent `fake_acp_agent` qui rejoue une trace : tout se teste
  sans compte). Un agent ACP de plus = une entrée de table. Écarts à la conception §5 : `AgentSession` prend `&self`
  et ses méthodes sont asynchrones (une permission se répond pendant que `prompt` attend) ; `SessionEvent` a un
  `ToolCallUpdate` à part (seuls les champs changés). `Launch::Adapter` porte le paquet npm (`package`) pour trouver le
  script à lancer. La détection cherche aussi dans le préfixe npm de l'IDE (`<données>/agents/npm`, F32).
