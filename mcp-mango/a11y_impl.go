package main

func (s *Server) getUITree(args map[string]any) (ToolResult, error) {
	wid, ok := argInt(args, "window_id")
	if !ok {
		return textError("window_id is required"), nil
	}
	depth := 8
	if v, ok := argInt(args, "max_depth"); ok && v > 0 {
		depth = v
	}
	if err := s.ensureWindowUnlocked(wid); err != nil {
		return textError(err.Error()), nil
	}
	els, err := s.a11yElements(wid, depth)
	if err != nil {
		return textResult(map[string]any{"window_id": wid, "elements": []any{}, "note": err.Error()}), nil
	}
	return textResult(map[string]any{"window_id": wid, "elements": els}), nil
}

func (s *Server) extractText(args map[string]any) (ToolResult, error) {
	wid, ok := argInt(args, "window_id")
	if !ok {
		return textError("window_id is required"), nil
	}
	if err := s.ensureWindowUnlocked(wid); err != nil {
		return textError(err.Error()), nil
	}
	text, err := s.a11yText(wid)
	if err == nil && text != "" {
		return textResult(map[string]any{"window_id": wid, "text": text, "source": "atspi"}), nil
	}
	note := "window did not expose text via AT-SPI2"
	if err != nil {
		note = err.Error()
	}
	return textResult(map[string]any{
		"window_id": wid,
		"text":      "",
		"source":    "atspi",
		"note":      note + "; use capture_screen for multimodal vision",
	}), nil
}

func (s *Server) clickElement(args map[string]any) (ToolResult, error) {
	id := argString(args, "element_id")
	el, ok := s.lookupElement(id)
	if !ok {
		return textError("unknown element_id; call get_ui_tree first"), nil
	}
	if err := s.ensureWindowUnlocked(el.window); err != nil {
		return textError(err.Error()), nil
	}
	m, err := s.agent.CallMap("input_mouse", map[string]any{
		"action": "button", "button": "left", "action_type": "click",
		"window_id": el.window, "x": el.X + el.W/2, "y": el.Y + el.H/2,
	})
	if err != nil {
		return ToolResult{}, err
	}
	return textResult(m), nil
}

func (s *Server) findAndClickText(args map[string]any) (ToolResult, error) {
	wid, ok := argInt(args, "window_id")
	needle := argString(args, "text")
	if !ok || needle == "" {
		return textError("window_id and text are required"), nil
	}
	if err := s.ensureWindowUnlocked(wid); err != nil {
		return textError(err.Error()), nil
	}
	if el, ok := s.a11yFind(wid, needle); ok {
		if err := s.ensureWindowUnlocked(el.window); err != nil {
			return textError(err.Error()), nil
		}
		m, err := s.agent.CallMap("input_mouse", map[string]any{
			"action": "button", "button": "left", "action_type": "click",
			"window_id": el.window, "x": el.X + el.W/2, "y": el.Y + el.H/2,
		})
		if err != nil {
			return ToolResult{}, err
		}
		m["matched"] = el.Name
		m["source"] = "atspi"
		return textResult(m), nil
	}
	return textResult(map[string]any{
		"found":  false,
		"text":   needle,
		"source": "atspi",
		"note":   "text not found in the AT-SPI2 tree; use get_ui_tree or capture_screen for multimodal vision",
	}), nil
}
