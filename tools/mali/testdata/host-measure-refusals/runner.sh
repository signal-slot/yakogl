#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Fake deqp-gles2 for test-host-measure-refusals.sh: a .qpa block per case;
# a case whose name ends in _refused has a fragment shader the compiler refuses.
list=$1 log=$2
T='online shaderc: the code generator refused this fragment shader: Mali(Valhall: an integer or boolean value is not lowered yet)'
while read -r c; do
	[ -n "$c" ] || continue
	echo "#beginTestCaseResult $c" >> "$log"
	case $c in *_refused) st=Fail; log_t=$T ;; *) st=Pass; log_t= ;; esac
	echo "<TestCaseResult><Result StatusCode=\"$st\">x</Result>" >> "$log"
	echo "<ShaderProgram LinkStatus=\"true\"><InfoLog></InfoLog><VertexShader CompileStatus=\"true\"><ShaderSource>void main() { gl_Position = vec4(0.0); }</ShaderSource><InfoLog></InfoLog></VertexShader><FragmentShader CompileStatus=\"true\"><ShaderSource>void main() {}</ShaderSource><InfoLog>$log_t</InfoLog></FragmentShader></ShaderProgram>" >> "$log"
	echo '#endTestCaseResult' >> "$log"
done < "$list"
