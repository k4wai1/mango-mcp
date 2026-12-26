#define _GNU_SOURCE

#include "mango/agent/agent.h"

#include "mango/animation/client.h"
#include "mango/common/log.h"
#include "mango/common/server.h"
#include "mango/config/parse.h"
#include "mango/dispatch/bind.h"
#include "mango/ext-protocol/text-input.h"
#include "mango/input/keyboard.h"
#include "mango/input/pointer.h"
#include "mango/ipc/ipc.h"
#include "mango/layout/arrange.h"
#include "mango/layout/layout.h"
#include "mango/manage/client.h"
#include "mango/manage/misc.h"
#include "mango/manage/monitor.h"

#include <cjson/cJSON.h>
#include <drm_fourcc.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/input-event-codes.h>
#include <linux/memfd.h>
#include <math.h>
#include <regex.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/uio.h>
#include <sys/un.h>
#include <time.h>
#include <unistd.h>
#include <wayland-server-protocol.h>
#include <wlr/interfaces/wlr_keyboard.h>
#include <wlr/render/allocator.h>
#include <wlr/render/drm_format_set.h>
#include <wlr/render/swapchain.h>
#include <wlr/render/wlr_renderer.h>
#include <wlr/render/wlr_texture.h>
#include <wlr/types/wlr_buffer.h>
#include <wlr/types/wlr_cursor.h>
#include <wlr/types/wlr_output.h>
#include <wlr/types/wlr_scene.h>
#include <wlr/types/wlr_seat.h>
#include <xkbcommon/xkbcommon-keysyms.h>
#include <xkbcommon/xkbcommon.h>

#define AGENT_SOCKET_NAME "mango-agent.sock"
#define AGENT_MAX_REQUEST (1024 * 1024)

struct agent_client {
	struct wl_list link;
	int fd;
	struct wl_event_source *source;
	char *buf;
	size_t len;
	size_t cap;
};

static int agent_fd = -1;
static char agent_path[108];
static struct wl_event_source *agent_source;
static struct wl_event_loop *agent_loop;
static struct wl_list agent_clients;
static unsigned agent_capture_seq;

/* ------------------------------------------------------------------------- */
/* Small JSON helpers                                                        */
/* ------------------------------------------------------------------------- */

static const char *jstr(cJSON *obj, const char *key) {
	cJSON *item = cJSON_GetObjectItemCaseSensitive(obj, key);
	return cJSON_IsString(item) ? item->valuestring : NULL;
}

static double jnum(cJSON *obj, const char *key, double def) {
	cJSON *item = cJSON_GetObjectItemCaseSensitive(obj, key);
	return cJSON_IsNumber(item) ? item->valuedouble : def;
}

static int jint(cJSON *obj, const char *key, int def) {
	cJSON *item = cJSON_GetObjectItemCaseSensitive(obj, key);
	return cJSON_IsNumber(item) ? item->valueint : def;
}

static bool jbool(cJSON *obj, const char *key, bool def) {
	cJSON *item = cJSON_GetObjectItemCaseSensitive(obj, key);
	return cJSON_IsBool(item) ? cJSON_IsTrue(item) : def;
}

static cJSON *agent_response(cJSON *req) {
	cJSON *resp = cJSON_CreateObject();
	cJSON *id = cJSON_GetObjectItemCaseSensitive(req, "id");
	if (id)
		cJSON_AddItemToObject(resp, "id", cJSON_Duplicate(id, 1));
	return resp;
}

static void agent_ok(cJSON *resp, cJSON *result) {
	cJSON_AddBoolToObject(resp, "ok", true);
	if (result)
		cJSON_AddItemToObject(resp, "result", result);
}

static void agent_error(cJSON *resp, const char *code, const char *message) {
	cJSON_AddBoolToObject(resp, "ok", false);
	cJSON *err = cJSON_CreateObject();
	cJSON_AddStringToObject(err, "code", code);
	cJSON_AddStringToObject(err, "message", message);
	cJSON_AddItemToObject(resp, "error", err);
}

static uint32_t agent_now_ms(void) {
	struct timespec ts;
	clock_gettime(CLOCK_MONOTONIC, &ts);
	return (uint32_t)(ts.tv_sec * 1000ull + ts.tv_nsec / 1000000ull);
}

/* ------------------------------------------------------------------------- */
/* Socket plumbing                                                           */
/* ------------------------------------------------------------------------- */

static void agent_send_json(int fd, cJSON *obj) {
	char *raw = cJSON_PrintUnformatted(obj);
	if (!raw)
		return;
	size_t len = strlen(raw);
	char *out = malloc(len + 2);
	if (!out) {
		free(raw);
		return;
	}
	memcpy(out, raw, len);
	out[len] = '\n';
	out[len + 1] = '\0';
	free(raw);

	size_t off = 0;
	while (off < len + 1) {
		ssize_t n = send(fd, out + off, len + 1 - off, MSG_NOSIGNAL);
		if (n < 0) {
			if (errno == EINTR)
				continue;
			break;
		}
		off += (size_t)n;
	}
	free(out);
}

static void agent_send_json_fd(int fd, cJSON *obj, int pass_fd) {
	char *raw = cJSON_PrintUnformatted(obj);
	if (!raw)
		return;
	size_t len = strlen(raw);
	char *out = malloc(len + 2);
	if (!out) {
		free(raw);
		return;
	}
	memcpy(out, raw, len);
	out[len] = '\n';
	out[len + 1] = '\0';
	free(raw);

	struct iovec iov = {
		.iov_base = out,
		.iov_len = len + 1,
	};
	char ctrl[CMSG_SPACE(sizeof(int))];
	memset(ctrl, 0, sizeof(ctrl));
	struct msghdr msg = {
		.msg_iov = &iov,
		.msg_iovlen = 1,
		.msg_control = ctrl,
		.msg_controllen = sizeof(ctrl),
	};
	struct cmsghdr *cmsg = CMSG_FIRSTHDR(&msg);
	cmsg->cmsg_level = SOL_SOCKET;
	cmsg->cmsg_type = SCM_RIGHTS;
	cmsg->cmsg_len = CMSG_LEN(sizeof(int));
	memcpy(CMSG_DATA(cmsg), &pass_fd, sizeof(int));

	size_t off = 0;
	bool sent_fd = false;
	while (off < len + 1) {
		if (!sent_fd) {
			ssize_t n = sendmsg(fd, &msg, MSG_NOSIGNAL);
			if (n < 0) {
				if (errno == EINTR || errno == EAGAIN ||
					errno == EWOULDBLOCK)
					continue;
				break;
			}
			off += (size_t)n;
			sent_fd = true;
		} else {
			ssize_t n = send(fd, out + off, len + 1 - off, MSG_NOSIGNAL);
			if (n < 0) {
				if (errno == EINTR)
					continue;
				break;
			}
			off += (size_t)n;
		}
	}
	free(out);
}

static void agent_client_destroy(struct agent_client *ac) {
	if (!ac)
		return;
	wl_list_remove(&ac->link);
	if (ac->source)
		wl_event_source_remove(ac->source);
	if (ac->fd >= 0)
		close(ac->fd);
	free(ac->buf);
	free(ac);
}

/* ------------------------------------------------------------------------- */
/* Lookup helpers                                                            */
/* ------------------------------------------------------------------------- */

static Client *agent_client_by_id(int id) {
	Client *c;
	wl_list_for_each(c, &server.clients, link) {
		if ((int)c->id == id)
			return c;
	}
	return NULL;
}

bool agent_client_is_locked(const struct Client *c) {
	return c && c->agent_locked;
}

void agent_apply_lock_rules(Client *c) {
	if (!c || !config.agentlock_rules || config.agentlock_rules_count <= 0)
		return;

	const char *appid = client_get_appid(c);
	const char *title = client_get_title(c);

	for (int32_t i = 0; i < config.agentlock_rules_count; i++) {
		ConfigAgentLockRule *rule = &config.agentlock_rules[i];
		const char *haystack = rule->match_title ? title : appid;
		if (!haystack || *haystack == '\0')
			continue;

		regex_t re;
		if (regcomp(&re, rule->pattern, REG_EXTENDED | REG_NOSUB | REG_ICASE) !=
			0) {
			mango_error(false, WLR_ERROR,
						"Invalid agentlockrule regex: %s\n",
						rule->pattern);
			continue;
		}
		if (regexec(&re, haystack, 0, NULL, 0) == 0) {
			c->agent_locked = true;
			regfree(&re);
			return;
		}
		regfree(&re);
	}
}

/* ------------------------------------------------------------------------- */
/* State / window / workspace commands                                       */
/* ------------------------------------------------------------------------- */

