package main

import (
	"fmt"
	"os"
	"strconv"
	"strings"

	"github.com/godbus/dbus/v5"
)

const a11yRoot = dbus.ObjectPath("/org/a11y/atspi/accessible/root")

type a11yNode struct {
	service string
	path    dbus.ObjectPath
}

func openA11y() (*dbus.Conn, error) {
	sess, err := dbus.SessionBus()
	if err != nil {
		return nil, fmt.Errorf("session bus: %w", err)
	}
	var addr string
	obj := sess.Object("org.a11y.Bus", dbus.ObjectPath("/org/a11y/bus"))
	if err := obj.Call("org.a11y.Bus.GetAddress", 0).Store(&addr); err != nil {
		return nil, fmt.Errorf("a11y bus address: %w", err)
	}
	if addr == "" {
		return nil, fmt.Errorf("AT-SPI bus is not running")
	}
	conn, err := dbus.Dial(addr)
	if err != nil {
		return nil, fmt.Errorf("dial a11y bus: %w", err)
	}
	uid := strconv.Itoa(os.Getuid())
	if err := conn.Auth([]dbus.Auth{dbus.AuthExternal(uid)}); err != nil {
		conn.Close()
		return nil, fmt.Errorf("auth a11y bus: %w", err)
	}
	if err := conn.Hello(); err != nil {
		conn.Close()
		return nil, fmt.Errorf("hello a11y bus: %w", err)
	}
	return conn, nil
}

func a11yProp(conn *dbus.Conn, n a11yNode, iface, name string) (dbus.Variant, error) {
	obj := conn.Object(n.service, n.path)
	var v dbus.Variant
	err := obj.Call("org.freedesktop.DBus.Properties.Get", 0, iface, name).Store(&v)
	return v, err
}

func a11yString(conn *dbus.Conn, n a11yNode, iface, name string) string {
	v, err := a11yProp(conn, n, iface, name)
	if err != nil {
		return ""
	}
	if s, ok := v.Value().(string); ok {
		return s
	}
	return ""
}

func a11yInt(conn *dbus.Conn, n a11yNode, iface, name string) int {
	v, err := a11yProp(conn, n, iface, name)
	if err != nil {
		return 0
	}
	switch x := v.Value().(type) {
	case int:
		return x
	case int8:
		return int(x)
	case int16:
		return int(x)
	case int32:
		return int(x)
	case int64:
		return int(x)
	case uint8:
		return int(x)
	case uint16:
		return int(x)
	case uint32:
		return int(x)
	case uint64:
		return int(x)
	}
	return 0
}

func a11yChildren(conn *dbus.Conn, n a11yNode) []a11yNode {
	obj := conn.Object(n.service, n.path)
	// GetChildren is the reliable path: the registry root reports its
	// applications through this method and some toolkits do not implement
	// ChildCount/GetChildAtIndex consistently. Decode the a(so) result as
	// generic values because AT-SPI struct members are positional.
	var raw []interface{}
	if err := obj.Call("org.a11y.atspi.Accessible.GetChildren", 0).Store(&raw); err == nil {
		out := make([]a11yNode, 0, len(raw))
		for _, it := range raw {
			if ref, ok := a11yNodeFrom(it); ok {
				out = append(out, ref)
			}
		}
		if len(out) > 0 {
			return out
		}
	}
	count := a11yInt(conn, n, "org.a11y.atspi.Accessible", "ChildCount")
	if count <= 0 || count > 2000 {
		return nil
	}
	out := make([]a11yNode, 0, count)
	for i := 0; i < count; i++ {
		var ref []interface{}
		if err := obj.Call("org.a11y.atspi.Accessible.GetChildAtIndex", 0, i).Store(&ref); err != nil {
			continue
		}
		if n, ok := a11yNodeFrom(ref); ok {
			out = append(out, n)
		}
	}
	return out
}

func a11yNodeFrom(it any) (a11yNode, bool) {
	pair, ok := it.([]interface{})
	if !ok || len(pair) < 2 {
		return a11yNode{}, false
	}
	name, _ := pair[0].(string)
	path, _ := pair[1].(dbus.ObjectPath)
	if name == "" || path == "" {
		return a11yNode{}, false
	}
	return a11yNode{service: name, path: path}, true
}

func a11yRole(conn *dbus.Conn, n a11yNode) uint32 {
	obj := conn.Object(n.service, n.path)
	var role uint32
	if err := obj.Call("org.a11y.atspi.Accessible.GetRole", 0).Store(&role); err != nil {
		return 0
	}
	return role
}

