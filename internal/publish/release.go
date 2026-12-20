// Package publish puts a saved copy of the site on Cloudflare Workers static
// assets: files at fixed paths, with header and redirect rules and no code.
package publish

import (
	"cmp"
	"crypto/sha256"
	"errors"
	"fmt"
	"maps"
	"mime"
	"net/http"
	"regexp"
	"slices"
	"strings"

	"github.com/jrduncans/nwsl-season/internal/sitefiles"
)

// Cloudflare's limits for a version on the Free plan:
// https://developers.cloudflare.com/workers/platform/limits/#static-assets
const (
	maxFiles            = 20_000
	maxFileBytes        = 25 << 20
	maxHeaderRules      = 100
	maxHeaderLine       = 2_000
	maxStaticRedirects  = 2_000
	maxDynamicRedirects = 100
	maxRedirectLine     = 1_000
)

// safePath is what a file's path may hold. Rules give "*" and ":" a meaning,
// and other characters could be escaped differently along the way.
var safePath = regexp.MustCompile(`^/[A-Za-z0-9._~/-]*$`)

// Asset is one file to serve.
type Asset struct {
	// Hash names the content to Cloudflare, which keeps one file for each. It
	// covers the content type, which Cloudflare stores with the file.
	Hash        string
	ContentType string
	Body        []byte
}

// Release is a site as Cloudflare takes it.
type Release struct {
	// Assets are the files by manifest path. A page at /explore is
	// /explore.html, which Cloudflare serves at /explore.
	Assets map[string]Asset
	// Headers and Redirects are the rules, in the format of Cloudflare's
	// _headers and _redirects files.
	Headers, Redirects string
}

// Prepare turns a saved copy into a release that answers as the copy does. It
// fails if Cloudflare couldn't. Search engines are told to skip the site when
// it is read at hiddenHost, a test hostname; empty hides nothing.
func Prepare(site sitefiles.Site, hiddenHost string) (Release, error) {
	if _, ok := site[sitefiles.NotFoundPath]; !ok {
		return Release{}, fmt.Errorf("the copy lacks %s, the page for unknown addresses", sitefiles.NotFoundPath)
	}
	assets := map[string]Asset{}
	files := map[string]map[string]string{}
	var redirects []redirectRule
	for _, path := range slices.Sorted(maps.Keys(site)) {
		file := site[path]
		if file.Location != "" {
			redirects = append(redirects, redirectRule{path, file.Location, file.Status})
			continue
		}
		manifestPath, err := manifestPath(path, file)
		if err != nil {
			return Release{}, err
		}
		if _, taken := assets[manifestPath]; taken {
			return Release{}, fmt.Errorf("%s: another path is also the file %s", path, manifestPath)
		}
		if len(file.Body) > maxFileBytes {
			return Release{}, fmt.Errorf("%s: %d bytes, more than Cloudflare's %d", path, len(file.Body), maxFileBytes)
		}
		assets[manifestPath] = newAsset(file)
		headers := maps.Clone(file.Headers)
		// Cloudflare sends the type each file is uploaded with.
		delete(headers, "Content-Type")
		files[path] = headers
	}
	if len(assets) > maxFiles {
		return Release{}, fmt.Errorf("%d files, more than Cloudflare's %d", len(assets), maxFiles)
	}
	// Cloudflare follows a redirect rule even where a file exists.
	for _, r := range redirects {
		prefix, wildcard := strings.CutSuffix(r.from, "*")
		for path := range files {
			if wildcard && strings.HasPrefix(path, prefix) {
				return Release{}, fmt.Errorf("%s: the redirect from %s would hide this file", path, r.from)
			}
		}
	}
	headerRules, err := headerRules(files, hiddenHost)
	if err != nil {
		return Release{}, err
	}
	redirectRules, err := redirectRules(redirects)
	if err != nil {
		return Release{}, err
	}
	return Release{Assets: assets, Headers: headerRules, Redirects: redirectRules}, nil
}

func newAsset(file sitefiles.File) Asset {
	contentType := file.Headers["Content-Type"]
	hash := sha256.New()
	_, _ = fmt.Fprintf(hash, "%s\x00", contentType)
	_, _ = hash.Write(file.Body)
	// Cloudflare takes at most 32 hexadecimal digits.
	return Asset{Hash: fmt.Sprintf("%x", hash.Sum(nil)[:16]), ContentType: contentType, Body: file.Body}
}

// manifestPath is the file that Cloudflare serves at path. It serves a page's
// .html file without the suffix, and 404.html for every unknown path.
func manifestPath(path string, file sitefiles.File) (string, error) {
	if path == sitefiles.NotFoundPath {
		if file.Status != http.StatusNotFound {
			return "", fmt.Errorf("%s: status %d, want %d", path, file.Status, http.StatusNotFound)
		}
		return "/404.html", nil
	}
	if file.Status != http.StatusOK {
		return "", fmt.Errorf("%s: a static site can't answer with status %d", path, file.Status)
	}
	if !safePath.MatchString(path) {
		return "", fmt.Errorf("%s: the path has a character that isn't safe to publish", path)
	}
	mediaType, _, err := mime.ParseMediaType(file.Headers["Content-Type"])
	if err != nil {
		return "", fmt.Errorf("%s: content type %q: %w", path, file.Headers["Content-Type"], err)
	}
	switch {
	case mediaType != "text/html":
		return path, nil
	case path == "/":
		return "/index.html", nil
	case strings.HasSuffix(path, ".html"), strings.HasSuffix(path, "/index"), strings.HasSuffix(path, "/"):
		return "", fmt.Errorf("%s: Cloudflare would redirect this page to another path", path)
	default:
		return path + ".html", nil
	}
}

