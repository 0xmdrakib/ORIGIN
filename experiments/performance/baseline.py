"""Bounded Python CLI baseline; stdout contains only workload results."""
import sys


def main(argv):
    admitted = {"minimal": {"0"}, "recurrence": {"32", "64", "128"},
                "listcopy": {"256", "4096", "32768"}}
    if len(argv) != 2 or argv[0] not in admitted or argv[1] not in admitted[argv[0]]:
        print("usage: baseline.py <minimal|recurrence|listcopy> <admitted-size>", file=sys.stderr)
        return 2
    kind, size = argv[0], int(argv[1])
    if kind == "minimal":
        print(42)
    elif kind == "recurrence":
        value = 1
        index = 0
        while index < size:
            value = (value * 48271) % 2147483647
            index += 1
        print(value)
    else:
        original = list(range(size))
        copied = original.copy()
        original[0] = -1
        print(len(copied))
        print(copied[0])
        print(copied[-1])
        print(original[0])
    return 0


if __name__ == "__main__":
    # The other process baselines and ORIGIN emit canonical LF bytes on Windows.
    sys.stdout.reconfigure(newline="\n")
    raise SystemExit(main(sys.argv[1:]))
