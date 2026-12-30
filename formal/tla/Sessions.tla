------------------------------ MODULE Sessions ------------------------------
(* The editing sessions of the MCP server (crates/cli/src/mcp.rs: open_session,
   close_session, preview_edit, apply_edit, undo_edit), several at once. One
   counter numbers both sessions and proposals. A mutex makes each call one
   step. EditSession.tla covers a single session's history.

   With CheckId FALSE, apply_edit takes whatever proposal the session holds, and
   TLC must find a counterexample (SessionsNoIdCheck.cfg).                    *)
EXTENDS Naturals, FiniteSets

CONSTANTS CheckId, MaxOpen, MaxId

VARIABLES next, open, created, version, proposal, handed, sound

vars == <<next, open, created, version, proposal, handed, sound>>

Ids == 1..MaxId
None == [id |-> 0, version |-> 0]

Init ==
    /\ next = 0 /\ open = {} /\ created = {} /\ handed = {} /\ sound = TRUE
    /\ version = [s \in Ids |-> 0]
    /\ proposal = [s \in Ids |-> None]

Open ==
    /\ Cardinality(open) < MaxOpen
    /\ next < MaxId
    /\ open' = open \cup {next + 1}
    /\ created' = created \cup {next + 1}
    /\ next' = next + 1
    /\ UNCHANGED <<version, proposal, handed, sound>>

Close(s) ==
    /\ s \in open
    /\ open' = open \ {s}
    /\ UNCHANGED <<next, created, version, proposal, handed, sound>>

Preview(s) ==
    /\ s \in open /\ next < MaxId
    /\ next' = next + 1
    /\ proposal' = [proposal EXCEPT ![s] = [id |-> next + 1, version |-> version[s]]]
    /\ handed' = handed \cup {<<s, next + 1>>}
    /\ UNCHANGED <<open, created, version, sound>>

\* The client may name any proposal id it has ever seen, for any session.
Apply(s, p) ==
    /\ s \in open
    /\ proposal[s] # None
    /\ (CheckId => proposal[s].id = p)
    /\ proposal[s].version = version[s]
    /\ sound' = (sound /\ <<s, p>> \in handed /\ proposal[s].id = p)
    /\ version' = [version EXCEPT ![s] = @ + 1]
    /\ proposal' = [proposal EXCEPT ![s] = None]
    /\ UNCHANGED <<next, open, created, handed>>

Undo(s) ==
    /\ s \in open /\ version[s] > 0 /\ version[s] < MaxId
    /\ version' = [version EXCEPT ![s] = @ + 1]
    /\ proposal' = [proposal EXCEPT ![s] = None]
    /\ UNCHANGED <<next, open, created, handed, sound>>

Next ==
    \/ Open
    \/ \E s \in Ids : Close(s) \/ Preview(s) \/ Undo(s)
    \/ \E s, p \in Ids : Apply(s, p)

Spec == Init /\ [][Next]_vars

----------------------------------------------------------------------------
\* A proposal is applied only by its own id and only to its own session.
AppliedOwnProposal == sound
\* Ids are never reused: a session is never opened again and no proposal shares one.
UniqueIds == \A s \in created : \A h \in handed : h[2] # s
Bounded == Cardinality(open) <= MaxOpen /\ open \subseteq created
=============================================================================
