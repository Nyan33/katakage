"""Verify the actual Linux kernel policy using only this test's own resources."""
import json
import pathlib
import socket
import subprocess
import sys
import tempfile


def listen():
    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    sock.bind(("127.0.0.1", 0))
    sock.listen()
    sock.settimeout(2)
    return sock


def assert_no_connection(listener):
    listener.setblocking(False)
    try:
        conn, _ = listener.accept()
    except BlockingIOError:
        return
    conn.close()
    raise AssertionError("an unapproved controlled socket accepted a connection")


def run(binary, output):
    reports = {}
    for mode in ("transport", "no-tcp"):
        with tempfile.TemporaryDirectory(prefix="katakage-owned-policy-") as work, \
                listen() as approved, listen() as other:
            file = pathlib.Path(work).joinpath("owned-private.txt").resolve()
            data = b"private sentinel created by this test only"
            file.write_bytes(data)
            result = subprocess.run(
                [str(binary), "--https-linux-policy-probe", mode, str(file),
                 str(approved.getsockname()[1]), str(other.getsockname()[1])],
                capture_output=True, check=True, text=True, timeout=15,
            )
            receipt = json.loads(result.stdout)
            assert receipt["landlock_abi"] >= 6, receipt
            for key in ("private_read_denied", "private_write_denied", "directory_listing_denied",
                        "tcp_bind_denied", "other_fixture_port_denied"):
                assert receipt[key] is True, receipt
            assert receipt["allowed_fixture_port_connected"] == (mode == "transport"), receipt
            assert receipt["denial_inherited_by_thread"] == (mode == "transport"), receipt
            assert receipt["new_thread_denied"] == (mode == "no-tcp"), receipt
            assert receipt["udp_denied"] == (mode == "no-tcp"), receipt
            if mode == "transport":
                conn, endpoint = approved.accept()
                with conn:
                    assert endpoint[0] == "127.0.0.1"
            else:
                assert_no_connection(approved)
            assert_no_connection(other)
            assert file.read_bytes() == data
            reports[mode] = receipt
    with listen() as endpoint, listen() as unrelated:
        result = subprocess.run(
            [str(binary), "--https-linux-broker-probe", str(endpoint.getsockname()[1])],
            capture_output=True, check=True, text=True, timeout=15,
        )
        broker = json.loads(result.stdout)
        assert broker == {"direct_network_denied_by_kernel": True,
                          "exact_endpoint_capability_issued": 1,
                          "broker_child_reaped": True}, broker
        conn, peer = endpoint.accept()
        with conn:
            assert peer[0] == "127.0.0.1"
        assert_no_connection(endpoint)
        assert_no_connection(unrelated)
        reports["exact-endpoint-broker"] = broker
    output.parent.mkdir(exist_ok=True, parents=True)
    output.write_text(json.dumps(reports, indent=2) + "\n", encoding="utf-8")
    print("PASS: child kernel policy denies owned private file read/write, directory listing and unapproved TCP.")


if __name__ == "__main__":
    run(pathlib.Path(sys.argv[1]).resolve(strict=True), pathlib.Path(sys.argv[2]))
