#version 300 es
precision highp float; in highp vec4 vh; out vec4 oc; uniform mat3 m; uniform mat2 m2; uniform int n;

void main() { mat3 x[2]; x[1] = m; x[1][0] = vh.xyz; x[0] = x[1]; oc = vec4(x[0][0] + x[1][2] + x[0][1], 1.0); }
