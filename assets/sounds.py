"""Makes the five BulkShare sounds. Run it after a change: python assets/sounds.py

All sounds use the same soft bell and notes of one chord, so they belong together.
Needs only Python itself. The results lie in assets/sounds/ and are part of the repository.
"""

import math
import struct
import wave
from pathlib import Path

RATE = 32000
LOUDNESS = 0.11  # Same average for every sound
NOTE = {"F4": 349.23, "D4": 293.66, "A4": 440.0, "D5": 587.33, "F#5": 739.99, "A5": 880.0}

# Start in seconds, note, strength, and how long it rings
SOUNDS = {
    "incoming": [(0.00, "A4", 0.8, 0.16), (0.14, "D5", 0.9, 0.18), (0.28, "A5", 1.0, 0.30)],
    "received": [(0.00, "A5", 0.8, 0.14), (0.12, "D5", 1.0, 0.32)],
    "sent": [(0.00, "D5", 0.8, 0.09), (0.07, "A5", 0.9, 0.18)],
    "link-ready": [(0.00, "D5", 0.8, 0.12), (0.10, "F#5", 0.9, 0.14), (0.20, "A5", 1.0, 0.32)],
    "failed": [(0.00, "F4", 1.0, 0.18), (0.16, "D4", 1.0, 0.30)],
}


def bell(time, pitch, ring):
    """A round tone: mostly the note itself, and a little of the ones above, which fade first."""
    attack = min(1.0, time / 0.008)
    fade = math.exp(-time * 4.5 / ring)
    wave_ = math.sin(math.tau * pitch * time)
    wave_ += 0.18 * math.sin(math.tau * 2 * pitch * time) * math.exp(-time * 9 / ring)
    wave_ += 0.05 * math.sin(math.tau * 3 * pitch * time) * math.exp(-time * 14 / ring)
    return wave_ * attack * fade


def make(notes):
    length = max(start + ring * 1.25 for start, _, _, ring in notes)
    samples = []
    for index in range(int(length * RATE)):
        now = index / RATE
        value = sum(
            strength * bell(now - start, NOTE[note], ring)
            for start, note, strength, ring in notes
            if now >= start
        )
        # The end fades out completely, so there is no click.
        samples.append(value * min(1.0, (length - now) / 0.03))
    average = math.sqrt(sum(value * value for value in samples) / len(samples))
    return [value * LOUDNESS / average for value in samples]


if __name__ == "__main__":
    folder = Path(__file__).with_name("sounds")
    folder.mkdir(exist_ok=True)
    for name, notes in SOUNDS.items():
        samples = make(notes)
        peak = max(abs(value) for value in samples)
        assert peak < 0.9, f"{name} is too loud: {peak}"
        with wave.open(str(folder / f"{name}.wav"), "wb") as file:
            file.setnchannels(1)
            file.setsampwidth(2)
            file.setframerate(RATE)
            file.writeframes(b"".join(struct.pack("<h", round(value * 32767)) for value in samples))
        print(f"{name}: {len(samples) / RATE * 1000:.0f} ms, peak {peak:.2f}")
