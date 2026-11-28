package main

import (
	"encoding/base64"
	"encoding/json"
)

func (s *Server) imageResult(im *Image, meta map[string]any, args map[string]any) (ToolResult, error) {
	maxw := 1024
	if v, ok := argInt(args, "max_width"); ok && v > 0 {
		maxw = v
	}
	im = im.resizeMax(maxw)
	quality := 80
	if v, ok := argInt(args, "quality"); ok && v > 0 && v <= 100 {
		quality = v
	}
	data, mime, err := encodeImage(im, argString(args, "format"), quality)
	if err != nil {
		return ToolResult{}, err
	}
	meta["width"] = im.W
	meta["height"] = im.H
	meta["mime"] = mime
	delete(meta, "path")
	text, _ := json.MarshalIndent(meta, "", "  ")
	return ToolResult{Content: []Content{
		{Type: "image", Data: base64.StdEncoding.EncodeToString(data), MimeType: mime},
		{Type: "text", Text: string(text)},
	}}, nil
}
