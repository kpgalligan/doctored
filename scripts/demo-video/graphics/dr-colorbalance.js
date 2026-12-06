// A Color Balance diagram on the house card: a dark-to-bright ramp split into the dialog's three
// tones (Shadows, Midtones, Highlights), over its three opposed-colour sliders (Cyan / Red,
// Magenta / Green, Yellow / Blue) and the Tone they edit.
//   split — the ramp and its three tones appear; the sliders follow on Midtones; then Highlights
//           is ringed, the sliders move toward Red and Yellow and the ramp's bright end warms;
//           then Shadows is ringed, its sliders start from 0 and move toward Cyan and Blue, and
//           the dark end cools.
// `marks` (the builder's `mark_words`) gives the clip fractions where the tones appear, the
// sliders appear, the highlights warm and the shadows cool. `warm` and `cool` are the moves in
// the dialog's percent over 100 (0.25 is 25 %), each slider of a tone moving that far. The ramp
// is the op's own form with Preserve Luminosity on, the dialog's default (core
// adjust_color_balance.rs): per channel c a black point b = max(S) − S_c and a white point
// w = 255 − (H_c − min(H)), in whole units, and midtones untouched (gamma 1).
export const meta = { name: "Doctored Color Balance", durationInFrames: 330 };

export const schema = {
  stage:    { type: "enum", default: "split", options: ["split"] },
  title:    { type: "string", default: "COLOR BALANCE" },
  footer:   { type: "string", default: "" },
  warm:     { type: "number", default: 0.25, min: 0.05, max: 1 },
  cool:     { type: "number", default: 0.2, min: 0.05, max: 1 },
  marks:    { type: "string", default: "" },
  x:        { type: "number", default: 434 },
  y:        { type: "number", default: 200 },
  size:     { type: "number", default: 1000, min: 480, max: 1400 },
  fade_in:  { type: "boolean", default: true },
  fade_out: { type: "boolean", default: true },
};

const INK = "#101915", PAPER = "#FBF8F1", BRASS = "#F2C14E";
const TONES = ["SHADOWS", "MIDTONES", "HIGHLIGHTS"];
// Each row's two ends, left (negative) then right (positive), as the dialog labels them.
const AXES = [["CYAN", "#46C8D8", "RED", "#E0563F"], ["MAGENTA", "#D454B4", "GREEN", "#52B86C"],
  ["YELLOW", "#E9C844", "BLUE", "#4C78DC"]];

function marksOf(props, fallback) {
  const parsed = String(props.marks || "").split(",").map(Number).filter((n) => Number.isFinite(n));
  return parsed.length === fallback.length ? parsed : fallback;
}

function hex(rgb) {
  return "#" + rgb.map((v) => Math.round(Math.max(0, Math.min(1, v)) * 255).toString(16).padStart(2, "0"))
    .join("");
}

function mono(x, y, text, size, fill, opacity = 1, anchor = "start") {
  return `<text x="${x}" y="${y}" text-anchor="${anchor}" font-family="'IBM Plex Mono'" font-weight="500"
    font-size="${size}" letter-spacing="${size * 0.15}" fill="${fill}" opacity="${opacity}">${escapeXml(text)}</text>`;
}

// A grey x (0-1) through the op with Preserve Luminosity on: S and H are the shadows' and
// highlights' [red, green, blue] amounts in whole units (-100 ... 100), midtones zero.
function balanced(x, S, H) {
  const maxS = Math.max(...S), minH = Math.min(...H);
  return [0, 1, 2].map((c) => {
    const b = maxS - S[c], w = 255 - (H[c] - minH);
    return Math.max(0, Math.min(1, (x * 255 - b) / Math.max(w - b, 1)));
  });
}

