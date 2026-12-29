// Goals per match: how many matches have each total.
import {linkTo, picks, update} from './address.js';
import {binColors, binLabels, goalsWord} from './basis.js';
import {chartFont, charts, color, commonOptions, hasSegmentLabel, keyboardAccess, seasonMarks} from './charts.js';
import {root} from './loaded.js';
import {percent} from './numbers.js';
import {records} from './payloads.js';

// A RadioNodeList, absent without distribution data.
const distributionControls = root.querySelector('[data-distribution-controls]');
const distributionBin = distributionControls?.elements.namedItem('distribution-bin');
function createDistribution(canvas) {
  canvas.parentElement.style.height = `${records.length * 54 + 45}px`;
  const options = commonOptions();
  options.indexAxis = 'y';
  options.plugins.tooltip.yAlign = 'bottom';
  options.scales = {
    x: {stacked: true, min: 0, max: 100, position: 'top', grid: {display: false}, border: {display: false}, ticks: {stepSize: 25, callback: value => `${value}%`}},
    y: {stacked: true, grid: {display: false}, border: {display: false}, ticks: {autoSkip: false, font: chartFont('xs', 'strong')}},
  };
  options.plugins.datalabels = {
    color: color('--on-fill'), font: chartFont('xs', 'strong'), formatter: percent,
    display: context => hasSegmentLabel(context.chart, context.dataset.data[context.dataIndex]),
  };
  options.plugins.tooltip.callbacks = {
    title: () => '',
    label: item => {
      const row = records[item.dataIndex];
      const detail = `${item.dataset.label}: ${row.bins[item.datasetIndex]} of ${row.played} matches`;
      return hasSegmentLabel(item.chart, item.parsed.x) ? detail : [detail, percent(item.parsed.x)];
    },
  };
  const chart = new Chart(canvas, {
    type: 'bar', plugins: [ChartDataLabels], options,
    data: {labels: records.map(row => row.season), datasets: binLabels.map((label, index) => ({
      label, data: records.map(row => row.bins[index] / row.played * 100),
      backgroundColor: binColors[index], borderColor: color('--paper'), borderWidth: 1,
      hoverBorderColor: color('--gold'), hoverBorderWidth: 2, barThickness: 36,
    }))},
  });
  keyboardAccess(chart, mark => {
    const row = records[mark.index];
    return `${row.season}, ${binLabels[mark.datasetIndex]}: ${row.bins[mark.datasetIndex]} of ${row.played} matches, ${percent(row.bins[mark.datasetIndex] / row.played * 100)}`;
  });
  return chart;
}
function binTrendYAxis() {
  const largestShare = Math.max(...records.flatMap(row => row.bins.map(count => count / row.played * 100)));
  const paddedMax = Math.min(100, largestShare * 1.05);
  const step = paddedMax <= 40 ? 5 : paddedMax <= 60 ? 10 : 20;
  const max = Math.max(step, Math.min(100, Math.ceil(paddedMax / step) * step));
  return {min: 0, max, grid: {color: color('--line')}, border: {display: false},
    ticks: {stepSize: step, autoSkip: false, callback: value => `${value}%`},
    title: {display: true, text: 'Share of matches'}};
}
function createBinTrend(canvas) {
  const first = Number(records[0].season), last = Number(records.at(-1).season);
  const years = Array.from({length: last - first + 1}, (_, index) => String(first + index));
  const byYear = new Map(records.map(row => [row.season, row]));
  const options = commonOptions();
  options.scales = {
    x: {grid: {display: false}, ticks: {maxRotation: 0, autoSkip: true, autoSkipPadding: 20, maxTicksLimit: 11}},
    y: binTrendYAxis(),
  };
  options.plugins.tooltip.callbacks = {
    title: items => {
      const item = items[0];
      if (!item) return '';
      const row = item.chart.binRecords.get(item.label);
      return `${item.label}${row.active ? ' (in progress)' : ''}`;
    },
    label: item => {
      const chart = item.chart, row = chart.binRecords.get(item.label), bin = chart.binIndex;
      return `${binLabels[bin]}: ${row.bins[bin]} of ${row.played} matches (${percent(item.parsed.y)})`;
    },
  };
  const active = index => byYear.get(years[index])?.active;
  const chart = new Chart(canvas, {type: 'line', options,
    data: {labels: years, datasets: [{
      label: '', data: years.map(() => null), spanGaps: false,
      borderColor: binColors[0], backgroundColor: binColors[0], ...seasonMarks(binColors[0], active),
      borderWidth: 2.5, pointRadius: 5, pointHitRadius: 4,
      pointHoverRadius: 8, pointHoverBorderWidth: 2,
    }]},
  });
  chart.binRecords = byYear;
  chart.binActive = active;
  keyboardAccess(chart, mark => {
    const year = chart.data.labels[mark.index], row = chart.binRecords.get(year), bin = chart.binIndex;
    return `${year}${row.active ? ' (in progress)' : ''}, ${binLabels[bin]}: ${row.bins[bin]} of ${row.played} matches, ${percent(row.bins[bin] / row.played * 100)}`;
  });
  return chart;
}
function showBinTrend(chart, bin) {
  const shares = chart.data.labels.map(year => {
    const row = chart.binRecords.get(year);
    return row ? row.bins[bin] / row.played * 100 : null;
  });
  chart.binIndex = bin;
  chart.data.datasets[0].label = binLabels[bin];
  chart.data.datasets[0].data = shares;
  chart.data.datasets[0].borderColor = binColors[bin];
  chart.data.datasets[0].backgroundColor = binColors[bin];
  Object.assign(chart.data.datasets[0], seasonMarks(binColors[bin], chart.binActive));
  chart.canvas.setAttribute('aria-label', `Share of regular-season matches with ${binLabels[bin]}, by season`);
  chart.resize(); chart.update();
}
function sortDistributionTable(params) {
  const body = root.querySelector('[data-distribution-rows]');
  if (!body) return;
  // A sort restored from history shows its table open.
  if (params.has('distribution-sort')) root.querySelector('[data-distribution-values]').open = true;
  const links = [...root.querySelectorAll('[data-distribution-sort]')];
  const keys = links.map(link => link.dataset.distributionSort);
  const requested = params.get('distribution-sort');
  const column = Math.max(0, keys.indexOf(requested));
  const direction = params.get('distribution-order') === 'asc' ? 'asc' : 'desc';
  const rows = [...body.rows];
  rows.sort((a, b) => {
    let comparison;
    if (column < 2) {
      comparison = Number(a.cells[column].dataset.value) - Number(b.cells[column].dataset.value);
    } else {
      comparison = Number(a.cells[column].dataset.value) * Number(b.dataset.matches)
        - Number(b.cells[column].dataset.value) * Number(a.dataset.matches);
    }
    return comparison * (direction === 'asc' ? 1 : -1)
      || Number(b.cells[0].dataset.value) - Number(a.cells[0].dataset.value);
  });
  body.append(...rows);
  links.forEach((link, index) => {
    const selected = index === column;
    link.parentElement.setAttribute('aria-sort', selected ? (direction === 'asc' ? 'ascending' : 'descending') : 'none');
    const selection = new URLSearchParams(params);
    selection.set('view', 'distribution');
    selection.set('distribution-sort', link.dataset.distributionSort);
    selection.set('distribution-order', selected && direction === 'desc' ? 'asc' : 'desc');
    linkTo(link, selection);
  });
}
if (distributionBin) {
  root.querySelector('[data-panel="distribution"] [data-segmented="distribution-bin"]').addEventListener('change', () => update({'distribution-bin': distributionBin.value}));
  distributionControls.addEventListener('submit', event => {
    event.preventDefault(); update({'distribution-bin': distributionBin.value});
  });
}

