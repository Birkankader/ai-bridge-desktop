function renderShader(o) {
  const canvas = document.createElement("canvas");
  canvas.width = o.width;
  canvas.height = o.height;
  const gl = canvas.getContext("webgl2", { preserveDrawingBuffer: true, antialias: false, premultipliedAlpha: false });
  const base = { mode: "glsl100", float: false, renderer: "", uniforms: [], unset: [], samplers: [], frames: [] };
  if (!gl) return { ...base, ok: false, stage: "context", errors: [{ message: "WebGL2 is not available in this browser" }] };
  const debug = gl.getExtension("WEBGL_debug_renderer_info");
  base.renderer = String(debug ? gl.getParameter(debug.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER));
  const source = o.fragment;
  const userLines = source.split("\n");
  const shadertoy = /\bmainImage\s*\(/.test(source) && !/\bvoid\s+main\s*\(/.test(source);
  const v300 = /^\s*#version\s+300\s+es/.test(source);
  let fragment = source;
  let offset = 0;
  if (shadertoy) {
    base.mode = "shadertoy";
    const declared = (name) => new RegExp(`\\buniform\\s+\\w+\\s+${name}\\b`).test(source);
    const head = ["#version 300 es", "precision highp float;", "precision highp int;"];
    const builtins = [
      ["vec3", "iResolution"],
      ["float", "iTime"],
      ["float", "iTimeDelta"],
      ["float", "iFrameRate"],
      ["int", "iFrame"],
      ["vec4", "iMouse"],
      ["vec4", "iDate"],
      ["sampler2D", "iChannel0"],
      ["sampler2D", "iChannel1"],
      ["sampler2D", "iChannel2"],
      ["sampler2D", "iChannel3"]
    ];
    for (const [type, name] of builtins) if (!declared(name)) head.push(`uniform ${type} ${name};`);
    head.push("out vec4 aiBridgeColor;");
    offset = head.length;
    fragment = `${head.join("\n")}
${source}
void main() { vec4 color = vec4(0.0, 0.0, 0.0, 1.0); mainImage(color, gl_FragCoord.xy); aiBridgeColor = color; }
`;
  } else if (v300) {
    base.mode = "glsl300";
  } else if (!/\bprecision\s+\w+\s+float\b/.test(source) && !/^\s*#(version|extension)/m.test(source)) {
    fragment = `precision highp float;
${source}`;
    offset = 1;
  }
  const vertex = base.mode === "glsl100" ? "attribute vec2 aiBridgePosition;\nvoid main() { gl_Position = vec4(aiBridgePosition, 0.0, 1.0); }" : "#version 300 es\nin vec2 aiBridgePosition;\nvoid main() { gl_Position = vec4(aiBridgePosition, 0.0, 1.0); }";
  const errorsOf = (log, mapLines) => log.split("\n").map((line) => line.trim()).filter(Boolean).map((line) => {
    const match = /^(?:ERROR|WARNING):\s*\d+:(\d+):\s*(.*)$/.exec(line);
    if (!match || !mapLines) return { message: line };
    const n = Number(match[1]) - offset;
    if (n < 1 || n > userLines.length) return { message: match[2] };
    let before = n - 1;
    while (before >= 1 && !userLines[before - 1].trim()) before--;
    const context2 = /syntax error/.test(match[2]) && before >= 1 ? ` (line ${before}: ${userLines[before - 1].trim().slice(0, 120)})` : "";
    return { line: n, message: match[2], source: userLines[n - 1].trim().slice(0, 160) + context2 };
  });
  const compile = (type, text) => {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, text);
    gl.compileShader(shader);
    return shader;
  };
  const vs = compile(gl.VERTEX_SHADER, vertex);
  if (!gl.getShaderParameter(vs, gl.COMPILE_STATUS)) return { ...base, ok: false, stage: "vertex", errors: errorsOf(gl.getShaderInfoLog(vs) ?? "", false) };
  const fs = compile(gl.FRAGMENT_SHADER, fragment);
  if (!gl.getShaderParameter(fs, gl.COMPILE_STATUS)) return { ...base, ok: false, stage: "fragment", errors: errorsOf(gl.getShaderInfoLog(fs) ?? "", true) };
  const program = gl.createProgram();
  gl.attachShader(program, vs);
  gl.attachShader(program, fs);
  gl.bindAttribLocation(program, 0, "aiBridgePosition");
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return { ...base, ok: false, stage: "link", errors: errorsOf(gl.getProgramInfoLog(program) ?? "", true) };
  gl.useProgram(program);
  const w = o.width, h = o.height;
  const active = [];
  const samplerTypes = [gl.SAMPLER_2D, gl.SAMPLER_CUBE, gl.SAMPLER_3D, gl.SAMPLER_2D_ARRAY, gl.SAMPLER_2D_SHADOW, gl.INT_SAMPLER_2D, gl.UNSIGNED_INT_SAMPLER_2D];
  const count = gl.getProgramParameter(program, gl.ACTIVE_UNIFORMS);
  for (let i = 0; i < count; i++) {
    const info = gl.getActiveUniform(program, i);
    if (!info) continue;
    const name = info.name.replace(/\[0\]$/, "");
    if (samplerTypes.includes(info.type)) {
      base.samplers.push(name);
      continue;
    }
    const location2 = gl.getUniformLocation(program, info.name);
    if (location2) active.push({ name, type: info.type, location: location2 });
  }
  base.uniforms = active.map((u) => u.name);
  const now = /* @__PURE__ */ new Date();
  const values = (time) => ({
    iResolution: [w, h, 1],
    iTime: time,
    iTimeDelta: 1 / 60,
    iFrameRate: 60,
    iFrame: Math.round(time * 60),
    iMouse: [o.mouse[0], o.mouse[1], 0, 0],
    iDate: [now.getFullYear(), now.getMonth(), now.getDate(), now.getHours() * 3600 + now.getMinutes() * 60 + now.getSeconds()],
    u_resolution: [w, h],
    u_time: time,
    u_mouse: [o.mouse[0], o.mouse[1]],
    resolution: [w, h],
    time,
    mouse: [o.mouse[0], o.mouse[1]],
    ...o.uniforms
  });
  base.unset = base.uniforms.filter((name) => !(name in values(0)));
  const set = (u, value) => {
    const raw = Array.isArray(value) ? value : [typeof value === "boolean" ? value ? 1 : 0 : value];
    const v = (n) => Array.from({ length: n }, (_, i) => Number(raw[i] ?? 0));
    switch (u.type) {
      case gl.FLOAT:
        gl.uniform1f(u.location, v(1)[0]);
        break;
      case gl.FLOAT_VEC2:
        gl.uniform2fv(u.location, v(2));
        break;
      case gl.FLOAT_VEC3:
        gl.uniform3fv(u.location, v(3));
        break;
      case gl.FLOAT_VEC4:
        gl.uniform4fv(u.location, v(4));
        break;
      case gl.INT:
      case gl.BOOL:
        gl.uniform1i(u.location, Math.round(v(1)[0]));
        break;
      case gl.INT_VEC2:
      case gl.BOOL_VEC2:
        gl.uniform2iv(u.location, v(2).map(Math.round));
        break;
      case gl.INT_VEC3:
      case gl.BOOL_VEC3:
        gl.uniform3iv(u.location, v(3).map(Math.round));
        break;
      case gl.INT_VEC4:
      case gl.BOOL_VEC4:
        gl.uniform4iv(u.location, v(4).map(Math.round));
        break;
      case gl.UNSIGNED_INT:
        gl.uniform1ui(u.location, Math.max(0, Math.round(v(1)[0])));
        break;
      case gl.FLOAT_MAT2:
        gl.uniformMatrix2fv(u.location, false, v(4));
        break;
      case gl.FLOAT_MAT3:
        gl.uniformMatrix3fv(u.location, false, v(9));
        break;
      case gl.FLOAT_MAT4:
        gl.uniformMatrix4fv(u.location, false, v(16));
        break;
      default:
        break;
    }
  };
  let float = !!gl.getExtension("EXT_color_buffer_float");
  if (float) {
    const texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, w, h, 0, gl.RGBA, gl.FLOAT, null);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    const framebuffer = gl.createFramebuffer();
    gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, texture, 0);
    if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) {
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      float = false;
    }
    gl.bindTexture(gl.TEXTURE_2D, null);
  }
  base.float = float;
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
  gl.viewport(0, 0, w, h);
  const image = document.createElement("canvas");
  image.width = w;
  image.height = h;
  const context = image.getContext("2d");
  const points = [
    ["center", Math.floor(w / 2), Math.floor(h / 2)],
    ["bottom-left", 0, 0],
    ["bottom-right", w - 1, 0],
    ["top-left", 0, h - 1],
    ["top-right", w - 1, h - 1],
    ...o.samples.map(([x, y]) => [`at ${x},${y}`, Math.min(w - 1, Math.max(0, Math.floor(x))), Math.min(h - 1, Math.max(0, Math.floor(y)))])
  ];
  for (const time of o.times) {
    const started = performance.now();
    const frameValues = values(time);
    for (const u of active) if (u.name in frameValues) set(u, frameValues[u.name]);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    let data;
    if (float) {
      data = new Float32Array(w * h * 4);
      gl.readPixels(0, 0, w, h, gl.RGBA, gl.FLOAT, data);
    } else {
      const bytes = new Uint8Array(w * h * 4);
      gl.readPixels(0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, bytes);
      data = Float32Array.from(bytes, (b) => b / 255);
    }
    if (gl.isContextLost()) return { ...base, ok: false, stage: "draw", errors: [{ message: "The browser stopped the shader while it drew (the GPU watchdog); a loop may run too long" }] };
    const ms = Math.round(performance.now() - started);
    const min = [Infinity, Infinity, Infinity, Infinity], max = [-Infinity, -Infinity, -Infinity, -Infinity], sum = [0, 0, 0, 0], counted = [0, 0, 0, 0];
    const above = [0, 0, 0, 0], below = [0, 0, 0, 0];
    let nan = 0, inf = 0;
    const pixels = context.createImageData(w, h);
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const i = (y * w + x) * 4;
        const o8 = ((h - 1 - y) * w + x) * 4;
        let bad = false, infinite = false;
        for (let c = 0; c < 4; c++) {
          const value = data[i + c];
          if (Number.isNaN(value)) {
            bad = true;
            continue;
          }
          if (!Number.isFinite(value)) {
            infinite = true;
            continue;
          }
          if (value < min[c]) min[c] = value;
          if (value > max[c]) max[c] = value;
          sum[c] += value;
          counted[c]++;
          if (value > 1) above[c]++;
          if (value < 0) below[c]++;
        }
        if (bad) nan++;
        else if (infinite) inf++;
        for (let c = 0; c < 3; c++) {
          const value = data[i + c];
          pixels.data[o8 + c] = Number.isFinite(value) ? Math.round(Math.min(1, Math.max(0, value)) * 255) : 0;
        }
        pixels.data[o8 + 3] = 255;
      }
    }
    context.putImageData(pixels, 0, 0);
    base.frames.push({
      time,
      ms,
      png: image.toDataURL("image/png").replace(/^data:image\/png;base64,/, ""),
      min: min.map((v) => Number.isFinite(v) ? v : 0),
      max: max.map((v) => Number.isFinite(v) ? v : 0),
      mean: sum.map((v, c) => v / Math.max(1, counted[c])),
      nan,
      inf,
      above,
      below,
      samples: points.map(([name, x, y]) => ({ name, x, y, rgba: Array.from(data.subarray((y * w + x) * 4, (y * w + x) * 4 + 4)) }))
    });
  }
  return { ...base, ok: true };
}