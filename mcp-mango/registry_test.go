package main

import "testing"

func TestToolSurface(t *testing.T) {
	s := NewServer(nil)

	if got := len(s.tools); got != 14 {
		t.Fatalf("expected 14 tools, got %d", got)
	}

	want := []string{
		"desktop_state",
		"list_windows",
		"window_action",
		"workspace_action",
		"capture_screen",
		"get_ui_tree",
		"extract_text",
		"click_element",
		"find_and_click_text",
		"mouse_action",
		"keyboard_action",
		"clipboard",
		"get_lock_status",
		"wait_for",
	}
	for _, name := range want {
		if _, ok := s.tools[name]; !ok {
			t.Errorf("missing tool %q", name)
		}
	}

	list := s.listTools()["tools"].([]*Tool)
	for i := 1; i < len(list); i++ {
		if list[i-1].Name >= list[i].Name {
			t.Fatalf("tools/list is not sorted by name: %q before %q", list[i-1].Name, list[i].Name)
		}
	}

	removed := []string{
		"mouse_move",
		"mouse_click",
		"mouse_drag",
		"mouse_scroll",
		"type_text",
		"press_keys",
		"clipboard_get",
		"clipboard_set",
	}
	for _, name := range removed {
		if _, ok := s.tools[name]; ok {
			t.Errorf("removed tool %q is still registered", name)
		}
	}
}
