//! WGSL da engine em GPU: fluidos, volume, personagem e composição.

pub const FLUID: &str = r#"struct P { dt: f32, w: u32, h: u32, visc: f32, stir: f32, time: f32, parity: u32, pad1: f32 };
@group(0) @binding(0) var<uniform> p: P;
@group(0) @binding(1) var<storage, read_write> u_in: array<f32>;
@group(0) @binding(2) var<storage, read_write> v_in: array<f32>;
@group(0) @binding(3) var<storage, read_write> d_in: array<f32>;
@group(0) @binding(4) var<storage, read_write> u_out: array<f32>;
@group(0) @binding(5) var<storage, read_write> v_out: array<f32>;
@group(0) @binding(6) var<storage, read_write> d_out: array<f32>;
@group(0) @binding(7) var<storage, read_write> aux: array<f32>;
@group(0) @binding(8) var<storage, read_write> pres_in: array<f32>;
@group(0) @binding(9) var<storage, read_write> pres_out: array<f32>;
@group(0) @binding(10) var<uniform> src: vec4<f32>;

fn idx(x: i32, y: i32) -> u32 {
  let w = i32(p.w);
  let h = i32(p.h);
  return u32(clamp(y, 0, h - 1) * w + clamp(x, 0, w - 1));
}

@compute @workgroup_size(8, 8, 1)
fn advect_vel(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= p.w || g.y >= p.h) { return; }
  let i = g.y * p.w + g.x;
  let dt = p.dt * f32(max(p.w, p.h));
  let x = f32(g.x) - dt * u_in[i];
  let y = f32(g.y) - dt * v_in[i];
  let i0 = i32(floor(x));
  let j0 = i32(floor(y));
  let s1 = x - f32(i0);
  let s0 = 1.0 - s1;
  let t1 = y - f32(j0);
  let t0 = 1.0 - t1;
  let a = idx(i0, j0);
  let b = idx(i0 + 1, j0);
  let c = idx(i0, j0 + 1);
  let e = idx(i0 + 1, j0 + 1);
  u_out[i] = s0 * (t0 * u_in[a] + t1 * u_in[c]) + s1 * (t0 * u_in[b] + t1 * u_in[e]);
  v_out[i] = s0 * (t0 * v_in[a] + t1 * v_in[c]) + s1 * (t0 * v_in[b] + t1 * v_in[e]);
}

@compute @workgroup_size(8, 8, 1)
fn diverge(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= p.w || g.y >= p.h) { return; }
  let i = g.y * p.w + g.x;
  let l = idx(i32(g.x) - 1, i32(g.y));
  let r = idx(i32(g.x) + 1, i32(g.y));
  let b = idx(i32(g.x), i32(g.y) - 1);
  let t = idx(i32(g.x), i32(g.y) + 1);
  aux[i] = -0.5 * (u_out[r] - u_out[l] + v_out[t] - v_out[b]);
  pres_in[i] = 0.0;
  pres_out[i] = 0.0;
}

@compute @workgroup_size(8, 8, 1)
fn jacobi(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= p.w || g.y >= p.h) { return; }
  let i = g.y * p.w + g.x;
  let l = idx(i32(g.x) - 1, i32(g.y));
  let r = idx(i32(g.x) + 1, i32(g.y));
  let b = idx(i32(g.x), i32(g.y) - 1);
  let t = idx(i32(g.x), i32(g.y) + 1);
  pres_out[i] = (aux[i] + pres_in[l] + pres_in[r] + pres_in[b] + pres_in[t]) * 0.25;
}

@compute @workgroup_size(8, 8, 1)
fn subtract(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= p.w || g.y >= p.h) { return; }
  let i = g.y * p.w + g.x;
  let l = idx(i32(g.x) - 1, i32(g.y));
  let r = idx(i32(g.x) + 1, i32(g.y));
  let b = idx(i32(g.x), i32(g.y) - 1);
  let t = idx(i32(g.x), i32(g.y) + 1);
  u_in[i] = u_out[i] - 0.5 * (pres_in[r] - pres_in[l]);
  v_in[i] = v_out[i] - 0.5 * (pres_in[t] - pres_in[b]);
}

