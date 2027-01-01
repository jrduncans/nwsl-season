// Builds minified site scripts, stylesheet, and the Explore and custom Chart.js
// bundles into publisher/dist. Files are only rewritten when their bytes change so
// Cargo does not rebuild nwsl-publisher unnecessarily.

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import * as esbuild from "esbuild";

const webDir = dirname(fileURLToPath(import.meta.url));
const staticDir = join(webDir, "..", "static");
const distDir = join(webDir, "..", "dist");

mkdirSync(distDir, { recursive: true });

function writeIfChanged(dest, contents) {
  try {
    const existing = readFileSync(dest);
    if (existing.equals(contents)) {
      return;
    }
  } catch (error) {
    if (error?.code !== "ENOENT") {
      throw error;
    }
  }
  writeFileSync(dest, contents);
}

async function bundleEntry(entry, outfile) {
  const result = await esbuild.build({
    entryPoints: [join(webDir, entry)],
    bundle: true,
    format: "iife",
    minify: true,
    legalComments: "eof",
    write: false,
  });
  writeIfChanged(join(distDir, outfile), Buffer.from(result.outputFiles[0].contents));
}

async function minifyStatic(filename) {
  const result = await esbuild.build({
    entryPoints: [join(staticDir, filename)],
    bundle: false,
    minify: true,
    legalComments: "eof",
    write: false,
  });
  writeIfChanged(join(distDir, filename), Buffer.from(result.outputFiles[0].contents));
}

const ownAssets = [
  "site.css",
  "menu.js",
  "standings.js",
  "last-fetched.js",
  "scenario-worker.js",
  "explore-start.js",
  "model-evaluation.js",
];

await Promise.all([
  bundleEntry("chart.js", "chart.js"),
  bundleEntry("explore/explore.js", "explore.js"),
  bundleEntry("share/share.js", "share.js"),
  ...ownAssets.map(minifyStatic),
]);
