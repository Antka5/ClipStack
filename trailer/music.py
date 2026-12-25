"""The music and the sounds of the film, from the times that render.mjs wrote.

    python3 music.py en      reads out/cues-en.json, writes out/sound-en.wav

120 beats a minute, in D major. Copylatch's own sounds are in it: the latch of the app
is also the snare."""
import json, sys
from pathlib import Path
import numpy as np
from scipy.io import wavfile
from scipy.signal import butter, fftconvolve, resample_poly, sosfilt

HERE = Path(__file__).parent
SR = 48000
film = json.loads((HERE / f"out/cues-{sys.argv[1]}.json").read_text())
N = int(film["length"] * SR)
rng = np.random.default_rng(7)
hz = lambda midi: 440 * 2 ** ((midi - 69) / 12)
time = lambda d: np.arange(int(d * SR)) / SR
band = lambda x, lo, hi: sosfilt(butter(2, [lo, hi], "bandpass", fs=SR, output="sos"), x)
low = lambda x, f, n=2: sosfilt(butter(n, f, "lowpass", fs=SR, output="sos"), x)
high = lambda x, f: sosfilt(butter(2, f, "highpass", fs=SR, output="sos"), x)


class Bus:
    def __init__(self):
        self.out = np.zeros((2, N + SR * 8))

    def add(self, x, t, gain=1.0, pan=0.0):
        i = int(t * SR)
        if i < 0:
            x, i = x[..., -i:], 0
        x = np.atleast_2d(x)
        sides = np.array([[np.cos((pan + 1) * np.pi / 4)], [np.sin((pan + 1) * np.pi / 4)]]) * 1.414
        self.out[:, i : i + x.shape[1]] += gain * x * sides


def app_sound(name):
    rate, x = wavfile.read(HERE / f"../crates/app/resources/sounds/{name}.wav")
    x = x.astype(float) / np.iinfo(x.dtype).max
    if x.ndim > 1:
        x = x.mean(1)
    x = resample_poly(x, SR, rate)
    return x / np.abs(x).max()


def mallet(note, d=0.9, bright=1.0):
    """A soft wooden bar: the note, its fourth harmonic for a moment, a touch of noise."""
    t, f = time(d), hz(note)
    x = np.sin(2 * np.pi * f * t) * np.exp(-5.5 * t) + 0.35 * bright * np.sin(2 * np.pi * f * 3.93 * t) * np.exp(-22 * t)
    x += 0.12 * bright * np.sin(2 * np.pi * f * 9.2 * t) * np.exp(-60 * t)
    return x * np.minimum(1, t / 0.002)


def pad(notes, d, cut):
    t = time(d)
    x = np.zeros((2, len(t)))
    for n in notes:
        for side in (0, 1):
            for cents in (-7, 4 + 5 * side):
                f = hz(n + cents / 100)
                p = (f * t + rng.random()) % 1
                x[side] += 2 * p - 1
    x = low(x, cut, 3) / len(notes)
    return x * np.minimum(1, t / 0.25) * np.minimum(1, (d - t) / 0.35)


def bass(note, d):
    t = time(d)
    x = np.sin(2 * np.pi * hz(note) * t) + 0.5 * low(2 * ((hz(note) * t) % 1) - 1, 420)
    return np.tanh(1.4 * x) * np.minimum(1, t / 0.006) * np.minimum(1, (d - t) / 0.05)


def kick():
    t = time(0.34)
    return np.sin(2 * np.pi * (46 * t + 62 / 32 * (1 - np.exp(-32 * t)))) * np.exp(-9 * t) + 0.15 * high(rng.standard_normal(len(t)), 2500) * np.exp(-300 * t)


def hat(d=0.05):
    t = time(d * 4)
    return high(rng.standard_normal(len(t)), 8200) * np.exp(-t / d * 1.6)


def sweep(d, a, b, peak=0.72):
    """Air that moves: noise through a band that slides from a to b."""
    t = time(d)
    x, out = rng.standard_normal(len(t)), np.zeros(len(t))
    for k in range(12):
        f = a * (b / a) ** (k / 11)
        w = np.exp(-(((t / d) - k / 11) ** 2) / 0.008)
        out += band(x, f * 0.75, f * 1.33) * w
    p = t / d
    return out * np.where(p < peak, (p / peak) ** 2.2, np.exp(-(p - peak) * 14))


def glide(d, a, b, calm=5):
    t = time(d)
    f = a * (b / a) ** (t / d)
    return np.sin(2 * np.pi * np.cumsum(f) / SR) * np.exp(-calm * t) * np.minimum(1, t / 0.004)


drums, tune, deep, wet, fx = Bus(), Bus(), Bus(), Bus(), Bus()
latch, chime = app_sound("latch"), app_sound("done")

