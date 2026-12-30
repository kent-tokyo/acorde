------------------------------- MODULE Player -------------------------------
(* Control flow of AcordePlayer in npm/player.js.

   JavaScript runs one thing at a time, but user code runs in the middle of the
   player's methods: at `await context.resume()` and inside the onposition and
   onend callbacks. `stack` holds the rest of the methods being run (top first),
   so a user call is possible when the stack is empty or a callback is on top.

   Fixed = FALSE is the code up to 3.5.0. TLC must find a counterexample for it
   (PlayerBeforeFix.cfg), which shows the invariants are able to fail.        *)
EXTENDS Naturals, Sequences

CONSTANT Fixed

VARIABLES playing, disposed, suspended, timers, timerRef, pending, stack, intent

vars == <<playing, disposed, suspended, timers, timerRef, pending, stack, intent>>

Ids == 1..3
MaxPending == 2
MaxStack == 6

Frame(k, stale) == [kind |-> k, stale |-> stale]
Cb == Frame("cb", FALSE)

Init ==
    /\ playing = FALSE /\ disposed = FALSE /\ suspended \in BOOLEAN
    /\ timers = {} /\ timerRef = 0 /\ pending = <<>> /\ stack = <<>>
    /\ intent = "halt"

\* A method that has not finished yet is out of date once the player halts.
Stale(s) == [i \in DOMAIN s |-> IF s[i].kind = "tickEnd" THEN Frame("tickEnd", TRUE) ELSE s[i]]

\* Fixed code: pause, stop and dispose cancel what is still waiting to start.
Cancel(s) == IF Fixed
    THEN [i \in DOMAIN s |-> IF s[i].kind = "seekResume" THEN Frame("seekResume", TRUE) ELSE s[i]]
    ELSE s
CancelPending == IF Fixed THEN [i \in DOMAIN pending |-> FALSE] ELSE pending

NewId == CHOOSE i \in Ids : i \notin timers
HasId == \E i \in Ids : i \notin timers

(* _start(): the old code ran the first tick before creating the interval.
   `rest` is what remains of the calling methods. *)
Start(rest) ==
    /\ playing' = TRUE
    /\ IF Fixed
         THEN /\ HasId /\ timers' = timers \cup {NewId} /\ timerRef' = NewId
              /\ stack' = <<Frame("tick", FALSE)>> \o rest
         ELSE /\ UNCHANGED <<timers, timerRef>>
              /\ stack' = <<Frame("tick", FALSE), Frame("interval", FALSE)>> \o rest

CanCall == /\ ~disposed
           /\ Len(stack) < MaxStack
           /\ IF stack = <<>> THEN TRUE ELSE Head(stack).kind = "cb"

Play ==
    /\ CanCall
    /\ intent' = "play"
    /\ IF playing THEN UNCHANGED <<playing, timers, timerRef, pending, stack>>
       ELSE IF suspended
         THEN /\ Len(pending) < MaxPending
              /\ pending' = Append(pending, TRUE)
              /\ UNCHANGED <<playing, timers, timerRef, stack>>
         ELSE Start(stack) /\ UNCHANGED pending
    /\ UNCHANGED <<disposed, suspended>>

HaltTimers == /\ timers' = timers \ {timerRef} /\ timerRef' = 0 /\ playing' = FALSE

Pause ==
    /\ CanCall
    /\ intent' = "halt"
    /\ pending' = CancelPending
    /\ IF playing THEN HaltTimers /\ stack' = Cancel(Stale(stack))
       ELSE stack' = Cancel(stack) /\ UNCHANGED <<playing, timers, timerRef>>
    /\ UNCHANGED <<disposed, suspended>>

Stop ==
    /\ CanCall
    /\ intent' = "halt"
    /\ pending' = CancelPending
    /\ HaltTimers
    /\ stack' = <<Cb>> \o Cancel(Stale(stack))
    /\ UNCHANGED <<disposed, suspended>>

Seek ==
    /\ CanCall
    /\ HaltTimers
    /\ stack' = <<Cb>> \o (IF playing THEN <<Frame("seekResume", FALSE)>> ELSE <<>>) \o Stale(stack)
    /\ UNCHANGED <<disposed, suspended, pending, intent>>

Dispose ==
    /\ CanCall
    /\ intent' = "halt"
    /\ pending' = CancelPending
    /\ HaltTimers
    /\ disposed' = TRUE
    /\ stack' = Cancel(Stale(stack))
    /\ UNCHANGED suspended

