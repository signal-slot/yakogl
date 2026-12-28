#version 300 es
// a vec3 output written by lanes and in a branch, read back
precision highp float;
in highp vec4 v_v;
layout(location = 0) out mediump vec3 o_c;
void main() { o_c = v_v.xyz; if (v_v.w > 0.5) o_c.y = v_v.w; o_c.xz *= o_c.y; }
