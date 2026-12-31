// Copyright 2025 eraflo
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use super::*;

/// Appends, like an input event or a contact.
#[derive(Debug, Clone, PartialEq)]
struct Happening(u32);
impl Supersedes for Happening {}

/// Replaces by name, like a recompiled module.
#[derive(Debug, Clone, PartialEq)]
struct Recompiled {
    module: &'static str,
    version: u32,
}
impl Supersedes for Recompiled {
    const COALESCES: bool = true;

    fn supersedes(&self, earlier: &Self) -> bool {
        self.module == earlier.module
    }
}

fn channel<T: Supersedes>(capacity: usize) -> Channel<T> {
    Channel::bounded(capacity, WhenFull::DropOldest)
}

// ─── Reading ────────────────────────────────────────────────────────────────

#[test]
fn a_reader_sees_what_was_sent_and_then_nothing() {
    let events = channel(8);
    let mut cursor = Cursor::default();
    events.send(Happening(1));
    events.send(Happening(2));

    assert_eq!(events.read(&mut cursor), vec![Happening(1), Happening(2)]);
    assert!(
        events.read(&mut cursor).is_empty(),
        "the same cursor does not see them twice"
    );
}

/// **The reason the cursor is the reader's.** Two agents reading the same
/// channel answer disjoint questions; neither may starve the other, and neither
/// may serialise against the other.
#[test]
fn two_readers_each_see_everything() {
    let events = channel(8);
    let (mut one, mut other) = (Cursor::default(), Cursor::default());
    events.send(Happening(1));
    events.send(Happening(2));

    assert_eq!(events.read(&mut one).len(), 2);
    assert_eq!(
        events.read(&mut other).len(),
        2,
        "the first reader took nothing from the second"
    );
}

/// A reader that subscribes after the fact still hears what is retained — a
/// system registered a frame late is not a system that missed the frame.
#[test]
fn a_reader_that_arrives_late_hears_what_is_held() {
    let events = channel(8);
    events.send(Happening(1));
    events.send(Happening(2));

    let mut latecomer = Cursor::default();
    assert_eq!(events.read(&mut latecomer).len(), 2);
}

#[test]
fn reading_is_interleaved_with_sending() {
    let events = channel(8);
    let mut cursor = Cursor::default();

    events.send(Happening(1));
    assert_eq!(events.read(&mut cursor), vec![Happening(1)]);
    events.send(Happening(2));
    assert_eq!(events.read(&mut cursor), vec![Happening(2)]);
}

// ─── Being full ─────────────────────────────────────────────────────────────

/// **A queue that discards in silence is a failure nobody can see.**
#[test]
fn dropping_the_oldest_is_counted() {
    let events: Channel<Happening> = Channel::bounded(2, WhenFull::DropOldest);
    events.send(Happening(1));
    events.send(Happening(2));
    events.send(Happening(3));

    let mut cursor = Cursor::default();
    assert_eq!(events.read(&mut cursor), vec![Happening(2), Happening(3)]);
    assert_eq!(events.dropped(), 1);
}

#[test]
fn rejecting_keeps_what_is_already_queued() {
    let events: Channel<Happening> = Channel::bounded(2, WhenFull::Reject);
    events.send(Happening(1));
    events.send(Happening(2));
    events.send(Happening(3));

    let mut cursor = Cursor::default();
    assert_eq!(
        events.read(&mut cursor),
        vec![Happening(1), Happening(2)],
        "the newcomer was refused, not the incumbent"
    );
    assert_eq!(events.dropped(), 1);
}

/// A cursor the drops have run past resumes at the oldest item still held. It
/// loses history — that is what dropping means — but never its place, which
/// would make it read the whole channel again or nothing ever again.
#[test]
fn a_cursor_left_behind_by_drops_resumes_at_the_oldest_held() {
    let events: Channel<Happening> = Channel::bounded(2, WhenFull::DropOldest);
    let mut cursor = Cursor::default();
    events.send(Happening(1));
    events.read(&mut cursor);

    events.send(Happening(2));
    events.send(Happening(3));
    events.send(Happening(4));

    assert_eq!(events.read(&mut cursor), vec![Happening(3), Happening(4)]);
    assert!(events.read(&mut cursor).is_empty());
}

