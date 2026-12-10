package asa

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strings"
	"time"

	"github.com/hashicorp/go-retryablehttp"
	"github.com/jrduncans/nwsl-season/internal/redirect"
	"go.opentelemetry.io/contrib/instrumentation/net/http/otelhttp"
)

const (
	DefaultBaseURL    = "https://app.americansocceranalysis.com/api/v1"
	maxErrorBodyBytes = 1024

	// These allow ample room for a full NWSL season while bounding memory use
	// if an upstream response is malformed or unexpectedly large.
	maxTeamsResponseBytes  int64 = 1 << 20 // 1 MiB
	maxGamesResponseBytes  int64 = 4 << 20 // 4 MiB
	maxXGoalsResponseBytes int64 = 2 << 20 // 2 MiB
	maxTeamRows                  = 64
	maxGameRows                  = 512
	maxXGoalRows                 = 512

	maxPenaltyXGoalsResponseBytes int64 = 2 << 20 // 2 MiB
	maxPenaltyXGoalRows                 = 2 * maxXGoalRows
)

var errResponseBodyTooLarge = errors.New("response body exceeds size limit")
var defaultRetryDelays = []time.Duration{250 * time.Millisecond, time.Second}

// Client fetches data from the American Soccer Analysis API.
type Client struct {
	BaseURL    string
	HTTPClient *http.Client
	// RetryDelays controls the bounded retry sequence after transient transport
	// and HTTP failures. Nil uses the production defaults; a non-nil empty slice
	// disables retries.
	RetryDelays []time.Duration
}

// GamesFilters contains the supported /nwsl/games query parameters.
type GamesFilters struct {
	GameID     string
	TeamID     string
	SeasonName string
	StageName  string
	Status     string
	StartDate  string
	EndDate    string
}

// TeamsFilters contains the supported /nwsl/teams query parameters.
type TeamsFilters struct {
	TeamID string
}

// XGoalsFilters contains the supported /nwsl/games/xgoals query parameters.
type XGoalsFilters struct {
	GameID     string
	SeasonName string
	StageName  string
}

// GameXGoals is ASA's game-level xG response. The field names are captured
// from the live endpoint; RawJSON preserves the complete source object.
type GameXGoals struct {
	GameID         string   `json:"game_id"`
	DateTimeUTC    string   `json:"date_time_utc"`
	HomeTeamID     string   `json:"home_team_id"`
	AwayTeamID     string   `json:"away_team_id"`
	HomeTeamXGoals float64  `json:"home_team_xgoals"`
	AwayTeamXGoals float64  `json:"away_team_xgoals"`
	HomeXPoints    *float64 `json:"home_xpoints"`
	AwayXPoints    *float64 `json:"away_xpoints"`
	RawJSON        string   `json:"-"`
}

// PenaltyXGoalsFilters selects ASA's per-game penalty-pattern team xG.
// Use either SeasonName or a StartDate/EndDate window (YYYY-MM-DD), never both.
type PenaltyXGoalsFilters struct {
	SeasonName, StageName, StartDate, EndDate string
}

// TeamGamePenaltyXGoals is one team's penalty-pattern row for one game from
// /nwsl/teams/xgoals?split_by_games=true&shot_pattern=Penalty.
type TeamGamePenaltyXGoals struct {
	TeamID        string  `json:"team_id"`
	GameID        string  `json:"game_id"`
	ShotsFor      int     `json:"shots_for"`
	ShotsAgainst  int     `json:"shots_against"`
	GoalsFor      int     `json:"goals_for"`
	GoalsAgainst  int     `json:"goals_against"`
	XGoalsFor     float64 `json:"xgoals_for"`
	XGoalsAgainst float64 `json:"xgoals_against"`
	RawJSON       string  `json:"-"`
}

