import { readFileSync } from "node:fs";
import vm from "node:vm";
import { expect, test } from "../support/test.ts";

// These call the functions in explore-geometry.js with cases that the made-up seasons
// don't have: tied, all-zero, and single-point values, negative gaps, very large ranges,
// and points in the same place. The functions only take and return numbers, so they run
// here, without a browser.

interface Range {
  min: number;
  max: number;
}
interface Axis extends Range {
  ticks: number[];
  decimals: number;
}
interface Point {
  x: number;
  y: number;
}
interface IndexedPoint extends Point {
  index: number;
}
interface Area {
  left: number;
  right: number;
  top: number;
  bottom: number;
}
interface Label {
  text: string;
  center: number;
  width: number;
}
interface Column {
  x: number;
  width: number;
  y: number;
  height: number;
}
type Values = (number | null)[];

interface Geometry {
  gapExtent(values: number[]): number;
  goalGap(goals: Values, xg: Values, side: number): number | null;
  headToHeadGeometry(
    margins: Values,
    width: number,
    height?: number,
    unit?: string,
  ): { extent: number; zero: number; columns: Column[] };
  headToHeadHit(columns: { center: number }[], area: Area, point: Point): number | null;
  headToHeadLabels(labels: Label[], area: Pick<Area, "left" | "right">, gap: number): Label[];
  layoutLogos(
    points: IndexedPoint[],
    obstacles: IndexedPoint[],
    area: Area,
    radius: number,
    usable: (point: IndexedPoint) => boolean,
  ): { point: IndexedPoint; rect: Area }[];
  logoPlacement(
    point: Point,
    size: number,
    area: Area,
    obstacles: Point[],
    occupied: Area[],
    radius: number,
  ): Area | undefined;
  marginAxis(goals: Values, xg: Values): Axis;
  plotDomain(values: number[], signed: boolean, rounded?: boolean): Range;
  pointRadius(points: Point[], area: Area, min?: number, max?: number): number;
  pointsBarAxis(points: Values, xpoints: Values): Axis;
  pointsGap(points: number, xpoints: number | null): number | null;
  rankingBar(
    value: number,
    companion: number,
    domain: Range,
  ): { zero: number; left: number; width: number; marker: number };
  rankingDomain(values: number[], signed: boolean, points?: boolean): Range;
  scatterGroup(points: IndexedPoint[], index: number): number[];
  steppedAxis(low: number, high: number, maxTicks: number): Axis;
  stripRows(spans: { left: number; right: number }[], gap: number): number[];
  trendAxis(values: number[], signed: boolean): Axis;
}

const script = new URL("../../publisher/static/explore-geometry.js", import.meta.url);
const window: { NWSLGeometry?: Geometry } = {};
vm.compileFunction(readFileSync(script, "utf8"), ["window"])(window);
const geometry = window.NWSLGeometry!;

/** Matches a number to a billionth of its size. */
const near = (value: number) =>
  expect.closeTo(value, 9 - Math.ceil(Math.log10(Math.max(1, Math.abs(value)))));
const nearOrNull = (value: number | null) => (value === null ? null : near(value));

const area: Area = { left: 0, right: 600, top: 0, bottom: 600 };
const at = (x: number, y: number): Point => ({ x, y });
const indexed = (...points: [x: number, y: number][]): IndexedPoint[] =>
  points.map(([x, y], index) => ({ x, y, index }));

test("the script adds one frozen object to the page", () => {
  expect(Object.keys(window)).toEqual(["NWSLGeometry"]);
  expect(Object.isFrozen(geometry)).toBe(true);
  expect(Object.keys(geometry).toSorted()).toEqual([
    "gapExtent",
    "goalGap",
    "headToHeadGeometry",
    "headToHeadHit",
    "headToHeadLabels",
    "layoutLogos",
    "logoPlacement",
    "marginAxis",
    "plotDomain",
    "pointRadius",
    "pointsBarAxis",
    "pointsGap",
    "rankingBar",
    "rankingDomain",
    "scatterGroup",
    "steppedAxis",
    "stripRows",
    "trendAxis",
  ]);
});

