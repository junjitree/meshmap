// The chart of past activity, which is also how to pick a time.

const HOUR = 60 * 60 * 1000;
const BAR_PX = 6;
const REFRESH_MS = 30 * 1000;
const MAX_SLOTS = 400;
// How finely a time can be picked.
const STEPS = 1000;

export class Timeline {
  constructor({ root, playback, serverNow, load }) {
    Object.assign(this, { playback, serverNow, load });
    this.canvas = root.querySelector('#activity');
    this.head = root.querySelector('#playhead');
    this.seek = root.querySelector('#seek');
    this.span = HOUR;
    this.counts = [];
    this.end = serverNow();
    this.seek.addEventListener('input', () => {
      this.dragging = true;
      this.moveHead(this.seek.value / STEPS);
      this.describe(this.picked());
    });
    this.seek.addEventListener('change', () => {
      this.dragging = false;
      if (Number(this.seek.value) === STEPS) playback.goLive();
      else playback.seek(this.picked());
    });
    new ResizeObserver(() => this.refresh()).observe(this.canvas);
    setInterval(() => this.refresh(), REFRESH_MS);
  }

  picked() {
    return this.end - this.span * (1 - this.seek.value / STEPS);
  }

  setHours(hours) {
    this.span = hours * HOUR;
    this.refresh();
  }

  async refresh() {
    const width = this.canvas.clientWidth;
    const slots = Math.min(MAX_SLOTS, Math.max(1, Math.floor(width / BAR_PX)));
    const end = Math.floor(this.serverNow());
    const { span } = this;
    const request = (this.request = (this.request ?? 0) + 1);
    const counts = await this.load(`from=${end - span}&to=${end}&slots=${slots}`);
    if (!counts || request !== this.request) return;
    this.counts = counts;
    if (!this.dragging) this.end = end;
    this.draw();
  }

  draw() {
    const { canvas, counts } = this;
    const ratio = devicePixelRatio || 1;
    canvas.width = Math.round(canvas.clientWidth * ratio);
    canvas.height = Math.round(canvas.clientHeight * ratio);
    const c = canvas.getContext('2d');
    const most = Math.max(...counts, 1);
    const width = canvas.width / counts.length;
    c.fillStyle = 'rgb(93 200 121 / 0.55)';
    counts.forEach((count, i) => {
      const height = (count / most) * (canvas.height - 4 * ratio);
      c.fillRect(i * width, canvas.height - height, Math.max(1, width - ratio), height);
    });
  }

  // Follows the time on screen.
  tick() {
    if (this.dragging) return;
    const { playback } = this;
    const at = playback.live ? 1 : 1 - (this.end - playback.now()) / this.span;
    const shown = Math.min(1, Math.max(0, at));
    const value = String(Math.round(shown * STEPS));
    if (this.seek.value !== value) this.seek.value = value;
    this.moveHead(shown);
    this.describe(playback.now());
  }

  moveHead(at) {
    this.head.style.left = `${at * 100}%`;
  }

  describe(time) {
    const text = new Date(time).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' });
    if (this.described !== text) this.seek.setAttribute('aria-valuetext', text);
    this.described = text;
  }
}
