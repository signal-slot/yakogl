Frozen copies of ROADMAP.md, tools/cts/RESULTS.md and tools/cts/STATUS.md for
imx8mp-gles3-report-selftest.sh. The report's anchors and layout checks read
these, never the live documents, so a change to a live document cannot break
that self-test. They carry only the layout the assertions look for; they are
not kept in step with the live documents.
