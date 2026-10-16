"use strict";

// Bounded Node.js CLI baseline; stdout contains only workload results.
const args = process.argv.slice(2);
const admitted = new Map([
  ["minimal", new Set(["0"])],
  ["recurrence", new Set(["32", "64", "128"])],
  ["listcopy", new Set(["256", "4096", "32768"])],
]);
if (args.length !== 2 || !admitted.has(args[0]) || !admitted.get(args[0]).has(args[1])) {
  process.stderr.write("usage: baseline.js <minimal|recurrence|listcopy> <admitted-size>\n");
  process.exitCode = 2;
} else {
  const kind = args[0];
  const size = Number(args[1]);
  if (kind === "minimal") {
    process.stdout.write("42\n");
  } else if (kind === "recurrence") {
    let value = 1;
    let index = 0;
    while (index < size) {
      value = (value * 48271) % 2147483647;
      index += 1;
    }
    process.stdout.write(`${value}\n`);
  } else {
    const original = Array.from({ length: size }, (_, index) => index);
    const copied = original.slice();
    original[0] = -1;
    process.stdout.write(`${copied.length}\n${copied[0]}\n${copied[copied.length - 1]}\n${original[0]}\n`);
  }
}