@compute @workgroup_size(8, 8, 1)
fn advect_dens(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= p.w || g.y >= p.h) { return; }
  let i = g.y * p.w + g.x;
  let dt = p.dt * f32(max(p.w, p.h));
  let x = f32(g.x) - dt * u_in[i];
  let y = f32(g.y) - dt * v_in[i];
  let i0 = i32(floor(x));
  let j0 = i32(floor(y));
  let s1 = x - f32(i0);
  let s0 = 1.0 - s1;
  let t1 = y - f32(j0);
  let t0 = 1.0 - t1;
  let a = idx(i0, j0);
  let b = idx(i0 + 1, j0);
  let c = idx(i0, j0 + 1);
  let e = idx(i0 + 1, j0 + 1);
  d_out[i] = s0 * (t0 * d_in[a] + t1 * d_in[c]) + s1 * (t0 * d_in[b] + t1 * d_in[e]);
}

@compute @workgroup_size(8, 8, 1)
fn copy_dens(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= p.w || g.y >= p.h) { return; }
  let i = g.y * p.w + g.x;
  d_in[i] = d_out[i];
}

@compute @workgroup_size(8, 8, 1)
fn source(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= p.w || g.y >= p.h) { return; }
  let i = g.y * p.w + g.x;
  let px = src.x * f32(p.w);
  let py = src.y * f32(p.h);
  let rr = src.z * f32(min(p.w, p.h));
  let dx = f32(g.x) - px;
  let dy = f32(g.y) - py;
  let gauss = exp(-(dx * dx + dy * dy) / (rr * rr + 1e-6));
  d_in[i] = d_in[i] + gauss * src.w;
}
"#;

pub const VOLUME_DENS: &str = r#"
struct P {
  nx: u32, ny: u32, nz: u32, frame: u32,
  minx: f32, miny: f32, minz: f32, time: f32,
  sizex: f32, sizey: f32, sizez: f32, fog_h: f32,
  span: f32, windx: f32, windz: f32, stir: f32,
  sunx: f32, suny: f32, sunz: f32, pad: f32,
};
@group(0) @binding(0) var<uniform> p: P;
@group(0) @binding(1) var<storage, read> fluid: array<f32>;
@group(0) @binding(2) var out: texture_storage_3d<rgba8unorm, write>;

fn hash3(x: i32, y: i32, z: i32) -> f32 {
  var h = (u32(x) * 374761393u) ^ (u32(y) * 668265263u) ^ (u32(z) * 2246822519u);
  h = (h ^ (h >> 13u)) * 1274126177u;
  return f32((h ^ (h >> 16u)) & 0x00ffffffu) / 16777215.0;
}

fn noise3(q: vec3<f32>) -> f32 {
  let fl = floor(q);
  let f = q - fl;
  let s = f * f * (3.0 - 2.0 * f);
  let i = vec3<i32>(fl);
  let c000 = mix(hash3(i.x, i.y, i.z), hash3(i.x + 1, i.y, i.z), s.x);
  let c100 = mix(hash3(i.x, i.y + 1, i.z), hash3(i.x + 1, i.y + 1, i.z), s.x);
  let c010 = mix(hash3(i.x, i.y, i.z + 1), hash3(i.x + 1, i.y, i.z + 1), s.x);
  let c110 = mix(hash3(i.x, i.y + 1, i.z + 1), hash3(i.x + 1, i.y + 1, i.z + 1), s.x);
  return mix(mix(c000, c100, s.y), mix(c010, c110, s.y), s.z);
}

fn fbm3(q: vec3<f32>) -> f32 {
  var a = 0.5;
  var f = 1.0;
  var sum = 0.0;
  var norm = 0.0;
  for (var i = 0; i < 4; i = i + 1) {
    sum = sum + noise3(q * f) * a;
    norm = norm + a;
    a = a * 0.5;
    f = f * 2.13;
  }
  return sum / norm;
}

fn terrain(x: f32, z: f32) -> f32 {
  let a = sin(x * 0.21) * 1.25 + cos(z * 0.17 + 1.3) * 1.05
        + sin((x * 0.07 + z * 0.11) * 1.6) * 1.9
        + sin(x * 0.45) * cos(z * 0.38) * 0.22;
  return a * 0.55;
}

fn dval(i: u32, j: u32) -> f32 { return fluid[j * 160u + i]; }

