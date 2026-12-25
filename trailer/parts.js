// The parts of the film: the panel, the tags, the keys, the windows.
const el = (cls, html = "", parent) => {
  const e = document.createElement("div");
  e.className = cls;
  e.innerHTML = html;
  parent?.append(e);
  return e;
};
const px = (e, o) => {
  for (const [k, v] of Object.entries(o)) e.style[k] = typeof v === "number" && !["opacity", "fontWeight"].includes(k) ? v + "px" : v;
  return e;
};
const sym = (name, x, y, w, h, color = "") =>
  `<i class="sym" style="--m:url(assets/sym-${name}.png);left:${x}px;top:${y}px;width:${w}px;height:${h}px;${color && "background:" + color}"></i>`;

function ticket() {
  const [kind, day, trip, ...names] = WORDS.ticket;
  const t = (s, x, y, size, weight, color, cls = "") =>
    `<span class="${cls}" style="left:${x}px;top:${y}px;font:${weight} ${size}px/1.2 system-ui;color:${color}">${s}</span>`;
  return `<div class="ticket"><div style="left:0;top:0;width:380px;height:50px;background:#c2410c"></div>` +
    t(kind, 20, 12, 21, 700, "#fff") + `<span style="right:32px;top:14px;font:500 18px/1.2 system-ui;color:#fff">${day}</span>` +
    t(trip, 20, 68, 28, 700, "#1c1917") + `<div style="left:20px;top:115px;width:340px;height:1.5px;background:#e7d5bc"></div>` +
    names.map((n, i) => t(n, [20, 150, 270][i], 131, 16, 400, "#78716c", "n" + i) +
      t(["19:20", "7", "31 A"][i], [20, 150, 270][i], 153, 28, 700, "#1c1917", "v" + i)).join("") + `</div>`;
}

/// The clips of the film. `tile` is what stands in front of the text.
const app = name => `background-image:url(assets/app-${name}.png)`;
const CLIPS = {
  team: { tile: app("notes"), t: WORDS.team, s: `${WORDS.notes} · ${WORDS.now}` },
  lunch: { tile: app("mail"), t: WORDS.lunch, s: `Mail · ${WORDS.now}` },
  link: { tile: app("safari"), t: "https://example.com/articles/clipboard", s: `Safari · ${WORDS.now}` },
  color: { tile: "background:#ff8800", t: "#FF8800", s: `${WORDS.notes} · ${WORDS.now}` },
  ticket: { tile: "", t: `${WORDS.image} 760 × 428`, s: `Mail · ${WORDS.now}`, ticket: true },
  file: { tile: app("pdf") + ";background-size:100%", t: WORDS.report, s: `Finder · ${WORDS.now}` },
  git: { tile: app("terminal"), t: 'git commit -m "First release"', s: `${WORDS.terminal} · ${WORDS.now}` },
  milk: { tile: app("notes"), t: WORDS.milk, s: `${WORDS.notes} · ${WORDS.now}` },
  name: { tile: app("contacts"), t: "Anna Rossi", s: `${WORDS.contacts} · ${WORDS.now}` },
  email: { tile: app("mail"), t: "anna.rossi@example.com", s: `Mail · ${WORDS.now}` },
  code: { tile: app("notes"), t: "K7Q-4RT-92", s: `${WORDS.notes} · ${WORDS.now}` },
  iban: { tile: app("notes"), t: "NL91 ABNA 0417 1643 00", s: `${WORDS.notes} · ${WORDS.now}` },
  green: { tile: "background:#34c759", t: "#34C759", s: `${WORDS.notes} · ${WORDS.now}` },
  sky: { tile: "background:#5ac8fa", t: "#5AC8FA", s: `Safari · ${WORDS.now}` },
  pink: { tile: "background:#ff375f", t: "#FF375F", s: `Safari · ${WORDS.now}` },
  key: { tile: "key", t: "••••••••3f9a", s: `${WORDS.terminal} · ${WORDS.left(10)}` },
};

function row(id, key, parent) {
  const c = CLIPS[id];
  const tile = c.tile === "key" ? `<div class="tile" style="background:var(--tile)">${sym("key", 8.8, 6, 10.4, 16)}</div>`
    : c.ticket ? `<div class="tile" style="overflow:hidden"><div style="position:absolute;left:-10px;top:0;transform:scale(.131);transform-origin:0 0">${ticket()}</div></div>`
    : `<div class="tile" style="${c.tile}"></div>`;
  const e = el("row", `<div class="on"></div>${tile}<div class="t">${c.t}</div><div class="s">${c.s}</div><div class="k">${key ? "⌘" + key : ""}</div><div class="badge"></div>`, parent);
  e.id_ = id;
  return e;
}

