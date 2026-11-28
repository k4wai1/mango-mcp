package main

func (s *Server) registerClipboard() {
	s.add(&Tool{
		Name:        "clipboard_get",
		Description: "Read the Wayland clipboard as text. Blocked when the focused window is agent_locked.",
		InputSchema: schema(map[string]any{}),
		Handler:     s.clipboardGet,
	})
	s.add(&Tool{
		Name:        "clipboard_set",
		Description: "Write text to the Wayland clipboard. Blocked when the focused window is agent_locked.",
		InputSchema: schema(map[string]any{
			"text": map[string]any{"type": "string"},
		}, "text"),
		Handler: s.clipboardSet,
	})
}

func (s *Server) focusedLocked() bool {
	st, err := s.agent.CallMap("get_state", nil)
	if err != nil {
		return false
	}
	fid, ok := st["focused_id"].(float64)
	if !ok || int(fid) < 0 {
		return false
	}
	w := s.windowInfo(int(fid))
	if w == nil {
		return false
	}
	locked, _ := w["agent_locked"].(bool)
	return locked
}
