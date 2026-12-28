#version 300 es
in highp vec4 a_pos; in highp vec4 a_v;
flat out highp int v; void main(){ gl_Position=a_pos; if(a_v.x>0.0) v=1; else v=2; }
