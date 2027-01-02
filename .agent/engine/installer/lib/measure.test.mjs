// Tests of the measure of the agent's work, on lines shaped as Claude Code's logs.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { lastMeasured, measure, MEASURES, sessionsFolder, Tally, weigh } from './measure.mjs';

const answer = (id, usage, content = [], timestamp = '2027-01-02T00:00:00Z') =>
  JSON.stringify({ type: 'assistant', timestamp, message: { id, usage, content } });

test('a token weighs by how it was read or written', () => {
  const usage = {
    input_tokens: 10, output_tokens: 2, cache_read_input_tokens: 100,
    cache_creation_input_tokens: 30, cache_creation: { ephemeral_1h_input_tokens: 10 },
  };
  assert.equal(weigh(usage), 10 + 2 * 5 + 100 * 0.1 + 10 * 2 + 20 * 1.25);
});

test('an answer whose tokens are told by iteration is read there', () => {
  assert.equal(weigh({ input_tokens: 0, iterations: [{ input_tokens: 3 }, { output_tokens: 1 }] }), 8);
});

test('an answer logged twice, or copied by a fork, counts once at its highest', () => {
  const tally = new Tally(0);
  tally.add(answer('a', { output_tokens: 100_000 }), 'main');
  tally.add(answer('a', { output_tokens: 200_000 }), 'main');
  tally.add(answer('b', { output_tokens: 600_000 }), 'test-breaker');
  assert.deepEqual(tally.result().cost, { 'test-breaker': 3, main: 1 });
  assert.equal(tally.result().answers, 2);
});

test('what came before the span is left out', () => {
  const tally = new Tally(Date.parse('2027-01-03T00:00:00Z'));
  tally.add(answer('a', { output_tokens: 1 }), 'main');
  assert.equal(tally.result().answers, 0);
});

test('commands, subagents, compactions and unreviewed calls are counted once each', () => {
  const tally = new Tally(0);
  const content = [
    { type: 'tool_use', id: '1', name: 'Bash', input: { command: 'cd x && rtk bypass cat y' } },
    { type: 'tool_use', id: '2', name: 'Bash', input: { command: 'cargo t' } },
    { type: 'tool_use', id: '3', name: 'Agent', input: { subagent_type: 'test-breaker' } },
  ];
  const refused = JSON.stringify({
    type: 'user', timestamp: '2027-01-02T00:00:00Z',
    message: { content: [{ type: 'tool_result', tool_use_id: '1', is_error: true, content: 'the auto mode classifier gave no verdict' }] },
  });
  const summary = JSON.stringify({ type: 'system', subtype: 'compact_boundary', uuid: 'u', timestamp: '2027-01-02T00:00:00Z' });
  for (let i = 0; i < 2; i++) for (const line of [answer('a', {}, content), refused, summary]) tally.add(line, 'main');
  const { commands, bypasses, subagents, compactions, unreviewedCalls } = tally.result();
  assert.deepEqual({ commands, bypasses, subagents, compactions, unreviewedCalls },
    { commands: 2, bypasses: 1, subagents: { 'test-breaker': 1 }, compactions: 1, unreviewedCalls: 1 });
});

test('a line cut short is skipped', () => {
  const tally = new Tally(0);
  tally.add('{"type":"assist', 'main');
  assert.equal(tally.result().answers, 0);
});

test('the sessions of a repository are found by its path', () => {
  assert.match(sessionsFolder('C:\\Users\\me\\Dev\\Khora', '/h').replaceAll('\\', '/'), /\.claude\/projects\/C--Users-me-Dev-Khora$/);
});

test('a line of an unexpected shape is skipped', () => {
  const timestamp = '2027-01-02T00:00:00Z';
  const lines = ['null', '3', '"text"', '[]', '{}',
    JSON.stringify({ type: 'user', timestamp, message: { content: [null, 'text'] } }),
    JSON.stringify({ type: 'user', timestamp, message: null }),
    answer('a', { iterations: [null] })];
  const broken = lines.filter((line) => {
    try { new Tally(0).add(line, 'main'); return false; } catch { return true; }
  });
  assert.deepEqual(broken, []);
});

