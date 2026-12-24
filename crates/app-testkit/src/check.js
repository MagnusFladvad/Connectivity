// Runs in the page. Returns one line for each thing that's wrong.
(() => {
  const wrong = [];
  const say = (what, element) =>
    wrong.push(`${what}: ${element.outerHTML.slice(0, 120)}`);

  if (!document.documentElement.lang) wrong.push("the page has no language");
  if (!document.title) wrong.push("the page has no title");
  if (document.querySelectorAll("h1").length !== 1) {
    wrong.push(`there are ${document.querySelectorAll("h1").length} main headings`);
  }

  const seen = new Set();
  for (const element of document.querySelectorAll("[id]")) {
    if (seen.has(element.id)) say("this ID is used twice", element);
    seen.add(element.id);
  }

  const usable = (element) =>
    !element.closest("[inert]") && element.checkVisibility();

  // A link inside a sentence may be as small as its text.
  for (const element of document.querySelectorAll(
    "button, input, select, textarea, a.button, [role=switch]",
  )) {
    if (!usable(element)) continue;
    const label = element.closest("label");
    const { width, height } = (label ?? element).getBoundingClientRect();
    if (width < 24 || height < 24) say(`${width} by ${height} is too small`, element);
  }

  const canvas = document.createElement("canvas").getContext("2d", {
    willReadFrequently: true,
  });
  const over = (colors) => {
    canvas.clearRect(0, 0, 1, 1);
    for (const color of colors) {
      canvas.fillStyle = color;
      canvas.fillRect(0, 0, 1, 1);
    }
    return [...canvas.getImageData(0, 0, 1, 1).data].slice(0, 3);
  };
  const light = (rgb) => {
    const [r, g, b] = rgb.map((value) => {
      const part = value / 255;
      return part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const behind = (element) => {
    const colors = [];
    for (let at = element; at; at = at.parentElement) {
      colors.unshift(getComputedStyle(at).backgroundColor);
    }
    return ["white", ...colors];
  };
  const contrast = (element, color) => {
    const back = behind(element);
    const [a, b] = [light(over([...back, color])), light(over(back))];
    return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
  };
  for (const element of document.querySelectorAll("body *")) {
    const hasText = [...element.childNodes].some(
      (node) => node.nodeType === Node.TEXT_NODE && node.textContent.trim(),
    );
    const placeholder = element.placeholder && !element.value;
    if (!(hasText || placeholder) || !usable(element)) continue;
    // WCAG asks no contrast of what can't be used now.
    if (element.closest(":disabled, [aria-disabled=true]")) continue;
    const style = getComputedStyle(element, placeholder ? "::placeholder" : null);
    const size = parseFloat(style.fontSize);
    const large = size >= 24 || (size >= 18.66 && Number(style.fontWeight) >= 700);
    const found = contrast(element, style.color);
    if (found < (large ? 3 : 4.5)) say(`contrast ${found.toFixed(2)}`, element);
  }
  return wrong.map((line) => `${line}\n`).join("");
})();
