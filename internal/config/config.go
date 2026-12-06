package config

import (
	"fmt"
	"net"
	"net/url"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"time"

	"github.com/jrduncans/nwsl-season/internal/asa"
)

const (
	defaultHTTPHost = "127.0.0.1"
	defaultHTTPPort = "8080"
	defaultHTTPAddr = defaultHTTPHost + ":" + defaultHTTPPort
	defaultDataDir  = "data"
	// defaultPublicURL is the production site root used in social sharing tags.
	defaultPublicURL = "https://nwsl.jrduncans.com"

	defaultSyncSeason          = "2026"
	defaultSyncStage           = "Regular Season"
	defaultSyncCheckInterval   = 5 * time.Minute
	defaultSyncCompletionGrace = 2 * time.Hour
	// Full historical inventories can occasionally take longer than the short
	// request budget suitable for targeted checks. The scheduler applies this
	// limit independently to each source request.
	defaultSyncTimeout         = 2 * time.Minute
	defaultQualificationBudget = 5 * time.Second
	// Scenario discovery runs after the fixture sync and qualification proof in
	// its own context. Give a busy late-season slate enough time to find
	// certified conditions without extending either of those calculations.
	defaultScenarioBudget      = 10 * time.Minute
	defaultHistoryRetention    = 90 * 24 * time.Hour
	defaultForecastConcurrency = 4
	defaultExploreConcurrency  = 2
	defaultForecastTimeout     = 15 * time.Second
	// The request deadline must leave a slow forecast time to answer with
	// its own timeout first.
	defaultRequestTimeout = 30 * time.Second
	// The in-flight cap sheds real visitors if set too low; tune it against
	// production traffic.
	defaultMaxInFlight = 64
)

// Config holds values that vary between local development and deployment.
type Config struct {
	HTTPAddr string
	DataDir  string
	DBPath   string

	// ASABaseURL is the American Soccer Analysis API root used for source
	// refreshes. Tests point it at a local fake; production keeps the default.
	ASABaseURL string

	// PublicURL is the absolute site root that social sharing tags point at,
	// since link previews need absolute image URLs.
	PublicURL string

	// SyncScheduler starts the background scheduler, the server's only ASA
	// caller. Development servers that read a copied cache turn it off.
	SyncScheduler bool

	SyncSeason          string
	SyncStage           string
	SyncCheckInterval   time.Duration
	SyncCompletionGrace time.Duration
	SyncTimeout         time.Duration
	QualificationBudget time.Duration
	ScenarioBudget      time.Duration
	HistoryRetention    time.Duration
	ForecastConcurrency int
	ExploreConcurrency  int
	ForecastTimeout     time.Duration
	// RequestTimeout ends any HTTP request that runs longer with a 503, and
	// MaxInFlight sheds requests beyond that many at once with a 503.
	RequestTimeout time.Duration
	MaxInFlight    int

	// Turnstile, when set, makes the scenario endpoint require a verified
	// Cloudflare Turnstile token. Nil, unless NWSL_TURNSTILE_ENABLED=true,
	// leaves it off.
	Turnstile *TurnstileConfig

	// EdgeCache, when set, lets the scheduler purge Cloudflare's edge cache
	// by tag after a sync changes data. Nil leaves pages to expire on their
	// own, as in local development.
	EdgeCache *EdgeCacheConfig
}

// EdgeCacheConfig identifies the Cloudflare zone whose cache is purged and a
// token with only the Zone > Cache Purge > Purge permission on it.
type EdgeCacheConfig struct {
	ZoneID string
	Token  string
}

// TurnstileConfig is a Cloudflare Turnstile widget's site key and secret.
type TurnstileConfig struct {
	SiteKey string
	Secret  string
}

