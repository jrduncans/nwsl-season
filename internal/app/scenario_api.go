package app

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"slices"
	"strings"
	"time"

	"github.com/jrduncans/nwsl-season/internal/redirect"
	"github.com/jrduncans/nwsl-season/internal/telemetry"
	"github.com/jrduncans/nwsl-season/internal/telemetry/nwslconv"
	"go.opentelemetry.io/otel/attribute"
	"go.opentelemetry.io/otel/trace"
)

// The scenario endpoint calculates what-if scenarios: Forecast Lab's fixed
// results and comparisons, and clinching team pages with assumed results. Pages
// themselves come from a fixed list of paths and never read their query, so
// no link a crawler can follow starts a calculation; scenario state travels
// after # and the page's script asks this endpoint for it.
//
// An endpoint URL is scenarioAPIPrefix followed by the page's own path, with
// the scenario in the query: /api/seasons/2026/regular-season/forecast?c=…&p=….
// The handler serves that page's handler with the prefix removed, so the
// returned HTML links relative to the page that inserts it. It answers with
// only the page's scenario root (data-scenario-root), which the script swaps
// in. The query must use the one canonical spelling the page's script
// writes, so the edge and the server's result cache reuse answers.
const scenarioAPIPrefix = "/api"

// scenarioCalculationConcurrency bounds the scenario calculations, new
// forecast simulations, that endpoint requests may run at once. Cached
// results need no slot. A request that finds both slots busy is refused with
// 503, and the page keeps its baseline and says it's busy.
const scenarioCalculationConcurrency = 2

// turnstileVerifyURL is Cloudflare Turnstile's Siteverify endpoint.
const turnstileVerifyURL = "https://challenges.cloudflare.com/turnstile/v0/siteverify"

// turnstileTokenHeader carries the page's Turnstile token on endpoint
// requests when Options.Turnstile is set.
const turnstileTokenHeader = "X-Turnstile-Token" // #nosec G101 -- a header name, not a credential.

// TurnstileOptions turns on Cloudflare Turnstile for the scenario endpoint.
// Visitors' pages then run a Managed, interaction-only Turnstile check from
// their first use of the scenario controls, and send a new token with each
// uncached scenario request. Each token is verified once with Siteverify
// (tokens are single use and last 5 minutes).
type TurnstileOptions struct {
	SiteKey string
	Secret  string
	// VerifyURL overrides Cloudflare's Siteverify endpoint, for tests.
	VerifyURL string
}

// turnstileVerifyTimeout bounds one Siteverify call. A call that runs longer
// fails open.
const turnstileVerifyTimeout = 5 * time.Second

type scenarioAPIContextKey struct{}

// scenarioAPIRequest reports whether r is an endpoint request, which reads
// its scenario from the query and renders only the scenario root.
func scenarioAPIRequest(r *http.Request) bool {
	value, _ := r.Context().Value(scenarioAPIContextKey{}).(bool)
	return value
}

// scenarioQuery is the scenario state a handler reads: the query for an
// endpoint request, and none for a page, whose scenario is after #.
func scenarioQuery(r *http.Request) url.Values {
	if scenarioAPIRequest(r) {
		return r.URL.Query()
	}
	return url.Values{}
}

type scenarioGateContextKey struct{}

// withScenarioGate makes forecast calculations started under ctx take a slot
// from gate first, or fail with errForecastOverloaded when none is free.
func withScenarioGate(ctx context.Context, gate chan struct{}) context.Context {
	return context.WithValue(ctx, scenarioGateContextKey{}, gate)
}

func scenarioGate(ctx context.Context) chan struct{} {
	gate, _ := ctx.Value(scenarioGateContextKey{}).(chan struct{})
	return gate
}

