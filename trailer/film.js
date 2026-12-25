// The film itself. 120 beats a minute: a beat is half a second, and what matters falls on one.
// Everything follows from the time, so any picture can be drawn alone, in any order.
const T = gsap.timeline({ paused: true, defaults: { ease: "power3.out", duration: 0.6 } });
const stage = document.getElementById("stage");
const cues = [];
const cue = (name, t, gain = 1) => cues.push({ name, t: +t.toFixed(3), gain });
/// What is drawn by hand from the time, after the timeline has moved.
const painters = [];

// MARK: Scenes

function scene(look) {
  const s = el(`scene ${look}`, "", stage);
  s.cam = el("cam", "", s);
  gsap.set(s.cam, { transformPerspective: 2400, transformOrigin: "960px 540px" });
  return s;
}
const show = (s, t) => T.set(s, { visibility: "visible" }, t);
const hide = (s, t) => T.set(s, { visibility: "hidden" }, t);

/// The tag of the icon, around its hole, as [x, y] points. `v` places the middle of its body.
function tagPath(v) {
  const p = [], arc = (cx, cy, r, a, b, n) => {
    for (let i = 0; i <= n; i++) {
      const g = (a + ((b - a) * i) / n) * Math.PI / 180;
      p.push([cx + r * Math.cos(g), cy + r * Math.sin(g)]);
    }
  };
  arc(80, -10, 46, -90, 0, 12); arc(80, 194, 46, 0, 90, 12); arc(-80, 194, 46, 90, 180, 12); arc(-80, -10, 46, 180, 270, 12);
  const hole = p.length;
  arc(0, 0, 39, 0, 360, 36);
  const c = Math.cos(v.r * Math.PI / 180) * v.s, s = Math.sin(v.r * Math.PI / 180) * v.s;
  const at = p.map(([x, y]) => `${(v.x + x * c - (y - 145) * s).toFixed(2)} ${(v.y + x * s + (y - 145) * c).toFixed(2)}`);
  return `path(evenodd,"M${at.slice(0, hole).join("L")}ZM${at.slice(hole).join("L")}Z")`;
}

/// The next scene comes in through a tag that grows until it is the whole picture.
function wipe(from, to, t, start = {}) {
  const v = { x: 1500, y: 1400, s: 0.6, r: 50, ...start }, d = 0.95;
  T.to(v, { x: 960, y: 540, r: 0, duration: d, ease: "power2.inOut" }, t);
  T.to(v, { s: 8.8, duration: d, ease: "power3.in" }, t);
  show(to, t);
  hide(from, t + d + 0.05);
  painters.push(now => {
    to.style.clipPath = now < t || now >= t + d ? "none" : tagPath(v);
  });
  cue("whoosh", t + d * 0.72);
}

const sayIn = (s, t, step = 0.06) => T.to(s.words, { y: 0, duration: 0.75, ease: "expo.out", stagger: step }, t);
const sayOut = (s, t) => T.to(s.words, { y: -1.4 * parseFloat(getComputedStyle(s).fontSize), duration: 0.32, ease: "power3.in", stagger: 0.02 }, t);

function press(k, t, gain = 1) {
  const light = k.parentNode.classList.contains("light");
  const at = (y, blur) => light ? `inset 0 2px 0 #fff, 0 ${y}px 0 #b4bbc8, 0 ${blur}px ${blur * 1.4}px #0b0c0f40`
    : `inset 0 2px 0 #ffffff30, 0 ${y}px 0 #0b0c0f, 0 ${blur}px ${blur * 1.4}px #0b0c0f55`;
  T.fromTo(k, { y: 0, boxShadow: at(9, 22) }, { y: 8, boxShadow: at(1, 6), duration: 0.06, ease: "power2.in", immediateRender: false }, t - 0.05);
  T.to(k, { y: 0, boxShadow: at(9, 22), duration: 0.28, ease: "back.out(2.5)" }, t + 0.09);
  cue("key", t, gain);
}
const keysIn = (k, t) => T.fromTo(k, { opacity: 0, y: 60 }, { opacity: 1, y: 0, duration: 0.5, ease: "back.out(1.6)" }, t);
const keysOut = (k, t) => T.to(k, { opacity: 0, y: 40, duration: 0.25, ease: "power2.in" }, t);

/// Moves the camera until (x, y) is in the middle.
const look = (s, x, y, scale, t, duration = 0.9, ease = "power3.inOut") =>
  T.to(s.cam, { x: (960 - x) * scale, y: (540 - y) * scale, scale, duration, ease }, t);

/// Never quite still.
const drift = (s, t, d, y = 0) => T.fromTo(s.cam, { scale: 1, y: 0 }, { scale: 1.03, y, duration: d, ease: "none", immediateRender: false }, t);

// MARK: The panel

const S = 1.75, PANEL = [1115, 110], PREVIEW = [625, 110];
const place = (e, [x, y], scale = S) => gsap.set(e, { x, y, scale, transformOrigin: "0 0" });

/// It grows from the icon in the menu bar, 360 points from its left edge.
const small = k => ({ scale: S * k, x: PANEL[0] + 360 * S * (1 - k), y: PANEL[1] - 10 });
function open(p, t) {
  T.fromTo(p, { opacity: 0 }, { opacity: 1, duration: 0.12, ease: "none" }, t);
  T.fromTo(p, { ...small(0.7), rotationX: -38, transformPerspective: 1600 },
    { scale: S, x: PANEL[0], y: PANEL[1], rotationX: 0, duration: 0.6, ease: "back.out(1.5)" }, t);
  cue("open", t);
}
const shut = (p, t) => T.to(p, { opacity: 0, ...small(0.8), duration: 0.22, ease: "power2.in" }, t);
function number(p, ids, t) {
  ids.forEach((id, i) => T.set(p.rows[id].querySelector(".k"), { innerHTML: "⌘" + (i + 1) }, t));
}
function select(r, t, on = true) {
  T.set(r.querySelector(".on"), { opacity: on ? 1 : 0 }, t);
  T.set(r.querySelectorAll(".t,.s,.k"), { color: on ? "#fff" : "" }, t);
}
/// Only the colour of the panel comes back with an empty one, so the rows say which.
function choose(p, ids, times, colors, end) {
  ids.forEach((id, i) => {
    const r = p.rows[id], off = times[i + 1] ?? end;
    select(r, times[i]);
    if (off) {
      T.set(r.querySelector(".on"), { opacity: 0 }, off);
      T.set(r.querySelector(".t"), { color: colors[0] }, off);
      T.set(r.querySelectorAll(".s,.k"), { color: colors[1] }, off);
    }
    cue("tick", times[i]);
  });
}
const DARK = ["#e9e9e9", "#a0a0a0"], BRIGHT = ["#333", "#6a6a6a"];

