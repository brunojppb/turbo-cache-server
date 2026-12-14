import assert from 'node:assert/strict';
import test from 'node:test';
import http from 'node:http';
import { checkHealth, getBinaryName, healthUrl } from './util.mjs';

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
