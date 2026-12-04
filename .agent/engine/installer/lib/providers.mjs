// Provider wrapper generators. Each returns by recording every file it writes
// into `generated` (repo-root-relative posix paths), so install can gitignore
// them and uninstall can remove them.

import path from 'node:path';
import fs from 'node:fs';
import { writeFileRecording, copyTreeRecording, exists, log } from './core.mjs';
import { GRAPHIFY_RULE, MCP_SERVER, mergeGraphifyHooks, which, writeMcpJson } from './graphify.mjs';

// Remove every child of `dir` except the names in `keep`. Used before a
// verbatim copy so files dropped from the canonical source (e.g. a retired
// agent) don't linger in a generated dir. `keep` protects bootstrapped content
// (the `impeccable` design skill) that lives alongside generated files.
function cleanDir(dir, { keep = [] } = {}) {
  if (!exists(dir)) return;
  for (const entry of fs.readdirSync(dir)) {
    if (keep.includes(entry)) continue;
    fs.rmSync(path.join(dir, entry), { recursive: true, force: true });
  }
}

// ── Per-profile essentials baked into the thin routers ─────────────────────
function essentials(profile) {
  if (profile === 'gamedev') {
    return {
      title: 'Khora Engine — Game Developer (SDK) profile',
      identity:
        'You are building a GAME with the Khora Engine. You use ONLY the public `khora-sdk` API; ' +
        'engine internals (khora-control, khora-agents, khora-lanes, …) are off-limits.',
      rules: [
        'Use only the `khora-sdk` public surface (`prelude`, `EngineApp`, `GameWorld`, `Vessel`, `run_winit`).',
        'Never reach into `khora-*` internal crates — if the SDK does not expose it, ask, do not work around it.',
        'Math via `khora_sdk::prelude::math` — never raw `glam`. Log via `log::*`, never `println!`.',
        'Never embed secrets/keys in a game build or commit them to git.',
        'For any UI / design decision, use `/impeccable`.',
      ],
    };
  }
  return {
    title: 'Khora Engine — Engine Development profile',
    identity:
      'You are working ON Khora Engine — an experimental Rust game engine (SAA / CLAD). ' +
      'Precise, technical, concise Rust systems programmer. Reply in the user\'s language (FR/EN).',
    rules: [
      'Math via `khora_core::math` — never raw `glam`. Log via `log::*`, never `println!`.',
      'Never `unwrap()` on fallible GPU/IO. Never `std::thread::spawn` — concurrency goes through the DCC.',
      'Never bypass the `Lane` abstraction for hot-path work; a new subsystem is a family (`register_agent!`), whose `LaneAgent` runs its lanes as layers.',
      'Shaders are `.wgsl` files composed by the `PipelineSystem` backend — never inline WGSL strings.',
      'Never push to git or create PRs without explicit permission. Never commit secrets.',
    ],
  };
}

function canon(profile, file) { return `.agent/${profile}/${file}`; }

