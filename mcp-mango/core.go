package main

func (s *Server) registerCore() {
	s.add(&Tool{
		Name:        "desktop_state",
		Description: "Return monitors, active tags, layout, cursor position and focused window id.",
		InputSchema: schema(map[string]any{}),
		Handler: func(args map[string]any) (ToolResult, error) {
			m, err := s.agent.CallMap("get_state", nil)
			if err != nil {
				return ToolResult{}, err
			}
			return textResult(m), nil
		},
	})
	s.add(&Tool{
		Name:        "list_windows",
		Description: "List all windows with id, app_id, title, pid, tags, geometry, state flags and agent_locked.",
		InputSchema: schema(map[string]any{}),
		Handler: func(args map[string]any) (ToolResult, error) {
			m, err := s.agent.CallMap("list_windows", nil)
			if err != nil {
				return ToolResult{}, err
			}
			return textResult(m), nil
		},
	})
	s.add(&Tool{
		Name:        "window_action",
		Description: "Act on one window: focus, close, minimize, restore_minimized, maximize, fullscreen, toggle_floating, move(x,y), resize(width,height) or move_to_tag(tag).",
		InputSchema: schema(map[string]any{
			"id":     map[string]any{"type": "integer"},
			"action": map[string]any{"type": "string"},
			"x":      map[string]any{"type": "integer"},
			"y":      map[string]any{"type": "integer"},
			"width":  map[string]any{"type": "integer"},
			"height": map[string]any{"type": "integer"},
			"tag":    map[string]any{"type": "integer"},
		}, "id", "action"),
		Handler: func(args map[string]any) (ToolResult, error) {
			m, err := s.agent.CallMap("window_action", args)
			if err != nil {
				return ToolResult{}, err
			}
			return textResult(m), nil
		},
	})
	s.add(&Tool{
		Name:        "workspace_action",
		Description: "Workspace operation: switch_tag(tag), set_layout(layout), exec(cmd), swap(id1,id2) or focus_monitor(monitor).",
		InputSchema: schema(map[string]any{
			"action":  map[string]any{"type": "string"},
			"tag":     map[string]any{"type": "integer"},
			"layout":  map[string]any{"type": "string"},
			"cmd":     map[string]any{"type": "string"},
			"id1":     map[string]any{"type": "integer"},
			"id2":     map[string]any{"type": "integer"},
			"monitor": map[string]any{"type": "string"},
		}, "action"),
		Handler: func(args map[string]any) (ToolResult, error) {
			m, err := s.agent.CallMap("workspace_action", args)
			if err != nil {
				return ToolResult{}, err
			}
			return textResult(m), nil
		},
	})
}
