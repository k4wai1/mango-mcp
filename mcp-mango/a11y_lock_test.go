package main

import "testing"

func TestAgentLocked(t *testing.T) {
	cases := []struct {
		name string
		w    map[string]any
		want bool
	}{
		{"locked", map[string]any{"agent_locked": true}, true},
		{"unlocked", map[string]any{"agent_locked": false}, false},
		{"missing", map[string]any{"title": "x"}, false},
		{"nil", nil, false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := agentLocked(tc.w); got != tc.want {
				t.Fatalf("agentLocked(%v) = %v, want %v", tc.w, got, tc.want)
			}
		})
	}
}

func TestFilterLockedSiblings(t *testing.T) {
	wins := []map[string]any{
		{"id": float64(1), "pid": float64(100), "agent_locked": true, "title": "locked-a"},
		{"id": float64(2), "pid": float64(100), "agent_locked": false, "title": "unlocked"},
		{"id": float64(3), "pid": float64(200), "agent_locked": true, "title": "other-pid"},
		{"id": float64(4), "pid": float64(100), "agent_locked": true, "title": "excluded"},
		{"id": float64(5), "pid": float64(100), "agent_locked": true, "title": "locked-b"},
	}
	got := filterLockedSiblings(wins, 100, 4)
	if len(got) != 2 {
		t.Fatalf("got %d locked siblings, want 2: %v", len(got), got)
	}
	titles := map[string]bool{}
	for _, w := range got {
		title, _ := w["title"].(string)
		titles[title] = true
	}
	if !titles["locked-a"] || !titles["locked-b"] {
		t.Fatalf("unexpected siblings: %v", titles)
	}
	if titles["unlocked"] || titles["other-pid"] || titles["excluded"] {
		t.Fatalf("filtered set contains an excluded window: %v", titles)
	}

	if got := filterLockedSiblings(wins, 0, 0); len(got) != 0 {
		t.Fatalf("pid=0 should return no siblings, got %v", got)
	}
}

func TestNodeMatchesWindow(t *testing.T) {
	base := map[string]any{"title": "Mozilla Firefox", "width": float64(1280), "height": float64(720)}
	noWidth := map[string]any{"title": "Mozilla Firefox", "height": float64(720)}

	cases := []struct {
		name       string
		node       string
		x, y, w, h int
		win        map[string]any
		want       bool
	}{
		{"exact title and size", "Mozilla Firefox", 0, 0, 1280, 720, base, true},
		{"case-insensitive title", "mozilla FIREFOX", 0, 0, 1280, 720, base, true},
		{"title match different size", "Mozilla Firefox", 0, 0, 800, 600, base, true},
		{"empty title matching geometry", "", 0, 0, 1280, 720, base, true},
		{"empty title different geometry", "", 0, 0, 800, 600, base, false},
		{"unrelated title", "Terminal", 0, 0, 1280, 720, base, false},
		{"missing width", "", 0, 0, 1280, 720, noWidth, false},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := nodeMatchesWindow(tc.node, tc.x, tc.y, tc.w, tc.h, tc.win); got != tc.want {
				t.Fatalf("nodeMatchesWindow(%q,%d,%d,%d,%d) = %v, want %v",
					tc.node, tc.x, tc.y, tc.w, tc.h, got, tc.want)
			}
		})
	}
}