fn fluid_at(x: f32, z: f32) -> f32 {
  let n = 160.0;
  let fx = clamp(x, 0.0, 1.0) * (n - 1.0);
  let fz = clamp(z, 0.0, 1.0) * (n - 1.0);
  let x0 = u32(floor(fx));
  let z0 = u32(floor(fz));
  let x1 = min(x0 + 1u, 159u);
  let z1 = min(z0 + 1u, 159u);
  let tx = fx - floor(fx);
  let tz = fz - floor(fz);
  return mix(mix(dval(x0, z0), dval(x1, z0), tx), mix(dval(x0, z1), dval(x1, z1), tx), tz);
}

fn density_at(wx: f32, wy: f32, wz: f32) -> f32 {
  let drift = vec3<f32>(p.time * 0.35, p.time * 0.06, p.time * 0.18);
  let q = vec3<f32>(wx * 0.52, wy * 0.62, wz * 0.52) + drift;
  let warp = fbm3(q * 0.55 + vec3<f32>(3.1, 7.7, 1.3));
  let n = fbm3(q + vec3<f32>(warp * 0.9, warp * 0.4, warp * 0.9));
  let gx = wx / p.span + 0.5;
  let gz = wz / p.span + 0.5;
  if (gx < -0.1 || gx > 1.1 || gz < -0.1 || gz > 1.1) { return 0.0; }
  let sx = gx - p.windx * p.time / p.span * 6.0;
  let sz = gz - p.windz * p.time / p.span * 6.0;
  let field = fluid_at(sx, sz);
  let ground = terrain(wx, wz);
  let h = max(wy - ground, 0.0) / max(p.fog_h, 0.05);
  if (h > 1.15) { return 0.0; }
  let t = clamp((1.0 - h) / 0.62, 0.0, 1.0);
  let vert = t * t * (3.0 - 2.0 * t);
  let iso = field * 0.72 + n * 1.05 - (0.54 + h * 0.72);
  let d = clamp(iso * 3.1, 0.0, 1.0);
  return d * vert * 1.25;
}

@compute @workgroup_size(4, 4, 4)
fn build(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= p.nx || g.y >= p.ny || g.z >= p.nz) { return; }
  let wx = p.minx + (f32(g.x) + 0.5) * p.sizex / f32(p.nx);
  let wy = p.miny + (f32(g.y) + 0.5) * p.sizey / f32(p.ny);
  let wz = p.minz + (f32(g.z) + 0.5) * p.sizez / f32(p.nz);
  let d = density_at(wx, wy, wz);
  textureStore(out, vec3<i32>(i32(g.x), i32(g.y), i32(g.z)), vec4<f32>(d, 1.0, 0.0, 0.0));
}
"#;

pub const VOLUME_LIGHT: &str = r#"
struct P {
  nx: u32, ny: u32, nz: u32, frame: u32,
  minx: f32, miny: f32, minz: f32, time: f32,
  sizex: f32, sizey: f32, sizez: f32, fog_h: f32,
  span: f32, windx: f32, windz: f32, stir: f32,
  sunx: f32, suny: f32, sunz: f32, pad: f32,
};
@group(0) @binding(0) var<uniform> p: P;
@group(0) @binding(1) var dens: texture_3d<f32>;
@group(0) @binding(2) var out: texture_storage_3d<rgba8unorm, write>;
@group(0) @binding(3) var<uniform> light: vec4<f32>; // xyz = sun dir

