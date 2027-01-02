// The chart of past activity, which is also how to pick a time.

const HOUR = 60 * 60 * 1000;
const BAR_PX = 6;
const REFRESH_MS = 30 * 1000;
const MAX_SLOTS = 400;
// How finely a time can be picked with the keyboard.
const STEPS = 1000;
// This close to the right end means now.
const LIVE_PX = 5;

export class Timeline {
  constructor({ root, playback, serverNow, load }) {
    Object.assign(this, { playback, serverNow, load });
    this.canvas = root.querySelector('#activity');
    this.head = root.querySelector('#playhead');
    this.seek = root.querySelector('#seek');
    this.span = HOUR;
    this.counts = [];
    this.end = serverNow();
    // The slider is for the keyboard and screen readers. Under a pointer it
    // would be off by up to half its handle, so the pointer is read directly.
    this.seek.addEventListener('input', () => this.drag(this.seek.value / STEPS));
    this.seek.addEventListener('change', () => this.drop());
    root.addEventListener('pointerdown', (e) => {
      if (e.button) return;
      e.preventDefault();
      root.setPointerCapture(e.pointerId);
      this.seek.focus({ preventScroll: true });
      this.drag(this.under(e));
    });
    root.addEventListener('pointermove', (e) => {
      if (root.hasPointerCapture(e.pointerId)) this.drag(this.under(e));
    });
    root.addEventListener('pointerup', () => this.drop());
    root.addEventListener('pointercancel', () => {
      this.dragging = false;
    });
    new ResizeObserver(() => this.refresh()).observe(this.canvas);
    setInterval(() => this.refresh(), REFRESH_MS);
  }

  // How far along the chart the pointer is, from 0 to 1.
  under({ clientX }) {
    const { left, right, width } = this.canvas.getBoundingClientRect();
    if (clientX > right - LIVE_PX) return 1;
    return Math.max(0, (clientX - left) / width);
  }

  drag(at) {
    this.dragging = true;
    this.at = at;
    this.moveHead(at);
    this.describe(this.picked());
  }

  drop() {
    if (!this.dragging) return;
    this.dragging = false;
    if (this.at === 1) this.playback.goLive();
    else this.playback.seek(this.picked());
  }

  picked() {
    return this.end - this.span * (1 - this.at);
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
