// The list of recent packets. Every copy of a packet shares one row.

import { TYPES, colorOf, dot, nextColor } from '/key.js';

const KEPT = 600;
const SHOWN = 60;
const MINUTE = 60 * 1000;

const clock = new Intl.DateTimeFormat([], { hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false });
export const clockTime = (time) => clock.format(time);

const ROUTE_FONT = "14px 'Instrument Sans', system-ui, sans-serif";
const ruler = document.createElement('canvas').getContext('2d');

const plural = (n, word) => `${n} ${word}${n === 1 ? '' : 's'}`;

export class Feed {
  constructor(list, nodes) {
    this.list = list;
    this.nodes = nodes;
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
      packet = { type: reception.type, color: nextColor(), time: reception.time, copies: 0, observers: new Set() };
      packet.row = document.createElement('li');
      this.packets.set(reception.packet, packet);
      this.list.prepend(packet.row);
      if (this.list.children.length > SHOWN) this.list.lastElementChild.remove();
      if (this.packets.size > KEPT) this.packets.delete(this.packets.keys().next().value);
    }
    packet.copies += 1;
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
    const route = document.createElement('p');
    route.className = 'route';
    this.writeRoute(route, packet);
    packet.row.replaceChildren(head, route);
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
    if (best.route === 'direct') parts.push(plural(best.hops.length - best.done, 'hop') + ' to go');
    else if (best.route === 'trace') parts.push(`${best.done} of ${plural(best.hops.length, 'hop')}`);
    else parts.push(plural(relays, 'hop'));
    if (observers.size > 1) parts.push(`${observers.size} observers`);
    return parts.join(', ');
  }

  // One line. A route too long for it shows its ends, and a button for the rest.
  writeRoute(element, packet) {
    const { route, hops, done } = packet.best;
    if (!hops.length) {
      element.textContent = route === 'direct' ? 'On its last hop' : 'Straight from the sender';
      return;
    }
    const names = hops.map((hop) => this.hopName(hop));
    const parts = names.flatMap((name, index) => {
      if (!index) return [name];
      return [this.link(route === 'trace' && index === done ? ' ⋯ ' : ' › '), name];
    });
    if (route === 'direct' && !done) parts.unshift(this.link('Next: '));
    element.classList.toggle('open', Boolean(packet.open));
    ruler.font = ROUTE_FONT;
    const text = parts.map((part) => part.textContent).join('');
    const hidden = names.length - 2;
    if (!packet.open && hidden > 0 && ruler.measureText(text).width > this.list.clientWidth) {
      const more = document.createElement('button');
      more.type = 'button';
      more.textContent = `+${hidden}`;
      more.setAttribute('aria-label', `Show ${plural(hidden, 'more repeater')}`);
      more.addEventListener('click', () => {
        packet.open = true;
        this.render(packet);
      });
      const first = parts.indexOf(names[0]) + 1;
      parts.splice(first, parts.length - first - 1, this.link(' › '), more, this.link(' › '));
    }
    element.append(...parts);
  }

  link(text) {
    const link = document.createElement('span');
    link.className = 'link';
    link.textContent = text;
    return link;
  }

  hopName(hop) {
    const name = document.createElement('span');
    if (hop.kind === 'node') {
      name.textContent = this.nodes.get(hop.key)?.name ?? hop.key.slice(0, 8);
      // In case the line is too short for it.
      name.title = name.textContent;
      return name;
    }
    name.className = 'gap';
    name.textContent = hop.kind === 'unknown' ? `unknown ${hop.hash}` : `one of ${hop.matches} (${hop.hash})`;
    return name;
  }

  // Different packets in the minute up to `now`.
  perMinute(now) {
    let count = 0;
    for (const { time } of this.packets.values()) if (time > now - MINUTE && time <= now) count += 1;
    return count;
  }
}
