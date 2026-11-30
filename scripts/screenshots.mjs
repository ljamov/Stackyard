// Takes the screenshots in docs/images (used by the README and the website)
// from the browser preview of the UI, which runs on the in-memory sample data
// in src/lib/api.ts.
//
//   npm i --no-save playwright
//   node scripts/screenshots.mjs            # every screen
//   node scripts/screenshots.mjs logs sites # only these
//
// Shots are 1920x1200 (1280x800 at 1.5x) PNGs, reduced to 256 colours by
// scripts/shrink-png.py afterwards when Python with Pillow is available.

import { spawn, spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { setTimeout as sleep } from "node:timers/promises";
import { chromium } from "playwright";

const PORT = 1499;
const URL = `http://127.0.0.1:${PORT}/`;
const OUT = "docs/images";

// Each shot: the side bar entry to open, what to do there first, and what to undo after.
const SHOTS = {
  dashboard: { screen: "Dashboard", wait: 1500 },
  sites: {
    screen: "Sites",
    // The heading and the site list, with the New project form folded away.
    wait: 1200,
    prep: (page) => fold(page, false),
  },
  // A site in its own tab, opened with Manage.
  servers: {
    screen: "Sites",
    prep: async (page) => {
      await manage(page, "blog.stack");
      await page.getByRole("tab", { name: "Servers & Git", exact: true }).click();
      await sleep(600);
    },
    after: closeTab,
  },
  // A WordPress site's stagings.
  wordpress: {
    screen: "Sites",
    prep: async (page) => {
      await manage(page, "legacy.stack");
      await page.getByRole("tab", { name: "WordPress", exact: true }).click();
      await sleep(600);
      await page.getByRole("tab", { name: "Staging", exact: true }).click();
      await sleep(800);
      // Scrolls so the WordPress view's header and the staging list fill the window.
      await page.locator(".content:not([hidden])").getByRole("tab", { name: "WordPress", exact: true }).evaluate((el) => el.scrollIntoView({ block: "start" }));
      await sleep(300);
    },
    after: closeTab,
  },
  // Live sync: the side-by-side browser of a site's folder and its server.
  sync: {
    screen: "Sites",
    prep: async (page) => {
      await manage(page, "blog.stack");
      await page.getByRole("tab", { name: "Servers & Git", exact: true }).click();
      await sleep(600);
      await shown(page).getByRole("button", { name: "Browse and compare" }).first().click();
      await sleep(1500);
      await scrollTo(page, shown(page).getByRole("button", { name: "Hide files" }).first(), "start");
    },
    after: closeTab,
  },
  // A site's Preview tab, which reloads on save.
  preview: {
    screen: "Sites",
    prep: async (page) => {
      await manage(page, "blog.stack");
      await page.getByRole("tab", { name: "Preview", exact: true }).click();
      await sleep(600);
      await shown(page).getByLabel("Width").selectOption("820");
      await shown(page).getByRole("button", { name: "Notes for AI" }).click();
      await sleep(400);
      // The browser preview can't reach https://blog.stack, so the frame gets a sample page.
      await shown(page).locator(".preview-frame iframe").evaluate((el, html) => {
        el.removeAttribute("src");
        el.srcdoc = html;
      }, SAMPLE_PAGE);
      await sleep(800);
      await scrollTo(page, shown(page).getByRole("tab", { name: "Preview", exact: true }), "start");
    },
    after: closeTab,
  },
  // A site's Checks tab after a run: broken links, slow pages and SEO.
  checks: {
    screen: "Sites",
    prep: async (page) => {
      await manage(page, "blog.stack");
      await page.getByRole("tab", { name: "Checks", exact: true }).click();
      await sleep(600);
      await shown(page).getByRole("button", { name: "Check links, speed and SEO" }).click();
      await sleep(2500);
      await scrollTo(page, shown(page).getByRole("tab", { name: "Checks", exact: true }), "start");
    },
    after: closeTab,
  },
  // PHP settings for one version: limits, OPcache, extensions, Xdebug.
  "php-settings": {
    screen: "Runtimes",
    prep: async (page) => {
      const button = shown(page).getByRole("button", { name: /^Settings for PHP/ }).first();
      await button.click();
      await sleep(800);
      await scrollTo(page, button, "center");
    },
    after: async (page) => {
      await shown(page).getByRole("button", { name: /^Settings for PHP/ }).first().click();
    },
  },
  // The webhook catcher with a caught Stripe request opened.
  webhooks: {
    screen: "Webhooks",
    prep: async (page) => {
      const start = shown(page).getByRole("button", { name: "Start catcher" });
      if (await start.isVisible()) await start.click();
      await sleep(800);
      await shown(page).getByRole("button", { name: /stripe\/webhook/ }).first().click().catch(() => {});
      await sleep(600);
    },
  },
  mcp: { screen: "MCP server", wait: 800 },
  // Move in from XAMPP, Laragon, Local and WordPress Studio, under Import backup.
  "move-in": {
    screen: "Import backup",
    prep: async (page) => {
      const look = shown(page).getByRole("button", { name: "Look for other tools" });
      await look.click();
      await sleep(1500);
      await scrollTo(page, shown(page).getByRole("heading", { name: "Move in from another tool" }), "start");
    },
  },
  // Every app and site in one list.
  // Every app and site, with the New project form open on its starters.
  projects: { screen: "Projects", wait: 1200, prep: (page) => fold(page, true), after: (page) => fold(page, false) },
  // The Import backup screen.
  import: { screen: "Import backup", wait: 600 },
  services: { screen: "Services" },
  runtimes: { screen: "Runtimes" },
  // The Logs panel, opened from the status bar under Home.
  logs: {
    screen: "Dashboard",
    wait: 1500,
    prep: async (page) => {
      await page.locator(".statusbar").getByRole("button", { name: "Logs" }).click();
    },
    // Closes the panel again for the shots after it.
    after: async (page) => {
      await page.locator(".statusbar").getByRole("button", { name: "Logs" }).click();
    },
  },
  // The Terminal tab in the panel, made taller, in a site's folder.
  terminal: {
    screen: "Dashboard",
    wait: 800,
    prep: async (page) => {
      await page.locator(".statusbar").getByRole("button", { name: "Terminal" }).click();
      await sleep(1200);
      await dragPanel(page, -170);
      await page.getByRole("button", { name: "New terminal in…" }).click();
      await page.getByRole("menuitem", { name: /blog\.stack/ }).first().click();
      await sleep(1000);
      await page.locator(".terminal-box").click();
      for (const line of ["stackyard status", "php -v", "node -v"]) {
        await page.keyboard.type(line, { delay: 15 });
        await page.keyboard.press("Enter");
        await sleep(300);
      }
    },
    after: async (page) => {
      await dragPanel(page, 170);
      await page.locator(".statusbar").getByRole("button", { name: "Terminal" }).click();
    },
  },
  databases: {
    screen: "Databases",
    prep: async (page) => {
      await page.locator(".content:not([hidden])").getByRole("button", { name: /^shop/ }).first().click().catch(() => {});
    },
  },
  images: { screen: "Images" },
  videos: { screen: "Videos" },
  "ai-tools": { screen: "AI tools", wait: 800 },
  settings: { screen: "Settings" },
  // Last, as it switches the preview to the light theme.
  light: {
    screen: "Settings",
    prep: async (page) => {
      await page.getByRole("button", { name: "Light", exact: true }).click();
      await open(page, "Dashboard");
    },
  },
};

// A small blog home page for the Preview shot.
const SAMPLE_PAGE = `<!doctype html><html><head><style>
body{margin:0;font:16px/1.6 system-ui,sans-serif;color:#1d232b;background:#fbfaf7}
header{display:flex;justify-content:space-between;align-items:center;padding:22px 36px;border-bottom:1px solid #e6e2da}
header b{font-size:20px}nav a{margin-left:22px;color:#5b6573;text-decoration:none}
.hero{padding:56px 36px 36px}.hero h1{font-size:40px;line-height:1.15;margin:0 0 12px}.hero p{color:#5b6573;max-width:520px;margin:0}
.posts{display:grid;grid-template-columns:repeat(2,1fr);gap:22px;padding:12px 36px 40px}
.post{background:#fff;border:1px solid #e6e2da;border-radius:12px;overflow:hidden}
.img{display:block;height:120px;background:linear-gradient(135deg,#f2b035,#e0603a)}.post:nth-child(2) .img{background:linear-gradient(135deg,#3a8de0,#7b5ce0)}
.post:nth-child(3) .img{background:linear-gradient(135deg,#2fb38a,#3a8de0)}.post:nth-child(4) .img{background:linear-gradient(135deg,#7b5ce0,#e05a8d)}
.post div{padding:14px 18px}.post small{color:#8a929c}.post h3{margin:4px 0 0;font-size:18px}
</style></head><body><header><b>Field Notes</b><nav><a>Posts</a><a>About</a><a>Contact</a></nav></header>
<section class="hero"><h1>Small notes on building for the web</h1><p>Short posts about Laravel, local development and shipping without the stress.</p></section>
<section class="posts">
<article class="post"><span class="img"></span><div><small>Nov 28</small><h3>Queues that don't keep you up at night</h3></div></article>
<article class="post"><span class="img"></span><div><small>Nov 21</small><h3>One .env per machine, and why</h3></div></article>
<article class="post"><span class="img"></span><div><small>Nov 14</small><h3>HTTPS on localhost, the easy way</h3></div></article>
<article class="post"><span class="img"></span><div><small>Nov 7</small><h3>Speeding up a slow WordPress admin</h3></div></article>
</section></body></html>`;

const wanted = process.argv.slice(2);
const names = wanted.length ? wanted : Object.keys(SHOTS);
for (const n of names) if (!SHOTS[n]) throw new Error(`unknown shot ${n}; known: ${Object.keys(SHOTS).join(", ")}`);

const { version } = JSON.parse(readFileSync("package.json", "utf8"));
const vite = spawn(process.execPath, ["node_modules/vite/bin/vite.js", "--port", String(PORT), "--strictPort", "--host", "127.0.0.1"], {
  stdio: "ignore",
  env: { ...process.env, VITE_APP_VERSION: version },
});
try {
  for (let i = 0; ; i++) {
    try {
      if ((await fetch(URL)).ok) break;
    } catch {}
    if (i > 100) throw new Error("the dev server did not start");
    await sleep(200);
  }

  const browser = await chromium.launch(
    existsSync("/opt/pw-browsers/chromium") ? { executablePath: "/opt/pw-browsers/chromium" } : {},
  );
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1.5, colorScheme: "dark" });
  await page.goto(URL);
  await page.locator(".sidebar").waitFor();
  await prepare(page);

  for (const name of names) {
    const shot = SHOTS[name];
    await open(page, shot.screen);
    await page.evaluate(() => document.querySelector(".content:not([hidden])")?.scrollTo(0, 0));
    await sleep(400);
    if (shot.prep) await shot.prep(page);
    await sleep(shot.wait ?? 400);
    await page.mouse.move(0, 799);
    await page.screenshot({ path: `${OUT}/${name}.png` });
    console.log(`${OUT}/${name}.png`);
    if (shot.after) await shot.after(page);
  }
  await browser.close();
} finally {
  vite.kill();
}

