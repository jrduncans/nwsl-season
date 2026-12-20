package publish

import (
	"context"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"io"
	"mime/multipart"
	"net/http"
	"net/http/httptest"
	"slices"
	"strings"
	"testing"
	"time"
)

// fakeCloudflare keeps what Cloudflare would. fail answers a request instead of
// it, when it returns a status.
type fakeCloudflare struct {
	t        *testing.T
	fail     func(step string) int
	stored   map[string]Asset
	wanted   map[string]int
	versions []map[string]any
	live     string
	steps    []string
}

func (f *fakeCloudflare) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	const worker = "/accounts/account/workers/scripts/site-test"
	step, token := "", "Bearer api-token"
	switch r.URL.Path {
	case worker + "/assets-upload-session":
		step = "session"
	case "/accounts/account/workers/assets/upload":
		step, token = "upload", "Bearer upload-token"
	case worker + "/versions":
		step = "version"
	case worker + "/deployments":
		step = "deploy"
	}
	f.steps = append(f.steps, step)
	if r.Method != http.MethodPost || r.Header.Get("Authorization") != token {
		f.t.Errorf("%s %s with %q", r.Method, r.URL, r.Header.Get("Authorization"))
	}
	if f.fail != nil {
		if status := f.fail(step); status != 0 {
			w.WriteHeader(status)
			_, _ = fmt.Fprint(w, `{"success":false,"errors":[{"code":10000,"message":"not today"}]}`)
			return
		}
	}
	result, status := map[string]any{}, http.StatusOK
	switch step {
	case "session":
		var request struct{ Manifest map[string]manifestEntry }
		f.decode(json.NewDecoder(r.Body).Decode(&request))
		f.wanted = map[string]int{}
		var buckets [][]string
		for _, entry := range request.Manifest {
			if _, ok := f.stored[entry.Hash]; !ok && f.wanted[entry.Hash] == 0 {
				f.wanted[entry.Hash] = entry.Size
				buckets = append(buckets, []string{entry.Hash})
			}
		}
		// The last bucket holds several files.
		if n := len(buckets); n > 3 {
			buckets = append(buckets[:n-3], slices.Concat(buckets[n-3:]...))
		}
		result["buckets"], result["jwt"] = buckets, "upload-token"
		if len(buckets) == 0 {
			result["jwt"] = "completion-token"
		}
	case "upload":
		if r.URL.Query().Get("base64") != "true" {
			f.t.Errorf("upload to %s", r.URL)
		}
		for hash, parts := range f.form(r).File {
			part, err := parts[0].Open()
			f.decode(err)
			body, err := io.ReadAll(base64.NewDecoder(base64.StdEncoding, part))
			f.decode(err)
			if len(body) != f.wanted[hash] {
				f.t.Errorf("%s is %d bytes, want %d", hash, len(body), f.wanted[hash])
			}
			delete(f.wanted, hash)
			f.stored[hash] = Asset{Hash: hash, ContentType: parts[0].Header.Get("Content-Type"), Body: body}
		}
		status = http.StatusAccepted
		if len(f.wanted) == 0 {
			status, result["jwt"] = http.StatusCreated, "completion-token"
		}
	case "version":
		var metadata map[string]any
		f.decode(json.Unmarshal([]byte(strings.Join(f.form(r).Value["metadata"], "")), &metadata))
		f.versions = append(f.versions, metadata)
		result["id"] = fmt.Sprintf("version-%d", len(f.versions))
	case "deploy":
		var request struct {
			Strategy string
			Versions []struct {
				ID         string `json:"version_id"`
				Percentage int
			}
		}
		f.decode(json.NewDecoder(r.Body).Decode(&request))
		if request.Strategy != "percentage" || len(request.Versions) != 1 || request.Versions[0].Percentage != 100 {
			f.t.Errorf("deployment = %+v", request)
			return
		}
		f.live = request.Versions[0].ID
	default:
		f.t.Errorf("request to %s", r.URL)
	}
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(map[string]any{"success": true, "errors": nil, "result": result})
}

func (f *fakeCloudflare) form(r *http.Request) *multipart.Form {
	reader, err := r.MultipartReader()
	if err != nil {
		f.t.Errorf("read the form: %v", err)
		return &multipart.Form{}
	}
	form, err := reader.ReadForm(1 << 20)
	if err != nil {
		f.t.Errorf("read the form: %v", err)
		return &multipart.Form{}
	}
	return form
}

