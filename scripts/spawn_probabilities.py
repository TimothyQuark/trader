#!/usr/bin/env python3
"""Report exact spawn-count odds for one Trader encounter table and depth."""

import argparse
from pathlib import Path
import tomllib

from scipy.stats import binom, nbinom


SPAWN_TABLES = Path(__file__).resolve().parents[1] / "assets/data/spawn_tables.toml"
MAX_EXACT_COUNT = 5


def count_probabilities(roll_min, roll_max, cap, chance):
    """Mix binomials over the uniform, clamped number of attempts."""
    first = min(max(roll_min, 0), cap)
    last = min(max(roll_max, 0), cap)
    if chance == 0:
        return [1.0] + [0.0] * MAX_EXACT_COUNT

    probabilities = []
    for count in range(MAX_EXACT_COUNT + 1):
        if first == last:
            probabilities.append(float(binom.pmf(count, first, chance)))
            continue

        # Clamping folds several equally likely rolls onto each endpoint.
        total = (first - roll_min + 1) * binom.pmf(count, first, chance)
        total += (roll_max - last + 1) * binom.pmf(count, last, chance)
        if last - first > 1:
            # P(Binomial(n, p) = k) equals the chance that success k+1 occurs
            # on trial n+1, divided by p. Sum the interior with a CDF difference.
            upper = nbinom.cdf(last - 1 - count, count + 1, chance)
            lower = nbinom.cdf(first - count, count + 1, chance)
            total += (upper - lower) / chance
        probabilities.append(float(total / (roll_max - roll_min + 1)))
    return probabilities


def probability_rows(table, depth, tiles):
    attempts = table["attempts"]
    depth_steps = max(depth, 1) - 1
    shift = attempts["offset"] + attempts["per_depth"] * depth_steps
    roll_min = attempts["min"] + shift
    roll_max = attempts["max"] + shift
    cap = min(attempts.get("max_rolls", roll_max), roll_max)
    if tiles is not None:
        cap = min(cap, tiles)
    cap = max(cap, 0)

    weights = {}
    for entry in table["entries"]:
        target = entry["target"]
        kind = target["kind"]
        if kind == "ship":
            name = target["id"]
            if not isinstance(name, str):
                raise ValueError("spawn target id must be a string")
        elif kind in ("debris", "nothing"):
            name = kind.capitalize()
        else:
            raise ValueError(f"unknown spawn target {kind!r}")

        key = (kind, name)
        weight = entry["weight"] + entry.get("weight_per_depth", 0) * depth_steps
        weights[key] = weights.get(key, 0) + weight
    total_weight = sum(weights.values())
    if total_weight <= 0 or any(weight < 0 for weight in weights.values()):
        raise ValueError("spawn weights must be nonnegative and have a positive total")
    if roll_max < roll_min:
        raise ValueError("attempt min must not exceed max")

    for (kind, name), weight in weights.items():
        counts = count_probabilities(roll_min, roll_max, cap, weight / total_weight)
        above_zero = max(0.0, 1.0 - counts[0])
        above_max = max(0.0, 1.0 - sum(counts))
        if kind == "ship" and name in {"Debris", "Nothing"}:
            name = f"Ship({name})"
        yield name, counts[0], above_zero, *counts[1:], above_max


def main():
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog="'Nothing' counts empty outcomes on actual rolls, not attempts skipped by a cap.",
    )
    parser.add_argument("table", help="spawn table ID, such as empty_space")
    parser.add_argument("depth", type=int, help="map depth (values below 1 count as 1)")
    parser.add_argument(
        "--tiles", type=int, metavar="N",
        help="eligible spawn tiles; omit to assume all rolled attempts can be placed",
    )
    args = parser.parse_args()
    if args.tiles is not None and args.tiles < 0:
        parser.error("--tiles must be nonnegative")

    try:
        with SPAWN_TABLES.open("rb") as source:
            tables = {table["id"]: table for table in tomllib.load(source)["tables"]}
        if args.table not in tables:
            parser.error(f"unknown spawn table {args.table!r}; available: {', '.join(tables)}")
        rows = list(probability_rows(tables[args.table], args.depth, args.tiles))
    except (OSError, ValueError, KeyError, TypeError) as error:
        parser.error(f"{SPAWN_TABLES}: {error}")

    headers = ["Target", "0", ">0", *map(str, range(1, MAX_EXACT_COUNT + 1)), f">{MAX_EXACT_COUNT}"]
    formatted_rows = [
        [target.replace("|", r"\|"), *(f"{value:.2%}" for value in probabilities)]
        for target, *probabilities in rows
    ]
    widths = [max(map(len, column)) for column in zip(headers, *formatted_rows)]

    def print_row(cells):
        target = cells[0].ljust(widths[0])
        percentages = [cell.rjust(width) for cell, width in zip(cells[1:], widths[1:])]
        print("| " + " | ".join([target, *percentages]) + " |")

    print_row(headers)
    print_row(["-" * widths[0], *("-" * (width - 1) + ":" for width in widths[1:])])
    for row in formatted_rows:
        print_row(row)


if __name__ == "__main__":
    main()
