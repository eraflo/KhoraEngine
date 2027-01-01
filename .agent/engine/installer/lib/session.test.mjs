// Tests of what the session hooks say: when a turn may not end, and where the
// work stands.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { stopRefusal, whereWorkStands } from './session.mjs';

function repo(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'khora-session-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true, maxRetries: 5 }));
  const git = (...args) => execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', ...args], { cwd: root });
  git('init', '--quiet', '--initial-branch=dev');
  write(root, '.gitignore', 'target/\n');
  write(root, 'src/old.rs', 'fn old() {}\n');
  git('add', '--all');
  git('commit', '--quiet', '--message', 'base');
  return root;
}

function write(root, file, text, at) {
  const full = path.join(root, file);
  fs.mkdirSync(path.dirname(full), { recursive: true });
  fs.writeFileSync(full, text);
  if (at) fs.utimesSync(full, at / 1000, at / 1000);
}

const NOW = Date.now();
const MINUTE = 60_000;

test('a turn that changed no Rust file ends', (t) => {
  const root = repo(t);
  write(root, 'notes.md', 'a page');
  assert.equal(stopRefusal(root, {}), null);
});

test('a Rust file written since the last check that passed is named', (t) => {
  const root = repo(t);
  write(root, 'src/checked.rs', '');
  write(root, 'target/check/passed', String(Date.now() + 1000));
  write(root, 'src/with space.rs', '', NOW + MINUTE);
  const reason = stopRefusal(root, {});
  assert.match(reason, /src\/with space\.rs/);
  assert.doesNotMatch(reason, /checked\.rs/);
});

test('a file written while the check ran was not read by it', (t) => {
  const root = repo(t);
  const began = NOW - 2 * MINUTE;
  write(root, 'target/check/passed', String(began));
  write(root, 'src/old.rs', 'fn changed() {}\n', began + 1000);
  assert.match(stopRefusal(root, {}), /src\/old\.rs/);
});

test('the same writes are asked about once, a later one again', (t) => {
  const root = repo(t);
  write(root, 'src/new.rs', '');
  const asked = Date.now() + 1000;
  assert.ok(stopRefusal(root, {}, asked));
  assert.equal(stopRefusal(root, {}, asked), null);
  write(root, 'src/new.rs', '', asked + MINUTE);
  assert.ok(stopRefusal(root, {}, asked));
});

test('a deleted file holds no turn back', (t) => {
  const root = repo(t);
  fs.rmSync(path.join(root, 'src/old.rs'));
  assert.equal(stopRefusal(root, {}), null);
});

test('a turn already held back, or that leaves work running, ends', (t) => {
  const root = repo(t);
  write(root, 'src/new.rs', '');
  assert.equal(stopRefusal(root, { stop_hook_active: true }), null);
  assert.equal(stopRefusal(root, { background_tasks: [{ id: 'gate' }] }), null);
  assert.ok(stopRefusal(root, { stop_hook_active: false, background_tasks: [] }));
});

const PLAN = '# Plan\n\n## Status\n- [x] one\n- [ ] two\n';

test('the plan under way is the last written one with a step left', (t) => {
  const root = repo(t);
  write(root, 'docs/plans/live.md', PLAN, NOW - 2 * MINUTE);
  write(root, 'docs/plans/older.md', PLAN, NOW - 3 * MINUTE);
  write(root, 'docs/plans/done.md', '# Plan\n\n## Status\n- [x] one\n', NOW - MINUTE);
  const said = whereWorkStands(root, 'startup');
  assert.match(said, /^Branch dev, 1 path\(s\) not committed\. Plan under way: docs\/plans\/live\.md\.$/);
});

