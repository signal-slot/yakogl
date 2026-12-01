#version 100
/* gl_test case 128 uniidxj's vertex shader, gl_test_passthrough_vs_src
 * (tools/shaders/gl_test_es100/passthrough.vert) verbatim; the pair's
 * fragment shader is sweep_uniidx_j.frag (tools/mali/deqp_ref.sh --instrument
 * shim, Mesa 26.2.1, docs/notes/mali-sweep-shrink.md). */
attribute vec4 a_pos;
attribute vec4 a_color;
varying vec4 v_color;
void main() {
    gl_Position = a_pos;
    v_color = a_color;
}
