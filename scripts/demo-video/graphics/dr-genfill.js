// A Generative Fill diagram on dr-mask's card: a drawn valley under an empty sky, in one of
// three stages.
//   describe — a marquee draws a box in the sky, a prompt types itself, and a balloon is
//              painted into the box.
//   send     — the area around the box (twice its size) and the box's mask leave for the one
//              provider the person chose, with their own key; three pictures come back.
//   layer    — the answer on a new layer masked to the box, above the untouched photo, and
//              the layer stepping through its three variations.
export const meta = { name: "Doctored generative fill", durationInFrames: 240 };

export const schema = {
  stage:    { type: "enum", default: "describe", options: ["describe", "send", "layer"] },
  title:    { type: "string", default: "GENERATIVE FILL" },
  footer:   { type: "string", default: "" },
  prompt:   { type: "string", default: "a red hot air balloon" },
  x:        { type: "number", default: 560 },
  y:        { type: "number", default: 150 },
  size:     { type: "number", default: 800, min: 320, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E", TEAL = "#1F8564", EMBER = "#F4653F";
const CREAM = "#ECE4D2", GREY = "#8F969C";
// The selected box, as shares of the picture: an empty stretch of sky at the top left.
const BOX = { x: 0.15, y: 0.07, w: 0.26, h: 0.46 };
// The three variations: envelope, stripe, and a nudge of the balloon inside the box.
const VARIATIONS = [[EMBER, CREAM, 0, 0], ["#D9483B", BRASS, -0.02, 0.03], ["#E85A3C", TEAL, 0.02, -0.02]];

function valley(x, y, w, h, id) {
  return `
    <defs><linearGradient id="dr-gf-sky-${id}" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#DDE0DE"/><stop offset="1" stop-color="#B9C0BD"/></linearGradient></defs>
    <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#dr-gf-sky-${id})"/>
    <path d="M ${x} ${y + 0.62 * h} C ${x + 0.2 * w} ${y + 0.56 * h} ${x + 0.35 * w} ${y + 0.6 * h} ${x + 0.5 * w} ${y + 0.58 * h}
             L ${x + w} ${y + 0.52 * h} L ${x + w} ${y + h} L ${x} ${y + h} Z" fill="#93A58E"/>
    <path d="M ${x} ${y + 0.8 * h} C ${x + 0.25 * w} ${y + 0.64 * h} ${x + 0.45 * w} ${y + 0.52 * h} ${x + 0.62 * w} ${y + 0.38 * h}
             C ${x + 0.75 * w} ${y + 0.29 * h} ${x + 0.9 * w} ${y + 0.27 * h} ${x + w} ${y + 0.28 * h}
             L ${x + w} ${y + h} L ${x} ${y + h} Z" fill="#5F8F3E"/>
    <path d="M ${x + 0.56 * w} ${y + h} L ${x + 0.61 * w} ${y + 0.56 * h} C ${x + 0.66 * w} ${y + 0.46 * h}
             ${x + 0.8 * w} ${y + 0.42 * h} ${x + w} ${y + 0.44 * h} L ${x + w} ${y + h} Z" fill="#3E4A3A"/>
    <path d="M ${x} ${y + 0.96 * h} C ${x + 0.2 * w} ${y + 0.86 * h} ${x + 0.38 * w} ${y + 0.8 * h} ${x + 0.5 * w} ${y + 0.83 * h}
             L ${x + 0.52 * w} ${y + h}" fill="none" stroke="#C9CCC6" stroke-width="${0.012 * w}"/>`;
}

function balloon(cx, cy, r, envelope, stripe, id) {
  // An envelope round at the top and narrowing to its mouth, two stripes, ropes, a basket.
  const mouth = cy + 1.35 * r;
  const d = `M ${cx - r} ${cy} A ${r} ${r} 0 0 1 ${cx + r} ${cy}
    C ${cx + r} ${cy + 0.7 * r} ${cx + 0.36 * r} ${cy + 1.12 * r} ${cx + 0.3 * r} ${mouth}
    L ${cx - 0.3 * r} ${mouth} C ${cx - 0.36 * r} ${cy + 1.12 * r} ${cx - r} ${cy + 0.7 * r} ${cx - r} ${cy} Z`;
  return `<defs><clipPath id="dr-gf-env-${id}"><path d="${d}"/></clipPath></defs>
    <path d="${d}" fill="${envelope}"/>
    <g clip-path="url(#dr-gf-env-${id})">
      <ellipse cx="${cx}" cy="${cy + 0.2 * r}" rx="${0.42 * r}" ry="${1.5 * r}" fill="${stripe}" opacity="0.9"/>
      <ellipse cx="${cx}" cy="${cy + 0.2 * r}" rx="${0.16 * r}" ry="${1.5 * r}" fill="${envelope}"/>
      <ellipse cx="${cx - 0.45 * r}" cy="${cy - 0.45 * r}" rx="${0.3 * r}" ry="${0.22 * r}" fill="#FFF" opacity="0.25"/>
    </g>
    <path d="M ${cx - 0.28 * r} ${mouth} L ${cx - 0.17 * r} ${mouth + 0.42 * r} M ${cx + 0.28 * r} ${mouth}
             L ${cx + 0.17 * r} ${mouth + 0.42 * r}" stroke="#4A3A2C" stroke-width="${0.04 * r}"/>
    <rect x="${cx - 0.2 * r}" y="${mouth + 0.42 * r}" width="${0.4 * r}" height="${0.3 * r}" rx="${0.05 * r}" fill="#7A5434"/>`;
}

function boxRect(gx, gy, w, h) {
  return { x: gx + BOX.x * w, y: gy + BOX.y * h, w: BOX.w * w, h: BOX.h * h };
}

function boxBalloon(gx, gy, w, h, variation, id, grow = 1) {
  const b = boxRect(gx, gy, w, h);
  const [envelope, stripe, dx, dy] = VARIATIONS[variation];
  const r = b.w * 0.3 * grow;
  return balloon(b.x + b.w * (0.5 + dx), b.y + b.h * (0.3 + dy), r, envelope, stripe, id);
}

function ants(x, y, w, h, u, frame, share = 1) {
  // A rectangle's outline drawn to `share` of its perimeter, black under white dashes.
  const length = 2 * (w + h);
  const dash = `stroke-dasharray="${length * share} ${length}"`;
  const d = `M ${x} ${y} h ${w} v ${h} h ${-w} Z`;
  return `<path d="${d}" fill="none" stroke="#000" stroke-width="${2.2 * u}" ${dash}/>
    <path d="${d}" fill="none" stroke="#FFF" stroke-width="${2.2 * u}" ${share < 1 ? dash
      : `stroke-dasharray="${9 * u} ${9 * u}" stroke-dashoffset="${-frame * 1.3 * u}"`}/>`;
}

function describeStage(frame, props, ctx, u, gx, gy, w, h) {
  const T = ctx.durationInFrames;
  const b = boxRect(gx, gy, w, h);
  const draw = interpolate(frame, [0.06 * T, 0.2 * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const typed = Math.floor(interpolate(frame, [0.28 * T, 0.5 * T], [0, props.prompt.length], { clamp: true }));
  const field = interpolate(frame, [0.24 * T, 0.28 * T], [0, 1], { clamp: true });
  const paint = interpolate(frame, [0.6 * T, 0.74 * T], [0, 1], { easing: Easing.outCubic, clamp: true });
  const caret = frame % 20 < 10 && typed < props.prompt.length ? "|" : "";
  const fw = w * 0.62, fh = 58 * u, fx = gx + (w - fw) / 2, fy = gy + h - fh - 22 * u;
  return `<defs><clipPath id="dr-gf-photo"><rect x="${gx}" y="${gy}" width="${w}" height="${h}"/></clipPath></defs>
    <g clip-path="url(#dr-gf-photo)">
      ${valley(gx, gy, w, h, "d")}
      <rect x="${b.x}" y="${b.y}" width="${b.w * draw}" height="${b.h * draw}" fill="${BRASS}" opacity="${0.12 * (1 - paint)}"/>
      <g opacity="${paint}">${boxBalloon(gx, gy, w, h, 0, "d", 0.6 + 0.4 * paint)}</g>
      ${draw > 0 ? ants(b.x, b.y, b.w * draw, b.h * draw, u, frame) : ""}
      <g opacity="${field}">
        <rect x="${fx}" y="${fy}" width="${fw}" height="${fh}" rx="${10 * u}" fill="${INK}" opacity="0.9"/>
        <text x="${fx + 20 * u}" y="${fy + 37 * u}" font-family="'IBM Plex Mono'" font-weight="500"
              font-size="${17 * u}" letter-spacing="${3 * u}" fill="${BRASS}">PROMPT</text>
        <text x="${fx + 128 * u}" y="${fy + 38 * u}" font-family="'Source Sans 3'" font-weight="600"
              font-size="${28 * u}" fill="${PAPER}">${escapeXml(props.prompt.slice(0, typed) + caret)}</text>
      </g>
    </g>`;
}

function card(x, y, w, h, u, body, label) {
  return `<g>${body}
    <rect x="${x}" y="${y}" width="${w}" height="${h}" fill="none" stroke="${PAPER}" stroke-opacity="0.5" stroke-width="${1.5 * u}"/>
    <text x="${x + w / 2}" y="${y + h + 26 * u}" text-anchor="middle" font-family="'IBM Plex Mono'" font-weight="500"
          font-size="${15 * u}" letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.75">${label}</text></g>`;
}

function sendStage(frame, props, ctx, u, gx, gy, w, h) {
  // The photo on the left, the provider on the right, the crop and mask travelling between.
  const T = ctx.durationInFrames;
  const pw = w * 0.42, ph = pw * 0.7, px = gx, py = gy + (h - ph) / 2 - 10 * u;
  const b = boxRect(px, py, pw, ph);
  const crop = { x: b.x - b.w * 0.5, y: py, w: b.w * 2, h: Math.min(ph, b.h * 2) };
  const cropOn = interpolate(frame, [0.06 * T, 0.16 * T], [0, 1], { clamp: true });
  const go = interpolate(frame, [0.2 * T, 0.42 * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const back = interpolate(frame, [0.6 * T, 0.82 * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const qx = gx + w * 0.7, qw = w * 0.3, qy = gy + 30 * u, qh = h - 60 * u;
  const providers = ["OpenAI", "Gemini", "fal"];
  const chosen = interpolate(frame, [0.12 * T, 0.18 * T], [0, 1], { clamp: true });
  let rows = "";
  // The chosen provider's row pulses while it paints, between the pictures leaving and returning.
  const busy = interpolate(frame, [0.46 * T, 0.5 * T, 0.58 * T, 0.62 * T], [0, 1, 1, 0], { clamp: true });
  const pulse = 1 - 0.45 * busy * (0.5 + 0.5 * Math.cos(frame / 4));
  providers.forEach((name, i) => {
    const on = name === "Gemini";
    const ry = qy + 70 * u + i * 52 * u;
    rows += `<rect x="${qx + 18 * u}" y="${ry - 32 * u}" width="${qw - 36 * u}" height="${42 * u}" rx="${8 * u}"
        fill="${on ? TEAL : "#000"}" opacity="${on ? 0.9 * chosen * pulse : 0.25}"/>
      <text x="${qx + 34 * u}" y="${ry}" font-family="'Source Sans 3'" font-weight="600" font-size="${26 * u}"
        fill="${PAPER}" opacity="${on ? 1 : 0.45}">${name}</text>`;
  });
  // The key: a ring and a bit, beside "YOUR KEY".
  const kx = qx + 34 * u, ky = qy + qh - 44 * u;
  const key = `<circle cx="${kx + 10 * u}" cy="${ky}" r="${9 * u}" fill="none" stroke="${BRASS}" stroke-width="${3 * u}"/>
    <path d="M ${kx + 19 * u} ${ky} h ${24 * u} m ${-8 * u} 0 v ${8 * u} m ${-8 * u} ${-8 * u} v ${6 * u}" stroke="${BRASS}"
          stroke-width="${3 * u}" fill="none"/>
    <text x="${kx + 54 * u}" y="${ky + 7 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${17 * u}"
          letter-spacing="${2 * u}" fill="${BRASS}">YOUR KEY</text>`;
  // The two pictures sent: the crop (its box a hole) and the box's mask, white on black.
  const cw = w * 0.11, ch = cw * crop.h / crop.w;
  const startX = gx + pw + 30 * u, endX = qx - cw - 20 * u;
  const sx = startX + (endX - startX) * go;
  const sent = go > 0 && back === 0 ? 1 - interpolate(frame, [0.46 * T, 0.52 * T], [0, 1], { clamp: true }) : 0;
  const c1y = gy + h * 0.2, c2y = c1y + ch + 44 * u;
  const cropCard = card(sx, c1y, cw, ch, u, `<rect x="${sx}" y="${c1y}" width="${cw}" height="${ch}" fill="#B9C0BD"/>
      <rect x="${sx + cw * 0.25}" y="${c1y + ch * 0.07}" width="${cw * 0.5}" height="${ch * 0.5}" fill="#DDE0DE"/>
      <path d="M ${sx} ${c1y + ch * 0.9} Q ${sx + cw * 0.5} ${c1y + ch * 0.7} ${sx + cw} ${c1y + ch * 0.55} V ${c1y + ch} H ${sx} Z" fill="#5F8F3E"/>`,
    "AREA");
  const maskCard = card(sx, c2y, cw, ch, u, `<rect x="${sx}" y="${c2y}" width="${cw}" height="${ch}" fill="#000"/>
      <rect x="${sx + cw * 0.25}" y="${c2y + ch * 0.07}" width="${cw * 0.5}" height="${ch * 0.5}" fill="#FFF"/>`, "MASK");
  // Three pictures back, side by side under the photo.
  let answers = "";
  const tw = pw * 0.3, th = tw * 0.7;
  for (let i = 0; i < 3; i++) {
    const tx0 = qx - tw - 14 * u, tx1 = px + i * (tw + pw * 0.05);
    const tx = tx0 + (tx1 - tx0) * back, ty = py + ph + 22 * u;
    const appear = back > 0 ? 1 : 0;
    answers += `<g opacity="${appear}"><clipPath id="dr-gf-ans-${i}"><rect x="${tx}" y="${ty}" width="${tw}" height="${th}"/></clipPath>
      <g clip-path="url(#dr-gf-ans-${i})">${valley(tx, ty, tw, th, `a${i}`)}${boxBalloon(tx, ty, tw, th, i, `a${i}`)}</g>
      <rect x="${tx}" y="${ty}" width="${tw}" height="${th}" fill="none" stroke="${PAPER}" stroke-opacity="0.5" stroke-width="${1.2 * u}"/></g>`;
  }
  return `<defs><clipPath id="dr-gf-photo"><rect x="${px}" y="${py}" width="${pw}" height="${ph}"/></clipPath></defs>
    <g clip-path="url(#dr-gf-photo)">${valley(px, py, pw, ph, "s")}
      <rect x="${crop.x}" y="${crop.y}" width="${crop.w}" height="${crop.h}" fill="${BRASS}" opacity="${0.18 * cropOn}"/>
      <rect x="${crop.x}" y="${crop.y}" width="${crop.w}" height="${crop.h}" fill="none" stroke="${BRASS}"
            stroke-width="${2.5 * u}" stroke-dasharray="${8 * u} ${6 * u}" opacity="${cropOn}"/>
      ${ants(b.x, b.y, b.w, b.h, u, frame)}
    </g>
    <rect x="${px}" y="${py}" width="${pw}" height="${ph}" fill="none" stroke="${PAPER}" stroke-opacity="0.3" stroke-width="${1.5 * u}"/>
    <rect x="${qx}" y="${qy}" width="${qw}" height="${qh}" rx="${14 * u}" fill="#000" opacity="0.3"/>
    <text x="${qx + 18 * u}" y="${qy + 30 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${15 * u}"
          letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">YOU CHOOSE ONE</text>
    ${rows}${key}
    <path d="M ${startX} ${gy + h * 0.5 - 30 * u} H ${qx - 14 * u}" stroke="${PAPER}" stroke-opacity="${0.25 * cropOn}"
          stroke-width="${2 * u}" stroke-dasharray="${6 * u} ${8 * u}"/>
    <g opacity="${sent}">${cropCard}${maskCard}</g>
    ${answers}`;
}

function layersPanel(frame, u, x, y, w, variation, id) {
  // Two Layers panel rows: the new layer (its picture, then its mask), and the photo.
  const t = 58 * u, rowH = t + 24 * u;
  const thumbBalloon = (ox, oy) => `<clipPath id="dr-gf-lt-${id}"><rect x="${ox}" y="${oy}" width="${t}" height="${t}"/></clipPath>
    <g clip-path="url(#dr-gf-lt-${id})"><rect x="${ox}" y="${oy}" width="${t}" height="${t}" fill="#525853"/>
      ${boxBalloon(ox - t * 0.1, oy - t * 0.02, t * 2.2, t * 1.6, variation, `lt${id}`)}</g>`;
  const mask = (ox, oy) => `<rect x="${ox}" y="${oy}" width="${t}" height="${t}" fill="#000"/>
    <rect x="${ox + t * 0.23}" y="${oy + t * 0.06}" width="${t * 0.4}" height="${t * 0.5}" fill="#FFF"/>`;
  const photo = (ox, oy) => `<clipPath id="dr-gf-lp-${id}"><rect x="${ox}" y="${oy}" width="${t}" height="${t}"/></clipPath>
    <g clip-path="url(#dr-gf-lp-${id})">${valley(ox, oy, t, t, `lp${id}`)}</g>`;
  const label = (tx, ty, text, size, fill) => `<text x="${tx}" y="${ty}" font-family="'Source Sans 3'" font-weight="600"
    font-size="${size}" fill="${fill}">${escapeXml(text)}</text>`;
  const y1 = y, y2 = y + rowH + 10 * u;
  return `<rect x="${x}" y="${y1}" width="${w}" height="${rowH}" rx="${10 * u}" fill="${TEAL}" opacity="0.55"/>
    ${thumbBalloon(x + 14 * u, y1 + 12 * u)}${mask(x + 14 * u + t + 12 * u, y1 + 12 * u)}
    <rect x="${x + 14 * u + t + 9 * u}" y="${y1 + 9 * u}" width="${t + 6 * u}" height="${t + 6 * u}" fill="none"
          stroke="${BRASS}" stroke-width="${2 * u}"/>
    ${label(x + 40 * u + t * 2, y1 + rowH / 2 - 2 * u, "New layer", 26 * u, PAPER)}
    <text x="${x + 40 * u + t * 2}" y="${y1 + rowH / 2 + 26 * u}" font-family="'IBM Plex Mono'" font-weight="500"
          font-size="${15 * u}" letter-spacing="${2 * u}" fill="${BRASS}">MASKED</text>
    <rect x="${x}" y="${y2}" width="${w}" height="${rowH}" rx="${10 * u}" fill="#000" opacity="0.3"/>
    ${photo(x + 14 * u, y2 + 12 * u)}
    ${label(x + 28 * u + t, y2 + rowH / 2 - 2 * u, "Photo", 26 * u, PAPER)}
    <text x="${x + 28 * u + t}" y="${y2 + rowH / 2 + 26 * u}" font-family="'IBM Plex Mono'" font-weight="500"
          font-size="${15 * u}" letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.7">UNTOUCHED</text>`;
}

function layerStage(frame, props, ctx, u, gx, gy, w, h) {
  // The photo with the answer on the left, the Layers panel on the right; the variation steps
  // 1 → 2 → 3 at 40 % and 65 % of the clip.
  const T = ctx.durationInFrames;
  const variation = frame < 0.4 * T ? 0 : frame < 0.65 * T ? 1 : 2;
  const pw = w * 0.52, ph = h, px = gx, py = gy;
  const flash = (at) => interpolate(frame, [at * T, at * T + 3, at * T + 9], [0, 0.22, 0], { clamp: true });
  const lit = flash(0.4) + flash(0.65);
  const lx = gx + pw + 26 * u, lw = w - pw - 26 * u;
  return `<defs><clipPath id="dr-gf-photo"><rect x="${px}" y="${py}" width="${pw}" height="${ph}"/></clipPath></defs>
    <g clip-path="url(#dr-gf-photo)">
      ${valley(px, py, pw, ph, "l")}${boxBalloon(px, py, pw, ph, variation, "l")}
      <rect x="${px}" y="${py}" width="${pw}" height="${ph}" fill="#FFF" opacity="${lit}"/>
    </g>
    <rect x="${px}" y="${py}" width="${pw}" height="${ph}" fill="none" stroke="${PAPER}" stroke-opacity="0.3" stroke-width="${1.5 * u}"/>
    ${layersPanel(frame, u, lx, gy + 10 * u, lw, variation, "p")}
    <text x="${lx}" y="${gy + h - 24 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${20 * u}"
          letter-spacing="${3 * u}" fill="${BRASS}">VARIATION ${variation + 1} OF 3</text>`;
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
  const stage = props.stage === "send" ? sendStage : props.stage === "layer" ? layerStage : describeStage;
  const framed = props.stage === "describe"
    ? `<rect x="${gx}" y="${gy}" width="${w}" height="${h}" fill="none" stroke="${PAPER}" stroke-opacity="0.3"
            stroke-width="${1.5 * u}"/>` : "";
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${stage(frame, props, ctx, u, gx, gy, w, h)}
      ${framed}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