static cJSON *agent_build_state(void) {
	cJSON *result = cJSON_CreateObject();
	cJSON *monitors = cJSON_AddArrayToObject(result, "monitors");
	Monitor *m;
	wl_list_for_each(m, &server.monitors, link) {
		if (!m->wlr_output)
			continue;
		cJSON *mon = cJSON_CreateObject();
		cJSON_AddStringToObject(mon, "name", m->wlr_output->name);
		cJSON_AddBoolToObject(mon, "focused", m == server.selected_monitor);
		cJSON_AddNumberToObject(mon, "x", m->m.x);
		cJSON_AddNumberToObject(mon, "y", m->m.y);
		cJSON_AddNumberToObject(mon, "width", m->m.width);
		cJSON_AddNumberToObject(mon, "height", m->m.height);
		cJSON_AddNumberToObject(mon, "scale", m->wlr_output->scale);
		cJSON_AddItemToObject(mon, "active_tags", monitor_active_tags(m));
		const Layout *layout = m->pertag->ltidxs[get_mon_curtag(m)];
		cJSON_AddStringToObject(mon, "layout", layout ? layout->name : "");
		cJSON_AddItemToArray(monitors, mon);
	}

	cJSON *cursor = cJSON_CreateObject();
	cJSON_AddNumberToObject(cursor, "x", server.cursor->x);
	cJSON_AddNumberToObject(cursor, "y", server.cursor->y);
	cJSON_AddItemToObject(result, "cursor", cursor);

	int focused_id = -1;
	if (server.selected_monitor && server.selected_monitor->sel)
		focused_id = (int)server.selected_monitor->sel->id;
	cJSON_AddNumberToObject(result, "focused_id", focused_id);
	cJSON_AddStringToObject(
		result, "selected_monitor",
		server.selected_monitor ? server.selected_monitor->wlr_output->name : "");
	cJSON_AddNumberToObject(result, "tagmask", server.tagmask);
	cJSON_AddStringToObject(result, "keymode", server.key_mode.mode);

	struct wlr_surface *kf = server.seat->keyboard_state.focused_surface;
	cJSON_AddBoolToObject(result, "keyboard_focus", kf != NULL);
	int kf_id = -1;
	if (kf) {
		Client *kc;
		wl_list_for_each(kc, &server.clients, link) {
			if (client_surface(kc) == kf) {
				kf_id = (int)kc->id;
				break;
			}
		}
	}
	cJSON_AddNumberToObject(result, "keyboard_focus_id", kf_id);
	return result;
}

static cJSON *agent_build_window_list(void) {
	cJSON *result = cJSON_CreateObject();
	cJSON *windows = cJSON_AddArrayToObject(result, "windows");
	Client *c;
	wl_list_for_each(c, &server.clients, link) {
		cJSON_AddItemToArray(windows, build_client_json(c));
	}
	return result;
}

static bool agent_locked_result(cJSON *resp, Client *c) {
	if (c && c->agent_locked) {
		agent_error(resp, "ERR_AGENT_LOCKED",
					"window is protected by the human agent lock");
		return true;
	}
	return false;
}

/*
 * Keep a floating window inside its monitor so an agent cannot push it off
 * screen (which also breaks window captures that crop by monitor).
 */
static void agent_clamp_to_monitor(Client *c, struct wlr_box *box) {
	if (!c->mon)
		return;
	struct wlr_box mon = c->mon->m;
	if (box->width > mon.width)
		box->width = mon.width;
	if (box->height > mon.height)
		box->height = mon.height;
	if (box->x < mon.x)
		box->x = mon.x;
	if (box->y < mon.y)
		box->y = mon.y;
	if (box->x + box->width > mon.x + mon.width)
		box->x = mon.x + mon.width - box->width;
	if (box->y + box->height > mon.y + mon.height)
		box->y = mon.y + mon.height - box->height;
}

static cJSON *agent_do_window_action(cJSON *params, cJSON *resp, bool *locked) {
	int id = jint(params, "id", -1);
	const char *action = jstr(params, "action");
	if (!action) {
		agent_error(resp, "ERR_INVALID_PARAMS", "missing action");
		return NULL;
	}

	Client *c = agent_client_by_id(id);
	if (!c) {
		agent_error(resp, "ERR_NO_WINDOW", "window not found");
		return NULL;
	}

	/* Every action that touches a protected window is refused. */
	if (agent_locked_result(resp, c)) {
		*locked = true;
		return NULL;
	}

	if (strcmp(action, "focus") == 0) {
		set_selected_monitor(c->mon);
		client_focus(c, (FocusOpts){.lift = true});
	} else if (strcmp(action, "close") == 0) {
		kill_client(&(Arg){.tc = c});
	} else if (strcmp(action, "minimize") == 0) {
		minimize_window(&(Arg){.tc = c});
	} else if (strcmp(action, "restore_minimized") == 0) {
		restore_minimized(&(Arg){.tc = c});
	} else if (strcmp(action, "maximize") == 0) {
		toggle_maximize_screen(&(Arg){.tc = c});
	} else if (strcmp(action, "fullscreen") == 0) {
		toggle_fullscreen(&(Arg){.tc = c});
	} else if (strcmp(action, "toggle_floating") == 0) {
		toggle_floating(&(Arg){.tc = c});
	} else if (strcmp(action, "move") == 0) {
		if (!c->isfloating)
			client_set_floating(c, 1, true);
		struct wlr_box box = c->geom;
		box.x = jint(params, "x", box.x);
		box.y = jint(params, "y", box.y);
		if (jbool(params, "clamp", true))
			agent_clamp_to_monitor(c, &box);
		c->float_geom = box;
		resize(c, box, (ResizeOpts){.interact = 1});
	} else if (strcmp(action, "resize") == 0) {
		if (!c->isfloating)
			client_set_floating(c, 1, true);
		struct wlr_box box = c->geom;
		box.width = jint(params, "width", box.width);
		box.height = jint(params, "height", box.height);
		if (box.width < 1)
			box.width = 1;
		if (box.height < 1)
			box.height = 1;
		if (jbool(params, "clamp", true))
			agent_clamp_to_monitor(c, &box);
		c->float_geom = box;
		resize(c, box, (ResizeOpts){.interact = 1});
	} else if (strcmp(action, "move_to_tag") == 0) {
		int tag = jint(params, "tag", 0);
		if (tag < 1 || tag > 32) {
			agent_error(resp, "ERR_INVALID_PARAMS", "tag out of range");
			return NULL;
		}
		tag_client(&(Arg){.ui = 1u << (tag - 1)}, c);
	} else {
		agent_error(resp, "ERR_UNKNOWN_ACTION", "unknown window action");
		return NULL;
	}

	cJSON *result = cJSON_CreateObject();
	cJSON_AddNumberToObject(result, "id", c->id);
	cJSON_AddStringToObject(result, "action", action);
	return result;
}

static cJSON *agent_do_workspace_action(cJSON *params, cJSON *resp) {
	const char *action = jstr(params, "action");
	if (!action) {
		agent_error(resp, "ERR_INVALID_PARAMS", "missing action");
		return NULL;
	}

	if (strcmp(action, "switch_tag") == 0) {
		int tag = jint(params, "tag", 0);
		if (!server.selected_monitor || tag < 1 || tag > 32) {
			agent_error(resp, "ERR_INVALID_PARAMS", "invalid tag");
			return NULL;
		}
		client_switch_view(&(Arg){.ui = 1u << (tag - 1)}, true);
	} else if (strcmp(action, "set_layout") == 0) {
		const char *layout = jstr(params, "layout");
		if (!layout) {
			agent_error(resp, "ERR_INVALID_PARAMS", "missing layout");
			return NULL;
		}
		set_layout(&(Arg){.v = (char *)layout});
	} else if (strcmp(action, "exec") == 0) {
		/* Opt-in escape hatch, disabled by default: the agent may only spawn
		 * commands when the compositor environment explicitly allows it. */
		const char *allow_exec = getenv("MANGO_ALLOW_EXEC");
		if (!allow_exec || strcmp(allow_exec, "1") != 0) {
			agent_error(resp, "ERR_EXEC_DISABLED",
						"workspace_action exec is disabled; set "
						"MANGO_ALLOW_EXEC=1 in the compositor environment "
						"to enable it");
			return NULL;
		}
		const char *cmd = jstr(params, "cmd");
		if (!cmd || !*cmd) {
			agent_error(resp, "ERR_INVALID_PARAMS", "missing cmd");
			return NULL;
		}
		spawn_shell(&(Arg){.v = (char *)cmd});
	} else if (strcmp(action, "swap") == 0 ||
			   strcmp(action, "reorder") == 0) {
		Client *c1 = agent_client_by_id(jint(params, "id1", -1));
		Client *c2 = agent_client_by_id(jint(params, "id2", -1));
		if (!c1 || !c2) {
			agent_error(resp, "ERR_NO_WINDOW", "window not found");
			return NULL;
		}
		if (c1->agent_locked || c2->agent_locked) {
			agent_error(resp, "ERR_AGENT_LOCKED",
						"window is protected by the human agent lock");
			return NULL;
		}
		client_exchange(c1, c2);
	} else if (strcmp(action, "focus_monitor") == 0) {
		const char *name = jstr(params, "monitor");
		Monitor *m;
		bool found = false;
		wl_list_for_each(m, &server.monitors, link) {
			if (name && m->wlr_output &&
				strcmp(m->wlr_output->name, name) == 0) {
				set_selected_monitor(m);
				client_focus(client_focus_top(m), (FocusOpts){.lift = true});
				found = true;
				break;
			}
		}
		if (!found) {
			agent_error(resp, "ERR_NO_MONITOR", "monitor not found");
			return NULL;
		}
	} else {
		agent_error(resp, "ERR_UNKNOWN_ACTION", "unknown workspace action");
		return NULL;
	}

	cJSON *result = cJSON_CreateObject();
	cJSON_AddStringToObject(result, "action", action);
	return result;
}

