// Run with: node --experimental-strip-types --test src/modules/integrations/mail/reader/format.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { cspFor, fmtBytes, fmtMailDate, hasRemoteContent, splitLinks } from "./format.ts";

test("the CSP blocks remote images until they are allowed", () => {
  assert.match(cspFor(false), /img-src data:;/);
  assert.doesNotMatch(cspFor(false), /https:/);
  assert.match(cspFor(true), /img-src data: https:;/);
  assert.match(cspFor(true), /^default-src 'none'/);
});

test("remote content is detected in tags and CSS", () => {
  assert.ok(hasRemoteContent('<img src="https://t.example.com/p.gif">'));
  assert.ok(hasRemoteContent("<td background='http://x.com/bg.png'>"));
  assert.ok(hasRemoteContent('<div style="background:url( https://x.com/a.png)">'));
  assert.ok(!hasRemoteContent('<img src="data:image/png;base64,AAAA"><a href="https://x.com">x</a>'));
});

test("plain-text links are split out without trailing punctuation", () => {
  assert.deepEqual(splitLinks("See https://x.com/a. Thanks"), [
    { text: "See " },
    { text: "https://x.com/a", href: "https://x.com/a" },
    { text: ". Thanks" },
  ]);
  assert.deepEqual(splitLinks("(https://en.wikipedia.org/wiki/Foo_(bar))"), [
    { text: "(" },
    { text: "https://en.wikipedia.org/wiki/Foo_(bar)", href: "https://en.wikipedia.org/wiki/Foo_(bar)" },
    { text: ")" },
  ]);
  assert.deepEqual(splitLinks("no links here"), [{ text: "no links here" }]);
  assert.deepEqual(splitLinks(""), []);
});

test("dates use the 12-hour clock and add the year only when it differs", () => {
  const now = new Date(2026, 9, 19, 9, 0);
  assert.equal(fmtMailDate(new Date(2026, 9, 19, 16, 30).toISOString(), now), "Oct 19, 4:30 PM");
  assert.equal(fmtMailDate(new Date(2025, 0, 2, 0, 5).toISOString(), now), "Jan 2, 2025, 12:05 AM");
  assert.equal(fmtMailDate("not a date", now), "");
});

test("sizes read as B, KB and MB", () => {
  assert.equal(fmtBytes(820), "820 B");
  assert.equal(fmtBytes(48_213), "47 KB");
  assert.equal(fmtBytes(2_500_000), "2.4 MB");
});
