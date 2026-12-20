// Package sitefiles saves a whole site as files and compares two saved copies.
// It reads a site as a visitor would, so the same code saves the application in
// this process, a local server and a published site.
package sitefiles

import (
	"bytes"
	"cmp"
	"context"
	"encoding/json"
	"encoding/xml"
	"errors"
	"fmt"
	"io"
	"maps"
	"mime"
	"net/http"
	"net/url"
	"slices"
	"strings"
	"sync"
	"time"

	"golang.org/x/net/html"
)

// NotFoundPath names no page. Saving it keeps the site's 404 page.
const NotFoundPath = "/no-such-page"

const (
	robotsPath          = "/robots.txt"
	sitemapPath         = "/sitemap.xml"
	exploreVersionsPath = "/explore/data/current.json"
)

// startPaths are where a save starts: the entry points, and the files no page
// links. Scripts name last-fetched.json, and browsers ask for the icons.
var startPaths = []string{
	"/", "/seasons", robotsPath, sitemapPath, "/last-fetched.json",
	"/favicon.ico", "/apple-touch-icon.png", "/apple-touch-icon-precomposed.png",
	NotFoundPath,
}

// linkAttributes hold URLs that a page links or its scripts open or load. Some
// pages, such as clinching team pages, are named only by a control's data-path.
// TestLinkAttributesCoverTemplates finds one missing here.
var linkAttributes = []string{
	"href", "src", "data-path",
	"data-versions-url", "data-scenario-base", "data-scenario-worker", "data-scenario-engine", "data-scenario-data",
}

// keptHeaders are the response headers visitors' browsers act on, which a
// published copy must send too. Others, such as ETag and the edge's cache
// policy, belong to the server.
var keptHeaders = []string{
	"Cache-Control",
	"Content-Security-Policy",
	"Content-Type",
	"Cross-Origin-Opener-Policy",
	"Cross-Origin-Resource-Policy",
	"Referrer-Policy",
	"X-Content-Type-Options",
	"X-Frame-Options",
}

// maxBodyBytes bounds one file. The largest today, Explore's data, is a few MB.
const maxBodyBytes = 64 << 20

// File is one path's response.
type File struct {
	Status int `json:"status"`
	// Location is a redirect's target: a path on the site, or an absolute URL
	// elsewhere.
	Location string            `json:"location,omitempty"`
	Headers  map[string]string `json:"headers,omitempty"`
	Body     []byte            `json:"-"`
}

// Site is a saved site: every path's response, by path.
type Site map[string]File

// Options adjusts Save.
type Options struct {
	// Client sends the requests. Nil uses http.DefaultClient's transport.
	Client *http.Client
	// Concurrency is the number of requests at a time. Zero means 8.
	Concurrency int
	// Unlinked are more paths to ask for once every linked one is saved. The
	// site may answer 404 to any of them, which leaves it out of the copy.
	Unlinked []string
	// Incomplete reports that a response is a stand-in the site would replace
	// later. Save asks again, and fails if it stays one. Nil accepts all.
	Incomplete func(http.Header) bool
	// RetryDelay is the wait before asking again. Zero means one second.
	RetryDelay time.Duration
}

const incompleteAttempts = 5

// Save requests every page and file of the site at root, its absolute URL. It
// follows links and the sitemap. It fails, naming each path, if any linked path
// answers with an error or stays incomplete, so a bad render is never saved as
// good.
func Save(ctx context.Context, root string, options Options) (Site, error) {
	base, err := url.Parse(strings.TrimRight(root, "/"))
	if err != nil {
		return nil, fmt.Errorf("site address: %w", err)
	}
	if base.Scheme == "" || base.Host == "" {
		return nil, fmt.Errorf("site address %q is not an absolute URL", root)
	}
	client := http.Client{Timeout: time.Minute}
	if options.Client != nil {
		client = *options.Client
	}
	client.CheckRedirect = func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }
	s := &saver{client: &client, options: options, base: base, roots: []*url.URL{base}}

	// robots.txt names the sitemap by the site's public address, which every
	// absolute link uses even when the site is read from somewhere else.
	robots, err := s.fetch(ctx, robotsPath)
	if err != nil {
		return nil, err
	}
	public, err := publicRoot(robots.Body)
	if err != nil {
		return nil, err
	}
	s.roots = append(s.roots, public)
	return s.crawl(ctx)
}

