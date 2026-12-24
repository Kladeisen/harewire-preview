// From what Harewire is doing to what the place shows. This is the whole meaning of the scene, and nothing else
// moves a lamp. state = { tries, budgetLeft, answering, waiting, checks } tries       list of "running" | "passed"
// | "failed" | "stopped", side by side. Empty when nothing is compared. budgetLeft  1 (all of it) to 0 (used up)
// answering   true while the model writes or uses a tool waiting     true while a question waits for the person
// checks      "none" | "passed" | "failed"
const MEANING = (() => {
  const clean = (s = {}) => ({
    tries: (Array.isArray(s.tries) ? s.tries : Array(Math.max(0, Math.min(8, s.tries | 0))).fill("running")).slice(
      0,
      8,
    ),
    budgetLeft: Math.max(0, Math.min(1, s.budgetLeft ?? 1)),
    answering: !!s.answering,
    waiting: !!s.waiting,
    checks: s.checks === "passed" || s.checks === "failed" ? s.checks : "none",
  });
  const show = (state) => {
    const s = clean(state),
      left = s.budgetLeft;
    return {
      windows: s.answering ? 1 : 0,
      door: s.waiting ? 1 : 0,
      clear: s.checks === "passed" ? 1 : s.checks === "failed" ? -1 : 0,
      fire: left <= 0 ? 0 : 0.1 + 0.9 * left,
      logs: left <= 0 ? 0 : Math.max(1, Math.ceil(left * 10 - 1e-9)),
      boats: s.tries.map((t) => (t === "running" ? 1 : 0)),
      hare: s.waiting ? "look" : "sit",
    };
  };
  return { clean, show };
})();
