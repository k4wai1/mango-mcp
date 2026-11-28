package main

import "sync"

// captureTransform maps a pixel in the image the model saw back to logical
// window-relative coordinates accepted by the compositor's input_mouse.
type captureTransform struct {
	scaleX float64
	scaleY float64
}

type captureRegistry struct {
	mu   sync.Mutex
	last map[int]captureTransform
}

func newCaptureRegistry() *captureRegistry {
	return &captureRegistry{last: map[int]captureTransform{}}
}

func (r *captureRegistry) store(windowID int, t captureTransform) {
	r.mu.Lock()
	r.last[windowID] = t
	r.mu.Unlock()
}

func (r *captureRegistry) lookup(windowID int) (captureTransform, bool) {
	r.mu.Lock()
	t, ok := r.last[windowID]
	r.mu.Unlock()
	return t, ok
}

func (t captureTransform) toLogical(x, y float64) (float64, float64) {
	if t.scaleX > 0 {
		x *= t.scaleX
	}
	if t.scaleY > 0 {
		y *= t.scaleY
	}
	return x, y
}

// applyCaptureScale rewrites (xKey,yKey) in params from pixels of the last
// window capture into logical window-relative coordinates. It is a no-op when
// no window_id is present or that window has not been captured yet.
func (s *Server) applyCaptureScale(params map[string]any, xKey, yKey string) {
	wid, ok := argInt(params, "window_id")
	if !ok {
		return
	}
	t, found := s.caps.lookup(wid)
	if !found {
		return
	}
	x, okx := argFloat(params, xKey)
	y, oky := argFloat(params, yKey)
	if !okx && !oky {
		return
	}
	nx, ny := t.toLogical(x, y)
	if okx {
		params[xKey] = nx
	}
	if oky {
		params[yKey] = ny
	}
}
