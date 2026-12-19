# Background tasks and task dashboard

English | [简体中文](background-tasks.zh-CN.md)

Proactively use `submit_task` for a command within the user's task when it is
expected to take a long time or may wait for an unpredictable duration. The
user's task request is sufficient to choose background execution. A native
worker waits for output or exit and saves the result before notifying the
original Codex chat. The default mode uses `codex queue`. After a queued notice,
Codex calls `get_task` once to read the saved tool result.

## Task DSL v1

`submit_task` accepts an optional declarative `workflow` policy. It is a small
versioned DSL carried in the MCP JSON schema, so the agent can select delivery
and turn behavior without writing a polling script.

```json
{
  "workflow": {
    "version": 1,
    "delivery": "auto",
    "continuation": "may_continue"
  }
}
```

`delivery` accepts `auto`, `daemon`, or `queue`. `auto` preserves the installed
behavior. `daemon` requires an existing shared Codex App Server selected by
`TERMINALHOOK_CODEX_SOCKET` or `TERMINALHOOK_PROXY_COMMAND`. `queue` requires
the official `codex queue` command and is the compatibility path for ordinary
Codex App sessions.

`continuation` accepts `may_continue` or `end_turn`. It is an agent-facing
policy hint. It never changes the worker lifetime. With `may_continue`, the
agent can do unrelated work after submission. With `end_turn`, the agent can
finish the current turn and rely on the later completion notice. The worker
continues in either case.

The server validates `version` before launching the command. Unsupported
versions, unknown fields, and unavailable delivery transports fail before a
task directory is created.

## Requirements

The installer sets Codex's per-tool `approval_mode = "approve"` for `submit_task`
when the user's configuration specifies neither a tool-level nor a TerminalHook
server-level approval mode. This setting applies to the MCP tool call.
For an existing installation, rerun the installer to apply the approval default.

Both modes require the Codex host to supply `threadId` in MCP request metadata.

### Default queue delivery

The stdio MCP service runs the background worker in its own process and
returns the task ID before completion. TerminalHook checks `codex queue --help`
before starting a new task. It selects the CLI from `TERMINALHOOK_CODEX_BIN`,
`CODEX_APP_RUNTIME_CLI_PATH`, or `codex` on PATH, in that order.
The CLI needs the same Codex home and SQLite configuration as the original
chat. The plugin forwards `CODEX_HOME` and `CODEX_SQLITE_HOME` when supplied
by the host. Commands run with the MCP process's OS permissions. Codex applies
the tool's MCP approval policy.

### Explicit shared App Server delivery

Set `TERMINALHOOK_CODEX_SOCKET` or `TERMINALHOOK_PROXY_COMMAND` to opt in,
or use a shared-host launcher below. This mode requires a reachable daemon
with the original chat loaded at submission. The worker connects through
`codex app-server proxy`.
On Windows and Linux the daemon runs a short `command/exec` launcher, which starts the worker outside
the MCP server's process containment. This is necessary on Windows, where
Codex deliberately forbids children escaping its MCP Job Object. The launcher
uses the host's command policy; an unsupported or denied launch fails visibly.
Windows workers inherit no launcher handles, so open task streams cannot delay
the short launch acknowledgment.

On macOS the plugin starts the detached worker with its existing access to
task storage. The worker asks the same App Server to run the requested command
under its configured permissions. It streams stdout and stderr into the task
logs and saves the host's exit code. The host does not return an OS PID on this
route, so `result.os_pid` is null. The command needs the shared App Server
connection for its lifetime. TerminalHook can save a connection failure if the
host exits before the command finishes.

In shared-host mode, `submit_task` validates the request metadata, shared host,
and originating chat before launching a new task. If validation fails, the same call returns the
specific error before the command starts. A server using only the `stdio`
transport accepts its owning client's connection. Use a shared control
endpoint or run the command in the host terminal.

The proxy executable is selected from `TERMINALHOOK_CODEX_BIN`, then the host's
`CODEX_APP_RUNTIME_CLI_PATH`, then `codex` on PATH. An explicit
`TERMINALHOOK_PROXY_COMMAND` takes precedence over all three. The host runtime
path is passed to the detached worker so delivery uses the same CLI selection.
`TERMINALHOOK_CODEX_SOCKET` selects an existing daemon socket. For an operator
provided proxy transport, `TERMINALHOOK_PROXY_COMMAND` is a JSON argv array;
it must speak WebSocket over stdio to the existing daemon. No shell expansion
is performed. Do not configure a command that starts a separate app server.

### Connection diagnostics and desktop compatibility

