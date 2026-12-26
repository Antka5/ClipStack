// The pictures of the web page, one for each `shot`. pictures.mjs saves them, without a background.
const shot = (name, width, height) => px(Object.assign(el("shot", "", document.body), { id: name }), { width, height });
const at = (e, left, top, transform = "") => px(e, { left, top, transform });
const choose = row => {
  row.querySelector(".on").style.opacity = 1;
  for (const e of row.querySelectorAll(".t,.s,.k")) e.style.color = "#fff";
};
const facts = (name, more = []) => [[WORDS.app, name], [WORDS.copied, WORDS.when], ...more];

// The panel with its preview, in the two looks.
for (const look of ["bright", "dark"]) {
  const s = shot(look === "dark" ? "panel-dark" : "panel-light", 780, 430);
  const p = at(panel(look, [[WORDS.pinned, ["team"]], [WORDS.today, ["ticket", "link", "color", "git", "file"]]], HINTS, s), 36, 14);
  choose(p.rows.ticket);
  const pic = `<div style="transform:scale(.6526);transform-origin:0 0">${ticket()}</div>`;
  at(preview(look, pic, 140, facts("Mail", [[WORDS.dims, "760 × 428"], [WORDS.size, "44 KB"]]), [WORDS.bPin, WORDS.bSave, WORDS.bText], s), 464, 14);
}

// A screenshot, and the word that finds it.
{
  const s = shot("find", 640, 600);
  const t = at(el("", ticket(), s), 40, 40, "rotate(-3deg)");
  px(t, { transformOrigin: "0 100%", width: 494, height: 278 });
  px(t.firstChild, { transform: "scale(1.3)", borderRadius: "12px", boxShadow: "0 20px 40px #0007" });
  const word = t.querySelector(".n1");
  px(el("", "", t.firstChild), { left: word.offsetLeft - 6, top: word.offsetTop - 3, width: word.offsetWidth + 12, height: word.offsetHeight + 6, borderRadius: "5px", boxShadow: "inset 0 0 0 1.5px #f4691f", background: "#ff8f4255" });
  const p = at(panel("bright", [[WORDS.today, ["ticket"]]], HINTS, s), 184, 304);
  choose(p.rows.ticket);
  p.field.querySelector(".hint").remove();
  p.field.querySelector(".txt").textContent = WORDS.query;
}

// Three clips chosen, and the form they fill in.
{
  const s = shot("one-by-one", 544, 470), ids = ["name", "email", "code"];
  const w = at(windowOf(WORDS.form, 940, 690, s), 36, 20, "scale(.5)");
  w.style.transformOrigin = "0 0";
  px(el("", WORDS.booking, w), { position: "absolute", left: 48, top: 96, font: "700 46px system-ui", letterSpacing: "-.02em" });
  WORDS.labels.forEach((label, i) => {
    const y = 180 + i * 134;
    px(el("", label, w), { position: "absolute", left: 50, top: y, font: "500 24px/30px system-ui", color: "#6b6f7a" });
    const f = px(el("input", `<div class="ring"></div>${i < 2 ? CLIPS[ids[i]].t : ""}`, w), { top: y + 38 });
    if (i === 2) f.firstChild.style.opacity = 1;
  });
  const list = el("preview dark", `<div style="position:absolute;left:12px;top:12px;font-weight:700">${WORDS.selected(3)}</div>` +
    ids.map((id, i) => `<div style="position:absolute;left:12px;top:${34 + i * 20}px;font-size:12px"><span style="color:var(--soft);margin-right:12px">${i + 1}</span>${CLIPS[id].t}</div>`).join("") +
    `<div class="btns"><span>${WORDS.bCopy}</span><span>${WORDS.bOne}</span><span>${WORDS.bPin}</span></div>`, s);
  at(list, 236, 282).style.height = "136px";
}

// A key, as the list shows it.
{
  const s = shot("key", 500, 440);
  choose(at(panel("dark", [[WORDS.today, ["key", "lunch", "link", "git", "milk", "file"]]], HINTS, s), 40, 20).rows.key);
}
