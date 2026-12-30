"""MIT. Extracted from Nana 3cb49c6, scripts/opponent/train_markov_opponent.py."""
import copy
import numpy as np

STATES = 8
ACTIONS = 6
JEOPARDY = 3
SINCE = 10
ATTACKS = 8
DEATH = ATTACKS
EMISSIONS = ATTACKS + 1


class Games:
    def __init__(self, rows_by_game):
        self.ids = sorted(rows_by_game)
        lengths = [len(rows_by_game[g]) for g in self.ids]
        G, T = len(self.ids), max(lengths)
        self.lengths = np.array(lengths)
        self.sent = np.zeros((G, T))
        self.attack = np.zeros((G, T))
        self.meter = np.zeros((G, T))
        self.meter_before = np.full((G, T), np.nan)
        self.dead = np.zeros((G, T), dtype=bool)
        self.mask = np.zeros((G, T), dtype=bool)
        for g, gid in enumerate(self.ids):
            rows = sorted(rows_by_game[gid], key=lambda r: r[0])
            n = len(rows)
            arr = np.array([r[1:] for r in rows], dtype=float)
            self.sent[g, :n] = arr[:, 0]
            self.attack[g, :n] = arr[:, 1]
            self.meter[g, :n] = arr[:, 3]
            self.dead[g, :n] = arr[:, 4] != 0
            self.meter_before[g, :n] = arr[:, 5]
            self.mask[g, :n] = True
        self.action = np.minimum(self.sent, ACTIONS - 1).astype(int)
        self.emission = np.where(self.dead, DEATH, np.minimum(np.round(self.attack), ATTACKS - 1)).astype(int)
        self.fresh = np.zeros((G, T), dtype=bool)
        self.fresh[:, 0] = True
        self.fresh[:, 1:] = self.dead[:, :-1]
        self.since = np.zeros((G, T), dtype=int)
        for t in range(1, T):
            self.since[:, t] = np.where(self.emission[:, t - 1] == 0, np.minimum(self.since[:, t - 1] + 1, SINCE - 1), 0)

    def subset(self, index):
        out = object.__new__(Games)
        for name, value in vars(self).items():
            if isinstance(value, np.ndarray):
                setattr(out, name, value[index])
            else:
                setattr(out, name, [value[i] for i in index])
        return out

    def steps(self):
        return int(self.mask.sum())


def bucket(jeopardy, limits):
    b = np.zeros(jeopardy.shape, dtype=int)
    for limit in limits:
        b += jeopardy >= limit
    return b


def choose_jeopardy(games, meter, max_limit=30, min_share=0.005):
    assert JEOPARDY == 3, "choose_jeopardy searches two limits"
    E = EMISSIONS
    p = np.minimum(np.floor(meter[games.mask]), max_limit).astype(int)
    e = games.emission[games.mask]
    hist = np.zeros((max_limit + 1, E))
    np.add.at(hist, (p, e), 1)
    cum = np.vstack([np.zeros(E), np.cumsum(hist, axis=0)])
    n = hist.sum()

    def ll(lo, hi):
        counts = cum[hi] - cum[lo]
        total = counts.sum()
        if total < min_share * n:
            return None
        probs = (counts + 0.5) / (total + 0.5 * E)
        return float((counts * np.log(probs)).sum())

    best = None
    for l1 in range(1, max_limit):
        for l2 in range(l1 + 1, max_limit + 1):
            parts = [ll(0, l1), ll(l1, l2), ll(l2, max_limit + 1)]
            if None in parts:
                continue
            score = sum(parts)
            if best is None or score > best[0]:
                best = (score, (float(l1), float(l2)))
    return best


def softmax(x, axis=-1):
    x = x - x.max(axis=axis, keepdims=True)
    e = np.exp(x)
    return e / e.sum(axis=axis, keepdims=True)


RUNGS = 4


def rung_offsets():
    rung = np.arange(STATES) % RUNGS
    return rung[None, :] - rung[:, None] + RUNGS - 1