@compute @workgroup_size(4, 4, 4)
fn light_pass(@builtin(global_invocation_id) g: vec3<u32>) {
  if (g.x >= p.nx || g.y >= p.ny || g.z >= p.nz) { return; }
  let d0 = textureLoad(dens, vec3<i32>(i32(g.x), i32(g.y), i32(g.z)), 0).r;
  if (d0 <= 0.002) {
    textureStore(out, vec3<i32>(i32(g.x), i32(g.y), i32(g.z)), vec4<f32>(1.0, 0.0, 0.0, 0.0));
    return;
  }
  var occ = 0.0;
  for (var k = 0; k < 4; k = k + 1) {
    let o = (f32(k) + 0.5) * 0.55;
    let wp = vec3<f32>(
      p.minx + (f32(g.x) + 0.5) * p.sizex / f32(p.nx),
      p.miny + (f32(g.y) + 0.5) * p.sizey / f32(p.ny),
      p.minz + (f32(g.z) + 0.5) * p.sizez / f32(p.nz)) + light.xyz * o;
    // sample the density texture in volume space
    let uvw = (wp - vec3<f32>(p.minx, p.miny, p.minz)) / vec3<f32>(p.sizex, p.sizey, p.sizez);
    var d = 0.0;
    if (all(uvw >= vec3<f32>(0.0)) && all(uvw <= vec3<f32>(1.0))) {
      d = textureLoad(dens, vec3<i32>(vec3<u32>(uvw * vec3<f32>(f32(p.nx), f32(p.ny), f32(p.nz)))), 0).r;
    }
    occ = occ + d;
  }
  let vis = exp(-occ * 0.85);
  textureStore(out, vec3<i32>(i32(g.x), i32(g.y), i32(g.z)), vec4<f32>(vis, d0, 0.0, 0.0));
}
"#;

pub const COMPOSITE: &str = r#"
struct Cam {
  eye: vec4<f32>,     // xyz + fovy (deg)
  focus: vec4<f32>,   // xyz + aspect
  sun: vec4<f32>,     // xyz + time
  sun_color: vec4<f32>,
  sky: vec4<f32>,
  ground: vec4<f32>,
  misc: vec4<f32>,    // fog_height, span, exposure, far
  misc2: vec4<f32>,   // char x, char z, blob radius, stir
  vol: vec4<f32>,     // min xyz, size x
  vol2: vec4<f32>,    // size yz, unused
};
@group(0) @binding(0) var<uniform> u: Cam;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var dens: texture_3d<f32>;
@group(0) @binding(3) var vis: texture_3d<f32>;
@group(0) @binding(4) var char_col: texture_2d<f32>;
@group(0) @binding(5) var char_dep: texture_2d<f32>;
@group(0) @binding(6) var shadow: texture_depth_2d;
@group(0) @binding(7) var<uniform> light_vp: mat4x4<f32>;

fn terrain(x: f32, z: f32) -> f32 {
  let a = sin(x * 0.21) * 1.25 + cos(z * 0.17 + 1.3) * 1.05
        + sin((x * 0.07 + z * 0.11) * 1.6) * 1.9
        + sin(x * 0.45) * cos(z * 0.38) * 0.22;
  return a * 0.55;
}

fn ray_dir(uv: vec2<f32>) -> vec3<f32> {
  let f = normalize(u.focus.xyz - u.eye.xyz);
  let s = normalize(cross(f, vec3<f32>(0.0, 1.0, 0.0)));
  let up = cross(s, f);
  let tanh = tan(radians(u.eye.w) * 0.5);
  let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
  return normalize(s * ndc.x * tanh * u.focus.w + up * ndc.y * tanh + f);
}

fn trace_floor(eye: vec3<f32>, d: vec3<f32>) -> f32 {
  if (d.y > -0.002) { return u.misc.w; }
  var t = (0.0 - eye.y) / d.y;
  for (var i = 0; i < 6; i = i + 1) {
    let p = eye + d * max(t, 0.01);
    let th = terrain(p.x, p.z);
    let tn = (th - eye.y) / d.y;
    if (abs(tn - t) < 0.02) { t = tn; break; }
    t = tn;
  }
  return clamp(t, 0.05, u.misc.w);
}

// O mapa de sombra do personagem ainda não está no passe da GPU: o blob no
// chão segura a leitura. (TODO: subir o depth map e usar aqui.)
fn sun_vis(p: vec3<f32>) -> f32 {
  _ = p; _ = light_vp; _ = shadow;
  return 1.0;
}

fn hg(cos_t: f32, g: f32) -> f32 {
  let g2 = g * g;
  return (1.0 - g2) / pow(max(1.0 + g2 - 2.0 * g * cos_t, 1e-4), 1.5);
}

fn vol_dens(p: vec3<f32>) -> f32 {
  let mn = u.vol.xyz;
  let sz = vec3<f32>(u.vol.w, u.vol2.x, u.vol2.y);
  let uvw = (p - mn) / sz;
  if (any(uvw < vec3<f32>(0.0)) || any(uvw > vec3<f32>(1.0))) { return 0.0; }
  return textureSampleLevel(dens, samp, uvw, 0.0).r;
}