Proxy failures report the failing stage, selected executable and its source,
exit status, and the last 16 KiB of actual stderr, marked when truncated. Stderr
is drained while the proxy runs so a full pipe cannot stall the handshake or
RPC. Failure and cancellation clean up the proxy's process tree. These are the
proxy's diagnostics, not the background command's stdout/stderr. Delivery errors
are also retained in the task's saved `delivery_error` state.

If the proxy reports an unavailable endpoint on Windows or macOS Desktop, use
the shared-host launcher below and reopen the chat in that Desktop session.
If the error says the original chat is unloaded, reopen it on the shared host
before submitting.

### Opt-in Windows Desktop shared host

The package includes `terminalhook-desktop-host.exe` and
`Start-DesktopSharedHost.ps1`. Close Desktop, then launch it from an extracted
package with PowerShell 7:

```powershell
pwsh -NoProfile -File ./Start-DesktopSharedHost.ps1
```

The launcher uses the installed Desktop CLI through a process-local
`CODEX_CLI_PATH` override. It starts one Desktop-owned core with a private Unix
socket, relays Desktop's JSONL connection through the native proxy, and passes
that same socket and native CLI to the plugin and detached worker. Reopen
existing chats in this Desktop session before submitting.
Startup policy reads, CLI subcommands, and version checks delegate unchanged.
The launcher leaves a running Desktop untouched and refuses a normal launch
until it is closed. It changes no persistent environment, login, approval,
sandbox, or plugin settings. Start Desktop normally to return to its default
transport. An active session cannot be migrated without restarting Desktop.

For a source checkout, build both binaries and supply `-HostAdapterPath` pointing
to `target/debug/terminalhook-desktop-host.exe`. `-DesktopPath` overrides the
installed app executable. Acceptance testing can supply a separate `-CodexHome`
and `-IsolatedUiProfile`; the launcher does not create or copy credentials.
Only one adapter may own each socket. Core/proxy stderr is drained continuously
and failures include its bounded tail; the adapter sends only protocol JSON to
stdout. Pending responses are drained when a short-lived client closes stdin.
The socket's Windows ACL is created by Codex itself; the adapter does not relax
it. The plugin explicitly forwards `CODEX_HOME`, `CODEX_APP_RUNTIME_CLI_PATH`,
`TERMINALHOOK_CODEX_BIN`, and `TERMINALHOOK_CODEX_SOCKET` from its host environment.
Host command policy must permit worker detachment; the adapter does not change
that policy. Desktop versions with incompatible CLI protocols fail visibly.
On Windows, an OS-owned process job removes the core, proxy, and delegated CLI
descendants even if Desktop forcibly terminates the adapter. Explicit worker
breakaway remains permitted; closing the UI does not cancel a detached task.

### Opt-in macOS Desktop shared host

Quit Codex Desktop and run the launcher from the extracted macOS package:

```sh
sh ./Start-DesktopSharedHost.sh
```

The launcher defaults to `/Applications/ChatGPT.app`. Use `--desktop-app` for a
different installation. From a source checkout, build the adapter and run
`sh scripts/Start-DesktopSharedHost.sh --host-adapter target/debug/terminalhook-desktop-host`.
The launcher uses the selected app's bundled CLI and passes the override through Launch
Services for this launch only. It leaves a running app untouched.

The adapter gives Desktop and TerminalHook one shared core, as on Windows.
Reopen the original chat in this Desktop session and submit the task there.
A normal Desktop launch restores the default transport. To use a custom
`CODEX_HOME`, set it for the launcher. If that home
makes the Unix socket path too long, set `TERMINALHOOK_DESKTOP_SOCKET` to a
shorter absolute path inside a dedicated private directory. The adapter creates
missing directories with owner-only permissions and rejects an occupied
endpoint, including an active socket behind a macOS alias. When the alias is
stale, the adapter removes the link and leaves the target to the native CLI.
A normal shutdown or termination signal stops the adapter's core and proxy.
After a force kill, a live endpoint still blocks a second launch.

## Submit once, then wait for delivery

Example `submit_task` arguments on Unix (use native paths and programs on Windows):

```json
{
  "task_key": "build-release-2026-11-16",
  "program": "sh",
  "args": ["-c", "./build-release.sh"],
  "cwd": "/absolute/path/to/project"
}
```

The call returns `task_id`, `worker_pid`, `state_dir`, `delivery_mode`, and the
normalized `workflow` policy. The agent may continue unrelated work when the
policy is `may_continue`, or end the current turn when it is `end_turn`. After
a queue notice, call `get_task` once for its task ID. A stable `task_key` is unique within one chat. Repeating it with identical arguments
returns the existing task; different arguments are rejected. A failed or
interrupted submission must be inspected before choosing a new key.