test.describe("gapExtent", () => {
  for (const { name, values, want } of [
    { name: "no values", values: [], want: 0.115 },
    { name: "all zero", values: [0, 0, 0], want: 0.115 },
    { name: "tied tiny gaps stay at the floor", values: [0.01, -0.01, 0.01], want: 0.115 },
    { name: "single point", values: [0.5], want: 0.575 },
    { name: "negative gap sets the extent", values: [-2, 1], want: 2.3 },
    { name: "largest magnitude wins", values: [0.4, -0.9, 0.2], want: 0.9 * 1.15 },
    { name: "very large range", values: [1e9, -3e9], want: 3.45e9 },
  ]) {
    test(name, () => {
      expect(geometry.gapExtent(values)).toEqual(near(want));
    });
  }
});

/** Checks an axis's ticks, and that it ends at the first and last. */
function expectTicks(axis: Axis, ticks: number[]) {
  expect(axis.ticks).toEqual(ticks.map(near));
  expect(axis).toMatchObject({ min: near(ticks[0]!), max: near(ticks.at(-1)!) });
}

test.describe("trendAxis", () => {
  const hundredths = [-0.15, -0.1, -0.05, 0, 0.05, 0.1, 0.15];
  for (const { name, values, signed, ticks, decimals } of [
    // Chart.js once labelled this axis only at zero.
    {
      name: "per-match differential",
      values: [-4, 3, 1.2, -0.7],
      signed: true,
      ticks: [-6, -4, -2, 0, 2, 4, 6],
      decimals: 0,
    },
    {
      name: "integer goals keep whole steps",
      values: [1, -1, 0],
      signed: true,
      ticks: [-2, -1, 0, 1, 2],
      decimals: 0,
    },
    {
      name: "rolling differential",
      values: [0.4, -0.9, 0.2],
      signed: true,
      ticks: [-1.5, -1, -0.5, 0, 0.5, 1, 1.5],
      decimals: 1,
    },
    { name: "no values", values: [], signed: true, ticks: hundredths, decimals: 2 },
    { name: "tiny tied gaps", values: [0.01, -0.01], signed: true, ticks: hundredths, decimals: 2 },
    { name: "per-match goals", values: [0, 5, 2], signed: false, ticks: [0, 2, 4, 6], decimals: 0 },
    {
      name: "points per match",
      values: [0, 1, 3],
      signed: false,
      ticks: [0, 1, 2, 3, 4],
      decimals: 0,
    },
    {
      name: "rolling averages",
      values: [0.8, 1.6, 2.1],
      signed: false,
      ticks: [0, 1, 2, 3],
      decimals: 0,
    },
    {
      name: "unsigned floor",
      values: [0.2, 0.4],
      signed: false,
      ticks: [0, 0.5, 1, 1.5],
      decimals: 1,
    },
    {
      name: "large signed range",
      values: [230, -40],
      signed: true,
      ticks: [-300, -200, -100, 0, 100, 200, 300],
      decimals: 0,
    },
  ]) {
    test(name, () => {
      const axis = geometry.trendAxis(values, signed);
      expectTicks(axis, ticks);
      expect(axis.decimals).toBe(decimals);
      for (const value of values) {
        expect(axis.max, `headroom above ${value}`).toBeGreaterThanOrEqual(
          Math.abs(value) * 1.15 - 1e-9,
        );
      }
    });
  }
});

test.describe("steppedAxis", () => {
  for (const { name, low, high, maxTicks, ticks } of [
    { name: "top between steps", low: 0, high: 0.54, maxTicks: 6, ticks: [0, 0.2, 0.4, 0.6] },
    { name: "top on a half step", low: 0, high: 1.3, maxTicks: 7, ticks: [0, 0.5, 1, 1.5] },
    {
      name: "both ends",
      low: -1.4,
      high: 1.2,
      maxTicks: 7,
      ticks: [-1.5, -1, -0.5, 0, 0.5, 1, 1.5],
    },
    {
      name: "ends already on steps",
      low: -0.2,
      high: 0.4,
      maxTicks: 6,
      ticks: [-0.2, 0, 0.2, 0.4],
    },
    { name: "empty range", low: 0, high: 0, maxTicks: 6, ticks: [0, 0.1] },
  ]) {
    test(name, () => {
      expectTicks(geometry.steppedAxis(low, high, maxTicks), ticks);
    });
  }
});

