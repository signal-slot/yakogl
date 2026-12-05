glmark2-pictures.txt: a frozen copy of tools/cts/glmark2-pictures.txt (columns am62p and
imx8mp, 33 scenes each, as of the commit that made the glmark2-pictures-column self-test
read fixtures). The self-test must not read the live table: a board column added there
would change it. Refresh only when the format the tool parses changes.
