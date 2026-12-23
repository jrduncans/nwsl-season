//go:build e2e

package e2e

import (
	"io"
	"net/http"
	"net/http/httptest"
	"sync"
)

// Only application fixture servers belong here. Allowing all loopback ports
// would also expose unrelated local services to the test browser.
var browserOrigins sync.Map

// newBrowserProxy checks every HTTP request, including redirect destinations.
// HTTPS tunnels and WebSocket upgrades are denied. Club logos are fulfilled
// by the existing Playwright stub before they reach the proxy.
// This limits browser traffic; it is not an OS-level network sandbox.
func newBrowserProxy() (*httptest.Server, func()) {
	transport := http.DefaultTransport.(*http.Transport).Clone()
	transport.Proxy = nil
	proxy := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		_, allowed := browserOrigins.Load(r.URL.Scheme + "://" + r.URL.Host)
		if !allowed || r.URL.Scheme != "http" || r.URL.User != nil || r.Method == http.MethodConnect || r.Header.Get("Upgrade") != "" {
			http.Error(w, "E2E browser destination is not a registered fixture", http.StatusForbidden)
			return
		}
		out := r.Clone(r.Context())
		out.RequestURI = ""
		response, err := transport.RoundTrip(out)
		if err != nil {
			http.Error(w, "E2E fixture request failed", http.StatusBadGateway)
			return
		}
		defer response.Body.Close()
		for key, values := range response.Header {
			for _, value := range values {
				w.Header().Add(key, value)
			}
		}
		w.WriteHeader(response.StatusCode)
		_, _ = io.Copy(w, response.Body)
	}))
	return proxy, func() {
		proxy.Close()
		transport.CloseIdleConnections()
	}
}
