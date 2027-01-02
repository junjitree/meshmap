// Which nodes and senders to show packets for, and the controls to pick them.

const MAX_RESULTS = 8;
// As many as the server takes.
const MAX_PICKS = 20;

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

  get active() {
    return this.picks.size > 0;
  }

  // The picked nodes, or null when every node counts.
  get keys() {
    if (!this.active) return null;
    return new Set([...this.picks.values()].flatMap(({ node }) => node ?? []));
  }

  // The same rule as `FilterQuery::resolve` on the server.
  matches({ hops, sender }) {
    if (!this.active) return true;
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

  // What is picked, in words.
  get summary() {
    return [...this.picks.values()].map((pick) => this.label(pick)).join(', ');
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
