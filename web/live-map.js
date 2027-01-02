// The map, and everything drawn over it: nodes, and packets crossing hops.

import * as maplibregl from '/vendor/maplibre-gl-6.23.1/maplibre-gl.mjs';
import { GAP_COLOR, QUIET_OPACITY, colorOf, isHidden, isQuiet, marker, ringColor, roleColor } from '/key.js';

// A hop takes longer the further it goes, so that packets leaving a node together
// arrive one by one. Radio itself is instant: this is only to be seen and heard.
const HOP_BASE_MS = 300;
const HOP_MS_PER_KM = 100;
const HOP_MAX_MS = 1800;
const FADE_MS = 420;
// The longest wait between the first and last copy when a packet is played again.
const REPLAY_MS = 6000;
const RING_MS = 750;
const LABEL_MS = 2200;
const LABEL_PX = 14;
// How long a hop stays drawn for people who ask for less motion.
const STILL_MS = 3000;
const PICK_PX = 16;
const NAME_ZOOM = 13;
const MAX_HOPS = 2000;

// How each kind of line looks. `glow` is a wide, faint copy underneath.
const LINES = {
  path: { width: 2, opacity: 0.8, dash: [], glow: true },
  gap: { width: 1.5, opacity: 0.3, dash: [4, 6], color: GAP_COLOR },
  // The rest of a trace appears at once, and stays a while.
  ahead: { width: 2, opacity: 0.25, dash: [6, 8], lasts: 10000 },
};
const GLOW_PX = 6;
const GLOW_OPACITY = 0.2;
const DOT_PX = 4.75;
const GAP_DOT_PX = 3;

const shapes = new Map();
const shapeOf = (role) => {
  if (!shapes.has(role)) shapes.set(role, new Path2D(marker(role)));
  return shapes.get(role);
};

const travelTime = (from, to) => {
  const meters = new maplibregl.LngLat(from.lon, from.lat).distanceTo(new maplibregl.LngLat(to.lon, to.lat));
  return Math.min(HOP_MAX_MS, HOP_BASE_MS + (HOP_MS_PER_KM * meters) / 1000);
};

export class LiveMap {
  // `pick` is called with a node that was pressed. `control` is an element to
  // put below the zoom buttons. `cover` tells how much of the map is covered.
  // `reached` is called when a packet on the map gets to a node.
  constructor({ container, canvas, tip, view, nodes, now, describe, pick, control, cover, reached }) {
    Object.assign(this, { canvas, tip, nodes, now, describe, cover, reached });
    // The keys of the nodes to stand out, or null for all alike.
    this.focus = null;
    this.context = canvas.getContext('2d');
    this.hops = [];
    this.rings = [];
    this.hitAt = new Map();
    // Animation time, which stops while paused and runs faster in a replay.
    this.time = 0;
    this.rate = 1;
    // While a packet is played again: when that ends, and the nodes it passed.
    this.solo = null;
    this.lastFrame = performance.now();
    this.still = matchMedia('(prefers-reduced-motion: reduce)');

    this.map = new maplibregl.Map({
      container,
      style: '/map-style.json',
      center: [view.lon, view.lat],
      zoom: view.zoom,
      attributionControl: { compact: true },
      dragRotate: false,
      pitchWithRotate: false,
    });
    this.pad();
    this.map.touchZoomRotate.disableRotation();
    this.map.addControl(new maplibregl.NavigationControl({ showCompass: false }), 'top-right');
    this.map.addControl({ onAdd: () => control, onRemove: () => control.remove() }, 'top-right');
    // Drawing with the map keeps the overlay on it while it moves.
    this.map.on('render', () => this.draw());
    this.map.on('mousemove', (e) => this.point(e.point));
    this.map.on('click', (e) => {
      const node = this.point(e.point);
      if (node) pick(node);
    });
    this.map.on('mouseout', () => this.point(null));
    this.map.on('movestart', () => this.point(null));
    new ResizeObserver(() => this.resize()).observe(canvas);
    requestAnimationFrame((t) => this.frame(t));
  }

