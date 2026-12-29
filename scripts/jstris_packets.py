"""Audit packet lifetimes on verified .tmr files. No search or re-selection."""
import argparse
from collections import Counter, deque
from dataclasses import dataclass
import json
from pathlib import Path

from spikes import Spikes
from replay_clock import replay_clock

DELAY = 500
SOURCES = ("single", "double_triple", "quad", "spin_single", "spin_multi", "pc")


def source(lines, pc, spin):
    # Partition clearing locks once. A PC that also qualifies as a spin
    # or a single credits its entire (replacement) attack to the PC.
    if pc:
        return "pc"
    if spin:
        return "spin_single" if lines == 1 else "spin_multi"
    return "single" if lines == 1 else "quad" if lines == 4 else "double_triple"


@dataclass
class Packet:
    lines: int
    at: int
    # A three-lock model starts at the first enemy lock at or after send.
    through: int
    # This counter belongs to the sender. One packet can be split across
    # several cancellations, then finally rise or remain at the time limit.
    origin: Counter
    zero_before_due: bool = False


class Receiver:
    def __init__(self):
        self.stats = Counter()
        self.by_clear = {name: Counter() for name in SOURCES}
        self.pending = deque()
        self.risen = deque()
        self.spikes = Spikes("sent")
        self.recent = deque(maxlen=4)
        self.pressure = []
        self.proof = {}

    def lock(self, now, side):
        parts = side.split()
        if parts[1] == "wait":
            return None
        d = dict(x.split("=", 1) for x in parts if "=" in x)
        n = self.stats
        n["locks"] += 1
        current = n["locks"]
        raw, cancel, rise, sent, lines = (int(d[k]) for k in ("atk", "cancel", "rise", "send", "lines"))
        if raw != cancel + sent or (lines and rise) or (not lines and raw):
            raise ValueError("Inconsistent local attack")
        n.update(attack=raw, cancelled=cancel, sent=sent, rise=rise, deaths=int(d["dead"] == "true"))
        pc = d.get("pc") == "true"
        spin = not parts[1].endswith("/None")
        ordinary = lines == 1 and not spin and not pc
        origin = None
        if lines:
            origin = self.by_clear[source(lines, pc, spin)]
            origin.update(clears=1, lines=lines, attack=raw, cancelled=cancel, sent=sent)
        n.update(lines=lines, clears=int(lines > 0), singles=int(lines == 1),
                 ordinary=int(ordinary), dry=int(ordinary and not raw),
                 quads=int(lines == 4), pc=int(pc))
        n["last_ms"] = now
        self.spikes.add(now, sent, n)
        self.recent.append(sent)
        n["peak4"] = max(n["peak4"], sum(self.recent))
        # A late net counterattack cannot cancel the already inserted rows.
        # Count the overlapping amounts once, and only in their 3-lock window.
        while self.risen and self.risen[0].through < current:
            self.risen.popleft()
        remaining = sent
        while remaining and self.risen:
            packet = self.risen[0]
            amount = min(remaining, packet.lines)
            n["after_rise"] += amount
            self.proof.setdefault("after_rise", [packet.at, now, current, amount])
            packet.lines -= amount
            remaining -= amount
            if not packet.lines:
                self.risen.popleft()
        for action, total in (("cancel", cancel), ("rise", rise)):
            while total:
                if not self.pending:
                    raise ValueError("Spent an absent packet")
                packet = self.pending[0]
                amount = min(total, packet.lines)
                if action == "rise":
                    if packet.at + DELAY > now:
                        raise ValueError("Premature garbage rise")
                    if current < packet.through:
                        self.risen.append(Packet(amount, packet.at, packet.through, packet.origin))
                elif packet.zero_before_due and current <= packet.through:
                    n["cancel_after_zero"] += amount
                    self.proof.setdefault("cancel_after_zero", [packet.at, now, current, amount])
                packet.origin["landed" if action == "rise" else "defended"] += amount
                packet.lines -= amount
                total -= amount
                if not packet.lines:
                    self.pending.popleft()
        if not lines and self.pending and self.pending[0].at + DELAY <= now:
            raise ValueError("Matured packet left on a non-clear")
        if not sent:
            for packet in reversed(self.pending):
                if packet.at + DELAY <= now or packet.through <= current:
                    break
                packet.zero_before_due = True
        return (sent, origin) if sent else None

    def receive(self, now, outgoing, before):
        if outgoing:
            amount, origin = outgoing
            self.pending.append(Packet(amount, now, before + 3, origin))
            self.stats["received"] += amount
            if amount >= 4:
                self.pressure.append(self.stats["locks"])

    def report(self, opponent):
        n = self.stats
        n["remaining"] = sum(p.lines for p in self.pending)
        if n["received"] != n["remaining"] + n["cancelled"] + n["rise"]:
            raise ValueError("FIFO conservation failed")
        for packet in opponent.pending:
            packet.origin["unresolved"] += packet.lines
        for group in self.by_clear.values():
            if group["sent"] != group["landed"] + group["defended"] + group["unresolved"]:
                raise ValueError("Sent rows lost while tracing clear types")
        n["landed"] = sum(g["landed"] for g in self.by_clear.values())
        if n["landed"] != opponent.stats["rise"]:
            raise ValueError("Landed rows disagree with opponent rises")
        # Keep the signed difference per game so paired intervals retain the
        # covariance of both seats, even when they lock at different rates.
        n["balance"] = n["landed"] - n["rise"]
        for span in (5, 10):
            for start in self.pressure:
                # A simultaneous death on receipt is not attributed to that receipt.
                if start == n["locks"]:
                    n[f"censored{span}"] += 1
                elif start + span <= n["locks"] or n["deaths"]:
                    n[f"observed{span}"] += 1
                    n[f"survived{span}"] += start + span < n["locks"] or not n["deaths"]
                else:
                    n[f"censored{span}"] += 1
        return n


