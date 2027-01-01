// Provider wrapper generators. Each returns by recording every file it writes
// into `generated` (repo-root-relative posix paths), so install can gitignore
// them and uninstall can remove them.

import path from 'node:path';
import fs from 'node:fs';
import { writeFileRecording, copyTreeRecording, exists, log } from './core.mjs';

// ── What the short routers say, for the tools that follow no import ────────
const TITLE = 'Khora Engine — Engine Development profile';
const IDENTITY =
  'You are working ON Khora Engine — an experimental Rust game engine (SAA / CLAD). ' +
  'Precise, technical, concise Rust systems programmer. Reply in the user\'s language (FR/EN).';
const ESSENTIALS = [
  'Read `.agent/engine/SOUL.md` and `.agent/engine/RULES.md` first, then the doc SOUL names for each crate you change.',
  'Never push, open a pull request or commit a secret without explicit permission.',
  'Stop after every step of a plan, report, and wait for the owner\'s check.',
  '`cargo xtask check` passes before any report, `cargo gate` before a commit.',
];

function canon(profile, file) { return `.agent/${profile}/${file}`; }

function frontmatterDescription(content, fallback) {
  const m = content.match(/^---\n[\s\S]*?\ndescription:\s*(.+)\n[\s\S]*?\n---/);
  return (m ? m[1] : fallback).replace(/^["']|["']$/g, '').trim();
}

const GENERATED =
  '> Generated wrapper — do not edit. Single source of truth: `.agent/engine/`. Regenerate with\n' +
  '> `node .agent/engine/installer/bin/khora-ai.mjs install all`.';

// The router of a tool that follows @-imports (Claude, Gemini): the two
// always-loaded docs, and nothing said twice.
function importingRouter(ctx) {
  return `# ${TITLE}\n\n${GENERATED}\n\n@${canon(ctx.profile, 'SOUL.md')}\n@${canon(ctx.profile, 'RULES.md')}\n`;
}

// The router of a tool that does not.
function linkingRouter() {
  return `# ${TITLE}\n\n${GENERATED}\n\n${IDENTITY}\n\n${ESSENTIALS.map((r) => `- ${r}`).join('\n')}\n`;
}

// ── Claude Code ────────────────────────────────────────────────────────────
export function generateClaude(ctx, generated) {
  const root = ctx.repoRoot;
  // Router
  writeFileRecording(ctx, path.join(root, 'CLAUDE.md'), importingRouter(ctx), generated);
  // Clean stale generated entries first (retired agents/skills), preserving the
  // bootstrapped impeccable skill, then copy agents + skills verbatim.
  copyTreeRecording(ctx, path.join(ctx.profileDir, 'agents'), path.join(root, '.claude', 'agents'), generated);
  copyTreeRecording(ctx, path.join(ctx.profileDir, 'skills'), path.join(root, '.claude', 'skills'), generated);
  // settings.json with the hooks (merged idempotently).
  const settingsPath = path.join(root, '.claude', 'settings.json');
  let settings = {};
  if (exists(settingsPath)) { try { settings = JSON.parse(fs.readFileSync(settingsPath, 'utf8')); } catch {} }
  settings.hooks = mergeClaudeHooks(settings.hooks ?? {}, ctx);
  writeFileRecording(ctx, settingsPath, JSON.stringify(settings, null, 2) + '\n', generated);
  log.ok('Claude Code wrappers (CLAUDE.md, .claude/agents, .claude/skills, .claude/settings.json)');
}

/**
 * Merges this profile's hooks into `hooks`, replacing those of a former install.
 *
 * A profile owns only the hooks that run its own installer's bin: installing one
 * never removes another's, nor the user's. Commands are anchored on the project
 * root, braced: under PowerShell (Windows without Git Bash) Claude Code rewrites
 * `${CLAUDE_PROJECT_DIR}` to `${env:CLAUDE_PROJECT_DIR}`, not the bare form.
 */
export function mergeClaudeHooks(hooks, ctx) {
  const folder = canon(ctx.profile, 'installer/bin/');
  const node = (bin, rest) => ({ type: 'command', command: `node "\${CLAUDE_PROJECT_DIR}/${folder}${bin}" ${rest}` });
  const written = '"$CLAUDE_TOOL_INPUT_FILE_PATH"';
  const own = {
    PostToolUse: [
      { matcher: 'Write|Edit', hooks: [node('khora-ai.mjs', `sync --if-changed ${written}`)] },
      // Exit 2 feeds the findings back to the agent (hooks/lint-file.md).
      { matcher: 'Write|Edit', hooks: [{ ...node('lint-file.mjs', written), timeout: 180 }] },
    ],
    SessionStart: [
      { hooks: [node('khora-ai.mjs', 'sweep')] },
      { matcher: 'startup|clear|compact', hooks: [{ ...node('khora-ai.mjs', 'state'), timeout: 30 }] },
    ],
    Stop: [{ hooks: [{ ...node('khora-ai.mjs', 'stop-check'), timeout: 30 }] }],
  };
  const isOwn = (hook) => typeof hook.command === 'string' && hook.command.includes(folder);
  // A user's command may sit in a group of ours: only ours leave it.
  const others = (group) => {
    const kept = (group.hooks ?? []).filter((hook) => !isOwn(hook));
    return kept.length === (group.hooks ?? []).length ? [group] : kept.length ? [{ ...group, hooks: kept }] : [];
  };
  const merged = { ...hooks };
  for (const [event, groups] of Object.entries(own)) {
    merged[event] = [...(hooks[event] ?? []).flatMap(others), ...groups];
  }
  return merged;
}

// ── Cursor ─────────────────────────────────────────────────────────────────
export function generateCursor(ctx, generated) {
  const rulesDir = path.join(ctx.repoRoot, '.cursor', 'rules');
  const index =
    `---\ndescription: Khora ${ctx.profile} — entry rule. Routes to the canonical .agent docs.\nalwaysApply: true\n---\n\n` +
    `${IDENTITY}\n\n${ESSENTIALS.map((r) => `- ${r}`).join('\n')}\n`;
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
    linkingRouter(), generated);
  // Per-domain instruction files with applyTo globs (best-effort mapping), sourced
  // from the reference/ docs. Keys are reference doc basenames.
  const globs = {
    'graphics-rendering': 'crates/khora-lanes/src/render/**,crates/khora-infra/src/graphics/**',
    'physics': 'crates/khora-infra/src/physics/**,crates/khora-lanes/src/physics/**',
    'audio': 'crates/khora-infra/src/audio/**,crates/khora-lanes/src/audio/**',
    'ecs-data': 'crates/khora-data/**',
    'persistence': 'crates/khora-data/src/scene/**,crates/khora-io/src/{scene_loads,game_saves,zones,checkpoints}/**',
    'assets': 'crates/khora-data/src/{assets,residency}/**,crates/khora-io/src/{asset,trust}/**',
    'control-gorna': 'crates/khora-control/**,crates/khora-agents/**',
    'scripting': 'crates/khora-script/**',
    'editor-ui-ux': 'crates/khora-editor/**',
    'api-ux': 'crates/khora-sdk/**',
    'build': '**/Cargo.toml,xtask/**',
  };
  const instrDir = path.join(root, '.github', 'instructions');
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
  writeFileRecording(ctx, path.join(root, 'GEMINI.md'), importingRouter(ctx), generated);
  const settings = {
    context: { fileName: ['GEMINI.md'] },
    // Gemini reads the canonical docs through the @imports in GEMINI.md.
    _khoraAi: { profile: ctx.profile, source: canon(ctx.profile, '') },
  };
  writeFileRecording(ctx, path.join(root, '.gemini', 'settings.json'), JSON.stringify(settings, null, 2) + '\n', generated);
  log.ok('Gemini CLI wrappers (GEMINI.md, .gemini/settings.json)');
}

// ── Universal AGENTS.md (cross-tool standard) ──────────────────────────────
export function generateAgentsMd(ctx, generated) {
  writeFileRecording(ctx, path.join(ctx.repoRoot, 'AGENTS.md'),
    linkingRouter(), generated);
  log.ok('AGENTS.md (universal router)');
}

export const PROVIDERS = {
  claude: generateClaude,
  cursor: generateCursor,
  copilot: generateCopilot,
  gemini: generateGemini,
};
