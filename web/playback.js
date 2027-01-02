// What moment is on screen: now, or some time in the past.
//
// The copies of a flood are heard many seconds apart. To show them all at once,
// fanning out, the map runs a while behind: by the time a packet is shown, its
// other copies are in too. Without that, each copy is shown as it is heard.
//
// A replay reads the same packets back from the server, until it catches up.

// Longer than nearly every flood takes to spread.
export const FAN_OUT_MS = 45 * 1000;
const CAUGHT_UP_MS = 1000;
// A tab in the background gets no frames. After this long, start over.
const AWAY_MS = 5000;
const QUEUE_MAX = 2000;
const SEEN_MAX = 10000;
export const SPEEDS = [1, 4, 15, 60];

export class Playback {
  // `show` animates one reception, `fill` lists older ones without animating.
  constructor({ load, show, fill, changed, failed, serverNow, fanOut }) {
    Object.assign(this, { load, show, fill, changed, failed, serverNow });
    this.hold = fanOut ? FAN_OUT_MS : 0;
    this.live = true;
    this.paused = false;
    this.speed = 1;
    // Receptions to show when their time comes, oldest first.
    this.queue = [];
    // Live receptions that came in during a replay.
    this.waiting = [];
    // What was queued before, as the server can send the same one again.
    this.seen = new Set();
    // Goes up on every jump, so that answers to older requests are dropped.
    this.jump = 0;
  }

  get fanOut() {
    return this.hold > 0;
  }

  // The latest moment that can be shown.
  edge() {
    return this.serverNow() - this.hold;
  }

  now() {
    return this.live ? this.edge() : this.time;
  }

  async setFanOut(on) {
    this.hold = on ? FAN_OUT_MS : 0;
    await this.reload();
  }

  receive(reception) {
    if (this.live) {
      this.add([reception]);
      return;
    }
    this.waiting.push(reception);
    if (this.waiting.length > QUEUE_MAX) this.waiting.shift();
  }

  // Queues what is new, and returns how many that were.
  add(receptions) {
    const fresh = receptions.filter(({ id }) => !this.seen.has(id));
    for (const { id } of fresh) this.seen.add(id);
    for (const id of this.seen) {
      if (this.seen.size <= SEEN_MAX) break;
      this.seen.delete(id);
    }
    this.queue.push(...fresh);
    if (this.queue.length > QUEUE_MAX) this.queue.splice(0, this.queue.length - QUEUE_MAX);
    return fresh.length;
  }

  async goLive() {
    this.live = true;
    this.paused = false;
    this.waiting = [];
    await this.fillTo(this.edge());
  }

  async seek(time) {
    if (time > this.edge() - CAUGHT_UP_MS) {
      await this.goLive();
      return;
    }
    this.live = false;
    this.time = time;
    await this.fillTo(time);
  }

  // Fetches what is on screen again, without moving in time.
  async reload() {
    if (this.live) await this.goLive();
    else await this.seek(this.time);
  }

  togglePause() {
    if (this.live) {
      this.time = this.edge();
      this.loadedTo = this.serverNow();
      this.live = false;
    }
    this.paused = !this.paused;
    this.changed();
  }

  nextSpeed() {
    this.speed = SPEEDS[(SPEEDS.indexOf(this.speed) + 1) % SPEEDS.length];
    this.changed();
  }

  // Lists the packets up to `time`, and queues the ones that start after it.
  async fillTo(time) {
    const jump = ++this.jump;
    this.queue = [];
    this.seen.clear();
    this.loading = true;
    this.loadedTo = Math.floor(Math.min(time + this.hold, this.serverNow()));
    this.changed();
    const before = this.live ? this.serverNow() + CAUGHT_UP_MS : this.loadedTo;
    const page = await this.request(`before=${Math.ceil(before)}`);
    if (jump !== this.jump) return;
    this.loading = false;
    if (!page) return;
    // Live ones may have come in meanwhile.
    const meanwhile = this.queue;
    this.queue = [];
    this.seen.clear();
    this.add([...page.receptions.reverse(), ...meanwhile]);
    const started = new Set(this.queue.filter((reception) => reception.time <= time).map(({ packet }) => packet));
    this.fill(this.queue.filter(({ packet }) => started.has(packet)));
    this.queue = this.queue.filter(({ packet }) => !started.has(packet));
  }

  async request(query) {
    try {
      return await this.load(query);
    } catch (error) {
      this.failed(error);
      return null;
    }
  }

  // Moves on by `elapsed` real milliseconds.
  tick(elapsed) {
    if (this.paused || this.loading) return;
    if (elapsed > AWAY_MS) {
      if (this.live) this.goLive();
      return;
    }
    if (this.live) {
      this.release(this.edge());
      return;
    }
    // Further than this, copies could be missing.
    const limit = this.loadedTo - this.hold;
    this.time = Math.max(this.time, Math.min(this.time + elapsed * this.speed, limit));
    this.release(this.time);
    if (this.time < limit) return;
    if (this.time > this.edge() - CAUGHT_UP_MS) this.catchUp();
    else this.loadMore();
  }

  // Shows what is due up to `time`. The first copy of a packet brings the rest.
  release(time) {
    while (this.queue.length && this.queue[0].time <= time) {
      const first = this.queue.shift();
      const isCopy = (other) => other.packet === first.packet && other.time <= first.time + this.hold;
      const copies = this.fanOut ? this.queue.filter(isCopy) : [];
      if (copies.length) this.queue = this.queue.filter((other) => !isCopy(other));
      for (const reception of [first, ...copies]) this.show(reception);
    }
  }

  async loadMore() {
    const { jump } = this;
    this.loading = true;
    const to = Math.floor(this.serverNow());
    const page = await this.request(`from=${Math.floor(this.loadedTo)}&to=${to}`);
    if (jump !== this.jump) return;
    this.loading = false;
    if (!page) {
      this.paused = true;
      this.changed();
      return;
    }
    const { receptions, more } = page;
    const added = this.add(receptions);
    // A full page may stop partway through a millisecond, so read it again.
    this.loadedTo = more ? receptions.at(-1).time : to;
    // A whole page within one millisecond would otherwise never move on.
    if (more && !added) this.loadedTo += 1;
  }

  catchUp() {
    this.live = true;
    this.speed = 1;
    this.add(this.waiting.filter(({ time }) => time >= this.loadedTo));
    this.waiting = [];
    this.changed();
  }
}
