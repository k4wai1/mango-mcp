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

func a11yUint(conn *dbus.Conn, n a11yNode, iface, name string) uint32 {
	v, err := a11yProp(conn, n, iface, name)
	if err != nil {
		return 0
	}
	if u, ok := v.Value().(uint32); ok {
		return u
	}
	return 0
}

type a11yRef struct {
	Name string
	Path dbus.ObjectPath
}

func a11yChildren(conn *dbus.Conn, n a11yNode) []a11yNode {
	count := int(a11yUint(conn, n, "org.a11y.atspi.Accessible", "ChildCount"))
	if count <= 0 || count > 2000 {
		return nil
	}
	out := make([]a11yNode, 0, count)
	obj := conn.Object(n.service, n.path)
	for i := 0; i < count; i++ {
		var ref a11yRef
		if err := obj.Call("org.a11y.atspi.Accessible.GetChildAtIndex", 0, i).Store(&ref); err != nil {
			continue
		}
		if ref.Name == "" || ref.Path == "" {
			continue
		}
		out = append(out, a11yNode{service: ref.Name, path: ref.Path})
	}
	return out
}

func a11yExtents(conn *dbus.Conn, n a11yNode) (int, int, int, int) {
	obj := conn.Object(n.service, n.path)
	var x, y, w, h int32
	if err := obj.Call("org.a11y.atspi.Component.GetExtents", 0, uint32(0)).Store(&x, &y, &w, &h); err != nil {
		return 0, 0, 0, 0
	}
	return int(x), int(y), int(w), int(h)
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
		8: "checkbox", 12: "combobox", 28: "image", 30: "label",
		32: "list", 33: "listitem", 34: "menu", 36: "menuitem",
		38: "tab", 39: "tablist", 40: "panel", 41: "password",
		43: "progressbar", 44: "button", 45: "radiobutton",
		46: "radiomenuitem", 52: "slider", 53: "spinbutton",
		56: "table", 57: "tablecell", 61: "terminal", 62: "text",
		63: "togglebutton", 64: "toolbar", 65: "tooltip", 66: "tree",
		70: "window", 79: "entry", 88: "link", 98: "listbox",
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
		if pid > 0 && int(a11yUint(conn, app, "org.a11y.atspi.Application", "Id")) == pid {
			return app, true
		}
	}
	for _, app := range apps {
		name := a11yString(conn, app, "org.a11y.atspi.Accessible", "Name")
		if title != "" && lowerContains(name, title) {
			return app, true
		}
		if appid != "" && lowerContains(name, appid) {
			return app, true
		}
	}
	return a11yNode{}, false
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

func (s *Server) traverse(conn *dbus.Conn, n a11yNode, depth, maxDepth int, out *[]Element) {
	if depth > maxDepth {
		return
	}
	name := a11yString(conn, n, "org.a11y.atspi.Accessible", "Name")
	role := a11yUint(conn, n, "org.a11y.atspi.Accessible", "Role")
	x, y, w, h := a11yExtents(conn, n)
	if name != "" && w > 0 && h > 0 {
		el := Element{Name: name, Role: a11yRoleName(role), X: x, Y: y, W: w, H: h,
			Enabled: true, service: n.service, path: string(n.path)}
		el = s.storeElement(el)
		*out = append(*out, el)
	}
	for _, ch := range a11yChildren(conn, n) {
		s.traverse(conn, ch, depth+1, maxDepth, out)
	}
}

func (s *Server) a11yElements(wid, maxDepth int) ([]Element, error) {
	win := s.windowInfo(wid)
	if win == nil {
		return nil, fmt.Errorf("window %d not found", wid)
	}
	pid := 0
	if f, ok := win["pid"].(float64); ok {
		pid = int(f)
	}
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
	s.traverse(conn, app, 0, maxDepth, &out)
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
