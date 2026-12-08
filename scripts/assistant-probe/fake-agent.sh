#!/bin/sh
# The assistant-probe's stand-in for doctored-agent (verify.py copies it to
# <scratch>/fake/doctored-agent and names it in DR_ASSISTANT_HELPER). It appends each line
# the app writes to received.jsonl beside itself, then prints on-<type>.jsonl from beside
# itself when the probe scripted one: <type> is the line's last "type":"..." value, or
# tool_result for a line that starts {"type":"tool_result" (whose spliced result holds
# types of its own). It exits at stdin's end, as the helper does.
dir=$(cd "$(dirname "$0")" && pwd)
while IFS= read -r line || [ -n "$line" ]; do
    printf '%s\n' "$line" >> "$dir/received.jsonl"
    case "$line" in
        '{"type":"tool_result"'*) type=tool_result ;;
        *) type=$(printf '%s\n' "$line" | sed -n 's/.*"type":"\([^"]*\)".*/\1/p') ;;
    esac
    if [ -n "$type" ] && [ -f "$dir/on-$type.jsonl" ]; then
        cat "$dir/on-$type.jsonl"
    fi
done
exit 0