/// The heights of the app: a row is 38 points, a title of a section 28.
function panel(theme, sections, hints, parent) {
  const p = el(`panel ${theme}`, "", parent);
  p.field = el("field", sym("magnifyingglass", 13, 6, 13, 13, "var(--soft)") + sym("calendar", 378, 6.5, 13.5, 12, "var(--soft)") +
    `<div class="hint">${WORDS.search}</div><div class="typed"><span class="txt"></span><i class="caret"></i></div>`, p);
  p.chips = el("chips", WORDS.filters.map((f, i) => `<div class="chip ${i ? "" : "on"}">${f}</div>`).join(""), p);
  let y = 68, n = 1;
  p.rows = {};
  p.sects = {};
  for (const [title, ids] of sections) {
    p.sects[title] = px(el("sect", title, p), { top: y + 11 });
    y += 28;
    for (const id of ids) {
      p.rows[id] = px(row(id, n++, p), { top: y });
      p.rows[id].y0 = y;
      y += 38;
    }
  }
  p.tall = Math.max(y + 38, 250);
  p.foot = el("foot", hints.map(h => `<span>${h}</span>`).join("") + sym("pause.circle", 343, 2, 14.5, 14.5) + sym("gearshape", 371, 1.5, 15.5, 15.5), p);
  p.style.height = p.tall + "px";
  return p;
}

function preview(theme, pic, height, facts, buttons, parent) {
  const p = el(`preview ${theme}`, `<div class="pic" style="height:${height}px">${pic}</div>` +
    facts.map(([a, b], i) => `<div class="fact" style="top:${height + 24 + i * 20}px"><span>${a}</span><b>${b}</b></div>`).join("") +
    `<div class="btns">${buttons.map(b => `<span>${b}</span>`).join("")}</div>`, parent);
  p.style.height = height + 24 + facts.length * 20 + 42 + "px";
  return p;
}

const HINTS = [`↩ ${WORDS.copy}`, `⇧↩ ${WORDS.plain}`, `⌘P ${WORDS.pinKey}`];

function tag(html, parent) {
  const t = el("tag", `<div class="body">${html}</div>`, parent);
  t.body = t.firstChild;
  return t;
}
const TAGS = {
  lunch: `<div class="line"><img src="assets/app-mail.png" width="62">${WORDS.lunch}</div>`,
  link: `<div class="line"><img src="assets/app-safari.png" width="62">example.com/articles</div>`,
  color: `<div class="swatch" style="background:#ff8800"></div>#FF8800`,
  git: `<div class="line"><img src="assets/app-terminal.png" width="62">git commit -m "First release"</div>`,
  ticket: `<div style="border-radius:14px;overflow:hidden">${ticket()}</div>`,
  code: `<div class="line"><img src="assets/app-notes.png" width="62">K7Q-4RT-92</div>`,
  file: `<div class="line"><img src="assets/app-pdf.png" width="70">${WORDS.report}</div>`,
  name: `<div class="line"><img src="assets/app-contacts.png" width="62">Anna Rossi</div>`,
};

function keys(list, parent, light) {
  return el("keys" + (light ? " light" : ""), list.map(k => `<div class="key">${k}</div>`).join(""), parent);
}

/// A caption whose words come up from behind a line.
function say(text, x, y, width, parent, size) {
  const s = px(el("say", text.split(" ").map(w => `<span class="w"><span>${w}</span></span>`).join(" "), parent), { left: x, top: y, width });
  if (size) s.style.fontSize = size + "px";
  s.words = s.querySelectorAll(".w > span");
  return s;
}

function windowOf(title, w, h, parent) {
  return px(el("win", `<div class="bar"><i style="background:#ff5f57"></i><i style="background:#febc2e"></i><i style="background:#28c840"></i><b>${title}</b></div>`, parent), { width: w, height: h });
}

/// The menu bar icon of the app, as `menu_icon` in views.rs draws it. The gate opens inwards.
function clipIcon(size) {
  const rad = d => d * Math.PI / 180, from = ([x, y], l, a) => [x + l * Math.cos(rad(a - 35)), y - l * Math.sin(rad(a - 35))];
  const wide = from([9, 9], 2.75, 90), narrow = from([9, 9], 3.85, 270), S = 9.6;
  const a = from(wide, 4.1, -S), b = from(wide, 4.1, 180 + S), c = from(narrow, 3, 180 + S), hinge = from(narrow, 3, -S), tip = from(hinge, 4, 90 - S);
  return `<svg width="${size}" height="${size}" viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
    <path d="M${a}A4.1 4.1 0 1 0 ${b}L${c}A3 3 0 0 0 ${hinge}"/><path class="gate" data-hinge="${hinge}" d="M${hinge}L${tip}"/></svg>`;
}

function menubar(parent) {
  const m = el("menubar", `${sym("apple.logo", 34, 13, 20, 24)}<b style="left:84px;font-weight:700">Finder</b>`, parent);
  let x = 190;
  for (const w of WORDS.menus) {
    px(el("", w, m), { left: x });
    x += w.length * 13 + 42;
  }
  px(el("", WORDS.clock, m), { right: 30, whiteSpace: "pre" });
  m.insertAdjacentHTML("beforeend", sym("switch.2", 1600, 14, 26, 24) + sym("wifi", 1540, 15, 30, 22));
  m.icon = px(el("", clipIcon(36), m), { left: 1476, top: 8, height: 36, lineHeight: "0" });
  m.count = px(el("", "", m), { left: 1446, fontVariantNumeric: "tabular-nums" });
  return m;
}

const CURSOR = `<svg viewBox="0 0 23 32" width="46" height="64"><path d="M2 2v22.5l5.3-5 3.4 8 3.6-1.5-3.4-7.8h7.4z" fill="#000" stroke="#fff" stroke-width="1.7" stroke-linejoin="round"/></svg>`;
