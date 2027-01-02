// Starts the page and connects its parts.

import { Feed, clockTime } from '/feed.js';
import { Filter } from '/filter.js';
import { buildKey, buildRoles } from '/key.js';
import { LiveMap } from '/live-map.js';
import { Panel } from '/panel.js';
import { FAN_OUT_MS, Playback } from '/playback.js';
import { Sound } from '/sound.js';
import { recall, remember } from '/storage.js';
import { Timeline } from '/timeline.js';

const MINUTE = 60 * 1000;
const HOUR = 60 * MINUTE;
const BACK = 5 * MINUTE;
// Animations speed up with a replay, but not past what can be followed.
const MAX_ANIMATION_RATE = 4;
const INSTANT = 'instant';

const $ = (id) => document.getElementById(id);
const nodes = new Map();

async function api(path) {
  const response = await fetch(`/api/${path}`);
  if (!response.ok) throw new Error(`${path}: ${response.status}`);
  return response.json();
}

function notice(text) {
  $('notice').textContent = text;
  $('notice').hidden = !text;
}

// Whether someone is likely to be looking. A window behind others or on another
// workspace can count as visible, so it needs the focus too. A phone shows one
// page at a time, and may not give it the focus before the first touch.
const TOUCH = matchMedia('(pointer: coarse)');
const isWatched = () => !document.hidden && (TOUCH.matches || document.hasFocus());

