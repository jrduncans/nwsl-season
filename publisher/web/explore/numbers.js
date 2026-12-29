// How Explore writes numbers.

// Displayed numbers use a true minus sign (U+2212), as wide as a plus sign,
// so signed values line up. Values that round to zero lose their sign.
// Data attributes and URL state keep ASCII.
export const minus = text => /^-[0.]*$/.test(text) ? text.slice(1) : text.replace(/^-/, '\u2212');
export const plus = text => /^[0.]*$/.test(text) || text.startsWith('\u2212') ? text : `+${text}`;
export const decimal = (value, decimals) => minus(value.toFixed(decimals));
export const signedDecimal = (value, decimals) => plus(decimal(value, decimals));
export const fixed = value => decimal(value, 2);
export const signed = value => signedDecimal(value, 2);
export const numberText = value => minus(String(value));
export const signedNumber = value => plus(numberText(value));
export const percent = value => `${value.toFixed(1)}%`;
// 1st, 2nd, 3rd.
export function ordinal(rank) {
  const suffix = rank % 100 >= 11 && rank % 100 <= 13 ? 'th' : {1: 'st', 2: 'nd', 3: 'rd'}[rank % 10] || 'th';
  return `${rank}${suffix}`;
}