function type(p, text, t, step) {
  const letters = [...text].map(c => {
    const s = document.createElement("span");
    s.textContent = c;
    s.style.display = "none";
    p.field.querySelector(".txt").append(s);
    return s;
  });
  T.set(p.field.querySelector(".hint"), { opacity: 0 }, t);
  letters.forEach((l, i) => {
    T.set(l, { display: "inline" }, t + i * step);
    cue("type", t + i * step);
  });
}

// MARK: The icon, taken apart

const icon = await fetch("../assets/icon.svg").then(r => r.text());

/// The carabiner opens its gate, takes the tags and swings.
function rig(parent, size) {
  const box = el("abs", icon, parent), svg = box.querySelector("svg"), ns = "http://www.w3.org/2000/svg";
  svg.setAttribute("width", size);
  svg.setAttribute("height", size);
  svg.style.overflow = "visible";
  const [, under, edge, clipped] = svg.children;
  clipped.removeAttribute("clip-path");
  const [tile, shade, left, right, front, ring, over, rim] = clipped.children;
  const body = document.createElementNS(ns, "g");
  tile.after(body);
  body.append(shade, left, right, front, ring, over);
  const gate = document.createElementNS(ns, "g"), bars = [...ring.children].filter(c => c.getAttribute("d")?.startsWith("M148.7 -135.6L"));
  bars[0].before(gate);
  gate.append(...bars);
  const v = { gate: 0, tile: 0, l: 0, r: 0, f: 0 };
  const swings = [];
  painters.push(now => {
    const sum = (speed, calm, part) => swings.reduce((a, [t, force]) => {
      const d = now - t;
      return d < 0 ? a : a + force * part * Math.exp(-calm * d) * Math.sin(speed * d);
    }, 0);
    const all = sum(5.2, 2.1, 1), lag = sum(7.4, 2.3, -1.3);
    body.setAttribute("transform", `rotate(${all} 512 192)`);
    const hang = (g, a, k) => {
      g.setAttribute("transform", `translate(512 614.1) rotate(${a + lag * (1 + Math.abs(a) / 60)}) scale(${Math.max(k, 0.001)})`);
      g.style.opacity = Math.min(1, k * 3);
    };
    hang(left, -23 * v.l, v.l);
    hang(right, 23 * v.r, v.r);
    hang(front, 0, v.f);
    hang(over, 0, v.f);
    gate.setAttribute("transform", `rotate(${-34 * v.gate} 109.1 169.2)`);
    for (const e of [under, edge, tile, rim]) e.style.opacity = v.tile;
  });
  box.v = v;
  box.swing = (t, force) => swings.push([t, force]);
  return box;
}

// MARK: 1. You copy all day, and the icon

const one = scene("paper");
{
  T.set(one, { visibility: "visible" }, 0);
  const day = say(WORDS.day, 0, 330, 1920, one.cam, 150), last = say(WORDS.last, 0, 330, 1920, one.cam, LANG === "it" ? 140 : 150);
  day.style.textAlign = last.style.textAlign = "center";
  const k = px(keys(["⌘", "C"], one.cam), { left: 849, top: 560 }), v = px(el("key", "V"), { position: "absolute", left: "118px", top: 0, opacity: 0 });
  k.append(v);
  T.to(day.words, { y: 0, duration: 0.7, ease: "expo.out", stagger: 0.07 }, 0.05);
  keysIn(k, 0.1);
  const places = [["lunch", 470, 200, -7, 0.5], ["link", 1440, 190, 5, 1], ["color", 250, 640, 8, 1.5], ["ticket", 1610, 640, -6, 2],
    ["git", 560, 900, -4, 2.25], ["file", 1240, 925, 4, 2.5], ["name", 905, 145, 3, 2.75], ["code", 960, 800, -3, 3]];
  const tags = places.map(([id, x, y, r, t], i) => {
    const g = tag(TAGS[id], one.cam);
    T.fromTo(g, { x, y: y - 50, rotation: r * 3, scale: 1.7, opacity: 0 }, { x, y, rotation: r, scale: 1, opacity: 1, duration: 0.38, ease: "back.out(1.7)" }, t - 0.06);
    press(k.children[0], t, 0.8);
    press(k.children[1], t, 0.8);
    cue("tag" + (i % 5), t);
    return g;
  });
  // All but the last one fall.
  sayOut(day, 3.3);
  sayIn(last, 3.5);
  T.to(k.children[1], { opacity: 0, rotationX: 90, duration: 0.15, ease: "power1.in" }, 3.35);
  T.fromTo(v, { opacity: 0, rotationX: -90 }, { opacity: 1, rotationX: 0, duration: 0.2 }, 3.5);
  press(k.children[0], 4);
  press(v, 4);
  tags.slice(0, 7).forEach((g, i) => {
    const t = 3.45 + [0.1, 0, 0.22, 0.06, 0.16, 0.28, 0.12][i];
    T.to(g, { y: 1420, rotation: `+=${i % 2 ? 50 : -46}`, duration: 0.75, ease: "power2.in" }, t);
  });
  cue("fall", 3.5);
  T.to(tags[7], { scale: 1.12, duration: 0.12, ease: "power2.out" }, 3.95);
  T.to(tags[7], { scale: 1, duration: 0.4, ease: "back.out(3)" }, 4.07);
  sayOut(last, 4.85);
  keysOut(k, 4.85);

  // The carabiner takes them back.
  const r = rig(one.cam, 1100);
  T.fromTo(r, { x: 410, y: -1150 }, { x: 410, y: -30, duration: 0.75, ease: "back.out(1.1)" }, 4.75);
  r.swing(5.05, 9);
  T.to(r.v, { gate: 1, duration: 0.2 }, 5.3);
  cue("gate", 5.32);
  [6, 0, 3, 1, 4, 2, 5, 7].forEach((n, i) => {
    const g = tags[n], t = 5.3 + i * 0.09;
    if (n < 7) T.set(g, { x: 200 + ((n * 677) % 1500), y: 1350, rotation: (n % 2 ? 1 : -1) * 30 }, t - 0.02);
    T.to(g, { x: 960, duration: 0.55, ease: "power2.in" }, t);
    T.to(g, { y: 640, scale: 0.2, rotation: 0, duration: 0.55, ease: "power1.in" }, t);
    T.set(g, { opacity: 0 }, t + 0.55);
    cue("tag" + (i % 5), t + 0.5, 0.5);
  });
  T.to(r.v, { l: 1, duration: 0.4, ease: "back.out(2)" }, 5.85);
  T.to(r.v, { r: 1, duration: 0.4, ease: "back.out(2)" }, 6.05);
  T.to(r.v, { f: 1, duration: 0.45, ease: "back.out(1.8)" }, 6.3);
  T.to(r.v, { gate: 0, duration: 0.1, ease: "power2.in" }, 6.42);
  cue("latch", 6.5);
  r.swing(5.9, 3);
  r.swing(6.5, -7);
  // It becomes the icon, and says its name.
  T.to(r.v, { tile: 1, duration: 0.5, ease: "power1.inOut" }, 6.95);
  T.set(r, { transformOrigin: "550px 550px" }, 0);
  T.to(r, { x: 455 - 550, y: 540 - 550, scale: 0.47, duration: 0.8, ease: "power4.inOut" }, 6.85);
  const name = say("Copylatch", 760, 375, 1200, one.cam, 214), line = say(WORDS.tagline, 772, 610, 1100, one.cam, 50);
  line.style.fontWeight = 500;
  line.style.letterSpacing = "-.01em";
  sayIn(name, 7.3);
  sayIn(line, 7.5, 0.04);
  cue("chord", 7.5);
  drift(one, 7.6, 2.4);
}

