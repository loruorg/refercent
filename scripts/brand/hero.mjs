import { gradient, motion, project, rad, round, svg } from "./geometry.mjs";
import { bands } from "./mark.mjs";

const materials = {
  emerald: {
    edge: [
      "#67ebbf",
      "#07997e",
      "#005f56",
      "#004340",
      "#077963",
      "#14af87",
      "#023b39",
      "#031f24",
      "#07564a",
      "#004336",
      "#0fa989",
    ],
    rim: [
      "#33bc99",
      "#aaffec",
      "#53dbb6",
      "#0ca486",
      "#00735f",
      "#16bd94",
      "#5eeabc",
      "#009877",
    ],
    coin: ["#2ddba4", "#0dc28d", "#05a379", "#008165", "#006758"],
    bevel: ["#04604e", "#0a7c60", "#048a70", "#4adfb4", "#91ffdc"],
    light: "#d5fff1",
    dark: "#005749",
    shadow: "#003932",
    stamp: ["#f9fff8", "#dafdf1", "#a1e6ce", "#5ec4aa", "#299679"],
  },
  gold: {
    edge: [
      "#e2a359",
      "#885123",
      "#9e622a",
      "#d69941",
      "#fff0a6",
      "#ffcf79",
      "#82421b",
      "#975a2a",
      "#b87925",
      "#7e4522",
      "#ce9c4a",
    ],
    rim: [
      "#ffe2a1",
      "#fff9cd",
      "#f3bf65",
      "#c28b40",
      "#ac7128",
      "#eca83f",
      "#ffeeb5",
      "#dc9a3e",
    ],
    coin: ["#ffe396", "#ffdb79", "#ffcc5f", "#f3b646", "#e8a345"],
    bevel: ["#a76523", "#c77826", "#df972f", "#ffe090", "#fffbc0"],
    light: "#fffae7",
    dark: "#be802f",
    shadow: "#734423",
    stamp: ["#fff9db", "#fff1b8", "#ffda72", "#f7b950", "#af682c"],
  },
  silver: {
    edge: [
      "#e3eeee",
      "#6d9294",
      "#3b585d",
      "#608387",
      "#a9c6c5",
      "#e0f1ee",
      "#405960",
      "#2b484f",
      "#648482",
      "#607e7c",
      "#a3cac4",
    ],
    rim: [
      "#eff8f6",
      "#fff",
      "#cfdee2",
      "#9cb8b7",
      "#708f88",
      "#cadfda",
      "#faffff",
      "#9db8b8",
    ],
    coin: ["#f7fffd", "#f1f9f7", "#c8e1dc", "#adcac6", "#94b7af"],
    bevel: ["#739591", "#92b3ae", "#aac7c5", "#dbf0ed", "#e7fffb"],
    light: "#fff",
    dark: "#779793",
    shadow: "#3b5f5d",
    stamp: ["#fff", "#f2fffb", "#d7eeed", "#b7d4cf", "#8fa9aa"],
  },
};

const coins = [
  {
    id: "gold",
    x: 108,
    y: 146,
    roll: 151,
    size: 0.49,
    yaw: 42,
    swing: 7,
    angle: -14,
    time: 7,
  },
  {
    id: "emerald",
    x: 288,
    y: 223,
    roll: 16,
    size: 1,
    yaw: 29,
    swing: 4,
    angle: -12,
    time: 9,
  },
  {
    id: "silver",
    x: 474,
    y: 317,
    roll: 25,
    size: 0.58,
    yaw: 46,
    swing: 6,
    angle: 14,
    time: 8,
  },
];

const radius = 164;
const depth = 42;

function stamp(id, { stamp, dark, shadow, light }, angle) {
  const relief = bands.map(({ shape }) => shape).join("");
  const fills = [
    gradient(`${id}-foot`, stamp.slice(1), [0.5, 0.95, 0.35, 0.35]),
    gradient(`${id}-top`, stamp, [0.1, 0.6, 1, 0.5]),
    gradient(
      `${id}-fold`,
      [stamp[1], stamp[0], stamp[0], stamp[1], stamp[2]],
      [0.38, 0, 0.6, 1],
    ),
  ].join("");
  const paths = bands
    .map(
      ({ name, shape }) =>
        `<path d="${shape}" fill="url(#${id}-${name})" stroke="${light}" stroke-opacity=".45" stroke-width=".35"/>`,
    )
    .join("");
  return `<defs>${fills}<path id="${id}-relief" d="${relief}"/></defs>
<g transform="rotate(${angle}) scale(1.94) translate(-50 -50)">
<use href="#${id}-relief" fill="${shadow}" opacity=".32" x="-3.3" y="4.3"/>
<use href="#${id}-relief" fill="${dark}" x="-2.8" y="3.8"/>
<use href="#${id}-relief" fill="${stamp[4]}" x="-2.2" y="3.1"/>
<use href="#${id}-relief" fill="${stamp[3]}" x="-1.7" y="2.1"/>
<use href="#${id}-relief" fill="${stamp[2]}" x="-.9" y="1.1"/>
${paths}
</g>`;
}

