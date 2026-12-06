package config

import (
	"strings"
	"testing"
	"time"

	"github.com/jrduncans/nwsl-season/internal/asa"
)

func TestFromEnvironmentUsesDefaults(t *testing.T) {
	t.Setenv("NWSL_HTTP_ADDR", "")
	t.Setenv("HOST", "")
	t.Setenv("PORT", "")
	t.Setenv("NWSL_DATA_DIR", "")
	t.Setenv("NWSL_SYNC_SEASON", "")
	t.Setenv("NWSL_SYNC_STAGE", "")
	t.Setenv("NWSL_SYNC_CHECK_INTERVAL", "")
	t.Setenv("NWSL_SYNC_COMPLETION_GRACE", "")
	t.Setenv("NWSL_SYNC_TIMEOUT", "")
	t.Setenv("NWSL_QUALIFICATION_BUDGET", "")
	t.Setenv("NWSL_SCENARIO_BUDGET", "")
	t.Setenv("NWSL_HISTORY_RETENTION", "")
	t.Setenv("NWSL_FORECAST_CONCURRENCY", "")
	t.Setenv("NWSL_EXPLORE_CONCURRENCY", "")
	t.Setenv("NWSL_FORECAST_TIMEOUT", "")
	t.Setenv("NWSL_REQUEST_TIMEOUT", "")
	t.Setenv("NWSL_MAX_IN_FLIGHT", "")
	t.Setenv("NWSL_ASA_BASE_URL", "")
	t.Setenv("NWSL_PUBLIC_URL", "")
	t.Setenv("NWSL_SYNC_SCHEDULER", "")

	got, err := FromEnvironment()
	if err != nil {
		t.Fatal(err)
	}

	if got.ASABaseURL != asa.DefaultBaseURL {
		t.Errorf("ASABaseURL = %q, want %q", got.ASABaseURL, asa.DefaultBaseURL)
	}
	if got.PublicURL != defaultPublicURL {
		t.Errorf("PublicURL = %q, want %q", got.PublicURL, defaultPublicURL)
	}
	if got.HTTPAddr != defaultHTTPAddr {
		t.Errorf("HTTPAddr = %q, want %q", got.HTTPAddr, defaultHTTPAddr)
	}
	if got.DataDir != defaultDataDir {
		t.Errorf("DataDir = %q, want %q", got.DataDir, defaultDataDir)
	}
	if got.DBPath != "data/nwsl-season.sqlite" {
		t.Errorf("DBPath = %q, want %q", got.DBPath, "data/nwsl-season.sqlite")
	}
	if got.SyncSeason != defaultSyncSeason || got.SyncStage != defaultSyncStage {
		t.Errorf("sync season/stage = %q/%q, want %q/%q", got.SyncSeason, got.SyncStage, defaultSyncSeason, defaultSyncStage)
	}
	if got.SyncCheckInterval != defaultSyncCheckInterval || got.SyncCompletionGrace != defaultSyncCompletionGrace || got.SyncTimeout != defaultSyncTimeout {
		t.Errorf("sync durations = %+v, want defaults", got)
	}
	if got.RequestTimeout != defaultRequestTimeout || got.MaxInFlight != defaultMaxInFlight {
		t.Errorf("request bounds = %s, %d; want defaults", got.RequestTimeout, got.MaxInFlight)
	}
	if got.ForecastConcurrency != 4 || got.ForecastTimeout != defaultForecastTimeout {
		t.Errorf("forecast limits = %+v, want defaults", got)
	}
	if got.ExploreConcurrency != 2 {
		t.Errorf("ExploreConcurrency = %d, want 2", got.ExploreConcurrency)
	}
	if got.HistoryRetention != defaultHistoryRetention {
		t.Errorf("history retention = %s, want %s", got.HistoryRetention, defaultHistoryRetention)
	}
	if !got.SyncScheduler {
		t.Error("SyncScheduler = false, want the scheduler on by default")
	}
	if got.ScenarioBudget != defaultScenarioBudget {
		t.Errorf("ScenarioBudget = %s, want %s", got.ScenarioBudget, defaultScenarioBudget)
	}
}

