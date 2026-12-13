#version 100
/* fold-fs-zeropair: passthrough vertex shader of foldfs_zero_mul. */
attribute vec4 a_pos;
attribute vec4 a_v;
attribute vec4 a_w;
varying vec4 v_v;
varying vec4 v_w;
void main() {
    gl_Position = a_pos;
    v_v = a_v;
    v_w = a_w;
}
