#version 300 es
precision highp float; precision highp int;
in highp vec4 v_v; in mediump vec2 v_m; layout(location = 0) out mediump vec4 o_c;
void main() { o_c = v_v; if (v_v.y > 0.5) gl_FragDepth = v_v.x; else gl_FragDepth = v_v.z; }
