#version 300 es
precision highp float; precision highp int;
in highp vec4 v_v; in mediump vec2 v_m; layout(location = 0) out mediump vec4 o_c;
void main() { gl_FragDepth = v_v.x; o_c = vec4(gl_FragDepth); }
