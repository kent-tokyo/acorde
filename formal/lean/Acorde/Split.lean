/-!
Splitting a span into written note values, longest first.

Mirrors `duration_for_ticks` / `emit_span` / `emit_rest`
(`crates/core/src/model/chordal_pad.rs`) and `split_beats`
(`crates/core/src/model/commands/realize.rs`).
-/

namespace Acorde

/-- Lengths used by `duration_for_ticks`, in 1/32 beat. -/
def spanValues : List Nat := [128, 64, 32, 16, 8, 4, 2, 1]

/-- Lengths used by `split_beats` (dotted values included), in 1/16 beat. -/
def beatValues : List Nat := [96, 64, 48, 32, 24, 16, 12, 8, 6, 4, 3, 2, 1]

/-- Repeatedly take the first value that still fits. -/
def split (values : List Nat) (n : Nat) : List Nat :=
  match _h : values.find? (fun v => decide (0 < v ∧ v ≤ n)) with
  | none => []
  | some v => v :: split values (n - v)
termination_by n
decreasing_by
  have := List.find?_some _h
  simp only [decide_eq_true_eq] at this
  omega

/-- With a value of length one, nothing is ever left over. -/
theorem split_sum (values : List Nat) (one : 1 ∈ values) (n : Nat) :
    (split values n).sum = n := by
  induction n using Nat.strongRecOn with
  | ind n ih =>
    rw [split]
    split
    · rename_i h
      have := List.find?_eq_none.mp h 1 one
      simp only [decide_eq_true_eq] at this
      simp only [List.sum_nil]
      omega
    · rename_i v h
      have hv := List.find?_some h
      simp only [decide_eq_true_eq] at hv
      rw [List.sum_cons, ih (n - v) (by omega)]
      omega

/-- Every piece is one of the written values, and none is longer than the span. -/
theorem split_mem (values : List Nat) (n : Nat) :
    ∀ x ∈ split values n, x ∈ values ∧ x ≤ n := by
  induction n using Nat.strongRecOn with
  | ind n ih =>
    rw [split]
    split
    · simp
    · rename_i v h
      have hv := List.find?_some h
      simp only [decide_eq_true_eq] at hv
      intro x hx
      rcases List.mem_cons.mp hx with rfl | hx
      · exact ⟨List.mem_of_find?_eq_some h, hv.2⟩
      · have := ih (n - v) (by omega) x hx
        exact ⟨this.1, by omega⟩

/-- In a list in descending order, the first value that fits is the largest that fits. -/
theorem first_fit_is_largest (values : List Nat) (sorted : values.Pairwise (· ≥ ·))
    (n v : Nat) (h : values.find? (fun v => decide (0 < v ∧ v ≤ n)) = some v) :
    ∀ w ∈ values, 0 < w → w ≤ n → w ≤ v := by
  induction values with
  | nil => simp at h
  | cons a rest ih =>
    intro w hw pos fits
    rw [List.pairwise_cons] at sorted
    rw [List.find?_cons] at h
    split at h
    · cases h
      rcases List.mem_cons.mp hw with rfl | hw
      · exact Nat.le_refl _
      · exact sorted.1 w hw
    · rename_i no
      rcases List.mem_cons.mp hw with rfl | hw
      · simp [pos, fits] at no
      · exact ih sorted.2 h w hw pos fits

/-- The pieces never get longer. -/
theorem split_descending (values : List Nat) (sorted : values.Pairwise (· ≥ ·)) (n : Nat) :
    (split values n).Pairwise (· ≥ ·) := by
  induction n using Nat.strongRecOn with
  | ind n ih =>
    rw [split]
    split
    · simp
    · rename_i v h
      have hv := List.find?_some h
      simp only [decide_eq_true_eq] at hv
      rw [List.pairwise_cons]
      refine ⟨fun x hx => ?_, ih (n - v) (by omega)⟩
      have mem := split_mem values (n - v) x hx
      refine first_fit_is_largest values sorted n v h x mem.1 ?_ (by omega)
      -- every piece is positive
      have pos : ∀ m, ∀ y ∈ split values m, 0 < y := by
        intro m
        induction m using Nat.strongRecOn with
        | ind m ih =>
          rw [split]
          split
          · simp
          · rename_i u hu
            have := List.find?_some hu
            simp only [decide_eq_true_eq] at this
            intro y hy
            rcases List.mem_cons.mp hy with rfl | hy
            · exact this.1
            · exact ih (m - u) (by omega) y hy
      exact pos _ x hx

theorem span_exact (n : Nat) : (split spanValues n).sum = n :=
  split_sum _ (by decide) n

theorem span_descending (n : Nat) : (split spanValues n).Pairwise (· ≥ ·) :=
  split_descending _ (by decide) n

theorem beats_exact (n : Nat) : (split beatValues n).sum = n :=
  split_sum _ (by decide) n

theorem beats_descending (n : Nat) : (split beatValues n).Pairwise (· ≥ ·) :=
  split_descending _ (by decide) n

end Acorde
