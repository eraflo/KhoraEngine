# Measures kept from one change to the next

`measures.jsonl` holds one measure per line: the step and commit it was taken at, the date, the processor,
the build, what ran it, its name, and `us` (low, middle and high, in microseconds) or `kib`.

- Compare two measures only when the processor, the build and the source are the same.
- A difference inside the low and high of the other is noise. Run a slower one again, both versions in turn,
  before believing it.
- Add lines, never change those there.