// publicRoot reads the site's public address from its robots.txt.
func publicRoot(robots []byte) (*url.URL, error) {
	for line := range strings.Lines(string(robots)) {
		address, ok := strings.CutPrefix(strings.TrimSpace(line), "Sitemap: ")
		if !ok {
			continue
		}
		if root, ok := strings.CutSuffix(address, sitemapPath); ok {
			return url.Parse(root)
		}
	}
	return nil, errors.New("robots.txt names no sitemap, so pages that nothing links would be missed")
}

type saver struct {
	client  *http.Client
	options Options
	base    *url.URL
	// roots are the addresses whose links are this site's.
	roots []*url.URL
}

// crawl fetches one round of newly found paths at a time until none are new.
func (s *saver) crawl(ctx context.Context) (Site, error) {
	site := Site{}
	// from names a page that links each path, to explain a broken link.
	from := map[string]string{}
	for _, start := range startPaths {
		from[start] = ""
	}
	var problems []error
	optional := map[string]bool{}
	askedUnlinked := false
	for round := slices.Clone(startPaths); ; {
		if len(round) == 0 && !askedUnlinked {
			askedUnlinked = true
			for _, path := range s.options.Unlinked {
				if _, known := from[path]; !known {
					from[path], optional[path] = "", true
					round = append(round, path)
				}
			}
		}
		if len(round) == 0 {
			break
		}
		files, errs := s.fetchAll(ctx, round)
		if err := ctx.Err(); err != nil {
			return nil, err
		}
		var next []string
		for i, path := range round {
			err := errs[i]
			if err == nil && optional[path] && files[i].Status == http.StatusNotFound {
				continue
			}
			if err == nil {
				err = checkStatus(path, files[i].Status)
			}
			var links []string
			if err == nil {
				site[path] = files[i]
				links, err = s.links(path, files[i])
			}
			if err != nil {
				if from[path] != "" {
					err = fmt.Errorf("%w (linked from %s)", err, from[path])
				}
				problems = append(problems, err)
				continue
			}
			for _, link := range links {
				if _, known := from[link]; !known {
					from[link] = path
					next = append(next, link)
				}
			}
		}
		round = next
	}
	if len(problems) > 0 {
		return nil, fmt.Errorf("%d paths failed:\n%w", len(problems), errors.Join(problems...))
	}
	return site, nil
}

func checkStatus(path string, status int) error {
	if path == NotFoundPath {
		if status != http.StatusNotFound {
			return fmt.Errorf("%s: status %d, want %d", path, status, http.StatusNotFound)
		}
		return nil
	}
	if status != http.StatusOK && !isRedirect(status) {
		return fmt.Errorf("%s: status %d", path, status)
	}
	return nil
}

func isRedirect(status int) bool { return status >= 300 && status < 400 }

func (s *saver) fetchAll(ctx context.Context, paths []string) ([]File, []error) {
	files, errs := make([]File, len(paths)), make([]error, len(paths))
	slots := make(chan struct{}, cmp.Or(s.options.Concurrency, 8))
	var wait sync.WaitGroup
	for i, path := range paths {
		slots <- struct{}{}
		wait.Go(func() {
			defer func() { <-slots }()
			files[i], errs[i] = s.fetch(ctx, path)
		})
	}
	wait.Wait()
	return files, errs
}

func (s *saver) fetch(ctx context.Context, path string) (File, error) {
	for attempt := 1; ; attempt++ {
		file, incomplete, err := s.fetchOnce(ctx, path)
		if err != nil || !incomplete {
			return file, err
		}
		if attempt == incompleteAttempts {
			return File{}, fmt.Errorf("%s: still incomplete after %d attempts", path, attempt)
		}
		select {
		case <-ctx.Done():
			return File{}, ctx.Err()
		case <-time.After(cmp.Or(s.options.RetryDelay, time.Second)):
		}
	}
}

