import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { spawn } from "node:child_process";
import assert from "node:assert/strict";

const rootDir = path.resolve("d:/Next Story");
const distDir = path.join(rootDir, "dist");
const outDir = path.join(rootDir, "openspec/changes/refine-prompt-engine-and-ui-layout/verification");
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
const cdpPort = 9451;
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
  for (let i = 0; i < 60; i++) {
    try {
      const r = await fetch(`http://127.0.0.1:${cdpPort}/json/list`);
      const tabs = await r.json();
      const page = tabs.find(t => t.type === "page");
      if (page?.webSocketDebuggerUrl) return page.webSocketDebuggerUrl;
    } catch { /* retry */ }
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
  if (res.exceptionDetails) throw new Error(`Eval failed: ${JSON.stringify(res.exceptionDetails)}`);
  return res.result.value;
}

async function screenshot(filename) {
  const { data } = await cdp("Page.captureScreenshot", { format: "png" });
  fs.writeFileSync(path.join(outDir, filename), Buffer.from(data, "base64"));
}

const tauriMockScript = `
  localStorage.setItem("next-story.first-run-guide.completed", "true");
  const extraCards = Array.from({ length: 10 }, (_, i) => ({
    id: "ex-" + i,
    slot_type: i < 4 ? "posture" : "requirement",
    name: i < 4 ? ("说法示例 " + (i + 1)) : ("做法示例 " + (i - 3)),
    use_when: i >= 4 ? "当需要排查节奏时使用。" : undefined,
    avoid_when: i >= 4 ? "自由发散阶段不用。" : undefined,
    body: "示例正文内容 " + (i + 1),
    created_at: "2026-11-28T10:00:00Z",
    updated_at: "2026-11-28T10:00:00Z",
  }));
  const mockLibrary = {
    cards: [
      { id: "card-1", slot_type: "posture", name: "直接犀利但不越界", body: "用直接、清醒的语气回应，讲清文本线索；判断权留给创作者。", created_at: "2026-11-28T10:00:00Z", updated_at: "2026-11-28T10:00:00Z" },
      { id: "card-2", slot_type: "requirement", name: "人物台词潜台词观察", use_when: "打磨人物对话时使用。", avoid_when: "只核对剧情事实时不用。", body: "观察话语与行动之间的落差，指出可能藏着潜台词的位置并说明依据。", created_at: "2026-11-28T10:00:00Z", updated_at: "2026-11-28T10:00:00Z" },
      ...extraCards,
    ],
    presets: [
      { id: "p-1", name: "人物潜台词与对白", card_ids: ["card-1", "card-2", "ex-4", "ex-5"] },
      { id: "p-2", name: "重场戏冲突推敲", card_ids: ["card-2"] },
    ],
    active_preset_id: "p-1",
    warnings: [],
  };
  const mockProject = {
    path: "D:/MockProject",
    name: "测试剧本示例项目",
    version: 3,
    tree: {
      nodes: [
        { id: "doc-1", name: "第三场 · 车站告别", node_type: "document", parent_id: null, order: 0, ai_visible: true, updated_at: "2026-11-28T12:00:00Z" },
      ],
      recycle_bin: [],
    },
    current_document_id: "doc-1",
    documents: {
      "doc-1": { version: 3, content: { type: "doc", content: [{ type: "paragraph", content: [{ type: "text", text: "车站广播响起，两人沉默对视。" }] }] } },
    },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    transformCallback(fn) { const id = Math.floor(Math.random() * 1e9); window["_" + id] = fn; return id; },
    unregisterCallback() {},
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
    async invoke(cmd, args) {
      if (cmd === "engine_library_read") return structuredClone(mockLibrary);
      if (cmd === "making_card_conversation_list") {
        if (args?.owner?.kind === "pending") {
          return { records: [{ id: "draft-1", card_id: null, slot_type: "posture", title: "温和追问人物动机", created_at: "2026-11-28T10:00:00Z", updated_at: "2026-11-28T10:00:00Z" }], warnings: [] };
        }
        return { records: [{ id: "sess-1", card_id: args?.owner?.card_id || "card-2", slot_type: "requirement", title: "调整潜台词写法", created_at: "2026-11-28T10:00:00Z", updated_at: "2026-11-28T10:00:00Z" }], warnings: [] };
      }
      if (cmd === "making_card_conversation_load") {
        return { id: args.conversationId, card_id: args?.owner?.card_id || null, slot_type: "requirement", title: "会话", created_at: "2026-11-28T10:00:00Z", updated_at: "2026-11-28T10:00:00Z", turns: [] };
      }
      if (cmd === "engine_card_history") {
        return [{ seq: 1, saved_at: "2026-11-28 09:00", action: "save", slot_type: "requirement", name: "人物台词潜台词观察", body: "旧版正文内容。", use_when: "打磨对话时。", avoid_when: "核对事实时。" }];
      }
      if (cmd === "trial_card_list") return { records: [], warnings: [] };
      if (cmd === "list_recent_projects") return [{ path: mockProject.path, name: mockProject.name, last_opened_at: "2026-11-28T12:00:00Z" }];
      if (cmd === "open_project") return { project_path: mockProject.path, project_name: mockProject.name, tree: mockProject.tree, version: 3 };
      if (cmd === "read_content_tree") return mockProject.tree;
      if (cmd === "read_document_body") return { body: JSON.stringify(mockProject.documents["doc-1"]), version: "v1" };
      if (cmd === "list_conversations") return [];
      if (cmd === "load_llm_config") return { base_url: "https://api.example.com/v1", model: "test-model", has_api_key: true };
      if (cmd === "plugin:event|listen") return 1;
      if (cmd === "plugin:event|unlisten") return null;
      if (cmd === "plugin:app|version") return "0.3.0";
      if (cmd === "plugin:updater|check") return null;
      if (cmd === "load_recent_works" || cmd === "list_recent_works") return [];
      return null;
    },
  };
`;

