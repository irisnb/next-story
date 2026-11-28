// Live-site verification for change add-public-site-film-drawer (release acceptance).
// Target: the deployed GitHub Pages site https://irisnb.github.io/next-story-site/
// - HTTP: served HTML identical to the committed page (CRLF-normalized compare); film.css,
//   film.js, poster and film byte-identical to the committed files via in-memory SHA-256
//   (no temp files). Version labels and film resource paths asserted on the served HTML.
// - Browser (system Chrome headless via CDP) against the real live URL: 1440/768/390 default
//   drawer closed with the video not loaded; expand shows the full 16:9 poster with the play
//   entry outside the image; sound attributes (not muted) and playback time advancing;
//   close pauses, reopen does not auto-play; keyboard paths; failure recovery via a 404
//   injection and keyboard retry.
// Runtime artifacts (chrome profile, full JSON report) stay only in the approved temp dir:
// C:/Users/Administrator/AppData/Local/Temp/opencode/next-story-film-live-verify/live
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const { spawn } = require('node:child_process');

const live = 'https://irisnb.github.io/next-story-site/';
const site = 'D:/Next Story/Wangye';
const work = process.env.FILM_LIVE_WORK || 'C:/Users/Administrator/AppData/Local/Temp/opencode/next-story-film-live-verify/live';
const reportPath = process.env.FILM_LIVE_REPORT || path.join(__dirname, 'live-verification-report.md');
const commit = process.env.FILM_LIVE_COMMIT || 'unknown';
const report = {
  startedAt: new Date().toISOString(), url: live, commit, http: {}, views: [], interaction: {}, errors: [], warnings: [], expectedFailureLogs: [],
  limitations: [
    'Headless system Chrome; viewport emulation is not physical-device testing.',
    'Sound audibility is asserted via element attributes (not muted, controls present), not human listening.',
    'The 47s film is not played to full completion; end-of-film behaviour is exercised by seeking near the end.'
  ]
};
const assert = (condition, message) => { if (!condition) throw new Error(message); };
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
const sha256 = buffer => crypto.createHash('sha256').update(buffer).digest('hex');
let chrome, socket;

async function fetchLive(url) {
  const response = await fetch(url, { redirect: 'follow' });
  assert(response.ok, `HTTP ${response.status} for ${url}`);
  return Buffer.from(await response.arrayBuffer());
}

