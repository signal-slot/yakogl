#version 300 es
in highp vec4 a_pos; in highp vec4 a_v; out highp vec4 v_v; out mediump vec2 v_m;
void main() { gl_Position = a_pos; v_v = a_v; v_m = a_v.zw; }