function folder(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'khora-measure-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true, maxRetries: 5 }));
  return root;
}

function write(root, file, text) {
  const full = path.join(root, file);
  fs.mkdirSync(path.dirname(full), { recursive: true });
  fs.writeFileSync(full, text);
}

test('a session and its subagents are read, each under its role', async (t) => {
  const root = folder(t);
  const million = { output_tokens: 200_000 };
  write(root, 's.jsonl', `${answer('a', million)}\n`);
  write(root, 's/subagents/agent-1.jsonl', `${answer('b', million)}\r\n${answer('c', million)}`);
  write(root, 's/subagents/agent-1.meta.json', '{"agentType":"test-breaker"}');
  write(root, 's/subagents/agent-2.jsonl', answer('d', { output_tokens: 600_000 }));
  assert.deepEqual((await measure(root, 0)).cost, { subagent: 3, 'test-breaker': 2, main: 1 });
});

test('an answer whose text holds a line separator is counted', async (t) => {
  const root = folder(t);
  write(root, 's.jsonl', `${answer('a', { output_tokens: 1 }, [{ type: 'text', text: 'one\u2028two' }])}\n`);
  assert.equal((await measure(root, 0)).answers, 1);
});

test('the last measure is found, and a file that tells none gives none', (t) => {
  const root = folder(t);
  assert.equal(lastMeasured(root), null);
  write(root, MEASURES, '{"to":"2027-01-01T00:00:00Z"}\n{"to":"2027-01-02T00:00:00Z"}\n');
  assert.equal(lastMeasured(root), Date.parse('2027-01-02T00:00:00Z'));
  write(root, MEASURES, '{"change":"a former change"}\n');
  assert.equal(lastMeasured(root), null);
});

// The command, in a repository and a home of its own.
function command(t) {
  const root = fs.realpathSync(folder(t));
  const home = path.join(root, 'home');
  const installer = path.join(root, '.agent/engine/installer');
  fs.cpSync(new URL('..', import.meta.url), installer, { recursive: true });
  const git = (...args) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', ...args], { cwd: root });
  git('init', '--quiet');
  git('commit', '--quiet', '--allow-empty', '--message', 'base');
  const run = (...args) => JSON.parse(execFileSync(process.execPath,
    [path.join(installer, 'bin/khora-ai.mjs'), 'measure', ...args],
    { cwd: root, encoding: 'utf8', env: { ...process.env, HOME: home, USERPROFILE: home } }).replace(/\n[^\n]*kept in[\s\S]*$/, ''));
  const log = (id, at) => write(sessionsFolder(root, home), 's.jsonl', `${answer(id, { output_tokens: 1 }, [], new Date(at).toISOString())}\n`);
  return { root, run, log };
}

test('a measure kept starts where the last one ended', (t) => {
  const { root, run, log } = command(t);
  log('a', Date.now() + 5);
  const first = run('--record', 'the first change');
  assert.deepEqual([first.change, first.answers], ['the first change', 1]);
  const second = run('--record', 'the second change');
  assert.deepEqual([second.since, second.answers], [first.to, 0]);
  assert.equal(fs.readFileSync(path.join(root, MEASURES), 'utf8').trim().split('\n').length, 2);
});

test('an answer given after the span ended is left to the next measure', (t) => {
  const { run, log } = command(t);
  log('a', Date.now() + 3_600_000);
  assert.equal(run('--record', 'the first change').answers, 0);
});

test('a measure is not kept under a name that says nothing once the plan is gone', (t) => {
  const { root, run } = command(t);
  for (const name of ['9c', '', 'step 9c']) assert.throws(() => run('--record', name), /subject of its commit/);
  assert.equal(fs.existsSync(path.join(root, MEASURES)), false);
});
