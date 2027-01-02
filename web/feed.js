// The list of recent packets. Every copy of a packet shares one row.

import { TYPES, colorOf, dot, icon, nextColor } from '/key.js';

const KEPT = 600;
const SHOWN = 60;
const MINUTE = 60 * 1000;

const clock = new Intl.DateTimeFormat([], { hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false });
export const clockTime = (time) => clock.format(time);

const ROUTE_FONT = "14px 'Instrument Sans', system-ui, sans-serif";
// Each route gets this much room, used or not, so that rows line up. The
// style sheet reserves the same.
const ROUTE_LINES = 2;
const MORE_PADDING = 14;
const ruler = document.createElement('canvas').getContext('2d');

const plural = (n, word) => `${n} ${word}${n === 1 ? '' : 's'}`;

export class Feed {
  // `pick` is called with a node or name that was pressed, and `replay` with a
  // packet to play again, or to stop.
  constructor(list, nodes, { pick, replay }) {
    Object.assign(this, { list, nodes, pick, replay });
    this.clear();
    // How much of a route fits on its line depends on the width.
    new ResizeObserver(() => this.refresh()).observe(list);
  }

  clear() {
    this.packets = new Map();
    this.list.replaceChildren();
  }

  // Adds a reception to its packet, and returns the packet.
  add(reception) {
    let packet = this.packets.get(reception.packet);
    if (!packet) {
      packet = { type: reception.type, color: nextColor(), time: reception.time, copies: [], observers: new Set() };
      packet.row = document.createElement('li');
      this.packets.set(reception.packet, packet);
      this.list.prepend(packet.row);
      if (this.list.children.length > SHOWN) this.list.lastElementChild.remove();
      if (this.packets.size > KEPT) this.packets.delete(this.packets.keys().next().value);
    }
    packet.copies.push(reception);
    packet.observers.add(reception.observer);
    // The longest way it is known to have come, or else has left to go.
    const best = packet.best;
    if (!best || reception.done > best.done || (!best.done && reception.hops.length > best.hops.length)) {
      packet.best = reception;
    }
    this.render(packet);
    return packet;
  }

  // Draws every row again, after the colors or node names changed.
  refresh() {
    for (const packet of this.packets.values()) if (packet.row.isConnected) this.render(packet);
  }

  render(packet) {
    const { best } = packet;
    const head = document.createElement('div');
    head.className = 'head';
    const name = document.createElement('b');
    name.textContent = TYPES[packet.type][0];
    const time = document.createElement('time');
    time.dateTime = new Date(packet.time).toISOString();
    time.textContent = clockTime(packet.time);
    head.append(dot(colorOf(packet)), name, this.summary(packet), time);
    if (best.hops.length) head.append(this.replayButton(packet));
    const route = document.createElement('p');
    route.className = 'route';
    this.writeRoute(route, packet);
    packet.row.replaceChildren(head, route);
  }

  replayButton(packet) {
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'replay';
    const playing = this.replayed === packet;
    button.title = playing ? 'Stop' : 'Play again';
    button.setAttribute('aria-label', `${button.title}: ${this.titleOf(packet)}`);
    button.append(icon(playing ? 'M4 4h8v8H4z' : 'M4 2.5v11l9-5.5z'));
    button.addEventListener('click', () => this.replay(packet));
    return button;
  }

  titleOf(packet) {
    return `${TYPES[packet.type][0]}, ${clockTime(packet.time)}`;
  }

  // Marks the row of the packet being played again, or none.
  markReplayed(packet) {
    const before = this.replayed;
    this.replayed = packet;
    for (const changed of [before, packet]) {
      if (!changed) continue;
      changed.row.classList.toggle('replayed', changed === packet);
      this.render(changed);
    }
  }

  summary({ best, observers }) {
    const summary = document.createElement('span');
    summary.textContent = this.summaryText(best, observers);
    return summary;
  }

