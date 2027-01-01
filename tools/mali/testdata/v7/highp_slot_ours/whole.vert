#version 300 es
in vec4 a_p;
in vec4 a_v;
in vec4 a_w;
out mediump vec2 v_v;
out highp vec2 v_w;
void main() { gl_Position = a_p; v_v = a_v.xy; v_w = a_w.xy; }
