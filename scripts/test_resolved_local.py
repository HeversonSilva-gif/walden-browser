"""Source checks for the post-DNS local block. Does not open the browser."""
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[1]


class ResolvedLocalTests(unittest.TestCase):
    def test_literal_shield_stays_and_resolution_is_separate(self):
        network = (ROOT / "src/network.rs").read_text(encoding="utf-8")
        page = (ROOT / "src/page.rs").read_text(encoding="utf-8")
        rule = (ROOT / "core/resolved_local.blood").read_text(encoding="utf-8")
        host = (ROOT / "src/model/resolved_local.rs").read_text(encoding="utf-8")
        security = (ROOT / "SECURITY.md").read_text(encoding="utf-8")

        self.assertIn("fn local_service(url: &Url) -> bool", network)
        self.assertIn("if local_service(url)", network)
        self.assertIn("to_socket_addrs", network)
        self.assertIn("resolved_denied", network)
        self.assertIn("walden_resolved_local_v1", rule)
        self.assertIn("walden_resolved_local_v1", host)
        self.assertIn("request.allow()", page)
        self.assertNotIn("resolved_local", page)
        self.assertIn("resolução falhar", security)
        self.assertNotIn("não examina a resolução DNS", security)


if __name__ == "__main__":
    unittest.main()
