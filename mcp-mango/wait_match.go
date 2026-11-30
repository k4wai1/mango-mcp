package main

func (s *Server) matchWindow(wid int, hasWid bool, title, appid, text string) (map[string]any, bool) {
	m, err := s.agent.CallMap("list_windows", nil)
	if err != nil {
		return nil, false
	}
	wins, _ := m["windows"].([]any)
	for _, wv := range wins {
		w, ok := wv.(map[string]any)
		if !ok {
			continue
		}
		if agentLocked(w) {
			continue
		}
		idf, _ := w["id"].(float64)
		id := int(idf)
		if hasWid && id != wid {
			continue
		}
		if appid != "" {
			a, _ := w["appid"].(string)
			if !lowerContains(a, appid) {
				continue
			}
		}
		if title != "" {
			t, _ := w["title"].(string)
			if !lowerContains(t, title) {
				continue
			}
		}
		if text != "" {
			if hasWid {
				body, _ := s.a11yText(id)
				if !lowerContains(body, text) {
					continue
				}
			} else {
				t, _ := w["title"].(string)
				if !lowerContains(t, text) {
					continue
				}
			}
		}
		return w, true
	}
	return nil, false
}
