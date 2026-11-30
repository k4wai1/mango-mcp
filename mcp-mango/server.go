package main

import (
	"encoding/json"
	"fmt"
	"io"
	"sort"
)

type Content struct {
	Type     string `json:"type"`
	Text     string `json:"text,omitempty"`
	Data     string `json:"data,omitempty"`
	MimeType string `json:"mimeType,omitempty"`
}

type ToolResult struct {
	Content []Content `json:"content"`
	IsError bool      `json:"isError"`
}

type Tool struct {
	Name        string                                        `json:"name"`
	Description string                                        `json:"description"`
	InputSchema map[string]any                                `json:"inputSchema"`
	Handler     func(args map[string]any) (ToolResult, error) `json:"-"`
}

type Server struct {
	agent *Agent
	tools map[string]*Tool
	caps  *captureRegistry
}

func NewServer(agent *Agent) *Server {
	s := &Server{agent: agent, tools: map[string]*Tool{}, caps: newCaptureRegistry()}
	s.registerTools()
	return s
}

func (s *Server) Handle(line []byte, out io.Writer) {
	var req rpcRequest
	if err := json.Unmarshal(line, &req); err != nil {
		s.write(out, rpcResponse{JSONRPC: "2.0", Error: &rpcError{Code: -32700, Message: "parse error"}})
		return
	}
	isNotification := len(req.ID) == 0 || string(req.ID) == "null"
	if isNotification {
		return
	}
	resp := rpcResponse{JSONRPC: "2.0", ID: req.ID}
	switch req.Method {
	case "initialize":
		resp.Result = s.initialize()
	case "ping":
		resp.Result = map[string]any{}
	case "tools/list":
		resp.Result = s.listTools()
	case "tools/call":
		resp.Result, resp.Error = s.callTool(req.Params)
	default:
		resp.Error = &rpcError{Code: -32601, Message: "method not found: " + req.Method}
	}
	s.write(out, resp)
}

func (s *Server) write(out io.Writer, resp rpcResponse) {
	b, err := json.Marshal(resp)
	if err != nil {
		fmt.Fprintf(out, "{\"jsonrpc\":\"2.0\",\"error\":{\"code\":-32603,\"message\":\"marshal\"}}\n")
		return
	}
	out.Write(b)
	out.Write([]byte{'\n'})
}

func (s *Server) initialize() map[string]any {
	return map[string]any{
		"protocolVersion": "2024-11-05",
		"capabilities":    map[string]any{"tools": map[string]any{"listChanged": false}},
		"serverInfo":      map[string]any{"name": "mcp-mango", "version": serverVersion},
		"instructions":    "Control a MangoWC Wayland session. Use desktop_state/list_windows first, then window_action, mouse_action/keyboard_action and capture_screen. Windows protected with agent_locked are read-only and are painted black in captures.",
	}
}

func (s *Server) listTools() map[string]any {
	list := make([]*Tool, 0, len(s.tools))
	for _, t := range s.tools {
		list = append(list, t)
	}
	sort.Slice(list, func(i, j int) bool { return list[i].Name < list[j].Name })
	return map[string]any{"tools": list}
}

func (s *Server) callTool(params json.RawMessage) (any, *rpcError) {
	var p struct {
		Name      string         `json:"name"`
		Arguments map[string]any `json:"arguments"`
	}
	if err := json.Unmarshal(params, &p); err != nil {
		return nil, &rpcError{Code: -32602, Message: "invalid params"}
	}
	t := s.tools[p.Name]
	if t == nil {
		return nil, &rpcError{Code: -32602, Message: "unknown tool: " + p.Name}
	}
	if p.Arguments == nil {
		p.Arguments = map[string]any{}
	}
	res, err := t.Handler(p.Arguments)
	if err != nil {
		res = ToolResult{Content: []Content{{Type: "text", Text: err.Error()}}, IsError: true}
	}
	return res, nil
}
