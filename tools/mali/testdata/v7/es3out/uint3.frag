#version 300 es
// a uvec3 output
precision highp float;
in highp vec4 v_v;
layout(location = 0) out highp uvec3 o_c;
void main() { o_c = uvec3(v_v.xyz) / 3u; }
