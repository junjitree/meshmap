// A row of buttons that each turn one thing on or off.

// `off` is a set of the ids that are off, which the buttons keep up to date.
export function buildSwitches(row, items, off, changed) {
  const buttons = items.map(({ id, content }) => {
    const button = document.createElement('button');
    button.type = 'button';
    button.append(...content);
    const mark = () => button.setAttribute('aria-pressed', !off.has(id));
    mark();
    button.addEventListener('click', () => {
      if (!off.delete(id)) off.add(id);
      mark();
      changed();
    });
    return button;
  });
  row.append(...buttons);
}
