#version 300 es
precision mediump float;
precision mediump int;
uniform ivec4 k;
uniform uvec4 n;
in highp vec4 v;
out vec4 o;
void main() {
ivec3 i = clamp(k.xyz, ivec3(-2), ivec3(5));
o = vec4(vec3(i) * 0.1, 1.0);
}
