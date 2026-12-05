# t6-lease-transcript fixtures

Synthetic and redacted: made-up banner lines and the md.l words of
driver/tools/uboot-t6/testdata/prompt-reads/section4-2026-11-12.txt, no
board address, serial number or host name. Inputs for
tools/cts/t6-lease-transcript-selftest.sh, in the forms lease-console-probe
reported for serial_read (control bytes as `\xNN`, offsets, `truncated`).

- raw-crlf.txt: the session as raw bytes (CRLF, a NUL, 0xFF before and in a
  line), no offsets.
- escaped.json: the same bytes escaped, one chunk, offsets 0..430.
- content-string.json: escaped.json with the text under "content" (a string).
- chunk-a.json, chunk-b.json: the same bytes in two chunks at 4096..4357 and
  4357..4526, split inside a line; chunk-a says truncated (the ring dropped
  bytes before it), chunk-b gives `since` and `next_offset` only.
- list.json: both chunks as one JSON list; mcp-result.json: both as an MCP
  tool result's text parts.
- gap.json, overlap.json: chunk-b's bytes 5 bytes after, 3 bytes before
  chunk-a's end (exit 4 with chunk-a).
- span-bad.json: next_offset - offset is not the decoded length (exit 4).
- truncated-unplaced.json: truncated, only `since` (exit 4).
- console.expected: the transcript of every good form; cut-810c.expected:
  the md.l 0xfd8d810c read, cut with --from-line/--to-line.
