package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"net"
	"os"
	"path/filepath"
	"sync"
	"time"
)

// Agent is a tiny NDJSON JSON-RPC client for the compositor's agent socket.
type Agent struct {
	mu     sync.Mutex
	conn   net.Conn
	r      *bufio.Reader
	nextID int64
	path   string
}

type RPCError struct {
	Code    string `json:"code"`
	Message string `json:"message"`
}

func (e *RPCError) Error() string { return e.Code + ": " + e.Message }

type agentResponse struct {
	ID     json.RawMessage `json:"id"`
	OK     bool            `json:"ok"`
	Result json.RawMessage `json:"result"`
	Error  *RPCError       `json:"error"`
}

func agentSocketPath() string {
	if p := os.Getenv("MANGO_AGENT_SOCKET"); p != "" {
		return p
	}
	if d := os.Getenv("XDG_RUNTIME_DIR"); d != "" {
		return filepath.Join(d, "mango-agent.sock")
	}
	return "/tmp/mango-agent.sock"
}

func NewAgent() *Agent { return &Agent{path: agentSocketPath()} }

func (a *Agent) connect() error {
	c, err := net.DialTimeout("unix", a.path, 3*time.Second)
	if err != nil {
		return fmt.Errorf("connect %s: %w", a.path, err)
	}
	a.conn = c
	a.r = bufio.NewReader(c)
	return nil
}

func (a *Agent) Close() error {
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.conn != nil {
		err := a.conn.Close()
		a.conn = nil
		a.r = nil
		return err
	}
	return nil
}

// Call performs one JSON-RPC request and returns its result object.
func (a *Agent) Call(method string, params any) (json.RawMessage, error) {
	a.mu.Lock()
	defer a.mu.Unlock()

	if a.conn == nil {
		if err := a.connect(); err != nil {
			return nil, err
		}
	}

	a.nextID++
	req := map[string]any{"id": a.nextID, "method": method}
	if params != nil {
		req["params"] = params
	}
	payload, err := json.Marshal(req)
	if err != nil {
		return nil, err
	}

	_ = a.conn.SetWriteDeadline(time.Now().Add(10 * time.Second))
	if _, err := a.conn.Write(append(payload, '\n')); err != nil {
		a.conn.Close()
		a.conn = nil
		return nil, err
	}

	_ = a.conn.SetReadDeadline(time.Now().Add(60 * time.Second))
	line, err := a.r.ReadBytes('\n')
	if err != nil {
		a.conn.Close()
		a.conn = nil
		return nil, err
	}

	var resp agentResponse
	if err := json.Unmarshal(line, &resp); err != nil {
		return nil, fmt.Errorf("decode response: %w", err)
	}
	if !resp.OK {
		if resp.Error != nil {
			return nil, resp.Error
		}
		return nil, fmt.Errorf("agent returned an error")
	}
	return resp.Result, nil
}

// CallMap is a convenience wrapper returning a decoded map.
func (a *Agent) CallMap(method string, params any) (map[string]any, error) {
	raw, err := a.Call(method, params)
	if err != nil {
		return nil, err
	}
	out := map[string]any{}
	if len(raw) > 0 {
		if err := json.Unmarshal(raw, &out); err != nil {
			return nil, err
		}
	}
	return out, nil
}
