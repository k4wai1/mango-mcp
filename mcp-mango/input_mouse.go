package main

func (s *Server) registerMouseTools() {
	s.add(&Tool{
		Name: "mouse_action",
		Description: "Perform a mouse action: move, click, drag or scroll. " +
			"With window_id, x/y are pixels in the last capture_screen of that window and are auto-scaled; " +
			"if that window was never captured they are logical offsets from its top-left. " +
			"Without window_id, x/y are global logical coordinates (or the current cursor). " +
			"drag uses x1,y1,x2,y2; scroll uses dx/dy (and optional x,y/window_id). " +
			"Set background=true with window_id to deliver events to that window without moving the physical cursor or changing focus.",
		InputSchema: schema(map[string]any{
			"action":      map[string]any{"type": "string", "enum": []string{"move", "click", "drag", "scroll"}},
			"x":           map[string]any{"type": "integer"},
			"y":           map[string]any{"type": "integer"},
			"window_id":   map[string]any{"type": "integer"},
			"background":  map[string]any{"type": "boolean"},
			"button":      map[string]any{"type": "string", "enum": []string{"left", "right", "middle", "back", "forward"}},
			"action_type": map[string]any{"type": "string", "enum": []string{"press", "release", "click", "double", "triple"}},
			"x1":          map[string]any{"type": "integer"},
			"y1":          map[string]any{"type": "integer"},
			"x2":          map[string]any{"type": "integer"},
			"y2":          map[string]any{"type": "integer"},
			"dx":          map[string]any{"type": "number"},
			"dy":          map[string]any{"type": "number"},
		}, "action"),
		Handler: func(args map[string]any) (ToolResult, error) {
			var params map[string]any
			switch argString(args, "action") {
			case "move":
				params = map[string]any{"action": "move"}
				for _, k := range []string{"x", "y", "window_id", "background"} {
					if v, ok := args[k]; ok {
						params[k] = v
					}
				}
				s.applyCaptureScale(params, "x", "y")
			case "click":
				params = map[string]any{"action": "button"}
				for _, k := range []string{"button", "action_type", "x", "y", "window_id", "background"} {
					if v, ok := args[k]; ok {
						params[k] = v
					}
				}
				s.applyCaptureScale(params, "x", "y")
			case "drag":
				for _, k := range []string{"x1", "y1", "x2", "y2"} {
					if _, ok := args[k]; !ok {
						return textError("x1,y1,x2,y2 are required for drag"), nil
					}
				}
				params = map[string]any{"action": "drag"}
				for _, k := range []string{"x1", "y1", "x2", "y2", "button", "window_id", "background"} {
					if v, ok := args[k]; ok {
						params[k] = v
					}
				}
			case "scroll":
				params = map[string]any{"action": "scroll"}
				for _, k := range []string{"dx", "dy", "x", "y", "window_id", "background"} {
					if v, ok := args[k]; ok {
						params[k] = v
					}
				}
				s.applyCaptureScale(params, "x", "y")
			default:
				return textError("action must be move, click, drag or scroll"), nil
			}
			m, err := s.agent.CallMap("input_mouse", params)
			if err != nil {
				return ToolResult{}, err
			}
			return textResult(m), nil
		},
	})
}
