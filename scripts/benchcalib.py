"""A machine-speed calibration for the Criterion budgets (T1068, spec/test
"Benchmarking").

The budgets in scripts/bench-budgets.json are absolute times, set on one
machine. To read them on another, a fixed piece of work is timed on both:
sorting 300,000 pseudo-random numbers (Python's sorted(), the same seeded
numbers every time), seven rounds, the median kept. The factor is how much
slower this machine is than the one the reference was taken on, and never
below 1: a faster machine keeps the budgets as written, a slower one gets
them scaled up by the factor. Nothing here decides pass or fail.
"""

from __future__ import annotations

import json
import random
import statistics
import time
from pathlib import Path

WORK = "sorted() of 300,000 seeded pseudo-random floats; median of 7 rounds"
COUNT = 300_000
ROUNDS = 7
SEED = 1068


def numbers() -> list[float]:
    """The same 300,000 numbers on every run."""
    rng = random.Random(SEED)
    return [rng.random() for _ in range(COUNT)]


def measure(rounds: int = ROUNDS) -> float:
    """Seconds the calibration work takes here: the median of ROUNDS rounds."""
    data = numbers()
    times = []
    for _ in range(rounds):
        start = time.perf_counter()
        sorted(data)
        times.append(time.perf_counter() - start)
    return statistics.median(times)


def factor(now: float, reference: float) -> float:
    """How much slower this machine is than the reference one, never below 1."""
    if reference <= 0 or now <= 0:
        return 1.0
    return max(1.0, now / reference)


def load_reference(path: Path) -> dict | None:
    """The recorded reference ({"seconds", ...}), or None when there is none
    or it cannot be read."""
    try:
        ref = json.loads(path.read_text())
        float(ref["seconds"])
    except (OSError, ValueError, KeyError, TypeError):
        return None
    return ref
