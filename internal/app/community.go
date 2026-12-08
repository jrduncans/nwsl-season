package app

import "net/http"

// communityPath is the community page's route. Every page's footer links to
// it.
const communityPath = "/community"

// communityPage links other NWSL analysis sites and the community around
// them. Its links are written into the template, so it changes only with a
// deploy.
type communityPage struct {
	pageHead
	Title, HomePath, StylesheetPath, ScriptPath string
	CatalogPage                                 bool
	Navigation                                  []navigationItem
}

func (a *application) community(w http.ResponseWriter, r *http.Request) {
	a.cachePolicy().setHeaders(w.Header(), pageDeployment)
	a.render(w, r, "community", &communityPage{
		Description:    "Other NWSL analysis sites and the community behind NWSL by the Numbers.",
		Title:          "Community",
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