static cJSON *agent_build_lock_status(void) {
	cJSON *result = cJSON_CreateObject();
	cJSON *locked = cJSON_AddArrayToObject(result, "locked");
	Client *c;
	int count = 0;
	wl_list_for_each(c, &server.clients, link) {
		if (!c->agent_locked)
			continue;
		cJSON *w = cJSON_CreateObject();
		cJSON_AddNumberToObject(w, "id", c->id);
		cJSON_AddNumberToObject(w, "pid", c->pid);
		cJSON_AddStringToObject(w, "appid", client_get_appid(c));
		cJSON_AddStringToObject(w, "title", client_get_title(c));
		cJSON_AddNumberToObject(w, "x", c->geom.x);
		cJSON_AddNumberToObject(w, "y", c->geom.y);
		cJSON_AddNumberToObject(w, "width", c->geom.width);
		cJSON_AddNumberToObject(w, "height", c->geom.height);
		cJSON_AddStringToObject(
			w, "monitor", c->mon ? c->mon->wlr_output->name : "");
		cJSON_AddItemToArray(locked, w);
		count++;
	}
	cJSON_AddNumberToObject(result, "count", count);
	return result;
}

/* ------------------------------------------------------------------------- */
/* Pointer injection                                                         */
/* ------------------------------------------------------------------------- */

static uint32_t agent_button_code(const char *name) {
	if (!name)
		return BTN_LEFT;
	if (strcmp(name, "right") == 0)
		return BTN_RIGHT;
	if (strcmp(name, "middle") == 0)
		return BTN_MIDDLE;
	if (strcmp(name, "back") == 0)
		return BTN_SIDE;
	if (strcmp(name, "forward") == 0)
		return BTN_EXTRA;
	return BTN_LEFT;
}

/*
 * Resolve the requested coordinates and return the client under that point.
 * `window_id` coordinates are relative to the window geometry; a bare
 * `window_id` uses the window centre.
 */
static bool agent_resolve_point(cJSON *params, double *x, double *y,
								Client **explicit_client) {
	*explicit_client = NULL;
	int wid = jint(params, "window_id", -1);
	if (wid >= 0) {
		Client *c = agent_client_by_id(wid);
		if (!c)
			return false;
		*explicit_client = c;
		if (cJSON_GetObjectItemCaseSensitive(params, "x") ||
			cJSON_GetObjectItemCaseSensitive(params, "y")) {
			*x = c->geom.x + jnum(params, "x", 0);
			*y = c->geom.y + jnum(params, "y", 0);
		} else {
			*x = c->geom.x + c->geom.width / 2.0;
			*y = c->geom.y + c->geom.height / 2.0;
		}
		return true;
	}

	if (cJSON_GetObjectItemCaseSensitive(params, "x") ||
		cJSON_GetObjectItemCaseSensitive(params, "y")) {
		*x = jnum(params, "x", server.cursor->x);
		*y = jnum(params, "y", server.cursor->y);
	} else {
		*x = server.cursor->x;
		*y = server.cursor->y;
	}
	return true;
}

/*
 * Warp the cursor and deliver motion to the surface below it.  Returns the
 * client under the cursor.  If that client is protected, pointer focus is
 * cleared and no events are delivered.
 */
static Client *agent_pointer_warp(double x, double y, bool *locked) {
	wlr_cursor_warp(server.cursor, NULL, x, y);

	struct wlr_surface *surface = NULL;
	Client *c = NULL;
	double sx = 0, sy = 0;
	node_at_point(x, y, &surface, &c, NULL, NULL, &sx, &sy);

	*locked = c && c->agent_locked;
	if (*locked) {
		wlr_seat_pointer_clear_focus(server.seat);
		return c;
	}

	if (surface) {
		uint32_t t = agent_now_ms();
		wlr_seat_pointer_notify_enter(server.seat, surface, sx, sy);
		wlr_seat_pointer_notify_motion(server.seat, t, sx, sy);
		wlr_seat_pointer_notify_frame(server.seat);
	} else {
		wlr_seat_pointer_clear_focus(server.seat);
	}
	return c;
}

/* Resolve a window-relative point to its wl_surface and surface-local
 * coordinates without warping the cursor. */
static bool agent_background_point(Client *c, double x, double y,
								   struct wlr_surface **out_surface,
								   double *out_sx, double *out_sy) {
	if (!c)
		return false;
	if (x < 0)
		x = 0;
	if (y < 0)
		y = 0;
	if (x > c->geom.width)
		x = c->geom.width;
	if (y > c->geom.height)
		y = c->geom.height;

	struct wlr_surface *surface = NULL;
	Client *hit = NULL;
	double sx = 0, sy = 0;
	node_at_point(c->geom.x + x, c->geom.y + y, &surface, &hit, NULL, NULL,
				  &sx, &sy);
	if (!surface || hit != c)
		return false;

	*out_surface = surface;
	*out_sx = sx;
	*out_sy = sy;
	return true;
}

/* Re-enter the surface under the real cursor (which never moved) after a
 * background pointer injection. */
static void agent_restore_pointer_focus(void) {
	struct wlr_surface *surface = NULL;
	Client *c = NULL;
	double sx = 0, sy = 0;
	node_at_point(server.cursor->x, server.cursor->y, &surface, &c, NULL, NULL,
				  &sx, &sy);
	if (surface && !(c && c->agent_locked)) {
		uint32_t t = agent_now_ms();
		wlr_seat_pointer_notify_enter(server.seat, surface, sx, sy);
		wlr_seat_pointer_notify_motion(server.seat, t, sx, sy);
		wlr_seat_pointer_notify_frame(server.seat);
	} else {
		wlr_seat_pointer_clear_focus(server.seat);
	}
}

static void agent_emit_button(uint32_t button, const char *mode, uint32_t t) {
	if (strcmp(mode, "press") == 0) {
		wlr_seat_pointer_notify_button(
			server.seat, t, button, WL_POINTER_BUTTON_STATE_PRESSED);
	} else if (strcmp(mode, "release") == 0) {
		wlr_seat_pointer_notify_button(
			server.seat, t, button, WL_POINTER_BUTTON_STATE_RELEASED);
	} else {
		int clicks = strcmp(mode, "double") == 0
						 ? 2
						 : strcmp(mode, "triple") == 0 ? 3 : 1;
		for (int i = 0; i < clicks; i++) {
			wlr_seat_pointer_notify_button(
				server.seat, t, button, WL_POINTER_BUTTON_STATE_PRESSED);
			wlr_seat_pointer_notify_button(
				server.seat, t + 20, button,
				WL_POINTER_BUTTON_STATE_RELEASED);
			t += 60;
		}
	}
}

static void agent_emit_scroll(double dx, double dy, uint32_t t) {
	if (dy != 0) {
		int32_t disc;
		double val;
		if (fabs(dy) < 15.0) {
			disc = (int32_t)llround(dy);
			if (disc == 0)
				disc = dy > 0 ? 1 : -1;
			val = disc * 15.0;
		} else {
			disc = (int32_t)llround(dy / 15.0);
			val = dy;
		}
		wlr_seat_pointer_notify_axis(
			server.seat, t, WL_POINTER_AXIS_VERTICAL_SCROLL, val, disc,
			WL_POINTER_AXIS_SOURCE_WHEEL,
			WL_POINTER_AXIS_RELATIVE_DIRECTION_IDENTICAL);
	}
	if (dx != 0) {
		int32_t disc;
		double val;
		if (fabs(dx) < 15.0) {
			disc = (int32_t)llround(dx);
			if (disc == 0)
				disc = dx > 0 ? 1 : -1;
			val = disc * 15.0;
		} else {
			disc = (int32_t)llround(dx / 15.0);
			val = dx;
		}
		wlr_seat_pointer_notify_axis(
			server.seat, t, WL_POINTER_AXIS_HORIZONTAL_SCROLL, val, disc,
			WL_POINTER_AXIS_SOURCE_WHEEL,
			WL_POINTER_AXIS_RELATIVE_DIRECTION_IDENTICAL);
	}
}