// scenarioAPI wraps a page handler as its endpoint.
func (a *application) scenarioAPI(page http.HandlerFunc) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("X-Robots-Tag", "noindex")
		// Fetches from the site's own pages say so; anything else, such as
		// a crawler or a link opened directly, is refused. Cloudflare
		// refuses them at the edge too.
		if r.Header.Get("Sec-Fetch-Site") != "same-origin" {
			http.Error(w, "Scenario requests must come from this site's pages.", http.StatusForbidden)
			return
		}
		// The free checks go before Siteverify, which can take seconds.
		if r.URL.RawQuery == "" {
			// The page itself shows the scenario without assumptions.
			http.Error(w, "A scenario request needs a scenario.", http.StatusBadRequest)
			return
		}
		// Every canonical query is url.Values.Encode output, so it encodes
		// back to itself. The page handler checks the exact canonical form
		// (requireCanonicalScenario) once it has parsed the scenario.
		if query, err := url.ParseQuery(r.URL.RawQuery); err != nil || query.Encode() != r.URL.RawQuery {
			http.Error(w, "Scenario request is not in canonical form.", http.StatusBadRequest)
			return
		}
		if a.options.Turnstile != nil && !a.verifyTurnstile(r) {
			http.Error(w, "Scenario verification failed; reload the page and try again.", http.StatusForbidden)
			return
		}
		request := r.Clone(withScenarioGate(context.WithValue(r.Context(), scenarioAPIContextKey{}, true), a.scenarioCalculations))
		request.URL.Path = strings.TrimPrefix(r.URL.Path, scenarioAPIPrefix)
		request.URL.RawPath = ""
		request.RequestURI = request.URL.RequestURI()
		page(w, request)
	}
}

// requireCanonicalScenario refuses an endpoint request whose query isn't
// exactly canonical, the spelling the page's script writes, so each scenario
// has one cacheable URL. It reports whether the handler may go on.
func requireCanonicalScenario(w http.ResponseWriter, r *http.Request, canonical url.Values) bool {
	if !scenarioAPIRequest(r) || r.URL.RawQuery == canonical.Encode() {
		return true
	}
	http.Error(w, "Scenario request is not in canonical form.", http.StatusBadRequest)
	return false
}

// scenarioBadRequest answers an invalid endpoint scenario with its reason as
// plain text, which the page shows beside its baseline.
func scenarioBadRequest(w http.ResponseWriter, err error) {
	http.Error(w, err.Error(), http.StatusBadRequest)
}

// staleScenarioMessage explains a scenario that names a match that has since
// been played, removed or changed.
const staleScenarioMessage = "This scenario is out of date: a result it assumes no longer matches the remaining matches. Clear the assumptions to start again from the latest data."

// verifyTurnstile checks r's Turnstile token with Siteverify and reports
// whether the request may go on. A missing or rejected token may not, and
// neither may an answer below 500 that isn't a verdict (a rate-limit or block
// page, an empty body): only Siteverify's own failure is an outage. When
// Siteverify itself fails (a network error, a timeout, a 5xx or its own
// internal error) the request goes on: the calculation cap and the edge rate
// limit still protect the server, and visitors aren't locked out of
// scenarios by Cloudflare's outage. The request span records the outcome.
func (a *application) verifyTurnstile(r *http.Request) bool {
	requestSpan := trace.SpanFromContext(r.Context())
	token := r.Header.Get(turnstileTokenHeader)
	if token == "" || len(token) > 2048 {
		requestSpan.SetAttributes(nwslconv.ScenarioTurnstileOutcome(nwslconv.ScenarioTurnstileOutcomeMissing))
		return false
	}
	ctx, span := telemetry.Tracer().Start(r.Context(), nwslconv.SpanScenarioTurnstileVerify, trace.WithSpanKind(trace.SpanKindInternal))
	defer span.End()
	result, err := a.siteverify(ctx, token)
	outcome := nwslconv.ScenarioTurnstileOutcomeSuccess
	switch {
	case errors.Is(err, errSiteverifyUnreadable):
		outcome = nwslconv.ScenarioTurnstileOutcomeRejected
		_ = telemetry.RecordWarningWithType(ctx, span, err, nwslconv.ErrorCodeScenarioTurnstileVerify, telemetry.ErrorTypeUpstreamFailure)
	case err != nil:
		outcome = nwslconv.ScenarioTurnstileOutcomeSiteverifyError
		errorType := telemetry.ErrorTypeUpstreamFailure
		if errors.Is(err, context.DeadlineExceeded) {
			errorType = telemetry.ErrorTypeTimeout
		}
		_ = telemetry.RecordWarningWithType(ctx, span, err, nwslconv.ErrorCodeScenarioTurnstileVerify, errorType)
	case !result.Success:
		outcome = nwslconv.ScenarioTurnstileOutcomeRejected
	}
	attributes := []attribute.KeyValue{nwslconv.ScenarioTurnstileOutcome(outcome)}
	if len(result.ErrorCodes) > 0 {
		attributes = append(attributes, nwslconv.ScenarioTurnstileErrorCodes(result.ErrorCodes))
	}
	span.SetAttributes(attributes...)
	requestSpan.SetAttributes(attributes...)
	return outcome != nwslconv.ScenarioTurnstileOutcomeRejected
}