class Model:
    def __init__(self, rng, emission_prior, cycle=False, grid=False, full=False):
        self.initial = np.full(STATES, 1.0 / STATES)
        self.U = np.zeros((ACTIONS, STATES))
        self.V = np.zeros((JEOPARDY, STATES))
        self.X = np.zeros((SINCE, STATES))
        self.grid = grid
        self.full = full
        self.Y = np.zeros((ACTIONS, STATES, STATES))
        self.K = np.zeros((ACTIONS, 2 * RUNGS - 1))
        if grid:
            assert STATES % RUNGS == 0, "the grid needs STATES to be a multiple of RUNGS"
            mode, rung = np.divmod(np.arange(STATES), RUNGS)
            same_mode = mode[:, None] == mode[None, :]
            d = rung[None, :] - rung[:, None]
            base = (0.55 * (same_mode & (d == 0)) + 0.2 * (same_mode & (d == -1))
                    + 0.1 * (~same_mode & (d == 0)) + 0.01)
            self.W = np.log(base) + 0.1 * rng.standard_normal((STATES, STATES))
            shift = np.array([0.0, 0.3, 0.6, 1.0, 1.5, 2.0])[:ACTIONS]
            offsets = np.arange(2 * RUNGS - 1) - (RUNGS - 1)
            self.K = -0.5 * (offsets[None, :] - shift[:, None]) ** 2
            rows = []
            for z in range(STATES):
                r = emission_prior.copy()
                r[DEATH] *= [0.1, 0.5, 2.0, 6.0][rung[z]] if RUNGS == 4 else (1 + rung[z])
                r[1:DEATH] *= 2.0 if mode[z] else 0.5
                rows.append(r / r.sum())
            self.emission = np.stack([rng.dirichlet(r * 50 + 0.1) for r in rows])
        elif cycle:
            stay, step = np.eye(STATES), np.roll(np.eye(STATES), 1, axis=1)
            self.W = np.log(0.45 * stay + 0.5 * step + 0.05 / STATES) + 0.05 * rng.standard_normal((STATES, STATES))
            quiet = emission_prior.copy()
            quiet[1:DEATH] *= 0.1
            loud = emission_prior.copy()
            loud[0] *= 0.2
            rows = [quiet] * (STATES - 1) + [loud]
            self.emission = np.stack([rng.dirichlet(r / r.sum() * 50 + 0.1) for r in rows])
        else:
            self.W = np.log(np.full((STATES, STATES), 0.2 / STATES) + 0.8 * np.eye(STATES)) + 0.1 * rng.standard_normal((STATES, STATES))
            self.emission = np.stack([rng.dirichlet(emission_prior * 20 + 0.1) for _ in range(STATES)])

    def transition(self):
        logits = (self.W[None, None, None] + self.U[:, None, None, None, :] + self.V[None, :, None, None, :]
                  + self.X[None, None, :, None, :])
        if self.grid:
            logits = logits + self.K[:, rung_offsets()][:, None, None, :, :]
        if self.full:
            logits = logits + self.Y[:, None, None, :, :]
        return softmax(logits)


def forward_backward(model, games, jeopardy_bucket, return_gamma=False):
    G, T = games.mask.shape
    A = model.transition()
    B = model.emission
    lik = B[:, games.emission].transpose(1, 2, 0)
    lik = np.where(games.mask[..., None], lik, 1.0)

    alpha = np.zeros((G, T, STATES))
    scale = np.ones((G, T))
    prev = None
    for t in range(T):
        if t == 0:
            prior = np.broadcast_to(model.initial, (G, STATES))
        else:
            At = A[games.action[:, t], jeopardy_bucket[:, t], games.since[:, t]]
            prior = np.einsum("gi,gij->gj", prev, At)
            prior = np.where(games.fresh[:, t, None], model.initial[None], prior)
        a = prior * lik[:, t]
        s = a.sum(axis=1)
        s = np.where(games.mask[:, t], s, 1.0)
        a = a / s[:, None]
        scale[:, t] = s
        alpha[:, t] = a
        prev = a

    beta = np.ones((G, T, STATES))
    for t in range(T - 2, -1, -1):
        At1 = A[games.action[:, t + 1], jeopardy_bucket[:, t + 1], games.since[:, t + 1]]
        nb = np.einsum("gij,gj->gi", At1, lik[:, t + 1] * beta[:, t + 1]) / scale[:, t + 1, None]
        cut = games.fresh[:, t + 1] | ~games.mask[:, t + 1]
        beta[:, t] = np.where(cut[:, None], 1.0, nb)

    gamma = alpha * beta
    gamma /= gamma.sum(axis=2, keepdims=True)
    gamma *= games.mask[..., None]

    init_counts = (gamma * games.fresh[..., None]).sum(axis=(0, 1))
    em_counts = np.zeros((STATES, EMISSIONS))
    for e in range(EMISSIONS):
        em_counts[:, e] = (gamma * (games.emission == e)[..., None]).sum(axis=(0, 1))

    tr_counts = np.zeros((ACTIONS, JEOPARDY, SINCE, STATES, STATES))
    for t in range(1, T):
        use = games.mask[:, t] & ~games.fresh[:, t]
        if not use.any():
            continue
        At = A[games.action[use, t], jeopardy_bucket[use, t], games.since[use, t]]
        xi = alpha[use, t - 1][:, :, None] * At * (lik[use, t] * beta[use, t])[:, None, :]
        xi /= xi.sum(axis=(1, 2), keepdims=True)
        np.add.at(tr_counts, (games.action[use, t], jeopardy_bucket[use, t], games.since[use, t]), xi)

    loglik = float(np.log(scale[games.mask]).sum())
    if return_gamma:
        return loglik, init_counts, tr_counts, em_counts, gamma
    return loglik, init_counts, tr_counts, em_counts

