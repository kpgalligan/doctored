// A callout chip: a small label ("MENU", "SETTING", "NOTE") over one line of
// text, for the menu path or the parameter a beat is about. Segments of the
// text split on " ▸ " are drawn as steps with a chevron between them.
// Canvas-sized and transparent; `x`/`y` place the chip's bottom-left corner
// (or its bottom centre with `align: "center"`), in 1080-line units.
export const meta = { name: "Doctored chip", durationInFrames: 120 };

export const schema = {
  label: { type: "string", default: "MENU" },
  text:  { type: "string", default: "Layer ▸ New Adjustment Layer ▸ Curves…" },
  x:     { type: "number", default: 64 },
  y:     { type: "number", default: 1010 },
  align: { type: "enum", default: "left", options: ["left", "center"] },
};

const INK = "#101915", PAPER = "#FBF8F1", BUTTER = "#F2C14E";

export function render(frame, props, ctx) {
  const u = ctx.height / 1080;
  const font = { family: "Source Sans 3", size: 34 * u, weight: 600 };
  const labelFont = { family: "IBM Plex Mono", size: 19 * u, weight: 500, letterSpacing: 3 * u };
  const steps = props.text.split(" ▸ ");
  const gap = 46 * u, pad = 30 * u;
  const widths = steps.map((s) => measureText(s, font).width);
  const textWidth = widths.reduce((a, b) => a + b, 0) + gap * (steps.length - 1);
  const labelWidth = measureText(props.label, labelFont).width + 3 * u * props.label.length;
  const width = Math.max(textWidth, labelWidth) + pad * 2;
  const height = 112 * u;
  const x0 = props.align === "center" ? props.x * u - width / 2 : props.x * u;
  const y0 = props.y * u - height;

  const inT = interpolate(frame, [0, 10], [0, 1], { easing: Easing.outCubic, clamp: true });
  const outT = interpolate(frame, [ctx.durationInFrames - 9, ctx.durationInFrames - 1], [1, 0], { clamp: true });
  const slide = (1 - inT) * 24 * u;

  let cursor = x0 + pad;
  const parts = steps.map((step, i) => {
    const appear = interpolate(frame, [4 + i * 5, 12 + i * 5], [0, 1], { clamp: true });
    const text = `<text x="${cursor}" y="${y0 + 86 * u}" font-family="'Source Sans 3'" font-weight="600"
      font-size="${font.size}" fill="${PAPER}" opacity="${appear}">${escapeXml(step)}</text>`;
    cursor += widths[i];
    let chevron = "";
    if (i < steps.length - 1) {
      const cx = cursor + gap / 2, cy = y0 + 75 * u, s = 8 * u;
      chevron = `<path d="M ${cx - s / 2} ${cy - s} l ${s} ${s} l ${-s} ${s}" fill="none" stroke="${BUTTER}"
        stroke-width="${3 * u}" stroke-linecap="round" stroke-linejoin="round" opacity="${appear}"/>`;
      cursor += gap;
    }
    return text + chevron;
  });

  return svg(ctx, `
    <g opacity="${inT * outT}" transform="translate(0 ${slide})">
      <rect x="${x0}" y="${y0}" width="${width}" height="${height}" rx="${16 * u}" fill="${INK}" opacity="0.94"/>
      <rect x="${x0}" y="${y0}" width="${width}" height="${height}" rx="${16 * u}" fill="none"
            stroke="${PAPER}" stroke-opacity="0.16" stroke-width="${1.5 * u}"/>
      <text x="${x0 + pad}" y="${y0 + 38 * u}" font-family="'IBM Plex Mono'" font-weight="500"
            font-size="${labelFont.size}" letter-spacing="${3 * u}" fill="${BUTTER}">${escapeXml(props.label)}</text>
      ${parts.join("")}
    </g>`);
}
