"""Exercise the default queue route using a local CLI fixture and real stdio."""
import json
import os
from pathlib import Path
import shlex
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

from test_mcp import Client

OWNER = "01a1e361-731f-7020-8ba1-5fb700728b78"
QUEUE_ID = "01a1e361-731f-7020-8ba1-5fb700728b79"
COMMAND_OUTPUT = "NATIVE_QUEUE_TASK_RESULT"
CLI = """
import json
import sys
from pathlib import Path

root = Path(__file__).parent
args = sys.argv[1:]
if args == ["queue", "--help"]:
    if not (root / "unsupported").exists():
        print("codex queue --thread <THREAD> --message <TEXT>")
    sys.exit(0)
_, thread_flag, thread_id, message_flag, message = args
assert args[:2] == ["queue", "--thread"] and message_flag == "--message", args
with (root / "queue-calls.jsonl").open("a", encoding="utf-8") as log:
    receipt = next((root / "tasks").glob("task_*/result.json"))
    print(json.dumps({"thread_id": thread_id, "message": message,
                      "saved": json.loads(receipt.read_text(encoding="utf-8"))}), file=log)
if (root / "queue-error").exists():
    print("completion receipt interrupted", file=sys.stderr)
    sys.exit(1)
print(f"Queued message 01a1e361-731f-7020-8ba1-5fb700728b79 for thread {thread_id}.")
"""


class QueueCompletionTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix="terminalhook queue ")
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        script = self.root / "fake-codex.py"
        script.write_text(CLI, encoding="utf-8")
        if os.name == "nt":
            launcher = self.root / "fake-codex.cmd"
            launcher.write_text(f'@"{sys.executable}" "{script}" %*\n', encoding="utf-8")
        else:
            launcher = self.root / "fake-codex"
            launcher.write_text(
                f"#!/bin/sh\nexec {shlex.quote(sys.executable)} {shlex.quote(str(script))} \"$@\"\n",
                encoding="utf-8",
            )
            launcher.chmod(0o700)
        environment = patch.dict(os.environ, {
            "TERMINALHOOK_TASK_DIR": str(self.root / "tasks"),
            "TERMINALHOOK_CODEX_BIN": str(launcher),
        })
        environment.start()
        self.addCleanup(environment.stop)
        os.environ.pop("TERMINALHOOK_CODEX_SOCKET", None)
        os.environ.pop("TERMINALHOOK_PROXY_COMMAND", None)
        self.client = Client()
        self.addCleanup(self.client.close)
        self.ident = 1

    def call(self, tool, arguments):
        self.ident += 1
        self.client.send("tools/call", {
            "name": tool, "arguments": arguments, "_meta": {"threadId": OWNER},
        }, self.ident)
        return self.client.result()

    def request(self):
        return {
            "task_key": "queue-probe",
            "program": sys.executable,
            "args": ["-c", f"print({COMMAND_OUTPUT!r})"],
            "cwd": str(self.root),
            "workflow": {
                "version": 1,
                "delivery": "queue",
                "continuation": "end_turn",
            },
        }

    def finished(self, task_id):
        started = time.monotonic()
        while time.monotonic() - started < 10:
            state = self.call("get_task", {"task_id": task_id})
            if state["delivery"] in ("queued", "uncertain", "failed"):
                return state
            time.sleep(0.025)
        self.fail(state)

    def calls(self):
        return [
            json.loads(line) for line in
            (self.root / "queue-calls.jsonl").read_text(encoding="utf-8").splitlines()
        ]

    def test_default_queue_notifies_the_origin_after_saving_the_tool_result(self):
        submit = self.call("submit_task", self.request())
        self.assertEqual(submit["status"], "submitted", submit)
        self.assertEqual(submit["worker_pid"], self.client.proc.pid)
        self.assertEqual(submit["delivery_mode"], "queue")
        state = self.finished(submit["task_id"])
        self.assertEqual(state["status"], "completed")
        self.assertEqual(state["delivery"], "queued", state)
        self.assertEqual(state["workflow"]["delivery"], "queue")
        self.assertEqual(state["continuation"], "end_turn")
        self.assertEqual(state["receipt"], {"queue_id": QUEUE_ID})
        self.assertEqual(state["result"]["exit_code"], 0)
        self.assertIn(COMMAND_OUTPUT, state["result"]["output_tail"]["stdout"])
        notice, = self.calls()
        self.assertEqual(notice["thread_id"], OWNER)
        self.assertEqual(notice["saved"], state["result"])
        self.assertIn("get_task once", notice["message"])
        self.assertIn(submit["task_id"], notice["message"])
        self.assertNotIn(COMMAND_OUTPUT, notice["message"])
        self.assertEqual(self.call("retry_delivery", {"task_id": submit["task_id"]})["delivery"], "queued")
        self.assertTrue(self.call("submit_task", self.request())["reused"])
        self.assertEqual(self.calls(), [notice])

    def test_missing_queue_support_is_reported_before_creating_a_task(self):
        (self.root / "unsupported").touch()
        rejected = self.call("submit_task", self.request())
        self.assertEqual(rejected["status"], "error")
        self.assertIn("needs a Codex CLI", rejected["message"])
        self.assertFalse(list((self.root / "tasks").glob("task_*")))

    def test_daemon_requires_an_explicit_shared_host_before_creating_a_task(self):
        request = self.request()
        request["workflow"] = {
            "version": 1,
            "delivery": "daemon",
            "continuation": "may_continue",
        }
        rejected = self.call("submit_task", request)
        self.assertEqual(rejected["status"], "error")
        self.assertIn("workflow.delivery=daemon", rejected["message"])
        self.assertFalse(list((self.root / "tasks").glob("task_*")))

    def test_uncertain_queue_delivery_preserves_the_result_without_replay(self):
        (self.root / "queue-error").touch()
        task = self.call("submit_task", self.request())
        state = self.finished(task["task_id"])
        self.assertEqual(state["delivery"], "uncertain", state)
        self.assertEqual(state["result"]["exit_code"], 0)
        self.assertIn("completion receipt interrupted", state["delivery_error"])
        rejected = self.call("retry_delivery", {"task_id": task["task_id"]})
        self.assertIn("uncertain", rejected["message"])
        self.assertEqual(len(self.calls()), 1)
