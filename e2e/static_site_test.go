//go:build e2e

package e2e

import (
	"bufio"
	"net/http"
	"os"
	"os/exec"
	"strings"
	"testing"
	"time"

	playwright "github.com/mxschmitt/playwright-go"
)

// staticPreviewEnv names the program that serves the static site's test season
// (site/examples/preview_tests.rs). `mise run test-site-e2e` builds it and sets
// this; without it these tests are skipped, so the rest need no Rust.
const staticPreviewEnv = "NWSL_E2E_STATIC_PREVIEW"

const staticStandings = "/seasons/2016/regular-season"

// startStaticSite serves the static site until the test ends, and returns its
// address.
func startStaticSite(t *testing.T) string {
	t.Helper()
	program := os.Getenv(staticPreviewEnv)
	if program == "" {
		t.Skip("run `mise run test-site-e2e`")
	}
	command := exec.Command(program) //nolint:gosec // G204: the developer names the program
	command.Stderr = os.Stderr
	stdout, err := command.StdoutPipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := command.Start(); err != nil {
		t.Fatalf("start the static site: %v", err)
	}
	t.Cleanup(func() {
		_ = command.Process.Kill()
		_ = command.Wait()
	})
	line, err := bufio.NewReader(stdout).ReadString('\n')
	_, address, found := strings.Cut(strings.TrimSpace(line), "Serving the site at ")
	if err != nil || !found {
		t.Fatalf("the static site didn't start: %q, %v", line, err)
	}
	browserOrigins.Store(address, struct{}{})
	t.Cleanup(func() { browserOrigins.Delete(address) })
	return address
}

// TestStaticSite covers what the static site does differently from the Go server:
// how it answers addresses, and what it leaves to the browser. `mise run
// site-check` compares the pages themselves, which use the same scripts.
func TestStaticSite(t *testing.T) {
	t.Parallel()
	site := startStaticSite(t)
	expect := playwright.NewPlaywrightAssertions()

	t.Run("redirects", func(t *testing.T) {
		t.Parallel()
		page := newPage(t, Desktop)
		for from, to := range map[string]string{
			"/": staticStandings,
			// Cloudflare drops a last slash, where Go answers 404.
			"/community/":                         "/community",
			staticStandings + "/model-evaluation": "/model-evaluation",
			// A wildcard rule. Browsers carry what follows the # along.
			staticStandings + "/clinching/portland-thorns#pick=1": staticStandings + "#pick=1",
		} {
			visit(t, page, site+from)
			if got := page.URL(); got != site+to {
				t.Errorf("%s led to %s, want %s", from, got, site+to)
			}
		}
	})

	t.Run("fetch time", func(t *testing.T) {
		t.Parallel()
		const zone = "Asia/Tokyo"
		location, err := time.LoadLocation(zone)
		if err != nil {
			t.Fatal(err)
		}
		page := newPageWith(t, pageOptions{Viewport: Desktop, Timezone: zone})
		visit(t, page, site+staticStandings)
		assertLastFetched(t, page, location)
	})

	// One file answers every unknown address, so its links can't depend on how
	// deep the address is. newPage fails the test if a style or script is missing.
	t.Run("unknown address", func(t *testing.T) {
		t.Parallel()
		unknown := site + "/seasons/2016/no/such/page"
		page := newPageWith(t, pageOptions{Viewport: Mobile, ExpectedErrorURL: func(url string) bool { return url == unknown }})
		response, err := page.Goto(unknown)
		if err != nil {
			t.Fatal(err)
		}
		if response.Status() != http.StatusNotFound {
			t.Errorf("status = %d", response.Status())
		}
		if err := expect.Locator(page.Locator("h1")).ToHaveText("Page not found"); err != nil {
			t.Error(err)
		}
		assertNoHorizontalOverflow(t, page)
		if err := page.Locator(".error-card a").Click(); err != nil {
			t.Fatal(err)
		}
		if err := expect.Page(page).ToHaveURL(site + staticStandings); err != nil {
			t.Error(err)
		}
	})
}