# MARK: Music
CHORDS = [(38, (62, 66, 69, 73, 76)), (35, (62, 66, 69, 71, 73)), (43, (59, 62, 66, 69, 74)), (45, (61, 64, 66, 69, 71))]
HOOK = [0, 2, 4, 2, 3, 1, 4, 2, 0, 3, 4, 1, 2, 4, 3, 1]
kicks = []
# From, to, and how much of each: drums, hats, bass, arpeggio, pad, brightness of the pad
PARTS = [
    (0.0, 3.0, 0, 0, 0, 0, 0.5, 500),
    (4.75, 6.5, 0, 0, 0, 0, 0.7, 900),
    (7.5, 9.5, 0.0, 0.5, 0.8, 0.8, 1.0, 1500),
    (9.5, 15.5, 1, 0.7, 1, 0.9, 0.8, 1500),
    (15.5, 18.5, 1, 1, 1, 1, 0.8, 1800),
    (18.5, 20.5, 0, 0.4, 0, 0.35, 1.0, 650),
    (20.5, 23.5, 1, 1, 1, 1, 0.8, 1900),
    (23.5, 26.5, 1, 0.7, 1, 0.8, 0.8, 1600),
    (26.5, 31.5, 1, 1, 1, 1, 0.9, 2100),
    (31.5, 43.5, 1, 1.1, 1, 1.1, 1.0, 2600),
    (43.5, 45.5, 0, 0.5, 0, 0.6, 0.9, 900),
    (45.5, 47.5, 1, 1, 1, 1, 1.0, 2600),
]
for a, b, d, h, l, m, p, cut in PARTS:
    # The chords change every two seconds, wherever a part begins.
    t = a
    while t < b - 1e-6:
        end = min(b, (int(t / 2 + 1e-6) + 1) * 2)
        root, notes = CHORDS[int(t / 2 + 1e-6) % 4]
        wide = pad([n - 12 if i == 4 else n for i, n in enumerate(notes)], end - t + 0.3, cut)
        tune.add(wide, t, 0.085 * p)
        wet.add(wide, t, 0.05 * p)
        t = end
    for i in range(round(a * 8), round(b * 8)):
        t, beat, step = i / 8, i / 4, i % 16
        root, notes = CHORDS[int(t / 2) % 4]
        if d and step % 4 == 0:
            kicks.append(t)
            drums.add(kick(), t, 0.52 * d)
        if d and step % 8 == 4:
            drums.add(latch, t, 0.34 * d, 0.08)
            drums.add(band(rng.standard_normal(6000), 1100, 5200) * np.exp(-time(0.125) * 34), t, 0.1 * d)
        if h and step % 2 == 0:
            drums.add(hat(0.05 if step % 4 == 2 else 0.02), t, h * (0.085 if step % 4 == 2 else 0.035), 0.2)
        elif h > 0.6:
            drums.add(hat(0.015), t, h * 0.022, -0.3)
        if l and step in (0, 3, 6, 10, 12):
            deep.add(bass(root - 0 if root > 40 else root, 0.2 if step != 6 else 0.36), t, 0.15 * l)
        if m and (step % 2 == 0 or step in (3, 7, 11, 13)):
            n = notes[HOOK[step]] + (12 if step in (4, 10, 14) else 0)
            x = mallet(n, 0.7)
            pan = 0.45 * np.sin(i * 1.7)
            g = 0.085 * m * (1.15 if step % 4 == 0 else 0.8)
            tune.add(x, t, g, pan)
            wet.add(x, t, g * 0.55, pan)
            for echo in (1, 2):
                tune.add(x, t + 0.375 * echo, g * 0.3**echo, -pan)

# Up to what matters, and the last chord.
for t, d, g in ((6.5, 1.7, 0.16), (9.5, 0.9, 0.1), (20.5, 1.2, 0.12), (45.5, 1.8, 0.2), (48.5, 1.3, 0.2)):
    x = sweep(d, 300, 7000, 0.97)
    fx.add(x, t - d * 0.97, g)
    wet.add(x, t - d * 0.97, g * 0.4)

# MARK: Sounds
PENTA = [62, 64, 66, 69, 71, 74, 76, 78, 81, 83, 86]


def both(x, t, gain, pan=0.0, room=0.35):
    fx.add(x, t, gain, pan)
    wet.add(x, t, gain * room, pan)


def click(t, gain, bright=1.0):
    n = time(0.05)
    x = band(rng.standard_normal(len(n)), 1300, 6500 * bright) * np.exp(-n * 190)
    x += 0.8 * np.sin(2 * np.pi * (170 + 20 * rng.random()) * n) * np.exp(-n * 85)
    fx.add(x, t, gain, 0.1 * rng.standard_normal())


