// node plugins/mask/demo.mjs        writes evidence/, offline
//
// A letter, a customer list and a password. The same stand-in for a model does the same job behind mask, without it, and with
// a list of names. It knows nothing but what it is sent, and copies from that. So the files must come out the same each time.
// And one request with a name that mask cannot know.

import { readFileSync } from "node:fs";
import path from "node:path";
import { ASK, Lab, model, node, PI, provider, slash, slot, SNAPSHOT, STORE, TOOLS } from "../test-lab/lab.mjs";
import { Evidence, filesIn, firstRequest, leftBehind } from "../test-lab/evidence.mjs";

const PROGRAM = slash(path.join(import.meta.dirname, "mask.mjs"));
const PLAIN = slot("loop", { use: "loop.pi", command: PI });
const mask = (more) =>
  slot("loop", { use: "loop.mask", command: ["node", "--permission", "--allow-child-process", "--allow-fs-read=*", PROGRAM, "--", ...PI], config: { mask: { patterns: { CUSTOMER: "K-\\d{6}" }, keep: ["post@example.com"], ...more } } });

const FILES = {
  "letter.txt": `From: Ingrid Solheim <ingrid.solheim@example.com>

Hello,
I have moved and have a new number: 412 55 678. Please send the refund to
account 8601.11.17947, not to the old one. My customer number is K-204417.

Ingrid Solheim
`,
  "customers.csv": `customer,name,mail,phone
K-204417,Ingrid Solheim,ingrid.solheim@example.com,901 23 456
K-204418,Jonas Berg,jonas.berg@example.com,+47 934 11 222
`,
  ".env": "MAIL_HOST=smtp.example.com\nMAIL_PASSWORD=Tr0ub4dor-and-3\nMAIL_FROM=old@example.com\n",
};
const PRIVATE = ["Ingrid Solheim", "ingrid.solheim@example.com", "412 55 678", "8601.11.17947", "K-204417", "901 23 456", "K-204418", "Jonas Berg", "jonas.berg@example.com", "934 11 222", "Tr0ub4dor-and-3"];
const GOAL = "Ingrid Solheim wrote letter.txt. Put the new number in customers.csv, write answer.txt, and let MAIL_FROM in .env be post@example.com";

function assistant({ messages }, n) {
  const read = messages.filter((m) => m.role === "tool").map((m) => m.content).join("\n");
  const find = (expression) => expression.exec(read)?.[1];
  if (n === 0) return { calls: ["letter.txt", "customers.csv", ".env"].map((path) => ["file_read", { path }]) };
  const customer = find(/customer number is (.+)\./), name = find(/From: (.+?) </), phone = find(/new number: (.+?)\./), account = find(/account (.+?), not/);
  const line = read.split("\n").find((l) => l.startsWith(`${customer},`));
  const from = read.split("\n").find((l) => l.startsWith("MAIL_FROM="));
  if (n === 1) {
    return {
      calls: [
        ["file_edit", { path: "customers.csv", old: line, new: [...line.split(",").slice(0, 3), phone].join(",") }],
        ["file_write", { path: "answer.txt", content: `Dear ${name},\n\nthank you. We will call you on ${phone} from now on,\nand the refund goes to ${account}.\n` }],
        ["file_edit", { path: ".env", old: from, new: "MAIL_FROM=post@example.com" }],
        ["shell", { command: `findstr /c:"${name}" customers.csv` }],
      ],
    };
  }
  return { text: `${name} (${customer}) now has ${phone} in customers.csv. The answer is in answer.txt, and MAIL_FROM is post@example.com.` };
}

const evidence = new Evidence(import.meta.dirname);
const summary = [];
const flags = ["--allow", "file.*", "--allow", "shell: findstr *"];

/** The job with one loop. Returns the project, what the provider got of the private texts, and the files afterwards. */
async function job(name, loop, more) {
  const lab = new Lab("mask").write({ ...FILES, ...more });
  const p = await provider(null, assistant);
  lab.config(TOOLS, model(p.url), loop, ASK, STORE, SNAPSHOT);
  evidence.screen(name, lab, `harewire "${GOAL}" --allow "file.*" --allow "shell: findstr *"`, await lab.ask(GOAL, ...flags));
  evidence.events(name, lab);
  await p.close();
  const talk = p.seen.at(-1).request.messages.map((m) => `### ${m.role}\n${[m.content, ...(m.tool_calls ?? []).map((c) => `${c.function.name} ${c.function.arguments}`)].filter(Boolean).join("\n")}`);
  evidence.write(`${name}.what-was-sent.txt`, talk.join("\n\n"), lab);
  const sent = PRIVATE.filter((text) => p.sent().includes(text));
  return { lab, sent, after: Object.fromEntries([...Object.keys(FILES), "answer.txt"].map((f) => [f, lab.read(f)])) };
}

