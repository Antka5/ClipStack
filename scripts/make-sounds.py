"""Synthesize ClipStack's copy sounds. Run python3 scripts/make-sounds.py."""

from math import cos, exp, pi, sin, sqrt, tanh
from pathlib import Path
from random import Random
import struct
import wave

RATE = 44100
OUTPUT = Path(__file__).resolve().parents[1] / "crates/app/resources/sounds"


def modes(track, voices, start=0, attack=0.7, bend=0, glide=12):
    """Each mode has a frequency in Hz, strength and decay time in ms."""
    offset = round(start * RATE / 1000)
    for i in range(offset, len(track)):
        t = (i - offset) * 1000 / RATE
        # Integrate the pitch curve so the glide settles without overshooting.
        phase = 2 * pi * (t + bend * glide * (1 - exp(-t / glide))) / 1000
        track[i] += (1 - exp(-t / attack)) * sum(
            amp * exp(-t / decay) * sin(hz * phase)
            for hz, amp, decay in voices
        )


def brush(track, seed, center, width, gain, decay, start=0, attack=1):
    """Excite a damped resonator with noise for friction and impacts."""
    rng = Random(seed)
    radius = exp(-pi * width / RATE)
    feedback = 2 * radius * cos(2 * pi * center / RATE)
    a = b = 0
    offset = round(start * RATE / 1000)
    for i in range(offset, len(track)):
        t = (i - offset) * 1000 / RATE
        value = feedback * a - radius**2 * b + rng.uniform(-1, 1)
        # A velocity pickup keeps low rumble out of the texture.
        noise = (value - b) * sqrt(1 - radius)
        track[i] += gain * noise * (1 - exp(-t / attack)) * exp(-t / decay)
        b, a = a, value


def maple(x):
    modes(x, [(498, .73, 21), (931, 1, 15), (1726, .48, 8), (2630, .2, 5)],
          bend=.065, glide=4)
    brush(x, 10, 1340, 960, .58, 6)


def drop(x):
    modes(x, [(1280, 1, 31), (2480, .19, 13), (677, .32, 10)],
          attack=2, bend=-.48, glide=17)
    brush(x, 20, 1900, 720, .28, 8)


def paper(x):
    brush(x, 31, 1950, 1150, .8, 24, attack=5)
    brush(x, 32, 3180, 820, .41, 14, start=12, attack=3)
    brush(x, 33, 980, 530, 1, 15, start=33)
    modes(x, [(390, .35, 14), (754, .24, 9)], start=33, bend=.4)


def latch(x):
    for delay, pitch, strength in [(0, 1630, .72), (36, 870, 1)]:
        modes(x, [(pitch, strength, 9), (pitch * 1.71, .47, 6),
                  (442, .45, 13)], start=delay, attack=.35)
        brush(x, 40 + delay, 2340, 1250, .65, 5, start=delay)


def glass(x):
    modes(x, [(1397, 1, 54), (1405, .28, 44), (3264, .36, 23),
              (4890, .11, 9)], attack=1.6)
    brush(x, 50, 2700, 650, .22, 6)


def bubble(x):
    modes(x, [(475, 1, 30), (950, .26, 19), (1490, .18, 8)],
          attack=1.8, bend=1.35, glide=20)
    brush(x, 60, 780, 400, .23, 11)


def duet(x):
    for delay, hz in [(0, 659), (69, 988)]:
        modes(x, [(hz, 1, 47), (hz * 2.003, .26, 25), (hz * 3.1, .1, 12)],
              start=delay, attack=4)


def felt(x):
    modes(x, [(294, .91, 40), (590, .63, 32), (887, .24, 18),
              (1192, .14, 11)], attack=2.2)
    brush(x, 80, 710, 530, .62, 16, attack=2)
    brush(x, 81, 1370, 630, .23, 9)


def pulse(x):
    # Separate the short, bright edge from the low haptic impulse.
    modes(x, [(235, .73, 10), (705, .68, 7), (3530, .55, 2.8),
              (4710, .32, 2)], attack=.24, bend=.14, glide=2)
    brush(x, 90, 4390, 1700, .48, 3, attack=.35)


def prism(x):
    # The sidebands disappear early, leaving a pure sustain.
    for i in range(len(x)):
        t = i * 1000 / RATE
        phase = 2 * pi * 784 * t / 1000
        index = 1.65 * exp(-t / 13)
        x[i] = (1 - exp(-t / 1.3)) * exp(-t / 38) * sin(
            phase + index * sin(3.54 * phase))


