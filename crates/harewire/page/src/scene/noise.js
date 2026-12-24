// One small picture of noise, 256 x 256, that repeats at its edges. Clouds, water, smoke and northern lights are
// all read from it. Red: big soft shapes. Green: the same again, other ones, smaller. Blue: every cell on its own.
// Alpha: fine soft shapes.
const NOISE = (() => {
  const N = 256;
  const hash = (x, y, s) => {
    let n = (Math.imul(x, 1597334677) ^ Math.imul(y, 3812015801 | 0) ^ Math.imul(s, 958282639)) | 0;
    n = Math.imul(n ^ (n >>> 15), 2246822519 | 0);
    n = Math.imul(n ^ (n >>> 13), 3266489917 | 0);
    return ((n ^ (n >>> 16)) >>> 0) / 4294967296;
  };
  const fade = (t) => t * t * t * (t * (t * 6 - 15) + 10),
    mix = (a, b, t) => a + (b - a) * t;
  const layer = (period, seed) => {
    // slopes at the corners of a grid that repeats
    const cell = N / period,
      out = new Float32Array(N * N),
      gx = new Float32Array(period * period),
      gy = new Float32Array(period * period);
    for (let i = 0; i < period * period; i++) {
      const a = hash(i % period, (i / period) | 0, seed) * 6.2831853;
      gx[i] = Math.cos(a);
      gy[i] = Math.sin(a);
    }
    for (let y = 0; y < N; y++)
      for (let x = 0; x < N; x++) {
        const u = (x + 0.5) / cell,
          v = (y + 0.5) / cell,
          i = u | 0,
          j = v | 0,
          fx = u - i,
          fy = v - j,
          g = (a, b) => {
            const o = ((j + b) % period) * period + ((i + a) % period);
            return gx[o] * (fx - a) + gy[o] * (fy - b);
          };
        out[y * N + x] = mix(mix(g(0, 0), g(1, 0), fade(fx)), mix(g(0, 1), g(1, 1), fade(fx)), fade(fy));
      }
    return out;
  };
  const sum = (periods, seed) => {
    const out = new Float32Array(N * N);
    let k = 1,
      all = 0;
    for (const p of periods) {
      const l = layer(p, seed + p);
      for (let i = 0; i < out.length; i++) out[i] += l[i] * k;
      all += k;
      k *= 0.5;
    }
    for (let i = 0; i < out.length; i++) out[i] = Math.min(1, Math.max(0, 0.5 + (out[i] / all) * 1.35));
    return out;
  };
  const make = () => {
    const r = sum([4, 8, 16, 32, 64], 3),
      g = sum([8, 16, 32, 64], 11),
      a = sum([32, 64], 23),
      out = new Uint8Array(N * N * 4);
    for (let i = 0; i < N * N; i++) {
      out[i * 4] = r[i] * 255;
      out[i * 4 + 1] = g[i] * 255;
      out[i * 4 + 2] = hash(i % N, (i / N) | 0, 7) * 255;
      out[i * 4 + 3] = a[i] * 255;
    }
    return out;
  };
  return { N, make };
})();
