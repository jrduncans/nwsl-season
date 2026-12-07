package competition

import "testing"

func TestForSeasonReturnsValidatedDefensiveRules(t *testing.T) {
	rules, ok := ForSeason("2026", "Regular Season")
	if !ok || rules.Validate() != nil || len(rules.Achievements) != 3 {
		t.Fatalf("rules = %+v, ok=%v", rules, ok)
	}
	if rules.Version != "2026-regular-v2" || rules.Achievements[1].Label != "Home playoff game" {
		t.Fatalf("2026 qualification semantics = %+v, want v2 top-four seed", rules)
	}
	rules.Achievements[0].TopK = 99
	again, _ := ForSeason("2026", "Regular Season")
	if again.Achievements[0].TopK != 1 {
		t.Fatal("catalog slice was mutable")
	}
	if _, ok := ForSeason("2027", "Regular Season"); ok {
		t.Fatal("unknown season received defaults")
	}
}
func TestRulesRejectNonMonotonicAchievements(t *testing.T) {
	r := Rules{Season: "x", Stage: "s", Version: "v", ExpectedTeams: 2, GamesPerTeam: 1, Achievements: []Achievement{{ID: "a", Label: "a", TopK: 2}, {ID: "b", Label: "b", TopK: 1}}}
	if r.Validate() == nil {
		t.Fatal("expected invalid ordering")
	}
}

func TestPreviousRegularSeasonsSkips2020(t *testing.T) {
	got, err := PreviousRegularSeasons("2022", 2)
	if err != nil {
		t.Fatal(err)
	}
	if len(got) != 2 || got[0] != "2021" || got[1] != "2019" {
		t.Fatalf("previous seasons = %v, want [2021 2019]", got)
	}
}

// Each finished regular season records its published format. The hosting and
// bye seeds must agree with the season's verified playoff bracket: opening
// round hosts plus bye seeds host a playoff game, and the bye seeds sit above
// the lowest opening-round seed.
func TestHistoricalRegularSeasonRulesAgreeWithInventoryAndBracket(t *testing.T) {
	want := map[string]map[AchievementID]int{
		"2016": {AchievementShield: 1, AchievementHomePlayoff: 2, AchievementPlayoffs: 4},
		"2017": {AchievementShield: 1, AchievementHomePlayoff: 2, AchievementPlayoffs: 4},
		"2018": {AchievementShield: 1, AchievementHomePlayoff: 2, AchievementPlayoffs: 4},
		"2019": {AchievementShield: 1, AchievementHomePlayoff: 2, AchievementPlayoffs: 4},
		"2021": {AchievementShield: 1, AchievementPlayoffBye: 2, AchievementHomePlayoff: 4, AchievementPlayoffs: 6},
		"2022": {AchievementShield: 1, AchievementPlayoffBye: 2, AchievementHomePlayoff: 4, AchievementPlayoffs: 6},
		"2023": {AchievementShield: 1, AchievementPlayoffBye: 2, AchievementHomePlayoff: 4, AchievementPlayoffs: 6},
		"2024": {AchievementShield: 1, AchievementHomePlayoff: 4, AchievementPlayoffs: 8},
		"2025": {AchievementShield: 1, AchievementHomePlayoff: 4, AchievementPlayoffs: 8},
	}
	for season, places := range want {
		rules, ok := ForSeason(season, "Regular Season")
		if !ok || rules.Validate() != nil || rules.Version != season+"-regular-v1" {
			t.Fatalf("%s rules = %+v, ok=%v", season, rules, ok)
		}
		inventory := HistoricalRegularSeasonInventory(season)
		if rules.ExpectedTeams != inventory.Teams || rules.GamesPerTeam != inventory.GamesPerTeam {
			t.Fatalf("%s rules %d teams × %d games disagree with inventory %+v", season, rules.ExpectedTeams, rules.GamesPerTeam, inventory)
		}
		got := map[AchievementID]int{}
		for _, achievement := range rules.Achievements {
			got[achievement.ID] = achievement.TopK
		}
		if len(got) != len(places) {
			t.Fatalf("%s achievements = %v, want %v", season, got, places)
		}
		for id, topK := range places {
			if got[id] != topK {
				t.Fatalf("%s %s = %d, want %d", season, id, got[id], topK)
			}
		}
		entry, _ := Lookup(season, "Regular Season")
		if entry.PlayoffPlaces != places[AchievementPlayoffs] {
			t.Fatalf("%s playoff places = %d, want %d", season, entry.PlayoffPlaces, places[AchievementPlayoffs])
		}
		playoffs, _ := Lookup(season, "Playoffs")
		format := playoffs.BracketFormat
		hosts, lowest := 0, 0
		for _, slot := range format.Slots {
			if slot.RoundID == format.Rounds[0].ID && slot.SeedPair != nil {
				hosts++
				lowest = max(lowest, slot.SeedPair[0], slot.SeedPair[1])
				if lowest == 0 || min(slot.SeedPair[0], slot.SeedPair[1]) < 1 {
					t.Fatalf("%s seed pair %v", season, slot.SeedPair)
				}
			}
		}
		byes := lowest - 2*hosts
		if byes != places[AchievementPlayoffBye] || hosts+byes != places[AchievementHomePlayoff] || lowest != places[AchievementPlayoffs] {
			t.Fatalf("%s bracket has %d opening hosts, %d byes and %d seeds; rules %v", season, hosts, byes, lowest, places)
		}
	}
}

// Finished seasons keep their rules but never forecast or clinch.
func TestHistoricalRulesDoNotEnableForecastOrClinching(t *testing.T) {
	for _, season := range []string{"2016", "2019", "2021", "2023", "2025"} {
		entry, _ := Lookup(season, "Regular Season")
		for _, capability := range []Capability{CapabilityForecast, CapabilityQualification, CapabilityScenarios, CapabilityScheduleDifficulty} {
			if entry.Supports(capability) {
				t.Fatalf("%s supports %s", season, capability)
			}
		}
		if !entry.Historical() {
			t.Fatalf("%s is not historical", season)
		}
		if _, ok := ClinchingRules(season, "Regular Season"); ok {
			t.Fatalf("%s returned clinching rules", season)
		}
	}
	if current, _ := Lookup("2026", "Regular Season"); current.Historical() {
		t.Fatal("2026 Regular Season is historical")
	}
	if rules, ok := ClinchingRules("2026", "Regular Season"); !ok || rules.Version != regular2026.Version {
		t.Fatalf("2026 clinching rules = %+v, ok=%v", rules, ok)
	}
	if _, ok := ForSeason("2020", "Regular Season"); ok {
		t.Fatal("2020 has no regular season")
	}
}

func TestEntryRejectsRulesThatDisagreeWithInventory(t *testing.T) {
	entry, _ := Lookup("2024", "Regular Season")
	entry.Rules.GamesPerTeam = 24
	if entry.Validate() == nil {
		t.Fatal("rules disagreeing with inventory validated")
	}
}
