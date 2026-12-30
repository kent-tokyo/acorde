/-!
Mirrors `measure_sequence` (`crates/core/src/model/repeat.rs`) without its
length limit, and shows that the jumps alone end the walk.
-/

namespace Acorde.Repeat

inductive Right where
  | plain | repeatEnd | repeatBoth
deriving DecidableEq

inductive Nav where
  | none | segno | coda | toCoda | fine
  | daCapo | daCapoAlFine | daCapoAlCoda
  | dalSegno | dalSegnoAlFine | dalSegnoAlCoda
deriving DecidableEq

/-- `begin_end` is an ending of one bar; `end` closes a `begin`. -/
inductive Kind where
  | first | mid | last | single
deriving DecidableEq

structure Volta where
  /-- The passes the ending is played on. -/
  passes : List Nat
  kind : Kind

structure Measure where
  /-- `RepeatStart` or `RepeatBoth` on the left. -/
  opens : Bool
  right : Right
  nav : Nav
  volta : Option Volta

instance : Inhabited Measure := ⟨⟨false, .plain, .none, .none⟩⟩

structure State where
  i : Nat
  start : Nat
  pass : Nat
  jumps : List Nat
  /-- D.C./D.S. marks not yet taken. -/
  unused : List Bool
  nav : Bool
  navFine : Bool
  navCoda : Bool

def lastIndex (p : Measure → Bool) (ms : List Measure) : Option Nat :=
  (ms.zipIdx.filterMap fun (m, j) => if p m then some j else none).getLast?

/-- Index after the ending that begins at `j - 1`. -/
def skipEnding (ms : List Measure) (j : Nat) : Nat :=
  match (ms.drop j).findIdx? fun m => (m.volta.map (·.kind == .last)).getD false with
  | some k => j + k + 1
  | none => max j ms.length

def lastPassFrom (ms : List Measure) (i start pass : Nat) : Nat :=
  let rec go (j : Nat) (last : Nat) (fuel : Nat) : Nat :=
    match fuel with
    | 0 => last
    | fuel + 1 =>
      if j < ms.length ∧ (j ≤ i ∨ (ms[j]!).volta.isSome) then
        let top := match (ms[j]!).volta with
          | some v => v.passes.foldl max 1
          | none => 1
        go (j + 1) (if (ms[j]!).volta.isSome then max last top else last) fuel
      else last
  go start pass (ms.length + 1)

def target (ms : List Measure) : Nav → Option (Nat × Bool × Bool)
  | .daCapo => some (0, false, false)
  | .daCapoAlFine => some (0, true, false)
  | .daCapoAlCoda => some (0, false, true)
  | .dalSegno => (lastIndex (·.nav == .segno) ms).map (·, false, false)
  | .dalSegnoAlFine => (lastIndex (·.nav == .segno) ms).map (·, true, false)
  | .dalSegnoAlCoda => (lastIndex (·.nav == .segno) ms).map (·, false, true)
  | _ => none

/-- Times each repeat end can still jump back. -/
def budget (jumps : List Nat) : Nat := (jumps.map (255 - ·)).sum

def marks (unused : List Bool) : Nat := unused.countP id

theorem budget_set (l : List Nat) (i v : Nat) (h : l[i]? = some v) (hv : v < 255) :
    budget (l.set i (v + 1)) < budget l := by
  induction l generalizing i with
  | nil => simp at h
  | cons a l ih =>
    cases i with
    | zero =>
      simp at h
      subst h
      simp only [budget, List.set_cons_zero, List.map_cons, List.sum_cons]
      omega
    | succ i =>
      simp at h
      have := ih i h
      simp only [budget, List.set_cons_succ, List.map_cons, List.sum_cons] at this ⊢
      omega

theorem marks_set (l : List Bool) (i : Nat) (h : l[i]? = some true) :
    marks (l.set i false) < marks l := by
  induction l generalizing i with
  | nil => simp at h
  | cons a l ih =>
    cases i with
    | zero =>
      simp at h
      subst h
      simp [marks]
    | succ i =>
      simp at h
      have := ih i h
      simp only [marks, List.set_cons_succ, List.countP_cons] at this ⊢
      omega

