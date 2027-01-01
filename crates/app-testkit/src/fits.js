// Runs in the page. Returns one line for each thing that doesn't fit.
(() => {
  const wrong = [];
  const say = (what, element) =>
    wrong.push(`${what}: ${element.outerHTML.slice(0, 120)}`);

  const width = document.documentElement.scrollWidth;
  if (width > window.innerWidth) wrong.push(`the page is ${width} pixels wide`);

  const app = document.querySelector(".app")?.getBoundingClientRect();
  if (app && app.bottom < window.innerHeight - 1) {
    wrong.push(`the app ends at ${app.bottom} of ${window.innerHeight} pixels`);
  }

  for (const element of document.querySelectorAll("body *")) {
    if (!element.checkVisibility()) continue;
    const { overflowX } = getComputedStyle(element);
    const beyond = element.scrollWidth - element.clientWidth;
    // A grid of days keeps its shape in a window that is as narrow as a phone
    // (WCAG 1.4.10 allows that where the place of things has a meaning).
    const mayScroll = window.innerWidth < 400 && element.matches(".grid-of-days");
    if (["auto", "scroll"].includes(overflowX) && beyond > 1 && !mayScroll) {
      say(`${beyond} pixels are beyond the side`, element);
    }
    // Nobody can scroll to what is before the start.
    if (element.closest(".menu > ul")) {
      const start = element.getBoundingClientRect().left;
      for (let box = element.parentElement; box; box = box.parentElement) {
        const isCut = box === document.documentElement || getComputedStyle(box).overflowX !== "visible";
        if (isCut && start < box.getBoundingClientRect().left - 1) {
          say("it starts before what can be seen", element);
          break;
        }
      }
    }
    // Text in a column of a few letters can't be read.
    for (const node of element.childNodes) {
      const text = node.nodeType === Node.TEXT_NODE ? node.textContent.trim() : "";
      if (!text) continue;
      const range = document.createRange();
      range.selectNodeContents(node);
      const lines = new Set([...range.getClientRects()].map((line) => Math.round(line.top)));
      if (lines.size > 2 && text.length / lines.size < 8) {
        say(`${text.length} letters are on ${lines.size} lines`, element);
      }
    }
  }
  return wrong.map((line) => `${line}\n`).join("");
})();