const results = {};
try {
  await cdp("Page.enable");
  await cdp("Runtime.enable");
  await cdp("Emulation.setDeviceMetricsOverride", { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
  await cdp("Page.addScriptToEvaluateOnNewDocument", { source: tauriMockScript });
  await cdp("Page.navigate", { url: `http://127.0.0.1:${port}/index.html` });
  await new Promise(r => setTimeout(r, 1200));

  // Open workspace view cleanly
  await evaluate(`(() => {
    document.querySelector("#first-run-guide-skip")?.click();
    document.querySelector("#first-run-guide")?.classList.add("hidden");
    document.querySelector("#welcome-page")?.classList.add("hidden");
    document.querySelector("#editor-page")?.classList.remove("hidden");
    const pn = document.getElementById("current-project-name"); if (pn) pn.textContent = "测试剧本示例项目";
    const fpn = document.getElementById("fm-project-name"); if (fpn) fpn.textContent = "测试剧本示例项目";
    const dn = document.getElementById("current-document-name"); if (dn) dn.textContent = "第三场 · 车站告别";
  })()`);
  await new Promise(r => setTimeout(r, 400));

  // 1. Writing page: check #btn-ordered-list horizontal center vs #btn-bullet-list
  const writingMetrics = await evaluate(`(() => {
    const bullet = document.getElementById('btn-bullet-list')?.getBoundingClientRect();
    const ordered = document.getElementById('btn-ordered-list')?.getBoundingClientRect();
    const caret = document.getElementById('btn-ordered-list-style')?.getBoundingClientRect();
    return {
      bulletCenterX: bullet ? +(bullet.left + bullet.width / 2).toFixed(2) : null,
      orderedCenterX: ordered ? +(ordered.left + ordered.width / 2).toFixed(2) : null,
      deltaX: bullet && ordered ? +Math.abs((bullet.left + bullet.width / 2) - (ordered.left + ordered.width / 2)).toFixed(2) : null,
      orderedWidth: ordered ? +ordered.width.toFixed(1) : null,
      caretVisible: !!(caret && caret.width > 0 && caret.height > 0),
    };
  })()`);
  results.writingToolbar = writingMetrics;
  assert.ok(writingMetrics.deltaX !== null && writingMetrics.deltaX <= 0.5, `Ordered list center delta too large: ${JSON.stringify(writingMetrics)}`);
  assert.equal(writingMetrics.orderedWidth, 36);
  await screenshot("live-writing-toolbar-1440x900.png");

  // 2. Document Management: check 4 buttons horizontal centering relative to toolbar
  await evaluate(`document.getElementById('tab-files').click()`);
  await new Promise(r => setTimeout(r, 400));
  const fmMetrics = await evaluate(`(() => {
    const bar = document.querySelector('.file-manager-toolbar')?.getBoundingClientRect();
    const actions = document.querySelector('.file-manager-actions')?.getBoundingClientRect();
    return {
      barCenterX: bar ? +(bar.left + bar.width / 2).toFixed(2) : null,
      actionsCenterX: actions ? +(actions.left + actions.width / 2).toFixed(2) : null,
      centerDeltaX: bar && actions ? +Math.abs((bar.left + bar.width / 2) - (actions.left + actions.width / 2)).toFixed(2) : null,
    };
  })()`);
  results.fileManagement = fmMetrics;
  assert.ok(fmMetrics.centerDeltaX !== null && fmMetrics.centerDeltaX <= 2, `FM buttons not centered: ${JSON.stringify(fmMetrics)}`);
  await screenshot("live-files-centered-1440x900.png");

  // 3. Prompt Engine: Preset page (default landing) + 5-stage visual structure diagram
  await evaluate(`document.getElementById('tab-making').click()`);
  await new Promise(r => setTimeout(r, 500));
  await evaluate(`document.querySelector('[data-engine-action="inspect-node"][data-id="guardrails"]')?.click()`);
  await new Promise(r => setTimeout(r, 200));
  const presetMetrics = await evaluate(`(() => {
    const text = document.getElementById('module-making')?.textContent || '';
    return {
      hasDiagram: !!document.querySelector('.engine-diagram'),
      hasGuardrailDetail: !!document.querySelector('.engine-node-detail'),
      noLegacyOrRefresh: !text.includes('旧记录') && !text.includes('重新读取'),
      colCount: document.querySelectorAll('.engine-slot-col').length,
    };
  })()`);
  results.presetPage = presetMetrics;
  assert.equal(presetMetrics.hasDiagram, true);
  assert.equal(presetMetrics.hasGuardrailDetail, true);
  assert.equal(presetMetrics.noLegacyOrRefresh, true);
  await screenshot("live-engine-preset-1440x900.png");

  // 4. Prompt Engine: Cards page — dual independent panes + draft item + 0px button jump across Edit / Trial / Assist
  await evaluate(`document.querySelector('[data-engine-action="cards-home"]')?.click()`);
  await new Promise(r => setTimeout(r, 300));
  await evaluate(`document.querySelector('[data-engine-action="open-card"][data-id="card-2"]')?.click()`);
  await new Promise(r => setTimeout(r, 200));

  const getBtnRects = () => evaluate(`(() => {
    const btns = Array.from(document.querySelectorAll('.engine-topbar-right > button'));
    return btns.map(b => {
      const r = b.getBoundingClientRect();
      return { text: b.textContent.trim(), left: +r.left.toFixed(1), top: +r.top.toFixed(1), width: +r.width.toFixed(1) };
    });
  })()`);

  const rectsView = await getBtnRects();
  await screenshot("live-engine-card-view-1440x900.png");

  // Click 直接编辑
  await evaluate(`document.querySelector('[data-engine-action="toggle-edit"]')?.click()`);
  await new Promise(r => setTimeout(r, 200));
  const rectsEdit = await getBtnRects();

  // Click 试问
  await evaluate(`document.querySelector('[data-engine-action="toggle-dock"][data-id="trial"]')?.click()`);
  await new Promise(r => setTimeout(r, 300));
  const rectsTrial = await getBtnRects();
  const trialTitleText = await evaluate(`document.querySelector('[data-trial-focus-bar]')?.textContent || ''`);
  await screenshot("live-engine-card-trial-1440x900.png");

  // Click AI 陪改
  await evaluate(`document.querySelector('[data-engine-action="toggle-dock"][data-id="assist"]')?.click()`);
  await new Promise(r => setTimeout(r, 300));
  const rectsAssist = await getBtnRects();
  await screenshot("live-engine-card-assist-1440x900.png");

  results.buttonJumpCheck = { rectsView, rectsEdit, rectsTrial, rectsAssist, trialTitleText };
  assert.deepEqual(rectsEdit, rectsView, "Buttons moved on Direct Edit!");
  assert.deepEqual(rectsTrial, rectsView, "Buttons moved on Trial dock open!");
  assert.deepEqual(rectsAssist, rectsView, "Buttons moved on AI Assist dock open!");
  assert.ok(trialTitleText.length > 0, "Trial focus bar should be visible");

  // Check multi-card dual scroll panes & draft badge
  const cardSidebarMetrics = await evaluate(`(() => ({
    hasSearch: !!document.querySelector('[data-card-search]'),
    cappedPanes: document.querySelectorAll('.engine-split-pane.is-capped').length,
    hasDraftBadge: !!document.querySelector('.engine-draft-badge'),
  }))()`);
  results.cardSidebar = cardSidebarMetrics;
  assert.equal(cardSidebarMetrics.hasSearch, true);
  assert.equal(cardSidebarMetrics.cappedPanes, 2);
  assert.equal(cardSidebarMetrics.hasDraftBadge, true);

  // 5. 1024x670 minimum window overflow check with right dock open
  await cdp("Emulation.setDeviceMetricsOverride", { width: 1024, height: 670, deviceScaleFactor: 1, mobile: false });
  await new Promise(r => setTimeout(r, 300));
  const minWin = await evaluate(`(() => ({
    overflowX: document.documentElement.scrollWidth - document.documentElement.clientWidth,
    overflowY: document.documentElement.scrollHeight - document.documentElement.clientHeight,
  }))()`);
  results.minWindow1024x670 = minWin;
  assert.equal(minWin.overflowX, 0, `Horizontal overflow at 1024x670: ${minWin.overflowX}`);
  await screenshot("live-engine-1024x670.png");

  assert.equal(runtimeErrors.length, 0, `Runtime errors: ${runtimeErrors.join("; ")}`);
  fs.writeFileSync(path.join(outDir, "verification-results.json"), JSON.stringify(results, null, 2));
  console.log("ALL LIVE UI CHECKS PASSED:", JSON.stringify(results, null, 2));
} finally {
  ws.close();
  edge.kill();
  server.close();
}
