#version 300 es
in highp vec4 a_pos; in highp vec4 a_v;
flat out mediump int v; out highp vec4 w; void main(){ gl_Position=a_pos; v=int(a_v.x); w=a_v; }
