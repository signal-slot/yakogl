# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Run after zephyr.elf links (lib/board/CMakeLists.txt, every ok3572_c
# image): WDT0 must be armed by the board glue's z_arm64_el1_plat_init, not
# Zephyr's weak default, and that function runs with the MMU off, where
# every access is to Device memory: it must call no other function (no
# memset or memcpy, whose dc zva or unaligned accesses fault there) and
# branch through no register (ok3572_c.c, "Order"). The image must carry
# the marker line once.
# And the entry from U-Boot's `go` (EL2, the MMU and the data cache on;
# ok3572_c.c, "Order"): Zephyr's z_arm64_el2_init cleans and invalidates the
# data cache by set/way and then turns it off. A store between the two
# would stay in the cache as a dirty line and be lost to the reads that
# follow with the cache off; a load would leave a line that the EL1 MMU
# hits later, after the memory under it changed. So the function may touch
# memory only where it saves and restores its frame (before the clean,
# after the turn-off) and may call only its own platform hook, at its end.
# And the image's first word must be the branch to __start: the runner
# types `go` with the load address, not the ELF's entry.
# And the WDT0 feeder's timer function (run in the timer interrupt) must not
# write to the console: its line split dEQP's result lines.
#   cmake -DNM=<nm> -DOBJDUMP=<objdump> -DELF=<zephyr.elf> -P check_early_hooks.cmake
execute_process(COMMAND "${NM}" "${ELF}" OUTPUT_VARIABLE syms RESULT_VARIABLE rc)
if(NOT rc EQUAL 0)
  message(FATAL_ERROR "ok3572_c: ${NM} ${ELF} failed (${rc})")
endif()
# Strong ("T"): a weak definition that won would read "W".
if(NOT syms MATCHES "(^|\n)[0-9a-f]+ T z_arm64_el1_plat_init\n")
  message(FATAL_ERROR "ok3572_c: ${ELF} has no strong z_arm64_el1_plat_init: WDT0 is not armed at boot")
endif()

set(fn z_arm64_el1_plat_init)
execute_process(COMMAND "${OBJDUMP}" -d --no-show-raw-insn "--disassemble=${fn}" "${ELF}"
                OUTPUT_VARIABLE d RESULT_VARIABLE rc)
if(NOT rc EQUAL 0)
  message(FATAL_ERROR "ok3572_c: ${OBJDUMP} --disassemble=${fn} ${ELF} failed (${rc})")
endif()
if(NOT d MATCHES "\n[0-9a-f]+ <${fn}>:\n")
  message(FATAL_ERROR "ok3572_c: ${ELF} has no function ${fn} to disassemble")
endif()
string(REGEX MATCHALL " +[0-9a-f]+:\t[^\n]*\n" lines "${d}")
string(JOIN "" d ${lines})
# A call (bl, blr and their pointer-authentication forms), a jump through a
# register (br and its forms), or a direct branch to a label outside the
# function (a tail call).
string(REGEX MATCH "[^\n]*\t(bl|blr|br)(aa|ab|aaz|abz)?\t[^\n]*" call "${d}")
if(call)
  message(FATAL_ERROR "ok3572_c: ${ELF}: ${fn}, run with the MMU off, calls or jumps out:\n${call}")
endif()
string(REGEX MATCHALL "\t(b|b\\.[a-z]+|cbn?z|tbn?z)\t[^\n]*<[^>]+>\n" branches "${d}")
foreach(b ${branches})
  string(REGEX MATCH "<([^>+]+)(\\+0x[0-9a-f]+)?>" m "${b}")
  if(NOT CMAKE_MATCH_1 STREQUAL fn)
    message(FATAL_ERROR "ok3572_c: ${ELF}: ${fn}, run with the MMU off, branches out of itself:${b}")
  endif()
endforeach()
list(LENGTH lines n)

set(el2 z_arm64_el2_init)
execute_process(COMMAND "${OBJDUMP}" -d --no-show-raw-insn "--disassemble=${el2}" "${ELF}"
                OUTPUT_VARIABLE e RESULT_VARIABLE rc)
if(NOT rc EQUAL 0 OR NOT e MATCHES "\n[0-9a-f]+ <${el2}>:\n")
  message(FATAL_ERROR "ok3572_c: ${ELF} has no function ${el2} to disassemble")
endif()
string(REGEX MATCHALL " +[0-9a-f]+:\t[^\n]*\n" elines "${e}")
if(NOT e MATCHES "\tdc\tcisw, " OR NOT e MATCHES "\tmsr\tsctlr_el2, ")
  message(FATAL_ERROR "ok3572_c: ${ELF}: ${el2} has no set/way clean or no SCTLR_EL2 write: "
    "the data cache U-Boot's go leaves on is not turned off (CONFIG_ARM64_BOOT_DISABLE_DCACHE)")