test.describe("pointsBarAxis", () => {
  for (const { name, points, xpoints, ticks } of [
    {
      name: "typical season keeps the fixed scale",
      points: [3.42, -0.38, 1.1],
      xpoints: [2.2, null, 0.4],
      ticks: [-1, 0, 1, 2, 3, 4],
    },
    { name: "no values", points: [], xpoints: [], ticks: [-1, 0, 1, 2, 3, 4] },
    {
      name: "a value beyond widens to the next whole point",
      points: [4.2],
      xpoints: [-1.3],
      ticks: [-2, -1, 0, 1, 2, 3, 4, 5],
    },
  ]) {
    test(name, () => {
      const axis = geometry.pointsBarAxis(points, xpoints);
      expectTicks(axis, ticks);
      expect(axis.decimals).toBe(0);
    });
  }
});

test.describe("plotDomain", () => {
  for (const { name, values, signed, rounded, min, max } of [
    { name: "spread", values: [1, 3], signed: false, min: 0.9, max: 3.1 },
    {
      name: "tied population gets a small range",
      values: [2, 2, 2],
      signed: false,
      min: 1.95,
      max: 2.05,
    },
    { name: "single point", values: [3], signed: false, min: 2.925, max: 3.075 },
    { name: "coincident points", values: [1.5, 1.5], signed: false, min: 1.45, max: 1.55 },
    { name: "all zero", values: [0, 0], signed: false, min: 0, max: 0.05 },
    { name: "all zero but signed", values: [0, 0], signed: true, min: -0.05, max: 0.05 },
    {
      name: "nonnegative measure stops at zero",
      values: [0.02, 1],
      signed: false,
      min: 0,
      max: 1.049,
    },
    {
      name: "signed measure goes below zero",
      values: [0.02, 1],
      signed: true,
      min: -0.029,
      max: 1.049,
    },
    { name: "negative gap", values: [-1.5, 0.5], signed: true, min: -1.6, max: 0.6 },
    { name: "all negative signed", values: [-3, -1], signed: true, min: -3.1, max: -0.9 },
    { name: "very large range", values: [0, 1e9], signed: false, min: 0, max: 1.05e9 },
    {
      name: "very large tied values",
      values: [1e9, 1e9],
      signed: true,
      min: 1e9 - 2.5e7,
      max: 1e9 + 2.5e7,
    },
    { name: "rounded", values: [1, 3], signed: false, rounded: true, min: 0.5, max: 3.5 },
    {
      name: "rounded and signed",
      values: [-1.5, 0.5],
      signed: true,
      rounded: true,
      min: -2,
      max: 1,
    },
    { name: "rounded zeros", values: [0, 0], signed: false, rounded: true, min: 0, max: 0.05 },
  ]) {
    test(name, () => {
      const domain = geometry.plotDomain(values, signed, rounded);
      expect(domain).toMatchObject({ min: near(min), max: near(max) });
      expect(domain.max).toBeGreaterThan(domain.min);
    });
  }
});

test.describe("pointRadius", () => {
  for (const { name, points, want } of [
    { name: "no points", points: [], want: 10 },
    { name: "one point with room", points: [at(300, 300)], want: 10 },
    { name: "one point at the plot edge", points: [at(5, 300)], want: 6 },
    { name: "coincident points keep the minimum", points: [at(300, 300), at(300, 300)], want: 6 },
    { name: "points 20px apart", points: [at(200, 300), at(220, 300)], want: 6 },
    { name: "points 25px apart", points: [at(200, 300), at(225, 300)], want: 8 },
    { name: "points 40px apart", points: [at(200, 300), at(240, 300)], want: 10 },
    {
      name: "one close pair sets the size for every point",
      points: [at(100, 100), at(500, 500), at(300, 300), at(300, 327)],
      want: 9,
    },
  ]) {
    test(name, () => {
      expect(geometry.pointRadius(points, area)).toBe(want);
    });
  }

  test("a smaller minimum", () => {
    const small = { left: 0, right: 100, top: 0, bottom: 100 };
    expect(geometry.pointRadius([at(50, 50), at(50, 50)], small, 3, 6)).toBe(3);
  });
});

