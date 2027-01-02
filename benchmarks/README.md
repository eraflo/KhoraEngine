# Measures kept from one change to the next

`cargo xtask bench` runs the workspace's benches on the last commit and on the working tree, and says what
moved; `cargo xtask bench --record "<subject>"` also adds both versions' measures to `measures.jsonl`. How to read
them: the book, *Profile performance*.

One measure per line: the change it was recorded for, the commit (`+ changes` for the working tree, whose own
commit did not exist yet), the date, the processor, the build, what ran it, its name, and `us` (low, middle and
high, in microseconds) or `kib`.

- A change is named by the **subject of its commit**, never by the number of a plan's step: the plan is deleted,
  and the next one uses the number again. `git log --grep="<subject>"` finds the commit.
- Compare a line with the other of its run: same change, same name. The machine's own pace moves by half from
  one hour to the next, so two runs say little about each other. `cargo xtask bench --against <commit>` does.
- Record once a change is done, on a quiet machine. Add lines, never change a value there.
- The lines whose `source` is not `cargo xtask bench` come from before the command. Their two versions ran minutes
  apart; the `Stamp edited … prepare` ones read an unchanged stamp half of the time.
