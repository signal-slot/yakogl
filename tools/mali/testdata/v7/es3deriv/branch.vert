#version 300 es
in highp vec4 a_pos; in highp vec4 a_v;
out highp vec4 v; void main(){ gl_Position=a_pos; v=a_v; }
