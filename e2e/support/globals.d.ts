// Scripts that the site loads, for functions that run in the page.
declare const Chart: any;
declare const NWSLMargins: any;
interface Window {
  /** Only once `expectAccessible` has loaded it. */
  axe: typeof import("axe-core");
}
