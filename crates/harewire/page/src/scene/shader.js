// The picture, worked out for every cell on the graphics card. The drawings say what stands where, this says how
// the light falls. art/compose.mjs does the same sum without a browser. If one of them changes, check/same.mjs says
// how far they are apart.
const SHADER = {
  vertex: `#version 300 es
void main() { gl_Position = vec4(gl_VertexID == 1 ? 3. : -1., gl_VertexID == 2 ? 3. : -1., 0., 1.); }`,
  fragment: `#version 300 es
precision highp float;
precision highp int;
precision highp sampler2D;
uniform sampler2D uNoise, uArt, uLamp, uMirror, uPaint, uThings, uFlames;
uniform ivec2 uSize, uNear, uNearSize;
uniform int uHorizon, uLayers, uNearRow, uBoats, uHung, uLogs;
uniform ivec4 uLayer[3];
uniform int uRow[3];
uniform vec3 uHazy[3];
uniform vec3 uSky[6], uAir, uSun, uHaze, uFog, uGlow, uDim, uView;
uniform float uLamps, uDay, uShine, uWin, uDoor, uFire, uClear, uT, uFall, uBeacon, uPointOn, uBright;
uniform vec3 uBody;
uniform vec4 uBoat[8], uPaintOf[8], uCapOf[8], uHang[8], uMistA, uMistB, uPoint;
uniform ivec4 uBoatRect[4], uHareRect, uLogRect, uEmberRect;
uniform ivec2 uHare, uLogAt, uFireAt, uLampAt, uSmokeAt;
out vec4 result;
const vec3 WIN = vec3(1., .4793, .1070),
    DOOR = vec3(1., .6308, .2541),
    FIRE = vec3(1., .2582, .0423),
    BOAT = vec3(1., .5271, .1384);
const int SNOW = 1, GLASS = 4, LAMP = 5;

float sm(float a, float b, float v) {
  float t = clamp((v - a) / (b - a), 0., 1.);
  return t * t * (3. - 2. * t);
}
float steps(float v, float n, float j) {
  return floor(v * n + j) / n;
}
vec4 tex(float u, float v) {
  return textureLod(uNoise, vec2(u, v), 0.);
}
vec4 cell(int x, int y) {
  return texelFetch(uNoise, ivec2(x & 255, y & 255), 0);
}
vec3 lin(vec3 c) {
  return mix(c / 12.92, pow((c + .055) / 1.055, vec3(2.4)), step(.04045, c));
}
vec3 gam(vec3 c) {
  return mix(c * 12.92, 1.055 * pow(max(c, 1e-5), vec3(1. / 2.4)) - .055, step(.0031308, c));
}
float hash(int x, int y, int s) {
  uint n = uint(x) * 1597334677u ^ uint(y) * 3812015801u ^ uint(s) * 958282639u;
  n = (n ^ (n >> 15)) * 2246822519u;
  n = (n ^ (n >> 13)) * 3266489917u;
  return float(n ^ (n >> 16)) / 4294967296.;
}

/** A lamp fades in steps, and each stroke decides for itself where a step ends. v is on a scale of doublings. */
float glow(float v, float power, float j) {
  if (v <= 0. || power <= 0.) return 0.;
  float s = (v * 255. - 1.) / 18. - 1.5 + log2(power) * .95;
  if (s <= 0.) return 0.;
  float q = floor(s + j * .9);
  return q <= 0. ? 0. : .012 * exp2(q / .95) * .92;
}
vec3 facing(vec4 a) {
  vec2 n = a.gb * 255. / 254. * 2. - 1.;
  return vec3(n, -sqrt(max(0., 1. - dot(n, n))));
}
/** Light on one cell of a drawing at this hour. */
vec3 lit(vec4 a, vec3 paint, float j, vec3 lamps) {
  vec3 n = facing(a);
  int bits = int(a.a * 255. + .5);
  float ao = float(bits & 15) / 15., sees = float((bits >> 4) & 1);
  float open = steps(clamp(ao * (.62 + .38 * n.y) + .30 * max(0., -n.y), 0., 1.), 7., j),
      sun = steps(clamp(dot(n, vec3(-.80, .42, -.43)), 0., 1.) * sees, 5., .25 + .5 * j);
  return paint * (uAir * open + uSun * sun * uShine + lamps * uLamps);
}

vec3 heaven(int x, int y) {
  float fx = float(x),
      fy = float(y),
      up = float(uHorizon - y),
      night = 1. - sm(.05, .45, uDay),
      storm = max(0., -uClear),
      fair = max(0., uClear);
  float s = clamp(1. - up / 172. + .050 * (tex(fx / 230., fy / 34.).g - .5) + .02 * (tex(fx / 60., fy / 12.).a -
      .5), 0., 1.) * 5.,
      q = clamp(steps(s / 5., 26., .5) * 5., 0., 4.999);
  int i = int(q);
  vec3 c = mix(uSky[i], uSky[i + 1], q - float(i));
  if (night > 0.) {
    float h = cell(x * 3 + (y / 80) * 31, y * 5 + 11).b, m = h > .9975 ? 1. : h > .992 ? .34 : h > .984 ? .12 : 0.;
    c += m * night * sm(16., 90., up) * (.55 + .45 * fair);
  }
  if (night > 0. && fair > .01) for (int k = 0; k < 2; k++) {
    float base = k == 0 ? 84. : 118.,
        wave = k == 0 ? 30. : 26.,
        seed = k == 0 ? .13 : .57,
        power = k == 0 ? 1. : .6;
    float u = fx / 520. + .0009 * uT,
        foot = base + wave * (tex(u * .62 + seed, seed + uT * .0012).r - .5) * 2. + 7. * (tex(fx / 330. + seed,
        .6 + uT * .002).g - .5),
        h = up - foot;
    float ray = .42 + .58 * tex(fx / 74. + seed, .31 + uT * .004).a,
        tall = 16. + 62. * tex(fx / 190. + seed, .77 + uT * .003).g,
        a = h > 0. ? exp(-h / tall) * sm(0., 13., h) : 0.;
    float g = steps(a * ray, 9., cell(x, y >> 1).a) * power * fair * night, f = clamp(h / 70., 0., 1.);
    c += g * vec3(mix(.03, .07, f), mix(.44, .13, f), .24);
  }
  vec2 d = vec2(fx, fy) + .5 - uBody.xy;
  float wide = length(d / vec2(1.35, 1.)) + 5. * (tex(fx / 40., fy / 22.).a - .5);
  c += uGlow * (exp(-wide / 15.) * .55 + exp(-wide / 52.) * .30) * (1. - .85 * storm);
  if (length(d) < uBody.z && storm < .5) c = night > .5 ? vec3(.9216, .8796, .7379) * (tex(d.x / 60. + .2,
      d.y / 60. + .4).a > .56 ? .72 : 1.) : vec3(1., .9734, .8714);
  // clouds: a flat ceiling seen from under it, so they get smaller and lie closer towards the horizon
  float z = 64. / (up + 15.),
      px = (fx - uView.x * .5) * z * .0030 + .0016 * uT,
      pz = z * .62 - .0004 * uT,
      a2 = px - .030 * z,
      b2 = pz - .018 * z;
  float n = .62 * tex(px, pz).r + .26 * tex(px * 2.9 + .3, pz * 2.9).g + .12 * tex(px * 7.1, pz * 7.1 + .2).a,
      n2 = .62 * tex(a2, b2).r + .26 * tex(a2 * 2.9 + .3, b2 * 2.9).g + .12 * tex(a2 * 7.1, b2 * 7.1 + .2).a;
  float edge = mix(mix(.450, .70, fair), .20, storm),
      ceiling = min(1., sm(edge, edge + .045, n) * (1. - .45 * sm(26., 3., up)));
  if (ceiling > .02) {
    float lean = clamp(.5 + (n - n2) * 7., 0., 1.),
        tone = steps(clamp(lean * .72 + .28 * (1. - sm(edge, edge + .34, n)), 0., 1.), 4., cell(x >> 2, y >> 1).a *
        .8 + .1);
    vec3 dark = uAir * mix(.46, .22, storm) + uHaze * mix(.16, .10, storm),
        bright = uAir * .72 + uSun * .42 * (1. - storm) + uGlow * .55 * exp(-wide / 46.) * (1. - storm);
    c = mix(c, mix(dark, bright, tone * mix(1., .62, storm)), steps(ceiling, 3., .5) * (length(d) <
        uBody.z && storm < .5 ? .80 : .94));
    // moon and sun shine through
  }
  return c;
}
/** Everything behind the water: mountains, and the sky where there are none. */
vec3 behind(int x, int y) {
  float storm = max(0., -uClear);
  for (int k = uLayers - 1; k >= 0; k--) {
    ivec2 p = ivec2(x, y) - uLayer[k].xy;
    if (p.x < 0 || p.y < 0 || p.x >= uLayer[k].z || p.y >= uLayer[k].w) continue;
    vec4 a = texelFetch(uArt, ivec2(p.x, p.y + uRow[k]), 0);
    int id = int(a.r * 255. + .5);
    if (id == 0) continue;
    float f = float(p.y) / float(uLayer[k].w);
    return mix(lit(a, texelFetch(uPaint, ivec2(id - 1, 0), 0).rgb, .5, vec3(0.)), uFog, mix(mix(uHazy[k].x,
        uHazy[k].y, f), min(.97, uHazy[k].z + .30 * (1. - f)), storm));
  }
  return heaven(x, y);
}
int drawn(ivec2 q) {
  if (q.x < 0 || q.y < 0 || q.x >= uNearSize.x || q.y >= uNearSize.y) return 0;
  return int(texelFetch(uArt, ivec2(q.x, q.y + uNearRow), 0).r * 255. + .5);
}
/** One cell of the near drawing with its lamps. */
vec3 nearby(ivec2 q, int id) {
  vec4 a = texelFetch(uArt, ivec2(q.x, q.y + uNearRow), 0), p = texelFetch(uPaint, ivec2(id - 1, 0), 0);
  int mat = int(p.a * 255. + .5);
  if (mat == GLASS) return WIN * vec3(1.05, 1., .9) * p.r * mix(.014, 1.35, uWin) + uSky[3] * (.10 + .12 * uDay) *
      (1. - .7 * uWin);
  if (mat == LAMP) return mix(.16 * uAir + .02, DOOR * 1.5, uDoor);
  vec4 l = texelFetch(uLamp, q, 0);
  return lit(a, p.rgb, l.a, WIN * glow(l.r, mix(.03, 1.15, uWin), l.a) + DOOR * glow(l.g, uDoor * 1.9, l.a) +
      FIRE * glow(l.b, pow(uFire, 1.2) * 1.25, l.a));
}
vec4 thing(ivec4 r, int x, int y) {
  if (x < 0 || y < 0 || x >= r.z || y >= r.w) return vec4(0.);
  return texelFetch(uThings, r.xy + ivec2(x, y), 0);
}
/** One cell of a boat. The last number is 0 where there is none.
    b: x, waterline, lantern 0..1, which picture + 4 times how much of it is there */
vec4 boatAt(int k, float x, float y) {
  vec4 b = uBoat[k];
  int pic = int(b.w) & 3, i = int(floor(x - b.x + 23.5)), j = int(floor(y - b.y + 28.5));
  vec4 t = thing(uBoatRect[pic], i, j);
  if (t.a == 0.) return vec4(0.);
  vec3 c = lin(t.rgb);
  ivec3 key = ivec3(t.rgb * 255. + .5);
  if (key.r == 63 && key.g == 127) c = uPaintOf[k].rgb;
  else if (key.r == 200 && key.g == 67) c = uCapOf[k].rgb;
  if (t.a > .998) return vec4(mix(c * uAir * .8, c * 1.35, b.z), 1.);
  return vec4(c * (uAir * .72 + uSun * uShine * .45 * (i < 23 ? 1. : .35) + BOAT * b.z * steps(pow(t.a *
      255. / 254., 1.15) * 2.1, 9., .5) * mix(.55, 1., uLamps)), 1.);
}

vec3 scene(ivec2 p) {
  int x = p.x, y = p.y;
  float fx = float(x), fy = float(y), storm = max(0., -uClear), fair = max(0., uClear);
  ivec2 q = p + uNear, look = p, at = q;
  int id = drawn(q);
  bool wet = id == 0 && y > uHorizon, own = id > 0;
  int bits = own ? int(texelFetch(uArt, ivec2(q.x, q.y + uNearRow), 0).a * 255. + .5) : 64;
  bool ahead = (bits & 32) != 0 && own;
  float d = fy - float(uHorizon) + .5, z = 0., n1 = .5, n2 = .5, du = 0., dv = 0.;
  if (wet) { // small waves, seen in perspective, set in level strokes: one cell far out, longer the nearer they are
    z = uView.y / d;
    float run = 1. + floor(d / 13.),
        sx = (floor((fx + 17. * cell(y * 5, 9).b) / run) + .5) * run,
        wx = (sx - uView.z) * z / 520.,
        far = sm(60., 170., z);
    n1 = mix(tex(wx * .040 + uT * .0035, z * .034 + uT * .006).g, tex(sx / 90., fy / 3.1 + uT * .01).a, far);
    n2 = mix(tex(wx * .070 - uT * .004, z * .062 + .4).a, tex(sx / 40. + .3, fy / 2.3).g, far);
    float rough = 1. + 1.9 * storm;
    dv = ((n1 - .5) * 15. + (n2 - .5) * 6.) * rough * sm(0., 14., d);
    du = (n2 - .5) * 7. * rough * sm(0., 40., d);
    int xs = clamp(int(floor(fx + du + .5)), 0, uSize.x - 1), ys = max(int(floor(fy + dv + .5)), uHorizon + 1);
    look = ivec2(xs, max(0, 2 * uHorizon - ys - 1));
    at = ivec2(xs, ys) + uNear;
    if (drawn(at) > 0 || at.y >= uNearSize.y || at.x < 0) at = q;
    vec4 m = at.x < 0 || at.y >= uNearSize.y ? vec4(1.) : texelFetch(uMirror, at, 0);
    if (m.g > .99) id = 0;
    else {
      ivec4 v = ivec4(m * 255. + .5);
      at = ivec2(v.r + v.g * 256, v.b + v.a * 256);
      id = drawn(at);
    }
  }
  vec3 c = id > 0 ? nearby(at, id) : behind(look.x, look.y);
  if (wet) {
    if (id > 0) {
      float grey = dot(c, vec3(.3, .5, .2));
      c = min(vec3(.62), mix(c, vec3(grey), sm(30., 110., d) * .30) * mix(1., .72, clamp(grey * 2., 0., 1.)));
    }
    vec3 deep = uAir * vec3(.035, .115, .135) + uSky[4] * .03;
    c = c * mix(.90, .60, sm(0., 120., d)) * (1. - .35 * storm) * vec3(.86, .97, 1.) + deep;
    if (n1 > .63) c = mix(c, uSky[2] * .8 + deep, .35);
    else if (n1 < .36) c *= .72;
    float w = 3. + d * .16,
        g = (fx - uBody.x) / w,
        pr = exp(-g * g) * (1. - .92 * storm) * mix(.35, 1., fair),
        spark = cell(x >> 1, y * 3 + int(uT * 1.5)).b;
    if (spark < pr * .42) c += uGlow * mix(.55, .9, uDay) * (spark < pr * .16 ? 1. : .4);
    if (uBeacon > 0. && uFire > 0.) {
      float e = d - 14.5, l = (fx + du * .9 - float(uFireAt.x)) / (3.5 + e * .07);
      if (e > 0.) c += FIRE * steps(exp(-l * l) * sm(0., 26., e) * sm(.34, .62, n2 + .08), 6., .4) * uFire * .75 *
          mix(.5, 1., uLamps);
    }
    for (int k = 0; k < uHung; k++) {
      float e = fy - uHang[k].y - 24., l = (fx + du * .8 - uHang[k].x) / (1.8 + e * .05);
      if (e > 0.) c += BOAT * steps(exp(-l * l) * exp(-e / 30.) * sm(.36, .60, n2 + .10), 5., .4) * uHang[k].z *
          .95;
    }
    for (int k = 0; k < uBoats; k++) {
      // boats lie over it, upside down, and every lantern draws a line on the water
      vec4 b = uBoat[k];
      float e = fy - b.y, there = floor(b.w / 4.) / 100.;
      if (e < 0. || abs(fx - b.x) > 30.) continue;
      vec4 got = boatAt(k, fx + du * .8, b.y - e - 1. + dv * .35);
      if (got.a > 0.) c = mix(c, got.rgb, .62 * there);
      float l = (fx + du * .7 - b.x) / (1.6 + e * .05);
      c += BOAT * steps(exp(-l * l) * exp(-e / 26.) * sm(.36, .60, n2 + .10), 5., .4) * b.z * .95 * mix(.6, 1.,
          uLamps);
      c += BOAT * steps(exp(-((fx - b.x) * (fx - b.x) / 420. + e * e / 60.)) * b.z * uLamps, 6., cell(x >> 2,
          y).a * .98) * .06;
    }
  } else if (own) {
    c *= 1. - uDim.z * clamp((float(q.y) - uDim.x) / uDim.y, 0., 1.);
    for (int k = 0; k < uHung; k++) {
      vec2 e = (vec2(p) - uHang[k].xy) * vec2(1., 2.4);
      c *= 1. + 9. * BOAT * steps(exp(-dot(e, e) / 260.), 6., cell(x >> 2, y).a * .98) * uHang[k].z * uLamps;
    } // lanterns on the snow
  }
  if (uMistB.w > 0. && (bits & 64) != 0) {
    // fog on the sea, or mist between the trees, until the checks have passed
    float up = float(uHorizon) - fy,
        thick = sm(uMistA.x, uMistA.y, up) * sm(uMistA.z, uMistA.w, up),
        n = tex(fx / uMistB.x / 11. + uT * .0006, fy / 110.).g * .65 + tex(fx / 260., fy / 60. + .5).a * .35;
    c = mix(c, uHaze * .82 + uAir * .20, floor(clamp(thick * (uMistB.y + uMistB.z * n), 0., 1.) * 6. + .5) / 6. *
        (1. - fair) * uMistB.w);
  }
  if (!ahead) for (int k = 0; k < uBoats; k++) if (fy <= uBoat[k].y && abs(fx - uBoat[k].x) < 25. && fy >
      uBoat[k].y - 30.) {
    vec4 b = boatAt(k, fx, fy);
    if (b.a > 0.) c = mix(c, b.rgb, floor(uBoat[k].w / 4.) / 100.);
  }
  if (uWin > .01) { // smoke from the chimney while there is work in the house
    float h = float(uSmokeAt.y - y);
    if (h > 0. && h < 74.) {
      float bend = .10 * h + .0052 * h * h,
          r = 3. + h * .19,
          e = abs(fx - float(uSmokeAt.x) - bend - 5. * (tex(h / 90. - uT * .02, .2).r - .5) * (h / 24.)) / r,
          k = (1. - e) * (.35 + 1.1 * tex((fx - bend) / 60., fy / 60. + uT * .03).g) * (1. - h / 74.) * uWin;
      if (e < 1. && k > .10) c = mix(c, uAir * 1.05 + uSun * .30 + uHaze * .2, steps(clamp(k * 1.7, 0., 1.), 5.,
          .5) * .80);
    }
  }
  for (int k = 0; k < uHung; k++) { // lanterns on poles
    int i = x - int(uHang[k].x), j = y - int(uHang[k].y);
    if (abs(i) > 3 || j > 0 || j < -20) continue;
    vec3 iron = vec3(.012, .012, .014);
    if (i == 3) c = iron + .05 * uAir;
    else if ((j == -20 && i >= 0) || (i == 0 && j == -19)) c = iron;
    else if (abs(i) <= 2 && j >= -18 && j <= -8) c = abs(i) == 2 || j == -18 || j == -8 ? iron : mix(.10 * uAir +
        .01, BOAT * vec3(1.4, 1.35, 1.2) * (i != 0 ? .75 : 1.), uHang[k].z);
  }
  {
    vec4 t = thing(uLogRect, x - uLogAt.x, y - uLogAt.y);
    if (t.a > 0. && int(t.a * 255. / 20. + .5) <= uLogs) c = lin(t.rgb) * (uAir * .8 + uSun * uShine * .4 + FIRE *
        uFire * uLamps * steps(.25 + .9 * clamp((fx - float(uLogAt.x) - 4.) / 22., 0., 1.), 5., .5));
  }
  {
    vec4 t = thing(uEmberRect, x - uFireAt.x + 11, y - uFireAt.y + 8);
    if (t.a > 0.) c = lin(t.rgb) * (uAir + .2 * uSun) + FIRE * vec3(1., .7, .5) * (uFire > 0. ? t.a * t.a * 1.1 :
        t.a > .8 && cell(x, y).b > .72 ? .10 : 0.);
  }
  {
    ivec2 f = p - uFireAt + ivec2(15, 38);
    if (f.x >= 0 && f.y >= 0 && f.x < 30 && f.y < 40) {
      float h = texelFetch(uFlames, f, 0).r;
      if (h > .10) {
        vec3 k = h > .90 ? vec3(1., .90, .56) : h > .68 ? vec3(1., .66, .18) : h > .44 ? vec3(1., .38, .055) : h >
            .24 ? vec3(.80, .15, .02) : vec3(.42, .05, .012);
        c = mix(c, k, h > .24 ? 1. : .6);
      }
    }
  }
  {
    ivec2 h = p - uHare + ivec2(0, uHareRect.w);
    vec4 t = thing(uHareRect, h.x, h.y);
    float by = clamp(float(h.x) / 17., 0., 1.);
    if (t.a > 0.) c = lin(t.rgb) * (uAir * 1.25 + uSun * uShine * .85 * (1. - by * .4) + FIRE * uFire * uLamps *
        steps(.02 + .30 * by * by, 8., .5));
    else if (thing(uHareRect, h.x + 1, h.y).a + thing(uHareRect, h.x - 1, h.y).a + thing(uHareRect, h.x, h.y -
        1).a > 0.) c = c * .42 + uAir * .03;
  }
  // light in the air round every lamp
  if (uDoor > 0.) {
    float e = length((vec2(p - uLampAt)) * vec2(1., 1.1));
    if (e < 44.) c += DOOR * exp(-e / 11.) * (1. - e / 44.) * .75 * uDoor * uLamps;
  }
  if (uFire > 0.) {
    float r = uBeacon > 0. ? 34. : 20., e = length((vec2(p - uFireAt) + vec2(0., 9.)) * vec2(1., 1.1));
    if (e < r * 4.) c += FIRE * exp(-e / r) * (1. - e / (r * 4.)) * (uBeacon > 0. ? .31 : .17) * uFire * uLamps;
  }
  for (int k = 0; k < uBoats; k++) {
    float e = length(vec2(fx - uBoat[k].x, fy - uBoat[k].y + 15.) * vec2(1., 1.1));
    if (e < 28.) c += BOAT * exp(-e / 7.) * (1. - e / 28.) * .31 * uBoat[k].z * uLamps;
  }
  for (int k = 0; k < uHung; k++) {
    float e = length(vec2(fx - uHang[k].x, fy - uHang[k].y + 13.) * vec2(1., 1.1));
    if (e < 32.) c += BOAT * exp(-e / 8.) * (1. - e / 32.) * .375 * uHang[k].z * uLamps;
  }
  // snow in the air
  if (uFall > .004) for (int k = 0; k < 3; k++) {
    int size = k == 0 ? 19 : k == 1 ? 12 : 7,
        tall = k == 0 ? 15 : k == 1 ? 10 : 6,
        seed = k == 0 ? 3 : k == 1 ? 8 : 5;
    float slow = k == 0 ? 1. : k == 1 ? .7 : .45, wind = mix(.25, 2.2, storm);
    float sx = fx - uT * 9. * slow * wind - float(uSize.y - y) * wind * .4 + 40000.,
        sy = fy - uT * 11. * slow * mix(1., 2.2, storm) + 400000.;
    int a = int(floor(sx / float(size))), b = int(floor(sy / float(tall)));
    if (hash(a, b, seed) > uFall * mix(.55, 1., storm)) continue;
    int ox = int(hash(a, b, seed + 1) * float(size - 2)),
        oy = int(hash(a, b, seed + 2) * float(tall - 2)),
        u = int(floor(sx)) - a * size,
        v = int(floor(sy)) - b * tall;
    if (u >= ox && u <= ox + (k == 0 ? 1 : 0) && v >= oy && v <= oy + (storm > .4 && k == 0 ? 1 : 0)) c = mix(c,
        uAir * 1.05 + uSun * .35, .45 + .5 * slow);
  }
  return c;
}
void main() {
  ivec2 p = ivec2(int(gl_FragCoord.x), uSize.y - 1 - int(gl_FragCoord.y));
  vec3 c = scene(p) * uBright;
  // pointing: everything else steps back for a moment
  if (uPointOn > 0.) {
    float e = length((vec2(p) + .5 - uPoint.xy) / uPoint.zw);
    c *= mix(1., mix(.34, 1., 1. - sm(.92, 1.25, e)), uPointOn);
  }
  result = vec4(gam(clamp(c, 0., 1.)) + (cell(p.x * 7 + 3, p.y * 5 + 1).b - .5) / 200., 1.);
}
`,
};