func a11yExtents(conn *dbus.Conn, n a11yNode) (int, int, int, int) {
	obj := conn.Object(n.service, n.path)
	// Wayland clients do not know their global position, so SCREEN extents are
	// always 0,0. WINDOW (coordType 1) returns window-relative logical coords,
	// which is what click_element feeds back together with window_id.
	// GetExtents returns a single (iiii) struct, so decode it generically
	// instead of asking for four separate destinations.
	var raw []interface{}
	if err := obj.Call("org.a11y.atspi.Component.GetExtents", 0, uint32(1)).Store(&raw); err != nil || len(raw) < 4 {
		return 0, 0, 0, 0
	}
	val := func(v any) int {
		switch x := v.(type) {
		case int:
			return x
		case int32:
			return int(x)
		case int64:
			return int(x)
		case uint32:
			return int(x)
		}
		return 0
	}
	return val(raw[0]), val(raw[1]), val(raw[2]), val(raw[3])
}

func (s *Server) windowInfo(wid int) map[string]any {
	m, err := s.agent.CallMap("list_windows", nil)
	if err != nil {
		return nil
	}
	wins, _ := m["windows"].([]any)
	for _, wv := range wins {
		w, _ := wv.(map[string]any)
		if idf, ok := w["id"].(float64); ok && int(idf) == wid {
			return w
		}
	}
	return nil
}

func a11yRoleName(role uint32) string {
	names := map[uint32]string{
		0: "invalid", 1: "accelerator_label", 2: "alert", 3: "animation",
		4: "arrow", 5: "calendar", 6: "canvas", 7: "check_box",
		8: "check_menu_item", 9: "color_chooser", 10: "column_header",
		11: "combo_box", 12: "date_editor", 13: "desktop_icon",
		14: "desktop_frame", 15: "dial", 16: "dialog", 17: "directory_pane",
		18: "drawing_area", 19: "file_chooser", 20: "filler",
		21: "focus_traversable", 22: "font_chooser", 23: "frame",
		24: "glass_pane", 25: "html_container", 26: "icon", 27: "image",
		28: "internal_frame", 29: "label", 30: "layered_pane", 31: "list",
		32: "list_item", 33: "menu", 34: "menu_bar", 35: "menu_item",
		36: "option_pane", 37: "page_tab", 38: "page_tab_list", 39: "panel",
		40: "password_text", 41: "popup_menu", 42: "progress_bar",
		43: "button", 44: "radio_button", 45: "radio_menu_item",
		46: "root_pane", 47: "row_header", 48: "scroll_bar",
		49: "scroll_pane", 50: "separator", 51: "slider", 52: "spin_button",
		53: "split_pane", 54: "status_bar", 55: "table", 56: "table_cell",
		57: "table_column_header", 58: "table_row_header",
		59: "tearoff_menu_item", 60: "terminal", 61: "text",
		62: "toggle_button", 63: "tool_bar", 64: "tool_tip", 65: "tree",
		66: "tree_table", 67: "unknown", 68: "viewport", 69: "window",
		70: "extended", 71: "header", 72: "footer", 73: "paragraph",
		74: "ruler", 75: "application", 76: "autocomplete", 77: "editbar",
		78: "embedded", 79: "entry", 80: "chart", 81: "caption",
		82: "document_frame", 83: "heading", 84: "page", 85: "section",
		86: "redundant_object", 87: "form", 88: "link",
		89: "input_method_window", 90: "table_row", 91: "tree_item",
		92: "document_spreadsheet", 93: "document_presentation",
		94: "document_text", 95: "document_web", 96: "document_email",
		97: "comment", 98: "list_box", 99: "grouping", 100: "image_map",
		101: "notification", 102: "info_bar", 103: "level_bar",
		104: "title_bar", 105: "block_quote", 106: "audio", 107: "video",
		108: "definition", 109: "article", 110: "landmark", 111: "log",
		112: "marquee", 113: "math", 114: "rating", 115: "timer",
		116: "static", 117: "math_fraction", 118: "math_root",
		119: "subscript", 120: "superscript", 121: "description_list",
		122: "description_term", 123: "description_value", 124: "footnote",
		125: "content_deletion", 126: "content_insertion", 127: "mark",
		128: "suggestion", 129: "push_button_menu",
	}
	if n, ok := names[role]; ok {
		return n
	}
	return fmt.Sprintf("role-%d", role)
}

