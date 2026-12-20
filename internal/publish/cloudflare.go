package publish

import (
	"bytes"
	"cmp"
	"context"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"mime/multipart"
	"net/http"
	"net/textproto"
	"net/url"
	"strings"
	"time"

	"github.com/hashicorp/go-retryablehttp"

	"github.com/jrduncans/nwsl-season/internal/edgecache"
	"github.com/jrduncans/nwsl-season/internal/redirect"
)

// compatibilityDate fixes the Workers behavior that versions get. Newer
// behavior starts only when this is changed and a version is published.
const compatibilityDate = "2026-12-01"

const maxResponseBytes = 16 << 20

// Cloudflare publishes to one Worker, which must exist. It adds versions and
// sends traffic to them, and leaves the Worker's name, addresses and settings
// to whatever manages those.
type Cloudflare struct {
	AccountID string
	// Token is an API token that may edit the Worker.
	Token  string
	Worker string
	// BaseURL overrides Cloudflare's API root. Tests point it at a fake.
	BaseURL string
	// HTTPClient sends the requests. Nil allows each five minutes.
	HTTPClient *http.Client
	// RetryDelay is the first wait before a failed request is sent again. Zero
	// means one second.
	RetryDelay time.Duration
}

// Published is what Publish did.
type Published struct {
	VersionID string
	// Uploaded counts the files Cloudflare didn't already have.
	Uploaded int
}

// Publish uploads the files Cloudflare lacks, makes a version of the whole
// release, and then sends all traffic to it. The live site changes only in that
// last step, so a failure before it leaves the earlier version up.
func (c Cloudflare) Publish(ctx context.Context, release Release, message string) (Published, error) {
	if c.AccountID == "" || c.Token == "" || c.Worker == "" {
		return Published{}, errors.New("publishing needs a Cloudflare account ID, an API token and a Worker's name")
	}
	completion, uploaded, err := c.upload(ctx, release.Assets)
	if err != nil {
		return Published{}, err
	}
	version, err := c.createVersion(ctx, completion, release, message)
	if err != nil {
		return Published{}, err
	}
	if err := c.deploy(ctx, version, message); err != nil {
		return Published{}, fmt.Errorf("version %s isn't live: %w", version, err)
	}
	return Published{VersionID: version, Uploaded: uploaded}, nil
}

type manifestEntry struct {
	Hash string `json:"hash"`
	Size int    `json:"size"`
}

type uploadSession struct {
	// JWT allows the uploads. When Cloudflare needs none, or after the last, it
	// is the completion token that a version takes its files from.
	JWT string `json:"jwt"`
	// Buckets are the hashes of the files to upload, a request's worth each.
	Buckets [][]string `json:"buckets"`
}

// upload sends the files that Cloudflare lacks, and returns the completion token
// and how many it sent.
func (c Cloudflare) upload(ctx context.Context, assets map[string]Asset) (string, int, error) {
	manifest := make(map[string]manifestEntry, len(assets))
	byHash := make(map[string]Asset, len(assets))
	for path, asset := range assets {
		manifest[path] = manifestEntry{Hash: asset.Hash, Size: len(asset.Body)}
		byHash[asset.Hash] = asset
	}
	body, err := json.Marshal(map[string]any{"manifest": manifest})
	if err != nil {
		return "", 0, err
	}
	var session uploadSession
	if err := c.post(ctx, c.workerPath("/assets-upload-session"), c.Token, "application/json", body, &session); err != nil {
		return "", 0, fmt.Errorf("list the site's files: %w", err)
	}
	if len(session.Buckets) == 0 {
		if session.JWT == "" {
			return "", 0, errors.New("list the site's files: Cloudflare returned no token")
		}
		return session.JWT, 0, nil
	}

	uploaded := 0
	completion := ""
	for _, bucket := range session.Buckets {
		body, contentType, err := uploadBody(bucket, byHash)
		if err != nil {
			return "", 0, err
		}
		var result uploadSession
		if err := c.post(ctx, c.accountPath("/workers/assets/upload?base64=true"), session.JWT, contentType, body, &result); err != nil {
			return "", 0, fmt.Errorf("upload files: %w", err)
		}
		uploaded += len(bucket)
		// Only the last upload's response has the token.
		completion = cmp.Or(result.JWT, completion)
	}
	if completion == "" {
		return "", 0, errors.New("upload files: Cloudflare didn't confirm that it has them all")
	}
	return completion, uploaded, nil
}

func uploadBody(hashes []string, assets map[string]Asset) ([]byte, string, error) {
	var body bytes.Buffer
	form := multipart.NewWriter(&body)
	for _, hash := range hashes {
		asset, ok := assets[hash]
		if !ok {
			return nil, "", fmt.Errorf("upload files: Cloudflare asked for %q, which isn't in the site", hash)
		}
		part, err := createPart(form, hash, hash, asset.ContentType)
		if err != nil {
			return nil, "", err
		}
		if _, err := io.WriteString(part, base64.StdEncoding.EncodeToString(asset.Body)); err != nil {
			return nil, "", err
		}
	}
	if err := form.Close(); err != nil {
		return nil, "", err
	}
	return body.Bytes(), form.FormDataContentType(), nil
}

