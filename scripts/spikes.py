"""Track both rolling attack chains and fixed-duration spikes in one game."""
from collections import deque


class Spikes:
    def __init__(self, label, gap=1000):
        self.label = label
        self.gap = gap  # ms for .tmr, frames for .ttrm
        self.window = deque()
        self.total = 0
        self.recent = 0

    def add(self, at, amount, totals):
        if not amount:
            return
        if self.window and at < self.window[-1][0]:
            raise ValueError("Unordered attacks")
        while self.window and at - self.window[0][0] > self.gap:
            self.recent -= self.window.popleft()[1]
        if not self.window:
            self.total = 0
        for minimum in (20, 30):
            if self.total < minimum <= self.total + amount:
                totals[f"{self.label}_{minimum}"] += 1
        self.window.append((at, amount))
        self.recent += amount
        self.total += amount
        for suffix, value in (("peak", self.total), ("one_second", self.recent)):
            key = f"{self.label}_{suffix}"
            totals[key] = max(totals[key], value)
