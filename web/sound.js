// A piano note for every hop, made in the browser. Each hop of a packet is one
// note higher than the last, starting from an octave picked for that packet.
// Nodes reached by the same number of hops play a chord.

// Steps of a pentatonic scale, in which any notes sound fine together.
const SCALE = [0, 2, 4, 7, 9];
// Middle C. Anything deeper sounds muddy, and is lost on a phone.
const LOWEST_HZ = 261.63;
const OCTAVES = 3;
// Long routes stay on the last note, as higher ones would get shrill.
const HIGHEST = OCTAVES * SCALE.length;
// Steps of the scale to add for each further node at the same hop. They are all
// different notes, and the first few make the chord.
const CHORD = [0, 2, 4, 1, 3];
// High notes carry further, so each octave is played softer.
const SOFTER = 0.8;

const LONG = { seconds: 2.8, gain: 0.17 };
const SHORT = { seconds: 0.5, gain: 0.08 };
const TOUCH = { advert: LONG, 'group-text': LONG, 'group-data': LONG, text: LONG };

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
const MAX_NOTES = 24;
// Copies of a packet reach several nodes at once, which is one note, not many.
const REPEAT_SECONDS = 0.06;

export class Sound {
  // Starts off, as browsers allow sound only after a press.
  constructor(button) {
    this.button = button;
    this.level = 0;
    this.playing = 0;
    this.last = new Map();
    // For each packet, its octave and how many nodes each hop reached so far.
    this.tunes = new WeakMap();
    this.label();
    button.addEventListener('click', () => this.next());
  }

  next() {
    this.level = (this.level + 1) % LEVELS.length;
    this.label();
    if (!this.context) this.start();
    const { context } = this;
    this.setVolume(LEVELS[this.level][1]);
    if (!this.level) {
      context.suspend();
      return;
    }
    context
      .resume()
      // So that the level can be judged at once.
      .then(() => this.hop({ type: 'text' }, 0))
      .catch(console.error);
  }

  // Silences even the notes still ringing, or lets them be heard again.
  hush(on) {
    if (this.context) this.setVolume(on ? 0 : LEVELS[this.level][1]);
  }

  setVolume(volume) {
    this.output.gain.setTargetAtTime(volume, this.context.currentTime, 0.03);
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
  hop(packet, step) {
    if (!this.level || this.context.state !== 'running' || this.playing >= MAX_NOTES) return;
    if (!this.tunes.has(packet)) {
      this.tunes.set(packet, { octave: Math.floor(Math.random() * OCTAVES), reached: new Map() });
    }
    const { octave, reached } = this.tunes.get(packet);
    const branch = reached.get(step) ?? 0;
    reached.set(step, branch + 1);
    const { seconds, gain } = TOUCH[packet.type] ?? SHORT;
    let note = Math.min(octave * SCALE.length + step, HIGHEST) + CHORD[branch % CHORD.length];
    if (note > HIGHEST) note -= SCALE.length;
    const now = this.context.currentTime;
    if (now - (this.last.get(note) ?? -Infinity) < REPEAT_SECONDS) return;
    this.last.set(note, now);
    const semitones = 12 * Math.floor(note / SCALE.length) + SCALE[note % SCALE.length];
    this.strike(LOWEST_HZ * 2 ** (semitones / 12), seconds, gain * SOFTER ** octave);
  }

  strike(pitch, seconds, gain) {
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
