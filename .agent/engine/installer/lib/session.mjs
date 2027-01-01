// What the Claude Code hooks of a session need: the Rust files no check has
// read since they were written, and where the work stands. Zero-dependency
// Node ESM.

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

/** Written by `cargo xtask check` and `cargo gate` when they pass: when they began, in milliseconds. */
const PASSED = 'target/check/passed';

/** When the agent was last asked to run the check, in milliseconds. */
const ASKED = 'target/check/asked';

/** Most characters of a plan's Status given back; Claude Code cuts a hook's output at 10,000. */
const STATUS_CHARS = 5000;

/** Most files named in a request. */
const NAMED = 8;

function git(root, args) {
  return execFileSync('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 26, windowsHide: true });
}

function readText(file) {
  try { return fs.readFileSync(file, 'utf8').replace(/\r\n/g, '\n'); } catch { return ''; }
}

/** Returns the repo-relative Rust files that differ from the last commit, the deleted ones included. */
function changedRustFiles(root) {
  const entries = git(root, ['status', '--porcelain', '-z', '--no-renames', '--untracked-files=all', '--', '*.rs']);
  return entries.split('\0').filter(Boolean).map((entry) => entry.slice(3));
}

/** Returns when `file` was last written or moved, in milliseconds; 0 when it is gone. */
function writtenAt(file) {
  const stat = fs.statSync(file, { throwIfNoEntry: false });
  return stat ? Math.max(stat.mtimeMs, stat.ctimeMs) : 0;
}

/** Returns the changed Rust files written since the last check that passed, and since the agent was last asked. */
export function uncheckedFiles(root) {
  const read = (file) => Number(readText(path.join(root, file))) || 0;
  const since = Math.max(read(PASSED), read(ASKED));
  return changedRustFiles(root).filter((file) => writtenAt(path.join(root, file)) > since);
}

/**
 * Returns why a turn may not end yet, or `null` when it may.
 *
 * `input` is the Stop hook's JSON. A turn that leaves work running ends freely,
 * and the same writes are asked about once: a turn that stops for a question
 * says the check was not run.
 */
export function stopRefusal(root, input, now = Date.now()) {
  if (input.stop_hook_active || (input.background_tasks ?? []).length > 0) return null;
  const files = uncheckedFiles(root);
  if (files.length === 0) return null;
  fs.mkdirSync(path.join(root, path.dirname(ASKED)), { recursive: true });
  fs.writeFileSync(path.join(root, ASKED), String(now));
  const named = files.slice(0, NAMED).join(', ');
  const more = files.length > NAMED ? ` and ${files.length - NAMED} more` : '';
  return `Changed since the last check that passed: ${named}${more}. Run \`cargo xtask check\` and fix what it ` +
    'finds. If you stop for a question, or the work is unfinished, say in your message that the check was not run.';
}

/** Returns the plan being carried out: the last one written whose Status has a step left, or `null`. */
export function livePlan(root) {
  const folder = path.join(root, 'docs', 'plans');
  const names = fs.existsSync(folder) ? fs.readdirSync(folder).filter((name) => name.endsWith('.md')) : [];
  const plans = names.map((name) => {
    const text = readText(path.join(folder, name));
    const at = text.lastIndexOf('\n## Status');
    const status = at < 0 ? '' : text.slice(at + 1).split('\n## ')[0].trim();
    return { file: `docs/plans/${name}`, status, written: fs.statSync(path.join(folder, name)).mtimeMs };
  });
  const live = plans.filter((plan) => /[-–—·*] \[ \]/.test(plan.status));
  return live.sort((a, b) => b.written - a.written)[0] ?? null;
}

/**
 * Returns what a session is told as it starts.
 *
 * `source` is the SessionStart hook's: a new session is told where the work
 * stands, one whose conversation was summarized or cleared is also given the
 * plan's Status and the checklist of a step.
 */
export function whereWorkStands(root, source) {
  const branch = git(root, ['branch', '--show-current']).trim() || 'no branch';
  const changed = git(root, ['status', '--porcelain']).split('\n').filter(Boolean).length;
  const plan = livePlan(root);
  const lines = [`Branch ${branch}, ${changed} path(s) not committed. Plan under way: ${plan?.file ?? 'none'}.`];
  if (source !== 'startup' && plan) {
    const { status } = plan;
    lines.push('', status.length > STATUS_CHARS ? `## Status (its end)\n${status.slice(-STATUS_CHARS)}` : status);
    const checklist = readText(path.join(root, '.agent/engine/skills/implement-plan/SKILL.md'));
    lines.push('', checklist.replace(/^---\n[\s\S]*?\n---\n/, '').trim());
  }
  return lines.join('\n');
}
