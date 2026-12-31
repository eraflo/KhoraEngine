# Measures kept from one change to the next

`cargo xtask bench` runs the workspace's benches on the last commit and on the working tree, and says what
moved; `cargo xtask bench --record <step>` also adds both versions' measures to `measures.jsonl`. How to read
them: the book, *Profile performance*.

One measure per line: the step it was recorded under, the commit, the date, the processor, the build, what ran
it, its name, and `us` (low, middle and high, in microseconds) or `kib`.

- Compare a line with the other of its run: same step, same name. The machine's own pace moves by half from
  one hour to the next, so two runs say little about each other. `cargo xtask bench --against <commit>` does.
- Record once a change is done, on a quiet machine. Add lines, never change those there.
- The lines of `before 7a` and `7a` come from before the command. Their two versions ran minutes apart; the
  `Stamp edited … prepare` ones read an unchanged stamp half of the time.
