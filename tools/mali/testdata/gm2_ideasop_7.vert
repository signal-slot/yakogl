#version 100
/* study-op-ideas: a pass-through of a vec4 attribute to a vec4 varying. */
attribute vec4 a_pos;
attribute vec4 a_val;
varying vec4 v_p;
void main() {
    gl_Position = a_pos;
    v_p = a_val;
}
