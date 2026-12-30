#!/usr/bin/env bash
# Model-check the TLA+ specifications and check the Lean proofs.
#
#   TLA2TOOLS_JAR=/path/to/tla2tools.jar formal/check.sh
#
# Needs Java and `lake` (the version in lean/lean-toolchain).
set -euo pipefail
cd "$(dirname "$0")"
: "${TLA2TOOLS_JAR:?set TLA2TOOLS_JAR to tla2tools.jar}"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# $1 = module, $2 = configuration, $3 = "holds" or "fails"
tlc() {
  local out="$work/$2.log" status=0
  (cd tla && java -cp "$TLA2TOOLS_JAR" tlc2.TLC -metadir "$work/$2" -config "$2.cfg" "$1.tla") >"$out" 2>&1 || status=$?
  if [[ $3 == holds && $status == 0 ]] && grep -q "No error has been found" "$out"; then
    echo "ok: $2 holds ($(grep -o '[0-9]* distinct states found' "$out" | tail -1))"
  elif [[ $3 == fails ]] && grep -q "Invariant .* is violated" "$out"; then
    echo "ok: $2 has the expected counterexample"
  else
    cat "$out"
    echo "FAILED: $2 was expected to be: $3" >&2
    exit 1
  fi
}
tlc Player Player holds
tlc Player PlayerBeforeFix fails
tlc EditSession EditSession holds
tlc EditSession EditSessionNoGuards fails
tlc Sessions Sessions holds
tlc Sessions SessionsNoIdCheck fails

cd lean
lake build
# Only Lean's three standard axioms: no `sorry`, no axiom of our own.
lake env lean Axioms.lean | tee "$work/axioms.log"
[[ $(grep -c "depends on axioms\|does not depend" "$work/axioms.log") == $(grep -c '^#print axioms' Axioms.lean) ]]
if sed 's/.*depends on axioms: //' "$work/axioms.log" | grep -oE '[A-Za-z_][A-Za-z0-9_.]*' |
  grep -vxE 'propext|Classical\.choice|Quot\.sound'; then
  echo "FAILED: unexpected axiom" >&2
  exit 1
fi
if grep -rnwE 'sorry|axiom|native_decide' --include='*.lean' --exclude=Axioms.lean --exclude-dir=.lake .; then
  echo "FAILED: unproved statement" >&2
  exit 1
fi
for crate in core io; do
  lake exe vectors "$crate" >"$work/$crate.txt"
  diff -u "../../crates/$crate/tests/data/formal_vectors.txt" "$work/$crate.txt"
done
echo "ok: Lean proofs and vectors"