// FromEnvironment reads configuration, applying local-development defaults.
func FromEnvironment() (Config, error) {
	dataDir := valueOrDefault("NWSL_DATA_DIR", defaultDataDir)
	asaBaseURL, err := absoluteHTTPURLFromEnvironment("NWSL_ASA_BASE_URL", asa.DefaultBaseURL)
	if err != nil {
		return Config{}, err
	}
	publicURL, err := absoluteHTTPURLFromEnvironment("NWSL_PUBLIC_URL", defaultPublicURL)
	if err != nil {
		return Config{}, err
	}
	syncScheduler, err := boolFromEnvironment("NWSL_SYNC_SCHEDULER", true)
	if err != nil {
		return Config{}, err
	}
	checkInterval, err := durationFromEnvironment("NWSL_SYNC_CHECK_INTERVAL", defaultSyncCheckInterval)
	if err != nil {
		return Config{}, err
	}
	completionGrace, err := durationFromEnvironment("NWSL_SYNC_COMPLETION_GRACE", defaultSyncCompletionGrace)
	if err != nil {
		return Config{}, err
	}
	timeout, err := durationFromEnvironment("NWSL_SYNC_TIMEOUT", defaultSyncTimeout)
	if err != nil {
		return Config{}, err
	}
	qualificationBudget, err := durationFromEnvironment("NWSL_QUALIFICATION_BUDGET", defaultQualificationBudget)
	if err != nil {
		return Config{}, err
	}
	scenarioBudget, err := durationFromEnvironment("NWSL_SCENARIO_BUDGET", defaultScenarioBudget)
	if err != nil {
		return Config{}, err
	}
	historyRetention, err := durationFromEnvironment("NWSL_HISTORY_RETENTION", defaultHistoryRetention)
	if err != nil {
		return Config{}, err
	}
	forecastConcurrency, err := positiveIntFromEnvironment("NWSL_FORECAST_CONCURRENCY", defaultForecastConcurrency)
	if err != nil {
		return Config{}, err
	}
	forecastTimeout, err := durationFromEnvironment("NWSL_FORECAST_TIMEOUT", defaultForecastTimeout)
	if err != nil {
		return Config{}, err
	}
	exploreConcurrency, err := positiveIntFromEnvironment("NWSL_EXPLORE_CONCURRENCY", defaultExploreConcurrency)
	if err != nil {
		return Config{}, err
	}
	requestTimeout, err := durationFromEnvironment("NWSL_REQUEST_TIMEOUT", defaultRequestTimeout)
	if err != nil {
		return Config{}, err
	}
	if requestTimeout <= forecastTimeout {
		return Config{}, fmt.Errorf("NWSL_REQUEST_TIMEOUT (%s) must exceed NWSL_FORECAST_TIMEOUT (%s)", requestTimeout, forecastTimeout)
	}
	maxInFlight, err := positiveIntFromEnvironment("NWSL_MAX_IN_FLIGHT", defaultMaxInFlight)
	if err != nil {
		return Config{}, err
	}
	edgeCache, err := edgeCacheFromEnvironment()
	if err != nil {
		return Config{}, err
	}
	turnstile, err := turnstileFromEnvironment()
	if err != nil {
		return Config{}, err
	}

	return Config{
		HTTPAddr: httpAddrFromEnvironment(),
		DataDir:  dataDir,
		DBPath:   filepath.Join(dataDir, "nwsl-season.sqlite"),

		ASABaseURL: asaBaseURL,
		PublicURL:  publicURL,

		SyncScheduler: syncScheduler,

		SyncSeason:          valueOrDefault("NWSL_SYNC_SEASON", defaultSyncSeason),
		SyncStage:           valueOrDefault("NWSL_SYNC_STAGE", defaultSyncStage),
		SyncCheckInterval:   checkInterval,
		SyncCompletionGrace: completionGrace,
		SyncTimeout:         timeout,
		QualificationBudget: qualificationBudget,
		ScenarioBudget:      scenarioBudget,
		HistoryRetention:    historyRetention,
		ForecastConcurrency: forecastConcurrency,
		ForecastTimeout:     forecastTimeout,
		ExploreConcurrency:  exploreConcurrency,
		RequestTimeout:      requestTimeout,
		MaxInFlight:         maxInFlight,

		Turnstile: turnstile,
		EdgeCache: edgeCache,
	}, nil
}