func TestFromEnvironmentUsesOverrides(t *testing.T) {
	t.Setenv("NWSL_HTTP_ADDR", ":9090")
	t.Setenv("HOST", "0.0.0.0")
	t.Setenv("PORT", "7070")
	t.Setenv("NWSL_DATA_DIR", "testdata")

	t.Setenv("NWSL_SYNC_SEASON", "2027")
	t.Setenv("NWSL_SYNC_STAGE", "Challenge Cup")
	t.Setenv("NWSL_SYNC_CHECK_INTERVAL", "7m")
	t.Setenv("NWSL_SYNC_COMPLETION_GRACE", "4h")
	t.Setenv("NWSL_SYNC_TIMEOUT", "25s")
	t.Setenv("NWSL_QUALIFICATION_BUDGET", "12s")
	t.Setenv("NWSL_SCENARIO_BUDGET", "75s")
	t.Setenv("NWSL_HISTORY_RETENTION", "2160h")
	t.Setenv("NWSL_FORECAST_CONCURRENCY", "3")
	t.Setenv("NWSL_EXPLORE_CONCURRENCY", "5")
	t.Setenv("NWSL_FORECAST_TIMEOUT", "40s")
	t.Setenv("NWSL_REQUEST_TIMEOUT", "50s")
	t.Setenv("NWSL_MAX_IN_FLIGHT", "12")
	t.Setenv("NWSL_ASA_BASE_URL", "http://127.0.0.1:9999/api/v1")
	t.Setenv("NWSL_PUBLIC_URL", "https://example.test/nwsl")
	t.Setenv("NWSL_SYNC_SCHEDULER", "false")

	got, err := FromEnvironment()
	if err != nil {
		t.Fatal(err)
	}

	if got.ASABaseURL != "http://127.0.0.1:9999/api/v1" {
		t.Errorf("ASABaseURL = %q, want configured fake URL", got.ASABaseURL)
	}
	if got.PublicURL != "https://example.test/nwsl" {
		t.Errorf("PublicURL = %q, want configured URL", got.PublicURL)
	}

	if got.HTTPAddr != ":9090" {
		t.Errorf("HTTPAddr = %q, want %q", got.HTTPAddr, ":9090")
	}
	if got.DataDir != "testdata" {
		t.Errorf("DataDir = %q, want %q", got.DataDir, "testdata")
	}
	if got.DBPath != "testdata/nwsl-season.sqlite" {
		t.Errorf("DBPath = %q, want %q", got.DBPath, "testdata/nwsl-season.sqlite")
	}
	if got.SyncSeason != "2027" || got.SyncStage != "Challenge Cup" || got.SyncCheckInterval.String() != "7m0s" || got.SyncCompletionGrace.String() != "4h0m0s" || got.SyncTimeout.String() != "25s" {
		t.Errorf("sync overrides = %+v, want configured values", got)
	}
	if got.ForecastConcurrency != 3 || got.ForecastTimeout != 40*time.Second {
		t.Errorf("forecast overrides = %+v, want configured values", got)
	}
	if got.ExploreConcurrency != 5 {
		t.Errorf("ExploreConcurrency = %d, want 5", got.ExploreConcurrency)
	}
	if got.RequestTimeout != 50*time.Second || got.MaxInFlight != 12 {
		t.Errorf("request bounds = %s, %d; want 50s, 12", got.RequestTimeout, got.MaxInFlight)
	}
	if got.HistoryRetention != 90*24*time.Hour {
		t.Errorf("history retention = %s, want 90d", got.HistoryRetention)
	}
	if got.ScenarioBudget != 75*time.Second {
		t.Errorf("ScenarioBudget = %s, want 75s", got.ScenarioBudget)
	}
	if got.SyncScheduler {
		t.Error("SyncScheduler = true, want the configured false")
	}
	if got.QualificationBudget != 12*time.Second {
		t.Errorf("QualificationBudget = %s, want 12s", got.QualificationBudget)
	}
}

func TestFromEnvironmentBuildsHTTPAddrFromHostAndPort(t *testing.T) {
	t.Setenv("NWSL_HTTP_ADDR", "")
	t.Setenv("HOST", "0.0.0.0")
	t.Setenv("PORT", "9090")

	got, err := FromEnvironment()
	if err != nil {
		t.Fatal(err)
	}

	if got.HTTPAddr != "0.0.0.0:9090" {
		t.Errorf("HTTPAddr = %q, want %q", got.HTTPAddr, "0.0.0.0:9090")
	}
}