const py = spawnSync("python3", ["scripts/shrink-png.py", ...names.map((n) => `${OUT}/${n}.png`)], { stdio: "inherit" });
if (py.status !== 0) console.log("PNGs left full size (needs python3 with Pillow)");

// Sets the sample data up the way a working install looks: local domains set
// up, a few more modules on, the web server, databases and mail running.
async function prepare(page) {
  await page.addStyleTag({ content: ".frame { border-radius: 0; border: 0; }" });
  await open(page, "Sites");
  const setUp = page.getByRole("button", { name: "Set up", exact: true });
  if (await setUp.isVisible().catch(() => false)) {
    await setUp.click();
    await sleep(800);
  }

  await open(page, "Settings");
  for (const name of ["Mailpit", "PostgreSQL", "MongoDB", "Task scheduler", "MCP server"]) {
    const box = page.getByRole("switch", { name: `${name} module`, exact: true });
    await box.waitFor({ state: "attached" });
    await box.setChecked(true, { force: true });
    await sleep(200);
  }

  await open(page, "Runtimes");
  for (const version of ["8.5", "8.3"]) {
    await page.getByRole("button", { name: `Install PHP ${version}`, exact: true }).click();
  }
  await sleep(2500);

  await open(page, "Services");
  await page.getByRole("button", { name: "Start Caddy", exact: true }).waitFor();
  for (const name of ["Mailpit", "PostgreSQL", "MongoDB"]) {
    const install = page.getByRole("button", { name: `Install ${name}`, exact: true });
    // The sample data may have some installed already.
    if (await install.isVisible()) await install.click();
  }
  await sleep(2500);
  for (const name of ["Caddy", "MySQL", "Mailpit", "MongoDB"]) {
    const start = page.getByRole("button", { name: `Start ${name}`, exact: true });
    await start.waitFor();
    await start.click();
    await sleep(200);
  }
  await sleep(800);
}

