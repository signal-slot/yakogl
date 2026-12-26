# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# What the opi_disp_* images share: included after project().

# The build prints its own commit first (a result row names its build).
execute_process(COMMAND git -C "${PVR_REPO}" describe --always --dirty
                OUTPUT_VARIABLE OPI_DISP_BUILD OUTPUT_STRIP_TRAILING_WHITESPACE
                ERROR_QUIET RESULT_VARIABLE describe_rc)
if(NOT describe_rc EQUAL 0 OR OPI_DISP_BUILD STREQUAL "")
  set(OPI_DISP_BUILD "unknown")
endif()
target_compile_definitions(app PRIVATE OPI_DISP_BUILD="${OPI_DISP_BUILD}")
message(STATUS "${PROJECT_NAME} build: ${OPI_DISP_BUILD}")

target_sources(app PRIVATE src/main.c ${CMAKE_CURRENT_LIST_DIR}/disp_run.c)
target_include_directories(app PRIVATE ${CMAKE_CURRENT_LIST_DIR})

# Zero warnings in our C files when built with -DYAKOGL_WERROR=ON (the
# "zephyr" rows); off by default.
if(YAKOGL_WERROR)
  target_compile_options(app PRIVATE -Werror)
endif()
