#version 300 es
precision highp float;
precision highp int;
in vec4 a_p;
in vec4 a_v;
in vec4 a_w;
out mediump vec4 v_v;
out highp vec4 v_w;
void main() { gl_Position = a_p; v_v = a_v; v_w = a_w; }
