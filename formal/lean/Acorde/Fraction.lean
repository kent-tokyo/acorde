/-!
Mirrors `BeatFraction::new` and `BeatFraction::add`
(`crates/core/src/model/chord_plan.rs`), with the `u32` and `u64` limits.
-/

namespace Acorde

def u32Max : Nat := 4294967295
def u64Max : Nat := 18446744073709551615

structure Fraction where
  num : Nat
  den : Nat
deriving Repr, DecidableEq

/-- Reduce to lowest terms; `none` for a zero denominator or a term over `u32`. -/
def new (n d : Nat) : Option Fraction :=
  if d = 0 then none
  else
    let g := max (Nat.gcd n d) 1
    if n / g ≤ u32Max ∧ d / g ≤ u32Max then some ⟨n / g, d / g⟩ else none

/-- Cross-multiply in `u64`, then reduce. -/
def add (a b : Fraction) : Option Fraction :=
  let num := a.num * b.den + b.num * a.den
  let den := a.den * b.den
  if a.num * b.den ≤ u64Max ∧ b.num * a.den ≤ u64Max ∧ num ≤ u64Max ∧ den ≤ u64Max
  then new num den else none

/-- The result has the same value, is in lowest terms and fits `u32`. -/
theorem new_spec (n d : Nat) (f : Fraction) (h : new n d = some f) :
    f.num * d = n * f.den ∧ Nat.gcd f.num f.den = 1 ∧ 0 < f.den ∧
      f.num ≤ u32Max ∧ f.den ≤ u32Max := by
  unfold new at h
  split at h
  · cases h
  · rename_i hd
    have dpos : 0 < d := Nat.pos_of_ne_zero hd
    have gpos : 0 < Nat.gcd n d := Nat.gcd_pos_of_pos_right n dpos
    have gmax : max (Nat.gcd n d) 1 = Nat.gcd n d := by omega
    simp only [gmax] at h
    split at h
    · rename_i fits
      cases h
      have gn := Nat.gcd_dvd_left n d
      have gd := Nat.gcd_dvd_right n d
      refine ⟨?_, ?_, ?_, fits.1, fits.2⟩
      · show n / Nat.gcd n d * d = n * (d / Nat.gcd n d)
        rw [← Nat.mul_div_assoc n gd, Nat.mul_comm n d, Nat.mul_div_assoc d gn,
          Nat.mul_comm d]
      · show Nat.gcd (n / Nat.gcd n d) (d / Nat.gcd n d) = 1
        rw [Nat.gcd_div gn gd, Nat.div_self gpos]
      · show 0 < d / Nat.gcd n d
        exact Nat.div_pos (Nat.le_of_dvd dpos gd) gpos
    · cases h

/-- A successful sum is the exact sum of the two fractions. -/
theorem add_spec (a b f : Fraction) (h : add a b = some f) :
    f.num * (a.den * b.den) = (a.num * b.den + b.num * a.den) * f.den ∧
      Nat.gcd f.num f.den = 1 ∧ 0 < f.den := by
  unfold add at h
  dsimp only at h
  split at h
  · have := new_spec _ _ _ h
    exact ⟨this.1, this.2.1, this.2.2.1⟩
  · cases h

end Acorde
