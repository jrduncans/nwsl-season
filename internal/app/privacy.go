package app

import (
	"net/http"
	"strings"
)

// privacyPath is the privacy page's route. Every page's footer links to it.
const privacyPath = "/privacy"

// modelEvaluationPath is the forecast model evaluation page's route. Every
// page's footer and Forecast Lab link to it.
const modelEvaluationPath = "/model-evaluation"

// privacyPage says what visitor data the site's providers record and how
// long each keeps it. It changes only with a deploy, so it names the optional
// Turnstile check and links its privacy addendum whether or not the check is
// on: turning it on restarts the server without refreshing the edge's copy.
type privacyPage struct {
	pageHead
	Title, HomePath, StylesheetPath, ScriptPath string
	CatalogPage                                 bool
	Navigation                                  []navigationItem
}

func (a *application) privacy(w http.ResponseWriter, r *http.Request) {
	a.cachePolicy().setHeaders(w.Header(), pageDeployment)
	a.render(w, r, "privacy", &privacyPage{
		Description:    "What NWSL by the Numbers and its providers record about visits, and how long each keeps it.",
		Title:          "Privacy",
		HomePath:       relativeURL(r.URL.Path, "/"),
		StylesheetPath: staticURL(r.URL.Path, "site.css"),
		ScriptPath:     staticURL(r.URL.Path, "standings.js"),
		CatalogPage:    true,
		Navigation: []navigationItem{
			{Label: "Standings", Path: relativeURL(r.URL.Path, "/")},
			{Label: "Explore", Path: relativeURL(r.URL.Path, "/explore")},
		},
	})
}

// sitePath returns route, a path from the site root without its leading
// slash, relative to the page whose stylesheet link is stylesheetPath. Every
// page links its stylesheet under /static/, so the part before "static/"
// leads back to the site root from the page.
func sitePath(stylesheetPath, route string) string {
	i := strings.LastIndex(stylesheetPath, "static/")
	if i < 0 {
		return ""
	}
	return stylesheetPath[:i] + route
}
