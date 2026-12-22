// Package publisherfiles gives the Go server the files that it shares with the
// static site, because Go can embed only files below the package's own folder. It
// goes with the server (docs/static-site-cleanup-plan.md, part E).
package publisherfiles

import "embed"

// Static has the scripts, styles, and images, under static/.
//
//go:embed static/*
var Static embed.FS

// Engine is built from engine/ by `mise run engine-build` (gitignored).
//
//go:embed engine.wasm
var Engine []byte