def game(lines, sources=None):
    players = Receiver(), Receiver()
    ended = False
    for event in lines:
        if ended or " forfeit " in event:
            raise ValueError("Only complete non-forfeit games can be audited")
        if event.startswith("end "):
            _, p1, p2 = event.split(" | ")
            for i, (player, data) in enumerate(zip(players, [p1, p2]), 1):
                footer = dict(x.split("=", 1) for x in data.split()[1:])
                if not data.startswith(f"P{i} ") or any(
                        int(footer[k]) != player.stats[k] for k in ("locks", "attack", "sent")):
                    raise ValueError("Packet statistics disagree with replay footer")
            ended = True
            continue
        header, first, second = event.split(" | ")
        now = int(header.split()[0])
        before = [p.stats["locks"] for p in players]
        sent = [p.lock(now, side) for p, side in zip(players, (first, second))]
        for i, p in enumerate(players):
            p.receive(now, sent[1-i], before[i])
    if not ended:
        raise ValueError("Missing replay footer")
    reports = [(p.report(players[1-i]), p.proof) for i, p in enumerate(players)]
    if sources is not None:
        sources.extend(p.by_clear for p in players)
    return reports


RATES = dict(attack_per_piece=("attack", "locks"), attack_per_line=("attack", "lines"),
             cancelled_per_piece=("cancelled", "locks"), received_per_piece=("received", "locks"),
             rise_per_piece=("rise", "locks"), remaining_per_piece=("remaining", "locks"),
             balance_per_piece=("balance", "locks"),
             sent_per_piece=("sent", "locks"), landed_per_piece=("landed", "locks"),
             single_per_piece=("singles", "locks"), ordinary_per_piece=("ordinary", "locks"),
             dry_per_piece=("dry", "locks"),
             single_per_clear=("singles", "clears"), ordinary_per_clear=("ordinary", "clears"))


def summarize(files, ledger=None, sources=None):
    totals = [Counter(), Counter()]
    groups = [{name: Counter() for name in SOURCES} for _ in totals]
    examples = {}
    games = 0
    for path in files:
        with path.open() as stream:
            replay_clock(next(stream))
            by_clear = []
            for i, (stats, proof) in enumerate(game(stream, by_clear)):
                totals[i].update(stats)
                for name, group in by_clear[i].items():
                    groups[i][name].update(group)
                if sources is not None:
                    sources[path, i] = by_clear[i]
                if ledger is not None:
                    ledger[path, i] = stats
                for key, sample in proof.items():
                    examples.setdefault(key, dict(file=str(path), receiver=i+1,
                                                  at=sample[0], reply=sample[1],
                                                  lock=sample[2], rows=sample[3]))
        games += 1
    if not games:
        raise ValueError("No recordings")
    for side in totals:
        for key, (num, den) in RATES.items():
            if side[den]:
                side[key] = round(side[num] / side[den], 6)
        if side["last_ms"]:
            side["simulated_pps"] = round(side["locks"] * 1000 / side["last_ms"], 6)
        for key in ("peak4", "sent_one_second"):
            side[f"mean_{key}"] = round(side[key] / games, 5)
    return dict(games=games, sides=totals, by_clear=groups, examples=examples)


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("files", type=Path, nargs="+")
    print(json.dumps(summarize(ap.parse_args().files), indent=2))
