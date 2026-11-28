// Production verification for change add-public-site-film-drawer (Wangye/ site).
// Adapted from the approved v2 preview verify-preview.cjs; differences:
// - Target is the real production tree D:/Next Story/Wangye (not the preview).
// - Baseline = `git show HEAD:index.html` from the site repo; nothing is copied into the site.
// - Asset originals = the user's poster image and the final film render (no preview dependency).
// - Chrome profile, screenshots and the full JSON report live only in the Temp work dir:
//   C:/Users/Administrator/AppData/Local/Temp/opencode/next-story-film-production-verify
// A compact report is written next to this script (verification-report.md).
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const vm = require('node:vm');
const { spawn, execSync } = require('node:child_process');
const { pathToFileURL } = require('node:url');

const site = 'D:/Next Story/Wangye';
// Work dir & report path are overridable so runtime artifacts (chrome profile, screenshots,
// full JSON) never land outside an explicitly approved directory.
const work = process.env.FILM_VERIFY_WORK || 'C:/Users/Administrator/AppData/Local/Temp/opencode/next-story-film-production-verify';
const reportPath = process.env.FILM_VERIFY_REPORT || path.join(__dirname, 'verification-report.md');
// The pre-change baseline is pinned to the reviewed commit f700df0; HEAD-relative baselines
// would silently drift once this change itself is committed.
const baselineSha = 'f700df0';
const atBaseline = (() => { try { return execSync('git rev-parse HEAD', { cwd: site }).toString('utf8').trim().startsWith(baselineSha); } catch { return false; } })();
const originals = {
  'film-poster.png': 'D:/Next Story/.opencode/images/ses_e17fed41effen4icO1UgzScBdY/C-____-____-8a567cfa.png',
  'Next-Story-47s-2K-final-v6.mp4': 'D:/next-story宣传项目/main-film-v6/renders/Next-Story-47s-2K-final-v6.mp4'
};
const report = {
  startedAt: new Date().toISOString(), static: {}, views: [], interaction: {}, screenshots: [],
  errors: [], warnings: [], expectedFailureLogs: [],
  limitations: [
    'Installed Windows Chrome in headless mode; viewport emulation is not physical-device testing.',
    'The live GitHub Pages deployment is not touched here; main-session verification and launch remain separate.',
    'External navigation/download destinations are preserved, not downloaded or release-verified.'
  ]
};
const assert = (condition, message) => { if (!condition) throw new Error(message); };
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
const hash = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
let chrome, socket;

