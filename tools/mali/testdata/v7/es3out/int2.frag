#version 300 es
// an ivec2 output, mediump
precision highp float;
in highp vec4 v_v;
layout(location = 0) out mediump ivec2 o_c;
void main() { o_c = ivec2(v_v.xy) + 1; }