function face(id, m, angle) {
  const spacing = (r, width) => round((2 * Math.PI * r) / 120 - width);
  return `<circle r="${radius}" fill="${m.dark}"/>
<circle r="${radius - 1}" fill="url(#${id}-rim)"/>
<circle r="${radius - 3}" fill="none" stroke="${m.light}" stroke-opacity=".58" stroke-width="1.2"/>
<circle r="${radius - 10}" fill="url(#${id}-bevel)"/>
<circle r="${radius - 15}" fill="url(#${id}-coin)"/>
<circle r="${radius - 28}" fill="none" stroke="${m.dark}" stroke-width="5" stroke-dasharray="1.7 ${spacing(radius - 28, 1.7)}" opacity=".42"/>
<circle r="${radius - 29}" fill="none" stroke="${m.light}" stroke-width="5" stroke-dasharray="1.6 ${spacing(radius - 29, 1.6)}" opacity=".5" transform="rotate(.8)"/>
${stamp(id, m, angle)}`;
}

// The projected grooves get closer together at the tangent of the cylinder.
function milling() {
  let seams = "";
  for (let i = 0; i < 65; i++) {
    const angle = Math.PI * ((i + 0.5) / 65 - 0.5);
    const half = Math.PI / 320;
    const y = round(radius * Math.sin(angle - half));
    const h = round(radius * Math.sin(angle + half) - y);
    seams += `M-${radius} ${y}h${radius + depth}v${h}h-${radius + depth}Z`;
  }
  return `<path id="grooves" d="${seams}"/>`;
}

function coin({ id, x, y, roll, size, yaw, swing, angle, time }) {
  const m = materials[id];
  const frames = [
    [0, yaw],
    [26, yaw - swing],
    [72, yaw + swing],
    [100, yaw],
  ];
  let styles = "";
  function plane(part, matrix, body) {
    const name = id + part;
    styles += motion(
      name,
      time,
      frames.map(([at, a]) => [at, matrix(a)]),
    );
    return `<g class="${name}" transform="matrix(${matrix(yaw).join(" ")})">${body}</g>`;
  }
  const rear = plane(
    "Rear",
    (a) => project([0, 0, -depth / 2], a, 0),
    `
  <circle r="${radius}" fill="url(#${id}-edge)"/>
  <g clip-path="url(#disk)">
    <use href="#grooves" fill="${m.shadow}" opacity=".55"/>
    <use href="#grooves" fill="${m.light}" opacity=".26" y="1.7"/>
  </g>`,
  );
  const wall = plane(
    "Wall",
    (a) => [round(Math.sin(rad(a))), 0, 0, 1, 0, 0],
    `<rect x="-${depth / 2}" y="-${radius}" width="${depth}" height="${2 * radius}" fill="url(#${id}-edge)"/>`,
  );
  const front = plane(
    "Face",
    (a) => project([0, 0, depth / 2], a, 0),
    face(id, m, angle - roll),
  );
  return {
    styles,
    paint: paint(id, ["edge", "coin", "rim", "bevel"]),
    art: `<g transform="translate(${x} ${y}) rotate(${roll}) scale(${size})">${rear}${wall}${front}</g>`,
  };
}

function paint(id, keys) {
  return keys
    .map((key) =>
      gradient(
        `${id}-${key}`,
        materials[id][key],
        key === "edge" ? [0, 0, 0, 1] : [0.19, 0.04, 0.77, 1],
      ),
    )
    .join("");
}

const disk = `<clipPath id="disk"><circle r="${radius}"/></clipPath>`;

export function single(id) {
  const settings = coins.find((item) => item.id === id);
  const { paint, art } = coin({ ...settings, x: 190, y: 185, size: 1 });
  return svg(380, 370, `Refercent ${id} coin`, "", disk + milling() + paint, art);
}

// The split coin on the home page clips two of these faces, so they have no tilt.
export function flat(id) {
  const size = 2 * radius;
  return svg(
    size,
    size,
    `Refercent ${id} coin face`,
    "",
    paint(id, ["coin", "rim", "bevel"]),
    `<g transform="translate(${radius} ${radius})">${face(id, materials[id], 0)}</g>`,
  );
}

export function hero() {
  const objects = coins.map(coin);
  const ambient =
    '<radialGradient id="ambient"><stop stop-color="#082c22" stop-opacity=".16"/><stop offset="1" stop-color="#082c22" stop-opacity="0"/></radialGradient>';
  const defs = `${disk}${ambient}${milling()}${objects.map((o) => o.paint).join("")}`;
  const styles = objects.map((o) => o.styles).join("");
  const art =
    `<g fill="url(#ambient)">
  <ellipse cx="284" cy="424" rx="175" ry="23"/>
  <ellipse cx="469" cy="431" rx="90" ry="17"/>
</g>\n` + objects.map((o) => o.art).join("\n");
  return svg(600, 480, "Refercent coins", styles, defs, art);
}
