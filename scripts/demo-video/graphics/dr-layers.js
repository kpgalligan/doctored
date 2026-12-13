// A Layers panel diagram on the house card: a foggy poster (three circles and a title over a
// pitch) at the left, and the panel's rows for it at the right, top row first.
//   stack  — the layers arrive bottom-up, each with its row; Teal is clicked and a Shift-click
//            takes the three circles; a group row wraps them, and its chevron folds them away.
//   align  — with the three circle rows selected, Align Vertical Centers puts the circles on
//            one line, then Distribute Horizontal Spacing makes the gaps equal.
//   filter — the filter bar's two rows (the name field over the Kind and Label pop-ups); the
//            kind pop-up turns to Shape and the circles' rows are listed from inside the
//            folded group; "red" typed in the name field leaves one row; the count says how
//            many layers are listed and, on its second line, names the selected title the
//            filter hides ("editing MATCH DAY"); the poster never changes.
// `marks` (the builder's `mark_words`) gives the clip fractions where each step starts: stack
// three (the rows, the selection, the group), align two, filter three (kind, name, unchanged).
export const meta = { name: "Doctored Layers Panel", durationInFrames: 270 };

export const schema = {
  stage:    { type: "enum", default: "stack", options: ["stack", "align", "filter"] },
  title:    { type: "string", default: "THE LAYERS PANEL" },
  footer:   { type: "string", default: "" },
  marks:    { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 249 },
  size:     { type: "number", default: 1000, min: 480, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", ACCENT = "#4C8DF6";
const NAVY = "#1D3557";
// The story's poster, in its 3264 x 2448 pixels: each circle's colour and top-left corner
// before Align, the line Align Vertical Centers puts them on and where Distribute puts Yellow.
const POSTER = [3264, 2448], D = 440, ALIGNED_Y = 730, YELLOW_X = 1400;
const CIRCLES = [["Red", "#E63946", 420, 560], ["Yellow", "#F4C430", 1020, 900],
                 ["Teal", "#2A9D8F", 2380, 640]];

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${size}"
    letter-spacing="${size * 0.12}" fill="${fill}" opacity="${opacity}" text-anchor="${anchor}">${escapeXml(text)}</text>`;
}

function sans(x, y, text, size, fill, opacity = 1, weight = 600) {
  return `<text x="${x}" y="${y}" font-family="'Source Sans 3'" font-weight="${weight}" font-size="${size}"
    fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

const lerp = (a, b, t) => a + (b - a) * t;

// The poster: fog over a pitch, the goal, the title and the circles (`spots`: name -> [x, y]
// in poster pixels and an opacity).
function poster(px, py, pw, ph, u, spots, titleOpacity) {
  const s = pw / POSTER[0];
  const X = (v) => px + v * s, Y = (v) => py + v * s;
  let circles = "";
  CIRCLES.forEach(([name, colour]) => {
    const [x, y, a] = spots[name];
    if (a > 0) circles += `<circle cx="${X(x + D / 2)}" cy="${Y(y + D / 2)}" r="${D / 2 * s}" fill="${colour}" opacity="${a}"/>`;
  });
  return `<defs>
      <linearGradient id="dr-ly-fog" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stop-color="#DDE3EA"/><stop offset="0.58" stop-color="#C9CED0"/>
        <stop offset="0.62" stop-color="#B8A551"/><stop offset="1" stop-color="#9C8636"/>
      </linearGradient>
      <clipPath id="dr-ly-pic"><rect x="${px}" y="${py}" width="${pw}" height="${ph}" rx="${6 * u}"/></clipPath>
    </defs>
    <g clip-path="url(#dr-ly-pic)">
      <rect x="${px}" y="${py}" width="${pw}" height="${ph}" fill="url(#dr-ly-fog)"/>
      <rect x="${X(1360)}" y="${Y(1510)}" width="${550 * s}" height="${335 * s}" fill="none"
        stroke="#F4F4EE" stroke-width="${2 * u}" opacity="0.85"/>
      <text x="${X(1632)}" y="${Y(418)}" text-anchor="middle" font-family="'Source Sans 3'" font-weight="900"
        font-size="${235 * s}" fill="${NAVY}" opacity="${titleOpacity}">MATCH DAY</text>
      ${circles}
    </g>
    <rect x="${px}" y="${py}" width="${pw}" height="${ph}" rx="${6 * u}" fill="none" stroke="${PAPER}"
      stroke-opacity="0.25" stroke-width="${1.2 * u}"/>`;
}

// One panel row: `r` is {name, kind, thumb ("circle" | "text" | "group" | "photo"), colour,
// slot (row position, fractional while it moves), depth (indent, 0-1 while it changes),
// selected (0-1), opacity, chevron (null, or 0 open … 1 folded)}.
function row(qx, top, qw, rowH, u, r) {
  if (r.opacity <= 0.001) return "";
  const y = top + r.slot * rowH, mid = y + rowH / 2;
  const indent = r.depth * 0.07 * qw;
  const side = 0.58 * rowH, tx = qx + 0.17 * qw + indent, ty = mid - side / 2;
  let thumb = `<rect x="${tx}" y="${ty}" width="${side}" height="${side}" rx="${4 * u}" fill="#2A3530"
    stroke="${PAPER}" stroke-opacity="0.22" stroke-width="${u}"/>`;
  if (r.thumb === "circle") {
    thumb += `<circle cx="${tx + side / 2}" cy="${mid}" r="${side * 0.3}" fill="${r.colour}"/>`;
  } else if (r.thumb === "text") {
    thumb += `<text x="${tx + side / 2}" y="${mid + side * 0.2}" text-anchor="middle" font-family="'Source Sans 3'"
      font-weight="700" font-size="${side * 0.55}" fill="${PAPER}">T</text>`;
  } else if (r.thumb === "photo") {
    thumb += `<rect x="${tx + 2 * u}" y="${ty + 2 * u}" width="${side - 4 * u}" height="${(side - 4 * u) * 0.6}"
      fill="#CDD2D4"/><rect x="${tx + 2 * u}" y="${ty + 2 * u + (side - 4 * u) * 0.6}" width="${side - 4 * u}"
      height="${(side - 4 * u) * 0.4}" fill="#A8933E"/>`;
  } else if (r.thumb === "group") {
    const fw = side * 0.64, fh = side * 0.46, fx = tx + (side - fw) / 2, fy = mid - fh / 2 + side * 0.04;
    thumb += `<path d="M ${fx} ${fy} h ${fw * 0.38} l ${fw * 0.08} ${-fh * 0.18} h ${fw * 0.54} v ${fh * 1.18} h ${-fw} Z"
      fill="none" stroke="${PAPER}" stroke-width="${1.6 * u}" stroke-linejoin="round"/>`;
  }
  let chevron = "";
  if (r.chevron !== null && r.chevron !== undefined) {
    const cx = qx + 0.12 * qw + indent, angle = lerp(90, 0, r.chevron);
    chevron = `<path d="M ${-4 * u} ${-6 * u} L ${4 * u} 0 L ${-4 * u} ${6 * u}" fill="none" stroke="${PAPER}"
      stroke-width="${2 * u}" stroke-linecap="round" stroke-linejoin="round" opacity="0.8"
      transform="translate(${cx} ${mid}) rotate(${angle})"/>`;
  }
  const ex = qx + 0.055 * qw;
  const eye = `<ellipse cx="${ex}" cy="${mid}" rx="${9 * u}" ry="${5.5 * u}" fill="none" stroke="${PAPER}"
      stroke-width="${1.5 * u}" opacity="0.7"/><circle cx="${ex}" cy="${mid}" r="${2.6 * u}" fill="${PAPER}" opacity="0.7"/>`;
  const highlight = r.selected > 0 ? `<rect x="${qx + 4 * u}" y="${y + 3 * u}" width="${qw - 8 * u}" height="${rowH - 6 * u}"
      rx="${6 * u}" fill="${ACCENT}" fill-opacity="${0.22 * r.selected}" stroke="${ACCENT}"
      stroke-opacity="${0.9 * r.selected}" stroke-width="${1.5 * u}"/>` : "";
  const nx = tx + side + 14 * u;
  return `<g opacity="${r.opacity}">${highlight}${eye}${chevron}${thumb}
      ${sans(nx, mid - 2 * u, r.name, 0.3 * rowH, r.selected > 0.5 ? "#9CC0FF" : PAPER)}
      ${mono(nx, mid + 0.27 * rowH, r.kind, 0.17 * rowH, PAPER, 0.5)}</g>`;
}

function chip(x, y, w, h, u, text, lit) {
  return `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${5 * u}" fill="${lit > 0 ? ACCENT : "#26302C"}"
      fill-opacity="${lit > 0 ? 0.25 + 0.35 * lit : 1}" stroke="${lit > 0 ? ACCENT : PAPER}"
      stroke-opacity="${lit > 0 ? 0.9 : 0.25}" stroke-width="${1.2 * u}"/>
    ${mono(x + w / 2, y + h * 0.64, text, h * 0.34, PAPER, lit > 0 ? 1 : 0.8, "middle")}`;
}

const ROW = {
  title:  { name: "MATCH DAY", kind: "text", thumb: "text" },
  Teal:   { name: "Teal", kind: "shape", thumb: "circle", colour: "#2A9D8F" },
  Yellow: { name: "Yellow", kind: "shape", thumb: "circle", colour: "#F4C430" },
  Red:    { name: "Red", kind: "shape", thumb: "circle", colour: "#E63946" },
  back:   { name: "Background", kind: "3264 × 2448", thumb: "photo" },
  group:  { name: "Group 1", kind: "group · 3 items", thumb: "group" },
};
const mk = (base, over) => Object.assign({ depth: 0, selected: 0, opacity: 1, chevron: null }, base, over);

// Each stage: the circles' spots, the title's opacity, the rows, the panel header and count,
// and anything drawn over the poster.
function stackStage(T, ease) {
  return (props) => {
    const [mRows, mSelect, mGroup] = marksOf(props, [0.06, 0.4, 0.66]);
    const reveal = (i) => ease(mRows + i * 0.05, mRows + i * 0.05 + 0.05);
    const teal = ease(mSelect, mSelect + 0.03), rest = ease(mSelect + 0.08, mSelect + 0.11);
    const g = ease(mGroup, mGroup + 0.06), fold = ease(mGroup + 0.14, mGroup + 0.22);
    const spots = {};
    CIRCLES.forEach(([name, , x, y], i) => { spots[name] = [x, y, reveal(i + 1)]; });
    const circleSlot = (base) => lerp(base + g, 1, fold);
    const rows = [
      mk(ROW.back, { slot: 4 + g - 3 * fold, opacity: reveal(0) }),
      mk(ROW.Red, { slot: circleSlot(3), depth: g, selected: rest * (1 - g), opacity: reveal(1) * (1 - fold) }),
      mk(ROW.Yellow, { slot: circleSlot(2), depth: g, selected: rest * (1 - g), opacity: reveal(2) * (1 - fold) }),
      mk(ROW.Teal, { slot: circleSlot(1), depth: g, selected: teal * (1 - g), opacity: reveal(3) * (1 - fold) }),
      mk(ROW.group, { slot: 1, selected: g, opacity: g, chevron: fold }),
      mk(ROW.title, { slot: 0, opacity: reveal(4) }),
    ];
    return { spots, title: reveal(4), rows, count: "5 layers", header: "tabs" };
  };
}

function alignStage(T, ease) {
  return (props) => {
    const [mAlign, mSpace] = marksOf(props, [0.3, 0.62]);
    const a = ease(mAlign, mAlign + 0.08), d = ease(mSpace, mSpace + 0.08);
    const spots = {};
    CIRCLES.forEach(([name, , x, y]) => {
      spots[name] = [name === "Yellow" ? lerp(x, YELLOW_X, d) : x, lerp(y, ALIGNED_Y, a), 1];
    });
    const rows = [
      mk(ROW.title, { slot: 0 }), mk(ROW.Teal, { slot: 1, selected: 1 }),
      mk(ROW.Yellow, { slot: 2, selected: 1 }), mk(ROW.Red, { slot: 3, selected: 1 }),
      mk(ROW.back, { slot: 4 }),
    ];
    const guide = ease(mAlign, mAlign + 0.03) * (1 - ease(mAlign + 0.22, mAlign + 0.27));
    const gaps = ease(mSpace + 0.08, mSpace + 0.12);
    return { spots, title: 1, rows, count: "5 layers", header: "move",
             lit: [ease(mAlign - 0.02, mAlign), ease(mSpace - 0.02, mSpace)], guide, gaps };
  };
}

function filterStage(T, ease, frame) {
  return (props) => {
    const [mKind, mName, mSame] = marksOf(props, [0.2, 0.45, 0.7]);
    const k = ease(mKind, mKind + 0.05), n = ease(mName + 0.09, mName + 0.13);
    const typed = Math.floor(interpolate(frame, [mName * T, (mName + 0.08) * T], [0, 3], { clamp: true }));
    const spots = {};
    CIRCLES.forEach(([name, , x]) => { spots[name] = [name === "Yellow" ? YELLOW_X : x, ALIGNED_Y, 1]; });
    // The title is the selected (active) layer, as in the app beats: once a filter hides its
    // row, the count's second line names it.
    const rows = [
      mk(ROW.title, { slot: 0, opacity: 1 - k, selected: 1 }),
      mk(ROW.group, { slot: 1, opacity: 1 - k, chevron: 1 }),
      mk(ROW.back, { slot: 2, opacity: 1 - k }),
      mk(ROW.Teal, { slot: 0, depth: 1, opacity: k * (1 - n) }),
      mk(ROW.Yellow, { slot: 1, depth: 1, opacity: k * (1 - n) }),
      mk(ROW.Red, { slot: lerp(2, 0, n), depth: 1, opacity: k }),
    ];
    const count = n > 0.5 ? "Filtered 1 of 5\nediting MATCH DAY"
      : k > 0.5 ? "Filtered 3 of 5\nediting MATCH DAY" : "5 layers";
    return { spots, title: 1, rows, count, header: "filter", kind: k > 0.5 ? "Shape" : "All Kinds",
             kindLit: ease(mKind - 0.02, mKind) * (1 - ease(mKind + 0.12, mKind + 0.16)),
             query: "red".slice(0, typed), same: ease(mSame, mSame + 0.05) };
  };
}

export function render(frame, props, ctx) {
  const u = ctx.height / 1080, T = ctx.durationInFrames;
  const ease = (a, b) => interpolate(frame, [a * T, b * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const size = props.size * u, pad = 26 * u, header = 54 * u, footer = 44 * u;
  const x0 = props.x * u, y0 = props.y * u;
  const w = size, h = size * 0.62;
  const boxW = w + pad * 2, boxH = header + h + footer + pad * 0.5;
  const gx = x0 + pad, gy = y0 + header;
  const stage = props.stage === "align" ? alignStage(T, ease)
    : props.stage === "filter" ? filterStage(T, ease, frame) : stackStage(T, ease);
  const st = stage(props);

  const pw = 0.58 * w, ph = pw * 0.75, px = gx, py = gy + (h - ph) / 2;
  const s = pw / POSTER[0];
  const qx = gx + pw + 0.04 * w, qw = w - pw - 0.04 * w;
  // The filter bar is two rows (the name field, then the two pop-ups), so its rows start lower.
  const barH = 0.09 * h, rowH = 0.13 * h, barGap = 8 * u, bars = st.header === "filter" ? 2 : 1;
  const top = gy + 0.02 * h + bars * barH + (bars - 1) * barGap + 0.03 * h;
  // The count is one line, or two while a filter hides the selected layer's row.
  const countLines = String(st.count).split("\n");
  const rowsEnd = gy + h - (countLines.length > 1 ? 56 : 34) * u;

  let bar = "";
  if (st.header === "tabs") {
    bar = `${sans(qx + 8 * u, gy + 0.02 * h + barH * 0.68, "Layers", barH * 0.5, PAPER)}
      <rect x="${qx + 8 * u}" y="${gy + 0.02 * h + barH - 3 * u}" width="${barH * 1.45}" height="${2.5 * u}" fill="${ACCENT}"/>`;
  } else if (st.header === "move") {
    const cw = (qw - 12 * u) / 2;
    bar = chip(qx, gy + 0.02 * h, cw, barH, u, "ALIGN", st.lit[0])
      + chip(qx + cw + 12 * u, gy + 0.02 * h, cw, barH, u, "DISTRIBUTE", st.lit[1]);
  } else {
    const fy = gy + 0.02 * h, py2 = fy + barH + barGap, cw = (qw - barGap) / 2;
    const text = st.query || "Filter by name";
    bar = `<rect x="${qx}" y="${fy}" width="${qw}" height="${barH}" rx="${barH / 2}" fill="#26302C"
        stroke="${PAPER}" stroke-opacity="${st.query ? 0.6 : 0.25}" stroke-width="${1.2 * u}"/>
      ${sans(qx + barH * 0.5, fy + barH * 0.68, text, barH * 0.48, PAPER, st.query ? 1 : 0.45, 500)}
      ${chip(qx, py2, cw, barH, u, st.kind, st.kindLit)}
      ${chip(qx + cw + barGap, py2, cw, barH, u, "All Labels", 0)}`;
  }
  let rows = "";
  st.rows.forEach((r) => { rows += row(qx, top, qw, rowH, u, r); });
  let count = "";
  countLines.forEach((line, i) => {
    const y = gy + h - (14 + 22 * (countLines.length - 1 - i)) * u;
    count += mono(qx + qw - 6 * u, y, line, 15 * u, PAPER, 0.6, "end");
  });
  const panel = `<rect x="${qx - 6 * u}" y="${gy}" width="${qw + 12 * u}" height="${h}" rx="${10 * u}" fill="#18221E"/>
    ${bar}
    <g clip-path="url(#dr-ly-rows)">${rows}</g>
    ${count}`;

  let over = "";
  const cy = py + (ALIGNED_Y + D / 2) * s;
  if (st.guide > 0) {
    over += `<line x1="${px + 8 * u}" y1="${cy}" x2="${px + pw - 8 * u}" y2="${cy}" stroke="${ACCENT}"
      stroke-width="${2 * u}" stroke-dasharray="${8 * u} ${6 * u}" opacity="${st.guide}"/>`;
  }
  if (st.gaps > 0) {
    const by = py + (ALIGNED_Y + D + 70) * s;
    [[420 + D, YELLOW_X], [YELLOW_X + D, 2380]].forEach(([a, b]) => {
      const xa = px + a * s, xb = px + b * s;
      over += `<g opacity="${st.gaps}" stroke="${ACCENT}" stroke-width="${2 * u}">
        <line x1="${xa}" y1="${by}" x2="${xb}" y2="${by}"/>
        <line x1="${xa}" y1="${by - 7 * u}" x2="${xa}" y2="${by + 7 * u}"/>
        <line x1="${xb}" y1="${by - 7 * u}" x2="${xb}" y2="${by + 7 * u}"/></g>
        ${mono((xa + xb) / 2, by - 10 * u, "=", 30 * u, ACCENT, st.gaps, "middle")}`;
    });
  }
  if (st.same > 0) {
    over += `<rect x="${px}" y="${py}" width="${pw}" height="${ph}" rx="${6 * u}" fill="none" stroke="${BRASS}"
        stroke-width="${2.5 * u}" opacity="${st.same}"/>
      ${mono(px + 16 * u, py + ph - 18 * u, "DOCUMENT UNCHANGED", 17 * u, BRASS, st.same)}`;
  }

  const fadeIn = props.fade_in ? interpolate(frame, [0, 10], [0, 1], { clamp: true }) : 1;
  const fadeOut = props.fade_out
    ? interpolate(frame, [ctx.durationInFrames - 9, ctx.durationInFrames - 1], [1, 0], { clamp: true })
    : 1;
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <defs><clipPath id="dr-ly-rows"><rect x="${qx - 6 * u}" y="${top}" width="${qw + 12 * u}"
        height="${rowsEnd - top}"/></clipPath></defs>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${poster(px, py, pw, ph, u, st.spots, st.title)}
      ${over}
      ${panel}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
