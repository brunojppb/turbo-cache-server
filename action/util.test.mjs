import assert from 'node:assert/strict';
import test from 'node:test';
import http from 'node:http';
import { spawn } from 'node:child_process';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import {
  checkHealth,
  getBinaryName,
  healthUrl,
  isProcessRunning,
  parsePid,
  readLogTail,
  saveState,
  sleep,
} from './util.mjs';

const PATH = '/management/health';

async function listen(t, handler) {
  const server = http.createServer(handler);
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  t.after(() => {
    server.closeAllConnections();
    server.close();
  });
  return server;
}

for (const [host, expected] of [
  ['127.0.0.1', '127.0.0.1'],
  ['0.0.0.0', '127.0.0.1'],
  ['::', '[::1]'],
  ['::1', '[::1]'],
  ['[::1]', '[::1]'],
  ['fe80::1', '[fe80::1]'],
  [undefined, '127.0.0.1'],
  ['', '127.0.0.1'],
  ['localhost', 'localhost'],
]) {
  test(`healthUrl maps host '${host}'`, () => {
    assert.equal(healthUrl(host, 8000), `http://${expected}:8000${PATH}`);
  });
}

test('checkHealth returns true when the server answers 200', async (t) => {
  const server = await listen(t, (_req, res) => res.end('ok'));
  const url = `http://127.0.0.1:${server.address().port}${PATH}`;
  assert.equal(await checkHealth(url, { retries: 2 }), true);
});

test('checkHealth retries until the server answers 200', async (t) => {
  let count = 0;
  const server = await listen(t, (_req, res) => {
    count++;
    res.statusCode = count <= 2 ? 503 : 200;
    res.end();
  });
  const url = `http://127.0.0.1:${server.address().port}${PATH}`;
  assert.equal(await checkHealth(url, { retries: 5 }), true);
  assert.equal(count, 3);
});

test('checkHealth returns false after the retries', async (t) => {
  const server = await listen(t, (_req, res) => {
    res.statusCode = 503;
    res.end();
  });
  const url = `http://127.0.0.1:${server.address().port}${PATH}`;
  assert.equal(await checkHealth(url, { retries: 2 }), false);
});

async function closedPortUrl() {
  const server = http.createServer();
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  const { port } = server.address();
  await new Promise((r) => server.close(r));
  return `http://127.0.0.1:${port}${PATH}`;
}

test('checkHealth stops at once when the signal aborts during backoff', async () => {
  const url = await closedPortUrl();
  const controller = new AbortController();
  setTimeout(() => controller.abort(), 150);
  const start = Date.now();
  assert.equal(await checkHealth(url, { retries: 20, signal: controller.signal }), false);
  assert.ok(Date.now() - start < 1000);
});

test('checkHealth stops at once when the signal aborts during a hanging request', async (t) => {
  const server = await listen(t, () => {});
  const url = `http://127.0.0.1:${server.address().port}${PATH}`;
  const controller = new AbortController();
  setTimeout(() => controller.abort(), 150);
  const start = Date.now();
  assert.equal(await checkHealth(url, { retries: 20, signal: controller.signal }), false);
  assert.ok(Date.now() - start < 1000);
});

test('checkHealth returns false at once for an already aborted signal', async (t) => {
  const server = await listen(t, (_req, res) => res.end('ok'));
  const url = `http://127.0.0.1:${server.address().port}${PATH}`;
  const start = Date.now();
  assert.equal(await checkHealth(url, { signal: AbortSignal.abort() }), false);
  assert.ok(Date.now() - start < 200);
});

test('sleep resolves early when the signal aborts', async () => {
  const controller = new AbortController();
  setTimeout(() => controller.abort(), 50);
  const start = Date.now();
  await sleep(5000, controller.signal);
  assert.ok(Date.now() - start < 500);
});

test('sleep resolves at once for an already aborted signal', async () => {
  const start = Date.now();
  await sleep(5000, AbortSignal.abort());
  assert.ok(Date.now() - start < 200);
});

for (const [platform, arch, expected] of [
  ['linux', 'x64', 'decay-x64'],
  ['linux', 'arm64', 'decay-arm64'],
  ['darwin', 'arm64', 'decay-darwin-arm64'],
]) {
  test(`${platform}/${arch} selects ${expected}`, () => {
    assert.equal(getBinaryName(platform, arch), expected);
  });
}
for (const [platform, arch] of [['darwin', 'x64'], ['linux', 'ia32'], ['win32', 'x64']]) {
  test(`${platform}/${arch} is rejected`, () => {
    assert.throws(() => getBinaryName(platform, arch), /does not support/);
  });
}

function tempDir(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'decay-test-'));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return dir;
}

function withStateFile(t, file) {
  const previous = process.env.GITHUB_STATE;
  if (file === undefined) {
    delete process.env.GITHUB_STATE;
  } else {
    process.env.GITHUB_STATE = file;
  }
  t.after(() => {
    if (previous === undefined) {
      delete process.env.GITHUB_STATE;
    } else {
      process.env.GITHUB_STATE = previous;
    }
  });
}

test('saveState appends a line with a trailing newline', (t) => {
  const file = path.join(tempDir(t), 'state');
  withStateFile(t, file);
  saveState('A', '1');
  saveState('B', '2');
  assert.equal(fs.readFileSync(file, 'utf-8'), 'A=1\nB=2\n');
});

for (const value of [undefined, '1\n2', '1\r2', 12]) {
  test(`saveState refuses the value ${JSON.stringify(value)}`, (t) => {
    const file = path.join(tempDir(t), 'state');
    withStateFile(t, file);
    assert.throws(() => saveState('A', value));
    assert.equal(fs.existsSync(file), false);
  });
}

test('saveState throws without GITHUB_STATE', (t) => {
  withStateFile(t, undefined);
  assert.throws(() => saveState('A', '1'), /GITHUB_STATE/);
});

test('isProcessRunning is true for the current process', () => {
  assert.equal(isProcessRunning(process.pid), true);
});

test('isProcessRunning is false after a child exits', async () => {
  const child = spawn(process.execPath, ['-e', '']);
  await new Promise((resolve) => child.once('close', resolve));
  assert.equal(isProcessRunning(child.pid), false);
});

test('isProcessRunning is false for NaN', () => {
  assert.equal(isProcessRunning(NaN), false);
});

for (const [input, expected] of [
  ['123', 123],
  [undefined, null],
  ['', null],
  ['0', null],
  ['-1', null],
  ['abc', null],
  ['12abc', null],
  ['1.5', null],
]) {
  test(`parsePid(${JSON.stringify(input)}) is ${expected}`, () => {
    assert.equal(parsePid(input), expected);
  });
}

test('readLogTail returns null for a missing file', (t) => {
  assert.equal(readLogTail(path.join(tempDir(t), 'missing.log')), null);
});

test('readLogTail returns a small file whole', (t) => {
  const file = path.join(tempDir(t), 'a.log');
  fs.writeFileSync(file, 'hello');
  assert.deepEqual(readLogTail(file), { text: 'hello', truncated: false });
});

test('readLogTail returns only the last bytes of a large file', (t) => {
  const file = path.join(tempDir(t), 'a.log');
  fs.writeFileSync(file, '0123456789');
  assert.deepEqual(readLogTail(file, 4), { text: '6789', truncated: true });
});