func TestFromEnvironmentUsesDefaultHTTPHostWithPortOverride(t *testing.T) {
	t.Setenv("NWSL_HTTP_ADDR", "")
	t.Setenv("HOST", "")
	t.Setenv("PORT", "9090")

	got, err := FromEnvironment()
	if err != nil {
		t.Fatal(err)
	}

	if got.HTTPAddr != "127.0.0.1:9090" {
		t.Errorf("HTTPAddr = %q, want %q", got.HTTPAddr, "127.0.0.1:9090")
	}
}

func TestFromEnvironmentUsesDefaultHTTPPortWithHostOverride(t *testing.T) {
	t.Setenv("NWSL_HTTP_ADDR", "")
	t.Setenv("HOST", "0.0.0.0")
	t.Setenv("PORT", "")

	got, err := FromEnvironment()
	if err != nil {
		t.Fatal(err)
	}

	if got.HTTPAddr != "0.0.0.0:8080" {
		t.Errorf("HTTPAddr = %q, want %q", got.HTTPAddr, "0.0.0.0:8080")
	}
}

func TestFromEnvironmentRejectsInvalidSyncDuration(t *testing.T) {
	for _, value := range []string{"invalid", "0s", "-1m"} {
		t.Run(value, func(t *testing.T) {
			t.Setenv("NWSL_SYNC_TIMEOUT", value)
			if _, err := FromEnvironment(); err == nil {
				t.Fatal("FromEnvironment error = nil, want validation error")
			}
		})
	}
}

func TestFromEnvironmentRejectsInvalidSyncScheduler(t *testing.T) {
	t.Setenv("NWSL_SYNC_SCHEDULER", "off")
	if _, err := FromEnvironment(); err == nil {
		t.Fatal("FromEnvironment error = nil, want validation error")
	}
}

func TestFromEnvironmentRejectsInvalidForecastLimits(t *testing.T) {
	for _, test := range []struct {
		name, key, value string
	}{
		{"concurrency", "NWSL_FORECAST_CONCURRENCY", "0"},
		{"concurrency non-number", "NWSL_FORECAST_CONCURRENCY", "many"},
		{"explore concurrency", "NWSL_EXPLORE_CONCURRENCY", "0"},
		{"explore concurrency non-number", "NWSL_EXPLORE_CONCURRENCY", "many"},
		{"timeout", "NWSL_FORECAST_TIMEOUT", "0s"},
		{"request timeout", "NWSL_REQUEST_TIMEOUT", "0s"},
		{"request timeout within the forecast timeout", "NWSL_REQUEST_TIMEOUT", "15s"},
		{"max in flight", "NWSL_MAX_IN_FLIGHT", "0"},
		{"history retention", "NWSL_HISTORY_RETENTION", "0s"},
	} {
		t.Run(test.name, func(t *testing.T) {
			t.Setenv(test.key, test.value)
			if _, err := FromEnvironment(); err == nil {
				t.Fatalf("FromEnvironment() with %s=%q succeeded", test.key, test.value)
			}
		})
	}
}

func TestFromEnvironmentRejectsInvalidPublicURL(t *testing.T) {
	for _, value := range []string{"nwsl.example.test", "/nwsl", "ftp://example.test", "https://example.test/?a=b"} {
		t.Run(value, func(t *testing.T) {
			t.Setenv("NWSL_PUBLIC_URL", value)
			if got, err := FromEnvironment(); err == nil {
				t.Fatalf("FromEnvironment() with NWSL_PUBLIC_URL=%q = %q, want validation error", value, got.PublicURL)
			}
		})
	}
}

