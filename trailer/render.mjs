// Draws the film. Needs ffmpeg and the headless Chromium of Playwright.
//   node render.mjs still 12.5 20 30     a sheet of single moments, to check them
//   node render.mjs film [en|it] [scale] [blur] [from] [to]    the film, or a piece of it, without sound
import { chromium } from "playwright-core";
import { spawn, execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { readFile, mkdir, writeFile } from "node:fs/promises";
import { extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url)), out = join(root, "trailer/out");
const kinds = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".png": "image/png", ".ttf": "font/ttf" };
const server = createServer(async (q, a) => {
  try {
    const path = normalize(decodeURIComponent(q.url.split("?")[0]));
    const file = await readFile(join(root, path));
    a.writeHead(200, { "content-type": kinds[extname(path)] ?? "application/octet-stream" }).end(file);
  } catch { a.writeHead(404).end(); }
}).listen(0, "127.0.0.1");
await new Promise(r => server.once("listening", r));
await mkdir(out, { recursive: true });

async function page(lang, scale) {
  const browser = await chromium.launch({ args: ["--force-color-profile=srgb", "--hide-scrollbars"] });
  const p = await browser.newPage({ viewport: { width: 1920, height: 1080 } });
  p.on("pageerror", e => { console.error(String(e)); process.exitCode = 1; });
  p.on("console", m => m.type() === "error" && console.error(m.text()));
  await p.addInitScript(() => (window.RENDER = true));
  await p.goto(`http://127.0.0.1:${server.address().port}/trailer/index.html?lang=${lang}`);
  await p.waitForFunction(() => window.ready, null, { timeout: 60000 });
  const cdp = await p.context().newCDPSession(p);
  const shot = async t => {
    await p.evaluate(t => seek(t), t);
    // Without loss, or the soft backgrounds show steps. The scale goes here: the one of the page is ignored.
    const clip = { x: 0, y: 0, width: 1920, height: 1080, scale };
    const { data } = await cdp.send("Page.captureScreenshot", { format: "png", clip, optimizeForSpeed: true });
    return Buffer.from(data, "base64");
  };
  return { browser, p, shot };
}

const [what, ...rest] = process.argv.slice(2);
if (what === "still") {
  const lang = rest[0] === "it" || rest[0] === "en" ? rest.shift() : "en", { browser, shot } = await page(lang, 1);
  const files = [];
  for (const t of rest) {
    files.push(join(out, `still-${lang}-${(+t).toFixed(2).padStart(5, "0")}.png`));
    await writeFile(files.at(-1), await shot(+t));
  }
  await browser.close();
  const n = files.length, cols = Math.min(3, n);
  execFileSync("ffmpeg", ["-v", "error", "-y", ...files.flatMap(f => ["-i", f]), "-filter_complex",
    files.map((_, i) => `[${i}]scale=${cols === 1 ? 1600 : 960}:-1[s${i}]`).join(";") + ";" + files.map((_, i) => `[s${i}]`).join("") +
    (n > 1 ? `xstack=inputs=${n}:fill=black:layout=${files.map((_, i) => `${(i % cols) * 960}_${Math.floor(i / cols) * 540}`).join("|")}` : "null"),
    "-frames:v", "1", join(out, "sheet.png")]);
} else {
  const [lang = "en", scale = "1", blur = "4", start = "0", end] = rest, FPS = 60, SUB = +blur, WORKERS = 8;
  const first = await page(lang, +scale), film = await first.p.evaluate(() => FILM);
  await writeFile(join(out, `cues-${lang}.json`), JSON.stringify(film));
  const skip = Math.round(+start * FPS), frames = Math.round((+end || film.length) * FPS) - skip, began = Date.now(), parts = [];
  // Each of them draws a piece. The shutter stays open for half a frame, as in a camera.
  await Promise.all(Array.from({ length: WORKERS }, async (_, w) => {
    const { browser, shot } = w ? await page(lang, +scale) : first;
    const from = skip + Math.round((w * frames) / WORKERS), to = skip + Math.round(((w + 1) * frames) / WORKERS), file = join(out, `part-${lang}-${w}.mp4`);
    parts[w] = file;
    const mix = SUB > 1 ? `tmix=frames=${SUB},select='eq(mod(n\\,${SUB})\\,${SUB - 1})',setpts=N/${FPS}/TB,` : "";
    const ff = spawn("ffmpeg", ["-v", "error", "-y", "-f", "image2pipe", "-c:v", "png", "-framerate", String(FPS * SUB), "-i", "-",
      "-vf", `format=gbrp10le,${mix}scale=out_color_matrix=bt709:out_range=tv:flags=accurate_rnd+full_chroma_int+full_chroma_inp:sws_dither=ed,format=yuv420p`, "-r", String(FPS), "-c:v", "libx264", "-preset", "veryfast", "-crf", "14",
      "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", file], { stdio: ["pipe", "inherit", "inherit"] });
    for (let f = from; f < to; f++) {
      const at = s => shot(f / FPS + (s / SUB) * (0.5 / FPS));
      const first = await at(0), last = SUB > 1 ? await at(SUB - 1) : first, still = first.equals(last);
      // Where nothing moves, the moments in between are the same picture.
      for (let s = 0; s < SUB; s++) {
        const one = s === 0 || still ? first : s === SUB - 1 ? last : await at(s);
        if (!ff.stdin.write(one)) await new Promise(r => ff.stdin.once("drain", r));
      }
    }
    ff.stdin.end();
    await new Promise((r, no) => ff.once("close", c => (c ? no(new Error("ffmpeg " + c)) : r())));
    await browser.close();
  }));
  await writeFile(join(out, "parts.txt"), parts.map(p => `file '${p}'\n`).join(""));
  execFileSync("ffmpeg", ["-v", "error", "-y", "-f", "concat", "-safe", "0", "-i", join(out, "parts.txt"), "-c", "copy", join(out, `silent-${lang}.mp4`)]);
  console.log(`${frames} pictures in ${Math.round((Date.now() - began) / 1000)} s`);
}
server.close();
