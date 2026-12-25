"""Makes the five BulkShare sounds. Run it after a change: python assets/sounds.py

Every sound is a soft mallet on a small wooden bar: a quiet tap, a warm tone whose higher parts fade first, and a
little room around it. All melodies use the notes of D major, so they belong together, and each one says something:

    incoming    asks. It climbs and stays open, because somebody waits for an answer
    received    resolves. A full chord, rolled quickly, like something that is put down in its place
    sent        leaves. Two light notes upwards and a breath of air
    link-ready  sparkles. The chord goes one step higher than usual
    failed      a muted knock, low and short. It informs and does not scold

Needs only Python itself. The results lie in assets/sounds/ and are part of the repository.
"""

import array
import math
import random
import wave
from pathlib import Path

RATE = 48000
# Loudness as people hear it (LUFS), the same for every sound
LOUDNESS = -14.0
CEILING = 0.84
NOTE = {"D3": 146.83, "D4": 293.66, "F4": 349.23, "A4": 440.0, "D5": 587.33, "E5": 659.26, "F#5": 739.99, "A5": 880.0,
        "D6": 1174.66}

# How a bar of wood sounds: pitch above the note, strength, and how much of the time it rings
WOOD = [(1.0, 1.0, 1.0), (2.0, 0.10, 0.55), (3.93, 0.17, 0.20), (9.2, 0.035, 0.07)]
# With a hand on it, almost only the note itself is left
MUTED = [(1.0, 1.0, 1.0), (2.0, 0.16, 0.45), (2.76, 0.10, 0.25)]

# Start in seconds, note, strength, seconds until it is silent, place from -1 (left) to 1 (right)
SOUNDS = {
    "incoming": {
        "notes": [(0.00, "A4", 0.70, 0.75, -0.3), (0.11, "D5", 0.75, 0.80, -0.1), (0.22, "E5", 0.80, 0.90, 0.15),
                  (0.38, "A5", 0.95, 1.30, 0.3)],
        "low": [(0.00, "D4", 0.30, 1.1, 0.0)],
        "length": 1.35,
    },
    "received": {
        "notes": [(0.00, "D4", 0.70, 0.95, -0.2), (0.045, "A4", 0.75, 0.90, -0.05), (0.09, "D5", 0.85, 0.95, 0.1),
                  (0.135, "F#5", 0.95, 1.10, 0.25)],
        "low": [(0.00, "D3", 0.35, 0.8, 0.0)],
        "length": 1.0,
    },
    "sent": {
        "notes": [(0.00, "D5", 0.70, 0.40, -0.25), (0.075, "A5", 0.90, 0.60, 0.25)],
        "air": 0.055,
        "length": 0.6,
    },
    "link-ready": {
        "notes": [(0.00, "D5", 0.70, 0.70, -0.3), (0.07, "F#5", 0.75, 0.75, -0.1), (0.14, "A5", 0.80, 0.85, 0.1),
                  (0.23, "D6", 0.85, 1.15, 0.3)],
        "low": [(0.00, "D4", 0.35, 0.9, 0.0)],
        "length": 1.15,
    },
    "failed": {
        "notes": [(0.00, "F4", 0.85, 0.26, -0.1), (0.15, "D4", 1.00, 0.40, 0.1)],
        "bar": MUTED,
        "dark": 1800,
        "length": 0.55,
    },
}


def strike(left, right, bar, start, pitch, strength, ring, place):
    """One bar, hit once. The two ears get a slightly different pitch, which makes it round and wide."""
    first = int(start * RATE)
    count = min(len(left) - first, int(ring * RATE))
    for channel, side in ((left, -1), (right, 1)):
        gain = strength * math.sqrt((1 + side * place) / 2)
        for ratio, part, share in bar:
            turn = math.tau * pitch * ratio * (1 + side * 0.0006) / RATE
            # After the ring time only a thousandth is left.
            fall = math.exp(-6.9 / (ring * share * RATE))
            level = gain * part
            attack = int(RATE * (0.0025 if ratio == 1.0 else 0.0012))
            for index in range(count):
                rise = 0.5 - 0.5 * math.cos(math.pi * index / attack) if index < attack else 1.0
                channel[first + index] += level * rise * math.sin(turn * index)
                level *= fall
                if level < 1e-5:
                    break


def tap(left, right, start, strength, noise):
    """The touch of the felt: a soft knock and a very short rustle, so it feels like something real."""
    first, count = int(start * RATE), int(0.045 * RATE)
    angle = smooth = 0.0
    for index in range(min(count, len(left) - first)):
        time = index / RATE
        angle += math.tau * (105 + 90 * math.exp(-time / 0.008)) / RATE
        knock = 0.34 * math.sin(angle) * math.exp(-time / 0.011)
        smooth += 0.22 * (noise.uniform(-1, 1) - smooth)
        value = strength * (knock + 0.30 * smooth * math.exp(-time / 0.0035)) * min(1.0, index / 40)
        left[first + index] += value
        right[first + index] += value