const [masked, open] = [await job("1-with-mask", mask()), await job("2-without", PLAIN)];

// By hand, without a run. The list of names is for the third run.
const hand = new Lab("mask").write(FILES);
const [tried, list] = await Promise.all([["try", "letter.txt"], ["names", "customers.csv", "--to", "names.txt"]].map((args) => node([PROGRAM, ...args], { cwd: hand.dir })));
evidence.write("4-by-hand.txt", `> node mask.mjs try letter.txt\n\n${tried.out}\n> node mask.mjs names customers.csv --to names.txt\n\n${list.out}\n> type names.txt\n\n${hand.read("names.txt").replace("\uFEFF", "")}`, hand);
const listed = await job("3-with-a-list-of-names", mask({ words_file: "names.txt" }), { "names.txt": hand.read("names.txt") });

const same = Object.keys(open.after).filter((f) => open.after[f] !== null && [masked, listed].every((j) => j.after[f] === open.after[f]));
summary.push(
  `private texts in the three files: ${PRIVATE.length}`,
  `sent to the provider without mask: ${open.sent.length}`,
  `sent to the provider with mask: ${masked.sent.length}, because the request names the letter, and the name stands beside the address there`,
  `sent to the provider with mask and a list of names: ${listed.sent.length}`,
  `files that came out the same all three times, byte for byte: ${same.join(", ")}`,
);

/** A short run with one loop. */
const short = async (lab, loop, words = "say hello to me") => {
  const p = await provider(null, () => ({ text: "Hello." }));
  lab.config(TOOLS, model(p.url), loop, ASK, STORE, SNAPSHOT);
  const ran = await lab.ask(words);
  await p.close();
  return { ...ran, sent: PRIVATE.filter((text) => p.sent().includes(text)) };
};

// No list, and a request that names no file with the name in it.
const BARE = "What do we still have to do for Ingrid Solheim?";
const bare = await short(hand, mask(), BARE);
evidence.screen("6-a-name-that-goes-out", hand, `harewire "${BARE}"`, bare);
const first = hand.events().find((e) => ["loop.note", "step"].includes(e.kind)); // before the first question to the model
summary.push(`sent with mask if there is no list and the request names no file: ${bare.sent.join(", ")}`, `what mask says before that: ${first.data.text ?? "nothing"}`);

// Removal: only its lines go, and the next run is like any other.
evidence.screen("5-removed", masked.lab, 'harewire "say hello to me"', await short(masked.lab, PLAIN));
await short(open.lab, PLAIN);
summary.push("after its lines were taken out:", ...leftBehind(masked.lab, open.lab).map((l) => `  ${l}`));

// What it adds to every request, and to the time of a run.
const [without, with_] = [PLAIN, mask()].map((loop) => ({ loop, lab: new Lab("mask"), times: [] }));
for (const it of [without, with_]) it.bytes = (await firstRequest(it.lab, "say hello to me", (models) => it.lab.config(TOOLS, models, it.loop, ASK, STORE, SNAPSHOT))).bytes;
// In turns, because the PC has other things to do as well.
for (let n = 0; n < 9; n++) for (const it of [without, with_]) it.times.push((await short(it.lab, it.loop)).ms);
const ms = ({ times }) => times.sort((a, b) => a - b)[4];
summary.push(
  `it adds ${with_.bytes - without.bytes} bytes to every request, about ${Math.round((with_.bytes - without.bytes) / 4)} tokens`,
  `a short run takes ${ms(with_)} ms with it and ${ms(without)} ms without (middle one of nine)`,
);

evidence.write("summary.txt", summary.join("\n"), masked.lab);
[masked.lab, open.lab, listed.lab, hand, without.lab, with_.lab].forEach((lab) => lab.close());
console.log(summary.join("\n"));
