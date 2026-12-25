/-!
Mirrors `Duration::to_ticks` (`crates/core/src/model/duration.rs`): 480 ticks to
the quarter note, each dot adding half of what the one before added.
-/

namespace Acorde

/-- Undotted lengths from longa down to the 128th, as `Duration` lists them. -/
def baseTicks : List Nat := [7680, 3840, 1920, 960, 480, 240, 120, 60, 30, 15]

/-- The `for` loop: `ticks += dot_value; dot_value /= 2`. -/
def addDots : Nat → Nat → Nat → Nat
  | 0, ticks, _ => ticks
  | dots + 1, ticks, dot => addDots dots (ticks + dot) (dot / 2)

def toTicks (base dots : Nat) : Nat := addDots dots base (base / 2)

theorem addDots_exact (dots unit ticks : Nat) :
    addDots dots ticks (unit * 2 ^ dots / 2) + unit = ticks + unit * 2 ^ dots := by
  induction dots generalizing ticks with
  | zero => simp [addDots]
  | succ d ih =>
    have half : unit * 2 ^ (d + 1) / 2 = unit * 2 ^ d := by
      rw [Nat.pow_succ, ← Nat.mul_assoc]; omega
    simp only [addDots, half]
    rw [ih, Nat.pow_succ, ← Nat.mul_assoc]
    omega

/-- A dotted length is exact when the base divides by `2 ^ dots`: it is then
`base * (2 - 1 / 2 ^ dots)` with nothing rounded away. -/
theorem toTicks_exact (unit dots : Nat) :
    toTicks (unit * 2 ^ dots) dots + unit = 2 * (unit * 2 ^ dots) := by
  have := addDots_exact dots unit (unit * 2 ^ dots)
  unfold toTicks
  omega

/-- For the written values, with up to seven dots, `to_ticks` rounds down exactly
when `2 ^ dots` does not divide the base: a 128th with any dot, a 64th with two or
more, a 32nd with three or more, and so on. -/
theorem toTicks_rounds_iff :
    ∀ base ∈ baseTicks, ∀ dots ∈ List.range 8,
      (toTicks base dots * 2 ^ dots = base * (2 ^ (dots + 1) - 1)) ↔ 2 ^ dots ∣ base := by
  decide

end Acorde
