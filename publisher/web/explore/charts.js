// What every chart shares: colors, fonts, tooltips, and keyboard and pointer access.
import {newElement} from './elements.js';
import {pointRadius} from './geometry.js';
import {root} from './loaded.js';
import {minus} from './numbers.js';

const status = root.querySelector('[data-chart-status]');
export const charts = {};
const styles = getComputedStyle(root);
export const color = name => styles.getPropertyValue(name).trim();
// Chart text takes its sizes and weights from the stylesheet's type scale.
const remPx = parseFloat(getComputedStyle(document.documentElement).fontSize);
const fontFamily = getComputedStyle(document.body).fontFamily;
const textSize = name => parseFloat(color(`--text-${name}`)) * remPx;
const textWeight = name => color(`--weight-${name}`);
export const chartFont = (size, weight = 'text') => ({family: fontFamily, size: textSize(size), weight: textWeight(weight)});
export const canvasFont = (size, weight = 'text') => `${textWeight(weight)} ${textSize(size)}px ${fontFamily}`;
// Charts take their colors when drawn, so a change of system theme reloads
// the page; the view's state is in the URL. Chart.js's own defaults for
// text and grid lines come from the stylesheet so they follow the theme.
matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => location.reload());
Chart.defaults.color = color('--chart-text-default');
Chart.defaults.borderColor = color('--chart-grid-default');
Chart.defaults.font = chartFont('xs');
export const goalsColor = color('--chart-actual'), xgColor = color('--chart-expected');
// Chart.js formats default ticks with a hyphen-minus.
const numericTick = Chart.Ticks.formatters.numeric;
Chart.defaults.scales.linear.ticks.callback = function (...args) { return minus(numericTick.apply(this, args)); };
// Use the same fit rule for visible labels and tooltip content.
export const hasSegmentLabel = (chart, value) => chart.chartArea && chart.chartArea.width * value / 100 >= 58;
export const commonOptions = () => ({
  responsive: true, maintainAspectRatio: false, animation: false,
  color: color('--muted'), font: chartFont('xs'),
  interaction: {mode: 'nearest', axis: 'xy', intersect: true},
  plugins: {
    legend: {display: false},
    tooltip: {
      backgroundColor: color('--tooltip-bg'), titleColor: color('--tooltip-text'), bodyColor: color('--tooltip-text'), footerColor: color('--tooltip-text'),
      padding: 12, cornerRadius: 5, titleFont: chartFont('sm', 'strong'), bodyFont: chartFont('sm'), footerFont: chartFont('sm', 'strong'), displayColors: false,
      // Coincident points still show one value, rather than a year-wide list.
      filter: (_, index) => index === 0,
    },
  },
});
// Disable Chart.js auto-padding because it changes plot bounds after redraws
// in Safari. Keep the same small edge buffer reserved for points and labels.
export const scatterLayout = (top = 15, bottom = 0) => ({
  autoPadding: false,
  padding: {top, right: 15, bottom, left: 0},
});
const clearChart = chart => {
  if (!chart.keyboardInspecting && !chart.getActiveElements().length && !chart.tooltip?.getActiveElements?.().length) return;
  chart.keyboardInspecting = false;
  chart.setActiveElements([]);
  chart.tooltip.setActiveElements([], {x: 0, y: 0});
  chart.update('none');
};
// A click can pin marks on some charts. Each says how to clear its own.
const pins = [];
export const clearsPins = clear => { pins.push(clear); };
export function dismiss(clearPinned = true) {
  // clearChart redraws only charts with an active mark, and a pin outlasts that.
  if (clearPinned) pins.forEach(clear => clear());
  Object.values(charts).forEach(clearChart);
  status.textContent = '';
}
// Chart.js owns pointer/touch hit testing and tooltip placement. Its public
// active-element API also lets keyboard users inspect the same marks.
// A basis switch rebuilds charts on the same canvases, so each canvas
// listens once and acts on its current chart.
const keyboardCanvases = new WeakSet();
export function keyboardAccess(chart, describe, inspectOnFocus = false) {
  const canvas = chart.canvas;
  chart.keyboardDescribe = describe;
  if (keyboardCanvases.has(canvas)) return;
  keyboardCanvases.add(canvas);
  canvas.addEventListener('keydown', event => {
    const chart = Chart.getChart(canvas);
    if (!chart) return;
    if (event.key === 'Escape') { dismiss(); return; }
    if (!['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    chart.inspectedBy = 'keyboard';
    const marks = [];
    for (let index = 0; index < chart.data.labels.length; index++) {
      chart.data.datasets.forEach((dataset, datasetIndex) => {
        const value = dataset.data[index];
        if (chart.isDatasetVisible(datasetIndex) && (chart.keyboardIncludeMissing || value != null && !chart.getDatasetMeta(datasetIndex).data[index]?.skip) && !dataset.keyboardSkip && (!dataset.keyboardOnce || index === 0) && (!chart.keyboardByIndex || marks.at(-1)?.index !== index)) marks.push({datasetIndex, index});
      });
    }
    if (!marks.length) return;
    const active = chart.getActiveElements()[0];
    let position = marks.findIndex(mark => active && mark.index === active.index && mark.datasetIndex === active.datasetIndex);
    if (event.key === 'Home') position = 0;
    else if (event.key === 'End') position = marks.length - 1;
    else position = Math.max(0, Math.min(marks.length - 1, position + (['ArrowLeft', 'ArrowUp'].includes(event.key) ? -1 : 1)));
    const mark = marks[position];
    const element = chart.getDatasetMeta(mark.datasetIndex).data[mark.index];
    chart.keyboardInspecting = true;
    chart.keyboardInspectionStartedAt = event.timeStamp;
    chart.setActiveElements([mark]);
    chart.tooltip.setActiveElements([mark], element.getCenterPoint());
    chart.update('none');
    status.textContent = chart.keyboardDescribe(mark);
  });
  // A tap or a click also focuses the chart, and inspects the match it is on.
  let pressing = false;
  canvas.addEventListener('pointerdown', () => { pressing = true; });
  for (const type of ['click', 'pointercancel', 'contextmenu', 'blur']) canvas.addEventListener(type, () => { pressing = false; });
  if (inspectOnFocus) canvas.addEventListener('focus', () => {
    if (!pressing && !Chart.getChart(canvas)?.getActiveElements().length) canvas.dispatchEvent(new KeyboardEvent('keydown', {key: 'Home'}));
  });
  canvas.addEventListener('blur', () => { const chart = Chart.getChart(canvas); if (chart) clearChart(chart); status.textContent = ''; });
}
// A score that links to its match's page.
export function matchLink(match) {
  const link = newElement('a', match.score);
  link.href = match.path;
  link.setAttribute('aria-label', `${match.score}, match page`);
  return link;
}
// In a chart of single matches, a click opens the match's page, and so does Enter on
// the match that the keyboard inspects. The first tap on a match shows its details,
// so only a second one opens it. The tooltip's last line says which applies.
export function opensMatches(chart, matches) {
  const canvas = chart.canvas;
  chart.pageMatches = matches;
  if (matchCanvases.has(canvas)) return;
  matchCanvases.add(canvas);
  const open = (index, event) => {
    const path = Chart.getChart(canvas)?.pageMatches()?.[index]?.path;
    if (!path) return;
    if (event.metaKey || event.ctrlKey || event.shiftKey) window.open(path, '_blank', 'noopener');
    else location.assign(path);
  };
  const place = event => {
    const {left, top} = canvas.getBoundingClientRect();
    return {x: event.clientX - left, y: event.clientY - top, native: event};
  };
  const inPlot = (chart, event) => {
    const {left, right, top, bottom} = chart.chartArea, {x, y} = place(event);
    return x >= left && x <= right && y >= top && y <= bottom;
  };
  // Chart.js handles pointer events in the next frame, so find the match from the
  // event, and note before a touch which match has its details open.
  const matchAt = (chart, event) => {
    const {mode, ...options} = chart.options.interaction;
    return chart.getElementsAtEventForMode(place(event), mode, options, false)[0]?.index;
  };
  let touching = false, before;
  const pointed = event => {
    const chart = Chart.getChart(canvas);
    if (!chart?.chartArea) return;
    canvas.style.cursor = inPlot(chart, event) ? 'pointer' : '';
    chart.inspectedBy = event.pointerType === 'touch' ? 'touch' : 'mouse';
    if (event.type !== 'pointerdown') return;
    touching = event.pointerType === 'touch';
    before = chart.tooltip.getActiveElements()[0]?.index;
  };
  // Before Chart.js's own listeners draw the tooltip.
  canvas.addEventListener('pointerdown', pointed, {capture: true});
  canvas.addEventListener('pointermove', pointed, {capture: true});
  canvas.addEventListener('click', event => {
    const chart = Chart.getChart(canvas);
    if (!chart?.chartArea || !inPlot(chart, event)) return;
    const index = matchAt(chart, event);
    if (index === undefined || touching && index !== before) return;
    open(index, event);
  });
  canvas.addEventListener('keydown', event => {
    const chart = Chart.getChart(canvas), active = chart?.getActiveElements()[0];
    if (event.key !== 'Enter' || event.repeat || !active) return;
    event.preventDefault();
    open(active.index, event);
  });
}
const matchCanvases = new WeakSet();
const openHints = {mouse: 'Click for match page', touch: 'Tap again for match page', keyboard: 'Enter for match page'};
export const matchFooter = items => items.length ? openHints[items[0].chart.inspectedBy] || '' : '';
// Season charts draw an in-progress season as a hollow point with a dashed
// segment into it, so it reads as a pace rather than a result.
export function seasonMarks(base, active) {
  const panel = color('--panel');
  const point = context => active(context.dataIndex);
  return {
    pointBorderColor: base,
    pointBackgroundColor: context => point(context) ? panel : base,
    pointBorderWidth: context => point(context) ? 2 : 1,
    pointHoverBackgroundColor: context => point(context) ? panel : base,
    // A panel-colored hover ring would erase a hollow point.
    pointHoverBorderColor: context => point(context) ? base : panel,
    segment: {borderDash: context => active(context.p1DataIndex) ? [5, 4] : undefined},
  };
}
// Chart.js cannot dash a bar's border, so an in-progress Goals − xG bar gets
// its outline here, dashed like the in-progress bars on Team-seasons.
export const inProgressBarOutline = {
  id: 'inProgressBarOutline',
  afterDatasetsDraw(chart) {
    const index = chart.data.datasets.findIndex(dataset => dataset.key === 'gap');
    if (index < 0 || !chart.isDatasetVisible(index)) return;
    const {ctx} = chart;
    chart.getDatasetMeta(index).data.forEach((bar, position) => {
      const row = chart.scoringRecords.get(chart.data.labels[position]);
      const value = chart.data.datasets[index].data[position];
      if (!row?.active || value === null) return;
      const hovered = chart.getActiveElements().some(item => item.datasetIndex === index && item.index === position);
      const {x, y, base, width} = bar.getProps(['x', 'y', 'base', 'width']);
      ctx.save();
      ctx.strokeStyle = hovered ? color('--gold') : bar.options.borderColor;
      ctx.lineWidth = 2;
      ctx.setLineDash([4, 3]);
      ctx.strokeRect(x - width / 2 + 1, Math.min(y, base) + 1, width - 2, Math.max(1, Math.abs(base - y) - 2));
      ctx.restore();
    });
  },
};
export function scatterMarks(chart) {
  return chart.data.datasets.flatMap((dataset, datasetIndex) => chart.isDatasetVisible(datasetIndex)
    ? dataset.data.flatMap((value, index) => value?.x != null && value?.y != null
      ? [{index, datasetIndex, x: chart.scales.x.getPixelForValue(value.x), y: chart.scales.y.getPixelForValue(value.y)}] : []) : []);
}
export function fitScatterPoints(chart) {
  chart.scatterPointRadius = pointRadius(scatterMarks(chart), chart.chartArea);
}
export function wrapTooltip(chart, lines) {
  const length = Math.max(24, Math.floor((chart.width - 40) / 7));
  return lines.flatMap(line => {
    const wrapped = [''];
    for (const word of line.split(' ')) {
      const last = wrapped.length - 1;
      if (wrapped[last] && wrapped[last].length + word.length + 1 > length) wrapped.push(word);
      else wrapped[last] += `${wrapped[last] ? ' ' : ''}${word}`;
    }
    return wrapped;
  });
}