func (s *saver) fetchOnce(ctx context.Context, path string) (_ File, incomplete bool, err error) {
	address := *s.base
	address.Path += path
	// Go would escape a "*", which Cloudflare answers by redirecting to the
	// plain address.
	address.RawPath = strings.ReplaceAll(address.EscapedPath(), "%2A", "*")
	request, err := http.NewRequestWithContext(ctx, http.MethodGet, address.String(), http.NoBody)
	if err != nil {
		return File{}, false, fmt.Errorf("%s: %w", path, err)
	}
	response, err := s.client.Do(request)
	if err != nil {
		return File{}, false, fmt.Errorf("%s: %w", path, err)
	}
	defer func() { _ = response.Body.Close() }()
	body, err := io.ReadAll(io.LimitReader(response.Body, maxBodyBytes+1))
	if err != nil {
		return File{}, false, fmt.Errorf("%s: read: %w", path, err)
	}
	if len(body) > maxBodyBytes {
		return File{}, false, fmt.Errorf("%s: larger than %d bytes", path, maxBodyBytes)
	}
	file := File{Status: response.StatusCode, Headers: map[string]string{}, Body: body}
	for _, name := range keptHeaders {
		if value := response.Header.Get(name); value != "" {
			file.Headers[name] = value
		}
	}
	if isRedirect(file.Status) {
		target, err := response.Location()
		if err != nil {
			return File{}, false, fmt.Errorf("%s: redirect: %w", path, err)
		}
		file.Location = target.String()
		if sitePath, ok := s.sitePath(path, file.Location); ok {
			file.Location = sitePath
		}
	}
	return file, s.options.Incomplete != nil && s.options.Incomplete(response.Header), nil
}

// sitePath resolves a link on the page at from to a path on this site. It
// reports false for a link elsewhere. Fragments and queries are dropped: the
// site reads neither.
func (s *saver) sitePath(from, link string) (string, bool) {
	address := *s.base
	address.Path += from
	target, err := address.Parse(strings.TrimSpace(link))
	if err != nil {
		return "", false
	}
	for _, root := range s.roots {
		if target.Scheme != root.Scheme || target.Host != root.Host {
			continue
		}
		if path, ok := strings.CutPrefix(target.Path, root.Path); ok && (path == "" || path[0] == '/') {
			return cmp.Or(path, "/"), true
		}
	}
	return "", false
}

// links lists the site paths a response names.
func (s *saver) links(path string, file File) ([]string, error) {
	var found []string
	add := func(link string) {
		if target, ok := s.sitePath(path, link); ok {
			found = append(found, target)
		}
	}
	mediaType, _, _ := mime.ParseMediaType(file.Headers["Content-Type"])
	switch {
	case isRedirect(file.Status):
		if strings.HasPrefix(file.Location, "/") {
			found = append(found, file.Location)
		}
	case path == sitemapPath:
		var sitemap struct {
			Locations []string `xml:"url>loc"`
		}
		if err := xml.Unmarshal(file.Body, &sitemap); err != nil {
			return nil, fmt.Errorf("%s: %w", path, err)
		}
		for _, location := range sitemap.Locations {
			if _, ok := s.sitePath(path, location); !ok {
				return nil, fmt.Errorf("%s: lists %s, which is on another site", path, location)
			}
			add(location)
		}
	case path == exploreVersionsPath:
		var versions map[string]string
		if err := json.Unmarshal(file.Body, &versions); err != nil {
			return nil, fmt.Errorf("%s: %w", path, err)
		}
		for _, name := range slices.Sorted(maps.Values(versions)) {
			add(name)
		}
	case mediaType == "text/html":
		if err := htmlLinks(file.Body, add); err != nil {
			return nil, fmt.Errorf("%s: %w", path, err)
		}
	}
	return found, nil
}

func htmlLinks(body []byte, add func(string)) error {
	tokens := html.NewTokenizer(bytes.NewReader(body))
	for {
		switch tokens.Next() {
		case html.ErrorToken:
			if err := tokens.Err(); !errors.Is(err, io.EOF) {
				return err
			}
			return nil
		case html.StartTagToken, html.SelfClosingTagToken:
			token := tokens.Token()
			attributes := map[string]string{}
			for _, attribute := range token.Attr {
				attributes[attribute.Key] = attribute.Val
			}
			for _, name := range linkAttributes {
				if link, ok := attributes[name]; ok {
					add(link)
				}
			}
			// The link-preview image.
			if token.Data == "meta" && (attributes["property"] == "og:image" || attributes["name"] == "twitter:image") {
				add(attributes["content"])
			}
		}
	}
}
