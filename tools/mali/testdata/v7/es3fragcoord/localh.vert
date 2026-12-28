#version 300 es
in highp vec4 a_position;
in highp vec4 a_c;
out highp vec4 v;
out mediump vec4 m;
void main(){ gl_Position=a_position; v=a_c; m=a_c.wzyx; }
