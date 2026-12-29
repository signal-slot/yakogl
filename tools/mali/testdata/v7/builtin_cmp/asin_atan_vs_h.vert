attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua;
void main() { v_o = vec4(asin(inversesqrt(a_pos.xy)), atan(sqrt(a_pos.zw))); gl_Position = a_pos; }