test.describe("logoPlacement", () => {
  const radius = 9; // The gap to the point is 3px more.
  const box = (left: number, top: number, right: number, bottom: number) => ({
    left,
    top,
    right,
    bottom,
  });
  const center = at(300, 300);
  for (const { name, point = center, within = area, others = [], occupied = [], want } of [
    { name: "above the point when there is room", want: box(289, 266, 311, 288) },
    {
      name: "below the point under the top edge",
      point: at(300, 10),
      want: box(289, 22, 311, 44),
    },
    {
      name: "below the point when another logo is above",
      occupied: [box(280, 262, 320, 292)],
      want: box(289, 312, 311, 334),
    },
    {
      name: "beside the point when another point is above",
      others: [at(300, 270)],
      want: box(312, 289, 334, 311),
    },
    {
      name: "no room in a tiny plot",
      point: at(15, 15),
      within: { left: 0, right: 30, top: 0, bottom: 30 },
      want: undefined,
    },
  ]) {
    test(name, () => {
      const placed = geometry.logoPlacement(
        point,
        22,
        within,
        [point, ...others],
        occupied,
        radius,
      );
      expect(placed).toEqual(want);
    });
  }
});

test.describe("layoutLogos", () => {
  const radius = 9;
  type Placed = ReturnType<Geometry["layoutLogos"]>;
  const everyPoint = () => true;
  const sizes = (placed: Placed) => placed.map(({ rect }) => rect.right - rect.left);
  const indexes = (placed: Placed) => placed.map(({ point }) => point.index);

  /**
   * Each logo is a square inside the plot, 2px from every other logo, and 2px more than
   * the radius from every point.
   */
  function expectClear(placed: Placed, points: IndexedPoint[], within = area) {
    const padding = 2;
    const reach = radius + padding;
    for (const [index, { rect, point: own }] of placed.entries()) {
      const logo = `logo ${index} of point ${own.index}`;
      expect(rect.left, logo).toBeGreaterThanOrEqual(within.left);
      expect(rect.right, logo).toBeLessThanOrEqual(within.right);
      expect(rect.top, logo).toBeGreaterThanOrEqual(within.top);
      expect(rect.bottom, logo).toBeLessThanOrEqual(within.bottom);
      const width = rect.right - rect.left;
      expect(rect.bottom - rect.top, logo).toBe(width);
      expect(width, logo).toBeGreaterThanOrEqual(22);
      expect(width, logo).toBeLessThanOrEqual(48);
      const touching = placed
        .slice(index + 1)
        .filter(
          ({ rect: other }) =>
            rect.left < other.right + padding &&
            rect.right + padding > other.left &&
            rect.top < other.bottom + padding &&
            rect.bottom + padding > other.top,
        );
      expect(indexes(touching), `${logo} touches logos of these points`).toEqual([]);
      const covered = points.filter(
        ({ x, y }) =>
          x >= rect.left - reach &&
          x <= rect.right + reach &&
          y >= rect.top - reach &&
          y <= rect.bottom + reach,
      );
      expect(covered, `${logo} covers points`).toEqual([]);
    }
  }

  test("a lone logo grows to a twentieth of the plot width", () => {
    const points = indexed([300, 300]);
    const placed = geometry.layoutLogos(points, points, area, radius, everyPoint);
    expect(sizes(placed)).toEqual([30]);
    expectClear(placed, points);
  });

  for (const { width, size } of [
    { width: 2000, size: 48 },
    { width: 200, size: 22 },
    { width: 440, size: 22 },
    { width: 460, size: 23 },
  ]) {
    test(`a logo is ${size}px in a plot ${width}px wide`, () => {
      const points = indexed([width / 2, 300]);
      const within = { ...area, right: width };
      expect(sizes(geometry.layoutLogos(points, points, within, radius, everyPoint))).toEqual([
        size,
      ]);
    });
  }

  test("growth steps down two pixels at a time to the largest size that fits", () => {
    // In this wide, short plot, only logos up to 38px fit above and below. A point on the
    // left blocks every large logo there, and one on the right blocks 44px and more.
    const within = { left: 0, right: 1000, top: 0, bottom: 100 };
    const obstacles = indexed([500, 50], [458, 50], [566, 50]);
    const placed = geometry.layoutLogos(
      obstacles.slice(0, 1),
      obstacles,
      within,
      radius,
      everyPoint,
    );
    expect(sizes(placed)).toEqual([42]);
    expectClear(placed, obstacles, within);
  });

  test("the most isolated point is placed first, ties by index", () => {
    const points = indexed([100, 100], [110, 100], [500, 500]);
    const placed = geometry.layoutLogos(points, points, area, radius, everyPoint);
    expect(indexes(placed)).toEqual([2, 0, 1]);
    expectClear(placed, points);
  });

  test("points without a usable logo get none", () => {
    const points = indexed([100, 100], [400, 400]);
    const second = ({ index }: IndexedPoint) => index === 1;
    expect(indexes(geometry.layoutLogos(points, points, area, radius, second))).toEqual([1]);
    expect(geometry.layoutLogos(points, points, area, radius, () => false)).toEqual([]);
  });

  test("coincident points never share space", () => {
    // Four logos can't all be beside one spot. The first two get places, and the others
    // are dropped instead of overlapping.
    const points = indexed([300, 300], [300, 300], [300, 300], [300, 300]);
    const placed = geometry.layoutLogos(points, points, area, radius, everyPoint);
    expect(indexes(placed)).toEqual([0, 1]);
    expectClear(placed, points);
  });

  test("a crowd drops logos instead of overlapping them", () => {
    const points = Array.from({ length: 16 }, (_, index) => ({
      x: 250 + (index % 4) * 14,
      y: 250 + Math.floor(index / 4) * 14,
      index,
    }));
    const placed = geometry.layoutLogos(points, points, area, radius, everyPoint);
    expect(placed.length).toBeGreaterThan(0);
    expect(placed.length).toBeLessThan(points.length);
    expectClear(placed, points);
  });

  test("a point at the plot corner keeps its logo inside", () => {
    const points = indexed([3, 3], [597, 597], [597, 3], [3, 597]);
    const placed = geometry.layoutLogos(points, points, area, radius, everyPoint);
    expect(placed).toHaveLength(4);
    expectClear(placed, points);
  });
});