async function main() {
  fs.mkdirSync(path.join(work, 'verification-chrome-profile'), { recursive: true });
  const raw = fs.readFileSync(path.join(site, 'index.html'));
  const html = raw.toString('utf8').replace(/\r\n/g, '\n');
  // Working copy must stay line-ending consistent (pure CRLF like the untouched baseline checkout).
  const rawText = raw.toString('binary');
  const lfAll = (rawText.match(/\n/g) || []).length, crlfAll = (rawText.match(/\r\n/g) || []).length;
  assert(lfAll === crlfAll, 'Mixed line endings in index.html');
  report.static.lineEndingsConsistent = true;

  // Baseline regression: strip exactly the change scope, then compare with the pinned
  // pre-change commit byte for byte.
  const baseline = execSync(`git show ${baselineSha}:index.html`, { cwd: site }).toString('utf8').replace(/\r\n/g, '\n');
  const restored = html
    .replace('  <link rel="stylesheet" href="film.css">\n', '')
    .replace('  <script src="film.js" defer></script>\n', '')
    .replace(/    <section class="interface-gallery film-drawer"[\s\S]*?    <\/section>\n/, '')
    .replaceAll('当前版本 v0.2.2', '当前版本 v0.1.2');
  assert(restored === baseline, 'Page differs from HEAD outside the change scope');
  report.static.onlyChangeScopeTouched = true;

  assert(html.indexOf('id="film"') > html.indexOf('class="principle"') && html.indexOf('id="film"') < html.indexOf('aria-label="软件界面画廊"'), 'Film location');
  report.static.filmAfterPrincipleBeforeGallery = true;
  assert((html.match(/当前版本 v0\.2\.2/g) || []).length === 2, 'Two version labels');
  assert((html.match(/https:\/\/github\.com\/irisnb\/next-story\/releases\/latest\/download\/NextStory-setup\.exe/g) || []).length === 2, 'Stable download links');
  report.static.versionLabels = 2;
  report.static.stableDownloadLinks = 2;
  for (const [, script] of html.matchAll(/<script>([\s\S]*?)<\/script>/g)) new vm.Script(script);
  new vm.Script(fs.readFileSync(path.join(site, 'film.js'), 'utf8'));
  report.static.scriptsParse = true;

  // Production hygiene: no preview traces in markup or assets, no process files in the site tree.
  for (const [name, text] of [['index.html', html], ['film.css', fs.readFileSync(path.join(site, 'film.css'), 'utf8')], ['film.js', fs.readFileSync(path.join(site, 'film.js'), 'utf8')]]) {
    assert(!/预演|film-preview|preview-note|brand-spec|verify-preview/.test(text), `Preview residue in ${name}`);
  }
  const siteEntries = fs.readdirSync(site).filter(entry => entry !== '.git').sort();
  assert(JSON.stringify(siteEntries) === JSON.stringify(['.gitignore', '_archive', 'assets', 'film.css', 'film.js', 'index.html']), `Unexpected site entries: ${siteEntries}`);
  const assetEntries = fs.readdirSync(path.join(site, 'assets')).sort();
  assert(JSON.stringify(assetEntries) === JSON.stringify(['Next-Story-47s-2K-final-v6.mp4', 'app-icon.svg', 'film-poster.png', 'shot-making.png', 'shot-writing.png']), `Unexpected asset entries: ${assetEntries}`);
  // Tree hygiene: before the change is committed the tree must show exactly the five expected
  // entries; after committing, the tree must be clean and all five files must be tracked in HEAD.
  const expectedPaths = ['film.css', 'film.js', 'assets/film-poster.png', 'assets/Next-Story-47s-2K-final-v6.mp4', 'index.html'];
  if (atBaseline) {
    const status = execSync('git status --porcelain', { cwd: site }).toString('utf8').trim().split(/\r?\n/).filter(Boolean).sort();
    const expectedStatus = ['?? film.css', '?? film.js', '?? assets/Next-Story-47s-2K-final-v6.mp4', '?? assets/film-poster.png', 'M index.html'].sort();
    assert(JSON.stringify(status) === JSON.stringify(expectedStatus), `Unexpected git status: ${JSON.stringify(status)}`);
  } else {
    const status = execSync('git status --porcelain', { cwd: site }).toString('utf8').trim();
    assert(status === '', `Unexpected git status after commit: ${JSON.stringify(status)}`);
    for (const file of expectedPaths) {
      const tracked = execSync(`git ls-tree --name-only HEAD -- ${JSON.stringify(file)}`, { cwd: site }).toString('utf8').trim();
      assert(tracked === file, `Not tracked in HEAD: ${file}`);
    }
  }
  report.static.productionTreeClean = true;

  report.static.assets = Object.entries(originals).map(([name, original]) => {
    const copied = fs.readFileSync(path.join(site, 'assets', name));
    const sha256 = hash(copied), originalSha256 = hash(fs.readFileSync(original));
    assert(sha256 === originalSha256, `Asset mismatch: ${name}`);
    return { name, bytes: copied.length, sha256, originalSha256, originalMatches: true };
  });
  for (const name of ['app-icon.svg', 'shot-writing.png', 'shot-making.png']) {
    const headBlob = execSync(`git show HEAD:assets/${name}`, { cwd: site });
    assert(Buffer.compare(headBlob, fs.readFileSync(path.join(site, 'assets', name))) === 0, `Existing asset changed: ${name}`);
  }
  report.static.existingAssetsUntouched = true;

  report.static.localResources = [...html.matchAll(/(?:src|href)="([^"#]+)"/g)].map(match => match[1]).filter(value => !/^(https?:|mailto:)/.test(value));
  for (const resource of report.static.localResources) assert(fs.existsSync(path.join(site, resource)), `Missing resource: ${resource}`);
  const css = fs.readFileSync(path.join(site, 'film.css'), 'utf8');
  assert(!/@import|https?:\/\//.test(css) && !/<(?:script|img)[^>]*src="https?:/.test(html), 'Remote rendering dependency');

  chrome = spawn('C:/Program Files/Google/Chrome/Application/chrome.exe', [
    '--headless=new', '--remote-debugging-port=0', `--user-data-dir=${path.join(work, 'verification-chrome-profile')}`,
    '--no-first-run', '--no-default-browser-check', '--disable-background-networking', 'about:blank'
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
      const injectedUrl = pathToFileURL(path.join(site, 'assets/missing-test.mp4')).href;
      const isInjectedFailure = expectedError && entry.level === 'error' && entry.url === injectedUrl && entry.text.includes('ERR_FILE_NOT_FOUND');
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
  const capture = async name => {
    const result = await send('Page.captureScreenshot', { format: 'png' });
    fs.writeFileSync(path.join(work, name), Buffer.from(result.data, 'base64'));
    report.screenshots.push(name);
  };
  const key = async (key, code, windowsVirtualKeyCode, text) => {
    await send('Input.dispatchKeyEvent', { type: 'keyDown', key, code, windowsVirtualKeyCode, ...(text ? { text, unmodifiedText: text } : {}) });
    await send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode });
  };
  const click = async selector => {
    const point = await evaluate(`(() => {const b=document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect();return {x:b.x+b.width/2,y:b.y+b.height/2};})()`);
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
    await send('Input.dispatchMouseEvent', { type: 'mousePressed', ...point, button: 'left', clickCount: 1 });
    await send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...point, button: 'left', clickCount: 1 });
  };
  const scrollFilm = async (offset = 24) => {
    await evaluate(`window.scrollTo(0,document.getElementById('film').getBoundingClientRect().top+scrollY-${offset})`);
    await wait(200);
  };
  const viewport = width => send('Emulation.setDeviceMetricsOverride', { width, height: width === 390 ? 844 : 900, deviceScaleFactor: 1, mobile: width === 390 });
  await send('Page.enable'); await send('Runtime.enable'); await send('Log.enable');
  report.browser = await send('Browser.getVersion');
  await send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
  const url = pathToFileURL(path.join(site, 'index.html')).href;
  const navigate = async () => {
    await send('Page.navigate', { url });
    await until('document.readyState === "complete" && !!document.getElementById("film-play")');
    await wait(300);
  };
  for (const width of [1440, 768, 390]) {
    await viewport(width); await navigate();
    await capture(`screenshot-${width}-hero.png`);
    const initial = await evaluate(`(() => {const p=document.getElementById('film-player'); const d=[...document.querySelectorAll('details')]; return {width:innerWidth,pageWidth:document.documentElement.scrollWidth,drawers:d.map(e=>({label:e.querySelector('summary').textContent,open:e.open})),chapterCount:document.querySelectorAll('.chapter').length,heroVersion:document.getElementById('hero-release-note').textContent,downloadVersion:document.getElementById('download-release-note').textContent,footerLicense:!!document.querySelector('.footer a[href$="/LICENSE"]'),paused:p.paused,time:p.currentTime,src:p.getAttribute('src'),networkState:p.networkState,preload:p.preload,controls:p.controls,playsInline:p.playsInline,autoplay:p.autoplay,loop:p.loop};})()`);
    assert(initial.width === width && initial.pageWidth <= width, 'Initial horizontal overflow');
    assert(initial.drawers.length === 3 && initial.drawers.every(d => !d.open), 'All three drawers initially closed');
    assert(initial.chapterCount === 4 && initial.heroVersion === '当前版本 v0.2.2' && initial.downloadVersion === '当前版本 v0.2.2' && initial.footerLicense, 'Baseline content computed in browser');
    assert(initial.paused && initial.time === 0 && !initial.src && initial.networkState === 0 && initial.preload === 'none' && initial.controls && initial.playsInline && !initial.autoplay && !initial.loop, 'Initial video contract');
    await scrollFilm(220);
    await capture(`screenshot-${width}-drawers-closed.png`);
    await evaluate('document.getElementById("film-summary").focus({preventScroll:true})');
    await key('Enter', 'Enter', 13, '\r');
    await until('document.getElementById("film-details").open && document.getElementById("film-poster").complete && document.getElementById("film-poster").naturalWidth===2000');
    await scrollFilm();
    const expanded = await evaluate(`(() => {const i=document.getElementById('film-poster'),p=document.getElementById('film-player'), b=i.getBoundingClientRect(), a=document.getElementById('film-play').getBoundingClientRect(); return {pageWidth:document.documentElement.scrollWidth,naturalWidth:i.naturalWidth,naturalHeight:i.naturalHeight,width:b.width,height:b.height,playOutsideImage:a.top>=b.bottom,buttonHeight:a.height,paused:p.paused,time:p.currentTime,src:p.getAttribute('src'),posterVisible:!i.hidden,playerHidden:p.hidden,sameParent:document.querySelector('#film').parentElement===document.querySelector('.developers').parentElement,summaryStyles:[...document.querySelectorAll('summary')].map(s=>{const c=getComputedStyle(s); return [c.fontSize,c.lineHeight,c.minHeight,c.color,c.gap,c.fontFamily];})};})()`);
    assert(expanded.pageWidth <= width && Math.abs(expanded.width / expanded.height - 16 / 9) < .001, 'Expanded cover overflow/aspect');
    assert(expanded.naturalHeight === 1125 && expanded.playOutsideImage && expanded.buttonHeight >= 44 && expanded.paused && expanded.time === 0 && !expanded.src && expanded.posterVisible && expanded.playerHidden && expanded.sameParent, 'Expanded cover contract');
    assert(expanded.summaryStyles.every(style => JSON.stringify(style) === JSON.stringify(expanded.summaryStyles[0])), 'Shared drawer style');
    report.views.push({ ...initial, expanded });
    await capture(`screenshot-${width}-film-expanded.png`);
  }
  report.interaction.keyboardExpandAtAllWidths = true;
  await key('Tab', 'Tab', 9);
  assert(await evaluate('document.activeElement.id === "film-play"'), 'Keyboard tab to play');
  await key('Enter', 'Enter', 13, '\r');
  await until('document.getElementById("film-player").currentTime > .1');
  report.interaction.keyboardPlay = await evaluate(`(() => {const p=document.getElementById('film-player'); return {time:p.currentTime,duration:p.duration,width:p.videoWidth,height:p.videoHeight,focused:document.activeElement.id,posterHidden:document.getElementById('film-poster').hidden,buttonHidden:document.getElementById('film-play').hidden};})()`);
  const play = report.interaction.keyboardPlay;
  assert(play.focused === 'film-player' && play.posterHidden && play.buttonHidden && play.width === 2560 && play.height === 1440, 'Real video and focus');
  await key(' ', 'Space', 32, ' ');
  await until('document.getElementById("film-player").paused && document.getElementById("film-status").textContent==="已暂停"');
  report.interaction.nativeKeyboardPause = true;
  await key(' ', 'Space', 32, ' ');
  await until('!document.getElementById("film-player").paused');
  report.interaction.nativeKeyboardResume = true;
  await evaluate('document.getElementById("film-player").volume=.4; document.getElementById("film-player").muted=true; document.getElementById("film-summary").focus()');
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
  assert(await evaluate('document.activeElement.id === "film-player"'), 'End does not steal focus');
  report.interaction.ended = true;
  await evaluate('document.getElementById("film-replay").focus()');
  await key(' ', 'Space', 32, ' ');
  await until('!document.getElementById("film-player").paused && document.getElementById("film-player").currentTime>.05 && document.getElementById("film-player").currentTime<2');
  report.interaction.keyboardReplay = true;
  assert(await evaluate('document.getElementById("film-player").muted && document.getElementById("film-player").volume===.4'), 'Sound preference preserved');
  report.interaction.soundChoicePreserved = true;
  for (const width of [1440, 768, 390]) {
    await viewport(width);
    await evaluate('document.getElementById("film-player").pause(); document.getElementById("film-player").currentTime=28');
    await until('!document.getElementById("film-player").seeking');
    await scrollFilm();
    const bounds = await evaluate(`(() => {const p=document.getElementById('film-player'),b=p.getBoundingClientRect();return {width:b.width,height:b.height,fit:getComputedStyle(p).objectFit,overflow:document.documentElement.scrollWidth>innerWidth};})()`);
    assert(!bounds.overflow && Math.abs(bounds.width / bounds.height - 16 / 9) < .001 && bounds.fit === 'contain', 'Uncropped responsive playback');
    report.views.find(view => view.width === width).playback = bounds;
    await capture(`screenshot-${width}-playback.png`);
  }
  expectedError = true;
  await evaluate('document.getElementById("film-player").src="assets/missing-test.mp4"; document.getElementById("film-player").load()');
  await until('!document.getElementById("film-error").hidden');
  report.interaction.realMissingFileError = await evaluate('({code:document.getElementById("film-player").error.code,status:document.getElementById("film-status").textContent})');
  await scrollFilm();
  await capture('screenshot-390-error.png');
  await evaluate('document.getElementById("film-retry").focus()');
  await key('Enter', 'Enter', 13, '\r');
  await until('document.getElementById("film-player").currentTime>.1 && document.getElementById("film-error").hidden');
  report.interaction.keyboardRetryRestoresLocalSource = await evaluate('document.getElementById("film-player").currentSrc.endsWith("/assets/Next-Story-47s-2K-final-v6.mp4")');
  assert(report.interaction.keyboardRetryRestoresLocalSource, 'Retry restores local source');
  expectedError = false;
  await viewport(1440);
  await send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'no-preference' }] });
  await navigate(); await wait(2200);
  await capture('screenshot-1440-hero-motion.png');
  await scrollFilm(220); await wait(1000);
  await capture('screenshot-1440-drawers-closed-motion.png');
  await click('#film-summary');
  await until('document.getElementById("film-details").open && document.getElementById("film-poster").naturalWidth===2000');
  await scrollFilm(); await wait(500);
  await capture('screenshot-1440-film-expanded-motion.png');
  await click('#film-play');
  await until('document.getElementById("film-player").currentTime>.1');
  await click('#film-summary');
  await until('!document.getElementById("film-details").open && document.getElementById("film-player").paused');
  await click('#film-summary');
  await until('document.getElementById("film-details").open');
  await wait(500);
  assert(await evaluate('document.getElementById("film-player").paused'), 'Pointer reopen stays paused');
  report.interaction.pointerExpandPlayCloseReopenNormalMotion = true;
  assert(report.expectedFailureLogs.length === 1, 'Expected exactly one missing-file diagnostic from fault injection');
  assert(report.errors.length === 0, 'Unexpected browser errors');
  assert(report.warnings.length === 0, 'Unexpected browser warnings');
  report.result = 'PASS';
  await send('Browser.close');
}

