#version 300 es
// an int output
precision highp float;
in highp vec4 v_v;
layout(location = 0) out highp int o_c;
void main() { o_c = int(v_v.x) * 3; }
