#version 300 es
precision highp float;
precision highp int;
uniform ivec4 k;
uniform uvec4 n;
in highp vec4 v;
out vec4 o;
void main() {
ivec3 i = min(ivec3(5), k.xyz);
o = vec4(vec3(i) * 0.1, 1.0);
}
