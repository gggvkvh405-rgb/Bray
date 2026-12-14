/*
 * ByAzen — Baseline benchmark for the CURRENT (Electron/Express) product.
 *
 * Goal (ТЗ §6.1 / Этап 0): establish a reproducible performance baseline of
 * the existing application BEFORE porting, so that the Rust version can later
 * be compared on identical scenarios.
 *
 * This harness measures ONLY local, deterministic behaviours that do not
 * depend on third-party networks (the sandbox has no outbound route to
 * DuckDuckGo/Google/open-meteo). The external-API routes are still probed to
 * record their failure-mode latency — that itself is a documented baseline fact.
 *
 * Usage:  node run-baseline.mjs            (writes results next to this file)
 *         PORT=3180 ITER=20 node run-baseline.mjs
 *
 * No third-party dependencies: Node built-ins only.
 */
import { spawn } from 'node:child_process';
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';

const PORT = process.env.PORT || 3180;
const ITER = parseInt(process.env.ITER || '10', 10);
const HOST = '127.0.0.1';
const BASE = `http://${HOST}:${PORT}`;
const ROOT = path.resolve(path.dirname(new URL(import.meta.url).pathname));

const now = () => Number(process.hrtime.bigint()) / 1e6; // ms

function get(url) {
  return new Promise((resolve) => {
    const t0 = now();
    const req = http.get(url, (res) => {
      // drain
      res.on('data', () => {});
      res.on('end', () => resolve({ ok: true, status: res.statusCode, ms: now() - t0, body: res.statusCode }));
      res.resume();
    });
    req.on('error', (e) => resolve({ ok: false, status: 0, ms: now() - t0, error: String(e && e.code || e) }));
    req.setTimeout(8000, () => { req.destroy(new Error('timeout')); });
  });
}

async function waitForServer(timeoutMs) {
  const t0 = now();
  while (now() - t0 < timeoutMs) {
    const r = await get(`${BASE}/`);
    if (r.ok) return now() - t0;
    await new Promise((r) => setTimeout(r, 150));
  }
  return -1;
}

function readRssPid(pid) {
  try {
    const s = fs.readFileSync(`/proc/${pid}/status`, 'utf8');
    const m = s.match(/VmRSS:\s+(\d+)\s+kB/);
    return m ? parseInt(m[1], 10) : null;
  } catch { return null; }
}

function stats(arr) {
  if (!arr.length) return { n: 0 };
  const s = [...arr].sort((a, b) => a - b);
  const q = (p) => s[Math.min(s.length - 1, Math.floor(p * s.length))];
  const mean = s.reduce((a, b) => a + b, 0) / s.length;
  return { n: s.length, min: s[0], max: s[s.length - 1], mean: +mean.toFixed(2), p50: +q(0.5).toFixed(2), p95: +q(0.95).toFixed(2) };
}

async function main() {
  const result = {
    meta: {
      tool: 'byazen-baseline-harness',
      product: 'ByAzen 1.0.0 (Electron/Express, iframe+proxy)',
      node: process.version,
      platform: `${os.type()} ${os.release()} ${os.arch()}`,
      cpus: os.cpus().length,
      totalMemMB: Math.round(os.totalmem() / 1048576),
      date: new Date().toISOString(),
      note: 'Sandbox has no outbound route to DuckDuckGo/Google/open-meteo; external routes are probed to record failure-mode latency only.',
    },
    startup: {},
    localEndpoints: {},
    externalEndpoints: {},
  };

  console.log(`Spawning server on ${BASE} ...`);
  const srv = spawn('node', ['server.js'], {
    cwd: path.resolve(ROOT, '..', '..'),
    env: { ...process.env, PORT: String(PORT), NODE_ENV: 'benchmark' },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  let bootLog = '';
  srv.stdout.on('data', (d) => (bootLog += d));
  srv.stderr.on('data', (d) => (bootLog += d));

  const tSpawn = now();
  const startToReady = await waitForServer(20000);
  result.startup.coldStartMsToLocalReady = startToReady;
  result.startup.processSpawnToReadyMs = now() - tSpawn;
  result.startup.pid = srv.pid;

  // Local static serving + SPA fallback (deterministic, no external deps)
  const local = [];
  for (let i = 0; i < ITER; i++) local.push((await get(`${BASE}/`)).ms);
  result.localEndpoints.indexHtml = stats(local);

  const spa = [];
  for (let i = 0; i < ITER; i++) spa.push((await get(`${BASE}/some/spa/route`)).ms);
  result.localEndpoints.spaFallback = stats(spa);

  // External-API routes: probe to capture failure-mode latency (sandbox blocks them)
  const extProbes = [
    ['/api/search?q=byazen', 'search'],
    ['/api/suggest?q=by', 'suggest'],
    ['/api/weather', 'weather'],
    ['/proxy?url=' + encodeURIComponent('https://example.com'), 'proxy'],
  ];
  for (const [route, name] of extProbes) {
    const samples = [];
    let failures = 0;
    for (let i = 0; i < Math.min(ITER, 5); i++) {
      const r = await get(`${BASE}${route}`);
      samples.push(r.ms);
      if (!r.ok) failures++;
    }
    result.externalEndpoints[name] = {
      ...stats(samples),
      reachable: failures < samples.length,
      failures,
      note: failures === samples.length ? 'UNREACHABLE in sandbox (no outbound route) — baseline cannot measure real latency here' : 'partial',
    };
  }

  // Memory (RSS of the node server process)
  const rssKb = readRssPid(srv.pid);
  result.startup.serverRssMB = rssKb ? +(rssKb / 1024).toFixed(1) : null;

  srv.kill('SIGTERM');
  await new Promise((r) => setTimeout(r, 400));
  try { srv.kill('SIGKILL'); } catch {}

  const outDir = path.join(ROOT, 'results');
  fs.mkdirSync(outDir, { recursive: true });
  const stamp = new Date().toISOString().slice(0, 10);
  const file = path.join(outDir, `${stamp}.json`);
  fs.writeFileSync(file, JSON.stringify(result, null, 2));

  console.log('\n================ BASELINE RESULTS ================');
  console.log(JSON.stringify(result, null, 2));
  console.log(`\nWritten to ${file}`);
}

main().catch((e) => { console.error(e); process.exit(1); });
