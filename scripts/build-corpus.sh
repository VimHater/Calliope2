#!/usr/bin/env bash
# Import every MusicXML file of the corpus and build it to .sir, .ly, .pdf and
# .wav, so the previews and renders can be compared with the original scores.
#
#   scripts/build-corpus.sh [CORPUS_DIR] [OUT_DIR]
#
# Defaults: corpus/musicxml/ and corpus/out/ (both git-ignored). For each
# piece NAME the output directory gets NAME.sir, NAME.report (the importer's
# report), NAME.ly, NAME.pdf (or NAME-page*.pdf) and NAME.wav. A piece that
# fails one step still gets the others that do not depend on it; a summary is
# printed at the end, and the exit code is 1 if anything failed.
#
# Needs bash (Linux, macOS, Git Bash or WSL on Windows) and, for the PDFs,
# `lilypond` on PATH (or CALLIOPE_LILYPOND).

set -u

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
corpus="${1:-$root/corpus/musicxml}"
out="${2:-$root/corpus/out}"

if [ ! -d "$corpus" ]; then
    echo "build-corpus: no corpus at $corpus" >&2
    exit 2
fi
mkdir -p "$out"

echo "building calliope and calliope-mxl (release)…"
cargo build --release --workspace --quiet --manifest-path "$root/Cargo.toml" || exit 2
bin="$root/target/release"

shopt -s nullglob
files=("$corpus"/*.mxl "$corpus"/*.musicxml)
if [ ${#files[@]} -eq 0 ]; then
    echo "build-corpus: no .mxl or .musicxml files in $corpus" >&2
    exit 2
fi

failed=0
summary=()
for f in "${files[@]}"; do
    name="$(basename "$f")"
    name="${name%.*}"
    title="$(echo "$name" | tr '_-' '  ')"
    status=()

    if "$bin/calliope-mxl" "$f" -o "$out/$name.sir" 2> "$out/$name.report"; then
        status+=("sir")
        split="$(grep -m1 '^moved to an extra voice' "$out/$name.report" | sed 's/.*: //')"
        [ -n "$split" ] && status+=("splits=$split")
        for fmt in ly pdf wav; do
            if "$bin/calliope" build "$out/$name.sir" -o "$out/$name.$fmt" --title "$title" \
                    2> "$out/$name.$fmt.log"; then
                status+=("$fmt")
                rm -f "$out/$name.$fmt.log"
            else
                status+=("$fmt:FAILED")
                failed=1
            fi
        done
    else
        status+=("import:FAILED")
        failed=1
    fi
    line="$(printf '%-45s %s' "$name" "${status[*]}")"
    echo "$line"
    summary+=("$line")
done

echo
echo "${#files[@]} pieces → $out"
if [ $failed -ne 0 ]; then
    echo "some steps failed; see the *.log and *.report files:"
    printf '  %s\n' "${summary[@]}" | grep FAILED
    exit 1
fi
