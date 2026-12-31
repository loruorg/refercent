import { gradient, motion, project, svg } from "./geometry.mjs";

// The return folds over the top band. Its depth increases towards the left foot.
export const bands = [
  {
    name: "foot",
    plane: [0, 0, -8],
    shape: "M40 47H64L94 87Q99 94 91 94H71Q62 94 57 87L35 56Z",
    tones: ["#002f32", "#006454", "#009375"],
    light: [0.48, 0.44, 0.8, 1],
  },
  {
    name: "top",
    plane: [0.12, 0, -3.36],
    shape: "M9 6H66Q73 6 78 8C92 17 88 29 70 33H31Q23 33 17 27L5 13Q0 6 9 6Z",
    tones: ["#00b786", "#008667", "#00453f"],
    light: [0, 0.17, 0.9, 0.48],
  },
  {
    name: "fold",
    plane: [-0.22, 0, 6.16],
    shape:
      "M5 87V61Q5 50 18 46L66 33C80 29 91 18 78 8C91 12 98 22 95 36Q92 52 75 57L38 67Q33 68 33 73V87Q33 94 26 94H12Q5 94 5 87Z",
    tones: ["#00a579", "#00c78c", "#029474", "#006c5b"],
    light: [0.85, 0.08, 0.18, 1],
  },
];

export function mark(animated) {
  const poses = [
    [0, 0, 0],
    [32, 5.6, -2],
    [64, -5, 1.8],
    [87, 0, 0],
    [100, 0, 0],
  ];
  const styles = animated
    ? bands
        .map(({ name, plane }) =>
          motion(
            name,
            7,
            poses.map(([at, y, p]) => [at, project(plane, y, p)]),
          ),
        )
        .join("")
    : "";
  const defs = bands
    .map(({ name, tones, light }) => gradient(name, tones, light))
    .join("");
  const art = bands
    .map(({ name, shape }) => {
      const moving = animated ? ` class="${name}"` : "";
      return `<g${moving}><path transform="translate(-50 -50)" fill="url(#${name})" d="${shape}"/></g>`;
    })
    .join("\n");
  const dark =
    "#fold stop:last-child{stop-color:#039f81}#foot stop:last-child{stop-color:#14c291}#top stop:first-child{stop-color:#26e3ae}";
  return svg(
    100,
    100,
    "Refercent",
    styles,
    defs,
    `<g transform="translate(50 50)">${art}</g>`,
    dark,
  );
}
