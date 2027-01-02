// Which packets to show, by node, sender and type, and the controls for that.

import { TYPES } from '/key.js';
import { recall, remember } from '/storage.js';
import { buildSwitches } from '/switches.js';

const MAX_RESULTS = 8;
// As many as the server takes.
const MAX_PICKS = 20;

// There are too many types for a switch each.
const GROUPS = new Map([
  ['Adverts', ['advert']],
  ['Channel', ['group-text', 'group-data']],
  ['Direct', ['text']],
]);
const grouped = [...GROUPS.values()].flat();
GROUPS.set(
  'Other',
  Object.keys(TYPES).filter((type) => !grouped.includes(type)),
);
const TYPES_OFF = 'hidden-packets';

const button = (className, ...content) => {
  const element = document.createElement('button');
  element.type = 'button';
  element.className = className;
  element.append(...content);
  return element;
};

export class Filter {
  // `loadSenders` fetches every name that messages say they are from.
  constructor({ root, nodes, loadSenders, changed }) {
    Object.assign(this, { nodes, loadSenders, changed });
    this.picks = new Map();
    this.senders = [];
    // The groups of types that are turned off.
    this.off = new Set(recall(TYPES_OFF) ?? []);
    const switches = [...GROUPS.keys()].map((name) => ({ id: name, content: [name] }));
    buildSwitches(root.querySelector('#types'), switches, this.off, () => {
      remember(TYPES_OFF, [...this.off]);
      this.changed();
    });
    this.chips = root.querySelector('#picks');
    this.input = root.querySelector('#search');
    this.results = root.querySelector('#results');
    this.input.addEventListener('focus', () => this.openSearch());
    this.input.addEventListener('input', () => this.search());
    root.addEventListener('keydown', ({ key }) => {
      if (key === 'Escape') this.closeSearch();
    });
    root.addEventListener('focusout', ({ relatedTarget }) => {
      if (!root.contains(relatedTarget)) this.closeSearch();
    });
    // Safari does not focus a pressed button, which would close the results
    // before the press counts.
    this.results.addEventListener('pointerdown', (e) => e.preventDefault());
  }

  // Whether anything is left out.
  get active() {
    return this.picks.size > 0 || this.off.size > 0;
  }

  // The types to show, or null for all.
  get types() {
    if (!this.off.size) return null;
    return [...GROUPS].flatMap(([name, types]) => (this.off.has(name) ? [] : types));
  }

  // The picked nodes, or null when every node counts.
  get keys() {
    if (!this.picks.size) return null;
    return new Set([...this.picks.values()].flatMap(({ node }) => node ?? []));
  }

  // The same rule as `FilterQuery::resolve` on the server.
  matches({ hops, sender, type }) {
    if (this.types && !this.types.includes(type)) return false;
    if (!this.picks.size) return true;
    const picks = [...this.picks.values()];
    return picks.some(({ node, name }) => {
      if (!node) return sender === name;
      return (sender !== null && sender === this.nodes.get(node)?.name) || hops.some(({ key }) => key === node);
    });
  }

  // For the end of a request.
  query() {
    if (!this.active) return '';
    const picks = [...this.picks.values()];
    const filter = {
      nodes: picks.flatMap(({ node }) => node ?? []),
      senders: picks.flatMap(({ name }) => name ?? []),
      types: this.types,
    };
    return `&filter=${encodeURIComponent(JSON.stringify(filter))}`;
  }

  toggle(pick) {
    const id = JSON.stringify(pick);
    if (!this.picks.delete(id)) {
      if (this.picks.size === MAX_PICKS) this.picks.delete(this.picks.keys().next().value);
      this.picks.set(id, pick);
    }
    this.refresh();
    this.changed();
  }

  clear() {
    this.picks.clear();
    this.refresh();
    this.changed();
  }

  label({ node, name }) {
    return node ? (this.nodes.get(node)?.name ?? node.slice(0, 8)) : `“${name}”`;
  }

  // What is shown, in words.
  get summary() {
    const shown = [...GROUPS.keys()].filter((name) => !this.off.has(name));
    const types = this.off.size ? [shown.join(' + ') || 'No packets'] : [];
    return [...types, ...[...this.picks.values()].map((pick) => this.label(pick))].join(', ');
  }

  refresh() {
    const chips = [...this.picks.values()].map((pick) => {
      const name = document.createElement('span');
      name.textContent = this.label(pick);
      const chip = button('pick', name, '×');
      chip.setAttribute('aria-label', `Stop filtering by ${this.label(pick)}`);
      chip.addEventListener('click', () => this.toggle(pick));
      return chip;
    });
    if (chips.length > 1) {
      const all = button('clear', 'Clear all');
      all.addEventListener('click', () => this.clear());
      chips.push(all);
    }
    this.chips.replaceChildren(...chips);
    this.chips.hidden = !chips.length;
  }

  async openSearch() {
    this.search();
    try {
      this.senders = await this.loadSenders();
    } catch (error) {
      console.error(error);
      return;
    }
    if (document.activeElement === this.input) this.search();
  }

  closeSearch() {
    this.results.hidden = true;
  }

  search() {
    const wanted = this.input.value.trim().toLowerCase();
    const nodes = [...this.nodes.values()].map(({ key, role }) => ({ pick: { node: key }, detail: role }));
    // A node's own messages come with the node.
    const named = new Set([...this.nodes.values()].map(({ name }) => name));
    const senders = this.senders
      .filter((name) => !named.has(name))
      .map((name) => ({ pick: { name }, detail: 'name on messages' }));
    const found = [...nodes, ...senders]
      .map((option) => ({ ...option, label: this.label(option.pick) }))
      .filter(({ pick, label }) => !this.picks.has(JSON.stringify(pick)) && label.toLowerCase().includes(wanted))
      .sort((a, b) => a.label.localeCompare(b.label));
    const rows = found.slice(0, MAX_RESULTS).map(({ pick, label, detail }) => {
      const name = document.createElement('span');
      name.textContent = label;
      const about = document.createElement('small');
      about.textContent = detail;
      const option = button('', name, about);
      option.addEventListener('click', () => {
        this.input.value = '';
        this.input.blur();
        this.closeSearch();
        this.toggle(pick);
      });
      const row = document.createElement('li');
      row.append(option);
      return row;
    });
    const rest = found.length - rows.length;
    if (!found.length || rest) {
      const note = document.createElement('li');
      note.className = 'note';
      note.textContent = rest ? `${rest} more. Keep typing to narrow it down.` : 'Nothing by that name.';
      rows.push(note);
    }
    this.results.replaceChildren(...rows);
    this.results.hidden = false;
  }
}