static cJSON *agent_do_input_mouse(cJSON *params, cJSON *resp) {
	const char *action = jstr(params, "action");
	if (!action) {
		agent_error(resp, "ERR_INVALID_PARAMS", "missing action");
		return NULL;
	}
	bool background = jbool(params, "background", false);

	double x = 0, y = 0;
	Client *explicit_client = NULL;
	if (!agent_resolve_point(params, &x, &y, &explicit_client)) {
		agent_error(resp, "ERR_NO_WINDOW", "window not found");
		return NULL;
	}
	if (explicit_client && explicit_client->agent_locked) {
		agent_error(resp, "ERR_AGENT_LOCKED",
					"window is protected by the human agent lock");
		return NULL;
	}
	if (background && !explicit_client) {
		agent_error(resp, "ERR_INVALID_PARAMS",
					"background requires window_id");
		return NULL;
	}

	if (strcmp(action, "move") == 0) {
		if (background) {
			struct wlr_surface *surface = NULL;
			double sx = 0, sy = 0;
			if (!agent_background_point(
					explicit_client, x - explicit_client->geom.x,
					y - explicit_client->geom.y, &surface, &sx, &sy)) {
				agent_error(resp, "ERR_NO_WINDOW",
							"point is not inside the window");
				return NULL;
			}
			uint32_t t = agent_now_ms();
			wlr_seat_pointer_notify_enter(server.seat, surface, sx, sy);
			wlr_seat_pointer_notify_motion(server.seat, t, sx, sy);
			wlr_seat_pointer_notify_frame(server.seat);
			agent_restore_pointer_focus();
		} else {
			bool locked = false;
			agent_pointer_warp(x, y, &locked);
		}
	} else if (strcmp(action, "button") == 0) {
		uint32_t button = agent_button_code(jstr(params, "button"));
		const char *mode = jstr(params, "action_type");
		if (!mode)
			mode = jstr(params, "click");
		if (!mode)
			mode = "click";
		if (background) {
			struct wlr_surface *surface = NULL;
			double sx = 0, sy = 0;
			if (!agent_background_point(
					explicit_client, x - explicit_client->geom.x,
					y - explicit_client->geom.y, &surface, &sx, &sy)) {
				agent_error(resp, "ERR_NO_WINDOW",
							"point is not inside the window");
				return NULL;
			}
			uint32_t t = agent_now_ms();
			wlr_seat_pointer_notify_enter(server.seat, surface, sx, sy);
			wlr_seat_pointer_notify_motion(server.seat, t, sx, sy);
			agent_emit_button(button, mode, t);
			wlr_seat_pointer_notify_frame(server.seat);
			agent_restore_pointer_focus();
		} else {
			bool locked = false;
			Client *target = agent_pointer_warp(x, y, &locked);
			if (locked) {
				agent_error(resp, "ERR_AGENT_LOCKED",
							"window is protected by the human agent lock");
				return NULL;
			}
			if (target && !target->isfocusing && target->mon) {
				set_selected_monitor(target->mon);
				client_focus(target, (FocusOpts){.lift = true});
			}
			uint32_t t = agent_now_ms();
			agent_emit_button(button, mode, t);
			wlr_seat_pointer_notify_frame(server.seat);
		}
	} else if (strcmp(action, "drag") == 0) {
		double x1 = jnum(params, "x1", x);
		double y1 = jnum(params, "y1", y);
		double x2 = jnum(params, "x2", x1);
		double y2 = jnum(params, "y2", y1);
		if (background) {
			struct wlr_surface *surface = NULL;
			double sx1 = 0, sy1 = 0;
			if (!agent_background_point(
					explicit_client, x1 - explicit_client->geom.x,
					y1 - explicit_client->geom.y, &surface, &sx1, &sy1)) {
				agent_error(resp, "ERR_NO_WINDOW",
							"drag start is not inside the window");
				return NULL;
			}
			double lx2 = x2 - explicit_client->geom.x;
			double ly2 = y2 - explicit_client->geom.y;
			if (lx2 < 0)
				lx2 = 0;
			if (ly2 < 0)
				ly2 = 0;
			if (lx2 > explicit_client->geom.width)
				lx2 = explicit_client->geom.width;
			if (ly2 > explicit_client->geom.height)
				ly2 = explicit_client->geom.height;
			double sx2 = lx2, sy2 = ly2;
			struct wlr_surface *end_surface = NULL;
			if (!agent_background_point(explicit_client, lx2, ly2,
										&end_surface, &sx2, &sy2)) {
				sx2 = lx2;
				sy2 = ly2;
			}
			uint32_t t = agent_now_ms();
			uint32_t button = agent_button_code(jstr(params, "button"));
			wlr_seat_pointer_notify_enter(server.seat, surface, sx1, sy1);
			wlr_seat_pointer_notify_motion(server.seat, t, sx1, sy1);
			wlr_seat_pointer_notify_button(
				server.seat, t, button, WL_POINTER_BUTTON_STATE_PRESSED);
			const int steps = 12;
			for (int i = 1; i <= steps; i++) {
				double mx = sx1 + (sx2 - sx1) * i / steps;
				double my = sy1 + (sy2 - sy1) * i / steps;
				wlr_seat_pointer_notify_motion(server.seat, t + i * 10, mx,
											   my);
				wlr_seat_pointer_notify_frame(server.seat);
			}
			wlr_seat_pointer_notify_button(
				server.seat, t + steps * 10 + 10, button,
				WL_POINTER_BUTTON_STATE_RELEASED);
			wlr_seat_pointer_notify_frame(server.seat);
			agent_restore_pointer_focus();
		} else {
			bool locked = false;
			Client *drag_target = agent_pointer_warp(x1, y1, &locked);
			if (locked) {
				agent_error(resp, "ERR_AGENT_LOCKED",
							"window is protected by the human agent lock");
				return NULL;
			}
			if (drag_target && !drag_target->isfocusing && drag_target->mon) {
				set_selected_monitor(drag_target->mon);
				client_focus(drag_target, (FocusOpts){.lift = true});
			}
			uint32_t t = agent_now_ms();
			uint32_t button = agent_button_code(jstr(params, "button"));
			wlr_seat_pointer_notify_button(
				server.seat, t, button, WL_POINTER_BUTTON_STATE_PRESSED);
			const int steps = 12;
			for (int i = 1; i <= steps; i++) {
				double px = x1 + (x2 - x1) * i / steps;
				double py = y1 + (y2 - y1) * i / steps;
				wlr_cursor_warp(server.cursor, NULL, px, py);
				struct wlr_surface *surface = NULL;
				Client *c = NULL;
				double sx = 0, sy = 0;
				node_at_point(px, py, &surface, &c, NULL, NULL, &sx, &sy);
				if (surface && !(c && c->agent_locked))
					wlr_seat_pointer_notify_motion(server.seat, t + i * 10, sx,
												   sy);
				wlr_seat_pointer_notify_frame(server.seat);
			}
			wlr_seat_pointer_notify_button(
				server.seat, t + steps * 10 + 10, button,
				WL_POINTER_BUTTON_STATE_RELEASED);
			wlr_seat_pointer_notify_frame(server.seat);
		}
	} else if (strcmp(action, "scroll") == 0) {
		double dx = jnum(params, "dx", 0);
		double dy = jnum(params, "dy", 0);
		if (background) {
			struct wlr_surface *surface = NULL;
			double sx = 0, sy = 0;
			if (!agent_background_point(
					explicit_client, x - explicit_client->geom.x,
					y - explicit_client->geom.y, &surface, &sx, &sy)) {
				agent_error(resp, "ERR_NO_WINDOW",
							"point is not inside the window");
				return NULL;
			}
			uint32_t t = agent_now_ms();
			wlr_seat_pointer_notify_enter(server.seat, surface, sx, sy);
			wlr_seat_pointer_notify_motion(server.seat, t, sx, sy);
			agent_emit_scroll(dx, dy, t);
			wlr_seat_pointer_notify_frame(server.seat);
			agent_restore_pointer_focus();
		} else {
			bool locked = false;
			agent_pointer_warp(x, y, &locked);
			if (locked) {
				agent_error(resp, "ERR_AGENT_LOCKED",
							"window is protected by the human agent lock");
				return NULL;
			}
			uint32_t t = agent_now_ms();
			agent_emit_scroll(dx, dy, t);
			wlr_seat_pointer_notify_frame(server.seat);
		}
	} else {
		agent_error(resp, "ERR_UNKNOWN_ACTION", "unknown mouse action");
		return NULL;
	}

	cJSON *result = cJSON_CreateObject();
	cJSON_AddStringToObject(result, "action", action);
	cJSON_AddNumberToObject(result, "x", server.cursor->x);
	cJSON_AddNumberToObject(result, "y", server.cursor->y);
	return result;
}

