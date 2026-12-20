package sitefiles

import (
	"bytes"
	"fmt"
	"maps"
	"slices"
)

// Difference is one path that two sites answer differently.
type Difference struct {
	Path string
	// Details says how, one line per part of the response.
	Details []string
}

// Compare lists the paths whose responses differ, in path order. before and
// after name the sites only by position.
func Compare(before, after Site) []Difference {
	paths := maps.Clone(before)
	maps.Copy(paths, after)
	var differences []Difference
	for _, path := range slices.Sorted(maps.Keys(paths)) {
		a, inBefore := before[path]
		b, inAfter := after[path]
		var details []string
		switch {
		case !inAfter:
			details = []string{"only in the first"}
		case !inBefore:
			details = []string{"only in the second"}
		default:
			details = compareFiles(a, b)
		}
		if len(details) > 0 {
			differences = append(differences, Difference{Path: path, Details: details})
		}
	}
	return differences
}

func compareFiles(a, b File) []string {
	var details []string
	if a.Status != b.Status {
		details = append(details, fmt.Sprintf("status %d, then %d", a.Status, b.Status))
	}
	if a.Location != b.Location {
		details = append(details, fmt.Sprintf("redirects to %q, then %q", a.Location, b.Location))
	}
	if isRedirect(a.Status) && isRedirect(b.Status) {
		// Browsers act on a redirect's status and target. A static host sends
		// its own headers and body with one.
		return details
	}
	for _, name := range keptHeaders {
		if a.Headers[name] != b.Headers[name] {
			details = append(details, fmt.Sprintf("%s %q, then %q", name, a.Headers[name], b.Headers[name]))
		}
	}
	if at := firstDifference(a.Body, b.Body); at >= 0 {
		details = append(details, fmt.Sprintf("body differs at byte %d (%d bytes, then %d): %q, then %q",
			at, len(a.Body), len(b.Body), excerpt(a.Body, at), excerpt(b.Body, at)))
	}
	return details
}

// firstDifference is the offset of the first byte that differs, or -1.
func firstDifference(a, b []byte) int {
	if bytes.Equal(a, b) {
		return -1
	}
	for i := range min(len(a), len(b)) {
		if a[i] != b[i] {
			return i
		}
	}
	return min(len(a), len(b))
}

// excerpt is the text around a difference.
func excerpt(body []byte, at int) []byte {
	return body[max(at-30, 0):min(at+50, len(body))]
}
