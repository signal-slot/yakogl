#version 300 es
precision highp float; precision highp int;
flat in highp float a; flat in highp float b; flat in highp vec2 c; layout(location = 0) out mediump vec4 o_c;
void main() { o_c = vec4(a, b, c); }
