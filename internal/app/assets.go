package app

import (
	"bytes"
	"crypto/sha256"
	"embed"
	"encoding/hex"
	"io/fs"
	"net/http"
	"path"
	"strings"
	"time"

	"github.com/jrduncans/nwsl-season/internal/engine"
	publisherfiles "github.com/jrduncans/nwsl-season/publisher"
)

//go:embed templates/*.html
var pageFiles embed.FS

// staticVersions maps each embedded static file to a short hash of its
// contents. Page links carry the hash in the file name
// (/static/site.<hash>.css), so a deploy that changes a file also changes its
// URL and browsers fetch the new copy. No static URL needs a query string.
var staticVersions = func() map[string]string {
	versions := map[string]string{engineFile: contentVersion(engine.Binary())}
	_ = fs.WalkDir(publisherfiles.Static, "static", func(name string, entry fs.DirEntry, err error) error {
		if err != nil || entry.IsDir() {
			return err
		}
		contents, err := publisherfiles.Static.ReadFile(name)
		if err != nil {
			return err
		}
		versions[name[len("static/"):]] = contentVersion(contents)
		return nil
	})
	return versions
}()

// contentVersion is the short hash of contents that its links carry.
func contentVersion(contents []byte) string {
	sum := sha256.Sum256(contents)
	return hex.EncodeToString(sum[:6])
}

// versionedName puts version before name's extension: site.css becomes
// site.<version>.css. An empty version leaves name as it is.
func versionedName(name, version string) string {
	if version == "" {
		return name
	}
	ext := path.Ext(name)
	return strings.TrimSuffix(name, ext) + "." + version + ext
}

// splitVersionedName is the inverse of versionedName. It returns name
// unchanged, with an empty version, when name carries no version.
func splitVersionedName(name string) (base, version string) {
	ext := path.Ext(name)
	stem := strings.TrimSuffix(name, ext)
	dot := strings.LastIndex(stem, ".")
	if dot < 0 || !isVersion(stem[dot+1:]) {
		return name, ""
	}
	return stem[:dot] + ext, stem[dot+1:]
}

// isVersion reports whether s looks like a content version: the 12 hex
// digits of a 6-byte hash.
func isVersion(s string) bool {
	if len(s) != 12 {
		return false
	}
	for _, c := range s {
		if (c < '0' || c > '9') && (c < 'a' || c > 'f') {
			return false
		}
	}
	return true
}

// staticURL links to an embedded static file relative to fromPath, with its
// content version in the file name.
func staticURL(fromPath, name string) string {
	return relativeURL(fromPath, path.Join("/static", versionedName(name, staticVersions[name])))
}

// shareImageName is the link-preview image that social sharing tags use.
const shareImageName = "share.png"

// shareImageURL returns the absolute, versioned share image URL under
// publicURL, or "" when no public URL is configured.
func shareImageURL(publicURL string) string {
	if publicURL == "" {
		return ""
	}
	return strings.TrimRight(publicURL, "/") + "/static/" + versionedName(shareImageName, staticVersions[shareImageName])
}

// staticHandler serves the embedded static files. A file's current versioned
// name is cached for a year without revalidation. Its plain name revalidates
// against the content version as its ETag. A name carrying any other version
// is not a file.
func staticHandler(files fs.FS, policy cachePolicy) http.Handler {
	fileServer := http.FileServer(http.FS(files))
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		name, linked := splitVersionedName(r.URL.Path)
		if isStaticDirectory(files, name) {
			// The file server would list a directory's contents.
			http.NotFound(w, r)
			return
		}
		current := staticVersions[name]
		if linked != "" && current == "" {
			http.NotFound(w, r)
			return
		}
		if linked != "" && linked != current {
			w.Header().Set("Cache-Control", cacheControlPage)
			w.Header().Set(edgeCacheControlHeader, edgeCacheRedirect)
			redirectRelative(w, path.Base(versionedName(name, current)), http.StatusTemporaryRedirect)
			return
		}
		if current != "" {
			if linked != "" {
				w.Header().Set("Cache-Control", "public, max-age=31536000, immutable")
			} else {
				w.Header().Set("Cache-Control", "no-cache")
				policy.setEdgeHeaders(w.Header(), pageDeployment)
			}
			w.Header().Set("ETag", `"`+current+`"`)
		}
		if name == shareImageName {
			// Link-preview services and clients load this image from other origins.
			w.Header().Set("Cross-Origin-Resource-Policy", "cross-origin")
		}
		if name == engineFile {
			// The season engine is built into the engine package, not static/.
			w.Header().Set("Content-Type", "application/wasm")
			http.ServeContent(w, r, "", time.Time{}, bytes.NewReader(engine.Binary()))
			return
		}
		request := r
		if name != r.URL.Path {
			request = r.Clone(r.Context())
			request.URL.Path = name
			request.URL.RawPath = ""
		}
		fileServer.ServeHTTP(w, request)
	})
}

// isStaticDirectory reports whether name, a path under /static/, is the root or
// a directory of files.
func isStaticDirectory(files fs.FS, name string) bool {
	name = strings.Trim(name, "/")
	if name == "" {
		return true
	}
	info, err := fs.Stat(files, name)
	return err == nil && info.IsDir()
}

// Browsers and crawlers request these icons from the site root whether or not
// a page links them, so they are served there as well as under /static/.
var rootIcons = map[string]struct {
	file        string
	contentType string
}{
	"/favicon.ico":                      {"favicon.ico", "image/x-icon"},
	"/apple-touch-icon.png":             {"apple-touch-icon.png", "image/png"},
	"/apple-touch-icon-precomposed.png": {"apple-touch-icon.png", "image/png"},
}

// rootIcon serves one of rootIcons. Its URL carries no version, so it is
// cached for a day rather than for good.
func rootIcon(w http.ResponseWriter, r *http.Request) {
	icon, ok := rootIcons[r.URL.Path]
	if !ok {
		http.NotFound(w, r)
		return
	}
	body, err := publisherfiles.Static.ReadFile("static/" + icon.file)
	if err != nil {
		http.NotFound(w, r)
		return
	}
	w.Header().Set("Content-Type", icon.contentType)
	w.Header().Set("Cache-Control", "public, max-age=86400")
	w.Header().Set("ETag", `"`+staticVersions[icon.file]+`"`)
	if r.Header.Get("If-None-Match") == `"`+staticVersions[icon.file]+`"` {
		w.WriteHeader(http.StatusNotModified)
		return
	}
	_, _ = w.Write(body)
}

// staticSibling returns the URL of another static file next to the page's
// stylesheet, keeping the stylesheet's relative prefix so it works under any
// base path. Templates use it for the icon links.
func staticSibling(stylesheetPath, name string) string {
	i := strings.LastIndex(stylesheetPath, "static/")
	if i < 0 {
		return ""
	}
	return stylesheetPath[:i] + "static/" + versionedName(name, staticVersions[name])
}