\* The playbackRate and playbackRange setters: _restart() halts, changes the
\* synthesizer and starts again if it was playing. The loop setter only changes
\* whether the end-of-range check halts, which "tickEnd" already leaves open.
Restart ==
    /\ CanCall
    /\ IF playing
         THEN IF Fixed
                THEN /\ HasId /\ timers' = (timers \ {timerRef}) \cup {NewId}
                     /\ timerRef' = NewId /\ playing' = TRUE
                     /\ stack' = <<Frame("tick", FALSE)>> \o Stale(stack)
                ELSE /\ playing' = TRUE /\ timers' = timers \ {timerRef} /\ timerRef' = 0
                     /\ stack' = <<Frame("tick", FALSE), Frame("interval", FALSE)>> \o Stale(stack)
         ELSE UNCHANGED <<playing, timers, timerRef, stack>>
    /\ UNCHANGED <<disposed, suspended, pending, intent>>

\* The context can be suspended by the browser between tasks.
Suspend ==
    /\ stack = <<>> /\ ~suspended /\ suspended' = TRUE
    /\ UNCHANGED <<playing, disposed, timers, timerRef, pending, stack, intent>>

\* `await context.resume()` returns in play().
Resume ==
    /\ stack = <<>> /\ pending # <<>>
    /\ suspended' = FALSE
    /\ IF Head(pending) /\ ~playing
         THEN Start(<<>>)
         ELSE UNCHANGED <<playing, timers, timerRef, stack>>
    /\ pending' = Tail(pending)
    /\ UNCHANGED <<disposed, intent>>

Fire ==
    /\ stack = <<>> /\ timers # {}
    /\ stack' = <<Frame("tick", FALSE)>>
    /\ UNCHANGED <<playing, disposed, suspended, timers, timerRef, pending, intent>>

\* One internal step of the method on top of the stack.
Step ==
    /\ stack # <<>> /\ Head(stack).kind # "seekResume"
    /\ LET f == Head(stack)
           rest == Tail(stack)
       IN CASE f.kind = "cb" -> stack' = rest /\ UNCHANGED <<playing, timers, timerRef>>
            [] f.kind = "tick" ->
                 /\ stack' = IF playing THEN <<Cb, Frame("tickEnd", FALSE)>> \o rest ELSE rest
                 /\ UNCHANGED <<playing, timers, timerRef>>
            [] f.kind = "tickEnd" ->
                 \* The end-of-range check, which may halt and call onend.
                 \/ stack' = rest /\ UNCHANGED <<playing, timers, timerRef>>
                 \/ /\ playing /\ (Fixed => ~f.stale)
                    /\ HaltTimers /\ stack' = <<Cb>> \o Stale(rest)
            [] f.kind = "interval" ->
                 /\ HasId /\ timers' = timers \cup {NewId} /\ timerRef' = NewId
                 /\ stack' = rest /\ UNCHANGED playing
    /\ UNCHANGED <<disposed, suspended, pending, intent>>

\* The end of seek(): call play() again if it was playing before.
SeekResume ==
    /\ stack # <<>> /\ Head(stack).kind = "seekResume"
    /\ IF Head(stack).stale \/ playing \/ disposed
         THEN stack' = Tail(stack) /\ UNCHANGED <<playing, timers, timerRef, pending>>
       ELSE IF suspended
         THEN /\ Len(pending) < MaxPending /\ pending' = Append(pending, TRUE)
              /\ stack' = Tail(stack) /\ UNCHANGED <<playing, timers, timerRef>>
         ELSE Start(Tail(stack)) /\ UNCHANGED pending
    /\ UNCHANGED <<disposed, suspended, intent>>

Next == \/ Play \/ Pause \/ Stop \/ Seek \/ Restart \/ Dispose \/ Suspend \/ Resume \/ Fire
        \/ Step \/ SeekResume

Spec == Init /\ [][Next]_vars

----------------------------------------------------------------------------
\* After pause, stop or dispose nothing starts again by itself.
HaltIsRespected == (stack = <<>> /\ intent = "halt") => ~playing
\* A disposed player has freed its synthesizer and must stay silent.
DisposedIsSilent == disposed => ~playing
\* At rest there is exactly one interval while playing and none otherwise.
NoLeakedTimer == stack = <<>> => timers = IF playing THEN {timerRef} ELSE {}
=============================================================================
