import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

test("失效会话的发送与取消错误均携带原请求编号", (t) => {
  const home = mkdtempSync(join(tmpdir(), "driver-missing-session-"));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const commands = [
    { type: "send_message", session_id: "lost", message_id: "send-id", text: "继续" },
    { type: "cancel_message", session_id: "lost", message_id: "cancel-id" },
    { type: "shutdown" },
  ];
  const driver = fileURLToPath(new URL("../driver.mjs", import.meta.url));
  const run = spawnSync(process.execPath, [driver, "--api-base", "http://127.0.0.1:1", "--model", "offline"], {
    env: { ...process.env, DSH_HOME: home, DEEPSEEK_API_KEY: "offline" },
    input: commands.map((cmd) => JSON.stringify(cmd)).join("\n") + "\n",
    encoding: "utf8", timeout: 30000,
  });
  assert.ifError(run.error);
  assert.equal(run.status, 0, run.stderr);
  const errors = run.stdout.trim().split(/\r?\n/).map((line) => JSON.parse(line))
    .filter((event) => event.type === "error" && event.session_id === "lost" && event.code === "session_not_found");
  assert.deepEqual(errors.map((event) => event.message_id).sort(), ["cancel-id", "send-id"]);
});