  summaryText(best, observers) {
    // An advert's first hop is the sender, which relays nothing.
    const relays = best.done - (best.type === 'advert' && best.done ? 1 : 0);
    const parts = [];
    if (best.route === 'direct') parts.push(`${best.hops.length - best.done} to go`);
    else if (best.route === 'trace') parts.push(`${best.done} of ${plural(best.hops.length, 'hop')}`);
    else parts.push(plural(relays, 'hop'));
    if (observers.size > 1) parts.push(`${observers.size} observers`);
    return parts.join(', ');
  }

  // A route too long for its lines leaves out hops before the last one, and
  // has a button to show them.
  writeRoute(element, packet) {
    const { route, hops, done, sender } = packet.best;
    const from = sender === null ? [] : [this.pickable(`“${sender}”`, { name: sender })];
    if (!hops.length) {
      const text = route === 'direct' ? 'On its last hop' : 'Straight from the sender';
      element.append(...(from.length ? [this.chunk([...from, this.link(', directly')])] : [text]));
      return;
    }
    const last = hops.length - 1;
    const chunks = hops.map((hop, index) => {
      const parts = [this.hopName(hop)];
      if (!index && route === 'direct' && !done) parts.unshift(this.link('Next: '));
      if (index < last) parts.push(this.link(route === 'trace' && index + 1 === done ? ' ⋯ ' : ' › '));
      return this.chunk(parts);
    });
    // Quoted, as nothing proves the name on a message.
    if (from.length) chunks.unshift(this.chunk([...from, this.link(' › ')]));
    const end = chunks.length - 1;
    let shown = chunks;
    for (let hidden = 1; !packet.open && hidden < last && !this.fits(shown); hidden += 1) {
      shown = [
        ...chunks.slice(0, end - hidden),
        this.chunk([this.more(packet, hidden), this.link(' › ')]),
        chunks[end],
      ];
    }
    element.append(...shown);
  }

  // Whether the chunks fit in the lines a route has. A line only breaks
  // between chunks.
  fits(chunks) {
    const room = this.list.clientWidth;
    ruler.font = ROUTE_FONT;
    let lines = 1;
    let used = 0;
    for (const chunk of chunks) {
      const padding = chunk.querySelector('.more') ? MORE_PADDING : 0;
      const width = Math.min(room, Math.ceil(ruler.measureText(chunk.textContent).width) + padding);
      if (used + width > room) {
        lines += 1;
        used = 0;
      }
      used += width;
    }
    return lines <= ROUTE_LINES;
  }

  more(packet, hidden) {
    const more = document.createElement('button');
    more.type = 'button';
    more.className = 'more';
    more.textContent = `+${hidden}`;
    more.setAttribute('aria-label', `Show ${plural(hidden, 'more repeater')}`);
    more.addEventListener('click', () => {
      packet.open = true;
      this.render(packet);
    });
    return more;
  }

  chunk(parts) {
    const chunk = document.createElement('span');
    chunk.className = 'chunk';
    chunk.append(...parts);
    return chunk;
  }

  link(text) {
    const link = document.createElement('span');
    link.className = 'link';
    link.textContent = text;
    return link;
  }

  hopName(hop) {
    if (hop.kind === 'node') {
      return this.pickable(this.nodes.get(hop.key)?.name ?? hop.key.slice(0, 8), { node: hop.key });
    }
    const name = document.createElement('span');
    name.className = 'gap';
    name.textContent = hop.kind === 'unknown' ? `unknown ${hop.hash}` : `one of ${hop.matches} (${hop.hash})`;
    return name;
  }

  // A name that filters by itself when pressed.
  pickable(text, choice) {
    const name = document.createElement('button');
    name.type = 'button';
    name.className = 'name';
    name.textContent = text;
    // In case the line is too short for it.
    name.title = text;
    name.addEventListener('click', () => this.pick(choice));
    return name;
  }

  // Different packets in the minute up to `now`.
  perMinute(now) {
    let count = 0;
    for (const { time } of this.packets.values()) if (time > now - MINUTE && time <= now) count += 1;
    return count;
  }
}
