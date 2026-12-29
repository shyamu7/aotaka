from http.client import HTTPConnection
import subprocess
import threading
import unittest
from unittest.mock import patch
from urllib.parse import urlencode

from browser import s2_lab


def form(**changes):
    data = dict(
        left="free",
        right="tactical",
        pps1="2.7",
        pps2="4.25",
        seed="101",
        frames="1800",
        phase="0",
    )
    return urlencode({**data, **changes}).encode()


class LabTests(unittest.TestCase):
    def test_rates_and_parameters(self):
        self.assertIn(
            "avg:11.5,raw", s2_lab.arguments(form(pps1="avg:11.5", pps2="raw"))
        )
        self.assertIn("free:cadence", s2_lab.arguments(form(right="free:cadence")))
        self.assertIn("free:swift", s2_lab.arguments(form(left="free:swift")))
        self.assertIn("free:steady", s2_lab.arguments(form(left="free:steady")))
        args = s2_lab.arguments(form(left="tactical:horizon", right="tactical@sample"))
        self.assertIn("tactical:horizon", args)
        self.assertIn("tactical@sample", args)
        self.assertIn("free:horizon16", s2_lab.arguments(form(left="free:horizon16")))
        self.assertIn("free:roof", s2_lab.arguments(form(left="free:roof")))
        self.assertIn("free:allspin", s2_lab.arguments(form(left="free:allspin")))
        args = s2_lab.arguments(
            form(left="free:horizon@sample", pps1="raw", pps2="1.23456e-7", phase=7)
        )
        self.assertEqual(
            args,
            [
                "--threads",
                "1",
                "--pps",
                "raw,1.23456e-7",
                "--phase-frames",
                "7",
                "--width",
                "8",
                "--depth",
                "3",
                "s2-duel",
                "free:horizon@sample",
                "tactical",
                "101",
                "1800",
            ],
        )
        for invalid in [
            form(pps1=v)
            for v in (
                "",
                "0",
                "-1",
                "NaN",
                "1e309",
                "1,2",
                "avg:raw",
                "avg:-5",
                "avg:avg:2",
            )
        ] + [
            form(pps2="raw", phase=1),
            form(seed=2**32),
            form(frames=0),
            form(frames=108001),
            form(phase=-1),
            form(left="--help"),
            form(right="tactical:bogus"),
            form(file="/tmp"),
            form() + b"&phase=1",
        ]:
            with self.subTest(body=invalid), self.assertRaises(ValueError):
                s2_lab.arguments(invalid)

    @patch.object(s2_lab.Handler, "log_message")
    @patch.object(s2_lab, "generate", return_value=b"viewer")
    def test_loopback_api(self, generate, _log):
        with s2_lab.server(0) as server:
            self.assertEqual(server.server_address[0], "127.0.0.1")
            thread = threading.Thread(target=server.serve_forever, args=(0.01,))
            thread.start()

            def request(path="/match", method="POST", body=None, **headers):
                conn = HTTPConnection(server.host, timeout=5)
                try:
                    if method == "POST":
                        headers.setdefault(
                            "Content-Type", "application/x-www-form-urlencoded"
                        )
                        body = form() if body is None else body
                    conn.request(method, path, body, headers)
                    response = conn.getresponse()
                    return response.status, response.read()
                finally:
                    conn.close()

            origin = server.origin
            try:
                self.assertEqual(request("/", "GET")[0], 200)
                self.assertEqual(request("/", "GET", Host="example.org")[0], 403)
                self.assertEqual(request("/other", "GET")[0], 404)
                self.assertEqual(request()[0], 403)
                self.assertEqual(request(Origin="https://example.org")[0], 403)
                self.assertEqual(request(Origin=origin, Host="example.org")[0], 403)
                self.assertEqual(request(Origin=origin, body=b"x" * 1025)[0], 400)
                self.assertEqual(request(Origin=origin, body=b"")[0], 400)
                self.assertEqual(request(Origin=origin, body=form(pps2="0"))[0], 400)
                with server.busy:
                    self.assertEqual(request(Origin=origin)[0], 409)
                generate.assert_not_called()
                generate.side_effect = subprocess.TimeoutExpired("test", 1)
                self.assertEqual(request(Origin=origin)[0], 504)
                generate.side_effect = OSError()
                self.assertEqual(request(Origin=origin)[0], 502)
                generate.side_effect = None
                self.assertEqual(request(Origin=origin), (200, b"viewer"))
            finally:
                server.shutdown()
                thread.join()
