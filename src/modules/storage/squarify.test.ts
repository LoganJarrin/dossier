// Run with: node --experimental-strip-types --test src/modules/storage/squarify.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { squarify, worst, type Rect } from "./squarify.ts";

const EPS = 1e-6;

function overlap(a: Rect, b: Rect): number {
  const w = Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x);
  const h = Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y);
  return w > 0 && h > 0 ? w * h : 0;
}

test("the classic example keeps areas proportional and inside the rect", () => {
  const values = [6, 6, 4, 3, 2, 2, 1];
  const rect = { x: 0, y: 0, w: 6, h: 4 };
  const out = squarify(values, (v) => v, rect);
  assert.equal(out.length, values.length);
  let sum = 0;
  for (const p of out) {
    const a = p.rect.w * p.rect.h;
    assert.ok(Math.abs(a - p.item) < EPS, `area ${a} for value ${p.item}`);
    assert.ok(p.rect.x >= -EPS && p.rect.y >= -EPS);
    assert.ok(p.rect.x + p.rect.w <= rect.w + EPS && p.rect.y + p.rect.h <= rect.h + EPS);
    sum += a;
  }
  assert.ok(Math.abs(sum - 24) < EPS);
  for (let i = 0; i < out.length; i++) {
    for (let j = i + 1; j < out.length; j++) {
      assert.ok(overlap(out[i].rect, out[j].rect) < EPS, `tiles ${i} and ${j} overlap`);
    }
  }
});

test("largest first and reasonably square", () => {
  const values = [500, 120, 80, 60, 30, 10, 5];
  const out = squarify(values, (v) => v, { x: 10, y: 20, w: 800, h: 500 });
  assert.equal(out[0].item, 500);
  const ratio = (r: Rect) => Math.max(r.w / r.h, r.h / r.w);
  assert.ok(ratio(out[0].rect) < 3, "the biggest tile is not a sliver");
  assert.ok(out.every((p) => p.rect.x >= 10 - EPS && p.rect.y >= 20 - EPS));
});

test("zero values, empty input and empty rects", () => {
  assert.deepEqual(squarify([], (v: number) => v, { x: 0, y: 0, w: 10, h: 10 }), []);
  assert.deepEqual(squarify([0, -1], (v) => v, { x: 0, y: 0, w: 10, h: 10 }), []);
  assert.deepEqual(squarify([1, 2], (v) => v, { x: 0, y: 0, w: 0, h: 10 }), []);
  const one = squarify([0, 7], (v) => v, { x: 0, y: 0, w: 10, h: 5 });
  assert.equal(one.length, 1);
  assert.deepEqual(one[0].rect, { x: 0, y: 0, w: 10, h: 5 });
});

test("worst aspect ratio", () => {
  assert.equal(worst([4], 2), 1);
  assert.equal(worst([], 2), Infinity);
  assert.equal(worst([6, 6], 4), 1.5);
  assert.equal(worst([6, 6, 4], 4), 4, "adding the 4 makes the row worse, so the row closes");
});
