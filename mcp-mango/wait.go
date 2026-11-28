package main

import (
	"strings"
	"time"
)

func (s *Server) waitFor(args map[string]any) (ToolResult, error) {
	timeout := 10000
	if v, ok := argInt(args, "timeout_ms"); ok && v > 0 {
		timeout = v
	}
	start := time.Now()
	deadline := start.Add(time.Duration(timeout) * time.Millisecond)
	wid, hasWid := argInt(args, "window_id")
	title := argString(args, "title_contains")
	appid := argString(args, "appid")
	text := argString(args, "text")

	for {
		if w, ok := s.matchWindow(wid, hasWid, title, appid, text); ok {
			return textResult(map[string]any{"found": true, "window": w,
				"elapsed_ms": time.Since(start).Milliseconds()}), nil
		}
		if time.Now().After(deadline) {
			return textResult(map[string]any{"found": false, "timeout": true,
				"elapsed_ms": time.Since(start).Milliseconds()}), nil
		}
		time.Sleep(200 * time.Millisecond)
	}
}

func lowerContains(s, sub string) bool {
	if sub == "" {
		return true
	}
	return strings.Contains(strings.ToLower(s), strings.ToLower(sub))
}
