package main

import (
	"encoding/json"
	"fmt"
	"net"
	"os"
	"syscall"
	"time"
)

// CallWithFD performs a JSON-RPC request on a fresh connection and returns the
// result line plus an optional file descriptor received via SCM_RIGHTS.
func (a *Agent) CallWithFD(method string, params any) (json.RawMessage, *os.File, error) {
	conn, err := net.DialTimeout("unix", a.path, 3*time.Second)
	if err != nil {
		return nil, nil, fmt.Errorf("connect %s: %w", a.path, err)
	}
	defer conn.Close()

	req := map[string]any{"id": 1, "method": method}
	if params != nil {
		req["params"] = params
	}
	payload, err := json.Marshal(req)
	if err != nil {
		return nil, nil, err
	}

	_ = conn.SetWriteDeadline(time.Now().Add(10 * time.Second))
	if _, err := conn.Write(append(payload, '\n')); err != nil {
		return nil, nil, err
	}

	uc, ok := conn.(*net.UnixConn)
	if !ok {
		return nil, nil, fmt.Errorf("agent connection is not a unix socket")
	}

	_ = conn.SetReadDeadline(time.Now().Add(60 * time.Second))

	var line []byte
	var file *os.File
	buf := make([]byte, 64*1024)
	oob := make([]byte, syscall.CmsgSpace(4))
	for {
		n, oobn, _, _, err := uc.ReadMsgUnix(buf, oob)
		if err != nil {
			if file != nil {
				file.Close()
			}
			return nil, nil, err
		}
		if oobn > 0 && file == nil {
			cmsgs, err := syscall.ParseSocketControlMessage(oob[:oobn])
			if err == nil {
				for i := range cmsgs {
					fds, err := syscall.ParseUnixRights(&cmsgs[i])
					if err != nil || len(fds) == 0 {
						continue
					}
					file = os.NewFile(uintptr(fds[0]), "mango-capture")
					for _, extra := range fds[1:] {
						syscall.Close(extra)
					}
					break
				}
			}
		}
		line = append(line, buf[:n]...)
		idx := -1
		for i, b := range line {
			if b == '\n' {
				idx = i
				break
			}
		}
		if idx >= 0 {
			line = line[:idx]
			break
		}
	}
	var resp agentResponse
	if err := json.Unmarshal(line, &resp); err != nil {
		if file != nil {
			file.Close()
		}
		return nil, nil, fmt.Errorf("decode response: %w", err)
	}
	if !resp.OK {
		if file != nil {
			file.Close()
		}
		if resp.Error != nil {
			return nil, nil, resp.Error
		}
		return nil, nil, fmt.Errorf("agent returned an error")
	}
	return resp.Result, file, nil
}
