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
/** A team in a picker, as the page's templates write it. */
export function teamChoice(team, text) {
  const option = document.createElement('option');
  option.value = team.id;
  option.append(...teamName({name: text, logo: team.logo}).childNodes);
  return option;
}
export function newElement(tag, text, className) {
  const element = document.createElement(tag);
  if (text !== undefined) element.textContent = text;
  if (className) element.className = className;
  return element;
}