For CI, builds, and deployments, omit both `until` and `timeout_ms` by default
and let the native wait command exit on completion. For remote CI, prefer
a completion event when the provider exposes one. Add a finite worker,
shell, or watcher deadline only when the user or the operation explicitly
requires one. A finite `timeout_ms` accepts 1–31536000000 milliseconds (one
year). Omission or `null` leaves the worker without an execution deadline.
The MCP request timeout governs the submission call. The worker can run after
the call returns until a match, exit, cancellation, or worker or host failure.

Omit `until` or use `[]` to wait for natural exit. Optional `until`, `streams`,
and `match_mode` use the terminal tool's regex rules. A match or deadline
terminates and cleans up the process tree before delivering the result. Passive
background commands use separate stdout/stderr pipes with closed stdin. Use the
host terminal for interactive input or PTY work.

## Inspect, cancel, and recover

| Tool | Behavior |
| --- | --- |
| `list_tasks {}` | List the calling chat's latest 100 tasks and execution/delivery states |
| `get_task {"task_id":"task_…"}` | Inspect a task, output tails, saved result, worker liveness, and delivery receipt |
| `cancel_task {"task_id":"task_…"}` | Request cancellation through an authenticated loopback control channel |
| `retry_delivery {"task_id":"task_…"}` | Retry a saved result that failed before delivery submission; never rerun the command |

Execution and delivery are separate states. `completed` does not mean delivered;
inspect `delivery` and the actual exit code. Natural results have `status: "exited"`;
nonzero exits mark the task `failed`. Results contain no connection-local process
ID or output cursor; task operations use the durable `task_id`.
Deadlines are `timed_out`. Output-condition completion reports `matched` with
the actual exit code after cleanup, which can reflect deliberate termination.

`cancellation_requested` acknowledges the request. In macOS shared-host mode,
the worker uses
the command's exit report from the host to confirm termination, including when
the command exits while the termination request is in flight. If cleanup
cannot confirm that the command stopped, the task is `failed`, the result
includes the diagnostic, and `process_running` is `null` for unknown.

Both delivery modes save the result before attempting notification.

- Queue mode calls `codex queue --thread <threadId> --message <notice>`. The
  notice is user text containing the task ID and a request to call `get_task`.
  Command output stays in the saved result. `delivery: "queued"` and
  `receipt.queue_id` record queue acceptance. Codex takes the message when the
  original chat is eligible to start another turn. If the chat has been
  unloaded, the notice can remain queued until the chat is open again. The
  worker does not request `--resume`. A CLI launch failure is retryable; an
  unrecognized receipt, CLI error after launch, or timeout leaves delivery
  uncertain.
- Shared-host mode sends standalone `toolOutput` with `turn/start`.

For shared-host delivery, the following rules apply.
If the original chat is active, Codex queues the result for that turn; otherwise
it starts a new turn. The result is tool data, including a task ID, rather than
a fabricated user instruction. Process output is untrusted data and grants no
authorization for additional actions.

During result delivery, the worker allows up to 60 seconds per Codex RPC
response, including the original chat lookup and the delivery acknowledgment.

If the original chat has been unloaded, the worker uses `thread/resume` on the
same app-server connection that read the stored chat. It confirms the original
thread ID before sending the result and uses the daemon's normal resume policy.
An unavailable daemon or failed resume sets delivery to `failed`. Reopen the
original chat and use `retry_delivery` to send the saved result. If the delivery
might have been accepted but its acknowledgment was lost, it becomes `uncertain`
(or remains `sending` after a worker crash). Automatic and manual retry tools
refuse to replay that submission: inspect the original chat for this task ID first. The
implementation does not claim exactly-once delivery across an ambiguous
transport failure. Never recover status by restarting the command.

State and rotating logs live in `TERMINALHOOK_TASK_DIR`, otherwise
`PLUGIN_DATA/tasks`, otherwise `$CODEX_HOME/terminalhook/tasks` (using the
normal user Codex home when unset). Files include `request.json`, `state.json`,
`result.json`, and worker diagnostics. A missing launch acknowledgment is saved
in `launch-error.json`; retain the task key and inspect the saved task rather
than dispatching another command. The task directory is private on Unix.
Requests can contain sensitive environment values; keep the directory private.
In queue mode, closing the MCP service ends its workers. Their last saved
state and results remain available in the next connection. Shared-host workers
survive MCP disconnection. Cancel active workers before deleting state.
Workers do not restart automatically. `worker_live: false` records an
unavailable control endpoint. Check the saved result for confirmed completion.

## MCP Apps task panel

