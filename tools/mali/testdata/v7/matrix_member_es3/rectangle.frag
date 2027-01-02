#version 300 es
precision highp float; in highp vec4 vh; out vec4 oc; uniform mat3 m; uniform mat2 m2; uniform int n;
struct T { mat2x3 b; vec3 o; };
void main() { T z; z.b = mat2x3(vh.yzw, vh.zwx); z.b[1] = vh.xyz; z.o = vh.yzw; oc = vec4(z.b * vh.xy + z.o + z.b[0], 1.0); }
