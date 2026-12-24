// Markdown, as much of it as models write: paragraphs, headings, lists, code, tables, quotes, rules, links, bold and
// italic. Nothing else, and never HTML. parse() makes a tree out of the text and inline() makes one out of a line.
// Elements are made from it in answer.js.
//
// `half` means that more is still coming. Then a mark that is open is taken as closed at the end, and a line that could
// still become something is left out until it is clear, so that words do not jump when the rest arrives.
//
// It never looks at a letter more than a few times, so that a text that wants to be slow cannot be.

const MARKDOWN = (() => {
  /** Lists in lists and quotes in quotes, no deeper than this. What lies deeper is shown as it was written. */
  const DEEPEST = 10;

  // ---- lines to blocks -------------------------------------------------------------------------------------------

  /** How far in a line begins. A tab counts as four. */
  const widthOf = (space) => space.replaceAll("\t", "    ").length;
  const indentOf = (line) => widthOf(/^[ \t]*/.exec(line)[0]);
  /** The line without the first `n` of its indentation. Tabs behind that stay: some files need them. */
  function unindent(line, n) {
    let i = 0;
    let gone = 0;
    for (; gone < n && (line[i] === " " || line[i] === "\t"); i++) gone += line[i] === "\t" ? 4 : 1;
    return " ".repeat(Math.max(0, gone - n)) + line.slice(i);
  }
  const blank = (line) => line.trim() === "";
  const RULE = /^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/;
  const HEADING = /^ {0,3}(#{1,6})(?:[ \t]+(.*))?$/;
  const FENCE = /^([ \t]*)(`{3,}|~{3,}(?!~))([^`]*)$/;
  const POINT = /^([ \t]*)([-*+]|\d{1,9}[.)])(?:([ \t]+)(.*))?$/;
  const QUOTE = /^ {0,3}> ?/;
  const DASHES = /^[ \t]*(?:\|[ \t]*)?:?-+:?[ \t]*(?:\|[ \t]*:?-+:?[ \t]*)*(?:\|[ \t]*)?$/;

  /** The cells of one line of a table. A bar in `code` or behind a backslash does not end a cell. */
  function cells(line) {
    const all = [];
    let cell = "";
    let i = 0;
    const text = line.trim();
    const lastTick = text.lastIndexOf("`");
    if (text[0] === "|") i = 1;
    for (; i < text.length; i++) {
      const c = text[i];
      if (c === "\\" && text[i + 1] === "|") {
        cell += "|";
        i++;
      } else if (c === "`" && i < lastTick) {
        const end = text.indexOf("`", i + 1);
        cell += text.slice(i, end + 1);
        i = end;
      } else if (c === "|") {
        all.push(cell.trim());
        cell = "";
      } else {
        cell += c;
      }
    }
    if (cell.trim() || text.at(-1) !== "|") all.push(cell.trim());
    return all;
  }

  const sideOf = (dashes) => {
    const [left, right] = [dashes.startsWith(":"), dashes.endsWith(":")];
    return left && right ? "center" : right ? "right" : left ? "left" : "";
  };

  /** Does a table begin here? Its second line decides. While half of it is there, a first line full of bars will do. */
  function tableAt(lines, i, half) {
    const line = lines[i];
    if (!line.includes("|")) return false;
    const next = lines[i + 1];
    if (next !== undefined && DASHES.test(next) && next.includes("-")) {
      return next.includes("|") || cells(line).length === 1;
    }
    if (!half || !line.trim().startsWith("|") || cells(line).length < 2) return false;
    return next === undefined || (i + 2 === lines.length && /^[ \t|:-]*$/.test(next));
  }

  function readTable(lines, from) {
    const head = cells(lines[from]);
    const dashes = lines[from + 1] === undefined ? [] : cells(lines[from + 1]);
    const rows = [];
    let i = from + 2;
    for (; i < lines.length && !blank(lines[i]) && lines[i].includes("|"); i++) rows.push(cells(lines[i]));
    const wide = rows.reduce((most, row) => Math.max(most, row.length), head.length);
    // A row that is too short gets empty cells, but not so many that a small text fills the memory.
    const written = rows.reduce((n, row) => n + row.length, 0);
    const room = wide * rows.length <= Math.max(20_000, 2 * written);
    const fit = (row) => (room ? Array.from({ length: wide }, (_, k) => row[k] ?? "") : row);
    const table = { kind: "table", head: fit(head), sides: fit(dashes).map(sideOf), rows: rows.map(fit) };
    return [table, Math.min(i, lines.length)];
  }

  function readCode(lines, from) {
    const [, indent, fence, lang] = FENCE.exec(lines[from]);
    const end = new RegExp(`^[ \\t]*${fence[0]}{${fence.length},}[ \\t]*$`);
    const inside = [];
    let i = from + 1;
    let open = true;
    for (; i < lines.length; i++) {
      if (end.test(lines[i])) {
        open = false;
        i++;
        break;
      }
      inside.push(unindent(lines[i], widthOf(indent)));
    }
    return [{ kind: "code", lang: lang.trim().split(/\s/)[0], text: inside.join("\n"), open }, i];
  }

  /** All points of one list. What is indented under a point belongs to it, and is read like a text of its own. */
  function readList(lines, from, depth) {
    const first = POINT.exec(lines[from]);
    const [base, sign] = [widthOf(first[1]), first[2]];
    const ordered = /\d/.test(sign);
    const list = { kind: "list", ordered, start: ordered ? parseInt(sign, 10) : 1, wide: false, items: [] };
    let i = from;
    while (i < lines.length) {
      const point = POINT.exec(lines[i]);
      if (!point || widthOf(point[1]) > base + 1 || /\d/.test(point[2]) !== ordered || RULE.test(lines[i]))
        break;
      if (!ordered && point[2] !== sign) break;
      const inner = widthOf(point[1]) + point[2].length + 1;
      const own = [(point[3] ?? "").slice(1) + (point[4] ?? "")];
      let gap = false;
      let fenced = FENCE.test(own[0]);
      for (i++; i < lines.length; i++) {
        const line = lines[i];
        const indent = indentOf(line);
        if (blank(line)) {
          own.push("");
          gap = true;
          continue;
        }
        const under = indent >= base + 2;
        if (!under && (gap || fenced || startsBlock(line))) break;
        if (under && FENCE.test(line)) fenced = !fenced;
        own.push(unindent(line, inner));
        gap = false;
      }
      while (own.length > 1 && blank(own.at(-1))) own.pop();
      list.items.push(blocks(own, false, depth + 1));
      const more = i < lines.length && POINT.exec(lines[i]);
      if (gap && more && widthOf(more[1]) <= base + 1) list.wide = true;
    }
    return [list, i];
  }

  const startsBlock = (line) =>
    HEADING.test(line) || FENCE.test(line) || QUOTE.test(line) || RULE.test(line) || POINT.test(line);

  function blocks(lines, half, depth) {
    const all = [];
    let i = 0;
    while (i < lines.length) {
      const line = lines[i];
      if (blank(line)) {
        i++;
        continue;
      }
      const heading = HEADING.exec(line);
      if (heading) {
        const text = (heading[2] ?? "").replace(/(^|[ \t])#+[ \t]*$/, "").trim();
        all.push({ kind: "h", level: heading[1].length, text });
        i++;
      } else if (RULE.test(line)) {
        all.push({ kind: "rule" });
        i++;
      } else if (FENCE.test(line)) {
        const [code, next] = readCode(lines, i);
        all.push(code);
        i = next;
      } else if (depth < DEEPEST && QUOTE.test(line)) {
        const inside = [];
        for (; i < lines.length && QUOTE.test(lines[i]); i++) inside.push(lines[i].replace(QUOTE, ""));
        all.push({ kind: "quote", blocks: blocks(inside, false, depth + 1) });
      } else if (depth < DEEPEST && POINT.test(line)) {
        const [list, next] = readList(lines, i, depth);
        all.push(list);
        i = next;
      } else if (tableAt(lines, i, half)) {
        const [table, next] = readTable(lines, i);
        all.push(table);
        i = next;
      } else {
        const own = [line];
        for (i++; i < lines.length && !blank(lines[i]); i++) {
          // A number in the middle of a sentence that was wrapped does not begin a list, only a 1 does.
          const number = /^[ \t]*(\d+)[.)]/.exec(lines[i]);
          if (
            startsBlock(lines[i]) &&
            (depth < DEEPEST || !POINT.test(lines[i])) &&
            (!number || number[1] === "1")
          )
            break;
          if (tableAt(lines, i, half)) break;
          own.push(lines[i]);
        }
        all.push({ kind: "p", text: own.map((l) => l.trim()).join("\n") });
      }
    }
    return all;
  }

  /** A last line that is only the beginning of a mark. */
  const NOT_YET = /^[ \t>]*(?:(?:[-*+_]{1,2}|\d{1,9}[.)]?|#{1,6}|`{1,2}|~{1,2})[ \t]*)?$/;

  /** A text as a list of blocks. */
  function parse(text, half = false) {
    const lines = lineEnds(text).split("\n");
    if (half) {
      const fences = lines.filter((l) => FENCE.test(l)).length;
      while (lines.length > 1 && fences % 2 === 0 && NOT_YET.test(lines.at(-1))) lines.pop();
      if (lines.length === 1 && /^[ \t]*[-*+#`~>_]{1,6}[ \t]*$/.test(lines[0])) return [];
    }
    return blocks(lines, half, 0);
  }

  // ---- one line ----------------------------------------------------------------------------------------------------

  /** Only what these letters could mean needs a backslash. In a path of Windows it has to stay. */
  const ESCAPED = "*_`[]|~<>#";
  const SPACE = /\s/;
  const PUNCTUATION = /[\p{P}\p{S}]/u;
  const URL_START = /https?:\/\//y;

  /** An address that may be opened, or null. No name and password in it: they are there to make it look like another. */
  function goodUrl(text) {
    if (!/^https?:\/\//i.test(text)) return null;
    try {
      const url = new URL(text);
      return url.username || url.password || !url.hostname ? null : url.href;
    } catch {
      return null;
    }
  }

  /** Where a link leads, to be read. The name of the computer is always whole. */
  function address(url) {
    const { protocol, host, pathname, search, hash } = new URL(url);
    let rest = pathname + search + hash;
    if (rest === "/") rest = "";
    if (rest.length > 48) rest = `${rest.slice(0, 30)}…${rest.slice(-14)}`;
    return (protocol === "http:" ? "http://" : "") + host + rest;
  }

  /** The end of a bare address in a text: without the full stop behind it, or a bracket that was opened before it. */
  function bareUrl(text, from) {
    let end = from;
    while (end < text.length && !/[\s<>"`|]/.test(text[end])) end++;
    let open = 0;
    let shut = 0;
    for (let i = from; i < end; i++) {
      if (text[i] === "(") open++;
      if (text[i] === ")") shut++;
    }
    for (; end > from; end--) {
      const last = text[end - 1];
      if (last === ")" && shut > open) shut--;
      else if (!/[.,;:!?*_'\]}]/.test(last)) break;
    }
    return text.slice(from, end);
  }

  /** [label](address), read from its opening bracket: { label, url, end }, or null. Looks no further than it must. */
  function linkAt(text, from, half) {
    const LONGEST = 1000;
    const stop = Math.min(text.length, from + LONGEST);
    let depth = 0;
    let i = from;
    for (; i < stop; i++) {
      if (text[i] === "\\") i++;
      else if (text[i] === "[") depth++;
      else if (text[i] === "]" && !--depth) break;
    }
    if (i >= stop)
      return half && stop === text.length ? { label: text.slice(from + 1), url: null, end: stop } : null;
    const label = text.slice(from + 1, i);
    if (text[i + 1] !== "(") return null;
    let end = i + 2;
    for (let open = 1; end < Math.min(text.length, i + 3000); end++) {
      if (text[end] === "(") open++;
      if (text[end] === ")" && !--open) break;
      if (text[end] === "\n") return null;
    }
    if (text[end] !== ")") return half && end >= text.length ? { label, url: null, end: text.length } : null;
    const inside = text.slice(i + 2, end).trim();
    const url = goodUrl(/^<?([^\s>]*)>?(?:\s+["'(].*)?$/.exec(inside)?.[1] ?? "");
    return url ? { label, url, end: end + 1 } : null;
  }

  /** The text in pieces: words, code, links, and runs of * and _ that may open or close something. */
  function split(text, half, links) {
    const all = [];
    let words = "";
    const flush = () => {
      if (words) all.push(words);
      words = "";
    };
    // Where each length of a run of ` stands, so that a run without a partner is not searched for again and again.
    const ticks = new Map();
    for (const run of text.matchAll(/`+/g)) {
      const n = run[0].length;
      if (!ticks.has(n)) ticks.set(n, []);
      ticks.get(n).push(run.index);
    }
    let brackets = 0; // links that did not work out. After some of them no more are tried
    let noUrl = 0; // up to here goes an address that is none. To look for another one in it would read the rest every time
    for (let i = 0; i < text.length;) {
      const c = text[i];
      if (c === "\\" && ESCAPED.includes(text[i + 1] ?? " ")) {
        words += text[i + 1];
        i += 2;
      } else if (c === "\n") {
        words = words.trimEnd();
        flush();
        all.push({ kind: "break" });
        i++;
      } else if (c === "`") {
        const n = /^`+/.exec(text.slice(i, i + 400))[0].length;
        const places = ticks.get(n) ?? [];
        while (places.length && places[0] <= i) places.shift();
        const end = places[0];
        if (end === undefined && !(half && n < 3)) {
          words += text.slice(i, i + n);
          i += n;
          continue;
        }
        let code = text.slice(i + n, end).replaceAll("\n", " ");
        if (code.startsWith(" ") && code.endsWith(" ") && code.trim()) code = code.slice(1, -1);
        flush();
        if (code) all.push({ kind: "code", text: code });
        i = end === undefined ? text.length : end + n;
      } else if (c === "!" && text[i + 1] === "[") {
        const picture = linkAt(text, i + 1, false);
        words += picture ? text.slice(i, picture.end) : "!";
        i = picture ? picture.end : i + 1;
      } else if (c === "[" && links && brackets < 50) {
        const link = linkAt(text, i, half);
        if (!link) {
          brackets++;
          words += c;
          i++;
          continue;
        }
        flush();
        const kids = inline(link.label, half && !link.url, false);
        if (link.url) all.push({ kind: "link", url: link.url, kids: kids.length ? kids : [link.url] });
        else all.push(...kids);
        i = link.end;
      } else if (links && i >= noUrl && (c === "h" || (c === "<" && text[i + 1] === "h"))) {
        const at = c === "<" ? i + 1 : i;
        URL_START.lastIndex = at;
        const found = URL_START.test(text) && !/\w/.test(text[i - 1] ?? " ") ? bareUrl(text, at) : "";
        const url = found && goodUrl(found);
        if (!url) {
          noUrl = at + found.length;
          words += c;
          i++;
          continue;
        }
        flush();
        all.push({ kind: "link", url, kids: [found] });
        i = at + found.length;
        if (c === "<" && text[i] === ">") i++;
      } else if (c === "*" || c === "_") {
        let n = i;
        while (text[n] === c) n++;
        const before = text[i - 1] ?? " ";
        const after = text[n] ?? " ";
        const left =
          !SPACE.test(after) && (!PUNCTUATION.test(after) || SPACE.test(before) || PUNCTUATION.test(before));
        const right =
          !SPACE.test(before) && (!PUNCTUATION.test(before) || SPACE.test(after) || PUNCTUATION.test(after));
        // 2*3*4 and snake_case are no italics.
        const inWord = left && right && (c === "_" || n - i === 1);
        flush();
        all.push({
          sign: c,
          count: n - i,
          opens: left && !inWord,
          closes: right && !inWord,
          last: n >= text.length,
        });
        i = n;
      } else {
        // Words up to the next letter that could mean something.
        const next = text.slice(i + 1, i + 4000).search(/[\\\n`![<h*_]/);
        const end = next < 0 ? Math.min(text.length, i + 4000) : i + 1 + next;
        words += text.slice(i, end);
        i = end;
      }
    }
    flush();
    return all;
  }

  /** Text and marks of one paragraph: strings, code, links, breaks, and strong or em with what is in them. */
  function inline(text, half = false, links = true) {
    const root = { kids: [], sign: "", count: 0 };
    const open = [root]; // what is open, the innermost last
    const add = (node) => {
      const kids = open.at(-1).kids;
      if (typeof node === "string" && typeof kids.at(-1) === "string") kids[kids.length - 1] += node;
      else kids.push(node);
    };
    const waiting = { "*": 0, _: 0 }; // how many are open of each, so that nobody searches in vain
    const shut = (closed) => {
      const { sign, count, kids } = open.pop();
      waiting[sign]--;
      if (closed) return kids;
      add(sign.repeat(count));
      kids.forEach(add);
      return null;
    };
    for (const piece of split(text, half, links)) {
      if (!piece.sign) {
        add(piece);
        continue;
      }
      let left = piece.count;
      // Even one matched pair of runs can create thousands of nested elements.
      if (left > 40) {
        add(piece.sign.repeat(left));
        continue;
      }
      while (piece.closes && left && waiting[piece.sign]) {
        while (open.at(-1).sign !== piece.sign) shut(false);
        const opener = open.at(-1);
        const n = Math.min(2, left, opener.count);
        const kids = shut(true);
        const node = { kind: n === 2 ? "strong" : "em", kids };
        if (opener.count > n) {
          open.push({ kids: [node], sign: piece.sign, count: opener.count - n });
          waiting[piece.sign]++;
        } else {
          add(node);
        }
        left -= n;
      }
      if (!left) continue;
      if (piece.opens && open.length < 40) {
        open.push({ kids: [], sign: piece.sign, count: left });
        waiting[piece.sign]++;
      } else if (!(half && piece.last)) {
        add(piece.sign.repeat(left));
      }
    }
    while (open.length > 1) {
      if (!half) {
        shut(false);
        continue;
      }
      const { count } = open.at(-1);
      const kids = shut(true);
      if (!kids.length) continue;
      const strong = count > 1 ? { kind: "strong", kids } : null;
      add(count === 2 ? strong : { kind: "em", kids: strong ? [strong] : kids });
    }
    return root.kids;
  }

  return { parse, inline, address };
})();
