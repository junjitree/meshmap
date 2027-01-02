// What the colors and shapes mean, and the panel that explains them.

import { FAN_OUT_MS } from '/playback.js';
import { recall, remember } from '/storage.js';

export const TYPES = {
  advert: ['Advert', '#e5b568', 'a node announcing its name and role'],
  'group-text': ['Channel message', '#71c9fa', 'text on a shared channel'],
  text: ['Direct message', '#f4f6f7', 'encrypted, between two nodes'],
  request: ['Request', '#c8aefa', 'asks a node something, like its status'],
  response: ['Response', '#57d4d4', 'the answer to a request'],
  trace: ['Trace', '#eea2d4', 'tests a route and its signal at each hop'],
  path: ['Path', '#81d39f', 'a route sent back to the sender'],
  'anon-request': ['Anonymous request', '#fda19a', 'a request from a temporary identity'],
  'group-data': ['Channel data', '#b4c875', 'data other than text on a channel'],
  multipart: ['Multipart', '#cec068', 'one piece of a larger message'],
  control: ['Control', '#f7a97c', 'signalling between neighbours'],
  'raw-custom': ['Custom', '#9bbdff', "an app's own format"],
  ack: ['Acknowledgement', '#9ba1a5', 'confirms something arrived'],
  unknown: ['Unknown', '#9ba1a5', 'a type this map does not know'],
};

// One per packet, in turn. Equally bright hues, so none stands out.
const PALETTE = ['#71c9fa', '#e5b568', '#81d39f', '#eea2d4', '#57d4d4', '#fda19a', '#c8aefa', '#b4c875'];

const HOUR = 60 * 60 * 1000;
// Color, how long a node may be quiet before it fades, and its name. Repeaters
// and room servers stay put and advertise less often, so they get longer.
const ROLES = {
  repeater: ['#ebaa2d', 72 * HOUR, 'Repeater'],
  companion: ['#67b5e1', 24 * HOUR, 'Companion'],
  room: ['#5dc879', 72 * HOUR, 'Room'],
  sensor: ['#fda19a', 24 * HOUR, 'Sensor'],
  unknown: ['#9ba1a5', 24 * HOUR, 'Unknown'],
};
const KNOWN_ROLES = Object.keys(ROLES).filter((role) => role !== 'unknown');
export const QUIET_OPACITY = 0.35;
export const GAP_COLOR = '#94a3b8';

const BRIGHT = '#f4f6f7';
const FADED = '#7f868c';
const SVG = 'http://www.w3.org/2000/svg';

let next = 0;
let byType = false;

const HIDDEN = 'hidden-roles';
const hidden = new Set(recall(HIDDEN) ?? []);

export const nextColor = () => PALETTE[next++ % PALETTE.length];
export const colorOf = (packet) => (byType ? TYPES[packet.type][1] : packet.color);
export const isHidden = (role) => hidden.has(role);
export const roleColor = (role) => ROLES[role][0];
export const isQuiet = (role, age) => age >= ROLES[role][1];
export const ringColor = (role) => (role === 'repeater' ? BRIGHT : FADED);

const polygon = (sides, radius, turn) =>
  Array.from({ length: sides }, (_, i) => {
    const angle = turn + (i * 2 * Math.PI) / sides;
    return [radius * Math.cos(angle), radius * Math.sin(angle)];
  });
// Each role's outline around 0,0. Repeaters have none: they are circles.
const OUTLINES = {
  companion: [
    [-5, -5],
    [5, -5],
    [5, 5],
    [-5, 5],
  ],
  room: polygon(6, 7, 0),
  sensor: polygon(3, 8, -Math.PI / 2),
  unknown: polygon(4, 7, 0),
};

// The marker for a role, as a path that both the map and the key draw.
export function marker(role) {
  const points = OUTLINES[role];
  if (!points) return 'M6.5 0A6.5 6.5 0 1 1 -6.5 0A6.5 6.5 0 1 1 6.5 0Z';
  return `M${points.map(([x, y]) => `${x.toFixed(2)} ${y.toFixed(2)}`).join('L')}Z`;
}

function drawing(width, attributes) {
  const svg = document.createElementNS(SVG, 'svg');
  svg.setAttribute('viewBox', `${-width / 2} -9 ${width} 18`);
  svg.setAttribute('width', width);
  svg.setAttribute('height', 18);
  svg.setAttribute('aria-hidden', 'true');
  const path = document.createElementNS(SVG, 'path');
  for (const [name, value] of Object.entries(attributes)) path.setAttribute(name, value);
  svg.append(path);
  return svg;
}