func createPart(form *multipart.Writer, name, filename, contentType string) (io.Writer, error) {
	disposition := fmt.Sprintf(`form-data; name="%s"`, name)
	if filename != "" {
		disposition += fmt.Sprintf(`; filename="%s"`, filename)
	}
	return form.CreatePart(textproto.MIMEHeader{"Content-Disposition": {disposition}, "Content-Type": {contentType}})
}

// createVersion makes a version with the uploaded files and no code.
func (c Cloudflare) createVersion(ctx context.Context, completion string, release Release, message string) (string, error) {
	metadata, err := json.Marshal(map[string]any{
		"assets": map[string]any{
			"jwt": completion,
			"config": map[string]string{
				"html_handling":      "drop-trailing-slash",
				"not_found_handling": "404-page",
				"_headers":           release.Headers,
				"_redirects":         release.Redirects,
			},
		},
		"compatibility_date": compatibilityDate,
		"annotations":        map[string]string{"workers/message": message},
	})
	if err != nil {
		return "", err
	}
	var body bytes.Buffer
	form := multipart.NewWriter(&body)
	part, err := createPart(form, "metadata", "", "application/json")
	if err != nil {
		return "", err
	}
	if _, err := part.Write(metadata); err != nil {
		return "", err
	}
	if err := form.Close(); err != nil {
		return "", err
	}
	var version struct {
		ID string `json:"id"`
	}
	if err := c.post(ctx, c.workerPath("/versions"), c.Token, form.FormDataContentType(), body.Bytes(), &version); err != nil {
		return "", fmt.Errorf("create a version: %w", err)
	}
	if version.ID == "" {
		return "", errors.New("create a version: Cloudflare returned no version ID")
	}
	return version.ID, nil
}

func (c Cloudflare) deploy(ctx context.Context, version, message string) error {
	body, err := json.Marshal(map[string]any{
		"strategy":    "percentage",
		"versions":    []map[string]any{{"version_id": version, "percentage": 100}},
		"annotations": map[string]string{"workers/message": message},
	})
	if err != nil {
		return err
	}
	return c.post(ctx, c.workerPath("/deployments"), c.Token, "application/json", body, nil)
}

func (c Cloudflare) accountPath(path string) string {
	return "/accounts/" + url.PathEscape(c.AccountID) + path
}

func (c Cloudflare) workerPath(path string) string {
	return c.accountPath("/workers/scripts/" + url.PathEscape(c.Worker) + path)
}

// post sends one API request and decodes its result. It sends it again after a
// network failure, a rate limit or a server error. A repeated upload or
// deployment changes nothing, and a repeated version is one that gets no
// traffic.
func (c Cloudflare) post(ctx context.Context, path, token, contentType string, body []byte, result any) error {
	address := strings.TrimSuffix(cmp.Or(c.BaseURL, edgecache.DefaultAPIBaseURL), "/") + path
	request, err := retryablehttp.NewRequestWithContext(ctx, http.MethodPost, address, body)
	if err != nil {
		return err
	}
	request.Header.Set("Authorization", "Bearer "+token)
	request.Header.Set("Content-Type", contentType)
	response, err := c.client().Do(request)
	if err != nil {
		return err
	}
	defer func() { _ = response.Body.Close() }()
	responseBody, err := io.ReadAll(io.LimitReader(response.Body, maxResponseBytes))
	if err != nil {
		return fmt.Errorf("read the response (HTTP %d): %w", response.StatusCode, err)
	}
	var envelope struct {
		Success bool            `json:"success"`
		Result  json.RawMessage `json:"result"`
		Errors  []struct {
			Code    int    `json:"code"`
			Message string `json:"message"`
		} `json:"errors"`
	}
	decodeErr := json.Unmarshal(responseBody, &envelope)
	if response.StatusCode/100 != 2 || decodeErr != nil || !envelope.Success {
		var messages []string
		for _, apiError := range envelope.Errors {
			messages = append(messages, fmt.Sprintf("%d: %s", apiError.Code, apiError.Message))
		}
		// A response that isn't the API's own could repeat a token; name only
		// its status.
		return fmt.Errorf("cloudflare answered HTTP %d: %s", response.StatusCode, cmp.Or(strings.Join(messages, "; "), "no reason given"))
	}
	if result == nil || len(envelope.Result) == 0 {
		return nil
	}
	if err := json.Unmarshal(envelope.Result, result); err != nil {
		return fmt.Errorf("read the result: %w", err)
	}
	return nil
}

func (c Cloudflare) client() *retryablehttp.Client {
	client := retryablehttp.NewClient()
	base := c.HTTPClient
	if base == nil {
		base = &http.Client{Timeout: 5 * time.Minute}
	}
	// Requests carry a token, which must not follow a redirect elsewhere.
	client.HTTPClient = redirect.Client(base)
	client.Logger = nil
	client.RetryMax = 4
	client.RetryWaitMin = cmp.Or(c.RetryDelay, time.Second)
	client.RetryWaitMax = 30 * client.RetryWaitMin
	client.ErrorHandler = retryablehttp.PassthroughErrorHandler
	return client
}
