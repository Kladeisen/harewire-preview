import { closeSync, fstatSync, lstatSync, openSync, readSync, realpathSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { need } from "./wire.mjs";

// One spelling on all hosts. In particular no drives, streams, 8.3 aliases,
// devices, hidden directories or paths whose last dot Windows would strip.
export function plainPath(name) {
  return typeof name === "string" && name.length <= 240 && name.split("/").every(part =>
    /^[^ .]/u.test(part) && !/[\p{Cc}<>:"|?*\\~]/u.test(part) && !/[ .]$/.test(part)
    && !/^(con|prn|aux|nul|(?:com|lpt)[0-9¹²³]) *(?:\.|$)/i.test(part)
    && !/^(harewire\.toml|node_modules|credentials|id_rsa|id_ed25519)$/i.test(part)
    && !/\.(key|pem|pfx|env|kdbx)$/i.test(part));
}

function sameFile(a, b) {
  return a.dev === b.dev && a.ino === b.ino && a.size === b.size
    && a.mtimeNs === b.mtimeNs && a.ctimeNs === b.ctimeNs && b.nlink === 1n;
}

export function readLocal(workspace, name, limit) {
  need(isAbsolute(workspace) && plainPath(name), "Choose a plain relative file path with / between names.");
  const root = realpathSync.native(workspace);
  const parts = name.split("/");
  const changed = "The file moved or changed. Wait for a quiet copy and try again.";
  let path = root;
  let stat;
  for (const part of parts) {
    path = join(path, part);
    stat = lstatSync(path, { bigint: true });
    need(!stat.isSymbolicLink() && realpathSync.native(path) === path,
      "Use the real path and spelling. Links are off limits.");
  }
  need(stat.isFile() && stat.nlink === 1n, "Choose a regular file with no links.");
  need(stat.size <= BigInt(limit), "The file is too big. Use a smaller copy.");
  const fd = openSync(path, "r");
  try {
    const check = () => need(sameFile(stat, fstatSync(fd, { bigint: true }))
      && sameFile(stat, lstatSync(path, { bigint: true })) && realpathSync.native(path) === path, changed);
    check();
    const data = Buffer.alloc(Number(stat.size));
    for (let offset = 0; offset < data.length;) {
      const n = readSync(fd, data, offset, data.length - offset, offset);
      need(n > 0, changed);
      offset += n;
    }
    check();
    return data;
  } finally {
    closeSync(fd);
  }
}
