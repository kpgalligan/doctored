// An MCP client using Doctored, on the house card, in one of three stages, each with three
// stations lit as the narration reaches them (`marks`, the builder's `mark_words`):
//   connect — a client such as Claude Code starts doctored-mcp, the helper inside the app,
//             which reaches Doctored over a local socket only the person's programs can open.
//   add     — Settings ▸ MCP's Copy MCP Command; the `claude mcp add` line typed once in a
//             terminal; from then on every session has Doctored's tools.
//   tools   — the client's tool calls; the render tool, a copy of the canvas to look at;
//             History, one step per edit, each undoable.
export const meta = { name: "Doctored MCP", durationInFrames: 300 };

export const schema = {
  stage:   { type: "enum", default: "connect", options: ["connect", "add", "tools"] },
  title:   { type: "string", default: "AI AGENTS OVER MCP" },
  footer:  { type: "string", default: "DOCTORED  ▸  SETTINGS…  ▸  MCP" },
  command: { type: "string",
             default: "claude mcp add --scope user doctored -- '/Applications/Doctored.app/Contents/Helpers/doctored-mcp'" },
  tools:   { type: "string", default: "detect_horizon,crop,add_adjustment_layer" },
  steps:   { type: "string", default: "Crop,New Curves Layer,New Photo Filter Layer" },
  marks:   { type: "string", default: "" },
  x:       { type: "number", default: 210 },
  y:       { type: "number", default: 200 },
  width:   { type: "number", default: 1500, min: 1100, max: 1800 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", TEAL = "#1F8564", PANEL = "#1B2621";
const DIM = 0.22;  // a station before its words

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "middle", spacing = 0.1) {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * spacing}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function sans(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'Source Sans 3'" font-weight="600"
    font-size="${size}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function arrow(xa, xb, y, u, share, opacity = 1) {
  const xe = xa + (xb - xa) * share;
  return `<g opacity="${opacity}"><path d="M ${xa} ${y} L ${xe} ${y}" stroke="${BRASS}" stroke-width="${2.5 * u}"
      stroke-linecap="round" opacity="${0.3 + 0.6 * share}"/>
    <path d="M ${xe - 9 * u} ${y - 8 * u} L ${xe} ${y} L ${xe - 9 * u} ${y + 8 * u}" fill="none" stroke="${BRASS}"
      stroke-width="${2.5 * u}" stroke-linecap="round" stroke-linejoin="round" opacity="${share}"/></g>`;
}

// A terminal window: a dark box with three dots and `lines` of mono text, the last one typed
// up to `typed` characters with a block cursor after it.
function term(x, y, w, h, u, lines, typed = Infinity, size = 17) {
  let body = "";
  lines.forEach((line, i) => {
    const last = i === lines.length - 1;
    const shown = last ? line.slice(0, Math.max(0, typed)) : line;
    body += mono(x + 20 * u, y + 58 * u + i * size * 1.6 * u, shown, size * u, PAPER, 0.92, "start", 0);
    if (last) {
      const cx = x + 20 * u + measureText(shown, { family: "IBM Plex Mono", size: size * u, weight: 500 }).width;
      body += `<rect x="${cx + 2 * u}" y="${y + 58 * u + i * size * 1.6 * u - size * 0.85 * u}"
        width="${size * 0.55 * u}" height="${size * u}" fill="${BRASS}" opacity="0.8"/>`;
    }
  });
  const dots = [0, 1, 2].map((i) => `<circle cx="${x + (18 + i * 16) * u}" cy="${y + 18 * u}" r="${5 * u}"
    fill="${PAPER}" opacity="0.25"/>`).join("");
  return `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${10 * u}" fill="${PANEL}" stroke="${PAPER}"
      stroke-opacity="0.3" stroke-width="${1.5 * u}"/>${dots}${body}`;
}

// A drawn beach photo: sky, sea, sand and a lifeguard tower, `w` x `h` at (x, y).
function beach(x, y, w, h, u, id) {
  return `<defs><linearGradient id="dr-mcp-sky-${id}" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#E7B57A"/><stop offset="1" stop-color="#F3CF9A"/></linearGradient>
      <clipPath id="dr-mcp-clip-${id}"><rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${6 * u}"/></clipPath></defs>
    <g clip-path="url(#dr-mcp-clip-${id})">
      <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#dr-mcp-sky-${id})"/>
      <rect x="${x}" y="${y + 0.5 * h}" width="${w}" height="${0.2 * h}" fill="#7E9AA0"/>
      <rect x="${x}" y="${y + 0.7 * h}" width="${w}" height="${0.3 * h}" fill="#3F4152"/>
      <path d="M ${x + 0.26 * w} ${y + 0.78 * h} L ${x + 0.27 * w} ${y + 0.36 * h} M ${x + 0.36 * w} ${y + 0.78 * h}
        L ${x + 0.35 * w} ${y + 0.36 * h} M ${x + 0.24 * w} ${y + 0.36 * h} L ${x + 0.38 * w} ${y + 0.36 * h}
        M ${x + 0.36 * w} ${y + 0.5 * h} L ${x + 0.5 * w} ${y + 0.8 * h}" stroke="#F4F1E6" stroke-width="${4 * u}"
        stroke-linecap="round"/>
      <path d="M ${x + 0.22 * w} ${y + 0.37 * h} L ${x + 0.31 * w} ${y + 0.27 * h} L ${x + 0.4 * w} ${y + 0.37 * h} Z"
        fill="#F4F1E6"/>
    </g>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${6 * u}" fill="none" stroke="${PAPER}"
      stroke-opacity="0.3" stroke-width="${1.5 * u}"/>`;
}

function chipRows(names, x, y, w, rh, u, at, ease, icon) {
  let rows = "";
  names.forEach((name, i) => {
    const on = ease(at + i * 0.06, at + i * 0.06 + 0.04);
    const ry = y + i * (rh + 10 * u);
    rows += `<g opacity="${0.15 + 0.85 * on}"><rect x="${x}" y="${ry}" width="${w}" height="${rh}" rx="${8 * u}"
      fill="${PANEL}" stroke="${BRASS}" stroke-opacity="0.6" stroke-width="${1.5 * u}"/>
      ${icon ? icon(x + 22 * u, ry + rh / 2) : ""}
      ${mono(x + (icon ? 42 : 16) * u, ry + rh / 2 + 6 * u, name, 16 * u, PAPER, 0.9, "start", 0.02)}</g>`;
  });
  return rows;
}

function connectStage(frame, props, u, cx, cy, level, lit, ease, marks) {
  const tw = 330 * u, th = 210 * u, tx = cx[0] - tw / 2, ty = cy - th / 2;
  const s1 = `<g opacity="${level(0)}">${term(tx, ty, tw, th, u, ["Claude Code", "", "> "], 2)}</g>`;
  // 2: the helper, inside the app's bundle.
  const hw = 300 * u, hh = 170 * u, hx = cx[1] - hw / 2, hy = cy - hh / 2;
  const s2 = `<g opacity="${level(1)}">
    <rect x="${hx}" y="${hy}" width="${hw}" height="${hh}" rx="${14 * u}" fill="none" stroke="${PAPER}"
      stroke-opacity="0.35" stroke-width="${1.5 * u}" stroke-dasharray="${6 * u} ${6 * u}"/>
    ${mono(hx + 16 * u, hy + 28 * u, "DOCTORED.APP", 13 * u, PAPER, 0.55, "start")}
    <rect x="${hx + 30 * u}" y="${hy + 56 * u}" width="${hw - 60 * u}" height="${78 * u}" rx="${10 * u}" fill="${TEAL}"/>
    ${mono(cx[1], hy + 104 * u, "doctored-mcp", 22 * u, PAPER, 1, "middle", 0.02)}
  </g>`;
  // 3: Doctored with the photo, behind a socket with a lock.
  const dw = 360 * u, dh = 240 * u, dx = cx[2] - dw / 2 + 20 * u, dy = cy - dh / 2;
  const s3 = `<g opacity="${level(2)}">
    <rect x="${dx}" y="${dy}" width="${dw}" height="${dh}" rx="${12 * u}" fill="${PANEL}" stroke="${PAPER}"
      stroke-opacity="0.35" stroke-width="${1.5 * u}"/>
    ${mono(dx + 16 * u, dy + 26 * u, "DOCTORED", 13 * u, BRASS, 0.9, "start")}
    ${beach(dx + 20 * u, dy + 42 * u, dw - 40 * u, dh - 62 * u, u, "connect")}
  </g>`;
  // The lock on the socket arrow.
  const lx = (hx + hw + dx) / 2, ly = cy - 34 * u;
  const lock = `<g opacity="${lit[2]}"><rect x="${lx - 14 * u}" y="${ly - 6 * u}" width="${28 * u}" height="${22 * u}"
      rx="${4 * u}" fill="${BRASS}"/><path d="M ${lx - 8 * u} ${ly - 6 * u} L ${lx - 8 * u} ${ly - 14 * u}
      A ${8 * u} ${8 * u} 0 0 1 ${lx + 8 * u} ${ly - 14 * u} L ${lx + 8 * u} ${ly - 6 * u}" fill="none"
      stroke="${BRASS}" stroke-width="${3.5 * u}"/></g>`;
  return { body: s1 + s2 + s3 + arrow(tx + tw + 14 * u, hx - 14 * u, cy, u, lit[1])
                 + arrow(hx + hw + 14 * u, dx - 14 * u, cy, u, lit[2]) + lock,
           labels: [["AN MCP CLIENT", "CLAUDE CODE, OR ANOTHER"], ["DOCTORED-MCP", "A HELPER IN THE APP"],
                    ["DOCTORED", "OVER A LOCAL SOCKET"]],
           at: [cx[0], cx[1], dx + dw / 2] };
}

function addStage(frame, props, u, cx, cy, level, lit, ease, marks) {
  // 1: Settings ▸ MCP's button; 2: the line, typed once in a terminal; 3: the tools, connected.
  const bw = 290 * u, bh = 62 * u, bx = cx[0] - bw / 2, by = cy - bh / 2;
  const press = ease(marks[0] + 0.08, marks[0] + 0.11);
  const s1 = `<g opacity="${level(0)}">
    ${mono(cx[0], by - 30 * u, "SETTINGS  ▸  MCP", 15 * u, BRASS, 0.9)}
    <rect x="${bx}" y="${by}" width="${bw}" height="${bh}" rx="${bh / 2}" fill="${PAPER}" opacity="${0.9 - 0.25 * press}"/>
    ${sans(cx[0], by + bh / 2 + 9 * u, "Copy MCP Command", 26 * u, INK, 1, "middle")}
  </g>`;
  const command = String(props.command);
  const cut = command.indexOf(" -- ");
  const lineA = cut > 0 ? command.slice(0, cut + 3) : command;
  const lineB = cut > 0 ? "  " + command.slice(cut + 4) : "";
  const typed = Math.round((lineA.length + lineB.length) * ease(marks[1], marks[1] + 0.2));
  const tw = 560 * u, th = 170 * u, tx = cx[1] - tw / 2 + 40 * u, ty = cy - th / 2;
  const lines = typed <= lineA.length ? ["$ " + lineA.slice(0, typed)] : ["$ " + lineA, lineB.slice(0, typed - lineA.length)];
  const s2 = `<g opacity="${level(1)}">${term(tx, ty, tw, th, u, lines, Infinity, 13)}</g>`;
  const ok = ease(marks[2], marks[2] + 0.06, Easing.outCubic);
  const kx = cx[2] + 70 * u, ky = cy, kw = 250 * u, kh = 58 * u;
  const s3 = `<g opacity="${level(2)}">
    <rect x="${kx - kw / 2}" y="${ky - kh / 2}" width="${kw}" height="${kh}" rx="${10 * u}" fill="${TEAL}"/>
    ${mono(kx + 14 * u, ky + 7 * u, "doctored", 21 * u, PAPER, 1, "middle", 0.04)}
    <g opacity="${ok}"><circle cx="${kx - kw / 2 + 30 * u}" cy="${ky}" r="${15 * u}" fill="${PAPER}"/>
      <path d="M ${kx - kw / 2 + 22 * u} ${ky} L ${kx - kw / 2 + 28 * u} ${ky + 7 * u} L ${kx - kw / 2 + 39 * u} ${ky - 7 * u}"
        fill="none" stroke="${TEAL}" stroke-width="${4 * u}" stroke-linecap="round" stroke-linejoin="round"/></g>
  </g>`;
  return { body: s1 + s2 + s3 + arrow(bx + bw + 14 * u, tx - 14 * u, cy, u, lit[1])
                 + arrow(tx + tw + 14 * u, kx - kw / 2 - 14 * u, cy, u, lit[2]),
           labels: [["COPY THE COMMAND", "SETTINGS ▸ MCP"], ["RUN IT ONCE", "IN TERMINAL"],
                    ["EVERY SESSION", "HAS DOCTORED'S TOOLS"]],
           at: [cx[0], tx + tw / 2, kx] };
}

function gear(x, y, u) {
  let teeth = "";
  for (let i = 0; i < 8; i++) {
    const a = (i * Math.PI) / 4;
    teeth += `M ${x + 7 * u * Math.cos(a)} ${y + 7 * u * Math.sin(a)} L ${x + 10 * u * Math.cos(a)} ${y + 10 * u * Math.sin(a)} `;
  }
  return `<circle cx="${x}" cy="${y}" r="${5.5 * u}" fill="none" stroke="${BRASS}" stroke-width="${2.5 * u}"/>
    <path d="${teeth}" stroke="${BRASS}" stroke-width="${2.5 * u}" stroke-linecap="round"/>`;
}

function toolsStage(frame, props, u, cx, cy, level, lit, ease, marks) {
  const tools = String(props.tools).split(",").map((t) => t.trim()).filter(Boolean);
  const tw = 330 * u, rh = 44 * u, tx = cx[0] - tw / 2, ty = cy - (tools.length * (rh + 10 * u)) / 2;
  const s1 = `<g opacity="${level(0)}">${chipRows(tools, tx, ty, tw, rh, u, marks[0], ease, (x, y) => gear(x, y, u))}</g>`;
  // 2: the render tool: the canvas as an image, and an eye.
  const vw = 260 * u, vh = 170 * u, vx = cx[1] - vw / 2 - 40 * u, vy = cy - vh / 2;
  const ex = vx + vw + 70 * u, r = 46 * u;
  const s2 = `<g opacity="${level(1)}">${beach(vx, vy, vw, vh, u, "render")}
    <circle cx="${ex}" cy="${cy}" r="${r}" fill="${PANEL}" stroke="${PAPER}" stroke-opacity="0.35" stroke-width="${2 * u}"/>
    <path d="M ${ex - 28 * u} ${cy} Q ${ex} ${cy - 22 * u} ${ex + 28 * u} ${cy} Q ${ex} ${cy + 22 * u} ${ex - 28 * u} ${cy} Z"
      fill="none" stroke="${BRASS}" stroke-width="${3 * u}"/>
    <circle cx="${ex}" cy="${cy}" r="${8 * u}" fill="${BRASS}"/></g>`;
  // 3: History, one row per edit.
  const steps = String(props.steps).split(",").map((t) => t.trim()).filter(Boolean);
  const ux = cx[2] + 40 * u, rw = 300 * u, sh = 42 * u, top = cy - (steps.length * (sh + 8 * u)) / 2 + 6 * u;
  let rows = mono(ux - rw / 2, top - 16 * u, "HISTORY", 14 * u, BRASS, 0.9, "start");
  steps.forEach((name, i) => {
    const on = ease(marks[2] + i * 0.05, marks[2] + i * 0.05 + 0.04);
    const ry = top + i * (sh + 8 * u);
    rows += `<g opacity="${0.25 + 0.75 * on}"><rect x="${ux - rw / 2}" y="${ry}" width="${rw}" height="${sh}" rx="${6 * u}"
      fill="${TEAL}" fill-opacity="${0.2 + 0.5 * on}"/>
      ${sans(ux - rw / 2 + 16 * u, ry + sh / 2 + 7 * u, name, 20 * u, PAPER)}
      ${mono(ux + rw / 2 - 14 * u, ry + sh / 2 + 6 * u, "⌘Z", 15 * u, BRASS, 0.8, "end")}</g>`;
  });
  return { body: s1 + s2 + `<g opacity="${level(2)}">${rows}</g>`,
           labels: [["DOCTORED'S OWN TOOLS", "ON THE OPEN PHOTO"], ["IT CAN LOOK", "THE CANVAS AS AN IMAGE"],
                    ["EVERY EDIT", "ONE STEP IN HISTORY"]],
           at: [cx[0], (vx + ex + r) / 2, ux] };
}

export function render(frame, props, ctx) {
  const u = ctx.height / 1080;
  const T = ctx.durationInFrames;
  const W = props.width * u, pad = 30 * u, header = 58 * u, footer = 48 * u, body = 440 * u;
  const H = header + body + footer;
  const x0 = props.x * u, y0 = props.y * u;
  const marks = marksOf(props, [0.05, 0.35, 0.62]);
  const ease = (a, b, e = Easing.inOutSine) => interpolate(frame, [a * T, b * T], [0, 1],
    { easing: e, clamp: true });
  const lit = marks.map((m) => ease(m, m + 0.05));
  const level = (i) => DIM + (1 - DIM) * lit[i];
  const step = (W - 2 * pad) / 3;
  const cx = [0, 1, 2].map((i) => x0 + pad + (i + 0.5) * step);
  const cy = y0 + header + 170 * u;
  const stage = props.stage === "add" ? addStage : props.stage === "tools" ? toolsStage : connectStage;
  const drawn = stage(frame, props, u, cx, cy, level, lit, ease, marks);
  let labels = "";
  drawn.labels.forEach(([key, text], i) => {
    const ly = y0 + header + 380 * u;
    labels += mono(drawn.at[i], ly, key, 19 * u, BRASS, level(i))
      + mono(drawn.at[i], ly + 32 * u, text, 16 * u, PAPER, 0.85 * level(i));
  });
  const fadeIn = props.fade_in ? interpolate(frame, [0, 10], [0, 1], { clamp: true }) : 1;
  const fadeOut = props.fade_out ? interpolate(frame, [T - 9, T - 1], [1, 0], { clamp: true }) : 1;
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${W}" height="${H}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${W}" height="${H}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${x0 + pad}" y="${y0 + 38 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${drawn.body}${labels}
      <text x="${x0 + pad}" y="${y0 + H - 20 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
