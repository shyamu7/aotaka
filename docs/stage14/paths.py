"""Compare all Jstris witnesses per board. Time the whole CLI round trip."""
import json
import statistics
import subprocess
import time


def boards():
    seed = 131415
    for index in range(64):
        board = []
        for _ in range(10):
            seed = (seed * 6364136223846793005 + 1) % 2**64
            board.append((seed >> 32) & ((1 << (1 + index % 18)) - 1))
        # Remove completed rows before asking about a new active piece.
        for y in reversed(range(18)):
            if all(c & (1 << y) for c in board):
                board = [(c & ((1 << y) - 1)) | ((c >> (y + 1)) << y) for c in board]
        yield board


def query(process, **req):
    data = json.dumps(req) + "\n"
    start = time.perf_counter_ns()
    process.stdin.write(data)
    process.stdin.flush()
    raw = process.stdout.readline()
    elapsed = (time.perf_counter_ns() - start) / 1000
    reply = json.loads(raw)
    assert reply.get("verified") and reply["complete"], reply
    return reply, elapsed


def compare(process):
    modes = [("auto", "inputs"), ("complete", "inputs"),
             ("complete", "soft"), ("complete", "segments")]
    times = {mode: [] for mode in modes}
    total = 0
    for board in boards():
        for piece in "TIJLOSZ":
            for flip in [True, False]:
                reference = None
                for mode, cost in modes:
                    reply, elapsed = query(process, rules="jstris", piece=piece, board=board,
                                           allow_180=flip, mode=mode, cost=cost, enumerate=True)
                    times[mode, cost].append(elapsed)
                    placements = {(tuple(sorted(map(tuple, m["cells"]))), m["spin"])
                                  for m in reply["landings"]}
                    assert len(placements) == len(reply["landings"])
                    if reference is None:
                        reference = placements
                        total += len(placements)
                    assert reference == placements, (board, piece, flip, mode, cost)
    for mode, values in times.items():
        print(*mode, len(values), total, round(statistics.median(values), 1),
              round(sorted(values)[(95 * len(values) - 1) // 100], 1))


if __name__ == "__main__":
    with subprocess.Popen(["target/release/aotaka", "execute"], text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        try:
            compare(proc)
        finally:
            proc.stdin.close()
        assert proc.wait() == 0
