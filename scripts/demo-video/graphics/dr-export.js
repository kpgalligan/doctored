// An Export diagram on dr-raw's card, in one of three stages.
//   bytes — the picture is encoded (JPEG at its quality), the encoded bytes are decoded again
//           for the preview, and Export… writes those very bytes: the preview is the file, and
//           the document is never changed (ExportWorkspaceSheetController).
//   size  — what the file weighs: one bar per setting, each growing to its measured size, from
//           the full-size photo down to a long edge of 2048 px at quality 80. `rows` holds the
//           bars, `label|size text|bytes` separated by ";"; its default is fjord-cliff.jpg,
//           measured with MCP export_preview on the Release app (2026-12-06).
//   again — File ▸ Export Again (JPEG): the record of the last export (LastExport) holds its
//           format, its settings and its folder, and reopens the sheet with them.
// `marks` lists the clip fractions where each part starts (the story's `mark_words`, from the
// voice's timestamps); each stage has its own default.
export const meta = { name: "Doctored export", durationInFrames: 300 };

export const schema = {
  stage:    { type: "enum", default: "bytes", options: ["bytes", "size", "again"] },
  title:    { type: "string", default: "EXPORT" },
  footer:   { type: "string", default: "" },
  marks:    { type: "string", default: "" },
  rows:     { type: "string", default: "5000 PX  ·  QUALITY 90|3.6 MB|3586610;2048 PX  ·  QUALITY 90|1 MB|1038179;2048 PX  ·  QUALITY 80|708 KB|707949" },
  settings: { type: "string", default: "JPEG;QUALITY 80;LONG EDGE 2048 PX;OUTPUT SHARPENING;STRIP CAPTURE METADATA" },
  folder:   { type: "string", default: "Exports" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 175 },
  size:     { type: "number", default: 1000, min: 320, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", TEAL = "#1F8564";

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return fallback.map((value, i) => (i < parsed.length ? parsed[i] : value));
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.12}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function sans(x, y, text, size, fill, opacity = 1, anchor = "start", weight = 600) {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'Source Sans 3'" font-weight="${weight}"
    font-size="${size}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

// The video's photo, drawn: a blue sky with a cloud bank, grey ridges, the fjord running away
// to the right and the cliff in the near left.
function fjord(x, y, w, h, id, opacity = 1) {
  return `<g opacity="${opacity}">
    <defs>
      <linearGradient id="dr-ex-sky-${id}" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stop-color="#3C86D6"/><stop offset="1" stop-color="#9FC9EE"/></linearGradient>
      <clipPath id="dr-ex-clip-${id}"><rect x="${x}" y="${y}" width="${w}" height="${h}"/></clipPath>
    </defs>
    <g clip-path="url(#dr-ex-clip-${id})">
      <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#dr-ex-sky-${id})"/>
      <path d="M ${x} ${y + 0.16 * h} C ${x + 0.3 * w} ${y + 0.05 * h} ${x + 0.6 * w} ${y + 0.22 * h} ${x + w} ${y + 0.08 * h}
               L ${x + w} ${y + 0.2 * h} C ${x + 0.6 * w} ${y + 0.3 * h} ${x + 0.3 * w} ${y + 0.14 * h} ${x} ${y + 0.26 * h} Z"
            fill="#FFFFFF" opacity="0.7"/>
      <path d="M ${x} ${y + 0.34 * h} L ${x + 0.22 * w} ${y + 0.3 * h} L ${x + 0.45 * w} ${y + 0.34 * h} L ${x + 0.58 * w} ${y + 0.33 * h}
               L ${x + 0.58 * w} ${y + h} L ${x} ${y + h} Z" fill="#5E6F7A"/>
      <path d="M ${x + 0.6 * w} ${y + 0.33 * h} L ${x + 0.8 * w} ${y + 0.3 * h} L ${x + w} ${y + 0.32 * h} L ${x + w} ${y + 0.7 * h}
               C ${x + 0.85 * w} ${y + 0.6 * h} ${x + 0.7 * w} ${y + 0.45 * h} ${x + 0.6 * w} ${y + 0.36 * h} Z" fill="#4E606C"/>
      <path d="M ${x + 0.42 * w} ${y + 0.36 * h} C ${x + 0.5 * w} ${y + 0.4 * h} ${x + 0.58 * w} ${y + 0.36 * h} ${x + 0.6 * w} ${y + 0.36 * h}
               C ${x + 0.72 * w} ${y + 0.48 * h} ${x + 0.88 * w} ${y + 0.62 * h} ${x + w} ${y + 0.7 * h}
               L ${x + w} ${y + h} L ${x + 0.52 * w} ${y + h} Z" fill="#1F5FB4"/>
      <path d="M ${x} ${y + 0.6 * h} L ${x + 0.25 * w} ${y + 0.55 * h} L ${x + 0.5 * w} ${y + 0.66 * h} L ${x + 0.56 * w} ${y + h}
               L ${x} ${y + h} Z" fill="#B9B8B0"/>
      <path d="M ${x + 0.12 * w} ${y + 0.66 * h} L ${x + 0.42 * w} ${y + 0.7 * h}" stroke="#8D8A7E" stroke-width="${0.012 * w}"/>
    </g>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="none" stroke="${PAPER}" stroke-opacity="0.3" stroke-width="1.5"/>
  </g>`;
}

function arrow(x0, y, x1, u, share, label, below) {
  // A right-pointing arrow drawn to `share` of its length, with a label over it and one under.
  if (share <= 0) return "";
  const end = x0 + (x1 - x0) * share, s = 9 * u;
  return `<path d="M ${x0} ${y} H ${end}" stroke="${BRASS}" stroke-width="${3 * u}" stroke-linecap="round"/>
    ${share >= 0.98 ? `<path d="M ${end - s} ${y - s} L ${end + 2 * u} ${y} L ${end - s} ${y + s}" fill="none" stroke="${BRASS}"
      stroke-width="${3 * u}" stroke-linecap="round" stroke-linejoin="round"/>` : ""}
    ${mono((x0 + x1) / 2, y - 16 * u, label, 15 * u, BRASS, share, "middle")}
    ${below ? mono((x0 + x1) / 2, y + 30 * u, below, 13 * u, PAPER, 0.7 * share, "middle") : ""}`;
}

function bytesStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const [mEncode, mDecode, mWrite] = marksOf(props, [0.08, 0.38, 0.62]);
  const on = (at, span = 0.08) => interpolate(frame, [at * T, (at + span) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  const pic = on(0, 0.06), enc = on(mEncode, 0.1), stream = on(mEncode + 0.08, 0.16);
  const dec = on(mDecode, 0.1), prev = on(mDecode + 0.08, 0.08), write = on(mWrite, 0.1);
  const file = on(mWrite + 0.08, 0.08), same = on(mWrite + 0.22, 0.08);
  const tw = 0.24 * w, th = tw * 0.667, mid = gy + 0.3 * h, top = mid - th / 2;
  const fx = gx + 0.38 * w, fw = 0.24 * w, px = gx + w - tw;
  // The encoded bytes: rows of hex appearing as the encode runs, the size under them.
  const hex = ["FF D8 FF E0 00 10 4A 46", "49 46 00 01 01 00 00 48", "FF E1 00 22 45 78 69 66",
    "FF DB 00 43 00 05 03 04", "04 04 03 05 04 04 04 05", "FF C0 00 11 08 05 55 08"];
  const shown = Math.floor(hex.length * stream + 0.001);
  let rows = "";
  for (let i = 0; i < shown; i++) rows += mono(fx + 16 * u, top + 34 * u + i * 20 * u, hex[i], 13 * u, PAPER, 0.75);
  const bytes = `<g opacity="${enc}">
      <rect x="${fx}" y="${top}" width="${fw}" height="${th}" rx="${10 * u}" fill="#000000" opacity="0.45"/>
      <rect x="${fx}" y="${top}" width="${fw}" height="${th}" rx="${10 * u}" fill="none" stroke="${BRASS}"
            stroke-opacity="0.6" stroke-width="${1.5 * u}"/>
      ${rows}
      ${mono(fx + fw / 2, top + th + 34 * u, "THE ENCODED BYTES", 15 * u, BRASS, stream, "middle")}
    </g>`;
  // Export… writes the same bytes: a file under the bytes, joined by a down arrow.
  const fy = top + th + 92 * u, iw = 66 * u, ih = 84 * u, ix = fx + fw / 2 - iw / 2;
  const down = write > 0 ? `<path d="M ${fx + fw / 2} ${top + th + 46 * u} V ${top + th + 46 * u + (fy - top - th - 50 * u) * write}"
      stroke="${BRASS}" stroke-width="${3 * u}" stroke-linecap="round"/>` : "";
  const icon = `<g opacity="${file}">
      <path d="M ${ix} ${fy} H ${ix + iw - 18 * u} L ${ix + iw} ${fy + 18 * u} V ${fy + ih} H ${ix} Z" fill="${PAPER}"/>
      <path d="M ${ix + iw - 18 * u} ${fy} V ${fy + 18 * u} H ${ix + iw}" fill="none" stroke="${INK}" stroke-opacity="0.4"
            stroke-width="${1.5 * u}"/>
      ${mono(ix + iw / 2, fy + ih - 16 * u, "JPG", 15 * u, INK, 0.8, "middle")}
      ${sans(ix + iw + 18 * u, fy + 34 * u, "Export… writes these bytes", 22 * u, PAPER)}
      ${mono(ix + iw + 18 * u, fy + 62 * u, "fjord-cliff-export.jpeg", 14 * u, PAPER, 0.6)}
    </g>`;
  return `${fjord(gx, top, tw, th, "a", pic)}
    ${mono(gx + tw / 2, top + th + 34 * u, "THE PICTURE", 15 * u, PAPER, 0.8 * pic, "middle")}
    ${arrow(gx + tw + 14 * u, mid, fx - 14 * u, u, enc, "ENCODE", "JPEG")}
    ${bytes}
    ${arrow(fx + fw + 14 * u, mid, px - 14 * u, u, dec, "DECODE", "")}
    ${fjord(px, top, tw, th, "b", prev)}
    ${mono(px + tw / 2, top + th + 34 * u, "THE PREVIEW", 15 * u, PAPER, 0.8 * prev, "middle")}
    ${down}${icon}
    ${mono(gx, gy + h - 8 * u, "WHAT YOU SEE IS WHAT IS WRITTEN  ·  THE DOCUMENT NEVER CHANGES", 15 * u, BRASS, same)}`;
}

function sizeStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const rows = props.rows.split(";").map((r) => r.split("|")).filter((r) => r.length === 3);
  const marks = marksOf(props, rows.map((_, i) => 0.05 + i * 0.25));
  const most = Math.max(...rows.map((r) => Number(r[2]) || 1));
  // The bars share the card's height, centred in it.
  const barX = gx + 0.4 * w, barW = w - (barX - gx) - 170 * u;
  const rowH = Math.min(150 * u, (h - 110 * u) / rows.length);
  const top = gy + 60 * u + (h - 110 * u - rowH * rows.length) / 2;
  let out = mono(barX, top - 22 * u, "FILE SIZE", 16 * u, BRASS);
  rows.forEach(([label, text, bytes], i) => {
    const grow = interpolate(frame, [marks[i] * T, (marks[i] + 0.1) * T], [0, 1],
      { easing: Easing.outCubic, clamp: true });
    const show = interpolate(frame, [marks[i] * T, (marks[i] + 0.04) * T], [0, 1], { clamp: true });
    const y = top + i * rowH, bh = rowH * 0.46;
    const len = barW * (Number(bytes) || 0) / most * grow;
    const last = i === rows.length - 1;
    out += `<g opacity="${show}">
        ${mono(gx, y + bh * 0.64, label, 19 * u, PAPER, 0.85)}
        <rect x="${barX}" y="${y}" width="${barW}" height="${bh}" rx="${8 * u}" fill="#000000" opacity="0.3"/>
        <rect x="${barX}" y="${y}" width="${Math.max(len, 0.5)}" height="${bh}" rx="${8 * u}"
              fill="${last ? BRASS : TEAL}" opacity="${last ? 0.95 : 0.85}"/>
        ${sans(barX + len + 16 * u, y + bh * 0.72, text, 32 * u, PAPER, grow)}
      </g>`;
  });
  return out;
}

function againStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const [mMenu, mSettings, mFolder] = marksOf(props, [0.06, 0.32, 0.62]);
  const on = (at, span = 0.08) => interpolate(frame, [at * T, (at + span) * T], [0, 1],
    { easing: Easing.outCubic, clamp: true });
  // The File menu's item, highlighted.
  const menu = on(mMenu), mx = gx + 0.08 * w, mw = 0.84 * w, my = gy + 56 * u, rowH = 50 * u;
  const items = ["Export As", "Export Again (JPEG)", "Quick PNG Export"];
  let rows = "";
  items.forEach((title, i) => {
    const y = my + 16 * u + i * rowH, lit = i === 1;
    rows += `${lit ? `<rect x="${mx + 8 * u}" y="${y}" width="${mw - 16 * u}" height="${rowH - 6 * u}" rx="${7 * u}"
        fill="${TEAL}" opacity="0.9"/>` : ""}
      ${sans(mx + 28 * u, y + rowH * 0.62, title, 24 * u, PAPER, lit ? 1 : 0.55)}`;
  });
  const menuBox = `<g opacity="${menu}">
      <rect x="${mx}" y="${my}" width="${mw}" height="${rowH * 3 + 26 * u}" rx="${12 * u}" fill="#000000" opacity="0.4"/>
      ${mono(mx, my - 10 * u, "FILE", 14 * u, BRASS)}
      ${rows}
    </g>`;
  // What the record holds: the format and settings as chips, then the folder.
  const chips = props.settings.split(";").filter(Boolean);
  const sy = my + rowH * 3 + 110 * u;
  let cx = mx, line = 0, chipRow = "";
  chips.forEach((text, i) => {
    const show = on(mSettings + i * 0.04, 0.06);
    const width = text.length * 12.2 * u + 34 * u;
    if (cx + width > mx + mw) { cx = mx; line += 1; }
    const y = sy + line * 54 * u;
    chipRow += `<g opacity="${show}">
        <rect x="${cx}" y="${y}" width="${width}" height="${40 * u}" rx="${20 * u}" fill="${PAPER}" opacity="0.12"/>
        <rect x="${cx}" y="${y}" width="${width}" height="${40 * u}" rx="${20 * u}" fill="none" stroke="${BRASS}"
              stroke-opacity="0.7" stroke-width="${1.5 * u}"/>
        ${mono(cx + width / 2, y + 26 * u, text, 15 * u, PAPER, 0.95, "middle")}
      </g>`;
    cx += width + 12 * u;
  });
  // Export Again's save panel starts in the folder the last export was written into.
  const fy = sy + (line + 1) * 54 * u + 40 * u, folder = on(mFolder);
  const folderRow = `<g opacity="${folder}">
      <path d="M ${mx} ${fy} h ${22 * u} l ${6 * u} ${6 * u} h ${26 * u} v ${30 * u} h ${-54 * u} Z" fill="${BRASS}" opacity="0.9"/>
      ${sans(mx + 70 * u, fy + 26 * u, `The save panel starts in the same folder:  ${props.folder}`, 24 * u, PAPER)}
    </g>`;
  return `${menuBox}${mono(mx, sy - 16 * u, "REMEMBERED", 14 * u, BRASS, on(mSettings))}${chipRow}${folderRow}`;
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
  const stage = props.stage === "size" ? sizeStage : props.stage === "again" ? againStage : bytesStage;
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${stage(frame, props, ctx, u, gx, gy, w, h)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
