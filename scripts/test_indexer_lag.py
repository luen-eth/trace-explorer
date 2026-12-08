import unittest

from indexer_lag import measure
from node_probe import ProbeError, positive


def hash_of(number):
    return "0x" + f"{number:064x}"


class FakeNode:
    def __init__(self, lag=0.2, wrong_hash=False, wrong_chain=False, stalled=False):
        self.now = 0.0
        self.lag = lag
        self.wrong_hash = wrong_hash
        self.wrong_chain = wrong_chain
        self.stalled = stalled

    def sleep(self, seconds):
        self.now += seconds

    def rpc(self, url, method, params):
        if method == "eth_chainId":
            return "0x539"
        number = (int(self.now) if not self.stalled else 0) if params[0] == "latest" else int(params[0], 16)
        return {"number": hex(number), "hash": hash_of(number)}

    def api(self, url, path, missing_ok=False):
        if path == "/status":
            return {"chain": {"chain_id": 1 if self.wrong_chain else 1337,
                              "genesis_hash": hash_of(0), "instance_id": 1},
                    "indexed": {"number": max(0, int(self.now - self.lag))}}
        height = int(path.split("/")[-1], 16)
        if self.now < height + self.lag:
            return None
        return {"block": {"number": height, "hash": hash_of(height + int(self.wrong_hash)),
                          "canonical": True}}


class LagTests(unittest.TestCase):
    def run_gate(self, fake, **kwargs):
        return measure(fake, "rpc", "api", samples=3, poll=0.1, duration=15,
                       clock=lambda: fake.now, sleep=fake.sleep, **kwargs)

    def test_measures_hash_matched_fresh_blocks(self):
        result = self.run_gate(FakeNode())
        self.assertTrue(result["passed"])
        self.assertEqual([v["number"] for v in result["samples"]], [1, 2, 3])
        self.assertGreaterEqual(result["p95_seconds"], 0.1)

    def test_slow_indexer_fails_budget(self):
        result = self.run_gate(FakeNode(lag=3.5))
        self.assertFalse(result["passed"])
        self.assertGreater(result["p95_seconds"], 3.0)

    def test_timeout_is_failure(self):
        with self.assertRaisesRegex(ProbeError, "visibility timeout"):
            self.run_gate(FakeNode(lag=8), timeout=0.5)

    def test_wrong_chain_is_failure(self):
        with self.assertRaisesRegex(ProbeError, "identity differ"):
            self.run_gate(FakeNode(wrong_chain=True))

    def test_wrong_block_is_failure(self):
        with self.assertRaisesRegex(ProbeError, "different or noncanonical"):
            self.run_gate(FakeNode(wrong_hash=True))

    def test_stalled_chain_cannot_pass_with_zero_samples(self):
        with self.assertRaisesRegex(ProbeError, "0/3 fresh samples"):
            self.run_gate(FakeNode(stalled=True))

    def test_invalid_budgets_rejected(self):
        for value in ["nan", "inf", "0", "-1"]:
            with self.assertRaises(ValueError):
                positive(value)

    def test_low_budget_rejects_fast_indexer(self):
        self.assertFalse(self.run_gate(FakeNode(), budget=0.01)["passed"])


if __name__ == "__main__":
    unittest.main()
