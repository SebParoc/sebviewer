"""Write recordings/mdns_announcement.json: what the Python host registers with zeroconf.

Nothing is sent on any network: Zeroconf is replaced by a stand-in that keeps the
ServiceInfo objects, and the interface list is made up.  A Rust host can test its own
announcement builder against this file (instance name, server name, TXT bytes, port,
addresses, and the register/update/unregister sequence as addresses come and go).
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1]))

import zeroconf  # noqa: E402

from sebviewer_host import discovery  # noqa: E402


class FakeZeroconf:
    def __init__(self, *a, **kw) -> None:
        self.calls = []

    def register_service(self, info):
        self.calls.append(("register", info))

    def update_service(self, info):
        self.calls.append(("update", info))

    def unregister_service(self, info):
        self.calls.append(("unregister", info))

    def close(self):
        self.calls.append(("close", None))


def describe(info) -> dict:
    return {
        "type": info.type,
        "name": info.name,
        "server": info.server,
        "port": info.port,
        "addresses": info.parsed_addresses(),
        "properties": {k.decode(): (v.decode() if v is not None else None) for k, v in info.properties.items()},
        "txt_hex": info.text.hex(),
    }


def run(hostname: str, interface_rounds: list[list[tuple[str, str]]]) -> dict:
    rounds = iter(interface_rounds)
    discovery.list_ipv4 = lambda: next(rounds)
    fake = FakeZeroconf()
    zeroconf.Zeroconf = lambda *a, **kw: fake
    adv = discovery.Advertiser(7788, hostname)
    adv._zc = fake
    log = []
    for _ in interface_rounds:
        adv._refresh()
    for op, info in fake.calls:
        log.append({"op": op, **(describe(info) if info is not None else {})})
    return {"hostname": hostname, "interfaces": interface_rounds, "calls": log}


def main() -> None:
    lan = [("wlp2s0", "192.168.1.20")]
    cases = [
        run("fedora", [lan]),
        run("my.pc (2)", [lan]),
        run("Sebastián's PC", [lan]),
        run("...", [lan]),
        run("a" * 60, [lan]),
        # Tailscale, Docker, VM and VPN interfaces are left out; lo is never listed.
        run("fedora", [[("wlp2s0", "192.168.1.20"), ("tailscale0", "100.101.102.103"),
                        ("docker0", "172.17.0.1"), ("enp3s0", "10.0.0.5"), ("wg0", "10.8.0.2"),
                        ("eth9", "100.64.0.1")]]),
        # Addresses change while running: update, then nothing to announce, then back.
        run("fedora", [lan, lan, [("wlp2s0", "192.168.1.21")], [], lan]),
    ]
    out = {"name": "mdns_announcement", "kind": "mdns",
           "note": "What the Python host hands to zeroconf (python-zeroconf "
                   f"{zeroconf.__version__}) for some host names and interface lists. Reference data, "
                   "not replayed against a host: announcing needs a real network.",
           "cases": cases}
    (HERE / "recordings" / "mdns_announcement.json").write_text(json.dumps(out, indent=1, ensure_ascii=False) + "\n")
    print(json.dumps(out, indent=1, ensure_ascii=False))


if __name__ == "__main__":
    main()
