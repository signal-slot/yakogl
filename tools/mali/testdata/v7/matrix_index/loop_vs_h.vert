attribute vec4 a_pos;
varying vec4 v_o;
struct S { vec4 c[4]; };
uniform mat4 m4;
uniform mat3 n3;
uniform vec4 u[8];
uniform vec3 w[8];
uniform S s;
uniform int i;
void main() { float t = 0.0; for (int k = 0; k < 4; k++) { t += (n3 * u[k].xyz).x; } v_o = vec4(t); gl_Position = a_pos; }
