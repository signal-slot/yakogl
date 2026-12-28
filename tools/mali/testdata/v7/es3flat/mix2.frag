#version 300 es
precision highp float; precision highp int;
flat in highp uint a; flat in mediump int b; in highp vec4 c; layout(location = 0) out mediump vec4 o_c;
void main() { o_c = c * float(a) + float(b); }