test.describe("stripRows", () => {
  const cases: { name: string; spans: [number, number][]; gap?: number; want: number[] }[] = [
    { name: "no spans", spans: [], want: [] },
    {
      name: "apart spans share the first row",
      spans: [
        [0, 10],
        [20, 30],
        [40, 50],
      ],
      want: [0, 0, 0],
    },
    {
      name: "touching spans need the gap",
      spans: [
        [0, 10],
        [11, 21],
      ],
      want: [0, 1],
    },
    {
      name: "exactly the gap apart share a row",
      spans: [
        [0, 10],
        [12, 22],
      ],
      want: [0, 0],
    },
    {
      name: "coincident spans stack",
      spans: [
        [5, 15],
        [5, 15],
        [5, 15],
      ],
      gap: 0,
      want: [0, 1, 2],
    },
    {
      name: "a later span reuses the lowest free row",
      spans: [
        [0, 10],
        [5, 15],
        [13, 23],
      ],
      want: [0, 1, 0],
    },
    {
      name: "input order does not change the layout",
      spans: [
        [13, 23],
        [5, 15],
        [0, 10],
      ],
      want: [0, 1, 0],
    },
    {
      name: "a wide span blocks its row",
      spans: [
        [0, 100],
        [10, 20],
        [30, 40],
        [110, 120],
      ],
      want: [0, 1, 1, 0],
    },
  ];
  for (const { name, spans, gap = 2, want } of cases) {
    test(name, () => {
      const boxes = spans.map(([left, right]) => ({ left, right }));
      expect(geometry.stripRows(boxes, gap)).toEqual(want);
    });
  }
});

test("rankingDomain rounds up, and keeps points at 3", () => {
  for (const { values, signed, min, max } of [
    { values: [], signed: false, min: 0, max: 0.5 },
    { values: [0, 0], signed: true, min: -0.5, max: 0.5 },
    { values: [1, 2], signed: false, min: 0, max: 2.5 },
    { values: [-2, 1], signed: true, min: -2.5, max: 2.5 },
    { values: [2.5, 2.37], signed: false, min: 0, max: 3 },
    { values: [1e9], signed: false, min: 0, max: 2e9 },
  ]) {
    expect(geometry.rankingDomain(values, signed), values.join(", ")).toMatchObject({
      min: near(min),
      max: near(max),
    });
  }
  expect(geometry.rankingDomain([3, 2.9], false, true)).toMatchObject({ min: 0, max: 3 });
});

