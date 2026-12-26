#!/usr/bin/env python3
"""Shows where the main thread spends the time of one scenario of the speed test.

    python3 scripts/flame.py search

Writes a page to open in a browser. Each block is a function, as wide as its time, above those
that it calls. Ours are blue. Only the steps that `--speed` measures are in it."""

import html, os, re, subprocess, sys
from pathlib import Path

LINE = re.compile(r"^([ +!:|]*)(\d+) (.*?)(?:  \(in ([^)]*)\).*)?$")
# Where a thread sleeps.
ASLEEP = re.compile(r"mach_msg\w*_trap|__psynch_\w+|__workq_kernreturn|kevent\w*|__semwait_signal|semaphore_\w+|__select|__ulock_wait2?")
STYLE = """<!doctype html><meta charset="utf-8"><style>body{font:11px Menlo;margin:8px;color-scheme:light dark}section{display:flex}
div{min-width:0}p{margin:0 1px 1px 0;padding:2px 3px;background:#8884;overflow:hidden;white-space:nowrap;border-radius:2px}
.ours{background:#257de0;color:#fff}p:hover{outline:1px solid}</style>"""


def look(scenario):
    """What `sample` saw while the test went over the scenario again and again."""
    # The program looks for its flags in every word: a wrong one could start another test.
    known = re.findall(r'^    limit\("(\w+)"', Path("crates/app/src/selftest/speed.rs").read_text(), re.M)
    if scenario not in known:
        sys.exit(f"there is no scenario called {scenario}: {', '.join(known)}")
    out = Path("target/flame")
    symbols = {"CARGO_PROFILE_RELEASE_STRIP": "false", "CARGO_PROFILE_RELEASE_DEBUG": "1"}
    build = ["cargo", "build", "--release", "-p", "copylatch", "--features", "self-test", "--target-dir", out]
    subprocess.run(build, env=os.environ | symbols, check=True)
    test = [out / "release/copylatch", "--self-test", "--speed", "--unjudged", "--only", scenario, "--again", "4"]
    seen = out / f"{scenario}.txt"
    # Never those of another time.
    seen.unlink(missing_ok=True)
    with subprocess.Popen(test) as program:
        looked = subprocess.run(["/usr/bin/sample", str(program.pid), "600", "1", "-mayDie", "-file", seen], stdout=subprocess.DEVNULL)
    if program.returncode:
        sys.exit(f"the test failed: {program.returncode}")
    if looked.returncode or not seen.exists():
        sys.exit(f"`sample` failed: {looked.returncode}")
    with open(seen, errors="replace") as text:
        return subprocess.run(["/usr/bin/c++filt"], stdin=text, capture_output=True, text=True, check=True).stdout


def tree(text):
    """The measured steps, as [name, library, samples, inside]. What sleeps does not count."""
    root, above = ["all", "", 0, []], []
    for line in text.split("Call graph:")[1].split("Total number in stack")[0].splitlines():
        if not (m := LINE.match(line)):
            continue
        depth, node = len(m[1]), [re.sub(r"::h[0-9a-f]{16}$", "", m[3]), m[4] or "", int(m[2]), []]
        while above and above[-1][0] >= depth:
            above.pop()
        if above:
            above[-1][1][3].append(node)
        if node[0].endswith("::measured"):
            root[3].append(node)
        above.append((depth, node))
    root[2] = sum(n[2] for n in root[3])
    return awake(root)


def awake(node):
    name, library, samples, inside = node
    together = {}
    for n in inside:
        if not ASLEEP.fullmatch(n[0]):
            # `sample` keeps the same function apart for each line it is called from.
            same = together.setdefault((n[0], n[1]), [n[0], n[1], 0, []])
            same[2] += n[2]
            same[3] += n[3]
    asleep = sum(n[2] for n in inside) - sum(n[2] for n in together.values())
    left = [awake(n) for n in together.values()]
    deeper = sum(n[2] for n in together.values()) - sum(n[2] for n in left)
    return [name, library, samples - asleep - deeper, left]


def draw(node, whole):
    name, library, samples, inside = node
    wide = sorted((n for n in inside if n[2] > whole / 400), key=lambda n: -n[2])
    rest = samples - sum(n[2] for n in wide)
    said = html.escape(f"{100 * samples / whole:.1f}% {name} · {library}")
    ours = "ours" if library == "copylatch" else ""
    return (f'<div style="flex:{samples}"><p class="{ours}" title="{said}">{said}</p><section>'
            + "".join(draw(n, whole) for n in wide) + f'<i style="flex:{rest}"></i></section></div>')


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    os.chdir(Path(__file__).parent.parent)
    seen = tree(look(sys.argv[1]))
    if not seen[2]:
        sys.exit("nothing was seen of it: it is too short")
    page = Path(f"target/flame/{sys.argv[1]}.html").resolve()
    page.write_text(STYLE + draw(seen, seen[2]))
    print(f"{seen[2]} samples of a millisecond: {page}")
