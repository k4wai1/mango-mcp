package main

import "strings"

var keyAliases = map[string]string{
	"enter":       "Return",
	"return":      "Return",
	"esc":         "Escape",
	"escape":      "Escape",
	"backspace":   "BackSpace",
	"bs":          "BackSpace",
	"del":         "Delete",
	"delete":      "Delete",
	"ins":         "Insert",
	"insert":      "Insert",
	"space":       "space",
	"spacebar":    "space",
	"tab":         "Tab",
	"pageup":      "Page_Up",
	"pgup":        "Page_Up",
	"page_up":     "Page_Up",
	"pagedown":    "Page_Down",
	"pgdn":        "Page_Down",
	"page_down":   "Page_Down",
	"up":          "Up",
	"down":        "Down",
	"left":        "Left",
	"right":       "Right",
	"home":        "Home",
	"end":         "End",
	"prtsc":       "Print",
	"printscreen": "Print",
	"menu":        "Menu",
	"capslock":    "Caps_Lock",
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
		Name: "keyboard_action",
		Description: "Send keyboard input. action=type types arbitrary UTF-8 text (accents and ñ included) " +
			"via text; action=press sends a key combination via keys, such as ctrl+c, alt+Tab, Return, Escape or Super+1. " +
			"keys accepts a string or an array of tokens; common aliases are normalized " +
			"(Enter->Return, Esc->Escape, Backspace->BackSpace, PgUp->Page_Up, Win/Cmd->super). " +
			"Set background=true with window_id to deliver keys to that window without changing focus.",
		InputSchema: schema(map[string]any{
			"action": map[string]any{"type": "string", "enum": []string{"type", "press"}},
			"text":   map[string]any{"type": "string"},
			"keys": map[string]any{
				"type":  []string{"string", "array"},
				"items": map[string]any{"type": "string"},
			},
			"window_id":  map[string]any{"type": "integer"},
			"background": map[string]any{"type": "boolean"},
		}, "action"),
		Handler: func(args map[string]any) (ToolResult, error) {
			var params map[string]any
			switch argString(args, "action") {
			case "type":
				if _, ok := args["text"]; !ok {
					return textError("text is required for keyboard type"), nil
				}
				params = map[string]any{"action": "type_text", "text": argString(args, "text")}
			case "press":
				keys := keysArgToString(args["keys"])
				if strings.TrimSpace(keys) == "" {
					return textError("keys is required (string or array)"), nil
				}
				params = map[string]any{"action": "key_combo", "combo": normalizeCombo(keys)}
			default:
				return textError("action must be type or press"), nil
			}
			for _, k := range []string{"window_id", "background"} {
				if v, ok := args[k]; ok {
					params[k] = v
				}
			}
			m, err := s.agent.CallMap("input_keyboard", params)
			if err != nil {
				return ToolResult{}, err
			}
			return textResult(m), nil
		},
	})
}
