// Draws a place. Runs in a worker where the browser can, otherwise in the page. It gets messages and draws about 24
// pictures a second, on fast screens up to 28. When nothing goes on it stops completely: no timer, no picture, only
// the last one stays. While the window is not in front it draws one picture for every change and no more.
const RASTER = (canvas, places, say) => {
  const FPS = 24,
    REST_AFTER = 45,
    SETTLE = 3.2; // seconds without news until it rests, and how long the snow takes to stop
  const TOO_SLOW = 18,
    dot = new Uint8Array(4);
  let tested = 0,
    quickest = 1e9,
    later = 0,
    pause = 30;
  // A card that needs more milliseconds than TOO_SLOW for a picture only draws single ones. It may just be busy, so
  // it is tried again when something happens after a pause, and each pause is twice as long as the one before.
  const wish = { state: MEANING.clean(), hour: 12, place: "cove", still: false, front: true, seen: true, point: null },
    now = { win: 0, door: 0, fire: 1, clear: 0, fall: 0, point: 0, boats: [] };
  const cost = { pictures: 0, work: 0, since: 0 };
  let gl = null,
    at = {},
    slow = false,
    W = 0,
    H = 0,
    horizon = 0,
    it = null,
    loading = null,
    t = 40,
    last = 0,
    news = 0,
    timer = 0,
    flames = FLAMES.make(),
    beat = 0,
    heat = 1,
    seat = "sit",
    first = true,
    spot = null;

  const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v)),
    mix = (a, b, k) => a + (b - a) * k,
    smooth = (a, b, v) => {
      const k = clamp((v - a) / (b - a));
      return k * k * (3 - 2 * k);
    };
  const linear = (h) => [1, 3, 5].map((i) => HOURS.lin(parseInt(h.slice(i, i + 2), 16) / 255));

  // ---- unpacking a place ------------------------------------------------------------------------------------
  const bytes = (b64) =>
    Uint8Array.fromBase64 ? Uint8Array.fromBase64(b64) : Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
  async function unpack(b64, w, h, fields) {
    // the opposite of squeeze() in art/pack.mjs
    const raw = new Uint8Array(
        await new Response(
          new Blob([bytes(b64)]).stream().pipeThrough(new DecompressionStream("deflate-raw")),
        ).arrayBuffer(),
      ),
      n = w * h;
    for (let f = 0; f < fields; f++)
      for (let i = 0, o = f * n; i < n; i++, o++) raw[o] += i % w ? raw[o - 1] : i >= w ? raw[o - w] : 0;
    return (first) => {
      const out = new Uint8Array(n * 4);
      for (let k = 0; k < 4; k++) for (let i = 0, o = (first + k) * n; i < n; i++, o++) out[i * 4 + k] = raw[o];
      return out;
    };
  }

  // ---- the graphics card ------------------------------------------------------------------------------------
  const UNITS = { uNoise: 0, uArt: 1, uLamp: 2, uMirror: 3, uPaint: 4, uThings: 5, uFlames: 6 };
  function texture(name, inside, w, h, data, { soft = false, format = null } = {}) {
    gl.activeTexture(gl.TEXTURE0 + UNITS[name]);
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    for (const [k, v] of [
      [gl.TEXTURE_MIN_FILTER, soft ? gl.LINEAR : gl.NEAREST],
      [gl.TEXTURE_MAG_FILTER, soft ? gl.LINEAR : gl.NEAREST],
      [gl.TEXTURE_WRAP_S, soft ? gl.REPEAT : gl.CLAMP_TO_EDGE],
      [gl.TEXTURE_WRAP_T, soft ? gl.REPEAT : gl.CLAMP_TO_EDGE],
    ])
      gl.texParameteri(gl.TEXTURE_2D, k, v);
    gl.texImage2D(gl.TEXTURE_2D, 0, inside, w, h, 0, format ?? gl.RGBA, gl.UNSIGNED_BYTE, data);
  }
  let things = null;
  async function begin() {
    const ask = { alpha: false, antialias: false, depth: false, stencil: false, powerPreference: "low-power" };
    gl = canvas.getContext("webgl2", { ...ask, failIfMajorPerformanceCaveat: true });
    if (!gl) {
      gl = canvas.getContext("webgl2", ask);
      slow = gl ? "none" : false;
    } // no graphics card: single still pictures only
    if (!gl) throw new Error("no WebGL2");
    const part = (kind, text) => {
        const s = gl.createShader(kind);
        gl.shaderSource(s, text);
        gl.compileShader(s);
        return s;
      },
      program = gl.createProgram(),
      parts = [part(gl.VERTEX_SHADER, SHADER.vertex), part(gl.FRAGMENT_SHADER, SHADER.fragment)];
    for (const s of parts) gl.attachShader(program, s);
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      const why = [...parts.map((s) => gl.getShaderInfoLog(s)), gl.getProgramInfoLog(program)];
      throw new Error(`the shader does not work here: ${why.join(" ")}`);
    }
    gl.useProgram(program);
    gl.bindVertexArray(gl.createVertexArray());
    at = {};
    for (let i = 0, n = gl.getProgramParameter(program, gl.ACTIVE_UNIFORMS); i < n; i++) {
      const { name } = gl.getActiveUniform(program, i),
        short = name.replace("[0]", "");
      at[short] = gl.getUniformLocation(program, name);
    }
    for (const [name, unit] of Object.entries(UNITS)) gl.uniform1i(at[name], unit);
    texture("uNoise", gl.RGBA8, NOISE.N, NOISE.N, NOISE.make(), { soft: true });
    things ??= (await unpack(SPRITES.data, SPRITES.w, SPRITES.h, 4))(0);
    texture("uThings", gl.RGBA8, SPRITES.w, SPRITES.h, things);
    texture("uFlames", gl.R8, FLAMES.W, FLAMES.H, flames.data, { format: gl.RED });
    const r = SPRITES.rects;
    gl.uniform4iv(
      at.uBoatRect,
      [0, 1, 2, 3].flatMap((k) => r[`boat-${k}`]),
    );
    gl.uniform4iv(at.uLogRect, r.logs);
    gl.uniform4iv(at.uEmberRect, r.hearth);
    gl.uniform4fv(
      at.uPaintOf,
      Array.from({ length: 8 }, (_, k) => [...linear(SPRITES.paint[k % SPRITES.paint.length]), 1]).flat(),
    );
    gl.uniform4fv(
      at.uCapOf,
      Array.from({ length: 8 }, (_, k) => [...linear(SPRITES.caps[k % SPRITES.caps.length]), 1]).flat(),
    );
  }
  async function move(name) {
    // to another place
    const p = places[name];
    if (!p) return;
    const all = await Promise.all(
      p.layers.map((l, k) => unpack(p.data[k], l.w, l.h, k === p.layers.length - 1 ? 12 : 4)),
    );
    if (wish.place !== name || !gl || gl.isContextLost()) return;
    const wide = Math.max(...p.layers.map((l) => l.w)),
      high = p.layers.reduce((n, l) => n + l.h, 0),
      art = new Uint8Array(wide * high * 4),
      rows = [];
    let row = 0;
    p.layers.forEach((l, k) => {
      const px = all[k](0);
      for (let y = 0; y < l.h; y++) art.set(px.subarray(y * l.w * 4, (y + 1) * l.w * 4), (row + y) * wide * 4);
      rows.push(row);
      row += l.h;
    });
    const near = p.layers.at(-1),
      last_ = all.at(-1),
      palette = bytes(p.palette);
    texture("uArt", gl.RGBA8, wide, high, art);
    texture("uLamp", gl.RGBA8, near.w, near.h, last_(4));
    texture("uMirror", gl.RGBA8, near.w, near.h, last_(8));
    texture("uPaint", gl.SRGB8_ALPHA8, palette.length / 4, 1, palette);
    it = { ...p, near, rows, backs: p.layers.slice(0, -1) };
    now.boats = [];
    place();
    first = true;
  }
  /** Everything that depends on the size of the window and on the place. */
  function place() {
    if (!it || !W) return;
    horizon = Math.max(Math.round(H * it.level), H - 168);
    const n = it.near,
      nx = n.w - W,
      ny = it.cy - horizon,
      i2 = (name, p) => p && gl.uniform2i(at[name], p[0] - nx, p[1] - ny);
    it.nx = nx;
    it.ny = ny;
    gl.viewport(0, 0, W, H);
    gl.uniform2i(at.uSize, W, H);
    gl.uniform1i(at.uHorizon, horizon);
    gl.uniform2i(at.uNear, nx, ny);
    gl.uniform2i(at.uNearSize, n.w, n.h);
    gl.uniform1i(at.uNearRow, it.rows.at(-1));
    gl.uniform1i(at.uLayers, it.backs.length);
    const three = (f, blank) => Array.from({ length: 3 }, (_, k) => (it.backs[k] ? f(it.backs[k], k) : blank)).flat();
    gl.uniform4iv(
      at.uLayer,
      three((l) => [W - l.right, horizon - (l.h - l.foot), l.w, l.h], [0, 0, 0, 0]),
    );
    gl.uniform1iv(
      at.uRow,
      three((_, k) => it.rows[k], 0),
    );
    gl.uniform3fv(
      at.uHazy,
      three((l) => [...l.haze, l.drown], [0, 0, 0]),
    );
    gl.uniform3f(at.uView, W, it.high * it.f, it.cx - nx);
    gl.uniform3fv(at.uDim, it.dim);
    gl.uniform1f(at.uBeacon, it.beacon ? 1 : 0);
    const m = it.mist;
    gl.uniform4fv(at.uMistA, m ? m.slice(0, 4) : [0, 0, 0, 0]);
    gl.uniform4fv(at.uMistB, m ? m.slice(4) : [1, 0, 0, 0]);
    i2("uLogAt", it.logs);
    i2("uFireAt", it.fire);
    i2("uLampAt", it.lamp);
    i2("uSmokeAt", it.chimney);
    it.hareAt = [it.hare[0] - nx, it.hare[1] - ny];
    gl.uniform2i(at.uHare, ...it.hareAt);
    say({ where: where() });
  }
  /** Where the parts stand, in cells: middle and half width and height. The status line points at them. */
  function where() {
    const { nx, ny } = it,
      n = Math.max(1, wish.state.tries.length),
      b = it.berths[n - 1],
      xs = b.map((p) => p[0] - nx),
      ys = b.map((p) => p[1] - ny),
      glass = it.lamp,
      tall = it.hung ? 12 : 16;
    return {
      cells: [W, H],
      tries: [
        (Math.min(...xs) + Math.max(...xs)) / 2,
        (Math.min(...ys) + Math.max(...ys)) / 2 - tall,
        (Math.max(...xs) - Math.min(...xs)) / 2 + 30,
        tall + 13 + (Math.max(...ys) - Math.min(...ys)) / 2,
      ],
      budget: it.beacon
        ? [it.fire[0] - nx, it.fire[1] - ny - 10, 26, 26]
        : [it.fire[0] - nx - 14, it.fire[1] - ny - 9, 42, 24],
      answering: [glass[0] - nx - 2, glass[1] - ny + 1, 58, 28],
      waiting: [glass[0] - nx + 7, glass[1] - ny + 5, 23, 23],
      checks: [W - 118, horizon * 0.3, 128, horizon * 0.36],
    };
  }

  // ---- from one state to the next ---------------------------------------------------------------------------
  function ease(dt) {
    const s = MEANING.show(wish.state),
      jump = first || wish.still || slow || !wish.front,
      go = (key, to, secs) => {
        now[key] = jump
          ? to
          : Math.abs(to - now[key]) < 0.004
            ? to
            : now[key] + (to - now[key]) * (1 - Math.exp(-dt / secs));
      };
    go("win", s.windows, 0.28);
    go("door", s.door, 0.35);
    go("fire", s.fire, 0.9);
    now.clear = jump ? s.clear : now.clear + clamp(s.clear - now.clear, -dt / 2.6, dt / 3.4);
    // boats come from the open water on the left and row home the same way
    const berths = it.berths[Math.max(0, s.boats.length - 1)];
    s.boats.forEach((on, k) => {
      const [bx, by] = berths[k],
        x = bx - it.nx,
        y = by - it.ny,
        b = (now.boats[k] ??= { x: it.hung ? x : x - 92 - k * 16, y, on: 0, there: 0 });
      b.to = [x, y];
      b.light = on;
      b.home = false;
      if (jump) Object.assign(b, { x, y, on, there: 1 });
    });
    now.boats.forEach((b, k) => {
      if (k >= s.boats.length) {
        b.home = true;
        b.light = 0;
        b.to = [it.hung ? b.x : b.x - 60, b.y];
      }
    });
    for (const b of now.boats) {
      const k = 1 - Math.exp(-dt / 0.95);
      b.x += (b.to[0] - b.x) * k;
      b.y += (b.to[1] - b.y) * k;
      b.on += (b.light - b.on) * (1 - Math.exp(-dt / 0.45));
      b.there = clamp(b.there + (b.home ? -dt / 1.1 : dt / 0.9));
    }
    if (jump) now.boats.length = s.boats.length;
    else while (now.boats.length && now.boats.at(-1).home && now.boats.at(-1).there <= 0) now.boats.pop();
    go("point", wish.point ? 1 : 0, 0.1);
    if (wish.point) spot = where()[wish.point] ?? spot;
    return s;
  }
  const settled = (s) =>
    now.win === s.windows &&
    now.door === s.door &&
    now.fire === s.fire &&
    now.clear === s.clear &&
    now.boats.length === s.boats.length &&
    now.boats.every((b) => b.there >= 1 && Math.abs(b.x - b.to[0]) < 0.5 && Math.abs(b.on - b.light) < 0.02);
  const busy = () => wish.state.answering || wish.state.tries.includes("running");

  // ---- one picture ------------------------------------------------------------------------------------------
  function draw(dt) {
    const s = ease(dt),
      hour = HOURS.at(wish.hour),
      storm = Math.max(0, -now.clear),
      fair = Math.max(0, now.clear),
      quiet = wish.still || slow,
      idle = (performance.now() - news) / 1000;
    const snows = mix(mix(0.3, 0, fair), 1, storm),
      end = quiet
        ? 0.6
        : busy()
          ? 1
          : wish.front
            ? smooth(REST_AFTER, REST_AFTER - SETTLE, idle)
            : smooth(SETTLE, 0, idle - (wish.left ?? 0));
    now.fall = first ? snows * end : now.fall + (snows * end - now.fall) * (1 - Math.exp(-dt / 0.8));
    if (now.fall < 0.004) now.fall = 0;
    beat += dt;
    if (beat > 1 / 12 || first) {
      for (let k = first ? 90 : 1; k > 0; k--) flames.step(now.fire);
      beat = 0;
      heat = 0.9 + 0.1 * Math.sin(t * 5.1) * Math.sin(t * 2.3 + 1);
      gl.activeTexture(gl.TEXTURE0 + UNITS.uFlames);
      gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, FLAMES.W, FLAMES.H, gl.RED, gl.UNSIGNED_BYTE, flames.data);
    }
    const f = (name, v) => gl.uniform1f(at[name], v),
      v3 = (name, v) => gl.uniform3fv(at[name], v),
      sun = smooth(0.2, 0.5, hour.day);
    gl.uniform3fv(at.uSky, hour.sky.flat());
    v3("uAir", hour.air);
    v3("uSun", hour.sun);
    v3("uHaze", hour.haze);
    v3("uGlow", hour.glow);
    v3(
      "uFog",
      hour.haze.map((v, k) => mix(v, hour.air[k] * 0.5 + v * 0.1, storm)),
    );
    f("uLamps", hour.lamps);
    f("uDay", hour.day);
    f("uShine", mix(mix(0.62, 1, fair), 0.12, storm));
    f("uWin", now.win);
    f("uDoor", now.door);
    f("uFire", now.fire <= 0 ? 0 : now.fire * heat);
    f("uClear", now.clear);
    f("uT", t);
    f("uFall", now.fall);
    f("uBright", 1);
    v3("uBody", [W - it.moon[0], horizon - mix(it.moon[1], it.sun[1], sun), mix(7.5, 8.5, hour.day)]);
    const hung = it.hung,
      list = now.boats.map((b, k) => {
        const stroke = b.light || Math.abs(b.x - b.to[0]) > 1 ? Math.floor(t * 1.35 + k * 0.7) & 3 : 3,
          bob = quiet ? 0 : Math.round(0.6 * Math.sin(t * 1.1 + k * 2));
        return hung
          ? [Math.round(b.x), Math.round(b.y), b.on * b.there, 0]
          : [Math.round(b.x), Math.round(b.y) + bob, b.on, stroke + 4 * Math.round(b.there * 100)];
      }),
      pad = (a) => [...a.flat(), ...Array(32).fill(0)].slice(0, 32);
    gl.uniform1i(at.uBoats, hung ? 0 : list.length);
    gl.uniform1i(at.uHung, hung ? list.length : 0);
    if (list.length) gl.uniform4fv(hung ? at.uHang : at.uBoat, pad(list));
    // the hare: sits, eats a little, and sits up when somebody has to come to the door
    const pose = s.hare === "look" ? "look" : quiet ? "sit" : (t * 0.05) % 1 > 0.8 ? "nibble" : "sit";
    if (pose !== seat || first) {
      seat = pose;
      gl.uniform4iv(at.uHareRect, SPRITES.rects[`hare-${pose}`]);
    }
    gl.uniform1i(at.uLogs, s.logs);
    f("uPointOn", now.point);
    if (spot) gl.uniform4fv(at.uPoint, [spot[0], spot[1], spot[2], spot[3]]);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    first = false;
    cost.pictures++;
    return s;
  }
  function next() {
    // decides whether there is another picture, and when
    clearTimeout(timer);
    timer = 0;
    if (!it || !W || !wish.seen || gl.isContextLost()) return;
    const start = performance.now(),
      dt = Math.min(0.1, Math.max(0.001, (start - last) / 1000));
    last = start;
    if (!wish.still && !slow) t += dt;
    const s = draw(dt);
    cost.work += performance.now() - start;
    if (tested < 5 && !slow) {
      // how long does the card really need? The first pictures do not count, it is still getting ready
      gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, dot);
      if (++tested > 2) quickest = Math.min(quickest, performance.now() - start);
      if (tested === 5 && quickest > TOO_SLOW) {
        later = performance.now() + pause * 1000;
        pause = Math.min(600, pause * 2);
        say({ slow: (slow = "busy") });
      }
    }
    if (wish.still || slow) return void say({ resting: true });
    const idle = (start - news) / 1000,
      calm = settled(s) && now.fall === 0 && now.point === (wish.point ? 1 : 0),
      stay = !calm || (wish.front && (busy() || idle < REST_AFTER));
    if (!stay) return void say({ resting: true });
    timer = setTimeout(
      () => (self.requestAnimationFrame ? self.requestAnimationFrame(next) : next()),
      Math.max(0, 1000 / FPS - 6 - (performance.now() - start)),
    );
  }
  const wake = (isNews = true) => {
    if (isNews) news = performance.now();
    if (slow === "busy" && wish.front && !wish.still && performance.now() > later) {
      tested = 2;
      quickest = 1e9;
      say({ slow: (slow = false) });
    }
    if (!timer && it) {
      last = performance.now();
      say({ resting: false });
      next();
    }
  };

  const start = () =>
    begin()
      .then(() => {
        const info = gl.getExtension("WEBGL_debug_renderer_info"),
          card = info ? gl.getParameter(info.UNMASKED_RENDERER_WEBGL) : "";
        if (/swiftshader|llvmpipe|software|basic render/i.test(card)) slow = "none";
        say({ ready: true, slow, card });
        return go(wish.place);
      })
      .catch((e) => say({ failed: String(e.message ?? e) }));
  const go = (name) =>
    (loading = move(name).then(
      () => wake(),
      (e) => say({ failed: String(e.message ?? e) }),
    ));
  canvas.addEventListener?.("webglcontextlost", (e) => {
    e.preventDefault();
    clearTimeout(timer);
    timer = 0;
    it = null;
    say({ lost: true });
  });
  canvas.addEventListener?.("webglcontextrestored", () => {
    say({ lost: false });
    start();
  });
  start();
  return (m) => {
    if (m.size) {
      [W, H] = m.size;
      canvas.width = W;
      canvas.height = H;
      if (gl && it) {
        place();
        first = true;
      }
    }
    const moved = m.place && m.place !== wish.place,
      had = wish.front;
    for (const k of ["hour", "place", "still", "front", "seen", "point"]) if (k in m) wish[k] = m[k];
    if (m.state) {
      wish.state = MEANING.clean(m.state);
      if (it) say({ where: where() });
    }
    if (m.jump) first = true;
    if (had && !wish.front) news = performance.now() - 1e6; // the window went to the back: come to rest now
    if (m.cost)
      return (
        say({ cost: { ...cost, seconds: (performance.now() - cost.since) / 1000 } }),
        Object.assign(cost, { pictures: 0, work: 0, since: performance.now() })
      );
    if (moved && gl) return void go(wish.place);
    if (!wish.seen) {
      clearTimeout(timer);
      timer = 0;
      return;
    }
    const only = Object.keys(m).every((k) => k === "hour"); // the clock alone does not wake it: one picture is enough
    if (only) {
      if (!timer && it) {
        last = performance.now();
        draw(0.001);
      }
    } else wake(wish.front);
  };
};