test("rankingBar starts at zero, and marks the companion", () => {
  for (const { value, companion, domain, want } of [
    {
      value: 2,
      companion: 3,
      domain: { min: 0, max: 4 },
      want: { zero: 0, left: 0, width: 50, marker: 75 },
    },
    {
      value: -0.5,
      companion: 0.5,
      domain: { min: -1, max: 1 },
      want: { zero: 50, left: 25, width: 25, marker: 75 },
    },
    {
      value: 0,
      companion: 0,
      domain: { min: -0.115, max: 0.115 },
      want: { zero: 50, left: 50, width: 0, marker: 50 },
    },
  ]) {
    expect(geometry.rankingBar(value, companion, domain)).toMatchObject({
      zero: near(want.zero),
      left: near(want.left),
      width: near(want.width),
      marker: near(want.marker),
    });
  }
});

test.describe("headToHeadGeometry", () => {
  for (const { margins, extent } of [
    { margins: [], extent: 1 },
    { margins: [0], extent: 1 },
    { margins: [1], extent: 1 },
    { margins: [-3, 2, 0], extent: 5 },
    { margins: [10], extent: 10 },
    { margins: [11], extent: 20 },
  ]) {
    test(`margins ${margins.join(", ") || "none"}`, () => {
      const drawn = geometry.headToHeadGeometry(margins, 350);
      expect(drawn.extent).toBe(extent);
      expect(drawn.columns).toHaveLength(margins.length);
      for (const [index, column] of drawn.columns.entries()) {
        const margin: number = margins[index]!;
        expect(column.x).toBeGreaterThanOrEqual(34);
        expect(column.x + column.width).toBeLessThanOrEqual(344);
        expect(column.width).toBeGreaterThan(0);
        expect(column.height).toEqual(near((Math.abs(margin) * 98) / extent));
        // Wins go up from the zero line, and losses down.
        if (margin > 0) expect(column.y + column.height).toEqual(near(drawn.zero));
        else expect(column.y).toBe(drawn.zero);
      }
    });
  }

  for (const count of [1, 26, 40]) {
    test(`${count} columns fit without touching`, () => {
      const { columns } = geometry.headToHeadGeometry(Array<number>(count).fill(0), 350);
      expect(columns).toHaveLength(count);
      let end = -Infinity;
      for (const { x, width } of columns) {
        expect(width).toBeGreaterThan(0);
        expect(x).toBeGreaterThan(end);
        end = x + width;
      }
      expect(end).toBeLessThanOrEqual(344);
    });
  }

  test("points always reach 3", () => {
    for (const values of [[2.6], [0], [null], [-3, 3], []]) {
      expect(geometry.headToHeadGeometry(values, 390, 260, "points").extent).toBe(3);
    }
  });
});

test("headToHeadHit finds the nearest column inside the plot", () => {
  const columns = [{ center: 10 }, { center: 20 }, { center: 30 }];
  const plot = { left: 0, right: 40, top: 0, bottom: 200 };
  for (const { point, want } of [
    { point: at(0, 0), want: 0 },
    { point: at(40, 200), want: 2 },
    { point: at(15, 100), want: 0 },
    { point: at(16, 199), want: 1 },
    { point: at(25, 1), want: 1 },
    { point: at(-1, 100), want: null },
    { point: at(10, 201), want: null },
  ]) {
    expect(geometry.headToHeadHit(columns, plot, point), `${point.x}, ${point.y}`).toBe(want);
  }
  expect(geometry.headToHeadHit([], plot, at(20, 100))).toBeNull();
});