// Game is the ASA /nwsl/games wire representation.
type Game struct {
	GameID          string `json:"game_id"`
	DateTimeUTC     string `json:"date_time_utc"`
	HomeScore       *int   `json:"home_score"`
	AwayScore       *int   `json:"away_score"`
	HomeTeamID      string `json:"home_team_id"`
	AwayTeamID      string `json:"away_team_id"`
	RefereeID       string `json:"referee_id"`
	StadiumID       string `json:"stadium_id"`
	HomeManagerID   string `json:"home_manager_id"`
	AwayManagerID   string `json:"away_manager_id"`
	ExpandedMinutes *int   `json:"expanded_minutes"`
	ExtraTime       *bool  `json:"extra_time"`
	Penalties       *bool  `json:"penalties"`
	HomePenalties   *int   `json:"home_penalties"`
	AwayPenalties   *int   `json:"away_penalties"`
	SeasonName      string `json:"season_name"`
	Matchday        *int   `json:"matchday"`
	Attendance      *int   `json:"attendance"`
	KnockoutGame    bool   `json:"knockout_game"`
	Status          string `json:"status"`
	LastUpdatedUTC  string `json:"last_updated_utc"`
	RawJSON         string `json:"-"`
}

// Team is the ASA /nwsl/teams wire representation.
type Team struct {
	TeamID           string `json:"team_id"`
	TeamName         string `json:"team_name"`
	TeamShortName    string `json:"team_short_name"`
	TeamAbbreviation string `json:"team_abbreviation"`
	RawJSON          string `json:"-"`
}

// Games fetches NWSL games from ASA.
func (c Client) Games(ctx context.Context, filters GamesFilters) ([]Game, error) {
	const op = "asa games"

	endpoint, err := c.resourceURL("/nwsl/games", func(query url.Values) {
		addQuery(query, "game_id", filters.GameID)
		addQuery(query, "team_id", filters.TeamID)
		addQuery(query, "season_name", filters.SeasonName)
		addQuery(query, "stage_name", filters.StageName)
		addQuery(query, "status", filters.Status)
		addQuery(query, "start_date", filters.StartDate)
		addQuery(query, "end_date", filters.EndDate)
	})
	if err != nil {
		return nil, fmt.Errorf("%s: build request URL: %w", op, err)
	}

	return fetchArray(ctx, c, endpoint, op, decodeGames)
}

// Teams fetches NWSL teams from ASA.
func (c Client) Teams(ctx context.Context, filters TeamsFilters) ([]Team, error) {
	const op = "asa teams"

	endpoint, err := c.resourceURL("/nwsl/teams", func(query url.Values) {
		addQuery(query, "team_id", filters.TeamID)
	})
	if err != nil {
		return nil, fmt.Errorf("%s: build request URL: %w", op, err)
	}

	return fetchArray(ctx, c, endpoint, op, decodeTeams)
}

// GameXGoals fetches ASA's team-model game expected-goals observations.
func (c Client) GameXGoals(ctx context.Context, filters XGoalsFilters) ([]GameXGoals, error) {
	const op = "asa game xgoals"
	endpoint, err := c.resourceURL("/nwsl/games/xgoals", func(query url.Values) {
		addQuery(query, "game_id", filters.GameID)
		addQuery(query, "season_name", filters.SeasonName)
		addQuery(query, "stage_name", filters.StageName)
	})
	if err != nil {
		return nil, fmt.Errorf("%s: build request URL: %w", op, err)
	}
	return fetchArray(ctx, c, endpoint, op, decodeXGoals)
}

// GamePenaltyXGoals fetches ASA's per-game penalty-pattern team xG. It never
// sends game_id: the real endpoint answers HTTP 500 for it.
func (c Client) GamePenaltyXGoals(ctx context.Context, filters PenaltyXGoalsFilters) ([]TeamGamePenaltyXGoals, error) {
	const op = "asa game penalty xgoals"
	if filters.SeasonName != "" && (filters.StartDate != "" || filters.EndDate != "") {
		return nil, fmt.Errorf("%s: season_name and start_date/end_date are mutually exclusive", op)
	}
	endpoint, err := c.resourceURL("/nwsl/teams/xgoals", func(query url.Values) {
		query.Set("split_by_games", "true")
		query.Set("shot_pattern", "Penalty")
		addQuery(query, "season_name", filters.SeasonName)
		addQuery(query, "stage_name", filters.StageName)
		addQuery(query, "start_date", filters.StartDate)
		addQuery(query, "end_date", filters.EndDate)
	})
	if err != nil {
		return nil, fmt.Errorf("%s: build request URL: %w", op, err)
	}
	return fetchArray(ctx, c, endpoint, op, decodePenaltyXGoals)
}

