"""Nana optimizer factories and public contract exports. See LICENSE."""
from .contract import Candidate, Feedback, Optimizer, Recommendation


OPTIMIZERS = ("pso", "cmaes", "spsa")


def optimizer_defaults(name):
    from .cmaes import CMAES_DEFAULTS
    from .pso import PSO_DEFAULTS
    from .spsa import SPSA_DEFAULTS

    if name == "spsa":
        return SPSA_DEFAULTS
    if name == "cmaes":
        return CMAES_DEFAULTS
    if name != "pso":
        raise ValueError(f"unknown optimizer: {name}")
    return PSO_DEFAULTS


def create_optimizer(settings, center):
    from .cmaes import CMAESOptimizer
    from .pso import PSOOptimizer
    from .spsa import SPSAOptimizer

    name = settings.get("optimizer", "pso")
    if name == "spsa":
        return SPSAOptimizer.create(settings, center)
    if name == "cmaes":
        return CMAESOptimizer.create(settings, center)
    if name != "pso":
        raise ValueError(f"unknown optimizer: {name}")
    return PSOOptimizer.create(settings, center)


def restore_optimizer(settings, state):
    from .cmaes import CMAESOptimizer
    from .pso import PSOOptimizer
    from .spsa import SPSAOptimizer

    # Version-2 runs stored the bare PSO state under `pso`.
    saved = state.get("optimizer")
    if saved is None:
        saved = {"name": "pso", "version": 1, "state": state["pso"]}
    name = settings.get("optimizer", "pso")
    if saved["name"] != name:
        raise ValueError("optimizer setting does not match checkpoint")
    if name not in OPTIMIZERS:
        raise ValueError(f"unknown optimizer: {name}")
    if saved["version"] != 1:
        raise ValueError(f"unsupported {name} optimizer state version: {saved['version']}")
    if name == "cmaes":
        return CMAESOptimizer.from_state(settings, saved["state"])
    if name == "spsa":
        return SPSAOptimizer.from_state(settings, saved["state"])
    return PSOOptimizer.from_state(settings, saved["state"])