  // Centers the view in the part of the map that is not covered. Hiding the
  // panel does not call this, as the map would move.
  pad() {
    this.map.setPadding({ top: 0, left: 0, ...this.cover() });
  }

  resize() {
    const { clientWidth, clientHeight } = this.canvas;
    this.ratio = devicePixelRatio || 1;
    this.canvas.width = Math.round(clientWidth * this.ratio);
    this.canvas.height = Math.round(clientHeight * this.ratio);
    this.draw();
  }

  frame(time) {
    // A tab in the background gets no frames, so cap the jump on return.
    // Playing one again works during a pause too.
    const rate = this.solo ? 1 : this.rate;
    this.time += Math.min(time - this.lastFrame, 1000) * rate;
    this.lastFrame = time;
    const active = this.hops.length || this.rings.length || this.labelled;
    if (active && rate) this.draw();
    if (this.solo && this.time >= this.solo.until) this.endSolo();
    requestAnimationFrame((t) => this.frame(t));
  }

  clear() {
    this.endSolo();
    this.hops = [];
    this.rings = [];
    this.hitAt.clear();
    this.draw();
  }

  // Animates one reception. `packet.reached` remembers what its earlier copies
  // drew, so that a flood only shows each hop once, in order.
  play(packet, reception) {
    if (!this.solo) this.animate(packet, reception, this.time);
  }

  // Plays all copies of a packet again, in the order they were heard. Waits
  // between them are shortened alike if they take too long. Other packets and
  // nodes are not drawn meanwhile. `ended` is called after, or when something cuts it off.
  // Returns how many milliseconds it takes.
  replay({ type, color, copies }, ended) {
    this.clear();
    const packet = { type, color };
    const inOrder = copies.toSorted((a, b) => a.time - b.time);
    const first = inOrder[0].time;
    const scale = Math.min(1, REPLAY_MS / (inOrder.at(-1).time - first || 1));
    for (const copy of inOrder) this.animate(packet, copy, this.time + (copy.time - first) * scale);
    const last = Math.max(this.time, ...packet.reached.values());
    const keys = new Set(copies.flatMap(({ hops }) => hops.map(({ key }) => key)));
    this.solo = { until: last + RING_MS, ended, keys };
    this.draw();
    return this.solo.until - this.time;
  }

  endSolo() {
    const { solo } = this;
    if (!solo) return;
    this.solo = null;
    this.draw();
    solo.ended();
  }

  animate(packet, reception, at) {
    packet.reached ??= new Map();
    packet.drawn ??= new Set();
    const points = this.points(reception);
    const isAhead = (point) => reception.route === 'trace' && point.index >= reception.done;
    points.forEach((to, i) => {
      if (!i) {
        if (!isAhead(to)) this.reach(packet, to, at);
        return;
      }
      const from = points[i - 1];
      const kind = isAhead(to) ? 'ahead' : from.ghost || to.ghost ? 'gap' : 'path';
      const start = Math.max(at, packet.reached.get(from.key) ?? 0);
      const travel = travelTime(from, to);
      const id = `${from.key}>${to.key}>${kind}`;
      if (!packet.drawn.has(id) && this.hops.length < MAX_HOPS) {
        packet.drawn.add(id);
        this.hops.push({ packet, from, to, kind, travel, start: this.still.matches ? at : start });
      }
      if (kind !== 'ahead') this.reach(packet, to, start + travel);
    });
  }

