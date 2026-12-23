//go:build e2e

package e2e

import (
	"bufio"
	"fmt"
	"os"
	"os/exec"
	"strings"
	"testing"
	"time"

	"go.opentelemetry.io/otel/attribute"
)

// staticPreview is the program that serves the static site for these tests
// (publisher/examples/preview_tests). `mise run e2e-preview` builds it.
const staticPreview = "../publisher/target/debug/examples/preview_tests"

// e2eToday is the time that the static site's seasons in progress and just over are
// made for: now, unless NWSL_E2E_TODAY has another time, such as 2027-01-15T12:00:00Z.
// Browsers then have that time too (see newPageWith).
func e2eToday() time.Time {
	value := os.Getenv(e2eTodayEnv)
	if value == "" {
		return time.Now().UTC()
	}
	today, err := time.Parse(time.RFC3339, value)
	if err != nil {
		panic(fmt.Sprintf("%s: %v", e2eTodayEnv, err))
	}
	return today.UTC()
}

const e2eTodayEnv = "NWSL_E2E_TODAY"

// startStaticSite serves the static site until the test ends, and returns its
// address. The arguments are the preview's own.
func startStaticSite(t *testing.T, arguments ...string) string {
	t.Helper()
	_, end := startSpan(t, "e2e.fixture.build", attribute.String("e2e.fixture", "static_site"))
	defer end()
	command := exec.Command(staticPreview, arguments...) //nolint:gosec // G204: the tests choose the arguments
	command.Stderr = os.Stderr
	stdout, err := command.StdoutPipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := command.Start(); err != nil {
		t.Fatalf("start the static site, which `mise run e2e-preview` builds: %v", err)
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
