#!/usr/bin/env node
// Bakes the After Effects expressions of the owner's "Bouncy Fail" Lottie into plain keyframes, so a
// renderer that ignores expressions (velato 0.12) still shows the bounce.
//
// Usage:
//   env -i PATH=/opt/homebrew/bin:/usr/bin:/bin node scripts/lottie-bake-fail.mjs <source.json> <out.json>
//   add `--dump` as a third argument to print every expression verbatim.
//
// The source is treated as DATA and never modified. The 8 expressions (layers "Circle 2" and
// "Circle 1", properties o/r/p/s) are all the same "Bounce & Drop" inertial-bounce / bounce-back
// script and differ only in the effect-parameter indices they read. The effect panel (`ef`) decides
// which branch runs:
//   - scale s: "Enable Inertial Bounce" = 1, global inertial = 0 -> inertial bounce on the
//     scale parameters (amp, freq, decay). This is the only expression with a visible effect.
//   - o, r, p: both enable flags = 0 -> `$bm_rt = value` (the expression is the identity).
// Inertial bounce, as written in the script (t and key times in seconds, v = velocity per second):
//   n = index of the nearest key, minus 1 if that key lies after `time` (0 = before the first key)
//   t = time - key(n).time                       (n > 0 and t < 1, otherwise the result is `value`)
//   v = velocityAtTime(key(n).time - frameDuration / 10)
//   result = value + v * amp * sin(freq * t * 2 pi) / exp(decay * t)
// `value` is the keyframe-interpolated value (per-component cubic bezier easing, as Bodymovin
// stores it); velocityAtTime is its analytic derivative (0 outside the keyframe range). The
// bounce-back branch is not enabled anywhere in this file; the bake refuses to run if it ever is.
// No network, no file access other than the two arguments.
//
// Self-check: every baked frame of every baked property is compared with a second evaluation that
// runs the ORIGINAL expression text in a `node:vm` context holding nothing but the built-ins and
// a stub of the AE expression API; all other expressions are checked to evaluate to `value`.

import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname } from 'node:path';
import vm from 'node:vm';

const EXPECTED_SHA256 = 'cbd7a6b064bb19826018df09317782261d36cbd39b6b792a42912eb81618943e';
const EFFECT_NAME = 'Bounce & Drop - ukramedia.com';
const BAKED_LAYERS = ['Circle 2', 'Circle 1'];
const TOL = 1e-4;

const [, , srcPath, outPath, flag] = process.argv;
if (!srcPath || !outPath) {
  console.error('usage: lottie-bake-fail.mjs <source.json> <out.json> [--dump]');
  process.exit(1);
}

const raw = readFileSync(srcPath);
const sha = createHash('sha256').update(raw).digest('hex');
if (sha !== EXPECTED_SHA256) {
  console.error(`source sha256 mismatch: got ${sha}, expected ${EXPECTED_SHA256}`);
  process.exit(1);
}
const src = JSON.parse(raw.toString('utf8'));
const doc = JSON.parse(raw.toString('utf8'));
const FPS = src.fr;
const FRAME_DUR = 1 / FPS;
const FIRST = src.ip;
const LAST = src.op - 1;

// ---- evaluation of the keyframed `value` ---------------------------------------------------------

const asArr = (v) => (Array.isArray(v) ? v : [v]);

// Cubic bezier through (0,0), (o.x,o.y), (i.x,i.y), (1,1): x(tau) -> y(tau), plus dy/dx.
function easeAt(ox, oy, ix, iy, u) {
  const bx = (tau) => 3 * (1 - tau) ** 2 * tau * ox + 3 * (1 - tau) * tau ** 2 * ix + tau ** 3;
  const by = (tau) => 3 * (1 - tau) ** 2 * tau * oy + 3 * (1 - tau) * tau ** 2 * iy + tau ** 3;
  const dbx = (tau) =>
    3 * (1 - tau) ** 2 * ox + 6 * (1 - tau) * tau * (ix - ox) + 3 * tau ** 2 * (1 - ix);
  const dby = (tau) =>
    3 * (1 - tau) ** 2 * oy + 6 * (1 - tau) * tau * (iy - oy) + 3 * tau ** 2 * (1 - iy);
  let lo = 0;
  let hi = 1;
  let tau = u;
  for (let k = 0; k < 200; k++) {
    tau = (lo + hi) / 2;
    if (bx(tau) < u) lo = tau;
    else hi = tau;
  }
  const d = dbx(tau);
  return { y: by(tau), slope: Math.abs(d) < 1e-12 ? 0 : dby(tau) / d };
}

