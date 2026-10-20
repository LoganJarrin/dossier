// Run with: node --experimental-strip-types --test src/modules/integrations/mail/reader/target.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { parseGmailThreadLink, targetFromLine, targetFromSearchItem, targetKey } from "./target.ts";

const LINK = "https://mail.google.com/mail/u/me@x.com/#inbox/18c2f0a1b0";

test("Gmail thread links are parsed into account and thread", () => {
  assert.deepEqual(parseGmailThreadLink(LINK), { account: "me@x.com", threadId: "18c2f0a1b0" });
  assert.deepEqual(parseGmailThreadLink("https://mail.google.com/mail/u/me%40x.com/#inbox/abc"), {
    account: "me@x.com",
    threadId: "abc",
  });
  assert.equal(parseGmailThreadLink("https://mail.google.com/mail/u/me@x.com/#search/from%3Ax"), null);
  assert.equal(parseGmailThreadLink("https://evil.example/mail/u/me@x.com/#inbox/abc"), null);
  assert.equal(parseGmailThreadLink(null), null);
});

test("new digest lines open their message directly", () => {
  const t = targetFromLine({ text: "Jane asks", account: "me@x.com", threadId: "t1", messageId: "m9", link: LINK });
  assert.deepEqual(t, { account: "me@x.com", id: "m9", threadId: "t1", subject: "Jane asks", link: LINK });
});

test("old digest lines without a message id keep the thread for resolving", () => {
  const t = targetFromLine({ text: "Jane asks", account: "me@x.com", threadId: "t1", link: LINK });
  assert.equal(t?.id, null);
  assert.equal(t?.threadId, "t1");
});

test("a line with only a Gmail link is recovered from the link", () => {
  const t = targetFromLine({ text: "x", link: LINK });
  assert.equal(t?.account, "me@x.com");
  assert.equal(t?.threadId, "18c2f0a1b0");
});

test("lines without anything to open are rejected", () => {
  assert.equal(targetFromLine({ text: "x", link: null }), null);
  assert.equal(targetFromLine({ account: "me@x.com", threadId: "../etc" }), null);
  assert.equal(targetFromLine({ account: "nobody", threadId: "t1" }), null);
});

test("⌘K mail results split their id into account and message", () => {
  const t = targetFromSearchItem({ kind: "mail", id: "me@x.com:m1", title: "Hi", subtitle: "Jane", href: LINK });
  assert.deepEqual(t, { account: "me@x.com", id: "m1", threadId: "18c2f0a1b0", subject: "Hi", from: "Jane", link: LINK });
  assert.equal(targetFromSearchItem({ kind: "news", id: "me@x.com:m1", title: "", subtitle: "", href: null }), null);
  assert.equal(targetFromSearchItem({ kind: "mail", id: "m1", title: "", subtitle: "", href: null }), null);
});

test("keys tell messages and threads apart", () => {
  assert.equal(targetKey({ account: "a@x.com", id: "m1", threadId: "t1" }), "a@x.com|m1");
  assert.equal(targetKey({ account: "a@x.com", id: null, threadId: "t1" }), "a@x.com|thread:t1");
});
