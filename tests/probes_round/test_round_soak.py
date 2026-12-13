import unittest
from round_soak import validate


def sample(ms, tick, count):
    return {"wall_ms": ms, "tick": tick, "world_ds": tick, "ticks_in_window": count,
            "p99_tick_us": 8 if count else None, "rss_bytes": 100 + tick, "private_bytes": 200 + tick,
            "overruns_in_window": 0, "runtime_errors_capped": 0}


class ReceiptTests(unittest.TestCase):
    def test_completed_and_trend(self):
        result = validate([sample(0, 3, 0), sample(4000, 43, 40)],
                          [{"elapsed_ms": 4001, "first_tick": 3, "final_tick": 43}], 4)
        self.assertEqual(result["memory"]["private_bytes"]["growth"], 40)

    def test_missing_and_short_are_not_passes(self):
        samples = [sample(0, 3, 0), sample(3000, 33, 30)]
        with self.assertRaises(ValueError):
            validate(samples, [], 4)
        with self.assertRaises(ValueError):
            validate(samples, [{"elapsed_ms": 4001, "first_tick": 3, "final_tick": 33}], 4)

    def test_stalled_clock_is_not_a_pass(self):
        with self.assertRaises(ValueError):
            validate([sample(0, 3, 0), sample(100_000, 4, 1)],
                     [{"elapsed_ms": 100_000, "first_tick": 3, "final_tick": 4}], 100)


if __name__ == "__main__":
    unittest.main()