test('after a summary the Status and the checklist are given back', (t) => {
  const root = repo(t);
  write(root, 'docs/plans/live.md', PLAN);
  write(root, '.agent/engine/skills/implement-plan/SKILL.md', '---\nname: x\n---\n\n# A step\n1. Read\n');
  const said = whereWorkStands(root, 'compact');
  assert.match(said, /- \[ \] two/);
  assert.match(said, /# A step\n1\. Read$/);
  assert.doesNotMatch(said, /name: x/);
});

test('what is said fits what Claude Code keeps of a hook', (t) => {
  const root = repo(t);
  write(root, 'docs/plans/live.md', `# Plan\n\n## Status\n${'- [x] a step done long ago\n'.repeat(900)}- [ ] last\n`);
  const checklist = fs.readFileSync(new URL('../../skills/implement-plan/SKILL.md', import.meta.url), 'utf8');
  write(root, '.agent/engine/skills/implement-plan/SKILL.md', checklist);
  const said = whereWorkStands(root, 'compact');
  assert.ok(said.length < 10_000, `${said.length} characters`);
  assert.match(said, /- \[ \] last/);
});

test('a repository with no plan says so', (t) => {
  assert.match(whereWorkStands(repo(t), 'compact'), /Plan under way: none\.$/);
});

test('a file moved since the last check that passed is named', (t) => {
  const root = repo(t);
  write(root, 'src/old.rs', 'fn old() {}\n', NOW - 3 * MINUTE);
  write(root, 'target/check/passed', String(NOW - 2 * MINUTE));
  fs.mkdirSync(path.join(root, 'tests'));
  fs.renameSync(path.join(root, 'src/old.rs'), path.join(root, 'tests/moved.rs'));
  assert.match(stopRefusal(root, {}) ?? 'the turn ends', /tests\/moved\.rs/);
});

test('a file deleted while the changed ones are listed is left out', (t) => {
  const root = repo(t);
  write(root, 'src/gone.rs', '');
  write(root, 'src/new.rs', '');
  const existsSync = fs.existsSync;
  t.mock.method(fs, 'existsSync', (file) => {
    const found = existsSync(file);
    if (String(file).endsWith('gone.rs')) fs.rmSync(file, { force: true });
    return found;
  });
  assert.match(stopRefusal(root, {}), /src\/new\.rs/);
});

test('a path with accents is named as written', (t) => {
  const root = repo(t);
  write(root, 'src/été [1].rs', '');
  assert.match(stopRefusal(root, {}), /src\/été \[1\]\.rs/);
});

test('in a linked worktree the hooks read that worktree', (t) => {
  const root = repo(t);
  const linked = path.join(root, 'linked');
  execFileSync('git', ['worktree', 'add', '--quiet', '-b', 'side', linked], { cwd: root, stdio: 'ignore' });
  write(linked, 'src/there.rs', '');
  assert.match(stopRefusal(linked, {}), /src\/there\.rs/);
  assert.equal(stopRefusal(root, {}), null);
  assert.match(whereWorkStands(linked, 'startup'), /^Branch side, 1 path/);
});

test('a step left after a dash is a step left', (t) => {
  const root = repo(t);
  write(root, 'docs/plans/live.md', '# Plan\n\n## Status\n- [x] T1 (done) — [ ] T2\n');
  assert.match(whereWorkStands(root, 'startup'), /live\.md/);
});

test('a box below the Status section does not make a finished plan live', (t) => {
  const root = repo(t);
  write(root, 'docs/plans/done.md', '# Plan\n\n## Status\n- [x] one\n\n## Ideas for later\n- [ ] maybe\n');
  assert.match(whereWorkStands(root, 'startup'), /Plan under way: none\.$/);
});

// The command as Claude Code runs it, in a repository of its own.
function hook(root, command, stdin) {
  const installer = path.join(root, '.agent/engine/installer');
  fs.cpSync(new URL('..', import.meta.url), installer, { recursive: true });
  return spawnSync(process.execPath, [path.join(installer, 'bin/khora-ai.mjs'), command], { input: stdin, encoding: 'utf8' });
}

for (const command of ['stop-check', 'state']) {
  test(`without a git repository, ${command} says nothing wrong and succeeds`, (t) => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'khora-no-git-'));
    t.after(() => fs.rmSync(root, { recursive: true, force: true, maxRetries: 5 }));
    write(root, 'Cargo.toml', '');
    const { status, stderr } = hook(root, command, '{}');
    assert.equal(status, 0, stderr);
  });
}

test('a turn is refused in the words Claude Code reads, whatever its input holds', (t) => {
  for (const stdin of ['', 'not json', 'null', '[]', '"text"', '{"background_tasks":null}']) {
    const root = repo(t);
    write(root, 'src/new.rs', '');
    const { status, stdout, stderr } = hook(root, 'stop-check', stdin);
    assert.equal(status, 0, stderr);
    assert.equal(JSON.parse(stdout).decision, 'block', stdin);
    assert.equal(hook(root, 'stop-check', stdin).stdout, '', stdin);
  }
});

test('the hook reads the receipt where the check writes it', () => {
  const text = (file) => fs.readFileSync(new URL(file, import.meta.url), 'utf8');
  const [, written] = text('../../../../xtask/src/check/passed.rs').match(/const PASSED: &str = "(.+)";/);
  const [, read] = text('session.mjs').match(/const PASSED = '(.+)';/);
  assert.equal(read, written);
});
