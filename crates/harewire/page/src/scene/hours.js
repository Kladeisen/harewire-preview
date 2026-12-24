// The hour as light. The drawing knows no colours of light, only what things are made of. This says how the sky
// looks at an hour and what the sun, the moon and the air add. Between two hours everything is mixed.
const HOURS = (() => {
  const lin = (v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
  const col = (h, k = 1) => [1, 3, 5].map((i) => lin(parseInt(h.slice(i, i + 2), 16) / 255) * k);
  const sky = (s) => s.split(" ").map((h) => col(h));
  // sky from the top down to the horizon | light of the open air | sun or moon | the haze far things sink into |
  // how much lamps count
  const KEYS = {
    night: {
      sky: sky("#060b18 #0a1530 #0f2344 #163656 #1f4a66 #2f6175"),
      air: col("#4a78b8", 0.34),
      sun: col("#b9d2f2", 0.42),
      haze: col("#24506c"),
      lamps: 1,
      day: 0,
      glow: col("#7fa9c8", 0.5),
      up: 38,
    },
    blue: {
      sky: sky("#0d1c38 #15325a #235072 #44758a #8c9a96 #d3a886"),
      air: col("#5f8cc6", 0.6),
      sun: col("#e8c3a4", 0.12),
      haze: col("#517b8e"),
      lamps: 0.92,
      day: 0.12,
      glow: col("#e6a883", 0.7),
      up: 3,
    },
    dawn: {
      sky: sky("#2c5478 #4f7f9f #8fb0b8 #d2c6b4 #f0cfa6 #fbe0b4"),
      air: col("#83a8d2", 0.82),
      sun: col("#ffc08a", 0.85),
      haze: col("#b9bdb8"),
      lamps: 0.62,
      day: 0.62,
      glow: col("#ffc890"),
      up: 7,
    },
    noon: {
      sky: sky("#4c8cc0 #6fa8d0 #96c2dc #bbd8e2 #d9e6e4 #efece0"),
      air: col("#9fc3e8", 1.0),
      sun: col("#fff0d4", 1.25),
      haze: col("#c4d8e0"),
      lamps: 0.42,
      day: 1,
      glow: col("#fff4dc"),
      up: 16,
    },
    gold: {
      sky: sky("#2f5a80 #5583a0 #97a9ab #d8b596 #f1b985 #fccf93"),
      air: col("#7f9fcc", 0.74),
      sun: col("#ffa968", 0.92),
      haze: col("#b8a698"),
      lamps: 0.7,
      day: 0.52,
      glow: col("#ffb878"),
      up: 5,
    },
  };
  const DAY = [
    [0, "night"],
    [5.6, "night"],
    [7.4, "blue"],
    [8.8, "dawn"],
    [10.6, "noon"],
    [13.4, "noon"],
    [15, "gold"],
    [16.4, "blue"],
    [18.2, "night"],
    [24, "night"],
  ];
  const blend = (a, b, t) => (Array.isArray(a) ? a.map((v, i) => blend(v, b[i], t)) : a + (b - a) * t);
  const at = (hour) => {
    const h = ((hour % 24) + 24) % 24;
    let i = 0;
    while (h > DAY[i + 1][0]) i++;
    const [h0, a] = DAY[i],
      [h1, b] = DAY[i + 1],
      t = (h - h0) / (h1 - h0),
      s = t * t * (3 - 2 * t),
      A = KEYS[a],
      B = KEYS[b];
    return Object.fromEntries(Object.keys(A).map((k) => [k, blend(A[k], B[k], s)]));
  };
  return { at, KEYS, lin };
})();
