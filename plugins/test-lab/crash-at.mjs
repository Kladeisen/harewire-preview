// `node --import crash-at.mjs program.mjs` with CRASH_AT=<n>: the program dies at the n-th time it changes a file. A write is cut
// off in the middle, anything else does not happen. So a test can stop a plugin at every single point where a power cut or a kill
// could. CRASH_AT=0 only counts them.

import fs from "node:fs";
import { syncBuiltinESMExports } from "node:module";

const at = Number(process.env.CRASH_AT);
let seen = 0;
for (const name of ["writeFileSync", "appendFileSync", "renameSync", "rmSync", "unlinkSync", "mkdirSync", "copyFileSync", "rmdirSync", "symlinkSync"]) {
  const real = fs[name];
  fs[name] = (...args) => {
    if (++seen === at) {
      if (/^(write|append)/.test(name)) real(args[0], args[1].slice(0, args[1].length / 2));
      process.exit(86);
    }
    return real(...args);
  };
}
syncBuiltinESMExports();
if (at === 0) process.on("exit", () => process.stderr.write(`[${seen} changes]`));
