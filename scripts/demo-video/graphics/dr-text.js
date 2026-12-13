// A Text tool diagram on dr-mask's card: a drawn misty valley with a title typed into its sky,
// in one of three stages.
//   type     — a drag draws a dashed box in the sky, "Into the mist" is typed into it and its
//              last word wraps to a second line; ⌘↩ commits, the box goes, and a text layer
//              joins the Layers list above Background.
//   describe — the layer's description (words, font, weight, size, colour, box) is listed on
//              the left, and its pixels are drawn from it on the right.
//   edit     — the description changes (one word's colour, then the size), and the picture is
//              drawn again from it: the word turns amber and the block grows from its corner.
export const meta = { name: "Doctored text", durationInFrames: 240 };

export const schema = {
  stage:    { type: "enum", default: "type", options: ["type", "describe", "edit"] },
  title:    { type: "string", default: "TEXT" },
  footer:   { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 175 },
  size:     { type: "number", default: 1000, min: 320, max: 1400 },
  // Clip fractions where the narration names each step (the builder's `mark_words`): type
  // takes three (the drag, the wrap, the commit), describe two (the list, the pixels), edit
  // three (the colour, the size, drawn again).
  marks:    { type: "string", default: "" },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", TEAL = "#1F8564";
// The story's amber for the recoloured word (#D9822B, the hex it types in the Color Picker).
const AMBER = "#D9822B";
const LINE1 = "Into the", LINE2 = "mist";

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.12}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function scene(x, y, w, h, id) {
  // A pale misty sky over two dark green ridges and a far grey valley.
  return `
    <defs><linearGradient id="dr-tx-sky-${id}" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#E9EAEC"/><stop offset="0.55" stop-color="#C9CDD1"/>
      <stop offset="1" stop-color="#9DA5A8"/></linearGradient></defs>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#dr-tx-sky-${id})"/>
    <path d="M ${x} ${y + 0.72 * h} C ${x + 0.25 * w} ${y + 0.68 * h} ${x + 0.4 * w} ${y + 0.7 * h} ${x + 0.55 * w} ${y + 0.66 * h}
             L ${x + w} ${y + 0.64 * h} L ${x + w} ${y + h} L ${x} ${y + h} Z" fill="#7F8C86"/>
    <path d="M ${x + 0.38 * w} ${y + h} C ${x + 0.48 * w} ${y + 0.7 * h} ${x + 0.52 * w} ${y + 0.5 * h} ${x + 0.6 * w} ${y + 0.44 * h}
             C ${x + 0.66 * w} ${y + 0.4 * h} ${x + 0.72 * w} ${y + 0.36 * h} ${x + w} ${y + 0.3 * h}
             L ${x + w} ${y + h} Z" fill="#3E6B2F"/>
    <path d="M ${x} ${y + 0.86 * h} C ${x + 0.2 * w} ${y + 0.8 * h} ${x + 0.42 * w} ${y + 0.84 * h} ${x + 0.6 * w} ${y + 0.78 * h}
             C ${x + 0.75 * w} ${y + 0.74 * h} ${x + 0.9 * w} ${y + 0.72 * h} ${x + w} ${y + 0.7 * h}
             L ${x + w} ${y + h} L ${x} ${y + h} Z" fill="#2B4A22"/>`;
}

function photo(gx, gy, w, h, id, body) {
  return `<defs><clipPath id="dr-tx-photo-${id}"><rect x="${gx}" y="${gy}" width="${w}" height="${h}"/></clipPath></defs>
    <g clip-path="url(#dr-tx-photo-${id})">${scene(gx, gy, w, h, id)}${body}</g>
    <rect x="${gx}" y="${gy}" width="${w}" height="${h}" fill="none" stroke="${PAPER}" stroke-opacity="0.3" stroke-width="1.5"/>`;
}