function frontmatterDescription(content, fallback) {
  const m = content.match(/^---\n[\s\S]*?\ndescription:\s*(.+)\n[\s\S]*?\n---/);
  return (m ? m[1] : fallback).replace(/^["']|["']$/g, '').trim();
}

// Router body shared by every provider (markdown). `importLine` lets providers
// that support @-imports (Claude, Gemini) pull the canonical docs directly.
function routerMarkdown(ctx, { withImports }) {
  const e = essentials(ctx.profile);
  const p = ctx.profile;
  const imports = withImports
    ? `\n## Canonical context (imported)\n\n@${canon(p, 'SOUL.md')}\n@${canon(p, 'RULES.md')}\n@${canon(p, 'index.md')}\n`
    : '';
  return `# ${e.title}

> Generated wrapper — do not edit. Single source of truth: \`${canon(p, '')}\`. Regenerate with
> \`node ${canon(p, 'installer/bin/khora-ai.mjs')} install all\`.

${e.identity}

## Read first
- [\`${canon(p, 'SOUL.md')}\`](${canon(p, 'SOUL.md')}) — identity, global map, routing.
- [\`${canon(p, 'RULES.md')}\`](${canon(p, 'RULES.md')}) — hard constraints, boundaries, permissions.
- [\`${canon(p, 'index.md')}\`](${canon(p, 'index.md')}) — route to docs, agents, skills.
- [\`${canon(p, 'security-privacy.md')}\`](${canon(p, 'security-privacy.md')}) — no dangerous code, never push secrets.

## Hard rules
${e.rules.map((r) => `- ${r}`).join('\n')}

## Tooling
${GRAPHIFY_RULE}

Token-optimized commands via **rtk**. For any design /
UI-UX task, use **\`/impeccable\`**. For non-trivial work, follow the **RPI** loop
(\`/research-codebase\` → \`/create-plan\` → \`/implement-plan\`); dispatch read-only research subagents
for context control (see \`${canon(p, 'workflow-rpi.md')}\`). When implementing: **tests first** by the
\`test-writer\` subagent, then the code, then the \`test-breaker\` subagent tries to break it.
${imports}`;
}

// ── Claude Code ────────────────────────────────────────────────────────────
export function generateClaude(ctx, generated) {
  const root = ctx.repoRoot;
  // Router
  writeFileRecording(ctx, path.join(root, 'CLAUDE.md'), routerMarkdown(ctx, { withImports: true }), generated);
  // Clean stale generated entries first (retired agents/skills), preserving the
  // bootstrapped impeccable skill, then copy agents + skills verbatim.
  cleanDir(path.join(root, '.claude', 'agents'), { keep: ['.impeccable'] });
  cleanDir(path.join(root, '.claude', 'skills'), { keep: ['impeccable'] });
  copyTreeRecording(ctx, path.join(ctx.profileDir, 'agents'), path.join(root, '.claude', 'agents'), generated);
  copyTreeRecording(ctx, path.join(ctx.profileDir, 'skills'), path.join(root, '.claude', 'skills'), generated);
  // settings.json with the doc-change hook (merged idempotently).
  const settingsPath = path.join(root, '.claude', 'settings.json');
  let settings = {};
  if (exists(settingsPath)) { try { settings = JSON.parse(fs.readFileSync(settingsPath, 'utf8')); } catch {} }
  settings.hooks = mergeGraphifyHooks(mergeClaudeHooks(settings.hooks ?? {}, ctx));
  // The code graph, served to agents (and their subagents) as an MCP server the
  // project approves, so no prompt asks for it.
  const served = writeMcpJson(ctx, generated);
  const approved = new Set(settings.enabledMcpjsonServers ?? []);
  if (served) approved.add(MCP_SERVER); else approved.delete(MCP_SERVER);
  if (approved.size) settings.enabledMcpjsonServers = [...approved].sort();
  else delete settings.enabledMcpjsonServers;
  // Strip the legacy headroom redirect if a previous install wrote it. Headroom only
  // ever routed the `claude` CLI, never the Desktop GUI (which hard-codes its endpoint),
  // so the integration was removed; this cleans it up on the next regeneration.
  if (settings.env) {
    delete settings.env.ANTHROPIC_BASE_URL;
    if (Object.keys(settings.env).length === 0) delete settings.env;
  }
  writeFileRecording(ctx, settingsPath, JSON.stringify(settings, null, 2) + '\n', generated);
  log.ok('Claude Code wrappers (CLAUDE.md, .claude/agents, .claude/skills, .claude/settings.json, .mcp.json)');
}

export function mergeClaudeHooks(hooks, ctx) {
  const own = canon(ctx.profile, 'installer/bin/khora-ai.mjs');
  // Anchored on the project root, so a hook works whatever directory it runs from.
  // Braced: under the PowerShell hook shell (Windows without Git Bash) Claude Code
  // rewrites `${CLAUDE_PROJECT_DIR}` to `${env:CLAUDE_PROJECT_DIR}`, not the bare form.
  const bin = `"\${CLAUDE_PROJECT_DIR}/${own}"`;
  const syncCmd = `node ${bin} sync --if-changed "$CLAUDE_TOOL_INPUT_FILE_PATH"`;
  // A profile owns only the hooks that run its own installer's bin: installing
  // one profile never removes another's, nor the user's.
  const ownBin = canon(ctx.profile, 'installer/bin/');
  const owned = (c) => typeof c === 'string' && c.includes(ownBin);
  const post = (hooks.PostToolUse ?? []).filter((g) => !(g.hooks ?? []).some((h) => owned(h.command)));
  post.push({ matcher: 'Write|Edit', hooks: [{ type: 'command', command: syncCmd }] });
  // The engine's per-file convention checks on every Rust file written: exit 2
  // feeds the findings back to the agent (see .agent/engine/hooks/lint-file.md).
  if (ctx.profile === 'engine') {
    const lint = `"\${CLAUDE_PROJECT_DIR}/${canon(ctx.profile, 'installer/bin/lint-file.mjs')}"`;
    post.push({
      matcher: 'Write|Edit',
      hooks: [{ type: 'command', command: `node ${lint} "$CLAUDE_TOOL_INPUT_FILE_PATH"`, timeout: 180 }],
    });
  }
  // SessionStart: prune target/ (stale incremental caches, oversized profiles).
  const start = (hooks.SessionStart ?? []).filter((g) => !(g.hooks ?? []).some((h) => owned(h.command)));
  start.push({ hooks: [{ type: 'command', command: `node ${bin} sweep` }] });
  return { ...hooks, PostToolUse: post, SessionStart: start };
}

// ── Cursor ─────────────────────────────────────────────────────────────────
export function generateCursor(ctx, generated) {
  const rulesDir = path.join(ctx.repoRoot, '.cursor', 'rules');
  const e = essentials(ctx.profile);
  // Short always-apply index rule (kept well under the token tax).
  const index =
`---
description: Khora ${ctx.profile} — entry rule. Routes to the canonical .agent docs.
alwaysApply: true
---

${e.identity}

Hard rules:
${e.rules.map((r) => `- ${r}`).join('\n')}

Full rules in \`${canon(ctx.profile, 'RULES.md')}\`; map in \`${canon(ctx.profile, 'index.md')}\`.
${GRAPHIFY_RULE}
For design, use /impeccable.
`;
  writeFileRecording(ctx, path.join(rulesDir, '000-index.mdc'), index, generated);

  // Core docs as agent-decided rules carrying full content.
  for (const doc of ['SOUL.md', 'RULES.md', 'conventions.md', 'architecture.md', 'security-privacy.md']) {
    const src = path.join(ctx.profileDir, doc);
    if (!exists(src)) continue;
    const body = fs.readFileSync(src, 'utf8');
    const desc = `Khora ${ctx.profile} ${doc.replace('.md', '')} — load when relevant.`;
    const mdc = `---\ndescription: ${desc}\nalwaysApply: false\n---\n\n${body}`;
    writeFileRecording(ctx, path.join(rulesDir, `10-${doc.replace('.md', '')}.mdc`), mdc, generated);
  }
  // Agents + skills + domain reference as manual/agent-decided rules.
  // Clean stale rule files first so retired agents/reference docs don't linger.
  cleanDir(path.join(rulesDir, 'agents'));
  cleanDir(path.join(rulesDir, 'skills'));
  cleanDir(path.join(rulesDir, 'reference'));
  cursorMirror(ctx, path.join(ctx.profileDir, 'agents'), path.join(rulesDir, 'agents'), generated, 'agent');
  cursorMirror(ctx, path.join(ctx.profileDir, 'skills'), path.join(rulesDir, 'skills'), generated, 'skill');
  cursorMirror(ctx, path.join(ctx.profileDir, 'reference'), path.join(rulesDir, 'reference'), generated, 'reference');
  log.ok('Cursor wrappers (.cursor/rules/*.mdc)');
}

function cursorMirror(ctx, srcDir, destDir, generated, kind) {
  if (!exists(srcDir)) return;
  for (const entry of fs.readdirSync(srcDir, { withFileTypes: true })) {
    if (entry.isDirectory()) {
      // skills are folders containing SKILL.md
      const skill = path.join(srcDir, entry.name, 'SKILL.md');
      if (exists(skill)) emitCursorRule(ctx, skill, path.join(destDir, `${entry.name}.mdc`), generated, kind);
    } else if (entry.name.endsWith('.md')) {
      emitCursorRule(ctx, path.join(srcDir, entry.name), path.join(destDir, entry.name.replace('.md', '.mdc')), generated, kind);
    }
  }
}

function emitCursorRule(ctx, src, dest, generated, kind) {
  const content = fs.readFileSync(src, 'utf8');
  const desc = frontmatterDescription(content, `Khora ${ctx.profile} ${kind}`);
  const mdc = `---\ndescription: ${JSON.stringify(desc)}\nalwaysApply: false\n---\n\n${content}`;
  writeFileRecording(ctx, dest, mdc, generated);
}

// ── GitHub Copilot ─────────────────────────────────────────────────────────
export function generateCopilot(ctx, generated) {
  const root = ctx.repoRoot;
  writeFileRecording(ctx, path.join(root, '.github', 'copilot-instructions.md'),
    routerMarkdown(ctx, { withImports: false }), generated);
  // Per-domain instruction files with applyTo globs (best-effort mapping), sourced
  // from the reference/ docs. Keys are reference doc basenames.
  const globs = {
    'graphics-rendering': 'crates/khora-lanes/src/render/**,crates/khora-infra/src/graphics/**',
    'physics': 'crates/khora-infra/src/physics/**,crates/khora-lanes/src/physics/**',
    'audio': 'crates/khora-infra/src/audio/**,crates/khora-lanes/src/audio/**',
    'ecs-data': 'crates/khora-data/**',
    'control-gorna': 'crates/khora-control/**',
    'editor-ui-ux': 'crates/khora-editor/**',
    'api-ux': 'crates/khora-sdk/**',
    'gameplay': 'src/**,examples/**',
    'scene-design': 'src/**,assets/**',
  };
  const instrDir = path.join(root, '.github', 'instructions');
  cleanDir(instrDir); // drop stale per-agent instruction files
  const refDir = path.join(ctx.profileDir, 'reference');
  if (exists(refDir)) {
    for (const f of fs.readdirSync(refDir)) {
      if (!f.endsWith('.md')) continue;
      const name = f.replace('.md', '');
      const applyTo = globs[name];
      if (!applyTo) continue;
      const content = fs.readFileSync(path.join(refDir, f), 'utf8').replace(/^---[\s\S]*?---\n/, '');
      const out = `---\napplyTo: "${applyTo}"\n---\n\n${content}`;
      writeFileRecording(ctx, path.join(instrDir, `${name}.instructions.md`), out, generated);
    }
  }
  log.ok('GitHub Copilot wrappers (.github/copilot-instructions.md, .github/instructions/*)');
}

// ── Gemini CLI ─────────────────────────────────────────────────────────────
export function generateGemini(ctx, generated) {
  const root = ctx.repoRoot;
  writeFileRecording(ctx, path.join(root, 'GEMINI.md'), routerMarkdown(ctx, { withImports: true }), generated);
  const settings = {
    context: { fileName: ['GEMINI.md'] },
    // Gemini reads the canonical docs through the @imports in GEMINI.md.
    _khoraAi: { profile: ctx.profile, source: canon(ctx.profile, '') },
  };
  // The code graph, as for Claude Code.
  const mcp = which('graphify-mcp');
  if (mcp) settings.mcpServers = { [MCP_SERVER]: { command: mcp, args: ['graphify-out/graph.json'] } };
  writeFileRecording(ctx, path.join(root, '.gemini', 'settings.json'), JSON.stringify(settings, null, 2) + '\n', generated);
  log.ok('Gemini CLI wrappers (GEMINI.md, .gemini/settings.json)');
}

// ── Universal AGENTS.md (cross-tool standard) ──────────────────────────────
export function generateAgentsMd(ctx, generated) {
  writeFileRecording(ctx, path.join(ctx.repoRoot, 'AGENTS.md'),
    routerMarkdown(ctx, { withImports: false }), generated);
  log.ok('AGENTS.md (universal router)');
}

export const PROVIDERS = {
  claude: generateClaude,
  cursor: generateCursor,
  copilot: generateCopilot,
  gemini: generateGemini,
};
