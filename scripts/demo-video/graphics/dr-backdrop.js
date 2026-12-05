// The plate behind the explainer: the brand ink with two soft colour fields, static so
// every frame is the same picture.
export const meta = { name: "Doctored backdrop", durationInFrames: 300 };

export const schema = {};

export function render(frame, props, ctx) {
  const w = ctx.width, h = ctx.height;
  return svg(ctx, `
    <defs>
      <radialGradient id="teal" cx="0.12" cy="0.1" r="0.75">
        <stop offset="0" stop-color="#1F8564" stop-opacity="0.42"/>
        <stop offset="1" stop-color="#1F8564" stop-opacity="0"/>
      </radialGradient>
      <radialGradient id="ember" cx="0.95" cy="1" r="0.6">
        <stop offset="0" stop-color="#F4653F" stop-opacity="0.26"/>
        <stop offset="1" stop-color="#F4653F" stop-opacity="0"/>
      </radialGradient>
    </defs>
    <rect width="${w}" height="${h}" fill="#101915"/>
    <rect width="${w}" height="${h}" fill="url(#teal)"/>
    <rect width="${w}" height="${h}" fill="url(#ember)"/>`);
}
