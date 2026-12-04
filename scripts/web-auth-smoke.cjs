// Local browser regression tests. All credential data and upstream outcomes are fixtures.
const {chromium} = require("playwright");
const assert = require("node:assert/strict");
const crypto = require("node:crypto");
const fs = require("node:fs/promises");
const net = require("node:net");
const os = require("node:os");
const path = require("node:path");
const {spawn, execFileSync} = require("node:child_process");

async function main() {
  const binary = path.resolve(process.argv[2]);
  const baseline = process.env.SCULK_AUTH_BASELINE === "1";
  const root = await fs.mkdtemp(path.join(os.tmpdir(),"sculk-auth-browser-"));
  const socket = net.createServer();
  await new Promise((resolve,reject) => socket.once("error",reject).listen(0,"127.0.0.1",resolve));
  const {port} = socket.address();
  await new Promise(resolve => socket.close(resolve));
  const origin = "http://127.0.0.1:" + port;
  let server, browser;
  try {
    execFileSync(binary,["init"],{cwd:root,stdio:"ignore"});
    await fs.appendFile(path.join(root,"sculk.toml"),"\n[web]\nenabled = true\nport = "+port+"\n");
    server = spawn(binary,["web"],{cwd:root,stdio:["pipe","pipe","ignore"]});
    const setup = await new Promise((resolve,reject) => {
      let buffer = "";
      const deadline = setTimeout(() => reject(new Error("Web startup timed out")),10000);
      server.stdout.on("data",chunk => {
        buffer += chunk;
        const match = buffer.match(/one use\): ([a-f0-9]{64})/);
        if (match) { clearTimeout(deadline); buffer = ""; resolve(match[1]); }
      });
    });
    browser = await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_PATH || "/usr/bin/chromium"});
    const context = await browser.newContext({locale:"en-US"});
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", error => errors.push(error.name));
    await page.goto(origin);
    await page.locator("#setup-row").waitFor();
    await page.locator('#login [name="setup"]').fill(setup);
    await page.locator('#login [name="password"]').fill(crypto.randomBytes(24).toString("hex"));
    await page.locator("#login-button").click();
    await page.locator("#authentication").waitFor();
    const saved = await page.evaluate(async () => {
      const {csrf} = await (await fetch("/api/session")).json();
      const response = await fetch("/api/profile/reference",{
        method:"POST", headers:{"Content-Type":"application/json","X-Sculk-CSRF":csrf},
        body:JSON.stringify({confirm:true,email:"fixture@example.invalid"})
      });
      return (await response.json()).ok;
    });
    assert.equal(saved,true);
    await page.reload();
    await page.locator('[data-view="authentication"]').click();

    let posts = 0;
    let finishRequest;
    const delayed = new Promise(resolve => { finishRequest = resolve; });
    await page.route("**/api/account/start", async route => {
      posts++;
      await delayed;
      await route.fulfill({
        status:429, json:{error:baseline ? "retry-after-cooldown" : "local-account-start-cooldown"}
      });
    });
    const form = page.locator("#account");
    await form.locator('[name="password"]').fill("synthetic-browser-fixture");
    await form.locator('[name="account_approved"]').check();
    await form.locator('button[type="submit"]').click();
    await page.waitForFunction(() => document.querySelector('#account [name="password"]').value === "");
    assert.equal(await form.locator('button[type="submit"]').isDisabled(), !baseline);
    // A synthetic submit simulates a queued second Enter/click without
    // waiting for a Playwright click on a disabled element.
    if (!baseline) {
      await form.evaluate(node => node.dispatchEvent(new Event("submit",{cancelable:true,bubbles:true})));
    }
    finishRequest();
    if (baseline) {
      await page.getByText("Too many attempts. Wait before trying again.",{exact:true}).waitFor();
      assert.equal(await page.locator("#account-status").count(),0);
    } else {
      await page.locator("#account-status-message").filter({hasText:/local interval/}).waitFor();
      assert.equal(posts,1);
      await page.waitForTimeout(4550);
      assert.match(await page.locator("#account-status-message").textContent(), /local interval/);
      assert.equal(await form.locator('[name="password"]').inputValue(),"");
      // A transport error is ambiguous to the browser. It polls status and
      // never automatically submits the previous password.
      await page.unroute("**/api/account/start");
      await page.route("**/api/account/start", async route => {
        posts++;
        await route.abort("timedout");
      });
      await form.locator('[name="password"]').fill("another-synthetic-fixture");
      await form.locator('[name="account_approved"]').check();
      await form.locator('button[type="submit"]').click();
      await page.locator("#account-status-message").filter({hasText:/did not receive/}).waitFor();
      assert.equal(posts,2);
      assert.equal(await form.locator('[name="password"]').inputValue(),"");
      await page.route("**/api/account/status",route => route.fulfill({json:{
        operation:{phase:"reauthorization-required",pending:false,stage:"https-authentication",
          http_status:429,outcome:"http-status",loginlist_submission:"not-submitted"},
        recovery:{state:"available"}
      }}));
      await page.reload();
      await page.locator('[data-view="authentication"]').click();
      await page.locator("#account-status-message").filter({hasText:/provider returned HTTP 429/}).waitFor();
      await page.unroute("**/api/account/status");
    }
    await page.unroute("**/api/account/start");

    const now = Math.floor(Date.now()/1000);
    const ledger = JSON.stringify({passwords:[now-60],connections:[now-45],intervention:"rejected",
      origin:{stage:"loginlist",recorded_at:now-40,budget:null,server_status:-329,http_status:null}});
    // The baseline knows only the legacy record format.
    const diskRecord = baseline ? JSON.stringify({passwords:[now-60],connections:[now-45],intervention:"rejected"}) : ledger;
    const ledgerPath = path.join(root,"private","device.recovery.json");
    await fs.writeFile(ledgerPath,diskRecord,{mode:0o600});
    await page.reload();
    await page.locator('[data-view="authentication"]').click();
    if (baseline) {
      await form.locator('[name="password"]').fill("synthetic-ledger-fixture");
      await form.locator('[name="account_approved"]').check();
      const [accepted] = await Promise.all([page.waitForResponse("**/api/account/start"),form.locator('button[type="submit"]').click()]);
      assert.equal(accepted.status(),200);
      await page.waitForFunction(async () => {
        const status = await (await fetch("/api/status")).json();
        return status.operation?.outcome === "recovery-intervention-required";
      });
      assert.equal(await page.locator("#authentication").getByText("recovery-intervention-required",{exact:true}).count(),0);
      console.log("Baseline reproduced: generic 429 and a durable recovery block without an Account-page error.");
    } else {
      await page.locator("#account-status-message").filter({hasText:/saved recovery record/}).waitFor();
      const details = await page.locator("#account-status-details").textContent();
      for (const expected of ["rejected","loginlist","-329","1 / 3","1 / 5","official app"]) {
        assert.ok(details.includes(expected), "missing recovery evidence: " + expected);
      }
      await page.route("**/api/account/status",route => route.abort("timedout"));
      await page.locator("#account-status-refresh").click();
      await page.locator("#account-status-stale").waitFor();
      assert.match(await page.locator("#account-status-details").textContent(),/-329/);
      await page.unroute("**/api/account/status");
      await page.locator("#account-status-refresh").click();
      await page.locator("#account-status-stale").waitFor({state:"hidden"});
      assert.equal(await form.locator('button[type="submit"]').isDisabled(),true);
      assert.ok(await page.evaluate(async () => {
        await document.fonts.ready;
        const panel = getComputedStyle(document.querySelector(".account-status"));
        const logo = [...document.querySelectorAll(".rail .brand-mark > span")];
        const monochrome = color => {
          const channels = (color.match(/\d+/g) || []).slice(0,3);
          return channels.length === 3 && channels.every(channel => channel === channels[0]);
        };
        return document.fonts.check('14px "JetBrains Mono"')
          && panel.fontFamily.startsWith('"JetBrains Mono"')
          && panel.borderRadius === "0px"
          && monochrome(panel.borderLeftColor)
          && logo.length === 5
          && logo.every(block => block.offsetWidth > 0 && block.offsetWidth === block.offsetHeight
            && monochrome(getComputedStyle(block).backgroundColor));
      }));
      const license = await page.request.get(origin + "/fonts/OFL.txt");
      assert.equal(license.status(),200);
      assert.match(await license.text(), /SIL Open Font License/);
      const blocked = await page.evaluate(async () => {
        const {csrf} = await (await fetch("/api/session")).json();
        const response = await fetch("/api/account/start",{
          method:"POST", headers:{"Content-Type":"application/json","X-Sculk-CSRF":csrf},
          body:JSON.stringify({email:"fixture@example.invalid",password:"synthetic-blocked",room:"",account_approved:true,room_approved:false})
        });
        return [response.status,(await response.json()).error];
      });
      assert.deepEqual(blocked,[409,"local-recovery-intervention-required"]);
      const reports = await new Promise((resolve,reject) => {
        let lines = "";
        const timer = setTimeout(() => reject(new Error("Console reports did not arrive")),5000);
        server.stdout.on("data",chunk => {
          lines += chunk;
          const entries = lines.split("\n").filter(line => line.startsWith("{") && line.endsWith("}"));
          if (entries.length === 2) {
            clearTimeout(timer);
            resolve(entries.map(JSON.parse));
          }
        });
        server.stdin.write("sculk account status\nsculk account recovery status\n");
      });
      assert.equal(reports[0].recovery.origin.server_status,-329);
      assert.equal(reports[1].official_account_verification_required,true);
      await page.setViewportSize({width:390,height:844});
      const dimensions = await page.evaluate(() => ({
        width:document.documentElement.scrollWidth,
        overflowing:[...document.querySelectorAll("body *")]
          .filter(node => node.getBoundingClientRect().right > window.innerWidth + 1)
          .slice(0,8).map(node => node.id || node.className || node.tagName)
      }));
      assert.ok(dimensions.width <= 391, JSON.stringify(dimensions));
      console.log("Account browser checks passed: duplicate suppression, persistent errors, timeout, recovery origin and offline font.");
    }
    assert.equal(await fs.readFile(ledgerPath,"utf8"),diskRecord);
    assert.deepEqual(errors,[]);
  } finally {
    if (browser) await browser.close();
    if (server && server.exitCode === null) {
      const exited = new Promise(resolve => server.once("exit",resolve));
      server.kill("SIGTERM");
      assert.equal(await exited,0);
    }
    await fs.rm(root,{recursive:true,force:true});
  }
}
main().catch(error => { console.error(error.message); process.exitCode = 1; });