// Keyframes of an animated property as {t (frames), s (array), o, i}; the last key has no o/i.
const keysOf = (prop) => prop.k.map((k) => ({ t: k.t, s: asArr(k.s), o: k.o, i: k.i }));

// Value and per-second derivative of the keyframed property at `time` seconds.
function sample(prop, time) {
  if (!prop.a) return { v: prop.k, d: Array.isArray(prop.k) ? prop.k.map(() => 0) : 0 };
  const ks = keysOf(prop);
  const f = time * FPS;
  const scalar = !Array.isArray(prop.k[0].s);
  let v;
  let d;
  if (f <= ks[0].t) {
    v = ks[0].s.slice();
    d = v.map(() => 0);
  } else if (f >= ks[ks.length - 1].t) {
    v = ks[ks.length - 1].s.slice();
    d = v.map(() => 0);
  } else {
    let n = 0;
    while (ks[n + 1].t <= f) n++;
    const a = ks[n];
    const b = ks[n + 1];
    const u = (f - a.t) / (b.t - a.t);
    v = [];
    d = [];
    a.s.forEach((s0, c) => {
      const e = easeAt(a.o.x[c % a.o.x.length], a.o.y[c % a.o.y.length],
        a.i.x[c % a.i.x.length], a.i.y[c % a.i.y.length], u);
      v.push(s0 + (b.s[c] - s0) * e.y);
      d.push(((b.s[c] - s0) * e.slope) / ((b.t - a.t) / FPS));
    });
  }
  return scalar ? { v: v[0], d: d[0] } : { v, d };
}

// ---- the inertial bounce, as written in the expression -------------------------------------------

function effectValues(layer) {
  const eff = layer.ef.find((e) => e.nm === EFFECT_NAME);
  const m = new Map();
  for (const p of eff.ef) if (p.v) m.set(p.v.ix, p.v.k);
  return (idx) => m.get(idx);
}

// Parameter indices per property: [inertial, bounceBack, amp, freq, decay]
const PARAMS = { p: [2, 3, 5, 6, 7], s: [16, 17, 19, 20, 21], r: [30, 31, 33, 34, 35], o: [44, 45, 47, 48, 49] };
const GLOBAL = { inertial: 58, amp: 59, freq: 60, decay: 61, bounceBack: 64 };

function bounceAt(prop, params, eff, time) {
  const [iIn, iBack, iAmp, iFreq, iDecay] = params;
  const { v: value } = sample(prop, time);
  if (eff(iIn) !== 1) {
    if (eff(iBack) === 1 || eff(GLOBAL.bounceBack) === 1) throw new Error('bounce-back branch enabled');
    return value; // the expression falls through to `$bm_rt = value`
  }
  const ks = prop.a ? prop.k : [];
  let n = 0;
  if (ks.length > 0) {
    // nearestKey(time).index (1-based); ties resolve to the earlier key like the script's `>` test
    let best = 0;
    ks.forEach((k, idx) => {
      if (Math.abs(k.t / FPS - time) < Math.abs(ks[best].t / FPS - time)) best = idx;
    });
    n = best + 1;
    if (ks[n - 1].t / FPS > time) n--;
  }
  const t = n === 0 ? 0 : time - ks[n - 1].t / FPS;
  if (!(n > 0 && t < 1)) return value;
  const { d: v } = sample(prop, ks[n - 1].t / FPS - FRAME_DUR / 10);
  const g = eff(GLOBAL.inertial) === 1;
  const amp = eff(g ? GLOBAL.amp : iAmp);
  const freq = eff(g ? GLOBAL.freq : iFreq);
  const decay = eff(g ? GLOBAL.decay : iDecay);
  const k = (amp * Math.sin(freq * t * 2 * Math.PI)) / Math.exp(decay * t);
  return Array.isArray(value) ? value.map((x, c) => x + v[c] * k) : value + v * k;
}

// ---- independent evaluation: run the original expression text in a vm ----------------------------

