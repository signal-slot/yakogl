attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { v_o = vec4(pow(clamp(1.0 - a_pos.x, 0.0, 1.0), 5.0)); gl_Position = a_pos; }