func TestFromEnvironmentRejectsInvalidASABaseURL(t *testing.T) {
	for _, value := range []string{
		"app.americansocceranalysis.com/api/v1",
		"/api/v1",
		"ftp://example.test/api",
		"file:///tmp/asa",
		"http://",
		"https:///api/v1",
		"http://:8080/api",
		"http://[::1",
		"http://user:secret@example.test/api",
		"http://example.test/api?token=x",
		"http://example.test/api#fragment",
	} {
		t.Run(value, func(t *testing.T) {
			t.Setenv("NWSL_ASA_BASE_URL", value)
			if got, err := FromEnvironment(); err == nil {
				t.Fatalf("FromEnvironment() with NWSL_ASA_BASE_URL=%q = %q, want validation error", value, got.ASABaseURL)
			}
		})
	}
}

func TestFromEnvironmentReadsEdgeCachePurge(t *testing.T) {
	for _, tc := range []struct {
		name    string
		zoneID  string
		token   string
		want    *EdgeCacheConfig
		wantErr bool
	}{
		{name: "unset leaves purging off"},
		{name: "both set", zoneID: "30c8d5ec70ea2aec7d9c223a83a9ec7c", token: "test-token", want: &EdgeCacheConfig{ZoneID: "30c8d5ec70ea2aec7d9c223a83a9ec7c", Token: "test-token"}},
		{name: "zone without token", zoneID: "30c8d5ec70ea2aec7d9c223a83a9ec7c", wantErr: true},
		{name: "token without zone", token: "test-token", wantErr: true},
		{name: "zone that is not an ID", zoneID: "jrduncans.com", token: "test-token", wantErr: true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			t.Setenv("NWSL_CLOUDFLARE_ZONE_ID", tc.zoneID)
			t.Setenv("NWSL_CLOUDFLARE_CACHE_PURGE_TOKEN", tc.token)
			cfg, err := FromEnvironment()
			if tc.wantErr {
				if err == nil {
					t.Fatal("FromEnvironment() succeeded, want an error")
				}
				if strings.Contains(err.Error(), "test-token") {
					t.Errorf("error %q must not contain the token", err)
				}
				return
			}
			if err != nil {
				t.Fatalf("FromEnvironment() error = %v", err)
			}
			if (cfg.EdgeCache == nil) != (tc.want == nil) || (cfg.EdgeCache != nil && *cfg.EdgeCache != *tc.want) {
				t.Errorf("EdgeCache = %+v, want %+v", cfg.EdgeCache, tc.want)
			}
		})
	}
}

func TestFromEnvironmentReadsTurnstile(t *testing.T) {
	for _, tc := range []struct {
		name, siteKey, secret, enabled string
		want                           *TurnstileConfig
		wantErr                        bool
	}{
		{name: "unset leaves Turnstile off"},
		{name: "keys alone leave Turnstile off", siteKey: "test-site-key", secret: "test-secret"},
		{name: "enabled with both keys", siteKey: "test-site-key", secret: "test-secret", enabled: "true", want: &TurnstileConfig{SiteKey: "test-site-key", Secret: "test-secret"}},
		{name: "disabled keeps the keys but turns the check off", siteKey: "test-site-key", secret: "test-secret", enabled: "false"},
		{name: "enabled without keys", enabled: "true", wantErr: true},
		{name: "enabled with site key only", siteKey: "test-site-key", enabled: "true", wantErr: true},
		{name: "enabled with secret only", secret: "test-secret", enabled: "true", wantErr: true},
		{name: "invalid flag", siteKey: "test-site-key", secret: "test-secret", enabled: "nope", wantErr: true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			t.Setenv("NWSL_TURNSTILE_SITE_KEY", tc.siteKey)
			t.Setenv("NWSL_TURNSTILE_SECRET", tc.secret)
			t.Setenv("NWSL_TURNSTILE_ENABLED", tc.enabled)
			cfg, err := FromEnvironment()
			if tc.wantErr {
				if err == nil {
					t.Fatal("FromEnvironment() succeeded, want an error")
				}
				if strings.Contains(err.Error(), "test-secret") {
					t.Errorf("error %q must not contain the secret", err)
				}
				return
			}
			if err != nil {
				t.Fatalf("FromEnvironment() error = %v", err)
			}
			if (cfg.Turnstile == nil) != (tc.want == nil) || (cfg.Turnstile != nil && *cfg.Turnstile != *tc.want) {
				t.Errorf("Turnstile = %+v, want %+v", cfg.Turnstile, tc.want)
			}
		})
	}
}
