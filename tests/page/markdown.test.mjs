// The answers of a model as a tree of blocks. Nothing in here makes elements, so it can be tested without a browser.
import assert from "node:assert/strict";
import { test } from "node:test";
import { take } from "./parts.mjs";

const { MARKDOWN } = take(["plain", "markdown"], ["MARKDOWN"]);
const { parse, inline, address } = MARKDOWN;
const kinds = (text, half) => parse(text, half).map((b) => b.kind);
/** Inline marks as short text: *em*, **strong**, `code` and <where|label>. */
const flat = (all) =>
  all
    .map((n) => {
      if (typeof n === "string") return n;
      if (n.kind === "code") return `\`${n.text}\``;
      if (n.kind === "break") return "/";
      if (n.kind === "link") return `<${n.url}|${flat(n.kids)}>`;
      const sign = n.kind === "strong" ? "**" : "*";
      return sign + flat(n.kids) + sign;
    })
    .join("");
const line = (text, half) => flat(inline(text, half));

test("paragraphs, headings, rules and quotes", () => {
  assert.deepEqual(parse("One\ntwo\n\nThree"), [
    { kind: "p", text: "One\ntwo" },
    { kind: "p", text: "Three" },
  ]);
  assert.deepEqual(parse("# A\n### B ###\ntext\n---\n> q\n> r"), [
    { kind: "h", level: 1, text: "A" },
    { kind: "h", level: 3, text: "B" },
    { kind: "p", text: "text" },
    { kind: "rule" },
    { kind: "quote", blocks: [{ kind: "p", text: "q\nr" }] },
  ]);
  assert.deepEqual(kinds("#hashtag\n* * *\n***"), ["p", "rule", "rule"]);
});

test("lists, also nested and numbered, with two or four spaces", () => {
  const [list] = parse("1. a\n   - b\n   - c\n2. d\n    1. e\n");
  assert.equal(list.kind, "list");
  assert.equal(list.ordered, true);
  assert.equal(list.items.length, 2);
  assert.deepEqual(
    list.items[0].map((b) => b.kind),
    ["p", "list"],
  );
  assert.equal(list.items[0][1].items.length, 2);
  assert.equal(list.items[1][1].ordered, true);
  const [two] = parse("- a\n  - b\n    - c\n- d");
  assert.equal(two.items.length, 2);
  assert.equal(two.items[0][1].items[0][1].items.length, 1);
});

test("a list keeps its numbers, and code between its points does not break it", () => {
  const blocks = parse("1. First\n\n```sh\nnpm ci\n```\n\n2. Second");
  assert.deepEqual(
    blocks.map((b) => b.kind),
    ["list", "code", "list"],
  );
  assert.equal(blocks[2].start, 2);
  const [inside] = parse("- Do:\n  ```sh\n  a\n    b\n  ```\n- Next");
  assert.deepEqual(inside.items[0][1], { kind: "code", lang: "sh", text: "a\n  b", open: false });
  assert.equal(inside.items.length, 2);
});

test("another kind of list is another list, and a wide one knows it", () => {
  assert.deepEqual(kinds("- a\n- b\n1. c"), ["list", "list"]);
  assert.equal(parse("- a\n\n- b")[0].wide, true);
  assert.equal(parse("- a\n- b")[0].wide, false);
});

test("code is left alone, letter by letter", () => {
  const text = "```python\n# not a heading\n- **no** <b>list</b>\n\n```\nafter";
  const [code, after] = parse(text);
  assert.deepEqual(code, {
    kind: "code",
    lang: "python",
    text: "# not a heading\n- **no** <b>list</b>\n",
    open: false,
  });
  assert.equal(after.text, "after");
  assert.equal(parse("````\n```\ninner\n```\n````")[0].text, "```\ninner\n```");
  assert.equal(parse("~~~\nx\n~~~")[0].text, "x");
  assert.equal(parse("```make\nall:\n\tcc x.c\n```")[0].text, "all:\n\tcc x.c");
  assert.equal(parse("- a\n\t- b")[0].items[0][1].items.length, 1);
});

test("tables, with bars in code and ragged rows", () => {
  const [t] = parse("| a | b |\n|:--|--:|\n| 1 | `x|y` |\n| 2 \\| 3 |\n| 1 | 2 | 3 |\n\nend");
  assert.equal(t.kind, "table");
  assert.deepEqual(t.head, ["a", "b", ""]);
  assert.deepEqual(t.sides, ["left", "right", ""]);
  assert.deepEqual(t.rows, [
    ["1", "`x|y`", ""],
    ["2 | 3", "", ""],
    ["1", "2", "3"],
  ]);
  assert.deepEqual(kinds("a | b\n--|--\n1 | 2"), ["table"]);
  assert.deepEqual(kinds("this | that\nis no table"), ["p"]);
});

