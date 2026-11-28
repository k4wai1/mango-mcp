package main

func (s *Server) registerA11y() {
	s.add(&Tool{
		Name:        "get_ui_tree",
		Description: "Query AT-SPI2 for a window and return interactive elements (element_id, role, name, text, bounds, enabled).",
		InputSchema: schema(map[string]any{
			"window_id": map[string]any{"type": "integer"},
			"max_depth": map[string]any{"type": "integer"},
		}, "window_id"),
		Handler: s.getUITree,
	})
	s.add(&Tool{
		Name:        "extract_text",
		Description: "Extract visible text from a window (AT-SPI2 first, OCR fallback).",
		InputSchema: schema(map[string]any{
			"window_id": map[string]any{"type": "integer"},
			"max_width": map[string]any{"type": "integer"},
		}, "window_id"),
		Handler: s.extractText,
	})
	s.add(&Tool{
		Name:        "click_element",
		Description: "Click the centre of an element_id returned by get_ui_tree.",
		InputSchema: schema(map[string]any{
			"element_id": map[string]any{"type": "string"},
		}, "element_id"),
		Handler: s.clickElement,
	})
	s.add(&Tool{
		Name:        "find_and_click_text",
		Description: "Find visible text in a window (AT-SPI2 or OCR) and click it.",
		InputSchema: schema(map[string]any{
			"window_id": map[string]any{"type": "integer"},
			"text":      map[string]any{"type": "string"},
		}, "window_id", "text"),
		Handler: s.findAndClickText,
	})
}
