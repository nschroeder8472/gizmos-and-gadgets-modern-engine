#!/bin/sh
# usage: re/run_ghidra.sh <binary> <out.c> [entries.txt]   (run from project root)
ROOT="$(pwd)"
export JAVA_HOME="$ROOT/tools/jdk-25.0.5.1+2"
export PATH="$JAVA_HOME/bin:$PATH"
EXTRA=""
[ -n "$3" ] && EXTRA="$(cygpath -w "$3")"
cmd //c "tools\\ghidra_12.2_PUBLIC\\support\\analyzeHeadless.bat re\\proj ssg -import $(cygpath -w "$1") -overwrite -scriptPath re\\ghidra_scripts -postScript ExportDecomp.java $(cygpath -w "$2") $EXTRA"
