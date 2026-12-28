#version 300 es
in highp vec4 a_pos; in highp vec4 a_v;
flat out highp float v; void main(){ gl_Position=a_pos; v=a_v.x; }
