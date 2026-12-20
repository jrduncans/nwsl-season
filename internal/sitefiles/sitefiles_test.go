package sitefiles

import (
	"context"
	"fmt"
	"maps"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

const publicAddress = "https://site.example"

// testSite answers as the application does: a page at /explore, a match page
// only the sitemap lists, and files only a page's data attributes name.
func testSite(pages map[string]string) http.Handler {
	bodies := map[string]string{
		"/robots.txt":                       "User-agent: *\nAllow: /\n\nSitemap: " + publicAddress + "/sitemap.xml\n",
		"/sitemap.xml":                      "<urlset><url><loc>" + publicAddress + "/explore</loc></url><url><loc>" + publicAddress + "/matches/AbC</loc></url></urlset>",
		"/last-fetched.json":                "{}",
		"/favicon.ico":                      "icon",
		"/apple-touch-icon.png":             "icon",
		"/apple-touch-icon-precomposed.png": "icon",
		"/seasons/2026":                     `<link rel="stylesheet" href="../static/site.css"><a href="../explore#view=1">Explore</a><a href="https://elsewhere.example/x">Away</a><a href="#top">Top</a><select><option value="2026/team" data-path="2026/team">Team</option></select>`,
		"/seasons/2026/team":                "team",
		"/static/site.css":                  "body{}",
		"/explore":                          `<div data-versions-url="explore/data/current.json"></div><meta property="og:image" content="` + publicAddress + `/static/share.png">`,
		"/static/share.png":                 "image",
		"/explore/data/current.json":        `{"all":"all.0123.json"}`,
		"/explore/data/all.0123.json":       "[]",
		"/matches/AbC":                      `<div data-scenario-engine="../static/engine.wasm"></div>`,
		"/static/engine.wasm":               "wasm",
	}
	maps.Copy(bodies, pages)
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/" || r.URL.Path == "/seasons" {
			w.Header().Set("Location", "seasons/2026")
			w.WriteHeader(http.StatusSeeOther)
			return
		}
		body, ok := bodies[r.URL.Path]
		if !ok {
			w.Header().Set("Content-Type", "text/html; charset=utf-8")
			w.WriteHeader(http.StatusNotFound)
			_, _ = fmt.Fprint(w, "<h1>Page not found</h1>")
			return
		}
		contentType := "text/html; charset=utf-8"
		if filepath.Ext(r.URL.Path) != "" {
			contentType = "application/octet-stream"
		}
		w.Header().Set("Content-Type", contentType)
		w.Header().Set("ETag", `"ignored"`)
		_, _ = fmt.Fprint(w, body)
	})
}

func saveHandler(t *testing.T, handler http.Handler) Site {
	t.Helper()
	site, err := Save(context.Background(), publicAddress, Options{Client: HandlerClient(handler)})
	if err != nil {
		t.Fatal(err)
	}
	return site
}

func TestSaveFindsEveryPath(t *testing.T) {
	site := saveHandler(t, testSite(nil))
	want := []string{
		"/", "/apple-touch-icon-precomposed.png", "/apple-touch-icon.png", "/explore", "/explore/data/all.0123.json",
		"/explore/data/current.json", "/favicon.ico", "/last-fetched.json", "/matches/AbC", NotFoundPath, "/robots.txt",
		"/seasons", "/seasons/2026", "/seasons/2026/team", "/sitemap.xml", "/static/engine.wasm", "/static/share.png", "/static/site.css",
	}
	if got := slices.Sorted(maps.Keys(site)); !slices.Equal(got, want) {
		t.Errorf("paths = %v\nwant %v", got, want)
	}
	if redirect := site["/seasons"]; redirect.Status != http.StatusSeeOther || redirect.Location != "/seasons/2026" {
		t.Errorf("/seasons = %+v", redirect)
	}
	if _, ok := site["/explore"].Headers["ETag"]; ok {
		t.Error("kept the server's ETag")
	}
}