def m_step(model, init_counts, tr_counts, em_counts, l2=1.0, steps=60, lr=0.05):
    model.initial = (init_counts + 1e-3) / (init_counts + 1e-3).sum()
    model.emission = (em_counts + 1e-4) / (em_counts + 1e-4).sum(axis=1, keepdims=True)

    total = tr_counts.sum()
    n_from = tr_counts.sum(axis=4, keepdims=True)
    if model.grid:
        params = [model.W, model.K, model.V, model.X]
        offset_onehot = np.eye(2 * RUNGS - 1)[rung_offsets()]
    else:
        params = [model.W, model.U, model.V, model.X]
    if model.full:
        params.append(model.Y)
    m = [np.zeros_like(p) for p in params]
    v = [np.zeros_like(p) for p in params]
    for k in range(1, steps + 1):
        G = (tr_counts - n_from * model.transition()) / total
        if model.grid:
            action_grad = np.einsum("aij,ijo->ao", G.sum(axis=(1, 2)), offset_onehot) - 2 * l2 * model.K / total
        else:
            action_grad = G.sum(axis=(1, 2, 3)) - 2 * l2 * model.U / total
        grads = [G.sum(axis=(0, 1, 2)),
                 action_grad,
                 G.sum(axis=(0, 2, 3)) - 2 * l2 * model.V / total,
                 G.sum(axis=(0, 1, 3)) - 2 * l2 * model.X / total]
        if model.full:
            grads.append(G.sum(axis=(1, 2)) - 2 * l2 * model.Y / total)
        for i, (p, g) in enumerate(zip(params, grads)):
            m[i] = 0.9 * m[i] + 0.1 * g
            v[i] = 0.999 * v[i] + 0.001 * g * g
            p += lr * (m[i] / (1 - 0.9 ** k)) / (np.sqrt(v[i] / (1 - 0.999 ** k)) + 1e-8)


def fit(games, jeopardy_bucket, rng, restarts=4, warmup=15, iterations=1000, tol=1e-6, patience=10, l2=1.0, topology="free",
        log=print):
    prior = np.bincount(games.emission[games.mask], minlength=EMISSIONS).astype(float)
    prior /= prior.sum()
    n = games.steps()

    candidates = []
    for r in range(restarts):
        model = Model(rng, prior, cycle=r % 2 == 0, grid=topology == "grid", full=topology == "full")
        for _ in range(warmup):
            ll, *counts = forward_backward(model, games, jeopardy_bucket)
            m_step(model, *counts, l2=l2)
        candidates.append((ll, model))
        log(f"  restart {r}: {ll / n:.5f} nats/piece after {warmup} iterations")
    ll, model = max(candidates, key=lambda c: c[0])

    best_ll, best = -np.inf, None
    stale = 0
    for it in range(iterations):
        ll, *counts = forward_backward(model, games, jeopardy_bucket)
        if it % 10 == 0:
            log(f"  iteration {it}: {ll / n:.5f} nats/piece")
        if ll > best_ll + tol * n:
            stale = 0
        else:
            stale += 1
        if ll > best_ll:
            best_ll, best = ll, copy.deepcopy(model)
        if stale >= patience:
            break
        m_step(model, *counts, l2=l2)
    log(f"  converged after {it + 1} iterations: {best_ll / n:.5f} nats/piece")
    return best