/// Items withdrawn leave the reader that had read them past the end: it has nothing to skip.
#[test]
fn skipping_to_the_end_after_a_withdrawal_skips_nothing() {
    let events = channel(4);
    send_all(&events, 1..=3);
    events.read_for("reader");
    events.retain(|happening| *happening == Happening(1));

    events.skip_to_end("reader");

    assert_eq!(events.discarded(), 0);
    send_all(&events, 4..=4);
    assert_eq!(events.read_for("reader"), happenings(4..=4));
}

// ─── Catching up ────────────────────────────────────────────────────────────

/// Returns the happenings numbered `numbers`, in order.
fn happenings(numbers: std::ops::RangeInclusive<u32>) -> Vec<Happening> {
    numbers.map(Happening).collect()
}

/// Sends the happenings numbered `numbers`, in order.
fn send_all(events: &Channel<Happening>, numbers: std::ops::RangeInclusive<u32>) {
    for happening in happenings(numbers) {
        events.send(happening);
    }
}

#[test]
fn catching_up_misses_nothing_while_nothing_left() {
    let events = channel(3);
    send_all(&events, 1..=3);

    let caught_up = events.catch_up("reader");

    assert_eq!(caught_up.missed, 0, "a full channel has lost nothing");
    assert_eq!(caught_up.unread, happenings(1..=3));
}

/// The count is since the reader's last read: what it had read before it left is not missed.
#[test]
fn catching_up_counts_exactly_what_left_unread() {
    let events = channel(2);
    send_all(&events, 1..=2);
    assert_eq!(events.catch_up("reader").unread, happenings(1..=2));

    send_all(&events, 3..=7);
    let caught_up = events.catch_up("reader");

    assert_eq!(caught_up.missed, 3, "3, 4 and 5 left before they were read");
    assert_eq!(caught_up.unread, happenings(6..=7));
}

#[test]
fn a_loss_is_told_once_to_the_reader_that_missed_it() {
    let events = channel(2);
    send_all(&events, 1..=5);
    assert_eq!(events.catch_up("reader").missed, 3);

    let nothing_sent = events.catch_up("reader");
    assert_eq!(nothing_sent.missed, 0);
    assert!(nothing_sent.unread.is_empty(), "{nothing_sent:?}");

    send_all(&events, 6..=6);
    let one_sent = events.catch_up("reader");
    assert_eq!(one_sent.missed, 0, "what left now had been read");
    assert_eq!(one_sent.unread, happenings(6..=6));
}

#[test]
fn a_loss_is_told_only_to_the_reader_that_fell_behind() {
    let events = channel(2);
    events.catch_up("late");
    for number in 1..=4 {
        send_all(&events, number..=number);
        let kept_up = events.catch_up("punctual");
        assert_eq!(kept_up.missed, 0, "happening {number}");
        assert_eq!(kept_up.unread, happenings(number..=number));
    }

    let late = events.catch_up("late");

    assert_eq!(late.missed, 2);
    assert_eq!(late.unread, happenings(3..=4));
}

#[test]
fn a_reader_whose_name_is_new_missed_everything_that_left() {
    let events = channel(2);
    send_all(&events, 1..=5);
    events.catch_up("first");

    let newcomer = events.catch_up("newcomer");

    assert_eq!(newcomer.missed, 3);
    assert_eq!(newcomer.unread, happenings(4..=5));
}

/// An item refused never entered the channel: it is dropped, and no reader missed its place.
#[test]
fn a_refused_item_is_not_one_that_left() {
    let events: Channel<Happening> = Channel::bounded(2, WhenFull::Reject);
    send_all(&events, 1..=3);
    assert_eq!(events.dropped(), 1, "the premise: one was refused");

    let caught_up = events.catch_up("reader");

    assert_eq!(caught_up.missed, 0);
    assert_eq!(caught_up.unread, happenings(1..=2));
}

