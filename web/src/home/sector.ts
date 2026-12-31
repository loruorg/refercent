export const radius = 164;

const point = (turn: number) => {
  const angle = (turn - 0.25) * 2 * Math.PI;
  return (radius * Math.cos(angle)).toFixed(2) + ' ' + (radius * Math.sin(angle)).toFixed(2);
};

// Turns run clockwise from the top of the coin, from 0 to 1.
function sector(from: number, to: number) {
  if (to - from >= 1) return `M0 ${-radius}A${radius} ${radius} 0 1 1 -0.01 ${-radius}Z`;
  if (to <= from) return 'M0 0Z';
  const large = to - from > 0.5 ? 1 : 0;
  return `M0 0L${point(from)}A${radius} ${radius} 0 ${large} 1 ${point(to)}Z`;
}

export function split(rate: number, pull = 16) {
  const share = rate / 100;
  const angle = (share / 2 - 0.25) * 2 * Math.PI;
  const distance = share === 1 ? 0 : pull;
  return {
    share: sector(0, share),
    rest: sector(share, 1),
    x: distance * Math.cos(angle),
    y: distance * Math.sin(angle),
  };
}
