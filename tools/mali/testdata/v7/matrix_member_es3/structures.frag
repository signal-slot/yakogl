#version 300 es
precision highp float; in highp vec4 vh; out vec4 oc; uniform mat3 m; uniform mat2 m2; uniform int n;
struct T { vec3 o; mat3 b; };
void main() { T x[2]; x[1].b = m; x[1].b[n] = vh.xyz; x[1].o = vh.yzw; oc = vec4(x[1].b[0] + x[1].b[2] + x[1].o, 1.0); }
