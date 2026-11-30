#version 100
attribute vec4 a_pos;
attribute vec4 a_c;
varying vec4 v_c;
void main() {
    gl_Position = a_pos;
    v_c = a_c;
}
