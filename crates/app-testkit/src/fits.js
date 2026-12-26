// Runs in the page. Returns one line for each thing that doesn't fit.
(() => {
  const wrong = [];
  const say = (what, element) =>
    wrong.push(`${what}: ${element.outerHTML.slice(0, 120)}`);

  const width = document.documentElement.scrollWidth;
  if (width > window.innerWidth) wrong.push(`the page is ${width} pixels wide`);

  for (const element of document.querySelectorAll("body *")) {
    if (!element.checkVisibility()) continue;
    const { overflowX } = getComputedStyle(element);
    const beyond = element.scrollWidth - element.clientWidth;
    if (["auto", "scroll"].includes(overflowX) && beyond > 1) {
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
