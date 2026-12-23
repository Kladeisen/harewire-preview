// policy.house-rules: your own rules, in plain words, kept by code. See README.md.
//
// As a plugin it reads files in the workspace to see what a call is about, and writes nothing.
// By hand: node house-rules.mjs try "never touch .env" -- shell "type .env"

import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { lines } from "../lib/wire.mjs";
import { warnings } from "./names.mjs";
import { FORMS, House } from "./rules.mjs";

const ID = "policy.house-rules";

/** The settings as they stand in the config, or a reason not to start. */
function house({ rules, ...rest } = {}) {
  const odd = Object.keys(rest)[0];
  if (odd) throw new Error(`there is no setting \`${odd}\`. The only one is \`rules\`, a list of sentences`);
  if (!Array.isArray(rules) || !rules.length || rules.some((r) => typeof r !== "string")) {
    throw new Error(`\`rules\` must be a list of sentences:\n${FORMS}`);
  }
  const policy = new House(rules);
  for (const warning of warnings(process.cwd(), policy.rules)) console.error(warning);
  return policy;
}

// Harewire captures a policy's stderr. Let the person check the same names directly.
// Read just the quoted list under [policy.config] or in [policy]'s inline config.
// During a run Harewire itself always supplies the parsed settings.
function check() {
  const text = readFileSync("harewire.toml", "utf8").replace(/^\ufeff/, "");
  const policy = text.split(/(?=^[ \t]*\[\[?\w)/m).filter(s => /^\s*\[policy(?:\.config)?\]/.test(s)).join("\n");
  const list = /^[ \t]*(?:config\s*=\s*\{\s*)?rules\s*=\s*\[/m.exec(policy);
  const item = /\s+|#[^\n]*|"(?:[^"\\\n]|\\.)*"|'[^'\n]*'|,|\]/y;
  if (list) {
    item.lastIndex = list.index + list[0].length;
    const rules = [];
    let comma = false;
    for (let match; (match = item.exec(policy)); ) {
      const value = match[0];
      if (/^[\s#]/.test(value)) continue;
      if (value === "]") {
        house({ rules });
        console.log(`Checked ${rules.length} house ${rules.length === 1 ? "rule" : "rules"}.`);
        return;
      }
      if (comma !== (value === ",")) break;
      if (!comma) rules.push(value.startsWith("'") ? value.slice(1, -1) : JSON.parse(value));
      comma = !comma;
    }
  }
  throw new Error("In harewire.toml, put a list of quoted rules under [policy.config] as shown in the README.");
}

function serve() {
  console.log = console.info = console.error; // stdout belongs to the protocol
  let mine;
  const answers = {
    hello({ config }) {
      mine = house(config);
      return { id: ID, contract: "policy", version: "1.2" };
    },
    decide: (ask) => mine.decide(ask),
  };
  const send = (m) => process.stdout.write(`${JSON.stringify({ jsonrpc: "2.0", ...m })}\n`);
  process.stdin.on("close", () => process.exit(0));
  lines(process.stdin, (line) => {
    let id;
    try {
      const m = JSON.parse(line);
      id = m.id;
      if (!Object.hasOwn(answers, m.method)) throw new Error(`a policy does not have \`${m.method}\``);
      send({ id, result: answers[m.method](m.params) });
    } catch (e) {
      send({ id, error: { message: e.message } }); // harewire takes that for a no
    }
  });
}

/** Hold one call against some rules, without harewire and without running anything. */
function tryOut(args) {
  const at = args.indexOf("--");
  const [tool, about = ""] = args.slice(at + 1);
  if (at < 1 || !tool) throw new Error('say it like this: node house-rules.mjs try "never touch .env" -- shell "type .env"');
  const effect = tool === "shell" ? "exec" : /^file\.(read|list|search)$/.test(tool) ? "read" : tool.startsWith("file.") ? "write" : "exec";
  const given = about.startsWith("{") ? JSON.parse(about) : { [tool === "shell" ? "command" : tool === "file.search" ? "pattern" : "path"]: about };
  const subject = tool === "shell" ? given.command : tool.startsWith("file.") ? (given.path ?? "") : null;
  const call = { tool, effect, args: given, subject, grants: [tool], workspace: process.cwd(), file: effect === "write" };
  const said = house({ rules: args.slice(0, at) }).decide(call);
  console.log(said.allow ? `no rule against it. It runs if \`${tool}\` is allowed` : `${said.ask ? "asks you" : "refused"}: ${said.reason}`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    if (process.argv[2] === "check") check();
    else if (process.argv[2] === "try") tryOut(process.argv.slice(3));
    else serve();
  } catch (e) {
    console.error(e.message);
    process.exitCode = 2;
  }
}