function title(x, y, size, first, second, secondFill = INK) {
  // The typed title: two lines of a bold sans, top-left at x, y (the block's corner).
  const lead = size * 1.25;
  const line = (ty, text, fill) => text ? `<text x="${x}" y="${ty}" font-family="'Source Sans 3'" font-weight="700"
      font-size="${size}" fill="${fill}">${escapeXml(text)}</text>` : "";
  return line(y + size * 0.95, first, INK) + line(y + size * 0.95 + lead, second, secondFill);
}

function typeStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const [mDrag, mWrap, mCommit] = marksOf(props, [0.06, 0.4, 0.62]);
  const pw = w * 0.7, ph = h, bx = gx + 0.08 * pw, by = gy + 0.1 * ph, size = 0.1 * pw;
  // The drag draws the box from its corner; the characters arrive from the drag's end to the
  // wrap, and "mist" is the second line.
  const dragEnd = mDrag + 0.08;
  const full = `${LINE1} ${LINE2}`;
  const typed = Math.floor(interpolate(frame, [(dragEnd + 0.02) * T, (mWrap + 0.06) * T], [0, full.length], { clamp: true }));
  const shown = full.slice(0, typed);
  const first = shown.slice(0, LINE1.length), second = shown.length > LINE1.length + 1 ? shown.slice(LINE1.length + 1) : "";
  const dragging = frame >= mDrag * T;
  const committed = frame >= (mCommit + 0.04) * T;
  const box = dragging && !committed;
  const grow = interpolate(frame, [mDrag * T, dragEnd * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const blink = Math.floor(frame / 12) % 2 === 0;
  // The caret sits after the last character typed (an estimate of the bold sans's advance).
  const advance = size * 0.5;
  const caretLine = second ? 1 : 0, caretChars = second ? second.length : first.length;
  const cx = bx + caretChars * advance + 4 * u, cy = by + caretLine * size * 1.25;
  // The box is about 1.25 times "Into the" (3.4 em wide), as the app's 600 px box is at 130 px,
  // so "mist" (1.9 em) plainly has no room after it; at 6 em the whole title fit on one line.
  const boxW = pw * 0.42, boxH = size * 2.6;
  // The dragged rect follows the pointer; the pointer's ring fades once the drag ends.
  const dragW = Math.max(boxW * grow, 2 * u), dragH = Math.max(boxH * grow, 2 * u);
  const handle = 1 - interpolate(frame, [dragEnd * T, (dragEnd + 0.04) * T], [0, 1], { clamp: true });
  const press = interpolate(frame, [mCommit * T, (mCommit + 0.03) * T, (mCommit + 0.07) * T], [0, 1, 0], { clamp: true });
  const keyOn = interpolate(frame, [(mCommit - 0.04) * T, mCommit * T], [0, 1], { clamp: true });
  const rowIn = interpolate(frame, [(mCommit + 0.06) * T, (mCommit + 0.16) * T], [0, 1], { easing: Easing.outCubic, clamp: true });
  const body = `${box ? `<rect x="${bx}" y="${by}" width="${dragW}" height="${dragH}" fill="none" stroke="${INK}"
        stroke-opacity="0.6" stroke-width="${1.5 * u}" stroke-dasharray="${6 * u} ${5 * u}"/>` : ""}
    ${title(bx, by, size, first, second)}
    ${box && blink && frame >= dragEnd * T ? `<rect x="${cx}" y="${cy + size * 0.12}" width="${2.5 * u}" height="${size * 1.0}" fill="${INK}"/>` : ""}
    ${dragging && handle > 0 ? `<circle cx="${bx + dragW}" cy="${by + dragH}" r="${12 * u}" fill="none" stroke="${TEAL}"
        stroke-width="${3 * u}" opacity="${handle}"/>` : ""}`;
  // The keycaps under the picture (spelled, not ⌘ and ↩, so no font needs those glyphs), and
  // the Layers list on the right.
  const ky = gy + ph - 66 * u, kh = 46 * u, dy = 4 * u * press;
  const key = (left, width, text) => `<rect x="${left}" y="${ky + dy}" width="${width}" height="${kh}" rx="${8 * u}"
      fill="${PAPER}" opacity="0.95"/>
    <text x="${left + width / 2}" y="${ky + 30 * u + dy}" text-anchor="middle" font-family="'Source Sans 3'"
      font-weight="700" font-size="${20 * u}" fill="${INK}">${text}</text>`;
  const kx = gx + pw - 196 * u;
  const keycap = `<g opacity="${keyOn * (committed ? 1 - rowIn * 0.6 : 1)}">
      ${key(kx, 70 * u, "CMD")}${key(kx + 80 * u, 100 * u, "RETURN")}</g>`;
  const lx = gx + pw + 24 * u, lw = w - pw - 24 * u, rowH = 46 * u;
  // A row's thumbnail: a T for the text layer, a little sky and ridge for Background.
  const thumb = (tx, ty, text) => text
    ? `<rect x="${tx}" y="${ty}" width="${28 * u}" height="${28 * u}" rx="${4 * u}" fill="${PAPER}" opacity="0.9"/>
       <text x="${tx + 14 * u}" y="${ty + 22 * u}" text-anchor="middle" font-family="'Source Sans 3'" font-weight="700"
         font-size="${20 * u}" fill="${INK}">T</text>`
    : `<rect x="${tx}" y="${ty}" width="${28 * u}" height="${28 * u}" rx="${4 * u}" fill="#C9CDD1"/>
       <path d="M ${tx} ${ty + 28 * u} L ${tx} ${ty + 20 * u} L ${tx + 16 * u} ${ty + 12 * u} L ${tx + 28 * u} ${ty + 9 * u}
         L ${tx + 28 * u} ${ty + 28 * u} Z" fill="#3E6B2F"/>`;
  const row = (ry, text, label, on, opacity) => `<g opacity="${opacity}">
      <rect x="${lx}" y="${ry}" width="${lw}" height="${rowH}" rx="${6 * u}" fill="${on ? TEAL : "#000"}" opacity="${on ? 0.8 : 0.3}"/>
      ${thumb(lx + 10 * u, ry + 9 * u, text)}
      <text x="${lx + 48 * u}" y="${ry + 30 * u}" font-family="'Source Sans 3'" font-weight="600" font-size="${19 * u}"
        fill="${PAPER}">${escapeXml(label)}</text></g>`;
  const top = gy + 40 * u;
  const layers = mono(lx, gy + 22 * u, "LAYERS", 14 * u, BRASS)
    + row(top + rowH * 1.2 * rowIn, false, "Background", !committed, 1)
    + (committed ? row(top - 10 * u * (1 - rowIn), true, `${LINE1} ${LINE2}`, true, rowIn) : "");
  return photo(gx, gy, pw, ph, "t", body) + keycap + layers
    + `<g opacity="${dragging ? 1 - interpolate(frame, [(dragEnd + 0.06) * T, (dragEnd + 0.12) * T], [0, 1], { clamp: true }) : 0}">
        ${mono(bx + 46 * u, by - 18 * u, "DRAG", 15 * u, TEAL)}</g>`;
}

function card(x, y, w, h, u, rows, shown, highlight) {
  // The description: one row per field, each fading in by `shown` (0…rows.length).
  let out = `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${12 * u}" fill="#000" opacity="0.35"/>
    ${mono(x + 20 * u, y + 34 * u, "DESCRIPTION", 15 * u, BRASS)}`;
  rows.forEach(([key, value, accent], i) => {
    const on = Math.min(1, Math.max(0, shown - i));
    const ry = y + 96 * u + i * 72 * u;
    const lit = highlight === i;
    out += `<g opacity="${on}">${lit ? `<rect x="${x + 10 * u}" y="${ry - 36 * u}" width="${w - 20 * u}" height="${52 * u}"
        rx="${6 * u}" fill="${BRASS}" opacity="0.18"/>` : ""}
      ${mono(x + 22 * u, ry, key, 17 * u, PAPER, 0.6)}
      ${mono(x + 140 * u, ry, value, 22 * u, accent || PAPER)}</g>`;
  });
  return out;
}

function describeStage(frame, props, ctx, u, gx, gy, w, h, edit) {
  const T = ctx.durationInFrames;
  const cw = w * 0.4, ch = h, px = gx + cw + 70 * u, pw = w - cw - 70 * u, ph = pw * 0.62, py = gy + (h - ph) / 2;
  const marks = edit ? marksOf(props, [0.14, 0.42, 0.7]) : marksOf(props, [0.08, 0.5]);
  const rows = [["TEXT", `${LINE1} ${LINE2}`], ["FONT", "Avenir Next"], ["WEIGHT", "Bold"],
    ["SIZE", "130 px"], ["COLOUR", "Black"], ["BOX", "600 px wide"]];
  let shown, draw, recolour = 0, grow = 0, highlight = -1, again = 0;
  if (edit) {
    draw = 1;
    recolour = interpolate(frame, [marks[0] * T, (marks[0] + 0.06) * T], [0, 1], { clamp: true });
    grow = interpolate(frame, [marks[1] * T, (marks[1] + 0.1) * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
    again = interpolate(frame, [marks[2] * T, (marks[2] + 0.06) * T], [0, 1], { clamp: true });
    // One word's colour is a run of its own, listed under the layer's colour.
    rows.push(["“MIST”", "Amber", AMBER]);
    shown = rows.length - 1 + recolour;
    if (grow > 0) rows[3] = ["SIZE", `${Math.round(130 + 20 * grow)} px`, BRASS];
    highlight = grow > 0 ? 3 : recolour > 0 ? 6 : -1;
  } else {
    shown = interpolate(frame, [marks[0] * T, (marks[0] + 0.3) * T], [0, rows.length], { clamp: true });
    draw = interpolate(frame, [marks[1] * T, (marks[1] + 0.12) * T], [0, 1], { easing: Easing.outCubic, clamp: true });
  }
  const size = 0.1 * pw * (1 + 0.15 * grow), tx = px + 0.08 * pw, ty = py + 0.1 * ph;
  // The pixels are drawn as a wipe from the left, the way a fresh render lands.
  const wipe = `<defs><clipPath id="dr-tx-wipe-${edit ? "e" : "d"}"><rect x="${px}" y="${py}" width="${pw * draw}" height="${ph}"/></clipPath></defs>`;
  const text = `${wipe}<g clip-path="url(#dr-tx-wipe-${edit ? "e" : "d"})">${title(tx, ty, size, LINE1, LINE2, recolour >= 1 ? AMBER : INK)}</g>`;
  const arrowOn = edit ? 1 : interpolate(frame, [(marks[1] - 0.06) * T, marks[1] * T], [0, 1], { clamp: true });
  const ay = gy + h / 2;
  return card(gx, gy, cw, ch, u, rows, shown, highlight)
    + `<g opacity="${arrowOn}"><path d="M ${gx + cw + 14 * u} ${ay} H ${px - 18 * u}" stroke="${PAPER}" stroke-width="${3 * u}"/>
        <path d="M ${px - 30 * u} ${ay - 10 * u} L ${px - 16 * u} ${ay} L ${px - 30 * u} ${ay + 10 * u}" fill="none"
          stroke="${PAPER}" stroke-width="${3 * u}" stroke-linecap="round"/></g>`
    + mono(px, py - 16 * u, "PIXELS", 15 * u, BRASS)
    + photo(px, py, pw, ph, edit ? "e" : "d", text)
    + (edit ? `<g opacity="${again}">${mono(px + pw, py + ph + 34 * u, "DRAWN AGAIN, SHARP", 15 * u, PAPER, 0.9, "end")}</g>` : "");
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
  const body = props.stage === "describe" ? describeStage(frame, props, ctx, u, gx, gy, w, h, false)
    : props.stage === "edit" ? describeStage(frame, props, ctx, u, gx, gy, w, h, true)
      : typeStage(frame, props, ctx, u, gx, gy, w, h);
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${body}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
