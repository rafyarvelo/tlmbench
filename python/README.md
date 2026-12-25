# tlmbench

TelemetryBench for Python: read telemetry recordings (CSV, Parquet, HDF5, MAT, `.tlm`, binary and packet logs, and
formats a plugin decodes), query them as the TelemetryBench app draws them, run check sets, convert, export static
HTML viewers and show charts in the browser or a notebook. It is the same core as the app and the `tlmbench` command line, and it shares their cache.

```python
import tlmbench

rec = tlmbench.open("flight.csv")              # read once into the app's cache; nothing is written beside the file
rec.channels                                    # names, units, types
data = rec.read(["motor_rpm"], start="10 s", until="20 s")   # NumPy arrays, with "time_ns"
rec.stats(["motor_rpm"], 0, 60)                 # exact count, min, max, mean, std
rec.check("Flight acceptance")                  # a check set's results from the folder's .tlmbench/
rec.convert("out/flight.parquet", "parquet")
rec.show(["motor_rpm"])                         # its charts, in the browser or under a notebook's cell
```

`pip install tlmbench[arrow]` adds `to_arrow()`. Python 3.10 or newer; wheels for macOS (universal2), Windows x64 and
Linux x86_64 (manylinux 2.28).

- [The Python API](https://github.com/rafyarvelo/tlmbench/blob/main/docs/python-api.md)
- [The user manual](https://github.com/rafyarvelo/tlmbench/blob/main/docs/manual/README.md)
- [The app and the command line](https://github.com/rafyarvelo/tlmbench/releases)

MIT OR Apache-2.0.