/* ------------------------------------------------------------------------- */
/* Keyboard injection                                                        */
/* ------------------------------------------------------------------------- */

/* Set while synthetic key events are being dispatched.  Used to stop agent
 * input from reaching compositor keybindings such as toggle_agent_lock. */
static bool agent_injecting_input = false;

bool agent_input_in_progress(void) { return agent_injecting_input; }

static bool agent_keymap_find(struct xkb_keymap *keymap, xkb_keysym_t sym,
							  xkb_keycode_t *out_kc, bool *out_shift) {
	for (xkb_keycode_t kc = 8; kc <= 255; kc++) {
		xkb_layout_index_t layouts =
			xkb_keymap_num_layouts_for_key(keymap, kc);
		for (xkb_layout_index_t l = 0; l < layouts; l++) {
			xkb_level_index_t levels =
				xkb_keymap_num_levels_for_key(keymap, kc, l);
			for (xkb_level_index_t lv = 0; lv < levels && lv < 2; lv++) {
				const xkb_keysym_t *syms = NULL;
				int n = xkb_keymap_key_get_syms_by_level(keymap, kc, l, lv,
														 &syms);
				for (int i = 0; i < n; i++) {
					if (syms[i] == sym) {
						*out_kc = kc;
						*out_shift = lv == 1;
						return true;
					}
				}
			}
		}
	}
	return false;
}

static uint32_t agent_modifier_mask(xkb_keysym_t sym) {
	struct wlr_keyboard *kb =
		server.keyboard_group ? server.keyboard_group->keyboard : NULL;
	if (!kb || !kb->keymap)
		return 0;
	const char *name = NULL;
	if (sym == XKB_KEY_Shift_L)
		name = XKB_MOD_NAME_SHIFT;
	else if (sym == XKB_KEY_Control_L)
		name = XKB_MOD_NAME_CTRL;
	else if (sym == XKB_KEY_Alt_L)
		name = XKB_MOD_NAME_ALT;
	else if (sym == XKB_KEY_Super_L)
		name = XKB_MOD_NAME_LOGO;
	if (!name)
		return 0;
	xkb_mod_index_t idx = xkb_keymap_mod_get_index(kb->keymap, name);
	return idx == XKB_MOD_INVALID ? 0 : (1u << idx);
}

static void agent_notify_mods(uint32_t depressed) {
	struct wlr_keyboard_modifiers mods = {
		.depressed = depressed,
		.latched = 0,
		.locked = 0,
		.group = 0,
	};
	wlr_seat_keyboard_notify_modifiers(server.seat, &mods);
}

/*
 * Synthetic keys go straight to the focused surface via
 * wlr_seat_keyboard_notify_key() and therefore never pass through
 * handle_keyboard_key()/keybinding evaluation.  Do not route them through the
 * physical keyboard path; keybind handlers guard against synthetic input with
 * agent_input_in_progress().
 */
static void agent_send_key(uint32_t keycode, bool pressed, uint32_t t) {
	/* wlr_seat_keyboard_notify_key() expects the Wayland/evdev keycode,
	 * while xkb keycodes are offset by 8. */
	if (keycode >= 8)
		keycode -= 8;
	wlr_seat_keyboard_notify_key(
		server.seat, t, keycode,
		pressed ? WL_KEYBOARD_KEY_STATE_PRESSED
				: WL_KEYBOARD_KEY_STATE_RELEASED);
}

static bool agent_send_keysym(xkb_keysym_t sym, uint32_t *t) {
	struct wlr_keyboard *kb =
		server.keyboard_group ? server.keyboard_group->keyboard : NULL;
	if (!kb || !kb->keymap)
		return false;

	xkb_keycode_t kc = 0;
	bool shift = false;
	if (!agent_keymap_find(kb->keymap, sym, &kc, &shift))
		return false;

	xkb_keycode_t shift_kc = 0;
	bool shift_dummy = false;
	if (shift &&
		!agent_keymap_find(kb->keymap, XKB_KEY_Shift_L, &shift_kc,
						   &shift_dummy))
		return false;

	if (shift) {
		agent_send_key(shift_kc, true, (*t)++);
		agent_notify_mods(agent_modifier_mask(XKB_KEY_Shift_L));
	}
	agent_send_key(kc, true, (*t)++);
	agent_send_key(kc, false, (*t)++);
	if (shift) {
		agent_send_key(shift_kc, false, (*t)++);
		agent_notify_mods(0);
	}
	return true;
}

static void agent_commit_text(const char *text) {
	if (!server.input_method_relay)
		return;
	struct text_input *ti = get_active_text_input(server.input_method_relay);
	if (!ti || !ti->input)
		return;
	wlr_text_input_v3_send_commit_string(ti->input, text);
	wlr_text_input_v3_send_done(ti->input);
}

/* Decode one UTF-8 code point.  Returns the number of bytes consumed. */
static size_t agent_utf8_decode(const unsigned char *s, size_t len,
								uint32_t *cp) {
	if (len == 0)
		return 0;
	unsigned char c = s[0];
	if (c < 0x80) {
		*cp = c;
		return 1;
	}
	if ((c & 0xe0) == 0xc0 && len >= 2) {
		*cp = ((uint32_t)(c & 0x1f) << 6) | (s[1] & 0x3f);
		return 2;
	}
	if ((c & 0xf0) == 0xe0 && len >= 3) {
		*cp = ((uint32_t)(c & 0x0f) << 12) | ((s[1] & 0x3f) << 6) |
			  (s[2] & 0x3f);
		return 3;
	}
	if ((c & 0xf8) == 0xf0 && len >= 4) {
		*cp = ((uint32_t)(c & 0x07) << 18) | ((s[1] & 0x3f) << 12) |
			  ((s[2] & 0x3f) << 6) | (s[3] & 0x3f);
		return 4;
	}
	*cp = 0xfffd;
	return 1;
}

static bool agent_type_text(const char *text) {
	struct wlr_keyboard *kb =
		server.keyboard_group ? server.keyboard_group->keyboard : NULL;
	if (!kb || !kb->keymap)
		return false;

	uint32_t t = agent_now_ms();
	const unsigned char *p = (const unsigned char *)text;
	size_t remaining = strlen(text);
	while (remaining > 0) {
		uint32_t cp = 0;
		size_t n = agent_utf8_decode(p, remaining, &cp);
		if (n == 0)
			break;
		xkb_keysym_t sym = xkb_utf32_to_keysym(cp);
		if (sym == XKB_KEY_NoSymbol || !agent_send_keysym(sym, &t)) {
			char buf[5] = {0};
			memcpy(buf, p, n);
			agent_commit_text(buf);
		}
		p += n;
		remaining -= n;
	}
	return true;
}

static xkb_keysym_t agent_modifier_keysym(const char *name) {
	if (strcasecmp(name, "ctrl") == 0 ||
		strcasecmp(name, "control") == 0)
		return XKB_KEY_Control_L;
	if (strcasecmp(name, "shift") == 0)
		return XKB_KEY_Shift_L;
	if (strcasecmp(name, "alt") == 0 || strcasecmp(name, "mod1") == 0)
		return XKB_KEY_Alt_L;
	if (strcasecmp(name, "super") == 0 || strcasecmp(name, "logo") == 0 ||
		strcasecmp(name, "win") == 0 || strcasecmp(name, "meta") == 0 ||
		strcasecmp(name, "mod4") == 0)
		return XKB_KEY_Super_L;
	return XKB_KEY_NoSymbol;
}

