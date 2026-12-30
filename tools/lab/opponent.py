"""Fit and sample Nana's IOHMM offline, with referee-aligned inputs."""
from itertools import groupby
import math

from .samples import SEATS, _check


def sequences(rows):
    # This alignment uses post-match truth. Do not use these values as
    # observation features or provide them to a playing agent.
    clock = "time_ms" if rows[0]["rules"] == "jstris" else "frame"
    ticks = [r[clock] for r in rows]
    _check(ticks == sorted(ticks), "裁判记录时间逆序")
    tracks = {seat: [] for seat in SEATS}
    pending = dict.fromkeys(SEATS, 0)
    received = dict.fromkeys(SEATS, 0)
    for _, batch in groupby(rows, key=lambda r: r[clock]):
        locks = list(batch)
        _check(len(set(r["seat"] for r in locks)) == len(locks), "同席同刻重复锁定")
        for r in locks:
            seat = r["seat"]
            lock = r["settlement"]
            before = pending[seat]
            pending[seat] -= lock["cancelled"] + lock["rise"]
            _check(pending[seat] >= 0, "收发与裁判记录不守恒")
            tracks[seat].append((r["lock"], received[seat], lock["raw"], lock["sent"],
                                 pending[seat], 0, before))
            received[seat] = 0
        # Only amounts after synchronous crossing reach the other meter.
        for r in locks:
            other = "right" if r["seat"] == "left" else "left"
            sent = r["settlement"]["sent"]
            pending[other] += sent
            received[other] += sent
    for seat in SEATS:
        result = next(r["outcome"]["result"] for r in rows if r["seat"] == seat)
        if result in ("loss", "draw"):
            # Preserve the last real attack. As in Nana's Stadium adapter,
            # encode the terminal loss as a separate emission.
            tracks[seat].append((len(tracks[seat]) + 1, received[seat], 0, 0,
                                 pending[seat], 1, pending[seat]))
    return tracks


def fit(batches, seed, iterations):
    import numpy as np
    from third_party.nana import iohmm as hmm

    _check(1 <= iterations <= 1000 and seed >= 0, "无效拟合参数")
    tracks = {}
    sources = []
    for rows in batches:
        sources.append(rows[0]["source"])
        for seat, seq in sequences(rows).items():
            tracks[len(sources), seat] = seq
    _check(tracks and any(len(s) > 1 for s in tracks.values()), "缺少连续的锁定观测")
    _check(len(tracks) * max(map(len, tracks.values())) <= 2_000_000, "轨迹过多，请缩小批次")
    data = hmm.Games(tracks)
    best = hmm.choose_jeopardy(data, data.meter_before)
    limits = best[1] if best else (4, 8)
    buckets = hmm.bucket(data.meter_before, limits)
    model = hmm.fit(data, buckets, np.random.default_rng(seed), restarts=2,
                    warmup=2, iterations=iterations, log=lambda _: None)
    values = list(range(hmm.ATTACKS))
    top = data.attack[data.mask & (data.emission == hmm.ATTACKS - 1)]
    if top.size:
        values[-1] = float(top.mean())
    return dict(schema="aotaka-iohmm-v1", rules=rows[0]["rules"], seed=seed, iterations=iterations,
                sources=sources, steps=data.steps(), deaths=int(data.dead.sum()),
                limits=limits, fitted_limits=best is not None, attack_value=values,
                initial=model.initial.tolist(), emission=model.emission.tolist(),
                transition=model.transition().tolist())


def draw(model, inputs, seed, observed=()):
    """Condition on externally supplied (new rows, current meter) scenarios."""
    import numpy as np
    from third_party.nana import iohmm as hmm

    _check(model["schema"] == "aotaka-iohmm-v1" and seed >= 0, "模型或随机种子无效")
    def probability(key, shape):
        data = np.asarray(model[key], dtype=float)
        _check(data.shape == shape and np.isfinite(data).all() and (data >= 0).all()
               and (abs(data.sum(axis=-1) - 1) < 1e-9).all(), "模型概率无效")
        return data
    initial = probability("initial", (8,))
    transition = probability("transition", (6, 3, 10, 8, 8))
    emission = probability("emission", (8, 9))
    lo, hi = model["limits"]
    values = model["attack_value"]
    _check(0 < lo < hi <= 30 and len(values) == 8 and
           all(math.isfinite(n) and n >= 0 for n in values), "攻击值或风险桶无效")
    rng = np.random.default_rng(seed)
    state = None
    since = 0
    result = []

    def matrix(sent, meter):
        _check(type(sent) is int and sent >= 0 and type(meter) is int and meter >= 0, "输入行数必须为非负整数")
        risk = int(meter >= lo) + int(meter >= hi)
        return transition[min(sent, 5), risk, since]

    # Filter a prefix using only its observed emissions. Never smooth it
    # backwards from the future scenario supplied by the caller.
    belief = None
    for sent, meter, attack in observed:
        _check(type(attack) is int and attack >= 0, "观测攻击须为非负整数")
        step = matrix(sent, meter)
        prior = initial if belief is None else belief @ step
        joint = prior * emission[:, min(attack, hmm.ATTACKS - 1)]
        _check(joint.sum() > 0, "观测在该模型下不可能")
        belief = joint / joint.sum()
        since = 0 if attack else min(since + 1, hmm.SINCE - 1)
    if belief is not None:
        state = int(rng.choice(hmm.STATES, p=belief))
    for sent, meter in inputs:
        step = matrix(sent, meter)
        prior = initial if state is None else step[state]
        state = int(rng.choice(hmm.STATES, p=prior))
        e = int(rng.choice(hmm.EMISSIONS, p=emission[state]))
        dead = e == hmm.DEATH
        result.append(dict(received=sent, meter=meter, state=state, attack=0 if dead else values[e], dead=dead))
        since = 0 if e else min(since + 1, hmm.SINCE - 1)
        if dead:
            state = None
    return result
