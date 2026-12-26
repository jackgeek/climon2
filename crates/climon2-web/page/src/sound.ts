// The sound of the bell (bell.ts): a short, soft tone that the browser makes
// from numbers (Web Audio). It is no file, so nothing is fetched for it and
// the page's content security policy allows no new source.
import type { Sound } from "./bell";

/** How high the tone is, in Hz, and how loud at most, from 0 to 1. */
const PITCH = 880;
const LOUD = 0.2;
/** How long it takes to come and to be gone, in seconds of the browser's sound clock. */
const COMES = 0.01;
const GONE = 0.3;
/** What it fades to: a volume that falls evenly to the ear never reaches 0. */
const SILENT = 0.0001;

/** The sound, for as long as the page has the bell on. Undefined in a browser that has no Web Audio, or gives the page none. */
export function sound(): Sound | undefined {
  const context = made();
  if (!context) {
    return undefined;
  }
  return {
    get ready() {
      return context.state === "running";
    },
    wakes: () => void context.resume().catch(() => {}),
    plays() {
      const { currentTime: now, destination } = context;
      const [tone, volume] = [context.createOscillator(), context.createGain()];
      tone.frequency.value = PITCH;
      volume.gain.setValueAtTime(SILENT, now);
      volume.gain.exponentialRampToValueAtTime(LOUD, now + COMES);
      volume.gain.exponentialRampToValueAtTime(SILENT, now + GONE);
      tone.connect(volume).connect(destination);
      tone.start(now);
      tone.stop(now + GONE);
    },
    close: () => void context.close().catch(() => {}),
  };
}

function made(): AudioContext | undefined {
  try {
    return new AudioContext();
  } catch {
    return undefined;
  }
}
