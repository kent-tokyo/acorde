/-!
Mirrors `Pitch::from_midi`, `respell` and `next_enharmonic`
(`crates/core/src/model/pitch.rs`). Microtone cents are copied through by both
respellings, so only the written semitone is modelled.
-/

namespace Acorde

/-- `step` counts C = 0 to B = 6. -/
structure Pitch where
  step : Nat
  octave : Int
  alter : Int
deriving Repr, DecidableEq

def stepSemitone : Nat → Int
  | 0 => 0
  | 1 => 2
  | 2 => 4
  | 3 => 5
  | 4 => 7
  | 5 => 9
  | _ => 11

/-- The written semitone, middle C = 60. -/
def Pitch.semitone (p : Pitch) : Int :=
  (p.octave + 1) * 12 + stepSemitone p.step + p.alter

/-- Step and alteration of a pitch class. -/
def spelling (preferFlat : Bool) (pc : Int) : Nat × Int :=
  if pc = 0 then (0, 0) else if pc = 1 then (if preferFlat then (1, -1) else (0, 1))
  else if pc = 2 then (1, 0) else if pc = 3 then (if preferFlat then (2, -1) else (1, 1))
  else if pc = 4 then (2, 0) else if pc = 5 then (3, 0)
  else if pc = 6 then (if preferFlat then (4, -1) else (3, 1))
  else if pc = 7 then (4, 0) else if pc = 8 then (if preferFlat then (5, -1) else (4, 1))
  else if pc = 9 then (5, 0) else if pc = 10 then (if preferFlat then (6, -1) else (5, 1))
  else (6, 0)

def fromMidi (preferFlat : Bool) (midi : Int) : Pitch :=
  let s := spelling preferFlat (midi % 12)
  ⟨s.1, (midi - (stepSemitone s.1 + s.2)) / 12 - 1, s.2⟩

def clampMidi (n : Int) : Int := max 0 (min n 127)

def respell (preferFlat : Bool) (p : Pitch) : Pitch :=
  fromMidi preferFlat (clampMidi p.semitone)

theorem spelling_pc (f : Bool) (pc : Int) (h0 : 0 ≤ pc) (h1 : pc < 12) :
    stepSemitone (spelling f pc).1 + (spelling f pc).2 = pc := by
  have : pc = 0 ∨ pc = 1 ∨ pc = 2 ∨ pc = 3 ∨ pc = 4 ∨ pc = 5 ∨ pc = 6 ∨ pc = 7 ∨
      pc = 8 ∨ pc = 9 ∨ pc = 10 ∨ pc = 11 := by omega
  rcases this with h | h | h | h | h | h | h | h | h | h | h | h <;> subst h <;>
    cases f <;> decide

/-- `from_midi` spells exactly the number it is given. -/
theorem fromMidi_semitone (f : Bool) (midi : Int) : (fromMidi f midi).semitone = midi := by
  have h := spelling_pc f (midi % 12) (Int.emod_nonneg _ (by omega))
    (Int.emod_lt_of_pos _ (by omega))
  unfold fromMidi Pitch.semitone
  simp only
  omega

/-- Respelling keeps the sounding semitone of every pitch in the MIDI range. -/
theorem respell_semitone (f : Bool) (p : Pitch) (h0 : 0 ≤ p.semitone) (h1 : p.semitone ≤ 127) :
    (respell f p).semitone = p.semitone := by
  unfold respell
  rw [fromMidi_semitone]
  unfold clampMidi
  omega

/-- Spellings of the semitone `target`, in the order natural, sharp, flat, double sharp,
double flat; those whose octave does not fit `i8` are left out. -/
def candidates (target : Int) : List Pitch :=
  [0, 1, -1, 2, -2].flatMap fun alter =>
    [0, 1, 2, 3, 4, 5, 6].filterMap fun step =>
      let offset := target - stepSemitone step - alter
      let octave := offset / 12 - 1
      if offset % 12 = 0 ∧ -128 ≤ octave ∧ octave ≤ 127 then some ⟨step, octave, alter⟩
      else none

def nextEnharmonic (p : Pitch) : Pitch :=
  let all := candidates p.semitone
  match all.findIdx? (· == p) with
  | some i => (all[(i + 1) % all.length]?).getD p
  | none => (all.head?).getD p

theorem candidates_semitone (target : Int) :
    ∀ c ∈ candidates target, c.semitone = target := by
  intro c hc
  simp only [candidates, List.mem_flatMap, List.mem_filterMap] at hc
  obtain ⟨alter, _, step, _, h⟩ := hc
  split at h
  · rename_i fits
    cases h
    unfold Pitch.semitone
    simp only
    omega
  · cases h

/-- Cycling the enharmonic spelling never changes the sounding semitone. -/
theorem nextEnharmonic_semitone (p : Pitch) : (nextEnharmonic p).semitone = p.semitone := by
  unfold nextEnharmonic
  simp only
  split
  · rename_i i _
    cases h : (candidates p.semitone)[(i + 1) % (candidates p.semitone).length]? with
    | none => rfl
    | some c => exact candidates_semitone _ c (List.mem_of_getElem? h)
  · cases h : (candidates p.semitone).head? with
    | none => rfl
    | some c => exact candidates_semitone _ c (List.mem_of_head? h)

end Acorde
