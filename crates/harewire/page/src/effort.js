// How hard a model thinks. Every model has its own levels, and the menu shows no others.

const EFFORT = (() => {
  /** From weak to strong. `none` and `off` are two words for the same. */
  const LADDER = ["off", "none", "minimal", "low", "medium", "high", "xhigh", "max"];
  const OFF = ["off", "none"];
  const NAMES = {
    "": "Default effort",
    off: "No thinking",
    none: "No thinking",
    on: "Thinking",
    minimal: "Minimal effort",
    low: "Low effort",
    medium: "Medium effort",
    high: "High effort",
    xhigh: "Extra high effort",
    max: "Max effort",
  };

  const words = (level) => NAMES[level] ?? `${level.charAt(0).toUpperCase()}${level.slice(1)} effort`;

  /**
   * What a level becomes on another model: the same one, else the next weaker, else the weakest one that thinks.
   * Empty means that nothing is said and the provider decides.
   */
  function nearest(level, levels) {
    if (!level || levels.includes(level)) return level;
    const off = levels.find((l) => OFF.includes(l));
    if (OFF.includes(level)) return off ?? "";
    if (!LADDER.includes(level)) return "";
    if (levels.includes("on")) return "on";
    const thinks = LADDER.filter((l) => levels.includes(l) && !OFF.includes(l));
    return thinks.filter((l) => LADDER.indexOf(l) < LADDER.indexOf(level)).at(-1) ?? thinks[0] ?? "";
  }

  return { nearest, words };
})();
