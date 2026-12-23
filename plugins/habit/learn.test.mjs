// node --test --test-timeout=60000 plugins/habit/

import assert from "node:assert/strict";
import { test } from "node:test";
import { count } from "./chores.mjs";
import { edits } from "./files.mjs";
import { calls, choose, learn, NoHabit, study, Unsure } from "./learn.mjs";
import { edited } from "./record.mjs";
import { isPattern, match, patterns, show, strange, tidy } from "./words.mjs";

const [MON, TUE, WED] = ["2026-12-21", "2026-12-22", "2026-12-23"];
const file = (name, before, after) => ({ file: name, before, after });
const run = (command) => ({ tool: "shell", args: { command } });
const learned = (seen) => learn(seen.map(([words, day, ...steps]) => ({ words, day, steps })));

/** Does a request the way the plugin does: with harewire's tools, on these files. Returns them all, and the other calls as `{ run: […] }`. */
function done(habit, words, files, day = WED) {
  assert.ok(habit.fits(words), `does not fit: ${words}`);
  const work = habit.begin(words, day);
  const now = { ...files };
  for (const step of work.todo(new Map(work.files.map(({ path }) => [path, files[path] ?? null])))) {
    for (const { tool, args } of calls(step, new Set(["file.edit"]))) {
      if (tool === "file.edit") now[args.path] = edited(now[args.path], args);
      else if (tool === "file.write") now[args.path] = args.content;
      else (now.run ??= []).push(tool === "shell" ? args.command : { [tool]: args });
    }
  }
  return now;
}

// ---- everyday chores ---------------------------------------------------------------------------

const list = (...items) => `# Shopping\n\n${items.map((i) => `- ${i}\n`).join("")}`;
const hours = (...rows) => `date,minutes,customer\n${rows.map((r) => `${r}\n`).join("")}`;
const table = (...rows) => `# Hours\n\n| Day | Min | Who |\n|---|---|---|\n${rows.map((r) => `| ${r.join(" | ")} |\n`).join("")}`;
const post = (title, day) => `---\ntitle: ${title}\ndate: ${day}\n---\n\n# ${title}\n`;
const posts = (...all) => `# Posts\n\n${all.map(([title, name]) => `- [${title}](${name}.md)\n`).join("")}`;
const pack = (v) => `{\n  "name": "shop",\n  "version": "${v}",\n  "private": true,\n  "dependencies": {\n    "x": "1.3.9"\n  }\n}\n`;
const changes = (...all) => `# Changelog\n\n${all.map(([v, day]) => `## ${v} (${day})\n\n- small fixes\n\n`).join("")}`;
const bills = (...rows) => `number,date,customer,amount,status\n${rows.map((r) => `${r}\n`).join("")}`;
const names = (...all) => `{\n  "names": [\n${all.map((n) => `    "${n}"`).join(",\n")}\n  ]\n}\n`;
const lines = (...all) => all.map((l) => `${l}\n`).join("");
const two = (groceries, office) => `## Groceries\n\n${lines(...groceries.map((x) => `- ${x}`))}\n## Office\n\n${lines(...office.map((x) => `- ${x}`))}`;
const todo = (open, over) => `# Todo\n\n${lines(...open.map((x) => `- ${x}`))}\n# Done\n\n${lines(...over.map((x) => `- ${x}`))}`;
const part = (n) => `export function ${n}() {\n  return <div className="${n}">${n}</div>;\n}\n`;
const parts = (...all) => lines(...all.map((n) => `export * from "./${n}";`));

