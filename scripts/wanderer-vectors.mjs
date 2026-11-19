#!/usr/bin/env node
// Records the wanderer's reference vectors from the owner's prototype (FR-WAN, `wan_geometry_port`).
//
// Usage:
//   env -i PATH=/opt/homebrew/bin:/usr/bin:/bin node scripts/wanderer-vectors.mjs <prototype.html> <out.json>
//
// The prototype is treated as DATA. Only the sources of the methods drawMan, head, cap, shoe,
// hand, pt and ease are cut out of its x-dc script and evaluated in a `node:vm` context that
// holds nothing but the JS built-ins (no require, process, fetch, timers, DOM). `Math.random` is
// stubbed to throw. The 2D context is a recording mock: it tracks the transform stack, lineWidth,
// globalAlpha and clip, and flattens every path into canvas-coordinate polylines. Flattening
// rules (shared with crates/inkterm-render/src/wanderer.rs, `flatten`):
//   - quadraticCurveTo: 16 segments, points at t = i/16, i = 1..=16
//   - arc/ellipse: sweep = min(a1 - a0, 2 pi), n = max(1, ceil(sweep / 2 pi * 32)) segments,
//     points at a0 + sweep * i / n, i = 0..=n; a current subpath gets a line to the start
//   - rect: the 4 corners, closed; closePath appends the subpath start point
// No network, no file access other than the two arguments.

import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import vm from 'node:vm';

const EXPECTED_SHA256 = 'dfeef56a648c5f50847e6bfe41f432c7b9732ab70638a13f5d1934a2c03bce16';
const METHODS = ['ease', 'pt', 'cap', 'shoe', 'hand', 'head', 'drawMan'];
const TIMES = [1.0, 4.5, 7.0];
const QUAD_STEPS = 16;
const ARC_STEPS_PER_TURN = 32;
const TAU = Math.PI * 2;

const [protoPath, outPath] = process.argv.slice(2);
if (!protoPath || !outPath) {
  console.error('usage: wanderer-vectors.mjs <prototype.html> <out.json>');
  process.exit(2);
}

const html = readFileSync(protoPath);
const sha = createHash('sha256').update(html).digest('hex');
if (sha !== EXPECTED_SHA256) {
  console.error(`prototype sha256 mismatch: ${sha}`);
  process.exit(1);
}

// The x-dc script: <script type="text/x-dc" data-dc-script ...> ... </script>.
const text = html.toString('utf8');
const m = /<script type="text\/x-dc" data-dc-script[^>]*>([\s\S]*?)<\/script>/.exec(text);
if (!m) throw new Error('x-dc script not found');
const lines = m[1].split('\n');

// Method sources: a line "  name(args) {" up to the next line that is exactly "  }" (or the
// same line for a one-line method).
function methodSource(name) {
  const re = new RegExp(`^  ${name}\\([^)]*\\) \\{`);
  const starts = lines.flatMap((l, i) => (re.test(l) ? [i] : []));
  if (starts.length !== 1) throw new Error(`method ${name}: ${starts.length} definitions`);
  if (lines[starts[0]].endsWith('}')) return lines[starts[0]]; // one-line method
  const out = [];
  for (let i = starts[0]; i < lines.length; i++) {
    out.push(lines[i]);
    if (lines[i] === '  }') return out.join('\n');
  }
  throw new Error(`method ${name}: no end`);
}

const sources = METHODS.map(methodSource);
const ctx = vm.createContext(Object.create(null), { codeGeneration: { strings: false, wasm: false } });
vm.runInContext(
  "Math.random = function () { throw new Error('Math.random is not allowed'); };",
  ctx,
);
const man = vm.runInContext(`({\n${sources.join(',\n')}\n})`, ctx, { filename: 'prototype-methods.js' });

// 2D context mock.
const mul = (a, b) => [
  a[0] * b[0] + a[2] * b[1], a[1] * b[0] + a[3] * b[1],
  a[0] * b[2] + a[2] * b[3], a[1] * b[2] + a[3] * b[3],
  a[0] * b[4] + a[2] * b[5] + a[4], a[1] * b[4] + a[3] * b[5] + a[5],
];