// headerRules writes rules that give each path its headers. The most common
// headers apply everywhere, and a path that differs replaces them. Cloudflare
// applies every rule that matches, "/*" first, and joins the values of a header
// set twice, so a replacement first removes it.
//
// Files under /static/ get a rule each, not one for the directory: Cloudflare
// gives an unknown path its rule's headers too. While a new version spreads, a
// browser can ask for a new file where the old version still answers, and would
// keep that 404 for a year.
func headerRules(files map[string]map[string]string, hiddenHost string) (string, error) {
	common := commonHeaders(files)
	rules := []string{"/*" + headerLines(nil, common)}
	for _, path := range slices.Sorted(maps.Keys(files)) {
		lines := headerLines(common, files[path])
		if lines == "" {
			continue
		}
		if path == sitefiles.NotFoundPath {
			return "", errors.New("the page for unknown addresses has headers of its own, which no rule can match")
		}
		rules = append(rules, path+lines)
	}
	if hiddenHost != "" {
		rules = append(rules, "https://"+hiddenHost+"/*\n  X-Robots-Tag: noindex")
	}
	if len(rules) > maxHeaderRules {
		return "", fmt.Errorf("%d header rules, more than Cloudflare's %d", len(rules), maxHeaderRules)
	}
	text := strings.Join(rules, "\n\n") + "\n"
	if err := checkLines(text, maxHeaderLine); err != nil {
		return "", fmt.Errorf("header rules: %w", err)
	}
	return text, nil
}

// commonHeaders is the set of headers that the most paths share.
func commonHeaders(files map[string]map[string]string) map[string]string {
	counts := map[string]int{}
	sets := map[string]map[string]string{}
	for _, headers := range files {
		key := headerLines(nil, headers)
		counts[key]++
		sets[key] = headers
	}
	var most string
	for _, key := range slices.Sorted(maps.Keys(counts)) {
		if counts[key] > counts[most] {
			most = key
		}
	}
	return sets[most]
}

// headerLines is a rule's body that turns the inherited headers into want, or
// "" if they are already the same.
func headerLines(inherited, want map[string]string) string {
	var lines strings.Builder
	for _, name := range slices.Sorted(maps.Keys(inherited)) {
		if want[name] != inherited[name] {
			_, _ = fmt.Fprintf(&lines, "\n  ! %s", name)
		}
	}
	for _, name := range slices.Sorted(maps.Keys(want)) {
		if want[name] != inherited[name] {
			_, _ = fmt.Fprintf(&lines, "\n  %s: %s", name, want[name])
		}
	}
	return lines.String()
}

type redirectRule struct {
	from, to string
	status   int
}

// redirectRules writes a rule for each redirect. A path ending in "/*" covers
// every path below it. Any other also redirects with a slash after it, as the
// application does; Cloudflare adds that itself only for pages.
func redirectRules(redirects []redirectRule) (string, error) {
	static, dynamic := 0, 0
	var slashed []redirectRule
	for _, r := range redirects {
		path, wildcard := strings.CutSuffix(r.from, "/*")
		if wildcard {
			dynamic++
		} else {
			static++
			if path != "/" {
				slashed = append(slashed, redirectRule{path + "/", r.to, r.status})
				static++
			}
		}
		if !safePath.MatchString(cmp.Or(path, "/")) {
			return "", fmt.Errorf("%s: the path has a character that isn't safe in a redirect rule", r.from)
		}
		if strings.ContainsAny(r.to, " \t\r\n") {
			return "", fmt.Errorf("%s: redirects to %q, which has a space", r.from, r.to)
		}
		switch r.status {
		case http.StatusMovedPermanently, http.StatusFound, http.StatusSeeOther, http.StatusTemporaryRedirect, http.StatusPermanentRedirect:
		default:
			return "", fmt.Errorf("%s: Cloudflare can't redirect with status %d", r.from, r.status)
		}
	}
	if static > maxStaticRedirects || dynamic > maxDynamicRedirects {
		return "", fmt.Errorf("%d exact and %d wildcard redirects, more than Cloudflare's %d and %d", static, dynamic, maxStaticRedirects, maxDynamicRedirects)
	}
	// Cloudflare takes the first rule that matches, and wants exact ones first.
	redirects = slices.Concat(redirects, slashed)
	slices.SortStableFunc(redirects, func(a, b redirectRule) int {
		wildcard := func(r redirectRule) int { return strings.Count(r.from, "*") }
		return cmp.Or(wildcard(a)-wildcard(b), strings.Compare(a.from, b.from))
	})
	var text strings.Builder
	for _, r := range redirects {
		_, _ = fmt.Fprintf(&text, "%s %s %d\n", r.from, r.to, r.status)
	}
	if err := checkLines(text.String(), maxRedirectLine); err != nil {
		return "", fmt.Errorf("redirect rules: %w", err)
	}
	return text.String(), nil
}

func checkLines(text string, limit int) error {
	for line := range strings.Lines(text) {
		if len(line) > limit {
			return fmt.Errorf("a line is %d characters, more than Cloudflare's %d: %.60s…", len(line), limit, line)
		}
	}
	return nil
}
