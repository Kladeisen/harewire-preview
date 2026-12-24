// A slow click counts too. While a button is held down nothing is drawn anew and nothing scrolls. Otherwise the button
// could be replaced between down and up, and the click would be lost. What was due is done right after the click.

const HOLD = (() => {
  const CONTROLS = "button, summary, select, label, a, input:not([type=search]):not([type=text])";
  const LONGEST = 1500;
  let held = 0;
  let soon = 0;
  const due = new Map();

  function release() {
    if (!held) return;
    clearTimeout(held);
    held = 0;
    const all = [...due.values()];
    due.clear();
    for (const work of all) work();
  }
  function hold(e) {
    if (!e.target.closest?.(CONTROLS)) return;
    clearTimeout(held);
    clearTimeout(soon);
    held = setTimeout(release, LONGEST);
  }
  function letGo(ms) {
    clearTimeout(soon);
    soon = setTimeout(release, ms);
  }

  addEventListener("pointerdown", hold, true);
  addEventListener("pointerup", () => letGo(80), true);
  addEventListener("pointercancel", () => letGo(80), true);
  addEventListener("click", () => letGo(0), true);
  addEventListener("keydown", (e) => e.key === " " && hold(e), true);
  addEventListener("keyup", () => letGo(0), true);

  return {
    /** True if it has to wait. Then `work` is done later, the last one of that name only. */
    wait(name, work) {
      if (held) due.set(name, work);
      return !!held;
    },
  };
})();
