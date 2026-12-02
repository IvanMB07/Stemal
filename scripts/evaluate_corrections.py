from __future__ import annotations

import argparse
import json
import sys
import time
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

from stemal.correction import CorrectionError, LocalCorrector


def main() -> int:
    parser = argparse.ArgumentParser(description="Evaluate Stemal against a fixed Spanish spelling benchmark.")
    parser.add_argument("--model", required=True, help="Path to the GGUF model")
    parser.add_argument("--dataset", default=str(ROOT / "evaluation" / "spanish_spelling.json"))
    parser.add_argument("--output", default=str(ROOT / "evaluation" / "last_run.json"))
    args = parser.parse_args()

    cases = json.loads(Path(args.dataset).read_text(encoding="utf-8"))
    corrector = LocalCorrector(args.model)
    results = []
    totals = defaultdict(lambda: {"count": 0, "exact": 0, "errors": 0, "false_changes": 0})
    started = time.perf_counter()

    for index, case in enumerate(cases, 1):
        category = case["category"]
        bucket = totals[category]
        bucket["count"] += 1
        case_started = time.perf_counter()
        error = None
        try:
            actual = corrector.correct(case["input"])
        except CorrectionError as exc:
            actual = None
            error = str(exc)
            bucket["errors"] += 1
        elapsed = round(time.perf_counter() - case_started, 3)
        exact = actual == case["expected"]
        if exact:
            bucket["exact"] += 1
        if category == "clean" and actual != case["input"]:
            bucket["false_changes"] += 1
        results.append({
            "id": case["id"],
            "category": category,
            "input": case["input"],
            "expected": case["expected"],
            "actual": actual,
            "exact_match": exact,
            "error": error,
            "seconds": elapsed,
        })
        status = "OK" if exact else "DIFF"
        print(f"[{index:02d}/{len(cases):02d}] {status} {case['id']} ({elapsed:.2f}s)")
        if not exact:
            print(f"  esperado: {case['expected']!r}")
            print(f"  obtenido: {actual!r}")
            if error:
                print(f"  error: {error}")

    duration = round(time.perf_counter() - started, 3)
    summary = {
        "model": str(Path(args.model).resolve()),
        "dataset": str(Path(args.dataset).resolve()),
        "total_cases": len(cases),
        "exact_matches": sum(1 for item in results if item["exact_match"]),
        "exact_match_rate": round(sum(1 for item in results if item["exact_match"]) / len(cases), 4) if cases else 0,
        "duration_seconds": duration,
        "by_category": {
            name: {
                **values,
                "exact_match_rate": round(values["exact"] / values["count"], 4) if values["count"] else 0,
            }
            for name, values in totals.items()
        },
        "results": results,
    }
    output = Path(args.output)
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(summary, ensure_ascii=False, indent=2), encoding="utf-8")
    print("\n=== RESUMEN ===")
    print(f"Coincidencia exacta: {summary['exact_matches']}/{summary['total_cases']} ({summary['exact_match_rate']:.1%})")
    print(f"Duración total: {duration:.1f}s")
    for name, values in summary["by_category"].items():
        print(f"- {name}: {values['exact']}/{values['count']} ({values['exact_match_rate']:.1%}), errores={values['errors']}, cambios indebidos en textos limpios={values['false_changes']}")
    print(f"Resultados completos: {output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
