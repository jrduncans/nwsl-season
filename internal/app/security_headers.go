package app

import (
	"net/http"
	"strings"
)

// turnstileOrigin serves Cloudflare Turnstile's script and challenge frame.
const turnstileOrigin = "https://challenges.cloudflare.com"

// contentSecurityPolicy is defense in depth behind html/template's contextual
// escaping. If a future template or script change lets untrusted text become
// markup, the browser still refuses to run inline or third-party script, load
// unexpected resources, submit forms elsewhere, or frame the site.
//
// Pages load only same-origin scripts and stylesheets, same-origin images plus
// ASA's club logos, and fetch only same-origin data (Explore's payloads). Inline style attributes remain
// allowed because templates position bars and markers from computed values;
// html/template's CSS escaper sanitizes those values. Adding a new resource
// origin or a browser request requires updating this policy deliberately.
//
// turnstile also lets pages load Turnstile's script and frame, for a scenario
// endpoint that requires a token (Options.Turnstile). browserScenarios lets
// them run the season engine in a worker (Options.BrowserScenarios):
// 'wasm-unsafe-eval' allows compiling WebAssembly, and not eval.
func contentSecurityPolicy(turnstile, browserScenarios bool) string {
	scripts := "script-src 'self'"
	var more []string
	if browserScenarios {
		scripts += " 'wasm-unsafe-eval'"
		more = append(more, "worker-src 'self'")
	}
	if turnstile {
		scripts += " " + turnstileOrigin
		more = append(more, "frame-src "+turnstileOrigin)
	}
	return strings.Join(append([]string{
		"default-src 'none'",
		scripts,
		"style-src 'self'",
		"style-src-attr 'unsafe-inline'",
		"img-src 'self' " + clubLogoOrigin,
		"connect-src 'self'",
		"form-action 'self'",
		"base-uri 'none'",
		"frame-ancestors 'none'",
	}, more...), "; ")
}

// withSecurityHeaders sets browser hardening headers on every response,
// including errors, redirects, static assets, and operator endpoints. HSTS is
// left to the TLS-terminating proxy, which owns the deployment's HTTPS policy.
func withSecurityHeaders(policy string, next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		header := w.Header()
		header.Set("Content-Security-Policy", policy)
		header.Set("X-Content-Type-Options", "nosniff")
		header.Set("X-Frame-Options", "DENY")
		header.Set("Referrer-Policy", "strict-origin-when-cross-origin")
		header.Set("Cross-Origin-Opener-Policy", "same-origin")
		header.Set("Cross-Origin-Resource-Policy", "same-origin")
		next.ServeHTTP(w, r)
	})
}
