// Starts the page and connects its parts.

import { Feed, clockTime } from '/feed.js';
import { Filter } from '/filter.js';
import { buildKey, buildRoles, hidesAny } from '/key.js';
import { LiveMap } from '/live-map.js';
import { NARROW, Panel } from '/panel.js';
import { Playback } from '/playback.js';
import { Sound } from '/sound.js';
import { recall, remember } from '/storage.js';
import { Timeline } from '/timeline.js';

const MINUTE = 60 * 1000;
const HOUR = 60 * MINUTE;
const BACK = 5 * MINUTE;
// Animations speed up with a replay, but not past what can be followed.
const MAX_ANIMATION_RATE = 4;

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
      markOptions(filter);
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
  const feed = new Feed($('feed-list'), nodes, {
    pick,
    replay: (packet) => replay(packet),
  });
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
  buildRoles($('roles'), () => {
    markOptions(filter);
    map.draw();
  });
  startOptions();
  markOptions(filter);
  showFiltered(filter, panel);
  buildKey($('key'), () => {
    feed.refresh();
    map.draw();
  });

  const replay = (packet) => {
    if (packet === feed.replayed) {
      map.clear();
      return;
    }
    const length = map.replay(packet, () => {
      feed.markReplayed(null);
      showReplay(null);
    });
    feed.markReplayed(packet);
    showReplay(feed.titleOf(packet), length);
  };
  $('replay')
    .querySelector('button')
    .addEventListener('click', () => map.clear());

  const playback = new Playback({
    serverNow,
    load: (query) => api(`packets?${query}${filter.query()}`),
    show: (reception) => {
      if (filter.matches(reception)) map.play(feed.add(reception), reception);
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
      const { live, paused, speed } = playback;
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
  $('speed').addEventListener('click', () => playback.nextSpeed());
  for (const button of $('ranges').children) {
    button.addEventListener('click', () => {
      for (const other of $('ranges').children) other.setAttribute('aria-pressed', other === button);
      timeline.setHours(Number(button.dataset.hours));
    });
  }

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
  day.textContent = (playback.live ? 'Live' : playback.paused ? 'Paused' : 'Replay') + date;
  $('clock').replaceChildren(clockTime(time), day);
}

// Says that the map shows one packet from the past, and how far along it is.
function showReplay(title, length) {
  document.body.classList.toggle('replaying', title !== null);
  $('replay').hidden = title === null;
  if (title === null) return;
  $('replay').querySelector('span').textContent = title;
  $('replay')
    .querySelector('i')
    .animate([{ transform: 'scaleX(0)' }, { transform: 'scaleX(1)' }], { duration: length, fill: 'forwards' });
}

const OPTIONS_OPEN = 'filters-open';

// The switches take up much of a phone, so there they start closed.
function startOptions() {
  let open = recall(OPTIONS_OPEN) ?? !NARROW.matches;
  const show = () => {
    $('options').hidden = !open;
    $('more-filters').setAttribute('aria-expanded', open);
  };
  show();
  $('more-filters').addEventListener('click', () => {
    open = !open;
    remember(OPTIONS_OPEN, open);
    show();
  });
}

// Tells from the button that a switch is off, as they can be out of sight.
function markOptions(filter) {
  const some = filter.off.size > 0 || hidesAny();
  $('more-filters').classList.toggle('on', some);
  for (const attribute of ['aria-label', 'title']) {
    $('more-filters').setAttribute(attribute, some ? 'Filters, some are off' : 'Filters');
  }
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
