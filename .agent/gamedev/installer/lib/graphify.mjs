// graphify: the code knowledge graph agents query before reading source files.
// https://github.com/Graphify-Labs/graphify — PyPI package `graphifyy`.
//
// The installer sets it up whole, best-effort (a failure only warns):
// the CLI with its MCP server, the graph of the repository (`graphify-out/`,
// gitignored), a git hook block refreshing it after each commit, the Claude
// Code hooks that steer searches to it, and a `.mcp.json` serving it to agents.
// graphify's own `<platform> install` commands are not used: they write into
// the wrappers this installer regenerates, and its git hooks register a merge
// driver in `.gitattributes`, useless for a graph that is never committed.

import { execFileSync, execSync } from 'node:child_process';
import path from 'node:path';
import fs from 'node:fs';
import { log, exists, upsertManagedBlock, removeManagedBlock, writeFileRecording } from './core.mjs';

const WIN = process.platform === 'win32';

/** The folder graphify writes the graph into, repo-root-relative. */
export const GRAPH_DIR = 'graphify-out/';

/** The name the generated `.mcp.json` gives the graph's MCP server. */
export const MCP_SERVER = 'graphify';

/** The git hooks whose managed block refreshes the graph. */
const GIT_HOOKS = ['post-commit', 'post-merge', 'post-rewrite', 'post-checkout'];

const HOOK_BEGIN = '# >>> khora-ai:graphify >>>';
const HOOK_END = '# <<< khora-ai:graphify <<<';

/** The rule every agent follows, for the routers of every provider. */
export const GRAPHIFY_RULE =
  'Code graph: **graphify** (`graphify-out/graph.json`, refreshed after each commit). For a codebase ' +
  'question, query it before your first grep, search or source-file read — the `graphify` MCP tools ' +
  '(`query_graph`, `get_node`, `get_neighbors`, `shortest_path`, `affected`), or from a shell ' +
  '`graphify query "<question>"`, `graphify path "<A>" "<B>"`, `graphify explain "<X>"` — and read raw ' +
  'files only for the lines it located. Put this rule in every subagent prompt that explores code. After ' +
  'changing code outside a commit, `graphify update .` refreshes it (AST only, no API cost).';

