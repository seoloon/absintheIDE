# Phase 4 — Agents IA : plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.
>
> **Statut : provisoire, sans séance de conception.** Le monde des agents bouge vite : **au démarrage de la phase, revérifier les interfaces officielles de chaque agent** (CLI, SDK, protocoles) avant de figer les adaptateurs. Décisions *(choix de l'assistant)* à confirmer.

**Goal:** Piloter Claude Code, Codex, OpenCode (et d'autres) depuis l'IDE : sessions multiples indépendantes des fenêtres, conversation intégrée, relecture des modifications avec diff accepter/rejeter, permissions, serveurs MCP, suivi des tâches de plusieurs agents sur plusieurs projets.

**Architecture:** *(choix de l'assistant)* Un trait `AgentAdapter` dans le crate `absinthe-agents` ; le cœur détient les sessions (architecture A). **Protocole privilégié : Agent Client Protocol (ACP)**, protocole ouvert (JSON-RPC sur stdio) conçu pour relier éditeurs et agents. Il couvre les messages, les appels d'outils, les **demandes de permission**, les modifications de fichiers via le client, les terminaux et la transmission de serveurs MCP. Adaptateurs prévus : OpenCode (`opencode acp`), Claude Code et Codex via leurs passerelles ACP. Si une passerelle manque ou est en retard sur une fonction, un **adaptateur natif** prend le relais sur l'interface officielle de l'agent : Claude Code en mode headless (`claude -p --input-format stream-json --output-format stream-json`) ou Agent SDK, Codex en `codex app-server` (JSON-RPC), OpenCode en `opencode serve` (HTTP). Le cœur ne dépend d'aucune API propriétaire : chaque agent n'est qu'un adaptateur (cahier §5).

**Tech Stack:** ACP (schéma JSON officiel), tokio process, `@codemirror/merge`, `MarkdownText` de cscl-ui.

**Spec:** cahier §5.

## Global Constraints

- **Les modifications de fichiers proposées par un agent passent par les documents du cœur** quand le protocole le permet (`fs/write_text_file` en ACP). Elles arrivent alors comme des propositions relisibles (diff, accepter/rejeter par bloc) et ne sont pas écrites en silence. Si un agent écrit directement sur disque (mode natif), l'IDE détecte la modification via `FsChanged`, l'attribue à la session et l'affiche dans le diff de session avec la possibilité d'annuler.
- Permissions : chaque demande de l'agent (commande, écriture, réseau) s'affiche avec son contenu exact. « Toujours autoriser » est limité à la session et au type d'action ; jamais global par défaut.
- Contexte : l'agent travaille dans la racine du projet ; ajouter d'autres dossiers ou fichiers au contexte est explicite.
- Installation et mise à jour d'un agent : commande officielle affichée, exécutée après confirmation dans un terminal visible.
- Mémoire (Mac 8 Go) : chaque session est un processus ; nombre de sessions actives et mémoire affichés dans le tableau de bord des agents.

## Review Focus

1. **Agent qui modifie un fichier pendant que l'utilisateur le modifie aussi** → conflit présenté, rien d'écrasé. → test `agents::edit_on_dirty_doc_becomes_conflict` (Task 3).
2. **Processus d'agent qui meurt ou ne répond plus** → session marquée « interrompue », historique conservé, relance possible. → test `agents::crashed_process_marks_session_interrupted` (Task 1).
3. **Fenêtre fermée pendant qu'un agent attend une permission** → la demande réapparaît dans une autre fenêtre du projet, l'agent n'est pas bloqué en silence. → test `agents::pending_permission_survives_window_close` (Task 2).
4. **Agent absent, ou présent mais non authentifié** → état clair et action proposée (installer / se connecter), pas d'erreur brute. → test `agents::detect_reports_missing_and_unauthenticated` (Task 1).
5. **Très longue conversation** (milliers de messages, gros diffs) → panneau fluide (liste virtualisée), mémoire bornée. → mesure dans la Task 6.

---

### Task 1: Trait d'adaptateur et détection (crate `absinthe-agents`)

**Interfaces :**
```rust
#[async_trait] pub trait AgentAdapter: Send + Sync {
  fn id(&self) -> &'static str;                 // "claude-code", "codex", "opencode", …
  async fn detect(&self) -> Detection;          // Missing | Installed { version } | NeedsAuth { version, hint }
  fn install_command(&self) -> Option<CommandSpec>;
  fn update_command(&self) -> Option<CommandSpec>;
  async fn start(&self, opts: SessionOptions, sink: SessionSink) -> Result<Box<dyn AgentSession>>;
}
#[async_trait] pub trait AgentSession: Send {
  async fn prompt(&mut self, content: Vec<ContentBlock>) -> Result<()>;
  async fn answer_permission(&mut self, req: RequestId, decision: PermissionDecision) -> Result<()>;
  async fn cancel(&mut self) -> Result<()>;
}
pub enum SessionEvent { Message { role, blocks }, ToolCall { id, title, kind, status }, PermissionRequest { id, action, details }, FileEdit { path, diff }, Plan(Vec<PlanItem>), Finished { reason }, Error(String) }
pub struct SessionOptions { pub workspace: WorkspaceId, pub cwd: PathBuf, pub mcp_servers: Vec<McpServerConfig>, pub model: Option<String> }
```
- [ ] Adaptateur ACP générique (un seul code pour tous les agents ACP) + table de lancement par agent.
- [ ] Tests avec un **faux agent ACP** (binaire de test qui rejoue un scénario JSON) : `acp::full_turn_with_tool_call`, `acp::permission_roundtrip`, `agents::crashed_process_marks_session_interrupted`, `agents::detect_reports_missing_and_unauthenticated`.

### Task 2: Sessions dans le cœur
- [ ] `SessionManager` : sessions par projet, indépendantes des fenêtres, journal persistant (`<app_data>/sessions/<id>.jsonl`) pour relire une session terminée ; reprise si l'agent la prend en charge.
- [ ] Tests : `agents::pending_permission_survives_window_close`, `agents::session_log_roundtrip`.

### Task 3: Modifications et relecture
- [ ] Les écritures d'agent deviennent des **propositions** sur les documents du cœur ; panneau de diff de session (`@codemirror/merge`), accepter/rejeter par bloc ou par fichier, « tout accepter », annulation après acceptation.
- [ ] Tests : `agents::edit_on_dirty_doc_becomes_conflict`, `agents::reject_restores_original`, `agents::external_write_is_attributed_to_session` (mode natif).

### Task 4: Interface
- [ ] Panneau Conversation (détachable, rendu Markdown via cscl-ui, blocs d'outils repliables, plan de l'agent), sélection de l'agent et du modèle, ajout de fichiers/sélection au contexte (glisser depuis l'arborescence, `@fichier`).
- [ ] Demandes de permission (dialogue non bloquant dans le panneau + notification) ; tableau de bord « Agents » : toutes les sessions de tous les projets, état, tâche en cours, mémoire.
- [ ] Palette : commandes « Nouvelle session <agent> », « Envoyer la sélection à l'agent ».
- [ ] **« Corriger avec l'agent »** (demande de l'auteur, 2026-12-03) sur les diagnostics : ligne et fichier du panneau Problèmes, carte d'erreur de l'éditeur, menus contextuels (Phase 2 Task 5c). Envoie à une session (existante ou nouvelle, choix de l'agent) le texte `diagnosticText` (Phase 2) avec le code autour de chaque problème ; les modifications reviennent en propositions (Task 3). Aussi « Corriger tous les problèmes du fichier ».

### Task 5: MCP et configuration
- [ ] Liste des serveurs MCP (globale + par projet `.absinthe/mcp.toml`), transmis aux sessions qui le supportent. Pas d'importation automatique d'autres configurations : proposition explicite d'importer celles de l'agent.
- [ ] Écran par agent : détection, version, installation/mise à jour (commande confirmée), état d'authentification et commande de connexion.

### Task 6: Mesures et point de passage
- [ ] Mémoire avec 1 puis 3 sessions actives sur le Mac 8 Go ; fluidité d'une conversation de 2 000 messages ; `docs/checklists/phase4.md` (un scénario complet par agent).
