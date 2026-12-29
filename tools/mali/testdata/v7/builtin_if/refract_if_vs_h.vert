attribute vec4 a_pos;
varying vec4 v_o;
uniform vec4 ua, ub;
void main() { vec3 c = vec3(0.0); if (a_pos.xyz.y > 0.1) { c = refract(a_pos.xyz, ua.xyz, ub.w); } v_o = vec4(c, 1.0); gl_Position = a_pos; }