func findApp(conn *dbus.Conn, pid int, title, appid string) (a11yNode, bool) {
	root := a11yNode{service: "org.a11y.atspi.Registry", path: a11yRoot}
	apps := a11yChildren(conn, root)
	for _, app := range apps {
		if pid > 0 && a11yPID(conn, app.service) == pid {
			return app, true
		}
	}
	for _, app := range apps {
		name := a11yString(conn, app, "org.a11y.atspi.Accessible", "Name")
		if title != "" && lowerContains(name, title) {
			return app, true
		}
		if appidMatches(name, appid) {
			return app, true
		}
	}
	return a11yNode{}, false
}

// a11yPID resolves the process id behind an AT-SPI app's unique bus name.
func a11yPID(conn *dbus.Conn, service string) int {
	var pid uint32
	if err := conn.BusObject().Call(
		"org.freedesktop.DBus.GetConnectionUnixProcessID", 0, service).Store(&pid); err != nil {
		return 0
	}
	return int(pid)
}

func appidMatches(name, appid string) bool {
	if name == "" || appid == "" {
		return false
	}
	n, a := strings.ToLower(name), strings.ToLower(appid)
	if strings.Contains(a, n) || strings.Contains(n, a) {
		return true
	}
	if i := strings.LastIndex(a, "."); i >= 0 && a[i+1:] == n {
		return true
	}
	return false
}

func a11yAppNames(conn *dbus.Conn) []string {
	root := a11yNode{service: "org.a11y.atspi.Registry", path: a11yRoot}
	names := []string{}
	for _, app := range a11yChildren(conn, root) {
		if name := a11yString(conn, app, "org.a11y.atspi.Accessible", "Name"); name != "" {
			names = append(names, name)
		}
	}
	return names
}

func (s *Server) traverse(conn *dbus.Conn, n a11yNode, depth, maxDepth, window int, locked []map[string]any, out *[]Element) {
	if depth > maxDepth {
		return
	}
	name := a11yString(conn, n, "org.a11y.atspi.Accessible", "Name")
	role := a11yRole(conn, n)
	x, y, w, h := a11yExtents(conn, n)
	if depth == 1 {
		for _, lw := range locked {
			if nodeMatchesWindow(name, x, y, w, h, lw) {
				return
			}
		}
	}
	if name != "" && w > 0 && h > 0 {
		el := Element{Name: name, Role: a11yRoleName(role), X: x, Y: y, W: w, H: h,
			Enabled: true, window: window, service: n.service, path: string(n.path)}
		el = s.storeElement(el)
		*out = append(*out, el)
	}
	for _, ch := range a11yChildren(conn, n) {
		s.traverse(conn, ch, depth+1, maxDepth, window, locked, out)
	}
}

func (s *Server) a11yElements(wid, maxDepth int) ([]Element, error) {
	win := s.windowInfo(wid)
	if win == nil {
		return nil, fmt.Errorf("window %d not found", wid)
	}
	if agentLocked(win) {
		return nil, fmt.Errorf("ERR_AGENT_LOCKED: window %d is protected by the human agent lock", wid)
	}
	pid := 0
	if f, ok := win["pid"].(float64); ok {
		pid = int(f)
	}
	locked := s.lockedSiblings(pid, wid)
	title, _ := win["title"].(string)
	appid, _ := win["appid"].(string)
	conn, err := openA11y()
	if err != nil {
		return nil, err
	}
	defer conn.Close()
	app, ok := findApp(conn, pid, title, appid)
	if !ok {
		names := a11yAppNames(conn)
		if len(names) == 0 {
			return nil, fmt.Errorf("AT-SPI registry exposed no applications: the accessibility bus looks disabled or unreachable (check DBUS_SESSION_BUS_ADDRESS/AT_SPI_BUS_ADDRESS and org.a11y.Status.IsEnabled)")
		}
		return nil, fmt.Errorf("no AT-SPI app matched pid=%d title=%q appid=%q; registered apps: %s", pid, title, appid, strings.Join(names, ", "))
	}
	out := []Element{}
	s.traverse(conn, app, 0, maxDepth, wid, locked, &out)
	return out, nil
}

func (s *Server) a11yText(wid int) (string, error) {
	els, err := s.a11yElements(wid, 8)
	if err != nil {
		return "", err
	}
	parts := []string{}
	for _, e := range els {
		if e.Text != "" {
			parts = append(parts, e.Text)
		} else if e.Name != "" {
			parts = append(parts, e.Name)
		}
	}
	return strings.Join(parts, "\n"), nil
}

func (s *Server) a11yFind(wid int, needle string) (Element, bool) {
	els, err := s.a11yElements(wid, 10)
	if err != nil {
		return Element{}, false
	}
	for _, e := range els {
		if lowerContains(e.Name, needle) || lowerContains(e.Text, needle) {
			return e, true
		}
	}
	return Element{}, false
}
