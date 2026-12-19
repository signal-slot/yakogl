#version 100
/* fold-fs-tiltone: vertex shader of foldfs_one_hp (gm2_texmulti_5's)
 * (tools/mali/deqp_ref.sh --instrument shim, Mesa 26.2.1). */
attribute vec4 a_pos;
attribute vec2 a_uv;
varying vec2 v_uv;
void main() {
    v_uv = a_uv;
    gl_Position = a_pos;
}
