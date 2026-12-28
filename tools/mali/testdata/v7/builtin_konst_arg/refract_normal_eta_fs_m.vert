attribute vec4 a_pos;
varying mediump vec4 v_h;
void main() { v_h = a_pos * 2.0; gl_Position = a_pos; }
