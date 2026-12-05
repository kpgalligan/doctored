"""A placeholder music bed, synthesized so the samples carry no licence.

Four slow chords of soft sine tones, crossfaded, low-passed and given a little echo. It
exists to judge levels and ducking under the narration; a real track replaces it through
the story's `music` path.
"""

import subprocess

# Cmaj7, Am7, Fmaj7, G6: root position, low register.
CHORDS = [
    [130.81, 164.81, 196.00, 246.94],
    [110.00, 130.81, 164.81, 196.00],
    [87.31, 110.00, 130.81, 164.81],
    [98.00, 123.47, 146.83, 164.81],
]
CHORD_SECONDS = 8.0
STEP_SECONDS = 6.0  # each chord overlaps the next by two seconds


def bed(path, seconds):
    count = int(seconds // STEP_SECONDS) + 1
    graph, mixed = [], []
    for j in range(count):
        chord = CHORDS[j % len(CHORDS)]
        tones = []
        for k, hz in enumerate(chord + [chord[0] * 4]):
            label = f"t{j}_{k}"
            level = 0.05 if k == len(chord) else 0.2
            graph.append(f"sine=f={hz:.2f}:d={CHORD_SECONDS:.1f}:r=48000,volume={level:.2f}[{label}]")
            tones.append(f"[{label}]")
        graph.append(
            f"{''.join(tones)}amix=inputs={len(tones)}:normalize=0,afade=t=in:d=2,"
            f"afade=t=out:st={CHORD_SECONDS - 2:.1f}:d=2,"
            f"adelay={int(j * STEP_SECONDS * 1000)}:all=1[c{j}]")
        mixed.append(f"[c{j}]")
    graph.append(
        f"{''.join(mixed)}amix=inputs={count}:normalize=0,lowpass=f=1400,"
        f"aecho=0.8:0.6:180|360:0.25|0.15,atrim=0:{seconds:.2f},afade=t=in:d=1.5,"
        f"afade=t=out:st={max(0, seconds - 2.5):.2f}:d=2.5,pan=stereo|c0=c0|c1=c0[out]")
    subprocess.run(
        ["ffmpeg", "-v", "error", "-y", "-filter_complex", ";".join(graph), "-map", "[out]",
         "-ar", "48000", path], check=True)
    return path
