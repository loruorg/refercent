const storage = 'refercent.sound';

// Each voice is [wave, start Hz, end Hz, delay s, length s, gain].
type Voice = [OscillatorType, number, number, number, number, number];
const sounds = {
  tap: [['sine', 620, 420, 0, 0.05, 0.05]],
  open: [
    ['sine', 392, 440, 0, 0.09, 0.035],
    ['sine', 587, 660, 0.04, 0.12, 0.03],
  ],
  close: [['sine', 520, 340, 0, 0.09, 0.03]],
  copy: [
    ['triangle', 1320, 1320, 0, 0.03, 0.035],
    ['triangle', 1760, 1760, 0.06, 0.05, 0.035],
  ],
  done: [
    ['sine', 659, 659, 0, 0.16, 0.045],
    ['sine', 988, 988, 0.08, 0.3, 0.045],
    ['sine', 1976, 1976, 0.08, 0.18, 0.01],
  ],
  // The partials of a struck disk are not harmonic. That makes this a coin and not a bell.
  coin: [
    ['sine', 2210, 2205, 0, 0.32, 0.03],
    ['sine', 3480, 3470, 0, 0.24, 0.022],
    ['sine', 5290, 5270, 0, 0.14, 0.014],
    ['sine', 2630, 2624, 0.09, 0.42, 0.028],
    ['sine', 4140, 4130, 0.09, 0.3, 0.018],
  ],
  error: [
    ['triangle', 233, 220, 0, 0.1, 0.07],
    ['triangle', 185, 174, 0.11, 0.16, 0.07],
  ],
} satisfies Record<string, Voice[]>;
export type Sound = keyof typeof sounds;

let context: AudioContext | undefined;
let last = 0;
let enabled = saved();

// Some private windows block storage. The choice then lasts until the page closes.
function saved() {
  try {
    return localStorage.getItem(storage) !== 'off';
  } catch {
    return true;
  }
}

function emit(voices: Voice[]) {
  // Browsers block audio until the visitor acts, and some have no audio device.
  if (!enabled || !navigator.userActivation?.hasBeenActive) return;
  try {
    context ??= new AudioContext();
    if (context.state === 'suspended') void context.resume().catch(() => undefined);
    for (const [wave, from, to, delay, length, volume] of voices) {
      const start = context.currentTime + delay;
      const tone = new OscillatorNode(context, { type: wave, frequency: from });
      const level = new GainNode(context, { gain: 0 });
      tone.frequency.exponentialRampToValueAtTime(to, start + length);
      level.gain.setValueAtTime(0, start);
      level.gain.linearRampToValueAtTime(volume, start + 0.004);
      level.gain.exponentialRampToValueAtTime(0.0001, start + length);
      tone.connect(level).connect(context.destination);
      tone.start(start);
      tone.stop(start + length + 0.02);
    }
  } catch {
    context = undefined;
  }
}

export function play(name: Sound) {
  last = performance.now();
  emit(sounds[name]);
}

// A slider can fire on each frame. The pitch follows its position from 0 to 1.
export function tick(position: number) {
  const now = performance.now();
  if (now - last < 32) return;
  last = now;
  const pitch = 520 * 2 ** (position * 1.5);
  emit([['triangle', pitch, pitch * 0.94, 0, 0.028, 0.035]]);
}

export function bindSoundToggles() {
  const toggles = document.querySelectorAll<HTMLButtonElement>('button.sound');
  const show = () => {
    for (const item of toggles) item.setAttribute('aria-pressed', String(enabled));
  };
  for (const item of toggles) {
    item.addEventListener('click', () => {
      enabled = !enabled;
      try {
        localStorage.setItem(storage, enabled ? 'on' : 'off');
      } catch (error) {
        console.warn('The sound choice was not saved.', error);
      }
      show();
      play('done');
    });
  }
  window.addEventListener('storage', () => {
    enabled = saved();
    show();
  });
  show();
}
