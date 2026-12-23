type Color = [red: number, green: number, blue: number, alpha: number];

/**
 * Lists a page's text whose contrast with what is behind it is below WCAG AA: 4.5:1, or 3:1
 * for large text. It runs in the page. It works out the background from each ancestor's
 * color. It skips text over a background image, which can't be judged this way, and
 * disabled and invisible text. Text that charts draw isn't text here.
 */
export function findLowContrast(): string[] {
  const parse = (value: string): Color | null => {
    const parts = (text: string) =>
      text
        .split(/[\s,/]+/)
        .filter(Boolean)
        .map(Number);
    const rgb = /^rgba?\(([^)]+)\)$/.exec(value)?.[1];
    const srgb = /^color\(srgb ([^)]+)\)$/.exec(value)?.[1];
    const text = rgb ?? srgb;
    if (text === undefined) return null;
    const scale = rgb === undefined ? 255 : 1;
    const [red = 0, green = 0, blue = 0, alpha = 1] = parts(text);
    return [red * scale, green * scale, blue * scale, alpha];
  };
  const over = (top: Color, bottom: Color): Color => {
    const mix = (index: 0 | 1 | 2) => top[index] * top[3] + bottom[index] * (1 - top[3]);
    return [mix(0), mix(1), mix(2), 1];
  };
  const luminance = ([red, green, blue]: Color) => {
    const linear = (value: number) => {
      const part = value / 255;
      return part <= 0.03928 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4;
    };
    return 0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue);
  };
  const background = (element: Element): Color | null => {
    const layers: Color[] = [];
    for (let node: Element | null = element; node; node = node.parentElement) {
      const style = getComputedStyle(node);
      if (style.backgroundImage !== "none") return null;
      const color = parse(style.backgroundColor);
      if (color === null) return null;
      if (color[3] > 0) layers.push(color);
      if (color[3] >= 1) break;
    }
    return layers.reduceRight((below, layer) => over(layer, below), [255, 255, 255, 1] as Color);
  };

  const failures = new Map<string, string>();
  for (const element of document.querySelectorAll("body *")) {
    if (element.closest('svg, canvas, select, [hidden], :disabled, [aria-disabled="true"]')) {
      continue;
    }
    const text = [...element.childNodes]
      .filter((node) => node.nodeType === Node.TEXT_NODE)
      .map((node) => node.textContent)
      .join("")
      .trim();
    if (!text || !element.checkVisibility({ opacityProperty: true, visibilityProperty: true })) {
      continue;
    }
    const { width, height } = element.getBoundingClientRect();
    if (width < 2 || height < 2) continue;
    const style = getComputedStyle(element);
    const behind = background(element);
    const ink = parse(style.color);
    if (behind === null || ink === null) continue;
    const front = luminance(over(ink, behind));
    const back = luminance(behind);
    const ratio = (Math.max(front, back) + 0.05) / (Math.min(front, back) + 0.05);
    const size = Number.parseFloat(style.fontSize);
    const large = size >= 24 || (size >= 18.66 && Number(style.fontWeight) >= 700);
    if (ratio >= (large ? 3 : 4.5)) continue;
    const name = [element.tagName.toLowerCase(), ...element.classList].join(".");
    const key = `${name} ${style.color} on ${behind.slice(0, 3).map(Math.round).join(",")}`;
    if (!failures.has(key)) {
      failures.set(key, `${key} ${ratio.toFixed(2)}:1 ${JSON.stringify(text.slice(0, 40))}`);
    }
  }
  return [...failures.values()];
}