function makeRecorder() {
  let st = { m: [1, 0, 0, 1, 0, 0], lineWidth: 1, globalAlpha: 1, strokeStyle: '#000', fillStyle: '#000', clip: null };
  const stack = [];
  const ops = [];
  const clips = [];
  let subs = [];
  let cur = null;
  const tp = (x, y) => [st.m[0] * x + st.m[2] * y + st.m[4], st.m[1] * x + st.m[3] * y + st.m[5]];
  const start = (p) => { cur = [p]; subs.push(cur); };
  const alphaOf = (style) => {
    const r = /^rgba\(\s*255\s*,\s*255\s*,\s*255\s*,\s*([0-9.]+)\s*\)$/.exec(style);
    if (!r) throw new Error(`unsupported style ${style}`);
    return Number(r[1]);
  };
  const ellipse = (cx, cy, rx, ry, rot, a0, a1) => {
    if (rot !== 0) throw new Error('rotated ellipse not supported');
    const sweep = Math.min(a1 - a0, TAU);
    if (!(sweep >= 0)) throw new Error('negative arc sweep not supported');
    const n = Math.max(1, Math.ceil((sweep / TAU) * ARC_STEPS_PER_TURN));
    for (let i = 0; i <= n; i++) {
      const a = a0 + (sweep * i) / n;
      const p = tp(cx + rx * Math.cos(a), cy + ry * Math.sin(a));
      if (i === 0 && !cur) start(p); else cur.push(p);
    }
  };
  const record = (op, style) => ({
    op,
    lineWidth: st.lineWidth,
    alpha: st.globalAlpha,
    colorAlpha: alphaOf(style),
    clip: st.clip,
    transform: [...st.m],
    paths: subs.map((s) => s.map((p) => [...p])),
  });
  const api = {
    save() { stack.push({ ...st, m: [...st.m] }); },
    restore() { st = stack.pop(); },
    translate(x, y) { st.m = mul(st.m, [1, 0, 0, 1, x, y]); },
    scale(x, y) { st.m = mul(st.m, [x, 0, 0, y, 0, 0]); },
    rotate(a) { const c = Math.cos(a), s = Math.sin(a); st.m = mul(st.m, [c, s, -s, c, 0, 0]); },
    beginPath() { subs = []; cur = null; },
    moveTo(x, y) { start(tp(x, y)); },
    lineTo(x, y) { const p = tp(x, y); if (!cur) start(p); else cur.push(p); },
    quadraticCurveTo(cx, cy, x, y) {
      const c = tp(cx, cy), e = tp(x, y);
      if (!cur) start(c);
      const p0 = cur[cur.length - 1];
      for (let i = 1; i <= QUAD_STEPS; i++) {
        const t = i / QUAD_STEPS, u = 1 - t;
        cur.push([u * u * p0[0] + 2 * u * t * c[0] + t * t * e[0], u * u * p0[1] + 2 * u * t * c[1] + t * t * e[1]]);
      }
    },
    arc(x, y, r, a0, a1) { ellipse(x, y, r, r, 0, a0, a1); },
    ellipse,
    rect(x, y, w, h) {
      const s = [tp(x, y), tp(x + w, y), tp(x + w, y + h), tp(x, y + h)];
      s.push([...s[0]]);
      subs.push(s);
      cur = null;
    },
    closePath() { if (cur) { cur.push([...cur[0]]); cur = null; } },
    stroke() { ops.push(record('stroke', st.strokeStyle)); },
    fill() { ops.push(record('fill', st.fillStyle)); },
    clip() {
      clips.push({ paths: subs.map((s) => s.map((p) => [...p])) });
      st.clip = clips.length - 1;
    },
  };
  // Null prototypes (object and methods): `constructor.constructor` cannot reach the host realm.
  for (const f of Object.values(api)) Object.setPrototypeOf(f, null);
  Object.setPrototypeOf(api, null);
  const accessors = ['lineWidth', 'globalAlpha', 'strokeStyle', 'fillStyle'];
  const inert = new Set(['lineCap', 'lineJoin', 'shadowColor', 'shadowBlur']);
  const proxy = new Proxy(api, {
    get(t, k) {
      if (accessors.includes(k)) return st[k];
      if (Object.hasOwn(t, k)) return t[k];
      throw new Error(`unsupported canvas member ${String(k)}`);
    },
    set(t, k, v) {
      if (accessors.includes(k)) { st[k] = v; return true; }
      if (inert.has(k)) return true;
      throw new Error(`unsupported canvas property ${String(k)}`);
    },
  });
  return { proxy, ops, clips, depth: () => stack.length };
}

const frames = TIMES.map((T) => {
  const rec = makeRecorder();
  man.cycle = T;
  man.blink = false;
  man.drawMan(rec.proxy);
  if (rec.depth() !== 0) throw new Error('unbalanced save/restore');
  return { t: T, ops: rec.ops, clips: rec.clips };
});

writeFileSync(outPath, `${JSON.stringify({
  source_sha256: sha,
  anchor: { right: 920, bottom: 600 },
  flatten: { quad_steps: QUAD_STEPS, arc_steps_per_turn: ARC_STEPS_PER_TURN },
  frames,
})}\n`);
console.log(`wrote ${outPath}: ${frames.map((f) => `T=${f.t} ${f.ops.length} ops ${f.clips.length} clips`).join(', ')}`);
