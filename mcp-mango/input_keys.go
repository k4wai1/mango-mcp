package main

import "strings"

var keyAliases = map[string]string{
	"enter":     "Return",
	"return":    "Return",
	"esc":       "Escape",
	"escape":    "Escape",
	"backspace": "BackSpace",
	"bs":        "BackSpace",
	"del":       "Delete",
	"delete":    "Delete",
	"ins":       "Insert",
	"insert":    "Insert",
	"space":     "space",
	"spacebar":  "space",
	"tab":       "Tab",
	"pageup":    "Page_Up",
	"pgup":      "Page_Up",
	"page_up":   "Page_Up",
	"pagedown":  "Page_Down",
	"pgdn":      "Page_Down",
	"page_down": "Page_Down",
	"up":        "Up",
	"down":      "Down",
	"left":      "Left",
	"right":     "Right",
	"home":      "Home",
	"end":       "End",
	"prtsc":     "Print",
	"printscreen": "Print",
	"menu":      "Menu",
	"capslock":  "Caps_Lock",
}

var modAliases = map[string]string{
	"ctrl":    "ctrl",
	"ctl":     "ctrl",
	"control": "ctrl",
	"shift":   "shift",
	"alt":     "alt",
	"option":  "alt",
	"opt":     "alt",
	"mod1":    "alt",
	"super":   "super",
	"win":     "super",
	"meta":    "super",
	"cmd":     "super",
	"command": "super",
	"logo":    "super",
	"mod4":    "super",
}

func normKeyToken(t string) string {
	t = strings.TrimSpace(t)
	if t == "" {
		return ""
	}
	low := strings.ToLower(t)
	if v, ok := modAliases[low]; ok {
		return v
	}
	if v, ok := keyAliases[low]; ok {
		return v
	}
	return t
}

func normalizeCombo(combo string) string {
	parts := strings.Split(combo, "+")
	out := make([]string, 0, len(parts))
	for _, p := range parts {
		if n := normKeyToken(p); n != "" {
			out = append(out, n)
		}
	}
	return strings.Join(out, "+")
}

func keysArgToString(v any) string {
	switch t := v.(type) {
	case string:
		return t
	case []any:
		parts := make([]string, 0, len(t))
		for _, e := range t {
			if s, ok := e.(string); ok && s != "" {
				parts = append(parts, s)
			}
		}
		return strings.Join(parts, "+")
	case []string:
		return strings.Join(t, "+")
	}
	return ""
}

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
		Name: "press_keys",
		Description: "Send a key combination such as ctrl+c, alt+Tab, Return, Escape or Super+1. " +
			"Accepts a string or an array of tokens; common aliases are normalized " +
			"(Enter->Return, Esc->Escape, Backspace->BackSpace, PgUp->Page_Up, Win/Cmd->super).",
		InputSchema: schema(map[string]any{
			"keys": map[string]any{
				"type":  []string{"string", "array"},
				"items": map[string]any{"type": "string"},
			},
			"window_id": map[string]any{"type": "integer"},
		}, "keys"),
		Handler: func(args map[string]any) (ToolResult, error) {
			keys := keysArgToString(args["keys"])
			if strings.TrimSpace(keys) == "" {
				return textError("keys is required (string or array)"), nil
			}
			params := map[string]any{"action": "key_combo", "combo": normalizeCombo(keys)}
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