// MARK: 2. The panel

const SECTIONS = [[WORDS.pinned, ["team"]], [WORDS.today, ["link", "color", "ticket", "file", "git"]]];
const facts = (name, more = []) => [[WORDS.app, name], [WORDS.copied, WORDS.when], ...more];

function loops(s, color, opacity) {
  // The ring of the icon, as big as a wallpaper.
  s.cam.insertAdjacentHTML("beforeend", `<svg class="loops" viewBox="0 0 1920 1080" style="overflow:visible"><g fill="none" stroke="${color}" stroke-opacity="${opacity}" stroke-width="150" stroke-linecap="round" transform="translate(760 640) rotate(38) scale(2.1)">
    <path d="M148.7 -135.6A150 150 0 1 0 -148.7 -135.6L-109.1 169.2A110 110 0 0 0 109.1 169.2"/></g></svg>`);
}

const two = scene("orange");
{
  loops(two, "#fff", 0.1);
  const bar = menubar(two.cam);
  wipe(one, two, 9, { x: 960 - 505 * 1.0175, y: 540 + (759 - 512) * 0.505 * 1.0175, s: 0.505 * 1.0175, r: 0 });
  const k = px(keys(["⇧", "⌘", "C"], two.cam), { left: 80, top: 640 });
  T.fromTo(k.children, { opacity: 0, y: 80 }, { opacity: 1, y: 0, duration: 0.5, ease: "back.out(1.6)", stagger: 0.05 }, 9.75);
  T.set(k, { scale: 1.35, transformOrigin: "0 0" }, 0);
  [10.25, 10.5, 10.75].forEach((t, i) => press(k.children[i], t));
  const p = panel("dark", SECTIONS, HINTS, two.cam);
  place(p, PANEL);
  open(p, 10.78);
  T.from(Object.values(p.rows), { opacity: 0, y: 26, duration: 0.45, stagger: 0.04 }, 10.86);
  T.fromTo(two.cam, { rotationY: 0, rotationX: 0 }, { rotationY: -9, rotationX: 4, duration: 0.8, ease: "power2.inOut" }, 10.3);
  T.to(two.cam, { rotationY: 0, rotationX: 0, duration: 3.6, ease: "power1.inOut" }, 11.2);

  const text = (s, size = 12) => `<div style="padding:4px 6px;font-size:${size}px;line-height:16px">${s}</div>`;
  const pages = {
    team: preview("dark", text(WORDS.team), 26, facts(WORDS.notes), [WORDS.bPin, WORDS.bEdit], two.cam),
    link: preview("dark", text("https://example.com/articles/clipboard"), 26, facts("Safari"), [WORDS.bPin, WORDS.bOpen], two.cam),
    color: preview("dark", `<div style="height:96px;border-radius:8px;background:#ff8800"></div><div style="padding-top:8px;font-size:12px">#FF8800</div>`, 122, facts(WORDS.notes), [WORDS.bPin, WORDS.bEdit], two.cam),
    ticket: preview("dark", `<div style="transform:scale(.6526);transform-origin:0 0">${ticket()}</div>`, 140, facts("Mail", [[WORDS.dims, "760 × 428"], [WORDS.size, "44 KB"]]), [WORDS.bPin, WORDS.bSave, WORDS.bText], two.cam),
    file: preview("dark", text(WORDS.report), 26, facts("Finder"), [WORDS.bPin], two.cam),
  };
  const ids = Object.keys(pages), times = [11.5, 12.25, 13, 13.75, 14.5], end = 16.5;
  choose(p, ids, times, DARK);
  const every = say(WORDS.every, 80, 250, 520, two.cam, 128);
  sayIn(every, 11.4);
  ids.forEach((id, i) => {
    const e = pages[id], t = times[i], off = times[i + 1] ?? end;
    place(e, PREVIEW);
    gsap.set(e, { opacity: 0 });
    T.set(e, { opacity: 1 }, t);
    if (i === 0) T.from(e, { x: PREVIEW[0] + 60, duration: 0.4 }, t);
    if (i < 4) T.set(e, { opacity: 0 }, off);
    const w = say(WORDS.kinds[i], 80, 378, 540, two.cam, LANG === "it" ? 112 : 128);
    w.style.color = "#fff";
    T.to(w.words, { y: 0, duration: 0.35, ease: "expo.out" }, t);
    if (i < 4) T.to(w.words, { y: -190, duration: 0.18, ease: "power2.in" }, off - 0.14);
  });
  cue("kinds", 11.5);
}

// MARK: 3. A picture by its words