  // Where the hops are. One that cannot be identified is spaced evenly between
  // the known ones around it, or left out if it has none on one side.
  points({ hops }) {
    const points = [];
    hops.forEach((hop, index) => {
      const node = hop.kind === 'node' ? this.nodes.get(hop.key) : null;
      if (!node || node.lat === null) return;
      const to = { key: hop.key, nodes: [hop.key], lat: node.lat, lon: node.lon, index };
      const from = points.at(-1);
      for (let i = from ? from.index + 1 : index; i < index; i += 1) {
        const part = (i - from.index) / (index - from.index);
        points.push({
          key: `${from.key}>${hop.key}>${i}`,
          nodes: [from.key, hop.key],
          lat: from.lat + (to.lat - from.lat) * part,
          lon: from.lon + (to.lon - from.lon) * part,
          index: i,
          ghost: true,
        });
      }
      points.push(to);
    });
    return points;
  }

  reach(packet, point, at) {
    if (packet.reached.has(point.key)) return;
    packet.reached.set(point.key, at);
    if (!point.ghost) this.rings.push({ packet, key: point.key, at, step: point.index });
  }

  place(node) {
    return this.map.project([node.lon, node.lat]);
  }

  draw() {
    const { context: c, map } = this;
    if (!this.ratio) return;
    c.setTransform(this.ratio, 0, 0, this.ratio, 0, 0);
    c.clearRect(0, 0, this.canvas.width, this.canvas.height);

    const placed = new Map();
    for (const [key, node] of this.nodes) {
      if (this.isShown(node)) placed.set(key, this.place(node));
    }
    const dots = this.drawHops(c);
    this.drawRings(c, placed);
    this.drawNodes(c, placed);
    for (const [x, y, radius, color] of dots) {
      c.beginPath();
      c.arc(x, y, radius, 0, 2 * Math.PI);
      c.fillStyle = color;
      c.fill();
      c.lineWidth = 1.5;
      c.strokeStyle = '#17191d';
      c.stroke();
    }
    this.drawLabels(c, placed, map.getZoom() >= NAME_ZOOM);
  }

  // Returns the moving dots, which go on top of the nodes.
  drawHops(c) {
    const { time } = this;
    const still = this.still.matches;
    const dots = [];
    // A line to a hidden node would end in nothing.
    const isShown = (key) => this.isShown(this.nodes.get(key));
    const lasts = ({ kind, travel }) => LINES[kind].lasts ?? (still ? STILL_MS : travel + FADE_MS);
    this.hops = this.hops.filter((hop) => time < hop.start + lasts(hop));
    c.lineCap = 'round';
    for (const hop of this.hops) {
      if (time < hop.start || ![...hop.from.nodes, ...hop.to.nodes].every(isShown)) continue;
      const style = LINES[hop.kind];
      const moving = !still && !style.lasts;
      const progress = moving ? Math.min(1, (time - hop.start) / hop.travel) : 1;
      const fading = moving ? Math.max(0, (time - hop.start - hop.travel) / FADE_MS) : 0;
      const [a, b] = [this.place(hop.from), this.place(hop.to)];
      const x = a.x + (b.x - a.x) * progress;
      const y = a.y + (b.y - a.y) * progress;
      const color = style.color ?? colorOf(hop.packet);
      const opacity = style.opacity * (1 - fading);
      c.strokeStyle = color;
      c.beginPath();
      c.moveTo(a.x, a.y);
      c.lineTo(x, y);
      if (style.glow) {
        c.globalAlpha = opacity * GLOW_OPACITY;
        c.lineWidth = GLOW_PX;
        c.stroke();
      }
      c.globalAlpha = opacity;
      c.lineWidth = style.width;
      c.setLineDash(style.dash);
      c.stroke();
      c.setLineDash([]);
      if (hop.to.ghost && progress === 1) {
        c.fillStyle = color;
        c.beginPath();
        c.arc(x, y, GAP_DOT_PX, 0, 2 * Math.PI);
        c.fill();
      }
      if (progress < 1) dots.push([x, y, DOT_PX, color]);
    }
    c.globalAlpha = 1;
    return dots;
  }

