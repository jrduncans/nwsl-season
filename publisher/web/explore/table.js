// Scoring by season, as a table.
import {update} from './address.js';
import {root} from './loaded.js';

// The table holds both bases' rows; bars scale to the shown basis.
function styleTable() {
  const cells = [...root.querySelectorAll('.explore-rate')].filter(cell => cell.closest('tr').dataset.basisOnly === root.dataset.basis);
  const maximum = Math.max(1, ...cells.map(cell => Number(cell.dataset.value)));
  cells.forEach(cell => {
    if (cell.dataset.value !== '') cell.style.setProperty('--rate-width', String(Number(cell.dataset.value) / maximum));
  });
  root.querySelectorAll('.explore-gap').forEach(cell => {
    if (cell.dataset.value === '' || cell.dataset.direction) return;
    const value = Number(cell.dataset.value);
    cell.dataset.direction = value > 0 ? 'positive' : value < 0 ? 'negative' : 'zero';
  });
}
function sortTable(column, direction) {
  const body = root.querySelector('[data-panel="table"] tbody');
  if (!body) return;
  const rows = Array.from(body.rows);
  rows.sort((a, b) => {
    const x = a.cells[column].dataset.value;
    const y = b.cells[column].dataset.value;
    if (x === '' || y === '') return (x === '') - (y === '');
    return (Number(x) - Number(y)) * (direction === 'asc' ? 1 : -1)
      || Number(a.cells[0].dataset.value) - Number(b.cells[0].dataset.value);
  });
  body.append(...rows);
  root.querySelectorAll('[data-sort]').forEach(button => {
    const selected = Number(button.dataset.sort) === column;
    button.parentElement.setAttribute('aria-sort', selected ? (direction === 'asc' ? 'ascending' : 'descending') : 'none');
  });
}

let styledBasis = null;
function showTable(params) {
  if (root.dataset.basis !== styledBasis) {
    styledBasis = root.dataset.basis;
    styleTable();
  }
  const column = Number(params.get('sort') || 0);
  sortTable(Number.isInteger(column) && column >= 0 && column <= 4 ? column : 0, params.get('order') === 'asc' ? 'asc' : 'desc');
}
root.addEventListener('click', event => {
  const sort = event.target.closest('[data-sort]');
  if (sort) update({sort: sort.dataset.sort, order: sort.parentElement.getAttribute('aria-sort') === 'descending' ? 'asc' : 'desc'});
});

export const view = {
  key: 'table',
  draw: showTable,
};
