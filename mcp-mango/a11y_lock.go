package main

import (
	"fmt"
	"strings"
)

// agentLocked reports whether a list_windows entry is protected by the
// human-only agent lock.
func agentLocked(w map[string]any) bool {
	if w == nil {
		return false
	}
	locked, _ := w["agent_locked"].(bool)
	return locked
}

// filterLockedSiblings returns the locked windows that share pid with the
// target window, excluding the target itself. It is pure so it can be tested
// without a compositor.
func filterLockedSiblings(wins []map[string]any, pid, excludeWID int) []map[string]any {
	out := []map[string]any{}
	if pid <= 0 {
		return out
	}
	for _, w := range wins {
		if w == nil {
			continue
		}
		wpid, _ := w["pid"].(float64)
		if int(wpid) != pid {
			continue
		}
		wid, _ := w["id"].(float64)
		if int(wid) == excludeWID {
			continue
		}
		if !agentLocked(w) {
			continue
		}
		out = append(out, w)
	}
	return out
}

// lockedSiblings queries list_windows and returns locked windows owned by the
// same process as the target. Multi-window apps (Chromium/Electron) share a
// PID, so the AT-SPI application node may expose frames from a locked window.
func (s *Server) lockedSiblings(pid, excludeWID int) []map[string]any {
	if pid <= 0 {
		return nil
	}
	m, err := s.agent.CallMap("list_windows", nil)
	if err != nil {
		return nil
	}
	raw, _ := m["windows"].([]any)
	wins := make([]map[string]any, 0, len(raw))
	for _, wv := range raw {
		if w, ok := wv.(map[string]any); ok {
			wins = append(wins, w)
		}
	}
	return filterLockedSiblings(wins, pid, excludeWID)
}

// nodeMatchesWindow matches a top-level AT-SPI frame against a MangoWC window.
// Wayland WINDOW extents are window-relative, so x/y are ignored; title is
// compared case-insensitively as a substring in either direction. When the
// frame has a title, a title mismatch is authoritative even if the geometry
// happens to line up.
func nodeMatchesWindow(name string, x, y, w, h int, win map[string]any) bool {
	if win == nil {
		return false
	}
	title, _ := win["title"].(string)
	winWf, _ := win["width"].(float64)
	winHf, _ := win["height"].(float64)
	winW, winH := int(winWf), int(winHf)

	titleMatch := false
	if name != "" && title != "" {
		n, t := strings.ToLower(name), strings.ToLower(title)
		titleMatch = strings.Contains(n, t) || strings.Contains(t, n)
	}
	if titleMatch {
		return true
	}
	if name != "" {
		return false
	}

	geomMatch := w > 0 && h > 0 && winW > 0 && winH > 0 &&
		absInt(w-winW) <= 2 && absInt(h-winH) <= 2
	return geomMatch
}

func absInt(v int) int {
	if v < 0 {
		return -v
	}
	return v
}

// ensureWindowUnlocked fails when the target window does not exist or is
// protected by the human agent lock.
func (s *Server) ensureWindowUnlocked(wid int) error {
	win := s.windowInfo(wid)
	if win == nil {
		return fmt.Errorf("window %d not found", wid)
	}
	if agentLocked(win) {
		return fmt.Errorf("ERR_AGENT_LOCKED: window %d is protected by the human agent lock", wid)
	}
	return nil
}
