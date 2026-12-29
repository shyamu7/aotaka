"""Offline, round-local packet attribution for the paired S2 replay sample."""
from collections import Counter, defaultdict
from statistics import median


def _index(recipient):
    arrivals = {}
    confirmations = {}
    rises = defaultdict(list)
    moves = recipient["locks"]
    balance = {}
    for i, m in enumerate(moves):
        for frame, amount, original, packet in m["received"]:
            if packet in arrivals or packet < 1 or not 0 <= amount <= original or original <= 0:
                raise ValueError("invalid incoming packet")
            arrivals[packet] = frame, amount, original
            if amount:
                balance[packet] = amount
        for _, packet, frame in m["confirmed"]:
            if packet in confirmations or packet not in arrivals:
                raise ValueError("invalid confirmation")
            confirmations[packet] = frame
        before = _queue(m["pending"], confirmations)
        if before != balance:
            raise ValueError("packet totals changed before lock")
        for packet in m["rises"]:
            if packet not in confirmations or confirmations[packet] + 20 > m["fr"] - int(not m["hard"]):
                raise ValueError("rise before activation")
            if balance.get(packet, 0) <= 0:
                raise ValueError("rise attributed to an empty packet")
            balance[packet] -= 1
            rises[packet].append(m["fr"])

        remaining = _queue(m["after_pending"], confirmations)
        if any(n > balance.get(packet, 0) for packet, n in remaining.items()):
            raise ValueError("packet amount increased on lock")
        balance = remaining
        pending = sum(before.values())
        after = sum(balance.values())
        nxt = moves[i + 1] if i + 1 < len(moves) else recipient["final"]
        spent = sum(m["raw"]) - sum(m["sent"])
        if (m["incoming"] + sum(p[1] for p in m["received"]) != pending
                or after + sum(m["cancelled"]) + m["risen"] != pending
                or after != nxt["incoming"] or len(m["rises"]) != m["risen"]
                or not 0 <= spent <= sum(m["cancelled"])
                or (m["ply"] > 14 and spent != sum(m["cancelled"]))):
            raise ValueError("inconsistent packet accounting")
        mature = sum(n for n, f, _ in m["pending"]
                     if f is not None and f + 20 <= m["fr"] - int(not m["hard"]))
        if m["risen"] != (0 if m["lines"] else min(8, mature)):
            raise ValueError("rise differs from the confirmed queue")
    return arrivals, confirmations, rises, balance


def _queue(rows, confirmations):
    result = {}
    for n, frame, packet in rows:
        if n <= 0 or packet in result or frame != confirmations.get(packet):
            raise ValueError("invalid queued packet")
        result[packet] = n
    return result


def _pair(sender, recipient, totals, lags):
    arrivals, confirmations, rises, remaining = _index(recipient)
    packet = 0
    for m in sender["locks"]:
        packages = []
        for n in m["sent"]:
            if n <= 0:
                raise ValueError("empty outgoing packet")
            packet += 1
            totals["sent_packets"] += 1
            row = {"sent": n, "id": packet}
            packages.append(row)
            if packet not in arrivals:
                # The recipient may have no more locks. Do not assign zeros.
                totals["unobserved_lines"] += n
                continue
            frame, amount, raw = arrivals[packet]
            if raw != n:
                raise ValueError("sender and receiver disagree on packet size")
            tanked = rises.get(packet, [])
            left = remaining.get(packet, 0)
            cancelled = amount - left - len(tanked)
            if cancelled < 0:
                raise ValueError("packet spent twice")
            row.update(received=frame, accepted=amount, confirmed=confirmations.get(packet),
                       rises=tanked, cancelled=cancelled, left=left)
            totals.update(matched_packets=1, matched_lines=n, accepted=amount, risen=len(tanked),
                          left=left, cancelled=cancelled)
            lags["receipt"].append(frame - m["fr"])
            if packet in confirmations:
                lags["confirmation"].append(confirmations[packet] - m["fr"])
            if tanked:
                lags["first_rise"].append(tanked[0] - m["fr"])
        m["delivery"] = dict(packets=packages, pending=sum(p[0] for p in m["pending"]),
                             cancelled=sum(m["cancelled"]))
    if any(i < 1 or i > packet for i in arrivals):
        raise ValueError("no corresponding sent packet")


def paired(rounds):
    """Join by round and sender-local packet number. Never infer one common clock."""
    groups = defaultdict(list)
    for r in rounds:
        if len(r["check"]) != 5 or not all(r["check"]):
            raise ValueError("round totals differ")
        groups[r["file"], r["round"]].append(r)
    totals, lags = Counter(), defaultdict(list)
    for group in groups.values():
        if (len(group) != 2 or group[0]["who"] == group[1]["who"]
                or group[0]["seed"] != group[1]["seed"]):
            raise ValueError("invalid paired round")
        a, b = group
        _pair(a, b, totals, lags)
        _pair(b, a, totals, lags)
    # Only the original four players have individual reports. Preserve the
    # original stream order for pairing with the independent Rust audit.
    return [r for r in rounds if not r["who"].startswith("peer")], {
        "rounds": len(groups), "totals": dict(totals),
        "frame_differences": {k: {"count": len(v), "negative": sum(n < 0 for n in v),
                                  "median": median(v)} for k, v in lags.items()},
    }
