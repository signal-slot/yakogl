#version 100
/* fold-fs-rsq16: passthrough vertex shader of foldfs_rsq_const. */
attribute vec4 a_pos;
attribute vec4 a_color;
varying vec4 v_color;
void main() {
    gl_Position = a_pos;
    v_color = a_color;
}
