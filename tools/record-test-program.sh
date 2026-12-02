#!/bin/sh
# Cargo's test runner while tools/parallel-tests.py has Cargo list the test programs:
# `record-test-program.sh DIRECTORY PROGRAM ARGUMENT...`. Cargo starts its test programs
# one at a time. This notes each one's folder, environment and command in a new
# numbered folder of DIRECTORY and reports success without running it, so that
# parallel-tests.py can run them several at once exactly as Cargo would have.
# A program that is not in a `deps` folder, where Cargo builds test programs, is run:
# a documentation test.
directory=$1
shift
case "$1" in
*/deps/*)
    # One runner at a time, so the count is this program's place in Cargo's order.
    entry=$directory/$(find "$directory" -mindepth 1 -maxdepth 1 | wc -l)
    mkdir "$entry" || exit 1
    pwd > "$entry/folder" && env -0 > "$entry/environment" &&
        printf '%s\0' "$@" > "$entry/command"
    ;;
*) exec "$@" ;;
esac
