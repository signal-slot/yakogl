attribute highp vec4 a_pos;
attribute highp float a_in;
varying mediump float v_in;
void main() { v_in = a_in; gl_Position = a_pos; }
