// A piano note for every hop, made in the browser. Each hop of a packet is one
// note higher than the last, and each kind of packet has its part of the piano.

// Steps of a pentatonic scale, in which any notes sound fine together.
const SCALE = [0, 2, 4, 7, 9];
const LOWEST_HZ = 130.81;
// Long routes stay on the last step, as higher ones would get shrill.
const MAX_STEP = 9;

// `start` is how many steps of the scale above the lowest note a packet starts.
const HIGH = { start: 10, seconds: 2.4, gain: 0.13 };
const MIDDLE = { start: 5, seconds: 3, gain: 0.17 };
const LOW = { start: 0, seconds: 3.4, gain: 0.2 };
const SHORT = { start: 5, seconds: 0.5, gain: 0.08 };
const PARTS = { advert: HIGH, 'group-text': MIDDLE, 'group-data': MIDDLE, text: LOW };

// What makes it a piano: a struck string also sounds at multiples of its pitch,
// each fainter and sooner gone than the one before. Being stiff, it sounds them
// slightly sharp, by `STIFFNESS`.
const OVERTONES = [1, 0.45, 0.25, 0.14, 0.07];
const STIFFNESS = 0.0004;

const LEVELS = [
  ['Sound off', 0],
  ['Sound low', 0.35],
  ['Sound high', 1],
];
const ATTACK = 0.004;
const MAX_NOTES = 16;
// Copies of a packet reach several nodes at once, which is one note, not many.
const REPEAT_SECONDS = 0.06;

export class Sound {
  // Starts off, as browsers allow sound only after a press.
  constructor(button) {
    this.button = button;
    this.level = 0;
    this.playing = 0;
    this.last = new Map();
    this.label();
    button.addEventListener('click', () => this.next());
  }

  next() {
    this.level = (this.level + 1) % LEVELS.length;
    this.label();
    if (!this.context) this.start();
    const { context } = this;
    this.output.gain.setTargetAtTime(LEVELS[this.level][1], context.currentTime, 0.03);
    if (!this.level) {
      context.suspend();
      return;
    }
    context
      .resume()
      // So that the level can be judged at once.
      .then(() => this.hop('group-text', 0))
      .catch(console.error);
  }

  label() {
    const [text] = LEVELS[this.level];
    this.button.dataset.level = this.level;
    for (const attribute of ['aria-label', 'title']) this.button.setAttribute(attribute, text);
  }

  start() {
    this.context = new AudioContext();
    this.output = this.context.createGain();
    this.output.gain.value = 0;
    // Keeps many notes at once from distorting.
    const limiter = this.context.createDynamicsCompressor();
    this.output.connect(limiter).connect(this.context.destination);
  }

  // Plays the note for a packet's hop number `step`, from 0.
  hop(type, step) {
    if (!this.level || this.context.state !== 'running' || this.playing >= MAX_NOTES) return;
    const part = PARTS[type] ?? SHORT;
    const note = part.start + Math.min(step, MAX_STEP);
    const now = this.context.currentTime;
    if (now - (this.last.get(note) ?? -Infinity) < REPEAT_SECONDS) return;
    this.last.set(note, now);
    const semitones = 12 * Math.floor(note / SCALE.length) + SCALE[note % SCALE.length];
    this.strike(LOWEST_HZ * 2 ** (semitones / 12), part);
  }

  strike(pitch, { seconds, gain }) {
    this.playing += 1;
    const strings = OVERTONES.map((loudness, i) => {
      const n = i + 1;
      const sharp = Math.sqrt(1 + STIFFNESS * n * n);
      return this.tone(pitch * n * sharp, gain * loudness, seconds / (1 + i / 2));
    });
    // The first one sounds the longest.
    strings[0].addEventListener('ended', () => {
      this.playing -= 1;
    });
  }

  tone(pitch, loudness, seconds) {
    const { context } = this;
    const now = context.currentTime;
    const source = context.createOscillator();
    source.frequency.value = pitch;
    const gain = context.createGain();
    gain.gain.setValueAtTime(0, now);
    gain.gain.linearRampToValueAtTime(loudness, now + ATTACK);
    gain.gain.exponentialRampToValueAtTime(0.0001, now + seconds);
    source.connect(gain).connect(this.output);
    source.addEventListener('ended', () => gain.disconnect());
    source.start(now);
    source.stop(now + seconds);
    return source;
  }
}
