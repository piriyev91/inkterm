#!/usr/bin/env node
// Records Father Frost's reference poses from the owner's prototype (FR-WAN, `wan_pose_port`).
//
// Usage:
//   env -i PATH=/opt/homebrew/bin:/usr/bin:/bin node scripts/santa-vectors.mjs <prototype.html> <out.json>
//
// The prototype is treated as DATA. Only the pure motion functions are cut out of its script
// (the constant lines `const rad=`, `const P=`, `const GR=`, `let keys=`, `const XW=` and the
// functions ik, legs, fallPose, build, sample, foot, walkPose, hand) and evaluated in a `node:vm`
// context that holds nothing but the JS built-ins (no require, process, fetch, timers, DOM).
// `Math.random` is stubbed to throw. The recorded values use the prototype's own constants
// (Y0 = -260, GR = 530, so its fall time TF); the Rust port is called with the same fall.
//
// The walk's feet are state in the prototype, updated once per animation frame; the driver steps
// it at 240 Hz from the walk start (their values do not depend on the frame times as long as
// every step is seen, which the Rust port relies on). No network, no file access other than the
// two arguments.

import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import vm from 'node:vm';

const EXPECTED_SHA256 = '256bde5b4d9389f7e6f7e0b9c7b6aabd6a3959de45af4b74c95f0f97b72c1742';
const CONST_LINES = ['const rad=', 'const P=', 'const GR=', 'let keys=', 'const XW='];
const FUNCTIONS = ['ik', 'legs', 'fallPose', 'build', 'sample', 'foot', 'walkPose', 'hand'];

const [protoPath, outPath] = process.argv.slice(2);
if (!protoPath || !outPath) {
  console.error('usage: santa-vectors.mjs <prototype.html> <out.json>');
  process.exit(2);
}

const html = readFileSync(protoPath);
const sha = createHash('sha256').update(html).digest('hex');
if (sha !== EXPECTED_SHA256) {
  console.error(`prototype sha256 mismatch: ${sha}`);
  process.exit(1);
}

const text = html.toString('utf8');
const m = /<script>([\s\S]*?)<\/script>/.exec(text);
if (!m) throw new Error('script not found');
const lines = m[1].split('\n');

function constLine(prefix) {
  const hits = lines.filter((l) => l.startsWith(prefix));
  if (hits.length !== 1) throw new Error(`${prefix}: ${hits.length} lines`);
  return hits[0];
}

// A function from the line "function name(" until its braces balance.
function functionSource(name) {
  const starts = lines.flatMap((l, i) => (l.startsWith(`function ${name}(`) ? [i] : []));
  if (starts.length !== 1) throw new Error(`function ${name}: ${starts.length} definitions`);
  const out = [];
  let depth = 0;
  for (let i = starts[0]; i < lines.length; i++) {
    out.push(lines[i]);
    for (const ch of lines[i]) {
      if (ch === '{') depth++;
      if (ch === '}') depth--;
    }
    if (depth === 0) return out.join('\n');
  }
  throw new Error(`function ${name}: unbalanced`);
}

const source = [...CONST_LINES.map(constLine), ...FUNCTIONS.map(functionSource)].join('\n');

const driver = `
const fallTimes = [0, 0.25, 0.5, 0.75, 0.95];
const groundTaus = [0, 0.03, 0.07, 0.15, 0.3, 0.5, 0.8, 1.2, 1.9, 2.5, 3.0, 3.3, 3.6, 4.0,
  4.6, 5.0, 5.5, 5.6, 5.9, 6.2, 6.6, 6.9, 7.2, 7.45, 7.6, 7.9, 8.1, 8.2, 9.0];
const walkSteps = [0, 12, 60, 120, 180, 240, 300, 360, 420, 500, 600, 700, 800, 900, 984];
const pick = (p) => P.map((k) => p[k]);
const out = { tf: TF, fall: [], ground: [], walk: [] };
for (const t of fallTimes) out.fall.push({ t, p: pick(fallPose(t)) });
const k0 = fallPose(TF);
k0.y = -9;
k0.x = xL;
build(k0);
for (const tau of groundTaus) {
  const p = sample(tau);
  out.ground.push({ tau, p: pick(p), hand: [hand(p).x, hand(p).y] });
}
const b = sample(TW);
W = { b, xs: b.x, ys: b.y, near: { x: NX, swing: false }, far: { x: FX, swing: false } };
const want = new Set(walkSteps);
for (let i = 0; i <= walkSteps[walkSteps.length - 1]; i++) {
  const t = i / 240;
  const p = walkPose(t);
  if (want.has(i)) out.walk.push({ t, p: pick(p) });
}
out;
`;

const context = vm.createContext(Object.create(null));
vm.runInContext('Math.random = () => { throw new Error("Math.random"); };', context);
const result = vm.runInContext(`${source}\n${driver}`, context, { timeout: 5000 });
const json = JSON.stringify({ source_sha256: sha, ...JSON.parse(JSON.stringify(result)) });
writeFileSync(outPath, `${json}\n`);
console.log(`wrote ${outPath} (sha256 ${sha})`);