// Drags the edge above the bottom panel up (negative) or down.
async function dragPanel(page, by) {
  const box = await page.locator(".sash.horizontal").boundingBox();
  const x = box.x + box.width / 2;
  const y = box.y + box.height / 2;
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x, y + by, { steps: 8 });
  await page.mouse.up();
  await sleep(300);
}

async function open(page, screen) {
  await page.locator(`.sidebar [data-screen="${screen}"]`).click();
  // Clicking Settings at the bottom scrolls the side bar; put it back at the top.
  await page.evaluate(() => document.querySelectorAll(".sidebar, .sidebar *").forEach((el) => el.scrollTop && (el.scrollTop = 0)));
  await sleep(300);
}

// The visible screen.
function shown(page) {
  return page.locator(".content:not([hidden])");
}

// Scrolls the visible screen so the element sits at the top (or centre).
async function scrollTo(page, locator, block) {
  await locator.evaluate((el, block) => el.scrollIntoView({ block }), block);
  await sleep(300);
}

// Closes the tab a shot opened, so the next shot starts from the screens alone.
async function closeTab(page) {
  await page.locator(".tab-item[data-active] .tab-close").click({ force: true });
  await sleep(200);
}

// Opens a site in its own tab with the Manage button on its row.
async function manage(page, domain) {
  await page.locator(".content:not([hidden])").getByRole("group", { name: `Actions for ${domain}` }).getByRole("button", { name: "Manage" }).click();
  await sleep(300);
}

// Opens or folds away the New project and parked folders box on the shown screen.
async function fold(page, open) {
  const button = page.locator(".content:not([hidden])").getByRole("button", { name: "New project and parked folders" });
  if (((await button.getAttribute("aria-expanded")) === "true") !== open) await button.click();
  await sleep(300);
}
