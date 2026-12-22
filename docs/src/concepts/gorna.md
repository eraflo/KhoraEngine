# GORNA: resource negotiation

<p class="kp-lede">A building site has one day of work to share out. The foreman asks every craftsman for a quote, hands each one an envelope of money, and each craftsman decides how to do the job with what is in it. In the evening, everyone says what they did and what it cost. GORNA is that dialogue, played between the parts of the engine for every frame's time.</p>

**GORNA** — *Goal-Oriented Resource Negotiation and Allocation* — is the dialogue
between the engine's **agents** (the parts that do the work: shadows, physics, audio,
the interface, …) and the **DCC**, the Dynamic Context Core that watches the running
game. The rule that shapes it fits in one line: **the DCC decides how much; the agent
decides how.**

This page is the overview: why the engine negotiates at all, the dialogue in brief,
the two paths it runs on, what the DCC watches, and how a developer steers it. Two
pages go deeper:

- [The protocol](./gorna-protocol.md) — the states of a round, its messages, its
  triggers, when a decision takes effect, the hard cases and the invariants.
- [The arbiter](./arbiter.md) — how the DCC decides: the cost book, the planning, the
  greedy pass and the exact search behind a shield, the frame governor, replay.

For pinning or bounding an agent in practice, see
[How-to: control GORNA adaptation](../how-to/control-gorna-adaptation.md); for
watching a live decision, [How-to: debug a frame](../how-to/debug-a-frame.md).

<figure class="kp-steps">
<div class="kp-figure-frame">

