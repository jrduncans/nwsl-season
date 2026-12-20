package publish

import (
	"fmt"
	"maps"
	"net/http"
	"slices"
	"strings"
	"testing"

	"github.com/jrduncans/nwsl-season/internal/sitefiles"
)

func file(contentType, cacheControl, body string) sitefiles.File {
	return sitefiles.File{Status: http.StatusOK, Body: []byte(body), Headers: map[string]string{
		"Content-Type": contentType, "Cache-Control": cacheControl, "X-Frame-Options": "DENY",
	}}
}

const (
	htmlType  = "text/html; charset=utf-8"
	shortLife = "public, max-age=0"
	longLife  = "public, max-age=31536000, immutable"
)

func testSite() sitefiles.Site {
	notFound := file(htmlType, shortLife, "Page not found")
	notFound.Status = http.StatusNotFound
	share := file("image/png", longLife, "png")
	delete(share.Headers, "X-Frame-Options")
	return sitefiles.Site{
		"/":                      {Status: http.StatusSeeOther, Location: "/seasons/2026"},
		"/old":                   {Status: http.StatusPermanentRedirect, Location: "/explore"},
		"/seasons/2016/*":        {Status: http.StatusTemporaryRedirect, Location: "/seasons/2026"},
		"/seasons/2026":          file(htmlType, shortLife, "season"),
		"/explore":               file(htmlType, shortLife, "explore"),
		"/matches/AbC":           file(htmlType, shortLife, "one match"),
		"/matches/aBc":           file(htmlType, shortLife, "another match"),
		"/static/site.1.css":     file("text/css; charset=utf-8", longLife, "body{}"),
		"/static/share.1.png":    share,
		sitefiles.NotFoundPath:   notFound,
		"/explore/data/all.json": file("application/json", shortLife, "[]"),
		"/explore/data/all.txt":  file("text/plain", shortLife, "[]"),
	}
}

func TestPrepare(t *testing.T) {
	release, err := Prepare(testSite(), "test.example")
	if err != nil {
		t.Fatal(err)
	}
	wantPaths := []string{
		"/404.html", "/explore.html", "/explore/data/all.json", "/explore/data/all.txt", "/matches/AbC.html", "/matches/aBc.html",
		"/seasons/2026.html", "/static/share.1.png", "/static/site.1.css",
	}
	if got := slices.Sorted(maps.Keys(release.Assets)); !slices.Equal(got, wantPaths) {
		t.Errorf("files = %v\nwant %v", got, wantPaths)
	}
	page := release.Assets["/explore.html"]
	if page.ContentType != htmlType || string(page.Body) != "explore" || len(page.Hash) != 32 {
		t.Errorf("/explore.html = %+v", page)
	}
	// Cloudflare keeps one type for each hash.
	if release.Assets["/explore/data/all.json"].Hash == release.Assets["/explore/data/all.txt"].Hash {
		t.Error("files with the same body and different types share a hash")
	}
	wantHeaders := `/*
  Cache-Control: public, max-age=0
  X-Frame-Options: DENY

/static/share.1.png
  ! Cache-Control
  ! X-Frame-Options
  Cache-Control: public, max-age=31536000, immutable

/static/site.1.css
  ! Cache-Control
  Cache-Control: public, max-age=31536000, immutable

https://test.example/*
  X-Robots-Tag: noindex
`
	if release.Headers != wantHeaders {
		t.Errorf("headers:\n%s\nwant:\n%s", release.Headers, wantHeaders)
	}
	wantRedirects := `/ /seasons/2026 303
/old /explore 308
/old/ /explore 308
/seasons/2016/* /seasons/2026 307
`
	if release.Redirects != wantRedirects {
		t.Errorf("redirects:\n%s\nwant:\n%s", release.Redirects, wantRedirects)
	}

	release, err = Prepare(testSite(), "")
	if err != nil {
		t.Fatal(err)
	}
	if strings.Contains(release.Headers, "X-Robots-Tag") {
		t.Error("hid a site that has no hidden host")
	}
}

func TestPrepareRefusesWhatCloudflareCannotServe(t *testing.T) {
	for name, test := range map[string]struct {
		change func(sitefiles.Site)
		want   string
	}{
		"no 404 page":        {func(s sitefiles.Site) { delete(s, sitefiles.NotFoundPath) }, "lacks /no-such-page"},
		"error page":         {func(s sitefiles.Site) { s["/x"] = sitefiles.File{Status: http.StatusInternalServerError} }, "status 500"},
		"escaped path":       {func(s sitefiles.Site) { s["/a b"] = file(htmlType, shortLife, "") }, "/a b: the path has a character"},
		"no content type":    {func(s sitefiles.Site) { s["/x"] = file("", shortLife, "") }, "/x: content type"},
		"page named .html":   {func(s sitefiles.Site) { s["/x.html"] = file(htmlType, shortLife, "") }, "redirect this page"},
		"two of one file":    {func(s sitefiles.Site) { s["/404"] = file(htmlType, shortLife, "") }, "also the file /404.html"},
		"large file":         {func(s sitefiles.Site) { s["/x"] = file("a/b", shortLife, strings.Repeat("x", maxFileBytes+1)) }, "more than Cloudflare's"},
		"404 page's headers": {func(s sitefiles.Site) { s[sitefiles.NotFoundPath].Headers["Cache-Control"] = "no-store" }, "unknown addresses has headers of its own"},
		"long header":        {func(s sitefiles.Site) { s["/x"] = file("a/b", strings.Repeat("x", maxHeaderLine), "") }, "header rules: a line is"},
		"redirect status":    {func(s sitefiles.Site) { s["/x"] = sitefiles.File{Status: 300, Location: "/"} }, "can't redirect with status 300"},
		"redirect target":    {func(s sitefiles.Site) { s["/x"] = sitefiles.File{Status: 303, Location: "/a b"} }, "has a space"},
		"redirect source":    {func(s sitefiles.Site) { s["/:x"] = sitefiles.File{Status: 303, Location: "/"} }, "isn't safe in a redirect rule"},
		"hidden file":        {func(s sitefiles.Site) { s["/seasons/*"] = sitefiles.File{Status: 303, Location: "/"} }, "would hide this file"},
		"many headers": {func(s sitefiles.Site) {
			for i := range maxHeaderRules {
				s[fmt.Sprintf("/x%d", i)] = file(htmlType, shortLife, "")
				s[fmt.Sprintf("/y%d", i)] = file("a/b", longLife, "")
			}
		}, "header rules, more than Cloudflare's 100"},
		"many wildcards": {func(s sitefiles.Site) {
			for i := range maxDynamicRedirects {
				s[fmt.Sprintf("/x%d/*", i)] = sitefiles.File{Status: 303, Location: "/"}
			}
		}, "101 wildcard redirects"},
	} {
		t.Run(name, func(t *testing.T) {
			site := testSite()
			test.change(site)
			if _, err := Prepare(site, ""); err == nil || !strings.Contains(err.Error(), test.want) {
				t.Errorf("error = %v, want %q", err, test.want)
			}
		})
	}
}
