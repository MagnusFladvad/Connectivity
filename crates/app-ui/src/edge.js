// Lets the user set the width of the side, by dragging its edge or with the
// arrow keys. Until then the side is as wide as its names need. The width is
// kept in the browser or window.
(() => {
  const app = document.querySelector(".app");
  const side = app?.querySelector(".side");
  const edge = app?.querySelector(".edge");
  if (!edge || edge.dataset.ready) return;
  edge.dataset.ready = "true";

  const rem = parseFloat(getComputedStyle(document.documentElement).fontSize);
  const least = 12 * rem;
  const most = () => Math.max(least, window.innerWidth / 2);
  const width = () => side.getBoundingClientRect().width;

  // Without a width, the side fits its names again.
  const set = (wanted) => {
    if (wanted === null) {
      app.style.removeProperty("--aside");
      localStorage.removeItem("side");
      return;
    }
    const pixels = Math.round(Math.min(Math.max(wanted, least), most()));
    app.style.setProperty("--aside", `${pixels}px`);
    localStorage.setItem("side", pixels);
  };
  const kept = Number(localStorage.getItem("side"));
  if (kept > 0) set(kept);

  new ResizeObserver(() => {
    app.style.setProperty("--side", `${Math.round(width())}px`);
    edge.setAttribute("aria-valuenow", Math.round(width()));
    edge.setAttribute("aria-valuemin", least);
    edge.setAttribute("aria-valuemax", Math.round(most()));
  }).observe(side);

  edge.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    edge.setPointerCapture(event.pointerId);
    const offset = width() - event.clientX;
    const move = (event) => set(event.clientX + offset);
    edge.addEventListener("pointermove", move);
    edge.addEventListener("lostpointercapture", () => edge.removeEventListener("pointermove", move), { once: true });
  });
  // For who can't drag: as narrow as it goes, and back.
  edge.addEventListener("dblclick", () => set(app.style.getPropertyValue("--aside") ? null : least));
  edge.addEventListener("keydown", (event) => {
    const wanted = {
      ArrowLeft: width() - rem,
      ArrowRight: width() + rem,
      Home: least,
      End: most(),
      Enter: null,
    }[event.key];
    if (wanted === undefined) return;
    event.preventDefault();
    set(wanted);
  });
})();
