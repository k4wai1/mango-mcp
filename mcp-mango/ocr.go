package main

import (
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
)

func (s *Server) captureWindowImage(wid int) (*Image, map[string]any, error) {
	raw, err := s.agent.Call("capture", map[string]any{"mode": "window", "window_id": wid})
	if err != nil {
		return nil, nil, err
	}
	var meta map[string]any
	if err := json.Unmarshal(raw, &meta); err != nil {
		return nil, nil, err
	}
	path, _ := meta["path"].(string)
	defer os.Remove(path)
	im, err := decodePPM(path)
	if err != nil {
		return nil, nil, err
	}
	return im, meta, nil
}

func (s *Server) ocrWindow(wid int) (string, error) {
	bin, err := exec.LookPath("tesseract")
	if err != nil {
		return "", fmt.Errorf("tesseract is not installed")
	}
	im, _, err := s.captureWindowImage(wid)
	if err != nil {
		return "", err
	}
	dir, err := os.MkdirTemp("", "mcp-mango-ocr-")
	if err != nil {
		return "", err
	}
	defer os.RemoveAll(dir)
	in := filepath.Join(dir, "in.ppm")
	if err := writePPM(in, im); err != nil {
		return "", err
	}
	out, err := exec.Command(bin, in, "stdout", "--psm", "6").Output()
	if err != nil {
		return "", fmt.Errorf("tesseract: %w", err)
	}
	return strings.TrimSpace(string(out)), nil
}

type OCRBox struct {
	X int
	Y int
}

func (s *Server) ocrContains(wid int, needle string) (bool, error) {
	txt, err := s.ocrWindow(wid)
	if err != nil {
		return false, err
	}
	return lowerContains(txt, needle), nil
}

func (s *Server) ocrFind(wid int, needle string) (OCRBox, bool, error) {
	bin, err := exec.LookPath("tesseract")
	if err != nil {
		return OCRBox{}, false, fmt.Errorf("tesseract is not installed")
	}
	im, _, err := s.captureWindowImage(wid)
	if err != nil {
		return OCRBox{}, false, err
	}
	win := s.windowInfo(wid)
	if win == nil {
		return OCRBox{}, false, fmt.Errorf("window %d not found", wid)
	}
	winX, _ := win["x"].(float64)
	winY, _ := win["y"].(float64)
	dir, err := os.MkdirTemp("", "mcp-mango-ocr-")
	if err != nil {
		return OCRBox{}, false, err
	}
	defer os.RemoveAll(dir)
	in := filepath.Join(dir, "in.ppm")
	if err := writePPM(in, im); err != nil {
		return OCRBox{}, false, err
	}
	out, err := exec.Command(bin, in, "stdout", "tsv").Output()
	if err != nil {
		return OCRBox{}, false, fmt.Errorf("tesseract: %w", err)
	}
	needle = strings.ToLower(needle)
	for _, line := range strings.Split(string(out), "\n") {
		f := strings.Split(line, "\t")
		if len(f) < 12 || f[0] != "5" {
			continue
		}
		if !strings.Contains(strings.ToLower(f[11]), needle) {
			continue
		}
		left, _ := strconv.Atoi(f[6])
		top, _ := strconv.Atoi(f[7])
		w, _ := strconv.Atoi(f[8])
		h, _ := strconv.Atoi(f[9])
		return OCRBox{X: int(winX) + left + w/2, Y: int(winY) + top + h/2}, true, nil
	}
	return OCRBox{}, false, nil
}
