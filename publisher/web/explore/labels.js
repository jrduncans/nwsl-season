// The words that name a basis and count a table's rows.

// The same words as table_label in publisher/src/build/explore/text.rs.
export const tableLabel = (rows, noun) => rows === 1 ? `Table: 1 ${noun}` : `Table: all ${rows} ${noun}${noun === 'match' ? 'es' : 's'}`;

const basisPattern = /\b(?:\d\+? goals?|Expected goals|expected goals|xGD|xG|Goal differential|Goal margin|Total goals|Goals)\b/g;
const basisReplacement = match => ({
  'Expected goals': 'Non-penalty expected goals', 'expected goals': 'non-penalty expected goals',
  xGD: 'npxGD', xG: 'npxG', 'Goal differential': 'Non-penalty goal differential', 'Goal margin': 'Non-penalty goal margin',
  'Total goals': 'Total non-penalty goals', Goals: 'Non-penalty goals',
})[match] || match.replace(' ', ' non-penalty ');
// A label as it reads without penalties. publisher/src/build/explore/text.rs has the
// same rules.
export const nonPenaltyLabel = text => /npxG|on-penalty/.test(text) ? text : text.replace(basisPattern, basisReplacement);
// A label as it reads on one basis.
export const textOnBasis = (text, np) => np ? nonPenaltyLabel(text) : text;
