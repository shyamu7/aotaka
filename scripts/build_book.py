"""Extract six-lock TSD templates from verified historical P1 replays."""

import argparse
from pathlib import Path


def template(file):
    route = []
    with file.open() as f:
        next(f)
        locks = (line for line in f if " | P1 wait " not in line)
        for i in range(6):
            line = next(locks, "")
            if " | P1 " not in line:
                return
            side = line.split(" | ")[1]
            if "rise=0 " not in side or (i < 5 and "lines=0 " not in side):
                return
            if i == 5 and "T/Full lines=2 " not in side:
                return
            route.append(side.split()[1][0] + line.split()[1][1:])
    if len({s[0] for s in route}) == 6:
        return " ".join(route)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    routes = {t for p in args.root.glob("m*/**/*.tmr") if (t := template(p))}
    with args.out.open("x") as f:
        for entry in sorted(routes, key=lambda r: (len(r), r)):
            print(entry, file=f)
