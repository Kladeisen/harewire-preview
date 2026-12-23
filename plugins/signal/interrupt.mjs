// Test preload. Let Signal finish the scan, then stop before it writes the reply.
import { writeSync } from "node:fs";

const write = process.stdout.write.bind(process.stdout);
process.stdout.write = (chunk, ...args) => {
  const { result } = JSON.parse(chunk);
  if (typeof result?.output === "string" && !result.is_error) {
    writeSync(2, "scan complete\n");
    if (new URL(import.meta.url).search === "?crash") process.exit(73);
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0);
  }
  return write(chunk, ...args);
};
