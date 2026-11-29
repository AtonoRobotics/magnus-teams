# Open work, and approved plans

The owner, 2026-11-29, after reading the thread "suggest three things you
could take over for me": Magnus found the work and drafted the follow-up,
then said "I'd send it Monday… if there's no reply by Thursday, I'd ask
Jazlyn and Emely" and nothing in the server would ever come back to it.
Asked how to solve this for all tasks, then whether an approved plan
(exact emails, sent later if a condition is met) counts as their approval:
"Yes, approve plans".

## What was wrong

The kernel could not tell finished work from work that is only paused. A
run ends one way: the model stops. What happens next lived in the reply's
words, or in a tool the model might remember (a commitment, a schedule, a
card). In the last 7 days 907 background reviews took no action in the
world, and the follow-ups of that thread went nowhere.

Two earlier answers were removed: task contracts with a verifier (to
2026-11-12, rev 147: ceremony before work, judged inside one run, nothing
that waits on the world) and the 30-minute heartbeat (to 2026-11-26: blind
re-reading by the clock, 41% of input tokens). This brings back neither:
no criteria, no freezing, no verifier, no polling by the clock.

## The choice

**Open work.** Work Magnus takes on that is not finished when its run ends
is an open item, kept by the kernel until it is done, handed back or
dropped: what it is for, where it came from (its thread or task), what it
waits on (a reply on a mail thread or from a sender, in one of the
person's watched apps), by when, and what Magnus does if the time comes
first.

**A run says where its work stands.** Magnus records it with
`work_status`: done, waiting (on what, by when, then what), needs you, or
handed back. A run that changed something, or that runs in a thread or
task with an open item, must say so before it ends. If it ends without
saying, the kernel gives it one more step and tells it why; a second
silence ends the run as before. Plain questions open nothing. This is one
call at the end, not a contract: nothing is judged and completion is
never refused.

**The kernel wakes the item, not a general review.** A new message on the
waited-for thread, or from the waited-for sender, wakes that item; so does
its deadline. A wake is a review of the person that names the item and
reads it first: what it is for, what it waits on and what to do now, with
the item's thread or task to carry on from. It takes the same wake budget
as any review. Arrivals that match no wait go to the review loop as
before. (A turn inside the item's own thread would read better, but the
thread turn is tied to returning a task's outcome today; it can follow.)

**Approved plans.** Magnus may plan a message for later with `plan_send`:
the exact send (a mail, calendar or chat send, as it would call it), a
time, and whether a reply first stops it. It is staged like any send, and
the card says when it goes and what stops it. The person's Approve is
their approval of exactly that message, as they left it after any edit.
At its time the server reads where it goes again, and sends it only if
that is still exactly what was approved (the staged item's hash), through
the gate as a staged Send is. Every email is still approved word for word
by the person; they need not be there when it goes. Nothing read later can
change it, so the Rule of Two holds.

The reply that stops a plan is the one its open work waits on, or one on
the plan's own thread or from one of its recipients. The plan stops and
the work wakes, and its review is told the plan did not go. Stopping on a
reply needs a watched app, so such a plan is refused when nothing watched
would see the reply. It goes only once a watched read has seen past its
time, so a reply that came first is never missed by a slow poll. A plan
that cannot go at its time (its tool gone, the read-back failed) returns
to the person as a plain staged send. A plan whose destination changed is
staged again, as a staged Send is. Work that closes (done, handed back,
dropped) drops its plans.

**The person sees it.** The app lists the open items, each with one line
on where it stands, and the person can drop one. Waiting is silent: chats
and notices carry only finished work or a decision, as before.

## What it replaces

Magnus's own commitments (`record_commitment` with `who: "magnus"`): a
thing Magnus says it will do is open work. The person's commitments stay
in their ledger. The review's "set up checking back yourself with
`create_schedule`" is replaced by waiting on open work.