function compactReportMarkdown() {
  const lines = [];
  lines.push(`# 生产验证报告：官网宣传片抽屉（add-public-site-film-drawer）`);
  lines.push('');
  lines.push(`- 结果：**${report.result || 'FAIL'}**`);
  lines.push(`- 时间：${report.startedAt} → ${report.completedAt || new Date().toISOString()}`);
  if (report.browser) lines.push(`- 浏览器：${report.browser.product || report.browser.Browser}（headless=new）`);
  lines.push(`- 页面：${site}/index.html（file:// 直开生产文件；基线 git show ${baselineSha}:index.html，未复制旧网页进站）`);
  lines.push('');
  lines.push('## 静态检查');
  lines.push(`- 移除变更范围后与 HEAD 逐字一致：${report.static.onlyChangeScopeTouched ? 'PASS' : '—'}`);
  lines.push(`- 行尾一致（纯 CRLF 工作副本）：${report.static.lineEndingsConsistent ? 'PASS' : '—'}`);
  lines.push(`- 抽屉位置（判断权行后、画廊前）：${report.static.filmAfterPrincipleBeforeGallery ? 'PASS' : '—'}`);
  lines.push(`- 版本标注 v0.2.2 ×2、稳定下载直链 ×2：${report.static.versionLabels === 2 && report.static.stableDownloadLinks === 2 ? 'PASS' : '—'}`);
  lines.push(`- 脚本语法（页内 + film.js）：${report.static.scriptsParse ? 'PASS' : '—'}`);
  lines.push(`- 生产净化（无预演痕迹、站内无过程文件、git status 仅预期条目）：${report.static.productionTreeClean ? 'PASS' : '—'}`);
  lines.push(`- 既有素材（图标/两张截图）与 HEAD 逐字节一致：${report.static.existingAssetsUntouched ? 'PASS' : '—'}`);
  lines.push(`- 本地资源全部存在：${report.static.localResources ? report.static.localResources.length + ' 项 PASS' : '—'}`);
  lines.push('- 新素材哈希（SHA-256，与原图/原片逐字节一致）：');
  for (const asset of report.static.assets || []) lines.push(`  - ${asset.name}：${asset.bytes} 字节，${asset.sha256.slice(0, 16)}…`);
  lines.push('');
  lines.push('## 三视口（1440 / 768 / 390，减少动效模式）');
  for (const view of report.views) {
    lines.push(`- ${view.width}px：抽屉全收起、无横向溢出（页宽 ${view.pageWidth}）；封面 ${Math.round(view.expanded.width)}×${Math.round(view.expanded.height)}（16:9，${view.expanded.naturalWidth}×${view.expanded.naturalHeight} 原图）；播放入口在图外（按钮高 ${Math.round(view.expanded.buttonHeight)}px）；三抽屉标题计算样式一致；播放区 ${view.playback ? Math.round(view.playback.width) + '×' + Math.round(view.playback.height) + ' contain 无溢出' : '—'}`);
  }
  lines.push('');
  lines.push('## 交互（键盘 + 鼠标）');
  lines.push(`- 键盘全链路：Enter 展开 → Tab 至「播放短片」→ Enter 有声播放真实 2560×1440 视频 → 空格暂停/继续（状态行「已暂停」）：${report.interaction.keyboardPlay && report.interaction.nativeKeyboardPause && report.interaction.nativeKeyboardResume ? 'PASS' : '—'}`);
  lines.push(`- 收起即暂停（停在 ${report.interaction.closePausesAndReopenDoesNotPlay ? Math.round(report.interaction.closePausesAndReopenDoesNotPlay.pausedTime * 10) / 10 + 's' : '—'}）、重开不自动恢复：${report.interaction.closePausesAndReopenDoesNotPlay ? 'PASS' : '—'}`);
  lines.push(`- 播放结束出现「重新播放」、纯键盘从头重播、音量选择保留：${report.interaction.ended && report.interaction.keyboardReplay && report.interaction.soundChoicePreserved ? 'PASS' : '—'}`);
  lines.push(`- 故障注入（指向不存在文件）：中文错误提示 + 状态「${report.interaction.realMissingFileError ? report.interaction.realMissingFileError.status : '—'}」（code ${report.interaction.realMissingFileError ? report.interaction.realMissingFileError.code : '—'}），键盘「重试播放」恢复真实来源：${report.interaction.keyboardRetryRestoresLocalSource ? 'PASS' : '—'}`);
  lines.push(`- 普通动效模式鼠标路径（展开→播放→收起暂停→重开不自播）：${report.interaction.pointerExpandPlayCloseReopenNormalMotion ? 'PASS' : '—'}`);
  lines.push('');
  lines.push('## Console');
  lines.push(`- 意外错误：${report.errors.length}；意外警告：${report.warnings.length}；预期内故障注入诊断：${report.expectedFailureLogs.length}（恰好 1 条 ERR_FILE_NOT_FOUND）`);
  lines.push('');
  lines.push('## 工作缓存（供主会话清理）');
  lines.push(`- 截图 ${report.screenshots.length} 张 + Chrome 配置目录 + 完整 JSON 报告：\`${work}\``);
  lines.push('');
  lines.push('## 局限');
  for (const limitation of report.limitations) lines.push(`- ${limitation}`);
  if (report.failure) { lines.push(''); lines.push('## 失败堆栈'); lines.push('```'); lines.push(report.failure); lines.push('```'); }
  return lines.join('\n');
}

main().catch(error => { report.result = 'FAIL'; report.failure = error.stack; process.exitCode = 1; }).finally(() => {
  report.completedAt = new Date().toISOString();
  fs.writeFileSync(path.join(work, 'verification-full.json'), JSON.stringify(report, null, 2));
  fs.writeFileSync(reportPath, compactReportMarkdown());
  console.log(compactReportMarkdown());
  if (report.result !== 'PASS') console.error('\nFULL REPORT:', path.join(work, 'verification-full.json'));
  if (socket) socket.close();
  if (chrome && report.result !== 'PASS') chrome.kill();
});
