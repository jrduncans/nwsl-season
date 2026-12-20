package sitefiles

import (
	"bytes"
	"io"
	"net/http"
)

// HandlerClient returns a client that answers every request from handler, in
// this process, whatever host it names.
func HandlerClient(handler http.Handler) *http.Client {
	return &http.Client{Transport: handlerTransport{handler}}
}

type handlerTransport struct{ handler http.Handler }

func (t handlerTransport) RoundTrip(request *http.Request) (*http.Response, error) {
	recorder := &responseRecorder{header: http.Header{}}
	incoming := request.Clone(request.Context())
	incoming.RequestURI = request.URL.RequestURI()
	incoming.Host = request.URL.Host
	t.handler.ServeHTTP(recorder, incoming)
	recorder.WriteHeader(http.StatusOK)
	return &http.Response{
		Status: http.StatusText(recorder.status), StatusCode: recorder.status,
		Proto: "HTTP/1.1", ProtoMajor: 1, ProtoMinor: 1,
		Header: recorder.sent, Body: io.NopCloser(&recorder.body), ContentLength: int64(recorder.body.Len()),
		Request: request,
	}, nil
}

type responseRecorder struct {
	header, sent http.Header
	status       int
	body         bytes.Buffer
}

func (r *responseRecorder) Header() http.Header { return r.header }

func (r *responseRecorder) WriteHeader(status int) {
	if r.status == 0 {
		r.status, r.sent = status, r.header.Clone()
	}
}

func (r *responseRecorder) Write(body []byte) (int, error) {
	if r.status == 0 {
		if r.header.Get("Content-Type") == "" {
			r.header.Set("Content-Type", http.DetectContentType(body))
		}
		r.WriteHeader(http.StatusOK)
	}
	return r.body.Write(body)
}
