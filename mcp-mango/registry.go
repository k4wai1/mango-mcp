package main

func (s *Server) add(t *Tool) { s.tools[t.Name] = t }

func (s *Server) registerTools() {
	s.registerCore()
	s.registerCoreCapture()
	s.registerInput()
	s.registerA11y()
	s.registerClipboard()
}

func schema(props map[string]any, required ...string) map[string]any {
	m := map[string]any{"type": "object", "properties": props}
	if len(required) > 0 {
		m["required"] = required
	}
	return m
}
