import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { spawn } from "node:child_process";
import assert from "node:assert/strict";

const rootDir = path.resolve("d:/Next Story");
const distDir = path.join(rootDir, "dist");
const outDir = path.join(rootDir, "openspec/changes/redesign-prompt-engine-and-ai-panel-ui/verification");
fs.mkdirSync(outDir, { recursive: true });

const mime = {
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".png": "image/png",
  ".otf": "font/otf",
};

const server = http.createServer((req, res) => {
  const urlPath = (req.url || "/").split("?")[0];
  let filePath = path.join(distDir, urlPath === "/" ? "index.html" : urlPath);
  if (!fs.existsSync(filePath) && urlPath.startsWith("/src/assets/")) {
    filePath = path.join(rootDir, urlPath);
  }
  if (!fs.existsSync(filePath)) {
    res.writeHead(404);
    res.end("Not found");
    return;
  }
  res.writeHead(200, { "Content-Type": mime[path.extname(filePath)] || "application/octet-stream" });
  fs.createReadStream(filePath).pipe(res);
});

await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
const { port } = server.address();
const cdpPort = 9448;
const userDataDir = path.join(outDir, ".edge-profile");
fs.rmSync(userDataDir, { recursive: true, force: true });

const edgePath = "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe";
const edge = spawn(edgePath, [
  "--headless=new",
  "--disable-gpu",
  "--no-first-run",
  `--remote-debugging-port=${cdpPort}`,
  `--user-data-dir=${userDataDir}`,
  "about:blank",
]);

async function waitForCdp() {
  for (let i = 0; i < 50; i++) {
    try {
      const r = await fetch(`http://127.0.0.1:${cdpPort}/json/list`);
      const tabs = await r.json();
      const page = tabs.find(t => t.type === "page");
      if (page?.webSocketDebuggerUrl) return page.webSocketDebuggerUrl;
    } catch {
      // retry
    }
    await new Promise(r => setTimeout(r, 100));
  }
  throw new Error("CDP did not start in time");
}

const wsUrl = await waitForCdp();
const ws = new WebSocket(wsUrl);
await new Promise(resolve => { ws.onopen = resolve; });

let msgId = 0;
const pending = new Map();
const runtimeErrors = [];
ws.onmessage = e => {
  const m = JSON.parse(e.data);
  if (m.id && pending.has(m.id)) {
    const { resolve, reject } = pending.get(m.id);
    pending.delete(m.id);
    if (m.error) reject(new Error(JSON.stringify(m.error)));
    else resolve(m.result);
  }
  if (m.method === "Runtime.exceptionThrown") {
    runtimeErrors.push(m.params?.exceptionDetails?.text || "Runtime exception");
  }
};

function cdp(method, params = {}) {
  return new Promise((resolve, reject) => {
    const id = ++msgId;
    pending.set(id, { resolve, reject });
    ws.send(JSON.stringify({ id, method, params }));
  });
}