/** Returns the absolute path of the executable `name`, or `null` when it is not on PATH. */
export function which(name) {
  try {
    const out = execFileSync(WIN ? 'where' : 'which', [name], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
    const first = out.split(/\r?\n/).map((s) => s.trim()).find(Boolean);
    return first ? first.split(path.sep).join('/') : null;
  } catch { return null; }
}

/** Installs the graphify CLI with its MCP server when missing, then builds the repository's graph. */
export function bootstrapGraphify(ctx) {
  try {
    if (!which('graphify') || !which('graphify-mcp')) installGraphify();
    if (!which('graphify')) return;
    // AST only: no LLM, no API key. Incremental after the first build.
    log.info('building the code graph (graphify update .)…');
    try {
      execFileSync('graphify', ['update', '.'], {
        cwd: ctx.repoRoot, stdio: 'ignore', timeout: 900000, env: { ...process.env, PYTHONHASHSEED: '0' },
      });
      log.ok(`code graph built (${GRAPH_DIR})`);
    } catch { log.warn('graphify update failed — run `graphify update .` in the repository'); }
  } catch (e) { log.warn(`graphify: ${e.message}`); }
}

function installGraphify() {
  const pkg = '"graphifyy[mcp]"';
  // uv is graphify's recommended installer (an isolated tool env); pipx the alternative.
  const attempts = [
    ['uv', `uv tool install --force ${pkg}`],
    ['pipx', `pipx install --force ${pkg}`],
    [WIN ? 'py' : 'python3', `${WIN ? 'py' : 'python3'} -m pip install --user ${pkg}`],
  ];
  for (const [bin, cmd] of attempts) {
    if (!which(bin)) continue;
    log.info(`graphify not found — ${cmd}…`);
    try {
      // A .cmd shim on Windows needs the shell; execSync runs through it.
      execSync(cmd, { stdio: 'inherit', timeout: 600000 });
      log.ok('graphify installed');
      if (bin === 'uv' && !which('graphify')) {
        try { execSync('uv tool update-shell', { stdio: 'ignore' }); } catch {}
        log.warn('graphify installed but not on PATH yet — open a new terminal, then reinstall the wrappers');
      }
      return;
    } catch { log.warn(`${cmd} failed`); }
  }
  log.warn('graphify not installed — needs Python 3.11+ and uv (https://docs.astral.sh/uv/) or pipx: `uv tool install "graphifyy[mcp]"`');
}

/**
 * Merges the graphify Claude Code hooks into `hooks`: before a search or a
 * source read, graphify's guard steers to the graph; a compaction resets its
 * nudge budget. Hooks of a previous install are replaced; with graphify absent
 * they are removed. The guard is called by absolute path, as graphify's own
 * install does: a hook runs with the shell's PATH, not the user's.
 */
export function mergeGraphifyHooks(hooks) {
  const owned = (g) => (g.hooks ?? []).some((h) => typeof h.command === 'string' && h.command.includes(' hook-guard '));
  const pre = (hooks.PreToolUse ?? []).filter((g) => !owned(g));
  const start = (hooks.SessionStart ?? []).filter((g) => !owned(g));
  const bin = which('graphify');
  if (bin) {
    const guard = (what) => [{ type: 'command', command: `"${bin}" hook-guard ${what}`, timeout: 10 }];
    pre.push({ matcher: 'Bash|Grep', hooks: guard('search') });
    pre.push({ matcher: 'Read|Glob', hooks: guard('read') });
    start.push({ matcher: 'compact', hooks: guard('compact') });
  }
  const out = { ...hooks, PreToolUse: pre, SessionStart: start };
  if (pre.length === 0) delete out.PreToolUse;
  if (start.length === 0) delete out.SessionStart;
  return out;
}

/**
 * Writes `.mcp.json`, serving the graph to agents as the `graphify` MCP server.
 * Servers a developer declared there are kept; only `graphify` is ours.
 */
export function writeMcpJson(ctx, generated) {
  const bin = which('graphify-mcp');
  if (!bin) return false;
  const file = path.join(ctx.repoRoot, '.mcp.json');
  let mcp = {};
  if (exists(file)) {
    try { mcp = JSON.parse(fs.readFileSync(file, 'utf8')); } catch { log.warn('.mcp.json unreadable — rewritten'); }
  }
  mcp.mcpServers = { ...(mcp.mcpServers ?? {}), [MCP_SERVER]: { command: bin, args: [`${GRAPH_DIR}graph.json`] } };
  writeFileRecording(ctx, file, JSON.stringify(mcp, null, 2) + '\n', generated);
  return true;
}

/**
 * Adds the managed block refreshing the graph to the git hooks that change
 * the checked-out code. It runs in the background, never blocks git, skips a
 * linked worktree (its graph would be a second full copy) and a branch-less
 * checkout of single files.
 */
export function installGraphifyGitHooks(ctx) {
  const hooksDir = path.join(ctx.repoRoot, '.git', 'hooks');
  if (!exists(path.join(ctx.repoRoot, '.git', 'HEAD'))) return;
  const bin = which('graphify');
  if (!bin) { removeGraphifyGitHooks(ctx); return; }
  fs.mkdirSync(hooksDir, { recursive: true });
  for (const hook of GIT_HOOKS) {
    const hookPath = path.join(hooksDir, hook);
    if (!exists(hookPath)) fs.writeFileSync(hookPath, '#!/bin/sh\n', 'utf8');
    const branchOnly = hook === 'post-checkout' ? '[ "$3" = "1" ] && ' : '';
    upsertManagedBlock(hookPath, HOOK_BEGIN, HOOK_END,
      `${branchOnly}[ "$(git rev-parse --git-dir)" = "$(git rev-parse --git-common-dir)" ] && ` +
      `(PYTHONHASHSEED=0 "${bin}" update . >/dev/null 2>&1 &)\n:`);
    try { fs.chmodSync(hookPath, 0o755); } catch { /* windows: ignore */ }
  }
  log.ok(`git hooks refresh the code graph (${GIT_HOOKS.join(', ')})`);
}

/** Removes the graph-refresh block from every git hook. */
export function removeGraphifyGitHooks(ctx) {
  for (const hook of GIT_HOOKS) {
    removeManagedBlock(path.join(ctx.repoRoot, '.git', 'hooks', hook), HOOK_BEGIN, HOOK_END);
  }
}