static bool agent_press_combo(const char *combo) {
	struct wlr_keyboard *kb =
		server.keyboard_group ? server.keyboard_group->keyboard : NULL;
	if (!kb || !kb->keymap || !combo || !*combo)
		return false;

	char *copy = strdup(combo);
	if (!copy)
		return false;

	char *tokens[16];
	int count = 0;
	char *save = NULL;
	for (char *tok = strtok_r(copy, "+", &save);
		 tok && count < 16; tok = strtok_r(NULL, "+", &save)) {
		while (*tok == ' ')
			tok++;
		char *end = tok + strlen(tok);
		while (end > tok && end[-1] == ' ')
			*--end = '\0';
		if (*tok)
			tokens[count++] = tok;
	}
	if (count == 0) {
		free(copy);
		return false;
	}

	xkb_keysym_t mods[16];
	int mod_count = 0;
	for (int i = 0; i < count - 1; i++) {
		xkb_keysym_t m = agent_modifier_keysym(tokens[i]);
		if (m == XKB_KEY_NoSymbol) {
			free(copy);
			return false;
		}
		mods[mod_count++] = m;
	}

	const char *key = tokens[count - 1];
	xkb_keysym_t key_sym;
	if (strlen(key) == 1) {
		key_sym = xkb_utf32_to_keysym((unsigned char)key[0]);
	} else {
		key_sym = xkb_keysym_from_name(key, XKB_KEYSYM_CASE_INSENSITIVE);
	}
	if (key_sym == XKB_KEY_NoSymbol) {
		free(copy);
		return false;
	}

	xkb_keycode_t mod_kc[16];
	bool mod_shift[16];
	for (int i = 0; i < mod_count; i++) {
		if (!agent_keymap_find(kb->keymap, mods[i], &mod_kc[i],
							   &mod_shift[i])) {
			free(copy);
			return false;
		}
	}
	xkb_keycode_t key_kc = 0;
	bool key_shift = false;
	if (!agent_keymap_find(kb->keymap, key_sym, &key_kc, &key_shift)) {
		free(copy);
		return false;
	}

	uint32_t t = agent_now_ms();
	uint32_t depressed = 0;
	for (int i = 0; i < mod_count; i++) {
		agent_send_key(mod_kc[i], true, t++);
		depressed |= agent_modifier_mask(mods[i]);
		agent_notify_mods(depressed);
	}
	bool extra_shift = false;
	xkb_keycode_t shift_kc = 0;
	uint32_t shift_mask = agent_modifier_mask(XKB_KEY_Shift_L);
	if (key_shift && !(depressed & shift_mask)) {
		bool dummy = false;
		if (agent_keymap_find(kb->keymap, XKB_KEY_Shift_L, &shift_kc,
							  &dummy)) {
			agent_send_key(shift_kc, true, t++);
			depressed |= shift_mask;
			agent_notify_mods(depressed);
			extra_shift = true;
		}
	}
	agent_send_key(key_kc, true, t++);
	agent_send_key(key_kc, false, t++);
	if (extra_shift) {
		agent_send_key(shift_kc, false, t++);
		depressed &= ~shift_mask;
		agent_notify_mods(depressed);
	}
	for (int i = mod_count - 1; i >= 0; i--) {
		agent_send_key(mod_kc[i], false, t++);
		depressed &= ~agent_modifier_mask(mods[i]);
		agent_notify_mods(depressed);
	}

	free(copy);
	return true;
}

static cJSON *agent_keyboard_inject(const char *action, cJSON *params,
									cJSON *resp) {
	bool prev_injecting = agent_injecting_input;
	agent_injecting_input = true;

	if (strcmp(action, "type_text") == 0) {
		const char *text = jstr(params, "text");
		if (!text) {
			agent_injecting_input = prev_injecting;
			agent_error(resp, "ERR_INVALID_PARAMS", "missing text");
			return NULL;
		}
		if (!agent_type_text(text)) {
			agent_injecting_input = prev_injecting;
			agent_error(resp, "ERR_NO_KEYBOARD", "no usable keymap");
			return NULL;
		}
	} else if (strcmp(action, "key_combo") == 0 ||
			   strcmp(action, "press_keys") == 0) {
		const char *combo = jstr(params, "combo");
		if (!combo)
			combo = jstr(params, "keys");
		if (!combo) {
			agent_injecting_input = prev_injecting;
			agent_error(resp, "ERR_INVALID_PARAMS", "missing combo");
			return NULL;
		}
		if (!agent_press_combo(combo)) {
			agent_injecting_input = prev_injecting;
			agent_error(resp, "ERR_BAD_KEY", "unable to map key combo");
			return NULL;
		}
	} else {
		agent_injecting_input = prev_injecting;
		agent_error(resp, "ERR_UNKNOWN_ACTION", "unknown keyboard action");
		return NULL;
	}

	agent_injecting_input = prev_injecting;

	cJSON *result = cJSON_CreateObject();
	cJSON_AddStringToObject(result, "action", action);
	return result;
}

static cJSON *agent_do_input_keyboard(cJSON *params, cJSON *resp) {
	const char *action = jstr(params, "action");
	if (!action) {
		agent_error(resp, "ERR_INVALID_PARAMS", "missing action");
		return NULL;
	}
	bool background = jbool(params, "background", false);

	int wid = jint(params, "window_id", -1);
	Client *target = NULL;
	if (wid >= 0) {
		Client *c = agent_client_by_id(wid);
		if (!c) {
			agent_error(resp, "ERR_NO_WINDOW", "window not found");
			return NULL;
		}
		if (c->agent_locked) {
			agent_error(resp, "ERR_AGENT_LOCKED",
						"window is protected by the human agent lock");
			return NULL;
		}
		target = c;
		if (!background && !c->isfocusing) {
			set_selected_monitor(c->mon);
			client_focus(c, (FocusOpts){.lift = true});
		}
	}

	if (!background)
		return agent_keyboard_inject(action, params, resp);

	if (wid < 0 || !target) {
		agent_error(resp, "ERR_INVALID_PARAMS",
					"background requires window_id");
		return NULL;
	}

	struct wlr_surface *tsurf = client_surface(target);
	if (!tsurf) {
		agent_error(resp, "ERR_NO_WINDOW", "window has no surface");
		return NULL;
	}

	struct wlr_surface *prev = server.seat->keyboard_state.focused_surface;
	struct wlr_keyboard_modifiers mods = {0};
	struct wlr_keyboard *kb =
		server.keyboard_group ? server.keyboard_group->keyboard : NULL;
	if (kb)
		mods = kb->modifiers;

	wlr_seat_keyboard_enter(server.seat, tsurf, NULL, 0, &mods);
	cJSON *result = agent_keyboard_inject(action, params, resp);
	if (prev)
		wlr_seat_keyboard_enter(server.seat, prev, NULL, 0, &mods);
	else
		wlr_seat_keyboard_clear_focus(server.seat);
	return result;
}

/* ------------------------------------------------------------------------- */
/* Screen capture                                                            */
/* ------------------------------------------------------------------------- */

static void agent_fill_black(uint8_t *pixels, int w, int h, int x, int y,
							 int rw, int rh) {
	int x0 = x < 0 ? 0 : x;
	int y0 = y < 0 ? 0 : y;
	int x1 = x + rw > w ? w : x + rw;
	int y1 = y + rh > h ? h : y + rh;
	for (int yy = y0; yy < y1; yy++) {
		memset(pixels + ((size_t)yy * w + x0) * 4, 0,
			   (size_t)(x1 - x0) * 4);
	}
}

static void agent_mask_locked(Monitor *m, uint8_t *pixels, int w, int h) {
	double scale = m->wlr_output->scale;
	Client *c;
	wl_list_for_each(c, &server.clients, link) {
		if (!c->agent_locked || c->isminimized)
			continue;
		if (c->mon != m || !VISIBLEON(c, m))
			continue;
		int x = (int)lround((c->geom.x - m->m.x) * scale);
		int y = (int)lround((c->geom.y - m->m.y) * scale);
		int cw = (int)lround(c->geom.width * scale);
		int ch = (int)lround(c->geom.height * scale);
		agent_fill_black(pixels, w, h, x, y, cw, ch);
	}
}

static bool agent_render_monitor(Monitor *m, uint8_t **out_pixels, int *out_w,
								 int *out_h) {
	struct wlr_output *output = m->wlr_output;
	int w = output->width;
	int h = output->height;
	if (w <= 0 || h <= 0)
		return false;

	/* Force a fresh scene commit so a capture never reads a frame from
	 * before a minimize, focus change or resize. */
	wlr_scene_output_commit(m->scene_output, NULL);

	const struct wlr_drm_format_set *formats = wlr_renderer_get_texture_formats(
		server.renderer, WLR_BUFFER_CAP_DMABUF);
	const struct wlr_drm_format *fmt =
		formats ? wlr_drm_format_set_get(formats, DRM_FORMAT_XRGB8888) : NULL;

	struct wlr_swapchain *swapchain = NULL;
	if (fmt && server.allocator)
		swapchain = wlr_swapchain_create(server.allocator, w, h, fmt);

	struct wlr_output_state state = {0};
	struct wlr_scene_output_state_options options = {
		.swapchain = swapchain,
	};
	if (!wlr_scene_output_build_state(m->scene_output, &state, &options)) {
		if (swapchain)
			wlr_swapchain_destroy(swapchain);
		return false;
	}

	bool ok = false;
	uint8_t *pixels = NULL;
	struct wlr_texture *texture = NULL;
	if (state.buffer) {
		texture = wlr_texture_from_buffer(server.renderer, state.buffer);
	}
	if (texture) {
		pixels = malloc((size_t)w * h * 4);
		if (pixels) {
			struct wlr_texture_read_pixels_options ropts = {
				.data = pixels,
				.format = DRM_FORMAT_XRGB8888,
				.stride = (uint32_t)w * 4,
				.dst_x = 0,
				.dst_y = 0,
				.src_box = {0},
			};
			ok = wlr_texture_read_pixels(texture, &ropts);
		}
	}

	if (texture)
		wlr_texture_destroy(texture);
	wlr_output_state_finish(&state);
	if (swapchain)
		wlr_swapchain_destroy(swapchain);

	if (!ok) {
		free(pixels);
		return false;
	}

	*out_pixels = pixels;
	*out_w = w;
	*out_h = h;
	return true;
}