function splitStage(frame, ctx, u, gx, gy, w, h, props) {
  const T = ctx.durationInFrames;
  const [mTones, mSliders, mWarm, mCool] = marksOf(props, [0.08, 0.3, 0.55, 0.78]);
  const ease = (a, b) => interpolate(frame, [a * T, b * T], [0, 1], { easing: Easing.inOutCubic, clamp: true });
  const rampIn = interpolate(frame, [0.01 * T, 0.07 * T], [0, 1], { easing: Easing.outCubic, clamp: true });
  const tonesIn = (i) => ease(mTones + i * 0.025, mTones + 0.06 + i * 0.025);
  const slidersIn = (i) => ease(mSliders + i * 0.02, mSliders + 0.06 + i * 0.02);
  // The two moves are spoken about a second apart, so each is quick (about 0.6 s of a 9 s clip)
  // and the highlights' knobs rest at their values before the Tone changes.
  const warm = ease(mWarm, mWarm + 0.065);
  const cool = ease(mCool + 0.02, mCool + 0.085);
  const onHigh = ease(mWarm - 0.02, mWarm + 0.005) * (1 - ease(mCool - 0.005, mCool + 0.02));
  const onShadow = ease(mCool - 0.005, mCool + 0.02);
  const hot = Math.round(props.warm * 100), cold = Math.round(props.cool * 100);
  // Highlights: toward Red and Yellow; shadows: toward Cyan and Blue ([red, green, blue] amounts,
  // the Yellow / Blue axis being the blue channel's).
  const H = [hot * warm, 0, -hot * warm];
  const S = [-cold * cool, 0, cold * cool];
  const tone = onShadow > 0.5 ? 0 : onHigh > 0.5 ? 2 : 1;
  const shown = tone === 0 ? S : tone === 2 ? H : [0, 0, 0];

  // The ramp, a gradient through 64 greys of the op (a row of flat steps banded), and its three
  // tones above it.
  const rampX = gx, rampW = w, rampY = gy + 0.13 * h, rampH = 0.15 * h, stops = 64;
  let gradient = "";
  for (let i = 0; i <= stops; i++) {
    gradient += `<stop offset="${i / stops}" stop-color="${hex(balanced(i / stops, S, H))}"/>`;
  }
  let out = `<defs><linearGradient id="cb-ramp" x1="0" x2="1" y1="0" y2="0">${gradient}</linearGradient></defs>
    <rect x="${rampX}" y="${rampY}" width="${rampW}" height="${rampH}" rx="${4 * u}" fill="url(#cb-ramp)"
      opacity="${rampIn}"/>
    <rect x="${rampX}" y="${rampY}" width="${rampW}" height="${rampH}" rx="${4 * u}" fill="none"
      stroke="${PAPER}" stroke-opacity="${0.25 * rampIn}" stroke-width="${1.2 * u}"/>`;
  TONES.forEach((name, i) => {
    const cx = rampX + (i + 0.5) * rampW / 3;
    const ringed = i === 2 ? onHigh : i === 0 ? onShadow : 0;
    const a = tonesIn(i);
    out += mono(cx, gy + 0.08 * h, name, 17 * u, ringed > 0.5 ? BRASS : PAPER, 0.9 * a, "middle");
    if (i > 0) {
      const sx = rampX + (i * rampW) / 3;
      out += `<path d="M ${sx} ${rampY - 6 * u} L ${sx} ${rampY + rampH + 6 * u}" stroke="${PAPER}"
        stroke-width="${2 * u}" stroke-dasharray="${5 * u} ${5 * u}" opacity="${0.5 * a}"/>`;
    }
    if (ringed > 0.01) {
      out += `<rect x="${rampX + (i * rampW) / 3 - 4 * u}" y="${gy + 0.03 * h}" width="${rampW / 3 + 8 * u}"
        height="${rampY + rampH + 10 * u - (gy + 0.03 * h)}" rx="${10 * u}" fill="none" stroke="${BRASS}"
        stroke-width="${2.5 * u}" opacity="${ringed}"/>`;
    }
  });

  // The Tone the sliders edit, then the three rows.
  const sIn = slidersIn(0);
  const toneY = gy + 0.43 * h;
  out += mono(gx, toneY, "TONE", 15 * u, PAPER, 0.55 * sIn);
  out += mono(gx + 0.12 * w, toneY, TONES[tone], 17 * u, tone === 1 ? PAPER : BRASS, 0.95 * sIn);
  const top = gy + 0.52 * h, rowH = 0.15 * h;
  const leftX = gx + 0.15 * w, trackX = gx + 0.18 * w, trackW = 0.5 * w, rightX = trackX + trackW + 0.03 * w;
  const valueX = gx + w;
  AXES.forEach(([lo, loColour, hi, hiColour], i) => {
    const cy = top + (i + 0.5) * rowH;
    const a = slidersIn(i);
    const value = shown[i];  // the rows are the red, green and blue channels' axes, in order
    const fraction = (value + 100) / 200;
    const moving = value !== 0;
    out += `
      ${mono(leftX, cy + 6 * u, lo, 16 * u, loColour, 0.95 * a, "end")}
      <defs><linearGradient id="cb-track-${i}" x1="0" x2="1" y1="0" y2="0">
        <stop offset="0" stop-color="${loColour}"/><stop offset="0.5" stop-color="${PAPER}" stop-opacity="0.35"/>
        <stop offset="1" stop-color="${hiColour}"/></linearGradient></defs>
      <rect x="${trackX}" y="${cy - 4 * u}" width="${trackW}" height="${8 * u}" rx="${4 * u}"
        fill="url(#cb-track-${i})" opacity="${0.85 * a}"/>
      <path d="M ${trackX + trackW / 2} ${cy - 10 * u} L ${trackX + trackW / 2} ${cy + 10 * u}" stroke="${PAPER}"
        stroke-width="${1.5 * u}" opacity="${0.35 * a}"/>
      <circle cx="${trackX + fraction * trackW}" cy="${cy}" r="${12 * u}" fill="${moving ? BRASS : PAPER}"
        stroke="${INK}" stroke-width="${2 * u}" opacity="${a}"/>
      ${mono(rightX, cy + 6 * u, hi, 16 * u, hiColour, 0.95 * a)}
      ${mono(valueX, cy + 6 * u, `${Math.round(value)}%`, 17 * u,
        moving ? BRASS : PAPER, 0.9 * a, "end")}`;
  });
  return out;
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
  return svg(ctx, `
    <g opacity="${fadeIn * fadeOut}">
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${boxW}" height="${boxH}" rx="${18 * u}" fill="none" stroke="${PAPER}"
            stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${gx}" y="${y0 + 36 * u}" font-family="'IBM Plex Mono'" font-weight="500" font-size="${19 * u}"
            letter-spacing="${3 * u}" fill="${BRASS}">${escapeXml(props.title)}</text>
      ${splitStage(frame, ctx, u, gx, gy, w, h, props)}
      <text x="${gx}" y="${y0 + boxH - 18 * u}" font-family="'IBM Plex Mono'" font-size="${16 * u}"
            letter-spacing="${2 * u}" fill="${PAPER}" opacity="0.6">${escapeXml(props.footer)}</text>
    </g>`);
}
