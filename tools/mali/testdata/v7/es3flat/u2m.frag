#version 300 es
precision highp float; precision highp int;
flat in mediump uvec2 x; layout(location = 0) out mediump vec4 o_c;
void main() { o_c = vec4(x, x); }
