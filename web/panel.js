// The side panel, which slides over the map, and the button that hides it.

import { recall, remember } from '/storage.js';

const STORED = 'panel-hidden';
// As in the style sheet: the panel is then at the bottom, under the time bar.
export const NARROW = matchMedia('(max-width: 760px)');

// The space that an element keeps from the edge of the page.
function gap(element) {
  const { marginRight, marginBottom } = getComputedStyle(element);
  return { right: parseFloat(marginRight), bottom: parseFloat(marginBottom) };
}

export class Panel {
  // `changed` is called when the panel is shown or hidden, and `turned` when it
  // moves between the side and the bottom.
  constructor({ side, bar, button, changed, turned }) {
    Object.assign(this, { side, bar, button, changed });
    this.show(recall(STORED) !== true);
    button.addEventListener('click', () => {
      this.show(!this.shown);
      remember(STORED, !this.shown);
      changed();
    });
    const sizes = new ResizeObserver(() => this.measure());
    sizes.observe(side);
    sizes.observe(bar);
    NARROW.addEventListener('change', () => {
      this.measure();
      turned();
    });
    // Not before, so that nothing slides while the page loads.
    requestAnimationFrame(() => requestAnimationFrame(() => document.body.classList.add('ready')));
  }

  show(shown) {
    this.shown = shown;
    document.body.classList.toggle('panel-hidden', !shown);
    this.button.setAttribute('aria-expanded', shown);
    for (const attribute of ['aria-label', 'title']) {
      this.button.setAttribute(attribute, shown ? 'Hide side panel' : 'Show side panel');
    }
    this.measure();
  }

  // How much of the map is covered, on the right and at the bottom.
  measure() {
    const { side, bar, shown } = this;
    this.cover = NARROW.matches
      ? { right: 0, bottom: bar.offsetHeight + gap(bar).bottom + (shown ? side.offsetHeight + gap(side).bottom : 0) }
      : { right: shown ? side.offsetWidth + gap(side).right : 0, bottom: 0 };
    for (const [edge, size] of Object.entries(this.cover)) {
      document.body.style.setProperty(`--cover-${edge}`, `${size}px`);
    }
  }
}