const three = scene("ink");
{
  loops(three, "#fff", 0.035);
  const bar = menubar(three.cam);
  wipe(two, three, 15.4, { x: 1500, y: 1500, r: 45 });
  const p = panel("bright", SECTIONS, HINTS, three.cam), rows = Object.values(p.rows);
  place(p, PANEL);
  const find = say(WORDS.find, 80, LANG === "it" ? 150 : 190, 520, three.cam, LANG === "it" ? 76 : 84);
  sayIn(find, 16.1, 0.05);

  // The list keeps what has the letters typed so far, as the app does.
  const hay = id => (id === "ticket" ? WORDS.ticket.join(" ") : CLIPS[id].t).toLowerCase(), t0 = 16.75, step = 0.125;
  type(p, WORDS.query, t0, step);
  const alive = new Set(rows.map(r => r.id_));
  [...WORDS.query].forEach((_, i) => {
    const q = WORDS.query.slice(0, i + 1), t = t0 + i * step;
    let y = 96;
    number(p, rows.map(r => r.id_).filter(id => hay(id).includes(q)), t);
    if (!hay("team").includes(q)) T.to(p.sects[WORDS.pinned], { opacity: 0, duration: 0.1 }, t), T.to(p.sects[WORDS.today], { y: 79 - parseFloat(p.sects[WORDS.today].style.top), duration: 0.22 }, t);
    for (const r of rows) {
      if (hay(r.id_).includes(q)) {
        T.to(r, { y: y - r.y0, duration: 0.22, overwrite: false }, t);
        y += 38;
      } else if (alive.delete(r.id_)) T.to(r, { opacity: 0, duration: 0.1 }, t);
    }
  });
  const t1 = 18;
  select(p.rows.ticket, t1);
  cue("tick", t1);
  const page = preview("bright", `<div style="transform:scale(.6526);transform-origin:0 0">${ticket()}</div>`, 140,
    facts("Mail", [[WORDS.dims, "760 × 428"], [WORDS.size, "44 KB"]]), [WORDS.bPin, WORDS.bSave, WORDS.bText], three.cam);
  place(page, PREVIEW);
  T.fromTo(page, { opacity: 0, x: PREVIEW[0] + 60 }, { opacity: 1, x: PREVIEW[0], duration: 0.4 }, t1);

  // Closer: these are the words that were read.
  look(three, 863, 262, 2.35, 18.3);
  cue("zoom", 18.35);
  const pic = page.querySelector(".ticket");
  const boxes = [...pic.children].filter(c => c.tagName === "SPAN").map(s => {
    const b = px(el("", "", pic), { left: s.offsetLeft - 5, top: s.offsetTop - 2, width: s.offsetWidth + 10, height: s.offsetHeight + 4, borderRadius: "5px", boxShadow: "inset 0 0 0 1.5px #0071ee", background: "#0071ee1f", opacity: 0 });
    b.word = s;
    return b;
  });
  boxes.sort((a, b) => a.offsetTop - b.offsetTop || a.offsetLeft - b.offsetLeft).forEach((b, i) => {
    T.fromTo(b, { opacity: 0, scale: 1.25 }, { opacity: 1, scale: 1, duration: 0.25 }, 18.85 + i * 0.045);
    cue("scan" + (i % 3), 18.85 + i * 0.045);
    if (!b.word.classList.contains("n1")) T.to(b, { opacity: 0, duration: 0.3 }, 19.5);
    else T.to(b, { boxShadow: "inset 0 0 0 1.5px #f4691f", background: "#ff8f4266", scale: 1.12, duration: 0.3, ease: "back.out(3)" }, 19.5);
  });
  cue("found", 19.5);

  // And it goes where it is needed.
  look(three, 960, 540, 1, 20.1, 0.8);
  sayOut(find, 19.9);
  const flying = gsap.set(el("abs", ticket(), three.cam), { x: PREVIEW[0] + 21, y: PREVIEW[1] + 21, scale: 0.6526 * S, opacity: 0 }).targets()[0];
  px(flying.firstChild, { borderRadius: "14px", boxShadow: "0 24px 50px #0b0c0f59, 0 0 0 1px #0000000f" });
  const enter = px(keys(["↩"], three.cam, true), { left: 80, top: 860 }), paste = px(keys(["⌘", "V"], three.cam, true), { left: 80, top: 860 });
  keysIn(enter, 20.2);
  press(enter.children[0], 20.75);
  shut(p, 20.78);
  T.to(page, { opacity: 0, duration: 0.15 }, 20.78);
  T.set(flying, { opacity: 1 }, 20.77);
  const chat = windowOf("Marco", 900, 800, three.cam);
  T.fromTo(chat, { x: 560, y: 1200, rotation: 4 }, { x: 560, y: 150, rotation: 0, duration: 0.8, ease: "expo.out" }, 20.85);
  const bubble = (text, me, y) => px(el(`bubble${me ? " me" : ""}`, text, chat), { [me ? "right" : "left"]: 34, top: y });
  bubble(WORDS.hurry, false, 100);
  bubble(WORDS.ask, false, 178);
  const sent = px(el("", ticket(), chat), { position: "absolute", right: "34px", top: "270px", width: "520px", height: "293px", borderRadius: "28px", overflow: "hidden", opacity: 0 });
  gsap.set(sent.firstChild, { scale: 520 / 380 });
  px(el("", "", chat), { position: "absolute", left: "34px", right: "34px", bottom: "26px", height: "66px", borderRadius: "33px", boxShadow: "inset 0 0 0 2px #dcdde2" });
  three.cam.append(flying);
  T.to(flying, { x: 610, y: 560, scale: 1.0, rotation: -7, duration: 0.7, ease: "power3.inOut" }, 20.8);
  keysOut(enter, 21.05);
  keysIn(paste, 21.15);
  press(paste.children[0], 21.75);
  press(paste.children[1], 21.75);
  T.to(flying, { x: 560 + 900 - 34 - 520, y: 150 + 270, scale: 520 / 380, rotation: 0, duration: 0.24, ease: "power3.in" }, 21.76);
  T.set(sent, { opacity: 1 }, 22);
  T.set(flying, { opacity: 0 }, 22);
  T.fromTo(sent, { scale: 1.04 }, { scale: 1, duration: 0.4, ease: "back.out(3)", transformOrigin: "100% 50%" }, 22);
  cue("paste0", 22);
  const reply = bubble(WORDS.reply, true, 586);
  T.fromTo(reply, { scale: 0, opacity: 0 }, { scale: 1, opacity: 1, duration: 0.4, ease: "back.out(1.8)" }, 22.5);
  cue("pop", 22.5);
}