func fetchArray[T any](ctx context.Context, c Client, endpoint, op string, decode func(io.Reader) ([]T, error)) ([]T, error) {
	request, err := retryablehttp.NewRequestWithContext(ctx, http.MethodGet, endpoint, nil)
	if err != nil {
		return nil, fmt.Errorf("%s: build request: %w", op, err)
	}

	response, err := c.retryClient().Do(request)
	if err != nil {
		if response != nil && response.Body != nil {
			_ = response.Body.Close()
		}
		return nil, fmt.Errorf("%s: send request: %w", op, err)
	}
	defer func() { _ = response.Body.Close() }()

	if response.StatusCode < http.StatusOK || response.StatusCode >= http.StatusMultipleChoices {
		return nil, fmt.Errorf("%s: unexpected HTTP status %d: %s", op, response.StatusCode, limitedBody(response.Body))
	}

	values, err := decode(response.Body)
	if err != nil {
		return nil, fmt.Errorf("%s: decode response: %w", op, err)
	}
	return values, nil
}

func (c Client) retryDelays() []time.Duration {
	if c.RetryDelays != nil {
		return c.RetryDelays
	}
	return defaultRetryDelays
}

func (c Client) retryClient() *retryablehttp.Client {
	delays := c.retryDelays()
	client := retryablehttp.NewClient()
	// The instrumented stdlib client sits inside retryablehttp so each physical
	// attempt remains a separate downstream HTTP span.
	client.HTTPClient = c.httpClient()
	client.Logger = nil
	client.RetryMax = len(delays)
	client.CheckRetry = asaRetryPolicy
	client.Backoff = configuredBackoff(delays)
	client.ErrorHandler = retryablehttp.PassthroughErrorHandler
	return client
}

func asaRetryPolicy(ctx context.Context, response *http.Response, err error) (bool, error) {
	if ctx.Err() != nil {
		return false, ctx.Err()
	}
	if response != nil && (response.StatusCode == http.StatusRequestTimeout || response.StatusCode == http.StatusTooEarly) {
		return true, nil
	}
	return retryablehttp.DefaultRetryPolicy(ctx, response, err)
}

func configuredBackoff(delays []time.Duration) retryablehttp.Backoff {
	return func(_, _ time.Duration, attempt int, response *http.Response) time.Duration {
		if len(delays) == 0 {
			return 0
		}
		if attempt >= len(delays) {
			attempt = len(delays) - 1
		}
		delay := delays[attempt]
		// Keep the configured floor, but honor a longer Retry-After on the
		// rate-limit and service-unavailable responses supported by the library.
		if retryAfter := retryablehttp.DefaultBackoff(delay, delay, 0, response); retryAfter > delay {
			return retryAfter
		}
		return delay
	}
}

func decodeGames(body io.Reader) ([]Game, error) {
	return decodeArray(body, maxGamesResponseBytes, maxGameRows, func(value *Game, raw string) {
		value.RawJSON = raw
	})
}

func decodeTeams(body io.Reader) ([]Team, error) {
	return decodeArray(body, maxTeamsResponseBytes, maxTeamRows, func(value *Team, raw string) {
		value.RawJSON = raw
	})
}

func decodeXGoals(body io.Reader) ([]GameXGoals, error) {
	return decodeArray(body, maxXGoalsResponseBytes, maxXGoalRows, func(value *GameXGoals, raw string) {
		value.RawJSON = raw
	})
}

func decodePenaltyXGoals(body io.Reader) ([]TeamGamePenaltyXGoals, error) {
	return decodeArray(body, maxPenaltyXGoalsResponseBytes, maxPenaltyXGoalRows, func(value *TeamGamePenaltyXGoals, raw string) {
		value.RawJSON = raw
	})
}

