#version 300 es
// a uvec4 output of constants and a value
precision highp float;
in highp vec4 v_v;
layout(location = 0) out highp uvec4 o_c;
void main() { o_c = uvec4(1u, uint(v_v.y), 0u, 2u); }