{{#include ../images/gorna/dialogue.svg}}

</div>
<ol class="kp-steps-text">
<li><strong>Every run, a report.</strong> Each agent says which way of working it ran, how long it took on each device, and how much of its work it got done.</li>
<li><strong>Something changed.</strong> The shadows took longer than their quote said. The DCC opens a new <em>epoch</em>, a numbered round of the dialogue.</li>
<li><strong>A call for offers.</strong> The DCC asks every agent switched on for an offer, and tells them the frame's target time.</li>
<li><strong>The offers.</strong> Each agent answers with its menu: every way it can do its work (a <em>row</em>), with its cost on each device, its quality, how sure the price is, and its floor — the cheapest row that keeps the game right.</li>
<li><strong>The envelopes.</strong> The DCC shares the frame's time out and publishes one <em>envelope</em> per agent: how much time and memory it may use. Never a row. Every agent receives it at the same next frame start.</li>
<li><strong>Each chooses.</strong> Every agent picks the best row whose price fits in its envelope. If nothing fits, it runs its floor and says so in its report.</li>
</ol>
</figure>

---

## Why negotiate at all

A traditional engine assigns budgets at compile time: physics gets 4 ms, rendering
gets 12 ms, audio gets the rest. Those numbers are right on exactly one machine — the
developer's — and wrong everywhere else. A laptop on battery, a workstation and a
handheld do not share a frame budget, and the same machine does not share one between
a quiet menu and a crowded fight.

GORNA replaces the fixed split with a negotiation that follows the game. Agents say
what they *can* do at several costs; the DCC watches the running system and shares
out a budget that fits *this* hardware, *this* scene, *this* moment. One binary adapts
each frame to hold its frame rate, instead of a binary tuned for one target.

**Only agents negotiate in GORNA.** The data layer does not compete here: it tunes its
own memory layout ([AGDF](./agdf.md)), watched by the DCC but never driven by it, and
never bids for the frame's time. GORNA arbitrates strategy; AGDF arbitrates layout.

## The dialogue in brief

1. **Reports.** Every agent reports every run: the row it ran and what it cost.
2. **A trigger.** When something changes — heat, a slow frame, a family switched on,
   overruns — the DCC opens an **epoch**, a numbered round.
3. **Offers.** Every agent of a family switched on offers its menu, priced from what
   it already knows.
4. **A decision.** The DCC's [arbiter](./arbiter.md) shares the frame's time and
   memory out as one **envelope** per agent.
5. **Lent at a frame start.** The allocation reaches every agent at once, at the next
   frame start, never in the middle of a frame.
6. **A choice.** Each agent picks its best row whose price fits its envelope; if none
   fits, its floor, and it says so.

| The DCC decides | The agent decides |
|---|---|
| how much time and memory each agent gets | which of its rows runs |
| when to decide again | when to step down within its envelope |
| the emergency: every agent to its floor | what its lanes say a row costs |

[The protocol](./gorna-protocol.md) states each step precisely.

## Cold path and hot path

<div class="kp-figure-frame">

{{#include ../images/gorna/paths.svg}}

</div>

GORNA runs on two clocks. The **cold path** is the DCC's own thread, 20 ticks a
second: it drains its inbox, runs the heuristics and the frame governor, and, when a
trigger is due, runs a round and publishes its allocation. The **hot path** is the
frame: at each frame start the scheduler lends the newest allocation; the installed
**layers** — each family's chosen lane, prepared at its level — run at their places
every frame; an agent is woken only for an event, and prepares a new layer beside the
installed one.

The two paths touch only through the **budget channel** and the **reports**, and the
hot path never waits on the cold one. The DCC never touches an agent's envelope: it
publishes, and the frame lends. Offers are read from prices the agents already hold:
no lane runs on the DCC's thread.

Within a phase the scheduler groups the layers into **waves** and runs each wave
concurrently. Two layers share a wave only when their declared
[contentions](./agents-and-lanes.md) are disjoint. Because a wave is concurrent, its
cost is its **critical path** — its slowest member — not the sum of its members: the
scheduler publishes its waves, and GORNA shares the frame against the maximum within a
wave and the sum across waves. Over-declaring a contention is therefore not free: it
serialises a wave that could have run concurrently, and no test reddens.

## The heuristics

Each tick, the heuristic engine (`HeuristicEngine::analyze`) runs a battery of
independent heuristics, each a near-pure function of the telemetry it reads. They
judge the frames against the **setpoint** — the frame time to aim for, below — and say
whether a round should open. A new heuristic adds to the others without touching them.

| Heuristic | Reads | Effect |
|---|---|---|
| **Thermal** | the heat state | throttling and critical: a round opens, and a pressure; both also slow the cadence, below |
| **Battery** | the battery level | low and critical: a round opens; critical is a pressure too; both also slow the cadence, below |
| **Frame time** | the frames' critical path, from 10 frames on | above 1.08 × the setpoint: a round opens; above 1.5 ×: a pressure too |
| **Stutter** | its variance | a deviation above 12 % of the setpoint: a round opens |
| **Trend** | its slope | rising by more than 12 % of the setpoint a window: a round opens before it stutters |
| **CPU load** | the processor's load | above 95 %: a round opens, and a pressure |
| **GPU load** | the frames' GPU time over the setpoint | above 90 %: a round opens; above 95 %: a pressure too |
| **Memory** | memory used against its budget | above 85 %: a round opens; above 95 %: a pressure too |
| **Allocation churn** | how much the memory used varies (its coefficient of variation) | above 0.15: an alert only, never a change |
| **Death spiral** | the pressures above | three or more at once: the `Safety` allocation, every agent at its floor |

Two of them wait on a reading: the memory heuristic is inert until a RAM budget is set
(`DccConfig::memory_budget_bytes`), and the GPU heuristic reads the graphics card's
time from the frames' timestamps (see [Telemetry](./telemetry.md#the-graphics-card)).
Without a GPU-timed frame among the last 10 (a backend without timestamp queries, a
window that presents nothing) the load is a hardware monitor's, or unknown, not 0:
on an unknown load the heuristic raises nothing, and counts no pressure.

### The setpoint: whole periods of the display

A screen shows a new image at a fixed beat: 60 times a second for many, 144 or 240 for
others. A frame faster than the beat is not seen, and one that falls between two beats
waits for the next, so frames that last 4.8 beats show for 4, then 5, and motion
stutters. The engine therefore aims for a **whole number of the display's periods**: its
**cadence** (`khora_control::frame_target::Cadence`). It is one period unless something
asks for more, and the slowest request wins:

| What asks | How many periods |
|---|---|
| The application | the fewest that stay at or under its rate; one by default |
| Heat | throttling: at most 30 frames a second; critical: at most 20 |
| The battery | low: at most 30 frames a second; critical: at most 20 |
| The machine | one more when it is late and nothing is left to lower ([the machine's pace](./arbiter.md#the-machines-pace)) |

| Display | One period | At most 30 | At most 20 |
|---|---|---|---|
| 60 Hz | 16.67 ms | 2 periods, 30 a second | 3 periods, 20 a second |
| 144 Hz | 6.94 ms | 5 periods, 28.8 a second | 8 periods, 18 a second |
| 240 Hz | 4.17 ms | 8 periods, 30 a second | 12 periods, 20 a second |

The window reads the display's rate when it opens, when it moves, when its scale changes
and when it gets the focus back. A display that gives none is taken as 60 Hz, with a
warning. A cadence that changes opens a round (`Trigger::FrameTarget`).

An application that wants its own rate provides it; nothing provided follows the display:

```rust
fn provide(&self, runtime: &mut Runtime) {
    // At most 30 frames a second, on any display.
    runtime.resources.insert(FrameTarget::Rate(30.0));
}
```

The setpoint bounds the frame a round plans for; the
[frame governor](./arbiter.md#the-cost-model-and-the-frame-governor) then sets how
much of it the agents are lent.

One firm constraint runs through all of this: **GORNA can never force a phase.**
Adaptation changes the HOW, never the WHAT.

## AdaptationMode — the developer-control surface

GORNA is a partnership, not an autocracy. How much latitude it has over an agent is
set per agent through **`AdaptationMode`** (`DccService::set_adaptation_mode`), and
each mode is a shape the round gives the agent's envelope:

- **`Learning`** *(default)* — full negotiation.
- **`Manual(row)`** — the row is pinned: the round plans it, and the agent is told to
  run it whatever its envelope.
- **`Stable`** — the agent keeps the envelope it holds while that still fits the frame
  with every other agent at its floor, and takes no upgrade; one that no longer fits
  becomes a ceiling it may not grow past. It does not flap from epoch to epoch, and it
  still steps down under pressure.
- **`Bounded { min, max }`** — the rows planned and chosen are limited to a range,
  ordered `LowPower < Balanced < HighPerformance < Custom(n)` by *n*.

A developer **hint** (`EngineHint`, `DccService::set_hint`) adds a weight
(`Prioritize`: the agent counts more or less in the share) or a cap (`Cap`: a ceiling
on its envelope's time, never below its floor).

Setting a mode or a hint, or clearing an agent's hints, opens a round
(`PolicyChanged`) once the epoch has lasted its 3 ticks. The rules compared are the
ones each agent runs, a default included: setting the rule already in force — the
default mode on an agent given none — opens none, and neither does a change put
back before its round opens. The `Safety` allocation gives every agent its floor in any
mode — safety overrides developer control. Recording and replaying the DCC's decisions
is a capability of the DCC service, not a mode: see
[the arbiter's journal](./arbiter.md#the-journal-and-why).

---

## Formalisation

*This part is for readers who want the loop stated precisely; the protocol's and the
arbiter's guarantees are in their own pages.*

**The setpoint.** Let *H* be the display's rate (60 when unknown) and
*k*(*r*) = max(1, ⌈*H*/*r* − 0.01⌉) the periods that keep to at most *r* frames a
second, the 0.01 forgiving a display that reports 59.94 for 60. With *r*<sub>app</sub>,
*r*<sub>heat</sub> and *r*<sub>battery</sub> the rates asked for (*k* = 1 where none is)
and *k*<sub>machine</sub> the machine's pace,

> *k* = max(*k*(*r*<sub>app</sub>), *k*(*r*<sub>heat</sub>), *k*(*r*<sub>battery</sub>), *k*<sub>machine</sub>), *S* = *k* / *H*.

*S* is a multiple of 1/*H* by construction, so under vertical sync each image shows for
the same *k* periods.

**The emergency.** Let *p* count the pressures raised in a tick (critical or
throttling heat, critical battery, frames averaging over 1.5 *S*, a processor over 95 %, a
graphics card whose known load is over 95 %, memory over 95 %). The GPU's load is
*g* = min(1, *t̄*<sub>gpu</sub> / *S*), *t̄*<sub>gpu</sub> the frames' mean GPU time,
while one of the last 10 frames was timed on the GPU; otherwise a monitor's
reading, or undefined, and then no pressure. The tick is a death spiral when *p* ≥ 3.

**When a round opens.** Let *k*<sub>0</sub> be the tick the last epoch opened. A
pending trigger opens epoch *e* + 1 at tick *k* when *k* − *k*<sub>0</sub> ≥ 3, or at
once when it is `Safety`; the first epoch opens at the first tick with an agent. With
nothing pending, no allocation waiting to be lent and no replay, `Refresh` becomes
pending at the first tick with *k* − *k*<sub>0</sub> ≥ *R* (*R* = 100,
`DccConfig::refresh_every_ticks`; 0 never).

**The target a round shares.** *T* = *S* · *ρ* · min(*m*, *c*), where *ρ* ∈ [0.5, 1]
is the cost model's forecast ratio (1 when it forecasts no breach), *m* ∈ [0.3, 1]
the governor's multiplier, and *c* the safety ceiling (1, 0.5 or 0.4).

- **Stated in [the protocol](./gorna-protocol.md#formalisation):** a frame fits when
  the prices are right (P-a), every agent can run (P-b), the choice replays (P-c), no
  frame mixes epochs (P-d).
- **Stated in [the arbiter](./arbiter.md#formalisation):** the exact search never
  lends less than the greedy (A-1), what is lent keeps the rules and fits (A-2), a
  round is a pure function of its record (A-3), the planned row is the row chosen
  (A-4).

## Next steps

- [The GORNA protocol](./gorna-protocol.md) — the round, message by message.
- [The arbiter](./arbiter.md) — how the DCC decides.
- [How-to: control GORNA adaptation](../how-to/control-gorna-adaptation.md) — pin,
  bound, or free an agent.
- [How-to: debug a frame](../how-to/debug-a-frame.md) — watch a live GORNA decision.
- [Agents and Lanes](./agents-and-lanes.md) — what GORNA negotiates over, and lanes
  as layers.
- [AGDF](./agdf.md) — the layout adaptation the DCC watches but does not auction.
- [Glossary](../reference/glossary.md) — GORNA, DCC, epoch, envelope, AdaptationMode,
  frame governor, budget multiplier, death spiral.
