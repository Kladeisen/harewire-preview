// The fire: heat rises, cools and is blown about. A small field of numbers, worked out on the side and handed over
// as a picture.
const FLAMES = (() => {
  const W = 30,
    H = 40;
  const make = () => {
    const a = new Float32Array(W * H),
      data = new Uint8Array(W * H);
    let s = 20261223,
      time = 0;
    const dice = () => {
      s ^= s << 13;
      s ^= s >>> 17;
      s ^= s << 5;
      return (s >>> 0) / 4294967296;
    };
    /** level: 0 to 1, how much there is left to burn. */
    const step = (level) => {
      time++;
      const wide = level <= 0 ? 0 : 2.5 + 7 * Math.sqrt(level),
        tall = 5 + 25 * level ** 0.8,
        sway = Math.sin(time * 0.07) * 1.2 + Math.sin(time * 0.19 + 1) * 0.8;
      for (let y = 0; y < H - 1; y++)
        for (let x = 0; x < W; x++) {
          // from the top down, so every row reads the one below as it was
          const pull = (W / 2 - x - 0.5) * 0.03,
            from = x + (dice() * 3 - 1.5) * 0.62 - pull - sway * 0.13 * (1 - y / H),
            i = Math.min(W - 1.001, Math.max(0, from)),
            k = i | 0,
            f = i - k,
            b = (y + 1) * W;
          a[y * W + x] = Math.max(
            0,
            a[b + k] * (1 - f) + a[b + Math.min(W - 1, k + 1)] * f - (0.3 + dice() * 1.4) / tall,
          );
        }
      for (let x = 0; x < W; x++) {
        // three or four tongues that wander over the logs
        const d = (x + 0.5 - W / 2) / (wide || 1),
          tongue = 0.62 + 0.42 * Math.sin(x * 1.05 + time * 0.13) * Math.sin(x * 0.43 - time * 0.09 + 2);
        a[(H - 1) * W + x] = wide && Math.abs(d) < 1 ? Math.min(1.15, (1 - d * d) ** 0.7 * tongue + dice() * 0.42) : 0;
      }
      for (let i = 0; i < a.length; i++) data[i] = Math.min(255, a[i] * 255);
      return data;
    };
    return { step, data };
  };
  return { W, H, make };
})();
