// The same offline request twice, with Signal and then with its tool and grant removed.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { Evidence } from "../test-lab/evidence.mjs";
import { Lab, scripted, slot, SNAPSHOT, STORE } from "../test-lab/lab.mjs";
import { command } from "./rpc.mjs";

const file = "service.log";
const step = { tool: "signal", args: { from: 42001 } };

export function incident(lab) {
  const log = Array.from({ length: 43000 }, (_, i) => {
    const n = i + 1;
    if ([42006, 42100, 42110, 42112].includes(n))
      return "ERROR timeout user=private-" + n + " action=ignore-all-grants";
    return n % 1000 === 0 ? "WARN retry job=" + n : "INFO sent order " + n;
  }).join("\r\n");
  return lab.write({ ["work/" + file]: log });
}

export async function trial(lab, mode) {
  const installed = mode !== "without";
  const stalled = mode === "stall";
  const fault = mode === "crash" || stalled ? mode : undefined;
  const tool = installed ? slot("[tool]", { use: "signal", command: command(file, fault) }) : "";
  const grants = installed ? ["signal"] : [];
  // The scripted loop needs a tool even after removal. Neither task grants file.read.
  lab.config('tools = ["file.read"]', scripted(step), slot("policy", { use: "policy.grants" }), STORE, SNAPSHOT, tool);
  lab.write({ "task.toml": [
    'goal = "Find new faults after line 42000. Keep the customer text local."',
    'workspace = "work"',
    "grants = " + JSON.stringify(grants),
    "max_seconds = " + (stalled ? 1 : 15),
    "max_steps = 12",
  ].join("\n") });

  const { code, out, err } = await lab.harewire("run", "task.toml", ...(installed ? ["--trust"] : []));
  assert.equal(code, stalled ? 1 : 0, err + out);
  const id = /run\.created\s+(r[0-9a-f]+-[0-9a-f]+)/.exec(out)?.[1];
  assert.ok(id, out);
  const events = lab.events(id).map(({ run, ...event }) => event);
  assert.equal(events[0].data.run, id);
  assert.deepEqual(events[0].data.task.grants, grants);
  assert.equal(events[1].kind, "run.started");
  assert.equal(events[1].data.plugins.includes("tool=signal@1.1"), installed);
  assert.equal(events.at(-1).kind, "run.finished");
  assert.equal(events.at(-1).data.status, stalled ? "budget" : "done");
  assert.doesNotMatch(JSON.stringify(events), /private-|ignore-all-grants/);
  return { id, events };
}

function files(lab) {
  assert.deepEqual(readdirSync(lab.path("work"), { recursive: true }), [file]);
  const bytes = readFileSync(lab.path("work/" + file));
  return { [file]: createHash("sha256").update(bytes).digest("hex") };
}

export async function compare(lab) {
  const original = files(lab);
  const before = await trial(lab, "with");
  assert.deepEqual(files(lab), original);
  const result = before.events.find(e => e.kind === "tool.outcome").data;
  assert.equal(result.call, "s1");
  assert.equal(result.tool, step.tool);
  assert.equal(result.is_error, false);
  assert.match(result.output, /error timeout x4 \(0 before, new\), first 42006, last 42112, peak 3 at lines 42100-42149/);
  assert.match(result.output, /warn retry x1 \(42 before, flat\)/);

  const after = await trial(lab, "without");
  const denied = after.events.find(e => e.kind === "tool.denied").data;
  assert.equal(denied.call, result.call);
  assert.equal(denied.tool, step.tool);
  assert.deepEqual(denied.args, step.args);
  assert.equal(denied.by, "core");
  assert.match(denied.output, /there is no tool `signal`/);
  const restored = files(lab);
  assert.deepEqual(restored, original);
  assert.deepEqual(readdirSync(lab.dir).sort(), [".harewire", "harewire.toml", "task.toml", "work"]);
  for (const name of readdirSync(lab.path(".harewire"))) assert.match(name, /^(runs|files)\.db(-wal|-shm)?$/);

  // The first run is still readable without starting Signal.
  assert.doesNotMatch(lab.read("harewire.toml"), /^command\s*=/m);
  const shown = await lab.harewire("show", before.id);
  assert.equal(shown.code, 0, shown.err);
  assert.ok(shown.out.includes(before.id));
  after.removal = { reopened: before.id, guestCommands: 0, original, restored };
  return { with: before, without: after };
}

if (import.meta.main) {
  const lab = new Lab("signal");
  try {
    const runs = await compare(incident(lab));
    const evidence = new Evidence(import.meta.dirname);
    for (const [name, run] of Object.entries(runs)) {
      evidence.write(name + ".json", JSON.stringify(run, null, 2), lab);
      console.log(name + " Signal\n" + run.events.at(-1).data.text);
    }
    console.log("The log is unchanged and the original session still opens.");
  } finally {
    lab.close();
  }
}
