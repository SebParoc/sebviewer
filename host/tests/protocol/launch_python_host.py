"""Run the Python host with the fake backend, without changing the host's code.

    python launch_python_host.py --backend fake [any sebviewer-host option...]

`--backend fake` is taken out of the command line (the host's own parser does not
know it) and `create_backend` is replaced by one that returns FakeBackend.  The
fake reads SEBVIEWER_FAKE_LOG and SEBVIEWER_FAKE_CTL (see README.md).  Without
`--backend fake` this refuses to start: tests must never reach a real screen.
"""

from __future__ import annotations

import os
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))  # host/, for sebviewer_host
sys.path.insert(0, str(HERE))


def main() -> int:
    argv = sys.argv[1:]
    try:
        i = argv.index("--backend")
    except ValueError:
        i = -1
    if i < 0 or i + 1 >= len(argv) or argv[i + 1] != "fake":
        print("launch_python_host.py: --backend fake is required", file=sys.stderr)
        return 2
    del argv[i:i + 2]

    import sebviewer_host.backends as backends
    from fake_backend import FakeBackend

    def create_backend(kind: str = "auto"):
        return FakeBackend(os.environ["SEBVIEWER_FAKE_LOG"], os.environ.get("SEBVIEWER_FAKE_CTL"))

    backends.create_backend = create_backend

    from sebviewer_host import main as host_main

    return host_main.main(argv)


if __name__ == "__main__":
    sys.exit(main())
