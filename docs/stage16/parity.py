"""Run with PYTHONPATH=. and pass the previous stage15-plus executable."""
from docs.stage14 import verify


if __name__ == "__main__":
    verify.MATCHES += ("jstris-response", "s1-response", "s2-selection",
                       "jstris-campaign-deep", "s1-campaign-deep", "s2-campaign-deep",
                       "jstris-campaign-180")
    verify.main()
