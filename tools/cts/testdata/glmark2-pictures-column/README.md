glmark2-pictures.txt: a frozen copy of tools/cts/glmark2-pictures.txt (columns am62p, imx8mp and mali,
33 scenes or fewer, as of the commit that made the glmark2-pictures-column self-test
read fixtures). The self-tests of glmark2-pictures-column.py, common-tally.py and
common-row.py read it, never the live table: a board column added there would change them.
Refresh only when the format the tools parse changes.