// MARK: 4. One by one

const FORM = ["name", "email", "code"];
const four = scene("paper");
{
  loops(four, "#16181d", 0.035);
  const bar = menubar(four.cam);
  bar.style.setProperty("--bar", "#ffffffb0");
  wipe(three, four, 23.5, { x: 400, y: 1500, r: -45 });
  const p = panel("dark", [[WORDS.today, ["name", "lunch", "email", "git", "code", "milk"]]], [`↩ ${WORDS.copy}`, `⌥↩ ${WORDS.byOne}`, `⌘⌫ ${WORDS.del}`], four.cam);
  place(p, PANEL);
  const pick = say(WORDS.three, 80, 250, 540, four.cam, LANG === "it" ? 100 : 128);
  sayIn(pick, 24.2);
  const cursor = el("cursor", CURSOR, four.cam), times = [25, 25.5, 26];
  T.fromTo(cursor, { x: 1000, y: 1150 }, { x: 1560, y: PANEL[1] + (p.rows.name.y0 + 22) * S, duration: 0.75, ease: "power3.inOut" }, 24.2);
  const list = [1, 2, 3].map(n => {
    const e = el("preview dark", `<div style="position:absolute;left:12px;top:12px;font-weight:700">${n === 1 ? "" : WORDS.selected(n)}</div>` +
      FORM.slice(0, n).map((id, i) => `<div style="position:absolute;left:12px;top:${34 + i * 20}px;font-size:12px"><span style="color:var(--soft);margin-right:12px">${i + 1}</span>${CLIPS[id].t}</div>`).join("") +
      `<div class="btns"><span>${WORDS.bCopy}</span><span>${WORDS.bOne}</span><span>${WORDS.bPin}</span></div>`, four.cam);
    e.style.height = 34 + n * 20 + 42 + "px";
    place(e, PREVIEW);
    gsap.set(e, { opacity: 0 });
    return e;
  });
  FORM.forEach((id, i) => {
    const r = p.rows[id], t = times[i], badge = r.querySelector(".badge");
    if (i) T.to(cursor, { y: PANEL[1] + (r.y0 + 22) * S, x: 1560 + i * 20, duration: 0.34, ease: "power2.inOut" }, t - 0.38);
    T.to(cursor, { scale: 0.86, duration: 0.06, transformOrigin: "0 0" }, t - 0.05);
    T.to(cursor, { scale: 1, duration: 0.2 }, t + 0.03);
    select(r, t);
    badge.textContent = i + 1;
    T.set(r.querySelector(".k"), { opacity: 0 }, t);
    T.fromTo(badge, { scale: 0, opacity: 0 }, { scale: 1, opacity: 1, duration: 0.35, ease: "back.out(3)" }, t);
    if (i) T.set(list[i], { opacity: 1 }, t), T.set(list[i - 1], { opacity: 0 }, t);
    cue("pick" + i, t);
  });
  T.fromTo(list[1], { x: PREVIEW[0] + 60 }, { x: PREVIEW[0], duration: 0.4 }, 25.5);

  const go = px(keys(["⌥", "↩"], four.cam), { left: 80, top: 640 }), v = px(keys(["⌘", "V"], four.cam), { left: 80, top: 800 });
  gsap.set([go, v], { scale: 1.35, transformOrigin: "0 0" });
  keysIn(go, 26.05);
  press(go.children[0], 26.7);
  press(go.children[1], 26.75);
  T.to(cursor, { x: 1700, y: 1200, duration: 0.6, ease: "power2.in" }, 26.4);
  shut(p, 26.8);
  T.to(list[2], { opacity: 0, duration: 0.15 }, 26.8);
  keysOut(go, 27.1);
  sayOut(pick, 26.75);
  const one = say(WORDS.one, 80, 200, 680, four.cam, LANG === "it" ? 104 : 124);
  sayIn(one, 27);

  // They wait at the icon, which says how many are left.
  const waiting = FORM.map((id, i) => {
    const g = px(el("abs", CLIPS[id].t, four.cam), { padding: "14px 26px", borderRadius: "18px", background: "linear-gradient(#ff8f42,#ee5a14)", color: "#fff", font: "600 30px system-ui", whiteSpace: "pre", boxShadow: "0 14px 30px #0b0c0f40", opacity: 0 });
    const y = PANEL[1] + p.rows[id].y0 * S + 8;
    T.set(g, { x: PANEL[0] + 100, y, opacity: 1, scale: 1 }, 26.8);
    T.to(g, { x: 1420, duration: 0.4, ease: "power1.in" }, 26.84 + i * 0.06);
    T.to(g, { y: -10, scale: 0.12, duration: 0.4, ease: "power2.in" }, 26.84 + i * 0.06);
    T.set(g, { opacity: 0 }, 27.25 + i * 0.06);
    return g;
  });
  const counts = [3, 2, 1].map(n => px(el("", n, bar), { left: 1450, opacity: 0, fontWeight: 600 }));
  T.set(counts[0], { opacity: 1 }, 27.25);
  T.fromTo(bar.icon, { scale: 1 }, { scale: 1.35, duration: 0.12, yoyo: true, repeat: 1 }, 27.2);
  cue("latch", 27.25, 0.7);

  const win = windowOf(WORDS.form, 940, 800, four.cam);
  T.fromTo(win, { x: 860, y: 1200, rotation: -3 }, { x: 860, y: 150, rotation: 0, duration: 0.8, ease: "expo.out" }, 27.1);
  px(el("", WORDS.booking, win), { position: "absolute", left: "48px", top: "100px", font: "700 46px system-ui", letterSpacing: "-.02em" });
  const fields = WORDS.labels.map((l, i) => {
    const y = 186 + i * 134;
    px(el("", l, win), { position: "absolute", left: "50px", top: y + "px", font: "500 24px/30px system-ui", color: "#6b6f7a" });
    const f = px(el("input", `<div class="ring"></div><span class="v" style="display:inline-block;opacity:0">${CLIPS[FORM[i]].t}</span>`, win), { top: y + 38 });
    return f;
  });
  const button = px(el("", WORDS.form, win), { position: "absolute", left: "48px", bottom: "44px", width: "844px", height: "84px", borderRadius: "18px", background: "#d6d9e0", color: "#fff", font: "600 32px/84px system-ui", textAlign: "center" });
  const done = px(el("", `<svg width="38" height="38" viewBox="0 0 38 38" style="vertical-align:-7px;margin-right:14px"><path d="M5 20l10 10L33 8" fill="none" stroke="#fff" stroke-width="5.5" stroke-linecap="round" stroke-linejoin="round" stroke-dasharray="42" stroke-dashoffset="42"/></svg>${WORDS.done}`, win), { position: "absolute", left: "48px", bottom: "44px", width: "844px", height: "84px", borderRadius: "18px", background: "#22a565", color: "#fff", font: "600 32px/84px system-ui", textAlign: "center", opacity: 0 });
  keysIn(v, 27.5);
  T.to(fields[0].firstChild, { opacity: 1, duration: 0.15 }, 27.7);
  [28, 28.75, 29.5].forEach((t, i) => {
    const g = waiting[i], y = 150 + 186 + i * 134 + 38;
    press(v.children[0], t);
    press(v.children[1], t);
    T.set(g, { x: 1440, y: 0, scale: 0.12, opacity: 1 }, t);
    T.to(g, { x: 860 + 48, duration: 0.25, ease: "power2.out" }, t + 0.01);
    T.to(g, { y, duration: 0.25, ease: "power2.in" }, t + 0.01);
    T.to(g, { scale: 1, duration: 0.25, ease: "power2.out" }, t + 0.01);
    T.to(g, { opacity: 0, duration: 0.1 }, t + 0.27);
    T.fromTo(fields[i].querySelector(".v"), { opacity: 0, scale: 1.12, transformOrigin: "0 50%" }, { opacity: 1, scale: 1, duration: 0.3 }, t + 0.25);
    T.fromTo(fields[i], { backgroundColor: "#ffe3d0" }, { backgroundColor: "#fbfbfd", duration: 0.7, ease: "power1.in", immediateRender: false }, t + 0.25);
    T.set(counts[i], { opacity: 0 }, t);
    if (i < 2) {
      T.set(counts[i + 1], { opacity: 1 }, t);
      T.to(fields[i].firstChild, { opacity: 0, duration: 0.12 }, t + 0.35);
      T.to(fields[i + 1].firstChild, { opacity: 1, duration: 0.12 }, t + 0.35);
    }
    cue("paste" + i, t + 0.25);
  });
  T.to(fields[2].firstChild, { opacity: 0, duration: 0.12 }, 30);
  T.to(done, { opacity: 1, duration: 0.15 }, 30.25);
  T.fromTo(done, { scale: 0.97 }, { scale: 1, duration: 0.4, ease: "back.out(4)" }, 30.25);
  T.to(done.querySelector("path"), { strokeDashoffset: 0, duration: 0.3 }, 30.3);
  drift(four, 28, 4, 16);
  cue("done", 30.25);
}

