// What moment is on screen: now, or some time in the past.
//
// Live packets are shown as they arrive. A replay reads the same packets back
// from the server and shows each when its time comes, until it catches up.

const CAUGHT_UP_MS = 1000;
const WAITING_MAX = 2000;
export const SPEEDS = [1, 4, 15, 60];

export class Playback {
  // `show` animates one reception, `fill` lists older ones without animating.
  constructor({ load, show, fill, changed, failed, serverNow }) {
    Object.assign(this, { load, show, fill, changed, failed, serverNow });
    this.live = true;
    this.paused = false;
    this.speed = 1;
    // Live receptions that came in during a replay.
    this.waiting = [];
    // Goes up on every jump, so that answers to older requests are dropped.
    this.jump = 0;
  }

  now() {
    return this.live ? this.serverNow() : this.time;
  }

  receive(reception) {
    if (this.live) {
      this.show(reception);
      return;
    }
    this.waiting.push(reception);
    if (this.waiting.length > WAITING_MAX) this.waiting.shift();
  }

  async goLive() {
    const jump = ++this.jump;
    this.live = true;
    this.paused = false;
    this.waiting = [];
    this.changed();
    await this.fillBefore(this.serverNow() + CAUGHT_UP_MS, jump);
  }

  async seek(time) {
    if (time > this.serverNow() - CAUGHT_UP_MS) {
      await this.goLive();
      return;
    }
    const jump = ++this.jump;
    this.startReplay(time);
    this.changed();
    await this.fillBefore(time, jump);
  }

  // Fetches what is on screen again, without moving in time.
  async reload() {
    if (this.live) {
      await this.goLive();
      return;
    }
    const jump = ++this.jump;
    this.startReplay(this.time);
    await this.fillBefore(this.time, jump);
  }

  startReplay(time) {
    this.live = false;
    this.time = time;
    this.queue = [];
    this.loadedTo = time;
    this.loading = false;
    this.seen = new Set();
  }

  togglePause() {
    if (this.live) {
      this.jump += 1;
      this.startReplay(this.serverNow());
    }
    this.paused = !this.paused;
    this.changed();
  }

  nextSpeed() {
    this.speed = SPEEDS[(SPEEDS.indexOf(this.speed) + 1) % SPEEDS.length];
    this.changed();
  }

  async fillBefore(time, jump) {
    const page = await this.request(`before=${Math.round(time)}`);
    if (page && jump === this.jump) this.fill(page.receptions.reverse());
  }

  async request(query) {
    try {
      return await this.load(query);
    } catch (error) {
      this.failed(error);
      return null;
    }
  }

  // Moves a replay on by `elapsed` real milliseconds.
  tick(elapsed) {
    if (this.live || this.paused) return;
    this.time = Math.min(this.time + elapsed * this.speed, this.loadedTo);
    while (this.queue.length && this.queue[0].time <= this.time) this.show(this.queue.shift());
    if (this.time < this.loadedTo || this.loading) return;
    if (this.time > this.serverNow() - CAUGHT_UP_MS) this.catchUp();
    else this.loadMore();
  }

  async loadMore() {
    const { jump, loadedTo: from } = this;
    this.loading = true;
    const to = Math.floor(this.serverNow());
    const page = await this.request(`from=${Math.floor(from)}&to=${to}`);
    if (jump !== this.jump) return;
    this.loading = false;
    if (!page) {
      this.paused = true;
      this.changed();
      return;
    }
    const { receptions, more } = page;
    this.queue = receptions.filter(({ id }) => !this.seen.has(id));
    this.seen = new Set(receptions.map(({ id }) => id));
    // A full page may stop partway through a millisecond, so read it again.
    this.loadedTo = more ? receptions.at(-1).time : to;
    // A whole page within one millisecond would otherwise never move on.
    if (more && !this.queue.length) this.loadedTo += 1;
  }

  catchUp() {
    this.live = true;
    this.speed = 1;
    const missed = this.waiting.filter(({ id, time }) => time >= this.loadedTo && !this.seen.has(id));
    this.waiting = [];
    missed.forEach((reception) => this.show(reception));
    this.changed();
  }
}
