// Notes what the page gets and changes, so that a test that fails can say what
// its last clicks hit.
(() => {
  if (window.noted) return;
  const start = performance.now();
  const tag = (node) => node.outerHTML?.match(/^<[^>]*>/)?.[0] ?? node.nodeName ?? "window";
  const note = (what, node) => {
    window.noted.push(`${Math.round(performance.now() - start)} ms: ${what} ${tag(node)}`);
    if (window.noted.length > 30) window.noted.shift();
  };
  window.noted = [];
  for (const name of ["pointerdown", "pointerup", "click", "keydown", "focusin", "resize"]) {
    window.addEventListener(
      name,
      (event) => note(event.clientX === undefined ? name : `${name} at ${event.clientX}, ${event.clientY}`, event.target),
      true,
    );
  }
  new MutationObserver((changes) => {
    for (const change of changes) {
      for (const node of change.addedNodes) if (node.outerHTML) note("new", node);
      for (const node of change.removedNodes) if (node.outerHTML) note("gone", node);
    }
  }).observe(document.body, { childList: true, subtree: true });
})();
