// Optional developer-only browser test.
// NODE_PATH may point to a local Playwright installation.
const { chromium } = require("playwright");
const assert = require("node:assert/strict");
const crypto = require("node:crypto");
const fs = require("node:fs/promises");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const { spawn, execFileSync } = require("node:child_process");

async function freePort() {
  const socket = net.createServer();
  await new Promise((resolve, reject) => socket.once("error", reject).listen(0, "127.0.0.1", resolve));
  const { port } = socket.address();
  await new Promise(resolve => socket.close(resolve));
  return port;
}

async function run() {
  if (process.argv.length !== 3) throw new Error("Usage: node scripts/web-smoke.cjs /path/to/sculk");
  const binary = path.resolve(process.argv[2]);
  const version = execFileSync(binary, ["version"], { encoding: "utf8" }).split(" ")[1];
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "sculk-browser-"));
  let server, browser;
  try {
    const port = await freePort();
    const origin = `http://127.0.0.1:${port}`;
    execFileSync(binary, ["init"], { cwd: root, stdio: "ignore" });
    await fs.appendFile(path.join(root, "sculk.toml"), `\n[web]\nenabled = true\nport = ${port}\n`);
    const started = performance.now();
    server = spawn(binary, ["web"], { cwd: root, stdio: ["ignore", "pipe", "ignore"] });
    const setup = await new Promise((resolve, reject) => {
      let buffer = "";
      const deadline = setTimeout(() => reject(new Error("Web start timed out")), 10000);
      server.once("exit", code => { clearTimeout(deadline); reject(new Error(`Web exited ${code}`)); });
      server.stdout.on("data", chunk => {
        buffer += chunk;
        const match = buffer.match(/one use\): ([a-f0-9]{64})/);
        if (match) { clearTimeout(deadline); buffer = ""; resolve(match[1]); }
      });
    });
    const startup = performance.now() - started;
    browser = await chromium.launch({
      headless: true,
      ...(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {}),
    });
    const context = await browser.newContext({ locale: "en-US", viewport: { width: 1360, height: 820 } });
    const page = await context.newPage();
    const exceptions = [];
    page.on("pageerror", error => exceptions.push(error.name));
    await page.goto(origin);
    await page.locator("#setup-row").waitFor({ state: "visible" });
    await page.locator('[name="setup"]').fill(setup);
    const password = crypto.randomBytes(24).toString("hex");
    await page.locator('#login [name="password"]').fill(password);
    await page.locator("#login-button").click();
    await page.locator("#shell").waitFor({ state: "visible" });
    assert.equal(await page.locator('#login [name="password"]').inputValue(), "");
    await page.locator("#authentication").waitFor({ state: "visible" });
    assert.equal(await page.locator("#advanced-connection").getAttribute("open"), null);
    assert.equal(await page.locator('#settings [name="protocol_profile"]').inputValue(), "android-tablet");
    assert.equal(await page.locator('#settings [name="connection_mode"]').inputValue(), "direct");
    assert.equal(await page.locator('#settings [name="follow_assigned_endpoints"]').isChecked(), true);
    assert.equal(await page.locator('#account [name="expected_user_id"]').count(), 0);
    await page.locator('#shell [data-language]').click();
    assert.equal(await page.locator('[data-view="scripts"]').textContent(), "스크립트");
    await page.locator('[data-view="scripts"]').click();
    await page.locator("#new-script").click();
    await page.locator("#script-name").fill("브라우저.sc");
    await page.locator("#source").fill('command 시험:\n    trigger:\n        reply "안녕 😀"\n');
    const editing = performance.now();
    await page.locator("#save-script").click();
    await page.locator("#script-list").locator('option[value="브라우저.sc"]').waitFor({ state: "attached" });
    await page.locator("#validate-script").click();
    await page.locator("#script-errors").getByText(/시험/).waitFor();
    const validated = performance.now() - editing;
    assert.equal(await page.locator("#highlight").getByText("command", { exact: true }).count(), 1);
    await page.screenshot({ path: path.join(root, "editor.png") });
    await page.locator('[data-view="diagnostics"]').click();
    const [download] = await Promise.all([
      page.waitForEvent("download"), page.locator("#export-diagnostics").click(),
    ]);
    const report = await fs.readFile(await download.path(), "utf8");
    assert.equal(JSON.parse(report).stage, "not-started");
    assert.ok(!report.includes(password) && !report.includes(setup));
    await page.setViewportSize({ width: 390, height: 844 });
    await page.locator('[data-view="overview"]').click();
    await page.locator("#runtime").getByText(version, { exact: true }).waitFor();
    const horizontal = await page.evaluate(() => document.documentElement.scrollWidth);
    assert.ok(horizontal <= 391, `Mobile layout overflows at ${horizontal}px`);
    const states = await page.evaluate(async () => {
      const start = performance.now();
      for (let i = 0; i < 20; i++) {
        const response = await fetch("/api/status");
        if (!response.ok) throw new Error("Status failed");
        await response.json();
      }
      return (performance.now() - start) / 20;
    });
    await page.locator('[data-view="configuration"]').click();
    await page.locator("#release-status").getByText(version, { exact: true }).waitFor();
    assert.equal(await page.locator("#check-update").isDisabled(), true);
    await page.locator('details:has(#change-password) summary').click();
    const replacement = crypto.randomBytes(24).toString("hex");
    const changePassword = page.locator("#change-password");
    await changePassword.locator('[name="current"]').fill(password);
    await changePassword.locator('[name="password"]').fill(replacement);
    // Administrator authentication has a shared one-second attempt interval.
    await page.waitForTimeout(1050);
    await changePassword.locator('button[type="submit"]').click();
    await page.locator("#gate").waitFor({ state: "visible" });
    assert.equal((await context.cookies()).filter(cookie => cookie.name === "sculk-local").length, 0);
    assert.equal(await changePassword.locator('[name="password"]').inputValue(), "");
    await page.waitForTimeout(1050);
    await page.locator('#login [name="password"]').fill(replacement);
    await page.locator("#login-button").click();
    await page.locator("#shell").waitFor({ state: "visible" });
    await page.locator("#logout").click();
    await page.locator("#gate").waitFor({ state: "visible" });
    assert.equal((await context.cookies()).filter(cookie => cookie.name === "sculk-local").length, 0);
    assert.deepEqual(exceptions, []);
    console.log(`Browser smoke passed. Startup ${startup.toFixed(1)} ms, save+validate ${validated.toFixed(1)} ms, status ${states.toFixed(1)} ms/request.`);
  } finally {
    if (browser) await browser.close();
    if (server && server.exitCode === null) {
      const exited = new Promise(resolve => server.once("exit", resolve));
      server.kill("SIGTERM");
      const code = await exited;
      assert.equal(code, 0, "Web must shut down cleanly on SIGTERM");
    }
    await fs.rm(root, { recursive: true, force: true });
  }
}
run().catch(error => { console.error(error.message); process.exitCode = 1; });
