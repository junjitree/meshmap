// The map, and everything drawn over it: nodes, and packets crossing hops.

import * as maplibregl from '/vendor/maplibre-gl-6.23.1/maplibre-gl.mjs';
import { ageColor, colorOf, marker, ringColor } from '/key.js';

const HOP_MS = 750;
const FADE_MS = 280;
const RING_MS = 750;
const LABEL_MS = 2200;
const LABEL_PX = 16;
// How long a hop stays drawn for people who ask for less motion.
const STILL_MS = 3000;
const PICK_PX = 16;
const NAME_ZOOM = 13;
const MAX_HOPS = 2000;
const MIN_DASH_PX = 6;

const shapes = new Map();
const shapeOf = (role) => {
  if (!shapes.has(role)) shapes.set(role, new Path2D(marker(role)));
  return shapes.get(role);
};

export class LiveMap {
  constructor({ container, canvas, tip, view, nodes, now, describe }) {
    Object.assign(this, { canvas, tip, nodes, now, describe });
    this.context = canvas.getContext('2d');
    this.hops = [];
    this.rings = [];
    this.hitAt = new Map();
    // Animation time, which stops while paused and runs faster in a replay.
    this.time = 0;
    this.rate = 1;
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
    this.map.touchZoomRotate.disableRotation();
    this.map.addControl(new maplibregl.NavigationControl({ showCompass: false }), 'top-right');
    // Drawing with the map keeps the overlay on it while it moves.
    this.map.on('render', () => this.draw());
    this.map.on('mousemove', (e) => this.point(e.point));
    this.map.on('click', (e) => this.point(e.point));
    this.map.on('mouseout', () => this.point(null));
    this.map.on('movestart', () => this.point(null));
    new ResizeObserver(() => this.resize()).observe(canvas);
    requestAnimationFrame((t) => this.frame(t));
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
    this.time += Math.min(time - this.lastFrame, 1000) * this.rate;
    this.lastFrame = time;
    const active = this.hops.length || this.rings.length || this.labelled;
    if (active && this.rate) this.draw();
    requestAnimationFrame((t) => this.frame(t));
  }

  clear() {
    this.hops = [];
    this.rings = [];
    this.hitAt.clear();
    this.draw();
  }

  // Animates one reception. `packet.reached` remembers what its earlier copies
  // drew, so that a flood only shows each hop once, in order.
  play(packet, reception) {
    packet.reached ??= new Map();
    packet.drawn ??= new Set();
    let from = null;
    reception.hops.forEach((hop, index) => {
      const node = hop.kind === 'node' ? this.nodes.get(hop.key) : null;
      if (!node || node.lat === null) return;
      const taken = index < reception.done;
      if (from === null) {
        if (taken && !packet.reached.has(hop.key)) this.reach(packet, hop.key, this.time);
      } else {
        const id = `${from.key}${hop.key}${taken}`;
        if (!packet.drawn.has(id) && this.hops.length < MAX_HOPS) {
          packet.drawn.add(id);
          const start = this.still.matches ? this.time : Math.max(this.time, from.at);
          const gap = index - from.index > 1;
          this.hops.push({ packet, from: from.key, to: hop.key, start, taken, gap });
          if (taken && !packet.reached.has(hop.key)) this.reach(packet, hop.key, start + HOP_MS);
          else from = { ...from, at: start };
        }
      }
      const planned = (from?.at ?? this.time) + (from ? HOP_MS : 0);
      from = { key: hop.key, index, at: packet.reached.get(hop.key) ?? planned };
    });
  }

  reach(packet, key, at) {
    packet.reached.set(key, at);
    this.rings.push({ packet, key, at });
  }

  place(node) {
    return this.map.project([node.lon, node.lat]);
  }

  draw() {
    const { context: c, time, map } = this;
    if (!this.ratio) return;
    c.setTransform(this.ratio, 0, 0, this.ratio, 0, 0);
    c.clearRect(0, 0, this.canvas.width, this.canvas.height);

    const placed = new Map();
    for (const [key, node] of this.nodes) {
      if (node.lat !== null) placed.set(key, this.place(node));
    }
    const dots = this.drawHops(c, placed);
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
    this.drawLabels(c, placed, map.getZoom() >= NAME_ZOOM, time);
  }

