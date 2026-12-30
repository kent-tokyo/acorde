/-!
Mirrors `append_gap_rests` (`crates/io/src/gap.rs`): hidden rests that fill a
gap of `ticks` in a voice with `divisions` ticks to the quarter note.
-/

namespace Acorde.Gap

def u32Max : Nat := 4294967295

/-- Base lengths from the longa down to the 128th, `none` where `divisions` cannot write it. -/
def candidates (divisions : Nat) : List (Option Nat) :=
  let times (k : Nat) := if divisions * k ≤ u32Max then some (divisions * k) else none
  let part (k : Nat) := if divisions % k = 0 then some (divisions / k) else none
  [times 16, times 8, times 4, times 2, some divisions,
    part 2, part 4, part 8, part 16, part 32]

/-- A rest: its value (index into `candidates`), whether it is dotted, and the tuplet. -/
structure Rest where
  value : Nat
  ticks : Nat
  dotted : Bool
  actual : Nat
  normal : Nat
deriving Repr, DecidableEq

/-- The rest sounds its base value times `normal / actual`, or one and a half of it. -/
def Rest.Sounds (r : Rest) (base : Nat) : Prop :=
  if r.dotted then r.ticks * 2 = base * 3 else r.ticks * r.actual = base * r.normal

/-- Every candidate with its index. -/
def indexed (divisions : Nat) : List (Nat × Nat) :=
  (candidates divisions).zipIdx.filterMap fun (base, i) => base.map (i, ·)

def triplet (divisions ticks : Nat) : Option (Nat × Nat) :=
  (indexed divisions).find? fun c => c.2 * 2 == ticks * 3

def dottedRest (divisions ticks : Nat) : Option (Nat × Nat) :=
  (indexed divisions).find? fun c => c.2 * 3 == ticks * 2

/-- The shortest longer value whose tuplet numbers fit `u8`. -/
def fractional (divisions ticks : Nat) : Option Rest :=
  if (indexed divisions).any (·.2 == ticks) then none
  else
    (indexed divisions).reverse.findSome? fun c =>
      if c.2 ≤ ticks then none
      else
        let g := Nat.gcd c.2 ticks
        if c.2 / g ≤ 255 ∧ ticks / g ≤ 255 then
          some ⟨c.1, ticks, false, c.2 / g, ticks / g⟩
        else none

def greedy (divisions ticks : Nat) : Option (Nat × Nat) :=
  (indexed divisions).find? fun c => 0 < c.2 && c.2 ≤ ticks

/-- `none` where the Rust code reports that the gap cannot be written. The limit on the
number of notes in a voice is left out. -/
def fill (divisions ticks : Nat) : Option (List Rest) :=
  if ticks = 0 then some []
  else match triplet divisions ticks with
  | some c => some [⟨c.1, ticks, false, 3, 2⟩]
  | none => match dottedRest divisions ticks with
    | some c => some [⟨c.1, ticks, true, 1, 1⟩]
    | none => match fractional divisions ticks with
      | some r => some [r]
      | none =>
        match _h : greedy divisions ticks with
        | some c =>
          (fill divisions (ticks - c.2)).map (⟨c.1, c.2, false, 1, 1⟩ :: ·)
        | none => none
termination_by ticks
decreasing_by
  have := List.find?_some _h
  simp only [Bool.and_eq_true, decide_eq_true_eq] at this
  omega

def total (rests : List Rest) : Nat := (rests.map (·.ticks)).sum

theorem fractional_spec (divisions ticks : Nat) (r : Rest)
    (h : fractional divisions ticks = some r) :
    r.ticks = ticks ∧ ∃ c ∈ indexed divisions, r.Sounds c.2 := by
  unfold fractional at h
  split at h
  · cases h
  · obtain ⟨c, hc, found⟩ := List.exists_of_findSome?_eq_some h
    split at found
    · cases found
    · dsimp only at found
      split at found
      · cases found
        refine ⟨rfl, c, List.mem_reverse.mp hc, ?_⟩
        have gt := Nat.gcd_dvd_left c.2 ticks
        have tg := Nat.gcd_dvd_right c.2 ticks
        show ticks * (c.2 / Nat.gcd c.2 ticks) = c.2 * (ticks / Nat.gcd c.2 ticks)
        rw [← Nat.mul_div_assoc _ gt, ← Nat.mul_div_assoc _ tg, Nat.mul_comm]
      · cases found

/-- The rests add up to the gap, and each sounds as its written value says. The function is
total, so filling always ends. -/
theorem fill_exact (divisions ticks : Nat) (rests : List Rest)
    (h : fill divisions ticks = some rests) :
    total rests = ticks ∧ ∀ r ∈ rests, ∃ c ∈ indexed divisions, r.Sounds c.2 := by
  induction ticks using Nat.strongRecOn generalizing rests with
  | _ ticks ih =>
    unfold fill at h
    split at h
    · cases h
      exact ⟨by simp [total]; omega, by simp⟩
    · rename_i nonzero
      split at h
      · rename_i c found
        cases h
        have test := List.find?_some found
        simp only [beq_iff_eq] at test
        refine ⟨by simp [total], ?_⟩
        intro r hr
        rw [List.mem_singleton] at hr
        subst hr
        refine ⟨c, List.mem_of_find?_eq_some found, ?_⟩
        show ticks * 3 = c.2 * 2
        omega
      · split at h
        · rename_i c found
          cases h
          have test := List.find?_some found
          simp only [beq_iff_eq] at test
          refine ⟨by simp [total], ?_⟩
          intro r hr
          rw [List.mem_singleton] at hr
          subst hr
          refine ⟨c, List.mem_of_find?_eq_some found, ?_⟩
          show ticks * 2 = c.2 * 3
          omega
        · split at h
          · rename_i r found
            cases h
            obtain ⟨same, sounds⟩ := fractional_spec _ _ _ found
            refine ⟨by simp [total, same], ?_⟩
            intro x hx
            rw [List.mem_singleton] at hx
            subst hx
            exact sounds
          · split at h
            · rename_i c found
              have test := List.find?_some found
              simp only [Bool.and_eq_true, decide_eq_true_eq] at test
              obtain ⟨rest, tail, rfl⟩ := Option.map_eq_some_iff.mp h
              obtain ⟨sum, each⟩ := ih (ticks - c.2) (by omega) rest tail
              refine ⟨?_, ?_⟩
              · simp only [total, List.map_cons, List.sum_cons] at sum ⊢
                omega
              · intro x hx
                rcases List.mem_cons.mp hx with rfl | hx
                · exact ⟨c, List.mem_of_find?_eq_some found, by
                    show c.2 * 1 = c.2 * 1
                    rfl⟩
                · exact each x hx
            · cases h

end Acorde.Gap
