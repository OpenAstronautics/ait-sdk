'use strict';
const { ChildProcess, execFile } = require('node:child_process');
const { join, win32 } = require('node:path');
const { setTimeout: delay } = require('node:timers/promises');
const { promisify } = require('node:util');

const execute = promisify(execFile);
const script = join(__dirname, 'windows-processes.ps1');
const tickEpoch = 621355968000000000n;
const key = ({ pid, startTicks }) => pid + ':' + startTicks;

async function powershell(args, timeout = 20_000) {
  const { stdout } = await execute('pwsh.exe', ['-NoProfile', '-File', script, ...args], {
    windowsHide: true,
    timeout: Math.ceil(timeout),
    maxBuffer: 256 * 1024,
  });
  return JSON.parse(stdout);
}

async function getPages(port, timeout) {
  const response = await fetch('http://127.0.0.1:' + port + '/json/list', {
    redirect: 'error',
    signal: AbortSignal.timeout(Math.ceil(timeout)),
  });
  if (!response.ok) {
    await response.body?.cancel();
    throw new Error('DevTools returned HTTP ' + response.status);
  }
  const reader = response.body.getReader();
  const chunks = [];
  let size = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.length;
      if (size > 128 * 1024) throw new Error('DevTools response exceeded the size limit');
      chunks.push(Buffer.from(value));
    }
  } finally {
    await reader.cancel().catch(() => {});
  }
  const decoded = JSON.parse(Buffer.concat(chunks).toString('utf8'));
  if (!Array.isArray(decoded)) throw new Error('DevTools returned an invalid page list');
  return decoded;
}

function parseUrl(value) {
  if (typeof value !== 'string') return null;
  try { return new URL(value); } catch { return null; }
}

function matchingPage(pages, origin, port) {
  const matches = [];
  for (const page of pages) {
    if (page?.type !== 'page' || !/^[A-Za-z0-9_-]+$/.test(page?.id ?? '')) continue;
    const address = parseUrl(page.url);
    const channel = parseUrl(page.webSocketDebuggerUrl);
    if (address?.origin !== origin || address.username || address.password || !channel) continue;
    if (channel.origin !== 'ws://127.0.0.1:' + port ||
        channel.pathname !== '/devtools/page/' + page.id ||
        channel.username || channel.password || channel.search || channel.hash) continue;
    matches.push({ id: page.id, webSocketDebuggerUrl: channel.href });
  }
  if (matches.length > 1) throw new Error('DevTools target is ambiguous');
  return matches[0] ?? null;
}

class WindowsQualification {
  constructor(child, executable, earliestUnixMs) {
    if (!(child instanceof ChildProcess) || !Number.isSafeInteger(child.pid) || child.pid <= 0) throw new TypeError('Expected a launched process');
    const normalized = win32.normalize(executable);
    if (!/^[A-Za-z]:\\/.test(normalized) || !Number.isSafeInteger(earliestUnixMs)) {
      throw new TypeError('Expected a verified local executable and pre-launch timestamp');
    }
    this.child = child;
    this.executable = normalized;
    this.minimumTicks = BigInt(earliestUnixMs) * 10_000n + tickEpoch;
    this.observed = new Map();
    this.root = null;
  }

  async snapshot({ port = 0, timeoutMs = 20_000 } = {}) {
    if (!Number.isInteger(port) || port < 0 || port > 65_535) throw new TypeError('Invalid loopback port');
    if (this.child.exitCode !== null || this.child.signalCode !== null) {
      return { found: false, processes: [], portOwner: null };
    }
    const sample = await powershell([
      '-Mode', 'Snapshot', '-RootPid', String(this.child.pid),
      '-RootPath', this.executable, '-Port', String(port),
    ], timeoutMs);
    if (!sample.found) return sample;
    const root = sample.processes.find(entry => entry.pid === this.child.pid);
    if (!root || BigInt(root.startTicks) < this.minimumTicks || (this.root && key(root) !== key(this.root))) {
      throw new Error('Root PID does not identify the launched process');
    }
    this.root = root;
    for (const entry of sample.processes) this.observed.set(key(entry), entry);
    return sample;
  }

  async waitForPage({ port, origin, timeoutMs = 30_000 }) {
    if (!Number.isInteger(port) || port < 1 || port > 65_535 ||
        !Number.isInteger(timeoutMs) || timeoutMs <= 0 ||
        !origin || parseUrl(origin)?.origin !== origin || !/^https?:\/\//.test(origin)) {
      throw new TypeError('Expected an exact target origin, loopback port, and timeout');
    }
    const until = performance.now() + timeoutMs;
    let diagnostic = 'the process tree did not own the loopback listener';
    while (performance.now() < until) {
      if (this.child.exitCode !== null || this.child.signalCode !== null) {
        throw new Error('The application exited before DevTools was ready');
      }
      const sample = await this.snapshot({ port, timeoutMs: Math.min(20_000, Math.max(1, until - performance.now())) });
      if (sample.portOwner) {
        diagnostic = 'the owned listener did not return the expected page';
        try {
          const remaining = until - performance.now();
          if (remaining <= 0) break;
          const pages = await getPages(port, Math.min(2_000, remaining));
          const page = matchingPage(pages, origin, port);
          if (page) {
            const observed = await this.snapshot({
              port, timeoutMs: Math.min(20_000, Math.max(1, until - performance.now())),
            });
            if (observed.portOwner === sample.portOwner) return { ...page, listenerPid: sample.portOwner };
            diagnostic = 'DevTools listener ownership changed during the handshake';
          }
        } catch (error) {
          diagnostic = error instanceof Error ? error.message : diagnostic;
        }
      }
      await delay(Math.min(250, Math.max(0, until - performance.now())));
    }
    throw new Error('DevTools readiness timed out: ' + diagnostic);
  }

  async waitForExit({ timeoutMs = 15_000 } = {}) {
    if (!Number.isInteger(timeoutMs) || timeoutMs <= 0) throw new TypeError('Invalid exit timeout');
    if (!this.root) throw new Error('No identity snapshot exists for this run');
    const until = performance.now() + timeoutMs;
    const tracked = [...this.observed.values()];
    let checks = [];
    do {
      checks = [];
      for (let offset = 0; offset < tracked.length; offset += 24) {
        const records = tracked.slice(offset, offset + 24).map(({ pid, startTicks, path }) => ({ pid, startTicks, path }));
        const input = Buffer.from(JSON.stringify(records), 'utf8').toString('base64');
        const remaining = until - performance.now();
        if (remaining <= 0) throw new Error('Timed out checking the complete process-identity set');
        checks.push(...await powershell(['-Mode', 'Check', '-RecordsBase64', input], Math.min(20_000, remaining)));
      }
      if (checks.length !== tracked.length) throw new Error('Identity check was incomplete');
      if (checks.every(row => row.state === 'EXITED')) break;
      await delay(Math.min(300, Math.max(0, until - performance.now())));
    } while (performance.now() < until);
    return {
      root: this.root,
      observed: tracked.length,
      survivors: checks.filter(row => row.state !== 'EXITED'),
      exitCode: this.child.exitCode,
      signal: this.child.signalCode,
    };
  }
}

module.exports = { WindowsQualification };
