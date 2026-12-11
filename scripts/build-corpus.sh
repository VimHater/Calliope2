#!/usr/bin/env bash
# Import every MusicXML file of the corpus and build it to .sir, .ly, .pdf and
# .wav, so the previews and renders can be compared with the original scores.
#
#   scripts/build-corpus.sh [--release] [--force] [CORPUS_DIR] [OUT_DIR]
#
# Defaults: corpus/musicxml/ and corpus/out/ (both git-ignored). For each
# piece NAME the output directory gets NAME.sir, NAME.report (the importer's
# report), NAME.ly, NAME.pdf and NAME.wav; a step that printed warnings (e.g. a
# bar rounded for notation) keeps them in NAME.<fmt>.log and shows their count.
#
# Incremental, like make: a step runs only when its output is missing or older
# than its input or the binary that makes it. NAME.sir is replaced only when
# its content changes, so an importer change that does not affect a piece
# leaves its .ly/.pdf/.wav alone. --force rebuilds everything.
#
# Uses the debug binaries (the ones tests and development build), or the
# release ones with --release; cargo rebuilds them only if the code changed.
#
# A piece that fails one step still gets the others that do not depend on it;
# a summary is printed at the end, and the exit code is 1 if anything failed.
#
# Needs bash (Linux, macOS, Git Bash or WSL on Windows) and, for the PDFs,
# `lilypond` on PATH (or CALLIOPE_LILYPOND).

set -u

profile=debug
force=0
args=()
for a in "$@"; do
    case "$a" in
        --release) profile=release ;;
        --force) force=1 ;;
        -h|--help) sed -n '2,24p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        -*) echo "build-corpus: unknown option $a" >&2; exit 2 ;;
        *) args+=("$a") ;;
    esac
done

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
corpus="${args[0]:-$root/corpus/musicxml}"
out="${args[1]:-$root/corpus/out}"

if [ ! -d "$corpus" ]; then
    echo "build-corpus: no corpus at $corpus" >&2
    exit 2
fi
mkdir -p "$out"

cargo_flags=(--workspace --quiet --manifest-path "$root/Cargo.toml")
[ "$profile" = release ] && cargo_flags+=(--release)
cargo build "${cargo_flags[@]}" || exit 2
bin="$root/target/$profile"
mxl="$bin/calliope-mxl"
cal="$bin/calliope"

# up_to_date OUTPUT INPUT...: OUTPUT exists and is newer than every INPUT.
up_to_date() {
    local target="$1"
    shift
    [ "$force" -eq 0 ] && [ -e "$target" ] || return 1
    for dep in "$@"; do
        [ "$target" -nt "$dep" ] || return 1
    done
}

shopt -s nullglob
files=("$corpus"/*.mxl "$corpus"/*.musicxml)
if [ ${#files[@]} -eq 0 ]; then
    echo "build-corpus: no .mxl or .musicxml files in $corpus" >&2
    exit 2
fi

failed=0
built=0
summary=()
for f in "${files[@]}"; do
    name="$(basename "$f")"
    name="${name%.*}"
    title="$(echo "$name" | tr '_-' '  ')"
    sir="$out/$name.sir"
    status=()

    if up_to_date "$sir" "$f" "$mxl" && [ -e "$out/$name.report" ]; then
        status+=("sir=")
    elif "$mxl" "$f" -o "$sir.tmp" 2> "$out/$name.report"; then
        # Keep the old file (and its timestamp) when nothing changed.
        if [ -e "$sir" ] && cmp -s "$sir.tmp" "$sir"; then
            rm -f "$sir.tmp"
            touch -c "$out/$name.report"
            status+=("sir=")
        else
            mv "$sir.tmp" "$sir"
            status+=("sir")
            built=$((built + 1))
        fi
    else
        rm -f "$sir.tmp"
        status+=("import:FAILED")
        failed=1
    fi

    if [ -e "$sir" ] && [[ "${status[0]}" != import:FAILED ]]; then
        split="$(grep -m1 '^moved to an extra voice' "$out/$name.report" | sed 's/.*: //')"
        [ -n "$split" ] && status+=("splits=$split")
        for fmt in ly pdf wav; do
            target="$out/$name.$fmt"
            log="$out/$name.$fmt.log"
            if up_to_date "$target" "$sir" "$cal"; then
                warns=0
                [ -e "$log" ] && warns="$(grep -c ': warning: ' "$log")"
                if [ "$warns" -gt 0 ]; then status+=("$fmt=(warnings=$warns)"); else status+=("$fmt="); fi
                continue
            fi
            built=$((built + 1))
            if "$cal" build "$sir" -o "$target" --title "$title" 2> "$log"; then
                warns="$(grep -c ': warning: ' "$log")"
                if [ "$warns" -gt 0 ]; then
                    status+=("$fmt(warnings=$warns)")
                else
                    status+=("$fmt")
                    rm -f "$log"
                fi
            else
                status+=("$fmt:FAILED")
                failed=1
            fi
        done
    fi
    line="$(printf '%-45s %s' "$name" "${status[*]}")"
    echo "$line"
    summary+=("$line")
done

echo
echo "${#files[@]} pieces → $out ($built outputs rebuilt; \`=\` marks up to date)"
if [ $failed -ne 0 ]; then
    echo "some steps failed; see the *.log and *.report files:"
    printf '  %s\n' "${summary[@]}" | grep FAILED
    exit 1
fi