// MARK: 5. Four short ones

const BIG = 2.05, SIDE = [965, 0];
function short(look, ids, sections, t, start) {
  const s = scene(look), p = panel("dark", sections, HINTS, s.cam);
  SIDE[1] = (1080 - p.tall * BIG) / 2;
  place(p, SIDE, BIG);
  p.at = SIDE[1];
  T.fromTo(p, { rotationY: -16, x: SIDE[0] + 90, transformPerspective: 2200 }, { rotationY: 0, x: SIDE[0], duration: 1.2, ease: "power3.out" }, t + 0.35);
  drift(s, t + 0.9, 2.6);
  s.panel = p;
  return s;
}

const five = short("orange", 0, [[WORDS.today, ["color", "green", "sky", "pink", "lunch", "link"]]], 31.25);
{
  wipe(four, five, 31.25, { x: 1500, y: 1500 });
  const p = five.panel, ids = ["color", "green", "sky", "pink"], times = [32, 32.5, 33, 33.5];
  five.style.background = "#ff8800";
  const c = say(WORDS.colors, 90, 380, 860, five.cam, 150);
  sayIn(c, 31.95, 0.07);
  choose(p, ids, times, DARK);
  ids.forEach((id, i) => {
    if (!i) return;
    // The colour comes out of its tile and fills everything.
    const x = SIDE[0] + 34 * BIG, y = p.at + (p.rows[id].y0 + 19) * BIG;
    const d = px(el("abs", ""), { width: "100px", height: "100px", left: x - 50 + "px", top: y - 50 + "px", borderRadius: "50%", background: CLIPS[id].t });
    c.before(d);
    five.cam.prepend(...[...five.cam.querySelectorAll(":scope > .abs")]);
    T.fromTo(d, { scale: 0 }, { scale: 38, duration: 0.42, ease: "power2.in" }, times[i] - 0.06);
  });
}

const six = short("orange", 0, [[WORDS.pinned, ["team"]], [WORDS.today, ["lunch", "iban", "link", "git"]]], 34);
{
  wipe(five, six, 34, { x: 300, y: 1500, r: -50 });
  loops(six, "#fff", 0.1);
  six.cam.append(six.panel);
  const p = six.panel, r = p.rows.iban, title = r.querySelector(".t");
  const a = say(WORDS.name, 90, 370, 860, six.cam, LANG === "it" ? 120 : 150), b = say(WORDS.pin, 90, LANG === "it" ? 510 : 540, 860, six.cam, LANG === "it" ? 120 : 150);
  b.style.color = "#fff";
  sayIn(a, 34.7);
  choose(p, ["iban"], [34.75], DARK);
  // The name goes where the number was.
  const box = px(el("", "", r), { position: "absolute", left: "46px", top: "2px", width: "200px", height: "19px", borderRadius: "5px", background: "#1e1e1e", boxShadow: "0 0 0 1.5px #7fb8ff", opacity: 0 });
  const named = px(el("t", [...WORDS.iban].map(c => `<span style="opacity:0">${c}</span>`).join(""), r), { color: "#fff" });
  T.set(title, { opacity: 0 }, 35);
  T.set(box, { opacity: 1 }, 35);
  [...named.children].forEach((l, i) => (T.set(l, { opacity: 1 }, 35.05 + i * 0.1), cue("type", 35.05 + i * 0.1)));
  T.set(box, { opacity: 0 }, 35.6);
  sayIn(b, 35.65);
  r.style.zIndex = 2;
  T.to(r, { y: 96 - r.y0, duration: 0.5, ease: "back.out(1.2)" }, 35.75);
  T.fromTo(r, { scale: 1 }, { scale: 1.05, duration: 0.2, yoyo: true, repeat: 1, ease: "power1.inOut" }, 35.75);
  T.to([p.rows.team, p.sects[WORDS.today], p.rows.lunch], { y: 38, duration: 0.45, ease: "power3.out" }, 35.75);
  number(p, ["iban", "team", "lunch"], 35.75);
  cue("latch", 35.75, 0.8);
}

