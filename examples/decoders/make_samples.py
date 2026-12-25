#!/usr/bin/env python3
"""Writes the sample files the decoder plugin guide (docs/developers/decoder-plugins.md) decodes, one per tier.

    python3 examples/decoders/make_samples.py OUT_DIR

- bench.pkt   Tiers 1 and 2: packets (sync word, length, type id, CRC-16, gzip payloads) of three types: "imu"
              (fixed-width records timed by a 16-bit tick counter that wraps), "env" (one record a second, timed by
              a millisecond field) and "burst" (256 vibration samples at 10 kHz under one start time, which a
              descriptor can't express, so a payload plugin decodes it). The logger power-cycles at 90 s: every
              clock starts again from zero.
- bench.blog  Tier 3: a file header, then blocks of fixed-width records, some stored as they are and some
              zlib-compressed. Some records have no timestamp (a flag says so), the microsecond counter wraps at
              30 s, and the logger power-cycles at 100 s (a boot number counts up).
- bench.demo  Tier 4: the decoder template's made-up DEMO format, for the native (C) example.
- bench.msg   Tier 2 with a companion file: messages cut in pieces, one piece a packet, which bench.msgdef describes.
- bench.msgdef  That description: about 5 MB of made-up text naming 5,000 messages, of which bench.msg holds a few.

Standard library only. The data is deterministic, so the numbers in the guide come out the same every time.
"""

import gzip
import math
import struct
import sys
import zlib
from pathlib import Path


def crc16_ccitt(data: bytes) -> int:
    """CRC-16/CCITT-FALSE, as the descriptor's `checksum = "crc16-ccitt"` computes it."""
    crc = 0xFFFF
    for b in data:
        crc ^= b << 8
        for _ in range(8):
            crc = ((crc << 1) ^ 0x1021) if crc & 0x8000 else (crc << 1)
            crc &= 0xFFFF
    return crc


def packet(type_id: int, payload: bytes) -> bytes:
    """One bench.pkt packet: an 8-byte header (sync A5 5A, u16 stored length, u8 type, u8 flags, u16 reserved), the
    gzip-compressed payload, then the CRC-16 of header and payload, little-endian."""
    stored = gzip.compress(payload, mtime=0)
    head = b"\xa5\x5a" + struct.pack("<HBBH", len(stored), type_id, 0, 0)
    body = head + stored
    return body + struct.pack("<H", crc16_ccitt(body))


def make_pkt() -> bytes:
    out = bytearray()
    # 180 s of logging, with a power cycle at 90 s: every clock restarts at zero after it
    for boot_start, seconds in ((0.0, 90.0), (90.0, 90.0)):
        for k in range(int(seconds * 25)):  # 25 imu packets a second, 4 records each: 100 Hz
            recs = bytearray()
            for j in range(4):
                i = k * 4 + j
                t = i / 100.0  # seconds since boot
                ticks = int(t * 1000) & 0xFFFF  # a 1 kHz tick counter in 16 bits: wraps every 65.536 s
                ax = int(1000 * math.sin(2 * math.pi * 0.5 * (boot_start + t)))
                ay = int(1000 * math.cos(2 * math.pi * 0.5 * (boot_start + t)))
                az = 1000 + (i % 7) - 3
                mode = 2 if t > 5 else 1
                fault = 1 if 40 <= t < 41 else 0
                status = mode | (fault << 15)
                recs += struct.pack("<HhhhH", ticks, ax, ay, az, status)
            out += packet(1, bytes(recs))
            if k % 25 == 0:  # once a second: env
                s = k // 25
                temp = int(10 * (21.5 + 0.02 * (boot_start + s)))
                press = int(10 * (1013.2 - 0.01 * s))
                out += packet(2, struct.pack("<IhH", s * 1000, temp, press))
            if k % 125 == 0:  # every 5 s: a vibration burst of 256 samples at 10 kHz
                t0_us = int(k / 25 * 1_000_000)
                n = 256
                samples = [int(2000 * math.sin(2 * math.pi * 120 * m / 10_000)) for m in range(n)]
                out += packet(3, struct.pack("<QIHH", t0_us, 10_000, n, 0) + struct.pack(f"<{n}h", *samples))
    return bytes(out)


BLOG_RECORD = struct.Struct("<HHIfhH")  # boot, flags, t_us, volts, temp (0.1 °C), status: 16 bytes
BLOG_PERIOD_US = 10_000


