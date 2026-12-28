#version 300 es
// an ivec4 output
precision highp float;
in highp vec4 v_v;
layout(location = 0) out highp ivec4 o_c;
void main() { ivec4 i = ivec4(v_v); o_c = i.wzyx; if (i.x > 3) o_c.x = 7; }
