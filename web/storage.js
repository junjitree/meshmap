// Small choices that last between visits, where the browser allows it.

export function recall(name) {
  try {
    return JSON.parse(localStorage.getItem(name));
  } catch (error) {
    console.warn(error);
    return null;
  }
}

export function remember(name, value) {
  try {
    localStorage.setItem(name, JSON.stringify(value));
  } catch (error) {
    console.warn(error);
  }
}
