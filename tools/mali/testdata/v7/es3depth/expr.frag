#version 300 es
precision highp float; precision highp int;
in highp vec4 v_v; in mediump vec2 v_m; layout(location = 0) out mediump vec4 o_c;
void main() { gl_FragDepth = v_v.x * 0.5 + 0.25; o_c = v_v * v_v.x; }
