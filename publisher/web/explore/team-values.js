// A team's values, how a chart describes them, and their order in a table.
import {teamMeasures} from './basis.js';
import {plotDomain} from './geometry.js';
import {fixed, signed} from './numbers.js';
import {passMeasures} from './passing.js';

export function teamDescription(chart, index) {
  const row = chart.teamRows[index], measure = chart.teamMeasure;
  const units = chart.teamUnits || 'per-match';
  const value = teamMetric(row, measure, units);
  const suffix = units === 'total' ? ' total' : ' per match';
  return [
    `${measure.actual}: ${units === 'total' ? value.actual : fixed(value.actual)}${suffix}`,
    `${measure.expected}: ${value.expected === null ? 'unavailable' : `${fixed(value.expected)}${suffix}`}`,
    `Gap: ${value.expected === null ? 'unavailable' : `${signed(value.actual - value.expected)}${suffix}`}`,
    `${row.played} played`,
  ];
}
export function teamMetric(row, measure, units = 'per-match') {
  return (units === 'total' ? row.totals : row.values)[measure.index];
}
export function teamValue(row, measure, column, units = 'per-match') {
  const value = teamMetric(row, measure, units);
  if (column === 'name') return row.name;
  if (column === 'played') return row.played;
  if (Object.hasOwn(passMeasures, column)) return row[passMeasures[column].field];
  if (column === 'gap') return value.expected === null ? null : value.actual - value.expected;
  return value[column];
}
export function teamSortMetric(key) {
  for (const name of ['difference', 'for', 'against', 'points']) {
    if (key.startsWith(`${name}-`)) return {measure: teamMeasures[name], column: key.slice(name.length + 1)};
  }
  return {measure: teamMeasures.difference, column: key};
}
export function sortedTeams(rows, measure, column, order, units = 'per-match') {
  return [...rows].sort((a, b) => {
    const x = teamValue(a, measure, column, units), y = teamValue(b, measure, column, units);
    if (x === null || y === null) {
      if (x !== y) return (x === null) - (y === null);
    } else if (x !== y) {
      return (x < y ? -1 : 1) * (order === 'asc' ? 1 : -1);
    }
    return a.name.localeCompare(b.name) || a.id.localeCompare(b.id);
  });
}
export function scatterDomain(rows, measure, units, roundBounds = false) {
  const values = rows.flatMap(row => {
    const metric = teamMetric(row, measure, units);
    return [metric.actual, metric.expected];
  });
  return plotDomain(values, measure.index === 2, roundBounds);
}