def bass(x):
    # Keep the second and third harmonics audible on small speakers.
    modes(x, [(155, .64, 36), (310, .66, 29), (465, .76, 24),
              (775, .6, 16)], attack=2, bend=.55, glide=7)
    brush(x, 100, 5100, 1800, .64, 13, attack=2)


def glide(x):
    # Sweep the air band down into a small tonal stop.
    rng = Random(110)
    radius = exp(-pi * 720 / RATE)
    a = b = 0
    for i in range(len(x)):
        t = i * 1000 / RATE
        center = 1050 + 5000 * exp(-(t / 31)**2)
        v = 2 * radius * cos(2 * pi * center / RATE) * a - radius**2 * b
        v += rng.uniform(-1, 1)
        x[i] = .2 * (v - b) * (1 - exp(-t / 9)) * exp(-(t / 39)**3)
        b, a = a, v
    modes(x, [(1047, .78, 16), (2094, .26, 8)], start=41, attack=1.4)


def link(x):
    for delay, hz in [(0, 440), (51, 587.33)]:
        modes(x, [(hz, 1, 34), (2 * hz, .34, 24), (5 * hz, .36, 16),
                  (7 * hz, .17, 9)], start=delay, attack=2.6)


def shimmer(x):
    # Overlap small grains so the top sparkles without a piercing sustain.
    for delay, hz, level in [(0, 2093, 1), (9, 3136, .59), (17, 2637, .78),
                             (29, 4186, .34), (38, 1568, .83)]:
        modes(x, [(hz, level, 14), (hz * 1.009, level * .4, 9)],
              start=delay, attack=2.8)


def bloom(x):
    # Shorter upper partials close the chord down to a soft pad.
    for hz in (349.23, 440, 523.25, 659.26):
        modes(x, [(hz, .42, 48), (hz * .994, .29, 39),
                  (hz * 3, .19, 17), (hz * 6, .34, 11)], attack=3.5)


def dot(x):
    modes(x, [(1175, 1, 18), (2350, .37, 9), (4700, .18, 5)], attack=1)
    # Quiet, irregular reflections add space without a discrete echo.
    for delay, level in [(11, .13), (17, -.11), (24, .08), (32, .055)]:
        modes(x, [(1175, level, 18)], start=delay, attack=3)


def biquad(samples, b0, b1, b2, a1, a2):
    x1 = x2 = y1 = y2 = 0
    for x in samples:
        y = b0*x + b1*x1 + b2*x2 - a1*y1 - a2*y2
        yield y
        x2, x1, y2, y1 = x1, x, y1, y


def render(sound, ms, smoothing=3):
    x = [0.] * round(ms * RATE / 1000)
    sound(x)
    # Round off impacts and soften the upper edge of the noise bands.
    x = [tanh(.58 * v) for v in x]
    for _ in range(12 if sound is paper else smoothing):
        x = [(a + 2*b + c) / 4 for a, b, c in zip([0] + x, x, x[1:] + [0])]
    window = [min(1, i / 12, max(0, len(x) - 5 - i) / 600)
              for i in range(len(x))]
    dc = sum(v*w for v, w in zip(x, window)) / sum(window)
    x = [(v - dc)*w for v, w in zip(x, window)]

    # BS.1770 K weighting at 44.1 kHz. A fixed 200 ms window includes
    # silence for short taps so they carry as much energy as longer notes.
    shelf = biquad(x, 1.53084123, -2.650979995, 1.16907908, -1.66365511, .71259543)
    weighted = list(biquad(shelf, 1, -2, 1, -1.98916967, .98919904))
    span = RATE // 5
    energy = peak = 0
    for i, value in enumerate(weighted):
        energy += value**2
        if i >= span:
            energy -= weighted[i - span]**2
        peak = max(peak, energy)
    gain = 32768 * sqrt(span * 10**((-31 + .691) / 10) / peak)
    pcm = [round(v * gain) for v in x]
    assert max(map(abs, pcm)) <= 32768 * 10**(-3 / 20)
    with wave.open(str(OUTPUT / (sound.__name__ + ".wav")), "wb") as out:
        out.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
        out.writeframes(struct.pack(f"<{len(pcm)}h", *pcm))


if __name__ == "__main__":
    OUTPUT.mkdir(parents=True, exist_ok=True)
    for voice, duration in [(maple, 150), (drop, 210), (paper, 160), (latch, 140),
                            (glass, 320), (bubble, 200), (duet, 350), (felt, 240)]:
        render(voice, duration)

    # A single smoothing pass preserves the air in the synth attacks.
    for voice, duration in [(pulse, 65), (prism, 220), (bass, 205), (glide, 135),
                            (link, 245), (shimmer, 120), (bloom, 265), (dot, 125)]:
        render(voice, duration, smoothing=1)