/** What was asked and done twice, how habit puts it, and the next requests: the files, and then the files again or why the model does it. */
const CHORES = [
  ["a list", [
    ["add milk to shopping.md", MON, file("shopping.md", list("bread"), list("bread", "milk"))],
    ["Please add oat milk to shopping.md!", TUE, file("shopping.md", list("bread", "milk"), list("bread", "milk", "oat milk"))],
  ], ["add […] to shopping.md", 'shopping.md: puts "- […]" at the end of the list under "# Shopping"'], [
    ["add tea to shopping.md", { "shopping.md": list("bread", "milk", "eggs") }, { "shopping.md": list("bread", "milk", "eggs", "tea") }],
    ["add tea to shopping.md", { "shopping.md": "# Shopping\r\n\r\n- milk\r\n- eggs" }, { "shopping.md": "# Shopping\r\n\r\n- milk\r\n- eggs\r\n- tea" }],
    ["add tea to shopping.md", { "shopping.md": "# Shopping\n\n- [ ] milk\n- [ ] eggs\n" }, /looks different now/],
    ["add tea to shopping.md", { "shopping.md": "# Shopping\n\n* milk\n* eggs\n" }, /the end of the list under "# Shopping" is not there/],
    ["add tea to shopping.md", { "shopping.md": `${list("milk", "eggs")}\n# Party\n\n- chips\n` }, /do not say if it goes at the end of the list .* or below the last line like it/],
    ["add tea to shopping.md", { "shopping.md": `${list("milk")}\n${list("eggs")}` }, /is not there/],
    ["add tea to shopping.md", { "shopping.md": "# Shopping\n\n- milk\n  - from the farm\n- eggs, 6\n" }, { "shopping.md": "# Shopping\n\n- milk\n  - from the farm\n- eggs, 6\n- tea\n" }],
    ["add eggs to shopping.md", { "shopping.md": list("bread", "milk") }, /or in its place in the list .*, which is in order/],
    ["add milk to shopping.md", { "shopping.md": list("milk", "bread") }, /"- milk" is there already/],
    ["add eggs and tea to shopping.md", {}, /"eggs and tea" may be more than one thing/],
    ["add milk, eggs to shopping.md", {}, /has a , in it/],
    ["add tea to shopping.md", {}, /there is no shopping\.md/],
  ]],
  ["a list that happens to be in order, but backwards", [
    ["add milk to shopping.md", MON, file("shopping.md", list("tea"), list("tea", "milk"))],
    ["add eggs to shopping.md", TUE, file("shopping.md", list("tea", "milk"), list("tea", "milk", "eggs"))],
  ], null, [["add zebra to shopping.md", { "shopping.md": list("tea", "milk", "eggs") }, { "shopping.md": list("tea", "milk", "eggs", "zebra") }]]],
  ["a list in order", [
    ["add zebra to words.txt", MON, file("words.txt", lines("ant", "bee", "cat"), lines("ant", "bee", "cat", "zebra"))],
    ["add dog to words.txt", MON, file("words.txt", lines("ant", "bee", "cat", "zebra"), lines("ant", "bee", "cat", "dog", "zebra"))],
  ], ["add […] to words.txt", 'words.txt: puts "[…]" in its place in the list, which is in order'], [
    ["add bat to words.txt", { "words.txt": lines("ant", "bee", "cat", "dog", "zebra") }, { "words.txt": lines("ant", "bat", "bee", "cat", "dog", "zebra") }],
    ["add bat to words.txt", { "words.txt": lines("bee", "ant") }, /the place in its place|is not there/],
  ]],
  ["a list in JSON, where the line before gets a comma", [
    ["add acme to customers.json", MON, file("customers.json", names("beta"), names("beta", "acme"))],
    ["add gamma to customers.json", TUE, file("customers.json", names("beta", "acme"), names("beta", "acme", "gamma"))],
  ], null, [["add delta to customers.json", { "customers.json": names("beta", "acme", "gamma") }, { "customers.json": names("beta", "acme", "gamma", "delta") }]]],
  ["any list that is named", [
    ["add milk to shopping.md", MON, file("shopping.md", "- bread\n", "- bread\n- milk\n")],
    ["add tape to office.md", TUE, file("office.md", "# Office\n\n- pens\n- paper\n", "# Office\n\n- pens\n- paper\n- tape\n")],
  ], ["add [1] to [2]", '[2]: puts "- [1]" at the end of the list'], [
    ["add glue to garden.md", { "garden.md": "- pots\n- earth\n" }, { "garden.md": "- pots\n- earth\n- glue\n" }],
    ["add logging to utils.py", {}, /never a file like utils\.py/],
    ["add dark mode to settings.md", { "settings.md": "# Settings\n\nText.\n" }, /is not there/],
  ]],
  ["a section that is named", [
    ["add milk to groceries", MON, file("lists.md", two(["bread"], ["pens"]), two(["bread", "milk"], ["pens"]))],
    ["add tape to office", TUE, file("lists.md", two(["bread", "milk"], ["pens"]), two(["bread", "milk"], ["pens", "tape"]))],
  ], ["add [1] to [2]", 'lists.md: puts "- [1]" at the end of the list under "## [2]"'], [
    ["add eggs to groceries", { "lists.md": two(["milk", "bread"], ["pens"]) }, { "lists.md": two(["milk", "bread", "eggs"], ["pens"]) }],
    ["add nails to garage", { "lists.md": two(["bread"], ["pens"]) }, /under "## \[2\]" is not there/],
  ]],
  ["a line for one customer, among those of others", [
    ["log 10 minutes on lima", MON, file("hours.csv", hours(`${MON},5,acme`), hours(`${MON},5,acme`, `${MON},10,lima`))],
    ["log 9 minutes on lima", TUE, file("hours.csv", hours(`${MON},5,acme`, `${MON},10,lima`, `${MON},7,beta`), hours(`${MON},5,acme`, `${MON},10,lima`, `${MON},7,beta`, `${TUE},9,lima`))],
  ], ["log […] minutes on lima", 'hours.csv: puts "[date],[…],lima" at the end of the list under "date,minutes,customer"'], [
    ["log 40 minutes on lima", { "hours.csv": hours(`${MON},5,acme`) }, { "hours.csv": hours(`${MON},5,acme`, `${WED},40,lima`) }],
    ["log 40 minutes on lima", { "hours.csv": hours(`${MON},5,acme,paid`) }, /is not there/],
  ]],
  ["the first entry of a section", [
    ["add milk to groceries", MON, file("lists.md", two([], ["pens"]), two(["milk"], ["pens"]))],
    ["add bread to groceries", TUE, file("lists.md", two(["milk"], ["pens"]), two(["milk", "bread"], ["pens"]))],
  ], null, [["add tea to groceries", { "lists.md": two([], ["pens"]) }, { "lists.md": two(["tea"], ["pens"]) }]]],
  ["a list at the top of a file", [
    ["todo: call the bank", MON, file("todo.md", "- [ ] pay rent\n", "- [ ] pay rent\n- [ ] call the bank\n")],
    ["todo: buy ink", TUE, file("todo.md", "- [ ] pay rent\n- [ ] call the bank\n", "- [ ] pay rent\n- [ ] call the bank\n- [ ] buy ink\n")],
  ], null, [
    ["todo: mail Ola", { "todo.md": "- [ ] pay rent\n- [x] buy ink\n" }, { "todo.md": "- [ ] pay rent\n- [x] buy ink\n- [ ] mail Ola\n" }], // a ticked box is a box
    ["todo: mail Ola", { "todo.md": "# Todo\n\n- [ ] pay rent\n- [ ] buy ink\n" }, { "todo.md": "# Todo\n\n- [ ] pay rent\n- [ ] buy ink\n- [ ] mail Ola\n" }],
    ["todo: mail Ola", { "todo.md": "- [ ] pay rent\n- [ ] buy ink\n\n## Later\n\n- [ ] paint\n" }, /do not say if it goes at the end of the list or below the last line like it/],
  ]],
  ["a list in order with ticked entries, and another list below", [
    ["done: bee", MON, file("l.md", "- [x] ant\n- [x] cat\n\n# Open\n\n- [ ] zoo\n", "- [x] ant\n- [x] bee\n- [x] cat\n\n# Open\n\n- [ ] zoo\n")],
    ["done: bat", TUE, file("l.md", "- [ ] ant\n- [x] bee\n- [x] cat\n\n# Open\n\n- [ ] zoo\n", "- [ ] ant\n- [x] bat\n- [x] bee\n- [x] cat\n\n# Open\n\n- [ ] zoo\n")],
  ], ["done: […]", 'l.md: puts "- [x] […]" in its place in the list, which is in order'], [
    ["done: cow", { "l.md": "- [x] ant\n- [ ] cat\n- [x] dog\n\n# Open\n\n- [ ] zoo\n" }, { "l.md": "- [x] ant\n- [ ] cat\n- [x] cow\n- [x] dog\n\n# Open\n\n- [ ] zoo\n" }],
  ]],
  ["a few lines at the end, with a line between", [
    ["note: milk", MON, file("n.md", "a\n---\n", "a\n---\nmilk\n---\n")],
    ["note: eggs", TUE, file("n.md", "a\n---\nmilk\n---\n", "a\n---\nmilk\n---\neggs\n---\n")],
  ], ["note: […]", 'n.md: puts "[…]\\n---" at the end'], [["note: tea", { "n.md": "a\n---\n" }, { "n.md": "a\n---\ntea\n---\n" }]]],
  ["above a mark that was there twice", [
    ["add milk to it now", MON, file("n.md", "x\n<!-- end -->\ny\n<!-- end -->\nz\n", "x\nmilk\n<!-- end -->\ny\n<!-- end -->\nz\n")],
    ["add tea to it now", TUE, file("n.md", "x\nmilk\n<!-- end -->\nz\n", "x\nmilk\ntea\n<!-- end -->\nz\n")],
  ], null, [["add jam to it now", { "n.md": "x\nmilk\ntea\n<!-- end -->\nz\n" }, { "n.md": "x\nmilk\ntea\njam\n<!-- end -->\nz\n" }]]],
  ["a file whose last line has no end, and then gets one", [
    ["add milk to a.md", MON, file("a.md", "- x", "- x\n- milk\n")],
    ["add eggs to a.md", TUE, file("a.md", "- x\n- milk\n", "- x\n- milk\n- eggs\n")],
  ], null, [["add tea to a.md", { "a.md": "- x\n- jam" }, { "a.md": "- x\n- jam\n- tea\n" }]]],
  ["links, where a name can be written in many ways", [
    ["add milk to the index", MON, file("index.md", "- [x](x.md)\n", "- [x](x.md)\n- [milk](notes/milk.md)\n")],
    ["add tea to the index", TUE, file("index.md", "- [x](x.md)\n- [milk](notes/milk.md)\n", "- [x](x.md)\n- [milk](notes/milk.md)\n- [tea](notes/tea.md)\n")],
  ], null, [
    ["add salt to the index", { "index.md": "- [x](x.md)\n- [milk](notes/milk.md)\n" }, { "index.md": "- [x](x.md)\n- [milk](notes/milk.md)\n- [salt](notes/salt.md)\n" }],
    ["add oat milk to the index", { "index.md": "- [x](x.md)\n- [milk](notes/milk.md)\n" }, /do not say if it is "oat milk" or "oat-milk"/],
  ]],
  ["a line below the one that is named", [
    ["add milk below bread", MON, file("l.md", lines("- eggs", "- bread", "- tea"), lines("- eggs", "- bread", "- milk", "- tea"))],
    ["add jam below eggs", TUE, file("l.md", lines("- eggs", "- bread", "- milk", "- tea"), lines("- eggs", "- jam", "- bread", "- milk", "- tea"))],
  ], ["add [1] below [2]", 'l.md: puts "- [1]" below "- [2]"'], [["add cups below tea", { "l.md": lines("- jam", "- tea", "- bread") }, { "l.md": lines("- jam", "- tea", "- cups", "- bread") }]]],
  ["a table with the date in it", [
    ["log 45 minutes on acme", MON, file("hours.csv", hours(), hours(`${MON},45,acme`))],
    ["log 30 minutes on beta gmbh", TUE, file("hours.csv", hours(`${MON},45,acme`), hours(`${MON},45,acme`, `${TUE},30,beta gmbh`))],
  ], ["log [1] minutes on [2]", 'hours.csv: puts "[date],[1],[2]" at the end of the list under "date,minutes,customer"'], [
    ["log 90 minutes on acme", { "hours.csv": hours(`${MON},45,acme`) }, { "hours.csv": hours(`${MON},45,acme`, `${WED},90,acme`) }],
    ["log two minutes on acme", {}, /"two" is of another kind than "30"/],
    ["log 90 minutes on acme", { "hours.csv": `date,minutes,customer,paid\n${MON},45,acme,no\n` }, /under .* is not there|looks different/],
  ]],
  ["the same number each time, so it may be a part of the line", [
    ["log 20 minutes on acme", MON, file("hours.csv", hours(), hours(`${MON},20,acme`))],
    ["log 20 minutes on beta gmbh", TUE, file("hours.csv", hours(`${MON},20,acme`), hours(`${MON},20,acme`, `${TUE},20,beta gmbh`))],
  ], null, [
    ["log 20 minutes on omega", { "hours.csv": hours(`${MON},20,acme`) }, { "hours.csv": hours(`${MON},20,acme`, `${WED},20,omega`) }],
    ["log 45 minutes on omega", { "hours.csv": hours(`${MON},20,acme`) }, /do not say if it is "45" or "20,"/],
  ]],
  ["a line that may be there twice", [
    ["log 5 minutes on acme", MON, file("hours.csv", hours(), hours(`${MON},5,acme`))],
    ["log 5 minutes on acme", MON, file("hours.csv", hours(`${MON},5,acme`), hours(`${MON},5,acme`, `${MON},5,acme`))],
  ], null, [["log 5 minutes on acme", { "hours.csv": hours(`${WED},5,acme`) }, { "hours.csv": hours(`${WED},5,acme`, `${WED},5,acme`) }]]],
  ["a table in Markdown", [
    ["log 45 minutes on acme", MON, file("hours.md", table(["2026-12-01", 5, "x"]), table(["2026-12-01", 5, "x"], [MON, 45, "acme"]))],
    ["log 30 minutes on beta", TUE, file("hours.md", table(["2026-12-01", 5, "x"], [MON, 45, "acme"]), table(["2026-12-01", 5, "x"], [MON, 45, "acme"], [TUE, 30, "beta"]))],
  ], null, [["log 15 minutes on gamma", { "hours.md": table([MON, 45, "acme"], [TUE, 30, "beta"]) }, { "hours.md": table([MON, 45, "acme"], [TUE, 30, "beta"], [WED, 15, "gamma"]) }]]],
  ["a new file, and an index that names it", [
    ["new post about winter tires", MON, file(`posts/${MON}-winter-tires.md`, null, post("Winter tires", MON)), file("posts/index.md", posts(["Old", "old"]), posts(["Winter tires", `${MON}-winter-tires`], ["Old", "old"]))],
    // The other way round, which makes no difference.
    ["new post about summer shoes", TUE, file("posts/index.md", posts(["Old", "old"], ["Older", "older"]), posts(["Summer shoes", `${TUE}-summer-shoes`], ["Old", "old"], ["Older", "older"])), file(`posts/${TUE}-summer-shoes.md`, null, post("Summer shoes", TUE))],
  ], ["new post about […]", 'posts/[date]-[…].md: creates a file containing "---\\ntitle: […]\\ndate: [date]\\n---\\n\\n# […]\\n"', 'posts/index.md: puts "- [[…]]([date]-[…].md)" at the top of the list under "# Posts"'], [
    ["new post about autumn hats", { "posts/index.md": posts(["Old", "old"]) }, { "posts/index.md": posts(["Autumn hats", `${WED}-autumn-hats`], ["Old", "old"]), [`posts/${WED}-autumn-hats.md`]: post("Autumn hats", WED) }],
    ["new post about autumn hats", { "posts/index.md": posts(["Old", "old"]), [`posts/${WED}-autumn-hats.md`]: "mine" }, /is there already/],
  ]],
  ["a component, and a line that exports it", [
    ["new component user card", MON, file("src/UserCard.jsx", null, part("UserCard")), file("src/index.js", parts("Button"), parts("Button", "UserCard"))],
    ["new component price tag", TUE, file("src/PriceTag.jsx", null, part("PriceTag")), file("src/index.js", parts("Button", "UserCard"), parts("Button", "UserCard", "PriceTag"))],
  ], null, [["new component search box", { "src/index.js": parts("Button", "Zoom") }, { "src/index.js": parts("Button", "Zoom", "SearchBox"), "src/SearchBox.jsx": part("SearchBox") }]]],
  ["a page with the day in its name and in words", [
    ["start the day", MON, file(`days/${MON}.md`, null, "# Monday, December 21, 2026\n\n- [ ] mail\n- [ ] plan\n")],
    ["start the day", TUE, file(`days/${TUE}.md`, null, "# Tuesday, December 22, 2026\n\n- [ ] mail\n- [ ] plan\n")],
  ], ["start the day", 'days/[date].md: creates a file containing "# [part of the date], [date]\\n\\n- [ ] mail\\n- [ ] plan\\n"'], [["start the day", {}, { "days/2027-03-01.md": "# Monday, March 1, 2027\n\n- [ ] mail\n- [ ] plan\n" }, "2027-03-01"]]],
  ["a version in two files, and a command", [
    ["bump the version to 1.4.0", MON, file("package.json", pack("1.3.9"), pack("1.4.0")), file("CHANGELOG.md", changes(["1.3.9", "2026-12-01"]), changes(["1.4.0", MON], ["1.3.9", "2026-12-01"])), run("git tag v1.4.0")],
    ["bump the version to 1.4.1", TUE, file("package.json", pack("1.4.0"), pack("1.4.1")), file("CHANGELOG.md", changes(["1.4.0", MON]), changes(["1.4.1", TUE], ["1.4.0", MON])), run("git tag v1.4.1")],
  ], null, [["bump the version to 2.0.0", { "package.json": pack("1.4.1"), "CHANGELOG.md": changes(["1.4.1", TUE]) }, { "package.json": pack("2.0.0"), "CHANGELOG.md": changes(["2.0.0", WED], ["1.4.1", TUE]), run: ["git tag v2.0.0"] }]]],
  ["the next version, which nobody names", [
    ["raise the patch version", MON, file("package.json", pack("1.4.8"), pack("1.4.9")), run("git tag v1.4.9")],
    ["raise the patch version", TUE, file("package.json", pack("1.4.9"), pack("1.4.10")), run("git tag v1.4.10")],
  ], null, [["raise the patch version", { "package.json": pack("2.0.0") }, { "package.json": pack("2.0.1"), run: ["git tag v2.0.1"] }]]],
  ...[["major", "1.4.8", "2.0.0", "2.1.3", "3.0.0", "3.2.1", "4.0.0"], ["minor", "1.4.8", "1.5.0", "1.5.3", "1.6.0", "3.2.1", "3.3.0"]].map(([which, a, b, c, d, e, f]) => [`the next ${which} version`, [
    [`raise the ${which} version`, MON, file("package.json", pack(a), pack(b))],
    [`raise the ${which} version`, TUE, file("package.json", pack(c), pack(d))],
  ], null, [[`raise the ${which} version`, { "package.json": pack(e) }, { "package.json": pack(f) }]]]),
  ["the next number, with zeros in front", [
    ["a new number please", MON, file("last.txt", "last: 0041\n", "last: 0042\n")],
    ["a new number please", TUE, file("last.txt", "last: 0042\n", "last: 0043\n")],
  ], null, [["a new number please", { "last.txt": "last: 0099\n" }, { "last.txt": "last: 0100\n" }]]],
  ["one word in the line that is named", [
    ["mark invoice 1042 as paid", MON, file("invoices.csv", bills("1038,2026-10-28,beta,80.50,open", "1042,2026-11-03,acme,1200.00,open"), bills("1038,2026-10-28,beta,80.50,open", "1042,2026-11-03,acme,1200.00,paid"))],
    ["mark invoice 1038 as paid", TUE, file("invoices.csv", bills("1038,2026-10-28,beta,80.50,open", "1042,2026-11-03,acme,1200.00,paid"), bills("1038,2026-10-28,beta,80.50,paid", "1042,2026-11-03,acme,1200.00,paid"))],
  ], ["mark invoice […] as paid", 'invoices.csv: in the line with […], turns "open" into "paid"'], [
    ["mark invoice 1051 as paid", { "invoices.csv": bills("1050,2026-12-01,acme,1051.00,open", "1051,2026-12-01,acme,10.00,open") }, { "invoices.csv": bills("1050,2026-12-01,acme,1051.00,open", "1051,2026-12-01,acme,10.00,paid") }],
    ["mark invoice 1042 as paid", { "invoices.csv": bills("1042,2026-11-03,acme,1200.00,paid") }, /is not like those before/],
    ["mark invoice 1077 as paid", { "invoices.csv": bills("1099,2026-11-03,1077,1200.00,open") }, /in the line with \[…\] is not there/],
  ]],
  ["a setting, whatever stood there", [
    ["set PORT to 8080", MON, file(".env.example", "PORT=3000\nHOST=x\n", "PORT=8080\nHOST=x\n")],
    ["set HOST to y", TUE, file(".env.example", "PORT=8080\nHOST=x\n", "PORT=8080\nHOST=y\n")],
  ], ["set [1] to [2]", '.env.example: in the line with [1], turns what is there into "[2]"'], [
    ["set PORT to 80", { ".env.example": "HOST=x\nPORT=9000\nPORTS=1\n" }, { ".env.example": "HOST=x\nPORT=80\nPORTS=1\n" }],
    ["set PORT to 80", { ".env.example": "HOST=x\nPORT=80\n" }, /"PORT=80" is there already/],
  ]],
  ["more than one word", [
    ["set the owner to Ola Berg", MON, file("p.txt", "owner: Kim Vik\nx\n", "owner: Ola Berg\nx\n")],
    ["set the owner to Eva Lund", TUE, file("p.txt", "owner: Ola Berg\nx\n", "owner: Eva Lund\nx\n")],
  ], null, [["set the owner to Mia", { "p.txt": "owner: Eva Lund\nx\n" }, { "p.txt": "owner: Mia\nx\n" }]]],
  ["new words that share one with the old ones", [
    ["title: fix the login", MON, file("t.md", "title: mend the door\nx\n", "title: fix the login\nx\n")],
    ["title: a new menu", TUE, file("t.md", "title: fix the login\nx\n", "title: a new menu\nx\n")],
  ], null, [["title: tidy up", { "t.md": "title: a new menu\nx\n" }, { "t.md": "title: tidy up\nx\n" }]]],
  ["two columns, and what is between them stays", [
    ["1042 is paid", MON, file("b.csv", "1042,open,acme,-\n1038,open,beta gmbh,-\n", `1042,paid,acme,${MON}\n1038,open,beta gmbh,-\n`)],
    ["1038 is paid", TUE, file("b.csv", `1042,paid,acme,${MON}\n1038,open,beta gmbh,-\n`, `1042,paid,acme,${MON}\n1038,paid,beta gmbh,${TUE}\n`)],
  ], null, [["1051 is paid", { "b.csv": "1050,open,x,-\n1051,open,omega,-\n" }, { "b.csv": `1050,open,x,-\n1051,paid,omega,${WED}\n` }]]],
  ["the last column, with nothing behind it", [
    ["set 1042 to paid", MON, file("b.md", "1042 | acme | open\n1038 | beta gmbh | sent\n", "1042 | acme | paid\n1038 | beta gmbh | sent\n")],
    ["set 1038 to lost", TUE, file("b.md", "1042 | acme | paid\n1038 | beta gmbh | sent\n", "1042 | acme | paid\n1038 | beta gmbh | lost\n")],
  ], null, [["set 1051 to paid", { "b.md": "1050 | x | open\n1051 | omega | open\n" }, { "b.md": "1050 | x | open\n1051 | omega | paid\n" }]]],
  ["ticked off", [
    ["tick off call the bank in todo.md", MON, file("todo.md", "- [ ] Call the bank\n- [ ] Book flights\n", "- [x] Call the bank\n- [ ] Book flights\n")],
    ["tick off book flights in todo.md", TUE, file("todo.md", "- [x] Call the bank\n- [ ] Book flights\n", "- [x] Call the bank\n- [x] Book flights\n")],
  ], ["tick off […] in todo.md", 'todo.md: in the line "- [ ] […]", turns " " into "x"'], [
    ["tick off pay rent in todo.md", { "todo.md": "- [ ] Pay rent\n- [ ] Pay rent twice\n" }, { "todo.md": "- [x] Pay rent\n- [ ] Pay rent twice\n" }],
    ["tick off pay rent in todo.md", { "todo.md": "- [x] Pay rent\n" }, /is not there/],
  ]],
  ["ticked off, with more in the line than was said", [
    ["tick off milk", MON, file("l.md", "- [ ] milk (2 l)\n- [ ] eggs (6)\n", "- [x] milk (2 l)\n- [ ] eggs (6)\n")],
    ["tick off eggs", TUE, file("l.md", "- [x] milk (2 l)\n- [ ] eggs (6)\n", "- [x] milk (2 l)\n- [x] eggs (6)\n")],
  ], null, [["tick off oat milk", { "l.md": "- [ ] milk (2 l)\n- [ ] oat milk (1 l)\n" }, { "l.md": "- [ ] milk (2 l)\n- [x] oat milk (1 l)\n" }]]],
  ["moved from one file to the other", [
    ["move milk from a.md to b.md", MON, file("a.md", "- milk\n- tea\n", "- tea\n"), file("b.md", "- x\n", "- x\n- milk\n")],
    ["move jam from c.md to d.md", TUE, file("c.md", "- x\n- jam\n", "- x\n"), file("d.md", "- y\n", "- y\n- jam\n")],
  ], null, [
    ["move tea from c.md to a.md", { "a.md": "- x\n", "c.md": "- y\n- tea\n" }, { "a.md": "- x\n- tea\n", "c.md": "- y\n" }],
    ["move tea from a.md to a.md", { "a.md": "- x\n- tea\n" }, /two of the files are the same one this time/],
  ]],
  ["moved from one list to the other", [
    ["done: call the bank", MON, file("todo.md", todo(["call the bank", "pay rent", "mail Ola"], ["old"]), todo(["pay rent", "mail Ola"], ["old", `call the bank (${MON})`]))],
    ["done: mail Ola", TUE, file("todo.md", todo(["pay rent", "mail Ola"], ["old"]), todo(["pay rent"], ["old", `mail Ola (${TUE})`]))],
  ], null, [["done: buy ink", { "todo.md": todo(["buy ink", "pay rent"], ["old"]) }, { "todo.md": todo(["pay rent"], ["old", `buy ink (${WED})`]) }]]],
  ["taken out", [
    ["remove milk from shopping.md", MON, file("shopping.md", list("bread", "milk", "eggs"), list("bread", "eggs"))],
    ["remove bread from shopping.md", MON, file("shopping.md", list("bread", "eggs", "tea"), list("eggs", "tea"))],
  ], ["remove […] from shopping.md", 'shopping.md: takes out the line "- […]"'], [
    ["remove tea from shopping.md", { "shopping.md": list("tea bags", "tea") }, { "shopping.md": list("tea bags") }],
    ["remove tea from shopping.md", { "shopping.md": list("tea", "tea") }, /there more than once/],
  ]],
  ["a number that goes down by what was said", [
    ["take 3 apples from the stock", MON, file("stock.csv", "apples,12\npears,7\n", "apples,9\npears,7\n")],
    ["take 2 pears from the stock", MON, file("stock.csv", "apples,9\npears,7\n", "apples,9\npears,5\n")],
  ], ["take [1] [2] from the stock", 'stock.csv: in the line with [2], turns what is there into "[what it was - 1]"'], [
    ["take 4 apples from the stock", { "stock.csv": "apples,9\npears,5\n" }, { "stock.csv": "apples,5\npears,5\n" }],
    ["take 4 apples from the stock", { "stock.csv": "apples,none\npears,5\n" }, /cannot be worked out/],
  ]],
  ["an amount", [
    ["take 2.50 from the cash", MON, file("cash.txt", "cash: 10.00\n", "cash: 7.50\n")],
    ["take 1 from the cash", TUE, file("cash.txt", "cash: 7.50\n", "cash: 6.50\n")],
  ], null, [["take 0.25 from the cash", { "cash.txt": "cash: 6.50\n" }, { "cash.txt": "cash: 6.25\n" }]]],
  ["from one line to another", [
    ["give 10 from acme to beta", MON, file("n.csv", "acme,57\nbeta,31\n", "acme,47\nbeta,41\n")],
    ["give 5 from beta to omega", TUE, file("n.csv", "beta,41\nomega,12\n", "beta,36\nomega,17\n")],
  ], null, [
    ["give 3 from omega to acme", { "n.csv": "omega,17\nacme,47\n" }, { "n.csv": "omega,14\nacme,50\n" }],
    ["give 3 from acme to acme", { "n.csv": "omega,17\nacme,47\n" }, /two changes meet in one line/],
  ]],
  ["a commit with a message", [
    ["commit as fix the login", MON, run("git add -A"), run('git commit -m "Fix the login"')],
    ["commit as add a logout button", TUE, run("git add -A"), run('git commit -m "Add a logout button"')],
  ], ["commit as […]", "runs `git add -A`", 'runs `git commit -m "[…]"`'], [
    ["commit as tidy up", {}, { run: ["git add -A", 'git commit -m "Tidy up"'] }],
    ["commit as 100% done", {}, /has a % in it/],
    ['commit as say "hi" to all', {}, /has a " in it/],
  ]],
  ["a call with fields", [
    ["book room 12 for 45 minutes", MON, { tool: "rooms/book", args: { room: 12, minutes: 45, who: ["me"], quiet: true } }],
    ["book room 7 for 30 minutes", TUE, { tool: "rooms/book", args: { room: 7, minutes: 30, who: ["me"], quiet: true } }],
  ], ["book room [1] for [2] minutes", 'calls rooms/book with {"room":"[1]","minutes":"[2]","who":["me"],"quiet":true}'], [["book room 3 for 90 minutes", {}, { run: [{ "rooms/book": { room: 3, minutes: 90, who: ["me"], quiet: true } }] }]]],
];

for (const [name, seen, says, next] of CHORES) {
  test(`${name}: ${seen[0][0]}`, () => {
    const habit = learned(seen);
    if (says) assert.deepEqual([habit.words, ...habit.steps], says);
    for (const [words, files, want, day] of next) {
      if (want instanceof RegExp) assert.throws(() => done(habit, words, files, day), (e) => e instanceof Unsure && want.test(e.message), `${words}: ${want}`);
      else assert.deepEqual(done(habit, words, files, day), want, words);
    }
  });
}

test("nothing to learn: too different, or it comes from somewhere habit cannot see", () => {
  const shop = (n, line) => file("shopping.md", list("bread"), list("bread", line));
  const css = (color) => lines(...Array.from({ length: 9 }, (_, i) => `.a${i} { color: ${color} }`));
  for (const [first, second, why] of [
    [["add milk to shopping.md", MON, shop(1, "milk")], ["fix the login", TUE, file("login.js", "a\n", "b\n")], /too little in common/],
    [["add milk to shopping.md", MON, shop(1, "milk")], ["add eggs to shopping.md", TUE, shop(2, "eggs (6)")], /comes from somewhere I cannot see/],
    [["write the news", MON, file("news.md", "# News\n", "# News\nIt rains.\n")], ["write the news", TUE, file("news.md", "# News\n", "# News\nThe sun is out.\n")], /comes from somewhere I cannot see/],
    [["commit it all", MON, run('git commit -am "Fix the login"')], ["commit it all", TUE, run('git commit -am "Better words"')], /comes from somewhere I cannot see/],
    [["add milk to shopping.md", MON, shop(1, "milk")], ["add eggs to shopping.md", TUE, shop(2, "eggs"), run("git add -A")], /different commands/],
    [["add milk to shopping.md", MON, shop(1, "milk")], ["add eggs to shopping.md", TUE, shop(2, "eggs"), file("log.md", "a\n", "a\nb\n")], /not the same files/],
    [["tidy up a.txt", MON, file("a.txt", "x\ny\nz\n", "z\n")], ["tidy up b.txt", TUE, file("b.txt", "1\n2\n", "2\n1\n")], /in different ways/],
    [["sum up a.txt", MON, file("a.txt", "x\ny\n", "xy\n")], ["sum up b.txt", TUE, file("b.txt", "1\n2\n", "12\n")], /several lines became fewer/],
    [["note: rain", MON, file("log.md", null, "- rain\n")], ["note: sun", TUE, file("log.md", "- rain\n", "- rain\n- sun\n")], /which files belong together/],
    [["add milk to a.md", MON, file("a.md", "- x\n", "- x\n- milk\n"), run("npm test")], ["add tea to a.md", TUE, run("npm test"), file("a.md", "- x\n", "- x\n- tea\n")], /which files belong together/],
    // It was the line below the headline both times, but that is not what was said.
    [["close login now", MON, file("t.md", "# Todo\n\nloginpage, by Ola: open\n", "# Todo\n\nloginpage, by Ola: done\n")], ["close export now", TUE, file("t.md", "# Todo\n\nexportpage, by Kim: open\n", "# Todo\n\nexportpage, by Kim: done\n")], /which line it is/],
    [["take the first one out", MON, file("l.md", list("milk", "tea"), list("tea"))], ["take the first one out", TUE, file("l.md", list("tea", "jam"), list("jam"))], /which line it is/],
    [["add c to x.txt", MON, file("x.txt", "a\r\nb\r\n", "a\nb\nc\n")], ["add d to x.txt", TUE, file("x.txt", "a\r\nb\r\n", "a\nb\nd\n")], /do the examples again/],
    [["commit as nearly done", MON, run('git commit -m "nearly done"')], ["commit as 100% done", TUE, run('git commit -m "100% done"')], /"100%" could mean something else in a command/],
    [["paint it red", MON, file("a.css", css("blue"), css("red"))], ["paint it green", TUE, file("a.css", css("red"), css("green"))], /more places were changed than a person would check/],
    // It was not said that the first word does not matter. So it is not a habit to be offered.
    [["quickly run the report", MON, run("npm run report")], ["please, run the report", TUE, run("npm run report")], /makes no difference/],
    [["add milk to shopping.md", MON, file("shopping.md", "# A\r\n- b\n", "# A\r\n- b\n- milk\n")], ["add tea to shopping.md", TUE, file("shopping.md", "# A\r\n- b\n", "# A\r\n- b\n- tea\n")], /two kinds of line ends/],
  ]) assert.throws(() => learned([first, second]), (e) => e instanceof NoHabit && why.test(e.message), `${first[0]} / ${second[0]}: ${why}`);
});

test("more words than before are left to the model, unless they stand in the file", () => {
  const habit = learned([["add milk to a.md", MON, file("a.md", "- x\n", "- x\n- milk\n")], ["add eggs to a.md", TUE, file("a.md", "- x\n- milk\n", "- x\n- milk\n- eggs\n")]]);
  for (const text of ["- x\n- milk\n", "- x\n- goat milk\n"]) assert.throws(() => done(habit, "add oat milk to a.md", { "a.md": text }), /"oat milk" has more words than the examples had/);
  assert.deepEqual(done(habit, "add oat milk to a.md", { "a.md": "- x\n- Oat milk (2 l)\n" }), { "a.md": "- x\n- Oat milk (2 l)\n- oat milk\n" });
});

test("a date that a word like yesterday stood for is no part of a habit: tomorrow it is another one", () => {
  const start = hours("2026-12-18,30,beta", "2026-12-01,15,omega");
  const twice = (words, more, day, [one, two] = [WED, WED]) => {
    const rows = [`${day},60,acme\n`, `${day},20,beta\n`];
    return [[`${words} 60 minutes on acme${more}`, one, file("hours.csv", start, start + rows[0])], [`${words} 20 minutes on beta${more}`, two, file("hours.csv", start + rows[0], start + rows[0] + rows[1])]];
  };
  for (const more of [" yesterday", " on monday", " last tuesday", " two days ago", " i går", " på mandag", " forrige tirsdag", " for to dager siden"]) {
    assert.throws(() => learned(twice("log", more, "2026-12-22")), (e) => e instanceof NoHabit && /another day/.test(e.message), more);
  }
  assert.throws(() => learned(twice("log", " on friday", "2026-12-18", [MON, TUE])), /another day/); // last Friday was the same day on Monday and on Tuesday
  // Today is the day of the request, and a fixed date is fine where no word stands for it.
  assert.deepEqual(done(learned(twice("log", " today", WED)), "log 5 minutes on omega today", { "hours.csv": start }, "2026-12-24"), { "hours.csv": `${start}2026-12-24,5,omega\n` });
  assert.deepEqual(done(learned(twice("plan", "", "2027-01-15")), "plan 5 minutes on omega", { "hours.csv": start }), { "hours.csv": `${start}2027-01-15,5,omega\n` });
});

test("what a person says stays a word in a command, whatever it is", () => {
  const page = learned([["open page user card", MON, run("start user-card.html")], ["open page price tag", TUE, run("start price-tag.html")]]);
  assert.deepEqual(done(page, "open page my shop", {}), { run: ["start my-shop.html"] });
  const open = learned([["check page one", MON, run("node check.mjs one")], ["check page two", TUE, run("node check.mjs two")]]);
  for (const value of ["a&calc", "a|b", "a>b", "%PATH%", 'a"b', "a^b", "a b", "a;b", "!x"]) assert.throws(() => done(open, `check page ${value}`, {}), Unsure, value);
  const flag = learned([["check page one", MON, run("node check.mjs one -v")], ["check page two", TUE, run("node check.mjs two -v")]]);
  assert.deepEqual(done(flag, "check page three", {}), { run: ["node check.mjs three -v"] });
  for (const value of ["/all", "-f"]) assert.throws(() => done(flag, `check page ${value}`, {}), Unsure, value);
});

test("H2 a command argument never hides the tool or its other fixed arguments", () => {
  const example = (name) => [`open class for ${name}`, MON, { tool: "classes/create", args: { command: `start ${name}`, venue: "Room 3" } }];
  const habit = learned([example("oak"), example("willow")]);
  assert.deepEqual(habit.steps, ['calls classes/create with {"command":"start […]","venue":"Room 3"}']);
  assert.deepEqual(done(habit, "open class for maple", {}), { run: [{ "classes/create": { command: "start maple", venue: "Room 3" } }] });
});

test("a digit by itself before an arrow is no text for cmd.exe, so the model does it", () => {
  const book = (line) => run(`echo ${line}>>hours.csv 2>nul`);
  const log = learned([["log 45 minutes on acme", MON, book(`${MON},acme,45`)], ["log 30 minutes on beta", TUE, book(`${TUE},beta,30`)]]);
  assert.deepEqual(done(log, "log 15 minutes on acme", {}), { run: [`echo ${WED},acme,15>>hours.csv 2>nul`] });
  assert.throws(() => done(log, "log 5 minutes on acme", {}), /a digit by itself before an arrow/); // nothing would be in the file
  assert.throws(() => learned([["log 5 minutes", MON, run("echo 5>>a.csv")], ["log 45 minutes", TUE, run("echo 45>>a.csv")]]), /a digit by itself before an arrow/);
  const note = learned([["jot down milk", MON, run("echo milk>>a.txt")], ["jot down tea", TUE, run("echo tea>>a.txt")]]);
  for (const value of ["15", "v5"]) assert.deepEqual(done(note, `jot down ${value}`, {}), { run: [`echo ${value}>>a.txt`] });
  assert.throws(() => done(note, "jot down 5", {}), Unsure);
});

// ---- the parts ---------------------------------------------------------------------------------

test("requests: what is the same each time, and what is said this time", () => {
  const first = (...requests) => show(patterns(requests)[0] ?? [], requests.at(-1));
  for (const [requests, want] of [
    [["add milk to shopping.md", "add oat milk to shopping.md"], "add […] to shopping.md"],
    [["Add milk to shopping.md.", "please add tea to shopping.md"], "add […] to shopping.md"],
    [["log 45 minutes on acme", "log 30 minutes on beta gmbh"], "log [1] minutes on [2]"],
    [["log 45 minutes on acme", "log 45 minutes on beta"], "log [1] minutes on [2]"], // a number can always be another one
    [["todo: call Ola", "todo: pay the rent"], "todo: […]"],
    [["Neuer Eintrag: Ärger mit Übergrößen", "neuer Eintrag: Öl"], "neuer Eintrag: […]"],
    [['put "a b" on the list', 'put "c" on the list'], 'put "[…]" on the list'],
    [["start the day", "Start the day!"], "Start the day"],
  ]) assert.equal(first(...requests), want);
  for (const requests of [["fix it", "test it"], ["milk", "eggs"], ["add milk", "add eggs"], ["a b c", "d e f"], ["put a in b on c at d by e", "put 1 in 2 on 3 at 4 by 5"]]) assert.deepEqual(patterns(requests), [], String(requests));
  const both = ["3 apples came in", "2 pears came in"];
  assert.deepEqual(patterns(both).map((p) => show(p, both[1])), ["[…] came in", "[1] [2] came in"]);
  const ola = ["mail Ola about the rent", "mail Ola Berg about the rent"];
  assert.deepEqual(patterns(ola).map((p) => show(p, ola[1])), ["mail Ola […] the rent", "mail […] about the rent"]);
  const [pattern] = patterns(["move milk to the fridge", "move eggs to the table"]);
  assert.deepEqual(match(pattern, "move tea to the garden").map((b) => b.value), ["tea", "garden"]);
  assert.equal(match(pattern, "move tea to the garden to the left"), null); // two ways to read it
  assert.equal(match(pattern, `move ${"x".repeat(300)} to the garden`), null);
  assert.deepEqual([4, 5].map((n) => isPattern(["add", ...Array(n).fill("\0")])), [true, false]); // more would take forever, and a file can say anything
  assert.equal(tidy("  Please   add milk, please!! "), "add milk");
  assert.equal(tidy("open the cafe\u0301"), "open the caf\u00e9"); // the same letter, written in two ways
});

test("a value of another kind than before is not what the habit was made for", () => {
  for (const [value, before, why] of [
    ["45", ["30", "15"], null], ["4.5", ["30", "15"], null], ["soon", ["30", "15"], /another kind/], ["2026-12-24", ["2026-12-21", "2026-12-22"], null], ["tomorrow", ["2026-12-21", "2026-12-22"], /another kind/],
    ["2.0.0", ["1.4.0", "1.4.1"], null], ["2", ["1.4.0", "1.4.1"], /another kind/], ["b.md", ["a.md", "c.md"], null], ["b.js", ["a.md", "c.md"], /never a file like/], ["INV-7", ["INV-1", "INV-2"], null], ["the last one", ["INV-1", "INV-2"], /another kind/],
    ["tea", ["milk", "eggs"], null], ["tea and jam", ["milk", "eggs"], /more than one thing/], ["bread and butter", ["fish and chips", "eggs"], null], ["Milch und Brot", ["Milch", "Brot"], /more than one thing/], ["melk og brød", ["melk", "brød"], /more than one thing/],
    ["it", ["milk", "eggs"], /points at something/], ["these two", ["milk", "eggs"], /points at/], ["that one", ["that bread", "eggs"], null],
    ["tea (green)", ["milk", "eggs"], /has a \( in it/], ["a, b", ["milk", "eggs"], /has a ,/], ["rock'n'roll", ["milk", "eggs"], null], ["x".repeat(60), ["milk", "eggs"], /much longer/],
  ]) why ? assert.match(strange(value, before) ?? "", why, value) : assert.equal(strange(value, before), undefined, value);
});

test("dates in the ways people write them, in twelve languages", () => {
  const days = ["2026-12-07", "2027-03-08", "2027-05-04"]; // two Mondays and a Tuesday
  const twice = (a, b) => learned([["new page for milk", days[0], file("milk.md", null, `# milk\n${a}\n`)], ["new page for eggs", days[1], file("eggs.md", null, `# eggs\n${b}\n`)]]);
  const long = (language) => days.map((d) => new Intl.DateTimeFormat(language, { weekday: "long", day: "numeric", month: "long", year: "numeric", timeZone: "UTC" }).format(new Date(d)));
  const written = [
    days, ["07.12.2026", "08.03.2027", "04.05.2027"], ["7.12.2026", "8.3.2027", "4.5.2027"], ["12/7/2026", "3/8/2027", "5/4/2027"], ["07/12/2026", "08/03/2027", "04/05/2027"], ["20261207", "20270308", "20270504"], ["2026/12/07", "2027/03/08", "2027/05/04"],
    ["Mon 7 Dec 2026", "Mon 8 Mar 2027", "Tue 4 May 2027"], ["Mo, 7. Dez 2026", "Mo, 8. März 2027", "Di, 4. Mai 2027"], ["2026-W50 x 2026-12-07", "2027-W10 x 2027-03-08", "2027-W18 x 2027-05-04"], ["KW 50", "KW 10", "KW 18"], ["(c) 2026, 7. Dezember 2026", "(c) 2027, 8. März 2027", "(c) 2027, 4. Mai 2027"],
    ...["en", "de", "nb", "da", "sv", "fi", "nl", "fr", "it", "es", "pt", "pl"].map(long),
  ];
  for (const [a, b, c] of written) assert.deepEqual(done(twice(a, b), "new page for tea", {}, days[2]), { "tea.md": `# tea\n${c}\n` });
  // One of two values that were the same so far.
  const cans = learned([["paint 5 walls with 5 cans", MON, file("a.md", "x\n", "x\n5\n")], ["paint 7 walls with 7 cans", TUE, file("a.md", "x\n5\n", "x\n5\n7\n")]]);
  for (const words of ["paint 5 walls with 55 cans", "paint 55 walls with 5 cans"]) assert.throws(() => done(cans, words, { "a.md": "x\n" }), /do not say if it is "5+" or "5+"/);
  // On these two days nobody can tell if it is 01.03. or 1.3.
  const open = learned([["new page for milk", MON, file("milk.md", null, "21.12.2026\n")], ["new page for eggs", TUE, file("eggs.md", null, "22.12.2026\n")]]);
  assert.deepEqual(done(open, "new page for tea", {}, "2027-10-11"), { "tea.md": "11.10.2027\n" });
  assert.throws(() => done(open, "new page for tea", {}, days[2]), /do not say if it is "04\.05\.2027" or "4\.5\.2027"/);
});

test("H4 both ends of the ISO year, including a week in a filename learned within one year", () => {
  const weekly = (name, day, week) => [`make page for ${name}`, day, file(`${week}/${name}.md`, null, `${week} on ${day} (Week ${Number(week.slice(-2))})\n`)];
  const habit = learned([weekly("north", "2026-12-07", "2026-W50"), weekly("east", "2026-12-14", "2026-W51")]);
  for (const [day, week] of [
    ["2024-12-30", "2025-W01"], ["2024-12-31", "2025-W01"], ["2026-12-31", "2026-W53"],
    ["2027-01-03", "2026-W53"], ["2027-01-04", "2027-W01"], ["2022-01-01", "2021-W52"],
  ]) {
    const [words, , want] = weekly("west", day, week);
    assert.deepEqual(done(habit, words, {}, day), { [want.file]: want.after }, day);
  }
});

test("names of files in the ways people make them", () => {
  for (const [a, b, c] of [
    ["winter-tires", "blue-cafe-door", "aerlig-tale"], ["winter_tires", "blue_cafe_door", "aerlig_tale"], ["WinterTires", "BlueCafeDoor", "AerligTale"], ["winterTires", "blueCafeDoor", "aerligTale"], ["WINTER_TIRES", "BLUE_CAFE_DOOR", "AERLIG_TALE"],
    ["Winter tires", "Blue café door", "Ærlig tale"], ["winter-tires", "blue-café-door", "ærlig-tale"], ["Winter Tires", "Blue Café Door", "Ærlig Tale"],
  ]) {
    const habit = learned([["page for winter tires", MON, file(`p/${a}.md`, null, "x\n")], ["page for blue café door", TUE, file(`p/${b}.md`, null, "x\n")]]);
    assert.deepEqual(done(habit, "page for ærlig tale", {}), { [`p/${c}.md`]: "x\n" });
  }
  const german = learned([["page for große Türen", MON, file("p/grosse-tueren.md", null, "x\n")], ["page for alte Öfen", TUE, file("p/alte-oefen.md", null, "x\n")]]);
  assert.deepEqual(done(german, "page for späte Äpfel", {}), { "p/spaete-aepfel.md": "x\n" });
  // It was December both times. In January nobody knows if the 12 was the month.
  const month = learned([["page for milk", MON, file("p/12/milk.md", null, "x\n")], ["page for eggs", TUE, file("p/12/eggs.md", null, "x\n")]]);
  assert.deepEqual(done(month, "page for tea", {}), { "p/12/tea.md": "x\n" });
  assert.throws(() => done(month, "page for tea", {}, "2027-01-04"), /do not say if it is/);
});

test("a change becomes calls that file.edit accepts, and that give the same file", () => {
  let seed = 7;
  const roll = (n) => (seed = (seed * 48271) % 2147483647) % n;
  for (let n = 0; n < 4000; n++) {
    const eol = roll(3) ? "\n" : "\r\n";
    const some = () => Array.from({ length: 1 + roll(9) }, () => ["a", "b", "", "- a", "  }", "x y"][roll(6)]);
    const before = some(), after = [...before];
    for (let k = 1 + roll(3); k--; ) after.splice(roll(after.length + 1), roll(3), ...some().slice(0, roll(3)));
    const [from, to] = [before, after].map((l) => l.join(eol) + (roll(4) ? eol : ""));
    if (from === to || !from) continue;
    assert.equal(edits(from, to).reduce((text, e) => (text === null ? null : edited(text, e)), from), to, JSON.stringify([from, to]));
  }
});

test("if it is not known whether the last line has an end, a change is right with and without one", () => {
  let seed = 11;
  const roll = (n) => (seed = (seed * 48271) % 2147483647) % n;
  const tools = new Set(["file.edit"]);
  for (let n = 0; n < 4000; n++) {
    const eol = roll(3) ? "\n" : "\r\n";
    const before = Array.from({ length: 1 + roll(9) }, () => ["a", "b", "", "- a", "  }", "x y"][roll(6)]);
    const after = [...before];
    for (let k = 1 + roll(3); k--; ) after.splice(roll(after.length + 1), roll(3), ...["b", "", "- a", "c"].slice(roll(4), roll(5)));
    const [from, to] = [before, after].map((l) => l.join(eol));
    // An empty last line would be the end of the one before it.
    if (from === to || !before.at(-1) || !after.at(-1)) continue;
    const made = calls(file("a.md", from + eol, to + eol), tools, true);
    for (const end of ["", eol]) assert.equal(made.reduce((text, { tool, args }) => (text === null ? null : tool === "file.edit" ? edited(text, args) : args.content), from + end), to + end, JSON.stringify([from, to, end]));
  }
});

test("which habit: the one that says most, and none if two say the same", () => {
  const habits = [["add", "\0", "to", "\0"], ["add", "\0", "to", "shopping.md"], ["\0", "milk", "to", "shopping.md"]].map((pattern) => ({ pattern }));
  assert.equal(choose(habits.slice(0, 2), "add tea to shopping.md"), habits[1]);
  assert.equal(choose(habits.slice(0, 2), "add tea to office.md"), habits[0]);
  assert.equal(choose(habits, "add milk to shopping.md"), null);
  assert.equal(choose(habits, "remove tea"), null);
});

test("one more example: about a habit there is, a wider one, or a new one", () => {
  const add = (what, name, day, before) => ({ words: `add ${what} to ${name}`, day, steps: [file(name, before, `${before}- ${what}\n`)] });
  const [milk, eggs] = [add("milk", "a.md", MON, "- x\n"), add("eggs", "a.md", TUE, "- y\n- z\n- x\n")];
  const none = { habits: [], seen: [], never: [] };
  assert.equal(study(none, milk), null);
  const found = study({ ...none, seen: [milk] }, eggs);
  assert.deepEqual([found.learned.words, found.habit, found.from, found.examples], ["add […] to a.md", undefined, undefined, [milk, eggs]]);
  const habit = { pattern: found.learned.pattern, examples: found.examples };
  const more = study({ ...none, habits: [habit] }, add("tea", "a.md", WED, "- 1\n"));
  assert.deepEqual([more.habit, more.from, more.examples.length], [habit, undefined, 3]);
  const wider = study({ ...none, habits: [habit] }, add("tape", "b.md", WED, "- 1\n"));
  assert.deepEqual([wider.habit, wider.from, wider.learned.words], [undefined, habit, "add [1] to [2]"]);
  assert.equal(study({ ...none, habits: [{ ...habit, doubt: true }] }, add("tape", "b.md", WED, "- 1\n")), null);
  assert.equal(study({ habits: [], seen: [milk], never: [{ pattern: habit.pattern }] }, eggs), null);
  assert.deepEqual(study({ ...none, seen: [milk, eggs] }, add("tea", "a.md", WED, "- 1\n")).examples.map((e) => e.words), ["add eggs to a.md", "add tea to a.md"]); // the newest
  const six = ["a", "b", "c", "d", "e", "f"].map((what) => add(what, "a.md", MON, "- 1\n"));
  assert.deepEqual(study({ ...none, habits: [{ ...habit, examples: six }] }, eggs).examples, [...six.slice(1), eggs]);
});

test("a file is edited if there is a tool for that, and written if not", () => {
  const step = file("a.md", "- x\n", "- x\n- y\n");
  const tools = (...ids) => calls(step, new Set(ids)).map((c) => [c.tool, c.args]);
  assert.deepEqual(tools("file.edit", "file.write"), [["file.edit", { path: "a.md", old: "- x\n", new: "- x\n- y\n" }]]);
  assert.deepEqual(tools("file.write"), [["file.write", { path: "a.md", content: "- x\n- y\n" }]]);
  assert.deepEqual(calls({ ...step, before: "" }, new Set(["file.edit"])).map((c) => c.tool), ["file.write"]); // nothing in it that could be replaced
});

test("large files and odd ones take no time", () => {
  const long = Array.from({ length: 1000 }, (_, i) => `- entry ${(i * 7919) % 1000} of a long list of things`);
  const same = Array(2000).fill("- a a a a a a");
  const word = "a".repeat(40_000);
  const page = (words, n) => [words, MON, file(`${words.split(" ")[2]}.md`, null, "a".repeat(n))];
  const start = Date.now();
  assert.throws(() => learned([page("new page a", 1000), page("new page aa", 2000)]), NoHabit); // there are two million ways to read this
  assert.ok(Date.now() - start < 3000, `${Date.now() - start} ms`);
  for (const all of [long, same, [word, "- x"], [`- ${"a b ".repeat(10_000)}`, "- x"], Array(3000).fill("")]) {
    const began = Date.now();
    const text = (...more) => `${[...all, ...more].join("\n")}\n`;
    try {
      const habit = learned([["add aa to big.md", MON, file("big.md", text(), text("- aa"))], ["add a a to big.md", TUE, file("big.md", text("- aa"), text("- aa", "- a a"))]]);
      done(habit, "add b to big.md", { "big.md": text("- aa", "- a a") });
    } catch (e) {
      if (!(e instanceof Unsure)) throw e;
    }
    assert.ok(Date.now() - began < 3000, `${Date.now() - began} ms for ${all.length} lines`);
  }
});

test("3,000 made-up chores: as many are done right as ever, the rest is left to the model, and none is done wrong", () => {
  const { table: how, held } = count(Array.from({ length: 3000 }, (_, i) => i + 1));
  const sum = Object.values(how).reduce((a, b) => Object.fromEntries(Object.keys(a).map((k) => [k, a[k] + b[k]])));
  assert.equal(sum.right + sum.unsure + sum.model + sum.wrong, 6000);
  assert.ok(sum.right >= 5146 && sum.wrong === 0, JSON.stringify(sum)); // the same chores each time, so a small step back shows
  assert.ok(sum.right - held >= 5066, `${held} were worked out and still left to the model`); // a value with more words than before
});