func (f *fakeCloudflare) decode(err error) {
	if err != nil {
		f.t.Errorf("read the request: %v", err)
	}
}

func startFake(t *testing.T) (*fakeCloudflare, Cloudflare) {
	t.Helper()
	fake := &fakeCloudflare{t: t, stored: map[string]Asset{}}
	server := httptest.NewServer(fake)
	t.Cleanup(server.Close)
	return fake, Cloudflare{AccountID: "account", Token: "api-token", Worker: "site-test", BaseURL: server.URL, RetryDelay: time.Nanosecond}
}

func testRelease(t *testing.T, body string) Release {
	t.Helper()
	site := testSite()
	site["/explore"] = file(htmlType, shortLife, body)
	release, err := Prepare(site, "")
	if err != nil {
		t.Fatal(err)
	}
	return release
}

func TestPublish(t *testing.T) {
	fake, target := startFake(t)
	first := testRelease(t, "explore")
	got, err := target.Publish(context.Background(), first, "first")
	if err != nil {
		t.Fatal(err)
	}
	if got != (Published{VersionID: "version-1", Uploaded: len(first.Assets)}) || fake.live != "version-1" {
		t.Errorf("published %+v, %q is live", got, fake.live)
	}
	for path, asset := range first.Assets {
		if stored := fake.stored[asset.Hash]; stored.ContentType != asset.ContentType || string(stored.Body) != string(asset.Body) {
			t.Errorf("%s was stored as %+v", path, stored)
		}
	}
	version := fake.versions[0]
	assets, _ := version["assets"].(map[string]any)
	if assets["jwt"] != "completion-token" {
		t.Errorf("version = %v", version)
	}
	want := map[string]any{
		"html_handling": "drop-trailing-slash", "not_found_handling": "404-page",
		"_headers": first.Headers, "_redirects": first.Redirects,
	}
	if fmt.Sprint(assets["config"]) != fmt.Sprint(want) {
		t.Errorf("config = %v\nwant %v", assets["config"], want)
	}

	// One changed page is one upload, and an unchanged site none.
	for i, uploaded := range []int{1, 0} {
		got, err := target.Publish(context.Background(), testRelease(t, "explore, after a result"), "next")
		if err != nil {
			t.Fatal(err)
		}
		if version := fmt.Sprintf("version-%d", i+2); got != (Published{VersionID: version, Uploaded: uploaded}) || fake.live != version {
			t.Errorf("published %+v, %q is live", got, fake.live)
		}
	}
}

// A failure at any step leaves the live version alone.
func TestPublishFailureKeepsTheLiveVersion(t *testing.T) {
	for _, failing := range []string{"session", "upload", "version", "deploy"} {
		t.Run(failing, func(t *testing.T) {
			fake, target := startFake(t)
			fake.live = "earlier"
			fake.fail = func(step string) int {
				if step == failing {
					return http.StatusForbidden
				}
				return 0
			}
			_, err := target.Publish(context.Background(), testRelease(t, "explore"), "")
			if err == nil || !strings.Contains(err.Error(), "HTTP 403: 10000: not today") {
				t.Errorf("error = %v", err)
			}
			if err != nil && strings.Contains(err.Error(), "token") {
				t.Errorf("the error may hold a token: %v", err)
			}
			if fake.live != "earlier" {
				t.Errorf("%s went live", fake.live)
			}
			if last := fake.steps[len(fake.steps)-1]; last != failing {
				t.Errorf("went on to %s", last)
			}
		})
	}
}

func TestPublishRetriesServerErrors(t *testing.T) {
	fake, target := startFake(t)
	failures := map[string]int{"session": 1, "upload": 2, "version": 1, "deploy": 1}
	fake.fail = func(step string) int {
		if failures[step] > 0 {
			failures[step]--
			return http.StatusServiceUnavailable
		}
		return 0
	}
	if _, err := target.Publish(context.Background(), testRelease(t, "explore"), ""); err != nil {
		t.Fatal(err)
	}
	if fake.live != "version-1" {
		t.Errorf("%q is live", fake.live)
	}
}

func TestPublishNeedsATarget(t *testing.T) {
	for _, target := range []Cloudflare{{}, {AccountID: "a", Token: "t"}, {AccountID: "a", Worker: "w"}, {Token: "t", Worker: "w"}} {
		if _, err := target.Publish(context.Background(), Release{}, ""); err == nil {
			t.Error("published without a target")
		}
	}
}
