#version 300 es
precision highp float;
in highp vec4 v_v;
out vec4 o_color;
void main() { o_color = v_v; }