export const dot = (color) => drawing(12, { d: 'M5 0A5 5 0 1 1 -5 0A5 5 0 1 1 5 0Z', fill: color });
const shape = (role, opacity = 1) =>
  drawing(20, { d: marker(role), fill: roleColor(role), stroke: ringColor(role), 'stroke-width': 1.8, opacity });
const line = (stroke, width, opacity, dash) =>
  drawing(28, { d: 'M-13 0H13', stroke, 'stroke-width': width, opacity, 'stroke-dasharray': dash });

function quote() {
  const sample = document.createElement('span');
  sample.textContent = '“\u00a0”';
  return sample;
}

function item(icon, name, detail) {
  const li = document.createElement('li');
  const text = document.createElement('span');
  const label = document.createElement('b');
  label.textContent = name;
  text.append(label);
  if (detail) text.append(`, ${detail}`);
  li.append(icon, text);
  return li;
}

// A button for each kind of node, to show or hide it on the map.
export function buildRoles(row, onChange) {
  const buttons = KNOWN_ROLES.map((role) => {
    const button = document.createElement('button');
    button.type = 'button';
    button.append(shape(role), ROLES[role][2]);
    const mark = () => button.setAttribute('aria-pressed', !hidden.has(role));
    mark();
    button.addEventListener('click', () => {
      if (!hidden.delete(role)) hidden.add(role);
      remember(HIDDEN, [...hidden]);
      mark();
      onChange();
    });
    return button;
  });
  row.append(...buttons);
}

function section(title, items, note) {
  const heading = document.createElement('h2');
  heading.textContent = title;
  const list = document.createElement('ul');
  list.append(...items);
  const parts = [heading, list];
  if (note) {
    const p = document.createElement('p');
    p.textContent = note;
    parts.splice(1, 0, p);
  }
  return parts;
}

function colorChoice(onChange) {
  const group = document.createElement('div');
  group.className = 'choice';
  group.setAttribute('role', 'group');
  group.setAttribute('aria-label', 'Color packets by');
  const buttons = [
    ['Each packet', false],
    ['Packet type', true],
  ].map(([label, value]) => {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = label;
    button.addEventListener('click', () => {
      byType = value;
      mark();
      onChange();
    });
    return [button, value];
  });
  const mark = () => buttons.forEach(([b, value]) => b.setAttribute('aria-pressed', value === byType));
  mark();
  group.append(...buttons.map(([b]) => b));
  return group;
}

// `onChange` is called when the colors change.
export function buildKey(panel, onChange) {
  const heading = document.createElement('h2');
  heading.textContent = 'Color packets by';
  panel.append(
    heading,
    colorChoice(onChange),
    ...section('Lines', [
      item(line(PALETTE[0], 2, 1, 'none'), 'Solid', 'the path of a packet'),
      item(line(GAP_COLOR, 1.5, 0.8, '4 4'), 'Gray dashes', 'through a repeater that cannot be identified'),
      item(line(PALETTE[0], 2, 0.5, '5 5'), 'Faint dashes', 'the part of a trace still to come'),
    ]),
    ...section('Nodes', [
      ...KNOWN_ROLES.map((role) => item(shape(role), ROLES[role][2])),
      item(
        shape('repeater', QUIET_OPACITY),
        'Faded',
        `not heard for ${ROLES.repeater[1] / HOUR} hours, or ${ROLES.companion[1] / HOUR} for a companion or sensor`,
      ),
    ]),
    ...section('Timing', [
      item('•', 'Fan-out', `${FAN_OUT_MS / 1000} seconds behind, so that each flood spreads at once`),
      item('•', 'Instant', 'each copy as it is heard, one by one'),
    ]),
    ...section('Names', [item(quote(), 'In quotes', 'who a message says it is from, which nothing proves')]),
    ...section(
      'Sounds',
      [
        ['Long', 'advert, message or channel data'],
        ['Short and quiet', 'anything else'],
      ].map(([name, detail]) => item('♪', name, detail)),
      'Each hop plays a piano note, one higher than the last, from an octave picked at random for each packet. Branches play a chord. Turn it on beside the speed button.',
    ),
    ...section(
      'Packet types',
      Object.values(TYPES).map(([name, color, detail]) => item(dot(color), name, detail)),
      'The dots are the colors used when coloring by packet type.',
    ),
  );
}
