"""PNG files read, compared and written with the standard library alone.

`gglib draw` writes 8-bit PNGs that are not interlaced, and that is all this
reads: anything else is a `BadPicture` that says what it is.
"""

from __future__ import annotations

import struct
import zlib

SIGNATURE = b"\x89PNG\r\n\x1a\n"
CHANNELS = {0: 1, 2: 3, 4: 2, 6: 4}


class BadPicture(Exception):
    """Why a file is not a picture this reads."""


class Picture:
    """A decoded PNG: its size, its chunks' names in order, and its rows of pixels."""

    def __init__(self, width: int, height: int, colour: int, rows: list[bytes], chunks: list[str]):
        self.width, self.height, self.colour, self.rows, self.chunks = width, height, colour, rows, chunks

    @property
    def size(self) -> str:
        return f"{self.width}x{self.height}"


def chunks_of(path: str) -> list[tuple[str, bytes]]:
    """A PNG's chunks, each held to its checksum."""
    try:
        with open(path, "rb") as handle:
            data = handle.read()
    except OSError as err:
        raise BadPicture(f"it could not be read: {err.strerror}") from err
    if data[:8] != SIGNATURE:
        raise BadPicture("it is not a PNG")
    at, found = 8, []
    while at < len(data):
        if at + 12 > len(data):
            raise BadPicture("it is cut short")
        (length,) = struct.unpack_from(">I", data, at)
        kind, body = data[at + 4: at + 8], data[at + 8: at + 8 + length]
        if at + 12 + length > len(data):
            raise BadPicture("it is cut short")
        (check,) = struct.unpack_from(">I", data, at + 8 + length)
        name = kind.decode("latin-1")
        if zlib.crc32(kind + body) != check:
            raise BadPicture(f"its {name} chunk does not match its checksum")
        found.append((name, body))
        at += 12 + length
    if not found or found[0][0] != "IHDR" or len(found[0][1]) != 13 or found[-1][0] != "IEND":
        raise BadPicture("it does not start with IHDR and end with IEND")
    if any(name == "IEND" and body for name, body in found):
        raise BadPicture("its IEND chunk is not empty")
    return found


def unfilter(kind: int, line: bytearray, above: bytes, channels: int) -> None:
    """Undo one row's filter in place."""
    if kind == 1:
        for i in range(channels, len(line)):
            line[i] = (line[i] + line[i - channels]) & 255
    elif kind == 2:
        for i, up in enumerate(above):
            line[i] = (line[i] + up) & 255
    elif kind == 3:
        for i, up in enumerate(above):
            left = line[i - channels] if i >= channels else 0
            line[i] = (line[i] + ((left + up) >> 1)) & 255
    elif kind == 4:
        for i, up in enumerate(above):
            left = line[i - channels] if i >= channels else 0
            corner = above[i - channels] if i >= channels else 0
            guess = left + up - corner
            by_left, by_up, by_corner = abs(guess - left), abs(guess - up), abs(guess - corner)
            if by_left <= by_up and by_left <= by_corner:
                nearest = left
            else:
                nearest = up if by_up <= by_corner else corner
            line[i] = (line[i] + nearest) & 255
    elif kind != 0:
        raise BadPicture(f"it has a row of filter {kind}")


def unpacked(data: bytes) -> bytes:
    """The one zlib stream `data` is, unpacked, with nothing after its end."""
    stream = zlib.decompressobj()
    try:
        raw = stream.decompress(data) + stream.flush()
    except zlib.error as err:
        raise BadPicture(f"its pixels do not unpack: {err}") from err
    if not stream.eof:
        raise BadPicture("its pixels do not unpack: they are cut short")
    if stream.unused_data:
        raise BadPicture(f"its IDAT holds {len(stream.unused_data)} bytes after its pixels")
    return raw


def read(path: str) -> Picture:
    """The picture at `path`, decoded."""
    chunks = chunks_of(path)
    width, height, depth, colour, _, _, interlace = struct.unpack(">IIBBBBB", chunks[0][1])
    if depth != 8 or interlace != 0 or colour not in CHANNELS:
        raise BadPicture(f"depth {depth}, colour type {colour}, interlace {interlace} is not what gglib draws")
    channels = CHANNELS[colour]
    stride = width * channels
    raw = unpacked(b"".join(body for name, body in chunks if name == "IDAT"))
    if len(raw) != height * (stride + 1):
        raise BadPicture(f"it holds {len(raw)} bytes of pixels, and {width}x{height} needs {height * (stride + 1)}")
    rows: list[bytes] = []
    above = bytes(stride)
    for y in range(height):
        at = y * (stride + 1)
        line = bytearray(raw[at + 1: at + 1 + stride])
        unfilter(raw[at], line, above, channels)
        above = bytes(line)
        rows.append(above)
    return Picture(width, height, colour, rows, [name for name, _ in chunks])


def difference(old: Picture, new: Picture) -> tuple[float, int] | None:
    """The share of pixels that differ, and the largest difference in one channel.

    None when the two are not of one shape, so have no pixels to pair.
    """
    if (old.width, old.height, old.colour) != (new.width, new.height, new.colour):
        return None
    channels, differ, largest = CHANNELS[old.colour], 0, 0
    for a, b in zip(old.rows, new.rows):
        if a == b:
            continue
        largest = max(largest, max(abs(x - y) for x, y in zip(a, b)))
        differ += sum(a[i: i + channels] != b[i: i + channels] for i in range(0, len(a), channels))
    return differ / (old.width * old.height), largest


def write(path: str, width: int, height: int, colour: int, rows: list[bytes], extra: list[tuple[bytes, bytes]] = ()) -> None:
    """Write an 8-bit PNG, with `extra` chunks before its end."""

    def chunk(kind: bytes, body: bytes) -> bytes:
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

    body = zlib.compress(b"".join(b"\0" + row for row in rows), 6)
    with open(path, "wb") as out:
        out.write(SIGNATURE + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, colour, 0, 0, 0)))
        out.write(chunk(b"IDAT", body))
        for kind, data in extra:
            out.write(chunk(kind, data))
        out.write(chunk(b"IEND", b""))


def side_by_side(old: Picture, new: Picture, path: str) -> None:
    """Write the two next to each other as one picture, `old` on the left."""
    gap = b"\xff" * (8 * CHANNELS[old.colour])
    rows = [a + gap + b for a, b in zip(old.rows, new.rows)]
    write(path, old.width * 2 + 8, old.height, old.colour, rows)


def mask(path: str, width: int, height: int) -> None:
    """Write a grey mask: a white rectangle over the middle, black around it."""
    left, right = width * 3 // 10, width * 7 // 10
    edge = bytes(width)
    middle = bytes(left) + b"\xff" * (right - left) + bytes(width - right)
    top, bottom = height * 3 // 10, height * 7 // 10
    write(path, width, height, 0, [middle if top <= y < bottom else edge for y in range(height)])
