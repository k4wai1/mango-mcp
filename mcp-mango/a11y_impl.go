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
	text, err := s.a11yText(wid)
	if err == nil && text != "" {
		return textResult(map[string]any{"window_id": wid, "text": text, "source": "atspi"}), nil
	}
	ocr, oerr := s.ocrWindow(wid)
	if oerr != nil {
		note := "no AT-SPI text"
		if err != nil {
			note = err.Error()
		}
		return textResult(map[string]any{"window_id": wid, "text": "", "source": "none", "note": note + "; " + oerr.Error()}), nil
	}
	return textResult(map[string]any{"window_id": wid, "text": ocr, "source": "ocr"}), nil
}

func (s *Server) clickElement(args map[string]any) (ToolResult, error) {
	id := argString(args, "element_id")
	el, ok := s.lookupElement(id)
	if !ok {
		return textError("unknown element_id; call get_ui_tree first"), nil
	}
	m, err := s.agent.CallMap("input_mouse", map[string]any{
		"action": "button", "button": "left", "action_type": "click",
		"x": el.X + el.W/2, "y": el.Y + el.H/2,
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
	if el, ok := s.a11yFind(wid, needle); ok {
		m, err := s.agent.CallMap("input_mouse", map[string]any{
			"action": "button", "button": "left", "action_type": "click",
			"x": el.X + el.W/2, "y": el.Y + el.H/2,
		})
		if err != nil {
			return ToolResult{}, err
		}
		m["matched"] = el.Name
		m["source"] = "atspi"
		return textResult(m), nil
	}
	box, ok, err := s.ocrFind(wid, needle)
	if err != nil {
		return ToolResult{}, err
	}
	if !ok {
		return textResult(map[string]any{"found": false, "text": needle}), nil
	}
	m, err := s.agent.CallMap("input_mouse", map[string]any{
		"action": "button", "button": "left", "action_type": "click",
		"x": box.X, "y": box.Y,
	})
	if err != nil {
		return ToolResult{}, err
	}
	m["source"] = "ocr"
	return textResult(m), nil
}
