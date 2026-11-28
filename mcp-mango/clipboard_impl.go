package main

import (
	"fmt"
	"os/exec"
	"strings"
)

func (s *Server) clipboardGet(args map[string]any) (ToolResult, error) {
	if s.focusedLocked() {
		return textError("ERR_AGENT_LOCKED: focused window is protected"), nil
	}
	out, err := exec.Command("wl-paste", "--no-newline").Output()
	if err != nil {
		return ToolResult{}, fmt.Errorf("wl-paste: %w", err)
	}
	return textResult(map[string]any{"text": string(out)}), nil
}

func (s *Server) clipboardSet(args map[string]any) (ToolResult, error) {
	if s.focusedLocked() {
		return textError("ERR_AGENT_LOCKED: focused window is protected"), nil
	}
	text := argString(args, "text")
	cmd := exec.Command("wl-copy")
	cmd.Stdin = strings.NewReader(text)
	if err := cmd.Run(); err != nil {
		return ToolResult{}, fmt.Errorf("wl-copy: %w", err)
	}
	return textResult(map[string]any{"ok": true, "length": len(text)}), nil
}
