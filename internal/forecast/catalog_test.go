package forecast

import "testing"

func TestCatalogDefaultMatchesModelEvaluationV1(t *testing.T) {
	entries := Catalog()
	defaults := 0
	for _, entry := range entries {
		if entry.Default {
			defaults++
		}
	}
	if defaults != 1 {
		t.Fatalf("default models = %d, want 1", defaults)
	}
	if got := Default().Model.Info().ID; got != xgPoissonScheduleLoadID {
		t.Fatalf("default model = %q, want %s", got, xgPoissonScheduleLoadID)
	}
}

func TestEvaluationCatalogAddsEvaluationOnlyCandidates(t *testing.T) {
	evaluationOnly := map[string]bool{straightLinePaceID: true}
	for _, entry := range Catalog() {
		if evaluationOnly[entry.Model.Info().ID] {
			t.Fatal("Forecast Lab catalog includes an evaluation-only candidate")
		}
	}
	entries := EvaluationCatalog()
	for index, want := range []string{
		straightLinePaceID,
		currentPaceID,
		resultsPoissonHomeTwoSeasonsID,
		xgPoissonHomeTwoSeasonsID,
		xgPoissonRecentFormID,
		xgPoissonScheduleLoadID,
		npxgStrengthScheduleLoadID,
	} {
		if got := entries[index].Model.Info().ID; got != want {
			t.Fatalf("evaluation model %d = %q, want %q", index, got, want)
		}
	}
}

func TestDevelopmentCandidatesStayOutOfStandardCatalogs(t *testing.T) {
	standard := map[string]bool{}
	for _, entry := range EvaluationCatalog() {
		standard[entry.Model.Info().ID] = true
	}
	for _, entry := range DevelopmentCandidates() {
		id := entry.Model.Info().ID
		if standard[id] {
			t.Errorf("development candidate %q is in the standard evaluation catalog", id)
		}
		if _, ok := Lookup(id); ok {
			t.Errorf("development candidate %q is available to Forecast Lab", id)
		}
	}
}

func TestCanonicalIDUpgradesLegacyVenueModels(t *testing.T) {
	for legacy, want := range map[string]string{
		resultsPoissonID: resultsPoissonHomeTwoSeasonsID,
		xgPoissonID:      xgPoissonHomeTwoSeasonsID,
		currentPaceID:    currentPaceID,
	} {
		if got := CanonicalID(legacy); got != want {
			t.Errorf("CanonicalID(%q) = %q, want %q", legacy, got, want)
		}
	}
}

func TestAcceptedIDs(t *testing.T) {
	ids := AcceptedIDs()
	if len(ids) != len(Catalog())+2 {
		t.Errorf("accepted IDs = %v", ids)
	}
	for _, id := range ids {
		if _, ok := Lookup(id); !ok {
			t.Errorf("Lookup doesn't know %s", id)
		}
	}
}
