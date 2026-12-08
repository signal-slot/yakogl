# Fixture: the '### Console lines' block of docs/notes/stm32mp257f-dk-standalone.md (section 7), as selftest.sh's lint reads it.
# A copy, so a change to the live note cannot break the negative cases; the live note is checked once, in selftest.sh section 3.

### Console lines

Each line starts with `mp2s: ` and is one line. The runner's console scan and
the board record read them:

```
mp2s: undo: setenv mp2s_left 0; saveenv; boot   (or a PC: delete yakogl/standalone/boot.scr.uimg)
mp2s: no default set, back to the distro loop
mp2s: refused: contract version <v>, expected 1, booting Linux
mp2s: default /yakogl/standalone/default.bin, boots left <n>      <- after the save, before the load
mp2s: default /yakogl/standalone/default.bin, forever
mp2s: saveenv failed, booting Linux
mp2s: default used up, booting Linux
mp2s: refused: <why>, booting Linux
mp2s: loaded <size> bytes at 0xa0000000, RAM footprint 0x<n> of the 0x10000000-byte window
mp2s: go 0xa0000000
mp2s: the image returned, booting Linux
```
