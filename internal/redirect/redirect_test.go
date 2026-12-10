package redirect

import (
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

// A redirect to another host is refused before anything is sent there; one
// to the same host is followed.
func TestClientFollowsOnlySameHostRedirects(t *testing.T) {
	var elsewhereCalls int
	elsewhere := httptest.NewServer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) { elsewhereCalls++ }))
	defer elsewhere.Close()
	origin := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/away":
			http.Redirect(w, r, elsewhere.URL+"/steal", http.StatusTemporaryRedirect)
		case "/moved":
			http.Redirect(w, r, "/here", http.StatusPermanentRedirect)
		case "/here":
			body, _ := io.ReadAll(r.Body)
			_, _ = w.Write(body)
		}
	}))
	defer origin.Close()
	client := Client(nil)

	response, err := client.Post(origin.URL+"/moved", "text/plain", strings.NewReader("secret=x"))
	if err != nil {
		t.Fatal(err)
	}
	body, _ := io.ReadAll(response.Body)
	_ = response.Body.Close()
	if string(body) != "secret=x" {
		t.Errorf("same-host redirect body = %q", body)
	}

	response, err = client.Post(origin.URL+"/away", "text/plain", strings.NewReader("secret=x"))
	if err == nil {
		_ = response.Body.Close()
	}
	if err == nil || !strings.Contains(err.Error(), "another host") {
		t.Errorf("cross-host redirect error = %v", err)
	}
	if elsewhereCalls != 0 {
		t.Errorf("the other host got %d requests", elsewhereCalls)
	}
}

// Client leaves its base, http.DefaultClient included, unchanged.
func TestClientCopiesItsBase(t *testing.T) {
	base := &http.Client{}
	if Client(base) == base || base.CheckRedirect != nil || http.DefaultClient.CheckRedirect != nil {
		t.Error("Client changed its base")
	}
}
