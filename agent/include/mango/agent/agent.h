#ifndef __MANGO_AGENT_H__
#define __MANGO_AGENT_H__ 1

#include <stdbool.h>
#include <wayland-server-core.h>

struct Client;

/*
 * Lightweight agent control socket.
 *
 * The socket lives at $XDG_RUNTIME_DIR/mango-agent.sock (mode 0600) and speaks
 * NDJSON JSON-RPC.  It is only a thin dispatcher: all heavy lifting (OCR,
 * accessibility, image compression) happens in the external MCP server.
 */
void agent_init(struct wl_event_loop *loop);
void agent_finish(void);

/* True when the human marked this window as protected. */
bool agent_client_is_locked(const struct Client *c);

/* Apply agentlockrule config patterns to a newly born window. */
void agent_apply_lock_rules(struct Client *c);

/* True while the agent is injecting synthetic keyboard input. */
bool agent_input_in_progress(void);

#endif