// A template attribute that holds an address must be one Save follows, or the
// pages only it names would be missing from a copy with nothing to say so.
func TestLinkAttributesCoverTemplates(t *testing.T) {
	// A control's value repeats its data-path, and og:image and twitter:image
	// are followed by name; canonical addresses also sit in content.
	covered := append([]string{"value", "content"}, linkAttributes...)
	address := regexp.MustCompile(`([a-z-]+)="\{\{[^}]*(?:Path|URL|\.Base|\.Worker|\.Engine|\.Scenario\.Data|\.Data)\}\}`)
	found := map[string]bool{}
	for _, pattern := range []string{"../app/templates/*.html", "../../engine/templates/*.html"} {
		files, err := filepath.Glob(pattern)
		if err != nil || len(files) == 0 {
			t.Fatalf("no templates match %s: %v", pattern, err)
		}
		for _, file := range files {
			body, err := os.ReadFile(file) // #nosec G304 -- the repository's own templates.
			if err != nil {
				t.Fatal(err)
			}
			for _, match := range address.FindAllStringSubmatch(string(body), -1) {
				found[match[1]] = true
				if !slices.Contains(covered, match[1]) {
					t.Errorf("%s: %s holds an address that Save doesn't follow: %s", file, match[1], match[0])
				}
			}
		}
	}
	for _, name := range linkAttributes {
		if !found[name] {
			t.Errorf("no template has %s", name)
		}
	}
}

// A site read from another address, such as a test hostname, names the public
// one in its absolute links. It saves the same copy, under a mount path too.
func TestSaveFromAnotherAddress(t *testing.T) {
	want := saveHandler(t, testSite(nil))
	for _, mount := range []string{"", "/mount"} {
		server := httptest.NewServer(http.StripPrefix(mount, testSite(nil)))
		got, err := Save(context.Background(), server.URL+mount+"/", Options{})
		server.Close()
		if err != nil {
			t.Fatal(err)
		}
		// net/http adds no header that a copy keeps.
		if differences := Compare(want, got); len(differences) > 0 {
			t.Errorf("mount %q: %v", mount, differences)
		}
	}
}

func TestSaveNamesEveryFailure(t *testing.T) {
	handler := testSite(map[string]string{"/explore": `<a href="gone">1</a><a href="missing">2</a>`})
	_, err := Save(context.Background(), publicAddress, Options{Client: HandlerClient(handler)})
	if err == nil {
		t.Fatal("saved a site with broken links")
	}
	for _, want := range []string{"2 paths failed", "/gone: status 404 (linked from /explore)", "/missing: status 404 (linked from /explore)"} {
		if !strings.Contains(err.Error(), want) {
			t.Errorf("error %q lacks %q", err, want)
		}
	}
}