test("bold, italic and code inside a line", () => {
  assert.equal(line("a **b** c *d* `e`"), "a **b** c *d* `e`");
  assert.equal(line("***x***"), "***x***");
  assert.equal(line("**a *b* c**"), "**a *b* c**");
  assert.equal(line("__a__ _b_"), "**a** *b*");
  assert.equal(line("snake_case_name and 2*3*4 and a * b * c"), "snake_case_name and 2*3*4 and a * b * c");
  assert.deepEqual(inline("2*3*4"), ["2*3*4"]);
  assert.deepEqual(inline("`` a`b ``"), [{ kind: "code", text: "a`b" }]);
  assert.deepEqual(inline("\\*no\\*"), ["*no*"]);
  assert.deepEqual(inline("**Daten**bank"), [{ kind: "strong", kids: ["Daten"] }, "bank"]);
});

test("Windows paths keep their backslashes", () => {
  assert.deepEqual(inline("C:\\work\\me\\.harewire and \\\\server\\share"), [
    "C:\\work\\me\\.harewire and \\\\server\\share",
  ]);
});

test("links lead only to http and https, and say where", () => {
  assert.equal(line("[docs](https://example.com/a)"), "<https://example.com/a|docs>");
  assert.equal(
    line("see https://example.com/a_b_c."),
    "see <https://example.com/a_b_c|https://example.com/a_b_c>.",
  );
  assert.equal(line("(https://example.com/a(b))"), "(<https://example.com/a(b)|https://example.com/a(b)>)");
  assert.equal(line("<https://example.com>"), "<https://example.com/|https://example.com>");
  assert.equal(line('[a](https://x.example "title")'), "<https://x.example/|a>");
  for (const bad of [
    "javascript:alert(1)",
    "JaVaScRiPt:alert(1)",
    "data:text/html,x",
    "file:///C:/x",
    "vbscript:x",
    // With the name of a computer in it, so that only the kind of address speaks against it.
    "javascript://evil.example/%0aalert(1)",
    "file://evil.example/share",
    "ms-settings://evil.example/",
    "//evil.example",
    "/api/state",
    "https://user:pw@evil.example/",
    "https://bank.example@evil.example",
  ]) {
    assert.ok(
      inline(`[a](${bad})`).every((n) => typeof n === "string"),
      bad,
    );
  }
  assert.deepEqual(inline("![x](https://example.com/p.png)"), ["![x](https://example.com/p.png)"]);
});

test("the address that is shown is the one it goes to", () => {
  assert.equal(address("https://example.com/"), "example.com");
  assert.equal(address("http://example.com/a?b=c#d"), "http://example.com/a?b=c#d");
  assert.equal(address("https://аpple.com/x"), "xn--pple-43d.com/x");
  const long = address(`https://real.example/${"a".repeat(200)}/end`);
  assert.ok(long.startsWith("real.example/aaa") && long.endsWith("/end") && long.length < 80, long);
});

test("half an answer looks like the whole one will", () => {
  assert.equal(line("This is **bo", true), "This is **bo**");
  assert.equal(line("This is **bold**", true), "This is **bold**");
  assert.equal(line("This is **", true), "This is ");
  assert.equal(line("This is *", true), "This is ");
  assert.equal(line("Run `npm c", true), "Run `npm c`");
  assert.equal(line("Run `", true), "Run ");
  assert.equal(line("See [the docs](https://exa", true), "See the docs");
  assert.equal(line("See [the do", true), "See the do");
  assert.equal(line("This is **bo"), "This is **bo");
  assert.deepEqual(parse("text\n```py\nprint(", true)[1], {
    kind: "code",
    lang: "py",
    text: "print(",
    open: true,
  });
  assert.deepEqual(kinds("text\n``", true), ["p"]);
  assert.deepEqual(kinds("- a\n-", true), ["list"]);
  assert.equal(parse("- a\n-", true)[0].items.length, 1);
  assert.deepEqual(kinds("text\n\n##", true), ["p"]);
  assert.deepEqual(kinds("| a | b |", true), ["table"]);
  assert.deepEqual(kinds("| a | b |\n|--", true), ["table"]);
  assert.deepEqual(kinds("| a | b |\n|---|---|\n| 1", true), ["table"]);
});

