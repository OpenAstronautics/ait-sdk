'use strict';
const assert = require('node:assert/strict');
const { spawn } = require('node:child_process');
const { once } = require('node:events');
const { createServer } = require('node:http');
const { createInterface } = require('node:readline');
const test = require('node:test');
const { WindowsQualification } = require('./native-windows.cjs');

const fixture = [
  "const http = require('node:http');",
  "const { spawn } = require('node:child_process');",
  "const owned = spawn(process.execPath, ['-e', 'process.stdin.resume(); process.stdin.on(\"end\", () => process.exit(0))'], { stdio: ['pipe','ignore','ignore'], windowsHide: true });",
  "const listener = http.createServer((_request, result) => {",
  "  const port = listener.address().port;",
  "  const origin = 'http://tauri.localhost/workbench';",
  "  const target = 'ws://127.0.0.1:' + port + '/devtools/page/owned';",
  "  result.setHeader('Content-Type', 'application/json');",
  "  result.end(JSON.stringify([{type:'page', id:'decoy', url:origin, webSocketDebuggerUrl:'ws://127.0.0.2:' + port + '/devtools/page/decoy'}, {type:'page', id:'owned', url:origin, webSocketDebuggerUrl:target}]));",
  "});",
  "listener.listen(0, '127.0.0.1', () => console.log(JSON.stringify({ port: listener.address().port, owned: owned.pid })));",
  "process.stdin.resume();",
  "process.stdin.on('end', () => { owned.stdin.end(); listener.close(); });",
].join('\n');

test('binds a loopback page to the spawned process and observes the child tree exiting', {
  skip: process.platform !== 'win32',
  timeout: 65_000,
}, async () => {
  const started = Date.now();
  const app = spawn(process.execPath, ['-e', fixture], {
    windowsHide: true,
    stdio: ['pipe', 'pipe', 'inherit'],
  });
  const exit = once(app, 'exit');
  const output = createInterface({ input: app.stdout });
  const firstLine = once(output, 'line', { signal: AbortSignal.timeout(8_000) });
  const decoy = createServer(() => assert.fail('The unrelated listener was contacted'));
  try {
    await new Promise((resolve, reject) => decoy.listen(0, '127.0.0.1', resolve).once('error', reject));
    const report = JSON.parse((await firstLine)[0]);
    const probe = new WindowsQualification(app, process.execPath, started);
    assert.equal((await probe.snapshot({ port: decoy.address().port })).portOwner, null);
    const page = await probe.waitForPage({ port: report.port, origin: 'http://tauri.localhost', timeoutMs: 30_000 });
    assert.equal(page.id, 'owned');
    assert.equal(page.listenerPid, app.pid);
    assert.equal(page.webSocketDebuggerUrl, 'ws://127.0.0.1:' + report.port + '/devtools/page/owned');
    const current = await probe.snapshot();
    const fixtureProcesses = [app.pid, report.owned].map(pid => current.processes.find(p => p.pid === pid));
    assert.ok(fixtureProcesses.every(Boolean), 'The fixture and its started child must both be observed');
    for (const process of fixtureProcesses) {
      assert.ok(process.workingSetBytes > 0);
      assert.ok(process.privateBytes > 0);
      assert.ok(process.cpuMs >= 0);
    }
    app.stdin.end();
    assert.deepEqual(await exit, [0, null]);
    const ended = await probe.waitForExit();
    assert.ok(ended.observed >= current.processes.length);
    assert.equal(ended.exitCode, 0);
    assert.deepEqual(ended.survivors, []);
    console.log(JSON.stringify({ observed: ended.observed, alive: ended.survivors.length, fixture_exit: ended.exitCode }));
  } finally {
    output.close();
    if (app.exitCode === null && app.signalCode === null) app.kill();
    decoy.close();
  }
});
