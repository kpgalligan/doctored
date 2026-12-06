// A Sky Replacement diagram on dr-genfill's card: a drawn valley under a flat white sky, in one
// of three stages.
//   find  — a scan crosses the picture and tints the sky it finds, then the picture turns into
//           the mask itself: the sky white, the land black. Edit > Sky Replacement's sky model.
//   place — the library's skies in a column beside the picture; one is chosen, fades into the
//           sky, slides sideways as the preview is dragged, and the land takes on its colour.
//   group — the replaced picture beside the Layers panel: the Sky Replacement Group's rows come
//           in one by one above the untouched photo, and the group's eye hides and shows it.
export const meta = { name: "Doctored sky replacement", durationInFrames: 240 };

export const schema = {
  stage:    { type: "enum", default: "find", options: ["find", "place", "group"] },
  title:    { type: "string", default: "SKY REPLACEMENT" },
  footer:   { type: "string", default: "" },
  x:        { type: "number", default: 560 },
  y:        { type: "number", default: 150 },
  size:     { type: "number", default: 800, min: 320, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", TEAL = "#1F8564";
// The land's three tones and the road, as photographed and as the mask draws them.
const LAND = ["#93A58E", "#5F8F3E", "#3E4A3A", "#C9CCC6"];
const MASK_LAND = ["#000", "#000", "#000", "#000"];
// The library's skies: top and horizon colours, and the clouds' colour.
const SKIES = [
  { name: "Blue", top: "#2F5FA8", low: "#9CC2E8", cloud: "#FFFFFF" },
  { name: "Sunset", top: "#3B3F7A", low: "#F29A5B", cloud: "#F7C9A4" },
  { name: "Night", top: "#0B1230", low: "#2B3D6B", cloud: "#5C6A90" },
];
// Clouds as [x, y, r] shares of the picture, drawn three circles to a cloud.
const CLOUDS = [[0.14, 0.12, 0.05], [0.47, 0.2, 0.06], [0.8, 0.09, 0.07], [1.12, 0.17, 0.05]];

function skyFill(x, y, w, h, sky, id, shift = 0) {
  // The new sky: a vertical gradient and its clouds, moved sideways by `shift` (a share of w).
  let puffs = "";
  for (const [cx, cy, r] of CLOUDS) {
    const px = x + ((cx + shift) % 1.3) * w, py = y + cy * h, pr = r * w;
    puffs += `<g fill="${sky.cloud}" opacity="0.92">
      <circle cx="${px}" cy="${py}" r="${pr}"/><circle cx="${px + pr * 0.95}" cy="${py + pr * 0.25}" r="${pr * 0.75}"/>
      <circle cx="${px - pr * 0.9}" cy="${py + pr * 0.3}" r="${pr * 0.65}"/>
      <rect x="${px - pr * 1.5}" y="${py + pr * 0.3}" width="${pr * 3.2}" height="${pr * 0.62}" rx="${pr * 0.3}"/></g>`;
  }
  return `<defs><linearGradient id="dr-sky-new-${id}" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="${sky.top}"/><stop offset="0.62" stop-color="${sky.low}"/></linearGradient></defs>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#dr-sky-new-${id})"/>${puffs}`;
}

function whiteSky(x, y, w, h, id) {
  return `<defs><linearGradient id="dr-sky-old-${id}" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#E4E6E3"/><stop offset="1" stop-color="#C3C9C6"/></linearGradient></defs>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#dr-sky-old-${id})"/>`;
}

function land(x, y, w, h, tones = LAND) {
  // dr-genfill's valley without its sky: far hills, a green ridge, a dark cliff and the road.
  return `
    <path d="M ${x} ${y + 0.62 * h} C ${x + 0.2 * w} ${y + 0.56 * h} ${x + 0.35 * w} ${y + 0.6 * h} ${x + 0.5 * w} ${y + 0.58 * h}
             L ${x + w} ${y + 0.52 * h} L ${x + w} ${y + h} L ${x} ${y + h} Z" fill="${tones[0]}"/>
    <path d="M ${x} ${y + 0.8 * h} C ${x + 0.25 * w} ${y + 0.64 * h} ${x + 0.45 * w} ${y + 0.52 * h} ${x + 0.62 * w} ${y + 0.38 * h}
             C ${x + 0.75 * w} ${y + 0.29 * h} ${x + 0.9 * w} ${y + 0.27 * h} ${x + w} ${y + 0.28 * h}
             L ${x + w} ${y + h} L ${x} ${y + h} Z" fill="${tones[1]}"/>
    <path d="M ${x + 0.56 * w} ${y + h} L ${x + 0.61 * w} ${y + 0.56 * h} C ${x + 0.66 * w} ${y + 0.46 * h}
             ${x + 0.8 * w} ${y + 0.42 * h} ${x + w} ${y + 0.44 * h} L ${x + w} ${y + h} Z" fill="${tones[2]}"/>
    <path d="M ${x} ${y + 0.96 * h} C ${x + 0.2 * w} ${y + 0.86 * h} ${x + 0.38 * w} ${y + 0.8 * h} ${x + 0.5 * w} ${y + 0.83 * h}
             L ${x + 0.52 * w} ${y + h}" fill="none" stroke="${tones[3]}" stroke-width="${0.012 * w}"/>`;
}

function picture(x, y, w, h, id, { sky, shift = 0, newSky = 1, tint = 0, tones = LAND }) {
  // The picture: the old white sky, the new one faded in by `newSky`, the land over both, and
  // the land tinted toward the new sky's colour by `tint` (Lighting Adjustment). The tint is
  // the land's three shapes in one colour under one group opacity, so overlaps do not stack.
  return `<defs><clipPath id="dr-sky-pic-${id}"><rect x="${x}" y="${y}" width="${w}" height="${h}"/></clipPath></defs>
    <g clip-path="url(#dr-sky-pic-${id})">
      ${whiteSky(x, y, w, h, id)}
      ${sky && newSky > 0 ? `<g opacity="${newSky}">${skyFill(x, y, w, h, sky, id, shift)}</g>` : ""}
      ${land(x, y, w, h, tones)}
      ${sky && tint > 0 ? `<g opacity="${0.35 * tint}">${land(x, y, w, h, [sky.top, sky.top, sky.top, "none"])}</g>` : ""}
    </g>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="none" stroke="${PAPER}" stroke-opacity="0.3" stroke-width="${1.5 * (w / 800)}"/>`;
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function sans(x, y, text, size, fill, opacity = 1) {
  return `<text x="${x}" y="${y}" font-family="'Source Sans 3'" font-weight="600" font-size="${size}"
    fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

function findStage(frame, props, ctx, u, gx, gy, w, h) {
  // The scan travels down to the horizon and leaves the sky tinted; then the mask view.
  const T = ctx.durationInFrames;
  const scan = interpolate(frame, [0.08 * T, 0.42 * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const mask = interpolate(frame, [0.58 * T, 0.68 * T], [0, 1], { clamp: true });
  const sy = gy + scan * h * 0.62;
  const tinted = `<defs><clipPath id="dr-sky-scan"><rect x="${gx}" y="${gy}" width="${w}" height="${sy - gy}"/></clipPath></defs>
    <g clip-path="url(#dr-sky-scan)">
      <rect x="${gx}" y="${gy}" width="${w}" height="${h}" fill="${TEAL}" opacity="0.55"/>
      ${land(gx, gy, w, h)}
    </g>`;
  const scanning = scan > 0 && scan < 1;
  return `${picture(gx, gy, w, h, "f", {})}
    <g opacity="${1 - mask}">${tinted}
      ${scanning ? `<rect x="${gx}" y="${sy - 3 * u}" width="${w}" height="${6 * u}" fill="${BRASS}" opacity="0.9"/>` : ""}
    </g>
    <g opacity="${mask}">
      <rect x="${gx}" y="${gy}" width="${w}" height="${h}" fill="#FFF"/>${land(gx, gy, w, h, MASK_LAND)}
      <rect x="${gx + 18 * u}" y="${gy + h - 60 * u}" width="${210 * u}" height="${42 * u}" rx="${8 * u}" fill="${INK}" opacity="0.88"/>
      ${mono(gx + 34 * u, gy + h - 32 * u, "SKY MASK", 18 * u, BRASS)}
    </g>`;
}

function placeStage(frame, props, ctx, u, gx, gy, w, h) {
  // The library on the right; Blue is chosen, fades in, is dragged sideways, lights the land.
  const T = ctx.durationInFrames;
  const pw = w * 0.7, ph = h, lx = gx + pw + 24 * u, lw = w - pw - 24 * u;
  const choose = interpolate(frame, [0.08 * T, 0.14 * T], [0, 1], { clamp: true });
  const fade = interpolate(frame, [0.18 * T, 0.32 * T], [0, 1], { easing: Easing.outCubic, clamp: true });
  const drag = interpolate(frame, [0.42 * T, 0.64 * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const tint = interpolate(frame, [0.72 * T, 0.86 * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const shift = 0.18 * drag;
  let swatches = "";
  const sh = (h - 40 * u - 2 * 14 * u) / 3;
  SKIES.forEach((sky, i) => {
    const sx = lx, sy = gy + 40 * u + i * (sh + 14 * u);
    const on = i === 0;
    swatches += `<defs><clipPath id="dr-sky-sw-${i}"><rect x="${sx}" y="${sy}" width="${lw}" height="${sh}" rx="${8 * u}"/></clipPath></defs>
      <g clip-path="url(#dr-sky-sw-${i})">${skyFill(sx, sy, lw, sh * 1.6, sky, `sw${i}`)}</g>
      <rect x="${sx}" y="${sy}" width="${lw}" height="${sh}" rx="${8 * u}" fill="none" stroke="${on ? BRASS : PAPER}"
            stroke-opacity="${on ? choose : 0.3}" stroke-width="${(on ? 4 : 1.5) * u}"/>
      ${mono(sx + 12 * u, sy + sh - 12 * u, sky.name.toUpperCase(), 15 * u, PAPER, 0.9)}`;
  });
  // The pointer that drags the preview: an arrow travelling with the clouds.
  const ax = gx + pw * (0.36 + 0.18 * drag), ay = gy + ph * 0.22;
  const pointer = drag > 0 && tint === 0 ? `<path d="M ${ax} ${ay} l 0 ${26 * u} l ${7 * u} ${-7 * u} l ${6 * u} ${12 * u}
      l ${5 * u} ${-2.5 * u} l ${-6 * u} ${-12 * u} l ${10 * u} 0 Z" fill="#FFF" stroke="#000" stroke-width="${1.5 * u}"/>` : "";
  const label = tint > 0 ? "MATCH THE LIGHT" : drag > 0 ? "DRAG TO MOVE" : "PICK A SKY";
  return `${picture(gx, gy, pw, ph, "p", { sky: SKIES[0], newSky: fade, shift, tint })}
    ${pointer}
    <rect x="${gx + 18 * u}" y="${gy + ph - 60 * u}" width="${300 * u}" height="${42 * u}" rx="${8 * u}" fill="${INK}" opacity="0.88"/>
    ${mono(gx + 34 * u, gy + ph - 32 * u, label, 18 * u, BRASS)}
    ${mono(lx, gy + 24 * u, "LIBRARY", 15 * u, PAPER, 0.6)}
    ${swatches}`;
}

function groupStage(frame, props, ctx, u, gx, gy, w, h) {
  // The Layers panel: the group, its four layers, and the photo; the group's eye blinks off
  // and on, and the picture shows the old sky while it is off.
  const T = ctx.durationInFrames;
  const pw = w * 0.5, ph = pw * 0.62, py = gy + (h - ph) / 2;
  const lx = gx + pw + 26 * u, lw = w - pw - 26 * u;
  const hidden = frame >= 0.66 * T && frame < 0.84 * T;
  const rows = [
    ["Sky Replacement Group", "GROUP", 0, "folder"],
    ["Sky", "MASKED", 1, "sky"],
    ["Foreground Lighting", "CURVES", 1, "curve"],
    ["Foreground Color", "CURVES", 1, "curve"],
    ["Foreground Edge", "EDGE", 1, "edge"],
    ["Photo", "UNTOUCHED", 0, "photo"],
  ];
  const rh = (h - 10 * u) / rows.length, t = rh * 0.62;
  let panel = "";
  rows.forEach(([name, tag, indent, kind], i) => {
    const appear = interpolate(frame, [(0.06 + i * 0.07) * T, (0.1 + i * 0.07) * T], [0, 1], { clamp: true });
    const ry = gy + i * rh, rx = lx + indent * 30 * u, ix = rx + 44 * u, iy = ry + (rh - t) / 2;
    const isGroup = i === 0;
    let icon = "";
    if (kind === "folder") {
      icon = `<path d="M ${ix} ${iy + t * 0.2} h ${t * 0.4} l ${t * 0.1} ${t * 0.12} h ${t * 0.5} v ${t * 0.6} h ${-t} Z"
        fill="none" stroke="${PAPER}" stroke-width="${2 * u}"/>`;
    } else if (kind === "sky") {
      icon = `<clipPath id="dr-sky-ic"><rect x="${ix}" y="${iy}" width="${t}" height="${t}"/></clipPath>
        <g clip-path="url(#dr-sky-ic)">${skyFill(ix, iy, t, t, SKIES[0], "ic")}</g>
        <rect x="${ix + t + 6 * u}" y="${iy}" width="${t}" height="${t}" fill="#000"/>
        <rect x="${ix + t + 6 * u}" y="${iy}" width="${t}" height="${t * 0.5}" fill="#FFF"/>`;
    } else if (kind === "curve") {
      icon = `<rect x="${ix}" y="${iy}" width="${t}" height="${t}" fill="#000" opacity="0.4"/>
        <path d="M ${ix + 4 * u} ${iy + t - 4 * u} C ${ix + t * 0.4} ${iy + t * 0.8} ${ix + t * 0.6} ${iy + t * 0.2} ${ix + t - 4 * u} ${iy + 4 * u}"
          fill="none" stroke="${BRASS}" stroke-width="${2.5 * u}"/>`;
    } else if (kind === "edge") {
      icon = `<rect x="${ix}" y="${iy}" width="${t}" height="${t}" fill="#000" opacity="0.4"/>
        <path d="M ${ix} ${iy + t * 0.6} C ${ix + t * 0.4} ${iy + t * 0.5} ${ix + t * 0.6} ${iy + t * 0.3} ${ix + t} ${iy + t * 0.25}"
          fill="none" stroke="${PAPER}" stroke-width="${2 * u}"/>`;
    } else {
      icon = `<clipPath id="dr-sky-ph"><rect x="${ix}" y="${iy}" width="${t}" height="${t}"/></clipPath>
        <g clip-path="url(#dr-sky-ph)">${whiteSky(ix, iy, t, t, "ph")}${land(ix, iy, t, t)}</g>`;
    }
    const eyeOn = !(isGroup && hidden);
    const ex = lx + 16 * u, ey = ry + rh / 2;
    const eye = `<ellipse cx="${ex}" cy="${ey}" rx="${11 * u}" ry="${6.5 * u}" fill="none" stroke="${PAPER}"
        stroke-width="${2 * u}" opacity="${eyeOn ? 0.9 : 0.25}"/>
      ${eyeOn ? `<circle cx="${ex}" cy="${ey}" r="${3 * u}" fill="${PAPER}"/>` : ""}`;
    const textX = ix + (kind === "sky" ? 2 * t + 18 * u : t + 14 * u);
    panel += `<g opacity="${appear}">
      <rect x="${lx}" y="${ry + 3 * u}" width="${lw}" height="${rh - 6 * u}" rx="${8 * u}"
            fill="${isGroup ? TEAL : "#000"}" opacity="${isGroup ? 0.55 : 0.28}"/>
      ${eye}${icon}
      ${sans(textX, ry + rh / 2 + 1 * u, name, 21 * u, PAPER)}
      ${mono(textX, ry + rh / 2 + 21 * u, tag, 13 * u, i === rows.length - 1 ? PAPER : BRASS, 0.8)}</g>`;
  });
  return `${picture(gx, py, pw, ph, "g", { sky: SKIES[0], newSky: hidden ? 0 : 1, tint: hidden ? 0 : 1 })}
    ${panel}`;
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
  const stage = props.stage === "place" ? placeStage : props.stage === "group" ? groupStage : findStage;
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