// errSiteverifyUnreadable marks a Siteverify answer below 500 whose body
// isn't a verdict. Cloudflare answered, so it isn't an outage, and the token
// counts as rejected.
// siteverifyClient follows redirects only to Siteverify's own host: the form
// it sends carries the Turnstile secret.
var siteverifyClient = redirect.Client(nil)

var errSiteverifyUnreadable = errors.New("siteverify answer is not a verdict")

// siteverifyResult is the part of Siteverify's answer the endpoint reads.
type siteverifyResult struct {
	Success    bool     `json:"success"`
	ErrorCodes []string `json:"error-codes"`
}

// siteverify asks Cloudflare whether token is valid. An error means
// Siteverify couldn't answer, not that the token is bad, except
// errSiteverifyUnreadable; the result still carries any error codes
// Siteverify returned.
func (a *application) siteverify(ctx context.Context, token string) (siteverifyResult, error) {
	verifyURL := a.options.Turnstile.VerifyURL
	if verifyURL == "" {
		verifyURL = turnstileVerifyURL
	}
	form := url.Values{"secret": {a.options.Turnstile.Secret}, "response": {token}}
	ctx, cancel := context.WithTimeout(ctx, turnstileVerifyTimeout)
	defer cancel()
	request, err := http.NewRequestWithContext(ctx, http.MethodPost, verifyURL, strings.NewReader(form.Encode()))
	if err != nil {
		return siteverifyResult{}, err
	}
	request.Header.Set("Content-Type", "application/x-www-form-urlencoded")
	response, err := siteverifyClient.Do(request) // #nosec G107 -- fixed Cloudflare endpoint, or a test server.
	if err != nil {
		return siteverifyResult{}, fmt.Errorf("siteverify request: %w", err)
	}
	defer func() { _ = response.Body.Close() }()
	if response.StatusCode >= http.StatusInternalServerError {
		return siteverifyResult{}, fmt.Errorf("siteverify answered %s", response.Status)
	}
	var result siteverifyResult
	if err := json.NewDecoder(io.LimitReader(response.Body, 64<<10)).Decode(&result); err != nil {
		return siteverifyResult{}, fmt.Errorf("decode siteverify answer (%s): %w: %w", response.Status, errSiteverifyUnreadable, err)
	}
	if !result.Success && slices.Contains(result.ErrorCodes, "internal-error") {
		return result, errors.New("siteverify reported an internal error")
	}
	return result, nil
}

// scenarioAPIPath is the endpoint for the page at pagePath, relative to the
// page at fromPath.
func scenarioAPIPath(fromPath, pagePath string) string {
	return relativeURL(fromPath, scenarioAPIPrefix+pagePath)
}

// scenarioRoot is what a scenario page's root element needs: the endpoint
// for its base page, that page's path for navigating back to it, and the
// Turnstile site key when the endpoint requires a token.
type scenarioRoot struct {
	// API is the endpoint for Base, relative to the page.
	API string
	// Base is the page scenarios apply to, relative to the page. Any
	// other page navigates there before applying assumptions.
	Base string
	// State is the current scenario's canonical query, empty for none.
	State        string
	TurnstileKey string
	// Browser is set when the page's script can calculate scenarios itself.
	Browser *scenarioBrowser
}

func (a *application) scenarioRoot(r *http.Request, basePath string, state url.Values) scenarioRoot {
	root := scenarioRoot{API: scenarioAPIPath(r.URL.Path, basePath), Base: relativeURL(r.URL.Path, basePath)}
	if len(state) > 0 {
		root.State = state.Encode()
	}
	if a.options.Turnstile != nil {
		root.TurnstileKey = a.options.Turnstile.SiteKey
	}
	return root
}
