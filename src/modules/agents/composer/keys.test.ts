// Run with: node --experimental-strip-types --test src/modules/agents/composer/keys.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { composerAction, cycle, normaliseSendKey, type KeyLike } from "./keys.ts";

const k = (key: string, mods: Partial<KeyLike> = {}): KeyLike => ({ key, metaKey: false, ctrlKey: false, shiftKey: false, altKey: false, ...mods });

test("⌘↵ sends with either setting; plain ↵ sends only with Enter-to-send", () => {
  assert.equal(composerAction(k("Enter", { metaKey: true }), "modEnter"), "send");
  assert.equal(composerAction(k("Enter", { ctrlKey: true }), "enter"), "send");
  assert.equal(composerAction(k("Enter"), "modEnter"), null);
  assert.equal(composerAction(k("Enter"), "enter"), "send");
});

test("with Enter-to-send, ⇧↵ is a newline; an IME Enter never sends", () => {
  assert.equal(composerAction(k("Enter", { shiftKey: true }), "enter"), null);
  assert.equal(composerAction(k("Enter", { isComposing: true }), "enter"), null);
  assert.equal(composerAction(k("Enter", { metaKey: true, isComposing: true }), "modEnter"), null);
});

test("⌥⌘↵ starts in the background before ⌘↵ can send", () => {
  assert.equal(composerAction(k("Enter", { metaKey: true, altKey: true }), "modEnter"), "background");
  assert.equal(composerAction(k("Enter", { metaKey: true, altKey: true }), "enter"), "background");
});

test("⌘⇧↵ queues for the next run with either setting", () => {
  assert.equal(composerAction(k("Enter", { metaKey: true, shiftKey: true }), "modEnter"), "queue");
  assert.equal(composerAction(k("Enter", { ctrlKey: true, shiftKey: true }), "enter"), "queue");
  assert.equal(composerAction(k("Enter", { shiftKey: true }), "modEnter"), null);
});

test("⌘⇧E opens the effort picker", () => {
  assert.equal(composerAction(k("E", { metaKey: true, shiftKey: true }), "modEnter"), "effort");
  assert.equal(composerAction(k("´", { code: "KeyE", metaKey: true, shiftKey: true }), "enter"), "effort");
  assert.equal(composerAction(k("e", { metaKey: true }), "modEnter"), null);
});

test("⌘⇧M and ⌘⇧A match on the key code or a shifted letter", () => {
  assert.equal(composerAction(k("M", { metaKey: true, shiftKey: true }), "modEnter"), "model");
  assert.equal(composerAction(k("µ", { code: "KeyM", metaKey: true, shiftKey: true }), "modEnter"), "model");
  assert.equal(composerAction(k("A", { metaKey: true, shiftKey: true }), "modEnter"), "mode");
  assert.equal(composerAction(k("a", { metaKey: true }), "modEnter"), null, "⌘A stays select-all");
});

test("⌘⇧G opens the base-branch picker", () => {
  assert.equal(composerAction(k("G", { metaKey: true, shiftKey: true }), "modEnter"), "branch");
  assert.equal(composerAction(k("©", { code: "KeyG", ctrlKey: true, shiftKey: true }), "enter"), "branch");
  assert.equal(composerAction(k("g", { metaKey: true }), "modEnter"), null);
});

test("bare arrows are recall; modified arrows are the caret's", () => {
  assert.equal(composerAction(k("ArrowUp"), "modEnter"), "recallUp");
  assert.equal(composerAction(k("ArrowDown"), "enter"), "recallDown");
  assert.equal(composerAction(k("ArrowUp", { shiftKey: true }), "modEnter"), null);
  assert.equal(composerAction(k("ArrowUp", { metaKey: true }), "modEnter"), null);
});

test("send-key setting and cycling", () => {
  assert.equal(normaliseSendKey("enter"), "enter");
  assert.equal(normaliseSendKey(null), "modEnter");
  assert.equal(normaliseSendKey("bogus"), "modEnter");
  assert.equal(cycle(["a", "b", "c"], "c"), "a");
  assert.equal(cycle(["a", "b", "c"], "a"), "b");
  assert.equal(cycle(["a", "b"], "z"), "a");
});
