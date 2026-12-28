#version 300 es
// a float output, highp
precision highp float;
in highp vec4 v_v;
layout(location = 0) out highp float o_c;
void main() { o_c = v_v.x * v_v.y; }