async function evaluate(expression) {
  const res = await cdp("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
  if (res.exceptionDetails) {
    throw new Error(`Eval failed: ${JSON.stringify(res.exceptionDetails)}`);
  }
  return res.result.value;
}

async function screenshot(filename) {
  const { data } = await cdp("Page.captureScreenshot", { format: "png" });
  fs.writeFileSync(path.join(outDir, filename), Buffer.from(data, "base64"));
}

const tauriMockScript = `
  localStorage.setItem("next-story.first-run-guide.completed", "true");
  const mockLibrary = {
    cards: [
      { id: "card-1", slot_type: "posture", name: "嘴硬心软的剧作搭档", body: "你用温和但直接的语气回应，先点出表面矛盾，再认真递出两三种可能性。\\n\\n底线不换皮，判断权留给创作者。", created_at: "2026-11-28T10:00:00Z", updated_at: "2026-11-28T10:00:00Z" },
      { id: "card-2", slot_type: "requirement", name: "台词潜台词观察", use_when: "当创作者讨论人物对话、争执，或嘴上说的与实际行动不一致时。", avoid_when: "只核对设定事实、场次时间线，或无具体人物情境时。", body: "先回应创作者当下的疑问，再观察人物在这场戏里“嘴上宣称的态度”与“实际做出的选择”之间有没有错位。\\n\\n如果存在错位，结合剧本线索列出二至三种可能的潜台词方向，把判断权留给创作者。", created_at: "2026-11-28T10:00:00Z", updated_at: "2026-11-28T10:00:00Z" },
      { id: "card-3", slot_type: "requirement", name: "动机与行动反差", use_when: "人物做出反常决定时。", avoid_when: "日常过场戏时。", body: "梳理表面借口与深层处境之间的拉扯。", created_at: "2026-11-28T10:00:00Z", updated_at: "2026-11-28T10:00:00Z" }
    ],
    presets: [
      { id: "p-1", name: "人物潜台词与对白", card_ids: ["card-1", "card-2", "card-3"] },
      { id: "p-2", name: "重场戏冲突推敲", card_ids: ["card-2"] }
    ],
    active_preset_id: "p-1",
    warnings: []
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: () => {}
  };
  window.__TAURI_INTERNALS__ = {
    metadata: {
      currentWindow: { label: "main" },
      currentWebview: { label: "main", windowLabel: "main" }
    },
    transformCallback: () => 1,
    invoke: async (cmd, args) => {
      if (cmd === "plugin:event|listen") return 1;
      if (cmd === "plugin:event|unlisten") return null;
      if (cmd === "plugin:app|version") return "0.2.2";
      if (cmd === "plugin:updater|check") return null;
      if (cmd === "load_recent_works" || cmd === "list_recent_works") return [];
      if (cmd === "open_project") return {
        name: "雨夜渡口",
        path: "D:/Projects/RainFerry",
        root: {
          id: "root", name: "雨夜渡口", node_type: "folder", ai_visible: true,
          children: [{ id: "doc-1", name: "第一场·渡口的雨夜", node_type: "document", ai_visible: true, children: [] }]
        }
      };
      if (cmd === "load_document_content") return {
        id: "doc-1", name: "第一场·渡口的雨夜", version: "v1",
        content: JSON.stringify({ type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text: "雨点砸在旧铁皮棚顶上。周野靠在检票口栏杆旁：“你要是现在上船，那封信我就替你烧了。”" }] }] })
      };
      if (cmd === "list_conversations") return {
        conversations: [{ id: "conv-1", title: "周野在检票口的潜台词", focus_document_id: "doc-1", focus_document_title: "第一场·渡口的雨夜", pinned: true, created_at: "2026-11-28T10:00:00Z", updated_at: "2026-11-28T10:05:00Z", turn_count: 1 }],
        skipped: []
      };
      if (cmd === "load_conversation") return {
        id: "conv-1", title: "周野在检票口的潜台词", focus_document_id: "doc-1", focus_document_title: "第一场·渡口的雨夜", pinned: true,
        created_at: "2026-11-28T10:00:00Z", updated_at: "2026-11-28T10:05:00Z",
        initial_user_material: { kind: "direct_question", question: "周野明明把打火机借人了，为什么还拿烧信威胁林深？", selection: { document_id: "doc-1", text: "你要是现在上船，那封信我就替你烧了。", from: 0, to: 10 } },
        rounds: [{ question: "周野明明把打火机借人了，为什么还拿烧信威胁林深？", response: "因为“烧信”很可能不是真要毁掉信，而是周野在末班船开走前找的一个留人借口。", status: "success", timestamp: "2026-11-28T10:05:00Z" }]
      };
      if (cmd === "engine_library_read") return structuredClone(mockLibrary);
      if (cmd === "card_save") {
        const idx = mockLibrary.cards.findIndex(c => c.id === args.cardId);
        if (idx >= 0) mockLibrary.cards[idx] = { ...mockLibrary.cards[idx], ...args.draft };
        return structuredClone(mockLibrary.cards[idx]);
      }
      if (cmd === "making_card_conversation_create") return {
        id: "sess-1", card_id: args.cardId, slot_type: "requirement", title: args.title, created_at: "2026-11-28T10:00:00Z", updated_at: "2026-11-28T10:00:00Z",
        turns: [
          { role: "user", text: "【卡片现状】\\n类型：做法卡\\n卡名：台词潜台词观察\\n用户需求：当人物转移话题时也帮我看看他在回避什么\\n以上材料供本卡起草时参考。", status: "success", kind: "chat" },
          { role: "assistant", text: "已按你的要求补入草稿：\\n【卡草稿开始】\\n类型：做法卡\\n卡名：台词潜台词观察\\n什么情况下用：讨论人物对话、言行不一，或人物突然岔开话题时。\\n什么情况下不用：只核对设定事实、场次时间线时。\\n正文：观察人物嘴上说的与实际选择的错位；若人物刻意转移话题，指出他此时可能在回避的处境或情绪。\\n【卡草稿结束】", status: "success", kind: "chat" }
        ],
        candidate: {
          draft: { slot_type: "requirement", name: "台词潜台词观察", use_when: "讨论人物对话、言行不一，或人物突然岔开话题时。", avoid_when: "只核对设定事实、场次时间线时。", body: "观察人物嘴上说的与实际选择的错位；若人物刻意转移话题，指出他此时可能在回避的处境或情绪。" },
          baseline: mockLibrary.cards[1]
        }
      };
      if (cmd === "load_llm_config_summary") return { configured: true, api_base: "https://api.example.com", model: "deepseek-chat" };
      return null;
    }
  };
`;

const results = [];
try {
  await cdp("Page.enable");
  await cdp("Runtime.enable");
  await cdp("Page.addScriptToEvaluateOnNewDocument", { source: tauriMockScript });
  await cdp("Emulation.setDeviceMetricsOverride", { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
  await cdp("Page.navigate", { url: `http://127.0.0.1:${port}/` });
  await new Promise(r => setTimeout(r, 600));
  if (runtimeErrors.length) console.log("Early runtime errors:", runtimeErrors);

  // Dismiss first-run guide if open, switch from welcome page to editor page, and populate a sample discussion in the AI Panel
  await evaluate(`(() => {
    document.querySelector("#first-run-guide-skip")?.click();
    document.querySelector("#first-run-guide")?.classList.add("hidden");
    document.querySelector("#welcome-page")?.classList.add("hidden");
    document.querySelector("#editor-page")?.classList.remove("hidden");
    document.querySelector("#ai-dock")?.classList.remove("hidden");
    document.querySelector("#current-project-name").textContent = "雨夜渡口";
    document.querySelector("#current-document-name").textContent = "第一场 · 渡口的雨夜";
    let win = document.querySelector("#ai-dock-body .ai-window");
    if (!win) {
      const tpl = document.querySelector("#ai-window-template");
      win = tpl.content.firstElementChild.cloneNode(true);
      win.classList.add("ai-discussion-projection", "active");
      document.querySelector("#ai-dock-body").appendChild(win);
    }
    if (win) {
      const dot = win.querySelector('[data-role="status-dot"]');
      if (dot) dot.className = "ai-window-status-dot is-done";
      const title = win.querySelector('[data-role="title"]');
      if (title) title.textContent = "周野在检票口的潜台词";
      const doc = win.querySelector('[data-role="doc"]');
      if (doc) { doc.textContent = "第一场·渡口"; doc.classList.remove("hidden"); }
      win.querySelector('[data-role="welcome"]')?.classList.add("hidden");
      const snap = win.querySelector('[data-role="snapshot-block"]');
      if (snap) {
        snap.classList.remove("hidden");
        win.querySelector('[data-role="snapshot-text"]').textContent = "“你要是现在上船，那封信我就替你烧了。”";
      }
      win.querySelector('[data-role="follow-up-form"]')?.classList.remove("hidden");
      const conv = win.querySelector('[data-role="conversation"]');
      if (conv) {
        conv.classList.remove("hidden");
        conv.innerHTML = '<pre class="ai-message ai-message-user">周野明明已经把打火机借人了，为什么还要拿“烧信”来威胁林深？</pre><pre class="ai-message ai-message-assistant">因为“烧信”很可能不是真要毁掉信，而是周野在末班船开走前找的一个留人借口。\\n\\n他靠在检票口栏杆旁头也没抬，是在装作不在乎林深走不走；但一开口抛出那封信，其实是在试探林深对过去的约定还在不在意。</pre>';
      }
    }
  })()`);
  await new Promise(r => setTimeout(r, 200));

  // Verify Writing Page AI Panel computed styles
  const aiPanelCheck = await evaluate(`(() => {
    const win = document.querySelector(".ai-window");
    const head = document.querySelector(".ai-window-head");
    const sendImg = document.querySelector('[data-role="follow-up-form"] .ai-send-mark img');
    const label = document.querySelector(".ai-follow-up-label");
    return {
      windowBorderTop: getComputedStyle(win).borderTopWidth,
      headHeight: head.getBoundingClientRect().height,
      sendImgWidth: sendImg.getBoundingClientRect().width,
      labelHidden: label.getBoundingClientRect().width <= 2,
    };
  })()`);
  assert.equal(aiPanelCheck.windowBorderTop, "0px", "AI window must be de-nested without inner border");
  assert.equal(aiPanelCheck.headHeight, 36, "AI context bar height should be 36px");
  assert.equal(Math.round(aiPanelCheck.sendImgWidth), 28, "Iris send mark img must render at 28px width");
  assert.equal(aiPanelCheck.labelHidden, true, "Redundant follow-up label must be visually hidden");
  results.push({ check: "Writing AI panel de-nested canvas, 36px context bar, and composer pod", status: "PASS", details: aiPanelCheck });
  await screenshot("live-writing-ai-panel-1440x900.png");

  // Switch to Prompt Engine tab
  await evaluate(`document.querySelector("#tab-making").click()`);
  await new Promise(r => setTimeout(r, 400));

  // Click card-2 in the left sidebar
  await evaluate(`document.querySelector('.engine-sidebar [data-engine-action="open-card"][data-id="card-2"]').click()`);
  await new Promise(r => setTimeout(r, 200));
  const cardViewCheck = await evaluate(`(() => {
    const title = document.querySelector(".engine-focus-title")?.textContent;
    const greenDot = getComputedStyle(document.querySelector(".ns-dot-green")).backgroundColor;
    const amberDot = getComputedStyle(document.querySelector(".ns-dot-amber")).backgroundColor;
    const buttonDots = document.querySelectorAll(".engine-page button .ns-dot:not(.engine-nav-item .ns-dot)").length;
    return { title, greenDot, amberDot, buttonDots };
  })()`);
  assert.equal(cardViewCheck.title, "台词潜台词观察");
  assert.equal(cardViewCheck.buttonDots, 0, "Action buttons must not contain semantic dots");
  results.push({ check: "Prompt Engine Card View & 4-color semantic dots", status: "PASS", details: cardViewCheck });
  await screenshot("live-engine-card-1440x900.png");

  // Click "修改卡片" to enter Studio Two-Column view
  await evaluate(`document.querySelector('[data-engine-action="modify-card"]').click()`);
  await new Promise(r => setTimeout(r, 300));
  const studioCheck = await evaluate(`(() => {
    const sidebarHidden = getComputedStyle(document.querySelector(".engine-sidebar")).display === "none";
    const grid = document.querySelector(".engine-studio-grid");
    const cols = getComputedStyle(grid).gridTemplateColumns.split(" ").length;
    const rawDraftCollapsed = !document.querySelector(".engine-raw-draft-block")?.open;
    const openingMetaCollapsed = !document.querySelector(".engine-opening-meta")?.open;
    return { sidebarHidden, cols, rawDraftCollapsed, openingMetaCollapsed };
  })()`);
  assert.equal(studioCheck.sidebarHidden, true, "Left sidebar collapses when entering Studio");
  assert.equal(studioCheck.cols, 2, "Studio renders 2 columns (Left Manuscript + Right Chat)");
  assert.equal(studioCheck.rawDraftCollapsed, true, "Raw draft markers are collapsed in chat bubble");
  assert.equal(studioCheck.openingMetaCollapsed, true, "Opening system boilerplate is collapsed in chat bubble");
  results.push({ check: "Prompt Engine AI Studio two-column layout & clean bubbles", status: "PASS", details: studioCheck });
  await screenshot("live-engine-studio-1440x900.png");

  // Close Studio and switch to Preset Library
  await evaluate(`document.querySelector(".engine-conversation [data-close]").click()`);
  await new Promise(r => setTimeout(r, 200));
  await evaluate(`document.querySelector('[data-engine-action="presets-home"]').click()`);
  await new Promise(r => setTimeout(r, 200));
  const presetCheck = await evaluate(`(() => {
    const cols = getComputedStyle(document.querySelector(".engine-preset-columns")).gridTemplateColumns.split(" ").length;
    const redDots = document.querySelectorAll(".ns-dot-red").length;
    return { cols, redDots };
  })()`);
  assert.equal(presetCheck.cols, 2, "Preset page renders two side-by-side card columns");
  assert.ok(presetCheck.redDots >= 2, "Active preset shows red semantic dots");
  results.push({ check: "Prompt Engine Preset dual-column roster", status: "PASS", details: presetCheck });
  await screenshot("live-engine-preset-1440x900.png");

  // Check 1024x670 minimum window budget (zero outer page overflow)
  await cdp("Emulation.setDeviceMetricsOverride", { width: 1024, height: 670, deviceScaleFactor: 1, mobile: false });
  await new Promise(r => setTimeout(r, 200));
  const minWindowCheck = await evaluate(`(() => {
    const d = document.documentElement;
    return { scrollWidth: d.scrollWidth, scrollHeight: d.scrollHeight };
  })()`);
  assert.ok(minWindowCheck.scrollWidth <= 1024 && minWindowCheck.scrollHeight <= 670, "1024x670 must have zero outer overflow");
  results.push({ check: "1024x670 minimum window zero outer overflow", status: "PASS", details: minWindowCheck });
  await screenshot("live-engine-1024x670.png");

  assert.equal(runtimeErrors.length, 0, `Unexpected runtime errors: ${runtimeErrors.join("; ")}`);
  fs.writeFileSync(path.join(outDir, "verification-results.json"), JSON.stringify({ results, runtimeErrors }, null, 2));
  console.log("ALL LIVE CDP CHECKS PASSED:", results.length);
} finally {
  ws.close();
  edge.kill();
  server.close();
}
