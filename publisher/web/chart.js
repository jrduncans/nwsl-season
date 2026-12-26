// Custom Chart.js bundle registering only the controllers, elements, scales,
// and plugins used by Explore and Model evaluation, while exposing the static
// properties that explore.js and model-evaluation.js expect on window.Chart
// and window.ChartDataLabels.

import {
  BarController,
  BarElement,
  CategoryScale,
  Chart,
  Filler,
  Interaction,
  LinearScale,
  LineController,
  LineElement,
  PointElement,
  ScatterController,
  Ticks,
  Tooltip,
} from "chart.js";
import { toFont } from "chart.js/helpers";
import ChartDataLabels from "chartjs-plugin-datalabels";

Chart.register(
  BarController,
  BarElement,
  CategoryScale,
  Filler,
  LinearScale,
  LineController,
  LineElement,
  PointElement,
  ScatterController,
  Tooltip,
);

Chart.Interaction = Interaction;
Chart.Ticks = Ticks;
Chart.Tooltip = Tooltip;
Chart.helpers = { toFont };

globalThis.Chart = Chart;
globalThis.ChartDataLabels = ChartDataLabels;