const seven = short("ink", 0, [[WORDS.today, ["key", "lunch", "link", "git", "milk"]]], 36.75);
{
  wipe(six, seven, 36.75, { x: 1500, y: 1500 });
  loops(seven, "#fff", 0.035);
  seven.cam.append(seven.panel);
  const p = seven.panel, r = p.rows.key, rest = ["lunch", "link", "git", "milk"].map(i => p.rows[i]);
  const a = say(WORDS.secret, 90, 330, 860, seven.cam, 150), b = say(WORDS.gone, 96, LANG === "it" ? 810 : 670, 800, seven.cam, 50);
  b.style.fontWeight = 500;
  b.style.letterSpacing = "-.01em";
  sayIn(a, 37.45);
  gsap.set(rest, { y: -38 });
  gsap.set(r, { opacity: 0 });
  // Copied in the clear, kept as dots.
  const raw = tag(`<div class="line"><img src="assets/app-terminal.png" width="62"><span style="font-family:ui-monospace,Menlo">sk-demo-8Kd2x…3f9a</span></div>`, seven.cam);
  T.fromTo(raw, { x: 1900, y: -160, rotation: 24, scale: 1 }, { x: 1420, y: p.at + 60, rotation: -3, duration: 0.55, ease: "power3.out" }, 37.35);
  T.to(raw, { scale: 0.5, x: 1330, y: p.at + 115 * BIG, rotation: 0, opacity: 0, duration: 0.24, ease: "power2.in" }, 37.98);
  number(p, ["lunch", "link", "git", "milk"], 37);
  number(p, ["key", "lunch", "link", "git", "milk"], 38.05);
  number(p, ["lunch", "link", "git", "milk"], 39.6);
  T.to(rest, { y: 0, duration: 0.3 }, 38.05);
  T.to(r, { opacity: 1, duration: 0.15 }, 38.2);
  select(r, 38.2);
  cue("hide", 38.25);
  sayIn(b, 38.45, 0.04);
  const s = r.querySelector(".s"), left = { n: 10 };
  T.to(left, { n: 0, duration: 0.85, ease: "power1.in" }, 38.6);
  painters.push(() => (s.textContent = `${WORDS.terminal} · ${WORDS.left(Math.max(1, Math.ceil(left.n)))}`));
  for (let i = 0; i < 9; i++) cue("clock", 38.75 + 0.7 * Math.sqrt(i / 9), 0.6);
  T.to(r, { opacity: 0, filter: "blur(7px)", scaleX: 1.1, duration: 0.3, ease: "power1.in" }, 39.45);
  T.to(rest, { y: -38, duration: 0.4, ease: "power3.inOut" }, 39.6);
  cue("vanish", 39.45);
}

const eight = short("paper", 0, [[WORDS.today, ["lunch", "ticket", "link", "git", "milk"]]], 40);
{
  wipe(seven, eight, 40, { x: 300, y: 1500, r: -50 });
  loops(eight, "#16181d", 0.035);
  eight.cam.append(eight.panel);
  const p = eight.panel, r = p.rows.ticket, rest = ["link", "git", "milk"].map(i => p.rows[i]);
  const a = say(WORDS.mistake, 90, 270, 860, eight.cam, LANG === "it" ? 132 : 150), b = say(WORDS.back, 90, 390, 860, eight.cam, 170);
  const k = px(keys(["⌫"], eight.cam), { left: 96, top: 680 }), z = px(keys(["⌘", "Z"], eight.cam), { left: 96, top: 640 });
  gsap.set([k, z], { scale: 1.35, transformOrigin: "0 0" });
  sayIn(a, 40.7);
  choose(p, ["ticket"], [40.8], DARK);
  keysIn(k, 40.75);
  press(k.children[0], 41.25);
  r.style.zIndex = 2;
  T.to(r, { x: 420, y: 220, rotation: 38, opacity: 0, duration: 0.45, ease: "power2.in" }, 41.27);
  T.to(rest, { y: -38, duration: 0.3 }, 41.4);
  number(p, ["lunch", "link", "git", "milk"], 41.4);
  number(p, ["lunch", "ticket", "link", "git", "milk"], 42.27);
  const foot = p.foot.querySelectorAll("span"), gone = el("", `<span style="color:var(--title)">${WORDS.deleted}</span><b style="font-weight:500;color:#4aa3ff">${WORDS.undo}</b>`, p.foot);
  px(gone, { position: "absolute", left: 0, top: 0, opacity: 0 });
  T.set(foot, { opacity: 0 }, 41.3);
  T.set(gone, { opacity: 1 }, 41.3);
  cue("fall", 41.3, 0.6);
  keysOut(k, 41.5);
  sayOut(a, 41.75);
  sayIn(b, 42);
  b.style.color = "#e4570f";
  keysIn(z, 41.75);
  press(z.children[0], 42.25);
  press(z.children[1], 42.25);
  T.to(rest, { y: 0, duration: 0.25 }, 42.27);
  T.to(r, { x: 0, y: 0, rotation: 0, opacity: 1, duration: 0.5, ease: "back.out(1.3)" }, 42.27);
  T.set(gone, { opacity: 0 }, 42.27);
  T.set(foot, { opacity: 1 }, 42.27);
  cue("back", 42.3);
}

// MARK: 6. What it weighs

