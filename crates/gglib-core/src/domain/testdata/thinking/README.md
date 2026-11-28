# thinking

<!-- module-docs:start -->

A recorded thinking trace and the lines `ThinkingLine` must give for it.
`agent/thinking_line_tests.rs` reads both with `include_str!`.

- `qwen38_shopbug_trace.txt` — the recorded thinking of one Qwen3.8 27B
  reply finding the bug in a toy shop project, 3,078 characters.
- `qwen38_shopbug_lines.json` — the 14 lines the research rule gives for
  it, in order, with no hold. They were written by the script below, not by
  gglib's code, with `python3 -I expected_lines.py
  qwen38_shopbug_trace.txt`, and a test that disagrees with one is a test
  of a function that is wrong.

```python
"""Expected thinking lines for a recorded trace, from the 2026-11-28 research rule (steps.py), not from gglib's code.

Two departures from steps.py, both from issue #2245's wording:
- a trailing colon is kept ("only a leading list or heading mark and a wrapping ** are dropped");
- text inside a ``` code fence gives no line (code is not a sentence).
No hold is applied here: these are the candidates in order, one per paragraph that has one.
"""
import json, re, sys
SENT = re.compile(r"(?<=[a-z\)\]`\"'])[.?!](\s+|$)")
CUT = 72
def clean(line):
    line = re.sub(r"^(#{1,6}\s+|[-*•]\s+|\d+[.)]\s+)", "", line.strip())
    return re.sub(r"^\*\*(.+?)\*\*", r"\1", line).strip()
def wordy(line):
    return len(re.findall(r"[A-Za-z_]{2,}", line)) >= 3
def first_sentence(lines):
    for line in lines[:3]:
        rest = clean(line)
        while rest:
            m = SENT.search(rest)
            sent, rest = (rest[:m.start() + 1], rest[m.end():]) if m else (rest, "")
            if wordy(sent): return clean(sent)
    return ""
def clip(line, n=CUT):
    if len(line) <= n: return line
    return line[:n].rsplit(" ", 1)[0] + "…"
def lines_of(text):
    out, fenced = [], False
    for par in re.split(r"\n\s*\n", text):
        prose = []
        for l in par.split("\n"):
            if l.strip().startswith("```"):
                fenced = not fenced
                continue
            if not fenced and l.strip(): prose.append(l)
        s = first_sentence(prose)
        if s: out.append(clip(s))
    return out
if __name__ == "__main__":
    print(json.dumps(lines_of(open(sys.argv[1]).read()), ensure_ascii=False, indent=1))
```

<!-- module-docs:end -->