def make_blog() -> bytes:
    out = bytearray(b"BLOG" + struct.pack("<HHII", 1, BLOG_RECORD.size, BLOG_PERIOD_US, 0))
    records = []
    t_start = (1 << 32) - 30_000_000  # boot 1's counter starts 30 s before it wraps
    for n in range(18_000):  # 180 s at 100 Hz
        boot = 1 if n < 10_000 else 2  # the power cycle at 100 s
        since_boot = n if boot == 1 else n - 10_000
        t_us = (t_start + since_boot * BLOG_PERIOD_US) % (1 << 32) if boot == 1 else 2_500 + since_boot * BLOG_PERIOD_US
        flags = 0
        if n % 997 == 500:  # now and then a record comes without its timestamp
            flags, t_us = 1, 0
        volts = 24.0 - 0.01 * (n / 100) + 0.05 * math.sin(n / 50)
        temp = int(10 * (30 + 5 * math.sin(n / 3000)))
        status = 3 if 2_000 <= n < 2_100 else 1
        records.append(BLOG_RECORD.pack(boot, flags, t_us, volts, temp, status))
    for b, at in enumerate(range(0, len(records), 500)):
        body = b"".join(records[at : at + 500])
        kind = 2 if b % 2 else 1  # odd blocks zlib-compressed, even ones stored as they are
        if kind == 2:
            body = zlib.compress(body, 6)
        out += struct.pack("<BBHI", kind, 0, len(records[at : at + 500]), len(body)) + body
    return bytes(out)


def make_demo() -> bytes:
    rows = 1_000
    out = bytearray(b"DEMO" + struct.pack("<I", rows))
    for i in range(rows):
        out += struct.pack("<Qfh", i * 1_000, 12.0 + 0.001 * i, i % 5 - 1)
    return bytes(out)


MSG_KINDS = (("u8", 1), ("i16", 2), ("u16", 2), ("i32", 4), ("u32", 4), ("f32", 4))


def make_msgdef(rpm_scale: float = 0.25) -> bytes:
    """The definition of bench.msg's messages. `rpm_scale` stands for a later version of it that says otherwise."""
    out = ["# Bench message definition: made up for the decoder plugin guide"]
    for k in range(5_000):
        if k == 1_234:
            out += ["MESSAGE 0x0101 ENGINE", f"  FIELD rpm u16 0 {rpm_scale} 0 rpm", "  FIELD oil_temp i16 2 0.1 0 degC"]
        elif k == 4_321:
            out += ["MESSAGE 0x0103 GPS", "  FIELD altitude f32 0 1 0 m", "  FIELD satellites u8 4 1 0 -"]
        else:
            out.append(f"MESSAGE 0x{0x1000 + k:04X} SUBSYSTEM_{k // 50:03}_STATUS_{k:04}")
            at = 0
            for j in range(20):
                kind, size = MSG_KINDS[(k + j) % len(MSG_KINDS)]
                out.append(f"  FIELD subsystem_{k // 50:03}_word_{j:02} {kind} {at} 0.0009765625 0 V")
                at += size
    return ("\n".join(out) + "\n").encode()


def make_msg(seconds: int = 60) -> bytes:
    out = bytearray()

    def message(id_: int, t_us: int, body: bytes, pieces: int) -> None:
        whole = struct.pack("<HQ", id_, t_us) + body
        size = -(-len(whole) // pieces)
        for k in range(pieces):
            payload = bytes((k, pieces)) + whole[k * size : (k + 1) * size]
            head = b"\xd5\xc8" + struct.pack("<HBBH", len(payload), 1, 0, 0) + payload
            out.extend(head + struct.pack("<H", crc16_ccitt(head)))

    for i in range(seconds * 100):  # 100 Hz of ENGINE in two pieces, a GPS every 10th, and one nobody asks to see
        t = i / 100
        rpm = int(4 * (3000 + 500 * math.sin(t / 5)))
        message(0x0101, i * 10_000, struct.pack("<Hh", rpm, int(10 * (80 + t / 10))), 2)
        message(0x1000, i * 10_000 + 1_000, bytes(12), 1)
        if i % 10 == 0:
            message(0x0103, i * 10_000 + 2_000, struct.pack("<fB", 100 + t, 9), 1)
    return bytes(out)


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    samples = {
        "bench.pkt": make_pkt(),
        "bench.blog": make_blog(),
        "bench.demo": make_demo(),
        "bench.msg": make_msg(),
        "bench.msgdef": make_msgdef(),
    }
    for name, data in samples.items():
        (out / name).write_bytes(data)
        print(f"{out / name}: {len(data):,} bytes")


if __name__ == "__main__":
    main()
