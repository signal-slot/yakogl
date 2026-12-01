#version 100
/* gl_test case 128 uniidxj's vertex shader, gl_test_passthrough_vs_src
 * (driver/tools/pvrlab/gl_test_shaders_es100.h) verbatim; the pair's
 * fragment shader is sweep128_uniidxj.frag (tools/mali/drm_shim_ref.sh run,
 * Mesa 26.2.1; docs/notes/mali-sweep-shrink.md). */
attribute vec4 a_pos;
attribute vec4 a_color;
varying vec4 v_color;
void main() {
    gl_Position = a_pos;
    v_color = a_color;
}
