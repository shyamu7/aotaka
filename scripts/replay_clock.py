"""Read the simulated lock clock from an arena recording, independently of CPU time."""


def replay_clock(header):
    match header.split():
        case ["tm-local-v1", _, phase]:
            periods, phase = [500, 500], int(phase)
        case ["tm-local-v2", _, "0", ms]:
            periods, phase = [int(ms)] * 2, 0
        case ["tm-local-v3", _, p1, p2, *rest] if len(rest) <= 1:
            periods, phase = [float(p1), float(p2)], int(rest[0]) if rest else 0
        case ["tm-local-v4", _, p1, p2, phase, "1" | "2" | "3"]:
            periods, phase = [float(p1), float(p2)], int(phase)
        case _:
            raise ValueError("Unknown local replay clock")
    if not all(1 <= p <= 180000 for p in periods) or not 0 <= phase < int(periods[1] + 0.5):
        raise ValueError("Invalid local replay clock")
    ns = [int(p * 1_000_000 + .5) for p in periods]
    if (header.split()[0] == "tm-local-v3" and ns[0] == ns[1]
            and ns[0] % 1_000_000 == 0 and (phase == 0 or ns[0] == 500_000_000)):
        raise ValueError("v3 requires unequal or fractional intervals or a custom phase")
    return ns, phase


def rotation_mask(header):
    """Validate the header before interpreting v4's per-seat permissions."""
    replay_clock(header)
    fields = header.split()
    return int(fields[-1]) if fields[0] == "tm-local-v4" else 0


def stamp(interval_ns, index):
    return (interval_ns * index + 500_000) // 1_000_000


def synchronized(header):
    (first, second), phase = replay_clock(header)
    return first == second and phase == 0