function runExpression(expr, prop, eff, time) {
  const ks = prop.a ? prop.k : [];
  const sum = (a, b) => (Array.isArray(a) ? a.map((x, i) => x + (Array.isArray(b) ? b[i] : b)) : Array.isArray(b) ? b.map((x) => x + a) : a + b);
  const sub = (a, b) => (Array.isArray(a) ? a.map((x, i) => x - (Array.isArray(b) ? b[i] : b)) : a - b);
  const mul = (a, b) => (Array.isArray(a) ? a.map((x) => x * b) : Array.isArray(b) ? b.map((x) => x * a) : a * b);
  const div = (a, b) => (Array.isArray(a) ? a.map((x) => x / b) : a / b);
  const keyTime = (n) => ks[n - 1].t / FPS;
  const sb = {
    $bm_sum: sum, $bm_sub: sub, $bm_mul: mul, $bm_div: div,
    $bm_neg: (a) => (Array.isArray(a) ? a.map((x) => -x) : -a),
    $bm_isInstanceOfArray: Array.isArray,
    Math,
    time,
    thisComp: { frameDuration: FRAME_DUR },
    value: sample(prop, time).v,
    numKeys: ks.length,
    effect: () => (i) => eff(i),
    key: (n) => ({ time: keyTime(n) }),
    nearestKey: (tm) => {
      let best = 0;
      ks.forEach((k, idx) => {
        if (Math.abs(k.t / FPS - tm) < Math.abs(ks[best].t / FPS - tm)) best = idx;
      });
      return { index: best + 1 };
    },
    velocityAtTime: (tm) => sample(prop, tm).d,
    length: (a) => Math.hypot(...asArr(a)),
    normalize: (a) => a,
  };
  const ctx = vm.createContext(sb, { codeGeneration: { strings: false, wasm: false } });
  vm.runInContext(expr + '\n;this.__out = $bm_rt;', ctx, { timeout: 1000 });
  return ctx.__out;
}

// ---- walk, dump, bake ----------------------------------------------------------------------------

const exprs = [];
for (const layer of src.layers) {
  for (const k of ['o', 'r', 'p', 's']) {
    const prop = layer.ks[k];
    if (typeof prop.x === 'string') exprs.push({ layer: layer.nm, k, expr: prop.x });
  }
}
if (flag === '--dump' || process.env.DUMP) {
  for (const e of exprs) console.log(`=== ${e.layer} / ${e.k}\n${e.expr}`);
}
console.log(`expressions: ${exprs.length}`);

const cmp = (a, b) => {
  const A = asArr(a);
  const B = asArr(b);
  return Math.max(...A.map((x, i) => Math.abs(x - B[i])));
};
const round = (x) => Math.round(x * 1e6) / 1e6;
const report = [];
let maxErr = 0;
let checked = 0;
const baked = [];

for (const layer of doc.layers) {
  if (!BAKED_LAYERS.includes(layer.nm)) continue;
  const eff = effectValues(layer);
  console.log(`${layer.nm}: effect values ${JSON.stringify(Object.fromEntries(
    Object.entries(PARAMS).map(([k, p]) => [k, { inertial: eff(p[0]), bounceBack: eff(p[1]), amp: eff(p[2]), freq: eff(p[3]), decay: eff(p[4]) }])))}`);
  console.log(`${layer.nm}: global inertial ${eff(GLOBAL.inertial)}, global bounce back ${eff(GLOBAL.bounceBack)} (${GLOBAL.amp}/${GLOBAL.freq}/${GLOBAL.decay} = ${eff(GLOBAL.amp)}/${eff(GLOBAL.freq)}/${eff(GLOBAL.decay)})`);
  for (const k of ['o', 'r', 'p', 's']) {
    const prop = layer.ks[k];
    const orig = src.layers.find((l) => l.nm === layer.nm).ks[k];
    const params = PARAMS[k];
    if (typeof prop.x !== 'string') throw new Error(`${layer.nm}/${k}: no expression`);
    const active = eff(params[0]) === 1;
    // cross-check of the hand-written math against the original expression text, every frame
    for (let f = FIRST; f <= LAST; f++) {
      const time = f / FPS;
      const a = bounceAt(orig, params, eff, time);
      const b = runExpression(prop.x, orig, eff, time);
      const err = cmp(a, b);
      maxErr = Math.max(maxErr, err);
      checked++;
      if (err > TOL) throw new Error(`${layer.nm}/${k} frame ${f}: math ${a} vs expression ${b}`);
    }
    delete prop.x;
    if (!active) continue; // identity expression: the static or keyframed value stays as is
    const keys = [];
    for (let f = FIRST; f <= LAST; f++) {
      const s = asArr(bounceAt(orig, params, eff, f / FPS)).map(round);
      const key = f === LAST ? { t: f, s } : {
        i: { x: s.map(() => 1), y: s.map(() => 1) },
        o: { x: s.map(() => 0), y: s.map(() => 0) },
        t: f,
        s,
      };
      keys.push(key);
    }
    prop.a = 1;
    prop.k = keys;
    baked.push({ layer: layer.nm, k, keys });
  }
  delete layer.ef;
}