static int agent_memfd_create(const char *name) {
#ifdef SYS_memfd_create
	return (int)syscall(SYS_memfd_create, name, MFD_CLOEXEC);
#else
	return -1;
#endif
}

static bool agent_write_all(int fd, const void *buf, size_t len) {
	const uint8_t *p = buf;
	size_t off = 0;
	while (off < len) {
		ssize_t n = write(fd, p + off, len - off);
		if (n < 0) {
			if (errno == EINTR)
				continue;
			return false;
		}
		if (n == 0)
			return false;
		off += (size_t)n;
	}
	return true;
}

static bool agent_clamp_crop(int full_w, int full_h, int *cx, int *cy, int *cw,
							 int *ch) {
	if (*cx < 0) {
		*cw += *cx;
		*cx = 0;
	}
	if (*cy < 0) {
		*ch += *cy;
		*cy = 0;
	}
	if (*cx + *cw > full_w)
		*cw = full_w - *cx;
	if (*cy + *ch > full_h)
		*ch = full_h - *cy;
	return *cw > 0 && *ch > 0;
}

static bool agent_write_ppm(const char *path, uint8_t *pixels, int full_w,
							int full_h, int cx, int cy, int cw, int ch) {
	if (!agent_clamp_crop(full_w, full_h, &cx, &cy, &cw, &ch))
		return false;

	FILE *f = fopen(path, "wb");
	if (!f)
		return false;
	fprintf(f, "P6\n%d %d\n255\n", cw, ch);

	uint8_t *row = malloc((size_t)cw * 3);
	if (!row) {
		fclose(f);
		return false;
	}
	for (int y = 0; y < ch; y++) {
		uint8_t *src = pixels + ((size_t)(cy + y) * full_w + cx) * 4;
		for (int x = 0; x < cw; x++) {
			row[x * 3 + 0] = src[x * 4 + 2];
			row[x * 3 + 1] = src[x * 4 + 1];
			row[x * 3 + 2] = src[x * 4 + 0];
		}
		fwrite(row, 1, (size_t)cw * 3, f);
	}
	free(row);
	fclose(f);
	return true;
}

static bool agent_write_ppm_fd(int fd, uint8_t *pixels, int full_w, int full_h,
							   int cx, int cy, int cw, int ch) {
	if (!agent_clamp_crop(full_w, full_h, &cx, &cy, &cw, &ch))
		return false;

	char header[64];
	int n = snprintf(header, sizeof(header), "P6\n%d %d\n255\n", cw, ch);
	if (n < 0 || (size_t)n >= sizeof(header))
		return false;
	if (!agent_write_all(fd, header, (size_t)n))
		return false;

	uint8_t *row = malloc((size_t)cw * 3);
	if (!row)
		return false;
	for (int y = 0; y < ch; y++) {
		uint8_t *src = pixels + ((size_t)(cy + y) * full_w + cx) * 4;
		for (int x = 0; x < cw; x++) {
			row[x * 3 + 0] = src[x * 4 + 2];
			row[x * 3 + 1] = src[x * 4 + 1];
			row[x * 3 + 2] = src[x * 4 + 0];
		}
		if (!agent_write_all(fd, row, (size_t)cw * 3)) {
			free(row);
			return false;
		}
	}
	free(row);
	return true;
}

static cJSON *agent_do_capture(cJSON *params, cJSON *resp, int *out_fd) {
	*out_fd = -1;
	const char *mode = jstr(params, "mode");
	if (!mode)
		mode = "full";

	Monitor *m = server.selected_monitor;
	Client *window = NULL;
	int cx = 0, cy = 0, cw = 0, ch = 0;
	bool region = false;
	bool full_monitor = true;
	(void)region;

	if (strcmp(mode, "window") == 0) {
		int wid = jint(params, "window_id", -1);
		window = agent_client_by_id(wid);
		if (!window) {
			agent_error(resp, "ERR_NO_WINDOW", "window not found");
			return NULL;
		}
		if (window->agent_locked) {
			agent_error(resp, "ERR_AGENT_LOCKED",
						"window is protected by the human agent lock");
			return NULL;
		}
		m = window->mon;
		if (!m) {
			agent_error(resp, "ERR_NO_WINDOW", "window has no monitor");
			return NULL;
		}
		/* Raise/focus the window so overlapping floating windows do not
		 * bleed into a window capture. */
		if (!window->isfocusing) {
			set_selected_monitor(m);
			client_focus(window, (FocusOpts){.lift = true});
		}
		double scale = m->wlr_output->scale;
		cx = (int)lround((window->geom.x - m->m.x) * scale);
		cy = (int)lround((window->geom.y - m->m.y) * scale);
		cw = (int)lround(window->geom.width * scale);
		ch = (int)lround(window->geom.height * scale);
		region = true;
		full_monitor = false;
	} else if (strcmp(mode, "region") == 0) {
		double gx = jnum(params, "x", 0);
		double gy = jnum(params, "y", 0);
		double gw = jnum(params, "width", 0);
		double gh = jnum(params, "height", 0);
		if (gw <= 0 || gh <= 0) {
			agent_error(resp, "ERR_INVALID_PARAMS",
						"region needs width and height");
			return NULL;
		}
		Monitor *rm = monitor_at_point(gx, gy);
		if (rm)
			m = rm;
		if (!m) {
			agent_error(resp, "ERR_NO_MONITOR", "no monitor for region");
			return NULL;
		}
		double scale = m->wlr_output->scale;
		cx = (int)lround((gx - m->m.x) * scale);
		cy = (int)lround((gy - m->m.y) * scale);
		cw = (int)lround(gw * scale);
		ch = (int)lround(gh * scale);
		region = true;
		full_monitor = false;
	} else if (strcmp(mode, "full") != 0) {
		agent_error(resp, "ERR_UNKNOWN_ACTION", "unknown capture mode");
		return NULL;
	}

	const char *mon_name = jstr(params, "monitor");
	if (full_monitor && mon_name) {
		Monitor *tmp;
		wl_list_for_each(tmp, &server.monitors, link) {
			if (tmp->wlr_output &&
				strcmp(tmp->wlr_output->name, mon_name) == 0) {
				m = tmp;
				break;
			}
		}
	}

	if (!m || !m->scene_output) {
		agent_error(resp, "ERR_NO_MONITOR", "no monitor available");
		return NULL;
	}

	uint8_t *pixels = NULL;
	int w = 0, h = 0;
	if (!agent_render_monitor(m, &pixels, &w, &h)) {
		agent_error(resp, "ERR_CAPTURE", "failed to render monitor");
		return NULL;
	}

	agent_mask_locked(m, pixels, w, h);

	if (full_monitor) {
		cx = 0;
		cy = 0;
		cw = w;
		ch = h;
	}

	/* Clamp the crop once and reuse the effective size for both transports. */
	int ew = cw, eh = ch;
	if (!agent_clamp_crop(w, h, &cx, &cy, &ew, &eh)) {
		free(pixels);
		agent_error(resp, "ERR_CAPTURE", "empty capture region");
		return NULL;
	}

	bool want_shm = jbool(params, "shm", false);
	int memfd = -1;
	bool shm_ok = false;
	if (want_shm) {
		memfd = agent_memfd_create("mango-capture");
		if (memfd >= 0) {
			if (agent_write_ppm_fd(memfd, pixels, w, h, cx, cy, ew, eh) &&
				lseek(memfd, 0, SEEK_SET) >= 0) {
				shm_ok = true;
			} else {
				close(memfd);
				memfd = -1;
			}
		}
	}

	char path[256];
	if (!shm_ok) {
		const char *runtime = getenv("XDG_RUNTIME_DIR");
		if (!runtime || !*runtime)
			runtime = "/tmp";
		snprintf(path, sizeof(path), "%s/mango-agent-capture-%d-%u.ppm",
				 runtime, (int)getpid(), agent_capture_seq++);
		if (!agent_write_ppm(path, pixels, w, h, cx, cy, ew, eh)) {
			free(pixels);
			agent_error(resp, "ERR_CAPTURE", "failed to write capture");
			return NULL;
		}
	}
	free(pixels);

	cJSON *result = cJSON_CreateObject();
	if (shm_ok) {
		cJSON_AddBoolToObject(result, "shm", true);
		*out_fd = memfd;
	} else {
		cJSON_AddStringToObject(result, "path", path);
		cJSON_AddBoolToObject(result, "shm", false);
	}
	cJSON_AddStringToObject(result, "format", "ppm");
	cJSON_AddNumberToObject(result, "width", ew > 0 ? ew : 0);
	cJSON_AddNumberToObject(result, "height", eh > 0 ? eh : 0);
	cJSON_AddNumberToObject(result, "x", cx);
	cJSON_AddNumberToObject(result, "y", cy);
	cJSON_AddStringToObject(result, "monitor", m->wlr_output->name);
	if (window) {
		cJSON_AddNumberToObject(result, "window_id", window->id);
	}
	return result;
}