/// An item missed is one that left by any way but the reader's own: a skip is the reader's.
#[test]
fn an_item_drained_or_discarded_is_missed_and_one_skipped_is_not() {
    let events = channel(8);
    send_all(&events, 1..=2);
    events.drain();
    send_all(&events, 3..=5);
    events.discard_unread();
    send_all(&events, 6..=6);

    let caught_up = events.catch_up("reader");
    assert_eq!(caught_up.missed, 5, "two drained, three discarded");
    assert_eq!(caught_up.unread, happenings(6..=6));

    send_all(&events, 7..=8);
    events.skip_to_end("reader");
    let skipped = events.catch_up("reader");
    assert_eq!(skipped.missed, 0, "what it skipped counts as read");
    assert!(skipped.unread.is_empty(), "{skipped:?}");
}

#[test]
fn read_for_and_catch_up_share_a_readers_position() {
    let events = channel(2);
    send_all(&events, 1..=5);
    assert_eq!(events.read_for("reader"), happenings(4..=5));

    let caught_up = events.catch_up("reader");
    assert_eq!(caught_up.missed, 0, "what left before the last read");
    assert!(caught_up.unread.is_empty(), "{caught_up:?}");

    send_all(&events, 6..=6);
    assert_eq!(events.catch_up("reader").unread, happenings(6..=6));
    assert!(events.read_for("reader").is_empty());
}

// ─── Coalescing ─────────────────────────────────────────────────────────────

/// **Two saves of the same file between frames are one reload.** Applying the
/// older after the newer would leave the game running code the author replaced.
#[test]
fn an_item_that_supersedes_replaces_in_place() {
    let reloads = channel(8);
    reloads.send(Recompiled {
        module: "ai/guard.erg",
        version: 1,
    });
    reloads.send(Recompiled {
        module: "loot/chest.erg",
        version: 1,
    });
    reloads.send(Recompiled {
        module: "ai/guard.erg",
        version: 2,
    });

    let mut cursor = Cursor::default();
    let read = reloads.read(&mut cursor);
    assert_eq!(read.len(), 2, "{read:?}");
    assert_eq!(
        read[0].version, 2,
        "the later save won, where the first sat"
    );
    assert_eq!(read[0].module, "ai/guard.erg", "and kept its position");
}

/// The default is to append. Two collisions in one frame are two collisions,
/// and a producer that meant to send one should send one.
#[test]
fn items_that_supersede_nothing_all_arrive() {
    let events = channel(8);
    events.send(Happening(7));
    events.send(Happening(7));

    let mut cursor = Cursor::default();
    assert_eq!(events.read(&mut cursor).len(), 2);
}

/// Coalescing never drops: it replaces an unread item, so the channel cannot
/// fill up on repeats of one subject.
#[test]
fn coalescing_does_not_count_as_a_drop() {
    let reloads: Channel<Recompiled> = Channel::bounded(1, WhenFull::Reject);
    reloads.send(Recompiled {
        module: "ai/guard.erg",
        version: 1,
    });
    reloads.send(Recompiled {
        module: "ai/guard.erg",
        version: 2,
    });

    assert_eq!(reloads.dropped(), 0);
    assert_eq!(reloads.len(), 1);
}

// ─── Draining ───────────────────────────────────────────────────────────────

#[test]
fn draining_empties_the_channel() {
    let events = channel(8);
    events.send(Happening(1));
    events.send(Happening(2));

    assert_eq!(events.drain(), vec![Happening(1), Happening(2)]);
    assert!(events.is_empty());
}

/// A drain moves the stream on, so a subscriber does not then read what the
/// drain already took — the two disciplines share one position line.
#[test]
fn a_reader_does_not_see_what_a_drain_took() {
    let events = channel(8);
    let mut cursor = Cursor::default();
    events.send(Happening(1));

    events.drain();

    assert!(events.read(&mut cursor).is_empty());
}

// ─── Giving back ────────────────────────────────────────────────────────────

/// **A request given back yields to a queued one that supersedes it.** A
/// reader drained three reloads and gives them back unused; meanwhile a newer
/// save of `ai/guard.erg` was queued. The older guard reload is dropped — the
/// newer replaced it, as `send` would have — and the two others go back at
/// the front, in their order, ahead of the newer one.
#[test]
fn a_request_given_back_yields_to_a_queued_one_that_supersedes_it() {
    let reloads = channel(8);
    let version = |module, version| Recompiled { module, version };
    reloads.send(version("ai/guard.erg", 1));
    reloads.send(version("loot/chest.erg", 1));
    reloads.send(version("door.erg", 1));
    let drained = reloads.drain();
    reloads.send(version("ai/guard.erg", 2));

    reloads.restore(drained);

    let mut cursor = Cursor::default();
    assert_eq!(
        reloads.read(&mut cursor),
        vec![
            version("loot/chest.erg", 1),
            version("door.erg", 1),
            version("ai/guard.erg", 2),
        ],
        "the older guard reload yields to the newer; the others keep their order, in front"
    );
}