theorem le_skipEnding (ms : List Measure) (j : Nat) : j ≤ skipEnding ms j := by
  unfold skipEnding
  split <;> omega

/-- A list of bars of a score with `n` bars. -/
abbrev Bars (n : Nat) := { l : List Nat // ∀ j ∈ l, j < n }

/-- The bars played from state `s` on. -/
def walk (ms : List Measure) (s : State) : Bars ms.length :=
  if h : s.i < ms.length then
    let m := ms[s.i]
    let skipped := !s.nav && match m.volta with
      | some v => !v.passes.contains s.pass && (v.kind == .first || v.kind == .single)
      | none => false
    if skipped then
      walk ms { s with i := if (m.volta.map (·.kind == .single)).getD false then s.i + 1
                            else skipEnding ms (s.i + 1) }
    else
      let rest : Bars ms.length :=
      if hn : s.nav then
        if s.navFine && m.nav == .fine then ⟨[], by simp⟩
        else
          match s.navCoda && m.nav == .toCoda, lastIndex (·.nav == .coda) ms with
          | true, some c => walk ms { s with i := c, nav := false }
          | _, _ => walk ms { s with i := s.i + 1 }
      else
        match target ms m.nav, hu : s.unused[s.i]? with
        | some (to, fine, coda), some true =>
          walk ms { s with i := to, nav := true, navFine := fine, navCoda := coda,
                           unused := s.unused.set s.i false }
        | _, _ =>
          let start := if m.opens then s.i else s.start
          let pass := if m.opens && s.start != s.i then 1 else s.pass
          if m.right = .plain then walk ms { s with i := s.i + 1, start, pass }
          else
            let last := if m.volta.isSome then min (lastPassFrom ms s.i start pass) 255 else 2
            match hj : s.jumps[s.i]? with
            | some count =>
              if again : (if m.volta.isSome then pass < last ∧ count + 1 < last
                          else count = 0) then
                have : count < 255 := by
                  split at again
                  · have : last ≤ 255 := by
                      simp only [last]
                      split <;> omega
                    omega
                  · omega
                walk ms { s with i := start, start, pass := min (pass + 1) last,
                                 jumps := s.jumps.set s.i (count + 1) }
              else
                walk ms { s with i := s.i + 1, pass := 1,
                                 start := if m.right = .repeatBoth then s.i + 1 else start }
            | none => walk ms { s with i := s.i + 1, start, pass }
      ⟨s.i :: rest.1, by
        intro j hj
        rcases List.mem_cons.mp hj with rfl | hj
        · exact h
        · exact rest.2 j hj⟩
  else ⟨[], by simp⟩
termination_by (marks s.unused, s.nav.toNat, budget s.jumps, ms.length - s.i)
decreasing_by
  all_goals simp_wf
  all_goals first
    | (apply Prod.Lex.left; exact marks_set _ _ hu)
    | (apply Prod.Lex.right; apply Prod.Lex.left; simp [hn]; done)
    | (apply Prod.Lex.right; apply Prod.Lex.right; apply Prod.Lex.left
       exact budget_set _ _ _ hj (by assumption))
    | (apply Prod.Lex.right; apply Prod.Lex.right; apply Prod.Lex.right
       first
         | omega
         | (split
            · omega
            · have := le_skipEnding ms (s.i + 1)
              omega))

def initial (n : Nat) : State :=
  ⟨0, 0, 1, List.replicate n 0, List.replicate n true, false, false, false⟩

def sequence (ms : List Measure) : List Nat := (walk ms (initial ms.length)).1

/-- Every bar in the playing order is a bar of the score. -/
theorem sequence_mem (ms : List Measure) : ∀ j ∈ sequence ms, j < ms.length :=
  (walk ms (initial ms.length)).2

end Acorde.Repeat
