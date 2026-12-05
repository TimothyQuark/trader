#!/usr/bin/env python3
"""Format a RON file in place."""

import sys

if __name__ == "__main__":
    sys.dont_write_bytecode = True
    from ron_formatting import run

    raise SystemExit(run(check=False))
