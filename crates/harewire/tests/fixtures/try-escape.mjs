// Started with the adapter's own node flags: each of these must be refused by node.
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";

const attempt = (what, f) => {
  try {
    const r = f();
    console.log(`${what}: ${r?.error?.code ?? "WORKED"}`);
  } catch (e) {
    console.log(`${what}: ${e.code}`);
  }
};
attempt("spawn", () => spawnSync("whoami"));
attempt("write", () => writeFileSync("should-not-exist.txt", "x"));
attempt("read", () => readFileSync("../README.md"));
