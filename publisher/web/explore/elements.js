// Small pieces of the page.
export function teamName(row) {
  const label = document.createElement('span');
  label.className = 'team-name';
  if (row.logo) {
    const logo = document.createElement('img');
    logo.className = 'team-logo'; logo.alt = ''; logo.loading = 'lazy'; logo.src = row.logo;
    label.append(logo);
  }
  const name = document.createElement('span');
  name.textContent = row.name; label.append(name);
  return label;
}
export function newElement(tag, text, className) {
  const element = document.createElement(tag);
  if (text !== undefined) element.textContent = text;
  if (className) element.className = className;
  return element;
}