// decodeArray decodes one JSON array, retaining each source object for cache
// provenance. It streams elements so the row cap is enforced before a large
// array can be materialized in memory.
func decodeArray[T any](body io.Reader, maxBytes int64, maxRows int, setRaw func(*T, string)) ([]T, error) {
	decoder := json.NewDecoder(&responseBodyLimitReader{reader: body, remaining: maxBytes})

	token, err := decoder.Token()
	if err != nil {
		return nil, err
	}
	if delimiter, ok := token.(json.Delim); !ok || delimiter != '[' {
		return nil, fmt.Errorf("expected top-level JSON array")
	}

	values := make([]T, 0)
	for decoder.More() {
		if len(values) == maxRows {
			return nil, fmt.Errorf("response has more than %d rows", maxRows)
		}
		var raw json.RawMessage
		if err := decoder.Decode(&raw); err != nil {
			return nil, err
		}

		var value T
		if err := json.Unmarshal(raw, &value); err != nil {
			return nil, err
		}
		setRaw(&value, string(raw))
		values = append(values, value)
	}

	token, err = decoder.Token()
	if err != nil {
		return nil, err
	}
	if delimiter, ok := token.(json.Delim); !ok || delimiter != ']' {
		return nil, fmt.Errorf("expected end of JSON array")
	}

	var trailing any
	if err := decoder.Decode(&trailing); err != io.EOF {
		if err == nil {
			return nil, fmt.Errorf("unexpected trailing JSON value")
		}
		return nil, fmt.Errorf("invalid trailing response data: %w", err)
	}

	return values, nil
}

// responseBodyLimitReader reports a distinct error only after proving that
// more than the configured number of bytes are present. This keeps bodies
// exactly at the limit valid while rejecting oversized responses.
type responseBodyLimitReader struct {
	reader    io.Reader
	remaining int64
}

func (r *responseBodyLimitReader) Read(p []byte) (int, error) {
	if r.remaining > 0 {
		if int64(len(p)) > r.remaining {
			p = p[:r.remaining]
		}
		n, err := r.reader.Read(p)
		r.remaining -= int64(n)
		return n, err
	}

	var probe [1]byte
	n, err := r.reader.Read(probe[:])
	if n > 0 {
		return 0, errResponseBodyTooLarge
	}
	return 0, err
}

func (c Client) resourceURL(path string, add func(url.Values)) (string, error) {
	baseURL := c.BaseURL
	if baseURL == "" {
		baseURL = DefaultBaseURL
	}

	parsed, err := url.Parse(strings.TrimRight(baseURL, "/") + path)
	if err != nil {
		return "", err
	}

	query := parsed.Query()
	add(query)
	parsed.RawQuery = query.Encode()

	return parsed.String(), nil
}

func addQuery(query url.Values, name, value string) {
	if value != "" {
		query.Set(name, value)
	}
}

func (c Client) httpClient() *http.Client {
	base := c.HTTPClient
	if base == nil {
		base = http.DefaultClient
	}
	// Keep HTTP tracing at the ASA boundary so scheduled and command-line
	// syncs both expose the same downstream calls. Copying preserves caller
	// settings such as timeout and test-server TLS configuration.
	client := *base
	client.CheckRedirect = redirect.SameHost
	transport := base.Transport
	if transport == nil {
		transport = http.DefaultTransport
	}
	client.Transport = otelhttp.NewTransport(transport,
		otelhttp.WithSpanNameFormatter(func(_ string, request *http.Request) string {
			return "HTTP " + request.Method + " " + request.URL.EscapedPath()
		}),
	)
	return &client
}

func limitedBody(body io.Reader) string {
	limited, err := io.ReadAll(io.LimitReader(body, maxErrorBodyBytes))
	if err != nil {
		return "read error body: " + err.Error()
	}
	text := strings.TrimSpace(string(limited))
	if text == "" {
		return "<empty body>"
	}
	return text
}
