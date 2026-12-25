# Vendored chart libraries

MIT-licensed browser builds, copied unchanged from the npm release archives.
Served locally; no CDN or Node build step is needed.

## chart.js 4.5.1

Source: https://registry.npmjs.org/chart.js/-/chart.js-4.5.1.tgz

Archive integrity: `sha512-GIjfiT9dbmHRiYi6Nl2yFCq7kkwdkp1W/lp2J99rX0yo9tgJGn3lKQATztIjb5tVtevcBtIdICNWqlq5+E8/Pw==`

## chartjs-plugin-datalabels 2.2.0

Source: https://registry.npmjs.org/chartjs-plugin-datalabels/-/chartjs-plugin-datalabels-2.2.0.tgz

Archive integrity: `sha512-14ZU30lH7n89oq+A4bWaJPnAG8a7ZTk7dKf48YAzMvJjQtjrgg5Dpk9f+LbjCF6bpx3RAGTeL13IXpKQYyRvlw==`

To update, select an explicit release, verify its archive integrity against npm metadata,
copy these same build/license files, update the paths in [`statics.rs`](../../src/build/statics.rs),
[`explore.html`](../../templates/explore.html), and
[`model_evaluation.html`](../../templates/model_evaluation.html), and run the
Explore browser checks (`mise run test-e2e`) described in `docs/explore-guide.md`.
