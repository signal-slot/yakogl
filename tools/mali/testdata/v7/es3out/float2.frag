#version 300 es
// a vec2 output, mediump
precision highp float;
in highp vec4 v_v;
out mediump vec2 o_c;
void main() { o_c = v_v.zw * v_v.x; }
