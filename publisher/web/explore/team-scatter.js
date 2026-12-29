// Compare teams: actual against expected.
import {chartFont, charts, clearsPins, color, commonOptions, fitScatterPoints, keyboardAccess, scatterLayout, scatterMarks} from './charts.js';
import {layoutLogos} from './geometry.js';
import {root} from './loaded.js';
import {fixed, numberText, signed} from './numbers.js';
import {teamDescription, teamMetric} from './team-values.js';

export const scatterLogoToggle = root.querySelector('[data-team-scatter-logos]');
const scatterSelection = root.querySelector('[data-team-scatter-selection]');
const scatterSelectionTitle = root.querySelector('[data-team-scatter-selection-title]');
const scatterSelectionTeams = root.querySelector('[data-team-scatter-selection-teams]');
const scatterGuideValues = root.querySelector('[data-team-scatter-guide-values]');
export function clearScatterSelection(chart, update = true) {
  if (!chart) return;
  chart.scatterPinnedIndexes = [];
  chart.scatterGuideSource = null;
  chart.scatterProjectionHover = null;
  chart.canvas.style.cursor = '';
  chart.canvas.title = '';
  scatterSelection.hidden = true;
  scatterSelectionTeams.replaceChildren();
  scatterGuideValues.textContent = '';
  if (update) chart.update('none');
}
clearsPins(() => clearScatterSelection(charts.teamScatter, Boolean(charts.teamScatter?.scatterPinnedIndexes?.length)));
export function drawScatterLogos(chart) {
  const layer = chart.canvas.parentElement.querySelector('[data-team-scatter-logo-layer]');
  if (!layer) return;
  layer.hidden = !chart.scatterShowLogos;
  if (!chart.scatterShowLogos) return;
  const rows = chart.teamRows || [];
  const logoRows = rows.filter(row => row.logo);
  const images = chart.scatterLogoImages || (chart.scatterLogoImages = new Map());
  const logoKey = logoRows.map(row => `${row.id}\0${row.logo}`).join('\x01');
  if (chart.scatterLogoKey !== logoKey) {
    const logoElements = logoRows.map(row => {
      let image = images.get(row.id);
      if (!image) {
        image = document.createElement('img');
        image.className = 'explore-scatter-logo';
        image.alt = '';
        image.draggable = false;
        images.set(row.id, image);
      }
      if (image.dataset.logo !== row.logo) {
        image.dataset.logo = row.logo;
        image.src = row.logo;
      }
      image.title = row.name;
      image.style.visibility = 'hidden';
      return image;
    });
    layer.replaceChildren(...logoElements);
    chart.scatterLogoKey = logoKey;
  }
  for (const image of layer.children) image.style.visibility = 'hidden';
  const anchorDataset = chart.data.datasets.findIndex((_, index) => chart.isDatasetVisible(index));
  if (anchorDataset < 0) return;
  const obstacles = scatterMarks(chart);
  const points = obstacles.filter(point => point.datasetIndex === anchorDataset);
  const radius = (chart.scatterPointRadius || 6) + 3;
  const canvasBounds = chart.canvas.getBoundingClientRect();
  const layerBounds = layer.getBoundingClientRect();
  const offsetX = canvasBounds.left - layerBounds.left;
  const offsetY = canvasBounds.top - layerBounds.top;
  // Establish small labels first, then enlarge without displacing neighbors.
  const usable = point => {
    const image = rows[point.index]?.logo && images.get(rows[point.index].id);
    return Boolean(image) && !(image.complete && !image.naturalWidth);
  };
  for (const label of layoutLogos(points, obstacles, chart.chartArea, radius, usable)) {
    const {left, top} = label.rect;
    const image = images.get(rows[label.point.index].id);
    image.style.width = image.style.height = `${label.rect.right - left}px`;
    image.style.left = `${left + offsetX}px`;
    image.style.top = `${top + offsetY}px`;
    image.style.visibility = 'visible';
  }
}
function showScatterSelection(chart, indexes) {
  const selected = [...new Set(indexes)].filter(index => chart.teamRows[index]);
  if (!selected.length) {
    clearScatterSelection(chart);
    return;
  }
  chart.scatterPinnedIndexes = selected;
  chart.scatterGuideSource = 'point';
  chart.scatterProjectionHover = null;
  chart.canvas.title = '';
  scatterSelectionTitle.textContent = selected.length === 1 ? 'Selected point' : `${selected.length} teams at this point`;
  scatterSelectionTeams.replaceChildren(...selected.map(index => {
    const row = chart.teamRows[index];
    const value = teamMetric(row, chart.teamMeasure, chart.teamUnits);
    const suffix = chart.teamUnits === 'total' ? ' total' : ' per match';
    const display = number => chart.teamUnits === 'total' ? String(number) : fixed(number);
    const card = document.createElement('article');
    card.className = 'explore-scatter-selection-team';
    const name = document.createElement('h4');
    name.textContent = row.name;
    card.append(name);
    [
      `${chart.teamMeasure.expected}: ${display(value.expected)}${suffix}`,
      `${chart.teamMeasure.actual}: ${display(value.actual)}${suffix}`,
      `Gap: ${signed(value.actual - value.expected)}${suffix}`,
      `${row.played} played`,
    ].forEach(line => {
      const detail = document.createElement('p');
      detail.textContent = line;
      card.append(detail);
    });
    return card;
  }));
  updateScatterGuideValues(chart);
  scatterSelection.hidden = false;
  chart.update('none');
}
function scatterProjectionPoints(chart) {
  const index = chart.scatterPinnedIndexes?.[0];
  const row = chart.teamRows?.[index];
  if (!row) return [];
  const values = teamMetric(row, chart.teamMeasure, chart.teamUnits);
  return [
    {source: 'expected', value: values.expected, label: chart.teamMeasure.expected},
    {source: 'actual', value: values.actual, label: chart.teamMeasure.actual},
  ];
}
function scatterProjectionAt(chart, x, y) {
  if (!Number.isFinite(x) || !Number.isFinite(y)) return null;
  const targets = scatterProjectionPoints(chart).map(target => ({
    ...target,
    x: chart.scales.x.getPixelForValue(target.value),
    y: chart.scales.y.getPixelForValue(target.value),
  }));
  return targets.map(target => ({...target, distance: Math.hypot(target.x - x, target.y - y)}))
    .filter(target => target.distance <= 11)
    .sort((a, b) => a.distance - b.distance)[0] || null;
}
function updateScatterGuideValues(chart) {
  const row = chart.teamRows?.[chart.scatterPinnedIndexes?.[0]];
  if (!row) {
    scatterGuideValues.textContent = '';
    return;
  }
  const value = teamMetric(row, chart.teamMeasure, chart.teamUnits);
  const expected = chart.scatterGuideSource === 'expected' ? value.expected :
    chart.scatterGuideSource === 'actual' ? value.actual : value.expected;
  const actual = chart.scatterGuideSource === 'expected' ? value.expected : value.actual;
  const suffix = chart.teamUnits === 'total' ? ' total' : ' per match';
  const display = number => chart.teamUnits === 'total' ? String(number) : fixed(number);
  scatterGuideValues.textContent = `Guides: ${chart.teamMeasure.expected} ${display(expected)} · ${chart.teamMeasure.actual} ${display(actual)}${suffix}`;
}
export function createTeamScatter(canvas) {
  const options = commonOptions();
  options.layout = scatterLayout();
  options.interaction = {mode: 'point', intersect: true};
  options.onClick = (event, activeElements, chart) => {
    const target = scatterProjectionAt(chart, event.x, event.y);
    const nearbyPoints = activeElements.filter(mark => mark.datasetIndex === 0).map(mark => {
      const center = chart.getDatasetMeta(0).data[mark.index].getCenterPoint();
      return Math.hypot(center.x - event.x, center.y - event.y);
    });
    // A visible team dot remains the first click target when it overlaps a guide marker.
    if (target && (!nearbyPoints.length || Math.min(...nearbyPoints) > 8)) {
      chart.scatterGuideSource = target.source;
      updateScatterGuideValues(chart);
      chart.update('none');
      return;
    }
    const points = activeElements.filter(mark => mark.datasetIndex === 0).map(mark => {
      const center = chart.getDatasetMeta(0).data[mark.index].getCenterPoint();
      const x = Number.isFinite(event.x) ? event.x : center.x;
      const y = Number.isFinite(event.y) ? event.y : center.y;
      return {index: mark.index, distance: Math.hypot(center.x - x, center.y - y)};
    });
    if (!points.length) {
      showScatterSelection(chart, []);
      return;
    }
    // Point-mode hit testing can include nearby dots; pin the nearest dot and
    // retain every team only when their centers share the same location.
    const nearest = Math.min(...points.map(point => point.distance));
    showScatterSelection(chart, points
      .filter(point => point.distance <= nearest + .25)
      .map(point => point.index));
  };
  options.onHover = (event, activeElements, chart) => {
    const target = scatterProjectionAt(chart, event.x, event.y);
    const source = target?.source || null;
    const projectionChanged = chart.scatterProjectionHover !== source;
    chart.scatterProjectionHover = source;
    chart.canvas.style.cursor = target ? 'crosshair' : activeElements.length ? 'pointer' : '';
    chart.canvas.title = target ? `Click to set both guides to ${target.label} ${chart.teamUnits === 'total' ? numberText(target.value) : fixed(target.value)}` : '';
    if (projectionChanged && chart.scatterPinnedIndexes?.length) chart.update('none');
  };
  options.scales = {
    x: {type: 'linear', grid: {color: color('--line')}, border: {display: false},
      ticks: {includeBounds: false, maxTicksLimit: 6}, title: {display: true, text: 'Expected per match'}},
    y: {type: 'linear', grid: {color: color('--line')}, border: {display: false},
      ticks: {includeBounds: false, maxTicksLimit: 6}, title: {display: true, text: 'Actual per match'}},
  };
  // Point mode exposes teams that share a location instead of silently picking one.
  options.plugins.tooltip.filter = (_, index) => index < 3;
  options.plugins.tooltip.callbacks = {
    title: items => items.length === 1 ? '' : 'Nearby teams',
    label: item => [item.chart.teamRows[item.dataIndex].name, ...teamDescription(item.chart, item.dataIndex)],
    footer: items => {
      const overlapping = items[0]?.chart.getActiveElements().length || 0;
      return overlapping > items.length ? `+${overlapping - items.length} more; see the table below the plot` : '';
    },
  };
  options.plugins.datalabels = {
    align: 'top', anchor: 'center', clamp: true, clip: false,
    color: color('--ink'), backgroundColor: color('--panel'), borderColor: color('--line'),
    borderRadius: 3, borderWidth: 1, padding: 3,
    font: chartFont('xs', 'quiet'),
    display: context => {
      if (context.chart.scatterShowLogos) return false;
      if (context.chart.scatterPinnedIndexes?.[0] === context.dataIndex) return true;
      return context.active ? 'auto' : false;
    },
    formatter: (_, context) => context.chart.teamRows?.[context.dataIndex]?.name || '',
  };
  const chart = new Chart(canvas, {
    type: 'scatter', options,
    plugins: [{id: 'teamScatterParity',
      afterLayout: fitScatterPoints,
      beforeDatasetsDraw(chart) {
        const {x, y} = chart.scales, ctx = chart.ctx;
        ctx.save(); ctx.strokeStyle = color('--muted'); ctx.lineWidth = 1.5; ctx.setLineDash([6, 5]);
        ctx.beginPath(); ctx.moveTo(x.getPixelForValue(x.min), y.getPixelForValue(x.min));
        ctx.lineTo(x.getPixelForValue(x.max), y.getPixelForValue(x.max)); ctx.stroke(); ctx.restore();
      },
      afterDatasetsDraw(chart) {
        drawScatterLogos(chart);
        const selectedIndex = chart.scatterPinnedIndexes?.[0]
          ?? chart.getActiveElements().find(mark => mark.datasetIndex === 0)?.index;
        if (selectedIndex === undefined) return;
        const point = chart.getDatasetMeta(0).data[selectedIndex];
        if (!point || point.skip) return;
        const area = chart.chartArea;
        const source = chart.scatterPinnedIndexes?.length ? chart.scatterGuideSource : 'point';
        const row = chart.teamRows[selectedIndex];
        const value = teamMetric(row, chart.teamMeasure, chart.teamUnits);
        const guideX = source === 'actual' ? value.actual : value.expected;
        const guideY = source === 'expected' ? value.expected : value.actual;
        const x = chart.scales.x.getPixelForValue(guideX);
        const y = chart.scales.y.getPixelForValue(guideY);
        const ctx = chart.ctx;
        ctx.save(); ctx.strokeStyle = color('--gold'); ctx.lineWidth = 1.5; ctx.setLineDash([4, 4]);
        ctx.beginPath(); ctx.moveTo(area.left, y); ctx.lineTo(area.right, y); ctx.moveTo(x, area.top); ctx.lineTo(x, area.bottom); ctx.stroke();
        ctx.setLineDash([]); ctx.beginPath(); ctx.arc(x, y, 11, 0, Math.PI * 2); ctx.stroke();
        if (chart.scatterPinnedIndexes?.length) {
          for (const target of scatterProjectionPoints(chart)) {
            const targetX = chart.scales.x.getPixelForValue(target.value);
            const targetY = chart.scales.y.getPixelForValue(target.value);
            const active = target.source === chart.scatterProjectionHover;
            ctx.beginPath(); ctx.arc(targetX, targetY, 4.25, 0, Math.PI * 2);
            ctx.fillStyle = active ? color('--highlight') : color('--panel');
            ctx.strokeStyle = color('--gold'); ctx.lineWidth = active ? 2.5 : 1.5;
            ctx.fill(); ctx.stroke();
          }
        }
        ctx.restore();
      },
    }, ChartDataLabels],
    data: {labels: [], datasets: [{
      label: 'Teams', data: [], backgroundColor: [], borderColor: color('--panel'), borderWidth: 1.5,
      pointRadius: context => context.chart.scatterPointRadius || 6, pointHitRadius: 6,
      pointHoverRadius: context => (context.chart.scatterPointRadius || 6) + 3,
      pointHoverBorderColor: color('--gold'), pointHoverBorderWidth: 2,
    }]},
  });
  chart.scatterPinnedIndexes = [];
  chart.scatterGuideSource = null;
  chart.scatterShowLogos = scatterLogoToggle.checked;
  keyboardAccess(chart, mark => `${chart.teamRows[mark.index].name}. ${teamDescription(chart, mark.index).join('. ')}`);
  return chart;
}
scatterLogoToggle.addEventListener('change', () => {
  if (!charts.teamScatter) return;
  charts.teamScatter.scatterShowLogos = scatterLogoToggle.checked;
  charts.teamScatter.update('none');
});
root.querySelector('[data-team-scatter-clear]').addEventListener('click', () => clearScatterSelection(charts.teamScatter));
