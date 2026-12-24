#!/usr/bin/env python3 -I
"""Generate profiles/syllabi/*.json from the two temario .docx files (via macOS textutil).

Usage: python3 -I tools/gen_syllabi.py <guias_dir> <out_dir>
Fails loudly if a block's declared range or the topic total does not match.
"""
import json, re, subprocess, sys
from pathlib import Path

def text(docx: Path) -> list[str]:
    out = subprocess.run(["textutil", "-convert", "txt", "-stdout", str(docx)],
                         check=True, capture_output=True, text=True).stdout
    return [l.strip() for l in out.splitlines() if l.strip()]

BLOCK = re.compile(r"^Bloque (.+?)\s*\((\d+)[–-](\d+)\)\s*$")

def parse(lines, strip_prefix):
    blocks, cur, i = [], None, 0
    while i < len(lines):
        m = BLOCK.match(lines[i])
        if m:
            title = strip_prefix(m.group(1))
            cur = {"number": len(blocks) + 1, "title": title,
                   "range": (int(m.group(2)), int(m.group(3))), "topics": [],
                   "raw": m.group(1)}
            blocks.append(cur)
        elif cur and lines[i].isdigit() and i + 1 < len(lines):
            cur["topics"].append({"number": int(lines[i]), "title": lines[i + 1]})
            i += 1
        i += 1
    for b in blocks:
        lo, hi = b.pop("range")
        nums = [t["number"] for t in b["topics"]]
        assert nums == list(range(lo, hi + 1)), f"block {b['number']}: {nums} != {lo}..{hi}"
    return blocks

def main(guias: Path, out: Path):
    out.mkdir(parents=True, exist_ok=True)
    # Tecnólogos: "1. Fundamentos…" -> "Fundamentos…"
    tec = parse(text(guias / "Temario_D3_Tecnologos.docx"),
                lambda s: re.sub(r"^\d+\.\s*", "", s))
    for b in tec: b.pop("raw")
    assert sum(len(b["topics"]) for b in tec) == 60
    # TSE: "general del área 6 · X" / "general — X" / "específico D3 — X"
    def tse_title(s):
        return re.split(r"\s[—·]\s", s, maxsplit=1)[-1]
    tse = parse(text(guias / "Temario_D3_TSE.docx"), tse_title)
    for b in tse:
        raw = b.pop("raw")
        b["scope"] = "general" if raw.startswith("general") else "specific"
    assert sum(len(b["topics"]) for b in tse) == 64
    assert all(t["number"] <= 24 for b in tse if b["scope"] == "general" for t in b["topics"])
    docs = {
        "tec-d3": {"id": "tec-d3", "name": "Tecnólogos OPI · D3 Modelado y análisis de datos",
                   "source": "BOE-A-2025-27066", "blocks": tec},
        "tse-d3": {"id": "tse-d3", "name": "TSE OPI · D3 Modelado y análisis de datos",
                   "source": "BOE-A-2025-27065", "blocks": tse},
    }
    for k, d in docs.items():
        (out / f"{k}.json").write_text(json.dumps(d, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        print(k, len(d["blocks"]), "blocks", sum(len(b["topics"]) for b in d["blocks"]), "topics")

if __name__ == "__main__":
    main(Path(sys.argv[1]), Path(sys.argv[2]))
