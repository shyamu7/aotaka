"""Emit frozen Nana 3cb49c6 rows. Run with Config.hpp, then compare stdout to weights.rs."""
from hashlib import sha256
from pathlib import Path
import re
import sys

SOURCE = "5a9a1c844fc02d943b89796471414ed18760a4ffb856fe37eec9914e37b92b5e"


def emit(src):
    if sha256(src).hexdigest() != SOURCE:
        raise ValueError("Unexpected Nana Config.hpp")
    print("// Nana 3cb49c6, Config.hpp 80-263, MIT, Copyright (c) 2026 Paul Anderson.")
    print("// See third_party/nana/{LICENSE,conditioning.py}. Order matches OpponentConditioning.hpp.")
    print("// SHA256", SOURCE)
    for key, row, width in (("U", "Opponent", 33), ("V", "Placement", 48), ("R", "Reward", 2)):
        tables = re.findall(row + r"Rows::row\(\{(.*?)\}\)", src.decode(), re.S)
        assert len(tables) == 2
        print("#[rustfmt::skip]")
        print(f"pub(super) const {key}: [[f64; {width}]; 2] = [")
        for table in tables:
            pairs = re.findall(r"\{\w+::([^,]+), ([\de.+-]+)\}", table)
            assert len(pairs) == width, (row, len(pairs))
            print("    [")
            for name, value in pairs:
                print(f"        {value}, // {name}")
            print("    ],")
        print("];")


if __name__ == "__main__":
    emit(Path(sys.argv[1]).read_bytes())
