# gglib mcp

Tool servers. An MCP server is a process gglib starts and talks to; its
tools are offered to the model in `chat`, `q`, the chat page and, when you
say so, a paired device's chats.

<!-- snippet: mcp -->
```console
$ gglib mcp add --name filesystem --command npx --args="-y,@modelcontextprotocol/server-filesystem,."
✓ Added MCP server 'filesystem' (id: 1)
$ gglib mcp list
Found 1 MCP server(s):

ID   Name                      Enabled   Remote  Lifecycle   Status     Tools
-----------------------------------------------------------------------------
1    filesystem                yes       no      lazy        Stopped    0
$ gglib mcp test filesystem
Testing connection to 'filesystem'...
✓ Connection successful — 16 tool(s) discovered
   • read_file — Read the complete contents of a file as text. DEPRECATED: U…
   • read_text_file — Read the complete contents of a file from the file system a…
   • read_media_file — Read a file and return it as a base64-encoded content block…
   • read_multiple_files — Read the contents of multiple files simultaneously. This is…
   • write_file — Create a new file or completely overwrite an existing file …
   • append_file — Append text to the end of a file, creating the file if it d…
   • edit_file — Make line-based edits to a text file. Edits apply in order,…
   • create_directory — Create a new directory or ensure a directory exists. Can cr…
   • list_directory — List the files and directories directly inside a path, each…
   • list_directory_with_sizes — List the files and directories directly inside a path with …
   • directory_tree — Get a recursive tree view of files and directories as a JSO…
   • move_file — Move or rename files and directories. Can move files betwee…
   • copy_file — Copy a file to a new location, without reading its content …
   • search_files — Find files and directories by NAME, not by content: this to…
   • get_file_info — Retrieve detailed metadata about a file or directory. Retur…
   • list_allowed_directories — Returns the list of directories that this server is allowed…
```
<!-- /snippet -->

## `add`, `remove`, `list`

`list` reads each server's configuration from this machine's database, and
its Status and Tools from the daemon, whose copy of a server is the one its
chats use. Status is the state in the word the app shows too: Running,
Starting, Stopped or Failed; a failed server's reason is
said on its own line under the table. With no daemon running, those two
columns show `—` and a line under the table says why; `list` never starts a
daemon.

- A server is a process gglib starts (`stdio`): `--command` and `--args`
  (comma-separated, and they may start with a dash: `--args -y,pkg`) say
  what to run, `--working-dir`, `--env KEY=VALUE` and `--path-extra`
  shape its process. `--path-extra` is a list like `PATH`: entries
  separated by `:` on Linux and macOS, `;` on Windows. There are no HTTP
  (`sse`) servers; an older library's are deleted the first time this
  gglib opens it.
- `--command` is a program's name or path. On Windows a name is tried
  with each extension in `PATHEXT` first (`npx` finds `npx.cmd`), and
  only a file with one of those extensions counts as a program; on Linux
  and macOS a file counts when its execute bit is set. A path gglib found
  earlier that is no longer a program is dropped and the name looked up
  again.
- A server's name is its own: `add` refuses a name another server already
  has.
- `--lifecycle` decides when gglib spawns the server: `eager` at host init,
  `lazy` on first tool use (the default). A server that should not run is
  disabled (`disable`). A server stored as `manual`, a lifecycle older
  gglib had, opens as a disabled `lazy` one.
- A server you add is not told the folder a chat reads: it reads what its
  own arguments name, from `--working-dir` when one was given, else from
  the working directory of the process that spawns it. Each gglib process
  starts one copy of a server, which every chat in that process shares; the
  daemon's copy serves every chat the daemon runs.

## `enable`, `disable`

`enable` and `disable` say whether a server's tools are included in a chat
at all; a disabled server stays configured. There is no `start` or `stop`:
a lazy server starts on first use, an eager one at init, and `disable`
keeps one out of chats.

## `tools`, `test`

`tools <server>` lists the tools the daemon's copy of a server offers, which
are the ones its chats get. It starts the daemon if none is running, and
starts the server there if it is not running, as a chat's first tool call
would. Of a disabled server it says so and starts nothing. `test <server>`
starts a throwaway copy, lists its tools, and stops it: it is how to see
why a server will not start.

- A server that cannot start says why: `chat` and `q` print one line on
  stderr for each lazy server they go on without (none under `--quiet`), and
  that line and `test` end with what the server printed on stderr before
  it exited.

## `allow-remote`, `deny-remote`

`allow-remote <server>...` opens servers to paired devices
([Remote access](../remote.md)), and `deny-remote` closes them, by id or by
a name only one server has; `list` shows each server's `Remote`.

- A change applies from a device's next run, with no restart.
- `builtin` is never opened
  ([ADR 0025](../adr/0025-a-server-is-opened-to-paired-devices-by-a-flag-on-it.md)).

## Flags

`gglib mcp <subcommand> --help` lists every flag.