def breath(left, right, strength, noise):
    """Air that rushes past from left to right and gets brighter."""
    count = int(0.30 * RATE)
    low = band = 0.0
    for index in range(count):
        way = index / count
        # A moving filter lets only one region of the noise through.
        tune = 2 * math.sin(math.pi * (700 * 4.5**way) / RATE)
        low += tune * band
        band += tune * (noise.uniform(-1, 1) - low - 0.9 * band)
        value = strength * band * math.sin(math.pi * way) ** 2
        left[index] += value * math.sqrt(1 - 0.8 * way)
        right[index] += value * math.sqrt(0.2 + 0.8 * way)


def room(channel, shift):
    """A small, soft room: several echoes that run in circles and lose their highs first."""
    # Deep tones would only make it muddy.
    channel = [value - deep for value, deep in zip(channel, soften(channel, 260))]
    wet = [0.0] * len(channel)
    for delay in (1213, 1361, 1523, 1657):
        delay += shift
        ring, dull = [0.0] * delay, 0.0
        back = 10 ** (-3 * delay / RATE / 0.55)
        for index, value in enumerate(channel):
            out = ring[index % delay]
            dull += 0.45 * (out - dull)
            ring[index % delay] = value + back * dull
            wet[index] += out / 4
    for delay in (241 + shift, 83 + shift):
        ring = [0.0] * delay
        for index, value in enumerate(wet):
            old = ring[index % delay]
            ring[index % delay] = value + 0.5 * old
            wet[index] = old - 0.5 * ring[index % delay]
    return wet


def soften(channel, limit):
    """Takes the edge off the highs."""
    slow, out = 0.0, []
    share = 1 - math.exp(-math.tau * limit / RATE)
    for value in channel:
        slow += share * (value - slow)
        out.append(slow)
    return out


def heard(channels):
    """The loudest 0.4 seconds in LUFS, after ITU-R BS.1770, which copies how ears weigh high and low tones."""
    steps = [((1.53512485958697, -2.69169618940638, 1.19839281085285), (-1.69065929318241, 0.73248077421585)),
             ((1.0, -2.0, 1.0), (-1.99004745483398, 0.99007225036621))]
    window, power = int(0.4 * RATE), None
    for channel in channels:
        for (b0, b1, b2), (a1, a2) in steps:
            x1 = x2 = y1 = y2 = 0.0
            out = []
            for x in channel:
                y = b0 * x + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2
                x2, x1, y2, y1 = x1, x, y1, y
                out.append(y)
            channel = out
        squares = [value * value for value in channel]
        power = squares if power is None else [a + b for a, b in zip(power, squares)]
    total = sum(power[:window])
    loudest = total
    for index in range(window, len(power)):
        total += power[index] - power[index - window]
        loudest = max(loudest, total)
    return -0.691 + 10 * math.log10(loudest / window)


def round_off(value):
    """Loud moments are bent gently instead of cut."""
    knee = 0.55
    size = abs(value)
    if size > knee:
        size = knee + (CEILING - knee) * math.tanh((size - knee) / (CEILING - knee))
    return math.copysign(size, value)


def make(sound):
    noise = random.Random(7)  # The same noise every time, so the files only change with the script
    count = int(sound["length"] * RATE)
    left, right = [0.0] * count, [0.0] * count
    for start, note, strength, ring, place in sound["notes"]:
        strike(left, right, sound.get("bar", WOOD), start, NOTE[note], strength, ring, place)
        tap(left, right, start, strength * (1.3 if "bar" in sound else 0.8), noise)
    for start, note, strength, ring, place in sound.get("low", []):
        strike(left, right, MUTED[:1], start, NOTE[note], strength, ring, place)
    if "air" in sound:
        breath(left, right, sound["air"], noise)
    channels = []
    for channel, shift in ((left, 0), (right, 23)):
        channel = [dry + 0.20 * wet for dry, wet in zip(channel, room(channel, shift))]
        channel = soften(channel, sound.get("dark", 6500))
        # The end fades out completely, so there is no click.
        fade = int(0.12 * RATE)
        for index in range(fade):
            channel[count - 1 - index] *= 0.5 - 0.5 * math.cos(math.pi * index / fade)
        channels.append(channel)
    # Rounding off makes it a little quieter again, so this takes a few steps.
    gain = 1.0
    for _ in range(6):
        done = [[round_off(value * gain) for value in channel] for channel in channels]
        gain *= 10 ** ((LOUDNESS - heard(done)) / 20)
    return done


if __name__ == "__main__":
    folder = Path(__file__).with_name("sounds")
    folder.mkdir(exist_ok=True)
    for name, sound in SOUNDS.items():
        left, right = make(sound)
        peak = max(max(map(abs, left)), max(map(abs, right)))
        assert peak < 0.9, f"{name} is too loud: {peak}"
        mixed = array.array("h", (round(value * 32767) for pair in zip(left, right) for value in pair))
        with wave.open(str(folder / f"{name}.wav"), "wb") as file:
            file.setnchannels(2)
            file.setsampwidth(2)
            file.setframerate(RATE)
            file.writeframes(mixed.tobytes())
        print(f"{name}: {len(left) / RATE * 1000:.0f} ms, {heard([left, right]):.1f} LUFS, peak {peak:.2f}")