  drawRings(c, placed) {
    const { time } = this;
    this.rings = this.rings.filter((ring) => time < ring.at + RING_MS);
    for (const ring of this.rings) {
      if (time < ring.at) continue;
      if (!ring.told) {
        ring.told = true;
        if (placed.has(ring.key)) this.reached(ring.packet, ring.step);
      }
      this.hitAt.set(ring.key, time);
      const at = placed.get(ring.key);
      if (!at || this.still.matches) continue;
      const progress = (time - ring.at) / RING_MS;
      c.globalAlpha = 1 - progress;
      c.strokeStyle = colorOf(ring.packet);
      c.lineWidth = 2.5;
      c.beginPath();
      c.arc(at.x, at.y, 8 + 24 * progress, 0, 2 * Math.PI);
      c.stroke();
    }
    c.globalAlpha = 1;
  }

  // A picked node, or one on a route played again, shows even when others of its kind are hidden.
  isShown({ key, role, lat }) {
    if (lat === null) return false;
    if (this.solo) return this.solo.keys.has(key);
    return !isHidden(role) || Boolean(this.focus?.has(key));
  }

  // Whether a packet reached the node a moment ago.
  isHit(key) {
    return this.time - (this.hitAt.get(key) ?? -Infinity) < LABEL_MS;
  }

  drawNodes(c, placed) {
    const now = this.now();
    c.lineWidth = 1.8;
    const isDimmed = (key) => !this.solo && this.focus && !this.focus.has(key) && !this.isHit(key);
    for (const [key, at] of placed) {
      const node = this.nodes.get(key);
      c.save();
      c.translate(at.x, at.y);
      c.globalAlpha = isDimmed(key) || isQuiet(node.role, now - node.heard_at) ? QUIET_OPACITY : 1;
      c.fillStyle = roleColor(node.role);
      c.strokeStyle = ringColor(node.role);
      c.fill(shapeOf(node.role));
      c.stroke(shapeOf(node.role));
      c.restore();
    }
  }

  drawLabels(c, placed, all) {
    c.font = "600 13px 'Instrument Sans', system-ui, sans-serif";
    c.lineJoin = 'round';
    c.lineWidth = 3;
    c.strokeStyle = '#17191d';
    c.fillStyle = '#f4f6f7';
    this.labelled = false;
    const used = [];
    for (const [key, at] of placed) {
      const hit = this.isHit(key);
      this.labelled ||= hit;
      const { name } = this.nodes.get(key);
      if (!name || !(hit || all || this.solo || this.focus?.has(key))) continue;
      const x = at.x + 12;
      const right = x + c.measureText(name).width;
      // Nodes can be close together, so take the nearest free line, trying
      // above and below in turn.
      let y = at.y - 8;
      const covered = (other) => x < other.right && right > other.x && Math.abs(y - other.y) < LABEL_PX;
      for (let n = 1; used.some(covered); n += 1) y += (n % 2 ? -n : n) * LABEL_PX;
      used.push({ x, right, y });
      c.strokeText(name, x, y);
      c.fillText(name, x, y);
    }
  }

  // Describes the node under the pointer and returns it, if there is one.
  point(at) {
    let nearest = null;
    let best = PICK_PX;
    for (const node of at ? this.nodes.values() : []) {
      if (!this.isShown(node)) continue;
      const { x, y } = this.place(node);
      const distance = Math.hypot(x - at.x, y - at.y);
      if (distance < best) [nearest, best] = [{ node, x, y }, distance];
    }
    this.map.getCanvas().style.cursor = nearest ? 'pointer' : '';
    this.tip.hidden = !nearest;
    if (!nearest) return null;
    this.tip.replaceChildren(...this.describe(nearest.node));
    const { clientWidth, clientHeight } = this.canvas;
    const { right, bottom } = this.cover();
    const left = Math.min(nearest.x + 14, clientWidth - right - this.tip.offsetWidth - 8);
    const top = Math.min(nearest.y + 14, clientHeight - bottom - this.tip.offsetHeight - 8);
    this.tip.style.transform = `translate(${left}px, ${top}px)`;
    return nearest.node;
  }
}
