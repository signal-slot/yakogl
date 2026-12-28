#version 300 es
in highp vec4 a_pos; in highp vec4 a_v;
flat out highp vec4 v; out highp vec4 w; void main(){ gl_Position=a_pos; v=a_v; w=v*2.0; }
