package main

func (s *Server) registerMouseTools() {
	s.add(&Tool{
		Name:        "mouse_move",
		Description: "Move the pointer to global (x,y). With window_id, (x,y) are pixels in the last capture_screen of that window and are auto-scaled to the window; if that window was never captured they are logical offsets from its top-left.",
		InputSchema: schema(map[string]any{
			"x":         map[string]any{"type": "integer"},
			"y":         map[string]any{"type": "integer"},
			"window_id": map[string]any{"type": "integer"},
		}),
		Handler: func(args map[string]any) (ToolResult, error) {
			params := map[string]any{"action": "move"}
			for _, k := range []string{"x", "y", "window_id"} {
				if v, ok := args[k]; ok {
					params[k] = v
				}
			}
			s.applyCaptureScale(params, "x", "y")
			m, err := s.agent.CallMap("input_mouse", params)
			if err != nil {
				return ToolResult{}, err
			}
			return textResult(m), nil
		},
	})
	s.add(&Tool{
		Name:        "mouse_click",
		Description: "Click left/right/middle (single, double or triple) at global (x,y) or at the current cursor. With window_id, (x,y) are pixels in the last capture_screen of that window and are auto-scaled; if never captured they are logical offsets from its top-left.",
		InputSchema: schema(map[string]any{
			"button":      map[string]any{"type": "string", "enum": []string{"left", "right", "middle"}},
			"action_type": map[string]any{"type": "string", "enum": []string{"press", "release", "click", "double", "triple"}},
			"x":           map[string]any{"type": "integer"},
			"y":           map[string]any{"type": "integer"},
			"window_id":   map[string]any{"type": "integer"},
		}),
		Handler: func(args map[string]any) (ToolResult, error) {
			params := map[string]any{"action": "button"}
			for _, k := range []string{"button", "action_type", "x", "y", "window_id"} {
				if v, ok := args[k]; ok {
					params[k] = v
				}
			}
			s.applyCaptureScale(params, "x", "y")
			m, err := s.agent.CallMap("input_mouse", params)
			if err != nil {
				return ToolResult{}, err
			}
			return textResult(m), nil
		},
	})
	s.add(&Tool{
		Name:        "mouse_drag",
		Description: "Press, drag from (x1,y1) to (x2,y2) and release. Useful for sliders, selections and panels.",
		InputSchema: schema(map[string]any{
			"x1":     map[string]any{"type": "integer"},
			"y1":     map[string]any{"type": "integer"},
			"x2":     map[string]any{"type": "integer"},
			"y2":     map[string]any{"type": "integer"},
			"button": map[string]any{"type": "string", "enum": []string{"left", "right", "middle"}},
		}, "x1", "y1", "x2", "y2"),
		Handler: func(args map[string]any) (ToolResult, error) {
			params := map[string]any{"action": "drag"}
			for _, k := range []string{"x1", "y1", "x2", "y2", "button"} {
				if v, ok := args[k]; ok {
					params[k] = v
				}
			}
			m, err := s.agent.CallMap("input_mouse", params)
			if err != nil {
				return ToolResult{}, err
			}
			return textResult(m), nil
		},
	})
	s.add(&Tool{
		Name:        "mouse_scroll",
		Description: "Scroll vertically (dy) and/or horizontally (dx) at global (x,y), at the current cursor, or at window_id. With window_id, (x,y) are pixels in the last capture_screen of that window and are auto-scaled.",
		InputSchema: schema(map[string]any{
			"dx":        map[string]any{"type": "number"},
			"dy":        map[string]any{"type": "number"},
			"x":         map[string]any{"type": "integer"},
			"y":         map[string]any{"type": "integer"},
			"window_id": map[string]any{"type": "integer"},
		}),
		Handler: func(args map[string]any) (ToolResult, error) {
			params := map[string]any{"action": "scroll"}
			for _, k := range []string{"dx", "dy", "x", "y", "window_id"} {
				if v, ok := args[k]; ok {
					params[k] = v
				}
			}
			s.applyCaptureScale(params, "x", "y")
			m, err := s.agent.CallMap("input_mouse", params)
			if err != nil {
				return ToolResult{}, err
			}
			return textResult(m), nil
		},
	})
}
