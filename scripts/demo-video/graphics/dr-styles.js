// A layer-style diagram on the house card: a white word on a gold sky (the video's title over
// its sunset), with the effects the Layer Style sheet adds drawn from the word's own shape, in
// one of three stages.
//   effects — Drop Shadow, then Bevel & Emboss: each one ticks in a checklist like the sheet's
//             as the narration names it, and appears on the word (the shadow slides out to its
//             distance and softens; the bevel lights the edges facing the upper left and shades
//             the others, the sheet's default 120° light).
//   fill    — a Fill Opacity slider runs from 100 % to 0 %: the word's own pixels fade while its
//             shadow and bevel stay, the rule the sheet's hint states.
//   live    — nothing is baked in: the word slides across and its effects move with it; then a
//             row of style swatches (the Styles panel) appears, one is clicked, and the word
//             takes that style.
// The shadow is the word's shape offset and blurred; the bevel is the word less copies of it
// shifted toward and away from the light, softened and clipped to the word, so both follow the
// glyphs exactly.
export const meta = { name: "Doctored layer styles", durationInFrames: 270 };

export const schema = {
  stage:    { type: "enum", default: "effects", options: ["effects", "fill", "live"] },
  title:    { type: "string", default: "LAYER STYLE" },
  footer:   { type: "string", default: "" },
  word:     { type: "string", default: "PIER" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 175 },
  size:     { type: "number", default: 1000, min: 320, max: 1400 },
  // Clip fractions where the narration names each step (the builder's `mark_words`): two per
  // stage (effects: the shadow, the bevel; fill: the slider, the effects that stay; live: the
  // move, the Styles panel).
  marks:    { type: "string", default: "" },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", GREEN = "#1F8564";
const SKY_TOP = "#C9A97E", SKY_LOW = "#F3D9A4";

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function sans(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'Source Sans 3'" font-weight="600"
    font-size="${size}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function sky(x, y, w, h, id, u, body) {
  // The panel and what is drawn on it, clipped to it, so a wide word never spills onto the card.
  return `<defs><linearGradient id="dr-st-sky-${id}" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="${SKY_TOP}"/><stop offset="1" stop-color="${SKY_LOW}"/></linearGradient>
      <clipPath id="dr-st-panel-${id}"><rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${10 * u}"/></clipPath></defs>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${10 * u}" fill="url(#dr-st-sky-${id})"/>
    <g clip-path="url(#dr-st-panel-${id})">${body}</g>`;
}

// The word at (cx, baseline) with its effects. `look`:
//   fill     0…1, the word's own pixels (Fill Opacity)
//   shadow   0…1, the drop shadow's share of its full distance, softness and opacity
//   bevel    0…1, the bevel's strength
//   colour   the word's fill colour; `gloss` 0…1 lays a glossy blue style over it (a preset)
function word(text, cx, base, fontSize, look, id, u) {
  const font = `font-family="'Darker Grotesque'" font-weight="900" font-size="${fontSize}"
    text-anchor="middle" letter-spacing="${fontSize * 0.02}"`;
  const glyphs = (attrs) => `<text x="${cx}" y="${base}" ${font} ${attrs}>${escapeXml(text)}</text>`;
  const s = look.shadow || 0, b = look.bevel || 0, g = look.gloss || 0;
  // The sheet's default light: 120°, so the shadow falls down and to the right.
  const dist = 0.075 * fontSize * s, dx = dist * 0.5, dy = dist * 0.866;
  const soft = Math.max(0.01, 0.035 * fontSize * s), k = 0.022 * fontSize;
  // A warm off-white, so the bevel's highlight reads on the letters as well as its shade.
  const fill = look.colour || "#EFE6D6";
  // The bevel's bands are filled areas, never strokes: Darker Grotesque's glyphs are overlapping
  // contours, and a stroked outline drew their seams across the letters (the I's crossbar, a
  // line down the P's stem in take 1's stills). A band is the word less a copy of it shifted
  // 2k away from the light (the highlight) or toward it (the shade), a mask in the word's area.
  const area = `maskUnits="userSpaceOnUse" x="${cx - 3 * fontSize}" y="${base - 1.6 * fontSize}"
    width="${6 * fontSize}" height="${2.4 * fontSize}"`;
  const band = (name, shift) => `<mask id="dr-st-${name}-${id}" ${area}>${glyphs('fill="#FFFFFF"')}
      ${glyphs(`fill="#000000" transform="translate(${shift} ${shift})"`)}</mask>`;
  const paint = (name, colour, opacity) => `<g opacity="${opacity}" mask="url(#dr-st-${name}-${id})">
      <rect x="${cx - 3 * fontSize}" y="${base - 1.6 * fontSize}" width="${6 * fontSize}"
        height="${2.4 * fontSize}" fill="${colour}"/></g>`;
  return `<defs>
      <filter id="dr-st-blur-${id}" x="-20%" y="-40%" width="140%" height="180%">
        <feGaussianBlur stdDeviation="${soft}"/></filter>
      <filter id="dr-st-edge-${id}" x="-10%" y="-20%" width="120%" height="140%">
        <feGaussianBlur stdDeviation="${0.35 * k}"/></filter>
      <clipPath id="dr-st-clip-${id}">${glyphs("")}</clipPath>
      ${band("hi", 2 * k)}${band("lo", -2 * k)}
      <linearGradient id="dr-st-gloss-${id}" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stop-color="#9CC7FF"/><stop offset="0.5" stop-color="#3B7DDD"/>
        <stop offset="1" stop-color="#1F4E9E"/></linearGradient>
    </defs>
    <g filter="url(#dr-st-blur-${id})" opacity="${0.6 * s}">
      ${glyphs(`fill="#2A1A08" transform="translate(${dx} ${dy})"`)}</g>
    ${glyphs(`fill="${fill}" opacity="${look.fill ?? 1}"`)}
    <g opacity="${g}">${glyphs(`fill="url(#dr-st-gloss-${id})"`)}</g>
    <g clip-path="url(#dr-st-clip-${id})" filter="url(#dr-st-edge-${id})">
      ${paint("hi", "#FFFFFF", 0.9 * b)}${paint("lo", "#3B2408", 0.75 * b)}
    </g>`;
}

function checkRow(x, y, title, on, u, lit) {
  // One row of the sheet's checklist: a checkbox and the effect's name, highlighted when lit.
  const box = 20 * u;
  return `${lit > 0 ? `<rect x="${x - 10 * u}" y="${y - 24 * u}" width="${300 * u}" height="${36 * u}"
      rx="${6 * u}" fill="${GREEN}" opacity="${0.55 * lit}"/>` : ""}
    <rect x="${x}" y="${y - 17 * u}" width="${box}" height="${box}" rx="${4 * u}" fill="none"
      stroke="${PAPER}" stroke-opacity="0.7" stroke-width="${1.6 * u}"/>
    <path d="M ${x + 4 * u} ${y - 7 * u} l ${5 * u} ${6 * u} l ${8 * u} ${-12 * u}" fill="none"
      stroke="${BRASS}" stroke-width="${3 * u}" stroke-linecap="round" stroke-linejoin="round"
      opacity="${on}"/>
    ${sans(x + 34 * u, y, title, 24 * u, PAPER, 0.55 + 0.45 * Math.max(on, lit))}`;
}

function effectsStage(frame, ctx, u, gx, gy, w, h, props) {
  const T = ctx.durationInFrames;
  const [mShadow, mBevel] = marksOf(props, [0.2, 0.55]);
  const ramp = (a, len) => interpolate(frame, [a * T, (a + len) * T], [0, 1],
    { easing: Easing.inOutCubic, clamp: true });
  const shadow = ramp(mShadow, 0.16), bevel = ramp(mBevel, 0.14);
  const pw = 0.6 * w;
  const lx = gx + pw + 48 * u, top = gy + 70 * u, rowH = 46 * u;
  const rows = [["Blending Options", null], ["Bevel & Emboss", bevel], ["Stroke", 0],
    ["Inner Shadow", 0], ["Outer Glow", 0], ["Drop Shadow", shadow]];
  const lit = (v) => (v > 0 && v < 1 ? 1 : v >= 1 ? 0.35 : 0);
  return `${sky(gx, gy, pw, h, "fx", u,
      word(props.word, gx + pw / 2, gy + 0.64 * h, 0.4 * h, { shadow, bevel }, "fx", u))}
    ${mono(lx - 10 * u, top - 30 * u, "EFFECTS", 16 * u, BRASS)}
    ${rows.map(([name, on], i) => on === null
      ? sans(lx + 34 * u, top + 10 * u + i * rowH, name, 24 * u, PAPER, 0.55)
      : checkRow(lx, top + 10 * u + i * rowH, name, on, u, lit(on))).join("")}`;
}

function fillStage(frame, ctx, u, gx, gy, w, h, props) {
  const T = ctx.durationInFrames;
  const [mSlide, mStay] = marksOf(props, [0.18, 0.55]);
  const slide = interpolate(frame, [mSlide * T, Math.min(0.9, mSlide + 0.3) * T], [0, 1],
    { easing: Easing.inOutCubic, clamp: true });
  const stay = interpolate(frame, [mStay * T, (mStay + 0.08) * T], [0, 1], { clamp: true });
  const pw = 0.6 * w;
  const lx = gx + pw + 48 * u, lw = w - pw - 60 * u, sy = gy + 0.34 * h;
  const knob = lx + lw * (1 - slide);
  const value = Math.round(100 * (1 - slide));
  return `${sky(gx, gy, pw, h, "fill", u,
      word(props.word, gx + pw / 2, gy + 0.64 * h, 0.4 * h, { fill: 1 - slide, shadow: 1, bevel: 1 }, "fill", u))}
    ${mono(lx, sy - 44 * u, "FILL OPACITY", 16 * u, BRASS)}
    <rect x="${lx}" y="${sy - 3 * u}" width="${lw}" height="${6 * u}" rx="${3 * u}" fill="${PAPER}" opacity="0.25"/>
    <rect x="${lx}" y="${sy - 3 * u}" width="${Math.max(0, knob - lx)}" height="${6 * u}" rx="${3 * u}"
      fill="${BRASS}" opacity="0.8"/>
    <circle cx="${knob}" cy="${sy}" r="${13 * u}" fill="${PAPER}"/>
    ${mono(lx + lw, sy + 48 * u, `${value} %`, 20 * u, PAPER, 0.9, "end")}
    <g opacity="${stay}">
      ${mono(lx, sy + 130 * u, "THE LETTERS FADE", 16 * u, PAPER, 0.75)}
      <rect x="${lx - 12 * u}" y="${sy + 156 * u}" width="${lw + 24 * u}" height="${56 * u}" rx="${10 * u}"
        fill="${GREEN}" opacity="0.6"/>
      ${sans(lx + 10 * u, sy + 194 * u, "Shadow and bevel stay", 26 * u, PAPER)}
    </g>`;
}

function liveStage(frame, ctx, u, gx, gy, w, h, props) {
  const T = ctx.durationInFrames;
  const [mMove, mPanel] = marksOf(props, [0.12, 0.5]);
  const move = interpolate(frame, [mMove * T, (mMove + 0.22) * T], [0, 1],
    { easing: Easing.inOutCubic, clamp: true });
  const panel = interpolate(frame, [mPanel * T, (mPanel + 0.06) * T], [0, 1], { clamp: true });
  const click = Math.min(0.92, mPanel + 0.16);
  const pick = interpolate(frame, [click * T, (click + 0.06) * T], [0, 1], { clamp: true });
  const pw = 0.66 * w, fontSize = 0.3 * h;
  const cx = gx + pw * (0.33 + 0.34 * move), base = gy + (0.42 + 0.22 * move) * h;
  // The word's start, as a faint print, once it has left (filled: an outline would show the
  // glyphs' overlapping contours, as the bevel's note in word() says).
  const ghost = move > 0.05 ? `<text x="${gx + 0.33 * pw}" y="${gy + 0.42 * h}" font-family="'Darker Grotesque'"
      font-weight="900" font-size="${fontSize}" text-anchor="middle" fill="${INK}"
      fill-opacity="${0.12 * Math.min(1, move * 3)}"
      letter-spacing="${fontSize * 0.02}">${escapeXml(props.word)}</text>` : "";
  // The Styles panel: six swatches, each a rounded square in one of the built-in looks.
  const sx = gx + pw + 40 * u, sw = 64 * u, gap = 14 * u, sy = gy + 86 * u;
  const looks = [["#FFFFFF", 0.0], ["#EDE6DA", 0.0], ["#57D9A3", 0.0], ["#E9A15B", 0.0],
    ["#3B7DDD", 1.0], ["#D8D8D8", 0.0]];
  const swatches = looks.map(([colour], i) => {
    const col = i % 2, row = Math.floor(i / 2);
    const x = sx + col * (sw + gap), y = sy + row * (sw + gap);
    const chosen = i === 4;
    return `<rect x="${x}" y="${y}" width="${sw}" height="${sw}" rx="${8 * u}" fill="#2B302C"
        stroke="${PAPER}" stroke-opacity="0.25" stroke-width="${1.2 * u}"/>
      <rect x="${x + 12 * u}" y="${y + 12 * u}" width="${sw - 24 * u}" height="${sw - 24 * u}" rx="${6 * u}"
        fill="${colour}" opacity="0.92"/>
      ${chosen ? `<rect x="${x - 4 * u}" y="${y - 4 * u}" width="${sw + 8 * u}" height="${sw + 8 * u}"
        rx="${11 * u}" fill="none" stroke="${BRASS}" stroke-width="${3 * u}" opacity="${pick}"/>` : ""}`;
  }).join("");
  return `${sky(gx, gy, pw, h, "live", u,
      ghost + word(props.word, cx, base, fontSize, { shadow: 1, bevel: 1, gloss: pick }, "live", u))}
    ${mono(gx + 16 * u, gy + h - 18 * u, "NOTHING BAKED IN", 15 * u, INK, 0.7 * Math.min(1, move * 2))}
    <g opacity="${panel}">
      ${mono(sx, sy - 30 * u, "STYLES", 16 * u, BRASS)}
      ${swatches}
      ${mono(sx, sy + 3 * (sw + gap) + 34 * u, "ONE CLICK", 15 * u, PAPER, 0.75)}
    </g>`;
}

export function render(frame, props, ctx) {
  const u = ctx.height / 1080;
  const size = props.size * u, pad = 26 * u, header = 54 * u, footer = 44 * u;
  const x0 = props.x * u, y0 = props.y * u;
  const w = size, h = size * 0.62;
  const boxW = w + pad * 2, boxH = header + h + footer + pad * 0.5;
  const gx = x0 + pad, gy = y0 + header;
  const fadeIn = props.fade_in ? interpolate(frame, [0, 10], [0, 1], { clamp: true }) : 1;
  const fadeOut = props.fade_out
    ? interpolate(frame, [ctx.durationInFrames - 9, ctx.durationInFrames - 1], [1, 0], { clamp: true })
    : 1;
  const stage = props.stage === "fill" ? fillStage : props.stage === "live" ? liveStage : effectsStage;
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${stage(frame, ctx, u, gx, gy, w, h, props)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