test.describe("headToHeadLabels", () => {
  const gap = 8;

  /** Labels stay inside the plot, and keep the gap between them. */
  function expectSeparate(labels: Label[], left: number, right: number) {
    let end = -Infinity;
    for (const { text, center, width } of labels) {
      expect(center - width / 2, text).toBeGreaterThanOrEqual(Math.max(left, end + gap));
      end = center + width / 2;
      expect(end, text).toBeLessThanOrEqual(right);
    }
  }

  for (const width of [350, 1000]) {
    test(`first meetings of eight seasons, ${width}px wide`, () => {
      // From 2022 to 2026, only two meetings are between each season's first on a phone.
      const candidates = [40, 100, 150, 200, 223, 246, 269, 292].map((center, index) => ({
        text: "ABCDEFGH"[index]!,
        center: (center * width) / 350,
        width: 28,
      }));
      const labels = geometry.headToHeadLabels(candidates, { left: 34, right: width - 6 }, gap);
      if (width === 350) expect(labels.length).toBeLessThan(candidates.length);
      // The first and last seasons come before the ones between.
      expect(labels.at(0)?.text).toBe("A");
      expect(labels.at(-1)?.text).toBe("H");
      expectSeparate(labels, 34, width - 6);
    });
  }

  for (const { name, years, want } of [
    { name: "empty", years: {}, want: [] },
    { name: "one year", years: { 2026: 5 }, want: ["2026"] },
    { name: "adjacent edge years", years: { 2016: 5, 2026: 15 }, want: ["2016", "2026"] },
    {
      name: "edge years before middle",
      years: { 2016: 5, 2025: 77, 2026: 95 },
      want: ["2016", "2026"],
    },
  ]) {
    test(name, () => {
      const candidates = Object.entries(years).map(([text, center]) => ({
        text,
        center,
        width: 28,
      }));
      const labels = geometry.headToHeadLabels(candidates, { left: 0, right: 100 }, gap);
      expect(labels.map(({ text }) => text)).toEqual(want);
      expectSeparate(labels, 0, 100);
    });
  }
});

test("pointsGap subtracts expected points, when there are any", () => {
  for (const { points, xpoints, want } of [
    { points: 3, xpoints: 0.4, want: 2.6 },
    { points: 0, xpoints: 3, want: -3 },
    { points: 1, xpoints: 2.6, want: -1.6 },
    { points: 1, xpoints: 0.4, want: 0.6 },
    { points: 3, xpoints: 3, want: 0 },
    { points: 3, xpoints: 0, want: 3 },
    { points: 1, xpoints: null, want: null },
  ]) {
    expect(geometry.pointsGap(points, xpoints)).toEqual(nearOrNull(want));
  }
});

test("scatterGroup collects the points that are nearly in one place", () => {
  const points = indexed([1, 2], [1, 2], [1.2, 2], [1.4, 2]);
  expect(geometry.scatterGroup(points, 0)).toEqual([0, 1, 2]);
  expect(geometry.scatterGroup(points, 3)).toEqual([2, 3]);
  expect(geometry.scatterGroup(points, 4)).toEqual([]);
});

test("marginAxis is symmetric, and fits every series", () => {
  for (const { goals, xg, extent } of [
    { goals: [4, -3, 0], xg: [0.2, -0.4, null], extent: 6 },
    { goals: [0, 1, -1], xg: [7.2, null, -2.1], extent: 10 },
    { goals: [0, 0], xg: [null, null], extent: 1 },
    { goals: [null], xg: [null], extent: 0.15 },
    // Goals for and against, mirrored. An open match can have a margin of nearly zero, so
    // the counts must set the scale.
    { goals: [1, -5, 0, 0], xg: [0.6, -0.7, null, null], extent: 6 },
    { goals: [4, -3, 0, 0], xg: [2.52, -2.66, null, null], extent: 6 },
    { goals: [1, 0], xg: [7.2, -7.1], extent: 10 },
    // One large gap sets the scale of both goal gap panels.
    { goals: [7.9, null], xg: [-1.5, -0.7], extent: 10 },
  ]) {
    const axis = geometry.marginAxis(goals, xg);
    expect(axis, goals.join(", ")).toMatchObject({ min: near(-extent), max: near(extent) });
    expect(axis.ticks.length).toBeGreaterThanOrEqual(3);
  }
});

test("goalGap subtracts one side's expected goals, when it has both", () => {
  for (const { goals, xg, side, want } of [
    { goals: [2, 0], xg: [1.1, 0.7], side: 0, want: 0.9 },
    { goals: [2, 0], xg: [1.1, 0.7], side: 1, want: -0.7 },
    { goals: [0, 0], xg: [0, 0], side: 0, want: 0 },
    { goals: [8, 0], xg: [0.1, 1.5], side: 0, want: 7.9 },
    { goals: [2, 0], xg: [null, 0.7], side: 0, want: null },
    { goals: [null, null], xg: [1.1, 0.7], side: 1, want: null },
  ]) {
    expect(geometry.goalGap(goals, xg, side)).toEqual(nearOrNull(want));
  }
});
