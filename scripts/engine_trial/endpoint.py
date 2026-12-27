"""gglib's endpoint, asked as any client asks it: where it is, what it calls a model, one streamed reply.

The endpoint's key is held in memory only. Whatever text leaves here has it
taken out, and `key` is given to the trial, which takes it out of its own files.
"""

from __future__ import annotations

import contextlib
import http.client
import json
import re
import socket
import threading
import time
import urllib.parse
from collections.abc import Iterable, Iterator

from .common import LIMITS, Refusal, plain, run, without

# How long the endpoint may stay silent before it is given up on, in seconds.
SILENCE = 600


class Endpoint:
    """The endpoint gglib's own programs and other clients ask, as it is running now."""

    def __init__(self, url: str, key: str | None):
        self.url, self.key = url, key

    @classmethod
    def found(cls, program: str) -> Endpoint:
        """The running endpoint, from `gglib daemon status`; a refusal when it cannot serve any model asked for."""
        _, out = run([program, "daemon", "status"], LIMITS["short"])
        where = re.search(r"^\s*Proxy:\s.* at (http://\S+)\s*$", out, re.MULTILINE)
        if not where:
            raise Refusal("gglib's endpoint is not on, and a reply is asked for through it. Turn it on first: gglib proxy")
        if re.search(r"^\s*Unpin:", out, re.MULTILINE):
            raise Refusal("gglib's endpoint serves one model only. Have it serve every model first: gglib proxy")
        key = None
        if re.search(r"^\s*API key:\s+Required\s*$", out, re.MULTILINE):
            code, held = run([program, "config", "reveal", "proxy-api-key"], LIMITS["short"], answer_only=True)
            key = held.strip()
            if code != 0 or not key:
                raise Refusal("gglib's endpoint asks for a key, and `gglib config reveal proxy-api-key` gave none")
        return cls(where.group(1).rstrip("/"), key)

    def hide(self, text: str) -> str:
        return without(text, [self.key]) if self.key else text

    @contextlib.contextmanager
    def asked(self, method: str, path: str, limit: int, body: dict | None = None) -> Iterator[http.client.HTTPResponse]:
        """The answer to one request, to be read inside. Anything but a 200 that is read whole in `limit` seconds is a refusal."""
        at = urllib.parse.urlsplit(self.url)
        connection = http.client.HTTPConnection(at.hostname or "", at.port, timeout=min(SILENCE, limit))
        headers = {"Content-Type": "application/json"}
        if self.key:
            headers["Authorization"] = f"Bearer {self.key}"
        late = threading.Event()
        timer = None
        why = ""
        try:
            connection.connect()
            timer = threading.Timer(limit, cut, (connection.sock, late))
            timer.daemon = True
            timer.start()
            connection.request(method, at.path + path, json.dumps(body) if body is not None else None, headers)
            answer = connection.getresponse()
            if answer.status == 200:
                yield answer
            else:
                # Read past the cut by the key's longest shape, so that a key across it is whole when hidden.
                why = f"{answer.status}: {answer.read(2000 + 6 * len(self.key or '')).decode('utf-8', 'replace')}"
        except (OSError, http.client.HTTPException, ValueError, KeyError, TypeError, AttributeError, IndexError) as err:
            # An error over a header's value holds the value.
            why = f"{type(err).__name__}: {err}"
        finally:
            if timer:
                timer.cancel()
            connection.close()
        if late.is_set():
            raise Refusal(f"the endpoint was still answering {method} {path} after {limit} s")
        if why:
            # Hidden before it is cut: half a key is not found.
            raise Refusal(f"the endpoint answered {method} {path} with {plain(self.hide(why))}")

    def names(self) -> dict[int, str]:
        """What the endpoint calls each model, by the model's id in the library."""
        with self.asked("GET", "/models", LIMITS["short"]) as answer:
            listed = json.loads(answer.read())["data"]
            return {int(model["gglib_id"]): str(model["id"]) for model in listed if not model.get("profile")}

    def stream(self, body: dict, limit: int) -> dict:
        """One streamed chat completion, as `gathered` reads it, with the key taken out of every text."""
        began = time.monotonic()
        asked = {**body, "stream": True, "stream_options": {"include_usage": True}}
        with self.asked("POST", "/chat/completions", limit, asked) as answer:
            found = gathered(answer, began)
        for part in ("content", "thinking", "error"):
            found[part] = self.hide(found[part])
        found["calls"] = [{part: self.hide(text) for part, text in call.items()} for call in found["calls"]]
        return found


def cut(held: socket.socket, late: threading.Event) -> None:
    """End a connection that is past its time, whatever it is in the middle of reading."""
    late.set()
    with contextlib.suppress(OSError):
        held.shutdown(socket.SHUT_RDWR)


def gathered(lines: Iterable[bytes], began: float) -> dict:
    """What a stream's frames come to.

    `content` and `thinking` are each field's text joined, `error` what went wrong, `calls` each tool
    call with its arguments joined, `first` the seconds from `began` to the
    first of any of them, `tokens` how many were written and `rate` how many a
    second: by the stream's own `timings`, else its `usage` or, without
    either, its frames, counted against the clock.
    """
    content, thinking, error, ended = "", "", "", False
    calls: dict[int, dict[str, str]] = {}
    first = last = None
    frames, timings, usage = 0, {}, {}
    for line in lines:
        if not line.startswith(b"data:"):
            continue
        data = line[5:].strip()
        if data == b"[DONE]":
            ended = True
            break
        frame = json.loads(data)
        if frame.get("error"):
            error = json.dumps(frame["error"])
            break
        timings, usage = frame.get("timings") or timings, frame.get("usage") or usage
        for choice in frame.get("choices") or []:
            delta = choice.get("delta") or {}
            wrote = [delta.get("content"), delta.get("reasoning_content"), delta.get("tool_calls")]
            if any(wrote):
                last = time.monotonic()
                first = first or last
                frames += 1
            content += wrote[0] or ""
            thinking += wrote[1] or ""
            for part in wrote[2] or []:
                call = calls.setdefault(part.get("index", 0), {"name": "", "arguments": ""})
                said = part.get("function") or {}
                call["name"] += said.get("name") or ""
                call["arguments"] += said.get("arguments") or ""
    if not ended and not error:
        error = "the stream ended before it said it was done"
    tokens = timings.get("predicted_n") or usage.get("completion_tokens") or frames
    rate = timings.get("predicted_per_second")
    if not rate and first and last > first:
        rate = tokens / (last - first)
    return {
        "content": content, "thinking": thinking, "calls": [calls[index] for index in sorted(calls)], "error": error,
        "first": first - began if first else None, "tokens": tokens, "rate": rate or None,
    }
