// Run with: node --experimental-strip-types --test src/modules/agents/composer/slash.test.ts
import { test } from "node:test";
import assert from "node:assert/strict";
import { BUILTIN_COMMANDS, filterSlash, insertCommand, parseCommand, sideQuestion, slashQueryOf, type SlashEntry } from "./slash.ts";

const e = (name: string, description = "", kind: SlashEntry["kind"] = "command"): SlashEntry => ({ name, description, kind });
const names = (list: SlashEntry[]) => list.map((x) => x.name);

test("the menu opens only while the text is a lone /word", () => {
  assert.equal(slashQueryOf("/"), "");
  assert.equal(slashQueryOf("/rev"), "rev");
  assert.equal(slashQueryOf("/review "), null);
  assert.equal(slashQueryOf("say /rev"), null);
  assert.equal(slashQueryOf(" /rev"), null);
  assert.equal(slashQueryOf("/a/b"), null);
  assert.equal(slashQueryOf(""), null);
});

test("an empty query lists everything in order, up to the limit", () => {
  const all = [...BUILTIN_COMMANDS, e("review"), e("ship", "", "skill")];
  assert.deepEqual(names(filterSlash(all, "")), ["clear", "compact", "side", "btw", "review", "ship"]);
  const many = Array.from({ length: 30 }, (_, i) => e(`c${i}`));
  assert.equal(filterSlash(many, "").length, 12);
  assert.equal(filterSlash(many, "", 5).length, 5);
});

test("prefix matches beat substring matches, which beat description matches", () => {
  const list = [e("precommit", "Run checks"), e("compact"), e("commit", "Make a commit"), e("deploy", "Ship and commit tags")];
  assert.deepEqual(names(filterSlash(list, "com")), ["compact", "commit", "precommit", "deploy"]);
  assert.deepEqual(names(filterSlash(list, "COMMIT")), ["commit", "precommit", "deploy"]);
  assert.deepEqual(names(filterSlash(list, "zzz")), []);
});

test("duplicate names keep the first (builtins win)", () => {
  const list = [...BUILTIN_COMMANDS, e("clear", "a repo command named clear")];
  const got = filterSlash(list, "clear");
  assert.equal(got.length, 1);
  assert.equal(got[0].kind, "builtin");
});

test("parsing a typed command and inserting a chosen one", () => {
  assert.deepEqual(parseCommand("/clear"), { name: "clear", rest: "" });
  assert.deepEqual(parseCommand("  /Clear  then fix the bug \n"), { name: "clear", rest: "then fix the bug" });
  assert.deepEqual(parseCommand("/compact keep the API notes"), { name: "compact", rest: "keep the API notes" });
  assert.deepEqual(parseCommand("/frontend:lint"), { name: "frontend:lint", rest: "" });
  assert.equal(parseCommand("clear"), null);
  assert.equal(parseCommand("/ clear"), null);
  assert.equal(parseCommand("path /clear"), null);
  assert.equal(insertCommand(e("review")), "/review ");
});

test("/side and /btw take the rest as the side question", () => {
  assert.equal(sideQuestion("/side why does the test hang?"), "why does the test hang?");
  assert.equal(sideQuestion("  /BTW  is this thread-safe?\nand the cache? "), "is this thread-safe?\nand the cache?");
  assert.equal(sideQuestion("/side"), "", "no question yet");
  assert.equal(sideQuestion("/btw   "), "");
  assert.equal(sideQuestion("/sidebar open"), null, "only the exact command names");
  assert.equal(sideQuestion("/clear side"), null);
  assert.equal(sideQuestion("please /side this"), null);
  assert.equal(sideQuestion("side question"), null);
  assert.deepEqual(names(filterSlash(BUILTIN_COMMANDS, "sid")), ["side", "btw"], "/btw's description mentions /side");
  assert.deepEqual(names(filterSlash(BUILTIN_COMMANDS, "btw")), ["btw"]);
});
