// Calculates Forecast Lab scenarios in the visitor's browser, off the page's
// main thread. The page (standings.js) sends the addresses of the season engine
// and the season's data file, with a scenario; the answer is the HTML that the
// server would have drawn for it. See internal/app/forecast_lab.go and
// internal/app/playoffs_forecast.go.

const calculations = {
  forecast: "forecast_lab",
  playoffs: "playoffs_forecast",
};

// Loaded once per visit: the compiled engine and the data file's text.
let loaded = null;

async function get(address) {
  const response = await fetch(address, { credentials: "same-origin" });
  if (!response.ok) throw new Error(`${address} answered ${response.status}`);
  return response;
}

function load({ engine, data }) {
  loaded ??= Promise.all([WebAssembly.compileStreaming(get(engine)), get(data).then((response) => response.text())]);
  loaded.catch(() => { loaded = null; }); // The next request tries again.
  return loaded;
}

// An instance is used once, as on the server: a panic leaves it unusable.
// Requests and answers are JSON; an answer is packed as its address and length.
async function calculate([engine, lab], { kind = "forecast", model, comparison, assumed }) {
  const calculation = calculations[kind];
  if (!calculation) throw new Error(`unknown scenario calculation: ${kind}`);
  const { exports } = await WebAssembly.instantiate(engine);
  const request = new TextEncoder().encode(`{"lab":${lab},"model":${JSON.stringify(model)},"comparison":${JSON.stringify(comparison)},"assumed":${JSON.stringify(assumed)}}`);
  const address = exports.alloc(request.length) >>> 0;
  new Uint8Array(exports.memory.buffer, address, request.length).set(request);
  const packed = BigInt.asUintN(64, exports[calculation](address, request.length));
  const answer = new Uint8Array(exports.memory.buffer, Number(packed >> 32n), Number(packed & 0xffffffffn));
  const { ok, error } = JSON.parse(new TextDecoder().decode(answer));
  if (!ok) throw new Error(error);
  return ok;
}

self.addEventListener("message", async ({ data: message }) => {
  try {
    const files = await load(message);
    // Without a scenario, the page only wants the files ready.
    if (message.scenario) self.postMessage({ id: message.id, ...await calculate(files, message.scenario) });
  } catch (error) {
    self.postMessage({ id: message.id, error: String(error) });
  }
});
