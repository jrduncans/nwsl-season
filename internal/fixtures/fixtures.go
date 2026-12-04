// Package fixtures owns common fixture status and timestamp conventions.
package fixtures

import (
	"fmt"
	"time"
)

const (
	CompletedStatus = "FullTime"
	PreMatchStatus  = "PreMatch"
	AbandonedStatus = "Abandoned"
)

// ParseKickoff accepts the two UTC representations retained from ASA payloads.
// It tries the layout the separator suggests first, since a failed parse
// allocates its error.
func ParseKickoff(value string) (time.Time, error) {
	layouts := []string{time.RFC3339, "2006-01-02 15:04:05 MST"}
	if len(value) > 10 && value[10] == ' ' {
		layouts[0], layouts[1] = layouts[1], layouts[0]
	}
	for _, layout := range layouts {
		if parsed, err := time.Parse(layout, value); err == nil {
			return parsed, nil
		}
	}
	return time.Time{}, fmt.Errorf("parse kickoff %q", value)
}
