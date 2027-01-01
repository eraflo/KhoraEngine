// Measures how the agent works, from the logs Claude Code keeps of its
// sessions: what each role cost, and what went wrong on the way.
// Zero-dependency Node ESM.

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

/** Where the lines are kept: local, since they tell of a person's use. */
export const MEASURES = '.khora/agent-measures.jsonl';

/** What a token costs against one of plain input, by the usual price ratios. */
const WEIGHTS = { input: 1, written5m: 1.25, written1h: 2, read: 0.1, output: 5 };

/** Returns the weighted tokens of one answer's `usage`. */
export function weigh(usage) {
  const parts = usage.iterations?.length ? usage.iterations : [usage];
  return parts.filter(Boolean).reduce((sum, part) => {
    const hour = part.cache_creation?.ephemeral_1h_input_tokens ?? 0;
    const written = part.cache_creation_input_tokens ?? 0;
    return sum
      + (part.input_tokens ?? 0) * WEIGHTS.input
      + hour * WEIGHTS.written1h
      + Math.max(0, written - hour) * WEIGHTS.written5m
      + (part.cache_read_input_tokens ?? 0) * WEIGHTS.read
      + (part.output_tokens ?? 0) * WEIGHTS.output;
  }, 0);
}

/** Counts of a span of work, filled one log line at a time. */
export class Tally {
  constructor(since, until = Infinity) {
    this.since = since;
    this.until = until;
    this.answers = new Map(); // message id → { role, cost }: a log repeats an answer, a fork copies it
    this.seen = new Set();
    this.counts = { subagents: {}, commands: 0, bypasses: 0, compactions: 0, unreviewedCalls: 0 };
  }

  /** Reads one log line of `role`. */
  add(line, role) {
    let row;
    try { row = JSON.parse(line); } catch { return; }
    const at = Date.parse(row?.timestamp);
    if (!(at >= this.since && at < this.until)) return;
    if (row.type === 'assistant' && row.message?.usage) {
      const { id, usage } = row.message;
      const cost = Math.max(weigh(usage), this.answers.get(id)?.cost ?? 0);
      this.answers.set(id, { role, cost });
    }
    if (row.type === 'system' && !this.seen.has(row.uuid)) {
      this.seen.add(row.uuid);
      if (row.subtype === 'compact_boundary') this.counts.compactions += 1;
    }
    const content = Array.isArray(row.message?.content) ? row.message.content : [];
    for (const block of content) if (block) this.addBlock(block);
  }

  addBlock(block) {
    const id = block.type === 'tool_result' ? `result ${block.tool_use_id}` : block.id;
    if (!id || this.seen.has(id)) return;
    this.seen.add(id);
    if (block.type === 'tool_use' && (block.name === 'Agent' || block.name === 'Task')) {
      const kind = block.input?.subagent_type ?? 'general-purpose';
      this.counts.subagents[kind] = (this.counts.subagents[kind] ?? 0) + 1;
    }
    if (block.type === 'tool_use' && block.name === 'Bash') {
      this.counts.commands += 1;
      if (/\brtk bypass\b/.test(block.input?.command ?? '')) this.counts.bypasses += 1;
    }
    if (block.type === 'tool_result' && block.is_error
      && JSON.stringify(block.content ?? '').includes('classifier gave no verdict')) {
      this.counts.unreviewedCalls += 1;
    }
  }

  /** Returns the counts, and each role's cost in millions of weighted tokens. */
  result() {
    const cost = {};
    for (const answer of this.answers.values()) cost[answer.role] = (cost[answer.role] ?? 0) + answer.cost;
    const sorted = Object.entries(cost).sort((a, b) => b[1] - a[1]);
    return {
      cost: Object.fromEntries(sorted.map(([role, tokens]) => [role, Number((tokens / 1e6).toFixed(2))])),
      answers: this.answers.size,
      ...this.counts,
    };
  }
}

/** Returns the folder Claude Code keeps the sessions of `root` in. */
export function sessionsFolder(root, home = os.homedir()) {
  return path.join(home, '.claude', 'projects', root.replace(/[^A-Za-z0-9]/g, '-'));
}

/** Measures what the sessions of `folder` hold from `since` to `until`, in milliseconds. */
export async function measure(folder, since, until) {
  const tally = new Tally(since, until);
  const recent = (file) => fs.statSync(file).mtimeMs >= since;
  const logs = (dir) => (fs.existsSync(dir) ? fs.readdirSync(dir) : [])
    .filter((name) => name.endsWith('.jsonl')).map((name) => path.join(dir, name));
  for (const session of logs(folder)) {
    if (recent(session)) await readLog(session, 'main', tally);
    for (const log of logs(path.join(session.slice(0, -'.jsonl'.length), 'subagents'))) {
      if (recent(log)) await readLog(log, roleOf(log), tally);
    }
  }
  return tally.result();
}

function roleOf(log) {
  try { return JSON.parse(fs.readFileSync(log.replace(/\.jsonl$/, '.meta.json'), 'utf8')).agentType ?? 'subagent'; }
  catch { return 'subagent'; }
}

async function readLog(file, role, tally) {
  // Not `readline`: it also ends a line on the separators a text may hold.
  let rest = '';
  for await (const chunk of fs.createReadStream(file, 'utf8')) {
    const lines = (rest + chunk).split('\n');
    rest = lines.pop();
    for (const line of lines) tally.add(line, role);
  }
  tally.add(rest, role);
}

/** Returns when the last measure kept in `root` was taken, or `null`. */
export function lastMeasured(root) {
  const file = path.join(root, MEASURES);
  if (!fs.existsSync(file)) return null;
  const last = fs.readFileSync(file, 'utf8').trim().split('\n').pop();
  try { return Date.parse(JSON.parse(last).to) || null; } catch { return null; }
}
