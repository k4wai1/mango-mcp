package main

func (s *Server) registerKeyTools() {
	s.add(&Tool{
		Name:        "type_text",
		Description: "Type arbitrary UTF-8 text (accents and ñ included) into the focused window or a specific window_id.",
		InputSchema: schema(map[string]any{
			"text":      map[string]any{"type": "string"},
			"window_id": map[string]any{"type": "integer"},
		}, "text"),
		Handler: func(args map[string]any) (ToolResult, error) {
			params := map[string]any{"action": "type_text", "text": argString(args, "text")}
			if v, ok := args["window_id"]; ok {
				params["window_id"] = v
			}
			m, err := s.agent.CallMap("input_keyboard", params)
			if err != nil {
				return ToolResult{}, err
			}
			return textResult(m), nil
		},
	})
	s.add(&Tool{
		Name:        "press_keys",
		Description: "Send a key combination such as ctrl+c, alt+Tab, Return, Escape or Super+1 to the focused window or a window_id.",
		InputSchema: schema(map[string]any{
			"keys":      map[string]any{"type": "string"},
			"window_id": map[string]any{"type": "integer"},
		}, "keys"),
		Handler: func(args map[string]any) (ToolResult, error) {
			params := map[string]any{"action": "key_combo", "combo": argString(args, "keys")}
			if v, ok := args["window_id"]; ok {
				params["window_id"] = v
			}
			m, err := s.agent.CallMap("input_keyboard", params)
			if err != nil {
				return ToolResult{}, err
			}
			return textResult(m), nil
		},
	})
}