fn vol_vis(p: vec3<f32>) -> f32 {
  let mn = u.vol.xyz;
  let sz = vec3<f32>(u.vol.w, u.vol2.x, u.vol2.y);
  let uvw = (p - mn) / sz;
  if (any(uvw < vec3<f32>(0.0)) || any(uvw > vec3<f32>(1.0))) { return 1.0; }
  return textureSampleLevel(vis, samp, uvw, 0.0).r;
}

fn aces(x: vec3<f32>) -> vec3<f32> {
  let a = 2.51; let b = 0.03; let c = 2.43; let d = 0.59; let e = 0.14;
  return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
  let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
  return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
  let dims = vec2<f32>(textureDimensions(char_col));
  let uv = frag.xy / dims;
  let d = ray_dir(uv);
  let t_floor = trace_floor(u.eye.xyz, d);
  let t_char = textureLoad(char_dep, vec2<i32>(frag.xy), 0).r;
  let far = u.misc.w;
  let t_end = min(min(t_floor, t_char), far);

  // ---- fog: adaptive march ------------------------------------------------
  var trans = 1.0;
  var lum = vec3<f32>(0.0);
  let phase = hg(dot(d, u.sun.xyz), 0.42);
  let stride = 0.95;
  var t = 0.35 + 0.9 * fract(sin(frag.x * 12.9898 + frag.y * 78.233) * 43758.5453) * stride;
  while (t < t_end && trans > 0.015) {
    let p = u.eye.xyz + d * (t + stride * 0.5);
    if (vol_dens(p) > 0.02) {
      let sub = 3.0;
      let ds = stride / sub;
      for (var k = 0; k < 3; k = k + 1) {
        let tt = t + (f32(k) + 0.5) * ds;
        if (tt > t_end) { break; }
        let pp = u.eye.xyz + d * tt;
        let near = clamp((tt - 0.45) / 1.7, 0.0, 1.0);
        let dens = vol_dens(pp) * near * near;
        if (dens > 0.002) {
          let v = vol_vis(pp) * near;
          let sun = v * phase;
          let amb = 0.12 + 0.10 * (1.0 - clamp(pp.y / max(u.misc.x, 0.1), 0.0, 1.0));
          let lit = u.sun_color.xyz * sun * 1.55 + vec3<f32>(amb * 0.62, amb * 0.72, amb * 0.95);
          let a = trans * dens * ds;
          lum = lum + lit * a;
          trans = trans * exp(-dens * ds * 1.45);
          if (trans < 0.015) { break; }
        }
      }
    }
    t = t + stride;
  }

  // ---- surface ------------------------------------------------------------
  var surf = vec3<f32>(0.0);
  if (t_char < min(t_floor, far)) {
    surf = textureLoad(char_col, vec2<i32>(frag.xy), 0).rgb;
  } else if (t_floor < far) {
    let p = u.eye.xyz + d * t_floor;
    let e = 0.35;
    let hx = terrain(p.x + e, p.z) - terrain(p.x - e, p.z);
    let hz = terrain(p.x, p.z + e) - terrain(p.x, p.z - e);
    let n = normalize(vec3<f32>(-hx, 2.0 * e, -hz));
    let cx = i32(floor(p.x * 2.6 + 1000.0)) & 1;
    let cz = i32(floor(p.z * 2.6 + 1000.0)) & 1;
    let check = select(1.0, 0.93, ((cx ^ cz) != 0));
    let gx = fract(p.x * 2.6 + 1000.0);
    let gz = fract(p.z * 2.6 + 1000.0);
    var wear = check;
    if (gx < 0.008 || gz < 0.008) { wear = wear * 0.86; }
    let base = u.ground.xyz * wear;
    let ndl = max(dot(n, u.sun.xyz), 0.0);
    let sv = sun_vis(p + vec3<f32>(0.0, 0.02, 0.0));
    let blob = 1.0 - clamp(length(p.xz - u.misc2.xy) / max(u.misc2.z, 0.1), 0.0, 1.0);
    let ao = 1.0 - 0.55 * blob * blob;
    let sky = (n.y * 0.5 + 0.5) * 0.16;
    let lit = base * (0.10 + 1.05 * ndl * sv + sky * 0.5) + u.sun_color.xyz * ndl * sv * 0.045;
    let aerial = 1.0 - exp(-t_floor * 0.012);
    surf = mix(lit * ao, u.sky.xyz * 1.6, clamp(aerial, 0.0, 1.0));
  } else {
    let up = d.y * 0.5 + 0.5;
    surf = u.sky.xyz * (0.5 + up * 1.1);
    let sun_amt = pow(max(dot(d, u.sun.xyz), 0.0), 6.0);
    surf = surf + u.sun_color.xyz * sun_amt * 0.22;
  }

  var c = surf * trans + lum;
  let v = 1.0 - dot(uv - 0.5, uv - 0.5) * 0.55;
  c = c * v * u.misc.z;
  c = pow(aces(c), vec3<f32>(1.0 / 2.2));
  return vec4<f32>(c, 1.0);
}
"#;

