// The page, and what explore-start.js loaded for it. explore.js fills this in before it
// starts any module that reads it.
export const root = document.querySelector('[data-explore]');
export const data = window.NWSLExploreData;
// What every view reads, the first basis's payloads, and the match list if the page opened
// on a view that needs it.
export let common, rendered, initialMatches;
export function receive(parts) { ({common, rendered, initialMatches} = parts); }