function showDistribution(params) {
  if (distributionBin) {
    distributionBin.value = ['all', '0', '1', '2', '3', '4'].includes(params.get('distribution-bin'))
      ? params.get('distribution-bin') : 'all';
    const stacked = distributionBin.value === 'all';
    root.querySelector('#explore-distribution-title').textContent = stacked
      ? `Share of regular-season matches by total ${goalsWord}`
      : `Share of regular-season matches with ${binLabels[Number(distributionBin.value)]}`;
    root.querySelector('[data-distribution-stacked-panel]').hidden = !stacked;
    root.querySelector('[data-distribution-trend-panel]').hidden = stacked;
    if (stacked) {
      const chart = charts.distribution || (charts.distribution = createDistribution(root.querySelector('[data-chart="distribution"]')));
      chart.resize(); chart.update('none');
    } else {
      const chart = charts.binTrend || (charts.binTrend = createBinTrend(root.querySelector('[data-chart="bin-trend"]')));
      showBinTrend(chart, Number(distributionBin.value));
    }
  }
  sortDistributionTable(params);
}

export const view = {
  key: 'distribution',
  draw: showDistribution,
  links: [
    ['[data-distribution-sort]', link => update({view: 'distribution', ...picks(link, ['distribution-sort', 'distribution-order'])})],
  ],
};
