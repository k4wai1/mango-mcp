package main

import (
	"encoding/json"
	"fmt"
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

	params["shm"] = true

	raw, fd, err := s.agent.CallWithFD("capture", params)
	if err != nil {
		return ToolResult{}, err
	}
	var res map[string]any
	if err := json.Unmarshal(raw, &res); err != nil {
		if fd != nil {
			fd.Close()
		}
		return ToolResult{}, err
	}

	var im *Image
	if fd != nil {
		defer fd.Close()
		im, err = decodePPMReader(fd)
		res["transport"] = "shm"
	} else {
		path, _ := res["path"].(string)
		if path == "" {
			return ToolResult{}, fmt.Errorf("capture returned neither an shm fd nor a file path")
		}
		defer os.Remove(path)
		im, err = decodePPM(path)
		res["transport"] = "file"
	}
	if err != nil {
		return ToolResult{}, err
	}

	// Express the crop origin in global logical coordinates so callers can
	// map image pixels back to the desktop even when the image was resized.
	scale, monX, monY := 1.0, 0.0, 0.0
	if st, err := s.agent.CallMap("get_state", nil); err == nil {
		if mons, ok := st["monitors"].([]any); ok {
			name, _ := res["monitor"].(string)
			for _, mv := range mons {
				m, _ := mv.(map[string]any)
				if name != "" {
					if n, _ := m["name"].(string); n != name {
						continue
					}
				}
				if f := toFloat(m["scale"]); f > 0 {
					scale = f
				}
				monX = toFloat(m["x"])
				monY = toFloat(m["y"])
				break
			}
		}
	}
	origW, origH := int(toFloat(res["width"])), int(toFloat(res["height"]))
	cropX, cropY := toFloat(res["x"]), toFloat(res["y"])
	res["origin_x"] = monX + cropX/scale
	res["origin_y"] = monY + cropY/scale
	res["original_w"] = origW
	res["original_h"] = origH
	res["scale"] = scale

	maxw := 1024
	if v, ok := argInt(args, "max_width"); ok && v > 0 {
		maxw = v
	}
	capW, capH := scaledDims(im.W, im.H, maxw)
	res["captured_w"] = capW
	res["captured_h"] = capH

	out, err := s.imageResult(im, res, args)
	if err != nil {
		return ToolResult{}, err
	}

	// Remember how this window image maps to logical window coordinates so
	// mouse_* with window_id can accept pixels straight from the capture.
	if wid, ok := argInt(args, "window_id"); ok && wid >= 0 && capW > 0 && capH > 0 {
		s.caps.store(wid, captureTransform{
			scaleX: (float64(origW) / scale) / float64(capW),
			scaleY: (float64(origH) / scale) / float64(capH),
		})
	}
	return out, nil
}
