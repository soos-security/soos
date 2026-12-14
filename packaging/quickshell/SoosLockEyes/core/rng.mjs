// Seeded randomness of the core (mulberry32). TDD red stub.

export function createRng(seed) {
  void seed;
  return {
    next() { return 0; },
    range(a, b) { void b; return a; },
    pick(options, history) { void history; return options.length > 0 ? options[0][0] : undefined; },
  };
}