/// Returns a channel of two holding four: 1 and 2 were taken, then given back in front of 3 and 4.
fn holding_twice_its_capacity(when_full: WhenFull) -> Channel<Happening> {
    let events = Channel::bounded(2, when_full);
    send_all(&events, 1..=2);
    let taken = events.drain();
    send_all(&events, 3..=4);
    events.restore(taken);
    assert_eq!(events.len(), 4, "the premise: all is held");
    events
}

#[test]
fn a_channel_given_back_too_much_returns_to_its_capacity_at_the_next_send() {
    let events = holding_twice_its_capacity(WhenFull::DropOldest);

    send_all(&events, 5..=5);

    assert_eq!(events.dropped(), 3, "1, 2 and 3 made room");
    let caught_up = events.catch_up("reader");
    assert_eq!(caught_up.missed, 3);
    assert_eq!(caught_up.unread, happenings(4..=5));
}

#[test]
fn a_channel_given_back_too_much_refuses_until_it_has_room() {
    let events = holding_twice_its_capacity(WhenFull::Reject);

    send_all(&events, 5..=5);

    assert_eq!(events.dropped(), 1);
    assert_eq!(events.drain(), happenings(1..=4));
    send_all(&events, 6..=6);
    assert_eq!(events.drain(), happenings(6..=6));
}

// ─── Letting go ─────────────────────────────────────────────────────────────

/// What breaks as it is dropped, once told to; a newer one of a name replaces the former.
struct Brittle {
    name: &'static str,
    breaks: bool,
}

impl Supersedes for Brittle {
    const COALESCES: bool = true;

    fn supersedes(&self, earlier: &Self) -> bool {
        self.name == earlier.name
    }
}

impl Drop for Brittle {
    fn drop(&mut self) {
        assert!(!self.breaks, "broken as it was dropped");
    }
}

/// A way an item leaves a channel.
type Way = fn(&Channel<Brittle>);

/// **An item whose drop panics leaves the channel open.** By whatever way it leaves, the
/// panic is the caller's and the next item sent is read.
#[test]
fn an_item_whose_drop_panics_leaves_the_channel_open() {
    let sound = |name| Brittle {
        name,
        breaks: false,
    };
    let breaking = |name| Brittle { name, breaks: true };
    let ways: [(&str, Way); 5] = [
        ("replaced", |channel| {
            channel.send(Brittle {
                name: "a",
                breaks: false,
            });
        }),
        ("pushed out", |channel| {
            for name in ["b", "c"] {
                channel.send(Brittle {
                    name,
                    breaks: false,
                });
            }
        }),
        ("withdrawn", |channel| {
            channel.retain(|held| !held.breaks);
        }),
        ("discarded", |channel| channel.discard_unread()),
        ("given back too late", |channel| {
            let taken = channel.drain();
            channel.send(Brittle {
                name: "a",
                breaks: false,
            });
            channel.restore(taken);
        }),
    ];
    for (how, leave) in ways {
        let channel = Channel::bounded(2, WhenFull::DropOldest);
        channel.send(breaking("a"));

        let left = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| leave(&channel)));
        assert!(left.is_err(), "{how}: nothing broke");

        channel.send(sound("next"));
        let held = channel.drain();
        assert!(
            held.iter().any(|item| item.name == "next"),
            "{how}: the channel takes nothing more"
        );
    }
}

// ─── The handle ─────────────────────────────────────────────────────────────

/// Two handles are one channel — that is what the `Arc` is for, and what lets a
/// producer hold one while the runtime holds another.
#[test]
fn a_clone_shares_the_stream() {
    let producer = channel(8);
    let consumer = producer.clone();
    producer.send(Happening(7));

    let mut cursor = Cursor::default();
    assert_eq!(consumer.read(&mut cursor), vec![Happening(7)]);
}