const nine = scene("ink");
{
  wipe(eight, nine, 43.25, { x: 1500, y: 1500 });
  const c = document.createElement("canvas"), D = 2;
  px(c, { position: "absolute", left: 0, top: 0, width: "1920px", height: "1080px" });
  c.width = 1920 * D;
  c.height = 1080 * D;
  nine.cam.append(c);
  const g = c.getContext("2d"), W = 1920 / 37, H = 1080 / 27, v = { n: 0, dim: 0, in: 0 };
  // 37 by 27 is 999. Out of the middle, each a little later than the one before.
  const all = Array.from({ length: 999 }, (_, i) => {
    const x = (i % 37 + 0.5) * W, y = (Math.floor(i / 37) + 0.5) * H;
    return { x, y, far: Math.hypot(x - 960, (y - 540) * 1.3), tint: ["#fff", "#cfd5e0", "#ff8f42", "#aab3c4"][Math.floor(Math.abs(Math.sin(i * 12.9898) * 43758.5453) % 4)] };
  }).sort((a, b) => a.far - b.far);
  T.to(v, { n: 999, duration: 1.2, ease: "power1.inOut" }, 43.95);
  T.to(v, { dim: 1, duration: 0.5, ease: "none" }, 44.1);
  T.to(v, { in: 1, duration: 0.7, ease: "power3.in" }, 47.1);
  painters.push(now => {
    if (now < 43 || now > 48.2) return;
    g.setTransform(D, 0, 0, D, 0, 0);
    g.clearRect(0, 0, 1920, 1080);
    all.forEach((e, i) => {
      const age = Math.min(1, Math.max(0, (v.n - i) / 60));
      if (!age) return;
      const pull = Math.min(1, v.in * (1.35 - e.far / 3400)), k = (1 - (1 - age) ** 3) * (1 - pull * 0.75);
      const x = e.x + (960 - e.x) * pull, y = e.y + (540 - e.y) * pull;
      g.globalAlpha = age * (1 - v.dim * 0.8 * (1 - v.in));
      g.fillStyle = e.tint;
      g.beginPath();
      g.roundRect(x - 11 * k, y - 13 * k, 22 * k, 26 * k, 5 * k);
      g.moveTo(x + 2.8 * k, y - 7 * k);
      g.arc(x, y - 7 * k, 2.8 * k, 0, 7);
      g.fill("evenodd");
    });
  });
  const a = say(`999 ${WORDS.clips}`, 0, 250, 1920, nine.cam, 230), b = say(`28 MB`, 0, 480, 1920, nine.cam, 330), d = say(WORDS.memory, 0, 800, 1920, nine.cam, 110);
  for (const e of [a, b, d]) e.style.textAlign = "center";
  b.style.color = "#ff8f42";
  const num = a.words[0];
  num.style.fontVariantNumeric = "tabular-nums";
  T.to(a.words, { y: 0, duration: 0.5, ease: "expo.out", stagger: 0.05 }, 44);
  painters.push(() => (num.textContent = Math.round(v.n)));
  gsap.set(a, { y: 170 });
  T.to(a, { y: -90, scale: 0.5, transformOrigin: "960px 120px", duration: 0.5, ease: "power3.inOut" }, 45.3);
  T.to(b.words, { y: 0, duration: 0.6, ease: "expo.out", stagger: 0.06 }, 45.5);
  T.to(d.words, { y: 0, duration: 0.6, ease: "expo.out", stagger: 0.06 }, 45.7);
  b.style.top = "330px";
  d.style.top = "680px";
  const note = px(el("small", WORDS.measured, nine.cam), { position: "absolute", left: 0, top: "985px", width: "1920px", textAlign: "center", fontSize: "26px", color: "#c3c9d4", opacity: 0 });
  T.to(note, { opacity: 1, duration: 0.4 }, 45.8);
  cue("rain", 44);
  cue("boom", 45.5);
  sayOut(a, 47);
  sayOut(b, 47);
  sayOut(d, 47);
  T.to(note, { opacity: 0, duration: 0.2 }, 47);
}

// MARK: 7. The end

const ten = scene("paper");
{
  wipe(nine, ten, 47.45, { x: 960, y: 560, s: 0.05, r: 0 });
  const r = rig(ten.cam, 1100);
  Object.assign(r.v, { l: 1, r: 1, f: 1, gate: 1 });
  gsap.set(r, { transformOrigin: "550px 550px" });
  T.fromTo(r, { x: 410, y: -10, scale: 0.3 }, { x: 410, y: -10, scale: 0.92, duration: 0.7, ease: "back.out(1.3)" }, 48);
  T.to(r.v, { gate: 0, duration: 0.1, ease: "power2.in" }, 48.42);
  r.swing(48.1, 8);
  r.swing(48.5, -7);
  cue("latch", 48.5, 1.2);
  T.to(r.v, { tile: 1, duration: 0.4, ease: "power1.inOut" }, 48.85);
  T.to(r, { x: 455 - 550, scale: 0.47, y: 540 - 550, duration: 0.75, ease: "power4.inOut" }, 48.8);
  const name = say("Copylatch", 760, 300, 1200, ten.cam, 214), line = say(WORDS.free, 772, 535, 1100, ten.cam, 64);
  sayIn(name, 49.2);
  sayIn(line, 49.4, 0.04);
  const url = px(el("small", "copylatch.antoniocogo.com", ten.cam), { position: "absolute", left: "770px", top: "642px", padding: "18px 34px", borderRadius: "20px", background: "linear-gradient(#ff8f42,#ee5a14)", color: "#16181d", fontWeight: 700, fontSize: "42px" });
  T.fromTo(url, { opacity: 0, y: 40 }, { opacity: 1, y: 0, duration: 0.6, ease: "back.out(1.6)" }, 49.6);
  const more = px(el("small", `${WORDS.mac} · ${WORDS.local}`, ten.cam), { position: "absolute", left: "774px", top: "760px", fontSize: "32px", color: "#4d5462", opacity: 0 });
  T.to(more, { opacity: 1, duration: 0.6 }, 49.9);
  drift(ten, 49.6, 4);
  cue("chord", 49.5);
}

// MARK: Playing it

window.FILM = { length: 53.5, cues };
window.seek = t => {
  T.time(t, false);
  for (const p of painters) p(t);
};
await document.fonts.load("700 100px Archivo");
await Promise.all([...document.images].map(i => i.decode().catch(() => {})));
// The first time, in order: each move starts from where the one before it ended.
for (let t = 0; t < 54; t += 0.05) seek(t);
seek(0);
window.ready = true;

// In a browser it plays by itself: ?t=12 stops at a moment.
if (!window.RENDER) {
  const at = new URLSearchParams(location.search).get("t"), began = performance.now();
  if (at) seek(+at);
  else (function play() {
    seek(((performance.now() - began) / 1000) % FILM.length);
    requestAnimationFrame(play);
  })();
}