async function main() {
  fs.mkdirSync(path.join(work, 'verification-chrome-profile'), { recursive: true });

  // --- HTTP checks (bounded retry while the CDN settles on the new commit) ---
  let htmlBuffer;
  for (let i = 0; i < 30; i++) {
    htmlBuffer = await fetchLive(live);
    const text = htmlBuffer.toString('utf8');
    if (text.includes('id="film-details"') && text.includes('当前版本 v0.2.2')) break;
    if (i === 29) throw new Error('Live HTML never reflected the new commit (stale CDN or failed deploy)');
    await wait(2000);
  }
  const servedHtml = htmlBuffer.toString('utf8').replace(/\r\n/g, '\n');
  const localHtml = fs.readFileSync(path.join(site, 'index.html'), 'utf8').replace(/\r\n/g, '\n');
  assert(servedHtml === localHtml, 'Served HTML differs from the committed page');
  report.http.htmlIdenticalToCommit = true;
  assert((servedHtml.match(/当前版本 v0\.2\.2/g) || []).length === 2, 'Two live version labels');
  assert((servedHtml.match(/https:\/\/github\.com\/irisnb\/next-story\/releases\/latest\/download\/NextStory-setup\.exe/g) || []).length === 2, 'Two live stable download links');
  report.http.versionLabels = 2;
  report.http.stableDownloadLinks = 2;
  report.http.filmResourcePaths = ['film.css', 'film.js', 'assets/film-poster.png', 'assets/Next-Story-47s-2K-final-v6.mp4'].filter(resource => servedHtml.includes(resource));
  assert(report.http.filmResourcePaths.length === 4, 'Film resource paths in served HTML');
  report.http.assets = [];
  for (const resource of ['film.css', 'film.js', 'assets/film-poster.png', 'assets/Next-Story-47s-2K-final-v6.mp4']) {
    const served = await fetchLive(new URL(resource, live).href);
    const local = fs.readFileSync(path.join(site, resource));
    const servedHash = sha256(served), localHash = sha256(local);
    assert(servedHash === localHash, `Live asset differs from commit: ${resource}`);
    report.http.assets.push({ resource, bytes: served.length, sha256: servedHash, matchesCommit: true });
  }

  // --- Browser checks against the live URL ---
  chrome = spawn('C:/Program Files/Google/Chrome/Application/chrome.exe', [
    '--headless=new', '--remote-debugging-port=0', `--user-data-dir=${path.join(work, 'verification-chrome-profile')}`,
    '--no-first-run', '--no-default-browser-check', '--disable-background-networking', '--autoplay-policy=user-gesture-required', 'about:blank'
  ], { stdio: ['ignore', 'ignore', 'pipe'] });
  const endpoint = await new Promise((resolve, reject) => {
    let log = '';
    const timer = setTimeout(() => reject(new Error('Chrome startup timeout')), 20000);
    chrome.on('error', error => { clearTimeout(timer); reject(error); });
    chrome.stderr.on('data', data => {
      log += data;
      const match = log.match(/DevTools listening on (ws:\/\/[^\s]+)/);
      if (match) { clearTimeout(timer); resolve(match[1]); }
    });
  });
  const origin = new URL(endpoint).origin.replace('ws:', 'http:');
  const targets = await (await fetch(`${origin}/json/list`)).json();
  socket = new WebSocket(targets.find(item => item.type === 'page').webSocketDebuggerUrl);
  await new Promise((resolve, reject) => { socket.onopen = resolve; socket.onerror = reject; });
  let sequence = 0, expectedError = false;
  const pending = new Map();
  socket.onmessage = event => {
    const message = JSON.parse(event.data);
    if (message.id) {
      const task = pending.get(message.id);
      if (task) { clearTimeout(task.timer); pending.delete(message.id); message.error ? task.reject(new Error(JSON.stringify(message.error))) : task.resolve(message.result); }
    } else if (message.method === 'Runtime.exceptionThrown') report.errors.push(message.params.exceptionDetails);
    else if (message.method === 'Log.entryAdded' || message.method === 'Runtime.consoleAPICalled') {
      const entry = message.method === 'Log.entryAdded' ? message.params.entry : { level: message.params.type === 'warn' ? 'warning' : message.params.type, text: message.params.args.map(arg => arg.value || arg.description).join(' ') };
      const isInjectedFailure = expectedError && entry.level === 'error' && (entry.url || '').includes('missing-test.mp4');
      if (isInjectedFailure) report.expectedFailureLogs.push(entry);
      else if (entry.level === 'error') report.errors.push(entry);
      else if (entry.level === 'warning') report.warnings.push(entry);
    }
  };
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const id = ++sequence;
    const timer = setTimeout(() => { pending.delete(id); reject(new Error(`CDP timeout: ${method}`)); }, 20000);
    pending.set(id, { resolve, reject, timer });
    socket.send(JSON.stringify({ id, method, params }));
  });
  const evaluate = async expression => {
    const result = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails));
    return result.result.value;
  };
  const until = async expression => {
    for (let i = 0; i < 80; i++) { if (await evaluate(expression)) return; await wait(150); }
    report.timeoutState = await evaluate(`(() => { const p=document.getElementById('film-player'); return {status:document.getElementById('film-status').textContent,focus:document.activeElement.id,paused:p.paused,readyState:p.readyState,error:p.error && {code:p.error.code,message:p.error.message},src:p.currentSrc,time:p.currentTime}; })()`);
    throw new Error(`Condition timeout: ${expression}`);
  };
  const key = async (key, code, windowsVirtualKeyCode, text) => {
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key, code, windowsVirtualKeyCode, ...(text ? { text, unmodifiedText: text } : {}) });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode });
  };
  const scrollFilm = async (offset = 24) => {
    await evaluate(`window.scrollTo(0,document.getElementById('film').getBoundingClientRect().top+scrollY-${offset})`);
    await wait(200);
  };
  const viewport = width => send('Emulation.setDeviceMetricsOverride', { width, height: width === 390 ? 844 : 900, deviceScaleFactor: 1, mobile: width === 390 });
  await send('Page.enable'); await send('Runtime.enable'); await send('Log.enable');
  report.browser = await send('Browser.getVersion');
  await send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
  const navigate = async () => {
    await send('Page.navigate', { url: live });
    await until('document.readyState === "complete" && !!document.getElementById("film-play")');
    await wait(300);
  };
  for (const width of [1440, 768, 390]) {
    await viewport(width); await navigate();
    const initial = await evaluate(`(() => {const p=document.getElementById('film-player'); const d=[...document.querySelectorAll('details')]; return {width:innerWidth,pageWidth:document.documentElement.scrollWidth,location:location.href,drawers:d.map(e=>({label:e.querySelector('summary').textContent,open:e.open})),chapterCount:document.querySelectorAll('.chapter').length,heroVersion:document.getElementById('hero-release-note').textContent,downloadVersion:document.getElementById('download-release-note').textContent,footerLicense:!!document.querySelector('.footer a[href$="/LICENSE"]'),paused:p.paused,time:p.currentTime,src:p.getAttribute('src'),networkState:p.networkState,preload:p.preload,controls:p.controls,playsInline:p.playsInline,autoplay:p.autoplay,loop:p.loop,muted:p.muted};})()`);
    assert(initial.width === width && initial.pageWidth <= width, `Initial horizontal overflow at ${width}`);
    assert(initial.drawers.length === 3 && initial.drawers.every(d => !d.open), `All three drawers initially closed at ${width}`);
    assert(initial.chapterCount === 4 && initial.heroVersion === '当前版本 v0.2.2' && initial.downloadVersion === '当前版本 v0.2.2' && initial.footerLicense, `Baseline content computed live at ${width}`);
    assert(initial.paused && initial.time === 0 && !initial.src && initial.networkState === 0 && initial.preload === 'none' && initial.controls && initial.playsInline && !initial.autoplay && !initial.loop, `Initial video contract at ${width}`);
    report.views.push(initial);
    await scrollFilm(220);
    await evaluate('document.getElementById("film-summary").focus({preventScroll:true})');
    await key('Enter', 'Enter', 13, '\r');
    await until('document.getElementById("film-details").open && document.getElementById("film-poster").complete && document.getElementById("film-poster").naturalWidth===2000');
    await scrollFilm();
    const expanded = await evaluate(`(() => {const i=document.getElementById('film-poster'),p=document.getElementById('film-player'), b=i.getBoundingClientRect(), a=document.getElementById('film-play').getBoundingClientRect(); return {pageWidth:document.documentElement.scrollWidth,naturalWidth:i.naturalWidth,naturalHeight:i.naturalHeight,width:b.width,height:b.height,playOutsideImage:a.top>=b.bottom,buttonHeight:a.height,paused:p.paused,time:p.currentTime,src:p.getAttribute('src'),posterVisible:!i.hidden,playerHidden:p.hidden,summaryStyles:[...document.querySelectorAll('summary')].map(s=>{const c=getComputedStyle(s); return [c.fontSize,c.lineHeight,c.minHeight,c.color,c.gap,c.fontFamily];})};})()`);
    assert(expanded.pageWidth <= width && Math.abs(expanded.width / expanded.height - 16 / 9) < .001, `Expanded cover overflow/aspect at ${width}`);
    assert(expanded.naturalHeight === 1125 && expanded.playOutsideImage && expanded.buttonHeight >= 44 && expanded.paused && expanded.time === 0 && !expanded.src && expanded.posterVisible && expanded.playerHidden, `Expanded cover contract at ${width}`);
    assert(expanded.summaryStyles.every(style => JSON.stringify(style) === JSON.stringify(expanded.summaryStyles[0])), `Shared drawer style at ${width}`);
    Object.assign(report.views.find(view => view.width === width), { expanded });
  }
  report.interaction.keyboardExpandAtAllWidths = true;

  await viewport(1440); await navigate(); await scrollFilm(220);
  await evaluate('document.getElementById("film-summary").focus({preventScroll:true})');
  await key('Enter', 'Enter', 13, '\r');
  await until('document.getElementById("film-details").open');
  await key('Tab', 'Tab', 9);
  assert(await evaluate('document.activeElement.id === "film-play"'), 'Keyboard tab to play');
  await key('Enter', 'Enter', 13, '\r');
  await until('document.getElementById("film-player").currentTime > .1');
  const playStart = await evaluate(`(() => {const p=document.getElementById('film-player'); return {time:p.currentTime,paused:p.paused,width:p.videoWidth,height:p.videoHeight,focused:document.activeElement.id,muted:p.muted,volume:p.volume,posterHidden:document.getElementById('film-poster').hidden,buttonHidden:document.getElementById('film-play').hidden,currentSrc:p.currentSrc};})()`);
  await wait(800);
  const playLater = await evaluate('document.getElementById("film-player").currentTime');
  assert(!playStart.paused && playLater > playStart.time, 'Playback time advances');
  assert(playStart.focused === 'film-player' && playStart.posterHidden && playStart.buttonHidden && playStart.width === 2560 && playStart.height === 1440, 'Real live video and focus');
  assert(playStart.muted === false && playStart.volume > 0 && playStart.currentSrc.startsWith(live), 'Sound attributes and live source');
  report.interaction.keyboardPlay = { from: playStart.time, to: playLater, video: `${playStart.width}x${playStart.height}`, muted: playStart.muted };
  await key(' ', 'Space', 32, ' ');
  await until('document.getElementById("film-player").paused && document.getElementById("film-status").textContent==="已暂停"');
  report.interaction.nativeKeyboardPause = true;
  await key(' ', 'Space', 32, ' ');
  await until('!document.getElementById("film-player").paused');
  report.interaction.nativeKeyboardResume = true;
  await evaluate('document.getElementById("film-summary").focus()');
  await key('Enter', 'Enter', 13, '\r');
  await until('!document.getElementById("film-details").open && document.getElementById("film-player").paused');
  const closeTime = await evaluate('document.getElementById("film-player").currentTime');
  await key('Enter', 'Enter', 13, '\r');
  await until('document.getElementById("film-details").open');
  await wait(600);
  assert(await evaluate(`document.getElementById('film-player').paused && document.getElementById('film-player').currentTime===${closeTime}`), 'Reopen stays paused');
  report.interaction.closePausesAndReopenDoesNotPlay = { pausedTime: closeTime };
  await evaluate('document.getElementById("film-player").focus(); document.getElementById("film-player").currentTime=document.getElementById("film-player").duration-.35');
  await key(' ', 'Space', 32, ' ');
  await until('document.getElementById("film-player").ended && !document.getElementById("film-replay").hidden');
  report.interaction.ended = true;
  await evaluate('document.getElementById("film-replay").focus()');
  await key(' ', 'Space', 32, ' ');
  await until('!document.getElementById("film-player").paused && document.getElementById("film-player").currentTime>.05 && document.getElementById("film-player").currentTime<2');
  report.interaction.keyboardReplay = true;

  expectedError = true;
  await evaluate('document.getElementById("film-player").src="assets/missing-test.mp4"; document.getElementById("film-player").load()');
  await until('!document.getElementById("film-error").hidden');
  report.interaction.live404Error = await evaluate('({code:document.getElementById("film-player").error.code,status:document.getElementById("film-status").textContent})');
  await evaluate('document.getElementById("film-retry").focus()');
  await key('Enter', 'Enter', 13, '\r');
  await until('document.getElementById("film-player").currentTime>.1 && document.getElementById("film-error").hidden');
  report.interaction.keyboardRetryRestoresLiveSource = await evaluate('document.getElementById("film-player").currentSrc');
  assert(report.interaction.keyboardRetryRestoresLiveSource.endsWith('/assets/Next-Story-47s-2K-final-v6.mp4'), 'Retry restores live source');
  expectedError = false;

  assert(report.errors.length === 0, 'Unexpected browser errors');
  assert(report.warnings.length === 0, 'Unexpected browser warnings');
  assert(report.expectedFailureLogs.length >= 1, 'Expected at least one injected 404 diagnostic');
  report.result = 'PASS';
  await send('Browser.close');
}

