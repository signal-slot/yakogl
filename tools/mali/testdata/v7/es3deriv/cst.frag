#version 300 es
precision highp float; precision highp int;
in highp vec4 v_v; in mediump vec2 v_m; layout(location = 0) out mediump vec4 o_c;
void main() { o_c = dFdx(vec4(1.0, 2.0, 3.0, 4.0)) + v_v; }