test("growing letter by letter it never throws and ends as the whole", () => {
  const text =
    "# T\n\nA **b** `c` [d](https://e.example/f)\n\n1. x\n   - y\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```js\nlet a;\n```\n> q";
  for (let n = 0; n <= text.length; n++)
    for (const b of parse(text.slice(0, n), true)) if (b.text) inline(b.text, true);
  assert.deepEqual(parse(text, true), parse(text));
});

test("what looks like HTML stays text", () => {
  assert.deepEqual(parse("<img src=x onerror=alert(1)>"), [
    { kind: "p", text: "<img src=x onerror=alert(1)>" },
  ]);
  assert.deepEqual(inline("<b>a</b>&lt;"), ["<b>a</b>&lt;"]);
});

test("a hostile text cannot make it slow or fall over", () => {
  const n = 60000;
  const evil = {
    stars: "*a ".repeat(n / 3),
    mixed: "*_".repeat(n / 2),
    closers: "a* ".repeat(n / 3),
    brackets: "[".repeat(n),
    pairs: "[a](".repeat(n / 4),
    ticks: "`a``b```".repeat(n / 8),
    odd: Array.from({ length: 300 }, (_, i) => "`".repeat(i + 1)).join(" "),
    quotes: ">".repeat(n),
    deep: Array.from({ length: 1500 }, (_, i) => `${" ".repeat(i * 2)}- a`).join("\n"),
    table: `${"|a".repeat(3000)}\n${"|-".repeat(3000)}\n${"|b".repeat(3000)}`,
    spaces: `a${" ".repeat(n)}b`,
    bars: "|".repeat(n),
    url: `https://${"(".repeat(n)}`,
    urls: "https://a.b/ ".repeat(n / 13),
    lines: "a\n".repeat(n / 2),
    fence: "```\n".repeat(n / 4),
    under: "_".repeat(n),
    back: "\\".repeat(n),
    hash: "#".repeat(n),
    nums: "1. ".repeat(n / 3),
    gapInTable: `a|b\n${" ".repeat(n)}x`,
    gapAfterDashes: `a|b\n|-${" ".repeat(n)}x`,
    gapAtEnd: `a\n${" ".repeat(n)}x`,
    tabs: `a|b\n${"\t".repeat(n)}x`,
    waves: `${"~".repeat(n)}\``,
    gapInFence: `~~~${" ".repeat(n)}\``,
    names: "http://a@".repeat(n / 9),
  };
  const drawAll = (blocks) => {
    for (const b of blocks) {
      if (b.text && b.kind !== "code") inline(b.text, true);
      if (b.blocks) drawAll(b.blocks);
      for (const item of b.items ?? []) drawAll(item);
      for (const cell of [b.head ?? [], ...(b.rows ?? [])].flat()) inline(cell);
    }
  };
  const slow = [];
  for (const [name, text] of Object.entries(evil)) {
    const start = performance.now();
    drawAll(parse(text, true));
    const ms = performance.now() - start;
    if (ms >= 700) slow.push(`${name} took ${Math.round(ms)} ms`);
  }
  assert.deepEqual(slow, []);
});

test("one wide row in a long table does not make every other row as wide", () => {
  const [t] = parse(`|a|\n|-|\n${"|".repeat(6000)}\n${"|b\n".repeat(3000)}`);
  const cells = [t.head, ...t.rows].flat().length;
  assert.equal(t.rows.length, 3001);
  assert.equal(t.rows[1][0], "b");
  assert.ok(cells < 40_000, `${cells} cells from 15,000 letters`);
});

test("long matching runs of emphasis marks cannot overflow the renderer stack", () => {
  const marks = "*".repeat(20000);
  for (const half of [true, false]) {
    const pieces = inline(marks + "answer" + marks, half);
    assert.ok(flat(pieces).includes("answer"));
  }
});

test("one wide row does not multiply the size of a long, ragged table", () => {
  const text = "|x|y|\n|-|-|\n" + "|a|\n".repeat(1000) + "|end".repeat(1000);
  for (const half of [true, false]) {
    const [table] = parse(text, half);
    assert.equal(table.rows.at(-1).at(-1), "end");
    assert.ok(table.rows.reduce((n, row) => n + row.length, 0) <= text.length);
  }
});
