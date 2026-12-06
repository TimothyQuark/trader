#!/usr/bin/env python3
"""Report exact spawn-count odds for one Trader encounter table and depth."""

import argparse
from pathlib import Path
import re

from scipy.stats import binom, nbinom


SPAWN_TABLES = Path(__file__).resolve().parents[1] / "assets/data/spawn_tables.ron"
MAX_EXACT_COUNT = 5
TOKEN = re.compile(
    r"""(?P<skip>\s+|//[^\n]*)|(?P<comment>/\*)|(?P<raw>r(?P<hashes>\#*)")"""
    r"""|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|[()\[\]{},:]|[^\s()\[\]{},:"'/]+""",
    re.DOTALL,
)
COMMENT_MARKER = re.compile(r"/\*|\*/")
GROUP_END = {"(": ")", "[": "]", "{": "}"}
STRING_ESCAPE = re.compile(r"""\\(?:u\{([0-9a-fA-F]{1,6})\}|((?:x[0-9a-fA-F]{2}\\)*x[0-9a-fA-F]{2})|(.))""", re.DOTALL)
ESCAPED_CHARACTER = {"'": "'", '"': '"', "\\": "\\", "n": "\n", "r": "\r", "t": "\t", "0": "\0"}


def ron_tokens(source):
    """Keep punctuation and literals intact while skipping RON comments."""
    offset = 0
    while offset < len(source):
        match = TOKEN.match(source, offset)
        if match is None:
            line = source.count("\n", 0, offset) + 1
            raise ValueError(f"unrecognized RON at line {line}")
        offset = match.end()
        if match["skip"]:
            continue
        if match["comment"]:
            nesting = 1
            while nesting:
                marker = COMMENT_MARKER.search(source, offset)
                if marker is None:
                    raise ValueError("unclosed RON block comment")
                offset = marker.end()
                nesting += 1 if marker[0] == "/*" else -1
        elif match["raw"]:
            closing = '"' + match["hashes"]
            end = source.find(closing, offset)
            if end == -1:
                raise ValueError("unclosed RON raw string")
            yield match[0] + source[offset : end + len(closing)]
            offset = end + len(closing)
        else:
            yield match[0]


class SpawnTableReader:
    """Read the fields used for spawn odds; skip unrelated RON values."""

    def __init__(self, source):
        self.tokens = iter(ron_tokens(source))
        self.current = next(self.tokens, None)

    def take(self):
        if self.current is None:
            raise ValueError("unexpected end of RON")
        token = self.current
        self.current = next(self.tokens, None)
        return token

    def accept(self, token):
        if self.current != token:
            return False
        self.take()
        return True

    def expect(self, token):
        if not self.accept(token):
            raise ValueError(f"expected {token!r}, found {self.current!r}")

    def group(self, opening, read_item):
        self.expect(opening)
        closing = GROUP_END[opening]
        while not self.accept(closing):
            yield read_item()
            if not self.accept(","):
                self.expect(closing)
                break

    def fields(self, readers):
        def field():
            name = self.take()
            self.expect(":")
            return name, readers.get(name, self.skip_value)()

        return dict(self.group("(", field))

    def skip_value(self):
        token = self.take()
        if token not in GROUP_END and self.current in GROUP_END:
            token = self.take()
        if token in GROUP_END:
            endings = [GROUP_END[token]]
            while endings:
                token = self.take()
                if token == endings[-1]:
                    endings.pop()
                elif token in GROUP_END:
                    endings.append(GROUP_END[token])

    def string(self):
        token = self.take()
        prefix, quote, value = token.partition('"')
        if prefix.startswith("r") and quote:
            return value[: -len(prefix)]
        if not token.startswith('"'):
            raise ValueError(f"expected a string, found {token!r}")

        def decode(match):
            unicode_digits, byte_escapes, character = match.groups()
            if unicode_digits:
                return chr(int(unicode_digits, 16))
            if byte_escapes:
                return bytes.fromhex(byte_escapes.replace("\\x", " ").removeprefix("x")).decode()
            if character not in ESCAPED_CHARACTER:
                raise ValueError(f"invalid string escape {match[0]!r}")
            return ESCAPED_CHARACTER[character]

        return STRING_ESCAPE.sub(decode, token[1:-1])

    def integer(self):
        token = self.take()
        digits = token.lstrip("+-")
        base = 0 if digits.startswith(("0x", "0o", "0b")) else 10
        return int(token, base)

    def target(self):
        kind = self.take()
        if kind == "Ship":
            self.expect("(")
            ship_id = self.string()
            self.accept(",")
            self.expect(")")
            return kind, ship_id
        if kind in {"Debris", "Nothing"}:
            return kind, kind
        raise ValueError(f"unknown spawn target {kind!r}")

    def tables(self):
        def table():
            return self.fields({
                "id": self.string,
                "attempts": lambda: self.fields(attempt_fields),
                "entries": lambda: list(self.group("[", entry)),
            })

        def entry():
            return self.fields({
                "target": self.target,
                "weight": self.integer,
                "weight_per_depth": self.integer,
            })

        attempt_fields = dict.fromkeys(
            ("min", "max", "offset", "per_depth", "max_rolls"), self.integer
        )
        return {
            table["id"]: table
            for table in self.fields({"tables": lambda: list(self.group("[", table))})["tables"]
        }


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
        weight = entry["weight"] + entry.get("weight_per_depth", 0) * depth_steps
        weights[target] = weights.get(target, 0) + weight
    total_weight = sum(weights.values())
    if total_weight <= 0 or any(weight < 0 for weight in weights.values()):
        raise ValueError("spawn weights must be nonnegative and have a positive total")
    if roll_max < roll_min:
        raise ValueError("attempt min must not exceed max")

    for (kind, name), weight in weights.items():
        counts = count_probabilities(roll_min, roll_max, cap, weight / total_weight)
        above_zero = max(0.0, 1.0 - counts[0])
        above_max = max(0.0, 1.0 - sum(counts))
        if kind == "Ship" and name in {"Debris", "Nothing"}:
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
        tables = SpawnTableReader(SPAWN_TABLES.read_text(encoding="utf-8")).tables()
        if args.table not in tables:
            parser.error(f"unknown spawn table {args.table!r}; available: {', '.join(tables)}")
        rows = list(probability_rows(tables[args.table], args.depth, args.tiles))
    except (OSError, ValueError, KeyError) as error:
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