pub const CHAR: &str = r#"
struct U {
  vp: mat4x4<f32>,
  model: mat4x4<f32>,
  sun: vec4<f32>,      // dir + exposure
  joints: array<mat4x4<f32>, 32>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct In {
  @location(0) pos: vec3<f32>,
  @location(1) nrm: vec3<f32>,
  @location(2) uv: vec2<f32>,
  @location(3) joint: vec4<u32>,
  @location(4) weight: vec4<f32>,
};
struct Out {
  @builtin(position) clip: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) nrm: vec3<f32>,
  @location(2) world: vec3<f32>,
};

@vertex
fn vs(v: In) -> Out {
  var skinned = vec3<f32>(0.0);
  var n = vec3<f32>(0.0);
  var wsum = 0.0;
  for (var k = 0; k < 4; k = k + 1) {
    let w = v.weight[k];
    if (w <= 0.0) { continue; }
    let m = u.joints[v.joint[k]];
    skinned = skinned + (m * vec4<f32>(v.pos, 1.0)).xyz * w;
    n = n + (m * vec4<f32>(v.nrm, 0.0)).xyz * w;
    wsum = wsum + w;
  }
  if (wsum < 0.001) { skinned = v.pos; n = v.nrm; }
  let world = (u.model * vec4<f32>(skinned, 1.0)).xyz;
  var o: Out;
  o.clip = u.vp * vec4<f32>(world, 1.0);
  o.uv = v.uv;
  o.nrm = normalize((u.model * vec4<f32>(n, 0.0)).xyz);
  o.world = world;
  return o;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
  let t = textureSampleLevel(tex, samp, in.uv, 0.0);
  if (t.a < 0.5) { discard; }
  let n = normalize(in.nrm);
  let ndl = max(dot(n, u.sun.xyz), 0.0);
  let amb = 0.34 + 0.22 * (n.y * 0.5 + 0.5);
  let fills = max(dot(n, normalize(vec3<f32>(0.3, 0.5, -0.8))), 0.0) * 0.28;
  let base = t.rgb;
  let c = base * (amb + ndl * 1.35 + fills);
  return vec4<f32>(c, 1.0);
}
"#;

pub const SHADOW: &str = r#"
struct U { vp: mat4x4<f32>, model: mat4x4<f32>, joints: array<mat4x4<f32>, 32> };
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct In {
  @location(0) pos: vec3<f32>,
  @location(1) nrm: vec3<f32>,
  @location(2) uv: vec2<f32>,
  @location(3) joint: vec4<u32>,
  @location(4) weight: vec4<f32>,
};

@vertex
fn vs(v: In) -> @builtin(position) vec4<f32> {
  var skinned = vec3<f32>(0.0);
  var wsum = 0.0;
  for (var k = 0; k < 4; k = k + 1) {
    let w = v.weight[k];
    if (w <= 0.0) { continue; }
    skinned = skinned + (u.joints[v.joint[k]] * vec4<f32>(v.pos, 1.0)).xyz * w;
    wsum = wsum + w;
  }
  if (wsum < 0.001) { skinned = v.pos; }
  let world = (u.model * vec4<f32>(skinned, 1.0)).xyz;
  return u.vp * vec4<f32>(world, 1.0);
}

@fragment
fn fs(in: @builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
  return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}
"#;