for c in film["cues"]:
    name, t, g = c["name"], c["t"], c["gain"]
    k = int(name[-1]) if name[-1].isdigit() else 0
    kind = name.rstrip("0123456789")
    if kind == "key":
        click(t, 0.3 * g)
    elif kind == "type":
        click(t, 0.17 * g, 1.2)
    elif kind == "tag":
        both(mallet(PENTA[k + (0 if t < 4 else 5)], 1.1), t, 0.26 * g, 0.5 * (-1) ** k)
        click(t, 0.12 * g)
    elif kind == "fall":
        both(glide(0.8, 620, 90, 3), t, 0.12 * g)
        both(sweep(0.8, 3000, 250, 0.3), t, 0.16 * g)
    elif kind == "whoosh":
        x = sweep(0.8, 260, 3800)
        both(x, t - 0.8 * 0.72 + 0.1, 0.24 * g)
    elif kind == "gate":
        both(latch, t, 0.16 * g)
    elif kind == "latch":
        both(latch, t, 0.8 * g)
        fx.add(kick(), t, 0.5 * g)
    elif kind == "chord":
        for i, n in enumerate((50, 57, 62, 66, 69, 73, 76, 81)):
            both(mallet(n, 3.0, 0.7) * np.exp(-time(3.0) * 0.1), t + i * 0.022, 0.15, (i - 3.5) / 6, 0.7)
        if t > 40:
            x = pad((50, 57, 62, 66, 69, 73, 76), 3.6, 1500) * np.exp(-time(3.6) * 1.0)
            tune.add(x, t, 0.16)
            wet.add(x, t, 0.2)
            deep.add(bass(38, 2.6) * np.exp(-time(2.6) * 1.6), t, 0.3)
    elif kind == "open":
        both(sweep(0.3, 700, 4500, 0.5), t - 0.08, 0.14 * g)
        for i, n in enumerate((62, 69, 74)):
            both(mallet(n, 1.0), t + i * 0.035, 0.16 * g, (i - 1) * 0.3)
    elif kind == "tick":
        click(t, 0.12 * g, 1.3)
        both(mallet(86, 0.3), t, 0.045 * g)
    elif kind == "zoom":
        both(sweep(0.9, 180, 1600, 0.6), t, 0.2 * g)
    elif kind == "scan":
        both(mallet(PENTA[8 + k], 0.25), t, 0.075 * g, 0.4 * (k - 1))
    elif kind == "found":
        both(mallet(81, 1.2), t, 0.17 * g)
        both(mallet(86, 1.4), t + 0.09, 0.17 * g)
    elif kind == "pop":
        both(glide(0.12, 380, 900, 22), t, 0.24 * g)
    elif kind == "pick":
        both(mallet((69, 71, 74)[k], 0.9), t, 0.25 * g)
        click(t, 0.22 * g)
    elif kind == "paste":
        both(mallet((69, 74, 78)[k], 1.2), t, 0.27 * g)
        both(glide(0.1, 300, 620, 26), t, 0.2 * g)
    elif kind == "done":
        both(chime, t, 0.42 * g)
    elif kind == "hide":
        for i in range(5):
            both(mallet(90 - 3 * i, 0.15), t + i * 0.03, 0.08 * g, 0.5 - 0.2 * i)
    elif kind == "clock":
        click(t, 0.13 * g, 1.3)
    elif kind == "vanish":
        both(sweep(0.5, 6000, 900, 0.35), t, 0.18 * g)
    elif kind == "back":
        both(glide(0.4, 260, 1040, 6), t, 0.15 * g)
        both(mallet(74, 1.0), t + 0.3, 0.2 * g)
    elif kind == "rain":
        for i in range(70):
            at = 1.35 * (i / 70) ** 0.75
            both(mallet(PENTA[(i * 7) % 11] + 12, 0.25), t + at, 0.035 * g, rng.uniform(-0.9, 0.9))
    elif kind == "boom":
        fx.add(glide(1.6, 120, 36, 2.4), t, 0.5 * g)
        both(app_sound("glass"), t, 0.14 * g)

# MARK: Mix
# The room: noise that dies away, darker as it goes.
t = time(2.2)
room = np.stack([low(high(rng.standard_normal(len(t)), 250), 5200) * np.exp(-t * 3.4) for _ in range(2)])
room /= np.sqrt((room**2).sum(1, keepdims=True))
space = np.stack([fftconvolve(wet.out[s], room[s])[: wet.out.shape[1]] for s in range(2)])
# Everything makes way for the kick.
duck = np.ones(tune.out.shape[1])
dip = 1 - 0.5 * np.exp(-time(0.4) * 11)
for k in kicks:
    i = int(k * SR)
    duck[i : i + len(dip)] = np.minimum(duck[i : i + len(dip)], dip[: len(duck) - i])
mix = drums.out + (tune.out + 0.5 * space) * duck + deep.out * duck + fx.out
mix = high(mix, 28)[:, :N]
mix = np.tanh(mix * 1.25)
mix *= np.minimum(1, np.arange(N) / (0.02 * SR)) * np.minimum(1, (N - np.arange(N)) / (0.8 * SR))
mix *= 0.76 / np.abs(mix).max()
wavfile.write(HERE / f"out/sound-{sys.argv[1]}.wav", SR, (mix.T * 32767).astype(np.int16))
