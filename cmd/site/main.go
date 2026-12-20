// Command site saves the whole site as files, and compares two saved copies.
//
//	site save [-url https://host] directory
//	site compare first second
//
// Without -url, save renders the configured local cache in this process. It
// never contacts ASA.
package main

import (
	"context"
	"errors"
	"flag"
	"fmt"
	"io"
	"log/slog"
	"os"
	"os/signal"
	"syscall"

	"github.com/jrduncans/nwsl-season/internal/app"
	"github.com/jrduncans/nwsl-season/internal/config"
	"github.com/jrduncans/nwsl-season/internal/server"
	"github.com/jrduncans/nwsl-season/internal/sitefiles"
)

var errUsage = errors.New(`usage:
  site save [-url https://host] [-concurrency n] directory
  site compare first second`)

// errDifferent makes compare exit with status 1, as diff does.
var errDifferent = errors.New("the sites differ")

func main() {
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	err := run(ctx, os.Args[1:], os.Stdout, os.Stderr)
	stop()
	if err != nil && !errors.Is(err, errDifferent) {
		_, _ = fmt.Fprintf(os.Stderr, "site: %v\n", err)
		os.Exit(2)
	}
	if err != nil {
		os.Exit(1)
	}
}

func run(ctx context.Context, args []string, stdout, stderr io.Writer) error {
	if len(args) > 0 {
		switch args[0] {
		case "save":
			return save(ctx, args[1:], stdout, stderr)
		case "compare":
			if len(args) == 3 {
				return compare(args[1], args[2], stdout)
			}
		}
	}
	return errUsage
}

func save(ctx context.Context, args []string, stdout, stderr io.Writer) error {
	flags := flag.NewFlagSet("save", flag.ContinueOnError)
	flags.SetOutput(stderr)
	address := flags.String("url", "", "site to save; empty renders the local cache")
	concurrency := flags.Int("concurrency", 8, "requests at a time")
	if err := flags.Parse(args); err != nil {
		return err
	}
	if flags.NArg() != 1 || *concurrency < 1 {
		return errUsage
	}
	directory := flags.Arg(0)
	if _, err := os.Lstat(directory); err == nil {
		return fmt.Errorf("%s exists; save to a new directory", directory)
	}
	options := sitefiles.Options{Concurrency: *concurrency, Incomplete: app.Degraded}
	var site sitefiles.Site
	var err error
	if *address != "" {
		site, err = sitefiles.Save(ctx, *address, options)
	} else {
		site, err = saveLocal(ctx, options, stderr)
	}
	if err != nil {
		return err
	}
	if err := site.Write(directory); err != nil {
		return err
	}
	size := 0
	for _, file := range site {
		size += len(file.Body)
	}
	_, err = fmt.Fprintf(stdout, "saved %d paths (%.1f MB) in %s\n", len(site), float64(size)/1e6, directory)
	return err
}

// saveLocal renders the configured cache without listening on a port or
// starting the scheduler.
func saveLocal(ctx context.Context, options sitefiles.Options, stderr io.Writer) (_ sitefiles.Site, err error) {
	if err := config.LoadEnvironmentFile(); err != nil {
		return nil, fmt.Errorf("load configuration environment file: %w", err)
	}
	cfg, err := config.FromEnvironment()
	if err != nil {
		return nil, fmt.Errorf("configuration: %w", err)
	}
	// Opening the cache would create an empty one.
	if _, err := os.Stat(cfg.DBPath); err != nil {
		return nil, fmt.Errorf("find the cache: %w", err)
	}
	srv, err := server.Build(ctx, cfg, server.Options{
		Logger: slog.New(slog.NewTextHandler(stderr, &slog.HandlerOptions{Level: slog.LevelWarn})),
		// Nothing here syncs; an unroutable address makes sure of it.
		ASABaseURL: "http://127.0.0.1:1",
	})
	if err != nil {
		return nil, err
	}
	defer func() { err = errors.Join(err, srv.Close()) }()
	options.Client = sitefiles.HandlerClient(srv.Handler())
	return sitefiles.Save(ctx, cfg.PublicURL, options)
}

func compare(first, second string, stdout io.Writer) error {
	before, err := sitefiles.Read(first)
	if err != nil {
		return err
	}
	after, err := sitefiles.Read(second)
	if err != nil {
		return err
	}
	differences := sitefiles.Compare(before, after)
	for _, difference := range differences {
		for _, detail := range difference.Details {
			if _, err := fmt.Fprintf(stdout, "%s: %s\n", difference.Path, detail); err != nil {
				return err
			}
		}
	}
	if _, err := fmt.Fprintf(stdout, "%d of %d paths differ\n", len(differences), max(len(before), len(after))); err != nil {
		return err
	}
	if len(differences) > 0 {
		return errDifferent
	}
	return nil
}
