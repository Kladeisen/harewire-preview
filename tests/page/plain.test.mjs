// Text from outside must not hide, turn around or pass for another line. The same rules as in src/term.rs.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { HERE, take } from "./parts.mjs";

const { safe, oneLine, calm, isSly, clip, pieces } = take(
  ["plain"],
  ["safe", "oneLine", "calm", "isSly", "clip", "pieces"],
);

test("the examples of the terminal come out the same", () => {
  assert.equal(safe("a\x1b[2Jb\x07\r\nc\td"), "a\\u{1b}[2Jb\\u{7}\nc\td");
  assert.equal(safe("abc\u202efed"), "abc\\u{202e}fed");
  assert.equal(safe("blåbær 世界 🐇 ❤\ufe0f"), "blåbær 世界 🐇 ❤\ufe0f");
  assert.equal(safe("# a\rimport os"), "# a\\rimport os");
  assert.equal(safe("// a\u2028steal()"), "// a\\u{2028}steal()");
  assert.equal(oneLine("a\nb"), "a\\nb");
});

test("every letter that term.rs calls sly is sly here, and no other", () => {
  const rust = readFileSync(join(HERE, "../../crates/harewire/src/term.rs"), "utf8");
  const body = rust.slice(rust.indexOf("fn is_sly"), rust.indexOf("/// Text from a model"));
  const ranges = [...body.matchAll(/'\\u\{([0-9a-f]+)\}'(?:\.\.='\\u\{([0-9a-f]+)\}')?/g)];
  assert.ok(ranges.length >= 19);
  const sly = new Set();
  for (const [, from, to = from] of ranges) {
    for (let c = parseInt(from, 16); c <= parseInt(to, 16); c++) sly.add(c);
  }
  for (let c = 0; c <= 0x10ffff; c++) {
    if (c >= 0xd800 && c <= 0xdfff) continue;
    assert.equal(isSly(String.fromCodePoint(c)), sly.has(c), c.toString(16));
  }
});

test("a letter that is no letter is shown as well", () => {
  assert.equal(safe("a\ud800b"), "a\\u{d800}b");
});

test("in an answer the joiners of emoji and of Persian stay, and nothing else does", () => {
  assert.equal(calm("👩\u200d🚀"), "👩\u200d🚀");
  assert.equal(calm("a\u202eb\u200bc"), "a\\u{202e}b\\u{200b}c");
});

test("the codes are told apart from the same letters in a file", () => {
  assert.deepEqual(pieces("a\u202eb"), ["a", { code: "\\u{202e}" }, "b"]);
  assert.deepEqual(pieces("a\\u{202e}b"), ["a\\u{202e}b"]);
});

test("clip cuts between letters, not in one", () => {
  assert.equal(clip("abc", 3), "abc");
  assert.equal(clip("abcd", 3), "abc…");
  assert.equal(clip("ab🐇🐇", 3), "ab🐇…");
});

test("a prefix of emoji cannot make clip return the whole tail", () => {
  assert.equal(clip("🐇🐇🐇and more", 3), "🐇🐇🐇…");
});
