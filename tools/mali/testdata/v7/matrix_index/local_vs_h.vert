attribute vec4 a_pos;
varying vec4 v_o;
struct S { vec4 c[4]; };
uniform mat4 m4;
uniform mat3 n3;
uniform vec4 u[8];
uniform vec3 w[8];
uniform S s;
uniform int i;
void main() { vec4 q = m4 * u[i]; v_o = q / q.w; gl_Position = a_pos; }
