"""Optimizer contract: maximize scores in normalized [0, 1] parameter space.

Candidate IDs are opaque strings. All candidates in an ask batch receive the same
fresh game seeds, including any reevaluations requested by the optimizer.
"""
from abc import ABC, abstractmethod
from dataclasses import dataclass


@dataclass
class Candidate:
    id: str
    unit: list


@dataclass
class Recommendation:
    index: object
    unit: list
    mean: float
    evaluations: int


@dataclass
class Feedback:
    candidate_scores: list
    best_latest: float | None
    best_id: str


class Optimizer(ABC):
    name: str

    @abstractmethod
    def ask(self) -> list[Candidate]:
        """Return a batch without advancing the optimizer or consuming randomness."""

    @abstractmethod
    def tell(self, scores: dict[str, list[float]]) -> Feedback:
        """Consume per-game scores, advance once, and identify best's evidence."""

    @abstractmethod
    def best(self) -> Recommendation | None:
        pass

    @abstractmethod
    def sample_points(self) -> list:
        """Representative unit vectors for calibration and config checks."""

    @abstractmethod
    def evaluation_counts(self, iterations: int) -> list[int]:
        """Expected candidate counts for a complete run, for budget projection."""

    @abstractmethod
    def diagnostics(self) -> dict:
        """JSON-compatible algorithm metrics for logs and status."""

    @abstractmethod
    def warnings(self, parameter_names: list[str]) -> list[str]:
        pass

    @abstractmethod
    def state(self) -> dict:
        """Versioned JSON checkpoint; immutable settings live in run.json."""