mkdirSync(dirname(outPath), { recursive: true });
const out = JSON.stringify(doc);
writeFileSync(outPath, out);

// ---- self-check on the written file --------------------------------------------------------------

const back = JSON.parse(readFileSync(outPath, 'utf8'));
let xCount = 0;
let efCount = 0;
(function walk(o) {
  if (Array.isArray(o)) o.forEach(walk);
  else if (o && typeof o === 'object') {
    for (const [k, v] of Object.entries(o)) {
      if (k === 'x' && typeof v === 'string') xCount++;
      if (k === 'ef') efCount++;
      walk(v);
    }
  }
})(back);
if (xCount !== 0 || efCount !== 0) throw new Error(`leftover x=${xCount} ef=${efCount}`);

// Everything except the baked props and the removed ef/x is identical to the source.
const stripped = JSON.parse(raw.toString('utf8'));
for (const layer of stripped.layers) {
  for (const k of ['o', 'r', 'p', 's']) delete layer.ks[k].x;
  delete layer.ef;
}
const backCmp = JSON.parse(JSON.stringify(back));
for (const layer of backCmp.layers) {
  const s = stripped.layers.find((l) => l.nm === layer.nm);
  for (const k of ['o', 'r', 'p', 's']) {
    if (baked.some((b) => b.layer === layer.nm && b.k === k)) {
      delete layer.ks[k];
      delete s.ks[k];
    }
  }
}
if (JSON.stringify(backCmp) !== JSON.stringify(stripped)) throw new Error('unexpected difference outside the baked properties');

// Baked values vs expression evaluation (5 sample frames per property, reported) and original keys.
const samples = [0, 12, 21, 36, 57];
for (const b of baked) {
  const origProp = src.layers.find((l) => l.nm === b.layer).ks[b.k];
  const eff = effectValues(src.layers.find((l) => l.nm === b.layer));
  const bakedProp = back.layers.find((l) => l.nm === b.layer).ks[b.k];
  for (const f of samples) {
    const want = runExpression(origProp.x, origProp, eff, f / FPS);
    const got = bakedProp.k[f].s;
    const err = cmp(want, got);
    console.log(`check ${b.layer}/${b.k} frame ${f}: baked ${JSON.stringify(got)} expr ${JSON.stringify(asArr(want).map(round))} err ${err.toExponential(2)}`);
    if (err > TOL || bakedProp.k[f].t !== f) throw new Error('baked value mismatch');
  }
  // original keyframe values survive on the original key frames (the bounce is 0 at t = 0)
  for (const k of origProp.k) {
    const got = bakedProp.k[k.t];
    if (Number.isInteger(k.t) && cmp(got.s, k.s) > 1e-9) throw new Error(`key ${k.t} changed`);
  }
  // before the first key the bounce is off
  const first = origProp.k[0];
  for (let f = FIRST; f <= first.t; f++) {
    if (cmp(bakedProp.k[f].s, first.s) > 1e-9) throw new Error(`pre-first-key frame ${f} changed`);
  }
  // after the bounce settles (t >= 1 s past the last key) the last keyframe value is back
  const lastKey = origProp.k[origProp.k.length - 1];
  for (let f = lastKey.t + FPS; f <= LAST; f++) {
    if (cmp(bakedProp.k[f].s, lastKey.s) > 1e-9) throw new Error(`settled frame ${f} differs`);
  }
}
console.log(`self-check ok: parses, x keys ${xCount}, ef ${efCount}, ${checked} frame evaluations (math vs original expression) max error ${maxErr.toExponential(2)}`);
console.log(`source sha256 ${sha}`);
console.log(`output sha256 ${createHash('sha256').update(out).digest('hex')}`);
for (const b of baked) {
  if (b.layer !== 'Circle 1' || b.k !== 's') continue;
  for (let f = FIRST; f <= LAST; f += 2) console.log(`table Circle 1 s frame ${f}: ${JSON.stringify(b.keys[f].s)}`);
}
