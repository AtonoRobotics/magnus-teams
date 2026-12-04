"""Speech made faster or slower without changing its pitch.

Ming's own speed control hardly moves its named voices (fast was 6% quicker,
slow 3% slower, measured 2026-12-03), so the made speech is stretched in
time instead, by WSOLA (audiotsm, MIT), chunk by chunk as it is made.

The voice is made in 0.7 of its playing time, so speech faster than
`FASTEST` would be heard before the next piece was made, with gaps between
sentences.
"""
import numpy as np
from audiotsm import wsola
from audiotsm.io.array import ArrayReader, ArrayWriter

SLOWEST = 0.75
FASTEST = 1.3
NORMAL = 1.0


def paced(chunks, speed: float):
    """`chunks` (mono float samples, as they are made) at `speed` times
    their pace. Closing it closes `chunks`."""
    try:
        if speed == NORMAL:
            yield from chunks
            return
        tsm = wsola(1, speed=speed)
        for chunk in chunks:
            reader, writer = ArrayReader(np.asarray(chunk, dtype=np.float32).reshape(1, -1)), ArrayWriter(1)
            while not reader.empty:
                tsm.read_from(reader)
                tsm.write_to(writer)
            if writer.data.size:
                yield writer.data.reshape(-1)
        writer = ArrayWriter(1)
        tsm.flush_to(writer)
        if writer.data.size:
            yield writer.data.reshape(-1)
    finally:
        chunks.close()
