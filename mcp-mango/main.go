package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"io"
	"os"
)

type rpcRequest struct {
	JSONRPC string          `json:"jsonrpc"`
	ID      json.RawMessage `json:"id"`
	Method  string          `json:"method"`
	Params  json.RawMessage `json:"params"`
}

type rpcError struct {
	Code    int    `json:"code"`
	Message string `json:"message"`
}

type rpcResponse struct {
	JSONRPC string          `json:"jsonrpc"`
	ID      json.RawMessage `json:"id,omitempty"`
	Result  any             `json:"result,omitempty"`
	Error   *rpcError       `json:"error,omitempty"`
}

const serverVersion = "1.02.0.19.22"

func main() {
	agent := NewAgent()
	defer agent.Close()
	srv := NewServer(agent)

	in := bufio.NewReaderSize(os.Stdin, 4<<20)
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()

	for {
		line, err := in.ReadBytes('\n')
		if len(line) > 0 {
			srv.Handle(line, out)
			out.Flush()
		}
		if err != nil {
			if err != io.EOF {
				fmt.Fprintf(os.Stderr, "mcp-mango: read: %v\n", err)
			}
			return
		}
	}
}
