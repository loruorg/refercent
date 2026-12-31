export const round = (n) => Number(n.toFixed(4));
export const rad = (degrees) => (degrees * Math.PI) / 180;

export function gradient(id, colors, direction = [0, 0, 1, 1]) {
  const [x1, y1, x2, y2] = direction;
  const stops = colors.map((color, i) => {
    const offset = round(i / (colors.length - 1));
    return `<stop offset="${offset}" stop-color="${color}"/>`;
  });
  return `<linearGradient id="${id}" x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}">${stops.join("")}</linearGradient>`;
}

// The third coordinate is depth towards the viewer. A plane has z = ax + by + c.
export function project([a, b, c], yaw, pitch) {
  const sinY = Math.sin(rad(yaw));
  const cosY = Math.cos(rad(yaw));
  const sinP = Math.sin(rad(pitch));
  const cosP = Math.cos(rad(pitch));
  return [
    cosY + a * sinY,
    sinP * (sinY - a * cosY),
    b * sinY,
    cosP - b * cosY * sinP,
    c * sinY,
    -c * cosY * sinP,
  ].map(round);
}

export function motion(name, time, frames) {
  const steps = frames.map(
    ([at, matrix]) => `${at}%{transform:matrix(${matrix.join(",")})}`,
  );
  return `@keyframes ${name}{${steps.join("")}}.${name}{animation:${name} ${time}s ease-in-out infinite}`;
}

export function svg(width, height, title, styles, defs, art, dark = "") {
  const motionCSS = styles
    ? `@media(prefers-reduced-motion:no-preference){${styles}}`
    : "";
  const darkCSS = dark ? `@media(prefers-color-scheme:dark){${dark}}` : "";
  const css =
    motionCSS || darkCSS ? `<style>${motionCSS}${darkCSS}</style>\n` : "";
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}" role="img">
<title>${title}</title>
${css}<defs>${defs}</defs>
${art}
</svg>
`;
}
