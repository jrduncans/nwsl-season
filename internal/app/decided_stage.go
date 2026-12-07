package app

import (
	"context"
	"net/http"

	"github.com/jrduncans/nwsl-season/internal/competition"
	"github.com/jrduncans/nwsl-season/internal/forecast"
)

// stageTool is a page that answers how a stage will finish: schedule
// difficulty, clinching scenarios or Forecast Lab. Once the stage is decided
// the tool has nothing left to answer, and its URLs redirect permanently to
// the stage's own page, which shows the result. See the competitions guide,
// "Decided stages".
type stageTool int

const (
	toolScheduleDifficulty stageTool = iota
	toolClinching
	toolForecast
)

// stageDecided reports whether scope's stage is decided for tool. An earlier
// season the catalog serves as history (its Regular Season has no Forecast
// Lab) is decided without a cache read. Otherwise a stage is decided once its
// competition phase is complete; the Regular Season's Forecast Lab, which
// forecasts the championship, waits for the season's Playoffs instead. A
// season that still has Forecast Lab keeps its tools after a newer season
// starts, until its own data shows it decided. An uncataloged stage never is,
// so a crawler's made-up season stays a 404 without a cache read.
func (a *application) stageDecided(ctx context.Context, scope requestCompetition, tool stageTool) (bool, error) {
	if !scope.Valid || !scope.Cataloged {
		return false, nil
	}
	if regular, ok := competition.Lookup(scope.Season, "Regular Season"); isPastSeason(scope.Season, a.options.CurrentSeason) && (!ok || regular.Historical()) {
		return true, nil
	}
	if a.store == nil {
		return false, nil
	}
	stage := scope
	if tool == toolForecast && scope.Stage == "Regular Season" {
		if playoffs, ok := competition.Lookup(scope.Season, "Playoffs"); ok {
			stage = requestCompetition{Season: scope.Season, Stage: playoffs.Stage, Entry: playoffs, Cataloged: true, Valid: true}
		}
	}
	data, err := a.loadSeasonData(ctx, stage.Season, stage.Stage)
	if err != nil {
		return false, err
	}
	return competitionPresentation(stage, data).Phase == seasonPhaseComplete, nil
}

// redirectDecidedStage answers a request for tool on a decided stage with a
// permanent redirect to the stage page, and reports whether it answered. The
// scenario endpoint answers 409 instead, so an open page reloads into the
// redirect. A Forecast Lab path naming an unknown model stays a 404, so a
// crawler can't invent redirects.
func (a *application) redirectDecidedStage(w http.ResponseWriter, r *http.Request, scope requestCompetition, tool stageTool) bool {
	decided, err := a.stageDecided(r.Context(), scope, tool)
	if err != nil {
		a.renderError(w, r, err)
		return true
	}
	if !decided {
		return false
	}
	if tool == toolForecast {
		if model := r.PathValue("model"); model != "" {
			if _, ok := forecast.Lookup(model); !ok {
				http.NotFound(w, r)
				return true
			}
		}
	}
	if scenarioAPIRequest(r) {
		http.Error(w, staleScenarioMessage, http.StatusConflict)
		return true
	}
	redirectRelative(w, relativeURL(r.URL.Path, stageURL(scope.Season, scope.Entry.Slug)), http.StatusPermanentRedirect)
	return true
}
