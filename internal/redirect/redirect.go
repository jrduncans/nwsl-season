// Package redirect limits where the server's outbound HTTP clients follow
// redirects.
//
// Go's default client follows up to ten redirects to any host. For a 307 or
// 308 it sends the request body again, and it keeps custom headers, so an
// upstream that redirected elsewhere (by misconfiguration or compromise)
// would receive whatever the original request carried, such as the
// Turnstile secret in Siteverify's form body.
package redirect

import (
	"errors"
	"fmt"
	"net/http"
)

// maxRedirects matches net/http's default limit.
const maxRedirects = 10

// SameHost is an http.Client CheckRedirect that follows redirects only to the
// original request's host and port.
func SameHost(request *http.Request, via []*http.Request) error {
	if len(via) >= maxRedirects {
		return errors.New("stopped after 10 redirects")
	}
	if request.URL.Host != via[0].URL.Host {
		return fmt.Errorf("refused redirect from %s to another host, %s", via[0].URL.Host, request.URL.Host)
	}
	return nil
}

// Client returns a shallow copy of base, or of http.DefaultClient when base
// is nil, that follows redirects only to the same host.
func Client(base *http.Client) *http.Client {
	if base == nil {
		base = http.DefaultClient
	}
	client := *base
	client.CheckRedirect = SameHost
	return &client
}
