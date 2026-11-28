package main

import (
	"fmt"
	"sync"
)

type Element struct {
	ID      string `json:"element_id"`
	Name    string `json:"name"`
	Role    string `json:"role"`
	Text    string `json:"text,omitempty"`
	X       int    `json:"x"`
	Y       int    `json:"y"`
	W       int    `json:"width"`
	H       int    `json:"height"`
	Enabled bool   `json:"enabled"`

	window  int
	service string
	path    string
}

var (
	elMu    sync.Mutex
	elSeq   int
	elCache = map[string]Element{}
)

func (s *Server) storeElement(e Element) Element {
	elMu.Lock()
	defer elMu.Unlock()
	elSeq++
	e.ID = fmt.Sprintf("el-%d", elSeq)
	elCache[e.ID] = e
	return e
}

func (s *Server) lookupElement(id string) (Element, bool) {
	elMu.Lock()
	defer elMu.Unlock()
	e, ok := elCache[id]
	return e, ok
}