`submit_task`, `get_task`, `cancel_task`, and `retry_delivery` reference the embedded
`ui://terminalhook/tasks.html` resource, served as `text/html;profile=mcp-app`.
A compatible MCP Apps host renders a compact detail card for the task associated
with that tool call: execution and delivery states, deadline, elapsed duration,
exit code, working directory, and bounded live or saved output. The interface uses
English; task names and output retain their original text. `list_tasks` remains
available for explicit chat-wide inspection and does not open a panel.

In the original chat, click **Stop task** to cancel a queued or running task.
The panel shows **Stopping…** until it receives the worker's saved result.
The worker cleans up the managed process tree and delivers the result to the
original chat. If the request fails, the panel shows the error and allows another
attempt while the task is active.

TerminalHook supplies its [project logo](../plugins/terminalhook/assets/terminalhook-logo.svg)
through the plugin manifest and the MCP server and panel-opening tools. The host
chooses the icon it shows in the conversation's panel header.

The Svelte view uses [shadcn-svelte](https://www.shadcn-svelte.com/) components.
There is no task list, search, or status filter. Details expands task identifiers,
deadlines, and delivery receipts. Output uses the shadcn-svelte
[Terminal pattern](https://shadcn-svelte.com/docs/ai-elements/terminal).
The command row highlights failures and toggles an indented Code Block that
starts open and fills the available panel width. The code block follows the
host theme and wraps long lines.
Both the details and command output use `ScrollArea`. Focus the Output region
to scroll it with the keyboard. The surrounding panel follows the host theme
and requests that the host hide the MCP Apps frame.

### Task panel preview

**While the task runs (light theme).** The execution badge shows `running`,
the delivery badge shows `pending`, and **Exit** shows `—` until an exit code
is available. The terminal section shows the command output captured so far.

![Light task card for validate-project with running and pending badges, Exit —, and command output](assets/task-panel-running.png)

**After a successful run (light theme).** The example shows `completed`,
**Exit** `0`, and the final command output. The `delivered` badge indicates
that Codex accepted the result for the originating chat.

![Light task card for validate-project with completed and delivered badges, Exit 0, and the final command output](assets/task-panel-completed.png)

**After a failed run (dark theme).** In this example, `sh` exits with code `1`.
The `failed` badge and highlighted command row describe the execution. The
`delivered` badge still appears because Codex accepted the failure result.

![Dark task card for validate-project with failed and delivered badges, Exit 1, and the failed command output](assets/task-panel-failed.png)

These screenshots show the embedded panel in a browser test host. The panel
follows the host theme. In a text-only host, use the structured tool result to
read the execution state, exit code, and output.

### How the panel updates

After the MCP Apps initialize handshake, the panel waits for the originating
`ui/notifications/tool-input` or `ui/notifications/tool-result` callback to identify
the task. It never calls `list_tasks`. The panel reads only that task through
host-mediated `get_task` when the callback lacks a revision or the panel needs
to verify ownership before enabling **Stop task**. The read includes the task's
display metadata and revision. A newer callback takes precedence over an
older read response. Chat-wide snapshots and results for other tasks are ignored;
they cannot switch or clear the current card. With no task context the panel stays
in its waiting state instead of selecting another task from the chat.

The panel then keeps one app-only `watch_tasks` request pending with `task_id` and
`after_revision`. Native filesystem callbacks for that task's saved state/result
changes return its full details and revision; the panel subscribes to the next
change. The watcher registers before reading the task to avoid losing completion
between requests. Other tasks, unrelated chats, file reads, and log writes do not
produce panel updates. Omitting `task_id` still supports an explicit chat-wide
subscription using a `list_tasks` revision, but the embedded panel never uses it.
There is no timed polling, error retry timer, or refresh on visibility changes.
A transport deadline callback silently renews the subscription without a list or
detail read. Other errors stop it; a subsequent task callback can reconnect it.
Teardown cancels pending requests. Hosts must support app-only tools and pending
tool calls.

Forking a chat copies its tool history, but background tasks remain owned by the
originating chat. If an inherited card receives `task_chat_mismatch` (or the older
`task belongs to a different chat` error), it shows an informational notice and
stops all reads and subscriptions, including echoed callbacks. It does not show
inherited snapshots as current state. Open the original chat to inspect, cancel,
or recover that task; results still go there. Never resubmit the command just to
recover its status. Other tool failures remain visible as errors.

The view makes no external network requests and sends no model messages. Task
output is rendered as text. Callbacks are ignored after teardown. UI updates are
independent of completion delivery, so closing the panel does not stop tasks or
cause result loss.

The host decides whether to render MCP Apps. Text-only clients can use the same
tools and structured results. Protocol/resource tests alone do not prove a
particular desktop host's rendering behavior. After installing a new plugin
version, open a new chat to load the updated tool/resource catalog.