// Some unlinked paths redirect, some are pages and some name nothing yet.
func TestSaveAsksForUnlinkedPaths(t *testing.T) {
	site := testSite(map[string]string{"/unlinked": `<a href="unlinked/more">More</a>`, "/unlinked/more": "more"})
	handler := http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/old/*":
			w.Header().Set("Location", "../explore")
			w.WriteHeader(http.StatusTemporaryRedirect)
		case "/failing":
			w.WriteHeader(http.StatusInternalServerError)
		default:
			site.ServeHTTP(w, r)
		}
	})
	options := Options{Client: HandlerClient(handler), Unlinked: []string{"/old/*", "/unlinked", "/absent", "/explore"}}
	got, err := Save(context.Background(), publicAddress, options)
	if err != nil {
		t.Fatal(err)
	}
	if redirect := got["/old/*"]; redirect.Status != http.StatusTemporaryRedirect || redirect.Location != "/explore" {
		t.Errorf("/old/* = %+v", redirect)
	}
	if _, ok := got["/absent"]; ok {
		t.Error("saved a path that names nothing")
	}
	if want := len(saveHandler(t, testSite(nil))) + 3; len(got) != want {
		t.Errorf("%d paths, want %d: %v", len(got), want, slices.Sorted(maps.Keys(got)))
	}

	options.Unlinked = []string{"/failing"}
	if _, err := Save(context.Background(), publicAddress, options); err == nil || !strings.Contains(err.Error(), "/failing: status 500") {
		t.Errorf("error = %v, want /failing named", err)
	}
}

func TestSaveNeedsASitemap(t *testing.T) {
	handler := testSite(map[string]string{"/robots.txt": "User-agent: *\n"})
	if _, err := Save(context.Background(), publicAddress, Options{Client: HandlerClient(handler)}); err == nil {
		t.Error("saved a site whose unlinked pages can't be found")
	}
}

func TestSaveWaitsForCompletePages(t *testing.T) {
	var requests atomic.Int64
	incompleteFor := func(attempts int64) http.Handler {
		requests.Store(0)
		site := testSite(nil)
		return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			if r.URL.Path == "/explore" && requests.Add(1) <= attempts {
				w.Header().Set("Stand-In", "yes")
			}
			site.ServeHTTP(w, r)
		})
	}
	options := Options{RetryDelay: time.Nanosecond, Incomplete: func(header http.Header) bool { return header.Get("Stand-In") != "" }}

	options.Client = HandlerClient(incompleteFor(2))
	if _, err := Save(context.Background(), publicAddress, options); err != nil {
		t.Errorf("gave up on a page that was soon complete: %v", err)
	}
	options.Client = HandlerClient(incompleteFor(1000))
	if _, err := Save(context.Background(), publicAddress, options); err == nil || !strings.Contains(err.Error(), "/explore: still incomplete") {
		t.Errorf("error = %v, want /explore named", err)
	}
}

func TestWriteAndRead(t *testing.T) {
	// Some ASA match IDs differ only in case.
	site := saveHandler(t, testSite(map[string]string{
		"/matches/AbC": `<a href="aBc">Another match</a>`, "/matches/aBc": "another match",
	}))
	directory := filepath.Join(t.TempDir(), "copy")
	if err := site.Write(directory); err != nil {
		t.Fatal(err)
	}
	loaded, err := Read(directory)
	if err != nil {
		t.Fatal(err)
	}
	if string(loaded["/matches/aBc"].Body) != "another match" {
		t.Errorf("/matches/aBc = %q", loaded["/matches/aBc"].Body)
	}
	if differences := Compare(site, loaded); len(differences) > 0 {
		t.Errorf("the copy differs from the site: %v", differences)
	}
	if err := site.Write(directory); err == nil {
		t.Error("wrote over an earlier copy")
	}
}

func TestCompare(t *testing.T) {
	page := func(body string) File {
		return File{Status: http.StatusOK, Headers: map[string]string{"Content-Type": "text/html"}, Body: []byte(body)}
	}
	before := Site{
		"/same": page("a"), "/gone": page("a"), "/body": page("score 1-0"),
		"/moved":    {Status: http.StatusSeeOther, Location: "/a"},
		"/redirect": {Status: http.StatusSeeOther, Location: "/a", Headers: map[string]string{"Cache-Control": "no-store"}},
		"/header":   page("a"), "/longer": page("a"),
	}
	header := page("a")
	header.Headers = map[string]string{"Content-Type": "text/plain"}
	after := Site{
		"/same": page("a"), "/new": page("a"), "/body": page("score 2-0"),
		"/moved":    {Status: http.StatusPermanentRedirect, Location: "/b"},
		"/redirect": {Status: http.StatusSeeOther, Location: "/a", Body: []byte("moved")},
		"/header":   header, "/longer": page("ab"),
	}
	want := []Difference{
		{"/body", []string{`body differs at byte 6 (9 bytes, then 9): "score 1-0", then "score 2-0"`}},
		{"/gone", []string{"only in the first"}},
		{"/header", []string{`Content-Type "text/html", then "text/plain"`}},
		{"/longer", []string{`body differs at byte 1 (1 bytes, then 2): "a", then "ab"`}},
		{"/moved", []string{"status 303, then 308", `redirects to "/a", then "/b"`}},
		{"/new", []string{"only in the second"}},
	}
	got := Compare(before, after)
	if fmt.Sprint(got) != fmt.Sprint(want) {
		t.Errorf("differences:\n%v\nwant:\n%v", got, want)
	}
}
