package main

func (s *Server) registerCoreCapture() {
	s.add(&Tool{
		Name:        "capture_screen",
		Description: "Capture the full screen, a region (x,y,width,height) or one window_id. Locked windows are painted black. Returns an image plus metadata: origin_x/origin_y (global logical coords of the image top-left), original_w/original_h (pre-resize capture size in physical px), captured_w/captured_h (size of the returned image after max_width) and scale. Map image pixels to global coords with global = origin + pixel * original/captured. For a window, prefer mouse_action with window_id and image pixels (auto-scaled).",
		InputSchema: schema(map[string]any{
			"mode":      map[string]any{"type": "string", "enum": []string{"full", "region", "window"}},
			"window_id": map[string]any{"type": "integer"},
			"x":         map[string]any{"type": "integer"},
			"y":         map[string]any{"type": "integer"},
			"width":     map[string]any{"type": "integer"},
			"height":    map[string]any{"type": "integer"},
			"monitor":   map[string]any{"type": "string"},
			"max_width": map[string]any{"type": "integer"},
			"quality":   map[string]any{"type": "integer"},
			"format":    map[string]any{"type": "string", "enum": []string{"webp", "jpeg"}},
		}),
		Handler: s.captureScreen,
	})

	s.add(&Tool{
		Name:        "get_lock_status",
		Description: "List windows protected by the human agent lock. The agent can never unlock them.",
		InputSchema: schema(map[string]any{}),
		Handler: func(args map[string]any) (ToolResult, error) {
			m, err := s.agent.CallMap("get_lock_status", nil)
			if err != nil {
				return ToolResult{}, err
			}
			return textResult(m), nil
		},
	})

	s.add(&Tool{
		Name:        "wait_for",
		Description: "Wait until a window appears or matches a title/appid, or until AT-SPI2 text appears in a window.",
		InputSchema: schema(map[string]any{
			"timeout_ms":     map[string]any{"type": "integer"},
			"window_id":      map[string]any{"type": "integer"},
			"title_contains": map[string]any{"type": "string"},
			"appid":          map[string]any{"type": "string"},
			"text":           map[string]any{"type": "string"},
		}),
		Handler: s.waitFor,
	})
}
