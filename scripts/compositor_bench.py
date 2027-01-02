#!/usr/bin/env python3
"""The time of a byte document's whole flatten, or with `--views` of what a canvas draws of it, core library against core library
(scripts/compositor_bench.c has the cases).

    python3 scripts/compositor_bench.py original=<libdoctored_core.a> now=core/target/release/libdoctored_core.a

Each library is linked into a program of its own, and the programs run in turn, `--sets` times, so that what else the Mac does falls on all of them. A
case's time is the least of every run; the last column is how far the sets of the first library lie apart, which says how much to trust a
ratio. The header is this checkout's, so a library older than an export the cases use does not link. It measures time: run it when no other lane builds.
"""
import argparse
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
SOURCE = ROOT / "scripts" / "compositor_bench.c"
# What the core asks of the system beside libSystem.
LINK = ["-framework", "CoreFoundation", "-framework", "Security", "-liconv", "-lc++"]


def built(folder, name, library):
    program = pathlib.Path(folder) / name
    command = ["clang", "-O2", "-Wall", "-Werror", "-I", ROOT / "core" / "include", SOURCE, library, *LINK, "-o", program]
    subprocess.run([str(part) for part in command], check=True)
    return program


def times(program, size, rounds, part, views):
    command = [str(program), *map(str, size), str(rounds), part, *(["views"] if views else [])]
    lines = subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True).stdout.splitlines()
    return {name: float(ms) for name, _, ms in (line.split("\t") for line in lines)}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("libraries", nargs="+", metavar="name=library", help="the first is what the others are held to")
    parser.add_argument("--megapixels", type=float, nargs="+", default=[1.0, 24.0])
    parser.add_argument("--rounds", type=int, default=5, help="flattens a case, a run")
    parser.add_argument("--sets", type=int, default=5, help="runs of each library")
    parser.add_argument("--views", action="store_true", help="2000 x 1300 at 1:1, 1:2, 1:4 and 1:8, and a small rectangle, in place of a flatten")
    parser.add_argument("--case", default="", help="only cases whose name has this in it")
    args = parser.parse_args()
    libraries = dict(pair.split("=", 1) for pair in args.libraries)
    first, *others = libraries
    with tempfile.TemporaryDirectory() as folder:
        programs = {name: built(folder, name, pathlib.Path(path).expanduser()) for name, path in libraries.items()}
        for megapixels in args.megapixels:
            # Three by two, whose columns and rows end inside a tile.
            width = round((megapixels * 1.5e6) ** 0.5)
            size = (width, round(megapixels * 1e6 / width))
            runs = {name: [] for name in programs}
            for turn in range(args.sets):
                for name in list(programs)[:: 1 if turn % 2 == 0 else -1]:
                    runs[name].append(times(programs[name], size, args.rounds, args.case, args.views))
            print(f"\n{megapixels:g} megapixels ({size[0]} x {size[1]}), ms")
            print(f"{'':48}" + "".join(f"{name:>11}" for name in programs) + "".join(f"{name + '/' + first:>18}" for name in others)
                  + "   sets apart")
            for case in runs[first][0]:
                least = {name: min(run[case] for run in runs[name]) for name in programs}
                apart = max(run[case] for run in runs[first]) / least[first]
                print(f"{case:48}" + "".join(f"{least[name]:11.2f}" for name in programs)
                      + "".join(f"{least[name] / least[first]:18.2f}" for name in others) + f"{apart:13.2f}", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
