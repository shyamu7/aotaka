import math
import statistics


def sprt(diffs, mu1, alpha, beta):
    n = len(diffs)
    if n < 8:
        return 0.0, "continue"
    var = statistics.variance(diffs)
    if var <= 0:
        var = 1e-12
    llr = (mu1 - 0.0) / var * (sum(diffs) - n * (0.0 + mu1) / 2)
    upper = math.log((1 - beta) / alpha)
    lower = math.log(beta / (1 - alpha))
    if llr >= upper:
        return llr, "accept"
    if llr <= lower:
        return llr, "reject"
    return llr, "continue"


def score_sprt(scores, p1, alpha, beta):
    """One-sample Bernoulli score LLR against p0=0.5; draws count half.

    Fractional draw scores use a half-win/half-loss likelihood contribution.
    Unlike the Gaussian gate, this does not estimate variance from the sample.
    """
    llr = sum(score * math.log(p1 / 0.5) + (1 - score) * math.log((1 - p1) / 0.5)
              for score in scores)
    if llr >= math.log((1 - beta) / alpha):
        return llr, "accept"
    if llr <= math.log(beta / (1 - alpha)):
        return llr, "reject"
    return llr, "continue"
