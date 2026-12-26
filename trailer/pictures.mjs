// Draws the pictures of the web page, in the two languages: node pictures.mjs
// Needs the headless Chromium of Playwright, and cwebp.
import { chromium } from "playwright-core";
import { execFile } from "node:child_process";
import { mkdir } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const here = p => fileURLToPath(new URL(p, import.meta.url)), run = promisify(execFile);
await mkdir(here("out"), { recursive: true });
const browser = await chromium.launch({ args: ["--force-color-profile=srgb", "--allow-file-access-from-files"] });
await Promise.all(["en", "it"].map(async lang => {
  const page = await browser.newPage({ viewport: { width: 1000, height: 800 }, deviceScaleFactor: 2.25 });
  page.on("pageerror", e => { console.error(String(e)); process.exitCode = 1; });
  await page.goto(new URL(`pictures.html?lang=${lang}`, import.meta.url).href);
  for (const name of await page.$$eval(".shot", all => all.map(e => e.id))) {
    const png = here(`out/${name}-${lang}.png`);
    await page.locator("#" + name).screenshot({ path: png, omitBackground: true });
    await run("cwebp", ["-quiet", "-q", "88", "-alpha_q", "90", "-sharp_yuv", png, "-o", here(`../site/public/img/${name}-${lang}.webp`)]);
  }
}));
await browser.close();