/* ------------------------------------------------------------------------- */
/* Request dispatch                                                          */
/* ------------------------------------------------------------------------- */

static void agent_handle_request(struct agent_client *ac, cJSON *req) {
	cJSON *resp = agent_response(req);
	const char *method = jstr(req, "method");
	if (!method)
		method = jstr(req, "cmd");
	cJSON *params = cJSON_GetObjectItemCaseSensitive(req, "params");
	if (!cJSON_IsObject(params))
		params = req;

	if (!method) {
		agent_error(resp, "ERR_INVALID_REQUEST", "missing method");
		agent_send_json(ac->fd, resp);
		cJSON_Delete(resp);
		return;
	}

	cJSON *result = NULL;
	bool locked = false;
	int capture_fd = -1;

	if (strcmp(method, "ping") == 0) {
		result = cJSON_CreateObject();
		cJSON_AddBoolToObject(result, "pong", true);
		cJSON_AddStringToObject(result, "version", VERSION);
	} else if (strcmp(method, "get_state") == 0) {
		result = agent_build_state();
	} else if (strcmp(method, "list_windows") == 0) {
		result = agent_build_window_list();
	} else if (strcmp(method, "window_action") == 0) {
		result = agent_do_window_action(params, resp, &locked);
	} else if (strcmp(method, "workspace_action") == 0) {
		result = agent_do_workspace_action(params, resp);
	} else if (strcmp(method, "input_mouse") == 0) {
		result = agent_do_input_mouse(params, resp);
	} else if (strcmp(method, "input_keyboard") == 0) {
		result = agent_do_input_keyboard(params, resp);
	} else if (strcmp(method, "capture") == 0) {
		result = agent_do_capture(params, resp, &capture_fd);
	} else if (strcmp(method, "get_lock_status") == 0) {
		result = agent_build_lock_status();
	} else {
		agent_error(resp, "ERR_UNKNOWN_METHOD", "unknown method");
	}

	if (result) {
		agent_ok(resp, result);
	} else if (!locked) {
		/* A handler that failed already populated the error object. */
		cJSON *err = cJSON_GetObjectItemCaseSensitive(resp, "error");
		if (!err)
			agent_error(resp, "ERR_INTERNAL", "command failed");
	}

	if (capture_fd >= 0) {
		agent_send_json_fd(ac->fd, resp, capture_fd);
		close(capture_fd);
	} else {
		agent_send_json(ac->fd, resp);
	}
	cJSON_Delete(resp);
}

static int agent_handle_read(int fd, uint32_t mask, void *data) {
	struct agent_client *ac = data;

	if (mask & (WL_EVENT_HANGUP | WL_EVENT_ERROR)) {
		agent_client_destroy(ac);
		return 0;
	}

	for (;;) {
		if (ac->len + 4096 + 1 > ac->cap) {
			size_t ncap = ac->cap ? ac->cap * 2 : 8192;
			while (ncap < ac->len + 4096 + 1)
				ncap *= 2;
			char *nbuf = realloc(ac->buf, ncap);
			if (!nbuf) {
				agent_client_destroy(ac);
				return 0;
			}
			ac->buf = nbuf;
			ac->cap = ncap;
		}

		ssize_t n = read(fd, ac->buf + ac->len, ac->cap - ac->len - 1);
		if (n < 0) {
			if (errno == EINTR)
				continue;
			if (errno == EAGAIN || errno == EWOULDBLOCK)
				break;
			agent_client_destroy(ac);
			return 0;
		}
		if (n == 0) {
			agent_client_destroy(ac);
			return 0;
		}
		ac->len += (size_t)n;
		if (ac->len > AGENT_MAX_REQUEST) {
			agent_client_destroy(ac);
			return 0;
		}
	}

	size_t start = 0;
	for (size_t i = 0; i < ac->len; i++) {
		if (ac->buf[i] != '\n')
			continue;
		ac->buf[i] = '\0';
		if (i > start) {
			cJSON *req = cJSON_Parse(ac->buf + start);
			if (!req) {
				cJSON *err = cJSON_CreateObject();
				agent_error(err, "ERR_PARSE", "invalid JSON");
				agent_send_json(ac->fd, err);
				cJSON_Delete(err);
			} else {
				agent_handle_request(ac, req);
				cJSON_Delete(req);
			}
		}
		start = i + 1;
	}

	if (start > 0) {
		memmove(ac->buf, ac->buf + start, ac->len - start);
		ac->len -= start;
	}
	return 0;
}

static int agent_handle_accept(int fd, uint32_t mask, void *data) {
	(void)mask;
	(void)data;
	for (;;) {
		int cfd = accept4(fd, NULL, NULL, SOCK_NONBLOCK | SOCK_CLOEXEC);
		if (cfd < 0) {
			if (errno == EINTR)
				continue;
			break;
		}

		struct agent_client *ac = calloc(1, sizeof(*ac));
		if (!ac) {
			close(cfd);
			continue;
		}
		ac->fd = cfd;
		ac->cap = 8192;
		ac->buf = malloc(ac->cap);
		if (!ac->buf) {
			close(cfd);
			free(ac);
			continue;
		}
		ac->source = wl_event_loop_add_fd(agent_loop, cfd, WL_EVENT_READABLE,
										  agent_handle_read, ac);
		if (!ac->source) {
			close(cfd);
			free(ac->buf);
			free(ac);
			continue;
		}
		wl_list_insert(&agent_clients, &ac->link);
	}
	return 0;
}

void agent_init(struct wl_event_loop *loop) {
	agent_loop = loop;
	wl_list_init(&agent_clients);

	const char *runtime = getenv("XDG_RUNTIME_DIR");
	if (!runtime || !*runtime)
		runtime = "/tmp";

	int len = snprintf(agent_path, sizeof(agent_path), "%s/%s", runtime,
					   AGENT_SOCKET_NAME);
	if (len < 0 || (size_t)len >= sizeof(agent_path)) {
		mango_error(true, WLR_ERROR, "agent: socket path too long");
		agent_path[0] = '\0';
		return;
	}

	agent_fd = socket(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
	if (agent_fd < 0) {
		mango_error(true, WLR_ERROR, "agent: socket() failed: %s",
					strerror(errno));
		return;
	}

	struct sockaddr_un addr = {.sun_family = AF_UNIX};
	snprintf(addr.sun_path, sizeof(addr.sun_path), "%s", agent_path);

	unlink(agent_path);
	if (bind(agent_fd, (struct sockaddr *)&addr, sizeof(addr)) < 0) {
		mango_error(true, WLR_ERROR, "agent: bind(%s) failed: %s", agent_path,
					strerror(errno));
		close(agent_fd);
		agent_fd = -1;
		return;
	}

	chmod(agent_path, 0600);
	if (listen(agent_fd, 16) < 0) {
		mango_error(true, WLR_ERROR, "agent: listen() failed: %s",
					strerror(errno));
		close(agent_fd);
		unlink(agent_path);
		agent_fd = -1;
		return;
	}

	setenv("MANGO_AGENT_SOCKET", agent_path, 1);

	agent_source = wl_event_loop_add_fd(loop, agent_fd, WL_EVENT_READABLE,
										agent_handle_accept, NULL);
	if (!agent_source) {
		mango_error(true, WLR_ERROR, "agent: failed to add event source");
		close(agent_fd);
		unlink(agent_path);
		agent_fd = -1;
		return;
	}

	wlr_log(WLR_INFO, "agent: listening on %s", agent_path);
}

void agent_finish(void) {
	struct agent_client *ac, *tmp;
	wl_list_for_each_safe(ac, tmp, &agent_clients, link) {
		agent_client_destroy(ac);
	}

	if (agent_source) {
		wl_event_source_remove(agent_source);
		agent_source = NULL;
	}
	if (agent_fd >= 0) {
		close(agent_fd);
		agent_fd = -1;
	}
	if (agent_path[0]) {
		unlink(agent_path);
		unsetenv("MANGO_AGENT_SOCKET");
		agent_path[0] = '\0';
	}
}
