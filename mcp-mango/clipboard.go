package main

func (s *Server) registerClipboard() {
	s.add(&Tool{
		Name: "clipboard",
		Description: "Read (action=get) or write (action=set, with text) the Wayland clipboard as text. " +
			"Blocked when the focused window is agent_locked.",
		InputSchema: schema(map[string]any{
			"action": map[string]any{"type": "string", "enum": []string{"get", "set"}},
			"text":   map[string]any{"type": "string"},
		}, "action"),
		Handler: func(args map[string]any) (ToolResult, error) {
			switch argString(args, "action") {
			case "get":
				return s.clipboardGet(args)
			case "set":
				if _, ok := args["text"]; !ok {
					return textError("text is required for clipboard set"), nil
				}
				return s.clipboardSet(args)
			default:
				return textError("action must be get or set"), nil
			}
		},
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
