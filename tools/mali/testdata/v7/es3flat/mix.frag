#version 300 es
precision highp float; precision highp int;
in highp vec2 a; flat in highp ivec2 b; flat in highp float c; in mediump float d; layout(location = 0) out mediump vec4 o_c;
void main() { o_c = vec4(a, b) * c + d; }