  // Returns the moving dots, which go on top of the nodes.
  drawHops(c, placed) {
    const { time } = this;
    const still = this.still.matches;
    const lasts = still ? STILL_MS : HOP_MS + FADE_MS;
    this.hops = this.hops.filter((hop) => time < hop.start + lasts);
    const dots = [];
    c.lineCap = 'round';
    for (const hop of this.hops) {
      const [a, b] = [placed.get(hop.from), placed.get(hop.to)];
      if (time < hop.start || !a || !b) continue;
      const progress = still ? 1 : Math.min(1, (time - hop.start) / HOP_MS);
      const fading = still ? 0 : Math.max(0, (time - hop.start - HOP_MS) / FADE_MS);
      const x = a.x + (b.x - a.x) * progress;
      const y = a.y + (b.y - a.y) * progress;
      const color = colorOf(hop.packet);
      c.globalAlpha = (hop.taken ? 0.95 : 0.55) * (1 - fading);
      c.strokeStyle = color;
      c.lineWidth = hop.taken ? 3 : 1.5;
      c.setLineDash(hop.gap ? [MIN_DASH_PX, MIN_DASH_PX + c.lineWidth] : []);
      c.beginPath();
      c.moveTo(a.x, a.y);
      c.lineTo(x, y);
      c.stroke();
      if (progress < 1) dots.push([x, y, hop.taken ? 6 : 4, color]);
    }
    c.setLineDash([]);
    c.globalAlpha = 1;
    return dots;
  }

  drawRings(c, placed) {
    const { time } = this;
    this.rings = this.rings.filter((ring) => time < ring.at + RING_MS);
    for (const ring of this.rings) {
      if (time < ring.at) continue;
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

  drawNodes(c, placed) {
    const now = this.now();
    c.lineWidth = 1.8;
    for (const [key, at] of placed) {
      const node = this.nodes.get(key);
      c.save();
      c.translate(at.x, at.y);
      c.fillStyle = ageColor(now - node.heard_at);
      c.strokeStyle = ringColor(node.role);
      c.fill(shapeOf(node.role));
      c.stroke(shapeOf(node.role));
      c.restore();
    }
  }

  drawLabels(c, placed, all, time) {
    c.font = "600 13px 'Instrument Sans', system-ui, sans-serif";
    c.lineJoin = 'round';
    c.lineWidth = 3;
    c.strokeStyle = '#17191d';
    c.fillStyle = '#f4f6f7';
    this.labelled = false;
    const used = [];
    for (const [key, at] of placed) {
      const hit = time - (this.hitAt.get(key) ?? -Infinity) < LABEL_MS;
      this.labelled ||= hit;
      const { name } = this.nodes.get(key);
      if (!name || !(hit || all)) continue;
      const x = at.x + 12;
      const right = x + c.measureText(name).width;
      // Nodes can share a spot, so move up past any name already there.
      let y = at.y - 8;
      const covered = (other) => x < other.right && right > other.x && Math.abs(y - other.y) < LABEL_PX;
      while (used.some(covered)) y -= LABEL_PX;
      used.push({ x, right, y });
      c.strokeText(name, x, y);
      c.fillText(name, x, y);
    }
  }

  // Describes the node under the pointer, if there is one.
  point(at) {
    let nearest = null;
    let best = PICK_PX;
    for (const node of at ? this.nodes.values() : []) {
      if (node.lat === null) continue;
      const { x, y } = this.place(node);
      const distance = Math.hypot(x - at.x, y - at.y);
      if (distance < best) [nearest, best] = [{ node, x, y }, distance];
    }
    this.map.getCanvas().style.cursor = nearest ? 'pointer' : '';
    this.tip.hidden = !nearest;
    if (!nearest) return;
    this.tip.replaceChildren(...this.describe(nearest.node));
    const { clientWidth, clientHeight } = this.canvas;
    const left = Math.min(nearest.x + 14, clientWidth - this.tip.offsetWidth - 8);
    const top = Math.min(nearest.y + 14, clientHeight - this.tip.offsetHeight - 8);
    this.tip.style.transform = `translate(${left}px, ${top}px)`;
  }
}
