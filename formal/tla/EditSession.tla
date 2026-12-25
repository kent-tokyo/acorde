---------------------------- MODULE EditSession ----------------------------
(* The MCP editing session (crates/cli/src/mcp.rs: preview_edit, apply_edit,
   undo_edit, redo_edit) over CommandStack
   (crates/core/src/model/commands/stack.rs).

   A score is the sequence of edits that produced it, so two scores are equal
   only when the same edits were applied in the same order.

   CheckVersion and ClearOnUndo are the two guards of apply_edit. With both
   FALSE (EditSessionNoGuards.cfg) TLC must find a counterexample.           *)
EXTENDS Naturals, Sequences

CONSTANTS CheckVersion, ClearOnUndo, MaxDepth

VARIABLES score, version, history, future, proposal, appliedAsPreviewed

vars == <<score, version, history, future, proposal, appliedAsPreviewed>>

Commands == {"a", "b"}
MaxLen == 4
MaxVersion == 7
None == [none |-> TRUE]

Init ==
    /\ score = <<>> /\ version = 0 /\ history = <<>> /\ future = <<>>
    /\ proposal = None /\ appliedAsPreviewed = TRUE

\* preview_edit: run the command on a copy. A newer preview replaces the old one.
Preview(c) ==
    /\ Len(score) < MaxLen
    /\ proposal' = [none |-> FALSE, cmd |-> c, version |-> version,
                    result |-> Append(score, c)]
    /\ UNCHANGED <<score, version, history, future, appliedAsPreviewed>>

\* CommandStack::execute, which drops the oldest entry beyond MaxDepth.
Execute(c) ==
    LET h == Append(history, [cmd |-> c, snapshot |-> score])
    IN /\ history' = IF Len(h) > MaxDepth THEN Tail(h) ELSE h
       /\ score' = Append(score, c)
       /\ future' = <<>>
       /\ version' = version + 1

Apply ==
    /\ proposal # None
    /\ (CheckVersion => proposal.version = version)
    /\ Len(score) < MaxLen /\ version < MaxVersion
    /\ Execute(proposal.cmd)
    /\ appliedAsPreviewed' = (appliedAsPreviewed /\ Append(score, proposal.cmd) = proposal.result)
    /\ proposal' = None

Undo ==
    /\ history # <<>> /\ version < MaxVersion
    /\ LET e == history[Len(history)]
       IN /\ score' = e.snapshot
          /\ future' = Append(future, [cmd |-> e.cmd, snapshot |-> score])
    /\ history' = SubSeq(history, 1, Len(history) - 1)
    /\ version' = version + 1
    /\ proposal' = IF ClearOnUndo THEN None ELSE proposal
    /\ UNCHANGED appliedAsPreviewed

Redo ==
    /\ future # <<>> /\ version < MaxVersion
    /\ LET e == future[Len(future)]
       IN /\ score' = e.snapshot
          /\ history' = Append(history, [cmd |-> e.cmd, snapshot |-> score])
    /\ future' = SubSeq(future, 1, Len(future) - 1)
    /\ version' = version + 1
    /\ proposal' = IF ClearOnUndo THEN None ELSE proposal
    /\ UNCHANGED appliedAsPreviewed

Next == (\E c \in Commands : Preview(c)) \/ Apply \/ Undo \/ Redo

Spec == Init /\ [][Next]_vars

----------------------------------------------------------------------------
AppliedIsPreviewed == appliedAsPreviewed

Bounded == Len(history) + Len(future) <= MaxDepth

\* Each undo snapshot, with its command, gives the state that follows it, and
\* each redo entry continues from the current score.
Consistent ==
    /\ \A i \in DOMAIN history :
          Append(history[i].snapshot, history[i].cmd) =
              IF i = Len(history) THEN score ELSE history[i + 1].snapshot
    /\ \A i \in DOMAIN future :
          future[i].snapshot =
              Append(IF i = Len(future) THEN score ELSE future[i + 1].snapshot, future[i].cmd)
=============================================================================
