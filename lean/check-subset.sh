#!/usr/bin/env bash
# Reject constructs outside the Calliope subset in Theory/ (SUBSET.md).
# A quick lint, not a parser: comments and strings are stripped line by line,
# so a token inside a multi-line comment may still be flagged.
set -u
cd "$(dirname "${BASH_SOURCE[0]}")"

status=0
check() {
    local pattern="$1" why="$2"
    local hits
    hits="$(grep -rnE "$pattern" Theory --include='*.lean' \
        | sed -E 's/"([^"\\]|\\.)*"//g; s/--.*$//' \
        | grep -E "$pattern" | grep -vE '^[^:]+:[0-9]+:\s*(/-|-)' )"
    if [ -n "$hits" ]; then
        echo "$why:"
        echo "$hits" | sed 's/^/  /'
        status=1
    fi
}

check '\b(theorem|lemma|sorry|Prop)\b|:= by\b|\bby (simp|decide|omega|rfl)' "proofs belong in Proofs/"
check '\b(do|return|for|mut)\b|#eval|#check|IO\b' "no do-notation, IO or # commands"
check '\b(notation|macro|syntax|infix|infixl|infixr|prefix|postfix)\b|@\[' "no syntax extensions or attributes"
check '\bFin\b|\bSubtype\b|Type [a-z]|\{[a-z][^}]*:' "no dependent types, universes or implicit binders"
check '[→↦λ≠≤≥¬∘×∀∃∧∨]' "Unicode token (only ⟨ ⟩ is allowed)"

[ $status -eq 0 ] && echo "Theory/ is within the Calliope subset."
exit $status