#[test]
#[should_panic(expected = "hold nothing")]
fn a_channel_that_can_hold_nothing_is_refused() {
    let _: Channel<Happening> = Channel::bounded(0, WhenFull::DropOldest);
}

// ─── Discarding on purpose ──────────────────────────────────────────────────

/// **`discard_unread` empties the channel, and counts what it discarded apart
/// from what overflowed.** A channel of two takes three items — one overflows
/// — then discards the two it holds.
#[test]
fn discard_unread_empties_the_channel_and_counts_apart_from_overflow() {
    let events = channel(2);
    events.send(Happening(1));
    events.send(Happening(2));
    events.send(Happening(3));
    assert_eq!(events.dropped(), 1, "the premise: one overflowed");

    events.discard_unread();

    assert!(events.is_empty());
    assert_eq!(events.discarded(), 2);
    assert_eq!(events.dropped(), 1, "a discard is no overflow");
}

/// **A reader does not hear what was discarded**, and hears what follows.
#[test]
fn a_reader_hears_only_what_follows_a_discard() {
    let events = channel(8);
    let mut cursor = Cursor::default();
    events.send(Happening(1));
    events.send(Happening(2));

    events.discard_unread();
    events.send(Happening(3));

    assert_eq!(events.read(&mut cursor), vec![Happening(3)]);
    assert_eq!(events.drain(), vec![Happening(3)]);
}

/// **`skip_to_end` moves one named reader past its unread items** and no
/// other: the items stay for the channel's other readers, and the reader
/// hears what is sent after.
#[test]
fn skip_to_end_moves_one_named_reader_past_its_unread_items() {
    let events = channel(8);
    events.send(Happening(1));
    events.send(Happening(2));

    events.skip_to_end("skipped");

    assert!(events.read_for("skipped").is_empty());
    assert_eq!(
        events.read_for("other"),
        vec![Happening(1), Happening(2)],
        "another reader keeps them"
    );
    assert_eq!(events.len(), 2, "the items stay");
    events.send(Happening(3));
    assert_eq!(events.read_for("skipped"), vec![Happening(3)]);
    assert_eq!(events.dropped(), 0);
}

/// **`skip_to_end` counts only what the reader had not read.** It read two
/// items; a third arrives; skipping discards one.
#[test]
fn skip_to_end_counts_only_what_the_reader_had_not_read() {
    let events = channel(8);
    events.send(Happening(1));
    events.send(Happening(2));
    assert_eq!(events.read_for("reader").len(), 2);
    events.send(Happening(3));

    events.skip_to_end("reader");

    assert_eq!(events.discarded(), 1);
    assert!(events.read_for("reader").is_empty());
}

/// A channel nobody discarded from has discarded nothing.
#[test]
fn a_new_channel_has_discarded_nothing() {
    let events: Channel<Happening> = channel(4);
    events.send(Happening(1));
    let _ = events.drain();

    assert_eq!(events.discarded(), 0, "a drain is a read, not a discard");
}

// ─── Withdrawing ────────────────────────────────────────────────────────────

/// **`retain` keeps only the held items it accepts**, in their order.
#[test]
fn retain_keeps_only_the_held_items_it_accepts() {
    let events = channel(8);
    events.send(Happening(1));
    events.send(Happening(2));
    events.send(Happening(3));

    events.retain(|item| item.0 != 2);

    assert_eq!(events.drain(), vec![Happening(1), Happening(3)]);
}

// ─── Mailboxes ──────────────────────────────────────────────────────────────

/// **A mailbox holds mail while its channel holds an item**, and none on a
/// runtime without the channel.
#[test]
fn a_mailbox_holds_mail_while_its_channel_holds_an_item() {
    let mailbox = Mailbox::of::<Happening>(
        crate::agent::gorna::AgentId::new("listener"),
        Reader::Take,
        BetweenSessions::Drop,
    );
    let mut runtime = crate::runtime::Runtime::new();
    assert!(!mailbox.holds_mail(&runtime), "no channel");
    runtime.resources.insert(channel::<Happening>(4));
    assert!(!mailbox.holds_mail(&runtime), "an empty channel");

    runtime
        .resources
        .get::<Channel<Happening>>()
        .expect("inserted above")
        .send(Happening(1));

    assert!(mailbox.holds_mail(&runtime));
}