endif()
foreach(l ${elines})
  if(l MATCHES "\\[" AND NOT l MATCHES "\t(stp\tx29, x30, \\[sp, #-[0-9]+\\]!|ldp\tx29, x30, \\[sp\\], #[0-9]+)\n")
    message(FATAL_ERROR "ok3572_c: ${ELF}: ${el2} touches memory outside its frame's save and restore "
      "(the data cache is cleaned and turned off in between):${l}")
  endif()
  if(l MATCHES "\t(bl|blr|br)(aa|ab|aaz|abz)?\t" AND NOT l MATCHES "\tbl\t[0-9a-f]+ <z_arm64_el2_plat_init>\n")
    message(FATAL_ERROR "ok3572_c: ${ELF}: ${el2} calls out while it cleans and turns off the data cache:${l}")
  endif()
endforeach()

# The runner types `go <load address>` (tools/board.sh, YAKO_ADDR), while the
# ELF's entry is __start, further in. So the image's first word, the AArch64
# Image header's (arch/arm64/core/header.S, _image_header), must lie at the
# load address and be the branch to __start.
if(NOT syms MATCHES "(^|\n)([0-9a-f]+) A __rom_region_start\n")
  message(FATAL_ERROR "ok3572_c: ${ELF} has no __rom_region_start (the load address)")
endif()
set(load "${CMAKE_MATCH_2}")
if(NOT syms MATCHES "(^|\n)${load} [tT] _image_header\n")
  message(FATAL_ERROR "ok3572_c: ${ELF}: no _image_header at the load address 0x${load}: "
    "`go` would not enter at the header's branch (CONFIG_ARM64_IMAGE_HEADER)")
endif()
if(NOT syms MATCHES "(^|\n)([0-9a-f]+) T __start\n")
  message(FATAL_ERROR "ok3572_c: ${ELF} has no __start")
endif()
string(REGEX REPLACE "^0+" "" start "${CMAKE_MATCH_2}")
math(EXPR load_end "0x${load} + 4" OUTPUT_FORMAT HEXADECIMAL)
execute_process(COMMAND "${OBJDUMP}" -d --no-show-raw-insn "--start-address=0x${load}"
                "--stop-address=${load_end}" "${ELF}"
                OUTPUT_VARIABLE h RESULT_VARIABLE rc)
if(NOT rc EQUAL 0)
  message(FATAL_ERROR "ok3572_c: ${OBJDUMP} of the first word of ${ELF} failed (${rc})")
endif()
if(NOT h MATCHES "\n +[0-9a-f]+:\tb\t${start} <[^>]+>\n")
  message(FATAL_ERROR "ok3572_c: ${ELF}: the word at the load address 0x${load} is not "
    "`b ${start}` (__start): `go 0x${load}` would not start the image:\n${h}")
endif()

# The WDT0 feeder's timer function, feed_tick, runs in the timer interrupt,
# where a printed line lands inside the line a thread is writing (ok3572_c.c,
# above feeding_stopped): it must not call or jump to a console writer. Its
# one line, at the end of the feeding, is feeding_stopped's.
set(tick feed_tick)
execute_process(COMMAND "${OBJDUMP}" -d --no-show-raw-insn "--disassemble=${tick}" "${ELF}"
                OUTPUT_VARIABLE f RESULT_VARIABLE rc)
if(NOT rc EQUAL 0 OR NOT f MATCHES "\n[0-9a-f]+ <${tick}>:\n")
  message(FATAL_ERROR "ok3572_c: ${ELF} has no function ${tick} (the WDT0 feeder) to disassemble")
endif()
string(REGEX MATCH
  "[^\n]*\t(b|bl)\t[0-9a-f]+ <[^>]*(printk|printf|puts|putc|cbprintf|cbvprintf|k_str_out|z_log|log_|uart_poll_out|console)[^>]*>[^\n]*"
  tick_print "${f}")
if(tick_print)
  message(FATAL_ERROR "ok3572_c: ${ELF}: ${tick}, the WDT0 feeder run in the timer interrupt, "
    "writes to the console, inside the line a thread may be writing:\n${tick_print}")
endif()
if(NOT f MATCHES "\t(b|bl)\t[0-9a-f]+ <feeding_stopped>")
  message(FATAL_ERROR "ok3572_c: ${ELF}: ${tick} does not end the feeding through feeding_stopped")
endif()

# The marker the glue prints at boot (ok3572_c.c, s_marker): a runner reads
# it from the image before it starts one, and from the console after.
file(STRINGS "${ELF}" marker REGEX "^yakogl-wdt: ok3572_c WDT0 armed at boot; top [0-9]+; ")
list(LENGTH marker m)
if(NOT m EQUAL 1)
  message(FATAL_ERROR "ok3572_c: ${ELF} has ${m} WDT0 marker line(s), not 1")
endif()
# file(STRINGS) escapes the line's semicolons to keep it one list element.
string(REPLACE "\\;" ";" shown "${marker}")
message(STATUS "ok3572_c: z_arm64_el1_plat_init is the board glue's and calls nothing "
  "(${n} instructions, run with the MMU off); ${el2} touches memory only for its frame; "
  "the word at the load address 0x${load} is `b ${start}` (__start); ${tick} prints nothing; "
  "marker: ${shown}")