function compactReportMarkdown() {
  const lines = [];
  lines.push(`# 线上验证报告：官网宣传片抽屉（add-public-site-film-drawer）`);
  lines.push('');
  lines.push(`- 结果：**${report.result || 'FAIL'}**`);
  lines.push(`- 时间：${report.startedAt} → ${report.completedAt || new Date().toISOString()}`);
  lines.push(`- 提交：${commit}`);
  if (report.browser) lines.push(`- 浏览器：${report.browser.product || report.browser.Browser}（headless=new，对真实线上地址）`);
  lines.push(`- 地址：${live}`);
  lines.push('');
  lines.push('## HTTP（真实线上响应）');
  lines.push(`- 线上 HTML 与提交页面逐字一致（CRLF 规范化后）：${report.http.htmlIdenticalToCommit ? 'PASS' : '—'}`);
  lines.push(`- 两处「当前版本 v0.2.2」、两处稳定下载直链：${report.http.versionLabels === 2 && report.http.stableDownloadLinks === 2 ? 'PASS' : '—'}`);
  lines.push(`- film 资源相对路径齐全：${report.http.filmResourcePaths && report.http.filmResourcePaths.length === 4 ? 'PASS' : '—'}`);
  for (const asset of report.http.assets || []) lines.push(`- ${asset.resource}：${asset.bytes} 字节，SHA-256 与提交一致（${asset.sha256.slice(0, 16)}…）`);
  lines.push('');
  lines.push('## 浏览器（1440 / 768 / 390，减少动效）');
  for (const view of report.views) {
    lines.push(`- ${view.width}px：三抽屉默认收起、无横向溢出（页宽 ${view.pageWidth}）；视频未加载（无 src、networkState 0、preload=none、paused）；四章节/两处 v0.2.2/页脚 MIT 计算正确；展开封面 ${Math.round(view.expanded.width)}×${Math.round(view.expanded.height)}（16:9，${view.expanded.naturalWidth}×${view.expanded.naturalHeight}）、播放入口在图外；三抽屉标题计算样式一致`);
  }
  lines.push('');
  lines.push('## 交互（真实线上视频流）');
  const p = report.interaction;
  lines.push(`- 键盘播放：Tab→Enter 后 ${p.keyboardPlay ? `time ${p.keyboardPlay.from.toFixed(2)}→${p.keyboardPlay.to.toFixed(2)}（推进）、${p.keyboardPlay.video}、未静音（有声属性）` : '—'}：${p.keyboardPlay ? 'PASS' : '—'}`);
  lines.push(`- 空格暂停（「已暂停」）/继续：${p.nativeKeyboardPause && p.nativeKeyboardResume ? 'PASS' : '—'}`);
  lines.push(`- 收起即暂停（停在 ${p.closePausesAndReopenDoesNotPlay ? p.closePausesAndReopenDoesNotPlay.pausedTime.toFixed(2) + 's' : '—'}）、重开不自动恢复：${p.closePausesAndReopenDoesNotPlay ? 'PASS' : '—'}`);
  lines.push(`- 结束重播（seek 至片尾触发）：${p.ended && p.keyboardReplay ? 'PASS' : '—'}`);
  lines.push(`- 失败恢复（线上 404 注入，code ${p.live404Error ? p.live404Error.code : '—'}「${p.live404Error ? p.live404Error.status : '—'}」→ 键盘重试恢复线上正片源）：${p.keyboardRetryRestoresLiveSource ? 'PASS' : '—'}`);
  lines.push('');
  lines.push('## Console');
  lines.push(`- 意外错误：${report.errors.length}；意外警告：${report.warnings.length}；预期内注入诊断：${report.expectedFailureLogs.length}（线上 missing-test.mp4 的 404）`);
  lines.push('');
  lines.push('## 局限');
  for (const limitation of report.limitations) lines.push(`- ${limitation}`);
  if (report.failure) { lines.push(''); lines.push('## 失败堆栈'); lines.push('```'); lines.push(report.failure); lines.push('```'); }
  return lines.join('\n');
}

main().catch(error => { report.result = 'FAIL'; report.failure = error.stack; process.exitCode = 1; }).finally(() => {
  report.completedAt = new Date().toISOString();
  fs.mkdirSync(work, { recursive: true });
  fs.writeFileSync(path.join(work, 'verification-full.json'), JSON.stringify(report, null, 2));
  fs.writeFileSync(reportPath, compactReportMarkdown());
  console.log(compactReportMarkdown());
  if (report.result !== 'PASS') console.error('\nFULL REPORT:', path.join(work, 'verification-full.json'));
  if (socket) socket.close();
  if (chrome && report.result !== 'PASS') chrome.kill();
});