async function start() {
  const info = await api('info');
  const offset = info.now - Date.now();
  const serverNow = () => Date.now() + offset;
  document.title = info.map.title;
  $('title').textContent = info.map.title;
  for (const node of await api('nodes')) nodes.set(node.key, node);

  const filter = new Filter({
    root: $('filter'),
    nodes,
    loadSenders: () => api('senders'),
    changed: () => {
      showFiltered(filter, panel);
      map.focus = filter.keys;
      $('empty').textContent = filter.active ? 'No packets match yet.' : 'Waiting for packets…';
      playback.reload().catch(console.error);
      timeline.refresh();
    },
  });
  const panel = new Panel({
    side: $('side'),
    bar: $('bar'),
    button: $('panel'),
    changed: () => showFiltered(filter, panel),
    turned: () => map.pad(),
  });
  const sound = new Sound($('sound'));
  const pick = (choice) => filter.toggle(choice);
  const feed = new Feed($('feed-list'), nodes, pick);
  const map = new LiveMap({
    container: 'map',
    canvas: $('overlay'),
    tip: $('tip'),
    view: info.map,
    nodes,
    now: serverNow,
    describe: (node) => describe(node, serverNow()),
    pick: (node) => pick({ node: node.key }),
    control: $('panel-control'),
    cover: () => panel.cover,
    reached: (packet, step) => sound.hop(packet, step),
  });
  buildRoles($('roles'), () => map.draw());
  buildKey($('key'), () => {
    feed.refresh();
    map.draw();
  });

  const playback = new Playback({
    serverNow,
    fanOut: recall(INSTANT) !== true,
    load: (query) => api(`packets?${query}${filter.query()}`),
    show: (reception) => {
      if (!filter.matches(reception)) return;
      const packet = feed.add(reception);
      if (isWatched()) map.play(packet, reception);
    },
    fill: (receptions) => {
      feed.clear();
      map.clear();
      receptions.forEach((reception) => feed.add(reception));
    },
    failed: (error) => {
      console.error(error);
      notice('Could not load past packets.');
    },
    changed: () => {
      const { live, paused, speed, fanOut } = playback;
      $('fan-out').textContent = fanOut ? 'Fan-out' : 'Instant';
      $('fan-out').title = fanOut
        ? 'Each flood spreads at once, a while after it was heard. Press for instant.'
        : 'Each copy shows as it is heard. Press for fan-out.';
      document.body.classList.toggle('stopped', paused);
      for (const attribute of ['aria-label', 'title']) $('pause').setAttribute(attribute, paused ? 'Play' : 'Pause');
      $('live').setAttribute('aria-pressed', live);
      $('speed').disabled = live;
      $('speed').textContent = `${live ? 1 : speed}×`;
      map.rate = paused ? 0 : live ? 1 : Math.min(speed, MAX_ANIMATION_RATE);
    },
  });
  const timeline = new Timeline({
    root: $('timeline'),
    playback,
    serverNow,
    load: (query) => api(`activity?${query}${filter.query()}`).catch((error) => console.error(error)),
  });

  $('back').addEventListener('click', () => playback.seek(playback.now() - BACK));
  $('pause').addEventListener('click', () => playback.togglePause());
  $('live').addEventListener('click', () => playback.goLive());
  $('fan-out').addEventListener('click', () => {
    remember(INSTANT, playback.fanOut);
    playback.setFanOut(!playback.fanOut).catch(console.error);
  });
  $('speed').addEventListener('click', () => playback.nextSpeed());
  for (const button of $('ranges').children) {
    button.addEventListener('click', () => {
      for (const other of $('ranges').children) other.setAttribute('aria-pressed', other === button);
      timeline.setHours(Number(button.dataset.hours));
    });
  }

  // Only the list and the chart go on while nobody is looking.
  const watch = () => {
    sound.hush(!isWatched());
    if (!isWatched()) map.clear();
  };
  for (const event of ['focus', 'blur']) window.addEventListener(event, watch);
  document.addEventListener('visibilitychange', watch);

  listen(playback, () => {
    feed.refresh();
    filter.refresh();
    showFiltered(filter, panel);
  });
  await playback.goLive();

  let last = performance.now();
  const frame = (time) => {
    playback.tick(time - last);
    last = time;
    timeline.tick();
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
  const everySecond = () => {
    showClock(playback);
    showStats(feed, playback.now(), serverNow());
  };
  everySecond();
  setInterval(everySecond, 1000);
  // Nodes change color as they age, even when nothing is moving.
  setInterval(() => map.draw(), MINUTE);
}

function listen(playback, renamedNode) {
  const source = new EventSource('/api/live');
  let opened = false;
  const reload = async () => {
    for (const node of await api('nodes')) nodes.set(node.key, node);
    if (playback.live) await playback.goLive();
  };
  source.addEventListener('open', () => {
    notice('');
    // After a break, fetch what was missed.
    if (opened) reload().catch(console.error);
    opened = true;
  });
  source.addEventListener('error', () => notice('Connection lost. Trying again…'));
  source.addEventListener('missed', () => reload().catch(console.error));
  source.addEventListener('node', ({ data }) => {
    const node = JSON.parse(data);
    const renamed = nodes.get(node.key)?.name !== node.name;
    nodes.set(node.key, node);
    if (renamed) renamedNode();
  });
  source.addEventListener('packet', ({ data }) => playback.receive(JSON.parse(data)));
}

function describe(node, now) {
  const name = document.createElement('b');
  name.textContent = node.name ?? node.key.slice(0, 8);
  const detail = document.createElement('span');
  detail.textContent = `${node.role}, heard ${ago(now - node.heard_at)}`;
  return [name, detail];
}

function ago(elapsed) {
  const minutes = Math.floor(elapsed / MINUTE);
  if (minutes < 1) return 'just now';
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.floor(minutes / 60);
  return hours < 48 ? `${hours} h ago` : `${Math.floor(hours / 24)} days ago`;
}

function showClock(playback) {
  const time = playback.now();
  const day = document.createElement('small');
  const today = new Date(time).toDateString() === new Date().toDateString();
  const date = today ? '' : ` ${new Date(time).toLocaleDateString([], { day: 'numeric', month: 'short' })}`;
  const live = playback.fanOut ? `${FAN_OUT_MS / 1000} s behind` : 'Live';
  day.textContent = (playback.live ? live : playback.paused ? 'Paused' : 'Replay') + date;
  $('clock').replaceChildren(clockTime(time), day);
}

// Says what is picked, while the panel that lists it is hidden.
function showFiltered(filter, panel) {
  $('filtered').querySelector('dd').textContent = filter.summary;
  $('filtered').hidden = !filter.active || panel.shown;
}

function showStats(feed, shown, now) {
  const all = [...nodes.values()];
  const heard = all.filter((node) => now - node.heard_at < HOUR).length;
  $('per-minute').textContent = feed.perMinute(shown);
  $('heard').textContent = `${heard} / ${all.length}`;
}

const tabs = [...$('tabs').children];
function openTab(tab) {
  for (const other of tabs) {
    const open = other === tab;
    other.setAttribute('aria-selected', open);
    other.tabIndex = open ? 0 : -1;
    $(other.getAttribute('aria-controls')).hidden = !open;
  }
}
for (const tab of tabs) tab.addEventListener('click', () => openTab(tab));
$('tabs').addEventListener('keydown', ({ key }) => {
  if (key !== 'ArrowLeft' && key !== 'ArrowRight') return;
  const other = tabs.find((tab) => tab.getAttribute('aria-selected') === 'false');
  openTab(other);
  other.focus();
});

start().catch((error) => {
  console.error(error);
  notice('Could not load the map. Reload to try again.');
});
