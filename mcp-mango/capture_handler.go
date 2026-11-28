package main

import (
	"encoding/json"
	"os"
)

func (s *Server) captureScreen(args map[string]any) (ToolResult, error) {
	params := map[string]any{}
	mode := argString(args, "mode")
	if mode == "" {
		if _, ok := argFloat(args, "window_id"); ok {
			mode = "window"
		} else if _, ok := argFloat(args, "width"); ok {
			mode = "region"
		} else {
			mode = "full"
		}
	}
	params["mode"] = mode
	for _, k := range []string{"window_id", "x", "y", "width", "height"} {
		if v, ok := args[k]; ok {
			params[k] = v
		}
	}
	if m := argString(args, "monitor"); m != "" {
		params["monitor"] = m
	}

	raw, err := s.agent.Call("capture", params)
	if err != nil {
		return ToolResult{}, err
	}
	var res map[string]any
	if err := json.Unmarshal(raw, &res); err != nil {
		return ToolResult{}, err
	}
	path, _ := res["path"].(string)
	defer os.Remove(path)
	im, err := decodePPM(path)
	if err != nil {
		return ToolResult{}, err
	}
	return s.imageResult(im, res, args)
}