// turnstileFromEnvironment reads NWSL_TURNSTILE_ENABLED, which leaves the
// scenario endpoint's Turnstile check off unless it is true, and the widget's
// NWSL_TURNSTILE_SITE_KEY and NWSL_TURNSTILE_SECRET, which the check then
// requires. Production sets all three, so turning the check off or on again
// changes one value; local servers set none.
func turnstileFromEnvironment() (*TurnstileConfig, error) {
	enabled, err := boolFromEnvironment("NWSL_TURNSTILE_ENABLED", false)
	if err != nil || !enabled {
		return nil, err
	}
	siteKey := strings.TrimSpace(os.Getenv("NWSL_TURNSTILE_SITE_KEY"))
	secret := strings.TrimSpace(os.Getenv("NWSL_TURNSTILE_SECRET"))
	if siteKey == "" || secret == "" {
		return nil, fmt.Errorf("NWSL_TURNSTILE_ENABLED=true requires NWSL_TURNSTILE_SITE_KEY and NWSL_TURNSTILE_SECRET")
	}
	return &TurnstileConfig{SiteKey: siteKey, Secret: secret}, nil
}

// edgeCacheFromEnvironment reads NWSL_CLOUDFLARE_ZONE_ID and
// NWSL_CLOUDFLARE_CACHE_PURGE_TOKEN, which must be set together. Neither
// leaves purging off.
func edgeCacheFromEnvironment() (*EdgeCacheConfig, error) {
	zoneID := strings.TrimSpace(os.Getenv("NWSL_CLOUDFLARE_ZONE_ID"))
	token := strings.TrimSpace(os.Getenv("NWSL_CLOUDFLARE_CACHE_PURGE_TOKEN"))
	switch {
	case zoneID == "" && token == "":
		return nil, nil
	case zoneID == "" || token == "":
		return nil, fmt.Errorf("NWSL_CLOUDFLARE_ZONE_ID and NWSL_CLOUDFLARE_CACHE_PURGE_TOKEN must be set together")
	}
	for _, r := range zoneID {
		if (r < '0' || r > '9') && (r < 'a' || r > 'f') {
			return nil, fmt.Errorf("NWSL_CLOUDFLARE_ZONE_ID must be a Cloudflare zone ID (lowercase hexadecimal), got %q", zoneID)
		}
	}
	return &EdgeCacheConfig{ZoneID: zoneID, Token: token}, nil
}

// absoluteHTTPURLFromEnvironment accepts only absolute http or https URLs
// with a host name and no user information, query string, or fragment, so a
// typo cannot silently send source requests or share links elsewhere.
func absoluteHTTPURLFromEnvironment(name, fallback string) (string, error) {
	value := os.Getenv(name)
	if value == "" {
		return fallback, nil
	}
	parsed, err := url.Parse(value)
	if err != nil || (parsed.Scheme != "http" && parsed.Scheme != "https") || parsed.Hostname() == "" || parsed.User != nil || parsed.RawQuery != "" || parsed.Fragment != "" {
		return "", fmt.Errorf("%s must be an absolute http or https URL, got %q", name, value)
	}
	return value, nil
}

func boolFromEnvironment(name string, fallback bool) (bool, error) {
	value := os.Getenv(name)
	if value == "" {
		return fallback, nil
	}
	parsed, err := strconv.ParseBool(value)
	if err != nil {
		return false, fmt.Errorf("%s must be true or false, got %q", name, value)
	}
	return parsed, nil
}

func positiveIntFromEnvironment(name string, fallback int) (int, error) {
	value := os.Getenv(name)
	if value == "" {
		return fallback, nil
	}
	parsed, err := strconv.Atoi(value)
	if err != nil || parsed <= 0 {
		return 0, fmt.Errorf("%s must be a positive integer, got %q", name, value)
	}
	return parsed, nil
}

func httpAddrFromEnvironment() string {
	if value := os.Getenv("NWSL_HTTP_ADDR"); value != "" {
		return value
	}

	host := valueOrDefault("HOST", defaultHTTPHost)
	port := strings.TrimPrefix(valueOrDefault("PORT", defaultHTTPPort), ":")
	return net.JoinHostPort(host, port)
}

func valueOrDefault(name, fallback string) string {
	if value := os.Getenv(name); value != "" {
		return value
	}
	return fallback
}

func durationFromEnvironment(name string, fallback time.Duration) (time.Duration, error) {
	value := os.Getenv(name)
	if value == "" {
		return fallback, nil
	}
	duration, err := time.ParseDuration(value)
	if err != nil || duration <= 0 {
		return 0, fmt.Errorf("%s must be a positive duration, got %q", name, value)
	}
	return duration, nil
}
