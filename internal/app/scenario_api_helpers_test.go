package app

import (
	"net/http"
	"net/http/httptest"

	"github.com/jrduncans/nwsl-season/internal/forecaststate"
)

// forecastScenarioURL is the scenario endpoint's address for a Forecast Lab
// state on the given stage.
func forecastScenarioURL(season, stageSlug string, state forecaststate.State) string {
	return scenarioAPIPrefix + forecastModelPath(season, stageSlug, state.ModelID) + "?" + state.Query().Encode()
}

// sameOriginRequest is a GET as the site's own page script sends it.
func sameOriginRequest(target string) *http.Request {
	request := httptest.NewRequest(http.MethodGet, target, nil)
	request.Header.Set("Sec-Fetch-Site", "same-origin")
	return request
}
