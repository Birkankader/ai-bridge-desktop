# MCP connections a chat keeps

A built-in chat keeps its MCP servers between turns, so a server with something to load starts once, and what it holds in memory (a database session, a browser, an index) is still there at the next turn.

- **Authority is checked at the start of every turn.** The exact launch grant, the configuration revision and the OAuth binding are read again. A kept connection that no longer matches any of them is closed and not used; turning a server off or editing it in Settings ends it at once, with no turn running.
- **Each turn reads the tool list again** on the kept connection. It is also the health check. A server that gives a changed list is handled like any changed catalogue.
- **A dead server starts again once**, at the next turn that needs it, and that restart is on record (`mcp_reconnected`). A server that cannot come back leaves a notice, and the turn and the other servers go on.
- **It ends** when the chat is deleted, after 30 idle minutes, when the app quits, and for the oldest idle chat when more than eight chats are keeping connections. The app's job object and the process registry remain what stops a process outliving the app on Windows; a kept stdio server also dies with the app on Linux.

## What is not kept

- **A connection with a call in doubt.** After a lost, timed-out or cancelled call the state of that server is unknown, so it ends with the turn.
- **A child's connections.** A delegated child is short, may run in a worktree of its own, and several run at once, so its connections end with its run.
- **Computer use.** A process that can reach the screen, with whatever keys it still holds down, ends with its turn. It starts quickly and keeps nothing worth keeping.

A plan turn starts no server and leaves the kept ones alone: it has no MCP tools, and the next normal turn finds them still there.
