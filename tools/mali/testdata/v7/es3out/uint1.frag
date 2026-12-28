#version 300 es
// a uint output
precision highp float;
in highp vec4 v_v;
layout(location = 0) out lowp uint o_c;
void main() { o_c = uint(v_v.x) >> 1; }
