/-!
Mirrors `Fraction::new`, `add`, `minus` and `less_than` of the text writers
(`crates/io/src/fraction.rs`): note lengths as fractions of a whole note.
-/

namespace Acorde.Length

def u64Max : Nat := 2 ^ 64 - 1
def u128Max : Nat := 2 ^ 128 - 1

/-- Parts of a whole note in the grid huge terms are rounded to. -/
def grid : Nat := 4 * 3840

structure Frac where
  num : Nat
  den : Nat
deriving Repr, DecidableEq

def new (num den : Nat) : Frac :=
  let g := max (Nat.gcd num den) 1
  ⟨num / g, max (den / g) 1⟩

def bits (n : Nat) : Nat := if n = 0 then 0 else Nat.log2 n + 1

def round (num den : Nat) : Frac :=
  let shift := bits den - 100
  let num' := num / 2 ^ shift
  let den' := den / 2 ^ shift
  let units := num' / den' * grid + ((num' % den') * grid + den' / 2) / den'
  new (min units u64Max) grid

def reduce (num den : Nat) : Frac :=
  let g := max (Nat.gcd num den) 1
  if num / g ≤ u64Max ∧ den / g ≤ u64Max then new (num / g) (den / g) else round num den

/-- Both numerators over the least common denominator. -/
def common (a b : Frac) : Nat × Nat × Nat :=
  let shared := max (Nat.gcd a.den b.den) 1
  let den := a.den / shared * b.den
  (a.num * (den / a.den), b.num * (den / b.den), den)

def add (a b : Frac) : Frac :=
  let (x, y, den) := common a b
  if x + y ≤ u128Max then reduce (x + y) den else reduce (x / 2 + y / 2) (den / 2)

def minus (a b : Frac) : Frac :=
  let (x, y, den) := common a b
  reduce (x - y) den

def lessThan (a b : Frac) : Bool := decide (a.num * b.den < b.num * a.den)

/-- `new` keeps the value and returns lowest terms. -/
theorem new_spec (n d : Nat) (hd : 0 < d) :
    (new n d).num * d = n * (new n d).den ∧ Nat.gcd (new n d).num (new n d).den = 1 ∧
      0 < (new n d).den := by
  have gpos : 0 < Nat.gcd n d := Nat.gcd_pos_of_pos_right n hd
  have gmax : max (Nat.gcd n d) 1 = Nat.gcd n d := by omega
  have gn := Nat.gcd_dvd_left n d
  have gd := Nat.gcd_dvd_right n d
  have dpos : 0 < d / Nat.gcd n d := Nat.div_pos (Nat.le_of_dvd hd gd) gpos
  have dmax : max (d / Nat.gcd n d) 1 = d / Nat.gcd n d := by omega
  simp only [new, gmax, dmax]
  refine ⟨?_, ?_, dpos⟩
  · rw [← Nat.mul_div_assoc n gd, Nat.mul_comm n d, Nat.mul_div_assoc d gn, Nat.mul_comm d]
  · rw [Nat.gcd_div gn gd, Nat.div_self gpos]

/-- When the reduced terms fit `u64`, `reduce` is exact. -/
theorem reduce_exact (n d : Nat) (hd : 0 < d)
    (fits : n / max (Nat.gcd n d) 1 ≤ u64Max ∧ d / max (Nat.gcd n d) 1 ≤ u64Max) :
    (reduce n d).num * d = n * (reduce n d).den ∧
      Nat.gcd (reduce n d).num (reduce n d).den = 1 ∧ 0 < (reduce n d).den := by
  have gpos : 0 < Nat.gcd n d := Nat.gcd_pos_of_pos_right n hd
  have gmax : max (Nat.gcd n d) 1 = Nat.gcd n d := by omega
  have gn := Nat.gcd_dvd_left n d
  have gd := Nat.gcd_dvd_right n d
  have dpos : 0 < d / Nat.gcd n d := Nat.div_pos (Nat.le_of_dvd hd gd) gpos
  unfold reduce
  dsimp only
  rw [ite_eq_left fits, gmax]
  obtain ⟨value, lowest, pos⟩ := new_spec (n / Nat.gcd n d) (d / Nat.gcd n d) dpos
  refine ⟨?_, lowest, pos⟩
  have := congrArg (· * Nat.gcd n d) value
  rwa [Nat.mul_assoc, Nat.div_mul_cancel gd, Nat.mul_right_comm, Nat.div_mul_cancel gn] at this

/-- The two numerators of `common` stand for the two fractions over one denominator. -/
theorem common_spec (a b : Frac) (ha : 0 < a.den) (hb : 0 < b.den) :
    let c := common a b
    c.1 * a.den = a.num * c.2.2 ∧ c.2.1 * b.den = b.num * c.2.2 ∧ 0 < c.2.2 := by
  have gpos : 0 < Nat.gcd a.den b.den := Nat.gcd_pos_of_pos_left _ ha
  have gmax : max (Nat.gcd a.den b.den) 1 = Nat.gcd a.den b.den := by omega
  have ga := Nat.gcd_dvd_left a.den b.den
  have gb := Nat.gcd_dvd_right a.den b.den
  have pos : 0 < a.den / Nat.gcd a.den b.den * b.den :=
    Nat.mul_pos (Nat.div_pos (Nat.le_of_dvd ha ga) gpos) hb
  have da : a.den ∣ a.den / Nat.gcd a.den b.den * b.den := by
    rw [Nat.div_mul_right_comm ga, Nat.mul_div_assoc _ gb]
    exact Nat.dvd_mul_right _ _
  have db : b.den ∣ a.den / Nat.gcd a.den b.den * b.den := Nat.dvd_mul_left _ _
  simp only [common, gmax]
  refine ⟨?_, ?_, pos⟩
  · rw [Nat.mul_assoc, Nat.div_mul_cancel da]
  · rw [Nat.mul_assoc, Nat.div_mul_cancel db]

/-- A sum whose terms fit is exact: it is `x + y` over the common denominator, which by
`common_spec` is the sum of the two fractions. -/
theorem add_exact (a b : Frac) (ha : 0 < a.den) (hb : 0 < b.den)
    (small : (common a b).1 + (common a b).2.1 ≤ u128Max)
    (fits : ((common a b).1 + (common a b).2.1) /
          max (Nat.gcd ((common a b).1 + (common a b).2.1) (common a b).2.2) 1 ≤ u64Max ∧
        (common a b).2.2 /
          max (Nat.gcd ((common a b).1 + (common a b).2.1) (common a b).2.2) 1 ≤ u64Max) :
    (add a b).num * (common a b).2.2 =
      ((common a b).1 + (common a b).2.1) * (add a b).den := by
  have pos := (common_spec a b ha hb).2.2
  have h : add a b = reduce ((common a b).1 + (common a b).2.1) (common a b).2.2 := by
    unfold add
    dsimp only
    rw [ite_eq_left small]
  rw [h]
  exact (reduce_exact _ _ pos fits).1

/-- Denominators that fit `u64` give a common denominator that fits `u128`. -/
theorem common_fits (a b : Frac) (ha : a.den ≤ u64Max) (hb : b.den ≤ u64Max) :
    (common a b).2.2 ≤ u128Max := by
  have h : (common a b).2.2 ≤ a.den * b.den :=
    Nat.mul_le_mul_right _ (Nat.div_le_self _ _)
  have := Nat.mul_le_mul ha hb
  have : u64Max * u64Max ≤ u128Max := by decide
  omega

theorem lessThan_spec (a b : Frac) : lessThan a b = true ↔ a.num * b.den < b.num * a.den := by
  simp [lessThan]

end Acorde.Length
