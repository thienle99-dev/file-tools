#!/usr/bin/env python3
"""Fixture generator with a fixed seed for the CSV benchmark (Phase 0).

Generates reproducible CSV covering the requirements in plan §4 and behavior
contract §8.2:

- Many numbers, many strings, mixed types, nulls.
- CSV fields with quotes, newlines, commas.
- Vietnamese Unicode and non-BMP characters (emoji).
- Duplicate groups to test group by; a constant column to test correlation.
- Target sizes 10 MB, 100 MB, 500 MB.

Run:

    python benchmarks/generate_fixtures.py --out benchmarks/data --sizes 10 100 500

Each file comes with a `.meta.json` recording the seed, row count, column count,
actual size and generator version. Re-running with the same seed produces the
same bytes.
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import json
import random
import sys
from pathlib import Path

GENERATOR_VERSION = 1

# Vietnamese names with diacritics, including non-ASCII characters.
VIETNAMESE_NAMES = [
    "Nguyễn Văn An", "Trần Thị Bình", "Lê Hoàng Cường", "Phạm Thu Dung",
    "Hoàng Minh Đức", "Vũ Thị Hằng", "Đặng Quốc Huy", "Bùi Thanh Hương",
    "Ngô Văn Khánh", "Đỗ Thị Lan", "Trịnh Minh Long", "Lý Thị Mai",
]

CATEGORIES = ["alpha", "beta", "gamma", "delta", "epsilon"]

# Non-BMP characters (emoji) to test UTF-16 surrogate pairs.
NON_BMP = ["😀", "🚀", "🇻🇳", "🧪", "📊"]

# Strings containing special CSV characters.
TRICKY_NOTES = [
    'có "quote" bên trong',
    "có, dấu phẩy",
    "có\nxuống dòng",
    'kết hợp "quote", phẩy\nvà xuống dòng',
    "bình thường",
]


def _row(rng: random.Random, row_id: int) -> list[str]:
    """Generate one row with mixed types and nulls."""
    # ~8% null cho cột số, ~5% null cho cột chuỗi.
    amount = "" if rng.random() < 0.08 else f"{rng.uniform(-1000, 10000):.4f}"
    qty = "" if rng.random() < 0.08 else str(rng.randint(0, 1000))
    # Constant column to test correlation (every row has the same value).
    constant = "42"
    # Mixed types: the numeric column sometimes holds strings.
    mixed = rng.choice(["123", "abc", "45.6", "", "true"])
    return [
        str(row_id),
        rng.choice(VIETNAMESE_NAMES),
        rng.choice(CATEGORIES),
        amount,
        qty,
        constant,
        mixed,
        rng.choice(NON_BMP),
        rng.choice(TRICKY_NOTES),
    ]


HEADER = [
    "id", "name", "category", "amount", "qty",
    "constant", "mixed", "emoji", "note",
]


def generate(path: Path, target_mb: float, seed: int) -> dict:
    """Sinh một file CSV tới gần `target_mb` MB."""
    rng = random.Random(seed)
    target_bytes = int(target_mb * 1024 * 1024)

    path.parent.mkdir(parents=True, exist_ok=True)
    hasher = hashlib.blake2b()
    rows = 0
    written = 0

    with open(path, "w", encoding="utf-8", newline="") as fh:
        writer = csv.writer(fh, quoting=csv.QUOTE_MINIMAL)
        header_line = ",".join(HEADER) + "\n"
        fh.write(header_line)
        hasher.update(header_line.encode("utf-8"))
        written += len(header_line.encode("utf-8"))

        while written < target_bytes:
            row = _row(rng, rows)
            # Write via StringIO to count bytes exactly.
            import io

            buf = io.StringIO()
            csv.writer(buf, quoting=csv.QUOTE_MINIMAL).writerow(row)
            line = buf.getvalue()
            fh.write(line)
            hasher.update(line.encode("utf-8"))
            written += len(line.encode("utf-8"))
            rows += 1

    meta = {
        "generator_version": GENERATOR_VERSION,
        "seed": seed,
        "target_mb": target_mb,
        "rows": rows,
        "columns": len(HEADER),
        "header": HEADER,
        "actual_bytes": path.stat().st_size,
        "actual_mb": round(path.stat().st_size / (1024 * 1024), 3),
        "blake2b": hasher.hexdigest(),
        "path": str(path),
    }
    meta_path = path.with_suffix(path.suffix + ".meta.json")
    meta_path.write_text(json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf-8")
    return meta


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Sinh fixture CSV tái lập được")
    parser.add_argument("--out", default="benchmarks/data", help="Thư mục đầu ra")
    parser.add_argument(
        "--sizes", type=float, nargs="+", default=[10, 100, 500],
        help="Cỡ mục tiêu tính bằng MB",
    )
    parser.add_argument("--seed", type=int, default=20261126, help="Seed cố định")
    args = parser.parse_args(argv)

    out = Path(args.out)
    results = []
    for size in args.sizes:
        # Separate seed per size so a smaller file is not a prefix of a larger one.
        seed = args.seed + int(size)
        path = out / f"fixture_{int(size)}mb.csv"
        meta = generate(path, size, seed)
        results.append(meta)
        print(
            f"{path}: {meta['rows']} dòng, {meta['columns']} cột, "
            f"{meta['actual_mb']} MB, blake2b={meta['blake2b'][:16]}…"
        )

    summary = out / "fixtures.json"
    summary.write_text(
        json.dumps({"generator_version": GENERATOR_VERSION, "fixtures": results},
                   ensure_ascii=False, indent=2),
        encoding="utf-8",
    )
    print(f"Tổng kết: {summary}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
